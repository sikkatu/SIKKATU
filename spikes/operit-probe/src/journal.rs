// SPDX-License-Identifier: AGPL-3.0-or-later
//! `probe.log`: one JSON line per call or event, with `actor` and `channel` decided by the
//! rules of the real journal (CLI: `user` only when stdin and stdout are terminals and
//! `--as-agent` / `SIKKATU_AS_AGENT=1` are absent; HTTP and MCP: always `agent`). Lines are
//! chained like `ops.jsonl`: `seq` grows by one and `prev` is the SHA-256 of the line before,
//! appended under `File::lock`, so lines of concurrent processes neither interleave nor repeat
//! a `seq`. When the lock itself fails the line is still written and says so.
use std::fs::{self, OpenOptions};
use std::io::{IsTerminal, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::util::{sha256_hex, utc_now};

#[derive(Clone, Debug)]
pub struct Journal {
    pub path: PathBuf,
}

impl Journal {
    pub fn new(path: PathBuf) -> Journal {
        Journal { path }
    }

    /// `SIKKATU_PROBE_LOG`, else `$HOME/sikkatu-probe/probe.log`.
    pub fn default_path() -> PathBuf {
        if let Some(p) = std::env::var_os("SIKKATU_PROBE_LOG") {
            return PathBuf::from(p);
        }
        let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
        home.join("sikkatu-probe").join("probe.log")
    }

    /// Appends one entry and returns its `seq`.
    pub fn append(&self, mut entry: Value) -> Result<u64, String> {
        if let Some(dir) = self.path.parent() {
            if !dir.as_os_str().is_empty() {
                fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
        }
        let mut f = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&self.path)
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        let locked = f.lock().map_err(|e| e.to_string());
        let (seq, prev) = last_seq_and_hash(&mut f)?;
        entry["seq"] = json!(seq + 1);
        entry["prev"] = json!(prev);
        entry["ts"] = json!(utc_now());
        entry["pid"] = json!(std::process::id());
        if let Err(e) = &locked {
            entry["lock_error"] = json!(e);
        }
        let mut line = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
        line.push('\n');
        f.write_all(line.as_bytes())
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        f.flush().map_err(|e| e.to_string())?;
        if locked.is_ok() {
            let _ = f.unlock();
        }
        Ok(seq + 1)
    }

    /// Every entry, in order; a line that is not JSON comes back as `{"torn": "<text>"}`.
    pub fn read_all(&self) -> Vec<Value> {
        read_lines(&self.path)
    }
}

pub fn read_lines(path: &Path) -> Vec<Value> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|_| json!({ "torn": l })))
        .collect()
}

/// `seq` and SHA-256 of the last line of an open journal (0 and 64 zeros when empty).
pub fn last_seq_and_hash(f: &mut fs::File) -> Result<(u64, String), String> {
    f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut text = String::new();
    f.read_to_string(&mut text).map_err(|e| e.to_string())?;
    let Some(last) = text.lines().rev().find(|l| !l.trim().is_empty()) else {
        return Ok((0, "0".repeat(64)));
    };
    let seq = serde_json::from_str::<Value>(last)
        .ok()
        .and_then(|v| v.get("seq").and_then(Value::as_u64))
        .unwrap_or(0);
    Ok((seq, sha256_hex(last.as_bytes())))
}

/// `actor` of a command-line call and the facts it came from.
pub fn cli_actor(as_agent_flag: bool) -> (&'static str, Value) {
    let stdin_tty = std::io::stdin().is_terminal();
    let stdout_tty = std::io::stdout().is_terminal();
    let env = std::env::var("SIKKATU_AS_AGENT").is_ok_and(|v| v == "1");
    let actor = if as_agent_flag || env || !(stdin_tty && stdout_tty) {
        "agent"
    } else {
        "user"
    };
    (
        actor,
        json!({"stdin_tty": stdin_tty, "stdout_tty": stdout_tty,
               "as_agent_flag": as_agent_flag, "as_agent_env": env}),
    )
}

/// A line for one call.
pub fn call_entry(channel: &str, actor: &str, reply: &Value, ms: u128, detail: Value) -> Value {
    json!({
        "kind": "call", "channel": channel, "actor": actor,
        "op": reply.get("op").cloned().unwrap_or(Value::Null),
        "ok": reply.get("ok").cloned().unwrap_or(Value::Null),
        "code": crate::ops::code_of(reply),
        "ms": ms as u64, "detail": detail
    })
}

/// A line for anything else: an MCP handshake, an HTTP refusal, a lock test, a note.
pub fn event(kind: &str, channel: &str, detail: Value) -> Value {
    json!({ "kind": kind, "channel": channel, "detail": detail })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_and_seq() {
        let dir = std::env::temp_dir().join(format!("s-operit-journal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let j = Journal::new(dir.join("probe.log"));
        assert_eq!(j.append(event("note", "cli", json!({"a": 1}))).unwrap(), 1);
        assert_eq!(
            j.append(event("note", "cli", json!({"\u{0442}\u{0435}\u{043a}\u{0441}\u{0442}": "\u{0451}\u{043b}\u{043a}\u{0430}"})))
                .unwrap(),
            2
        );
        let lines = j.read_all();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["prev"], "0".repeat(64));
        let first = fs::read_to_string(&j.path).unwrap();
        let first = first.lines().next().unwrap();
        assert_eq!(lines[1]["prev"], sha256_hex(first.as_bytes()));
        assert_eq!(
            lines[1]["detail"]["\u{0442}\u{0435}\u{043a}\u{0441}\u{0442}"],
            "\u{0451}\u{043b}\u{043a}\u{0430}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
