// SPDX-License-Identifier: AGPL-3.0-or-later
//! The operations of the plan: `plan.generate` (PR 3.4), `plan.apply`, `arch.move_wall`,
//! `arch.resize_room` and `arch.swap_rooms` (PR 3.5), `arch.edit_batch` (PR 3.14). The
//! work is `sikkatu-plan`'s; here are the arguments, the gates and the files.
//!
//! `plan.generate {variants?, seed?, zoning?}`: variants of a plan for the confirmed
//! brief. Next to `candidates.json` of a run goes its sheet `variants.dxf`
//! (`sikkatu_docs::sheet`, PR 3.12), the variants drawn for SikkatuCAD; the answer names
//! it (`sheet`), and so does `plan.from_sketch`, whose sheet has the sketch over the plan.
//! The brief must be confirmed as it stands: the hash of its current summary equals
//! `brief.confirmed.summary_hash`, else `op-failed` with `brief-not-confirmed` and the
//! hash to show. `project.json` does not change; the variants go to
//! `runs/plan-<hash>/candidates.json` (the hash is the first twelve hex digits of the
//! SHA-256 of the file, so the same call gives the same run). No variant without an
//! error is `op-failed` with `plan-no-candidate`, its finding and `data.report`: what
//! stood in the way and in `ways` the changes that give a house, each checked by building
//! it (`sikkatu_plan::ways`, PR 3.19); the message names both to the user. A zoning that names a room or a storey the brief
//! does not have is `bad-args`.
//!
//! `plan.from_sketch {tolerance_mm?}` (PR 3.7, decision 23): the plan the user drew, from
//! the sketch the brief was read from (`meta.sketch`, its blob), taken as it is within
//! the tolerance (`data/sketch_plan.json`, 200 mm; the argument changes it for one call).
//! The brief must be confirmed as for `plan.generate`; no sketch read, or one without a
//! room of the program, is `bad-args` (`sketch-none`, `sketch-no-rooms`). The plan goes
//! to `runs/plan-<hash>/candidates.json` as one candidate `c1` with `changes` and `areas`;
//! `project.json` does not change, `plan.apply` writes it. A side that would move farther
//! than the tolerance, or a contour off the axes, is `op-failed` with
//! `sketch-shift-over` and its ways out; a stair that does not fit is `op-failed` with
//! `stair-geometry` and the sizes it needs; a plan that still has an error of the check
//! `plan` is `op-failed` with `plan-sketch-errors` and those errors.
//!
//! `plan.apply {run, candidate}` writes a variant of a run into `levels`, `grid`, `lib`
//! and `arch` in one change: the file of the run becomes a blob before the line is
//! journaled, so the line repeats the same bytes. A run made from other inputs of the
//! plan (`inputs_hash`, PR 3.15: the fields of the brief and the site a plan is made
//! from; `brief_hash` and `site_hash` for a run made before) is refused (`op-failed`,
//! `plan-run-stale`). The elements take numbers from the counters of the model as they
//! stand (a second variant applied never reuses the numbers of the first), the rooms of
//! the program keep theirs, every element gets the origin of the line,
//! `arch.derived_from` the hash of the inputs of the plan. A
//! frame and loads built on the plan it replaces are taken away: they name its elements,
//! and `struct.derive` builds them again (phase 4). Additive on an empty architecture,
//! destructive otherwise.
//!
//! `arch.move_wall {id, offset_mm}`, `arch.resize_room {id, width_mm?, depth_mm?}` and
//! `arch.swap_rooms {a, b}` change the plan in place (`sikkatu_plan::edit`); the checks
//! of the transaction and the check of the plan roll back an edit that leaves an error
//! the model did not have (`rolled-back`). Elements they add take the origin of the line.
//! The walls follow the rooms (PR 3.14): a wall of the outline moves on every storey,
//! doors and windows keep their place, one no wall would hold refuses the edit with its
//! id in `data.detail`, and a pitched roof the edit made flat is `roof_flat` in the answer.
//! `arch.edit_batch {edits}` (PR 3.14) makes up to twelve of these edits as one change and
//! judges the plan after the last; a refused step is named in `data.edit`.

use std::collections::BTreeMap;
use std::fs;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::summary_hash;
use sikkatu_model::{
    content_hash, plan_inputs_hash, rooms_inputs_hash, sha256_hex, to_canonical, Arch, GridAxis,
    Issue, Level, Material, OpeningType, Origin, Project, Severity, Sha256Hex, SpcId, WalId,
    WallType,
};
use sikkatu_plan::edit::{fit_roof, move_wall, resize_room, swap_rooms, Done, EditError};
use sikkatu_plan::sketch::{from_sketch, Mark, OpeningIn, SketchFailure, SketchIn};
use sikkatu_plan::zoning::Zoning;
use sikkatu_plan::{generate, Failure, Options};

use crate::call::{CallCode, CallError};
use crate::inputs::{get_blob, put_blob};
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

/// The file of a run that draws its variants (PR 3.12).
pub const SHEET_FILE: &str = "variants.dxf";

/// What a sketch drew, as the sheet lays it over the plan made from it: per storey of the
/// sketch from the lowest up, its rooms and stairs that close and its doors and windows.
pub fn overlay(s: &sikkatu_brief::sketch::Sketch) -> sikkatu_docs::sheet::Overlay {
    let pt = |p: &sikkatu_geom::Pt| [p.x as f64, p.y as f64];
    sikkatu_docs::sheet::Overlay {
        storeys: s
            .storeys()
            .into_iter()
            .map(|k| sikkatu_docs::sheet::OverlayStorey {
                contours: s
                    .rooms
                    .iter()
                    .chain(s.stairs.iter())
                    .filter(|c| c.storey == k)
                    .map(|c| c.pts.iter().map(pt).collect())
                    .collect(),
                lines: s
                    .openings
                    .iter()
                    .filter(|o| o.storey == k)
                    .map(|o| [pt(&o.a), pt(&o.b)])
                    .collect(),
            })
            .collect(),
    }
}

/// Writes a run of the planner ([`crate::runs`]): `text` to `candidates.json` and its sheet
/// to `variants.dxf` (PR 3.12). The path of the sheet, from the project, when it was drawn: a
/// sheet that cannot be drawn leaves the run as it is.
fn write_run(
    ctx: &OpCtx,
    run: &str,
    text: &str,
    sketch: Option<&sikkatu_docs::sheet::Overlay>,
) -> Result<Option<String>, CallError> {
    let file: Value = serde_json::from_str(text).map_err(internal)?;
    let sheet = sikkatu_docs::sheet::dxf(&file, run, sketch).ok();
    let mut files = vec![("candidates.json", text.as_bytes())];
    files.extend(sheet.iter().map(|b| (SHEET_FILE, b.as_slice())));
    crate::runs::write_run(ctx, run, &files)?;
    Ok(sheet.map(|_| format!("runs/{run}/{SHEET_FILE}")))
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
                "inputs_hash": plan_inputs_hash(model).map_err(internal)?.as_str(),
                "seed": a.seed,
                "variants": a.variants,
                "zoned_by": g.zoned_by,
                "tried": g.tried,
                "candidates": serde_json::to_value(&g.candidates).map_err(internal)?,
            });
            let text = to_canonical(&file).map_err(internal)?;
            let sha = sha256_hex(text.as_bytes());
            let run = format!("plan-{}", &sha.as_str()[..12]);
            let sheet = if ctx.touches_files() {
                write_run(ctx, &run, &text, None)?
            } else {
                None
            };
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
            let mut out = json!({
                "run": run,
                "file": format!("runs/{run}/candidates.json"),
                "sha256": sha.as_str(),
                "zoned_by": g.zoned_by,
                "tried": g.tried,
                "candidates": summary,
            });
            if let Some(path) = sheet {
                out["sheet"] = json!(path);
            }
            Ok(out)
        }
        Err(Failure::Zoning(z)) => {
            let mut e = ArgsError::new("/zoning", z.reason);
            e.detail = z.detail.clone();
            Err(e.into_call_error(op).data("room", json!(z.detail)))
        }
        Err(Failure::NoCandidate(n)) => {
            let report = serde_json::to_value(&n).map_err(internal)?;
            Err(
                op_failed(op, "plan-no-candidate", &[("what", n.told.clone())])
                    .issues(vec![n.issue.clone()])
                    .data("report", report),
            )
        }
    }
}

// ---------------------------------------------------------------- plan.from_sketch

/// The largest tolerance a call may ask for, mm.
pub const TOLERANCE_MAX: i64 = 1000;

/// `plan.from_sketch {tolerance_mm?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanFromSketchArgs {
    /// No side of the sketch moves farther, 0 to 1000 mm; `data/sketch_plan.json` (200)
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance_mm: Option<i64>,
}

impl Args for PlanFromSketchArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self
            .tolerance_mm
            .is_some_and(|t| !(0..=TOLERANCE_MAX).contains(&t))
        {
            return Err(ArgsError::new("/tolerance_mm", "arg-range"));
        }
        Ok(())
    }
}

/// The sketch as the plan is built from it: rooms and stairs that close and do not
/// cross themselves, the doors and the windows.
fn sketch_in(s: &sikkatu_brief::sketch::Sketch) -> SketchIn {
    let mark = |c: &sikkatu_brief::sketch::Contour| Mark {
        handle: c.handle.clone(),
        storey: c.storey,
        pts: c.pts.iter().map(|p| (p.x, p.y)).collect(),
    };
    SketchIn {
        rooms: s.rooms.iter().filter(|c| c.good()).map(mark).collect(),
        stairs: s.stairs.iter().filter(|c| c.good()).map(mark).collect(),
        openings: s
            .openings
            .iter()
            .filter(|o| !o.is_empty())
            .map(|o| OpeningIn {
                handle: o.handle.clone(),
                storey: o.storey,
                door: o.door,
                a: (o.a.x, o.a.y),
                b: (o.b.x, o.b.y),
            })
            .collect(),
    }
}

fn plan_from_sketch(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: PlanFromSketchArgs = typed(args)?;
    let op = "plan.from_sketch";
    let Some(input) = model.meta.sketch.clone() else {
        return Err(ArgsError::new("", "sketch-none").into_call_error(op));
    };
    let now = summary_hash(model);
    if model.brief.confirmed.as_ref().map(|c| &c.summary_hash) != Some(&now) {
        return Err(
            op_failed(op, "brief-not-confirmed", &[]).data("summary_hash", json!(now.as_str()))
        );
    }
    let bytes = get_blob(op, ctx.root, &input.sha256)?;
    let s = sikkatu_brief::sketch::read(&bytes)
        .map_err(|e| op_failed(op, "sketch-file-invalid", &[("detail", e.0)]))?;
    let tol = a
        .tolerance_mm
        .unwrap_or(sikkatu_model::catalog::sketch_plan_rules().tolerance_mm);
    let plan = match from_sketch(model, &sketch_in(&s), tol) {
        Ok(p) => p,
        Err(SketchFailure::NoRooms) => {
            return Err(ArgsError::new("", "sketch-no-rooms").into_call_error(op));
        }
        Err(SketchFailure::Refused(i)) => {
            let reason = if i.code == sikkatu_model::Code::SketchShiftOver {
                "sketch-shift-over"
            } else {
                "stair-geometry"
            };
            return Err(op_failed(op, reason, &[]).issues(vec![*i]));
        }
    };
    if !plan.errors.is_empty() {
        return Err(op_failed(op, "plan-sketch-errors", &[])
            .issues(plan.errors.clone())
            .data(
                "changes",
                serde_json::to_value(&plan.candidate.changes).map_err(internal)?,
            ));
    }
    let c = &plan.candidate;
    let file = json!({
        "brief_hash": content_hash(&model.brief).map_err(internal)?.as_str(),
        "site_hash": content_hash(&model.site).map_err(internal)?.as_str(),
        "inputs_hash": plan_inputs_hash(model).map_err(internal)?.as_str(),
        "sketch": {"file": input.file, "sha256": input.sha256.as_str()},
        "tolerance_mm": tol,
        "zoned_by": "sketch",
        "tried": 1,
        "candidates": [serde_json::to_value(c).map_err(internal)?],
    });
    let text = to_canonical(&file).map_err(internal)?;
    let sha = sha256_hex(text.as_bytes());
    let run = format!("plan-{}", &sha.as_str()[..12]);
    let sheet = if ctx.touches_files() {
        write_run(ctx, &run, &text, Some(&overlay(&s)))?
    } else {
        None
    };
    let mut out = json!({
        "run": run,
        "file": format!("runs/{run}/candidates.json"),
        "sha256": sha.as_str(),
        "tolerance_mm": tol,
        "max_shift_mm": plan.max_shift_mm,
        "candidates": [{
            "id": c.id,
            "explain": c.explain,
            "changes": c.changes,
            "areas": c.areas,
            "issues": c.issues,
        }],
    });
    if let Some(path) = sheet {
        out["sheet"] = json!(path);
    }
    Ok(out)
}

// ---------------------------------------------------------------- plan.apply

/// `plan.apply {run, candidate}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanApplyArgs {
    /// The run of `plan.generate` or `plan.from_sketch`: `plan-` and twelve hex digits.
    pub run: String,
    /// The variant of the run: `c1` to `c5`.
    pub candidate: String,
    /// The file of the run, kept as a blob before the line is journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
}

/// Whether `run` is the name of a run of the plan: `plan-` and twelve hex digits.
pub(crate) fn run_name_ok(run: &str) -> bool {
    run.strip_prefix("plan-").is_some_and(|h| {
        h.len() == 12
            && h.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    })
}

impl Args for PlanApplyArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if !run_name_ok(&self.run) {
            return Err(ArgsError::new("/run", "arg-invalid"));
        }
        let c = self.candidate.as_bytes();
        if !(c.len() == 2 && c[0] == b'c' && (b'1'..=b'5').contains(&c[1])) {
            return Err(ArgsError::new("/candidate", "arg-invalid"));
        }
        Ok(())
    }
}

/// The file of the run becomes a blob named in the arguments.
fn prepare_apply(args: &Value, root: &std::path::Path) -> Result<Value, CallError> {
    let mut a: PlanApplyArgs = typed(args)?;
    if a.blob.is_none() {
        let path = root.join("runs").join(&a.run).join("candidates.json");
        let bytes = fs::read(&path)
            .map_err(|_| op_failed("plan.apply", "plan-run-missing", &[("run", a.run.clone())]))?;
        a.blob = Some(put_blob(root, &bytes)?);
    }
    serde_json::to_value(a).map_err(internal)
}

/// The architecture is not empty: applying replaces it.
fn replaces(model: &Project, _: &Value) -> bool {
    !(model.arch.spaces.is_empty() && model.arch.walls.is_empty())
}

/// What a plan of the project as it stands is made from (PR 3.18: one answer for
/// `plan.apply`, `project.status` and `answer.read`).
pub struct PlanMadeFrom {
    brief: Sha256Hex,
    site: Sha256Hex,
    /// `plan_inputs_hash` (PR 3.15).
    inputs: Sha256Hex,
}

impl PlanMadeFrom {
    pub fn of(model: &Project) -> Result<PlanMadeFrom, CallError> {
        Ok(PlanMadeFrom {
            brief: content_hash(&model.brief).map_err(internal)?,
            site: content_hash(&model.site).map_err(internal)?,
            inputs: plan_inputs_hash(model).map_err(internal)?,
        })
    }

    /// Whether the run whose `candidates.json` is `run` is made for the project as it
    /// stands: by its `inputs_hash`; a run made before PR 3.15 has none and goes stale
    /// with any change of the brief or the site.
    pub fn fits(&self, run: &Value) -> bool {
        match run["inputs_hash"].as_str() {
            Some(h) => h == self.inputs.as_str(),
            None => !self.brief_changed(run) && !self.site_changed(run),
        }
    }

    fn brief_changed(&self, run: &Value) -> bool {
        run["brief_hash"] != self.brief.as_str()
    }

    fn site_changed(&self, run: &Value) -> bool {
        run["site_hash"] != self.site.as_str()
    }
}

#[derive(Deserialize)]
struct RunFile {
    candidates: Vec<RunCandidate>,
}

#[derive(Deserialize)]
struct RunLib {
    materials: Vec<Material>,
    wall_types: Vec<WallType>,
    opening_types: Vec<OpeningType>,
}

#[derive(Deserialize)]
struct RunCandidate {
    id: String,
    levels: Vec<Level>,
    grid: Vec<GridAxis>,
    lib: RunLib,
    arch: Arch,
}

/// Old number -> new number for the ids of one prefix of a variant.
type Renumber = BTreeMap<String, String>;

fn renumber<'a>(
    model: &mut Project,
    prefix: &str,
    ids: impl Iterator<Item = &'a str>,
    keep: &dyn Fn(&str) -> bool,
) -> Renumber {
    let mut list: Vec<&str> = ids.collect();
    list.sort_by_key(|s| sikkatu_model::split_id(s).map_or(u64::MAX, |(_, n)| n));
    let mut map = Renumber::new();
    for id in list {
        if keep(id) {
            map.insert(id.to_string(), id.to_string());
            continue;
        }
        let n = model.meta.next_id.entry(prefix.to_string()).or_insert(1);
        let v = (*n).max(1);
        *n = v + 1;
        map.insert(id.to_string(), format!("{prefix}-{v}"));
    }
    map
}

fn mapped<T: Serialize + serde::de::DeserializeOwned>(
    v: &T,
    maps: &BTreeMap<&str, Renumber>,
) -> Result<T, CallError> {
    // Every string that is an id of a renumbered prefix takes its new number.
    fn walk(v: &mut Value, maps: &BTreeMap<&str, Renumber>) {
        match v {
            Value::String(s) => {
                if let Some((prefix, _)) = sikkatu_model::split_id(s) {
                    if let Some(new) = maps.get(prefix).and_then(|m| m.get(s.as_str())) {
                        *s = new.clone();
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, maps)),
            Value::Object(o) => o.values_mut().for_each(|x| walk(x, maps)),
            _ => {}
        }
    }
    let mut j = serde_json::to_value(v).map_err(internal)?;
    walk(&mut j, maps);
    serde_json::from_value(j).map_err(internal)
}

/// Every element without an origin takes the origin of line `seq` and rule `rule`.
pub fn stamp(model: &mut Project, seq: u64, rule: &str) {
    let o = || Some(Origin::new(seq, rule));
    macro_rules! set {
        ($list:expr) => {
            for x in $list.iter_mut().filter(|x| x.origin.is_none()) {
                x.origin = o();
            }
        };
    }
    set!(model.levels);
    set!(model.grid);
    set!(model.lib.materials);
    set!(model.lib.wall_types);
    set!(model.lib.opening_types);
    set!(model.arch.spaces);
    set!(model.arch.walls);
    set!(model.arch.openings);
    set!(model.arch.stairs);
    set!(model.arch.roofs);
}

fn plan_apply(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: PlanApplyArgs = typed(args)?;
    let op = "plan.apply";
    let missing = || op_failed(op, "plan-run-missing", &[("run", a.run.clone())]);
    // A dry run keeps no blob (PR 3.10): it reads the run itself.
    let bytes = match &a.blob {
        Some(blob) => get_blob(op, ctx.root, blob)?,
        None if ctx.dry_run => fs::read(ctx.root.join("runs").join(&a.run).join("candidates.json"))
            .map_err(|_| missing())?,
        None => return Err(missing()),
    };
    let run: Value = serde_json::from_slice(&bytes).map_err(|_| missing())?;
    let now = PlanMadeFrom::of(model)?;
    if !now.fits(&run) {
        return Err(op_failed(op, "plan-run-stale", &[("run", a.run.clone())])
            .data("brief_changed", json!(now.brief_changed(&run)))
            .data("site_changed", json!(now.site_changed(&run))));
    }
    let file: RunFile = serde_json::from_value(run).map_err(|_| missing())?;
    let Some(c) = file.candidates.into_iter().find(|c| c.id == a.candidate) else {
        return Err(ArgsError::new("/candidate", "plan-candidate-missing").into_call_error(op));
    };
    // New numbers from the counters of the model; storeys it has and the rooms of the
    // program keep theirs.
    let have_levels: Vec<String> = model.levels.iter().map(|l| l.id.to_string()).collect();
    let program: Vec<String> = model
        .brief
        .program
        .iter()
        .map(|r| r.id.to_string())
        .collect();
    let mut maps: BTreeMap<&str, Renumber> = BTreeMap::new();
    let keep_level = |id: &str| have_levels.iter().any(|x| x == id);
    let keep_room = |id: &str| program.iter().any(|x| x == id);
    let never = |_: &str| false;
    let lv = renumber(
        model,
        "lvl",
        c.levels.iter().map(|l| l.id.as_str()),
        &keep_level,
    );
    maps.insert("lvl", lv);
    let sp = renumber(
        model,
        "spc",
        c.arch.spaces.iter().map(|s| s.id.as_str()),
        &keep_room,
    );
    maps.insert("spc", sp);
    let gr = renumber(model, "grd", c.grid.iter().map(|g| g.id.as_str()), &never);
    maps.insert("grd", gr);
    // A material the model already has (the same but for its id) is used, not copied.
    let mut reuse = Renumber::new();
    for m in &c.lib.materials {
        let same = |e: &Material| {
            let mut x = m.clone();
            x.id = e.id.clone();
            x.origin = e.origin.clone();
            &x == e
        };
        if let Some(e) = model.lib.materials.iter().find(|e| same(e)) {
            reuse.insert(m.id.to_string(), e.id.to_string());
        }
    }
    let fresh = |id: &str| !reuse.contains_key(id);
    let new_mats: Vec<Material> = c
        .lib
        .materials
        .iter()
        .filter(|m| fresh(m.id.as_str()))
        .cloned()
        .collect();
    let mut ma = renumber(model, "mat", new_mats.iter().map(|m| m.id.as_str()), &never);
    ma.extend(reuse.clone());
    maps.insert("mat", ma);
    let wt = renumber(
        model,
        "wtp",
        c.lib.wall_types.iter().map(|t| t.id.as_str()),
        &never,
    );
    maps.insert("wtp", wt);
    let ot = renumber(
        model,
        "otp",
        c.lib.opening_types.iter().map(|t| t.id.as_str()),
        &never,
    );
    maps.insert("otp", ot);
    let wa = renumber(
        model,
        "wal",
        c.arch.walls.iter().map(|w| w.id.as_str()),
        &never,
    );
    maps.insert("wal", wa);
    let on = renumber(
        model,
        "opn",
        c.arch.openings.iter().map(|o| o.id.as_str()),
        &never,
    );
    maps.insert("opn", on);
    let st = renumber(
        model,
        "str",
        c.arch.stairs.iter().map(|s| s.id.as_str()),
        &never,
    );
    maps.insert("str", st);
    let ro = renumber(
        model,
        "rof",
        c.arch.roofs.iter().map(|r| r.id.as_str()),
        &never,
    );
    maps.insert("rof", ro);
    let levels: Vec<Level> = mapped(&c.levels, &maps)?;
    let grid: Vec<GridAxis> = mapped(&c.grid, &maps)?;
    let materials: Vec<Material> = mapped(&new_mats, &maps)?;
    let wall_types: Vec<WallType> = mapped(&c.lib.wall_types, &maps)?;
    let opening_types: Vec<OpeningType> = mapped(&c.lib.opening_types, &maps)?;
    let mut arch: Arch = mapped(&c.arch, &maps)?;
    arch.derived_from = Some(now.inputs);
    arch.rooms_from = rooms_inputs_hash(model).ok();
    // The frame and loads of the plan this one replaces name its elements: they go.
    let st = &model.structure;
    let had_frame = !(st.columns.is_empty()
        && st.beams.is_empty()
        && st.slabs.is_empty()
        && st.footings.is_empty()
        && st.piles.is_empty());
    if had_frame {
        model.structure = Default::default();
        model.loads = Default::default();
    }
    // So do the building services designed for it; what the user has said of them stays.
    let had_services = model.mep.clear_designed();
    model.levels = levels;
    model.grid = grid;
    model.arch = Default::default();
    // Types nothing names any more go; the new ones come in.
    model.lib.wall_types.clear();
    model.lib.opening_types.clear();
    model.lib.materials.extend(materials);
    model.lib.wall_types.extend(wall_types);
    model.lib.opening_types.extend(opening_types);
    // A new plan is a new house: its doors and windows are counted from the first again.
    for counter in sikkatu_model::MARK_COUNTERS {
        model.meta.next_id.remove(counter);
    }
    for x in model.levels.iter_mut() {
        x.origin = None;
    }
    for x in arch.spaces.iter_mut() {
        x.origin = None;
    }
    model.arch = arch;
    // Counters above every number in use.
    for (prefix, n) in [
        ("lvl", model.levels.iter().map(|x| x.id.number()).max()),
        ("grd", model.grid.iter().map(|x| x.id.number()).max()),
        ("spc", model.arch.spaces.iter().map(|x| x.id.number()).max()),
    ] {
        if let Some(n) = n {
            let e = model.meta.next_id.entry(prefix.to_string()).or_insert(1);
            *e = (*e).max(n + 1);
        }
    }
    stamp(model, ctx.seq, "plan.apply");
    model.normalize();
    model.number_openings();
    let count =
        |k: sikkatu_model::OpeningKind| model.arch.openings.iter().filter(|o| o.kind == k).count();
    let mut out = json!({
        "run": a.run,
        "candidate": a.candidate,
        "levels": model.levels.len(),
        "rooms": model.arch.spaces.len(),
        "walls": model.arch.walls.len(),
        "doors": count(sikkatu_model::OpeningKind::Door),
        "windows": count(sikkatu_model::OpeningKind::Window),
        "stairs": model.arch.stairs.len(),
        "roofs": model.arch.roofs.len(),
        "frame_removed": had_frame,
    });
    if had_services {
        out["services_removed"] = json!(true);
    }
    Ok(out)
}

/// Makes the variant `candidate` of `run` the plan of `model`, which nobody keeps: to look at the
/// house it would be (PR 6.10).
pub(crate) fn as_if_applied(
    model: &mut Project,
    root: &std::path::Path,
    run: &str,
    candidate: &str,
) -> Result<(), CallError> {
    let calls = crate::ModelCalls::off();
    let ctx = OpCtx {
        root,
        // Any line will do for the origins of what nobody keeps.
        seq: 1,
        ts: model.meta.updated_at.clone(),
        dry_run: true,
        replay: false,
        llm: &calls,
        trace: None,
        suanpan: None,
        cad: None,
    };
    plan_apply(model, &json!({"run": run, "candidate": candidate}), &ctx).map(|_| ())
}

// ---------------------------------------------------------------- local edits

fn edit_error(op: &str, e: EditError) -> CallError {
    let mut a = ArgsError::new(e.path, e.reason);
    // The element in the way, by its id (PR 3.14).
    if let Some(id) = e.id {
        a.detail = id;
    }
    a.into_call_error(op)
}

/// The check of the plan judges an edit the way the transaction judges the model: an
/// error of the plan it did not have before rolls the edit back (`rolled-back`), and so
/// does a wish of the user's words it leaves undone that was done before (PR 3.14).
fn plan_guard(op: &str, before: &Project, after: &Project) -> Result<(), CallError> {
    let key = |i: &Issue| {
        let wish = i
            .data
            .as_ref()
            .and_then(|d| d.get("requirement"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        (i.code, i.ids.clone(), wish)
    };
    let errors = |p: &Project| -> Vec<Issue> {
        let mut v: Vec<Issue> = sikkatu_verify::plan_issues(p)
            .0
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        v.extend(sikkatu_verify::brief_issues(p));
        v
    };
    let old: Vec<_> = errors(before).iter().map(key).collect();
    let fresh: Vec<Issue> = errors(after)
        .into_iter()
        .filter(|i| !old.contains(&key(i)))
        .collect();
    if fresh.is_empty() {
        return Ok(());
    }
    Err(
        CallError::with_reason(CallCode::RolledBack, "checks-error", &[("op", op.into())])
            .issues(fresh),
    )
}

/// An edit that made a pitched roof flat says so in its answer (`roof_flat`): the outline
/// is no longer a rectangle, and a pitched roof over it waits for the next part of PR 5.7.
fn roof_note(v: &mut Value, done: Done) {
    if done.roof_flat {
        v["roof_flat"] = json!(true);
    }
}

/// `arch.move_wall {id, offset_mm}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MoveWallArgs {
    /// The wall, `wal-N`.
    pub id: WalId,
    /// Across the wall, a multiple of the lattice: toward larger x for a wall along y,
    /// toward larger y for a wall along x.
    pub offset_mm: i64,
}

impl Args for MoveWallArgs {}

/// `bad-args` for an id the model does not have, the id named in the message.
fn unknown_id(op: &str, path: &str, id: &str) -> CallError {
    CallError::with_reason(
        CallCode::BadArgs,
        "id-unknown",
        &[
            ("op", op.to_string()),
            ("path", path.to_string()),
            ("id", id.to_string()),
        ],
    )
    .data("path", json!(path))
    .data("id", json!(id))
}

fn arch_move_wall(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: MoveWallArgs = typed(args)?;
    let op = "arch.move_wall";
    if !model.arch.walls.iter().any(|w| w.id == a.id) {
        return Err(unknown_id(op, "/id", a.id.as_str()));
    }
    let before = model.clone();
    let done = move_wall(model, &a.id, a.offset_mm).map_err(|e| edit_error(op, e))?;
    plan_guard(op, &before, model)?;
    stamp(model, ctx.seq, op);
    let mut v = json!({"id": a.id.as_str(), "offset_mm": a.offset_mm});
    roof_note(&mut v, done);
    Ok(v)
}

/// `arch.resize_room {id, width_mm?, depth_mm?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResizeRoomArgs {
    /// The room, `spc-N`, a rectangle.
    pub id: SpcId,
    /// The new size along x by the axes of its walls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<i64>,
    /// The new size along y by the axes of its walls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<i64>,
}

impl Args for ResizeRoomArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.width_mm.is_none() && self.depth_mm.is_none() {
            return Err(ArgsError::new("/width_mm", "arg-missing"));
        }
        Ok(())
    }
}

fn arch_resize_room(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: ResizeRoomArgs = typed(args)?;
    let op = "arch.resize_room";
    if !model.arch.spaces.iter().any(|s| s.id == a.id) {
        return Err(unknown_id(op, "/id", a.id.as_str()));
    }
    let before = model.clone();
    let done = resize_room(model, &a.id, a.width_mm, a.depth_mm).map_err(|e| edit_error(op, e))?;
    plan_guard(op, &before, model)?;
    stamp(model, ctx.seq, op);
    let s = model
        .arch
        .spaces
        .iter()
        .find(|s| s.id == a.id)
        .expect("there");
    let mut v = json!({"id": a.id.as_str(), "net_area_m2": s.net_area_m2.0});
    roof_note(&mut v, done);
    Ok(v)
}

/// `arch.swap_rooms {a, b}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SwapRoomsArgs {
    /// A room, `spc-N`.
    pub a: SpcId,
    /// The other room.
    pub b: SpcId,
}

impl Args for SwapRoomsArgs {}

fn arch_swap_rooms(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let x: SwapRoomsArgs = typed(args)?;
    let op = "arch.swap_rooms";
    for (id, path) in [(&x.a, "/a"), (&x.b, "/b")] {
        if !model.arch.spaces.iter().any(|s| &s.id == id) {
            return Err(unknown_id(op, path, id.as_str()));
        }
    }
    let before = model.clone();
    let done = swap_rooms(model, &x.a, &x.b).map_err(|e| edit_error(op, e))?;
    plan_guard(op, &before, model)?;
    stamp(model, ctx.seq, op);
    let mut v =
        json!({"a": x.a.as_str(), "b": x.b.as_str(), "openings": model.arch.openings.len()});
    roof_note(&mut v, done);
    Ok(v)
}

/// The most edits one `arch.edit_batch` makes.
pub const BATCH_MAX: usize = 12;

/// One edit of `arch.edit_batch`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BatchEdit {
    /// `arch.move_wall`, `arch.resize_room`, `arch.swap_rooms` or `arch.fit_roof`.
    pub op: String,
    /// Its arguments, as that operation takes them.
    pub args: Value,
}

/// `arch.edit_batch {edits}` (PR 3.14): local edits in their order as one change, the
/// check of the plan after the last; a step that alone would break a rule may stand when
/// a later one mends it.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditBatchArgs {
    /// The edits, 1 to 12.
    pub edits: Vec<BatchEdit>,
}

/// `arch.fit_roof {}`, an edit of `arch.edit_batch` (PR 5.7): the roof as the brief asks for
/// it now over the plan as it is; the rooms stay.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FitRoofArgs {}

impl Args for FitRoofArgs {}

impl Args for EditBatchArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.edits.is_empty() || self.edits.len() > BATCH_MAX {
            return Err(ArgsError::new("/edits", "arg-range"));
        }
        for (k, e) in self.edits.iter().enumerate() {
            let inner = match e.op.as_str() {
                "arch.move_wall" => parse_args::<MoveWallArgs>(&e.args),
                "arch.resize_room" => parse_args::<ResizeRoomArgs>(&e.args),
                "arch.swap_rooms" => parse_args::<SwapRoomsArgs>(&e.args),
                "arch.fit_roof" => parse_args::<FitRoofArgs>(&e.args),
                _ => return Err(ArgsError::new(&format!("/edits/{k}/op"), "arg-invalid")),
            };
            if let Err(mut a) = inner {
                a.path = format!("/edits/{k}/args{}", a.path);
                return Err(a);
            }
        }
        Ok(())
    }
}

fn arch_edit_batch(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let x: EditBatchArgs = typed(args)?;
    let op = "arch.edit_batch";
    let before = model.clone();
    let mut roof_flat = false;
    let mut said = None;
    for (k, e) in x.edits.iter().enumerate() {
        let at = |path: &str| format!("/edits/{k}/args{path}");
        // An id the model does not have, or an edit refused, names its step.
        let step = |c: CallError| c.data("edit", json!(k));
        let done = match e.op.as_str() {
            "arch.move_wall" => {
                let a: MoveWallArgs = typed(&e.args)?;
                if !model.arch.walls.iter().any(|w| w.id == a.id) {
                    return Err(step(unknown_id(op, &at("/id"), a.id.as_str())));
                }
                move_wall(model, &a.id, a.offset_mm)
            }
            "arch.resize_room" => {
                let a: ResizeRoomArgs = typed(&e.args)?;
                if !model.arch.spaces.iter().any(|s| s.id == a.id) {
                    return Err(step(unknown_id(op, &at("/id"), a.id.as_str())));
                }
                resize_room(model, &a.id, a.width_mm, a.depth_mm)
            }
            "arch.fit_roof" => {
                let (done, told) = fit_roof(model);
                if !told.is_empty() {
                    said = Some(told);
                }
                Ok(done)
            }
            _ => {
                let a: SwapRoomsArgs = typed(&e.args)?;
                for (id, path) in [(&a.a, "/a"), (&a.b, "/b")] {
                    if !model.arch.spaces.iter().any(|s| &s.id == id) {
                        return Err(step(unknown_id(op, &at(path), id.as_str())));
                    }
                }
                swap_rooms(model, &a.a, &a.b)
            }
        };
        match done {
            Ok(d) => roof_flat |= d.roof_flat,
            Err(e) => {
                let mut a = ArgsError::new(&at(e.path), e.reason);
                if let Some(id) = e.id {
                    a.detail = id;
                }
                return Err(step(a.into_call_error(op)));
            }
        }
    }
    plan_guard(op, &before, model)?;
    stamp(model, ctx.seq, op);
    let mut v = json!({"edits": x.edits.len()});
    if let Some(told) = said {
        v["roof"] = json!(told);
    }
    roof_note(&mut v, Done { roof_flat });
    Ok(v)
}

/// The operations of the plan, in the order of the catalog.
pub fn ops() -> Vec<OpDef> {
    vec![
        OpDef {
            name: "plan.generate",
            effect: EffectRule::Fixed(Effect::Additive),
            llm: LlmUse::Optional,
            agent: true,
            phase: 3,
            kind: Kind::Write(plan_generate),
            args: parse_args::<PlanGenerateArgs>,
            schema: schema_of::<PlanGenerateArgs>,
            prepare: None,
        },
        OpDef {
            name: "plan.from_sketch",
            effect: EffectRule::Fixed(Effect::Additive),
            llm: LlmUse::None,
            agent: true,
            phase: 3,
            kind: Kind::Write(plan_from_sketch),
            args: parse_args::<PlanFromSketchArgs>,
            schema: schema_of::<PlanFromSketchArgs>,
            prepare: None,
        },
        OpDef {
            name: "plan.apply",
            effect: EffectRule::ByState {
                low: Effect::Additive,
                high: Effect::Destructive,
                raised: replaces,
            },
            llm: LlmUse::None,
            agent: true,
            phase: 3,
            kind: Kind::Write(plan_apply),
            args: parse_args::<PlanApplyArgs>,
            schema: schema_of::<PlanApplyArgs>,
            prepare: Some(prepare_apply),
        },
        OpDef {
            name: "arch.move_wall",
            effect: EffectRule::Fixed(Effect::Destructive),
            llm: LlmUse::None,
            agent: true,
            phase: 3,
            kind: Kind::Write(arch_move_wall),
            args: parse_args::<MoveWallArgs>,
            schema: schema_of::<MoveWallArgs>,
            prepare: None,
        },
        OpDef {
            name: "arch.resize_room",
            effect: EffectRule::Fixed(Effect::Destructive),
            llm: LlmUse::None,
            agent: true,
            phase: 3,
            kind: Kind::Write(arch_resize_room),
            args: parse_args::<ResizeRoomArgs>,
            schema: schema_of::<ResizeRoomArgs>,
            prepare: None,
        },
        OpDef {
            name: "arch.swap_rooms",
            effect: EffectRule::Fixed(Effect::Destructive),
            llm: LlmUse::None,
            agent: true,
            phase: 3,
            kind: Kind::Write(arch_swap_rooms),
            args: parse_args::<SwapRoomsArgs>,
            schema: schema_of::<SwapRoomsArgs>,
            prepare: None,
        },
        OpDef {
            name: "arch.edit_batch",
            effect: EffectRule::Fixed(Effect::Destructive),
            llm: LlmUse::None,
            agent: true,
            phase: 3,
            kind: Kind::Write(arch_edit_batch),
            args: parse_args::<EditBatchArgs>,
            schema: schema_of::<EditBatchArgs>,
            prepare: None,
        },
    ]
}
