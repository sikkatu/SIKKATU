// SPDX-License-Identifier: AGPL-3.0-or-later
//! The probe's stand-in operations. Every interface turns its input into the same `Call`
//! and gets the same `Reply` (`ok`, `op`, `seq`, `result` or `error`), the way
//! `sikkatu_ops::dispatch` will. Descriptions and refusal messages come from `texts.json`:
//! Russian, with the characters that break first in a wrong encoding.
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::texts::{fill, summary, t};
use crate::util::sha256_hex;

/// Upper bounds of the probe operations.
pub const MAX_WAIT_S: f64 = 600.0;
pub const MAX_BIG_BYTES: u64 = 8 * 1024 * 1024;
/// Bytes per line of `big`: seven digits, a space, 55 `x`, a line feed.
pub const BIG_LINE: u64 = 64;

pub struct Op {
    pub name: &'static str,
    pub effect: &'static str,
    pub agent: bool,
}

impl Op {
    /// The description from `texts.json`.
    pub fn description(&self) -> &'static str {
        t(&format!("/ops/{}", self.name))
    }
}

pub const OPS: [Op; 7] = [
    Op {
        name: "ops.catalog",
        effect: "read",
        agent: true,
    },
    Op {
        name: "model.summary",
        effect: "read",
        agent: true,
    },
    Op {
        name: "design.run",
        effect: "additive",
        agent: false,
    },
    Op {
        name: "wait",
        effect: "read",
        agent: true,
    },
    Op {
        name: "big",
        effect: "read",
        agent: true,
    },
    Op {
        name: "echo",
        effect: "read",
        agent: true,
    },
    Op {
        name: "fail",
        effect: "read",
        agent: true,
    },
];

/// Which interface made the call; `big` prints its text itself on the command line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channel {
    Cli,
    Http,
    Mcp,
}

impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Channel::Cli => "cli",
            Channel::Http => "http",
            Channel::Mcp => "mcp",
        }
    }
}

pub fn find(name: &str) -> Option<&'static Op> {
    OPS.iter().find(|o| o.name == name)
}

pub fn ok(op: &str, effect: &str, result: Value, started: Instant) -> Value {
    json!({
        "ok": true, "op": op, "seq": null, "effect": effect, "result": result,
        "issues": [], "timing_ms": started.elapsed().as_millis() as u64
    })
}

pub fn err(op: &str, code: &str, message: &str, data: Value) -> Value {
    json!({
        "ok": false, "op": op, "seq": null,
        "error": { "code": code, "message": message, "issues": [], "data": data }
    })
}

/// The error code of a reply, `None` for a success.
pub fn code_of(reply: &Value) -> Option<&str> {
    reply.pointer("/error/code").and_then(Value::as_str)
}

/// HTTP status of a reply, by the table of call codes.
pub fn http_status(reply: &Value) -> u16 {
    match code_of(reply) {
        None => 200,
        Some("bad-request") => 400,
        Some("unauthorized") => 401,
        Some("gate-blocked") => 403,
        Some("unknown-op") => 404,
        Some("body-too-large") => 413,
        Some("bad-args") | Some("op-failed") => 422,
        Some(_) => 500,
    }
}

/// Exit code of `probe call`, by the same table.
pub fn exit_code(reply: &Value) -> i32 {
    match code_of(reply) {
        None => 0,
        Some("bad-request" | "unauthorized" | "unknown-op" | "bad-args" | "body-too-large") => 2,
        Some("gate-blocked") => 4,
        Some("op-failed") => 6,
        Some(_) => 70,
    }
}

/// The lines of `big`: `bytes` rounded down to whole lines of 64 bytes.
pub fn big_text(bytes: u64) -> String {
    let lines = bytes.min(MAX_BIG_BYTES) / BIG_LINE;
    let mut s = String::with_capacity((lines * BIG_LINE) as usize);
    let tail = "x".repeat(55);
    for i in 1..=lines {
        s.push_str(&format!("{i:07} {tail}\n"));
    }
    s
}

fn json_type(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// A number argument that may come as a number or as a numeric string.
fn number_arg(args: &Map<String, Value>, name: &str) -> Result<Option<f64>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64()),
        Some(Value::String(s)) => s
            .trim()
            .parse::<f64>()
            .map(Some)
            .map_err(|_| format!("/{name}: not a number: {s:?}")),
        Some(v) => Err(format!("/{name}: {} instead of a number", json_type(v))),
    }
}

/// Runs one call. `progress(done_s, total_s)` is called every 5 s of `wait`; `cancel` stops
/// a `wait` early (an MCP client that gave up).
pub fn run(
    call: &Value,
    channel: Channel,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Value {
    let started = Instant::now();
    let Some(op) = call.get("op").and_then(Value::as_str) else {
        return err("", "bad-request", t("/errors/no-op"), json!({}));
    };
    let empty = Map::new();
    let args = match call.get("args") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(m)) => m,
        Some(_) => {
            return err(
                op,
                "bad-args",
                t("/errors/args-object"),
                json!({"path": "/args"}),
            );
        }
    };
    let Some(def) = find(op) else {
        return err(
            op,
            "unknown-op",
            &fill("/errors/unknown-op", &[("op", op)]),
            json!({}),
        );
    };
    match op {
        "ops.catalog" => {
            let ops: Vec<Value> = OPS
                .iter()
                .map(|o| {
                    json!({"name": o.name, "effect": o.effect, "agent": o.agent,
                           "description": o.description()})
                })
                .collect();
            ok(op, def.effect, json!({ "ops": ops }), started)
        }
        "model.summary" => {
            let project = call
                .get("project")
                .and_then(Value::as_str)
                .unwrap_or("demo");
            ok(
                op,
                def.effect,
                json!({"project": project, "text": summary(), "storeys": 2, "rooms": 7}),
                started,
            )
        }
        "design.run" => err(op, "gate-blocked", t("/errors/gate-blocked"), json!({})),
        "wait" => {
            let seconds = match number_arg(args, "seconds") {
                Ok(v) => v.unwrap_or(1.0),
                Err(e) => return err(op, "bad-args", &e, json!({"path": "/args/seconds"})),
            };
            if !(0.0..=MAX_WAIT_S).contains(&seconds) {
                return err(
                    op,
                    "bad-args",
                    t("/errors/seconds"),
                    json!({"path": "/args/seconds"}),
                );
            }
            let total = Duration::from_secs_f64(seconds);
            let mut next_report = 5;
            while started.elapsed() < total {
                if cancel.load(Ordering::SeqCst) {
                    return err(
                        op,
                        "op-failed",
                        t("/errors/cancelled"),
                        json!({"after_ms": started.elapsed().as_millis() as u64}),
                    );
                }
                sleep((total - started.elapsed()).min(Duration::from_millis(200)));
                let done = started.elapsed().as_secs();
                if done >= next_report && started.elapsed() < total {
                    progress(done, seconds.ceil() as u64);
                    next_report += 5;
                }
            }
            ok(op, def.effect, json!({"slept_s": seconds}), started)
        }
        "big" => {
            let bytes = match number_arg(args, "bytes") {
                Ok(v) => v.unwrap_or(1_048_576.0),
                Err(e) => return err(op, "bad-args", &e, json!({"path": "/args/bytes"})),
            };
            if !(0.0..=MAX_BIG_BYTES as f64).contains(&bytes) {
                return err(
                    op,
                    "bad-args",
                    t("/errors/bytes"),
                    json!({"path": "/args/bytes"}),
                );
            }
            let text = big_text(bytes as u64);
            let mut result = json!({
                "bytes": text.len(), "lines": text.len() as u64 / BIG_LINE,
                "sha256": sha256_hex(text.as_bytes())
            });
            if channel != Channel::Cli {
                result["text"] = Value::String(text);
            }
            ok(op, def.effect, result, started)
        }
        "echo" => {
            let types: Map<String, Value> = args
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(json_type(v).to_string())))
                .collect();
            ok(
                op,
                def.effect,
                json!({"args": Value::Object(args.clone()), "types": types}),
                started,
            )
        }
        "fail" => err(op, "op-failed", t("/errors/op-failed"), json!({})),
        _ => err(op, "internal", t("/errors/internal"), json!({})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(v: Value) -> Value {
        run(&v, Channel::Http, &AtomicBool::new(false), &mut |_, _| {})
    }

    #[test]
    fn catalog_and_summary() {
        let r = call(json!({"op": "ops.catalog"}));
        assert_eq!(r["ok"], true);
        assert_eq!(r["result"]["ops"].as_array().unwrap().len(), OPS.len());
        let project = t("/test/project");
        let r = call(json!({"op": "model.summary", "project": project}));
        assert_eq!(r["result"]["text"], summary());
        assert_eq!(r["result"]["project"], project);
        for o in &OPS {
            assert!(!o.description().is_empty());
        }
    }

    #[test]
    fn codes_statuses_exits() {
        let r = call(json!({"op": "design.run"}));
        assert_eq!(code_of(&r), Some("gate-blocked"));
        assert_eq!((http_status(&r), exit_code(&r)), (403, 4));
        let r = call(json!({"op": "fail"}));
        assert_eq!((http_status(&r), exit_code(&r)), (422, 6));
        let r = call(json!({"op": "nope"}));
        assert_eq!(
            (code_of(&r), http_status(&r), exit_code(&r)),
            (Some("unknown-op"), 404, 2)
        );
        let r = call(json!({"args": {}}));
        assert_eq!(code_of(&r), Some("bad-request"));
        let r = call(json!({"op": "wait", "args": {"seconds": "abc"}}));
        assert_eq!(code_of(&r), Some("bad-args"));
        let r = call(json!({"op": "wait", "args": [1]}));
        assert_eq!(code_of(&r), Some("bad-args"));
    }

    #[test]
    fn big_lines_and_size() {
        let t = big_text(1_048_576);
        assert_eq!(t.len(), 1_048_576);
        assert_eq!(t.lines().count(), 16_384);
        assert!(t.starts_with("0000001 xxx"));
        assert!(t.ends_with("0016384 xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n"));
        let r = call(json!({"op": "big", "args": {"bytes": "130"}}));
        assert_eq!(r["result"]["bytes"], 128);
        assert_eq!(r["result"]["lines"], 2);
        let cli = run(
            &json!({"op": "big", "args": {"bytes": 64}}),
            Channel::Cli,
            &AtomicBool::new(false),
            &mut |_, _| {},
        );
        assert!(cli["result"].get("text").is_none());
    }

    #[test]
    fn echo_types_and_wait() {
        let r = call(
            json!({"op": "echo", "args": {"a": 1, "b": 1.5, "c": "x", "d": {"k": [1]}, "e": true}}),
        );
        assert_eq!(
            r["result"]["types"],
            json!({"a": "integer", "b": "number", "c": "string", "d": "object", "e": "boolean"})
        );
        let mut reports = Vec::new();
        let r = run(
            &json!({"op": "wait", "args": {"seconds": 0.3}}),
            Channel::Mcp,
            &AtomicBool::new(false),
            &mut |d, t| reports.push((d, t)),
        );
        assert_eq!(r["ok"], true);
        assert!(reports.is_empty());
        let stop = AtomicBool::new(true);
        let r = run(
            &json!({"op": "wait", "args": {"seconds": 5}}),
            Channel::Mcp,
            &stop,
            &mut |_, _| {},
        );
        assert_eq!(code_of(&r), Some("op-failed"));
    }
}
