// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `input`: the plot, the boreholes and the brief the model holds (section
//! "input" of the checks), with the same words `sikkatu-brief` answers with
//! (`sikkatu_model::input`). The findings of a sketch are not here: `sketch.read` gives
//! them and writes no fact of a sketch with an error, so the model never holds one.

use std::collections::BTreeMap;

use sikkatu_model::input::{brief_applies, input_issues};
use sikkatu_model::Code;

use crate::check::{Check, CheckCtx, CheckReport, Scope};

/// The id of the check.
pub const INPUT: &str = "input";

/// The plot has a boundary; the borehole logs are in order and believable; the brief
/// has its blocking fields and its rooms fit (not checked in a project drawn by hand,
/// which has rooms and no brief).
pub struct InputCheck;

impl Check for InputCheck {
    fn id(&self) -> &'static str {
        INPUT
    }

    fn scope(&self) -> Scope {
        Scope::Input
    }

    fn codes(&self) -> Vec<Code> {
        vec![
            Code::SiteNoBoundary,
            Code::GeologyDepthOrder,
            Code::GeologyGwtMissing,
            Code::GeologyNSuspect,
            Code::BriefMissingBlocking,
            Code::BriefInfeasible,
        ]
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let p = ctx.model;
        let mut stats = BTreeMap::new();
        stats.insert("boreholes".to_string(), p.geology.boreholes.len() as f64);
        stats.insert("program_rooms".to_string(), p.brief.program.len() as f64);
        stats.insert(
            "brief_checked".to_string(),
            if brief_applies(p) { 1.0 } else { 0.0 },
        );
        CheckReport {
            check: INPUT,
            scope: Scope::Input,
            model_hash: p.model_hash().ok(),
            issues: input_issues(p),
            stats,
        }
    }
}
