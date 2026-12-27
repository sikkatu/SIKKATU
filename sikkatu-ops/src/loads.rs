// SPDX-License-Identifier: AGPL-3.0-or-later
//! `loads.build` (PR 4.3): the loads the house is analysed under, by cases, written into
//! `loads` (`sikkatu-struct`, `cases`).
//!
//! The answer names each case with its total, the mass of the house and what it would be
//! with other walls, the column the most comes to and the pile nearest to what it may carry,
//! what each column brings to the foundation (whoever drills or drives the piles asks for
//! it), the concrete of the frame, what stands on the ground beside the foundation, the snow
//! the roofs were loaded with, what the walls are built of and the heavy things of the user
//! (PR 4.8): a note where nobody has said it.
//!
//! No frame, snow nobody has spoken of where it may fall, a heavy thing without a place and
//! a part of the house with nothing under it are `op-failed`. A frame made before the plan
//! changed stops the call at the gate (`stale-struct`). Additive: called again it replaces
//! the loads alone.

use serde_json::{json, Value};
use sikkatu_model::{Code, Issue, Project};
use sikkatu_norms::CaseSpec;
use sikkatu_struct::{build_loads, NoLoads};

use crate::call::{reason_text, CallError};
use crate::journal::Effect;
use crate::ops::{op_failed, NoArgs};
use crate::registry::{parse_args, schema_of, EffectRule, Kind, LlmUse, OpCtx, OpDef};
use crate::structure::{snow_answer, walls_answer};
use crate::things::{no_place, things_answer};

const OP: &str = "loads.build";

/// Why there are no loads, as the answer of the operation `op`.
pub(crate) fn refused(op: &str, model: &Project, e: NoLoads) -> CallError {
    match e {
        NoLoads::NoPlace(lost) => no_place(op, model, &lost),
        NoLoads::NoFrame => op_failed(op, "loads-no-frame", &[]),
        NoLoads::Snow => {
            let detail = [("detail", reason_text("loads-snow-unsaid"))];
            let issue = Issue::new(Code::NormDataMissing, Vec::new(), &detail);
            op_failed(op, "loads-no-snow", &[]).issues(vec![issue])
        }
        NoLoads::OnNothing(ids) => {
            let at = ids.join(sikkatu_model::lang::list_sep());
            let detail = [("detail", reason_text("loads-nothing-under"))];
            let issue = Issue::new(Code::LoadPathBroken, ids, &detail);
            op_failed(op, "loads-on-nothing", &[("ids", at)]).issues(vec![issue])
        }
    }
}

/// `loads.build`.
fn loads_build(model: &mut Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let (loads, report) = build_loads(model, ctx.seq).map_err(|e| refused(OP, model, e))?;
    let specs: Vec<CaseSpec> = loads.cases.iter().map(CaseSpec::from).collect();
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str());
    let cases: Vec<Value> = loads
        .cases
        .iter()
        .map(|c| {
            let mut said = json!({
                "id": c.id,
                "name": c.name,
                "total_kn": c.total_kn,
                "total_t": c.total_t,
                "gamma_f": c.gamma_f,
                "loads": c.loads.len(),
            });
            // The same snow, lying otherwise: not to be added to the case it stands for.
            if let Some(id) = &c.instead_of {
                said["instead_of"] = json!(id);
            }
            said
        })
        .collect();
    let columns = model.structure.columns.iter().filter_map(|c| {
        let t = loads.at_foot.get(&c.id)?;
        Some(json!({"id": c.id, "axes": model.axes_at(&c.node), "t": t}))
    });
    let on_ground_t = report.ground_kn / sikkatu_norms::weights::G;
    let answer = json!({
        "cases": cases,
        "house_t": loads.house_t,
        "house_t_if": loads.house_t_if,
        "heaviest": loads.heaviest,
        "columns": columns.collect::<Vec<Value>>(),
        "concrete_m3": report.concrete_m3,
        "on_ground_t": (on_ground_t * 10.0).round() / 10.0,
        "combinations": norms.map_or(0, |n| n.combinations(&specs).len()),
        "walls": walls_answer(model),
        "snow": snow_answer(model),
        "things": things_answer(model),
    });
    put(model, loads);
    Ok(answer)
}

/// Puts the loads into the model; the next case has a number none of these has.
pub(crate) fn put(model: &mut Project, loads: sikkatu_model::Loads) {
    let next = model.meta.next_id.entry("lc".to_string()).or_insert(1);
    *next = (*next).max(loads.cases.len() as u64 + 1);
    model.loads = loads;
}

/// The operations of the loads.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 4,
        kind: Kind::Write(loads_build),
        args: parse_args::<NoArgs>,
        schema: schema_of::<NoArgs>,
        prepare: None,
    }]
}
