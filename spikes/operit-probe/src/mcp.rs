// SPDX-License-Identifier: AGPL-3.0-or-later
//! `probe mcp`: an MCP server over stdio (one JSON-RPC message per line) that speaks both eras
//! Sikkatu has to speak:
//!
//! - up to 2025-11-25: `initialize` (the reply names the version the client asked for when the
//!   probe knows it, else the newest), `notifications/initialized`, then ordinary requests;
//! - 2026-07-28, stateless: `server/discover`, and every request carries
//!   `_meta["io.modelcontextprotocol/protocolVersion"]`; results get `resultType`, lists also
//!   `ttlMs` and `cacheScope` (set so that nothing is cached), and the server names itself in
//!   `_meta["io.modelcontextprotocol/serverInfo"]`.
//!
//! The era is taken per request from its `_meta`. Tools are the probe operations with `_`
//! instead of `.`; a refused call (`design_run`) is a tool result with `isError: true` and the
//! `Reply` as text, an unknown tool is a JSON-RPC error. Calls run on their own threads, so a
//! `notifications/cancelled` from a client that gave up reaches a running `wait`. Everything
//! the client says about itself goes to `probe.log`; stdout carries the protocol only.
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use serde_json::{json, Value};

use crate::journal::{call_entry, event, Journal};
use crate::ops::{self, Channel};
use crate::texts::{fill, t};

pub const MODERN: &str = "2026-07-28";
/// Versions of the initialize era the probe answers with, newest first.
pub const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Tool name, operation, input schema; the description comes from `texts.json`.
pub struct Tool {
    pub name: &'static str,
    pub op: &'static str,
    pub schema: fn() -> Value,
}

impl Tool {
    pub fn description(&self) -> &'static str {
        t(&format!("/tools/{}", self.name))
    }
}

/// A schema property with its description from `texts.json` (`/params/<tool>.<name>`).
fn prop(tool: &str, name: &str, kind: &str) -> Value {
    json!({"type": kind, "description": t(&format!("/params/{tool}.{name}"))})
}

pub const TOOLS: [Tool; 5] = [
    Tool {
        name: "model_summary",
        op: "model.summary",
        schema: || {
            json!({"type": "object", "properties": {
                "project": prop("model_summary", "project", "string")
            }, "required": ["project"]})
        },
    },
    Tool {
        name: "design_run",
        op: "design.run",
        schema: || {
            json!({"type": "object", "properties": {
                "project": prop("design_run", "project", "string"),
                "reason": prop("design_run", "reason", "string")
            }, "required": ["project"]})
        },
    },
    Tool {
        name: "wait",
        op: "wait",
        schema: || {
            json!({"type": "object", "properties": {
                "seconds": prop("wait", "seconds", "integer")
            }, "required": ["seconds"]})
        },
    },
    Tool {
        name: "big",
        op: "big",
        schema: || {
            json!({"type": "object", "properties": {
                "bytes": prop("big", "bytes", "integer")
            }, "required": ["bytes"]})
        },
    },
    Tool {
        name: "echo",
        op: "echo",
        schema: || {
            let mut list = prop("echo", "list", "array");
            list["items"] = json!({"type": "string"});
            json!({"type": "object", "properties": {
                "text": prop("echo", "text", "string"),
                "count": prop("echo", "count", "integer"),
                "flag": prop("echo", "flag", "boolean"),
                "data": prop("echo", "data", "object"),
                "list": list
            }, "required": ["text"]})
        },
    },
];

fn annotations(op: &str) -> Value {
    let read = ops::find(op).is_some_and(|o| o.effect == "read");
    json!({"readOnlyHint": read, "destructiveHint": false, "idempotentHint": read,
           "openWorldHint": false})
}

fn tools_json() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|tool| {
            json!({"name": tool.name, "description": tool.description(),
                   "inputSchema": (tool.schema)(), "annotations": annotations(tool.op)})
        })
        .collect()
}

fn capabilities() -> Value {
    json!({"tools": {"listChanged": false}, "prompts": {"listChanged": false}})
}

fn server_info() -> Value {
    json!({"name": "sikkatu-probe", "version": env!("CARGO_PKG_VERSION")})
}

/// Shared output: one line per message, written whole.
#[derive(Clone)]
pub struct Out(Arc<Mutex<Box<dyn Write + Send>>>);

impl Out {
    pub fn new(w: Box<dyn Write + Send>) -> Out {
        Out(Arc::new(Mutex::new(w)))
    }

    fn send(&self, msg: &Value) {
        let mut line = serde_json::to_string(msg).unwrap_or_default();
        line.push('\n');
        if let Ok(mut w) = self.0.lock() {
            let _ = w.write_all(line.as_bytes());
            let _ = w.flush();
        }
    }
}

fn reply(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: &Value, code: i64, message: &str, data: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message, "data": data}})
}

/// The protocol version a request of the stateless era names, if it names one.
fn modern_version(params: &Value) -> Option<&str> {
    params
        .pointer("/_meta/io.modelcontextprotocol~1protocolVersion")
        .and_then(Value::as_str)
}

/// Adds the fields of the stateless era to a result.
fn modernise(mut result: Value, list: bool) -> Value {
    result["resultType"] = json!("complete");
    result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server_info()});
    if list {
        result["ttlMs"] = json!(0);
        result["cacheScope"] = json!("private");
    }
    result
}

/// Calls in flight: request id -> (cancel flag, start).
type Running = Arc<Mutex<HashMap<String, (Arc<AtomicBool>, Instant)>>>;

/// Serves until stdin ends. Returns the exit code.
pub fn serve(input: impl BufRead, out: Out, journal: Journal) -> i32 {
    let running: Running = Arc::new(Mutex::new(HashMap::new()));
    let started = Instant::now();
    let mut workers = Vec::new();
    let _ = journal.append(event(
        "mcp-start",
        "mcp",
        json!({"cwd": std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default(),
               "args": std::env::args().collect::<Vec<_>>()}),
    ));
    for line in input.lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                out.send(&rpc_error(
                    &Value::Null,
                    -32700,
                    "parse error",
                    json!(e.to_string()),
                ));
                let _ = journal.append(event("mcp-bad-json", "mcp", json!({"line": line})));
                continue;
            }
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let Some(id) = msg.get("id").cloned() else {
            // A notification (or a response to nothing we asked).
            let mut detail =
                json!({"method": method, "at_ms": started.elapsed().as_millis() as u64});
            if method == "notifications/cancelled" {
                let key = params
                    .get("requestId")
                    .map(Value::to_string)
                    .unwrap_or_default();
                if let Some((flag, t)) = running.lock().ok().and_then(|m| m.get(&key).cloned()) {
                    flag.store(true, Ordering::SeqCst);
                    detail["after_ms"] = json!(t.elapsed().as_millis() as u64);
                }
                detail["reason"] = params.get("reason").cloned().unwrap_or(Value::Null);
                detail["request"] = json!(key);
            }
            let _ = journal.append(event("mcp-notification", "mcp", detail));
            continue;
        };
        let modern = modern_version(&params).map(str::to_string);
        if let Some(v) = &modern {
            if v != MODERN && method != "server/discover" {
                let mut supported = vec![MODERN];
                supported.extend(LEGACY);
                out.send(&rpc_error(
                    &id,
                    -32022,
                    "unsupported protocol version",
                    json!({"supported": supported, "requested": v}),
                ));
                let _ = journal.append(event(
                    "mcp-unsupported-version",
                    "mcp",
                    json!({"method": method, "requested": v}),
                ));
                continue;
            }
        }
        let fin = |result: Value, list: bool| -> Value {
            if modern.is_some() {
                modernise(result, list)
            } else {
                result
            }
        };
        match method {
            "initialize" => {
                let asked = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let chosen = if LEGACY.contains(&asked) {
                    asked
                } else {
                    LEGACY[0]
                };
                let _ = journal.append(event(
                    "mcp-initialize",
                    "mcp",
                    json!({"protocolVersion": asked, "answered": chosen,
                           "clientInfo": params.get("clientInfo"),
                           "capabilities": params.get("capabilities")}),
                ));
                out.send(&reply(
                    &id,
                    json!({"protocolVersion": chosen, "capabilities": capabilities(),
                           "serverInfo": server_info(), "instructions": t("/instructions")}),
                ));
            }
            "server/discover" => {
                let mut supported = vec![MODERN];
                supported.extend(LEGACY);
                let _ = journal.append(event(
                    "mcp-discover",
                    "mcp",
                    json!({"meta": params.get("_meta")}),
                ));
                out.send(&reply(
                    &id,
                    modernise(
                        json!({"supportedVersions": supported, "capabilities": capabilities(),
                               "instructions": t("/instructions")}),
                        true,
                    ),
                ));
            }
            "ping" | "logging/setLevel" => out.send(&reply(&id, fin(json!({}), false))),
            "tools/list" => {
                let _ = journal.append(event(
                    "mcp-list",
                    "mcp",
                    json!({"method": method, "era": modern.as_deref().unwrap_or("initialize")}),
                ));
                out.send(&reply(&id, fin(json!({"tools": tools_json()}), true)));
            }
            "prompts/list" => {
                let _ = journal.append(event("mcp-list", "mcp", json!({"method": method})));
                out.send(&reply(
                    &id,
                    fin(
                        json!({"prompts": [{"name": "call-protocol",
                                             "description": t("/prompt_title")}]}),
                        true,
                    ),
                ));
            }
            "prompts/get" => {
                let _ = journal.append(event("mcp-list", "mcp", json!({"method": method})));
                out.send(&reply(
                    &id,
                    fin(
                        json!({"description": t("/prompt_title"), "messages": [
                            {"role": "user", "content": {"type": "text", "text": t("/prompt")}}]}),
                        false,
                    ),
                ));
            }
            "resources/list" => out.send(&reply(&id, fin(json!({"resources": []}), true))),
            "resources/templates/list" => {
                out.send(&reply(&id, fin(json!({"resourceTemplates": []}), true)))
            }
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let Some(tool) = TOOLS.iter().find(|t| t.name == name) else {
                    let _ = journal.append(event("mcp-unknown-tool", "mcp", json!({"name": name})));
                    out.send(&rpc_error(
                        &id,
                        -32602,
                        &format!("unknown tool {name}"),
                        json!({}),
                    ));
                    continue;
                };
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let token = params.pointer("/_meta/progressToken").cloned();
                let flag = Arc::new(AtomicBool::new(false));
                let key = id.to_string();
                if let Ok(mut m) = running.lock() {
                    m.insert(key.clone(), (flag.clone(), Instant::now()));
                }
                let (out, journal, running) = (out.clone(), journal.clone(), running.clone());
                let is_modern = modern.is_some();
                workers.push(thread::spawn(move || {
                    let t0 = Instant::now();
                    let mut call = json!({"op": tool.op, "args": args.clone()});
                    if let Some(p) = args.get("project") {
                        call["project"] = p.clone();
                    }
                    let progress_out = out.clone();
                    let mut progress = |done: u64, total: u64| {
                        if let Some(tok) = &token {
                            progress_out.send(&json!({"jsonrpc": "2.0",
                                "method": "notifications/progress",
                                "params": {"progressToken": tok, "progress": done, "total": total,
                                           "message": fill("/progress", &[("done", &done.to_string()), ("total", &total.to_string())])}}));
                        }
                    };
                    let r = ops::run(&call, Channel::Mcp, &flag, &mut progress);
                    let cancelled = flag.load(Ordering::SeqCst);
                    if let Ok(mut m) = running.lock() {
                        m.remove(&key);
                    }
                    let detail = json!({"tool": name, "arguments": args, "cancelled": cancelled,
                                        "progress_token": token.is_some()});
                    let _ = journal.append(call_entry("mcp", "agent", &r, t0.elapsed().as_millis(), detail));
                    if cancelled {
                        return; // a cancelled request gets no response
                    }
                    let ok = r.get("ok").and_then(Value::as_bool).unwrap_or(false);
                    let mut result = json!({
                        "content": [{"type": "text", "text": serde_json::to_string(&r).unwrap_or_default()}],
                        "structuredContent": r, "isError": !ok
                    });
                    if is_modern {
                        result = modernise(result, false);
                    }
                    out.send(&reply(&id, result));
                }));
            }
            _ => {
                let _ = journal.append(event(
                    "mcp-unknown-method",
                    "mcp",
                    json!({"method": method}),
                ));
                out.send(&rpc_error(
                    &id,
                    -32601,
                    &format!("method not found: {method}"),
                    json!({}),
                ));
            }
        }
    }
    for w in workers {
        let _ = w.join();
    }
    let _ = journal.append(event(
        "mcp-end",
        "mcp",
        json!({"after_ms": started.elapsed().as_millis() as u64}),
    ));
    0
}
