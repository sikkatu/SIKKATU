// SPDX-License-Identifier: AGPL-3.0-or-later
//! The trace of a session (PR 4.7): `trace/<session>.jsonl` of the project, one JSON line
//! an event, to measure how long things take and to find what a program hangs on.
//!
//! * `start`: an operation began; `op`: it ended (its journal line, how it ended, its
//!   time).
//! * `ask`: a request left for the model; `llm`: it was answered, or not (the key of its
//!   record, the class of its task, the profile, the tokens, the time).
//! * `check`: the checks ran for an operation, with the time of each.
//! * `gate`: a gate stopped a call or asked the person.
//!
//! A `start` without its `op` and an `ask` without its `llm` say what was running when the
//! program was stopped.
//!
//! The file is outside the chain of the journal and may be removed at any time: only
//! `sikkatu trace summary` reads it. It repeats no words, neither of the user, of the model
//! nor of an error: those are in `ops.jsonl` and `llm.jsonl`, by the number of the line and
//! the key of the request. Nothing here stops a call: an event that cannot be written is
//! left out. A dry run writes no file, so it leaves no events; nor does a call without a
//! project.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sikkatu_llm::{Asked, Asking, Source, Watch};
use sikkatu_model::Timestamp;
use sikkatu_verify::SuiteRun;

use crate::journal::Actor;
use crate::util::append_line;

/// Where the traces of a project are.
pub const TRACE: &str = "trace";

/// The session of the calls of the command line.
pub const CLI_SESSION: &str = "cli";

/// The session of the calls that came to the HTTP server (PR 6.7).
pub const HTTP_SESSION: &str = "http";

/// The session of the calls that came by MCP (PR 6.8).
pub const MCP_SESSION: &str = "mcp";

/// Whether `name` may name a session (its file in `sessions/` and in `trace/`): letters,
/// digits, `-` and `_`, up to 64.
pub fn valid_session(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// What stopped a call or asked about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateKind {
    /// The gates of the effects ([`crate::gates`]).
    Effect,
    /// The gates of the checks ([`sikkatu_verify::GATES`]).
    Checks,
}

/// What a gate decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The call did not run.
    Blocked,
    /// The person confirmed the call.
    Confirmed,
    /// The person did not confirm it.
    Declined,
}

/// Where the answer to a request came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// The profile, over the network.
    Profile,
    /// The records of the project or a replay file: nothing was spent.
    Record,
    /// There is none, and nobody was asked (the token limit is spent, the settings do not
    /// fit).
    Nobody,
}

fn none(tokens: &u64) -> bool {
    *tokens == 0
}

fn no_time(ms: &f64) -> bool {
    *ms == 0.0
}

/// One event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Start {
        op: String,
        actor: Actor,
    },
    Op {
        op: String,
        /// Its line of the journal; none for a call that is not journaled.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        actor: Actor,
        /// `ok`, or the code of the refusal.
        result: String,
        /// The whole call, the wait for the project and for the model included.
        ms: f64,
        /// How much of it the call waited for the model.
        #[serde(default, skip_serializing_if = "no_time")]
        llm_ms: f64,
    },
    Ask {
        key: String,
        /// The class of the task.
        task: String,
        profile: String,
        model: String,
    },
    Llm {
        key: String,
        task: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        profile: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        model: String,
        from: Origin,
        #[serde(default, skip_serializing_if = "none")]
        input_tokens: u64,
        #[serde(default, skip_serializing_if = "none")]
        output_tokens: u64,
        /// `ok`, or why there is no whole answer.
        result: String,
        ms: f64,
    },
    Check {
        /// The operation the checks ran for.
        op: String,
        /// The time of each check that ran, in milliseconds.
        checks: BTreeMap<String, f64>,
    },
    Gate {
        op: String,
        gate: GateKind,
        verdict: Verdict,
        /// The key of the reason (`irreversible-agent`, `confirm-declined`); none for a
        /// call the person confirmed.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        reason: String,
        /// The codes of the findings that stopped the call.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        codes: Vec<String>,
    },
}

/// A line of a trace: an event with the time it was written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Traced {
    pub ts: Timestamp,
    #[serde(flatten)]
    pub event: Event,
}

/// Milliseconds to one decimal.
pub fn ms(d: Duration) -> f64 {
    ((d.as_micros() + 50) / 100) as f64 / 10.0
}

/// The file of the trace `session` of the project `root`.
fn file_of(root: &Path, session: &str) -> PathBuf {
    root.join(TRACE).join(format!("{session}.jsonl"))
}

/// Writes the events of a session of one project. `dispatch` has one for each call, so the
/// time of the requests to a profile it hears of is the time the call waited for the model.
pub struct Tracer {
    root: PathBuf,
    session: String,
    clock: fn() -> Timestamp,
    /// The time of the requests to a profile, in microseconds.
    waited: AtomicU64,
}

impl Tracer {
    /// The trace `session` of the project `root`; none for a name that cannot name a
    /// session.
    pub fn new(root: &Path, session: &str, clock: fn() -> Timestamp) -> Option<Tracer> {
        valid_session(session).then(|| Tracer {
            root: root.to_path_buf(),
            session: session.to_string(),
            clock,
            waited: AtomicU64::new(0),
        })
    }

    /// The time of the requests to a profile told to this tracer so far.
    pub fn waited(&self) -> Duration {
        Duration::from_micros(self.waited.load(Ordering::Relaxed))
    }

    /// Writes one event: nothing when the directory holds no project (not made yet, or
    /// removed by the call), and nothing when it cannot be written.
    pub fn note(&self, event: Event) {
        if !crate::lock::is_project(&self.root) {
            return;
        }
        let ts = (self.clock)();
        let Ok(line) = serde_json::to_string(&Traced { ts, event }) else {
            return;
        };
        // One directory only: a project removed meanwhile is not made again.
        let there = match std::fs::create_dir(self.root.join(TRACE)) {
            Ok(()) => true,
            Err(e) => e.kind() == io::ErrorKind::AlreadyExists,
        };
        if there {
            let _ = append_line(&file_of(&self.root, &self.session), &line);
        }
    }

    /// The checks that ran for the operation `op`, with the time of each.
    pub fn checks(&self, op: &str, run: &SuiteRun) {
        self.note(Event::Check {
            op: op.to_string(),
            checks: run
                .times
                .iter()
                .map(|(check, took)| (check.to_string(), ms(*took)))
                .collect(),
        });
    }
}

impl Watch for Tracer {
    fn asking(&self, a: &Asking) {
        self.note(Event::Ask {
            key: a.key.clone(),
            task: a.task.to_string(),
            profile: a.profile.clone(),
            model: a.model.clone(),
        });
    }

    fn asked(&self, a: &Asked) {
        let from = match a.from {
            Source::Profile => {
                let took = u64::try_from(a.took.as_micros()).unwrap_or(u64::MAX);
                self.waited.fetch_add(took, Ordering::Relaxed);
                Origin::Profile
            }
            Source::Record => Origin::Record,
            Source::Nobody => Origin::Nobody,
            // Told when it was asked.
            Source::Ahead => return,
        };
        self.note(Event::Llm {
            key: a.key.clone(),
            task: a.task.to_string(),
            profile: a.profile.clone(),
            model: a.model.clone(),
            from,
            input_tokens: a.tokens.input_tokens,
            output_tokens: a.tokens.output_tokens,
            result: a.result.to_string(),
            ms: ms(a.took),
        });
    }
}

/// The events of the trace `session` of the project `root` in their order, none when there
/// is no such trace. A line that does not read (cut by a crash, or of a later version) is
/// passed over.
pub fn read(root: &Path, session: &str) -> io::Result<Option<Vec<Traced>>> {
    if !valid_session(session) {
        return Ok(None);
    }
    match std::fs::read(file_of(root, session)) {
        Ok(bytes) => Ok(Some(
            String::from_utf8_lossy(&bytes)
                .lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect(),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The sessions of the project `root` that have a trace, by name.
pub fn sessions(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join(TRACE))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.strip_suffix(".jsonl").map(str::to_string)
        })
        .filter(|n| valid_session(n))
        .collect();
    names.sort();
    names
}
