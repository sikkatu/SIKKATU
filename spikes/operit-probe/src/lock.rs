// SPDX-License-Identifier: AGPL-3.0-or-later
//! `probe lock DIR`: does `File::lock` (flock) work in this directory, between two processes?
//!
//! 1. Exclusion: a child holds an exclusive lock; `try_lock` here must say `WouldBlock`, and
//!    succeed once the child has exited. A filesystem that accepts every lock without
//!    excluding anything shows up here as "acquired".
//! 2. Shared locks: with a child holding a shared lock, `try_lock_shared` succeeds and
//!    `try_lock` is blocked.
//! 3. The journal test of Sikkatu: two processes with one changing operation each (exclusive
//!    `.lock`), then two processes with 100 reads each (shared `.lock`), every one appending to
//!    `ops.jsonl` under its own exclusive lock. The journal must have 202 whole lines, `seq`
//!    1..202 without gaps or repeats, and a continuous `prev` chain.
//! 4. The fallback `.lock.pid`: created with `create_new`; a second `create_new` must fail
//!    while it exists.
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::journal::last_seq_and_hash;
use crate::util::sha256_hex;

const LOCK: &str = ".lock";
const JOURNAL: &str = "ops.jsonl";

fn open_lock(dir: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(LOCK))
}

fn try_result(r: Result<(), TryLockError>) -> String {
    match r {
        Ok(()) => "acquired".into(),
        Err(TryLockError::WouldBlock) => "blocked".into(),
        Err(TryLockError::Error(e)) => format!("error: {e}"),
    }
}

fn spawn_worker(dir: &Path, mode: &str, n: u64) -> std::io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .arg("lock-worker")
        .arg(dir)
        .arg(mode)
        .arg(n.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

/// Waits up to 15 s for the child to print `locked`.
fn wait_locked(child: &mut Child) -> Result<(), String> {
    let out = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let _ = BufReader::new(out).read_line(&mut line);
        let _ = tx.send(line);
    });
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(l) if l.trim() == "locked" => Ok(()),
        Ok(l) => Err(format!("worker said {:?}", l.trim())),
        Err(_) => Err("worker did not lock within 15 s".into()),
    }
}

fn finish(child: Child) -> Value {
    match child.wait_with_output() {
        Ok(o) => json!({"exit": o.status.code(),
                        "stderr": String::from_utf8_lossy(&o.stderr).trim().to_string()}),
        Err(e) => json!({"exit": null, "stderr": e.to_string()}),
    }
}

/// Exclusion with an exclusive (`shared == false`) or a shared lock held by a child.
fn exclusion(dir: &Path, shared: bool) -> Value {
    let mode = if shared {
        "hold-shared"
    } else {
        "hold-exclusive"
    };
    let mut child = match spawn_worker(dir, mode, 3) {
        Ok(c) => c,
        Err(e) => return json!({"error": format!("spawn: {e}")}),
    };
    if let Err(e) = wait_locked(&mut child) {
        let w = finish(child);
        return json!({"error": e, "worker": w});
    }
    let mut out = json!({});
    match open_lock(dir) {
        Ok(f) => {
            if shared {
                let r = f.try_lock_shared();
                let acquired = r.is_ok();
                out["shared_while_shared"] = json!(try_result(r));
                if acquired {
                    let _ = f.unlock();
                }
            }
            let r = f.try_lock();
            let acquired = r.is_ok();
            out["exclusive_while_held"] = json!(try_result(r));
            if acquired {
                let _ = f.unlock();
            }
            out["worker"] = finish(child);
            let r = f.try_lock();
            let acquired = r.is_ok();
            out["exclusive_after_exit"] = json!(try_result(r));
            if acquired {
                let _ = f.unlock();
            }
        }
        Err(e) => {
            out["error"] = json!(format!("open {LOCK}: {e}"));
            out["worker"] = finish(child);
        }
    }
    out
}

/// Two workers at once, `n` operations each.
fn pair(dir: &Path, mode: &str, n: u64) -> Value {
    let started = Instant::now();
    let a = spawn_worker(dir, mode, n);
    let b = spawn_worker(dir, mode, n);
    let mut out = Vec::new();
    for c in [a, b] {
        out.push(match c {
            Ok(c) => finish(c),
            Err(e) => json!({"exit": null, "stderr": format!("spawn: {e}")}),
        });
    }
    json!({"mode": mode, "each": n, "workers": out, "ms": started.elapsed().as_millis() as u64})
}

/// Checks `ops.jsonl`: whole lines, `seq` 1..n, the `prev` chain.
pub fn verify_journal(path: &Path, expected: u64) -> Value {
    let text = fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
    let mut torn = 0;
    let mut seq_ok = true;
    let mut chain_ok = true;
    let mut prev_hash = "0".repeat(64);
    for (i, l) in lines.iter().enumerate() {
        match serde_json::from_str::<Value>(l) {
            Ok(v) => {
                if v.get("seq").and_then(Value::as_u64) != Some(i as u64 + 1) {
                    seq_ok = false;
                }
                if v.get("prev").and_then(Value::as_str) != Some(prev_hash.as_str()) {
                    chain_ok = false;
                }
            }
            Err(_) => torn += 1,
        }
        prev_hash = sha256_hex(l.as_bytes());
    }
    let ok = torn == 0 && seq_ok && chain_ok && lines.len() as u64 == expected;
    json!({"lines": lines.len(), "expected": expected, "torn": torn, "seq_ok": seq_ok,
           "chain_ok": chain_ok, "ok": ok})
}

/// The `.lock.pid` fallback: `create_new` once, then a second `create_new` must fail.
fn pid_file(dir: &Path) -> Value {
    let p = dir.join(".lock.pid");
    let _ = fs::remove_file(&p);
    let first = OpenOptions::new().write(true).create_new(true).open(&p);
    let first_ok = match first {
        Ok(mut f) => {
            let _ = writeln!(f, "{}", std::process::id());
            true
        }
        Err(e) => return json!({"ok": false, "first": e.to_string()}),
    };
    let second = OpenOptions::new().write(true).create_new(true).open(&p);
    let second_refused = matches!(&second, Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists);
    let removed = fs::remove_file(&p).is_ok();
    json!({"ok": first_ok && second_refused && removed, "second_refused": second_refused,
           "second": second.err().map(|e| e.to_string())})
}

/// Runs every test in `dir` and returns the report; `ok` is true when all passed.
pub fn run(dir: &Path) -> Value {
    if let Err(e) = fs::create_dir_all(dir) {
        return json!({"dir": dir.display().to_string(), "ok": false,
                      "error": format!("mkdir: {e}")});
    }
    let _ = fs::remove_file(dir.join(JOURNAL));
    let canonical = fs::canonicalize(dir)
        .map_or_else(|_| dir.display().to_string(), |p| p.display().to_string());
    let exclusive = exclusion(dir, false);
    let shared = exclusion(dir, true);
    let writes = pair(dir, "write", 1);
    let reads = pair(dir, "read", 100);
    let journal = verify_journal(&dir.join(JOURNAL), 202);
    let pid = pid_file(dir);
    let workers_ok = [&writes, &reads].iter().all(|p| {
        p["workers"]
            .as_array()
            .is_some_and(|w| w.iter().all(|x| x["exit"] == json!(0)))
    });
    let exclusion_ok = exclusive["exclusive_while_held"] == "blocked"
        && exclusive["exclusive_after_exit"] == "acquired";
    let shared_ok =
        shared["shared_while_shared"] == "acquired" && shared["exclusive_while_held"] == "blocked";
    let flock_ok = exclusion_ok && shared_ok && workers_ok && journal["ok"] == true;
    json!({
        "dir": canonical, "flock_ok": flock_ok, "pid_file_ok": pid["ok"],
        "ok": flock_ok,
        "exclusive": exclusive, "shared": shared, "writes": writes, "reads": reads,
        "journal": journal, "pid_file": pid
    })
}

fn append(dir: &Path, kind: &str) -> Result<(), String> {
    let mut j = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(dir.join(JOURNAL))
        .map_err(|e| format!("open {JOURNAL}: {e}"))?;
    j.lock().map_err(|e| format!("lock {JOURNAL}: {e}"))?;
    let (seq, prev) = last_seq_and_hash(&mut j)?;
    let line = json!({"seq": seq + 1, "prev": prev, "pid": std::process::id(), "kind": kind});
    let mut text = line.to_string();
    text.push('\n');
    j.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    j.flush().map_err(|e| e.to_string())?;
    j.unlock().map_err(|e| format!("unlock {JOURNAL}: {e}"))
}

/// `probe lock-worker DIR MODE N`: the child processes of `run`.
pub fn worker(dir: &Path, mode: &str, n: u64) -> i32 {
    let res = (|| -> Result<(), String> {
        let f = open_lock(dir).map_err(|e| format!("open {LOCK}: {e}"))?;
        match mode {
            "hold-exclusive" | "hold-shared" => {
                if mode == "hold-exclusive" {
                    f.lock()
                } else {
                    f.lock_shared()
                }
                .map_err(|e| format!("lock {LOCK}: {e}"))?;
                println!("locked");
                let _ = std::io::stdout().flush();
                thread::sleep(Duration::from_secs(n));
                Ok(())
            }
            "write" | "read" => {
                for _ in 0..n {
                    if mode == "write" {
                        f.lock()
                    } else {
                        f.lock_shared()
                    }
                    .map_err(|e| format!("lock {LOCK}: {e}"))?;
                    let r = append(dir, mode);
                    f.unlock().map_err(|e| format!("unlock {LOCK}: {e}"))?;
                    r?;
                }
                Ok(())
            }
            _ => Err(format!("unknown mode {mode}")),
        }
    })();
    match res {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            3
        }
    }
}
