// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the tests of the servers share: a server over a project, operations that take as long
//! as they are told, and a client that writes its requests byte by byte.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sikkatu_api::{Limits, Server, Settings, Token};
use sikkatu_model::{from_json_str, Project};
use sikkatu_ops::{
    ArgsError, CallCode, CallError, Effect, EffectRule, Journal, Kind, Line, LlmUse, OpCtx, OpDef,
    Registry, Store, EXTERNAL_EDIT,
};

pub const TOKEN: &str = "0123456789abcdef0123456789abcdef-test";

/// Longer than any request here should take.
pub const LONG: Duration = Duration::from_secs(60);

// ------------------------------------------------------------------ the server

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub fn house_a() -> Project {
    let p = repo().join("tests/fixtures/house-a/project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

pub fn token_file(dir: &Path, token: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let file = dir.join("token");
    fs::write(&file, format!("{token}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    file
}

pub struct Running {
    pub dir: tempfile::TempDir,
    pub at: SocketAddr,
    pub log: Arc<Mutex<Vec<String>>>,
}

impl Running {
    pub fn projects(&self) -> PathBuf {
        self.dir.path().join("projects")
    }

    /// The calls in the journal of the project `name`. The first line of a project that came
    /// as a file is that file, and no call.
    pub fn lines(&self, name: &str) -> Vec<Line> {
        let mut all = Journal::new(&self.projects().join(name)).lines().unwrap();
        all.retain(|l| l.op != EXTERNAL_EDIT);
        all
    }

    /// One more server over the same projects, as after a restart.
    pub fn again(self) -> Running {
        let limits = Limits::default();
        let (at, log) = begin(self.dir.path(), limits);
        Running { at, log, ..self }
    }
}

pub fn begin(dir: &Path, limits: Limits) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&log);
    let token = Token::read(&token_file(dir, TOKEN)).unwrap();
    let mut settings = Settings::new(dir.join("projects"));
    settings.limits = limits;
    settings.registry = probes();
    settings.log = Box::new(move |line| kept.lock().unwrap().push(line.to_string()));
    let server = Server::bind("127.0.0.1:0", token, settings).unwrap();
    let at = server
        .url()
        .strip_prefix("http://")
        .unwrap()
        .parse()
        .unwrap();
    thread::spawn(move || server.run());
    (at, log)
}

/// A server with house-a as the project `house`.
pub fn server_with(limits: Limits) -> Running {
    let dir = tempfile::tempdir().unwrap();
    Store::create(&dir.path().join("projects/house"), &house_a()).unwrap();
    let (at, log) = begin(dir.path(), limits);
    Running { dir, at, log }
}

pub fn server() -> Running {
    server_with(Limits::default())
}

// ------------------------------------------------------------------ probe operations

pub fn any(v: &Value) -> Result<Value, ArgsError> {
    Ok(v.clone())
}

pub fn schema() -> Value {
    json!({"type": "object"})
}

/// Works `args.ms`, and for as long as there is no file `args.until`, or until it is asked to
/// stop; with `args.fail` it fails then.
pub fn work(args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let until = Instant::now() + Duration::from_millis(args["ms"].as_u64().unwrap_or(0));
    let file = args["until"].as_str().map(Path::new);
    let failed = || {
        let op = [("op", "probe".to_string())];
        Err(CallError::with_reason(CallCode::OpFailed, "stopped", &op))
    };
    while Instant::now() < until || file.is_some_and(|f| !f.exists()) {
        if ctx.stopped() {
            return failed();
        }
        thread::sleep(Duration::from_millis(5));
    }
    if args["fail"] == true {
        return failed();
    }
    Ok(json!({"worked": args["ms"], "words": args["words"]}))
}

pub fn look(_: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    work(args, ctx)
}

pub fn change(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    work(args, ctx)
}

/// A change that fails when it meets another of its kind at work.
pub fn alone(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    static ONE: Mutex<()> = Mutex::new(());
    let two = [("reason", "two at a time".to_string())];
    let _one = ONE
        .try_lock()
        .map_err(|_| CallError::new(CallCode::Internal, &two))?;
    work(args, ctx)
}

/// The operations of Sikkatu, and some that take as long as they are told: `probe.look`
/// reads, `probe.change` and `probe.alone` change, `probe.ask` changes and may ask the
/// language model.
pub fn probes() -> &'static Registry {
    static R: std::sync::OnceLock<Registry> = std::sync::OnceLock::new();
    let op = |name, effect, kind| OpDef {
        name,
        effect: EffectRule::Fixed(effect),
        llm: LlmUse::None,
        agent: true,
        phase: 6,
        kind,
        args: any,
        schema,
        prepare: None,
    };
    R.get_or_init(|| {
        Registry::standard_with(vec![
            op("probe.look", Effect::Read, Kind::Read(look)),
            op("probe.change", Effect::Additive, Kind::Write(change)),
            op("probe.alone", Effect::Additive, Kind::Write(alone)),
            OpDef {
                llm: LlmUse::Optional,
                ..op("probe.ask", Effect::Additive, Kind::Write(change))
            },
        ])
    })
}

// ------------------------------------------------------------------ the client

pub struct Got {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Got {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.body)))
    }

    /// The status, the code and the reason of a refusal.
    pub fn no(&self) -> (u16, String, String) {
        let v = self.json();
        assert_eq!(v["ok"], false, "{v}");
        let word = |v: &Value| v.as_str().unwrap_or("").to_string();
        let message = word(&v["error"]["message"]);
        assert!(!message.is_empty() && !message.contains('{'), "{message}");
        let e = &v["error"];
        (self.status, word(&e["code"]), word(&e["data"]["reason"]))
    }
}

pub fn no(status: u16, code: &str, reason: &str) -> (u16, String, String) {
    (status, code.to_string(), reason.to_string())
}

pub fn bad(status: u16, reason: &str) -> (u16, String, String) {
    no(status, "bad-request", reason)
}

/// What comes back over `c`; none when the connection ends without an answer.
pub fn answer(mut c: TcpStream) -> Option<Got> {
    c.set_read_timeout(Some(LONG)).unwrap();
    let mut all = Vec::new();
    match c.read_to_end(&mut all) {
        Ok(_) => {}
        Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
        Err(e) => panic!("{e}"),
    }
    if all.is_empty() {
        return None;
    }
    let end = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8(all[..end].to_vec()).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap();
    let headers: BTreeMap<String, String> = lines
        .map(|l| l.split_once(": ").unwrap())
        .map(|(n, v)| (n.to_ascii_lowercase(), v.to_string()))
        .collect();
    assert_eq!(headers["connection"], "close");
    let cors = headers.keys().find(|n| n.starts_with("access-control"));
    assert_eq!(cors, None);
    Some(Got {
        status: status.parse().unwrap(),
        headers,
        body: all[end + 4..].to_vec(),
    })
}

/// Sends the bytes `head` (a `|` for the end of a line) and `body`.
pub fn raw(at: SocketAddr, head: &str, body: &[u8]) -> TcpStream {
    let mut c = TcpStream::connect(at).unwrap();
    c.write_all(head.replace('|', "\r\n").as_bytes()).unwrap();
    // A server that refuses may close before the end of the body.
    let _ = c.write_all(body);
    c
}

/// A whole request with the token, and the `more` headers.
pub fn ask(at: SocketAddr, line: &str, more: &str, body: &[u8]) -> TcpStream {
    let length = match line.starts_with("POST") {
        true => format!("Content-Length: {}|", body.len()),
        false => String::new(),
    };
    let head = format!("{line} HTTP/1.1|Host: {at}|Authorization: Bearer {TOKEN}|{more}{length}|");
    raw(at, &head, body)
}

impl Running {
    pub fn get(&self, path: &str) -> Got {
        answer(ask(self.at, &format!("GET {path}"), "", b"")).unwrap()
    }

    pub fn post(&self, path: &str, more: &str, body: &[u8]) -> Got {
        answer(ask(self.at, &format!("POST {path}"), more, body)).unwrap()
    }

    pub fn call(&self, op: &str, args: Value) -> Got {
        self.post("/call", "", body(op, args).as_bytes())
    }

    /// The states of the calls the server knows, by `GET /jobs`.
    pub fn jobs(&self) -> Vec<Value> {
        self.get("/jobs").json()["jobs"].as_array().unwrap().clone()
    }

    /// The line of the log with `part` in it, once it is there.
    pub fn logged(&self, part: &str) -> String {
        until(|| {
            let log = self.log.lock().unwrap();
            log.iter().find(|l| l.contains(part)).cloned()
        })
    }
}

pub fn body(op: &str, args: Value) -> String {
    json!({"op": op, "args": args, "project": "house"}).to_string()
}

/// Asks `f` until it has an answer.
pub fn until<T>(mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + LONG;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "waited too long");
        thread::sleep(Duration::from_millis(10));
    }
}
