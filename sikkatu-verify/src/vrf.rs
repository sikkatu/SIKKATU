// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `vrf` (scope `mep`, PR 8.5): the indoor units of every air conditioning system come to
//! no less and no more than its outdoor unit takes by the papers of its maker, and there are no
//! more of them. It is reckoned anew from the model and the packs, whoever put the machines there:
//! one that somebody has changed by hand is judged as the others are. The pipes and what is in
//! them are judged once they are laid.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_model::lang::{num, object, ByLang, TextFile};
use sikkatu_model::mep::{Equipment, EquipmentKind, NetKind};
use sikkatu_model::{Code, Issue, NetId, Project};

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::packs::{Packs, NO_PACKS};

/// The id of the check.
pub const VRF: &str = "vrf";

/// Its words (`data/texts_<lang>.json`, object `mep_check`).
#[derive(Deserialize)]
struct Texts {
    vrf_ratio: String,
    vrf_count: String,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "mep_check", &T)
}

/// What a value of a pack says: it stands with the page it is from.
fn said<'a>(record: &'a Value, field: &str) -> &'a Value {
    &record[field]["v"]
}

/// An end of a range, which stands as `{"min": {…}, "max": {…}}`.
fn end(record: &Value, field: &str, which: &str) -> Option<f64> {
    record[field][which]["v"].as_f64()
}

/// The record of a list of a pack that names this model.
fn of_model<'a>(pack: &'a Value, part: &str, model: &str) -> Option<&'a Value> {
    let all = pack[part].as_array()?.iter();
    all.into_iter()
        .find(|r| said(r, "model").as_str() == Some(model))
}

/// What an outdoor unit of these modules takes: its own index, the least and the most the indexes
/// of its indoor units may come to, and how many they may be.
struct Takes {
    index: f64,
    indoor: [f64; 2],
    most: Option<f64>,
}

/// The horse powers of a set, in the order they grow.
fn powers(all: &Value, alone: Option<f64>) -> Vec<f64> {
    let own = all
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64);
    let mut own: Vec<f64> = own.collect();
    if own.is_empty() {
        own.extend(alone);
    }
    own.sort_by(f64::total_cmp);
    own
}

fn takes(pack: &Value, modules: &[&str]) -> Option<Takes> {
    let hp = |m: &&str| said(of_model(pack, "items", m)?, "hp").as_f64();
    let mut own = modules.iter().map(hp).collect::<Option<Vec<f64>>>()?;
    own.sort_by(f64::total_cmp);
    let sets = pack["combinations"].as_array().filter(|a| !a.is_empty());
    let sets = sets.or_else(|| pack["items"].as_array())?;
    let set = sets.iter().find(|r| {
        let alone = said(r, "hp").as_f64();
        powers(said(r, "modules"), alone) == own
    })?;
    Some(Takes {
        index: said(set, "index").as_f64()?,
        indoor: [
            end(set, "indoor_index", "min")?,
            end(set, "indoor_index", "max")?,
        ],
        most: said(set, "max_indoor").as_f64(),
    })
}

/// The index of an indoor unit by its papers: where they name none, its capacity in hundreds of
/// watts.
fn index(pack: &Value, model: &str) -> Option<f64> {
    let own = of_model(pack, "items", model)?;
    let kw = said(own, "cooling_kw").as_f64();
    said(own, "index").as_f64().or(kw.map(|kw| kw * 10.0))
}

/// What is wrong with the systems of a house by the packs it refers to.
fn issues(p: &Project, packs: &dyn Packs) -> Vec<Issue> {
    let t = texts();
    let mut out = Vec::new();
    let nets = p.mep.nets.iter().filter(|n| n.kind == NetKind::Refrigerant);
    for net in nets {
        let of = |kind: EquipmentKind| -> Vec<&Equipment> {
            let own = |id: &Option<NetId>| id.as_ref() == Some(&net.id);
            let all = p.mep.equipment.iter();
            all.filter(|e| e.kind == kind && own(&e.net)).collect()
        };
        let (outdoor, indoor) = (of(EquipmentKind::Odu), of(EquipmentKind::Idu));
        let pack = outdoor
            .first()
            .and_then(|e| packs.json(p, e.pack.as_deref()?));
        let modules: Option<Vec<&str>> = outdoor.iter().map(|e| e.model.as_deref()).collect();
        let (Some(pack), Some(modules)) = (pack, modules) else {
            continue;
        };
        // Units of which the papers say nothing are for the check of the packs.
        let one = |e: &&Equipment| index(&packs.json(p, e.pack.as_deref()?)?, e.model.as_deref()?);
        let sum = indoor.iter().map(one).sum::<Option<f64>>();
        let (Some(sum), Some(takes)) = (sum, takes(&pack, &modules)) else {
            continue;
        };
        let ids = || outdoor.iter().map(|e| e.id.to_string()).collect::<Vec<_>>();
        let limit = |rule: &str, detail: String| {
            Issue::new(Code::VrfLimit, ids(), &[("detail", detail)])
                .with_data("rule", json!(rule))
                .with_data("system", json!(net.name()))
        };
        let pct = |v: f64| 100.0 * v / takes.index;
        let [least, most] = takes.indoor;
        // A hundredth of a point is how the papers round.
        if sum < least - 0.01 || sum > most + 0.01 {
            let detail = t
                .vrf_ratio
                .replace("{system}", net.name())
                .replace("{pct}", &num(pct(sum)))
                .replace("{from}", &num(pct(least)))
                .replace("{to}", &num(pct(most)));
            let issue = limit("combination", detail)
                .with_data("value", json!(sum))
                .with_data("limit", json!([least, most]));
            out.push(issue);
        }
        let n = indoor.len();
        if let Some(most) = takes.most.filter(|m| n as f64 > *m) {
            let detail = t
                .vrf_count
                .replace("{system}", net.name())
                .replace("{n}", &n.to_string())
                .replace("{most}", &num(most));
            let issue = limit("idu-count", detail)
                .with_data("value", json!(n))
                .with_data("limit", json!(most));
            out.push(issue);
        }
    }
    out
}

/// Whether the outdoor units take what hangs on them.
pub struct VrfCheck;

impl Check for VrfCheck {
    fn id(&self) -> &'static str {
        VRF
    }

    fn scope(&self) -> Scope {
        Scope::Mep
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::VrfLimit]
    }

    fn concerns(&self, model: &Project) -> bool {
        let outdoor = |e: &Equipment| e.kind == EquipmentKind::Odu;
        model.mep.equipment.iter().any(outdoor)
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        ctx.packs.is_none().then_some(NO_PACKS)
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        CheckReport {
            check: VRF,
            scope: Scope::Mep,
            model_hash: ctx.model.model_hash().ok(),
            issues: ctx.packs.map_or(Vec::new(), |p| issues(ctx.model, p)),
            stats: BTreeMap::new(),
        }
    }
}
