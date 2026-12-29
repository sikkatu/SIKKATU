// SPDX-License-Identifier: AGPL-3.0-or-later
//! The choice of the air conditioners (PR 8.5), in two steps, as a plan is made.
//!
//! `vrf.select {variants?, systems?}` works out up to three ways to cool the house by its loads
//! (`mep.loads`) and by the confirmed papers of the makers, and leaves them in
//! `runs/mep-<hash>/vrf-candidates.json` ([`sikkatu_model::vrf`]). The project stays as it is: the
//! answer has every way in words for the user, who looks and says which one.
//!
//! `vrf.apply {run, candidate, place?}` writes that one into the model: the outdoor units, the boxes
//! and the indoor units with the numbers they were chosen by. The house has to be the one it was
//! made for. What an earlier choice left goes with its pipes, unless somebody has frozen it.

use std::fs;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_mep::vrf::papers::NoPapers;
use sikkatu_mep::vrf::select::{select, By, NoChoice, CANDIDATES};
use sikkatu_mep::vrf::told;
use sikkatu_mep::vrf::write::{write, NotWritten};
use sikkatu_model::cooling::{LoadsMode, LOADS_PREFIX};
use sikkatu_model::lang::list_sep;
use sikkatu_model::mep::{basis, EquipmentKind};
use sikkatu_model::vrf::{Candidate, Split, VrfChoice, VRF_CANDIDATES};
use sikkatu_model::{sha256_hex, to_canonical, Code, Issue, Project, Sha256Hex};
use sikkatu_vendor::kinds::Kind as Paper;
use sikkatu_vendor::names::names;
use sikkatu_vendor::pack::{Pack, Status};
use sikkatu_verify::mep::stale_mep_issues;
use sikkatu_verify::Packs;

use crate::call::{CallCode, CallError};
use crate::cooling::{climate_of, loads_in, loads_of, Cooled};
use crate::inputs::{get_blob, internal, put_blob};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::runs::{runs_in_order, write_run, RUNS};
use crate::vendor::{pack_names, read_pack, OnDisk};

const SELECT: &str = "vrf.select";
const APPLY: &str = "vrf.apply";

/// The kinds of papers a choice is made by.
const PAPERS: [Paper; 4] = [
    Paper::VrfOutdoor,
    Paper::VrfIndoor,
    Paper::VrfMs,
    Paper::VrfDesign,
];
/// The air at the sea, Pa, where nobody has told the climate.
const SEA_PA: f64 = 101_325.0;

/// `vrf.select {variants?, systems?}`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VrfSelectArgs {
    /// How many ways to work out, 1 to 3; three without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variants: Option<u32>,
    /// How the rooms are shared out between outdoor units, where the user has said it: `one` for
    /// the whole house, one for every storey (`storeys`), two, each for its part of the house
    /// (`near`), or one for the bedrooms and one for the other rooms (`bedrooms`). Without it both
    /// of the first are tried, and the last where a machine for the whole house could not work so
    /// weakly as the bedrooms ask at night.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub systems: Option<Systems>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Systems {
    One,
    Storeys,
    Near,
    Bedrooms,
}

impl Args for VrfSelectArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let most = CANDIDATES as u32;
        match self.variants {
            Some(n) if !(1..=most).contains(&n) => Err(ArgsError::new("/variants", "arg-invalid")),
            _ => Ok(()),
        }
    }
}

/// The confirmed papers the house refers to, of the kinds a choice is made by.
fn papers(model: &Project, root: &Path) -> Result<Vec<Pack>, CallError> {
    let mut own = Vec::new();
    for r in &model.mep.inputs.packs {
        if let Ok((pack, _)) = read_pack(root, &r.pack) {
            if PAPERS.contains(&pack.kind) {
                own.push(pack);
            }
        }
    }
    // One that is not as it was confirmed is told of as the checks tell of it. What is missing in
    // one is for the choice to say: it may do without, and leaves out the unit it is missing of.
    let found = OnDisk(root.to_path_buf()).issues(model);
    let data = |i: &Issue, key: &str| i.data.as_ref().and_then(|d| d.get(key)).cloned();
    let of = |i: &Issue| {
        let name = data(i, "pack");
        let name = name.as_ref().and_then(Value::as_str);
        let kind = own.iter().find(|p| Some(&p.pack[..]) == name);
        let known = kind.is_some() || i.code == Code::VendorUnconfirmed;
        known && i.code != Code::VendorIncomplete
    };
    let found: Vec<Issue> = found.into_iter().filter(of).collect();
    if !found.is_empty() {
        let detail: Vec<String> = found.iter().map(|i| i.message.clone()).collect();
        let words = [("detail", detail.join(" "))];
        return Err(op_failed(SELECT, "vrf-papers-unconfirmed", &words).issues(found));
    }
    Ok(own)
}

/// None of the kinds that are needed is there: what to look for, and what of it waits to be
/// confirmed.
fn no_papers(root: &Path, kinds: &[Paper]) -> CallError {
    let own: Vec<String> = kinds.iter().map(|k| names().kind(*k).to_string()).collect();
    let drafts = pack_names(root).into_iter().filter_map(|n| {
        let (pack, _) = read_pack(root, &n).ok()?;
        (kinds.contains(&pack.kind) && pack.status == Status::Draft).then_some(pack)
    });
    let drafts: Vec<Pack> = drafts.collect();
    let list = own.join(list_sep());
    if drafts.is_empty() {
        let e = op_failed(SELECT, "vrf-no-papers", &[("list", list)]);
        return e.data("missing", json!(kinds));
    }
    let issues = drafts.iter().map(|p| {
        let words = [("detail", p.pack.clone())];
        Issue::new(Code::VendorUnconfirmed, Vec::new(), &words).with_data("pack", json!(p.pack))
    });
    let own: Vec<String> = drafts.iter().map(|p| p.pack.clone()).collect();
    let words = [("list", list), ("packs", own.join(list_sep()))];
    let e = op_failed(SELECT, "vrf-papers-draft", &words).data("missing", json!(kinds));
    e.issues(issues.collect())
}

fn no_choice(root: &Path, e: NoChoice) -> CallError {
    match e {
        NoChoice::NoLoad => op_failed(SELECT, "vrf-no-load", &[]),
        NoChoice::Papers(NoPapers::None(kinds)) => no_papers(root, &kinds),
        NoChoice::Papers(NoPapers::Missing(pack, paths)) => {
            let detail = paths.join(list_sep());
            let words = [("detail", format!("{pack}: {detail}"))];
            let issue = Issue::new(Code::VendorIncomplete, Vec::new(), &words)
                .with_data("pack", json!(pack))
                .with_data("missing", json!(paths));
            let words = [("detail", issue.message.clone())];
            let e = op_failed(SELECT, "vrf-papers-lack", &words);
            e.data("missing", json!(paths)).issues(vec![issue])
        }
        NoChoice::None(refused, mut issues) => {
            // What stands in the way of all of them is said once.
            let mut why: Vec<String> = Vec::new();
            for line in refused.iter().map(told::why) {
                if !why.contains(&line) {
                    why.push(line);
                }
            }
            let mut detail = why.join(" ");
            if !issues.is_empty() {
                let rooms: Vec<&str> = issues.iter().map(|i| &i.message[..]).collect();
                detail = format!("{} {detail}", rooms.join(" "));
            }
            if issues.is_empty() {
                let bare = detail.trim_end_matches(['.', '。']).to_string();
                let words = [("detail", bare)];
                let rules: Vec<&String> = refused.iter().map(|r| &r.rule).collect();
                let issue = Issue::new(Code::VrfNoCandidate, Vec::new(), &words);
                issues.push(issue.with_data("rule", json!(rules)));
            }
            let e = op_failed(SELECT, "vrf-nothing", &[("detail", detail)]);
            e.data("refused", json!(refused)).issues(issues)
        }
        NoChoice::Basis(e) => internal(e),
    }
}

/// Whether nothing is ordered by these loads yet: a guess, or by what nobody has said.
fn preliminary(c: &Cooled) -> bool {
    c.loads.mode == LoadsMode::Specific || c.loads.preliminary || !c.loads.taken.is_empty()
}

fn vrf_select(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VrfSelectArgs = typed(args)?;
    if ctx.replay {
        return Ok(Value::Null);
    }
    if model.structure.columns.is_empty() && model.structure.slabs.is_empty() {
        return Err(op_failed(SELECT, "vrf-no-frame", &[]));
    }
    let loads = loads_of(ctx.root, model).ok_or_else(|| op_failed(SELECT, "vrf-no-loads", &[]))?;
    if !loads.fresh() {
        let words = [("run", loads.run.clone())];
        return Err(op_failed(SELECT, "vrf-loads-stale", &words));
    }
    let packs = papers(model, ctx.root)?;
    let climate = climate_of(ctx.root);
    let hottest = climate.as_ref().and_then(|c| {
        let of = c.days.iter();
        of.max_by(|a, b| a.t_max_c.total_cmp(&b.t_max_c))
    });
    let by = By {
        loads: &loads.loads,
        run: &loads.run,
        preliminary: preliminary(&loads),
        pressure_pa: hottest.map_or(SEA_PA, |d| d.pressure_pa),
        pipes: None,
        split: a.systems.map(|s| match s {
            Systems::One => Split::One,
            Systems::Storeys => Split::Storeys,
            Systems::Near => Split::Near,
            Systems::Bedrooms => Split::Bedrooms,
        }),
        variants: a.variants.map_or(CANDIDATES, |n| n as usize),
    };
    let choice = select(model, &packs, &by).map_err(|e| no_choice(ctx.root, e))?;
    let bytes = to_canonical(&choice).map_err(internal)?;
    let hash = sha256_hex(bytes.as_bytes());
    let run = format!("{LOADS_PREFIX}{}", &hash.as_str()[..12]);
    if ctx.touches_files() {
        write_run(ctx, &run, &[(VRF_CANDIDATES, bytes.as_bytes())])?;
    }
    let told = told::whole(model, &choice, loads.loads.house.total_w);
    let one = |c: &Candidate| {
        let mut v = json!({
            "id": c.id,
            "title": told::title(c),
            "look": c.look,
            "split": c.split,
            "places": c.systems.first().map_or(0, |s| s.outdoor.places.len()),
            "warnings": c.scores.warnings,
        });
        if !c.issues.is_empty() {
            v["issues"] = json!(c.issues);
        }
        v
    };
    let mut out = json!({
        "run": run,
        "file": format!("{RUNS}/{run}/{VRF_CANDIDATES}"),
        "candidates": choice.candidates.iter().map(one).collect::<Vec<_>>(),
        "told": told.join("\n"),
    });
    if choice.loads.preliminary {
        out["preliminary"] = json!(true);
    }
    Ok(out)
}

/// A choice as `runs.get` has it: what the run says, and every candidate in words too.
pub(crate) fn in_words(model: &Project, choice: &VrfChoice) -> serde_json::Result<Value> {
    let mut out = serde_json::to_value(choice)?;
    let rows = out["candidates"].as_array_mut().into_iter().flatten();
    for (row, c) in rows.zip(&choice.candidates) {
        let t = told::candidate(model, c);
        row["title"] = json!(t.title);
        row["lines"] = json!(t.lines);
        row["rooms"] = json!(t.rooms);
        row["told"] = json!(t.notes.iter().map(|n| &n.text).collect::<Vec<_>>());
    }
    Ok(out)
}

/// `vrf.apply {run, candidate, place?}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VrfApplyArgs {
    /// The run of `vrf.select`: `mep-` and twelve hex digits.
    pub run: String,
    /// The way of the run the user has chosen: `c1` to `c3`.
    pub candidate: String,
    /// The number of the place of the outdoor unit, where the user wants another than the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<u32>,
    /// The file of the run, kept as a blob before the line is journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
}

impl Args for VrfApplyArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let hex = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
        let run = self.run.strip_prefix(LOADS_PREFIX);
        if !run.is_some_and(|h| h.len() == 12 && h.bytes().all(hex)) {
            return Err(ArgsError::new("/run", "arg-invalid"));
        }
        let c = self.candidate.as_bytes();
        if !(c.len() == 2 && c[0] == b'c' && (b'1'..=b'3').contains(&c[1])) {
            return Err(ArgsError::new("/candidate", "arg-invalid"));
        }
        if self.place == Some(0) {
            return Err(ArgsError::new("/place", "arg-invalid"));
        }
        Ok(())
    }
}

fn run_missing(run: &str) -> CallError {
    op_failed(APPLY, "vrf-run-missing", &[("run", run.to_string())])
}

fn file_of(root: &Path, run: &str) -> Option<Vec<u8>> {
    fs::read(root.join(RUNS).join(run).join(VRF_CANDIDATES)).ok()
}

/// The file of the run becomes a blob named in the arguments.
fn prepare_apply(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: VrfApplyArgs = typed(args)?;
    if a.blob.is_none() {
        let bytes = file_of(root, &a.run).ok_or_else(|| run_missing(&a.run))?;
        a.blob = Some(put_blob(root, &bytes)?);
    }
    serde_json::to_value(a).map_err(internal)
}

/// Machines of an earlier choice go.
fn replaces(model: &Project, _: &Value) -> bool {
    let of = |k: EquipmentKind| {
        matches!(
            k,
            EquipmentKind::Odu | EquipmentKind::Idu | EquipmentKind::Ms
        )
    };
    model.mep.equipment.iter().any(|e| of(e.kind))
}

/// Whether the house, the papers and the loads are still those a choice was made for; else what
/// of them is not.
fn changed(
    model: &Project,
    choice: &VrfChoice,
    ctx: &OpCtx,
) -> Result<Vec<&'static str>, CallError> {
    let mut out = choice.house.differing(&basis(model).map_err(internal)?);
    if !ctx.replay {
        let loads = loads_in(ctx.root, &choice.loads.run, model);
        let now = loads.and_then(|l| l.now);
        if now.is_some_and(|now| now != choice.loads.made_from) {
            out.push("loads");
        }
    }
    Ok(out)
}

fn vrf_apply(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VrfApplyArgs = typed(args)?;
    let missing = || run_missing(&a.run);
    let bytes = match &a.blob {
        Some(blob) => get_blob(APPLY, ctx.root, blob)?,
        // A dry run keeps no blob: it reads the run itself.
        None if ctx.dry_run => file_of(ctx.root, &a.run).ok_or_else(missing)?,
        None => return Err(missing()),
    };
    let choice: VrfChoice = serde_json::from_slice(&bytes).map_err(|_| missing())?;
    let differ = changed(model, &choice, ctx)?;
    if !differ.is_empty() {
        let mut then = model.clone();
        then.mep.derived_from = Some(choice.house.clone());
        let e = op_failed(APPLY, "vrf-run-stale", &[("run", a.run.clone())]);
        return Err(e
            .data("changed", json!(differ))
            .issues(stale_mep_issues(&then)));
    }
    let Some(c) = choice.candidates.iter().find(|c| c.id == a.candidate) else {
        return Err(ArgsError::new("/candidate", "vrf-candidate-missing").into_call_error(APPLY));
    };
    if c.scores.errors > 0 {
        let e = op_failed(APPLY, "vrf-not-whole", &[]);
        return Err(e.issues(c.issues.clone()));
    }
    let place = a.place.unwrap_or(1) as usize;
    let done = write(model, &choice, c, place, ctx.seq).map_err(|e| match e {
        NotWritten::Locked(ids) => {
            let words = [("op", APPLY.to_string()), ("ids", ids.join(list_sep()))];
            CallError::new(CallCode::ElementLocked, &words).data("ids", json!(ids))
        }
        NotWritten::NoGround(system) => op_failed(APPLY, "vrf-no-ground", &[("system", system)]),
        NotWritten::NoPlace => ArgsError::new("/place", "vrf-place-missing").into_call_error(APPLY),
        NotWritten::Basis(e) => internal(e),
    })?;
    let mut out = json!({
        "run": a.run,
        "candidate": a.candidate,
        "title": told::title(c),
        "systems": done.nets,
        "outdoor": done.outdoor,
        "boxes": done.boxes,
        "indoor": done.indoor,
    });
    if done.removed > 0 {
        out["removed"] = json!(done.removed);
    }
    if choice.loads.preliminary {
        out["preliminary"] = json!(true);
    }
    Ok(out)
}

/// A choice in `runs/`, and whether it is for the house as it stands.
pub(crate) struct Chosen {
    pub run: String,
    pub choice: VrfChoice,
    pub fresh: bool,
}

/// The choice of a run.
pub(crate) fn choice_in(root: &Path, run: &str, model: &Project) -> Option<Chosen> {
    let own = run
        .starts_with(LOADS_PREFIX)
        .then(|| file_of(root, run))??;
    let choice: VrfChoice = serde_json::from_slice(&own).ok()?;
    let now = basis(model).ok()?;
    let loads = loads_in(root, &choice.loads.run, model).and_then(|l| l.now);
    Some(Chosen {
        run: run.to_string(),
        fresh: choice.house == now && loads.is_none_or(|l| l == choice.loads.made_from),
        choice,
    })
}

/// The newest choice of a project that is for the house as it stands.
pub(crate) fn choice_of(root: &Path, model: &Project) -> Option<Chosen> {
    let runs = runs_in_order(root).ok()?;
    let mut all = runs.iter().rev().filter_map(|r| choice_in(root, r, model));
    all.find(|c| c.fresh)
}

/// The house with the machines of a candidate, which nobody keeps: to look at it. None when there
/// is no such candidate, or it is of another house.
pub(crate) fn as_if_applied(
    model: &Project,
    root: &Path,
    run: &str,
    candidate: &str,
    place: usize,
) -> Option<Project> {
    let own = choice_in(root, run, model).filter(|c| c.fresh)?;
    let c = own.choice.candidates.iter().find(|c| c.id == candidate)?;
    let mut p = model.clone();
    // What is frozen stays where it is on the way to a release, not in a picture.
    p.mep.equipment.iter_mut().for_each(|e| e.locked = false);
    p.mep.openings.iter_mut().for_each(|o| o.locked = false);
    write(&mut p, &own.choice, c, place, 1).ok()?;
    Some(p)
}

/// The air conditioners of a house for a screen: the ways there are to choose from, while the
/// house is what they were made for, and what it has.
pub(crate) fn house_of(root: &Path, model: &Project) -> Value {
    let ways = choice_of(root, model).map(|c| {
        let loads = loads_in(root, &c.choice.loads.run, model);
        let house_w = loads.map_or(0, |l| l.loads.house.total_w);
        let all = c.choice.candidates.iter();
        json!({
            "run": c.run,
            "by": told::head(&c.choice, house_w),
            "candidates": all.map(|c| told::candidate(model, c)).collect::<Vec<_>>(),
            "refused": c.choice.refused.iter().map(told::refused).collect::<Vec<_>>(),
        })
    });
    let has = replaces(model, &Value::Null).then(|| {
        let from = model.mep.derived_from.as_ref();
        let fresh = basis(model).ok().is_some_and(|now| from == Some(&now));
        let t = told::machines(model);
        json!({"fresh": fresh, "lines": t.lines, "rooms": t.rooms, "each": t.each})
    });
    json!({"ways": ways, "has": has})
}

/// The operations, in the order of the catalog.
pub fn ops() -> Vec<OpDef> {
    vec![
        OpDef {
            name: SELECT,
            effect: EffectRule::Fixed(Effect::Additive),
            llm: LlmUse::None,
            agent: true,
            phase: 8,
            kind: Kind::Write(vrf_select),
            args: parse_args::<VrfSelectArgs>,
            schema: schema_of::<VrfSelectArgs>,
            prepare: None,
        },
        OpDef {
            name: APPLY,
            effect: EffectRule::ByState {
                low: Effect::Additive,
                high: Effect::Destructive,
                raised: replaces,
            },
            llm: LlmUse::None,
            agent: true,
            phase: 8,
            kind: Kind::Write(vrf_apply),
            args: parse_args::<VrfApplyArgs>,
            schema: schema_of::<VrfApplyArgs>,
            prepare: Some(prepare_apply),
        },
    ]
}
