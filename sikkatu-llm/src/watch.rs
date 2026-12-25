// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a client tells of its requests while they run (PR 4.7): the trace of a session
//! listens. Neither the words of a request nor those of its answer are told, only which
//! request it was, where it went, how long it took and what it cost.

use std::time::Duration;

use crate::error::LlmError;
use crate::record::{Record, Usage};
use crate::route::TaskClass;

/// Hears of the requests of a client.
pub trait Watch: Send + Sync {
    /// A request goes to a profile now; its answer may take minutes.
    fn asking(&self, what: &Asking);
    /// A request is over: answered, or not.
    fn asked(&self, what: &Asked);
}

/// A request on its way to a profile.
#[derive(Clone, Debug, PartialEq)]
pub struct Asking {
    /// The key of the request, as its record has it.
    pub key: String,
    pub task: TaskClass,
    /// The name of the profile and its model.
    pub profile: String,
    pub model: String,
}

/// Where an answer came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The profile, over the network.
    Profile,
    /// A record: the cache of `live` or a replay file. Nothing was spent.
    Record,
    /// It was asked ahead of the operation that takes it, and told of then.
    Ahead,
    /// Nobody was asked: the model is off, the settings do not fit, the token limit of the
    /// project is spent, a replay file has no record.
    Nobody,
}

/// A request that is over.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub key: String,
    pub task: TaskClass,
    /// The profile and the model of the answer; empty when no profile was chosen.
    pub profile: String,
    pub model: String,
    pub from: Source,
    /// What was spent: nothing unless the profile answered.
    pub tokens: Usage,
    /// The time from the request to its answer, repeats and pauses included.
    pub took: Duration,
    /// `ok`, or why there is no whole answer ([`OUTCOMES`]).
    pub result: &'static str,
}

/// How a request ends without a whole answer: the answer broke off at its token limit, the
/// model declined; the model is off, the replay file has no record; the settings or what
/// the profile sent do not fit, no answer came, the token limit of the project is spent.
pub const OUTCOMES: [&str; 7] = [
    "length",
    "refusal",
    "off",
    "replay-miss",
    "unavailable",
    "no-answer",
    "budget",
];

/// The word for how a request ended: `ok` or one of [`OUTCOMES`]. An answer whose words
/// are wrong is an answer: its faults are found after it.
pub(crate) fn outcome(r: &Result<Record, LlmError>) -> &'static str {
    match r {
        Ok(record) => match record.stop.as_deref() {
            Some(crate::record::STOP_LENGTH) => "length",
            Some(crate::record::STOP_REFUSAL) => "refusal",
            _ => "ok",
        },
        Err(e) => match e {
            LlmError::Off => "off",
            LlmError::ReplayMiss { .. } => "replay-miss",
            LlmError::Unavailable { .. } | LlmError::NoPicture { .. } => "unavailable",
            LlmError::NoAnswer { .. } | LlmError::Unsent { .. } => "no-answer",
            LlmError::BudgetExhausted { .. } => "budget",
            LlmError::InvalidOutput { .. } => "ok",
            LlmError::Truncated { .. } | LlmError::NoRoom { .. } => "length",
            LlmError::Refused { .. } => "refusal",
        },
    }
}
