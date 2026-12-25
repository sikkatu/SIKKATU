// SPDX-License-Identifier: AGPL-3.0-or-later
//! What can go wrong when an operation asks the model. The operations turn these into the
//! codes of a call: `llm-off`, `llm-replay-miss`, `llm-budget-exhausted`, `llm-unavailable`
//! and `op-failed` with the reason `llm-invalid-output` (an answer that stays wrong after
//! the repair), `llm-truncated` (cut off at its token limit), `llm-no-room` (the limit went
//! into thinking before the first word) or `llm-refused` (the model declined).

use serde::Serialize;

/// One fault of an answer: where (a JSON Pointer into the answer, empty for the whole of
/// it) and what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub pointer: String,
    pub message: String,
}

impl Problem {
    pub fn new(pointer: impl Into<String>, message: impl Into<String>) -> Problem {
        Problem {
            pointer: pointer.into(),
            message: message.into(),
        }
    }
}

/// The record closest to a request that no record answers, and how it differs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Nearest {
    pub key: String,
    pub prompt_id: String,
    pub prompt_version: u32,
    /// `prompt_version 1 -> 2`, `schema_hash`, `system`, `messages/0` and the like.
    pub diff: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LlmError {
    /// The mode is `off`.
    Off,
    /// The replay file has no answer to this request.
    ReplayMiss {
        key: String,
        nearest: Option<Nearest>,
    },
    /// No profile, no key, a refused address, no network, no answer or an answer the
    /// client cannot read. The reason never holds the key.
    Unavailable { reason: String },
    /// The project has spent the tokens its `budget` allows (PR 4.7): nothing went to the
    /// network.
    BudgetExhausted { spent: u64, limit: u64 },
    /// The profile was asked and gave no answer: a status other than 200 after the
    /// attempts it allows, no answer in time, a broken connection (PR 3.12). The settings
    /// were right; the words may be read another way.
    NoAnswer { reason: String },
    /// One of several requests that was not even sent (PR 6.9): the answers to those before
    /// it failed to come, for this reason, or the caller wants no more.
    Unsent { reason: String },
    /// A picture of the request cannot be made (PR 6.9): nothing was sent. The other requests
    /// have nothing to do with it.
    NoPicture { reason: String },
    /// The answer stayed wrong after one repair.
    InvalidOutput {
        problems: Vec<Problem>,
        attempts: u8,
    },
    /// The answer ran into the token limit of its request and was cut off (PR 3.11): it
    /// is not repaired, a longer answer needs a larger limit.
    Truncated { max_tokens: u32, output_tokens: u64 },
    /// The model used up the token limit of its request before it wrote a word (PR 6.9): one
    /// that thinks first pays for that out of the same limit. A shorter question helps it
    /// little, a larger limit does.
    NoRoom { max_tokens: u32 },
    /// The model declined to answer (PR 3.11); `message` is what it said, if anything.
    Refused { message: String },
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LlmError::Off => write!(f, "the language model is off"),
            LlmError::ReplayMiss { key, .. } => write!(f, "no recorded answer for {key}"),
            LlmError::Unavailable { reason }
            | LlmError::NoAnswer { reason }
            | LlmError::Unsent { reason } => {
                write!(f, "the language model is unavailable: {reason}")
            }
            LlmError::NoPicture { reason } => write!(f, "{reason}"),
            LlmError::BudgetExhausted { spent, limit } => write!(
                f,
                "the project has spent {spent} tokens of the {limit} its budget allows"
            ),
            LlmError::InvalidOutput { problems, attempts } => write!(
                f,
                "the answer failed its checks after {attempts} attempts: {}",
                problems
                    .iter()
                    .map(|p| format!("{} {}", p.pointer, p.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            LlmError::Truncated {
                max_tokens,
                output_tokens,
            } => write!(
                f,
                "the answer was cut off at its limit of {max_tokens} tokens ({output_tokens} written)"
            ),
            LlmError::NoRoom { max_tokens } => write!(
                f,
                "the model used its limit of {max_tokens} tokens for thinking and wrote no answer"
            ),
            LlmError::Refused { message } if message.trim().is_empty() => {
                write!(f, "the model declined to answer")
            }
            LlmError::Refused { message } => {
                write!(f, "the model declined to answer: {}", message.trim())
            }
        }
    }
}

impl std::error::Error for LlmError {}

impl LlmError {
    /// `Unavailable` with `reason`.
    pub fn unavailable(reason: impl Into<String>) -> LlmError {
        LlmError::Unavailable {
            reason: reason.into(),
        }
    }

    /// `Unsent` with `reason`.
    pub(crate) fn unsent(reason: impl Into<String>) -> LlmError {
        LlmError::Unsent {
            reason: reason.into(),
        }
    }

    /// `NoAnswer` with `reason`.
    pub fn no_answer(reason: impl Into<String>) -> LlmError {
        LlmError::NoAnswer {
            reason: reason.into(),
        }
    }
}
