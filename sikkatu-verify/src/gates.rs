// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gates before operations: an operation whose conditions are not met does not
//! start; the call answers `checks-blocked` with the findings that stopped it.
//!
//! Each row names the checks that must be free of `error`, the codes that block whatever
//! their severity (the stale codes are warnings that block) and, for what is built on the
//! frame or on its loads, the checks that must find nothing at all: loads laid on a frame
//! of an older plan would lie beside its beams (PR 4.3). `schema` is part of every row: a
//! model whose schema fails feeds no operation. A check of a row that is not in the suite
//! yet blocks nothing. The rows of the engineering systems arrive with phase 8; how much
//! cooling the house needs keeps nothing back until something is designed by it (PR 8.4).

use sikkatu_model::{sort_issues, Code, Issue, Project, Severity};

use crate::check::Scope;
use crate::mep::MEP_INPUT;
use crate::schema::SCHEMA;
use crate::structure::{STALE_LOADS, STALE_STRUCT};
use crate::suite::SuiteRun;

/// The checks a gate looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Checks(&'static [&'static str]),
    /// Every check of the model. What the analysis found waits for the first file of a
    /// release that is made from it.
    Everything,
}

/// One row of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub op: &'static str,
    pub needs: Needs,
    /// Errors that stop nothing here.
    pub but: &'static [Code],
    /// Codes that block whatever their severity.
    pub codes: &'static [Code],
    /// Checks whose warnings block too.
    pub clean: &'static [&'static str],
}

const STRUCT_INPUT: &[&str] = &[
    "schema",
    "input",
    "plan",
    "load-path",
    "lateral",
    "continuity",
    "piles",
];

/// What the air conditioners are chosen by; the makers' data and the loads stand beside the model,
/// and the operation looks at them itself (PR 8.5).
const CHOICE: &[&str] = &["schema", "input", "plan", MEP_INPUT];

/// The gates before operations.
pub const GATES: &[Gate] = &[
    Gate {
        op: "plan.generate",
        needs: Needs::Checks(&["schema", "input"]),
        but: &[],
        codes: &[],
        clean: &[],
    },
    Gate {
        op: "plan.from_sketch",
        needs: Needs::Checks(&["schema", "input"]),
        but: &[],
        codes: &[],
        clean: &[],
    },
    Gate {
        op: "struct.derive",
        needs: Needs::Checks(&["schema", "input", "plan"]),
        but: &[],
        codes: &[],
        clean: &[],
    },
    Gate {
        op: "loads.build",
        // Without a report of the ground either: whoever drills the boreholes asks first
        // what the columns bring down (PR 4.3).
        needs: Needs::Checks(STRUCT_INPUT),
        but: &[Code::GeologyMissing],
        codes: &[],
        clean: &[STALE_STRUCT],
    },
    Gate {
        op: "solve.run",
        // The forces in a frame whose parts do not lie on each other, or stand in one place, are
        // those of another house (PR 5.4).
        needs: Needs::Checks(&[
            "schema",
            "input",
            "plan",
            "load-path",
            "lateral",
            "continuity",
            "piles",
            "norm-data",
            "floating",
            "bearing",
            "overlap",
        ]),
        but: &[],
        codes: &[],
        clean: &[STALE_STRUCT, STALE_LOADS],
    },
    Gate {
        op: "design.run",
        needs: Needs::Checks(&["results"]),
        but: &[],
        codes: &[Code::StaleResults],
        clean: &[],
    },
    Gate {
        // It makes the frame, the loads and the analysis anew by itself.
        op: "design.iterate",
        needs: Needs::Checks(&["schema", "input", "plan", "norm-data"]),
        but: &[],
        codes: &[],
        clean: &[],
    },
    Gate {
        // How much room there is over a ceiling is told by the frame of the house as it is.
        op: "vrf.select",
        needs: Needs::Checks(CHOICE),
        but: &[],
        codes: &[],
        clean: &[STALE_STRUCT],
    },
    Gate {
        op: "vrf.apply",
        needs: Needs::Checks(CHOICE),
        but: &[],
        codes: &[],
        clean: &[STALE_STRUCT],
    },
    Gate {
        op: "export.all",
        // A frame without a report of the ground has no foundation yet (PR 4.2): its model
        // may be looked at all the same, and the manifest counts the error.
        needs: Needs::Everything,
        but: &[Code::GeologyMissing],
        codes: &[Code::StalePlan, Code::StaleMep, Code::MepLoadsPreliminary],
        clean: &[],
    },
];

/// The findings that keep `op` from starting on `model`: the standard suite on the model
/// alone, without the release (`export` judges the release a new `export.all` replaces).
/// The error is that of [`crate::rules_of`].
pub fn gate_findings(op: &str, model: &Project) -> Result<Vec<Issue>, Option<Vec<Issue>>> {
    let rules = crate::suite::rules_of(model)?;
    let run = crate::suite::Suite::standard().run(crate::suite::Input::Model(model), rules, None);
    Ok(blocking(op, &run))
}

/// The gate of an operation, if it has one.
pub fn gate(op: &str) -> Option<&'static Gate> {
    GATES.iter().find(|g| g.op == op)
}

/// The findings of `run` that keep operation `op` from starting; empty when it may run.
pub fn blocking(op: &str, run: &SuiteRun) -> Vec<Issue> {
    let Some(g) = gate(op) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for r in &run.reports {
        let needed = match g.needs {
            Needs::Everything => r.scope != Scope::Results,
            Needs::Checks(list) => r.check == SCHEMA || list.contains(&r.check),
        };
        for i in &r.issues {
            let error = i.severity == Severity::Error && !g.but.contains(&i.code);
            let guess = i.code == Code::MepLoadsPreliminary && !run.designed;
            let any = g.codes.contains(&i.code) && !guess || g.clean.contains(&r.check);
            let stops = (needed && error) || any;
            if stops && !out.contains(i) {
                out.push(i.clone());
            }
        }
    }
    sort_issues(&mut out);
    out
}
