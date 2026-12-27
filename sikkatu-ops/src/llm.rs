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
//! cut off at its token limit is `op-failed` with `llm-truncated`, one for which thinking left
//! no room at all `op-failed` with `llm-no-room`, and one the model declined `op-failed` with
//! `llm-refused`.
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
//!
//! Where nothing at all is said of a model, the one the caller lends for the call answers
//! (PR 6.9, [`Env::lent`](crate::Env)): the calls are then live ones, with the settings its
//! lender names. An operation with much to read asks for several answers at once
//! ([`ModelCalls::structured_all`]) and says how far it is ([`Progress`]).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
/// What a caller lends a model with ([`Env::lent`](crate::Env)).
pub use sikkatu_llm::{broke_off, words_of, Failure, Lent, Reply as Answered, Transport};
use sikkatu_llm::{
    keep_records, Ask, Config, Going, Held, LlmClient, LlmError, Mode, Problem, Record, Request,
    Structured, TaskClass, Watch, LLM_FILE, LLM_JSONL,
};
use sikkatu_model::lang::money;
use sikkatu_model::{Code, Issue, Timestamp};

use crate::call::{CallCode, CallError, LlmMode};
use crate::ops::op_failed;
use crate::trace::Tracer;

/// At most this many faults of an answer go into the `detail` of the finding.
const DETAIL_PROBLEMS: usize = 5;
/// The limit of an answer, tokens, that has room for the thinking of a model and its words.
const ROOM_WANTED: u32 = 32_000;

/// How far a call is that asks the model much: so many of its requests are over, of so many.
#[derive(Debug, Default)]
pub struct Progress(AtomicU64);

impl Progress {
    /// So many requests are to be made, those over among them; it may turn out to be more.
    fn of(&self, all: u32) {
        let over = self.0.load(Ordering::Relaxed) & u64::from(u32::MAX);
        self.0.store(u64::from(all) << 32 | over, Ordering::Relaxed);
    }

    fn one_more(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// The requests that are over and all of them; none while nothing is known.
    pub fn now(&self) -> Option<(u32, u32)> {
        let v = self.0.load(Ordering::Relaxed);
        let (all, over) = ((v >> 32) as u32, v as u32);
        (all > 0).then_some((over.min(all), all))
    }
}

/// Whether the project `root` says itself which model answers, or that none does.
pub fn has_settings(root: &Path) -> bool {
    root.join(LLM_FILE).exists()
}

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

/// The client of the project `root` in `mode`, with the model `lent` for the call when there is
/// one; the records take their time from `clock`.
fn client(
    mode: &LlmMode,
    lent: Option<&Lent>,
    root: &Path,
    clock: impl Fn() -> String + Send + Sync + 'static,
) -> Result<LlmClient, CallError> {
    let client = match (mode, lent) {
        (LlmMode::Live, Some(lent)) => LlmClient::lent(lent.clone(), root),
        (LlmMode::Live, None) => LlmClient::new(Mode::Live, root),
        (LlmMode::Off, _) => LlmClient::new(Mode::Off, root),
        (LlmMode::Replay(f), _) => LlmClient::new(Mode::Replay(f.into()), root),
    };
    client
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
    /// The model the caller lends (PR 6.9).
    lent: Option<Lent>,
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
    /// Why these calls gave the model up with requests left to send that they cannot do
    /// without, if they did (PR 6.9); the call they were made ahead of is refused with it.
    given_up: RefCell<Option<String>>,
    /// Who is told how far the call is.
    progress: Option<Arc<Progress>>,
    /// The trace that hears of the requests (PR 4.7).
    trace: Option<Arc<Tracer>>,
    /// Set when the caller asks the call to stop (PR 6.7).
    stop: Option<Arc<AtomicBool>>,
}

impl ModelCalls {
    pub fn new(mode: LlmMode, root: &Path, clock: fn() -> Timestamp) -> ModelCalls {
        ModelCalls {
            mode,
            lent: None,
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
            given_up: RefCell::new(None),
            progress: None,
            trace: None,
            stop: None,
        }
    }

    /// The same calls answered by the model `lent`, when there is one (PR 6.9).
    pub fn lending(mut self, lent: Option<&Lent>) -> ModelCalls {
        self.lent = lent.cloned();
        self
    }

    /// The same calls that say in `progress` how far they are.
    pub fn telling(mut self, progress: Option<&Arc<Progress>>) -> ModelCalls {
        self.progress = progress.cloned();
        self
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

    /// What the caller asks the call to stop with, for the threads of an operation.
    pub fn stop_flag(&self) -> Option<Arc<AtomicBool>> {
        self.stop.clone()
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

    /// Calls that ask the same live model ahead of their operation: their answers go into
    /// no `llm.jsonl` and are held on the disk until the operation is over.
    pub fn asking_ahead(&self) -> ModelCalls {
        let mut c = ModelCalls::new(LlmMode::Live, &self.root, self.clock)
            .keeping(false)
            .lending(self.lent.as_ref())
            .telling(self.progress.as_ref());
        c.trace.clone_from(&self.trace);
        c.stop.clone_from(&self.stop);
        c.ahead = true;
        c
    }

    /// The same calls with the answers `asked` ahead; when the profile could not be reached
    /// then, a request they do not answer gets that reason at once instead of a second
    /// wait while the project is held.
    pub fn after(mut self, asked: &ModelCalls) -> ModelCalls {
        self.offline = asked.unreachable();
        self.given_up = RefCell::new(asked.given_up.borrow().clone());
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
        self.asking(op)?;
        let answer = self.with_client(|c| c.structured(req, check))?;
        answer.map_err(|e| self.fault(op, e))
    }

    /// The answers to `asks` in their order (see [`LlmClient::structured_all`], PR 6.9), as
    /// many of them asked for at a time as the model takes. What is wrong with one of them is
    /// for the operation to deal with; what concerns them all is the refusal of the call: a
    /// model that is off, settings that do not fit, a limit that is spent, a caller who wants
    /// no more, and a model that went out of reach with requests left to send. The answers that
    /// came are kept then, so the same call made again goes on from there. What the operation
    /// can do without (`dispensable`: the pictures of a report, a second look at a row) is no
    /// reason to refuse it when the model goes away: those not sent are [`LlmError::Unsent`].
    pub fn structured_all<T>(
        &self,
        op: &str,
        asks: &[Ask],
        dispensable: bool,
    ) -> Result<Vec<Result<Structured<T>, LlmError>>, CallError>
    where
        T: DeserializeOwned + JsonSchema,
    {
        self.asking(op)?;
        if let Some(reason) = self.given_up.borrow().clone().filter(|_| !dispensable) {
            return Err(call_error(op, LlmError::NoAnswer { reason }));
        }
        let done = || {
            if let Some(p) = &self.progress {
                p.one_more();
            }
        };
        let answers = self.with_client(|c| {
            let going = Going {
                at_once: c.at_once(),
                stop: &|| self.stopped(),
                done: &done,
            };
            c.structured_all::<T>(asks, &going)
        })?;
        if self.stopped() {
            return Err(stopped(op));
        }
        for e in answers.iter().filter_map(|a| a.as_ref().err()) {
            match e {
                LlmError::Unsent { .. } if dispensable => {}
                LlmError::Unsent { reason } => {
                    *self.given_up.borrow_mut() = Some(reason.clone());
                    let reason = reason.clone();
                    return Err(call_error(op, LlmError::NoAnswer { reason }));
                }
                LlmError::NoAnswer { reason } => {
                    self.unreachable
                        .borrow_mut()
                        .get_or_insert_with(|| reason.clone());
                }
                LlmError::Off
                | LlmError::ReplayMiss { .. }
                | LlmError::Unavailable { .. }
                | LlmError::BudgetExhausted { .. } => return Err(self.fault(op, e.clone())),
                LlmError::NoPicture { .. }
                | LlmError::InvalidOutput { .. }
                | LlmError::Truncated { .. }
                | LlmError::NoRoom { .. }
                | LlmError::Refused { .. } => {}
            }
        }
        Ok(answers)
    }

    /// So many requests the call makes in all, as far as it knows now.
    pub fn to_make(&self, all: usize) {
        if let Some(p) = &self.progress {
            p.of(u32::try_from(all).unwrap_or(u32::MAX));
        }
    }

    /// The token limit of an answer to a request of the class `task` that asks for `asked`.
    pub fn room(&self, task: TaskClass, asked: u32) -> Result<u32, CallError> {
        self.with_client(|c| c.room(task, asked))
    }

    /// Whether the model reads pictures.
    pub fn sees(&self) -> Result<bool, CallError> {
        self.with_client(|c| c.sees())
    }

    /// Whether a request may be made now.
    fn asking(&self, op: &str) -> Result<(), CallError> {
        self.ready()?;
        if self.stopped() {
            return Err(stopped(op));
        }
        Ok(())
    }

    /// The client, made on first use.
    fn with_client<R>(&self, work: impl FnOnce(&mut LlmClient) -> R) -> Result<R, CallError> {
        let mut slot = self.client.borrow_mut();
        if slot.is_none() {
            let clock = self.clock;
            let clock = move || clock().as_str().to_string();
            let mut c = client(&self.mode, self.lent.as_ref(), &self.root, clock)?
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
        Ok(work(slot.as_mut().expect("made above")))
    }

    /// The refusal of a call of `op` for the fault `e`; one of the way to the model is
    /// remembered.
    fn fault(&self, op: &str, e: LlmError) -> CallError {
        if let LlmError::Unavailable { reason } | LlmError::NoAnswer { reason } = &e {
            *self.unreachable.borrow_mut() = Some(reason.clone());
        }
        call_error(op, e)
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
        LlmError::Unavailable { reason } | LlmError::NoPicture { reason } => {
            CallError::new(CallCode::LlmUnavailable, &[("reason", reason)])
        }
        // The same code; `no_answer` says the settings were right and the profile was
        // asked (PR 3.12): `brief.parse` then reads the words without it.
        LlmError::NoAnswer { reason } | LlmError::Unsent { reason } => {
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
        LlmError::NoRoom { max_tokens } => op_failed(
            op,
            "llm-no-room",
            &[
                ("max_tokens", max_tokens.to_string()),
                ("wanted", ROOM_WANTED.to_string()),
            ],
        )
        .data("max_tokens", json!(max_tokens))
        .data("wanted", json!(ROOM_WANTED))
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
        // One that thinking left no room for says what limit it needs (PR 6.9).
        let none = call_error("geology.read", LlmError::NoRoom { max_tokens: 4096 });
        assert_eq!(
            (code(&none), &none.data["reason"], &none.data["wanted"]),
            ("op-failed", &json!("llm-no-room"), &json!(32000))
        );
        assert!(none.message.contains("4096") && none.message.contains("32000"));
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
            code(&client(&LlmMode::Live, None, root, String::new).unwrap_err()),
            "llm-unavailable"
        );
        assert!(client(&LlmMode::Off, None, root, String::new).is_ok());
    }
}
