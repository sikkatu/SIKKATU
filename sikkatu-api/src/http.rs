// SPDX-License-Identifier: AGPL-3.0-or-later
//! The HTTP server (PR 6.7), for the programs of this device: the package of Operit, scripts,
//! other agents.
//!
//! | Method and path | What it does |
//! | --- | --- |
//! | `GET /health` | the version of the program and of the model; the only one without a token |
//! | `GET /ops` | the reply of `ops.catalog` |
//! | `GET /projects` | the reply of `project.list` |
//! | `POST /call` | makes the call of the body ([`Call`]); its reply, with the status of its code |
//! | `GET /jobs` | the calls at work and those done lately |
//! | `GET /jobs/JOB` | how the call goes: `running`, or `done` with its reply |
//! | `DELETE /jobs/JOB` | asks the call to stop |
//! | `POST /blobs` | takes a file for a call that will name it: bare bytes, or a form with one file |
//! | `GET /files/PROJECT/PATH` | a file of `out/`, or `inputs/sketch.readback.dxf` |
//! | `GET /skills`, `GET /skills/NAME` | the rules an agent works by |
//!
//! Who may call. The server listens at `127.0.0.1` or `::1` and nowhere else. A request has
//! the token of the server ([`crate::token`]). A page of a browser may reach this device too,
//! so a request with `Origin`, or for another `Host`, is refused before anything else, and no
//! answer lets a page read it (there are no headers of CORS). Whoever calls is the agent.
//!
//! Long calls. A call runs by itself ([`crate::jobs`]; the changes one after another, the
//! reads beside them), and the connection only waits for it: `?wait=SECONDS` (at most
//! [`WAIT_MAX`]) answers 202 with the name of the job when the call is not over by then,
//! `?async=1` does so at once; `GET /jobs/JOB` waits the same way. So a client whose own time
//! is short loses no reply. One whose answer was lost sends the call again with the same
//! `Idempotency-Key`, or looks at `GET /jobs` and in the journal
//! (`data/skills/call-protocol.md`).
//!
//! Limits ([`Limits`]). So many connections at a time, each with one request; the next one
//! waits to be let in. A request that is not whole in its time is refused, and so is a body
//! that is too long, before it is read.
//!
//! The statuses 408 and 503 are never sent: some clients (OkHttp, which Operit calls through)
//! then send the same call once more by themselves.

use std::fs;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use sikkatu_ops::trace::HTTP_SESSION;
use sikkatu_ops::util::failpoint;
use sikkatu_ops::{
    dispatch_with, lock, project_dir, sha256_hex, skills, staging, utc_now, Actor, Call, CallCode,
    CallError, Channel, Effect, Env, LlmMode, LlmUse, Registry, SCHEMA_VERSION,
};

use crate::jobs::{Asked, Jobs, Keep, Refused, Waited};
use crate::multipart;
use crate::token::Token;
use crate::wire::{Answer, Conn, Head};

/// Where the server listens when it is not told.
pub const ADDRESS: &str = "127.0.0.1:8790";

/// The longest a request waits for a call when it says how long.
pub const WAIT_MAX: Duration = Duration::from_secs(60);

/// The longest body of a call, bytes.
const CALL_MAX: u64 = 1024 * 1024;

/// What a form may add to the file in it, bytes.
const FORM_MAX: u64 = 64 * 1024;

/// The longest key of a call, in characters.
const KEY_MAX: usize = 255;

/// The limits of the server; the tests make them smaller.
#[derive(Clone, Debug)]
pub struct Limits {
    /// Connections at a time.
    pub connections: usize,
    /// How long a request may take to come, and an answer to go; a second more for every MiB
    /// of a body.
    pub request: Duration,
    /// Calls at work at a time, those that wait for their turn among them.
    pub calls: usize,
    /// How long a reply is kept for a client that comes back for it.
    pub kept_for: Duration,
    /// How much of them is kept, bytes.
    pub kept_bytes: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            connections: 8,
            request: Duration::from_secs(10),
            calls: 16,
            kept_for: Duration::from_secs(60 * 60),
            kept_bytes: 64 * 1024 * 1024,
        }
    }
}

/// What a server is started with.
pub struct Settings {
    /// The directory of projects: a call names a project by its directory there.
    pub projects: PathBuf,
    pub token: Token,
    /// The model of every call; else the settings of the project choose it.
    pub llm: Option<LlmMode>,
    pub limits: Limits,
    pub registry: &'static Registry,
    /// Takes a line about every request.
    pub log: Box<dyn Fn(&str) + Send + Sync>,
}

impl Settings {
    /// The settings with everything else as usual, and no log.
    pub fn new(projects: impl Into<PathBuf>, token: Token) -> Settings {
        Settings {
            projects: projects.into(),
            token,
            llm: None,
            limits: Limits::default(),
            registry: Registry::standard(),
            log: Box::new(|_| {}),
        }
    }
}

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
    settings: Settings,
    jobs: Arc<Jobs>,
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
    pub fn bind(address: &str, settings: Settings) -> Result<Server, CallError> {
        let here = |a: &SocketAddr| a.ip() == Ipv4Addr::LOCALHOST || a.ip() == Ipv6Addr::LOCALHOST;
        let at = address
            .parse::<SocketAddr>()
            .ok()
            .filter(here)
            .ok_or_else(|| refused("serve-address", &[("address", address.to_string())]))?;
        let projects = &settings.projects;
        if !projects.is_dir() {
            let dir = projects.display().to_string();
            return Err(refused("serve-projects-dir", &[("dir", dir)]));
        }
        lock::locks_work(projects)?;
        staging::sweep(projects, SystemTime::now());
        let listening = TcpListener::bind(at).and_then(|l| Ok((l.local_addr()?, l)));
        let (address, listener) = listening.map_err(|e| match e.kind() {
            ErrorKind::AddrInUse => refused("serve-taken", &[("port", at.port().to_string())]),
            _ => {
                let params = [("address", at.to_string()), ("detail", e.to_string())];
                refused("serve-bind", &params)
            }
        })?;
        let jobs = Jobs::new(Keep {
            at_work: settings.limits.calls,
            time: settings.limits.kept_for,
            bytes: settings.limits.kept_bytes,
        });
        let slots = Slots {
            free: Mutex::new(settings.limits.connections),
            changed: Condvar::new(),
        };
        Ok(Server {
            listener,
            address,
            shared: Arc::new(Shared {
                port: address.port(),
                settings,
                jobs: Arc::new(jobs),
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
}

fn serve(s: &Arc<Shared>, stream: TcpStream) {
    let began = Instant::now();
    let within = s.settings.limits.request;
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
    (s.settings.log)(&format!(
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

/// `text` as the log shows it: whatever a client wrote stays on one line and is not long.
fn word(text: &str) -> String {
    let shown = text.chars().take(200);
    let shown: String = shown
        .map(|c| if c.is_control() { '?' } else { c })
        .collect();
    if shown.is_empty() {
        "-".to_string()
    } else {
        shown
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
    if s.settings.token.is_in(head.target.as_bytes()) {
        return Err(Answer::refuse(400, "http-token-place", &[]));
    }
    let (path, query) = head.target.split_once('?').unwrap_or((&head.target, ""));
    note.path = path.to_string();
    let query = Query::parse(path, query)?;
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
        return Ok(health());
    }
    has_the_token(head, &s.settings.token)?;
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
            call(s, conn, head, query, note)
        }
        ["jobs"] => {
            only("GET")?;
            query.end()?;
            Ok(Answer::json(200, s.jobs.list()))
        }
        ["jobs", job] => {
            only("GET, DELETE")?;
            one_job(s, conn, job, method == "DELETE", query, note)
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

/// Refuses what a page of a browser sends: a page names itself in `Origin`; one that made its
/// own name mean this device (DNS rebinding) comes with that name in `Host`.
fn from_a_program(head: &Head, port: u16) -> Result<(), Answer> {
    if head.has("origin") {
        return Err(Answer::refuse(403, "http-origin", &[]));
    }
    let Some(host) = head.one("host")? else {
        return Err(Answer::refuse(400, "http-host", &[]));
    };
    let (name, given) = match host.rsplit_once(':') {
        Some((name, port)) if !port.ends_with(']') => (name, port.parse().ok()),
        _ => (host, Some(80)),
    };
    let ours = ["127.0.0.1", "localhost", "[::1]"];
    if given == Some(port) && ours.iter().any(|o| name.eq_ignore_ascii_case(o)) {
        Ok(())
    } else {
        Err(Answer::refuse(403, "http-host", &[]))
    }
}

fn has_the_token(head: &Head, token: &Token) -> Result<(), Answer> {
    let given = head.one("authorization")?.and_then(|v| {
        let (scheme, given) = v.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then(|| given.trim())
    });
    if given.is_some_and(|g| token.is(g)) {
        return Ok(());
    }
    let e = CallError::new(CallCode::Unauthorized, &[]);
    Err(Answer::from(e).with("WWW-Authenticate", "Bearer"))
}

// ---------------------------------------------------------------- the path and the query

/// `text` with its `%XX` read; none when they do not make a text.
fn unescape(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut digit = || (bytes.next()? as char).to_digit(16);
        out.push((digit()? * 16 + digit()?) as u8);
    }
    String::from_utf8(out).ok()
}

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

    /// How long to wait for a call (`wait`, in seconds), when that is said.
    fn wait(&mut self) -> Result<Option<Duration>, Answer> {
        let Some(text) = self.take("wait") else {
            return Ok(None);
        };
        let seconds: Option<u64> = Some(&text)
            .filter(|t| t.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|t| t.parse().ok());
        match seconds {
            Some(n) => Ok(Some(Duration::from_secs(n).min(WAIT_MAX))),
            None => Err(self.wrong(&format!("wait={text}"))),
        }
    }

    /// Whether a call is not to be waited for at all (`async`).
    fn at_once(&mut self) -> Result<bool, Answer> {
        match self.take("async").as_deref() {
            Some("1" | "true") => Ok(true),
            None | Some("0" | "false") => Ok(false),
            Some(other) => Err(self.wrong(&format!("async={other}"))),
        }
    }

    fn end(self) -> Result<(), Answer> {
        match self.given.first() {
            None => Ok(()),
            Some((name, _)) => Err(self.wrong(name)),
        }
    }
}

// ---------------------------------------------------------------- calls

fn health() -> Answer {
    let version = env!("CARGO_PKG_VERSION");
    let v = json!({"ok": true, "version": version, "schema_version": SCHEMA_VERSION});
    Answer::json(200, v.to_string())
}

/// The environment of every call that came here: the agent, whatever the request says.
fn env(s: &Shared) -> Env<'static> {
    let mut env = Env::new(Actor::Agent, Channel::Http);
    env.projects_dir = Some(s.settings.projects.clone());
    env.llm.clone_from(&s.settings.llm);
    env.trace = Some(HTTP_SESSION.to_string());
    env.suanpan = sikkatu_ops::second::installed();
    env
}

/// The reply of a short read without arguments.
fn ask(s: &Shared, op: &str, note: &mut Note) -> Answer {
    note.op = op.to_string();
    let reply = dispatch_with(s.settings.registry, &Call::new(op), &env(s));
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
    let within = longer(s.settings.limits.request, length);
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

/// `POST /call`.
fn call(
    s: &Arc<Shared>,
    conn: &mut Conn,
    head: &Head,
    mut query: Query,
    note: &mut Note,
) -> Result<Answer, Answer> {
    let wait = match (query.at_once()?, query.wait()?) {
        (true, _) => Some(Duration::ZERO),
        (false, wait) => wait,
    };
    query.end()?;
    let key = key_of(head)?;
    let body = body_of(s, conn, head, CALL_MAX)?;
    if s.settings.token.is_in(&body) {
        return Err(Answer::refuse(400, "http-token-place", &[]));
    }
    let text = std::str::from_utf8(&body).map_err(|_| Answer::refuse(400, "call-not-json", &[]))?;
    let call = Call::parse(text)?;
    let known = s.settings.registry.get(&call.op);
    let named = call.project.clone().unwrap_or_default();
    let named = Some(named).filter(|n| project_dir(&s.settings.projects, n).is_ok());
    // What only reads can simply be asked again, unless the client means to come back.
    let changes = known.is_some_and(|o| o.effect.possible() != [Effect::Read]);
    let asked = Asked {
        op: known.map_or("?", |o| o.name),
        project: named,
        again: changes || key.is_some(),
        in_turn: changes && known.is_some_and(|o| o.llm == LlmUse::None),
        key: key.map(|k| (k, sha256_hex(&body))),
    };
    note.op = asked.op.to_string();
    note.project = asked.project.clone().unwrap_or_default();

    let shared = Arc::clone(s);
    let begun = s.jobs.start(asked, move |stop| {
        let mut env = env(&shared);
        env.stop = Some(stop);
        dispatch_with(shared.settings.registry, &call, &env)
    });
    let (n, began) = begun.map_err(|e| match e {
        Refused::KeyUsed => Answer::refuse(422, "request-key-reused", &[]),
        Refused::Full(n) => Answer::refuse(429, "jobs-full", &[("n", n.to_string())]),
        Refused::NoThread(why) => CallError::new(CallCode::Internal, &[("reason", why)]).into(),
    })?;
    let until = wait.map(|w| Instant::now() + w);
    let waited = s.jobs.wait(n, until, || conn.is_left());
    let Waited::Reply(status, json) = waited else {
        return state_of(s, n, &waited, 202, note);
    };
    // A test loses the reply of a change to the request that began it.
    note.silent = changes && began && failpoint("drop-reply");
    s.jobs.told(n);
    Ok(Answer::json(status, json.as_bytes()))
}

/// How the call `n` stands, for a client that has no reply to it from here.
fn state_of(
    s: &Shared,
    n: u64,
    waited: &Waited,
    status: u16,
    note: &mut Note,
) -> Result<Answer, Answer> {
    note.silent = matches!(waited, Waited::Left);
    let text = s.jobs.describe(n);
    text.map(|t| Answer::json(status, t))
        .ok_or_else(|| no_job(&s.jobs.name(n)))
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
    mut query: Query,
    note: &mut Note,
) -> Result<Answer, Answer> {
    let wait = query.wait()?.unwrap_or(Duration::ZERO);
    query.end()?;
    let n = s.jobs.number(name).ok_or_else(|| no_job(name))?;
    if stop {
        s.jobs.stop(n);
    }
    let until = Instant::now() + wait;
    let waited = s.jobs.wait(n, Some(until), || conn.is_left());
    state_of(s, n, &waited, 200, note)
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
    let projects = &s.settings.projects;
    staging::sweep(projects, SystemTime::now());
    let sha = staging::put(projects, bytes)
        .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
    let mut v = json!({"blob": sha, "size": bytes.len()});
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        v["name"] = name.into();
    }
    Ok(Answer::json(200, v.to_string()))
}

/// The one file outside `out/` that is given out: the sketch as the program understood it.
const READBACK: [&str; 2] = ["inputs", "sketch.readback.dxf"];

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
    let root = project_dir(&s.settings.projects, project)?;
    if !matches!(names, ["out", _, ..]) && names != READBACK {
        return Err(Answer::refuse(403, "file-not-served", &[]));
    }
    if !lock::is_project(&root) {
        let project = [("project", project.to_string())];
        return Err(CallError::new(CallCode::ProjectNotFound, &project).into());
    }
    // The file is where its path says and nowhere else: a link leads out of no project.
    let inside: PathBuf = names.iter().collect();
    let real = |p: &Path| fs::canonicalize(p).ok();
    let bytes = real(&root)
        .zip(real(&root.join(&inside)))
        .filter(|(root, file)| root.join(&inside) == *file && file.is_file())
        .and_then(|(_, file)| fs::read(file).ok())
        .ok_or_else(|| no_path(path))?;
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
        Some("dxf" | "ifc" | "csv" | "md" | "txt") => "text/plain; charset=utf-8",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}
