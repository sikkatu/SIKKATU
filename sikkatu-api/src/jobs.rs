// SPDX-License-Identifier: AGPL-3.0-or-later
//! The calls a server has taken (PR 6.7). Each runs in a thread of its own and does not
//! depend on the connection it came by: a client may wait for the reply, come back for it
//! later, or be cut off and ask what became of its call.
//!
//! * A reply is kept in the memory of the server for a time; then the journal alone knows
//!   what was done. The name of a job is never given again, not even by the next server: an
//!   old name finds nothing instead of the reply to somebody else.
//! * A job whose client may come back to another server is also written down
//!   ([`Jobs::write_down`], PR 6.8).
//! * A call may carry a key (`Idempotency-Key`): sent again with the same key it is not made
//!   again, it finds the first one, at work or done. The key is let go when the call did not
//!   get to its project (it was busy, there is no line in the journal): sent again, it is a
//!   new attempt.
//! * When there is too much to keep, the oldest replies go first, and only the replies: that
//!   a call was made, and by which line, is remembered with its key to the end of its time.
//! * A call can be asked to stop. What comes of it is up to its operation (`Env::stop`).
//! * One that asks the language model much says how far it is, and its questions to the model of
//!   its client lie here with it ([`crate::lent`], PR 6.9).
//! * The calls that change a project are made one after another, in the order they came, by
//!   one thread. However many a client sends at once, the server needs the memory of one of
//!   them: the analysis of a big house takes 200 MB, and what a thread has freed the C
//!   library keeps for that thread. Those that may ask the language model go beside the
//!   others: they may take minutes, and need little.

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use sikkatu_ops::{random_uuid, utc_now, CallCode, CallError, Progress, Reply, Sha256Hex};

use crate::lent::{Desk, Said as Answer, Taking};
use crate::shelf::{self, AtWork};
use crate::wire::with_field;

/// How often a waiting connection looks whether its client is still there.
const LOOK: Duration = Duration::from_secs(1);

/// The stack of a call: as much as the main thread of a program has, where the command line
/// runs the same operations.
const STACK: usize = 8 * 1024 * 1024;

/// A call to begin.
pub struct Asked {
    pub op: &'static str,
    /// The project, when its name is one.
    pub project: Option<String>,
    /// Its key and the hash of the whole request.
    pub key: Option<(String, Sha256Hex)>,
    /// Whether its client may ask again once it was answered.
    pub again: bool,
    /// Whether it is made after the calls of this kind that came before it.
    pub in_turn: bool,
    /// How far it is, once it says so.
    pub progress: Arc<Progress>,
    /// Where its questions to the model of its client lie, when that lends one.
    pub desk: Option<Arc<Desk>>,
}

/// How a call ended.
struct End {
    at: Instant,
    /// The same by the clock.
    ended_at: String,
    ok: bool,
    /// Its line of the journal.
    seq: Option<u64>,
    /// The status and the JSON of its [`Reply`]; none when there was too much to keep.
    reply: Option<(u16, Arc<str>)>,
}

impl End {
    /// Whether anything was done: a refusal without a line never got to its project.
    fn done(&self) -> bool {
        self.ok || self.seq.is_some()
    }

    fn bytes(&self) -> usize {
        self.reply.as_ref().map_or(0, |(_, json)| json.len())
    }
}

struct Job {
    asked: Asked,
    began: Instant,
    /// The same by the clock.
    asked_at: String,
    stop: Arc<AtomicBool>,
    end: Option<End>,
    /// Where its end is to be written for the next server.
    written: Option<AtWork>,
}

/// What is said of a call.
#[derive(Serialize)]
struct Said<'a> {
    job: &'a str,
    op: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<&'a str>,
    state: &'static str,
    asked_at: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    ended_at: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stopping: Option<bool>,
    /// How long ago it was asked for; of one that is over, how long that took.
    elapsed_ms: u64,
    /// Of one at work that asks the model much: so many requests are over, of so many.
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<Far>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ok: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seq: Option<u64>,
}

#[derive(Serialize)]
struct Far {
    over: u32,
    all: u32,
}

impl Job {
    /// What there is to say of it under the name `name`, as JSON.
    fn said(&self, name: &str) -> String {
        let end = self.end.as_ref();
        let ran = end.map_or_else(Instant::now, |e| e.at) - self.began;
        let said = Said {
            job: name,
            op: self.asked.op,
            project: self.asked.project.as_deref(),
            state: if end.is_some() { "done" } else { "running" },
            asked_at: &self.asked_at,
            ended_at: end.map(|e| e.ended_at.as_str()),
            stopping: (end.is_none() && self.stop.load(Ordering::Relaxed)).then_some(true),
            elapsed_ms: ran.as_millis() as u64,
            progress: match (end, self.asked.progress.now()) {
                (None, Some((over, all))) => Some(Far { over, all }),
                _ => None,
            },
            ok: end.map(|e| e.ok),
            seq: end.and_then(|e| e.seq),
        };
        serde_json::to_string(&said).expect("names and numbers")
    }

    /// The same with its reply, once there is one; until then with the questions for a client
    /// that is `taking` them.
    fn told(&self, name: &str, taking: Option<&Taking>) -> String {
        let said = self.said(name);
        match (&self.end, &self.asked.desk, taking) {
            (
                Some(End {
                    reply: Some((_, json)),
                    ..
                }),
                _,
                _,
            ) => with_field(said, "reply", json),
            (None, Some(desk), Some(taking)) => with_field(said, "asks", &desk.told(taking)),
            _ => said,
        }
    }
}

/// Why a call is not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its key came before with another request.
    KeyUsed,
    /// So many are at work already.
    Full(usize),
    /// The system gave no thread for it.
    NoThread(String),
}

impl Refused {
    /// The status over HTTP and the error a client is told.
    pub fn into_error(self) -> (u16, CallError) {
        let no =
            |reason, params: &[_]| CallError::with_reason(CallCode::BadRequest, reason, params);
        match self {
            Refused::KeyUsed => (422, no("request-key-reused", &[])),
            Refused::Full(n) => (429, no("jobs-full", &[("n", n.to_string())])),
            Refused::NoThread(why) => {
                let code = CallCode::Internal;
                (code.http_status(), CallError::new(code, &[("reason", why)]))
            }
        }
    }
}

/// What came of waiting for a call.
pub enum Waited {
    /// Its reply: the status and the JSON.
    Reply(u16, Arc<str>),
    /// No reply to give: the call is at work still, its reply is not kept any more, or there
    /// is no such call.
    Nothing,
    /// Nobody waits any more: the client has left.
    Left,
}

/// How many calls are at work at a time, and how long and how much is kept of those done.
#[derive(Clone, Debug)]
pub struct Keep {
    pub at_work: usize,
    pub time: Duration,
    pub bytes: usize,
}

/// What is left to do of a call: it ends by writing its end into the table.
type Work = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct Table {
    last: u64,
    jobs: BTreeMap<u64, Job>,
    /// The calls that wait for their turn.
    line: VecDeque<Work>,
    /// Whether the thread that makes them is there.
    maker: bool,
}

impl Table {
    /// Lets go of the calls kept long enough, and of the oldest replies while there is too
    /// much of them; the newest stays, somebody is about to read it.
    fn sweep(&mut self, keep: &Keep) {
        let old = |e: &End| e.at.elapsed() >= keep.time;
        self.jobs.retain(|_, j| !j.end.as_ref().is_some_and(old));
        let mut ends: Vec<&mut End> = self
            .jobs
            .values_mut()
            .filter_map(|j| j.end.as_mut())
            .collect();
        ends.sort_by_key(|e| e.at);
        let mut bytes: usize = ends.iter().map(|e| e.bytes()).sum();
        ends.pop();
        for end in ends {
            if bytes <= keep.bytes {
                break;
            }
            bytes -= end.bytes();
            end.reply = None;
        }
    }
}

/// The calls of one server.
pub struct Jobs {
    /// The beginning of the names of its jobs.
    run: String,
    keep: Keep,
    table: Mutex<Table>,
    changed: Condvar,
}

/// A thread with the stack a call needs.
fn in_thread(name: String, work: impl FnOnce() + Send + 'static) -> Result<(), Refused> {
    let thread = thread::Builder::new().name(name).stack_size(STACK);
    let begun = thread.spawn(work);
    begun
        .map(|_| ())
        .map_err(|e| Refused::NoThread(e.to_string()))
}

impl Jobs {
    pub fn new(keep: Keep) -> Jobs {
        let run = random_uuid().map_or_else(
            |_| {
                let now = SystemTime::now().duration_since(UNIX_EPOCH);
                format!("{:x}", now.map_or(0, |d| d.as_millis()))
            },
            |id| id.as_str()[..8].to_string(),
        );
        Jobs {
            run: format!("j-{run}-"),
            keep,
            table: Mutex::new(Table::default()),
            changed: Condvar::new(),
        }
    }

    fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The name of the job `n`.
    pub fn name(&self, n: u64) -> String {
        format!("{}{n}", self.run)
    }

    /// The number of the job called `name`.
    pub fn number(&self, name: &str) -> Option<u64> {
        let n = name.strip_prefix(self.run.as_str())?.parse().ok()?;
        (self.name(n) == name).then_some(n)
    }

    /// Begins the call `asked` with `work`, which gets the flag that asks it to stop, or
    /// finds the one that came with the same key before: its number, and whether it began
    /// now.
    pub fn start(
        self: &Arc<Self>,
        asked: Asked,
        work: impl FnOnce(Arc<AtomicBool>) -> Reply + Send + 'static,
    ) -> Result<(u64, bool), Refused> {
        let mut t = self.table();
        t.sweep(&self.keep);
        if let Some((key, request)) = &asked.key {
            let first = t.jobs.iter().find_map(|(n, j)| {
                let (k, r) = j.asked.key.as_ref()?;
                (k == key).then_some((*n, r == request))
            });
            match first {
                Some((n, true)) => return Ok((n, false)),
                Some((_, false)) => return Err(Refused::KeyUsed),
                None => {}
            }
        }
        let at_work = t.jobs.values().filter(|j| j.end.is_none()).count();
        if at_work >= self.keep.at_work {
            return Err(Refused::Full(at_work));
        }
        let n = t.last + 1;
        let stop = Arc::new(AtomicBool::new(false));
        let (jobs, flag, op) = (Arc::clone(self), Arc::clone(&stop), asked.op);
        let work = move || {
            // `dispatch` lets no panic out; whatever else goes wrong, nobody is left waiting
            // for a call that will not end.
            let reply = catch_unwind(AssertUnwindSafe(|| work(flag))).unwrap_or_else(|_| {
                let reason = [("reason", "panic".to_string())];
                Reply::failure(op, CallError::new(CallCode::Internal, &reason))
            });
            jobs.end(n, &reply);
        };
        // It ends by taking the table, which is held here until the call stands in it.
        if asked.in_turn {
            if !t.maker {
                let jobs = Arc::clone(self);
                in_thread("changes".into(), move || jobs.make_in_turn())?;
                t.maker = true;
            }
            t.line.push_back(Box::new(work));
            self.changed.notify_all();
        } else {
            in_thread(self.name(n), work)?;
        }
        t.last = n;
        let job = Job {
            asked,
            began: Instant::now(),
            asked_at: utc_now().as_str().to_string(),
            stop,
            end: None,
            written: None,
        };
        t.jobs.insert(n, job);
        Ok((n, true))
    }

    /// Makes the calls of the line one after another, for as long as the server lives.
    fn make_in_turn(&self) {
        loop {
            let waiting = self
                .changed
                .wait_while(self.table(), |t| t.line.is_empty())
                .unwrap_or_else(PoisonError::into_inner)
                .line
                .pop_front();
            if let Some(work) = waiting {
                work();
            }
        }
    }

    fn end(&self, n: u64, reply: &Reply) {
        let end = End {
            at: Instant::now(),
            ended_at: utc_now().as_str().to_string(),
            ok: reply.ok,
            seq: reply.seq,
            reply: Some((reply.http_status(), reply.to_json().into())),
        };
        let mut t = self.table();
        if let Some(job) = t.jobs.get_mut(&n) {
            if !end.done() {
                job.asked.key = None;
            }
            job.end = Some(end);
            if let Some(written) = job.written.take() {
                let _ = written.end(&job.told(&self.name(n), None));
            }
        }
        t.sweep(&self.keep);
        drop(t);
        self.changed.notify_all();
    }

    /// Waits for the call `n`: to its end, until `until`, or until there is a question for a
    /// client that is `taking` them; every [`LOOK`] asks `left` whether the client that waits is
    /// gone.
    pub fn wait(
        &self,
        n: u64,
        until: Option<Instant>,
        taking: Option<&Taking>,
        mut left: impl FnMut() -> bool,
    ) -> Waited {
        let mut look = Instant::now() + LOOK;
        let mut t = self.table();
        loop {
            match t.jobs.get(&n).map(|j| (&j.end, &j.asked.desk)) {
                Some((None, desk)) => {
                    let asks = |desk: &Arc<Desk>| taking.is_some_and(|c| desk.has_for(c));
                    if desk.as_ref().is_some_and(asks) {
                        return Waited::Nothing;
                    }
                }
                Some((
                    Some(End {
                        reply: Some((status, json)),
                        ..
                    }),
                    _,
                )) => return Waited::Reply(*status, Arc::clone(json)),
                _ => return Waited::Nothing,
            }
            let now = Instant::now();
            if until.is_some_and(|u| u <= now) {
                return Waited::Nothing;
            }
            if look <= now {
                drop(t);
                if left() {
                    return Waited::Left;
                }
                look = Instant::now() + LOOK;
                t = self.table();
                continue;
            }
            let next = until.map_or(look, |u| u.min(look));
            t = self
                .changed
                .wait_timeout(t, next - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Has those who wait look at their calls again: there is something for one of them.
    pub fn look(&self) {
        // Whoever has just looked in vain is waiting by the time the table is free.
        drop(self.table());
        self.changed.notify_all();
    }

    /// Takes what came of the question `question` of the call `n`; false when there is no such
    /// question.
    pub fn answer(&self, n: u64, question: u32, said: Answer) -> bool {
        let desk = self.table().jobs.get(&n).and_then(|j| j.asked.desk.clone());
        desk.is_some_and(|desk| desk.answer(question, said))
    }

    /// What there is to say of the call `n` as JSON, its reply included, or the questions for a
    /// client that is `taking` them; none when there is no such call.
    pub fn describe(&self, n: u64, taking: Option<&Taking>) -> Option<String> {
        let t = self.table();
        t.jobs.get(&n).map(|j| j.told(&self.name(n), taking))
    }

    /// Writes the call `n` down beside `projects`, where the next server finds it.
    pub fn write_down(&self, n: u64, projects: &Path) -> io::Result<()> {
        let mut t = self.table();
        let Some(job) = t.jobs.get_mut(&n).filter(|j| j.written.is_none()) else {
            return Ok(());
        };
        let name = self.name(n);
        let written = shelf::begin(projects, &name, &job.said(&name))?;
        if job.end.is_some() {
            written.end(&job.told(&name, None))
        } else {
            job.written = Some(written);
            Ok(())
        }
    }

    /// Waits until no call is at work.
    pub fn all_done(&self) {
        let at_work = |t: &mut Table| t.jobs.values().any(|j| j.end.is_none());
        let t = self.changed.wait_while(self.table(), at_work);
        drop(t);
    }

    /// Every call the server remembers, the oldest first, as JSON.
    pub fn list(&self) -> String {
        let mut t = self.table();
        t.sweep(&self.keep);
        let jobs = t.jobs.iter().map(|(n, j)| j.said(&self.name(*n)));
        format!("{{\"jobs\":[{}]}}", jobs.collect::<Vec<_>>().join(","))
    }

    /// The operation of a call that is at work, if there is one.
    pub fn one_at_work(&self) -> Option<&'static str> {
        let t = self.table();
        let mut at_work = t.jobs.values().filter(|j| j.end.is_none());
        at_work.next().map(|j| j.asked.op)
    }

    /// Whether a call that may change the project `project` is at work.
    pub fn at_work_on(&self, project: &str) -> bool {
        let t = self.table();
        let ours = |j: &Job| j.end.is_none() && j.asked.project.as_deref() == Some(project);
        let found = t.jobs.values().any(|j| ours(j) && j.asked.again);
        found
    }

    /// The last call that might have changed the project `project`, once it has ended: its
    /// operation and its reply, when that is kept.
    pub fn last_on(&self, project: &str) -> Option<(&'static str, Option<Arc<str>>)> {
        let t = self.table();
        let ours = |j: &&Job| j.asked.again && j.asked.project.as_deref() == Some(project);
        let last = t.jobs.values().rev().find(ours)?;
        let reply = last.end.as_ref()?.reply.as_ref();
        Some((last.asked.op, reply.map(|(_, json)| Arc::clone(json))))
    }

    /// What this run of the server is called: its jobs begin with it.
    pub fn run(&self) -> &str {
        &self.run
    }

    /// Asks the call `n` to stop.
    pub fn stop(&self, n: u64) {
        if let Some(j) = self.table().jobs.get(&n) {
            j.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The reply of the call `n` was given: it is let go when its client has nothing to come
    /// back for.
    pub fn told(&self, n: u64) {
        let mut t = self.table();
        let keep = |j: &Job| j.asked.again && j.end.as_ref().is_none_or(End::done);
        if !t.jobs.get(&n).is_some_and(keep) {
            t.jobs.remove(&n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_ops::{sha256_hex, Call};

    fn jobs(bytes: usize) -> Arc<Jobs> {
        Arc::new(Jobs::new(Keep {
            at_work: 4,
            time: Duration::from_secs(60),
            bytes,
        }))
    }

    fn asked(key: Option<&str>) -> Asked {
        Asked {
            op: "model.summary",
            project: Some("p".into()),
            key: key.map(|k| (k.to_string(), sha256_hex(b"request"))),
            again: true,
            in_turn: false,
            progress: Arc::default(),
            desk: None,
        }
    }

    /// A reply that has the line `seq`, with `long` characters of words.
    fn reply(seq: Option<u64>, long: usize) -> Reply {
        let e = CallError::new(CallCode::OpFailed, &[]).data("words", "a".repeat(long).into());
        let mut r = Reply::failure("model.summary", e);
        r.seq = seq;
        r
    }

    fn done(j: &Arc<Jobs>, key: Option<&str>, r: Reply) -> (u64, bool) {
        let begun = j.start(asked(key), move |_| r).unwrap();
        while !j.describe(begun.0, None).unwrap().contains("\"done\"") {
            thread::sleep(Duration::from_millis(1));
        }
        begun
    }

    #[test]
    fn a_name_belongs_to_one_server() {
        let j = jobs(0);
        assert_eq!(j.number(&j.name(7)), Some(7));
        for other in [
            "",
            "7",
            "j-7",
            &format!("{}07", j.run),
            &format!("{}+7", j.run),
        ] {
            assert_eq!(j.number(other), None, "{other}");
        }
    }

    #[test]
    fn a_reply_may_go_and_the_call_is_still_made_once() {
        let j = jobs(500);
        let (first, _) = done(&j, Some("k"), reply(Some(3), 400));
        assert!(j.describe(first, None).unwrap().contains("\"reply\":{"));
        let (second, _) = done(&j, None, reply(Some(4), 400));
        // Of the first only that it was made is left.
        let said = j.describe(first, None).unwrap();
        assert!(said.contains("\"ok\":false,\"seq\":3}"), "{said}");
        assert!(j.describe(second, None).unwrap().contains("\"reply\":{"));
        let again = j.start(asked(Some("k")), |_| panic!("made twice")).unwrap();
        assert_eq!(again, (first, false));
        assert!(matches!(
            j.wait(first, None, None, || false),
            Waited::Nothing
        ));
        let other = Asked {
            key: Some(("k".into(), sha256_hex(b"another"))),
            ..asked(None)
        };
        assert_eq!(j.start(other, |_| panic!()).unwrap_err(), Refused::KeyUsed);
    }

    #[test]
    fn what_never_got_to_its_project_is_tried_anew() {
        let j = jobs(5000);
        let (busy, _) = done(&j, Some("k"), reply(None, 0));
        let (next, began) = done(&j, Some("k"), reply(Some(1), 0));
        assert!(began && next != busy);
        // Once it is told there is nothing to come back for; the one that was made stays.
        j.told(busy);
        j.told(next);
        assert!(j.describe(busy, None).is_none() && j.describe(next, None).is_some());
    }

    #[test]
    fn a_call_that_breaks_off_ends() {
        let j = jobs(5000);
        let (n, _) = j.start(asked(None), |_| panic!("on purpose")).unwrap();
        let Waited::Reply(status, json) = j.wait(n, None, None, || false) else {
            panic!("no reply");
        };
        assert_eq!(status, 500);
        assert!(json.contains("\"internal\""));
        assert!(Call::parse(&json).is_err(), "a reply is no call");
    }
}
