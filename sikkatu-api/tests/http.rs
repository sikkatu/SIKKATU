// SPDX-License-Identifier: AGPL-3.0-or-later
//! The HTTP server (PR 6.7) as a client meets it: every request here is written byte by byte
//! over a connection of its own.
//!
//! `lost_reply_retry` runs its server in a child process (the ignored test `child_server`)
//! with `SIKKATU_FAILPOINT=drop-reply`, so that no other test loses a reply.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sikkatu_api::{new_token, Limits, Server, Settings, Token, TOKEN_MIN};
use sikkatu_model::{from_json_str, sha256_hex, Project};
use sikkatu_ops::{
    Actor, ArgsError, CallCode, CallError, Channel, Effect, EffectRule, Journal, Kind, Line,
    LlmUse, OpCtx, OpDef, Registry, Store, EXTERNAL_EDIT,
};

const TOKEN: &str = "0123456789abcdef0123456789abcdef-test";

/// Longer than any request here should take.
const LONG: Duration = Duration::from_secs(60);

// ------------------------------------------------------------------ the server

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn house_a() -> Project {
    let p = repo().join("tests/fixtures/house-a/project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

fn token_file(dir: &Path, token: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let file = dir.join("token");
    fs::write(&file, format!("{token}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    file
}

struct Running {
    dir: tempfile::TempDir,
    at: SocketAddr,
    log: Arc<Mutex<Vec<String>>>,
}

impl Running {
    fn projects(&self) -> PathBuf {
        self.dir.path().join("projects")
    }

    /// The calls in the journal of the project `name`. The first line of a project that came
    /// as a file is that file, and no call.
    fn lines(&self, name: &str) -> Vec<Line> {
        let mut all = Journal::new(&self.projects().join(name)).lines().unwrap();
        all.retain(|l| l.op != EXTERNAL_EDIT);
        all
    }

    /// One more server over the same projects, as after a restart.
    fn again(self) -> Running {
        let limits = Limits::default();
        let (at, log) = begin(self.dir.path(), limits);
        Running { at, log, ..self }
    }
}

fn begin(dir: &Path, limits: Limits) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&log);
    let token = Token::read(&token_file(dir, TOKEN)).unwrap();
    let mut settings = Settings::new(dir.join("projects"), token);
    settings.limits = limits;
    settings.registry = probes();
    settings.log = Box::new(move |line| kept.lock().unwrap().push(line.to_string()));
    let server = Server::bind("127.0.0.1:0", settings).unwrap();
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
fn server_with(limits: Limits) -> Running {
    let dir = tempfile::tempdir().unwrap();
    Store::create(&dir.path().join("projects/house"), &house_a()).unwrap();
    let (at, log) = begin(dir.path(), limits);
    Running { dir, at, log }
}

fn server() -> Running {
    server_with(Limits::default())
}

// ------------------------------------------------------------------ probe operations

fn any(v: &Value) -> Result<Value, ArgsError> {
    Ok(v.clone())
}

fn schema() -> Value {
    json!({"type": "object"})
}

/// Works `args.ms`, or until it is asked to stop.
fn work(args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let until = Instant::now() + Duration::from_millis(args["ms"].as_u64().unwrap_or(0));
    while Instant::now() < until {
        if ctx.stopped() {
            return Err(CallError::with_reason(
                CallCode::OpFailed,
                "stopped",
                &[("op", "probe".to_string())],
            ));
        }
        thread::sleep(Duration::from_millis(5));
    }
    Ok(json!({"worked": args["ms"], "words": args["words"]}))
}

fn look(_: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    work(args, ctx)
}

fn change(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    work(args, ctx)
}

/// A change that fails when it meets another of its kind at work.
fn alone(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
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
fn probes() -> &'static Registry {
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

struct Got {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

impl Got {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.body)))
    }

    /// The status, the code and the reason of a refusal.
    fn no(&self) -> (u16, String, String) {
        let v = self.json();
        assert_eq!(v["ok"], false, "{v}");
        let word = |v: &Value| v.as_str().unwrap_or("").to_string();
        let message = word(&v["error"]["message"]);
        assert!(!message.is_empty() && !message.contains('{'), "{message}");
        let e = &v["error"];
        (self.status, word(&e["code"]), word(&e["data"]["reason"]))
    }
}

fn no(status: u16, code: &str, reason: &str) -> (u16, String, String) {
    (status, code.to_string(), reason.to_string())
}

fn bad(status: u16, reason: &str) -> (u16, String, String) {
    no(status, "bad-request", reason)
}

/// What comes back over `c`; none when the connection ends without an answer.
fn answer(mut c: TcpStream) -> Option<Got> {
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
fn raw(at: SocketAddr, head: &str, body: &[u8]) -> TcpStream {
    let mut c = TcpStream::connect(at).unwrap();
    c.write_all(head.replace('|', "\r\n").as_bytes()).unwrap();
    // A server that refuses may close before the end of the body.
    let _ = c.write_all(body);
    c
}

/// A whole request with the token, and the `more` headers.
fn ask(at: SocketAddr, line: &str, more: &str, body: &[u8]) -> TcpStream {
    let length = match line.starts_with("POST") {
        true => format!("Content-Length: {}|", body.len()),
        false => String::new(),
    };
    let head = format!("{line} HTTP/1.1|Host: {at}|Authorization: Bearer {TOKEN}|{more}{length}|");
    raw(at, &head, body)
}

impl Running {
    fn get(&self, path: &str) -> Got {
        answer(ask(self.at, &format!("GET {path}"), "", b"")).unwrap()
    }

    fn post(&self, path: &str, more: &str, body: &[u8]) -> Got {
        answer(ask(self.at, &format!("POST {path}"), more, body)).unwrap()
    }

    fn call(&self, op: &str, args: Value) -> Got {
        self.post("/call", "", body(op, args).as_bytes())
    }

    /// The states of the calls the server knows, by `GET /jobs`.
    fn jobs(&self) -> Vec<Value> {
        self.get("/jobs").json()["jobs"].as_array().unwrap().clone()
    }

    /// The line of the log with `part` in it, once it is there.
    fn logged(&self, part: &str) -> String {
        until(|| {
            let log = self.log.lock().unwrap();
            log.iter().find(|l| l.contains(part)).cloned()
        })
    }
}

fn body(op: &str, args: Value) -> String {
    json!({"op": op, "args": args, "project": "house"}).to_string()
}

/// Asks `f` until it has an answer.
fn until<T>(f: impl Fn() -> Option<T>) -> T {
    let end = Instant::now() + LONG;
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "waited too long");
        thread::sleep(Duration::from_millis(10));
    }
}

// ------------------------------------------------------------------ who may call

#[test]
fn http_loopback_only() {
    let d = tempfile::tempdir().unwrap();
    let file = token_file(d.path(), TOKEN);
    let bind = |address: &str, dir: &Path| {
        Server::bind(address, Settings::new(dir, Token::read(&file).unwrap()))
            .map(|s| s.url())
            .map_err(|e| {
                assert_eq!(e.code.exit_code(), 2, "{}", e.message);
                assert!(!e.message.contains('{'), "{}", e.message);
                e.data["reason"].as_str().unwrap().to_string()
            })
    };
    for address in [
        "0.0.0.0:0",
        "192.168.0.5:0",
        "127.0.0.2:0",
        "[::]:0",
        "[fe80::1]:0",
        "localhost:0",
        "127.0.0.1",
        "8790",
        "",
    ] {
        assert_eq!(
            bind(address, d.path()),
            Err("serve-address".into()),
            "{address}"
        );
    }
    let nowhere = d.path().join("none");
    let e = bind("127.0.0.1:0", &nowhere).unwrap_err();
    assert_eq!(e, "serve-projects-dir");
    assert_eq!(
        bind("127.0.0.1:0", &file).unwrap_err(),
        "serve-projects-dir"
    );

    let s = server();
    assert!(s.at.ip().is_loopback() && s.at.port() != 0);
    assert_eq!(s.get("/health").json()["ok"], true);
    let e = bind(&s.at.to_string(), d.path()).unwrap_err();
    assert_eq!(e, "serve-taken");
}

#[test]
fn http_auth() {
    let s = server();
    let with = |line: &str, authorization: &str| {
        let head = format!("{line} HTTP/1.1|Host: {}|{authorization}|", s.at);
        answer(raw(s.at, &head, b"")).unwrap()
    };
    // Without a token there is /health and nothing else.
    let r = with("GET /health", "");
    assert_eq!(r.status, 200);
    let v = r.json();
    assert_eq!(v["ok"], true);
    assert_eq!(v["schema_version"], sikkatu_model::SCHEMA_VERSION);
    assert!(v["version"].is_string());
    for line in [
        "GET /ops",
        "GET /projects",
        "POST /call",
        "GET /jobs",
        "GET /jobs/j-1",
        "DELETE /jobs/j-1",
        "POST /blobs",
        "GET /files/house/out/manifest.json",
        "GET /skills",
        "GET /skills/call-protocol",
        "GET /nothing",
        "GET /",
    ] {
        for given in [
            "",
            "Authorization: Bearer wrong|",
            &format!("Authorization: Basic {TOKEN}|"),
            &format!("Authorization: {TOKEN}|"),
            &format!("Authorization: Bearer {}|", &TOKEN[1..]),
            &format!("X-Token: {TOKEN}|"),
        ] {
            let r = with(line, given);
            assert_eq!(r.no(), no(401, "unauthorized", ""), "{line} {given}");
            assert_eq!(r.headers["www-authenticate"], "Bearer");
        }
    }
    let r = with("GET /ops", &format!("authorization: bearer  {TOKEN}|"));
    assert_eq!(
        r.status, 200,
        "neither the header nor its scheme has a case"
    );
    let twice = format!("Authorization: Bearer {TOKEN}|Authorization: Bearer x|");
    assert_eq!(with("GET /ops", &twice).no(), bad(400, "http-twice"));
    // The body of a call without a token is not even read.
    let head = format!("POST /call HTTP/1.1|Host: {}|Content-Length: 100||", s.at);
    let r = answer(raw(s.at, &head, b"{")).unwrap();
    assert_eq!(r.no(), no(401, "unauthorized", ""));
    assert_eq!(s.lines("house").len(), 0);
}

#[test]
fn http_origin_rejected() {
    let s = server();
    let port = s.at.port();
    let from = |line: &str, host: &str, more: &str| {
        let head = format!("{line} HTTP/1.1|{host}Authorization: Bearer {TOKEN}|{more}|");
        answer(raw(s.at, &head, b"")).unwrap()
    };
    let own = format!("Host: 127.0.0.1:{port}|");
    for line in ["GET /health", "GET /ops", "POST /call", "OPTIONS /call"] {
        for origin in [
            "http://evil.example",
            "null",
            &format!("http://127.0.0.1:{port}"),
        ] {
            let r = from(line, &own, &format!("Origin: {origin}|"));
            assert_eq!(r.no(), bad(403, "http-origin"), "{line} {origin}");
        }
        // A page whose name was made to mean this device.
        for host in [
            format!("evil.example:{port}"),
            format!("127.0.0.1.evil.example:{port}"),
            format!("127.0.0.1:{}", port ^ 1),
            "127.0.0.1".into(),
            "[::1]".into(),
            String::new(),
        ] {
            let r = from(line, &format!("Host: {host}|"), "");
            assert_eq!(r.no(), bad(403, "http-host"), "{line} {host}");
        }
        assert_eq!(from(line, "", "").no(), bad(400, "http-host"), "{line}");
    }
    for host in ["localhost", "LocalHost", "[::1]"] {
        let r = from("GET /ops", &format!("Host: {host}:{port}|"), "");
        assert_eq!(r.status, 200, "{host}");
    }
}

#[test]
fn http_chunked_rejected() {
    let s = server();
    for path in ["POST /call", "POST /blobs", "GET /ops"] {
        let c = ask(s.at, path, "Transfer-Encoding: chunked|", b"");
        assert_eq!(answer(c).unwrap().no(), bad(400, "http-chunked"), "{path}");
    }
    // A body has to say how long it is.
    let head = format!(
        "POST /call HTTP/1.1|Host: {}|Authorization: Bearer {TOKEN}||",
        s.at
    );
    let r = answer(raw(s.at, &head, b"{}")).unwrap();
    assert_eq!(r.no(), bad(400, "http-length"));
    let r = answer(raw(s.at, "nonsense||", b"")).unwrap();
    assert_eq!(r.no(), bad(400, "http-not"));
    assert_eq!(s.lines("house").len(), 0);
}

// ------------------------------------------------------------------ paths and files

#[test]
fn http_paths() {
    let s = server();
    // Every operation, as the command line lists them.
    let v = s.get("/ops").json();
    assert_eq!(v["op"], "ops.catalog");
    let ops: Vec<&str> = v["result"]["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["op"].as_str().unwrap())
        .collect();
    let known: Vec<&str> = probes().ops().iter().map(|o| o.name).collect();
    assert_eq!(ops, known);
    let v = s.get("/projects").json();
    assert_eq!(v["result"]["projects"][0]["name"], "house");
    // The skills, and one of them as the text it is.
    let v = s.get("/skills").json();
    let names: Vec<&str> = v["skills"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"call-protocol") && names.contains(&"structure"));
    let r = s.get("/skills/call-protocol");
    assert_eq!(r.headers["content-type"], "text/markdown; charset=utf-8");
    let text = String::from_utf8(r.body).unwrap();
    assert!(text.contains("Idempotency-Key") && !text.starts_with("---"));
    assert_eq!(s.get("/skills/none").no(), bad(404, "skill-unknown"));

    for path in [
        "/", "/nothing", "/ops/", "/ops/x", "/call/x", "/jobs/", "//ops",
    ] {
        let want = if path == "/jobs/" {
            "job-unknown"
        } else {
            "http-path"
        };
        assert_eq!(s.get(path).no(), bad(404, want), "{path}");
    }
    for (line, allow) in [
        ("POST /ops", "GET"),
        ("GET /call", "POST"),
        ("PUT /call", "POST"),
        ("POST /jobs/x", "GET, DELETE"),
        ("DELETE /jobs", "GET"),
        ("GET /blobs", "POST"),
        ("DELETE /files/house/out/manifest.json", "GET"),
        ("POST /health", "GET"),
    ] {
        let r = answer(ask(s.at, line, "", b"")).unwrap();
        assert_eq!(r.no(), bad(405, "http-method"), "{line}");
        assert_eq!(r.headers["allow"], allow);
    }
    for path in [
        "/ops?x=1",
        "/health?x",
        "/call?asinc=1",
        "/call?async=yes",
        "/call?wait=-1",
        "/call?wait=+5",
        "/call?wait=",
        "/call?wait=1&wait=2",
        "/call?%zz=1",
        "/blobs?wait=1",
    ] {
        let method = if path.starts_with("/ops") || path.starts_with("/health") {
            "GET"
        } else {
            "POST"
        };
        let r = answer(ask(s.at, &format!("{method} {path}"), "", b"{}")).unwrap();
        assert_eq!(r.no(), bad(400, "http-query"), "{path}");
    }
    // HEAD is GET without the body.
    let r = answer(ask(s.at, "HEAD /health", "", b"")).unwrap();
    assert_eq!((r.status, r.body.len()), (200, 0));
    let length: usize = r.headers["content-length"].parse().unwrap();
    assert_eq!(length, s.get("/health").body.len());
}

#[test]
fn http_path_traversal() {
    let s = server();
    let house = s.projects().join("house");
    fs::create_dir_all(house.join("out/sheets")).unwrap();
    fs::write(house.join("out/a \u{43f}.dxf"), "drawing").unwrap();
    fs::write(house.join("out/sheets/1.dxf"), "sheet").unwrap();
    fs::write(s.dir.path().join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(house.join("project.json"), house.join("out/link.json")).unwrap();
    std::os::unix::fs::symlink(s.dir.path(), house.join("out/up")).unwrap();

    let r = s.get("/files/house/out/a%20%D0%BF.dxf");
    assert_eq!((r.status, r.body.as_slice()), (200, &b"drawing"[..]));
    assert_eq!(s.get("/files/house/out/sheets/1.dxf").body, b"sheet");
    for (path, want) in [
        ("/files/house/../project.json", bad(400, "served-path")),
        ("/files/house/out/../project.json", bad(400, "served-path")),
        (
            "/files/house/out/%2e%2e/project.json",
            bad(400, "served-path"),
        ),
        (
            "/files/house/out/..%2fproject.json",
            bad(400, "served-path"),
        ),
        (
            "/files/house/out/%2e%2e%5cproject.json",
            bad(400, "served-path"),
        ),
        ("/files/house/out//project.json", bad(400, "served-path")),
        ("/files/house/out/%00", bad(400, "served-path")),
        ("/files/house/out/%zz", bad(404, "http-path")),
        ("/files/house/out/%ff", bad(404, "http-path")),
        ("/files/house//etc/passwd", bad(400, "served-path")),
        ("/files/../secret.txt/x", bad(400, "project-name-invalid")),
        ("/files/%2fetc/out/passwd", bad(400, "project-name-invalid")),
        ("/files/.staging/out/x", bad(400, "project-name-invalid")),
        ("/files/house", bad(403, "file-not-served")),
        ("/files/house/out", bad(403, "file-not-served")),
        ("/files/house/project.json", bad(403, "file-not-served")),
        ("/files/house/ops.jsonl", bad(403, "file-not-served")),
        (
            "/files/house/inputs/local/llm.json",
            bad(403, "file-not-served"),
        ),
        (
            "/files/house/inputs/sketch.dxf",
            bad(403, "file-not-served"),
        ),
        (
            "/files/none/out/model.ifc",
            no(404, "project-not-found", ""),
        ),
        ("/files/house/out/model.ifc", bad(404, "http-path")),
        ("/files/house/out/sheets", bad(404, "http-path")),
        (
            "/files/house/inputs/sketch.readback.dxf",
            bad(404, "http-path"),
        ),
        // A link leads nowhere.
        ("/files/house/out/link.json", bad(404, "http-path")),
        ("/files/house/out/up/secret.txt", bad(404, "http-path")),
    ] {
        assert_eq!(s.get(path).no(), want, "{path}");
    }
    let before = s.lines("house").len();
    for project in [
        "../projects/house",
        "house/",
        "/etc",
        "..",
        ".staging",
        "a\\b",
    ] {
        let call = json!({"op": "model.summary", "project": project}).to_string();
        let r = s.post("/call", "", call.as_bytes());
        assert_eq!(r.no(), bad(400, "project-name-invalid"), "{project}");
    }
    assert_eq!(s.lines("house").len(), before);
}

#[test]
fn http_blobs_files() {
    let s = server();
    let sketch = fs::read(repo().join("tests/sketch/s01.dxf")).unwrap();
    let sha = sha256_hex(&sketch);
    let staged = s.projects().join(".staging");

    let r = s.post("/blobs?name=%D0%BF%D0%BB%D0%B0%D0%BD+1.dxf", "", &sketch);
    assert_eq!(r.status, 200);
    let name = "\u{43f}\u{43b}\u{430}\u{43d} 1.dxf";
    let want = json!({"blob": sha, "size": sketch.len(), "name": name});
    assert_eq!(r.json(), want);
    assert_eq!(fs::read(staged.join(sha.as_str())).unwrap(), sketch);
    // The same file in a form, as the tools of Operit send it.
    let form = |fields: &[(&str, &[u8])]| {
        let mut b = Vec::new();
        for (head, bytes) in fields {
            b.extend(format!("--b--1\r\nContent-Disposition: form-data; {head}\r\n\r\n").bytes());
            b.extend_from_slice(bytes);
            b.extend(b"\r\n");
        }
        b.extend(b"--b--1--\r\n");
        b
    };
    let kind = "Content-Type: multipart/form-data; boundary=b--1|";
    let one = format!("name=\"file\"; filename=\"{name}\"");
    let sent = form(&[("name=\"note\"", b"x"), (&one, &sketch)]);
    assert_eq!(s.post("/blobs", kind, &sent).json(), want);
    for (more, body, reason) in [
        (kind, form(&[("name=\"note\"", b"x")]), "blob-form"),
        (kind, form(&[(&one, b"1"), (&one, b"2")]), "blob-form"),
        (kind, form(&[(&one, b"")]), "blob-empty"),
        ("Content-Type: multipart/form-data|", sent, "blob-form"),
        ("", Vec::new(), "blob-empty"),
    ] {
        assert_eq!(s.post("/blobs", more, &body).no(), bad(400, reason));
    }
    // One file waits, in no project; the operation that names it brings it into its own.
    let waiting = || {
        let names = fs::read_dir(&staged).unwrap();
        let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
        names.collect::<Vec<_>>()
    };
    assert_eq!(waiting(), [sha.as_str()]);
    let made = json!({"op": "project.new", "project": "new", "args": {"title": "t"}}).to_string();
    assert_eq!(s.post("/call", "", made.as_bytes()).status, 200);
    let kept = s.projects().join("new/inputs/blobs").join(sha.as_str());
    assert!(!kept.exists());
    let read = json!({"op": "sketch.read", "project": "new",
        "args": {"file": "inputs/plan.dxf", "blob": sha}});
    let r = s.post("/call", "", read.to_string().as_bytes());
    assert_eq!(r.status, 200, "{}", r.json());
    assert_eq!(fs::read(&kept).unwrap(), sketch);
    assert_eq!(s.lines("new")[0].args["blob"], sha.as_str());

    // The sketch as the program understood it, and the release: every file has the hash its
    // manifest names.
    let draw = json!({"op": "sketch.render", "project": "new"}).to_string();
    assert_eq!(s.post("/call", "", draw.as_bytes()).status, 200);
    let r = s.get("/files/new/inputs/sketch.readback.dxf");
    assert_eq!(r.headers["content-type"], "text/plain; charset=utf-8");
    assert_eq!(
        r.body,
        fs::read(s.projects().join("new/inputs/sketch.readback.dxf")).unwrap()
    );
    let r = s.call("export.all", json!({}));
    assert_eq!(r.status, 200, "{}", r.json());
    let manifest = s.get("/files/house/out/manifest.json").json();
    let files = manifest["files"].as_array().unwrap();
    assert!(!files.is_empty());
    for f in files {
        let path = format!("/files/house/out/{}", f["path"].as_str().unwrap());
        let r = s.get(&path);
        let tag = format!("\"{}\"", f["sha256"].as_str().unwrap());
        assert_eq!((r.status, &r.headers["etag"]), (200, &tag), "{path}");
        assert_eq!(r.body.len() as u64, f["bytes"].as_u64().unwrap());
        // A client that has it is told so.
        for has in [tag.clone(), format!("\"x\", W/{tag}"), "*".into()] {
            let more = format!("If-None-Match: {has}|");
            let c = ask(s.at, &format!("GET {path}"), &more, b"");
            let r = answer(c).unwrap();
            assert_eq!((r.status, r.body.len()), (304, 0), "{has}");
            assert_eq!(r.headers["etag"], tag);
        }
        let c = ask(s.at, &format!("GET {path}"), "If-None-Match: \"x\"|", b"");
        assert_eq!(answer(c).unwrap().status, 200);
    }
}

// ------------------------------------------------------------------ limits

#[test]
fn http_limits() {
    let s = server();
    const MIB: usize = 1024 * 1024;
    // A body of 1 MiB is read (and is no call); one byte more is refused unread.
    let full = vec![b' '; MIB];
    assert_eq!(s.post("/call", "", &full).no(), bad(400, "call-not-json"));
    let over = vec![b' '; MIB + 1];
    let r = s.post("/call", "", &over);
    assert_eq!(r.no(), no(413, "body-too-large", ""));
    assert!(r.json()["error"]["message"]
        .as_str()
        .unwrap()
        .contains("1 \u{41c}\u{438}\u{411}"));
    let long = format!("Content-Length: {}|", 64 * MIB + 1);
    let head = format!(
        "POST /blobs HTTP/1.1|Host: {}|Authorization: Bearer {TOKEN}|{long}|",
        s.at
    );
    let r = answer(raw(s.at, &head, b"")).unwrap();
    assert_eq!(r.no(), no(413, "body-too-large", ""));

    // Eight are served at a time; the ninth has no answer until one of them ends.
    let mut eight: Vec<TcpStream> = (0..8).map(|_| TcpStream::connect(s.at).unwrap()).collect();
    let mut ninth = ask(s.at, "GET /health", "", b"");
    ninth
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    let e = ninth.read(&mut [0]).unwrap_err();
    assert!(
        matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
        "{e}"
    );
    drop(eight.pop());
    assert_eq!(answer(ninth).unwrap().status, 200);
    drop(eight);

    // One that begins a request and does not end it gives its place back in time.
    let s = server_with(Limits {
        connections: 1,
        request: Duration::from_secs(1),
        ..Limits::default()
    });
    let slow = raw(s.at, "GET /health HTTP/1.1|Host: ", b"");
    assert_eq!(s.get("/health").status, 200);
    assert_eq!(answer(slow).unwrap().no(), bad(400, "http-slow"));
}

// ------------------------------------------------------------------ calls

#[test]
fn http_calls() {
    let s = server();
    // A reply is the reply of the call, with the status of its code.
    let r = s.call("model.summary", json!({}));
    assert_eq!(r.status, 200);
    assert_eq!(r.headers["content-type"], "application/json; charset=utf-8");
    let v = r.json();
    let line = s.lines("house").pop().unwrap();
    assert_eq!(
        (&v["ok"], &v["op"], &v["seq"]),
        (&true.into(), &"model.summary".into(), &line.seq.into())
    );
    assert_eq!((line.actor, line.channel), (Actor::Agent, Channel::Http));
    let r = s.call(
        "probe.look",
        json!({"words": "\u{414}\u{43e}\u{43c} \u{2014} \u{bab}\u{e01}"}),
    );
    assert_eq!(
        r.json()["result"]["words"],
        "\u{414}\u{43e}\u{43c} \u{2014} \u{bab}\u{e01}"
    );
    for (text, want) in [
        ("{", bad(400, "call-not-json")),
        ("", bad(400, "call-not-json")),
        ("\u{1}", bad(400, "call-not-json")),
        ("[]", bad(400, "call-invalid")),
        (r#"{"args":{}}"#, bad(400, "call-invalid")),
        (
            r#"{"op":"ops.log","actor":"user"}"#,
            bad(400, "call-invalid"),
        ),
        (
            r#"{"op":"ops.log","project":"house","llm":"off"}"#,
            bad(400, "llm-not-accepted"),
        ),
        (r#"{"op":"model.summary"}"#, bad(400, "project-required")),
        (
            r#"{"op":"no.such","project":"house"}"#,
            no(404, "unknown-op", ""),
        ),
        (
            r#"{"op":"model.summary","project":"none"}"#,
            no(404, "project-not-found", ""),
        ),
        (
            r#"{"op":"ops.log","project":"house","args":{"limit":0}}"#,
            no(422, "bad-args", ""),
        ),
        (
            r#"{"op":"project.delete","project":"house","reason":"x"}"#,
            no(403, "gate-blocked", ""),
        ),
    ] {
        let r = s.post("/call", "", text.as_bytes());
        let mut got = r.no();
        // The reasons of the other codes are the business of the operations.
        if got.1 != "bad-request" {
            got.2.clear();
        }
        assert_eq!(got, want, "{text}");
    }
    let r = s.post("/call", "", b"{\"op\":\"\xff\"}");
    assert_eq!(r.no(), bad(400, "call-not-json"));
    // What only reads is not kept once it is answered; the rest is, for a client that lost
    // the answer.
    let v = s.call("probe.change", json!({})).json();
    let jobs = s.jobs();
    let ops: Vec<&Value> = jobs.iter().map(|j| &j["op"]).collect();
    assert_eq!(ops, ["project.delete", "probe.change"]);
    assert_eq!((&jobs[1]["seq"], &jobs[1]["ok"]), (&v["seq"], &true.into()));
}

#[test]
fn http_jobs() {
    let s = server();
    let begun = Instant::now();
    let r = s.post(
        "/call?async=1",
        "",
        body("probe.change", json!({"ms": 3000})).as_bytes(),
    );
    assert!(begun.elapsed() < Duration::from_millis(2900));
    let v = r.json();
    assert_eq!((r.status, &v["state"]), (202, &"running".into()));
    assert_eq!(
        (&v["op"], &v["project"]),
        (&"probe.change".into(), &"house".into())
    );
    assert_eq!(v.get("ok"), None, "it is no reply");
    let path = format!("/jobs/{}", v["job"].as_str().unwrap());
    let v = s.get(&path).json();
    assert_eq!(v["state"], "running");
    assert!(v["elapsed_ms"].is_u64() && v.get("reply").is_none());
    // Asked with a time to wait, it answers as soon as the call is over.
    let r = s.get(&format!("{path}?wait=60"));
    assert!(begun.elapsed() < Duration::from_secs(50));
    let done = r.json();
    assert_eq!((r.status, &done["state"]), (200, &"done".into()));
    assert_eq!(done["reply"]["result"]["worked"], 3000);
    let seq = done["reply"]["seq"].as_u64().unwrap();
    assert_eq!(s.get(&path).json(), done);
    // A call that is over in the time the client waits is answered as any other.
    let r = s.post(
        "/call?wait=30",
        "",
        body("probe.look", json!({"ms": 1})).as_bytes(),
    );
    assert_eq!((r.status, &r.json()["ok"]), (200, &true.into()));
    // One that is not leaves the name of its job.
    let r = s.post(
        "/call?wait=1",
        "",
        body("probe.look", json!({"ms": 6000})).as_bytes(),
    );
    assert_eq!(r.status, 202);
    let v = r.json();
    assert!(
        (1000..6000).contains(&v["elapsed_ms"].as_u64().unwrap()),
        "{v}"
    );
    let look = format!("/jobs/{}?wait=60", v["job"].as_str().unwrap());
    assert_eq!(s.get(&look).json()["reply"]["ok"], true);

    // The next server knows nothing of it, and takes no other call for it: what was done is
    // in the journal.
    let s = s.again();
    assert_eq!(s.call("probe.change", json!({})).status, 200);
    assert_eq!(s.get(&path).no(), bad(404, "job-unknown"));
    let v = s.call("ops.log", json!({"from": seq, "limit": 1})).json();
    let line = &v["result"]["lines"][0];
    assert_eq!(
        (&line["op"], &line["result"]),
        (&"probe.change".into(), &"ok".into())
    );
    for name in ["j-1", "x", "j-0-1", "%2e%2e"] {
        assert_eq!(
            s.get(&format!("/jobs/{name}")).no(),
            bad(404, "job-unknown"),
            "{name}"
        );
    }
}

#[test]
fn http_jobs_are_kept_for_a_time() {
    let s = server_with(Limits {
        calls: 2,
        kept_bytes: 3000,
        ..Limits::default()
    });
    let slow = body("probe.look", json!({"ms": 3000}));
    for _ in 0..2 {
        assert_eq!(s.post("/call?async=1", "", slow.as_bytes()).status, 202);
    }
    let r = s.post("/call", "", slow.as_bytes());
    assert_eq!(r.no(), bad(429, "jobs-full"));
    until(|| s.jobs().iter().all(|j| j["state"] == "done").then_some(()));
    assert_eq!(s.jobs().len(), 2);
    // Too much to keep: the oldest replies go first, the newest stays, however long. That
    // the calls were made is remembered.
    let words = |n: usize| body("probe.change", json!({"words": "a".repeat(n)}));
    for (n, replies) in [(1000, 3), (1500, 1), (9000, 1)] {
        let r = s.post("/call", "", words(n).as_bytes());
        assert_eq!(r.status, 200);
        let jobs = s.jobs();
        assert_eq!(jobs.last().unwrap()["seq"], r.json()["seq"]);
        let of = |j: &Value| {
            s.get(&format!("/jobs/{}", j["job"].as_str().unwrap()))
                .json()
        };
        let kept: Vec<bool> = jobs.iter().map(|j| of(j).get("reply").is_some()).collect();
        let first = kept.len() - replies;
        assert!(kept[first..].iter().all(|k| *k), "{n}: {kept:?}");
        assert!(!kept[..first].iter().any(|k| *k), "{n}: {kept:?}");
    }
    assert_eq!(s.jobs().len(), 5);
    // And with time all of them go.
    let s = server_with(Limits {
        kept_for: Duration::from_millis(300),
        ..Limits::default()
    });
    assert_eq!(s.call("probe.change", json!({})).status, 200);
    until(|| s.jobs().is_empty().then_some(()));
}

#[test]
fn http_same_key_is_one_call() {
    let s = server();
    let key = "Idempotency-Key: 7f1c \"first\"|";
    let slow = body("probe.change", json!({"ms": 700}));
    // Sent twice at once and once more later: one call, one line, one reply.
    let two = [(); 2].map(|()| ask(s.at, "POST /call", key, slow.as_bytes()));
    let two = two.map(|c| answer(c).unwrap());
    let later = s.post("/call?wait=5", key, slow.as_bytes());
    for r in two.iter().chain([&later]) {
        assert_eq!((r.status, &r.body), (200, &later.body));
    }
    assert_eq!(s.lines("house").len(), 1);
    // Without the key it is another call, and with another key too.
    assert_eq!(s.post("/call", "", slow.as_bytes()).status, 200);
    let other = s.post("/call", "Idempotency-Key: 2|", slow.as_bytes());
    let lines = s.lines("house");
    assert_eq!(
        (lines.len(), &other.json()["seq"]),
        (3, &lines[2].seq.into())
    );
    // The key of one call does not serve another.
    let r = s.post("/call", key, body("probe.change", json!({})).as_bytes());
    assert_eq!(r.no(), bad(422, "request-key-reused"));
    for wrong in ["", "\u{e9}", &"a".repeat(256)] {
        let r = s.post(
            "/call",
            &format!("Idempotency-Key: {wrong}|"),
            slow.as_bytes(),
        );
        assert_eq!(r.no(), bad(400, "request-key-invalid"), "{wrong}");
    }
    // A read with a key is kept as well.
    let read = body("model.summary", json!({}));
    let first = s.post("/call", "Idempotency-Key: 3|", read.as_bytes());
    let again = s.post("/call", "Idempotency-Key: 3|", read.as_bytes());
    assert_eq!(first.body, again.body);
    // A refusal that has its line is the outcome of the call; one that never got to its
    // project is not, and the same key begins anew.
    let no_reason = body("project.restore", json!({"seq": 1}));
    let first = s.post("/call", "Idempotency-Key: 4|", no_reason.as_bytes());
    let again = s.post("/call", "Idempotency-Key: 4|", no_reason.as_bytes());
    assert_eq!((first.status, &first.body), (422, &again.body));
    let new = json!({"op": "model.summary", "project": "new"}).to_string();
    let r = s.post("/call", "Idempotency-Key: 5|", new.as_bytes());
    assert_eq!(r.no(), no(404, "project-not-found", ""));
    Store::create(&s.projects().join("new"), &house_a()).unwrap();
    assert_eq!(
        s.post("/call", "Idempotency-Key: 5|", new.as_bytes())
            .status,
        200
    );
}

#[test]
fn http_a_call_is_asked_to_stop() {
    let s = server();
    let long = body("probe.change", json!({"ms": 60_000}));
    let v = s.post("/call?async=1", "", long.as_bytes()).json();
    let path = format!("/jobs/{}", v["job"].as_str().unwrap());
    let r = answer(ask(s.at, &format!("DELETE {path}?wait=30"), "", b"")).unwrap();
    let v = r.json();
    assert_eq!((r.status, &v["state"]), (200, &"done".into()));
    assert_eq!(v["reply"]["error"]["data"]["reason"], "stopped");
    assert!(v["elapsed_ms"].as_u64().unwrap() < 30_000);
    let line = s.lines("house").pop().unwrap();
    assert_eq!(
        (line.op.as_str(), line.result.as_str()),
        ("probe.change", "op-failed")
    );
    // It is over, there is nothing to stop.
    let again = answer(ask(s.at, &format!("DELETE {path}"), "", b"")).unwrap();
    assert_eq!(again.json(), v);
    // While it has not looked yet, it is said to be stopping.
    let _busy = sikkatu_ops::lock_project(
        &s.projects().join("house"),
        sikkatu_ops::LockMode::Exclusive,
    )
    .unwrap();
    let v = s.post("/call?async=1", "", long.as_bytes()).json();
    let path = format!("DELETE /jobs/{}", v["job"].as_str().unwrap());
    let v = answer(ask(s.at, &path, "", b"")).unwrap().json();
    assert_eq!(
        (&v["state"], &v["stopping"]),
        (&"running".into(), &true.into())
    );
}

#[test]
fn http_changes_go_one_by_one() {
    let s = server();
    for more in ["flat", "barn"] {
        Store::create(&s.projects().join(more), &house_a()).unwrap();
    }
    let begin = |op: &str, project: &str, ms: u64, words: &str| {
        let args = json!({"ms": ms, "words": words});
        let call = json!({"op": op, "project": project, "args": args}).to_string();
        let v = s.post("/call?async=1", "", call.as_bytes()).json();
        format!("/jobs/{}", v["job"].as_str().unwrap())
    };
    let stop = |job: &str, wait: u64| {
        let line = format!("DELETE {job}?wait={wait}");
        answer(ask(s.at, &line, "", b"")).unwrap().json()
    };
    // Whatever the project, a change waits for the one before it; one that may take minutes
    // to ask the language model holds nobody.
    let asks = begin("probe.ask", "barn", 60_000, "");
    let all = [("house", "1"), ("flat", "2"), ("house", "3"), ("flat", "4")];
    let jobs = all.map(|(project, words)| begin("probe.alone", project, 200, words));
    for job in &jobs {
        let v = s.get(&format!("{job}?wait=60")).json();
        assert_eq!(v["reply"]["ok"], true, "{v}");
    }
    assert_eq!(s.get(&asks).json()["state"], "running");
    // In the order they came.
    for (project, order) in [("house", ["1", "3"]), ("flat", ["2", "4"])] {
        let lines = s.lines(project);
        let words: Vec<&Value> = lines.iter().map(|l| &l.args["words"]).collect();
        assert_eq!(words, order, "{project}");
    }
    // One that is asked to stop before its turn does not begin.
    let first = begin("probe.alone", "house", 60_000, "");
    let next = begin("probe.alone", "flat", 60_000, "");
    let v = stop(&next, 0);
    assert_eq!(
        (&v["state"], &v["stopping"]),
        (&"running".into(), &true.into())
    );
    for job in [&first, &asks] {
        let v = stop(job, 50);
        assert_eq!(v["reply"]["error"]["data"]["reason"], "stopped", "{v}");
    }
    // A probe at work would say `probe` of itself: this one never came to its work.
    let v = s.get(&format!("{next}?wait=50")).json();
    let message = v["reply"]["error"]["message"].as_str().unwrap();
    assert!(message.contains("probe.alone"), "{message}");
}

#[test]
fn http_a_client_that_leaves_frees_its_place() {
    let s = server_with(Limits {
        connections: 1,
        ..Limits::default()
    });
    let left = ask(
        s.at,
        "POST /call",
        "",
        body("probe.change", json!({"ms": 8000})).as_bytes(),
    );
    thread::sleep(Duration::from_millis(100));
    drop(left);
    // The only place is free long before the call ends, and the call goes on.
    let jobs = s.jobs();
    assert_eq!(jobs[0]["state"], "running", "{jobs:?}");
    let path = format!("/jobs/{}?wait=60", jobs[0]["job"].as_str().unwrap());
    assert_eq!(s.get(&path).json()["reply"]["ok"], true);
    assert_eq!(s.lines("house").len(), 1);
    let line = s.logged("POST /call probe.change house");
    assert!(line.contains(" - ") && line.ends_with(" ms"), "{line}");
}

// ------------------------------------------------------------------ the token stays a secret

/// Every file under `dir` that holds `word`.
fn files_with(dir: &Path, word: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            found.extend(files_with(&p, word));
        } else if fs::read(&p)
            .unwrap()
            .windows(word.len())
            .any(|w| w == word.as_bytes())
        {
            found.push(p);
        }
    }
    found
}

#[test]
fn secret_not_logged() {
    let s = server();
    let mut answers = Vec::new();
    // Where it belongs, and where a client puts it by mistake.
    answers.push(s.call("model.summary", json!({})));
    answers.push(s.call("probe.change", json!({})));
    let misplaced = [
        s.get(&format!("/ops?token={TOKEN}")),
        s.get(&format!("/{TOKEN}")),
        s.get(&format!("/files/{TOKEN}/out/a")),
        s.get(&format!("/jobs/{TOKEN}")),
        s.call(TOKEN, json!({})),
        s.call("probe.look", json!({"words": TOKEN})),
        s.post(
            "/call",
            "",
            json!({"op": "model.summary", "project": "house", "reason": TOKEN})
                .to_string()
                .as_bytes(),
        ),
        s.post(
            "/call",
            "",
            json!({"op": "model.summary", "project": TOKEN})
                .to_string()
                .as_bytes(),
        ),
    ];
    for r in &misplaced {
        assert_eq!(r.no(), bad(400, "http-token-place"));
    }
    answers.extend(misplaced);
    let head = format!("GET /ops HTTP/1.1|Host: x|Authorization: Bearer {TOKEN}||");
    answers.push(answer(raw(s.at, &head, b"")).unwrap());
    let wrong = "a-wrong-token-0123456789abcdef0123456789";
    let head = format!(
        "GET /ops HTTP/1.1|Host: {}|Authorization: Bearer {wrong}||",
        s.at
    );
    answers.push(answer(raw(s.at, &head, b"")).unwrap());

    let refused = s.logged("GET /ops - - 401");
    assert!(refused.ends_with(" ms"), "{refused}");
    let log = s.log.lock().unwrap().join("\n");
    assert_eq!(log.lines().count(), answers.len());
    for secret in [TOKEN, wrong] {
        assert!(!log.contains(secret), "{log}");
        for r in &answers {
            assert!(!String::from_utf8_lossy(&r.body).contains(secret));
        }
        assert_eq!(
            files_with(&s.projects(), secret),
            [""; 0].map(PathBuf::from)
        );
    }
    // There was a trace and a journal to look in.
    let house = s.projects().join("house");
    assert!(fs::read_to_string(house.join("trace/http.jsonl"))
        .unwrap()
        .contains("probe.change"));
    assert_eq!(s.lines("house").len(), 2);
    assert_eq!(
        files_with(s.dir.path(), TOKEN),
        [s.dir.path().join("token")]
    );
    // The log says who asked for what, on one line whatever a client sends.
    assert!(log.contains("POST /call model.summary house 200"), "{log}");
    s.post(
        "/call",
        "",
        json!({"op": "x\n1", "project": "a\nb"})
            .to_string()
            .as_bytes(),
    );
    assert!(s.logged("404").contains("POST /call ? - 404"));
    s.get("/a\u{9b}2J");
    assert!(s.logged("2J").contains("GET /a?2J - - 404"));
}

#[test]
fn a_new_token_lets_in() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("made");
    new_token(&file).unwrap();
    let token = Token::read(&file).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.trim().len() >= TOKEN_MIN && token.is(text.trim()));
    let server = Server::bind("127.0.0.1:0", Settings::new(d.path(), token)).unwrap();
    let at: SocketAddr = server.url()[7..].parse().unwrap();
    thread::spawn(move || server.run());
    let head = format!(
        "GET /ops HTTP/1.1|Host: {at}|Authorization: Bearer {}||",
        text.trim()
    );
    assert_eq!(answer(raw(at, &head, b"")).unwrap().status, 200);
}

// ------------------------------------------------------------------ a lost reply

/// The server of `lost_reply_retry`: it loses the reply of a change to the request that
/// began it.
#[test]
#[ignore = "started by lost_reply_retry as a child process"]
fn child_server() {
    let Ok(dir) = std::env::var("SIKKATU_TEST_SERVER") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let (at, _) = begin(&dir, Limits::default());
    fs::write(dir.join("at.tmp"), at.to_string()).unwrap();
    fs::rename(dir.join("at.tmp"), dir.join("at")).unwrap();
    thread::sleep(LONG * 5);
}

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn lost_reply_retry() {
    let dir = tempfile::tempdir().unwrap();
    Store::create(&dir.path().join("projects/house"), &house_a()).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "child_server",
            "--exact",
            "--ignored",
            "--test-threads",
            "1",
        ])
        .env("SIKKATU_FAILPOINT", "drop-reply")
        .env("SIKKATU_TEST_SERVER", dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _child = Killed(child);
    let at = until(|| fs::read_to_string(dir.path().join("at")).ok());
    let s = Running {
        at: at.parse().unwrap(),
        log: Arc::default(),
        dir,
    };
    let of = |op: &str| {
        let lines = s.lines("house");
        lines.into_iter().filter(|l| l.op == op).collect::<Vec<_>>()
    };

    // By the skill `call-protocol`: the client knows the number of its last reply. The reply
    // of its change does not come, so it reads the journal from the next line on, finds its
    // call there, and does not send it again.
    let last = s.call("model.summary", json!({})).json()["seq"]
        .as_u64()
        .unwrap();
    let args = json!({"words": "mine"});
    let lost = ask(
        s.at,
        "POST /call",
        "",
        body("probe.change", args.clone()).as_bytes(),
    );
    assert!(answer(lost).is_none(), "the reply is lost");
    let v = s.call("ops.log", json!({"from": last + 1})).json();
    let found: Vec<&Value> = v["result"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["op"] == "probe.change" && l["args"] == args)
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["result"], "ok");
    assert_eq!(of("probe.change").len(), 1);

    // With a key it simply sends the call again: it is not made twice, and the reply of the
    // first comes.
    let again = || {
        let more = "Idempotency-Key: k-1|";
        ask(
            s.at,
            "POST /call",
            more,
            body("probe.change", json!({"ms": 50})).as_bytes(),
        )
    };
    assert!(answer(again()).is_none());
    let r = answer(again()).unwrap();
    assert_eq!((r.status, r.json()["ok"].clone()), (200, true.into()));
    let lines = of("probe.change");
    assert_eq!(lines.len(), 2);
    assert_eq!(r.json()["seq"], lines[1].seq);

    // A call that names the model the client has in mind is refused once it went through:
    // with the sketch in it the project has another model.
    let mut c = json!({"op": "project.new", "project": "new", "args": {"title": "t"}});
    let lost = ask(s.at, "POST /call", "", c.to_string().as_bytes());
    assert!(answer(lost).is_none());
    c = json!({"op": "model.summary", "project": "new"});
    let seen = s.post("/call", "", c.to_string().as_bytes()).json()["model_hash"].clone();
    let sketch = fs::read(repo().join("tests/sketch/s01.dxf")).unwrap();
    let blob = s.post("/blobs", "", &sketch).json()["blob"].clone();
    c = json!({"op": "sketch.read", "project": "new", "args": {"blob": blob},
        "model_hash": seen});
    let send = || ask(s.at, "POST /call", "", c.to_string().as_bytes());
    assert!(answer(send()).is_none());
    // The reply to this second call is lost as well: its outcome is in the journal.
    assert!(answer(send()).is_none());
    let lines = s.lines("new");
    let made: Vec<&str> = lines
        .iter()
        .filter(|l| l.op == "sketch.read")
        .map(|l| l.result.as_str())
        .collect();
    assert_eq!(made, ["ok", "model-changed"]);
}
