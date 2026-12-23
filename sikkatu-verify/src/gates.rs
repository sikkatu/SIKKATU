// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gates before operations: an operation whose conditions are not met does not
//! start; the call answers `checks-blocked` with the findings that stopped it.
//!
//! Each row names the checks that must be free of `error` and the codes that block
//! whatever their severity (the stale codes are warnings that block). `schema` is part of
//! every row: a model whose schema fails feeds no operation. A check of a row that is not
//! in the suite yet blocks nothing. The rows of the engineering systems arrive with
//! phase 8.

use sikkatu_model::{sort_issues, Code, Issue, Project, Severity};

use crate::schema::SCHEMA;
use crate::suite::SuiteRun;

/// The checks a gate looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    Checks(&'static [&'static str]),
    /// Every check of the run; an error of these codes blocks nothing.
    EverythingBut(&'static [Code]),
}

/// One row of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub op: &'static str,
    pub needs: Needs,
    /// Codes that block whatever their severity.
    pub codes: &'static [Code],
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

/// The gates before operations.
pub const GATES: &[Gate] = &[
    Gate {
        op: "plan.generate",
        needs: Needs::Checks(&["schema", "input"]),
        codes: &[],
    },
    Gate {
        op: "plan.from_sketch",
        needs: Needs::Checks(&["schema", "input"]),
        codes: &[],
    },
    Gate {
        op: "struct.derive",
        needs: Needs::Checks(&["schema", "input", "plan"]),
        codes: &[],
    },
    Gate {
        op: "loads.build",
        needs: Needs::Checks(STRUCT_INPUT),
        codes: &[],
    },
    Gate {
        op: "solve.run",
        needs: Needs::Checks(&[
            "schema",
            "input",
            "plan",
            "load-path",
            "lateral",
            "continuity",
            "piles",
            "norm-data",
        ]),
        codes: &[],
    },
    Gate {
        op: "design.run",
        needs: Needs::Checks(&["results"]),
        codes: &[Code::StaleResults],
    },
    Gate {
        op: "export.all",
        // A frame without a report of the ground has no foundation yet (PR 4.2): its model
        // may be looked at all the same, and the manifest counts the error.
        needs: Needs::EverythingBut(&[Code::GeologyMissing]),
        codes: &[
            Code::StalePlan,
            Code::StaleResults,
            Code::StaleMep,
            Code::MepLoadsPreliminary,
        ],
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
        let (needed, but): (bool, &[Code]) = match g.needs {
            Needs::EverythingBut(but) => (true, but),
            Needs::Checks(list) => (r.check == SCHEMA || list.contains(&r.check), &[]),
        };
        for i in &r.issues {
            let error = i.severity == Severity::Error && !but.contains(&i.code);
            let stops = (needed && error) || g.codes.contains(&i.code);
            if stops && !out.contains(i) {
                out.push(i.clone());
            }
        }
    }
    sort_issues(&mut out);
    out
}
