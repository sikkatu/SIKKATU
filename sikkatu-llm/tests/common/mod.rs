// SPDX-License-Identifier: AGPL-3.0-or-later
//! A stand-in for the API of a model: an HTTP server on this machine that answers from a
//! script and keeps every request it got.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

/// A request as the server got it.
#[derive(Clone, Debug)]
pub struct Got {
    pub line: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

/// One scripted answer: the status, extra headers and the body.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

pub fn ok(body: Value) -> Reply {
    Reply {
        status: 200,
        headers: Vec::new(),
        body: body.to_string(),
    }
}

/// An answer of the `anthropic` format with `text`.
pub fn anthropic(text: &str) -> Reply {
    ok(json!({
        "id": "msg_1", "type": "message", "role": "assistant",
        "content": [{"type": "text", "text": text}],
        "usage": {"input_tokens": 120, "output_tokens": 30}
    }))
}

/// An answer of the `openai-compatible` format with `text`.
pub fn openai(text: &str) -> Reply {
    ok(json!({
        "choices": [{"index": 0, "message": {"role": "assistant", "content": text}}],
        "usage": {"prompt_tokens": 100, "completion_tokens": 20}
    }))
}

pub struct Server {
    pub port: u16,
    script: Arc<Mutex<Vec<Reply>>>,
    got: Arc<Mutex<Vec<Got>>>,
}

impl Server {
    /// A server that answers the requests with `script` in order (the last one again when
    /// the script runs out).
    pub fn start(script: Vec<Reply>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let script = Arc::new(Mutex::new(script));
        let got = Arc::new(Mutex::new(Vec::new()));
        let (s, g) = (Arc::clone(&script), Arc::clone(&got));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut headers = BTreeMap::new();
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).is_err() || h.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                    }
                }
                let n: usize = headers
                    .get("content-length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; n];
                let _ = reader.read_exact(&mut body);
                let n_got = {
                    let mut got = g.lock().unwrap();
                    got.push(Got {
                        line: line.trim().to_string(),
                        headers,
                        body: String::from_utf8_lossy(&body).into_owned(),
                    });
                    got.len()
                };
                let reply = {
                    let script = s.lock().unwrap();
                    script[(n_got - 1).min(script.len() - 1)].clone()
                };
                let mut out = format!(
                    "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reply.body.len()
                );
                for (k, v) in &reply.headers {
                    out.push_str(&format!("{k}: {v}\r\n"));
                }
                out.push_str("\r\n");
                out.push_str(&reply.body);
                let _ = stream.write_all(out.as_bytes());
                let _ = stream.flush();
            }
        });
        Server { port, script, got }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The requests so far.
    pub fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }

    pub fn count(&self) -> usize {
        self.got.lock().unwrap().len()
    }
}

/// Writes a file with the mode `mode`.
pub fn write_mode(path: &Path, text: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A project directory with `inputs/local/llm.json` holding one profile `api` of
/// `format` at `url` with `model`, its key in the file `key_file` (outside the project).
pub fn project(
    dir: &Path,
    format: &str,
    url: &str,
    model: &str,
    key_file: Option<&Path>,
) -> PathBuf {
    let root = dir.join("p");
    std::fs::create_dir_all(&root).unwrap();
    let mut profile = json!({"format": format, "url": url, "model": model});
    if let Some(k) = key_file {
        profile["key_file"] = json!(k);
    }
    let llm = json!({"profiles": {"api": profile}});
    write_mode(&root.join("inputs/local/llm.json"), &llm.to_string(), 0o600);
    root
}

/// Every file under `dir` with its bytes.
pub fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                todo.push(p);
            } else {
                out.push((p.clone(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out
}
