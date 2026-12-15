// SPDX-License-Identifier: AGPL-3.0-or-later
//! `plan.generate {variants?, seed?, zoning?}` (PR 3.4): variants of a plan for the
//! confirmed brief. The work is `sikkatu-plan`'s; here are the arguments, the gate of the
//! confirmation and the file of the run.
//!
//! The brief must be confirmed as it stands: the hash of its current summary equals
//! `brief.confirmed.summary_hash`, else `op-failed` with `brief-not-confirmed` and the
//! hash to show. `project.json` does not change; the variants go to
//! `runs/plan-<hash>/candidates.json` (the hash is the first twelve hex digits of the
//! SHA-256 of the file, so the same call gives the same run). No variant without an
//! error is `op-failed` with `plan-no-candidate`, its finding and `data.report`: what
//! stood in the way and what to relax. A zoning that names a room or a storey the brief
//! does not have is `bad-args`.

use std::fs;
use std::io::Write;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::summary_hash;
use sikkatu_model::{content_hash, sha256_hex, to_canonical, Project};
use sikkatu_plan::zoning::Zoning;
use sikkatu_plan::{generate, Failure, Options};

use crate::call::{CallCode, CallError};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};

/// The most variants one call gives.
pub const VARIANTS_MAX: u8 = 5;

fn three() -> u8 {
    3
}

fn one() -> u64 {
    1
}

/// `plan.generate {variants?, seed?, zoning?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanGenerateArgs {
    /// Up to this many variants, 1 to 5.
    #[serde(default = "three")]
    pub variants: u8,
    /// The same seed gives the same variants.
    #[serde(default = "one")]
    pub seed: u64,
    /// The storeys an outside agent chose for rooms of the program; the fallback rules
    /// place the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoning: Option<Zoning>,
}

impl Args for PlanGenerateArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.variants == 0 || self.variants > VARIANTS_MAX {
            return Err(ArgsError::new("/variants", "arg-range"));
        }
        Ok(())
    }
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// Writes `text` to `runs/<run>/candidates.json` through a temporary file.
fn write_run(ctx: &OpCtx, run: &str, text: &str) -> Result<(), CallError> {
    let dir = ctx.root.join("runs").join(run);
    fs::create_dir_all(&dir).map_err(internal)?;
    let path = dir.join("candidates.json");
    let tmp = dir.join("candidates.json.tmp");
    let mut f = fs::File::create(&tmp).map_err(internal)?;
    f.write_all(text.as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(internal)?;
    fs::rename(&tmp, &path).map_err(internal)
}

fn plan_generate(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: PlanGenerateArgs = typed(args)?;
    let op = "plan.generate";
    let now = summary_hash(model);
    if model.brief.confirmed.as_ref().map(|c| &c.summary_hash) != Some(&now) {
        return Err(
            op_failed(op, "brief-not-confirmed", &[]).data("summary_hash", json!(now.as_str()))
        );
    }
    let opts = Options {
        variants: usize::from(a.variants),
        seed: a.seed,
        zoning: a.zoning.clone(),
        ..Options::default()
    };
    match generate(model, &opts) {
        Ok(g) => {
            let file = json!({
                "brief_hash": content_hash(&model.brief).map_err(internal)?.as_str(),
                "site_hash": content_hash(&model.site).map_err(internal)?.as_str(),
                "seed": a.seed,
                "variants": a.variants,
                "zoned_by": g.zoned_by,
                "tried": g.tried,
                "candidates": serde_json::to_value(&g.candidates).map_err(internal)?,
            });
            let text = to_canonical(&file).map_err(internal)?;
            let sha = sha256_hex(text.as_bytes());
            let run = format!("plan-{}", &sha.as_str()[..12]);
            if ctx.touches_files() {
                write_run(ctx, &run, &text)?;
            }
            let summary: Vec<Value> = g
                .candidates
                .iter()
                .map(|c| {
                    json!({
                        "id": c.id,
                        "score": c.score,
                        "scores": c.scores,
                        "issues": c.issues,
                        "explain": c.explain,
                    })
                })
                .collect();
            Ok(json!({
                "run": run,
                "file": format!("runs/{run}/candidates.json"),
                "sha256": sha.as_str(),
                "zoned_by": g.zoned_by,
                "tried": g.tried,
                "candidates": summary,
            }))
        }
        Err(Failure::Zoning(z)) => {
            let mut e = ArgsError::new("/zoning", z.reason);
            e.detail = z.detail.clone();
            Err(e.into_call_error(op).data("room", json!(z.detail)))
        }
        Err(Failure::NoCandidate(n)) => {
            let report = serde_json::to_value(&n).map_err(internal)?;
            Err(op_failed(op, "plan-no-candidate", &[])
                .issues(vec![n.issue.clone()])
                .data("report", report))
        }
    }
}

/// The operations of the plan, in the order of the catalog.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: "plan.generate",
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::Optional,
        agent: true,
        phase: 3,
        kind: Kind::Write(plan_generate),
        args: parse_args::<PlanGenerateArgs>,
        schema: schema_of::<PlanGenerateArgs>,
        prepare: None,
    }]
}
