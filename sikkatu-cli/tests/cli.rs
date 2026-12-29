// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `sikkatu` binary: short commands from the registry, `@FILE` and `@@`, who makes a
//! call, the confirmation in the terminal, and the same reply through `dispatch`, through
//! the command line, through the server that `sikkatu serve` starts and by the protocol MCP
//! from `sikkatu mcp`.
//!
//! Calls run with stdin from `/dev/null` and stdout into a pipe, so they are the agent's.
//! A terminal is given by `script` (util-linux), which runs the command in a
//! pseudo-terminal.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sikkatu_cli::{flags_of, op_help, short_command};
use sikkatu_model::{from_json_str, to_canonical_line, Project};
use sikkatu_ops::{dispatch, Actor, Call, CallCode, Channel, Env, Journal, Line, Registry, Store};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_sikkatu")
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn house_a() -> Project {
    let p = repo().join("tests/fixtures/house-a/project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

/// house-a with its first journal line.
fn project(dir: &Path) {
    Store::create(dir, &house_a()).unwrap();
    let (code, out) = run(&["model", "summary", "--project", path(dir)], &[], None);
    assert_eq!(code, 0, "{out}");
}

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn lines(dir: &Path) -> Vec<Line> {
    Journal::new(dir).lines().unwrap()
}

/// Runs the binary with a pipe for stdout; returns the exit code and stdout.
fn run(args: &[&str], env: &[(&str, &str)], stdin: Option<&str>) -> (i32, String) {
    let (code, out, _) = run_all(args, env, stdin);
    (code, out)
}

/// The same, and stderr.
fn run_all(args: &[&str], env: &[(&str, &str)], stdin: Option<&str>) -> (i32, String, String) {
    let mut c = Command::new(bin());
    c.args(args)
        .env_remove("SIKKATU_AS_AGENT")
        .env_remove("SIKKATU_PROJECT")
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c.spawn().unwrap();
    if let Some(s) = stdin {
        child.stdin.take().unwrap().write_all(s.as_bytes()).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
        String::from_utf8_lossy(&o.stderr).to_string(),
    )
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Runs the binary in a pseudo-terminal (`script`); `input` is typed into it.
fn pty(args: &[&str], env: &[(&str, &str)], input: Option<&str>) -> (i32, String) {
    let line: Vec<String> = std::iter::once(bin())
        .chain(args.iter().copied())
        .map(quote)
        .collect();
    let mut c = Command::new("script");
    c.args(["-q", "-e", "-c", &line.join(" "), "/dev/null"])
        .env_remove("SIKKATU_AS_AGENT")
        .env_remove("SIKKATU_PROJECT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c
        .spawn()
        .expect("script (util-linux) gives the tests a terminal");
    {
        let mut stdin = child.stdin.take().unwrap();
        if let Some(s) = input {
            stdin.write_all(s.as_bytes()).unwrap();
        }
    }
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).replace('\r', ""),
    )
}

fn reply(out: &str) -> Value {
    let line = out
        .lines()
        .find(|l| l.starts_with('{'))
        .unwrap_or_else(|| panic!("no JSON in: {out}"));
    serde_json::from_str(line).unwrap()
}

fn cli_text(key: &str) -> String {
    cli_text_in("ru", key)
}

/// A text of the command line in the language of the file `data/messages_<lang>.json`.
fn cli_text_in(lang: &str, key: &str) -> String {
    let file = repo().join(format!("data/messages_{lang}.json"));
    let all: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    all["cli"][key].as_str().unwrap().to_string()
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}

// ------------------------------------------------------------------ short commands

#[test]
fn short_commands_match_registry() {
    for op in Registry::standard().ops() {
        let help = op_help(op);
        let (flags, objects) = flags_of(op);
        let schema = (op.schema)();
        for name in schema["properties"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|p| p.0)
        {
            let flag = format!("--{}", name.replace('_', "-"));
            if flags.iter().any(|f| &f.field == name) {
                assert!(help.contains(&flag), "{}: no {flag} in\n{help}", op.name);
            } else {
                assert!(objects.contains(name), "{}: {name}", op.name);
                assert!(help.contains(name.as_str()), "{}: {name}", op.name);
            }
        }
        let cmd = short_command(op.name);
        let mut args: Vec<&str> = cmd.split(' ').collect();
        args.push("--help");
        let (code, out) = run(&args, &[], None);
        assert_eq!((code, out.as_str()), (0, help.as_str()), "{}", op.name);
    }

    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    project(&p);
    // `@FILE` reads the value from a file.
    let file = d.path().join("pointer.txt");
    fs::write(&file, "/meta/title").unwrap();
    let at = format!("@{}", path(&file));
    let (code, out) = run(
        &["model", "get", "--project", path(&p), "--pointer", &at],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(reply(&out)["result"]["value"], json!(house_a().meta.title));
    // `@@` is a literal `@`: the refused arguments are journaled as given.
    let (code, out) = run(
        &["model", "get", "--project", path(&p), "--pointer", "@@x"],
        &[],
        None,
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(reply(&out)["error"]["code"], "bad-args");
    assert_eq!(lines(&p).last().unwrap().args, json!({"pointer": "@x"}));
    // `--args` from a file and from stdin.
    let args_file = d.path().join("args.json");
    fs::write(&args_file, r#"{"limit": 2}"#).unwrap();
    let at = format!("@{}", path(&args_file));
    let (code, out) = run(
        &["call", "ops.log", "--project", path(&p), "--args", &at],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(reply(&out)["result"]["lines"].as_array().unwrap().len(), 2);
    let (code, out) = run(
        &["call", "ops.log", "--project", path(&p), "--args", "-"],
        &[],
        Some(r#"{"limit": 1}"#),
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(reply(&out)["result"]["lines"].as_array().unwrap().len(), 1);
    // The project from the current directory, then from SIKKATU_PROJECT.
    let (code, out) = run(&["ops", "verify"], &[("SIKKATU_PROJECT", path(&p))], None);
    assert_eq!(code, 0, "{out}");
    let o = Command::new(bin())
        .args(["ops", "verify"])
        .current_dir(&p)
        .env_remove("SIKKATU_PROJECT")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
}

#[test]
fn catalog_from_the_binary() {
    let names: Vec<&str> = Registry::standard().ops().iter().map(|o| o.name).collect();
    let (code, out) = run(&["call", "ops.catalog", "--json"], &[], None);
    assert_eq!(code, 0, "{out}");
    let listed: Vec<String> = reply(&out)["result"]["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["op"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(listed, names);
    // In a terminal: one line per operation, with its description.
    let (code, out) = pty(&["ops", "catalog"], &[], None);
    assert_eq!(code, 0, "{out}");
    for op in Registry::standard().ops() {
        let desc = sikkatu_ops::op_description(op.name).unwrap();
        assert!(
            out.lines()
                .any(|l| l.contains(&format!("{} ", op.name)) && l.contains(desc)),
            "{} in\n{out}",
            op.name
        );
    }
}

// ------------------------------------------------------------------ who makes a call

#[test]
fn actor_not_settable() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    project(&p);
    let actor = |p: &Path| lines(p).last().unwrap().actor;
    // Without a terminal no variable makes the call a user's.
    let (code, _) = run(
        &["model", "summary", "--project", path(&p)],
        &[("SIKKATU_AS_AGENT", "0"), ("SIKKATU_ACTOR", "user")],
        None,
    );
    assert_eq!((code, actor(&p)), (0, Actor::Agent));
    // No flag sets it either: the command is refused before the project is opened.
    let before = lines(&p).len();
    let (code, out) = run(
        &["model", "summary", "--project", path(&p), "--actor", "user"],
        &[],
        None,
    );
    assert_eq!(code, 2);
    assert_eq!(reply(&out)["error"]["data"]["reason"], "cli-flag-unknown");
    assert_eq!(lines(&p).len(), before);
    // Nor an argument.
    let (code, out) = run(
        &[
            "call",
            "model.summary",
            "--project",
            path(&p),
            "--args",
            r#"{"actor": "user"}"#,
        ],
        &[],
        None,
    );
    assert_eq!(code, 2);
    assert_eq!(reply(&out)["error"]["code"], "bad-args");
    assert_eq!(actor(&p), Actor::Agent);
    // Nor a field of the call.
    let e = Call::parse(r#"{"op": "model.summary", "actor": "user"}"#).unwrap_err();
    assert_eq!(e.code, CallCode::BadRequest);
    // In a terminal the call is the user's, and --as-agent or SIKKATU_AS_AGENT=1 lower it.
    let summary = ["model", "summary", "--project", path(&p)];
    let (code, out) = pty(&summary, &[], None);
    assert_eq!((code, actor(&p)), (0, Actor::User), "{out}");
    let mut lowered = summary.to_vec();
    lowered.push("--as-agent");
    let (code, _) = pty(&lowered, &[], None);
    assert_eq!((code, actor(&p)), (0, Actor::Agent));
    let (code, _) = pty(&summary, &[("SIKKATU_AS_AGENT", "1")], None);
    assert_eq!((code, actor(&p)), (0, Actor::Agent));
}

#[test]
fn cli_actor_pipe() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    project(&p);
    // Into a pipe the call is the agent's: an irreversible operation is refused.
    let (code, out) = run(
        &[
            "call",
            "project.delete",
            "--project",
            path(&p),
            "--reason",
            "gone",
        ],
        &[],
        None,
    );
    assert_eq!(code, 4, "{out}");
    assert_eq!(reply(&out)["error"]["code"], "gate-blocked");
    assert!(p.join("project.json").exists());
    // In a terminal with --json the reply is JSON and the call stays the user's.
    let (code, out) = pty(
        &["model", "summary", "--project", path(&p), "--json"],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(reply(&out)["op"], "model.summary");
    assert_eq!(lines(&p).last().unwrap().actor, Actor::User);
}

#[test]
fn confirmation_phrase_from_the_terminal() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("house");
    project(&p);
    let phrase = cli_text("phrase_irreversible").replace("{name}", "house");
    let del = [
        "project",
        "delete",
        "--project",
        path(&p),
        "--reason",
        "gone",
        "--json",
    ];
    let (code, out) = pty(&del, &[], Some("no\n"));
    assert_eq!(code, 4, "{out}");
    assert_eq!(reply(&out)["error"]["data"]["reason"], "confirm-declined");
    assert!(p.join("project.json").exists());
    let (code, out) = pty(&del, &[], Some(&format!("{phrase}\n")));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&phrase), "the phrase is shown: {out}");
    assert!(!p.exists());
}

// ------------------------------------------------------------------ the same reply

/// A `Reply` as its bytes came, but for the time it took: `timing_ms`, its last field.
fn timeless(reply: &str) -> String {
    let reply = reply.trim_end();
    match reply.split_once(",\"timing_ms\":") {
        Some((before, _)) => format!("{before}}}"),
        None => reply.to_string(),
    }
}

#[test]
fn same_reply_all_channels() {
    let d = tempfile::tempdir().unwrap();
    let template = d.path().join("template");
    project(&template);
    let calls: Vec<(&str, Value, Option<&str>)> = vec![
        ("ops.catalog", json!({}), None),
        ("model.summary", json!({}), None),
        ("model.get", json!({"id": "wal-1"}), None),
        ("model.list", json!({"kind": "wal", "limit": 5}), None),
        ("ops.verify", json!({}), None),
        ("ops.log", json!({"limit": 500}), None),
        ("ops.log", json!({}), None),
        ("verify.all", json!({}), None),
        ("sketch.remove", json!({"room": "none"}), None),
        ("project.delete", json!({}), Some("gone")),
        ("no.such", json!({}), None),
    ];
    let server = Serving::start(d.path(), "127.0.0.1:0");
    let mut client = Speaking::start(d.path(), &[]);
    // Without a terminal both are the agent's on the command line, as all are through the
    // servers.
    let env = Env::new(Actor::Agent, Channel::Cli);
    for (i, (op, args, reason)) in calls.iter().enumerate() {
        let [a, b, c, m] = ["a", "b", "c", "m"].map(|n| d.path().join(format!("{n}{i}")));
        for copy in [&a, &b, &c, &m] {
            copy_dir(&template, copy);
        }
        let mut call = Call::new(op);
        call.args = args.clone();
        call.project = Some(path(&a).to_string());
        call.reason = reason.map(str::to_string);
        let direct = dispatch(&call, &env);

        let args_text = args.to_string();
        let mut cli = vec![
            "call",
            op,
            "--project",
            path(&b),
            "--args",
            &args_text,
            "--json",
        ];
        if let Some(r) = reason {
            cli.extend(["--reason", r]);
        }
        let (code, out) = run(&cli, &[], None);
        assert_eq!(timeless(&out), timeless(&direct.to_json()), "{op}");
        assert_eq!(code, direct.exit_code(), "{op}");

        call.project = Some(format!("c{i}"));
        let body = serde_json::to_string(&call).unwrap();
        let (status, out) = server.post("/call", &body);
        assert_eq!(timeless(&out), timeless(&direct.to_json()), "{op}");
        assert_eq!(status, direct.http_status(), "{op}");
        // The journals tell the same, but for the way the call came.
        let kept = |p: &Path| {
            let last = lines(p).pop().unwrap();
            (last.op, last.args, last.actor, last.result, last.after)
        };
        assert_eq!((kept(&a), kept(&a)), (kept(&b), kept(&c)), "{op}");

        // By MCP only what is open to the agent is there at all.
        let mut arguments = args.clone();
        arguments["project"] = format!("m{i}").into();
        let answer = client.call(&op.replace('.', "_"), arguments);
        if !Registry::standard().get(op).is_some_and(|o| o.agent) {
            assert_eq!(answer["error"]["data"]["code"], "unknown-op", "{op}");
            continue;
        }
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().unwrap();
        assert_eq!(timeless(text), timeless(&direct.to_json()), "{op}");
        assert_eq!(result["isError"], !direct.ok, "{op}");
        assert_eq!(result["structuredContent"], reply(text), "{op}");
        assert_eq!(kept(&m), kept(&a), "{op}");
    }
}

// ------------------------------------------------------------------ the server

/// `sikkatu serve` with a token of its own, until it is dropped.
struct Serving {
    child: Child,
    /// Where it said it answers.
    at: String,
    token: String,
    /// The line it said it with, and where its log goes.
    ready: String,
    log: PathBuf,
}

impl Serving {
    /// A server of the projects in `dir`, listening at `address`.
    fn start(dir: &Path, address: &str) -> Serving {
        let log = fs::File::create(dir.join("the.log")).unwrap();
        Serving::with_log(dir, address, log.into())
    }

    fn with_log(dir: &Path, address: &str, log: Stdio) -> Serving {
        let file = dir.join("the.token");
        if !file.exists() {
            assert_eq!(run(&["token", "new", path(&file)], &[], None).0, 0);
        }
        let mut child = Command::new(bin())
            .args(["serve", "--http", address, "--token-file", path(&file)])
            .args(["--projects-dir", path(dir)])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        let (_, rest) = ready.split_once("http://").unwrap();
        Serving {
            child,
            at: rest.split(". ").next().unwrap().to_string(),
            token: fs::read_to_string(&file).unwrap().trim().to_string(),
            ready,
            log: dir.join("the.log"),
        }
    }

    /// The status and the body of the answer to a `POST` of `body`.
    fn post(&self, to: &str, body: &str) -> (u16, String) {
        let mut c = TcpStream::connect(&self.at).unwrap();
        write!(
            c,
            "POST {to} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{body}",
            self.at,
            self.token,
            body.len()
        )
        .unwrap();
        let mut all = String::new();
        c.read_to_string(&mut all).unwrap();
        let (head, body) = all.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, body.to_string())
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn serve_starts_only_where_it_may() {
    let d = tempfile::tempdir().unwrap();
    let token = d.path().join("token");
    let refused = |more: &[&str]| {
        let must = ["serve", "--token-file", path(&token), "--projects-dir"];
        let args = [&must[..], &[path(d.path())], more].concat();
        let (code, out) = run(&args, &[], None);
        let v = reply(&out);
        assert_eq!((code, &v["op"]), (2, &json!("serve")), "{out}");
        assert_eq!(v["error"]["code"], "bad-request");
        v["error"]["data"]["reason"].as_str().unwrap().to_string()
    };
    assert_eq!(refused(&[]), "token-missing");
    let (code, out) = run(&["token", "new", path(&token)], &[], None);
    assert_eq!(code, 0, "{out}");
    // It tells where the token is and not what it is, and makes no second one there.
    let secret = fs::read_to_string(&token).unwrap();
    assert!(out.contains(path(&token)) && !out.contains(secret.trim()));
    let (code, out) = run(&["token", "new", path(&token)], &[], None);
    assert_eq!(code, 2, "{out}");
    assert_eq!(reply(&out)["error"]["data"]["reason"], "token-exists");
    assert_eq!(fs::read_to_string(&token).unwrap(), secret);

    for address in ["0.0.0.0:0", "192.168.1.2:8790", "[::]:0", "localhost:0"] {
        assert_eq!(refused(&["--http", address]), "serve-address", "{address}");
    }
    let nowhere = d.path().join("none");
    assert_eq!(
        refused(&["--projects-dir", path(&nowhere)]),
        "serve-projects-dir"
    );
    assert_eq!(refused(&["--projects-dir", "/proc"]), "cannot-write");
    assert_eq!(refused(&["--llm", "maybe"]), "llm-invalid");
    let first = Serving::start(d.path(), "127.0.0.1:0");
    assert_eq!(refused(&["--http", &first.at]), "serve-taken");
    let open = std::os::unix::fs::PermissionsExt::from_mode(0o644);
    fs::set_permissions(&token, open).unwrap();
    assert_eq!(refused(&[]), "token-mode");
}

/// What the server prints: where it answers, then a line about every request, the token in
/// none of them; and how its calls went is told by the trace of their session.
#[test]
fn serve_says_what_it_does_and_no_token() {
    let d = tempfile::tempdir().unwrap();
    project(&d.path().join("house"));
    let s = Serving::start(d.path(), "127.0.0.1:0");
    let dir = path(d.path());
    let want = cli_text("serve_ready")
        .replace("{url}", &format!("http://{}", s.at))
        .replace("{dir}", dir);
    assert_eq!(s.ready.trim_end(), want);
    let call = json!({"op": "model.summary", "project": "house"}).to_string();
    assert_eq!(s.post("/call", &call).0, 200);
    let told = json!({"op": "model.summary", "project": "house", "reason": s.token});
    assert_eq!(s.post("/call", &told.to_string()).0, 400);
    assert_eq!(s.post(&format!("/{}", s.token), "").0, 400);
    // The log is written beside the calls: its last line comes in a moment.
    let end = Instant::now() + Duration::from_secs(60);
    let log = loop {
        let log = fs::read_to_string(&s.log).unwrap();
        if log.lines().count() >= 3 || Instant::now() > end {
            break log;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(log.lines().count(), 3, "{log}");
    assert!(
        log.contains(" POST /call model.summary house 200 "),
        "{log}"
    );
    assert!(!log.contains(&s.token), "{log}");

    let house = d.path().join("house");
    let summary = ["trace", "summary", "--session", "http", "--project"];
    let (code, out) = run(&[&summary[..], &[path(&house)]].concat(), &[], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  model.summary "), "{out}");
    assert_eq!(lines(&house).last().unwrap().channel, Channel::Http);
}

/// A program that starts the server and never reads what it says stops no call.
#[test]
fn a_log_that_nobody_reads_holds_no_call() {
    let d = tempfile::tempdir().unwrap();
    let s = Serving::with_log(d.path(), "127.0.0.1:0", Stdio::piped());
    let path = format!("/{}", "a".repeat(200));
    // More lines than the pipe takes and the server keeps.
    for _ in 0..1500 {
        assert_eq!(s.post(&path, "").0, 404);
    }
}

/// A server that works by itself (PR 6.9), stopped when this is dropped.
struct Apart {
    at: String,
    token: PathBuf,
}

impl Apart {
    fn stop(&self) -> (i32, String) {
        let to = ["--http", &self.at, "--token-file", path(&self.token)];
        run(&[&["serve", "--stop"], &to[..]].concat(), &[], None)
    }
}

impl Drop for Apart {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// `serve --detach` comes back once the server answers, and the server outlives whoever
/// started it. Asked for again it is a success as well, and no second server; `--stop` ends
/// it.
#[test]
fn a_server_works_by_itself() {
    use std::os::unix::process::CommandExt;
    let d = tempfile::tempdir().unwrap();
    project(&d.path().join("house"));
    let token = d.path().join("token");
    assert_eq!(run(&["token", "new", path(&token)], &[], None).0, 0);
    let log = d.path().join("the.log");
    fs::write(&log, vec![b'x'; 1024 * 1024 + 1]).unwrap();
    let args = |address: &str, dir: &Path| -> Vec<String> {
        ["serve", "--http", address, "--token-file", path(&token)]
            .into_iter()
            .chain(["--projects-dir", path(dir), "--detach", path(&log)])
            .map(str::to_string)
            .collect()
    };
    // Started as Operit starts it: by a shell whose whole group is stopped after a while.
    let mut shell = Command::new("sh")
        .args(["-c", "\"$@\"; echo; sleep 600", "sh", bin()])
        .args(args("127.0.0.1:0", d.path()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .unwrap();
    let mut said = String::new();
    BufReader::new(shell.stdout.take().unwrap())
        .read_line(&mut said)
        .unwrap();
    let (_, rest) = said.split_once("http://").unwrap();
    let server = Apart {
        at: rest.split(". ").next().unwrap().to_string(),
        token: token.clone(),
    };
    let group = format!("-{}", shell.id());
    let kill = Command::new("kill").args(["-9", "--", &group]).status();
    assert!(kill.unwrap().success());
    shell.wait().unwrap();

    let stop = format!(
        "sikkatu serve --stop --http {} --token-file {}",
        server.at,
        path(&token)
    );
    let want = cli_text("serve_apart")
        .replace("{url}", &format!("http://{}", server.at))
        .replace("{dir}", path(d.path()))
        .replace("{stop}", &stop);
    assert_eq!(said.trim_end(), want);
    let run_of = || {
        let (_, health) = get(&server.at, "/health");
        serde_json::from_str::<Value>(&health).unwrap()["run"].clone()
    };
    let one = run_of();
    // The log that had grown too long was put aside, and goes on with this server's.
    assert!(d.path().join("the.log.old").is_file());
    let again: Vec<String> = args(&server.at, d.path());
    let again: Vec<&str> = again.iter().map(String::as_str).collect();
    let (code, out) = run(&again, &[], None);
    assert_eq!((code, out.trim_end()), (0, want.as_str()));
    assert_eq!(run_of(), one);
    // The log is written beside the answers: its last line comes in a moment.
    let end = Instant::now() + Duration::from_secs(60);
    let found = " GET /projects project.list - 200 ";
    while !fs::read_to_string(&log).unwrap().contains(found) {
        assert!(Instant::now() < end, "the log has no line of the request");
        std::thread::sleep(Duration::from_millis(10));
    }
    // The server of other projects is not taken for this one.
    let other = tempfile::tempdir().unwrap();
    let another = args(&server.at, other.path());
    let another: Vec<&str> = another.iter().map(String::as_str).collect();
    let (code, out) = run(&another, &[], None);
    assert_eq!(code, 2);
    assert_eq!(reply(&out)["error"]["data"]["reason"], "serve-other");
    // What is in its way is told as without the flag.
    let none = args("127.0.0.1:0", &d.path().join("none"));
    let none: Vec<&str> = none.iter().map(String::as_str).collect();
    let (code, out) = run(&none, &[], None);
    assert_eq!(code, 2);
    assert_eq!(reply(&out)["error"]["data"]["reason"], "serve-projects-dir");

    let (code, out) = server.stop();
    assert_eq!(
        (code, out.trim_end()),
        (0, cli_text("serve_stopped").as_str())
    );
    let (code, out) = server.stop();
    assert_eq!(code, 2);
    assert_eq!(reply(&out)["error"]["data"]["reason"], "serve-none");
}

/// The status and the body of the answer to a `GET` without a token.
fn get(at: &str, what: &str) -> (u16, String) {
    let mut c = TcpStream::connect(at).unwrap();
    write!(c, "GET {what} HTTP/1.1\r\nHost: {at}\r\n\r\n").unwrap();
    let mut all = String::new();
    c.read_to_string(&mut all).unwrap();
    let (head, body) = all.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_string())
}

// ------------------------------------------------------------------ the server of MCP

/// `sikkatu mcp` with the client that started it; the client kills it when it is dropped.
struct Speaking {
    child: Child,
    from: BufReader<ChildStdout>,
}

impl Speaking {
    /// A server of the projects in `dir`, with the flags `more`.
    fn start(dir: &Path, more: &[&str]) -> Speaking {
        Speaking::with_log(dir, more, Stdio::null())
    }

    fn with_log(dir: &Path, more: &[&str], log: Stdio) -> Speaking {
        let mut child = Command::new(bin())
            .args(["mcp", "--projects-dir", path(dir)])
            .args(more)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .unwrap();
        let from = BufReader::new(child.stdout.take().unwrap());
        Speaking { child, from }
    }

    fn say(&mut self, message: &Value) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    /// The next answer.
    fn next(&mut self) -> Value {
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        reply(&line)
    }

    /// The answer to a call of the tool `name`.
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        self.say(&tool(1, name, arguments));
        self.next()
    }
}

impl Drop for Speaking {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn tool(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": {"name": name, "arguments": arguments}})
}

/// On stdout there are the messages of the protocol, each on a line, and nothing else.
#[test]
fn mcp_stdout_clean() {
    let d = tempfile::tempdir().unwrap();
    project(&d.path().join("house"));
    let dir = path(d.path());
    let house = json!({"project": "house"});
    let said = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2025-11-25"}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!("a word"),
        tool(2, "model_summary", house.clone()),
        tool(3, "solve_run", house.clone()),
        tool(4, "no_such", house),
    ];
    let said: Vec<String> = said.iter().map(Value::to_string).collect();
    let start = ["mcp", "--projects-dir", dir];
    // The client closes the input at once: what it has asked for is answered all the same.
    let (code, out, log) = run_all(&start, &[], Some(&said.join("\n")));
    assert_eq!(code, 0, "{log}");
    let mut ids = Vec::new();
    for line in out.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        assert_eq!(v["jsonrpc"], "2.0", "{line}");
        assert!(v["result"].is_object() != v["error"].is_object(), "{line}");
        ids.push(v["id"].as_u64().unwrap_or(0));
    }
    ids.sort_unstable();
    assert_eq!(ids, [0, 1, 2, 3, 4]);
    // The log has a line about each of them, and it is on stderr.
    assert_eq!(log.lines().count(), said.len(), "{log}");
    assert!(log.contains(" mcp model.summary house 200 "), "{log}");

    // Why there is no server is told there as well.
    let nowhere = path(d.path()).to_string() + "/none";
    for (more, about) in [
        (["--projects-dir", nowhere.as_str()], nowhere.as_str()),
        (["--projects-dir", "/proc"], "/proc"),
        (["--llm", "maybe"], "live"),
        (["--wait", "soon"], "--wait"),
        (["--http", "127.0.0.1:1"], "--http"),
    ] {
        let (code, out, log) = run_all(&[&start[..], &more].concat(), &[], Some(""));
        assert_eq!(out, "", "{more:?}");
        assert!(code == 2 && log.contains(about), "{more:?}: {code} {log}");
    }
    // A person who starts it in a terminal is told what waits there, and can end it.
    let (code, out) = pty(&start, &[], Some("\u{4}"));
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&cli_text("mcp_terminal")), "{out}");
}

/// A client that never reads the log is answered all the same, and its server ends with it.
#[test]
fn mcp_log_that_nobody_reads_holds_nothing() {
    let d = tempfile::tempdir().unwrap();
    let mut client = Speaking::with_log(d.path(), &[], Stdio::piped());
    // More lines than the pipes take and the server keeps.
    let odd = json!({"jsonrpc": "2.0", "id": 1, "method": "a".repeat(200)});
    for _ in 0..2500 {
        client.say(&odd);
        assert_eq!(client.next()["error"]["code"], -32601);
    }
    drop(client.child.stdin.take());
    let end = Instant::now() + Duration::from_secs(60);
    let code = loop {
        if let Some(status) = client.child.try_wait().unwrap() {
            break status.code();
        }
        assert!(Instant::now() < end, "it does not end");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(code, Some(0));
}

/// A client kills the program it has started, and its next one starts another: the calls go
/// on, and the next program knows how they ended.
#[test]
fn mcp_job_survives_restart() {
    let d = tempfile::tempdir().unwrap();
    let house = d.path().join("house");
    project(&house);
    // Changes are made one after another: the last of these has not begun when the program is
    // killed.
    let mut client = Speaking::start(d.path(), &["--wait", "0"]);
    let build = tool(1, "loads_build", json!({"project": "house"}));
    (0..4).for_each(|_| client.say(&build));
    let told: Vec<Value> = (0..4)
        .map(|_| client.next()["result"]["structuredContent"].take())
        .collect();
    drop(client);

    let mut client = Speaking::start(d.path(), &[]);
    let (mut seqs, mut later) = (Vec::new(), 0);
    for mut said in told {
        if said["job"].is_string() {
            assert_eq!(said["state"], "running");
            let mut answer = client.call("job_get", json!({"job": said["job"]}));
            let mut done = answer["result"]["structuredContent"].take();
            assert_eq!(
                (&done["state"], &done["job"]),
                (&json!("done"), &said["job"])
            );
            said = done["reply"].take();
            later += 1;
        }
        assert_eq!(
            (&said["ok"], &said["op"]),
            (&json!(true), &json!("loads.build"))
        );
        seqs.push(said["seq"].as_u64().unwrap());
    }
    assert!(
        later > 0,
        "every call was over before the program was killed"
    );
    seqs.sort_unstable();
    let made = lines(&house).into_iter().filter(|l| l.op == "loads.build");
    let made: Vec<u64> = made.map(|l| l.seq).collect();
    assert_eq!(made, seqs);
}

// ------------------------------------------------------------------ output and exit codes

#[test]
fn terminal_output_is_russian_and_json_is_one_line() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    project(&p);
    let (code, out) = pty(&["ops", "verify", "--project", path(&p)], &[], None);
    assert_eq!(code, 0);
    let head = cli_text("ok")
        .replace("{op}", "ops.verify")
        .replace("{seq}", &lines(&p).last().unwrap().seq.to_string());
    assert!(out.starts_with(&head), "{out}");
    let (code, out) = pty(
        &["ops", "log", "--project", path(&p), "--limit", "500"],
        &[],
        None,
    );
    assert_eq!(code, 2);
    let failed = cli_text("failed").replace("{op}", "ops.log");
    assert!(
        out.starts_with(failed.split("{message}").next().unwrap()),
        "{out}"
    );
    let (code, out) = run(&["ops", "verify", "--project", path(&p)], &[], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 1);
    reply(&out);
    let (code, out) = run(&["no", "such"], &[], None);
    assert_eq!(
        (code, reply(&out)["error"]["code"].clone()),
        (2, json!("unknown-op"))
    );
    let (code, out) = run(&[], &[], None);
    assert_eq!(code, 0);
    assert!(out.contains("sikkatu ops log"), "{out}");
}

/// The terminal speaks the language of the project (PR 3.17): English once the brief is
/// read from English words, and the reply in JSON is the same in every language.
#[test]
fn terminal_output_is_in_the_language_of_the_project() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    let (code, out) = run(
        &[
            "call",
            "project.new",
            "--project",
            path(&p),
            "--args",
            r#"{"title":"t"}"#,
        ],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    let args = json!({"text": "A one-storey house of 90 m2 with two bedrooms."}).to_string();
    let (code, out) = run(
        &[
            "call",
            "brief.parse",
            "--project",
            path(&p),
            "--args",
            &args,
            "--llm",
            "off",
        ],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    let (code, out) = pty(&["ops", "verify", "--project", path(&p)], &[], None);
    assert_eq!(code, 0);
    let head = cli_text_in("en", "ok")
        .replace("{op}", "ops.verify")
        .replace("{seq}", &lines(&p).last().unwrap().seq.to_string());
    assert!(out.starts_with(&head), "{out}");
    assert_ne!(cli_text_in("en", "ok"), cli_text("ok"));
}

/// `sikkatu answer read` in a terminal (PR 3.18): the variant chosen, the marks, a remark
/// with its room, and the command that builds the variant.
#[test]
fn an_answer_to_the_variants_in_a_terminal() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    let call = |op: &str, args: Value| {
        let args = args.to_string();
        let args = [
            "call",
            op,
            "--project",
            path(&p),
            "--args",
            &args,
            "--llm",
            "off",
        ];
        let (code, out) = run(&args, &[], None);
        assert_eq!(code, 0, "{out}");
        reply(&out)["result"].clone()
    };
    call("project.new", json!({"title": "t"}));
    let words = "A one-storey house of about 120 m2 with two bedrooms, a living room and a \
                 kitchen. The plot is 20 by 30 m, the road on the south side.";
    call("brief.parse", json!({"text": words}));
    let hash = call("brief.summary", json!({}))["summary_hash"].clone();
    call(
        "brief.confirm",
        json!({"summary_hash": hash, "owner_reply": "yes"}),
    );
    let made = call("plan.generate", json!({"variants": 2}));
    let made = made["run"].as_str().unwrap();
    // The form of SikkatuCAD; the sheet it names is another one.
    let answer = json!({
        "format": "sikkatucad-answer", "version": 1, "sheet": {"name": "s.dxf", "sha256": ""},
        "run": made, "choice": "c2",
        "variants": [{"id": "c1", "score": null, "remark": null},
                     {"id": "c2", "score": 4, "remark": "Good."}],
        "notes": [{"variant": "c2", "storey": 1, "near": "Kitchen", "at": [1, 2],
                   "text": "A door here."}],
        "text": "", "language": "en", "time": "2026-12-22T17:11:09Z", "app": "1.3.5",
    });
    fs::create_dir_all(p.join("inputs")).unwrap();
    fs::write(p.join("inputs/a.answer.json"), answer.to_string()).unwrap();
    let args = [
        "answer",
        "read",
        "--project",
        path(&p),
        "--file",
        "inputs/a.answer.json",
    ];
    let (code, out) = pty(&args, &[], None);
    assert_eq!(code, 0, "{out}");
    let choice = cli_text_in("en", "answer_choice").replace("{id}", "c2");
    let head = cli_text_in("en", "answer_head").replace("{run}", made);
    for line in [
        format!("{head} {choice}"),
        "  c1: mark \u{2014}".to_string(),
        "  c2: mark 4 \u{2014} Good.".to_string(),
        "  c2, 1, Kitchen: A door here.".to_string(),
    ] {
        assert!(out.lines().any(|l| l == line), "{line:?} in {out}");
    }
    // The last line has the command as it is typed.
    let next = out.lines().last().unwrap();
    let typed = next.split("sikkatu ").nth(1).unwrap();
    assert_eq!(typed, format!("plan apply --run {made} --candidate c2"));
    let mut args: Vec<&str> = typed.split(' ').collect();
    args.extend(["--project", path(&p)]);
    let (code, out) = run(&args, &[], None);
    assert_eq!(code, 0, "{out}");
}

/// `sikkatu chat --input` of the dialogue c03 in English (PR 3.17): every line, the
/// replies of the user among them, is in English, as in `tests/chat/c03.transcript.txt`.
#[test]
fn chat_in_english_gives_its_transcript() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c03");
    let chat = repo().join("tests/chat");
    let replay = format!("replay:{}", chat.join("c03.replay.json").display());
    let (code, out) = run(
        &[
            "chat",
            "--project",
            path(&p),
            "--llm",
            &replay,
            "--input",
            path(&chat.join("c03.in")),
        ],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        out,
        fs::read_to_string(chat.join("c03.transcript.txt")).unwrap()
    );
}

// ------------------------------------------------------------------ verify

/// The reply without what changes from run to run: `timing_ms` (of the reply and of the
/// answer) and `seq`, the number of the journal line.
fn steady(out: &str) -> String {
    let mut r = reply(out);
    let o = r.as_object_mut().unwrap();
    o.remove("timing_ms");
    o.remove("seq");
    r["result"].as_object_mut().unwrap().remove("timing_ms");
    to_canonical_line(&r).unwrap()
}

/// `sikkatu verify` (`verify.all`): house-a has no `error`, two runs give the same bytes
/// but `timing_ms` and `seq`, `--scope` takes one area, and a model with an `error`
/// exits with 1, its findings listed in Russian in a terminal.
#[test]
fn verify_command() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    project(&p);
    let mut seen = Vec::new();
    for _ in 0..2 {
        let (code, out) = run(&["verify", "--project", path(&p)], &[], None);
        assert_eq!(code, 0, "{out}");
        assert_eq!(reply(&out)["op"], "verify.all");
        assert_eq!(reply(&out)["stats"]["errors"], 0);
        seen.push(steady(&out));
    }
    assert_eq!(seen[0], seen[1]);
    let (code, out) = run(
        &["verify", "--project", path(&p), "--scope", "struct"],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        reply(&out)["result"]["checks_run"],
        json!([
            "schema",
            "norm-data",
            "stale-struct",
            "load-path",
            "lateral",
            "continuity",
            "piles",
            "floating",
            "bearing",
            "overlap",
            "relations"
        ])
    );
    assert_eq!(lines(&p).last().unwrap().args, json!({"scope": "struct"}));
    let (code, out) = pty(&["verify", "--project", path(&p)], &[], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&cli_text("verify_clean")), "{out}");

    let broken = d.path().join("broken");
    let mut v = serde_json::to_value(house_a()).unwrap();
    v["arch"]["walls"][0]["level"] = json!("lvl-99");
    Store::create(&broken, &sikkatu_model::from_value(&v).unwrap()).unwrap();
    let (code, out) = run(&["verify", "--project", path(&broken)], &[], None);
    assert_eq!(code, 1, "{out}");
    let r = reply(&out);
    assert_eq!(r["ok"], true);
    assert!(r["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["code"] == "ref-missing"));
    let (code, out) = pty(&["verify", "--project", path(&broken)], &[], None);
    assert_eq!(code, 1, "{out}");
    let error_line = format!("  {} ref-missing: ", cli_text("severity_error"));
    assert!(out.contains(&error_line), "{out}");
    assert!(!out.contains(&cli_text("verify_clean")), "{out}");
}

// ------------------------------------------------------------------ export

/// `sikkatu export --only ifc` (`export.all`): the release in `out/`, a part without a
/// writer refused, the Russian summary in a terminal; `sikkatu verify --scope export` on
/// the spoiled release of `tests/fixtures/bad/ifc-roundtrip-mismatch/` gives exactly
/// that code and exits with 1.
#[test]
fn export_command() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    project(&p);
    let (code, out) = run(
        &["export", "--only", "ifc", "--project", path(&p)],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    let r = reply(&out);
    assert_eq!(r["op"], "export.all");
    assert_eq!(r["result"]["files"][0]["path"], "model.ifc");
    let ifc = fs::read(p.join("out/model.ifc")).unwrap();
    assert_eq!(r["result"]["files"][0]["bytes"], ifc.len());
    let (code, out) = run(
        &["export", "--only", "report", "--project", path(&p)],
        &[],
        None,
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(reply(&out)["error"]["data"]["reason"], "export-no-writer");
    let (code, out) = pty(&["export", "--project", path(&p)], &[], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&cli_text("export_head")), "{out}");
    assert!(out.contains("model.ifc"), "{out}");
    // Without cadtool the terminal says SikkatuCAD did not check the file; with it, that
    // its core built every element.
    assert!(out.contains(&cli_text("export_mesh_skipped")), "{out}");
    let tools = p.join("inputs/local/tools.json");
    fs::create_dir_all(tools.parent().unwrap()).unwrap();
    let stub = repo().join("tests/stub/cadtool-ok").canonicalize().unwrap();
    fs::write(&tools, json!({"cadtool": stub}).to_string()).unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tools, fs::Permissions::from_mode(0o600)).unwrap();
    }
    let (code, out) = pty(&["export", "--project", path(&p)], &[], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&cli_text("export_mesh_ran")), "{out}");
    fs::remove_file(&tools).unwrap();
    // The release reads back: verify checks it.
    let (code, out) = run(
        &["verify", "--scope", "export", "--project", path(&p)],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        reply(&out)["result"]["checks_run"],
        json!(["schema", "export"])
    );

    let spoiled = d.path().join("spoiled");
    project(&spoiled);
    copy_dir(
        &repo().join("tests/fixtures/bad/ifc-roundtrip-mismatch/out"),
        &spoiled.join("out"),
    );
    let (code, out) = run(
        &["verify", "--scope", "export", "--project", path(&spoiled)],
        &[],
        None,
    );
    assert_eq!(code, 1, "{out}");
    let codes: Vec<Value> = reply(&out)["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["code"].clone())
        .collect();
    assert_eq!(codes, [json!("ifc-roundtrip-mismatch")]);
}

/// `sikkatu chat --input` (PR 3.6): the dialogue c01 from its records, with the clock and
/// the id of this run. What the user reads is `tests/chat/c01.transcript.txt` byte for
/// byte (the requests to the model hold no time and no id); the journal has the lines of
/// `c01.expected.jsonl` by `seq`, `op`, `actor` and `result` (its `after` holds the time
/// and the id of the project); `sikkatu ops replay` repeats it in the terminal of the
/// user and is refused to a pipe, which is the agent.
#[test]
fn chat_with_input_gives_the_transcript() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c01");
    let chat = repo().join("tests/chat");
    let replay = format!("replay:{}", chat.join("c01.replay.json").display());
    let (code, out) = run(
        &[
            "chat",
            "--project",
            path(&p),
            "--llm",
            &replay,
            "--input",
            path(&chat.join("c01.in")),
        ],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        out,
        fs::read_to_string(chat.join("c01.transcript.txt")).unwrap()
    );
    let want: Vec<Value> = fs::read_to_string(chat.join("c01.expected.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let got = lines(&p);
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(json!(g.seq), w["seq"]);
        assert_eq!(json!(g.op), w["op"]);
        assert_eq!(json!(g.actor), w["actor"]);
        assert_eq!(json!(g.result), w["result"]);
    }
    let (code, out) = run(&["ops", "replay", "--project", path(&p)], &[], None);
    assert_eq!(code, 4, "{out}");
    let (code, out) = pty(&["ops", "replay", "--project", path(&p)], &[], None);
    assert_eq!(code, 0, "{out}");
    // The lines of the dialogue and the refused call from the pipe.
    assert!(out.contains(&format!(" {},", want.len() + 1)), "{out}");
    // Without a model the dialogue cannot talk.
    let (code, out) = run(
        &[
            "chat",
            "--project",
            path(&d.path().join("x")),
            "--llm",
            "off",
        ],
        &[],
        None,
    );
    assert_ne!(code, 0, "{out}");
    // PR 3.10: a broken inputs/local/llm.json is named, not taken for "no model".
    let x = d.path().join("x");
    fs::create_dir_all(x.join("inputs/local")).unwrap();
    fs::write(x.join("inputs/local/llm.json"), "{").unwrap();
    let (code, out) = run(&["chat", "--project", path(&x)], &[], None);
    assert_ne!(code, 0, "{out}");
    assert!(out.contains("llm.json"), "{out}");
    assert!(!out.contains("--llm live"), "{out}");
}

/// PR 4.7: the calls of the command line go to the trace `cli`, those of a dialogue to the
/// trace of its session; `sikkatu trace summary` adds one up in the language of the project
/// and writes no line itself. Without the trace asked for it names those there are.
#[test]
fn trace_summary_of_a_session() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c04");
    let chat = repo().join("tests/chat");
    let replay = format!("replay:{}", chat.join("c04.replay.json").display());
    let input = chat.join("c04.in");
    let args = [
        "chat",
        "--project",
        path(&p),
        "--llm",
        &replay,
        "--input",
        path(&input),
    ];
    let (code, out) = run(&args, &[], None);
    assert_eq!(code, 0, "{out}");
    let (code, out) = run(&["trace", "summary", "--project", path(&p)], &[], None);
    assert_eq!(code, 0, "{out}");
    // The project speaks English.
    assert!(out.starts_with("Session main: from "), "{out}");
    for word in ["  brief.parse ", "  brief.confirm ", "Checks (runs: "] {
        assert!(out.contains(word), "{word}: {out}");
    }

    let cli = [
        "trace",
        "summary",
        "--project",
        path(&p),
        "--session",
        "cli",
    ];
    let (code, out) = run(&cli, &[], None);
    assert_eq!(code, 2, "{out}");
    assert_eq!(out.lines().count(), 2, "{out}");
    assert!(out.lines().last().unwrap().contains("main"), "{out}");
    let n = lines(&p).len();
    for _ in 0..2 {
        assert_eq!(
            run(&["model", "summary", "--project", path(&p)], &[], None).0,
            0
        );
    }
    let (code, out) = run(&cli, &[], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("Operations (2)"), "{out}");
    assert!(out.contains("  model.summary \u{d7}2 "), "{out}");
    assert_eq!(lines(&p).len(), n + 2, "the summary is no line");

    let none = d.path().join("none");
    let (code, out) = run(&["trace", "summary", "--project", path(&none)], &[], None);
    assert_eq!(code, 3, "{out}");
    assert!(!none.exists());
}

/// PR 4.7: a dialogue whose project has spent its token limit prints the turn with what the
/// user can do and ends with the exit code of the model's faults; nothing goes out.
#[test]
fn chat_at_the_token_limit_says_what_to_do() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    let (code, out) = run(
        &["project", "new", "--project", path(&p), "--title", "t"],
        &[],
        None,
    );
    assert_eq!(code, 0, "{out}");
    let local = p.join("inputs/local");
    fs::create_dir_all(&local).unwrap();
    fs::write(
        local.join("llm.json"),
        json!({"profiles": {"api": {"format": "openai-compatible",
               "url": "http://127.0.0.1:9/v1", "model": "m"}},
               "budget": {"tokens_per_project": 100}})
        .to_string(),
    )
    .unwrap();
    let paid = json!({"key": "k", "task": "chat", "prompt_id": "chat", "prompt_version": 1,
        "profile": "api", "model": "m",
        "request": {"system": "", "messages": [], "schema_hash": null, "temperature": 0.0,
                    "max_tokens": 1},
        "response": {"text": "{}", "json": null},
        "usage": {"input_tokens": 12000, "output_tokens": 345}, "attempt": 1, "ts": "t"});
    fs::write(p.join("llm.jsonl"), format!("{paid}\n")).unwrap();
    let input = d.path().join("in.txt");
    fs::write(&input, "A house of two storeys.\n---\nThree bedrooms.\n").unwrap();
    let (code, out) = run(
        &["chat", "--project", path(&p), "--input", path(&input)],
        &[],
        None,
    );
    assert_eq!(code, 5, "{out}");
    let said: Vec<&str> = out.lines().collect();
    assert_eq!(said.len(), 3, "it stops at the first reply: {out}");
    assert!(
        said[1].contains("12,345") && said[1].contains("budget.tokens_per_project"),
        "{out}"
    );
    assert_eq!(
        fs::read_to_string(p.join("llm.jsonl"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    // The summary of the trace says why the model did not answer, and the limit.
    let (code, out) = run(&["trace", "summary", "--project", path(&p)], &[], None);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("llm-budget-exhausted"), "{out}");
}
