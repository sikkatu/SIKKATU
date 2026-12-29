// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checks of the building services (scope `mep`, PR 8.2). A house without them is not
//! asked about them: its answer names neither these checks nor what they leave unchecked.
//!
//! * `stale-mep`: the services were designed from the plan, the frame, the types of walls and
//!   windows, the makers' data and the words of the user as they are now. A pipe that stands
//!   where a wall stood is worse than none: the hole for it is ordered with the wall.
//! * `mep-input` (PR 8.4): what the services cannot be designed without is there: for a house to
//!   be cooled the climate of the plot and where its north is. Who has only spoken of services
//!   is told so when he asks for the scope `mep`.
//! * `loads` (PR 8.4): how much cooling the rooms need is reckoned by the climate of the plot,
//!   for the house as it is, and by what the user has said of it. The loads stand beside the
//!   model (`mep.loads`): a house has the check from the first of them. By what loads its air
//!   conditioners were chosen is in the model (PR 8.5).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::json;
use sikkatu_model::cooling::{CoolingLoads, LoadsMode};
use sikkatu_model::lang::{list_sep, object, ByLang, TextFile};
use sikkatu_model::mep::{basis, Equipment, EquipmentKind};
use sikkatu_model::{Code, Issue, Project, Sha256Hex};

use crate::check::{Check, CheckCtx, CheckReport, Scope};

/// The id of the check of services that no longer follow their house.
pub const STALE_MEP: &str = "stale-mep";
/// The id of the check of what they are designed by.
pub const MEP_INPUT: &str = "mep-input";
/// The id of the check of the cooling loads.
pub const LOADS: &str = "loads";
/// Why the last is skipped: nobody has reckoned them, or nobody gives them.
pub const NO_COOLING: &str = "no-cooling-loads";

/// The words of the findings (`data/texts_<lang>.json`, object `mep_check`).
#[derive(Deserialize)]
struct Texts {
    stale: String,
    /// What they are designed from, by the names of `mep.derived_from`.
    parts: BTreeMap<String, String>,
    /// What is missing, by the path of it.
    inputs: BTreeMap<String, String>,
    loads_guess: String,
    loads_stale: String,
    loads_taken: String,
    /// The air conditioners were chosen by other loads, or by preliminary ones.
    loads_other: String,
    loads_early: String,
    /// What was taken as usual, by the names of `taken` in the file of the loads.
    taken: BTreeMap<String, String>,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "mep_check", &T)
}

/// Whether the services of a house are designed, and not only spoken of.
pub fn designed(p: &Project) -> bool {
    p.mep.derived_from.is_some() || p.mep.element_count() > 0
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

/// Whether a house is to be cooled: somebody has said how, its heat was reckoned by a climate, or
/// a machine for it stands there.
fn to_cool(ctx: &CheckCtx) -> bool {
    let mep = &ctx.model.mep;
    let i = &mep.inputs;
    let said = i.indoor.is_some() || !i.cool_rooms.is_empty() || i.shell.is_some();
    let machine = |e: &Equipment| matches!(e.kind, EquipmentKind::Odu | EquipmentKind::Idu);
    let reckoned = ctx.cooling.is_some_and(|l| l.mode == LoadsMode::Detailed);
    said || reckoned || mep.equipment.iter().any(machine)
}

/// The paths of what a house to be cooled needs: a file beside the model, and a field of it.
pub const CLIMATE_FILE: &str = "inputs/local/climate.json";
pub const NORTH: &str = "/site/north_angle_deg";

/// The finding `mep-input-missing` of what is not there, by its paths.
pub fn input_missing(gone: &[&str]) -> Issue {
    let t = texts();
    let names = gone.iter().filter_map(|at| t.inputs.get(*at));
    let list: Vec<&str> = names.map(String::as_str).collect();
    let detail = list.join(list_sep());
    Issue::new(Code::MepInputMissing, Vec::new(), &[("detail", detail)])
        .with_data("missing", json!(gone))
}

/// Whether everything the services are designed by is there.
pub struct MepInputCheck;

impl Check for MepInputCheck {
    fn id(&self) -> &'static str {
        MEP_INPUT
    }

    fn scope(&self) -> Scope {
        Scope::Mep
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::MepInputMissing]
    }

    fn concerns(&self, model: &Project) -> bool {
        designed(model)
    }

    fn asked(&self, model: &Project) -> bool {
        !model.mep.is_empty()
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let cool = to_cool(ctx);
        let north = ctx.model.site.north_angle_deg.is_some();
        let gone = [
            (CLIMATE_FILE, cool && ctx.climate == Some(false)),
            (NORTH, cool && !north),
        ];
        let gone: Vec<&str> = gone.iter().filter(|g| g.1).map(|g| g.0).collect();
        CheckReport {
            check: MEP_INPUT,
            scope: Scope::Mep,
            model_hash: ctx.model.model_hash().ok(),
            issues: (!gone.is_empty())
                .then(|| input_missing(&gone))
                .into_iter()
                .collect(),
            stats: BTreeMap::new(),
        }
    }
}

/// Whether the machines may be chosen by the loads as they are.
pub struct LoadsCheck;

impl Check for LoadsCheck {
    fn id(&self) -> &'static str {
        LOADS
    }

    fn scope(&self) -> Scope {
        Scope::Mep
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::MepLoadsPreliminary]
    }

    fn concerns(&self, model: &Project) -> bool {
        designed(model)
    }

    fn asked(&self, model: &Project) -> bool {
        !model.mep.is_empty()
    }

    fn has(&self, ctx: &CheckCtx) -> bool {
        ctx.cooling.is_some()
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        let none = ctx.cooling.is_none() && ctx.model.mep.by_loads.is_none();
        none.then_some(NO_COOLING)
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let issues = ctx.cooling.and_then(|l| preliminary(l, ctx.cooling_now));
        // What the machines were chosen by is in the model: a release sees it without the loads.
        let issues = issues.or_else(|| chosen_by(ctx));
        CheckReport {
            check: LOADS,
            scope: Scope::Mep,
            model_hash: ctx.model.model_hash().ok(),
            issues: issues.into_iter().collect(),
            stats: BTreeMap::new(),
        }
    }
}

/// Whether the machines of the house were chosen by its loads as they are, and those were final.
fn chosen_by(ctx: &CheckCtx) -> Option<Issue> {
    let by = ctx.model.mep.by_loads.as_ref()?;
    let other = ctx.cooling.is_some_and(|l| l.made_from != by.made_from);
    let t = texts();
    let detail = match (other, by.preliminary) {
        (true, _) => &t.loads_other,
        (false, true) => &t.loads_early,
        (false, false) => return None,
    };
    let words = [("detail", detail.clone())];
    let issue = Issue::new(Code::MepLoadsPreliminary, Vec::new(), &words);
    Some(
        issue
            .with_data("chosen", json!(true))
            .with_data("stale", json!(other)),
    )
}

/// Why no machine is ordered by these loads yet: they are a guess, of another house, or by what
/// nobody has said.
fn preliminary(l: &CoolingLoads, now: Option<&Sha256Hex>) -> Option<Issue> {
    let t = texts();
    let stale = now != Some(&l.made_from);
    let mut why = Vec::new();
    if l.mode == LoadsMode::Specific {
        why.push(t.loads_guess.clone());
    }
    if stale {
        why.push(t.loads_stale.clone());
    }
    if !l.taken.is_empty() {
        let names = l.taken.iter().filter_map(|w| t.taken.get(w));
        let list: Vec<&str> = names.map(String::as_str).collect();
        why.push(t.loads_taken.replace("{list}", &list.join(list_sep())));
    }
    if why.is_empty() {
        return None;
    }
    let detail = why.join("; ");
    let rooms: Vec<_> = l.rooms.iter().map(|r| &r.id).collect();
    Some(
        Issue::new(Code::MepLoadsPreliminary, Vec::new(), &[("detail", detail)])
            .with_data("mode", json!(l.mode))
            .with_data("stale", json!(stale))
            .with_data("taken", json!(l.taken))
            .with_data("rooms", json!(rooms)),
    )
}
