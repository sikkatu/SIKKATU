// SPDX-License-Identifier: AGPL-3.0-or-later
//! A stand-in for SikkatuCAD, for the tests of every crate that speaks with it: its HTTP
//! server with the exchange folders and the operations that Sikkatu asks for, as the sources
//! of SikkatuCAD 1.5.0 have them (`LocalApiServer.kt`, `ApiRouter.kt`, `exchange.rs`,
//! `notes.rs`). The files are in memory; a test sees every request, and does by hand what a
//! person would do.
// No test needs all of it.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use serde_json::{json, Value};
use sikkatu_model::sha256_hex;

/// The token that opens everything, and the one that only reads.
pub const TOKEN: &str = "5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e";
pub const READS: &str = "0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0dd0";

/// What a person opened on the screen of SikkatuCAD.
#[derive(Clone, Debug)]
pub struct Open {
    /// `FOLDER/NAME`.
    pub file: String,
    /// The hash of the file as it was read.
    pub sha256: String,
    pub unsaved: bool,
}

#[derive(Default)]
pub struct State {
    pub files: BTreeMap<String, Vec<u8>>,
    /// A screen of the application is seen.
    pub seen: bool,
    pub open: Option<Open>,
    /// The requests of `show`: those that came to the screen, and those that wait.
    pub shown: Vec<Value>,
    pub pending: Vec<Value>,
    /// The notes by the model they are on, `FOLDER/NAME.ifc`.
    pub notes: BTreeMap<String, Vec<Value>>,
    /// Every request: `PUT /files/house/model.ifc`, `POST /call show`.
    pub asked: Vec<String>,
    /// So many requests are turned away before the next one is served.
    pub busy: usize,
    /// It takes no more files.
    pub full: bool,
    /// It listens and answers nobody.
    pub silent: bool,
}

/// The stand-in; its server ends with it.
pub struct Cad {
    pub port: u16,
    state: Arc<Mutex<State>>,
    stop: Arc<Mutex<bool>>,
}

impl Cad {
    pub fn start() -> Cad {
        Cad::at(0)
    }

    /// Listens at `port`, as after the application was closed and opened again.
    pub fn at(port: u16) -> Cad {
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(State::default()));
        let stop = Arc::new(Mutex::new(false));
        let (ours, end) = (Arc::clone(&state), Arc::clone(&stop));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if *end.lock().unwrap() {
                    return;
                }
                let state = Arc::clone(&ours);
                thread::spawn(move || serve(stream, &state));
            }
        });
        Cad { port, state, stop }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// The names of its files.
    pub fn names(&self) -> Vec<String> {
        self.state().files.keys().cloned().collect()
    }

    /// What it was asked since the last time, but for what only looks.
    pub fn done(&self) -> Vec<String> {
        let looks = |a: &String| a.starts_with("GET ") || a.starts_with("POST /call s");
        let mut all = std::mem::take(&mut self.state().asked);
        all.retain(|a| !looks(a) || a.ends_with(" show"));
        all
    }

    pub fn json(&self, name: &str) -> Value {
        serde_json::from_slice(&self.state().files[name]).unwrap()
    }

    /// A person writes a note on elements of the model `file`.
    pub fn note(&self, file: &str, guid: &str, text: &str, guids: &[&str]) {
        let mut s = self.state();
        let note = json!({"guid": guid, "title": text, "text": text, "author": "SikkatuCAD",
            "date": "2026-12-24T10:00:00Z", "status": "open", "guids": guids, "camera": null,
            "snapshot": false});
        s.notes.entry(file.to_string()).or_default().push(note);
        s.keep_notes(file);
    }

    /// A person opens the file on the screen.
    pub fn open(&self, file: &str) {
        let mut s = self.state();
        let sha256 = sha256_hex(&s.files[file]).as_str().to_string();
        s.seen = true;
        s.open = Some(Open {
            file: file.to_string(),
            sha256,
            unsaved: false,
        });
    }
}

impl State {
    /// The notes of a model are a file beside it.
    fn keep_notes(&mut self, file: &str) {
        let name = format!("{}.bcf", file.trim_end_matches(".ifc"));
        let text = json!(self.notes[file]).to_string();
        self.files.insert(name, text.into_bytes());
    }
}

impl Drop for Cad {
    fn drop(&mut self) {
        *self.stop.lock().unwrap() = true;
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn error(status: u16, code: &str, msg: &str) -> (u16, Vec<u8>) {
    let v = json!({"ok": false, "error": {"code": code, "msg": msg}});
    (status, v.to_string().into_bytes())
}

fn data(v: Value) -> (u16, Vec<u8>) {
    (200, json!({"ok": true, "data": v}).to_string().into_bytes())
}

fn serve(stream: TcpStream, state: &Mutex<State>) {
    let mut from = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if from.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut first = line.split_whitespace();
    let (method, target) = (first.next().unwrap(), first.next().unwrap());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (mut length, mut token, mut host) = (0, String::new(), String::new());
    loop {
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        let Some((name, value)) = line.trim_end().split_once(": ") else {
            break;
        };
        match name.to_lowercase().as_str() {
            "content-length" => length = value.parse().unwrap(),
            "authorization" => token = value.trim_start_matches("Bearer ").to_string(),
            "host" => host = value.to_string(),
            _ => {}
        }
    }
    let mut body = vec![0; length];
    from.read_exact(&mut body).unwrap();
    let (status, answer) = {
        let mut s = state.lock().unwrap();
        if s.silent {
            drop(s);
            thread::sleep(std::time::Duration::from_secs(60));
            return;
        }
        let call: Value = serde_json::from_slice(&body).unwrap_or_default();
        let op = call["op"].as_str().filter(|_| path == "/call");
        let op = op.map(|o| format!(" {o}")).unwrap_or_default();
        s.asked.push(format!("{method} {path}{op}"));
        if s.busy > 0 {
            s.busy -= 1;
            error(503, "internal", "busy: 4 requests are being handled")
        } else if !host.starts_with("127.0.0.1:") {
            error(403, "forbidden", "wrong Host header")
        } else {
            answer(&mut s, method, path, query, &token, &body, &call)
        }
    };
    let mut to = stream;
    let head = format!(
        "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        answer.len()
    );
    let _ = to
        .write_all(head.as_bytes())
        .and_then(|()| to.write_all(&answer));
}

fn answer(
    s: &mut State,
    method: &str,
    path: &str,
    query: &str,
    token: &str,
    body: &[u8],
    call: &Value,
) -> (u16, Vec<u8>) {
    if path == "/health" {
        let v = json!({"api": 1, "ok": true, "version": "1.5.0"});
        return (200, v.to_string().into_bytes());
    }
    if token != TOKEN && token != READS {
        return error(401, "unauthorized", "missing or wrong bearer token");
    }
    if token == READS && matches!(method, "PUT" | "DELETE") {
        let msg = "this token only reads: it cannot upload or delete files";
        return error(403, "forbidden", msg);
    }
    match (method, path) {
        ("GET", "/files") => {
            let folder = query.strip_prefix("folder=").unwrap();
            let files = s.files.iter();
            let files = files.filter(|(n, _)| n.split_once('/').unwrap().0 == folder);
            let files: Vec<Value> = files
                .map(|(n, b)| json!({"name": n, "bytes": b.len(), "mtime_ms": 1, "sha256": sha256_hex(b).as_str()}))
                .collect();
            data(json!({"dir": "/files/api", "files": files}))
        }
        ("POST", "/call") => match call["op"].as_str().unwrap_or("") {
            "show" => {
                let file = call["file"].as_str().unwrap().to_string();
                let Some(bytes) = s.files.get(&file) else {
                    return error(404, "not_found", &format!("no such file: {file}"));
                };
                let sha256 = sha256_hex(bytes).as_str().to_string();
                if !s.seen {
                    s.pending.push(call.clone());
                    return data(json!({"shown": false, "pending": true}));
                }
                s.shown.push(call.clone());
                s.open = Some(Open {
                    file,
                    sha256,
                    unsaved: false,
                });
                data(json!({"shown": true}))
            }
            // The name without its folder, as SikkatuCAD tells it.
            "sessions" => {
                let one = s.open.as_ref().map(|o| {
                    let name = o.file.rsplit('/').next();
                    json!({"session": 7, "format": "ifc", "file": name, "auto": false, "screen": true, "rev": 0, "unsaved": o.unsaved})
                });
                data(json!({"sessions": one.into_iter().collect::<Vec<_>>()}))
            }
            "status" => match s.open.as_ref().filter(|_| call["session"] == 7) {
                Some(o) => {
                    data(json!({"session": 7, "source_sha256": o.sha256, "unsaved": o.unsaved}))
                }
                None => error(404, "no_session", "unknown session"),
            },
            op @ ("notes" | "edit_note") => notes(s, op, call),
            op => error(400, "bad_args", &format!("unknown op: {op}")),
        },
        (_, file) => {
            let name = file.strip_prefix("/files/").unwrap().to_string();
            match (method, s.files.contains_key(&name)) {
                ("PUT", _) if s.full => {
                    let msg = "the API directory already holds 512 files; DELETE some first";
                    error(409, "io", msg)
                }
                ("PUT", _) => {
                    s.files.insert(name.clone(), body.to_vec());
                    data(json!({"file": name, "bytes": body.len()}))
                }
                ("GET", true) => (200, s.files[&name].clone()),
                ("DELETE", true) => {
                    s.files.remove(&name);
                    data(json!({"deleted": name}))
                }
                _ => error(404, "not_found", &format!("no such file: {name}")),
            }
        }
    }
}

fn notes(s: &mut State, op: &str, call: &Value) -> (u16, Vec<u8>) {
    let file = call["file"].as_str().unwrap().to_string();
    if !s.files.contains_key(&file) {
        return error(404, "not_found", &format!("no such file: {file}"));
    }
    let all = s.notes.entry(file.clone()).or_default();
    if op == "notes" {
        let open = all.iter().filter(|n| n["status"] == call["status"]);
        let open: Vec<&Value> = open.collect();
        return data(json!({"notes": open, "total": open.len(), "file": "model.bcf"}));
    }
    let Some(note) = all.iter_mut().find(|n| n["guid"] == call["guid"]) else {
        return error(404, "not_found", "no note");
    };
    note["status"] = call["status"].clone();
    let comment = json!({"author": call["author"], "date": "", "text": call["comment"]});
    note["comments"] = json!([comment]);
    let done = note.clone();
    s.keep_notes(&file);
    data(json!({"note": done}))
}
