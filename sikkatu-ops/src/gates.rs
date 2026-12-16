// SPDX-License-Identifier: AGPL-3.0-or-later
//! The effect gates: the effect of a call against who made it.
//!
//! Four properties come from HarnessBIM `harness/gates.py` 22-100 (`GatePolicy`,
//! `evaluate`): the effect of an operation is known before it runs; what cannot be undone
//! is not done without a person; an irreversible call needs a snapshot; in doubt, refuse.
//! One thing differs: HarnessBIM takes an operation without a recorded effect as
//! additive, while here the registry has no operation without one.
//!
//! | effect | user (terminal) | agent |
//! | --- | --- | --- |
//! | read, additive | allow | allow |
//! | destructive | allow after a snapshot | allow after a snapshot |
//! | irreversible | confirm in the terminal | block, always |
//!
//! An operation not open to the agent is blocked for the agent whatever its effect.
//! `inputs/local/gates.json`, written by hand and by no operation, can only tighten the
//! table (`{"agent": {"destructive": "confirm"}}`); a looser value has no effect, so the
//! row `irreversible` cannot be relaxed. A file that does not parse closes the gates.

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::journal::{Actor, Effect};

/// The decision of the gates, from the mildest to the strictest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    /// Allowed once a person confirms it in the terminal.
    Confirm,
    Block,
}

/// Where the gates of a project are tightened.
pub const GATES_FILE: &str = "inputs/local/gates.json";

const EFFECTS: [Effect; 4] = [
    Effect::Read,
    Effect::Additive,
    Effect::Destructive,
    Effect::Irreversible,
];

fn index(e: Effect) -> usize {
    EFFECTS.iter().position(|x| *x == e).expect("every effect")
}

/// The table of decisions by actor and effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    user: [Decision; 4],
    agent: [Decision; 4],
}

/// One row of `gates.json`.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    read: Option<Decision>,
    additive: Option<Decision>,
    destructive: Option<Decision>,
    irreversible: Option<Decision>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    user: Row,
    #[serde(default)]
    agent: Row,
}

fn tighten(row: &mut [Decision; 4], given: &Row) {
    let values = [
        given.read,
        given.additive,
        given.destructive,
        given.irreversible,
    ];
    for (d, v) in row.iter_mut().zip(values) {
        if let Some(v) = v {
            *d = (*d).max(v);
        }
    }
}

impl Default for Policy {
    fn default() -> Policy {
        use Decision::*;
        Policy {
            user: [Allow, Allow, Allow, Confirm],
            agent: [Allow, Allow, Allow, Block],
        }
    }
}

impl Policy {
    /// The table tightened by the text of a `gates.json`; the error is the parser's.
    pub fn from_json(text: &str) -> Result<Policy, String> {
        let file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut p = Policy::default();
        tighten(&mut p.user, &file.user);
        tighten(&mut p.agent, &file.agent);
        Ok(p)
    }

    /// The table of the project `root`: the defaults, tightened by its `gates.json`
    /// when there is one.
    pub fn load(root: &Path) -> Result<Policy, String> {
        match fs::read_to_string(root.join(GATES_FILE)) {
            Ok(text) => Policy::from_json(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Policy::default()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// The decision for a call and, unless it is `Allow`, the reason key of
    /// `data/messages_ru.json` that explains it.
    pub fn decide(&self, actor: Actor, effect: Effect, open_to_agent: bool) -> (Decision, &str) {
        if actor == Actor::Agent && !open_to_agent {
            return (Decision::Block, "op-not-for-agent");
        }
        if actor == Actor::Agent && effect == Effect::Irreversible {
            return (Decision::Block, "irreversible-agent");
        }
        let row = match actor {
            Actor::User => &self.user,
            // `external` never calls; were it to, it would get no more than an agent.
            Actor::Agent | Actor::External => &self.agent,
        };
        match row[index(effect)] {
            Decision::Allow => (Decision::Allow, ""),
            Decision::Confirm => (Decision::Confirm, "confirm-no-terminal"),
            Decision::Block => (Decision::Block, "gate-policy"),
        }
    }

    /// The table as JSON, for tests and for `project.status` later.
    pub fn to_json(&self) -> Value {
        let row = |r: &[Decision; 4]| {
            let mut m = serde_json::Map::new();
            for (e, d) in EFFECTS.iter().zip(r) {
                let name = serde_json::to_value(e).expect("an effect");
                let d = match d {
                    Decision::Allow => "allow",
                    Decision::Confirm => "confirm",
                    Decision::Block => "block",
                };
                m.insert(name.as_str().unwrap_or("").to_string(), Value::from(d));
            }
            Value::Object(m)
        };
        serde_json::json!({"user": row(&self.user), "agent": row(&self.agent)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Actor::*;
    use Decision::*;
    use Effect::*;

    #[test]
    fn the_default_table() {
        let p = Policy::default();
        for e in [Read, Additive, Destructive] {
            assert_eq!(p.decide(User, e, true).0, Allow);
            assert_eq!(p.decide(Agent, e, true).0, Allow);
        }
        assert_eq!(p.decide(User, Irreversible, false).0, Confirm);
        assert_eq!(
            p.decide(Agent, Irreversible, true),
            (Block, "irreversible-agent")
        );
        assert_eq!(p.decide(Agent, Read, false), (Block, "op-not-for-agent"));
        assert_eq!(p.decide(User, Read, false).0, Allow);
    }

    #[test]
    fn the_file_tightens_and_never_relaxes() {
        let p = Policy::from_json(r#"{"agent": {"destructive": "confirm"}}"#).unwrap();
        assert_eq!(p.decide(Agent, Destructive, true).0, Confirm);
        assert_eq!(p.decide(User, Destructive, true).0, Allow);
        let p = Policy::from_json(
            r#"{"user": {"irreversible": "allow", "additive": "block"},
                "agent": {"irreversible": "allow"}}"#,
        )
        .unwrap();
        assert_eq!(p.decide(User, Irreversible, true).0, Confirm);
        assert_eq!(p.decide(Agent, Irreversible, true).0, Block);
        assert_eq!(p.decide(User, Additive, true), (Block, "gate-policy"));
    }

    #[test]
    fn a_file_that_does_not_parse_is_an_error() {
        for text in [
            "{",
            r#"{"robot": {}}"#,
            r#"{"agent": {"delete": "block"}}"#,
            r#"{"agent": {"read": "maybe"}}"#,
        ] {
            assert!(Policy::from_json(text).is_err(), "{text}");
        }
        let d = tempfile::tempdir().unwrap();
        assert_eq!(Policy::load(d.path()).unwrap(), Policy::default());
    }
}
