// SPDX-License-Identifier: AGPL-3.0-or-later
//! The runs of a project: what `plan.generate`, `plan.from_sketch`, `solve.run`, `design.run`
//! and `roof.run` leave beside the model in `runs/<run>/`, and the operations that read them
//! (PR 4.4).
//!
//! The name of a run is its kind and a hash of what it gave (`plan-...`, `solve-...`), so the
//! same answer given twice is one run. `made.json` in it names the journal line that made it
//! last: a hash does not say which of two runs is newer. It has the hash of every file the
//! program wrote there as well (PR 5.8): a file somebody has changed since is not read, as if it
//! were not there, for its numbers are of nobody's reckoning.
//!
//! * `runs.list`: every run, the newest first, with its kind and whether it was made for the
//!   house as it stands (`fresh`).
//! * `runs.get {run?, part?, ids?}`: a part of a run: of an analysis its `summary` (with the
//!   balance of the loads), `piles`, `columns`, `beams` or `slabs`, `modes`, how the house sways
//!   by itself (PR 6.1), or `second`, how the second calculation by another program compares with
//!   it (PR 4.5); of a plan its `candidates`; of a `design` (PR 5.2) its steel and its summary,
//!   or the bars of the columns, the beams, the slabs and the stairs of `ids`; its `rebar`
//!   (PR 5.3), what to buy and the positions, or the bars of the parts `ids` one set after
//!   another; its `cuts`, how the bars of the shops are cut into the positions; of a `roof`
//!   (PR 5.7) its summary with what it was reckoned for and its joints, or the members with the
//!   marks of `ids`. `ids` leaves the named elements. Without `run` it is the analysis, the
//!   design or the frame of the roof of the house as it stands, or the newest there is.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_model::cooling::LOADS_PREFIX;
use sikkatu_model::design::DESIGN_PREFIX;
use sikkatu_model::lang::{object, ByLang, TextFile};
use sikkatu_model::modal::{Modal, Mode, MODAL};
use sikkatu_model::rafters::ROOF_PREFIX;
use sikkatu_model::rebar::{BarSet, Cut, Position, Rebar};
use sikkatu_model::results::{scheme_hash, Results, Second, RESULTS, RUN_PREFIX};
use sikkatu_model::{sha256_hex, Project, Sha256Hex, SpcId};

use crate::call::{CallCode, CallError};
use crate::design::Designed;
use crate::journal::Effect;
use crate::ops::{op_failed, NoArgs};
use crate::plan::PlanMadeFrom;
use crate::registry::{parse_args, schema_of, typed, Args, EffectRule, Kind, LlmUse, OpCtx, OpDef};

/// The directory of the runs in a project.
pub const RUNS: &str = "runs";
/// The file of a run that names the journal line that made it.
pub const MADE_FILE: &str = "made.json";
/// What the name of a run of the planner begins with.
const PLAN_PREFIX: &str = "plan-";

pub(crate) fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// Writes a file of a run through a temporary one.
pub fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), CallError> {
    let tmp = dir.join(format!("{name}.tmp"));
    let mut f = fs::File::create(&tmp).map_err(internal)?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(internal)?;
    fs::rename(&tmp, dir.join(name)).map_err(internal)
}

/// Writes the files of a run, and then `made.json`.
pub fn write_run(ctx: &OpCtx, run: &str, files: &[(&str, &[u8])]) -> Result<(), CallError> {
    let dir = ctx.root.join(RUNS).join(run);
    fs::create_dir_all(&dir).map_err(internal)?;
    // What an earlier line has put there besides stays as it was.
    let mut hashes = hashes_of(&dir);
    hashes.extend(files.iter().map(|(n, b)| (n.to_string(), sha256_hex(b))));
    let made = json!({"seq": ctx.seq, "files": hashes}).to_string();
    for (name, bytes) in files.iter().chain(&[(MADE_FILE, made.as_bytes())]) {
        write_file(&dir, name, bytes)?;
    }
    Ok(())
}

/// The hashes of the files of a run, by their names; none of a run of an earlier version.
fn hashes_of(dir: &Path) -> BTreeMap<String, Sha256Hex> {
    let made = fs::read_to_string(dir.join(MADE_FILE)).ok();
    let made = made.and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let files = made.map(|m| m["files"].clone()).unwrap_or_default();
    serde_json::from_value(files).unwrap_or_default()
}

/// A file of a run as the program wrote it; none when it has been changed since. The runs of an
/// earlier version do not tell.
pub fn read_run(root: &Path, run: &str, name: &str) -> Option<String> {
    let dir = root.join(RUNS).join(run);
    let text = fs::read_to_string(dir.join(name)).ok()?;
    let hashes = hashes_of(&dir);
    let same = hashes
        .get(name)
        .is_none_or(|h| *h == sha256_hex(text.as_bytes()));
    same.then_some(text)
}

/// The runs of `runs/`, oldest first: by the line that made them (a run of an earlier
/// version, without `made.json`, counts as made before every other), then by name.
pub fn runs_in_order(root: &Path) -> Result<Vec<String>, CallError> {
    let entries = match fs::read_dir(root.join(RUNS)) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(internal(e)),
    };
    let mut runs: Vec<(u64, String)> = Vec::new();
    for e in entries {
        let e = e.map_err(internal)?;
        if !e.path().is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let seq = fs::read_to_string(e.path().join(MADE_FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v["seq"].as_u64())
            .unwrap_or(0);
        runs.push((seq, name));
    }
    runs.sort();
    Ok(runs.into_iter().map(|(_, n)| n).collect())
}

/// An analysis in `runs/`.
pub struct Analysed {
    pub run: String,
    /// Whether it was made for the frame and the loads as they stand.
    pub fresh: bool,
    pub results: Results,
    /// How the house sways by itself (PR 6.1): none in a run of an earlier version.
    pub modal: Option<Modal>,
    /// What another program found for the same house (PR 4.5), where there was one.
    pub second: Option<Second>,
}

/// `modal.json` of a run, if it is the one its results were written with.
fn modal_of(dir: &Path, results: &Results) -> Option<Modal> {
    let text = fs::read_to_string(dir.join(MODAL)).ok()?;
    let own = results.modal_sha256.as_ref() == Some(&sha256_hex(text.as_bytes()));
    serde_json::from_str(&text).ok().filter(|_| own)
}

fn read_analysis(root: &Path, run: &str, model: &Project) -> Option<Analysed> {
    let dir = root.join(RUNS).join(run);
    let text = read_run(root, run, RESULTS)?;
    let results: Results = serde_json::from_str(&text).ok()?;
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str())?;
    let now = scheme_hash(model, norms.hash()).ok()?;
    Some(Analysed {
        run: run.to_string(),
        fresh: now == results.scheme_hash,
        modal: modal_of(&dir, &results),
        results,
        second: crate::second::read(root, run),
    })
}

/// The analysis the project has: the newest one made for the house as it stands (an older
/// model may have come back), else the newest of all.
pub fn analysis_of(root: &Path, model: &Project) -> Option<Analysed> {
    let mut newest = None;
    for run in runs_in_order(root).ok()?.iter().rev() {
        if !run.starts_with(RUN_PREFIX) {
            continue;
        }
        let Some(a) = read_analysis(root, run, model) else {
            continue;
        };
        if a.fresh {
            return Some(a);
        }
        newest.get_or_insert(a);
    }
    newest
}

fn candidates(root: &Path, run: &str) -> Option<Value> {
    let text = read_run(root, run, "candidates.json")?;
    serde_json::from_str(&text).ok()
}

/// `runs.list`.
fn runs_list(model: &Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let now = PlanMadeFrom::of(model)?;
    let mut out = Vec::new();
    for run in runs_in_order(ctx.root)?.into_iter().rev() {
        let (kind, fresh) = if let Some(a) = read_analysis(ctx.root, &run, model) {
            ("solve", a.fresh)
        } else if let Some(d) = crate::design::design_in(ctx.root, &run, model) {
            ("design", d.fresh)
        } else if let Some(f) = crate::rafters::roof_in(ctx.root, &run, model) {
            ("roof", f.fresh)
        } else if let Some(c) = crate::cooling::loads_in(ctx.root, &run, model) {
            ("cooling", c.fresh())
        } else if let Some(c) = crate::vrf::choice_in(ctx.root, &run, model) {
            ("vrf", c.fresh)
        } else if let Some(file) = candidates(ctx.root, &run) {
            ("plan", now.fits(&file))
        } else {
            continue;
        };
        out.push(json!({"run": run, "kind": kind, "fresh": fresh}));
    }
    Ok(json!({ "runs": out }))
}

/// What `runs.get` gives of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RunPart {
    #[default]
    Summary,
    Piles,
    Columns,
    Beams,
    Slabs,
    Modes,
    Second,
    Design,
    Rebar,
    Cuts,
    Iterations,
    Roof,
    Cooling,
    Vrf,
    Candidates,
}

/// `runs.get {run?, part?, ids?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunsGetArgs {
    /// A run of `runs.list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default)]
    pub part: RunPart,
    /// The elements asked for (`pil-3`, `bem-12`, a room `spc-3`), the marks of a roof (`RA1`) or
    /// the variants (`c1`); all when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<String>>,
}

impl Args for RunsGetArgs {}

/// The rows of a list whose id is asked for.
fn rows(all: Value, ids: &Option<Vec<String>>) -> Vec<Value> {
    let wanted = |v: &Value| match ids {
        None => true,
        Some(ids) => ids.iter().any(|id| v["id"] == id.as_str()),
    };
    let list = all.as_array().cloned().unwrap_or_default();
    list.into_iter().filter(wanted).collect()
}

/// The letters before the marks of the parts of a house, as drawings have them where the user
/// is (`marks` of `data/texts_<lang>.json`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Letters {
    column: String,
    beam: String,
    grade_beam: String,
    slab: String,
    raft: String,
    stair: String,
    cap: String,
    pile: String,
    parapet: String,
    ground: String,
}

fn letters() -> &'static Letters {
    static L: ByLang<Letters> = ByLang::new();
    object(TextFile::Texts, "marks", &L)
}

/// Rows of a design, each with its mark in letters and a number (`name`).
fn named<T: Serialize>(
    rows: impl IntoIterator<Item = T>,
    letter: impl Fn(&Value) -> &'static str,
) -> serde_json::Result<Value> {
    let one = |row: T| -> serde_json::Result<Value> {
        let mut v = serde_json::to_value(row)?;
        let name = format!("{}{}", letter(&v), v["mark"]);
        if let Some(o) = v.as_object_mut() {
            o.remove("mark");
            o.insert("name".to_string(), name.into());
        }
        Ok(v)
    };
    rows.into_iter().map(one).collect()
}

/// The bars of a design: of the columns, the lines of beams, the slabs, the flights, the parapets of
/// terraces and the caps asked for, the net of the floor on the ground with its storey, and how the
/// piles asked for stand; or the steel and the summary alone.
fn bars_of(model: &Project, d: &Designed, ids: &Option<Vec<String>>) -> serde_json::Result<Value> {
    let mut out = json!({"run": d.run, "fresh": d.fresh});
    let Some(ids) = ids else {
        out["steel"] = serde_json::to_value(&d.design.steel)?;
        out["summary"] = serde_json::to_value(&d.design.summary)?;
        return Ok(out);
    };
    let asked = |id: &str| ids.iter().any(|i| i == id);
    let l = letters();
    let columns = d.design.columns.iter().filter(|c| asked(c.id.as_str()));
    out["columns"] = named(columns, |_| &l.column)?;
    let lines = d.design.lines.iter();
    let lines = lines.filter(|l| l.spans.iter().any(|s| asked(&s.id)));
    let grade = |v: &Value| {
        let id = v["spans"][0]["id"].as_str();
        id.is_some_and(|id| id.starts_with("ftg"))
    };
    out["lines"] = named(lines, |v| if grade(v) { &l.grade_beam } else { &l.beam })?;
    let slabs = d.design.slab_rows().into_iter().filter(|s| asked(s.id));
    out["slabs"] = named(slabs, |v| match v["raft"] == true {
        true => &l.raft,
        false => &l.slab,
    })?;
    let flights = d.design.flights.iter().filter(|f| asked(f.id.as_str()));
    out["flights"] = named(flights, |_| &l.stair)?;
    let parapets = d.design.parapets.iter().filter(|w| asked(w.id.as_str()));
    out["parapets"] = named(parapets, |_| &l.parapet)?;
    let caps = d.design.caps.iter().filter(|c| asked(c.id.as_str()));
    out["caps"] = named(caps, |_| &l.cap)?;
    let piles = d.design.piles.iter().filter(|q| asked(q.id.as_str()));
    out["piles"] = named(piles, |_| &l.pile)?;
    let low = model.levels.iter().min_by_key(|l| l.elevation_mm.0);
    let low = low.is_some_and(|l| asked(l.id.as_str()));
    if let Some(g) = d.design.ground.as_ref().filter(|_| low) {
        // There is one of these in a house.
        out["ground"] = serde_json::to_value(g)?;
        out["ground"]["name"] = json!(format!("{}1", l.ground));
    }
    Ok(out)
}

/// Every bar of a design: its positions, or the sets of the parts asked for with theirs.
fn every_bar(d: &Designed, r: &Rebar, ids: &Option<Vec<String>>) -> Value {
    let position = |p: &Position| {
        let mut v = json!({
            "pos": p.pos,
            "d_mm": p.d_mm,
            "shape": p.shape,
            "sides_mm": p.sides_mm,
            "length_mm": p.length_mm,
            "n": p.n,
        });
        if p.ties {
            v["ties"] = json!(true);
        }
        if let Some(m) = p.mandrel_mm {
            v["mandrel_mm"] = json!(m);
        }
        v
    };
    let mut out = json!({"run": d.run, "fresh": d.fresh});
    let Some(ids) = ids else {
        out["summary"] = json!(r.summary);
        out["positions"] = r.positions.iter().map(position).collect();
        return out;
    };
    let of = |s: &&BarSet| ids.iter().any(|i| i == s.part());
    let sets: Vec<&BarSet> = r.sets.iter().filter(of).collect();
    let asked: BTreeSet<u32> = sets.iter().map(|s| s.pos).collect();
    let set = |s: &&BarSet| {
        json!({
            "id": s.id,
            "pos": s.pos,
            "role": s.role,
            "n": s.places_mm.len(),
        })
    };
    out["sets"] = sets.iter().map(set).collect();
    let positions = asked.into_iter().filter_map(|p| r.position(p));
    out["positions"] = positions.map(position).collect();
    out
}

/// How the bars of the shops are cut for a design: each piece as its position and how many.
fn cuts(d: &Designed, r: &Rebar) -> Value {
    let cut = |c: &Cut| {
        let pieces: Vec<[u32; 2]> = c.pieces.iter().map(|p| [p.pos, p.n]).collect();
        json!({
            "d_mm": c.d_mm,
            "stock_mm": c.stock_mm,
            "n": c.n,
            "pieces": pieces,
            "left_mm": c.left_mm,
        })
    };
    let all: Value = r.cuts.iter().map(cut).collect();
    json!({"run": d.run, "fresh": d.fresh, "cuts": all})
}

/// The frame of a roof: the members with the marks asked for, or its summary, what it was
/// reckoned for and its joints.
fn rafters_of(f: &crate::rafters::Framed, ids: &Option<Vec<String>>) -> serde_json::Result<Value> {
    let mut out = json!({"run": f.run, "fresh": f.fresh});
    let Some(ids) = ids else {
        let r = &f.frame;
        out["material"] = serde_json::to_value(r.material)?;
        if let Some(weak) = r.instead {
            out["instead"] = serde_json::to_value(weak)?;
        }
        out["spacing_mm"] = json!(r.spacing_mm);
        out["given"] = serde_json::to_value(r.given)?;
        out["loads"] = serde_json::to_value(r.loads)?;
        out["summary"] = serde_json::to_value(&r.summary)?;
        out["joints"] = serde_json::to_value(&r.joints)?;
        return Ok(out);
    };
    let parts = f.frame.parts.iter();
    let asked = parts.filter(|p| ids.contains(&p.mark));
    out["parts"] = serde_json::to_value(asked.collect::<Vec<_>>())?;
    Ok(out)
}

/// The cooling loads of a house: of the rooms asked for all, or of the whole house what is not
/// of a room.
fn cooling_of(c: &crate::cooling::Cooled, ids: &Option<Vec<String>>) -> serde_json::Result<Value> {
    let mut all = serde_json::to_value(&c.loads)?;
    let mut out = json!({"run": c.run, "fresh": c.fresh()});
    let Some(ids) = ids else {
        if let (Some(from), Some(to)) = (all.as_object_mut(), out.as_object_mut()) {
            from.remove("rooms");
            from.remove("made_from");
            to.append(from);
        }
        return Ok(out);
    };
    let of = |id: &SpcId| ids.iter().any(|i| i == id.as_str());
    let rooms = c.loads.rooms.iter().filter(|r| of(&r.id));
    out["rooms"] = serde_json::to_value(rooms.collect::<Vec<_>>())?;
    let windows = c.loads.windows.iter().filter(|w| of(&w.room));
    out["windows"] = serde_json::to_value(windows.collect::<Vec<_>>())?;
    Ok(out)
}

/// The turns of `design.iterate` in a run, or in the newest one that has them, and whether the
/// house is still the one they came to.
fn turns_of(
    model: &Project,
    run: &Option<String>,
    root: &Path,
) -> Result<Option<Value>, CallError> {
    let of = |run: &String| {
        let text = read_run(root, run, crate::iterate::ITERATIONS)?;
        let table: Value = serde_json::from_str(&text).ok()?;
        let bars = crate::design::design_in(root, run, model).map(|d| d.fresh);
        let fresh = bars.or_else(|| read_analysis(root, run, model).map(|a| a.fresh));
        Some(json!({
            "run": run,
            "fresh": fresh == Some(true),
            "reason": table["reason"],
            "turns": table["turns"],
        }))
    };
    Ok(match run {
        Some(run) => of(run),
        None => runs_in_order(root)?.iter().rev().find_map(of),
    })
}

/// The modes for one who reads them: without the numbers only a program needs.
fn modes_of(m: &Modal) -> Value {
    let mode = |m: &Mode| {
        json!({
            "n": m.n,
            "period_s": m.period_s,
            "f_hz": m.f_hz,
            "mass_pct": m.eff_mass_pct,
            "twist_pct": m.twist_pct,
        })
    };
    m.modes.iter().map(mode).collect()
}

/// `runs.get`.
fn runs_get(model: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: RunsGetArgs = typed(args)?;
    let op = "runs.get";
    if a.part == RunPart::Candidates {
        let runs = runs_in_order(ctx.root)?;
        let newest = || {
            runs.iter()
                .rev()
                .find(|r| r.starts_with(PLAN_PREFIX))
                .cloned()
        };
        let run = a.run.clone().or_else(newest);
        let found = run.and_then(|r| Some((candidates(ctx.root, &r)?, r)));
        let Some((file, run)) = found else {
            return Err(op_failed(op, "runs-no-plan", &[]));
        };
        let short = |c: &Value| {
            json!({
                "id": c["id"],
                "score": c["score"],
                "issues": c["issues"],
                "explain": c["explain"],
            })
        };
        let all = file["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .map(short);
        return Ok(json!({
            "run": run,
            "fresh": PlanMadeFrom::of(model)?.fits(&file),
            "candidates": rows(all.collect::<Vec<Value>>().into(), &a.ids),
        }));
    }
    if a.part == RunPart::Iterations {
        let turns = turns_of(model, &a.run, ctx.root)?;
        return turns.ok_or_else(|| op_failed(op, "runs-no-iterations", &[]));
    }
    let of_roof = |r: &String| r.starts_with(ROOF_PREFIX);
    if a.part == RunPart::Roof || a.run.as_ref().is_some_and(of_roof) {
        let found = match &a.run {
            Some(run) => crate::rafters::roof_in(ctx.root, run, model),
            None => crate::rafters::roof_of(ctx.root, model),
        };
        let found = found.ok_or_else(|| op_failed(op, "runs-no-roof", &[]))?;
        return rafters_of(&found, &a.ids).map_err(internal);
    }
    let of_vrf = |r: &String| crate::vrf::choice_in(ctx.root, r, model).is_some();
    if a.part == RunPart::Vrf || a.run.as_ref().is_some_and(of_vrf) {
        let found = match &a.run {
            Some(run) => crate::vrf::choice_in(ctx.root, run, model),
            None => crate::vrf::choice_of(ctx.root, model),
        };
        let found = found.ok_or_else(|| op_failed(op, "runs-no-vrf", &[]))?;
        let mut out = crate::vrf::in_words(model, &found.choice).map_err(internal)?;
        out["run"] = json!(found.run);
        out["fresh"] = json!(found.fresh);
        out["candidates"] = rows(out["candidates"].take(), &a.ids).into();
        return Ok(out);
    }
    let of_cooling = |r: &String| r.starts_with(LOADS_PREFIX);
    if a.part == RunPart::Cooling || a.run.as_ref().is_some_and(of_cooling) {
        let found = match &a.run {
            Some(run) => crate::cooling::loads_in(ctx.root, run, model),
            None => crate::cooling::loads_of(ctx.root, model),
        };
        let found = found.ok_or_else(|| op_failed(op, "runs-no-cooling", &[]))?;
        return cooling_of(&found, &a.ids).map_err(internal);
    }
    let of_design = |r: &String| r.starts_with(DESIGN_PREFIX);
    let bars = matches!(a.part, RunPart::Rebar | RunPart::Cuts);
    if bars || a.part == RunPart::Design || a.run.as_ref().is_some_and(of_design) {
        let found = match &a.run {
            Some(run) => crate::design::design_in(ctx.root, run, model),
            None => crate::design::design_of(ctx.root, model),
        };
        let none = || op_failed(op, "runs-no-design", &[]);
        let found = found.ok_or_else(none)?;
        if bars {
            let r = crate::design::rebar_of(ctx.root, &found.run).ok_or_else(none)?;
            return Ok(match a.part {
                RunPart::Cuts => cuts(&found, &r),
                _ => every_bar(&found, &r, &a.ids),
            });
        }
        return bars_of(model, &found, &a.ids).map_err(internal);
    }
    let found = match &a.run {
        Some(run) => read_analysis(ctx.root, run, model),
        None => analysis_of(ctx.root, model),
    };
    let Some(found) = found else {
        return Err(op_failed(op, "runs-no-analysis", &[]));
    };
    let r = &found.results;
    let list = |v: &dyn Fn() -> Result<Value, serde_json::Error>| -> Result<Value, CallError> {
        Ok(rows(v().map_err(internal)?, &a.ids).into())
    };
    let (key, value) = match a.part {
        RunPart::Piles => ("piles", list(&|| serde_json::to_value(&r.piles))?),
        RunPart::Columns => ("columns", list(&|| serde_json::to_value(&r.columns))?),
        RunPart::Beams => ("beams", list(&|| serde_json::to_value(&r.beams))?),
        RunPart::Slabs => ("slabs", list(&|| serde_json::to_value(&r.slabs))?),
        RunPart::Modes => ("modes", found.modal.as_ref().map(modes_of).into()),
        RunPart::Second => (
            "second",
            serde_json::to_value(&found.second).map_err(internal)?,
        ),
        RunPart::Summary
        | RunPart::Design
        | RunPart::Rebar
        | RunPart::Cuts
        | RunPart::Iterations
        | RunPart::Roof
        | RunPart::Cooling
        | RunPart::Vrf
        | RunPart::Candidates => (
            "summary",
            serde_json::to_value(&r.summary).map_err(internal)?,
        ),
    };
    let mut out = json!({"run": found.run, "fresh": found.fresh});
    out[key] = value;
    if let (RunPart::Modes, Some(m)) = (a.part, &found.modal) {
        for (key, v) in [
            ("moved_pct", serde_json::to_value(&m.moved_pct)),
            ("need_pct", serde_json::to_value(m.need_pct)),
            ("total_mass_t", serde_json::to_value(m.total_mass_t)),
            ("levels", serde_json::to_value(&m.levels)),
        ] {
            out[key] = v.map_err(internal)?;
        }
    }
    if a.part == RunPart::Summary {
        out["balance"] = serde_json::to_value(&r.balance).map_err(internal)?;
        out["scheme"] = serde_json::to_value(&r.scheme).map_err(internal)?;
        out["second"] = crate::second::said(found.second.as_ref());
    }
    Ok(out)
}

/// The operations that read the runs.
pub fn ops() -> Vec<OpDef> {
    let read = |name, run, args, schema| OpDef {
        name,
        effect: EffectRule::Fixed(Effect::Read),
        llm: LlmUse::None,
        agent: true,
        phase: 4,
        kind: Kind::Read(run),
        args,
        schema,
        prepare: None,
    };
    vec![
        read(
            "runs.list",
            runs_list,
            parse_args::<NoArgs>,
            schema_of::<NoArgs>,
        ),
        read(
            "runs.get",
            runs_get,
            parse_args::<RunsGetArgs>,
            schema_of::<RunsGetArgs>,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use sikkatu_model::lang::{with, Lang};

    use super::letters;

    /// A mark names one part of the house: in no language two sorts of parts have the same
    /// letters.
    #[test]
    fn every_sort_of_part_has_its_own_letters() {
        for lang in Lang::ALL {
            let l = with(lang, letters);
            let of = [
                &l.column,
                &l.beam,
                &l.grade_beam,
                &l.slab,
                &l.raft,
                &l.stair,
                &l.cap,
                &l.pile,
                &l.parapet,
                &l.ground,
            ];
            for (i, a) in of.iter().enumerate() {
                assert!(!a.is_empty() && !of[..i].contains(a), "{} {a}", lang.tag());
            }
        }
    }
}
