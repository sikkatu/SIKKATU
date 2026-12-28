// SPDX-License-Identifier: AGPL-3.0-or-later
//! The language model a client lends for the time of its call (PR 6.9). A program of this device
//! may have a model of its own, as Operit has the one its user has chosen there and pays for,
//! while nobody has told Sikkatu of any. The client says so with the call (`?lends=MODEL`), and
//! what the operation would ask a profile of the project it asks the client:
//!
//! * The questions lie at the job of the call. The answer to the call, and to
//!   `GET /jobs/JOB?take=4`, comes as soon as there is one the client does not have, in `asks`:
//!   each with its number `n`, its `messages` as the API of OpenAI has them, and the most tokens
//!   an answer may have.
//! * What its model says the client sends to `POST /jobs/JOB/answers/N`: `{"text": ...}`, or
//!   `{"error": ...}` when nothing came of it. What fails for a moment it repeats by itself.
//! * A client that is not heard of for a time ([`crate::Limits::lender`]) has left: the call
//!   ends without it. The answers it had are kept in the project, as those of any model are.
//! * An answer nobody waits for any more is kept for whoever asks the same again ([`Late`]): a
//!   model may need a quarter of an hour for one, and a little more.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_ops::llm::{broke_off, words_of, Answered, Failure, Lent, Transport};
use sikkatu_ops::sha256_hex;

use crate::jobs::Jobs;

/// So many bytes of questions go to a client at a time, or one question: a page of a report as
/// a picture has about a million.
const AT_A_TIME: usize = 2 * 1024 * 1024;
/// How often a question looks whether anybody is still there for it.
const LOOK: Duration = Duration::from_secs(1);
/// So much of what a client says went wrong is told further, in characters.
const WHY_MAX: usize = 300;
/// So many answers that came too late are kept.
const LATE_MAX: usize = 32;

/// The model a client lends, as it says itself.
pub struct Lends {
    pub model: String,
    /// Whether it reads pictures.
    pub sees: bool,
    /// The most tokens it writes in one answer, when the client knows that.
    pub tokens: Option<u32>,
    pub taking: Taking,
}

/// What a client can take: so many questions at a time, those it has among them.
#[derive(Default)]
pub struct Taking {
    pub take: usize,
    pub have: Vec<u32>,
}

/// What came of a question at the client.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    Text(String),
    Error(String),
}

/// What was said to questions nobody waited for any more, each by the hash of its request, the
/// newest last. It is one for all calls of the server: the same document read again asks the same.
#[derive(Default)]
pub struct Late(Mutex<VecDeque<(String, String)>>);

impl Late {
    fn all(&self) -> MutexGuard<'_, VecDeque<(String, String)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep(&self, request: String, text: String) {
        if text.trim().is_empty() {
            return;
        }
        let mut all = self.all();
        all.retain(|(r, _)| *r != request);
        all.push_back((request, text));
        if all.len() > LATE_MAX {
            all.pop_front();
        }
    }

    fn take(&self, request: &str) -> Option<String> {
        let mut all = self.all();
        let i = all.iter().position(|(r, _)| r == request)?;
        all.remove(i).map(|(_, text)| text)
    }
}

/// Where the questions of one call lie, and the answers to them.
pub struct Desk {
    board: Mutex<Board>,
    changed: Condvar,
    late: Arc<Late>,
}

struct Board {
    /// The number of the last question.
    last: u32,
    /// Those without an answer, as the client is told them.
    open: BTreeMap<u32, String>,
    /// The answers nobody has come for yet.
    answers: BTreeMap<u32, Said>,
    /// The requests nobody has answered yet, whether somebody still waits for that or not.
    asked: BTreeMap<u32, String>,
    /// When the client was last heard of.
    heard: Instant,
}

impl Board {
    /// The questions for a client that can take `c`.
    fn questions(&self, c: &Taking) -> Vec<&str> {
        let has = c.have.iter().filter(|n| self.open.contains_key(n)).count();
        let new = self.open.iter().filter(|(n, _)| !c.have.contains(n));
        let mut bytes = 0;
        let fits = |q: &&str| {
            let first = bytes == 0;
            bytes += q.len();
            first || bytes <= AT_A_TIME
        };
        new.map(|(_, q)| q.as_str())
            .take(c.take.saturating_sub(has))
            .take_while(fits)
            .collect()
    }
}

impl Desk {
    pub fn new(late: Arc<Late>) -> Desk {
        Desk {
            board: Mutex::new(Board {
                last: 0,
                open: BTreeMap::new(),
                answers: BTreeMap::new(),
                asked: BTreeMap::new(),
                heard: Instant::now(),
            }),
            changed: Condvar::new(),
            late,
        }
    }

    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether there is anything for a client that can take `c`, which is heard of by asking.
    pub fn has_for(&self, c: &Taking) -> bool {
        let mut b = self.board();
        b.heard = Instant::now();
        !b.questions(c).is_empty()
    }

    /// What there is for it, as a list in JSON.
    pub fn told(&self, c: &Taking) -> String {
        format!("[{}]", self.board().questions(c).join(","))
    }

    /// Takes the answer to the question `n`; false when there was never such a question. What a
    /// model says when nobody waits for it any more is kept for the next one to ask.
    pub fn answer(&self, n: u32, said: Said) -> bool {
        let mut b = self.board();
        b.heard = Instant::now();
        let request = b.asked.remove(&n);
        if b.open.remove(&n).is_some() {
            b.answers.insert(n, said);
        } else if let (Some(request), Said::Text(text)) = (request, said) {
            self.late.keep(request, text);
        }
        self.changed.notify_all();
        (1..=b.last).contains(&n)
    }
}

/// The way of a request to the client: over the desk of its call.
pub struct Way {
    pub desk: Arc<Desk>,
    pub jobs: Arc<Jobs>,
    /// Set when the call is to stop.
    pub stop: Arc<AtomicBool>,
    /// How long the client may keep silent.
    pub patience: Duration,
    /// Whether its model has a limit for the length of an answer, as far as the client knows.
    pub limited: bool,
}

impl Way {
    /// The model `lends`, asked this way.
    pub fn lent(self, lends: &Lends) -> Lent {
        Lent {
            model: lends.model.clone(),
            images: lends.sees,
            max_tokens: lends.tokens,
            at_once: lends.taking.take,
            by: Arc::new(self),
        }
    }

    /// Lays the question of the request `body`, whose hash is `request`, on the desk: its number.
    fn ask(&self, body: &str, request: &str) -> Result<u32, Failure> {
        let mut asked: Value =
            serde_json::from_str(body).map_err(|e| Failure::broken(e.to_string()))?;
        let mut b = self.desk.board();
        b.last += 1;
        let n = b.last;
        let (messages, tokens) = (asked["messages"].take(), asked["max_tokens"].take());
        let question = json!({"n": n, "messages": messages, "max_tokens": tokens});
        b.open.insert(n, question.to_string());
        b.asked.insert(n, request.to_string());
        drop(b);
        self.jobs.look();
        Ok(n)
    }

    /// What the model has said as the answer of a server.
    fn told(&self, said: Said) -> Result<Answered, Failure> {
        let text = match said {
            Said::Text(text) => words_of(&text),
            Said::Error(why) => {
                let why: String = why.chars().take(WHY_MAX).collect();
                return Err(Failure::broken(why));
            }
        };
        if text.trim().is_empty() && !self.limited {
            return Err(Failure::broken("the model gave an empty answer"));
        }
        // The client does not hear that an answer ran out of room.
        let stop = if broke_off(&text) { "length" } else { "stop" };
        let choice = json!({"message": {"content": text}, "finish_reason": stop});
        let reply = json!({"choices": [choice]});
        Ok(Answered::new(200, reply.to_string()))
    }
}

impl Transport for Way {
    fn post(
        &self,
        _: &str,
        _: &[(String, String)],
        body: &str,
        timeout_s: u64,
    ) -> Result<Answered, Failure> {
        let until = Instant::now() + Duration::from_secs(timeout_s);
        let request = sha256_hex(body.as_bytes()).as_str().to_string();
        let late = || self.desk.late.take(&request).map(Said::Text);
        if let Some(said) = late() {
            return self.told(said);
        }
        let n = self.ask(body, &request)?;
        let mut b = self.desk.board();
        loop {
            // What is said to the same question, asked before and given up, answers this one.
            if let Some(said) = b.answers.remove(&n).or_else(late) {
                b.open.remove(&n);
                b.asked.remove(&n);
                return self.told(said);
            }
            let why = if self.stop.load(Ordering::Relaxed) {
                "stopped".to_string()
            } else if b.heard.elapsed() >= self.patience {
                "the program that lent its model is not heard of any more".to_string()
            } else if Instant::now() >= until {
                format!("no answer in {timeout_s} s")
            } else {
                let waited = self.desk.changed.wait_timeout(b, LOOK);
                b = waited.unwrap_or_else(PoisonError::into_inner).0;
                continue;
            };
            b.open.remove(&n);
            return Err(Failure::broken(why));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;
    use crate::jobs::Keep;

    const ASKED: &str = r#"{"messages": [{"role": "user", "content": "?"}], "max_tokens": 9}"#;

    fn way(late: &Arc<Late>) -> Way {
        let keep = Keep {
            at_work: 1,
            time: Duration::from_secs(60),
            bytes: 1 << 20,
        };
        Way {
            desk: Arc::new(Desk::new(Arc::clone(late))),
            jobs: Arc::new(Jobs::new(keep)),
            stop: Arc::default(),
            patience: Duration::from_secs(60),
            limited: false,
        }
    }

    fn said(got: Result<Answered, Failure>) -> String {
        let reply: Value =
            serde_json::from_str(&got.map_err(|_| "no answer").unwrap().body).unwrap();
        reply["choices"][0]["message"]["content"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn an_answer_that_comes_too_late_is_one_to_the_same_question() {
        let late = Arc::default();
        let first = way(&late);
        assert!(first.post("", &[], ASKED, 0).is_err());
        // While it is asked once more, the first answer comes.
        let desk = Arc::clone(&first.desk);
        let slow = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            assert!(desk.answer(1, Said::Text("one".into())));
        });
        assert_eq!(said(first.post("", &[], ASKED, 30)), "one");
        slow.join().unwrap();
        // The answer to that one is of no use to anybody, and none to another question.
        assert!(first.desk.answer(2, Said::Text("two".into())));
        assert!(late.take(sha256_hex(ASKED.as_bytes()).as_str()).is_none());
        // One that comes when the call is over waits for the next call.
        assert!(first.post("", &[], ASKED, 0).is_err());
        assert!(first.desk.answer(3, Said::Text("three".into())));
        let next = way(&late);
        assert!(next.post("", &[], &ASKED.replace('?', "!"), 0).is_err());
        assert_eq!(said(next.post("", &[], ASKED, 0)), "three");
        assert!(next.post("", &[], ASKED, 0).is_err());
        assert!(!next.desk.answer(9, Said::Text("nine".into())));
    }

    #[test]
    fn only_so_many_late_answers_are_kept() {
        let late = Late::default();
        for i in 0..=LATE_MAX {
            late.keep(i.to_string(), "text".into());
        }
        late.keep("empty".into(), " ".into());
        assert_eq!(late.take("0"), None);
        assert_eq!(late.take("1").as_deref(), Some("text"));
        assert_eq!(late.all().len(), LATE_MAX - 1);
    }
}
