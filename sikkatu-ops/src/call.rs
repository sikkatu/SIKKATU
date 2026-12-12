// SPDX-License-Identifier: AGPL-3.0-or-later
//! Call codes: errors of the call itself, as opposed to findings of the checks. Every
//! code has its HTTP status and its CLI exit code; the Russian message is a template in
//! `data/messages_ru.json` (object `calls`), and the reasons it can name are there too
//! (object `reasons`), so no user-facing text lives in the code.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use sikkatu_model::Issue;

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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallTemplate {
    message: String,
}

fn messages() -> &'static Messages {
    static M: OnceLock<Messages> = OnceLock::new();
    M.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/messages_ru.json"))
            .expect("data/messages_ru.json has calls and reasons")
    })
}

/// The text of a reason key of `data/messages_ru.json`, or the key itself.
pub fn reason_text(key: &str) -> String {
    messages()
        .reasons
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string())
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
        assert_eq!(CallCode::ALL.len(), 23);
        assert!(!m.reasons.is_empty());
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
