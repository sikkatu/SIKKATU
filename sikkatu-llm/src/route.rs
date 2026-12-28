// SPDX-License-Identifier: AGPL-3.0-or-later
//! Which model does which work (PR 4.7): the classes of the tasks and the table `route` of
//! `inputs/local/llm.json`.
//!
//! ```json
//! "profile": "think",
//! "route": { "chat": "fast",
//!            "extract": { "profile": "think", "temperature": 0.6, "max_tokens": 32000 } }
//! ```
//!
//! A row is the name of a profile, or an object that may name the profile, the temperature
//! and the token limit of the requests of its class. What a row does not say, the profile
//! says, and then the template; a class without a row goes to `profile`. The record of an
//! answer keeps the request as the template made it, so the table changes no key: a
//! recorded answer serves whatever the table says.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::config::Profile;

/// The class of a task of the model: what kind of work a request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TaskClass {
    /// Words and pages read into facts: the brief, a report of the ground.
    Extract,
    /// A page read from its picture (PR 3.9): its profile must say `"images": true`.
    Vision,
    /// The rooms given their storeys and sides. No request of its own yet: the dialogue
    /// does it in its replies.
    Zone,
    /// One of the things the program built is chosen. No request of its own yet: the
    /// dialogue does it in its replies.
    Choose,
    /// Connected text: a rationale, a translation held against its original.
    Write,
    /// The replies of the dialogue.
    Chat,
    /// What stands where in the tables of a maker's document (PR 8.3).
    Vendor,
}

impl TaskClass {
    /// Every class, in the order of the table.
    pub const ALL: [TaskClass; 7] = [
        TaskClass::Extract,
        TaskClass::Vision,
        TaskClass::Zone,
        TaskClass::Choose,
        TaskClass::Write,
        TaskClass::Chat,
        TaskClass::Vendor,
    ];

    /// The name in `route`, in the records and in the trace.
    pub fn as_str(self) -> &'static str {
        match self {
            TaskClass::Extract => "extract",
            TaskClass::Vision => "vision",
            TaskClass::Zone => "zone",
            TaskClass::Choose => "choose",
            TaskClass::Write => "write",
            TaskClass::Chat => "chat",
            TaskClass::Vendor => "vendor",
        }
    }

    pub fn parse(s: &str) -> Option<TaskClass> {
        TaskClass::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

impl std::fmt::Display for TaskClass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One row of the table: what the requests of a class go with.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(from = "Row")]
pub struct Route {
    /// The profile that answers; `profile` of the file when not named (for `vision`, the
    /// one `vision` names).
    pub profile: Option<String>,
    /// The temperature sent with every request of the class. Naming it here is asking for
    /// it: it goes whatever `send_temperature` leaves out by default.
    pub temperature: Option<f64>,
    /// The token limit of an answer, thinking included.
    pub max_tokens: Option<u32>,
}

/// A row as the file writes it.
#[derive(Deserialize)]
#[serde(untagged)]
enum Row {
    Profile(String),
    Full(Fields),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    temperature: Option<f64>,
    #[serde(default)]
    max_tokens: Option<u32>,
}

impl From<Row> for Route {
    fn from(r: Row) -> Route {
        match r {
            Row::Profile(p) => Route {
                profile: Some(p),
                ..Route::default()
            },
            Row::Full(f) => Route {
                profile: f.profile,
                temperature: f.temperature,
                max_tokens: f.max_tokens,
            },
        }
    }
}

/// The table: a row for each class that has one, by the name of the class.
pub type RouteTable = BTreeMap<String, Route>;

/// The highest temperature a row may name.
pub const TEMPERATURE_MAX: f64 = 2.0;

/// Where a request of a class goes and what it goes with.
#[derive(Clone, Copy, Debug)]
pub struct Routed<'a> {
    /// The name of the profile.
    pub name: &'a str,
    pub profile: &'a Profile,
    pub(crate) row: Option<&'a Route>,
}

impl Routed<'_> {
    /// The token limit of an answer to a request whose template asks for `asked`: that of
    /// the row, else of the profile, else `asked`.
    pub fn tokens(&self, asked: u32) -> u32 {
        self.row
            .and_then(|r| r.max_tokens)
            .unwrap_or_else(|| self.profile.tokens(asked))
    }

    /// The temperature that goes with a request whose template asks for `asked`: that of
    /// the row, else `asked` when the profile sends it, else none.
    pub fn temperature(&self, asked: f64) -> Option<f64> {
        self.row
            .and_then(|r| r.temperature)
            .or_else(|| self.profile.sends_temperature().then_some(asked))
    }
}
