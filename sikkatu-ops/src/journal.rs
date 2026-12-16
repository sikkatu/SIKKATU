// SPDX-License-Identifier: AGPL-3.0-or-later
//! The journal `ops.jsonl`: one JSON line per call, including refusals, only appended,
//! each line chained to the one before by `prev` and sealed by `hash`.
//!
//! * `hash` is the SHA-256 of the line written without its `hash` field (the canonical
//!   one-line form, fields in the order of [`Line`]); `hash` is always the last field, so
//!   a reader checks a line from its own bytes, whatever fields later versions add.
//! * `prev` is the `hash` of the line before; the first line has 64 zeros.
//! * A line is appended under a short exclusive lock of `ops.jsonl` itself: inside it
//!   the last line is read, `seq` and `prev` are taken, the line and its `\n` are written
//!   in one write and `sync_data` follows. Readers of a project run in parallel under the
//!   shared project lock and each appends its own line, so without this lock two of
//!   them would take the same `seq` and `prev`.
//! * Bytes after the last `\n` are what a crash during the append leaves: the line was
//!   never committed, so it is cut off into `ops.jsonl.torn`. A finished line that
//!   does not check, the last one included, is `ops-chain-broken`.
//!
//! Ported from HarnessBIM `memory/oplog.py` 1-71 (`append`, `verify_chain`), which
//! rewrote the whole file on every append; here lines are appended one by one.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sikkatu_model::{sha256_hex, to_canonical_line, DeltaEntry, Sha256Hex, Timestamp};

use crate::call::{CallCode, CallError};
use crate::lock::{lock_file, Held, LockMode, LOCK_WAIT};
use crate::util::{crash, failpoint};

/// Who made the call: decided by the environment, never by an argument. `external` is
/// only the line `project.external_edit`: `project.json` changed outside Sikkatu, and
/// nobody knows who changed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    User,
    Agent,
    External,
}

/// The way the call came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Cli,
    Chat,
    Http,
    Mcp,
    /// `project.json` itself: the channel of the line `project.external_edit`.
    File,
}

/// What a call may do to the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Read,
    Additive,
    Destructive,
    Irreversible,
}

/// The number of `error` and `warning` findings after the call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    pub error: u64,
    pub warning: u64,
}

/// The number of elements and of intersecting pairs (the pairs are counted by the
/// checks of the frame; until they exist the count is 0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub elements: u64,
    pub overlaps: u64,
}

/// One journal line. The field order is the order on disk; `hash` comes last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub seq: u64,
    pub ts: Timestamp,
    pub op: String,
    pub args: Value,
    pub actor: Actor,
    pub channel: Channel,
    pub effect: Effect,
    /// `model_hash` before and after the call.
    pub before: Sha256Hex,
    pub after: Sha256Hex,
    /// `ok` or the call code of the refusal.
    pub result: String,
    pub issues: Counts,
    pub stats: Stats,
    /// What the call changed; empty when nothing; absent on `project.external_edit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<Vec<DeltaEntry>>,
    /// Keys of the language model calls made by the operation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub llm: Vec<String>,
    /// Why, in the user's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub prev: Sha256Hex,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<Sha256Hex>,
}

/// `prev` of the first line, and `before` when there was no model.
pub fn zero_hash() -> Sha256Hex {
    Sha256Hex::parse(&"0".repeat(64)).expect("64 zeros")
}

/// The tail `,"hash":"<64 hex>"}` of a sealed line.
const HASH_KEY: &str = ",\"hash\":\"";
const SEAL_LEN: usize = HASH_KEY.len() + 64 + 2;

/// Writes the line with its `hash`: the SHA-256 of the line without it.
pub fn seal(line: &Line) -> Result<(String, Sha256Hex), serde_json::Error> {
    let mut l = line.clone();
    l.hash = None;
    let body = to_canonical_line(&l)?;
    let hash = sha256_hex(body.as_bytes());
    let text = format!("{}{HASH_KEY}{hash}\"}}", &body[..body.len() - 1]);
    Ok((text, hash))
}

/// Why a line does not check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    NotJson,
    Seq,
    Prev,
    Hash,
}

impl Fault {
    pub fn reason_key(self) -> &'static str {
        match self {
            Fault::NotJson => "chain-not-json",
            Fault::Seq => "chain-seq",
            Fault::Prev => "chain-prev",
            Fault::Hash => "chain-hash",
        }
    }
}

/// Reads one line and checks its own hash.
pub fn open_line(text: &str) -> Result<Line, Fault> {
    let line: Line = serde_json::from_str(text).map_err(|_| Fault::NotJson)?;
    let stored = line.hash.clone().ok_or(Fault::Hash)?;
    if text.len() < SEAL_LEN || !text.ends_with("\"}") {
        return Err(Fault::Hash);
    }
    let cut = text.len() - SEAL_LEN;
    if !text[cut..].starts_with(HASH_KEY)
        || &text[cut + HASH_KEY.len()..text.len() - 2] != stored.as_str()
    {
        return Err(Fault::Hash);
    }
    let body = format!("{}}}", &text[..cut]);
    if sha256_hex(body.as_bytes()) != stored {
        return Err(Fault::Hash);
    }
    Ok(line)
}

/// The end of the journal as found on disk.
#[derive(Debug, Default)]
pub struct Tail {
    /// The last complete line.
    pub last: Option<Line>,
    /// Bytes after the last complete line that were never committed, and where they start.
    pub torn: Option<(u64, Vec<u8>)>,
}

fn io_error(e: io::Error) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// The journal of a project directory.
#[derive(Clone, Debug)]
pub struct Journal {
    pub path: PathBuf,
}

/// The journal file held under its exclusive lock.
pub struct Locked {
    held: Held,
}

impl Locked {
    fn file(&mut self) -> &mut File {
        &mut self.held.file
    }
}

impl Journal {
    pub fn new(dir: &Path) -> Journal {
        Journal {
            path: dir.join("ops.jsonl"),
        }
    }

    /// `ops.jsonl` under its exclusive lock (created when missing).
    pub fn lock(&self) -> Result<Locked, CallError> {
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&self.path)
            .map_err(io_error)?;
        Ok(Locked {
            held: lock_file(file, LockMode::Exclusive, LOCK_WAIT)?,
        })
    }

    /// The last complete line and a torn tail, if any.
    pub fn tail(&self, j: &mut Locked) -> Result<Tail, CallError> {
        read_tail(j.file())
    }

    /// Moves a torn tail into `ops.jsonl.torn` and cuts it off. Returns its length.
    pub fn cut_torn(&self, j: &mut Locked) -> Result<u64, CallError> {
        let tail = self.tail(j)?;
        let Some((at, bytes)) = tail.torn else {
            return Ok(0);
        };
        let torn_path = self.path.with_extension("jsonl.torn");
        let mut t = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&torn_path)
            .map_err(io_error)?;
        t.write_all(&bytes).map_err(io_error)?;
        if !bytes.ends_with(b"\n") {
            t.write_all(b"\n").map_err(io_error)?;
        }
        t.sync_data().map_err(io_error)?;
        let f = j.file();
        f.set_len(at).map_err(io_error)?;
        f.sync_all().map_err(io_error)?;
        Ok(bytes.len() as u64)
    }

    /// Appends `line` with the next `seq` and the `prev` of the last line; returns the
    /// sealed line. `expect_seq` makes sure the number is the one the caller used (in
    /// the origins of new elements and in the name of a snapshot).
    pub fn append(&self, mut line: Line, expect_seq: Option<u64>) -> Result<Line, CallError> {
        let mut j = self.lock()?;
        let tail = self.tail(&mut j)?;
        if tail.torn.is_some() {
            return Err(CallError::new(
                CallCode::Internal,
                &[("reason", "torn journal tail at append".into())],
            ));
        }
        line.seq = tail.last.as_ref().map_or(1, |l| l.seq + 1);
        line.prev = tail
            .last
            .as_ref()
            .and_then(|l| l.hash.clone())
            .unwrap_or_else(zero_hash);
        if let Some(seq) = expect_seq {
            if seq != line.seq {
                return Err(CallError::new(
                    CallCode::Internal,
                    &[(
                        "reason",
                        format!("journal line {} instead of {seq}", line.seq),
                    )],
                ));
            }
        }
        let (text, hash) = seal(&line)
            .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
        let mut bytes = text.into_bytes();
        bytes.push(b'\n');
        let f = j.file();
        if failpoint("during-log-append") {
            let _ = f.write_all(&bytes[..bytes.len() / 2]);
            let _ = f.sync_data();
            crash();
        }
        f.write_all(&bytes).map_err(io_error)?;
        f.sync_data().map_err(io_error)?;
        if failpoint("after-log-append") {
            crash();
        }
        line.hash = Some(hash);
        Ok(line)
    }

    /// Walks the whole chain: every line checks its own hash, `seq` runs 1, 2, ... and
    /// `prev` is the hash of the line before. Returns the number of lines and the last
    /// hash; a fault is `ops-chain-broken` with `data.seq`.
    pub fn verify(&self) -> Result<(u64, Sha256Hex), CallError> {
        let text = self.read_all()?;
        let mut prev = zero_hash();
        let mut n = 0u64;
        let mut rest: &[u8] = &text;
        while !rest.is_empty() {
            let seq = n + 1;
            let broken = |fault: Fault| {
                CallError::with_reason(
                    CallCode::OpsChainBroken,
                    fault.reason_key(),
                    &[("seq", seq.to_string())],
                )
                .data("seq", Value::from(seq))
            };
            let end = rest
                .iter()
                .position(|&b| b == b'\n')
                .ok_or_else(|| broken(Fault::NotJson))?;
            let line_text =
                std::str::from_utf8(&rest[..end]).map_err(|_| broken(Fault::NotJson))?;
            let line = open_line(line_text).map_err(broken)?;
            if line.seq != seq {
                return Err(broken(Fault::Seq));
            }
            if line.prev != prev {
                return Err(broken(Fault::Prev));
            }
            prev = line.hash.expect("an opened line has its hash");
            n = seq;
            rest = &rest[end + 1..];
        }
        Ok((n, prev))
    }

    /// The whole file, read under the journal lock so that a line being appended is not
    /// read half written; empty when there is no journal.
    fn read_all(&self) -> Result<Vec<u8>, CallError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let mut j = self.lock()?;
        let f = j.file();
        let mut b = Vec::new();
        f.seek(SeekFrom::Start(0)).map_err(io_error)?;
        f.read_to_end(&mut b).map_err(io_error)?;
        Ok(b)
    }

    /// Every line, each checked by its own hash (for `ops.log`, replay and tests).
    pub fn lines(&self) -> Result<Vec<Line>, CallError> {
        let bytes = self.read_all()?;
        let text = String::from_utf8_lossy(&bytes);
        text.lines()
            .enumerate()
            .map(|(i, l)| {
                open_line(l).map_err(|f| {
                    let seq = i as u64 + 1;
                    CallError::with_reason(
                        CallCode::OpsChainBroken,
                        f.reason_key(),
                        &[("seq", seq.to_string())],
                    )
                    .data("seq", Value::from(seq))
                })
            })
            .collect()
    }
}

/// The position of the last newline before `end`, reading backwards in chunks.
fn newline_before(f: &mut File, end: u64) -> io::Result<Option<u64>> {
    const CHUNK: u64 = 64 * 1024;
    let mut hi = end;
    while hi > 0 {
        let lo = hi.saturating_sub(CHUNK);
        let mut buf = vec![0u8; (hi - lo) as usize];
        f.seek(SeekFrom::Start(lo))?;
        f.read_exact(&mut buf)?;
        if let Some(i) = buf.iter().rposition(|&b| b == b'\n') {
            return Ok(Some(lo + i as u64));
        }
        hi = lo;
    }
    Ok(None)
}

fn read_range(f: &mut File, from: u64, to: u64) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; (to - from) as usize];
    f.seek(SeekFrom::Start(from))?;
    f.read_exact(&mut buf)?;
    Ok(buf)
}

/// The line that ends with the newline at `nl`: its start and the parsed line.
fn line_ending_at(f: &mut File, nl: u64) -> io::Result<(u64, Option<Line>)> {
    let start = newline_before(f, nl)?.map_or(0, |i| i + 1);
    let bytes = read_range(f, start, nl)?;
    let line = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|t| serde_json::from_str::<Line>(t).ok());
    Ok((start, line))
}

/// Finds the last complete line and a torn tail by reading backwards from the end.
fn read_tail(f: &mut File) -> Result<Tail, CallError> {
    let len = f.seek(SeekFrom::End(0)).map_err(io_error)?;
    if len == 0 {
        return Ok(Tail::default());
    }
    // Bytes after the last newline were never finished: the newline is the last byte
    // of the one write of a line, and `sync_data` follows it.
    let complete_end = if read_range(f, len - 1, len).map_err(io_error)?[0] == b'\n' {
        len
    } else {
        newline_before(f, len)
            .map_err(io_error)?
            .map_or(0, |i| i + 1)
    };
    let torn = if complete_end < len {
        Some((
            complete_end,
            read_range(f, complete_end, len).map_err(io_error)?,
        ))
    } else {
        None
    };
    let last = if complete_end > 0 {
        let (_, line) = line_ending_at(f, complete_end - 1).map_err(io_error)?;
        match line {
            Some(l) => Some(l),
            None => {
                // A finished line that does not read was committed and then damaged.
                let head = read_range(f, 0, complete_end).map_err(io_error)?;
                let seq = head.iter().filter(|&&b| b == b'\n').count() as u64;
                return Err(CallError::with_reason(
                    CallCode::OpsChainBroken,
                    Fault::NotJson.reason_key(),
                    &[("seq", seq.to_string())],
                )
                .data("seq", Value::from(seq)));
            }
        }
    } else {
        None
    };
    Ok(Tail { last, torn })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn sample(op: &str) -> Line {
        Line {
            seq: 0,
            ts: Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            op: op.into(),
            args: serde_json::json!({"x": 1.0, "y": [1, 2]}),
            actor: Actor::User,
            channel: Channel::Cli,
            effect: Effect::Read,
            before: zero_hash(),
            after: zero_hash(),
            result: "ok".into(),
            issues: Counts::default(),
            stats: Stats::default(),
            delta: Some(vec![]),
            llm: vec![],
            reason: None,
            prev: zero_hash(),
            hash: None,
        }
    }

    #[test]
    fn a_sealed_line_checks_and_any_change_breaks_it() {
        let (text, hash) = seal(&sample("model.summary")).unwrap();
        assert!(text.ends_with(&format!(",\"hash\":\"{hash}\"}}")), "{text}");
        assert!(text.contains("\"x\":1,"), "numbers are canonical: {text}");
        let line = open_line(&text).unwrap();
        assert_eq!(line.hash, Some(hash));
        let bad = text.replacen("model.summary", "model.summarx", 1);
        assert_eq!(open_line(&bad), Err(Fault::Hash));
        assert_eq!(open_line("{not json"), Err(Fault::NotJson));
    }

    #[test]
    fn append_chains_and_verify_walks() {
        let d = tempfile::tempdir().unwrap();
        let j = Journal::new(d.path());
        assert_eq!(j.verify().unwrap(), (0, zero_hash()));
        let a = j.append(sample("a"), Some(1)).unwrap();
        let b = j.append(sample("b"), None).unwrap();
        assert_eq!((a.seq, b.seq), (1, 2));
        assert_eq!(b.prev, a.hash.clone().unwrap());
        assert_eq!(j.verify().unwrap(), (2, b.hash.clone().unwrap()));
        assert!(j.append(sample("c"), Some(7)).is_err());
        assert_eq!(j.lines().unwrap().len(), 2);
    }

    #[test]
    fn broken_ends_are_found_and_cut() {
        let d = tempfile::tempdir().unwrap();
        let j = Journal::new(d.path());
        j.append(sample("a"), None).unwrap();
        let good = std::fs::read(&j.path).unwrap();
        // Half a line without its newline.
        std::fs::write(&j.path, [&good[..], b"{\"seq\":2,\"ts\""].concat()).unwrap();
        let mut l = j.lock().unwrap();
        let t = j.tail(&mut l).unwrap();
        assert_eq!(t.last.unwrap().seq, 1);
        assert_eq!(t.torn.as_ref().unwrap().0, good.len() as u64);
        assert_eq!(j.cut_torn(&mut l).unwrap(), 13);
        drop(l);
        assert_eq!(std::fs::read(&j.path).unwrap(), good);
        assert_eq!(
            std::fs::read(d.path().join("ops.jsonl.torn")).unwrap(),
            b"{\"seq\":2,\"ts\"\n"
        );
        // A finished line that is not JSON was committed: the chain is broken there.
        std::fs::write(&j.path, [&good[..], b"garbage\n"].concat()).unwrap();
        let mut l = j.lock().unwrap();
        let e = j.tail(&mut l).unwrap_err();
        assert_eq!(
            (e.code, e.data["seq"].clone()),
            (CallCode::OpsChainBroken, Value::from(2))
        );
        drop(l);
        assert_eq!(j.verify().unwrap_err().data["seq"], 2);
    }

    #[test]
    fn a_long_last_line_is_read_whole() {
        let d = tempfile::tempdir().unwrap();
        let j = Journal::new(d.path());
        j.append(sample("a"), None).unwrap();
        let mut big = sample("big");
        big.args = serde_json::json!({ "text": "x".repeat(200_000) });
        j.append(big, None).unwrap();
        let mut l = j.lock().unwrap();
        let t = j.tail(&mut l).unwrap();
        assert_eq!((t.last.unwrap().seq, t.torn.is_none()), (2, true));
    }
}
