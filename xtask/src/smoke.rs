// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask http-smoke --url URL --token-file FILE [--call JSON]` — a running
//! `sikkatu serve` asked by an HTTP client that is not of this project (`ureq`), PR 6.7: it
//! answers, it lets nobody in without the token, its texts come whole in their letters, what
//! is open to the agent is offered by MCP as well (PR 6.8), and a call comes back as a job
//! however long it takes. `--call` is that call, as `POST /call` takes it
//! (`{"op": "plan.generate", "project": "house"}`); without it the job is the catalog of the
//! operations.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use sikkatu_model::lang::{with, Lang};
use sikkatu_ops::{op_description, skills};

/// How long the server is asked to wait for the job at a time, seconds.
const WAIT: u64 = 50;

struct Asking<'a> {
    agent: ureq::Agent,
    url: &'a str,
    token: &'a str,
}

type Got = Result<(u16, String), String>;

impl Asking<'_> {
    /// The status and the text of the answer to `GET path`.
    fn get(&self, path: &str, token: bool) -> Got {
        let mut request = self.agent.get(format!("{}{path}", self.url));
        if token {
            request = request.header("Authorization", format!("Bearer {}", self.token));
        }
        taken(path, request.call())
    }

    fn post(&self, path: &str, body: &str) -> Got {
        let request = self
            .agent
            .post(format!("{}{path}", self.url))
            .header("Authorization", format!("Bearer {}", self.token));
        taken(path, request.send(body))
    }
}

fn taken(path: &str, got: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Got {
    let mut answer = got.map_err(|e| format!("{path}: {e}"))?;
    let status = answer.status().as_u16();
    let text = answer.body_mut().read_to_string();
    text.map(|t| (status, t))
        .map_err(|e| format!("{path}: {e}"))
}

/// The JSON of an answer that has to have the status `want`.
fn json_of(path: &str, got: Got, want: u16) -> Result<Value, String> {
    let (status, text) = got?;
    if status != want {
        return Err(format!("{path}: {status} instead of {want}: {text}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}

/// What the server at `url` did, a line for each question; or what was wrong.
pub fn smoke(url: &str, token: &str, call: Option<&str>) -> Result<Vec<String>, String> {
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        // This device is asked, whatever proxy the network needs.
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(WAIT + 30)))
        .build()
        .new_agent();
    let s = Asking { agent, url, token };
    let mut done = Vec::new();

    let v = json_of("/health", s.get("/health", false), 200)?;
    let (version, schema) = (&v["version"], &v["schema_version"]);
    done.push(format!("/health: version {version}, schema {schema}"));

    let v = json_of("/ops", s.get("/ops", false), 401)?;
    done.push(format!("/ops without the token: {}", v["error"]["code"]));

    // Russian words, letter for letter as this program has them.
    let v = json_of("/ops", s.get("/ops", true), 200)?;
    let ops = v["result"]["ops"].as_array().ok_or("/ops: no operations")?;
    for op in ops {
        let name = op["op"].as_str().unwrap_or("");
        let words = with(Lang::Ru, || op_description(name)).unwrap_or("");
        if op["description"] != words {
            return Err(format!("/ops: {name}: {}", op["description"]));
        }
    }
    let path = "/skills/call-protocol";
    let skill = skills::skills().iter().find(|k| k.name == "call-protocol");
    if s.get(path, true)?.1 != skill.ok_or("no such skill")?.body {
        return Err(format!("{path}: another text"));
    }
    let list = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let v = json_of("/mcp", s.post("/mcp", list), 200)?;
    let tools = v["result"]["tools"].as_array().ok_or("/mcp: no tools")?;
    for op in ops.iter().filter(|op| op["agent"] == true) {
        let name = op["op"].as_str().unwrap_or("").replace('.', "_");
        if !tools.iter().any(|t| t["name"] == name) {
            return Err(format!("/mcp: there is no tool {name}"));
        }
    }
    done.push(format!(
        "/ops: {} operations; the texts are whole; /mcp: {} tools",
        ops.len(),
        tools.len()
    ));

    let body = call.unwrap_or(r#"{"op":"ops.catalog"}"#);
    let mut job = json_of("/call", s.post("/call?async=1", body), 202)?;
    let name = job["job"].as_str().ok_or("/call: no job")?.to_string();
    while job["state"] != "done" {
        let path = format!("/jobs/{name}?wait={WAIT}");
        job = json_of(&path, s.get(&path, true), 200)?;
    }
    let reply = &job["reply"];
    if reply["ok"] != true {
        return Err(format!("{}: {}", job["op"], reply["error"]["message"]));
    }
    let seconds = job["elapsed_ms"].as_u64().unwrap_or(0) as f64 / 1000.0;
    done.push(format!("{} as a job: done in {seconds:.1} s", job["op"]));
    Ok(done)
}

/// `cargo xtask http-smoke`.
pub fn run(args: &[String]) -> i32 {
    let (url, file, call) = match args {
        [a, url, b, file] if a == "--url" && b == "--token-file" => (url, file, None),
        [a, url, b, file, c, call] if a == "--url" && b == "--token-file" && c == "--call" => {
            (url, file, Some(call.as_str()))
        }
        _ => {
            eprintln!("usage: cargo xtask http-smoke --url URL --token-file FILE [--call JSON]");
            return 2;
        }
    };
    let token = match std::fs::read_to_string(Path::new(file)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("http-smoke: {file}: {e}");
            return 1;
        }
    };
    match smoke(url.trim_end_matches('/'), token.trim(), call) {
        Ok(lines) => {
            for line in lines {
                println!("http-smoke: {line}");
            }
            0
        }
        Err(e) => {
            eprintln!("http-smoke: {e}");
            1
        }
    }
}
