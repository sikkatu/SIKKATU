// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checks of the building services (scope `mep`, PR 8.2). A house without them is not
//! asked about them: its answer names neither these checks nor what they leave unchecked.
//!
//! * `stale-mep`: the services were designed from the plan, the frame, the types of walls and
//!   windows, the makers' data and the words of the user as they are now. A pipe that stands
//!   where a wall stood is worse than none: the hole for it is ordered with the wall.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;
use sikkatu_model::lang::{list_sep, object, ByLang, TextFile};
use sikkatu_model::mep::basis;
use sikkatu_model::{Code, Issue, Project};

use crate::check::{Check, CheckCtx, CheckReport, Scope};

/// The id of the check of services that no longer follow their house.
pub const STALE_MEP: &str = "stale-mep";

/// The words of the findings (`data/texts_<lang>.json`, object `mep_check`).
#[derive(Deserialize)]
struct Texts {
    stale: String,
    /// What they are designed from, by the names of `mep.derived_from`.
    parts: BTreeMap<String, String>,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "mep_check", &T)
}

/// The finding `stale-mep` of services designed from something that has changed since.
pub fn stale_mep_issues(p: &Project) -> Vec<Issue> {
    let Some(from) = &p.mep.derived_from else {
        return Vec::new();
    };
    let Ok(now) = basis(p) else {
        return Vec::new();
    };
    let differ = from.differing(&now);
    if differ.is_empty() {
        return Vec::new();
    }
    let t = texts();
    let names = differ.iter().filter_map(|part| t.parts.get(*part));
    let list: Vec<&str> = names.map(String::as_str).collect();
    let detail = t.stale.replace("{list}", &list.join(list_sep()));
    vec![
        Issue::new(Code::StaleMep, Vec::new(), &[("detail", detail)])
            .with_data("block", json!("mep"))
            .with_data("changed", json!(differ)),
    ]
}

/// Whether the services are those of the house as it is.
pub struct StaleMepCheck;

impl Check for StaleMepCheck {
    fn id(&self) -> &'static str {
        STALE_MEP
    }

    fn scope(&self) -> Scope {
        Scope::Mep
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::StaleMep]
    }

    fn concerns(&self, model: &Project) -> bool {
        !model.mep.is_empty()
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        CheckReport {
            check: STALE_MEP,
            scope: Scope::Mep,
            model_hash: ctx.model.model_hash().ok(),
            issues: stale_mep_issues(ctx.model),
            stats: BTreeMap::new(),
        }
    }
}
