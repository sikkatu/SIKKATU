// SPDX-License-Identifier: AGPL-3.0-or-later
//! `probe serve`: the HTTP server Sikkatu will have, on `std::net` and `httparse`, with the
//! rules of the real one: `127.0.0.1` only, a token file of at least 32 characters with mode
//! 0600, `Authorization: Bearer` compared in constant time (only `GET /health` without it), no
//! CORS, a request with `Origin` or a foreign `Host` refused, at most 8 connections, one
//! request per connection, 10 s to read a request, 1 MiB per body.
//!
//! Routes: `GET /health`, `GET /ops`, `POST /call` (with `?async=1`: 202 and a job),
//! `GET /jobs/<id>`, and `POST /note` (the Operit package records what it saw on its side).
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::journal::{call_entry, event, Journal};
use crate::ops::{self, Channel};
use crate::util::same_secret;

pub const MAX_CONNECTIONS: usize = 8;
pub const MAX_BODY: usize = 1024 * 1024;
const MAX_HEAD: usize = 16 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(10);

struct Job {
    started: Instant,
    op: String,
    reply: Option<Value>,
    polls: u64,
}

pub struct Server {
    pub port: u16,
    token: String,
    journal: Journal,
    jobs: Mutex<HashMap<String, Job>>,
    next_job: AtomicU64,
    active: AtomicUsize,
}

impl Server {
    pub fn new(port: u16, token: String, journal: Journal) -> Arc<Server> {
        Arc::new(Server {
            port,
            token,
            journal,
            jobs: Mutex::new(HashMap::new()),
            next_job: AtomicU64::new(1),
            active: AtomicUsize::new(0),
        })
    }
}

/// Binds `127.0.0.1:port` (0: any free port) and returns the listener and the port.
pub fn bind(port: u16) -> Result<(TcpListener, u16), String> {
    let l = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    Ok((l, port))
}

/// Accepts connections until the listener fails.
pub fn serve(listener: TcpListener, server: Arc<Server>) {
    let _ = server.journal.append(event(
        "http-start",
        "http",
        json!({"addr": format!("127.0.0.1:{}", server.port)}),
    ));
    for conn in listener.incoming() {
        let Ok(mut stream) = conn else { continue };
        if server.active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            server.active.fetch_sub(1, Ordering::SeqCst);
            let _ = respond(
                &mut stream,
                503,
                &json!({"ok": false, "error": {"code": "busy",
                "message": "more than 8 connections at once"}}),
            );
            continue;
        }
        let s = server.clone();
        thread::spawn(move || {
            handle(&mut stream, &s);
            s.active.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        411 => "Length Required",
        413 => "Payload Too Large",
        422 => "Unprocessable Content",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

fn respond(stream: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(body).unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}

fn refusal(code: &str, message: &str) -> Value {
    ops::err("", code, message, json!({}))
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Result<Request, (u16, Value)> {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut req = httparse::Request::new(&mut headers);
        match req.parse(&buf) {
            Ok(httparse::Status::Complete(n)) => {
                let method = req.method.unwrap_or("").to_string();
                let target = req.path.unwrap_or("").to_string();
                let headers: HashMap<String, String> = req
                    .headers
                    .iter()
                    .map(|h| {
                        (
                            h.name.to_ascii_lowercase(),
                            String::from_utf8_lossy(h.value).trim().to_string(),
                        )
                    })
                    .collect();
                // A body comes with Content-Length (OkHttp sends it for a body of known length);
                // a chunked body is refused rather than read as empty.
                if headers.contains_key("transfer-encoding") {
                    return Err((
                        411,
                        refusal(
                            "bad-request",
                            "send the body with Content-Length; Transfer-Encoding is not accepted",
                        ),
                    ));
                }
                let length: usize = match headers.get("content-length") {
                    None => 0,
                    Some(v) => v.parse().map_err(|_| {
                        (
                            400,
                            refusal("bad-request", "Content-Length is not a number"),
                        )
                    })?,
                };
                if length > MAX_BODY {
                    return Err((413, refusal("body-too-large", "body larger than 1 MiB")));
                }
                let mut body = buf[n..].to_vec();
                while body.len() < length {
                    let k = stream
                        .read(&mut chunk)
                        .map_err(|_| (400, refusal("bad-request", "body not read within 10 s")))?;
                    if k == 0 {
                        return Err((
                            400,
                            refusal("bad-request", "connection closed in the middle of the body"),
                        ));
                    }
                    body.extend_from_slice(&chunk[..k]);
                }
                body.truncate(length);
                let (path, query) = match target.split_once('?') {
                    Some((p, q)) => (p.to_string(), q.to_string()),
                    None => (target, String::new()),
                };
                return Ok(Request {
                    method,
                    path,
                    query,
                    headers,
                    body,
                });
            }
            Ok(httparse::Status::Partial) => {
                if buf.len() > MAX_HEAD {
                    return Err((400, refusal("bad-request", "head longer than 16 KiB")));
                }
                let k = stream
                    .read(&mut chunk)
                    .map_err(|_| (400, refusal("bad-request", "request not read within 10 s")))?;
                if k == 0 {
                    return Err((
                        400,
                        refusal("bad-request", "connection closed in the middle of the head"),
                    ));
                }
                buf.extend_from_slice(&chunk[..k]);
            }
            Err(e) => return Err((400, refusal("bad-request", &format!("not HTTP: {e}")))),
        }
    }
}

fn handle(stream: &mut TcpStream, s: &Arc<Server>) {
    let t0 = Instant::now();
    let req = match read_request(stream) {
        Ok(r) => r,
        Err((status, body)) => {
            let _ = s.journal.append(event(
                "http-refused",
                "http",
                json!({"status": status, "code": ops::code_of(&body)}),
            ));
            let _ = respond(stream, status, &body);
            return;
        }
    };
    let (status, body) = route(&req, s, t0);
    let _ = respond(stream, status, &body);
}

fn route(req: &Request, s: &Arc<Server>, t0: Instant) -> (u16, Value) {
    let port = s.port;
    let host_ok = req.headers.get("host").is_some_and(|h| {
        [
            format!("127.0.0.1:{port}"),
            format!("localhost:{port}"),
            format!("[::1]:{port}"),
        ]
        .iter()
        .any(|ok| ok == h)
    });
    let user_agent = req.headers.get("user-agent").cloned().unwrap_or_default();
    // Who is calling, as the caller says: the Operit package sends `X-Sikkatu-Via`.
    let via = req.headers.get("x-sikkatu-via").cloned();
    let refuse = |status: u16, code: &str, message: &str| {
        let _ = s.journal.append(event(
            "http-refused",
            "http",
            json!({"method": req.method, "path": req.path, "status": status, "code": code,
                   "host": req.headers.get("host"), "user_agent": user_agent, "via": via}),
        ));
        (status, refusal(code, message))
    };
    if req.headers.contains_key("origin") {
        return refuse(
            400,
            "bad-request",
            "request from a browser page (Origin header)",
        );
    }
    if !host_ok {
        return refuse(400, "bad-request", "foreign Host");
    }
    if req.method == "GET" && req.path == "/health" {
        let _ = s.journal.append(event(
            "http-health",
            "http",
            json!({"user_agent": user_agent, "via": via,
                   "token": req.headers.contains_key("authorization")}),
        ));
        return (
            200,
            json!({"ok": true, "version": env!("CARGO_PKG_VERSION"), "schema_version": 0,
                   "probe": "s-operit"}),
        );
    }
    let token_ok = req
        .headers
        .get("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|t| same_secret(t.trim(), &s.token));
    if !token_ok {
        return refuse(401, "unauthorized", "no token, or it does not match");
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/ops") => {
            let call = json!({"op": "ops.catalog"});
            run_logged(s, &call, t0, &user_agent, via.as_deref(), false)
        }
        ("POST", "/call") => {
            let call: Value = match serde_json::from_slice(&req.body) {
                Ok(v @ Value::Object(_)) => v,
                _ => return refuse(400, "bad-request", "the body of /call is not a JSON object"),
            };
            if req.query.split('&').any(|p| p == "async=1") {
                let id = format!("j-{}", s.next_job.fetch_add(1, Ordering::SeqCst));
                let op = call
                    .get("op")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Ok(mut jobs) = s.jobs.lock() {
                    jobs.insert(
                        id.clone(),
                        Job {
                            started: Instant::now(),
                            op: op.clone(),
                            reply: None,
                            polls: 0,
                        },
                    );
                }
                let (s2, id2, ua, via2) = (s.clone(), id.clone(), user_agent.clone(), via.clone());
                thread::spawn(move || {
                    let (_, reply) =
                        run_logged(&s2, &call, Instant::now(), &ua, via2.as_deref(), true);
                    if let Ok(mut jobs) = s2.jobs.lock() {
                        if let Some(j) = jobs.get_mut(&id2) {
                            j.reply = Some(reply);
                        }
                    }
                });
                let _ = s.journal.append(event(
                    "http-job-start",
                    "http",
                    json!({"job": id, "op": op, "user_agent": user_agent, "via": via}),
                ));
                return (202, json!({"job": id}));
            }
            run_logged(s, &call, t0, &user_agent, via.as_deref(), false)
        }
        ("GET", p) if p.starts_with("/jobs/") => {
            let id = &p["/jobs/".len()..];
            let Ok(mut jobs) = s.jobs.lock() else {
                return (500, refusal("internal", "jobs"));
            };
            let Some(j) = jobs.get_mut(id) else {
                drop(jobs);
                return refuse(404, "bad-request", &format!("no job {id}"));
            };
            j.polls += 1;
            match &j.reply {
                None => (
                    200,
                    json!({"state": "running", "op": j.op,
                           "elapsed_ms": j.started.elapsed().as_millis() as u64}),
                ),
                Some(r) => {
                    let body = json!({"state": "done", "reply": r,
                        "elapsed_ms": j.started.elapsed().as_millis() as u64, "polls": j.polls});
                    let _ = s.journal.append(event(
                        "http-job-done-read",
                        "http",
                        json!({"job": id, "op": j.op, "polls": j.polls,
                               "elapsed_ms": j.started.elapsed().as_millis() as u64}),
                    ));
                    (200, body)
                }
            }
        }
        ("POST", "/note") => {
            let note: Value = serde_json::from_slice(&req.body)
                .unwrap_or_else(|_| json!({"text": String::from_utf8_lossy(&req.body)}));
            let seq = s
                .journal
                .append(event(
                    "note",
                    "http",
                    json!({"note": note, "user_agent": user_agent, "via": via}),
                ))
                .unwrap_or(0);
            (200, json!({"ok": true, "seq": seq}))
        }
        _ => refuse(
            404,
            "bad-request",
            &format!("no route {} {}", req.method, req.path),
        ),
    }
}

fn run_logged(
    s: &Arc<Server>,
    call: &Value,
    t0: Instant,
    ua: &str,
    via: Option<&str>,
    job: bool,
) -> (u16, Value) {
    let never = AtomicBool::new(false);
    let reply = ops::run(call, Channel::Http, &never, &mut |_, _| {});
    let mut detail = json!({"async": job, "user_agent": ua, "via": via});
    if let Some(args) = call.get("args") {
        detail["args"] = args.clone();
    }
    let _ = s.journal.append(call_entry(
        "http",
        "agent",
        &reply,
        t0.elapsed().as_millis(),
        detail,
    ));
    (ops::http_status(&reply), reply)
}
