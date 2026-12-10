// SPDX-License-Identifier: AGPL-3.0-or-later
//! The probe end to end on this machine: the binary over the command line and MCP, the HTTP
//! server in process, the lock test, the report.
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use s_operit_probe::client::http;
use s_operit_probe::http::{bind, serve, Server};
use s_operit_probe::journal::Journal;
use s_operit_probe::ops::OPS;
use s_operit_probe::texts::{summary, t as text_of};
use s_operit_probe::util;

const BIN: &str = env!("CARGO_BIN_EXE_probe");
static N: AtomicU32 = AtomicU32::new(0);

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "s-operit-{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn probe(log: &Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(BIN)
        .arg("--log")
        .arg(log)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
        String::from_utf8_lossy(&o.stderr).to_string(),
    )
}

fn last_line(s: &str) -> Value {
    serde_json::from_str(s.lines().last().unwrap()).unwrap()
}

#[test]
fn command_line_codes_and_journal() {
    let d = tmp("cli");
    let log = d.join("probe.log");
    let (code, out, _) = probe(
        &log,
        &["call", "ops.catalog", "--as-agent", "--via", "test"],
    );
    assert_eq!(code, 0);
    let r = last_line(&out);
    assert_eq!(r["ok"], true);
    assert!(out.contains(OPS[0].description()));
    let (code, out, _) = probe(&log, &["call", "design.run"]);
    assert_eq!(code, 4);
    assert_eq!(last_line(&out)["error"]["code"], "gate-blocked");
    assert_eq!(probe(&log, &["call", "fail"]).0, 6);
    assert_eq!(probe(&log, &["call", "nope"]).0, 2);
    assert_eq!(probe(&log, &["call", "wait", "--args", "{bad"]).0, 2);
    let (code, out, _) = probe(&log, &["call", "big", "--args", r#"{"bytes":1048576}"#]);
    assert_eq!(code, 0);
    let reply = last_line(&out);
    assert_eq!(out.len(), 1_048_576 + out.lines().last().unwrap().len() + 1);
    assert_eq!(reply["result"]["lines"], 16_384);
    assert_eq!(
        reply["result"]["sha256"],
        util::sha256_hex(&out.as_bytes()[..1_048_576])
    );
    let lines = Journal::new(log).read_all();
    assert_eq!(lines.len(), 6);
    // Not a terminal here, so every call is the agent's; the flag is recorded.
    assert!(lines
        .iter()
        .all(|l| l["actor"] == "agent" && l["channel"] == "cli"));
    assert_eq!(lines[0]["detail"]["as_agent_flag"], true);
    assert_eq!(lines[0]["detail"]["via"], "test");
    assert_eq!(lines[1]["detail"]["as_agent_flag"], false);
    assert_eq!(lines[1]["detail"]["exit"], 4);
}

struct Mcp {
    child: std::process::Child,
    lines: std::sync::mpsc::Receiver<Value>,
}

impl Mcp {
    fn start(log: &Path) -> Mcp {
        let mut child = Command::new(BIN)
            .arg("--log")
            .arg(log)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            for l in BufReader::new(out).lines() {
                let Ok(l) = l else { break };
                let _ = tx.send(serde_json::from_str(&l).unwrap());
            }
        });
        Mcp { child, lines: rx }
    }

    fn send(&mut self, v: Value) {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    }

    fn recv(&self) -> Value {
        self.lines.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    fn ask(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let r = self.recv();
        assert_eq!(r["id"], id, "{r}");
        r
    }
}

#[test]
fn mcp_initialize_era() {
    let d = tmp("mcp1");
    let log = d.join("probe.log");
    let mut m = Mcp::start(&log);
    let r = m.ask(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "operit-mcp-bridge", "version": "1"}}),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(r["result"]["serverInfo"]["name"], "sikkatu-probe");
    let r = m.ask(2, "initialize", json!({"protocolVersion": "2099-01-01"}));
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    m.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    let r = m.ask(3, "tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 5);
    assert!(r["result"].get("resultType").is_none());
    for t in tools {
        let a = &t["annotations"];
        for k in [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ] {
            assert!(a[k].is_boolean(), "{t}");
        }
        // "Effect:" in Russian, the line every tool description carries.
        assert!(t["description"]
            .as_str()
            .unwrap()
            .contains("\u{042d}\u{0444}\u{0444}\u{0435}\u{043a}\u{0442}:"));
    }
    let r = m.ask(
        4,
        "tools/call",
        json!({"name": "model_summary", "arguments": {"project": text_of("/test/project")}}),
    );
    assert_eq!(r["result"]["isError"], false);
    let text: Value =
        serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text["result"]["text"], summary());
    assert_eq!(r["result"]["structuredContent"], text);
    let r = m.ask(
        5,
        "tools/call",
        json!({"name": "design_run", "arguments": {"project": "x"}}),
    );
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(
        r["result"]["structuredContent"]["error"]["code"],
        "gate-blocked"
    );
    let r = m.ask(6, "tools/call", json!({"name": "nope", "arguments": {}}));
    assert_eq!(r["error"]["code"], -32602);
    let r = m.ask(
        7,
        "tools/call",
        json!({"name": "echo", "arguments": {"text": text_of("/test/word"),
                                               "data": {text_of("/test/key"): 2}, "count": 3}}),
    );
    assert_eq!(
        r["result"]["structuredContent"]["result"]["types"],
        json!({"text": "string", "data": "object", "count": "integer"})
    );
    let r = m.ask(8, "nothing/here", json!({}));
    assert_eq!(r["error"]["code"], -32601);
    // A call the client gives up: no response, and the log says when it was cancelled.
    m.send(json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call",
                  "params": {"name": "wait", "arguments": {"seconds": 30}}}));
    thread::sleep(Duration::from_millis(400));
    m.send(
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                  "params": {"requestId": 9, "reason": "timeout"}}),
    );
    let r = m.ask(10, "ping", json!({}));
    assert_eq!(r["result"], json!({}));
    drop(m.child.stdin.take());
    let t0 = Instant::now();
    m.child.wait().unwrap();
    assert!(t0.elapsed() < Duration::from_secs(10));
    assert!(m.lines.try_recv().is_err(), "the cancelled call answered");
    let log = Journal::new(log).read_all();
    let init: Vec<&Value> = log
        .iter()
        .filter(|e| e["kind"] == "mcp-initialize")
        .collect();
    assert_eq!(init[0]["detail"]["clientInfo"]["name"], "operit-mcp-bridge");
    let wait = log
        .iter()
        .find(|e| e["kind"] == "call" && e["op"] == "wait")
        .unwrap();
    assert_eq!(wait["detail"]["cancelled"], true);
    assert!(log
        .iter()
        .any(|e| e["kind"] == "mcp-notification" && e["detail"]["reason"] == "timeout"));
    assert!(log
        .iter()
        .filter(|e| e["kind"] == "call")
        .all(|e| e["actor"] == "agent" && e["channel"] == "mcp"));
}

#[test]
fn mcp_stateless_era() {
    let d = tmp("mcp2");
    let mut m = Mcp::start(&d.join("probe.log"));
    let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28",
                      "io.modelcontextprotocol/clientInfo": {"name": "t", "version": "1"},
                      "io.modelcontextprotocol/clientCapabilities": {}});
    let r = m.ask(1, "server/discover", json!({"_meta": meta}));
    assert_eq!(r["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(r["result"]["resultType"], "complete");
    let r = m.ask(2, "tools/list", json!({"_meta": meta}));
    assert_eq!(r["result"]["resultType"], "complete");
    assert_eq!(r["result"]["ttlMs"], 0);
    assert_eq!(r["result"]["cacheScope"], "private");
    let r = m.ask(
        3,
        "tools/call",
        json!({"_meta": meta, "name": "model_summary", "arguments": {"project": "a"}}),
    );
    assert_eq!(r["result"]["resultType"], "complete");
    assert_eq!(r["result"]["isError"], false);
    let old = json!({"io.modelcontextprotocol/protocolVersion": "2030-01-01"});
    let r = m.ask(4, "tools/list", json!({"_meta": old}));
    assert_eq!(r["error"]["code"], -32022);
    assert_eq!(r["error"]["data"]["requested"], "2030-01-01");
    drop(m.child.stdin.take());
    m.child.wait().unwrap();
}

fn server(d: &Path) -> (u16, String) {
    let token = util::write_token(&d.join("token")).unwrap();
    assert_eq!(util::read_token(&d.join("token")).unwrap(), token);
    let (l, port) = bind(0).unwrap();
    let s = Server::new(port, token.clone(), Journal::new(d.join("probe.log")));
    thread::spawn(move || serve(l, s));
    (port, token)
}

fn req(port: u16, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, Value) {
    let addr = format!("127.0.0.1:{port}");
    let (s, b) = http(
        &addr,
        &addr,
        method,
        path,
        token,
        body.as_bytes(),
        Duration::from_secs(20),
    )
    .unwrap();
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

#[test]
fn http_routes_tokens_and_jobs() {
    let d = tmp("http");
    let (port, token) = server(&d);
    let t = Some(token.as_str());
    let (s, b) = req(port, "GET", "/health", None, "");
    assert_eq!((s, &b["ok"]), (200, &json!(true)));
    assert_eq!(req(port, "GET", "/ops", None, "").0, 401);
    assert_eq!(
        req(port, "GET", "/ops", Some("x".repeat(64).as_str()), "").0,
        401
    );
    let (s, b) = req(port, "GET", "/ops", t, "");
    assert_eq!(s, 200);
    assert_eq!(b["result"]["ops"][0]["name"], "ops.catalog");
    let (s, b) = req(
        port,
        "POST",
        "/call",
        t,
        &json!({"op": "model.summary", "project": text_of("/test/project")}).to_string(),
    );
    assert_eq!((s, b["result"]["text"].as_str()), (200, Some(summary())));
    assert_eq!(
        req(port, "POST", "/call", t, r#"{"op":"design.run"}"#).0,
        403
    );
    assert_eq!(req(port, "POST", "/call", t, "[]").0, 400);
    assert_eq!(req(port, "POST", "/call", t, r#"{"op":"nope"}"#).0, 404);
    // A browser page and a foreign Host are refused.
    let addr = format!("127.0.0.1:{port}");
    let (s, _) = http(
        &addr,
        "evil.example",
        "GET",
        "/health",
        None,
        b"",
        Duration::from_secs(5),
    )
    .unwrap();
    assert_eq!(s, 400);
    let mut c = std::net::TcpStream::connect(&addr).unwrap();
    write!(
        c,
        "GET /health HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut c, &mut raw).unwrap();
    assert!(raw.starts_with(b"HTTP/1.1 400"));
    // Async: 202, running, then done with the reply.
    let (s, b) = req(
        port,
        "POST",
        "/call?async=1",
        t,
        r#"{"op":"wait","args":{"seconds":1}}"#,
    );
    assert_eq!(s, 202);
    let job = b["job"].as_str().unwrap().to_string();
    let (_, b) = req(port, "GET", &format!("/jobs/{job}"), t, "");
    assert_eq!(b["state"], "running");
    thread::sleep(Duration::from_millis(1300));
    let (_, b) = req(port, "GET", &format!("/jobs/{job}"), t, "");
    assert_eq!(b["state"], "done");
    assert_eq!(b["reply"]["ok"], true);
    assert_eq!(req(port, "GET", "/jobs/j-999", t, "").0, 404);
    let (s, b) = req(
        port,
        "POST",
        "/note",
        t,
        r#"{"route":"B","tool":"t","cyrillic_same":true}"#,
    );
    assert_eq!((s, &b["ok"]), (200, &json!(true)));
    // 1 MiB of body is the limit: the head alone is refused before any body is read.
    let mut c = std::net::TcpStream::connect(&addr).unwrap();
    write!(
        c,
        "POST /call HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\n\
         Content-Length: 1048577\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut c, &mut raw).unwrap();
    assert!(raw.starts_with(b"HTTP/1.1 413"));
    // A chunked body is refused, not read as an empty one.
    let mut c = std::net::TcpStream::connect(&addr).unwrap();
    write!(
        c,
        "POST /call HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\n\
         Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\n{{\"a\"}}\r\n0\r\n\r\n"
    )
    .unwrap();
    let mut raw = Vec::new();
    std::io::Read::read_to_end(&mut c, &mut raw).unwrap();
    assert!(
        raw.starts_with(b"HTTP/1.1 411"),
        "{}",
        String::from_utf8_lossy(&raw)
    );
    let log = Journal::new(d.join("probe.log")).read_all();
    assert!(log
        .iter()
        .filter(|e| e["kind"] == "call")
        .all(|e| e["actor"] == "agent" && e["channel"] == "http"));
    assert!(log.iter().any(|e| e["kind"] == "http-job-done-read"));
    assert!(log
        .iter()
        .any(|e| e["kind"] == "note" && e["detail"]["note"]["route"] == "B"));
}

#[test]
fn token_file_rules() {
    let d = tmp("token");
    let p = d.join("t");
    std::fs::write(&p, "short\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(util::read_token(&p).is_err());
    std::fs::write(&p, format!("{}\n", "a".repeat(40))).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(util::read_token(&p).unwrap_err().contains("0600"));
}

#[test]
fn lock_in_a_local_directory_and_report() {
    let d = tmp("lock");
    let log = d.join("probe.log");
    let (code, out, err) = probe(
        &log,
        &[
            "lock",
            d.join("dir").to_str().unwrap(),
            "--place",
            "linux",
            "--fs",
            "test",
        ],
    );
    assert_eq!(code, 0, "{out}\n{err}");
    let r: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(r["exclusive"]["exclusive_while_held"], "blocked");
    assert_eq!(r["exclusive"]["exclusive_after_exit"], "acquired");
    assert_eq!(r["shared"]["shared_while_shared"], "acquired");
    assert_eq!(r["journal"]["lines"], 202);
    assert_eq!(r["pid_file_ok"], true);
    probe(&log, &["call", "ops.catalog", "--as-agent"]);
    probe(&log, &["answer", "permission_mcp", "asked", "once"]);
    probe(
        &log,
        &[
            "note",
            r#"{"stage":"build","rustc":"rustc 1.99.0","build_s":28}"#,
        ],
    );
    let (_, md, _) = probe(&log, &["report", "--arch", "aarch64"]);
    assert!(md.starts_with("# S-OPERIT on aarch64"));
    assert!(
        md.contains("| 1 | binary in Linux of Operit | works |"),
        "{md}"
    );
    assert!(md.contains("| 2 | File::lock | works |"), "{md}");
    assert!(md.contains("permission_mcp: asked once"));
    assert!(md.contains("- rustc: rustc 1.99.0"));
}

#[test]
fn cad_against_a_stand_in() {
    // A stand-in of the SikkatuCAD routes the probe uses: health, PUT, list with sha256.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    thread::spawn(move || {
        let mut stored: Vec<u8> = Vec::new();
        for c in l.incoming() {
            let mut c = c.unwrap();
            let mut buf = vec![0u8; 1 << 20];
            let mut got = 0;
            let (head_end, len) = loop {
                got += std::io::Read::read(&mut c, &mut buf[got..]).unwrap();
                if let Some(p) = buf[..got].windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..p]).to_string();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .map_or(0, |v| v.parse::<usize>().unwrap());
                    break (p + 4, len);
                }
            };
            while got < head_end + len {
                got += std::io::Read::read(&mut c, &mut buf[got..]).unwrap();
            }
            let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
            let body = buf[head_end..head_end + len].to_vec();
            let reply = if head.starts_with("GET /health") {
                json!({"ok": true, "api": 1, "version": "1.4.0"})
            } else if !head.contains("Authorization: Bearer secret") {
                json!({"ok": false})
            } else if head.starts_with("PUT /files/sikkatu-probe/probe.dxf") {
                stored = body;
                json!({"ok": true})
            } else if head.starts_with("PUT") {
                json!({"ok": true})
            } else {
                json!({"ok": true, "data": {"dir": "/x", "files": [
                    {"name": "sikkatu-probe/probe.dxf", "bytes": stored.len(),
                     "sha256": util::sha256_hex(&stored)}]}})
            };
            let b = reply.to_string();
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{b}",
                b.len()
            )
            .unwrap();
        }
    });
    let d = tmp("cad");
    let file = d.join("probe.dxf");
    std::fs::write(&file, "0\nEOF\n").unwrap();
    std::fs::write(d.join("tok"), "secret\n").unwrap();
    let url = format!("http://127.0.0.1:{port}");
    let log = d.join("probe.log");
    let (code, out, _) = probe(
        &log,
        &[
            "cad",
            "--url",
            &url,
            "--token-file",
            d.join("tok").to_str().unwrap(),
            "--file",
            file.to_str().unwrap(),
        ],
    );
    assert_eq!(code, 0, "{out}");
    let r: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(r["file"]["same"], true);
    let (code, _, _) = probe(
        &log,
        &[
            "cad",
            "--url",
            &url,
            "--health-only",
            "--minutes-after-close",
            "10",
        ],
    );
    assert_eq!(code, 0);
    let (_, md, _) = probe(&log, &["report"]);
    assert!(md.contains("10 min after the screen was closed"), "{md}");
}

/// The Operit package agrees with the probe: its METADATA block is JSON, every declared tool is
/// exported, it expects the summary `texts.json` holds and the port `probe serve` takes, and
/// the tools the report reads are there.
#[test]
fn operit_package_matches_the_probe() {
    let js = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("operit/sikkatu_probe.js"),
    )
    .unwrap();
    assert!(js.starts_with("// SPDX-License-Identifier: AGPL-3.0-or-later\n"));
    let start = js.find("/* METADATA").unwrap() + "/* METADATA".len();
    let end = start + js[start..].find("*/").unwrap();
    let meta: Value = serde_json::from_str(&js[start..end]).unwrap();
    assert_eq!(meta["name"], "sikkatu_probe");
    let tools: Vec<&str> = meta["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for t in &tools {
        assert!(js.contains(&format!("exports.{t} = wrap({t});")), "{t}");
    }
    assert_eq!(js.matches("exports.").count(), tools.len());
    for t in [
        "http_call",
        "http_async",
        "term_catalog",
        "term_wait",
        "term_big",
        "term_fail",
        "term_actor",
    ] {
        assert!(tools.contains(&t), "{t}");
    }
    let summary = serde_json::to_string(summary()).unwrap();
    assert!(js.contains(&format!("var SUMMARY = {summary};")));
    assert!(js.contains("var PORT = 8790;"));
    assert!(js.contains("\"X-Sikkatu-Via\": VIA"));
}
