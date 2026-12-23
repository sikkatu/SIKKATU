// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a project has spent on the model (PR 4.7), counted from the answers it keeps: those
//! of its `llm.jsonl` and those held for an operation that has not taken them yet
//! ([`crate::LLM_AHEAD`]). Nothing else keeps a sum, so the count is right after a crash, with
//! several programs on one project and when a dialogue is opened again.
//!
//! An answer served from the record again is not written again, so it costs nothing; one
//! that came from a replay file is marked and not counted. An exchange that gave no answer
//! (a broken connection, no answer in time) is not counted either: the profile did not say
//! what it cost.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ahead::LLM_AHEAD;
use crate::client::{read_text, LLM_JSONL};
use crate::record::{Record, Usage};

/// Requests answered and their tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spent {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl Spent {
    /// Adds one answer.
    pub fn add(&mut self, u: Usage) {
        self.join(Spent {
            requests: 1,
            input_tokens: u.input_tokens,
            output_tokens: u.output_tokens,
        });
    }

    /// Adds another sum.
    pub fn join(&mut self, other: Spent) {
        self.requests = self.requests.saturating_add(other.requests);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
    }

    /// Tokens in and out together.
    pub fn total(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// The records of `text`; a line that does not read (a cut one) is passed over.
pub(crate) fn records_of(text: &str) -> Vec<Record> {
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// The records in the file `name` of the project `root`: none without the file.
pub(crate) fn records_in(root: &Path, name: &str) -> Vec<Record> {
    let text = read_text(&root.join(name)).ok().flatten();
    records_of(&text.unwrap_or_default())
}

/// The answers on the disk the project `root` has paid for, each once.
pub(crate) fn paid(root: &Path) -> Vec<Record> {
    // The held ones first: an operation that takes them meanwhile only adds the same.
    let held = records_in(root, LLM_AHEAD);
    let mut all = records_in(root, LLM_JSONL);
    all.retain(|r| !r.replayed);
    for r in held {
        if !all.iter().any(|known| known.same_answer(&r)) {
            all.push(r);
        }
    }
    all
}

/// What the project `root` has spent, by the class of the tasks (its name, as the records
/// write it).
pub fn spent(root: &Path) -> BTreeMap<String, Spent> {
    let mut out: BTreeMap<String, Spent> = BTreeMap::new();
    for r in paid(root) {
        out.entry(r.task.clone()).or_default().add(r.tokens());
    }
    out
}

/// The tokens the project `root` has spent, all classes together.
pub fn spent_total(root: &Path) -> u64 {
    spent(root)
        .values()
        .fold(0, |sum, s| sum.saturating_add(s.total()))
}
