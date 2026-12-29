// SPDX-License-Identifier: AGPL-3.0-or-later
//! The HTTP server (PR 6.7), for the programs of this device: the package of Operit, scripts,
//! other agents.
//!
//! | Method and path | What it does |
//! | --- | --- |
//! | `GET /health` | the version of the program and of the model; needs no token |
//! | `GET /ops` | the reply of `ops.catalog` |
//! | `GET /projects` | the reply of `project.list` |
//! | `POST /call` | makes the call of the body ([`Call`]); its reply, with the status of its code |
//! | `GET /tools` | the operations as tools for an agent ([`tools`], PR 6.9) |
//! | `POST /tools/NAME` | the same call by the name of a tool, its arguments in one object |
//! | `GET /jobs` | the calls at work and those done lately |
//! | `GET /jobs/JOB` | how the call goes: `running`, or `done` with its reply |
//! | `POST /jobs/JOB/answers/N` | what the model of the client says to a question of the call ([`crate::lent`], PR 6.9) |
//! | `DELETE /jobs/JOB` | asks the call to stop |
//! | `POST /blobs` | takes a file for a call that will name it: bare bytes, or a form with one file |
//! | `GET /files/PROJECT/PATH` | a file of `out/`, `inputs/sketch.readback.dxf` or `inputs/plot.readback.dxf`, a drawing of `runs/roof-.../`; `print/R-03.pdf` is a sheet on paper, `print/drawings.pdf` all of them, where the program carries the core of SikkatuCAD (PR 6.9) |
//! | `GET /skills`, `GET /skills/NAME` | the rules an agent works by |
//! | `POST /mcp` | the same operations by the Model Context Protocol ([`crate::mcp`], PR 6.8) |
//! | `GET /view` and under it | the page that shows the house ([`view`], PR 6.9) |
//! | `/cad`, `POST /cad/show/PROJECT` | the link to SikkatuCAD of this device ([`crate::cad`], PR 6.10) |
//! | `POST /stop` | ends the server, unless a call is at work (PR 6.9) |
//!
//! Who may call. The server listens at `127.0.0.1` or `::1` and nowhere else. A request has
//! the token of the server ([`crate::token`]). A page of a browser may reach this device too,
//! so a request with the `Origin` of another place, or for another `Host`, is refused before
//! anything else, and no answer lets a page read it (there are no headers of CORS). Whoever
//! calls is the agent. The page of the server itself has a key that makes no call: it shows,
//! links SikkatuCAD, and chooses and deletes a house for the user.
//!
//! Long calls. A call runs by itself ([`crate::jobs`]; the changes one after another, the
//! reads beside them), and the connection only waits for it: `?wait=SECONDS` (at most
//! [`WAIT_MAX`]) answers 202 with the name of the job when the call is not over by then,
//! `?async=1` does so at once; `GET /jobs/JOB` waits the same way. So a client whose own time
//! is short loses no reply. One whose answer was lost sends the call again with the same
//! `Idempotency-Key`, or looks at `GET /jobs` and in the journal
//! (`data/skills/call-protocol.md`).
//!
//! A model of the client. A call with `?lends=MODEL` is answered by the model of its client
//! where the project has none ([`crate::lent`]): `take=N` says how many questions it takes at a
//! time, `sees=1` that it reads pictures, `tokens=N` how much it writes at most. With `take` the
//! answer to `GET /jobs/JOB` has the questions too, but for those in `have=1,2`.
//!
//! Limits ([`crate::Limits`]). So many connections at a time, each with one request; the next
//! one waits to be let in. A request that is not whole in its time is refused, and so is a
//! body that is too long, before it is read.
//!
//! The statuses 408 and 503 are never sent: some clients (OkHttp, which Operit calls through)
//! then send the same call once more by themselves.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Map, Value};
use sikkatu_ops::solid;
use sikkatu_ops::util::failpoint;
use sikkatu_ops::{
    deleted, dispatch_with, lock, project_dir, sha256_hex, skills, staging, utc_now, Call,
    CallCode, CallError, Channel, SCHEMA_VERSION,
};

use crate::calls::{Calls, Settings};
use crate::jobs::Waited;
use crate::lent::{Lends, Said, Taking};
use crate::mcp::tools::{self, Tool};
use crate::mcp::{Client, Headers, Mcp};
use crate::token::Token;
use crate::wire::{unescape, word, Answer, Conn, Head};
use crate::{cad, multipart, packs, view};

/// Where the server listens when it is not told.
pub const ADDRESS: &str = "127.0.0.1:8790";

/// The longest a request waits for a call when it says how long.
pub const WAIT_MAX: Duration = Duration::from_secs(60);

/// The longest body of a call, bytes.
const CALL_MAX: u64 = 1024 * 1024;

/// How long a client of MCP waits to hear that there is no stream of the server for it
/// (`GET /mcp`). The client in Operit 1.12.2 breaks down over an answer that comes before it
/// is ready for one, and Operit with it.
const NO_STREAM_AFTER: Duration = Duration::from_secs(1);

/// What a form may add to the file in it, bytes.
const FORM_MAX: u64 = 64 * 1024;

/// The longest key of a call, in characters; the name of a model is no longer either.
const KEY_MAX: usize = 255;

/// The most questions a client takes at a time.
const TAKE_MAX: u64 = 16;

/// How many connections are served now.
struct Slots {
    free: Mutex<usize>,
    changed: Condvar,
}

/// The place of one connection; dropped, it is free again.
struct Slot(Arc<Shared>);

impl Slot {
    fn take(shared: &Arc<Shared>) -> Slot {
        let slots = &shared.slots;
        let mut free = slots.free.lock().unwrap_or_else(PoisonError::into_inner);
        while *free == 0 {
            free = slots
                .changed
                .wait(free)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *free -= 1;
        Slot(Arc::clone(shared))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let slots = &self.0.slots;
        *slots.free.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        slots.changed.notify_one();
    }
}

struct Shared {
    port: u16,
    token: Token,
    /// The key of the page.
    key: view::Key,
    calls: Arc<Calls>,
    mcp: Mcp,
    tools: BTreeMap<String, Tool>,
    /// What is said of the server to anybody: [`health`].
    health: String,
    slots: Slots,
    /// Held while a file comes in: one at a time is in memory.
    file: Mutex<()>,
}

/// A server that listens and takes no request yet.
pub struct Server {
    listener: TcpListener,
    address: SocketAddr,
    shared: Arc<Shared>,
}

fn refused(reason: &str, params: &[(&str, String)]) -> CallError {
    CallError::with_reason(CallCode::BadRequest, reason, params)
}

impl Server {
    /// Listens at `address`: `127.0.0.1:PORT` or `[::1]:PORT`, any other is refused. The
    /// directory of projects must be there and let files be locked.
    pub fn bind(address: &str, token: Token, settings: Settings) -> Result<Server, CallError> {
        let here = |a: &SocketAddr| a.ip() == Ipv4Addr::LOCALHOST || a.ip() == Ipv6Addr::LOCALHOST;
        let at = address
            .parse::<SocketAddr>()
            .ok()
            .filter(here)
            .ok_or_else(|| refused("serve-address", &[("address", address.to_string())]))?;
        let calls = Arc::new(Calls::open(settings)?);
        let listening = TcpListener::bind(at).and_then(|l| Ok((l.local_addr()?, l)));
        let (address, listener) = listening.map_err(|e| match e.kind() {
            ErrorKind::AddrInUse => refused("serve-taken", &[("port", at.port().to_string())]),
            _ => {
                let params = [("address", at.to_string()), ("detail", e.to_string())];
                refused("serve-bind", &params)
            }
        })?;
        let slots = Slots {
            free: Mutex::new(calls.settings.limits.connections),
            changed: Condvar::new(),
        };
        let key = view::Key::new()
            .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
        let (_, tools) = tools::operations(calls.settings.registry);
        Ok(Server {
            listener,
            address,
            shared: Arc::new(Shared {
                port: address.port(),
                token,
                key,
                health: health(&calls),
                mcp: Mcp::new(Arc::clone(&calls)),
                tools,
                calls,
                slots,
                file: Mutex::new(()),
            }),
        })
    }

    /// The address a client is given.
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Serves until the program ends.
    pub fn run(self) -> ! {
        if self.shared.calls.settings.cad.is_some() {
            let calls = Arc::clone(&self.shared.calls);
            // Without it nothing is sent but what is asked for.
            let _ = thread::Builder::new()
                .name("cad".into())
                .spawn(move || cad::keep(&calls));
        }
        loop {
            // The place first: a connection there is none for stays with the system.
            let slot = Slot::take(&self.shared);
            let begun = self.listener.accept().and_then(|(stream, _)| {
                let shared = Arc::clone(&self.shared);
                thread::Builder::new().name("http".into()).spawn(move || {
                    let _slot = slot;
                    serve(&shared, stream);
                })
            });
            if begun.is_err() {
                // Out of files or threads: some will be free in a moment.
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

// ---------------------------------------------------------------- one request

/// What the log says of a request besides its status.
#[derive(Default)]
struct Note {
    method: String,
    path: String,
    op: String,
    project: String,
    /// Nobody is to be answered.
    silent: bool,
    /// With this answer the server ends.
    last: bool,
}

fn serve(s: &Arc<Shared>, stream: TcpStream) {
    let began = Instant::now();
    let within = s.calls.settings.limits.request;
    let mut conn = Conn::new(stream);
    let mut note = Note::default();
    let answer = match conn.head(within) {
        Ok(None) => return,
        Ok(Some(head)) => route(s, &mut conn, &head, &mut note).unwrap_or_else(|refusal| refusal),
        Err(refusal) => refusal,
    };
    let body = note.method != "HEAD";
    let sent = !note.silent
        && conn
            .send(&answer, body, longer(within, answer.len()))
            .is_ok();
    // A page looks all the time: only what went wrong with it is told, and what it did.
    let looks = note.method == "GET" && note.path.starts_with("/view");
    if !(sent && answer.status == 200 && looks) {
        (s.calls.settings.log)(&format!(
            "{} {} {} {} {} {} {} ms",
            utc_now().as_str(),
            word(&note.method),
            word(&note.path),
            word(&note.op),
            word(&note.project),
            if sent {
                answer.status.to_string()
            } else {
                "-".into()
            },
            began.elapsed().as_millis(),
        ));
    }
    if note.last {
        (s.calls.settings.leave)();
    }
}

/// The time `within` for something of `bytes` bytes: a second more for every MiB.
fn longer(within: Duration, bytes: u64) -> Duration {
    within + Duration::from_secs(bytes >> 20)
}

/// The answer to a request, or its refusal.
fn route(s: &Arc<Shared>, conn: &mut Conn, head: &Head, note: &mut Note) -> Result<Answer, Answer> {
    note.method.clone_from(&head.method);
    from_a_program(head, s.port)?;
    if s.token.is_in(head.target.as_bytes()) {
        return Err(Answer::refuse(400, "http-token-place", &[]));
    }
    let (path, query) = head.target.split_once('?').unwrap_or((&head.target, ""));
    note.path = path.to_string();
    let mut query = Query::parse(path, query)?;
    let names = names_of(path)?;
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    // What a method does not change, `HEAD` asks of it without the body.
    let method = match head.method.as_str() {
        "HEAD" => "GET",
        m => m,
    };
    let only = |allow: &'static str| {
        if allow.split(", ").any(|m| m == method) {
            return Ok(());
        }
        let params = [("path", path.to_string()), ("allow", allow.to_string())];
        Err(Answer::refuse(405, "http-method", &params).with("Allow", allow))
    };
    if names == ["health"] {
        only("GET")?;
        query.end()?;
        return Ok(Answer::json(200, s.health.as_str()));
    }
    if let ["view", ..] = names.as_slice() {
        only(match names.as_slice() {
            ["view", "house", _] => "GET, POST, DELETE",
            ["view", "deleted", _] => "POST",
            ["view", "pack", _, _] => "GET, POST",
            _ => "GET",
        })?;
        let tag = if names.last() == Some(&"texts") {
            query.take("lang")
        } else {
            None
        };
        if let Some(open) = view::open_to_all(&names, tag.as_deref()) {
            query.end()?;
            return Ok(open);
        }
    }
    let by_token = Cell::new(false);
    let opens = |given: &str| {
        by_token.set(s.token.is(given));
        by_token.get() || (view::opens(method, &names) && s.key.is(given))
    };
    has_the_right(head, opens)?;
    // A body in chunks is refused on every path: nobody is to take it for an empty one.
    head.length()?;
    match names.as_slice() {
        ["ops"] => {
            only("GET")?;
            query.end()?;
            Ok(ask(s, "ops.catalog", note))
        }
        ["projects"] => {
            only("GET")?;
            query.end()?;
            Ok(ask(s, "project.list", note))
        }
        ["call"] => {
            only("POST")?;
            call(s, conn, head, None, query, note)
        }
        ["tools"] => {
            only("GET")?;
            query.end()?;
            let (all, _) = tools::operations(s.calls.settings.registry);
            Ok(Answer::json(200, json!({ "tools": all }).to_string()))
        }
        ["tools", name] => {
            only("POST")?;
            let tool = s.tools.get(*name).ok_or_else(|| {
                let e = CallError::new(CallCode::UnknownOp, &[("op", (*name).to_string())]);
                Answer::error(404, e)
            })?;
            call(s, conn, head, Some(tool), query, note)
        }
        ["view", "key"] => {
            query.end()?;
            Ok(s.key.told())
        }
        ["view", "houses"] => {
            query.end()?;
            let deleted = json!(deleted::deleted(&s.calls.settings.projects));
            Ok(ask(s, "project.list", note).and("deleted", &deleted.to_string()))
        }
        ["view", what @ ("house" | "deleted"), project] if method != "GET" => {
            // Whoever has the token is the agent, and the user is at the page.
            if by_token.get() {
                return Err(no_right());
            }
            query.end()?;
            note.project = (*project).to_string();
            match (*what, method) {
                ("deleted", _) => view::bring_back(&s.calls, project),
                (_, "DELETE") => view::delete(&s.calls, project),
                _ => view::choose(&s.calls, project),
            }
        }
        ["view", "pack", project, pack] => {
            // What is right in it only the user says.
            if method != "GET" && by_token.get() {
                return Err(no_right());
            }
            query.end()?;
            note.project = (*project).to_string();
            if method == "GET" {
                return packs::one(&s.calls, project, pack)?.ok_or_else(|| no_path(path));
            }
            let said = call_of(s, conn, head)?;
            packs::said(&s.calls, project, pack, &said)
        }
        ["view", "page", project, pack, doc, number] => {
            query.end()?;
            note.project = (*project).to_string();
            packs::page(&s.calls, project, [pack, doc, number])?.ok_or_else(|| no_path(path))
        }
        ["view", "house", project @ ..] if project.len() < 2 => {
            let (since, wait) = (query.take("since"), query.wait()?);
            query.end()?;
            let project = project.first().copied();
            note.project = project.unwrap_or("").to_string();
            let until = Instant::now() + wait.unwrap_or_default();
            let left = || conn.is_left();
            view::house(&s.calls, project, since.as_deref(), until, left)
        }
        ["view", "picture", project, rest @ ..] => {
            query.end()?;
            note.project = (*project).to_string();
            view::picture(&s.calls, project, rest)?.ok_or_else(|| no_path(path))
        }
        ["view", "sheet", project, rest @ ..] => {
            query.end()?;
            note.project = (*project).to_string();
            view::sheet(&s.calls, project, &rest.join("/"))?.ok_or_else(|| no_path(path))
        }
        ["view", what @ ("solid" | "touch"), project] => {
            note.project = (*project).to_string();
            let asked =
                view::asked(|name| query.take(name)).map_err(|given| query.wrong(&given))?;
            let at = query.take("at").and_then(|t| view::numbers::<2>(&t));
            query.end()?;
            match (*what, at) {
                ("touch", Some([x, y])) => view::touch(&s.calls, project, &asked, (x, y)),
                _ => view::solid(&s.calls, project, &asked),
            }
        }
        ["cad"] => {
            only("GET, PUT, DELETE")?;
            query.end()?;
            match method {
                "PUT" => cad::link(&s.calls, &body_of(s, conn, head, CALL_MAX)?),
                "DELETE" => cad::unlink(&s.calls),
                _ => Ok(cad::state(&s.calls)),
            }
        }
        ["cad", "show", project] => {
            only("POST")?;
            let wait = query.wait()?.unwrap_or(Duration::ZERO);
            query.end()?;
            note.project = (*project).to_string();
            let root = view::root_of(&s.calls, project)?;
            let body = call_of(s, conn, head)?;
            let given = if body.is_empty() { b"{}" } else { &body[..] };
            let given = serde_json::from_slice(given)
                .map_err(|_| Answer::refuse(400, "call-not-json", &[]))?;
            // They are the arguments of the tool, and read as leniently.
            let tool = s.tools.get("out_publish").ok_or_else(|| no_path(path))?;
            cad::show(
                &s.calls,
                &root,
                tool.call(given)?.args,
                Instant::now() + wait,
            )
        }
        ["stop"] => {
            only("POST")?;
            query.end()?;
            if let Some(op) = s.calls.jobs.one_at_work() {
                let params = [("op", op.to_string())];
                return Err(Answer::refuse(409, "serve-busy", &params));
            }
            note.last = true;
            s.calls.solids.clear();
            s.calls.leaves.clear();
            Ok(Answer::json(200, json!({"ok": true}).to_string()))
        }
        ["mcp"] => {
            if method == "GET" {
                thread::sleep(NO_STREAM_AFTER);
            }
            only("POST")?;
            query.end()?;
            mcp(s, conn, head, note)
        }
        ["jobs"] => {
            only("GET")?;
            query.end()?;
            Ok(Answer::json(200, s.calls.jobs.list()))
        }
        ["jobs", job] => {
            only("GET, DELETE")?;
            let taking = query.taking()?;
            // What a call asks a model may be a whole report: nothing for a page.
            if taking.is_some() && !by_token.get() {
                return Err(no_right());
            }
            one_job(s, conn, job, method == "DELETE", taking, query, note)
        }
        ["jobs", job, "answers", question] => {
            only("POST")?;
            query.end()?;
            let n = s.calls.jobs.number(job).ok_or_else(|| no_job(job))?;
            let said: Said = serde_json::from_slice(&call_of(s, conn, head)?)
                .map_err(|_| Answer::refuse(400, "job-answer", &[]))?;
            let question = question.parse().unwrap_or(0);
            match s.calls.jobs.answer(n, question, said) {
                true => Ok(Answer::json(200, json!({"ok": true}).to_string())),
                false => Err(no_path(path)),
            }
        }
        ["blobs"] => {
            only("POST")?;
            blob(s, conn, head, query)
        }
        ["files", project, rest @ ..] => {
            only("GET")?;
            query.end()?;
            note.project = (*project).to_string();
            file(s, head, path, project, rest)
        }
        ["skills"] => {
            only("GET")?;
            query.end()?;
            let all: Vec<_> = skills::skills()
                .iter()
                .map(|k| json!({"name": k.name, "when": k.when}))
                .collect();
            Ok(Answer::json(200, json!({ "skills": all }).to_string()))
        }
        ["skills", name] => {
            only("GET")?;
            query.end()?;
            let found = skills::skills().iter().find(|k| k.name == *name);
            let text = found.map(|k| k.body.clone()).ok_or_else(|| {
                Answer::refuse(404, "skill-unknown", &[("name", (*name).to_string())])
            })?;
            Ok(Answer::new(200, "text/markdown; charset=utf-8", text))
        }
        _ => Err(no_path(path)),
    }
}

fn no_path(path: &str) -> Answer {
    Answer::refuse(404, "http-path", &[("path", path.to_string())])
}

/// Refuses what a page of a browser sends: a page names in `Origin` where it came from, and
/// none comes from here; one that made its own name mean this device (DNS rebinding) comes
/// with that name in `Host`.
fn from_a_program(head: &Head, port: u16) -> Result<(), Answer> {
    let here = |host: &str| {
        let (name, given) = match host.rsplit_once(':') {
            Some((name, port)) if !port.ends_with(']') => (name, port.parse().ok()),
            _ => (host, Some(80)),
        };
        let ours = ["127.0.0.1", "localhost", "[::1]"];
        given == Some(port) && ours.iter().any(|o| name.eq_ignore_ascii_case(o))
    };
    if let Some(origin) = head.one("origin")? {
        if !origin.strip_prefix("http://").is_some_and(here) {
            return Err(Answer::refuse(403, "http-origin", &[]));
        }
    }
    match head.one("host")? {
        Some(host) if here(host) => Ok(()),
        Some(_) => Err(Answer::refuse(403, "http-host", &[])),
        None => Err(Answer::refuse(400, "http-host", &[])),
    }
}

/// Refuses a request whose token does not open what it asks for, as `opens` says.
fn has_the_right(head: &Head, opens: impl Fn(&str) -> bool) -> Result<(), Answer> {
    let given = head.one("authorization")?.and_then(|v| {
        let (scheme, given) = v.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then(|| given.trim())
    });
    if given.is_some_and(opens) {
        return Ok(());
    }
    Err(no_right())
}

fn no_right() -> Answer {
    let e = CallError::new(CallCode::Unauthorized, &[]);
    Answer::from(e).with("WWW-Authenticate", "Bearer")
}

// ---------------------------------------------------------------- the path and the query

/// The names of a path, each read by itself: an escaped `/` does not part it.
fn names_of(path: &str) -> Result<Vec<String>, Answer> {
    path.strip_prefix('/')
        .ok_or_else(|| no_path(path))?
        .split('/')
        .map(|n| unescape(n).ok_or_else(|| no_path(path)))
        .collect()
}

/// What stands after the question mark. A path takes what it knows, and what is left is
/// refused: a misspelt `async` would keep the client waiting without a word.
struct Query<'a> {
    path: &'a str,
    given: Vec<(String, String)>,
}

impl Query<'_> {
    fn parse<'a>(path: &'a str, text: &str) -> Result<Query<'a>, Answer> {
        let read = |t: &str| unescape(&t.replace('+', " "));
        let mut query = Query {
            path,
            given: Vec::new(),
        };
        for pair in text.split('&').filter(|p| !p.is_empty()) {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let (Some(name), Some(value)) = (read(name), read(value)) else {
                return Err(query.wrong(pair));
            };
            query.given.push((name, value));
        }
        Ok(query)
    }

    fn wrong(&self, given: &str) -> Answer {
        let params = [
            ("path", self.path.to_string()),
            ("given", given.to_string()),
        ];
        Answer::refuse(400, "http-query", &params)
    }

    fn take(&mut self, name: &str) -> Option<String> {
        let at = self.given.iter().position(|(n, _)| n == name)?;
        Some(self.given.remove(at).1)
    }

    /// The number `name`, when it is given.
    fn number(&mut self, name: &str) -> Result<Option<u64>, Answer> {
        let Some(text) = self.take(name) else {
            return Ok(None);
        };
        let digits = Some(&text).filter(|t| t.bytes().all(|b| b.is_ascii_digit()));
        match digits.and_then(|t| t.parse().ok()) {
            Some(n) => Ok(Some(n)),
            None => Err(self.wrong(&format!("{name}={text}"))),
        }
    }

    /// Whether `name` is given and means yes.
    fn yes(&mut self, name: &str) -> Result<bool, Answer> {
        match self.take(name).as_deref() {
            Some("1" | "true") => Ok(true),
            None | Some("0" | "false") => Ok(false),
            Some(other) => Err(self.wrong(&format!("{name}={other}"))),
        }
    }

    /// How long to wait for a call (`wait`, in seconds), when that is said.
    fn wait(&mut self) -> Result<Option<Duration>, Answer> {
        let seconds = self.number("wait")?;
        Ok(seconds.map(|n| Duration::from_secs(n).min(WAIT_MAX)))
    }

    /// How many questions of a call the client takes at a time (`take`), and which it has
    /// (`have`), when it takes any.
    fn taking(&mut self) -> Result<Option<Taking>, Answer> {
        let (take, have) = (self.number("take")?, self.take("have").unwrap_or_default());
        let numbers = have.split(',').filter(|n| !n.is_empty());
        let numbers: Result<Vec<u32>, _> = numbers.map(str::parse).collect();
        let have = numbers.map_err(|_| self.wrong(&format!("have={have}")))?;
        Ok(take.map(|n| Taking {
            take: n.min(TAKE_MAX) as usize,
            have,
        }))
    }

    /// The model the client lends for a call, when it does.
    fn lends(&mut self) -> Result<Option<Lends>, Answer> {
        let (model, sees) = (self.take("lends"), self.yes("sees")?);
        let tokens = self.number("tokens")?.filter(|n| *n > 0);
        let taking = self.taking()?;
        let model = model.filter(|m| !m.trim().is_empty());
        Ok(model.map(|m| Lends {
            model: m.trim().chars().take(KEY_MAX).collect(),
            sees,
            tokens: tokens.map(|n| n.min(u32::MAX.into()) as u32),
            taking: taking.filter(|t| t.take > 0).unwrap_or(Taking {
                take: 1,
                have: Vec::new(),
            }),
        }))
    }

    fn end(self) -> Result<(), Answer> {
        match self.given.first() {
            None => Ok(()),
            Some((name, _)) => Err(self.wrong(name)),
        }
    }
}

// ---------------------------------------------------------------- calls

/// What the server is. `tools` is of the operations it offers: a program made for others, a
/// package of Operit for one, finds out before it calls. `package` is what the package that
/// started it calls the program, `run` is another one after a start; `lends` says that it takes
/// answers from a model of its client, `prints` that it puts drawings on paper.
fn health(calls: &Calls) -> String {
    json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "schema_version": SCHEMA_VERSION,
        "tools": tools::mark(calls.settings.registry),
        "package": calls.settings.package,
        "run": calls.jobs.run(),
        "lends": true,
        "prints": solid::can(),
    })
    .to_string()
}

/// The reply of a short read without arguments.
fn ask(s: &Shared, op: &str, note: &mut Note) -> Answer {
    note.op = op.to_string();
    let env = s.calls.env(Channel::Http);
    let reply = dispatch_with(s.calls.settings.registry, &Call::new(op), &env);
    Answer::json(reply.http_status(), reply.to_json())
}

/// The body of a request, at most `max` bytes of it: a longer one is refused unread.
fn body_of(s: &Shared, conn: &mut Conn, head: &Head, max: u64) -> Result<Vec<u8>, Answer> {
    let length = head
        .length()?
        .ok_or_else(|| Answer::refuse(400, "http-length", &[]))?;
    if length > max {
        return Err(too_large(max));
    }
    let within = longer(s.calls.settings.limits.request, length);
    conn.body(head, length as usize, within)
}

fn too_large(max: u64) -> Answer {
    let limit = (max >> 20).to_string();
    CallError::new(CallCode::BodyTooLarge, &[("limit", limit)]).into()
}

/// The key a client gave its call.
fn key_of(head: &Head) -> Result<Option<String>, Answer> {
    let Some(key) = head.one("idempotency-key")? else {
        return Ok(None);
    };
    let fits = (1..=KEY_MAX).contains(&key.len()) && key.bytes().all(|b| (0x20..0x7f).contains(&b));
    if fits {
        Ok(Some(key.to_string()))
    } else {
        let n = KEY_MAX.to_string();
        Err(Answer::refuse(400, "request-key-invalid", &[("n", n)]))
    }
}

/// `POST /call`, and `POST /tools/NAME` for the call of `tool`.
fn call(
    s: &Arc<Shared>,
    conn: &mut Conn,
    head: &Head,
    tool: Option<&Tool>,
    mut query: Query,
    note: &mut Note,
) -> Result<Answer, Answer> {
    let lends = query.lends()?;
    let taking = lends.as_ref().map(|l| Taking {
        take: l.taking.take,
        have: Vec::new(),
    });
    let wait = match (query.yes("async")?, query.wait()?) {
        (true, _) => Some(Duration::ZERO),
        (false, wait) => wait,
    };
    query.end()?;
    let key = key_of(head)?;
    let body = call_of(s, conn, head)?;
    let not_json = || Answer::refuse(400, "call-not-json", &[]);
    let call = match tool {
        None => Call::parse(std::str::from_utf8(&body).map_err(|_| not_json())?)?,
        Some(tool) => {
            let args: Map<String, Value> = serde_json::from_slice(&body).map_err(|_| not_json())?;
            tool.call(args)?
        }
    };
    let about = s.calls.about(&call);
    (note.op, note.project) = (about.op, about.project);
    // The same key is for the same request: the same body for the same tool.
    let mut request = tool.map_or("", |t| t.op).as_bytes().to_vec();
    request.extend_from_slice(&body);
    let key = key.map(|k| (k, sha256_hex(&request)));
    let begun = s
        .calls
        .begin(call, Channel::Http, key, lends)
        .map_err(|e| {
            let (status, e) = e.into_error();
            Answer::error(status, e)
        })?;
    let until = wait.map(|w| Instant::now() + w);
    let jobs = &s.calls.jobs;
    let waited = jobs.wait(begun.n, until, taking.as_ref(), || conn.is_left());
    let Waited::Reply(status, json) = waited else {
        return state_of(s, begun.n, &waited, taking.as_ref(), 202, note);
    };
    // A test loses the reply of a change to the request that began it.
    note.silent = begun.changes && begun.now && failpoint("drop-reply");
    jobs.told(begun.n);
    Ok(Answer::json(status, json.as_bytes()))
}

/// The body of a request that makes a call.
fn call_of(s: &Shared, conn: &mut Conn, head: &Head) -> Result<Vec<u8>, Answer> {
    let body = body_of(s, conn, head, CALL_MAX)?;
    if s.token.is_in(&body) {
        return Err(Answer::refuse(400, "http-token-place", &[]));
    }
    Ok(body)
}

/// How the call `n` stands, for a client that has no reply to it from here; one that is `taking`
/// its questions gets them.
fn state_of(
    s: &Shared,
    n: u64,
    waited: &Waited,
    taking: Option<&Taking>,
    status: u16,
    note: &mut Note,
) -> Result<Answer, Answer> {
    note.silent = matches!(waited, Waited::Left);
    let text = s.calls.jobs.describe(n, taking);
    text.map(|t| Answer::json(status, t))
        .ok_or_else(|| no_job(&s.calls.jobs.name(n)))
}

fn no_job(name: &str) -> Answer {
    Answer::refuse(404, "job-unknown", &[("job", name.to_string())])
}

/// `GET /jobs/JOB` and `DELETE /jobs/JOB`.
fn one_job(
    s: &Shared,
    conn: &Conn,
    name: &str,
    stop: bool,
    taking: Option<Taking>,
    mut query: Query,
    note: &mut Note,
) -> Result<Answer, Answer> {
    let wait = query.wait()?.unwrap_or(Duration::ZERO);
    query.end()?;
    let n = s.calls.jobs.number(name).ok_or_else(|| no_job(name))?;
    if stop {
        s.calls.jobs.stop(n);
    }
    let until = Instant::now() + wait;
    let jobs = &s.calls.jobs;
    let waited = jobs.wait(n, Some(until), taking.as_ref(), || conn.is_left());
    state_of(s, n, &waited, taking.as_ref(), 200, note)
}

// ---------------------------------------------------------------- MCP

/// A client of MCP that waits for the answer to its request.
struct Waiting<'a> {
    conn: &'a mut Conn,
    /// Whether it takes an answer in events.
    events: bool,
    within: Duration,
}

impl Client for Waiting<'_> {
    fn tell(&mut self, notice: &str) {
        if self.events {
            let _ = self.conn.event(notice, self.within);
        }
    }

    fn is_left(&self) -> bool {
        self.conn.is_left()
    }
}

/// `POST /mcp`.
fn mcp(s: &Shared, conn: &mut Conn, head: &Head, note: &mut Note) -> Result<Answer, Answer> {
    let body = call_of(s, conn, head)?;
    let headers = Headers {
        version: head.one("mcp-protocol-version")?,
        method: head.one("mcp-method")?,
        name: head.one("mcp-name")?,
    };
    let message = s.mcp.read(&body, Some(&headers));
    let mut client = Waiting {
        conn,
        events: head.mentions("accept", "text/event-stream"),
        within: s.calls.settings.limits.request,
    };
    let answered = s.mcp.answer(&message, &mut client);
    (note.op, note.project) = (answered.about.op, answered.about.project);
    note.silent = answered.changes && failpoint("drop-reply");
    Ok(match answered.text {
        Some(text) => Answer::json(answered.status, text),
        None => Answer::new(answered.status, "", ""),
    })
}

// ---------------------------------------------------------------- files

/// `POST /blobs`.
fn blob(s: &Shared, conn: &mut Conn, head: &Head, mut query: Query) -> Result<Answer, Answer> {
    let given = query.take("name");
    query.end()?;
    let kind = head.one("content-type")?.unwrap_or("");
    let form = multipart::is_form(kind);
    let max = staging::STAGED_MAX;
    let _alone = s.file.lock().unwrap_or_else(PoisonError::into_inner);
    let body = body_of(s, conn, head, if form { max + FORM_MAX } else { max })?;
    let (name, bytes) = if form {
        let sent =
            multipart::file_of(kind, &body).ok_or_else(|| Answer::refuse(400, "blob-form", &[]))?;
        (given.or(Some(sent.name)), sent.bytes)
    } else {
        (given, body.as_slice())
    };
    if bytes.is_empty() {
        return Err(Answer::refuse(400, "blob-empty", &[]));
    }
    if bytes.len() as u64 > max {
        return Err(too_large(max));
    }
    let projects = &s.calls.settings.projects;
    staging::sweep(projects, SystemTime::now());
    let sha = staging::put(projects, bytes)
        .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
    let mut v = json!({"blob": sha, "size": bytes.len()});
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        v["name"] = name.into();
    }
    // What was fetched from the internet may be a page about the document (PR 8.3). Something may
    // stand before the mark.
    if bytes[..bytes.len().min(1024)]
        .windows(5)
        .any(|w| w == b"%PDF-")
    {
        v["pdf"] = true.into();
    }
    Ok(Answer::json(200, v.to_string()))
}

/// What is given out besides `out/`: the sketch and the plot as the program understood them.
const READBACK: [[&str; 2]; 2] = [
    ["inputs", "sketch.readback.dxf"],
    ["inputs", "plot.readback.dxf"],
];

/// Whether the file with these names in a project is given out: a drawing of the frame of the roof
/// is there before the release has it.
fn is_served(names: &[&str]) -> bool {
    match names {
        ["out", _, ..] | ["print", _] => true,
        ["runs", run, name] => run.starts_with("roof-") && name.ends_with(".dxf"),
        _ => READBACK.iter().any(|r| names == r),
    }
}

/// `GET /files/PROJECT/PATH`, where `names` are the names of the path in the project.
fn file(
    s: &Shared,
    head: &Head,
    path: &str,
    project: &str,
    names: &[&str],
) -> Result<Answer, Answer> {
    let odd = |n: &&str| matches!(*n, "" | "." | "..") || n.contains(['/', '\\', '\0']);
    if names.iter().any(odd) {
        return Err(Answer::refuse(400, "served-path", &[]));
    }
    let root = project_dir(&s.calls.settings.projects, project)?;
    if !is_served(names) {
        return Err(Answer::refuse(403, "file-not-served", &[]));
    }
    if !lock::is_project(&root) {
        let project = [("project", project.to_string())];
        return Err(CallError::new(CallCode::ProjectNotFound, &project).into());
    }
    let bytes = match names {
        // It is no file: it is printed for whoever asks.
        ["print", name] if solid::can() => {
            let of = name.strip_suffix(".pdf").ok_or_else(|| no_path(path))?;
            let number = Some(of).filter(|n| *n != "drawings");
            s.calls.solids.print(&root, number)?
        }
        _ => {
            // The file is where its path says and nowhere else: a link leads out of no project.
            let inside: PathBuf = names.iter().collect();
            let real = |p: &Path| fs::canonicalize(p).ok();
            real(&root)
                .zip(real(&root.join(&inside)))
                .filter(|(root, file)| root.join(&inside) == *file && file.is_file())
                .and_then(|(_, file)| fs::read(file).ok())
        }
    };
    let bytes = bytes.ok_or_else(|| no_path(path))?;
    let tag = format!("\"{}\"", sha256_hex(&bytes).as_str());
    let had = head.one("if-none-match")?.unwrap_or("");
    let same = had
        .split(',')
        .any(|t| matches!(t.trim().trim_start_matches("W/"), t if t == tag || t == "*"));
    let kind = kind_of(names.last().unwrap_or(&""));
    let answer = if same {
        Answer::new(304, kind, "")
    } else {
        Answer::new(200, kind, bytes)
    };
    Ok(answer.with("ETag", tag))
}

/// The kind of a file by its name. The files of drawings and models are text, and are to be
/// read as such.
fn kind_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some("json") => "application/json; charset=utf-8",
        Some("kml") => "application/vnd.google-earth.kml+xml",
        Some("dxf" | "ifc" | "csv" | "abs" | "md" | "txt") => "text/plain; charset=utf-8",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}
