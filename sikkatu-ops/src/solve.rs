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

use serde_json::{json, Value};
use sikkatu_model::lang::list_sep;
use sikkatu_model::results::{Results, Second, FORCES, RESULTS, RUN_PREFIX};
use sikkatu_model::{sha256_hex, to_canonical, Code, Issue, Project};
use sikkatu_solve::{analyse, analyse_twice, Deck, Unfit};
use sikkatu_verify::{verify_in, Beside, Scope};

use crate::call::{reason_text, CallCode, CallError};
use crate::journal::Effect;
use crate::ops::{op_failed, rules_error, NoArgs};
use crate::registry::{parse_args, schema_of, EffectRule, Kind, LlmUse, OpCtx, OpDef};
use crate::runs::{write_run, RUNS};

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
