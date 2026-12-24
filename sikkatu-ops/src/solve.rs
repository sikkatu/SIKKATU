// SPDX-License-Identifier: AGPL-3.0-or-later
//! `solve.run` (PR 4.4): the analysis of the house under its loads (`sikkatu-solve`). The
//! model stays as it is; what the analysis gives goes into `runs/solve-<hash>/`
//! (`results.json` and `forces.json`, [`sikkatu_model::results`]).
//!
//! The answer names the run, the few numbers to say first (`summary`: the pile nearest to
//! what it may carry, how far the piles settle, the column that brings the most down, the
//! slab and the beam that sag the most for their spans) and what the check `results` says of
//! them. The same house gives the same run on every machine.
//!
//! No loads, and a frame a part of which nothing holds, are `op-failed`. A stale frame,
//! stale loads and a frame without a foundation stop the call at the gate.
//!
//! Where suanPan is at hand, it calculates the house once more (PR 4.5, [`crate::second`]):
//! `second` in the answer says whether the two agree, and is `null` on a machine without it.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::lang::list_sep;
use sikkatu_model::loads_file::ModelFile;
use sikkatu_model::results::{Forces, Results, Second, FORCES, RESULTS, RUN_PREFIX};
use sikkatu_model::results_file::ResultsFile;
use sikkatu_model::{sha256_hex, to_canonical, Code, Issue, Project};
use sikkatu_solve::{analyse, analyse_twice, Deck, Unfit};
use sikkatu_struct::{results_file, RunOf};
use sikkatu_verify::{verify_in, Beside, Scope};

use crate::call::{reason_text, CallCode, CallError};
use crate::journal::Effect;
use crate::ops::{op_failed, rules_error, NoArgs};
use crate::registry::{parse_args, schema_of, EffectRule, Kind, LlmUse, OpCtx, OpDef};
use crate::runs::{write_run, Analysed, RUNS};

const OP: &str = "solve.run";

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// Why the house was not analysed, as the answer of the operation.
fn refused(e: Unfit) -> CallError {
    let failed = |ids: Vec<String>, why: &str| {
        let detail = [("detail", reason_text(why))];
        Issue::new(Code::SolverFailed, ids, &detail)
    };
    match e {
        Unfit::NoFrame => op_failed(OP, "loads-no-frame", &[]),
        Unfit::NoLoads => op_failed(OP, "solve-no-loads", &[]),
        Unfit::NoPiles => op_failed(OP, "solve-no-piles", &[]),
        Unfit::NoConcrete(id) => {
            let detail = [("detail", id.clone())];
            let issue = Issue::new(Code::NormDataMissing, vec![id.clone()], &detail);
            op_failed(OP, "solve-no-concrete", &[("id", id)]).issues(vec![issue])
        }
        Unfit::Lost(ids) => {
            let at = ids.join(list_sep());
            let issue = failed(ids, "solve-load-lost");
            op_failed(OP, "solve-lost", &[("ids", at)]).issues(vec![issue])
        }
        Unfit::Loose(id) => {
            let issue = failed(vec![id.clone()], "solve-part-loose");
            op_failed(OP, "solve-loose", &[("id", id)]).issues(vec![issue])
        }
        Unfit::Broken(e) => internal(e),
    }
}

/// What the check `results` says of an analysis.
pub fn findings(
    model: &Project,
    results: &Results,
    second: Option<&Second>,
) -> Result<Vec<Issue>, CallError> {
    let beside = Beside {
        results: Some(results),
        second,
        ..Beside::default()
    };
    let report =
        verify_in(model, Some(Scope::Results), beside).map_err(|e| rules_error(OP, model, e))?;
    Ok(report.issues)
}

/// What a release has of the analysis (PR 4.6).
pub enum Released {
    /// The house has not been analysed.
    None,
    /// It has, and the analysis cannot go out: why not.
    LeftOut(Issue),
    File(Box<ReleasedFile>),
}

pub struct ReleasedFile {
    pub file: ResultsFile,
    /// What the manifest says of the program that made it.
    pub solver: Value,
    /// The analysis itself, for the checks of the release.
    pub analysis: Analysed,
}

/// The findings with which the numbers of an analysis are not to be shown to anyone: they are
/// of another house, of an older program, or wrong.
const NOT_TO_SHOW: [Code; 4] = [
    Code::StaleResults,
    Code::SolverVersionMismatch,
    Code::EquilibriumError,
    Code::SolversDiffer,
];

/// The analysis in `runs/` as `model.results.json` for the model file `of`.
pub fn released(
    model: &Project,
    root: &Path,
    of: ModelFile,
    guid: &dyn Fn(&str) -> String,
) -> Result<Released, CallError> {
    let Some(a) = crate::runs::analysis_of(root, model) else {
        return Ok(Released::None);
    };
    let issues = findings(model, &a.results, a.second.as_ref())?;
    if let Some(i) = issues.iter().find(|i| NOT_TO_SHOW.contains(&i.code)) {
        return Ok(Released::LeftOut(i.clone()));
    }
    // A run whose files do not belong together was changed by hand: as good as none.
    let text = fs::read_to_string(root.join(RUNS).join(&a.run).join(FORCES)).ok();
    let text = text.filter(|t| sha256_hex(t.as_bytes()) == a.results.forces_sha256);
    let Some(forces) = text.and_then(|t| serde_json::from_str::<Forces>(&t).ok()) else {
        return Ok(Released::LeftOut(Issue::new(
            Code::StaleResults,
            Vec::new(),
            &[],
        )));
    };
    let run = RunOf {
        run: &a.run,
        results: &a.results,
        forces: &forces,
        second: a.second.as_ref(),
        issues: &issues,
    };
    let file =
        results_file(model, run, of, guid).ok_or_else(|| internal("another norm package"))?;
    let second = a.second.as_ref().filter(|s| s.agrees() == Some(true));
    let solver = json!({
        "name": "sikkatu-solve",
        "version": a.results.solver,
        // The program that has calculated the house once more, with the same numbers.
        "second": second.map(|s| &s.program),
    });
    Ok(Released::File(Box::new(ReleasedFile {
        file,
        solver,
        analysis: a,
    })))
}

/// `solve.run`.
fn solve_run(model: &mut Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let package = model.meta.norm_package.as_str();
    let norms = sikkatu_norms::package(package).ok_or_else(|| {
        op_failed(
            OP,
            "norm-package-unknown",
            &[("package", package.to_string())],
        )
    })?;
    // A dry run and a replay start no other program.
    let suanpan = match ctx.touches_files() {
        true => crate::second::program(OP, ctx)?,
        false => None,
    };
    let (a, deck) = match suanpan {
        Some(_) => analyse_twice(model, norms).map_err(refused)?,
        None => (analyse(model, norms).map_err(refused)?, Deck::default()),
    };
    let text = to_canonical(&a.results).map_err(internal)?;
    let run = format!(
        "{RUN_PREFIX}{}",
        &sha256_hex(text.as_bytes()).as_str()[..12]
    );
    if ctx.touches_files() {
        let files = [
            (FORCES, a.forces_json.as_bytes()),
            (RESULTS, text.as_bytes()),
        ];
        write_run(ctx, &run, &files)?;
    }
    let second = match suanpan {
        Some(program) => Some(crate::second::of_run(OP, ctx, &run, &program, &deck)?),
        None => crate::second::read(ctx.root, &run),
    };
    Ok(json!({
        "run": run,
        "file": format!("{RUNS}/{run}/{RESULTS}"),
        "summary": a.results.summary,
        "second": crate::second::said(second.as_ref()),
        "issues": findings(model, &a.results, second.as_ref())?,
    }))
}

/// The operation of the analysis.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 4,
        kind: Kind::Write(solve_run),
        args: parse_args::<NoArgs>,
        schema: schema_of::<NoArgs>,
        prepare: None,
    }]
}
