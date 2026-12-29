// SPDX-License-Identifier: AGPL-3.0-or-later
//! The contract of a check (HarnessBIM `verify/base.py` 14-73): a check reads the model
//! and the rules and answers with its findings; it changes nothing and has no clock.

use std::collections::BTreeMap;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::brought::Brought;
use sikkatu_model::cooling::CoolingLoads;
use sikkatu_model::design::Design;
use sikkatu_model::modal::Modal;
use sikkatu_model::rafters::RoofFrame;
use sikkatu_model::rebar::Rebar;
use sikkatu_model::results::{Forces, Results, Second};
use sikkatu_model::{Code, Issue, Project, Sha256Hex};
use sikkatu_norms::NormPackage;

use crate::cad::CadView;
use crate::packs::Packs;
use crate::rules::RulePack;

/// The areas of the checks, in the order `verify.all` runs them.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Model,
    Input,
    Plan,
    Struct,
    Results,
    Design,
    Mep,
    Export,
    Report,
}

impl Scope {
    /// Every scope, in the order of `verify.all`.
    pub const ALL: [Scope; 9] = [
        Scope::Model,
        Scope::Input,
        Scope::Plan,
        Scope::Struct,
        Scope::Results,
        Scope::Design,
        Scope::Mep,
        Scope::Export,
        Scope::Report,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Model => "model",
            Scope::Input => "input",
            Scope::Plan => "plan",
            Scope::Struct => "struct",
            Scope::Results => "results",
            Scope::Design => "design",
            Scope::Mep => "mep",
            Scope::Export => "export",
            Scope::Report => "report",
        }
    }
}

/// What stands beside the model for the checks that read more than it. Each of them may be
/// absent: its checks are then skipped.
#[derive(Clone, Copy, Default)]
pub struct Beside<'a> {
    /// The release to check (`out/` of the project), when the suite runs on a project
    /// directory; the gates before an operation run without it.
    pub release: Option<&'a Path>,
    /// The analysis of the house (`solve.run`, PR 4.4).
    pub results: Option<&'a Results>,
    /// How the house sways by itself, of the same run (PR 6.1).
    pub modal: Option<&'a Modal>,
    /// What another program found for the same house (PR 4.5).
    pub second: Option<&'a Second>,
    /// The bars of the columns and beams (`design.run`, PR 5.2), and the hash of the numbers
    /// they would be chosen by now.
    pub design: Option<&'a Design>,
    pub design_rules: Option<&'a Sha256Hex>,
    /// Every one of its bars (PR 5.3).
    pub rebar: Option<&'a Rebar>,
    /// The forces of the analysis the bars were chosen for; without them only what needs none
    /// is judged.
    pub forces: Option<&'a Forces>,
    /// What the roof does to the frame beside them (PR 5.4), and the hash of the frame of the roof
    /// as it stands: with `design_rules` the bars have to be those for this one.
    pub brought: Option<&'a Brought>,
    pub roof_now: Option<&'a Sha256Hex>,
    /// The frame of the roof (`roof.run`, PR 5.7), and the hash of the numbers it would be
    /// chosen by now.
    pub rafters: Option<&'a RoofFrame>,
    pub rafters_rules: Option<&'a Sha256Hex>,
    /// The core of SikkatuCAD, when `cadtool` or `cad-lib` is there (`inputs/local/
    /// tools.json` decides).
    pub cad: Option<&'a dyn CadView>,
    /// The makers' data of the project (`inputs/vendor/`, PR 8.3).
    pub packs: Option<&'a dyn Packs>,
    /// How much cooling the rooms need (`mep.loads`, PR 8.4), and the hash of what they would be
    /// reckoned from now.
    pub cooling: Option<&'a CoolingLoads>,
    pub cooling_now: Option<&'a Sha256Hex>,
    /// Whether the climate of the plot is there; none where nobody has looked.
    pub climate: Option<bool>,
}

/// What a check reads. Built with [`CheckCtx::new`].
#[non_exhaustive]
pub struct CheckCtx<'a> {
    pub model: &'a Project,
    pub rules: &'a RulePack,
    /// The norm package of the project; `None` for one Sikkatu does not know.
    pub norms: Option<&'static dyn NormPackage>,
    /// Those of [`Beside`].
    pub release: Option<&'a Path>,
    pub results: Option<&'a Results>,
    pub modal: Option<&'a Modal>,
    pub second: Option<&'a Second>,
    pub design: Option<&'a Design>,
    pub design_rules: Option<&'a Sha256Hex>,
    pub rebar: Option<&'a Rebar>,
    pub forces: Option<&'a Forces>,
    pub brought: Option<&'a Brought>,
    pub roof_now: Option<&'a Sha256Hex>,
    pub rafters: Option<&'a RoofFrame>,
    pub rafters_rules: Option<&'a Sha256Hex>,
    pub cad: Option<&'a dyn CadView>,
    pub packs: Option<&'a dyn Packs>,
    pub cooling: Option<&'a CoolingLoads>,
    pub cooling_now: Option<&'a Sha256Hex>,
    pub climate: Option<bool>,
}

impl<'a> CheckCtx<'a> {
    pub fn new(model: &'a Project, rules: &'a RulePack, beside: Beside<'a>) -> CheckCtx<'a> {
        CheckCtx {
            model,
            rules,
            norms: sikkatu_norms::package(model.meta.norm_package.as_str()),
            release: beside.release,
            results: beside.results,
            modal: beside.modal,
            second: beside.second,
            design: beside.design,
            design_rules: beside.design_rules,
            rebar: beside.rebar,
            forces: beside.forces,
            brought: beside.brought,
            roof_now: beside.roof_now,
            rafters: beside.rafters,
            rafters_rules: beside.rafters_rules,
            cad: beside.cad,
            packs: beside.packs,
            cooling: beside.cooling,
            cooling_now: beside.cooling_now,
            climate: beside.climate,
        }
    }
}

/// What one check found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CheckReport {
    /// The id of the check (`schema`, `load-path`).
    pub check: &'static str,
    pub scope: Scope,
    /// The model the check read; `None` when `project.json` does not parse.
    pub model_hash: Option<Sha256Hex>,
    pub issues: Vec<Issue>,
    /// Counts of the check (`elements`, `overlap_pairs`, `rule.<id>`).
    pub stats: BTreeMap<String, f64>,
}

/// One check of the suite.
pub trait Check: Send + Sync {
    /// The id, unique in the suite.
    fn id(&self) -> &'static str;
    fn scope(&self) -> Scope;
    /// Every code the check can give; each has its spoiled sample in `tests/fixtures/bad/`.
    fn codes(&self) -> Vec<Code>;
    /// Whether the house has what the check is about. One it does not concern is not named in
    /// the answer at all, neither among those that ran nor among the skipped (PR 8.2).
    fn concerns(&self, _model: &Project) -> bool {
        true
    }
    /// The same when its scope alone is asked for.
    fn asked(&self, model: &Project) -> bool {
        self.concerns(model)
    }
    /// Whether what stands beside the model makes the house one it concerns (PR 8.4).
    fn has(&self, _ctx: &CheckCtx) -> bool {
        false
    }
    /// Why the check does not run on this context (`no-release`, `no-cad-view`,
    /// `no-results`), or `None` when it runs. A check that does not run is listed in
    /// `checks_skipped`.
    fn skip(&self, _ctx: &CheckCtx) -> Option<&'static str> {
        None
    }
    fn run(&self, ctx: &CheckCtx) -> CheckReport;
}
