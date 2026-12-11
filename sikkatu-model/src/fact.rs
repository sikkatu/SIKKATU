// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a value came from. Every value of `site` and `brief` is a [`Fact`]: the value
//! and its [`Source`]. Every element carries an [`Origin`]: the journal line that made it
//! and the rule that did (or `user`, or `external` for a hand edit of `project.json`).

use std::num::NonZeroU64;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A value with its source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Fact_of_{T}")]
pub struct Fact<T> {
    pub value: T,
    pub source: Source,
}

impl<T> Fact<T> {
    pub fn new(value: T, source: Source) -> Fact<T> {
        Fact { value, source }
    }
}

/// Where a fact came from; `kind` selects the fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    /// The user said it: the journal line and the words.
    User { op: NonZeroU64, quote: String },
    /// Taken from a sketch: the file and the DXF handle.
    Sketch { file: String, handle: String },
    /// Taken from a file of the user: the file and a JSON Pointer into it.
    File { file: String, pointer: String },
    /// A default from the data of the program: the key under `data/defaults/`.
    Default { rule: String },
    /// An assumption of the agent the user has not answered yet.
    Assumption { reason: String },
    /// Computed from other fields: their paths.
    Derived { from: Vec<String> },
}

/// The journal line that made an element and the rule that did; `rule` is `user` for a
/// direct request and `external` for an element that appeared in a hand edit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub op: NonZeroU64,
    pub rule: String,
}

impl Origin {
    /// Origin from journal line `op` (at least 1).
    pub fn new(op: u64, rule: &str) -> Origin {
        Origin {
            op: NonZeroU64::new(op).expect("journal lines start at 1"),
            rule: rule.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_is_tagged_by_kind() {
        let s: Source =
            serde_json::from_str(r#"{"kind":"default","rule":"room_kinds.bedroom"}"#).unwrap();
        assert_eq!(
            s,
            Source::Default {
                rule: "room_kinds.bedroom".into()
            }
        );
        assert!(serde_json::from_str::<Source>(r#"{"kind":"user","op":0,"quote":"x"}"#).is_err());
        assert!(serde_json::from_str::<Source>(r#"{"kind":"rumour"}"#).is_err());
        assert!(
            serde_json::from_str::<Source>(r#"{"kind":"default","rule":"r","extra":1}"#).is_err()
        );
    }

    #[test]
    fn a_fact_needs_its_source() {
        assert!(serde_json::from_str::<Fact<u8>>(r#"{"value":2}"#).is_err());
        let f: Fact<u8> =
            serde_json::from_str(r#"{"value":2,"source":{"kind":"assumption","reason":"r"}}"#)
                .unwrap();
        assert_eq!(f.value, 2);
    }
}
