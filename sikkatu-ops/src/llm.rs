// SPDX-License-Identifier: AGPL-3.0-or-later
//! The language model for the operations: which mode a call runs in, the client of the
//! project, and how a fault of the model becomes the code of a call.
//!
//! The mode: the call's own `llm` (CLI and dialogue only), else the launch (`--llm`), else
//! `inputs/local/llm.json` (its `mode`, `live` when it says none), else `off`. The faults:
//! `off` is `llm-off`, a replay without the answer is `llm-replay-miss` with the nearest
//! record and how it differs (`data.nearest`), anything between the client and the
//! profile is `llm-unavailable`, and an answer that stays wrong after the repair is
//! `op-failed` with `llm-invalid-output`: nothing of it is applied. From PR 3.11 an answer
//! cut off at its token limit is `op-failed` with `llm-truncated` and one the model
//! declined `op-failed` with `llm-refused`.
//!
//! The answers of a call are kept with its journal line, and a repeat of the line takes
//! those (PR 3.11). A live call asks the model ahead, before it takes its project
//! ([`ModelCalls::asking_ahead`], `dispatch`): the project is not locked while the model
//! thinks.
//!
//! Once the project has spent the tokens of `budget.tokens_per_project` (PR 4.7) a request
//! that no record answers is `llm-budget-exhausted`, and nothing goes to the network. The
//! user set that limit, so nothing answers in place of the model: the call is refused until
//! they raise it.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use sikkatu_llm::{
    keep_records, Config, Held, LlmClient, LlmError, Mode, Problem, Record, Request, Structured,
    Watch, LLM_JSONL,
};
use sikkatu_model::lang::money;
use sikkatu_model::{Code, Issue, Timestamp};

use crate::call::{CallCode, CallError, LlmMode};
use crate::ops::op_failed;
use crate::trace::Tracer;

/// At most this many faults of an answer go into the `detail` of the finding.
const DETAIL_PROBLEMS: usize = 5;

/// The mode of a call on the project `root`: `given` (the call's own, else the launch's),
/// else what `inputs/local/llm.json` says, else `off`.
pub fn resolve_mode(given: Option<&LlmMode>, root: &Path) -> Result<LlmMode, CallError> {
    if let Some(m) = given {
        return Ok(m.clone());
    }
    match Config::load(root) {
        Ok(Some(c)) if c.mode.as_deref() == Some("off") => Ok(LlmMode::Off),
        Ok(Some(_)) => Ok(LlmMode::Live),
        Ok(None) => Ok(LlmMode::Off),
        Err(e) => Err(call_error("", e)),
    }
}

/// The client of the project `root` in `mode`; the records take their time from `clock`.
pub fn client(
    mode: &LlmMode,
    root: &Path,
    clock: impl Fn() -> String + Send + Sync + 'static,
) -> Result<LlmClient, CallError> {
    let m = match mode {
        LlmMode::Live => Mode::Live,
        LlmMode::Off => Mode::Off,
        LlmMode::Replay(f) => Mode::Replay(f.into()),
    };
    LlmClient::new(m, root)
        .map(|c| c.with_clock(clock))
        .map_err(|e| call_error("", e))
}

/// The language model of one call: its mode, the client made on first use, and the
/// keys of the requests it answered (the journal line records them). An operation
/// reaches the model only through it.
///
/// What keeps the model from a call (a live model in a dry run, a broken
/// `inputs/local/llm.json`) is said when the operation asks the model, not before
/// (PR 3.10): a call that does not need the model is not stopped by it.
pub struct ModelCalls {
    mode: LlmMode,
    /// Why the model cannot answer this call, said on the first request.
    refused: Option<CallError>,
    root: PathBuf,
    clock: fn() -> Timestamp,
    client: RefCell<Option<LlmClient>>,
    /// How many keys of the client are already handed to the line.
    handed: RefCell<usize>,
    /// Whether answers are kept in the project's `llm.jsonl` (not on a dry run).
    keep: bool,
    /// The journal line the answers are asked for.
    line: Cell<Option<u64>>,
    /// Whether these are the calls of [`ModelCalls::asking_ahead`].
    ahead: bool,
    /// Answers asked ahead, before the call took its project (PR 3.11).
    prefetched: RefCell<Vec<Record>>,
    /// What holds them on the disk until the call is over (PR 4.7).
    held: Option<Held>,
    /// Why the call sends no request now: asking ahead found the profile unreachable.
    offline: Option<String>,
    /// Why the profile could not be reached by these calls, if it could not.
    unreachable: RefCell<Option<String>>,
    /// The trace that hears of the requests (PR 4.7).
    trace: Option<Arc<Tracer>>,
    /// Set when the caller asks the call to stop (PR 6.7).
    stop: Option<Arc<AtomicBool>>,
}

impl ModelCalls {
    pub fn new(mode: LlmMode, root: &Path, clock: fn() -> Timestamp) -> ModelCalls {
        ModelCalls {
            mode,
            refused: None,
            root: root.to_path_buf(),
            clock,
            client: RefCell::new(None),
            handed: RefCell::new(0),
            keep: true,
            line: Cell::new(None),
            ahead: false,
            prefetched: RefCell::new(Vec::new()),
            held: None,
            offline: None,
            unreachable: RefCell::new(None),
            trace: None,
            stop: None,
        }
    }

    /// The same calls that tell `trace` of their requests (PR 4.7).
    pub fn traced(mut self, trace: Option<&Arc<Tracer>>) -> ModelCalls {
        self.trace = trace.cloned();
        self
    }

    /// The same calls that ask nothing more once `stop` is set (PR 6.7).
    pub fn stopping(mut self, stop: Option<Arc<AtomicBool>>) -> ModelCalls {
        self.stop = stop;
        self
    }

    /// Whether the caller asked the call to stop.
    pub fn stopped(&self) -> bool {
        self.stop
            .as_ref()
            .is_some_and(|s| s.load(Ordering::Relaxed))
    }

    /// Why the profile could not be reached by these calls (`llm-unavailable`), if so.
    pub fn unreachable(&self) -> Option<String> {
        self.unreachable.borrow().clone()
    }

    /// Calls that ask a live model ahead of an operation on `root`: their answers go into
    /// no `llm.jsonl` and are held on the disk until the operation is over.
    pub fn asking_ahead(root: &Path, clock: fn() -> Timestamp) -> ModelCalls {
        let mut c = ModelCalls::new(LlmMode::Live, root, clock).keeping(false);
        c.ahead = true;
        c
    }

    /// The same calls with the answers `asked` ahead; when the profile could not be reached
    /// then, a request they do not answer gets that reason at once instead of a second
    /// wait while the project is held.
    pub fn after(mut self, asked: &ModelCalls) -> ModelCalls {
        self.offline = asked.unreachable();
        if let Some(c) = asked.client.borrow_mut().as_mut() {
            self.prefetched = RefCell::new(c.fresh().to_vec());
            self.held = c.take_held();
        }
        self
    }

    /// The answers from now on are asked for the journal line `seq`.
    pub fn at_line(&self, seq: u64) {
        self.line.set(Some(seq));
        if let Some(c) = self.client.borrow_mut().as_mut() {
            c.at_line(seq);
        }
    }

    /// Calls in `mode` that the model will not answer: every request gets `why`.
    pub fn refusing(mode: LlmMode, root: &Path, clock: fn() -> Timestamp, why: CallError) -> Self {
        let mut c = ModelCalls::new(mode, root, clock);
        c.refused = Some(why);
        c
    }

    /// `Ok` when a request can go to the model; else why it cannot.
    pub fn ready(&self) -> Result<(), CallError> {
        match &self.refused {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }

    /// The same calls that keep nothing in the project: a dry run writes no file.
    pub fn keeping(mut self, keep: bool) -> ModelCalls {
        self.keep = keep;
        self
    }

    /// No model: what every operation that does not call it gets.
    pub fn off() -> ModelCalls {
        ModelCalls::new(LlmMode::Off, Path::new(""), crate::util::utc_now)
    }

    /// The calls of the journal line `seq` being repeated: the answers recorded in the
    /// project's `llm.jsonl` when the line made calls (those kept with the line first),
    /// none otherwise.
    pub fn for_replay(keys: &[String], root: &Path, seq: u64) -> ModelCalls {
        let mode = if keys.is_empty() {
            LlmMode::Off
        } else {
            LlmMode::Replay(root.join(LLM_JSONL).to_string_lossy().to_string())
        };
        let calls = ModelCalls::new(mode, root, crate::util::utc_now);
        calls.at_line(seq);
        calls
    }

    pub fn mode(&self) -> &LlmMode {
        &self.mode
    }

    /// The answer to `req` as a `T` (see [`LlmClient::structured`]); a fault of the model
    /// is the code of a call of `op`.
    pub fn structured<T>(
        &self,
        op: &str,
        req: Request,
        check: &dyn Fn(&Value) -> Vec<Problem>,
    ) -> Result<Structured<T>, CallError>
    where
        T: DeserializeOwned + JsonSchema,
    {
        self.ready()?;
        if self.stopped() {
            return Err(stopped(op));
        }
        let mut slot = self.client.borrow_mut();
        if slot.is_none() {
            let clock = self.clock;
            let mut c = client(&self.mode, &self.root, move || clock().as_str().to_string())?
                .keeping(self.keep)
                .with_prefetched(self.prefetched.take())
                .watched(self.trace.clone().map(|t| t as Arc<dyn Watch>));
            if self.ahead {
                c = c.asking_ahead();
            }
            if let Some(why) = &self.offline {
                c = c.offline(why.clone());
            }
            if let Some(seq) = self.line.get() {
                c.at_line(seq);
            }
            *slot = Some(c);
        }
        let c = slot.as_mut().expect("made above");
        c.structured(req, check).map_err(|e| {
            if let LlmError::Unavailable { reason } | LlmError::NoAnswer { reason } = &e {
                *self.unreachable.borrow_mut() = Some(reason.clone());
            }
            call_error(op, e)
        })
    }

    /// The keys answered since the last time they were taken.
    pub fn take_keys(&self) -> Vec<String> {
        let slot = self.client.borrow();
        let Some(c) = slot.as_ref() else {
            return Vec::new();
        };
        let mut handed = self.handed.borrow_mut();
        let keys = c.keys()[*handed..].to_vec();
        *handed = c.keys().len();
        keys
    }
}

/// The answers asked ahead that the call did not take are kept (PR 4.7, [`keep_records`]),
/// however it ended: the project had changed meanwhile, the call was refused or it broke
/// off.
impl Drop for ModelCalls {
    fn drop(&mut self) {
        let left = match self.client.get_mut() {
            Some(c) => c.take_unserved(),
            None => std::mem::take(self.prefetched.get_mut()),
        };
        if self.keep {
            keep_records(&self.root, &left);
        }
    }
}

/// The refusal of a call of `op` that its caller asked to stop (PR 6.7).
pub(crate) fn stopped(op: &str) -> CallError {
    op_failed(op, "stopped", &[])
}

/// The error of a call of `op` for a fault of the model.
pub fn call_error(op: &str, e: LlmError) -> CallError {
    match e {
        LlmError::Off => CallError::new(CallCode::LlmOff, &[("op", op.to_string())]),
        LlmError::ReplayMiss { key, nearest } => CallError::new(CallCode::LlmReplayMiss, &[])
            .data("key", Value::from(key))
            .data("nearest", json!(nearest)),
        LlmError::Unavailable { reason } => {
            CallError::new(CallCode::LlmUnavailable, &[("reason", reason)])
        }
        // The same code; `no_answer` says the settings were right and the profile was
        // asked (PR 3.12): `brief.parse` then reads the words without it.
        LlmError::NoAnswer { reason } => {
            CallError::new(CallCode::LlmUnavailable, &[("reason", reason.clone())])
                .data("no_answer", Value::Bool(true))
                .data("reason", Value::from(reason))
        }
        LlmError::BudgetExhausted { spent, limit } => CallError::new(
            CallCode::LlmBudgetExhausted,
            &[
                ("spent", money(spent as f64)),
                ("limit", money(limit as f64)),
            ],
        )
        .data("spent", Value::from(spent))
        .data("limit", Value::from(limit)),
        LlmError::InvalidOutput { problems, attempts } => {
            let shown: Vec<String> = problems
                .iter()
                .take(DETAIL_PROBLEMS)
                .map(|p| {
                    let at = if p.pointer.is_empty() {
                        "/"
                    } else {
                        p.pointer.as_str()
                    };
                    format!("{at} {}", p.message)
                })
                .collect();
            let mut detail = shown.join("; ");
            if problems.len() > DETAIL_PROBLEMS {
                detail.push_str(&format!("; +{}", problems.len() - DETAIL_PROBLEMS));
            }
            let issue = Issue::new(Code::LlmInvalidOutput, Vec::new(), &[("detail", detail)])
                .with_data("problems", json!(problems))
                .with_data("attempts", json!(attempts));
            op_failed(op, "llm-invalid-output", &[])
                .issues(vec![issue])
                .data("unusable", Value::Bool(true))
        }
        LlmError::Truncated {
            max_tokens,
            output_tokens,
        } => op_failed(
            op,
            "llm-truncated",
            &[
                ("max_tokens", max_tokens.to_string()),
                ("output_tokens", output_tokens.to_string()),
            ],
        )
        .data("max_tokens", json!(max_tokens))
        .data("output_tokens", json!(output_tokens))
        .data("unusable", Value::Bool(true)),
        // `unusable`: the model answered, and the answer stayed wrong, was cut off or
        // declined (PR 3.14): `brief.parse` then reads the words without it.
        LlmError::Refused { message } => op_failed(op, "llm-refused", &[])
            .data("message", json!(message))
            .data("unusable", Value::Bool(true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_llm::{Nearest, Problem, TaskClass};

    fn code(e: &CallError) -> &'static str {
        e.code.as_str()
    }

    #[test]
    fn a_call_asked_to_stop_asks_the_model_nothing_more() {
        let stop = Arc::new(AtomicBool::new(false));
        let calls = ModelCalls::off().stopping(Some(stop.clone()));
        let ask = || {
            let req = Request {
                task: TaskClass::Extract,
                prompt_id: "brief-parse".into(),
                prompt_version: 1,
                system: String::new(),
                messages: Vec::new(),
                schema: None,
                temperature: 0.0,
                max_tokens: 1,
            };
            calls.structured::<Value>("brief.parse", req, &|_| Vec::new())
        };
        assert_eq!(code(&ask().unwrap_err()), "llm-off");
        stop.store(true, Ordering::Relaxed);
        let e = ask().unwrap_err();
        assert_eq!(
            (code(&e), &e.data["reason"]),
            ("op-failed", &json!("stopped"))
        );
        assert!(!ModelCalls::off().stopped());
    }

    #[test]
    fn faults_of_the_model_have_their_codes() {
        assert_eq!(code(&call_error("brief.parse", LlmError::Off)), "llm-off");
        let miss = call_error(
            "brief.parse",
            LlmError::ReplayMiss {
                key: "k".into(),
                nearest: Some(Nearest {
                    key: "n".into(),
                    prompt_id: "brief-parse".into(),
                    prompt_version: 1,
                    diff: vec!["prompt_version 1 -> 2".into()],
                }),
            },
        );
        assert_eq!(code(&miss), "llm-replay-miss");
        assert_eq!(miss.data["nearest"]["diff"][0], "prompt_version 1 -> 2");
        let down = call_error(
            "x",
            LlmError::Unavailable {
                reason: "no key".into(),
            },
        );
        assert_eq!(code(&down), "llm-unavailable");
        assert!(down.message.contains("no key"), "{}", down.message);
        let bad = call_error(
            "brief.parse",
            LlmError::InvalidOutput {
                problems: (0..7)
                    .map(|i| Problem::new(format!("/facts/{i}"), "wrong"))
                    .collect(),
                attempts: 2,
            },
        );
        assert_eq!(code(&bad), "op-failed");
        assert_eq!(bad.data["reason"], "llm-invalid-output");
        assert_eq!(bad.issues[0].code.as_str(), "llm-invalid-output");
        assert!(
            bad.issues[0].message.contains("/facts/4 wrong; +2"),
            "{}",
            bad.issues[0].message
        );
        // The limit of the project (PR 4.7) says what was spent and what the limit is.
        let spent = call_error(
            "brief.parse",
            LlmError::BudgetExhausted {
                spent: 3_000_120,
                limit: 3_000_000,
            },
        );
        assert_eq!(code(&spent), "llm-budget-exhausted");
        assert_eq!(
            (&spent.data["spent"], &spent.data["limit"]),
            (&json!(3_000_120), &json!(3_000_000))
        );
        assert!(
            spent.message.contains("3\u{202f}000\u{202f}120")
                && spent.message.contains("3\u{202f}000\u{202f}000"),
            "{}",
            spent.message
        );
        // An answer cut off or declined has its own reason, not llm-invalid-output.
        let cut = call_error(
            "brief.parse",
            LlmError::Truncated {
                max_tokens: 16000,
                output_tokens: 16000,
            },
        );
        assert_eq!(
            (code(&cut), &cut.data["reason"], &cut.data["max_tokens"]),
            ("op-failed", &json!("llm-truncated"), &json!(16000))
        );
        assert!(cut.message.contains("16000"), "{}", cut.message);
        let no = call_error(
            "brief.parse",
            LlmError::Refused {
                message: "no".into(),
            },
        );
        assert_eq!(
            (code(&no), &no.data["reason"]),
            ("op-failed", &json!("llm-refused"))
        );
    }

    #[test]
    fn the_mode_comes_from_the_call_then_the_file() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        assert_eq!(resolve_mode(None, root).unwrap(), LlmMode::Off);
        assert_eq!(
            resolve_mode(Some(&LlmMode::Live), root).unwrap(),
            LlmMode::Live
        );
        let file = root.join(sikkatu_llm::LLM_FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"profiles": {}}"#).unwrap();
        assert_eq!(resolve_mode(None, root).unwrap(), LlmMode::Live);
        std::fs::write(&file, r#"{"mode": "off", "profiles": {}}"#).unwrap();
        assert_eq!(resolve_mode(None, root).unwrap(), LlmMode::Off);
        std::fs::write(&file, "{").unwrap();
        assert_eq!(
            code(&resolve_mode(None, root).unwrap_err()),
            "llm-unavailable"
        );
        assert_eq!(
            code(&client(&LlmMode::Live, root, String::new).unwrap_err()),
            "llm-unavailable"
        );
        assert!(client(&LlmMode::Off, root, String::new).is_ok());
    }
}
