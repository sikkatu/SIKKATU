// SPDX-License-Identifier: AGPL-3.0-or-later
//! The call and its reply, the same for every interface, and the call codes: errors of
//! the call itself, as opposed to findings of the checks. Every code has its HTTP status
//! and its CLI exit code; the Russian message is a template in `data/messages_ru.json`
//! (object `calls`), the reasons it can name are there too (object `reasons`), and so are
//! the descriptions of the operations (object `ops`): no user-facing text lives in the code.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use sikkatu_model::{to_canonical_line, Issue, Severity, Sha256Hex};

use crate::journal::Effect;

macro_rules! call_codes {
    ($($variant:ident => $text:literal, $http:literal, $exit:literal;)*) => {
        /// Every call code, in the order of the table.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum CallCode {
            $($variant,)*
        }

        impl CallCode {
            pub const ALL: &'static [CallCode] = &[$(CallCode::$variant,)*];

            /// The kebab-case name.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(CallCode::$variant => $text,)*
                }
            }

            /// The HTTP status of the reply.
            pub fn http_status(self) -> u16 {
                match self {
                    $(CallCode::$variant => $http,)*
                }
            }

            /// The exit code of the CLI.
            pub fn exit_code(self) -> i32 {
                match self {
                    $(CallCode::$variant => $exit,)*
                }
            }

            pub fn parse(s: &str) -> Option<CallCode> {
                match s {
                    $($text => Some(CallCode::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

call_codes! {
    BadRequest => "bad-request", 400, 2;
    Unauthorized => "unauthorized", 401, 2;
    BodyTooLarge => "body-too-large", 413, 2;
    UnknownOp => "unknown-op", 404, 2;
    BadArgs => "bad-args", 422, 2;
    ProjectNotFound => "project-not-found", 404, 3;
    ProjectBusy => "project-busy", 409, 3;
    ProjectTooNew => "project-too-new", 409, 3;
    ProjectOutOfSync => "project-out-of-sync", 409, 3;
    OpsChainBroken => "ops-chain-broken", 409, 3;
    OpsReplayMismatch => "ops-replay-mismatch", 409, 3;
    GateBlocked => "gate-blocked", 403, 4;
    ChecksBlocked => "checks-blocked", 409, 4;
    ElementLocked => "element-locked", 409, 4;
    SummaryStale => "summary-stale", 409, 4;
    ModelChanged => "model-changed", 409, 4;
    LlmOff => "llm-off", 409, 5;
    LlmReplayMiss => "llm-replay-miss", 409, 5;
    LlmBudgetExhausted => "llm-budget-exhausted", 429, 5;
    LlmUnavailable => "llm-unavailable", 502, 5;
    OpFailed => "op-failed", 422, 6;
    RolledBack => "rolled-back", 422, 6;
    BarOverStock => "bar-over-stock", 422, 6;
    Internal => "internal", 500, 70;
}

impl fmt::Display for CallCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for CallCode {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

#[derive(Deserialize)]
struct Messages {
    calls: BTreeMap<String, CallTemplate>,
    reasons: BTreeMap<String, String>,
    #[serde(default)]
    ops: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallTemplate {
    message: String,
}

/// The messages of calls in the language of the call (PR 3.17).
fn messages() -> &'static Messages {
    static M: sikkatu_model::lang::ByLang<Messages> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Messages, "", &M)
}

/// The text of a reason key of `data/messages_ru.json`, or the key itself.
pub fn reason_text(key: &str) -> String {
    messages()
        .reasons
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

/// The Russian description of an operation (`data/messages_ru.json`, object `ops`).
pub fn op_description(op: &str) -> Option<&'static str> {
    messages().ops.get(op).map(String::as_str)
}

/// The operations that have a description, in name order.
pub fn described_ops() -> Vec<&'static str> {
    messages().ops.keys().map(String::as_str).collect()
}

/// An error of a call: code, Russian message, findings, data for programs and the
/// journal line it was written to (none when the call was not journaled).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CallError {
    pub code: CallCode,
    pub message: String,
    pub issues: Vec<Issue>,
    pub data: Map<String, Value>,
    #[serde(skip)]
    pub seq: Option<u64>,
}

impl CallError {
    /// An error whose message is the code's template with `params` filled in.
    pub fn new(code: CallCode, params: &[(&str, String)]) -> CallError {
        let template = messages()
            .calls
            .get(code.as_str())
            .map(|t| t.message.clone())
            .unwrap_or_else(|| code.as_str().to_string());
        let mut message = template;
        for (k, v) in params {
            message = message.replace(&format!("{{{k}}}"), v);
        }
        CallError {
            code,
            message,
            issues: Vec::new(),
            data: Map::new(),
            seq: None,
        }
    }

    /// An error naming a reason of `data/messages_ru.json`; `data.reason` keeps the key.
    pub fn with_reason(code: CallCode, reason: &str, params: &[(&str, String)]) -> CallError {
        let mut all = vec![("reason", reason_text(reason))];
        all.extend(params.iter().map(|(k, v)| (*k, v.clone())));
        CallError::new(code, &all).data("reason", Value::from(reason))
    }

    /// One more key in `data`.
    pub fn data(mut self, key: &str, value: Value) -> CallError {
        self.data.insert(key.to_string(), value);
        self
    }

    /// The findings that go with the error.
    pub fn issues(mut self, issues: Vec<Issue>) -> CallError {
        self.issues = issues;
        self
    }
}

impl fmt::Display for CallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for CallError {}

// ---------------------------------------------------------------- the call

fn empty_object() -> Value {
    Value::Object(Map::new())
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A request, the same for every interface. Who made it (`actor`) and how it came in
/// (`channel`) are not in it: the environment of the interface sets them, so no field of
/// the request can make a call `user`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    /// The name of an operation of the catalog.
    pub op: String,
    /// The arguments; checked against the schema of the operation.
    #[serde(default = "empty_object")]
    pub args: Value,
    /// CLI: the path of the project directory. HTTP and MCP: a name inside the
    /// directory of projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Why, in the user's words: up to 300 characters; required for a destructive or
    /// irreversible call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `live`, `off` or `replay:FILE`; only the CLI and the chat take it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm: Option<String>,
    /// Run on a copy: nothing is written, no line, no snapshot.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dry_run: bool,
    /// The model the caller has in mind (PR 6.7): the `model_hash` of the last reply it got.
    /// A call that changes the project is refused with `model-changed` when the model is
    /// another one by now: somebody else has changed it, or this very call has, and its
    /// answer was lost. A read answers with the model as it is, whatever is said here. The
    /// command line has no flag for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_hash: Option<Sha256Hex>,
}

impl Call {
    /// A call of `op` with empty arguments and no project.
    pub fn new(op: &str) -> Call {
        Call {
            op: op.to_string(),
            args: empty_object(),
            project: None,
            reason: None,
            llm: None,
            dry_run: false,
            model_hash: None,
        }
    }

    /// Reads a call from its JSON text: `bad-request` when it is not JSON, has no `op`
    /// or has a field the call does not know (`data.detail` keeps the parser's words).
    pub fn parse(text: &str) -> Result<Call, CallError> {
        let value: Value = serde_json::from_str(text).map_err(|e| {
            CallError::with_reason(CallCode::BadRequest, "call-not-json", &[])
                .data("detail", Value::from(e.to_string()))
        })?;
        Call::from_json(value)
    }

    /// The same from JSON that is read already.
    pub fn from_json(value: Value) -> Result<Call, CallError> {
        serde_json::from_value(value).map_err(|e| {
            CallError::with_reason(CallCode::BadRequest, "call-invalid", &[])
                .data("detail", Value::from(e.to_string()))
        })
    }
}

/// The mode of the language model for a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LlmMode {
    Live,
    /// Answers only from this file.
    Replay(String),
    Off,
}

impl LlmMode {
    /// `live`, `off` or `replay:FILE` (a file name is required).
    pub fn parse(s: &str) -> Option<LlmMode> {
        match s {
            "live" => Some(LlmMode::Live),
            "off" => Some(LlmMode::Off),
            _ => s
                .strip_prefix("replay:")
                .filter(|f| !f.is_empty())
                .map(|f| LlmMode::Replay(f.to_string())),
        }
    }
}

// ---------------------------------------------------------------- the reply

/// The counts of a reply: elements of the model, `error` and `warning` findings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyStats {
    pub elements: u64,
    pub errors: u64,
    pub warnings: u64,
}

impl ReplyStats {
    pub fn of(elements: u64, issues: &[Issue]) -> ReplyStats {
        let n = |s: Severity| issues.iter().filter(|i| i.severity == s).count() as u64;
        ReplyStats {
            elements,
            errors: n(Severity::Error),
            warnings: n(Severity::Warning),
        }
    }
}

/// The reply to a call. The fields go in this order; the bytes do not depend on the
/// machine, and `timing_ms` is the only field tests do not compare.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reply {
    pub ok: bool,
    pub op: String,
    /// The journal line of the call; `null` when the call was not journaled.
    pub seq: Option<u64>,
    /// Present (and `true`) only for a dry run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<Effect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issues: Option<Vec<Issue>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<ReplyStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_hash: Option<Sha256Hex>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<CallError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing_ms: Option<u64>,
}

impl Reply {
    /// A refusal: `ok: false` with the error and the line it was journaled to.
    pub fn failure(op: &str, error: CallError) -> Reply {
        Reply {
            ok: false,
            op: op.to_string(),
            seq: error.seq,
            dry_run: None,
            effect: None,
            result: None,
            issues: None,
            stats: None,
            model_hash: None,
            error: Some(error),
            timing_ms: None,
        }
    }

    /// The exit code of the CLI: 0, 1 when the call went through but left an `error`
    /// finding, otherwise the code's own.
    pub fn exit_code(&self) -> i32 {
        match &self.error {
            Some(e) => e.code.exit_code(),
            None if self
                .issues
                .iter()
                .flatten()
                .any(|i| i.severity == Severity::Error) =>
            {
                1
            }
            None => 0,
        }
    }

    /// The HTTP status: 200, or the code's own.
    pub fn http_status(&self) -> u16 {
        self.error.as_ref().map_or(200, |e| e.code.http_status())
    }

    /// One line of JSON, numbers as in `project.json`.
    pub fn to_json(&self) -> String {
        to_canonical_line(self).expect("a reply is plain JSON")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_call_code_has_a_message_and_no_other_key_exists() {
        let m = messages();
        for c in CallCode::ALL {
            let t = m
                .calls
                .get(c.as_str())
                .unwrap_or_else(|| panic!("no message for {c}"));
            assert!(!t.message.trim().is_empty());
            assert_eq!(CallCode::parse(c.as_str()), Some(*c));
            assert!((400..600).contains(&c.http_status()));
            assert!(c.exit_code() >= 2);
        }
        assert_eq!(m.calls.len(), CallCode::ALL.len());
        assert_eq!(CallCode::ALL.len(), 24);
        assert!(!m.reasons.is_empty());
    }

    #[test]
    fn a_call_is_parsed_and_actor_is_no_field_of_it() {
        let c = Call::parse(r#"{"op":"ops.log","args":{"limit":5},"dry_run":true}"#).unwrap();
        assert_eq!(c.op, "ops.log");
        assert!(c.dry_run);
        for text in [
            "{",
            r#"{"args":{}}"#,
            r#"{"op":"ops.log","actor":"user"}"#,
            r#"{"op":"ops.log","channel":"cli"}"#,
            r#"{"op":"ops.log","model_hash":"abc"}"#,
        ] {
            let e = Call::parse(text).unwrap_err();
            assert_eq!(e.code, CallCode::BadRequest, "{text}");
            assert!(e.data.contains_key("detail"));
        }
        assert_eq!(
            LlmMode::parse("replay:a.jsonl"),
            Some(LlmMode::Replay("a.jsonl".into()))
        );
        assert_eq!(LlmMode::parse("replay:"), None);
        assert_eq!(LlmMode::parse("on"), None);
    }

    #[test]
    fn errors_fill_their_templates() {
        let e = CallError::new(
            CallCode::ProjectBusy,
            &[("wait_s", "10".into()), ("retry_after_s", "10".into())],
        );
        assert!(!e.message.contains('{'), "{}", e.message);
        let e = CallError::with_reason(CallCode::BadRequest, "lock-unsupported", &[]);
        assert!(e.message.contains("Linux"), "{}", e.message);
        assert_eq!(e.data["reason"], "lock-unsupported");
    }
}
