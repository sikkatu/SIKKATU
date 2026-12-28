// SPDX-License-Identifier: AGPL-3.0-or-later
//! `roof.run {material?, spacing_mm?, wind_kpa?}` (PR 5.7): the timber or steel frame of the
//! pitched roof, its rafters, hips, purlins and posts with their sections, and what holds them
//! together (`sikkatu_solve::roof`).
//!
//! The arguments are what the user has said: of timber or of steel, how far apart, how strong
//! the wind of the place is. They stay in `design_settings.rafters`, so the next call keeps
//! them; what nobody has said the program takes by the country, and the answer says so
//! (`note`). The rest of the model stays as it is.
//!
//! Timber that is no more than usual gives way to steel where it does not hold the roof, and
//! the answer says that too.
//!
//! `runs/roof-<hash>/` gets `roof.json` ([`sikkatu_model::rafters`]), the sheets of the frame
//! `R-01_notes.dxf`, `R-02_whole.dxf` and so on ([`sikkatu_docs::rafters`]), and the schedule
//! `rafters.csv` to buy and cut by. The answer names them, the few numbers to say first
//! (`summary`) and what the check `rafters` says of the frame: it reckons it anew, another way.
//!
//! The roof stands on the concrete of the house: there has to be a frame (`struct.derive`), and
//! the snow of the place has to be known.

use std::fs;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_model::lang::{list_sep, num2};
use sikkatu_model::rafters::{
    roof_inputs_hash, PartKind, RafterKind, RoofFrame, RoofGiven, ROOF, ROOF_PREFIX,
};
use sikkatu_model::roof::Slope;
use sikkatu_model::{
    sha256_hex, to_canonical, Issue, Mm, Project, Real, Roof, RoofKind, Sha256Hex,
};
use sikkatu_norms::weights::{weights, G};
use sikkatu_norms::NormPackage;
use sikkatu_solve::roof::{frame, rules_now, usual, Fell, Given, Refused, WINGS_APART_MM};
use sikkatu_struct::{place_of, snow_of, snow_ways, Lies, Patch, SnowHere};
use sikkatu_verify::plan::{fill, levels_in_order};
use sikkatu_verify::{verify_in, Beside, Scope};

use crate::call::{reason_text, CallError};
use crate::journal::Effect;
use crate::ops::{op_failed, rules_error};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::runs::{internal, runs_in_order, write_run, RUNS};

const OP: &str = "roof.run";
/// The schedule beside `roof.json`.
pub const SCHEDULE: &str = "rafters.csv";
/// How far apart rafters may be, and the wind a country may have.
const SPACING_MM: (i64, i64) = (300, 1_500);
const WIND_KPA: (f64, f64) = (0.1, 2.5);

/// What the rafters are made of; `auto`: the program chooses again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RafterMaterial {
    Timber,
    Steel,
    Auto,
}

/// `roof.run {material?, spacing_mm?, wind_kpa?}`.
#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoofRunArgs {
    /// What the user wants the rafters made of: `timber` or `steel`; `auto` lets the program
    /// choose by the country again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<RafterMaterial>,
    /// How far apart the rafters are, mm, when the user has said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_mm: Option<i64>,
    /// The pressure of the wind the place reckons with, kPa, when the user has said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_kpa: Option<f64>,
}

impl Args for RoofRunArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let (lo, hi) = SPACING_MM;
        if self.spacing_mm.is_some_and(|v| !(lo..=hi).contains(&v)) {
            return Err(ArgsError::new("/spacing_mm", "arg-invalid"));
        }
        let (lo, hi) = WIND_KPA;
        if self.wind_kpa.is_some_and(|v| !(lo..=hi).contains(&v)) {
            return Err(ArgsError::new("/wind_kpa", "arg-invalid"));
        }
        Ok(())
    }
}

/// The pitched roof of the house, when there is one alone.
pub(crate) fn pitched(model: &Project) -> Option<&Roof> {
    let mut all = model.arch.roofs.iter().filter(|r| r.kind != RoofKind::Flat);
    let one = all.next()?;
    all.next().is_none().then_some(one)
}

/// What the frame of a roof would be chosen for now; `None` where the snow is not known.
fn given(model: &Project, r: &Roof) -> Option<Given> {
    let snow_kpa = match snow_of(model) {
        SnowHere::Said(s) => s.ground_kpa.0,
        SnowHere::None => 0.0,
        SnowHere::Unknown => return None,
    };
    let place = place_of(model);
    let (material, wind) = usual(place.code.as_deref());
    let said = model.design_settings.rafters.clone().unwrap_or_default();
    let laid = weights().roof(r.kind);
    // The rafters are weighed as they are chosen.
    let covering = laid.layers.iter().filter(|l| l.key != "rafters");
    let kg: f64 = covering.map(|l| l.kg_m2).sum();
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str())?;
    let snow = norms.snow_case();
    let repair = norms.load_cases().iter().find(|c| c.id == snow.id)?;
    Some(Given {
        material: said.material.unwrap_or(material),
        spacing_mm: said.spacing_mm.map(|v| v.0),
        place: RoofGiven {
            snow_kpa,
            wind_kpa: said.wind_kpa.map_or(wind, |v| v.0),
            hot: place.known && place.country.snow_free,
            tiles: laid.layers.iter().any(|l| l.key.contains("tile")),
        },
        covering_kpa: kg * G / 1000.0,
        snow: snow_on(model, r, norms, snow_kpa)?,
        repair_kpa: norms.roof_load().q_kpa,
        snow_gamma: snow.gamma_f,
        repair_gamma: repair.gamma_f,
        norms: norms.hash().clone(),
    })
}

/// The snow on each plane of `r` in every way it lies on the frame of the house under it
/// (`sikkatu_struct::snow_ways`). On a plane of several parts it gathers in a valley, from what
/// lies on it farther up.
fn snow_on(
    model: &Project,
    r: &Roof,
    norms: &dyn NormPackage,
    ground_kpa: f64,
) -> Option<Vec<Vec<Fell>>> {
    let at = model.arch.roofs.iter().position(|o| o.id == r.id)?;
    let fell = norms.snow_on_roof(ground_kpa, 0.0);
    let on_plane = |i: usize, on: &[Patch]| {
        let steep = Slope::of(&r.planes[i]).map_or(0.0, |s| s.degrees());
        match on {
            [_, _, ..] => Fell {
                kpa: fell,
                more: norms.snow_valley().at_line(steep),
            },
            _ => Fell {
                kpa: on.first().map_or(0.0, |q| q.kpa),
                more: 0.0,
            },
        }
    };
    let ways = snow_ways(model, norms, ground_kpa).ways;
    let of = |w: &Lies| {
        let planes = w.on[at].iter().enumerate();
        planes.map(|(i, on)| on_plane(i, on)).collect()
    };
    Some(ways.iter().map(of).collect())
}

/// A frame of a roof in `runs/`.
pub struct Framed {
    pub run: String,
    /// Whether it was made for the roof as it stands, by the numbers of now.
    pub fresh: bool,
    /// The hash of these numbers.
    pub rules: Option<Sha256Hex>,
    pub frame: RoofFrame,
}

fn read_frame(root: &Path, run: &str, model: &Project) -> Option<Framed> {
    let text = fs::read_to_string(root.join(RUNS).join(run).join(ROOF)).ok()?;
    let frame: RoofFrame = serde_json::from_str(&text).ok()?;
    let now = roof_inputs_hash(model).ok()?;
    let g = pitched(model).and_then(|r| given(model, r));
    let rules = g.as_ref().map(|g| rules_now(&g.norms));
    let wanted = frame.instead.unwrap_or(frame.material);
    let same = |g: &Given| g.material == wanted && g.place == frame.given;
    Some(Framed {
        run: run.to_string(),
        // One from before PR 5.4 does not say what it brings to the concrete.
        fresh: now == frame.made_for
            && rules.as_ref() == Some(&frame.rules)
            && g.as_ref().is_some_and(same)
            && !frame.brings.is_empty(),
        rules,
        frame,
    })
}

/// The frame of the roof the project has: the newest one made for the roof as it stands, else
/// the newest of all.
pub fn roof_of(root: &Path, model: &Project) -> Option<Framed> {
    let mut newest = None;
    for run in runs_in_order(root).ok()?.iter().rev() {
        if !run.starts_with(ROOF_PREFIX) {
            continue;
        }
        let Some(f) = read_frame(root, run, model) else {
            continue;
        };
        if f.fresh {
            return Some(f);
        }
        newest.get_or_insert(f);
    }
    newest
}

/// The frame of the roof when it is that of the roof as it stands: what goes out with the house.
pub(crate) fn as_it_stands(root: &Path, model: &Project) -> Option<RoofFrame> {
    roof_of(root, model).filter(|f| f.fresh).map(|f| f.frame)
}

/// The frame of a run by its name.
pub(crate) fn roof_in(root: &Path, run: &str, model: &Project) -> Option<Framed> {
    run.starts_with(ROOF_PREFIX)
        .then(|| read_frame(root, run, model))
        .flatten()
}

/// The sheets of a frame by their names, and its schedule after them.
pub(crate) fn papers(
    model: &Project,
    frame: &RoofFrame,
) -> Result<Vec<(String, Vec<u8>)>, CallError> {
    let mut all = sikkatu_docs::rafters::papers(model, frame).map_err(internal)?;
    let schedule = sikkatu_docs::rafters::csv(frame);
    all.push((SCHEDULE.into(), schedule.into_bytes()));
    Ok(all)
}

/// What the check `rafters` says of the frame.
fn findings(model: &Project, frame: &RoofFrame) -> Result<Vec<Issue>, CallError> {
    let beside = Beside {
        rafters: Some(frame),
        ..Beside::default()
    };
    let report =
        verify_in(model, Some(Scope::Design), beside).map_err(|e| rules_error(OP, model, e))?;
    Ok(report.issues)
}

/// The member or the joint nothing there is holds.
fn weak_part(e: &Refused, m: RafterKind) -> String {
    let words = sikkatu_docs::rafters::words();
    match e {
        Refused::Shape => String::new(),
        Refused::Weak(k) => words.part(*k, m),
        Refused::Joint(k) => words.joint(*k),
        Refused::Alike(_) => words.top_of_valley(),
    }
}

fn refused(e: &Refused, g: &Given) -> CallError {
    match e {
        Refused::Shape => op_failed(OP, "roof-shape", &[]),
        Refused::Alike(v) => {
            let vars = [("n", v), ("least", &WINGS_APART_MM)].map(|(k, v)| (k, v.to_string()));
            op_failed(OP, "roof-wings-alike", &vars)
        }
        _ => {
            let part = ("part", weak_part(e, g.material));
            match g.spacing_mm {
                Some(v) => {
                    let vars = [part, ("step", v.to_string())];
                    op_failed(OP, "roof-too-weak-fixed", &vars)
                }
                // Every distance from rafter to rafter there is has been tried.
                None => op_failed(OP, "roof-too-weak", &[part]),
            }
        }
    }
}

/// The frame of the pitched roof of a house as it stands, of what the user has said; and why
/// timber does not hold it, where nobody has asked for that and steel has taken its place.
pub(crate) fn worked_out(model: &Project) -> Result<(RoofFrame, Option<Refused>), CallError> {
    let Some(roof) = pitched(model) else {
        let flat = model.arch.roofs.iter().all(|r| r.kind == RoofKind::Flat);
        let why = if flat { "roof-flat" } else { "roof-shape" };
        return Err(op_failed(OP, why, &[]));
    };
    if model.structure.beams.is_empty() {
        return Err(op_failed(OP, "loads-no-frame", &[]));
    }
    let package = model.meta.norm_package.as_str();
    if sikkatu_norms::package(package).is_none() {
        let package = [("package", package.to_string())];
        return Err(op_failed(OP, "norm-package-unknown", &package));
    }
    let g = given(model, roof).ok_or_else(|| op_failed(OP, "loads-no-snow", &[]))?;
    let said = model.design_settings.rafters.as_ref();
    // Nobody has asked for timber: where it does not hold the roof, steel does.
    let usual = said.is_none_or(|s| s.material.is_none()) && g.material == RafterKind::Timber;
    match frame(model, roof, &g) {
        Ok(f) => Ok((f, None)),
        Err(e) if usual && e != Refused::Shape => {
            let steel = Given {
                material: RafterKind::Steel,
                ..g
            };
            let made = frame(model, roof, &steel).map_err(|e| refused(&e, &steel))?;
            let instead = Some(RafterKind::Timber);
            Ok((RoofFrame { instead, ..made }, Some(e)))
        }
        Err(e) => Err(refused(&e, &g)),
    }
}

/// The run of a frame.
pub(crate) struct Written {
    pub run: String,
    /// The sheets by their names, and the schedule after them.
    pub papers: Vec<(String, Vec<u8>)>,
}

/// Writes a frame into its run with its sheets and its schedule.
pub(crate) fn written(
    ctx: &OpCtx,
    model: &Project,
    made: &RoofFrame,
) -> Result<Written, CallError> {
    let text = to_canonical(made).map_err(internal)?;
    let run = format!(
        "{ROOF_PREFIX}{}",
        &sha256_hex(text.as_bytes()).as_str()[..12]
    );
    let papers = papers(model, made)?;
    if ctx.touches_files() {
        let mut files = vec![(ROOF, text.as_bytes())];
        files.extend(papers.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        write_run(ctx, &run, &files)?;
    }
    Ok(Written { run, papers })
}

/// `roof.run`.
fn roof_run(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: RoofRunArgs = typed(args)?;
    let mut said = model.design_settings.rafters.clone().unwrap_or_default();
    match a.material {
        Some(RafterMaterial::Timber) => said.material = Some(RafterKind::Timber),
        Some(RafterMaterial::Steel) => said.material = Some(RafterKind::Steel),
        Some(RafterMaterial::Auto) => said.material = None,
        None => {}
    }
    if let Some(v) = a.spacing_mm {
        said.spacing_mm = Some(Mm(v));
    }
    if let Some(v) = a.wind_kpa {
        said.wind_kpa = Some(Real(v));
    }
    model.design_settings.rafters = (said != Default::default()).then_some(said.clone());
    let (made, weak) = worked_out(model)?;
    let Written { run, papers } = written(ctx, model, &made)?;
    // What the program has taken by the country, for the user to say otherwise.
    let mut unsaid = Vec::new();
    match &weak {
        Some(e) => {
            let part = weak_part(e, RafterKind::Timber);
            unsaid.push(fill(&reason_text("roof-timber-weak"), &[("part", part)]));
        }
        None if said.material.is_none() => unsaid.push(reason_text("roof-material-unsaid")),
        None => {}
    }
    if said.wind_kpa.is_none() {
        unsaid.push(reason_text("roof-wind-unsaid"));
    }
    // The frame may bring the ridge higher than the user would have it.
    let floor = levels_in_order(model)
        .first()
        .map_or(0, |l| l.elevation_mm.0);
    let top = made.summary.top_mm - floor;
    let most = model.brief.roof.as_ref().and_then(|w| w.value.top_mm);
    if let Some(most) = most.filter(|m| top > m.0) {
        let m = |v: i64| num2(v as f64 / 1000.0);
        let vars = [("have", m(top)), ("want", m(most.0))];
        unsaid.push(fill(&reason_text("roof-higher"), &vars));
    }
    let heaviest = |k: PartKind| {
        let of = made.parts.iter().filter(|p| p.kind == k);
        of.map(|p| p.used).fold(0.0, f64::max)
    };
    let weak: Vec<&str> = made
        .parts
        .iter()
        .filter(|p| p.used >= heaviest(p.kind) && p.used > 0.0)
        .map(|p| p.mark.as_str())
        .collect();
    let sheets = papers.iter().map(|p| &p.0).filter(|n| *n != SCHEDULE);
    let sheets: Vec<String> = sheets.map(|n| format!("{RUNS}/{run}/{n}")).collect();
    let mut answer = json!({
        "run": run,
        "file": format!("{RUNS}/{run}/{ROOF}"),
        "sheets": sheets,
        "schedule": format!("{RUNS}/{run}/{SCHEDULE}"),
        "material": made.material,
        "instead": made.instead,
        "spacing_mm": made.spacing_mm,
        "given": made.given,
        "loads": made.loads,
        "summary": made.summary,
        "most_used": weak.join(list_sep()),
        "issues": findings(model, &made)?,
    });
    if made.instead.is_none() {
        answer.as_object_mut().map(|a| a.remove("instead"));
    }
    if !unsaid.is_empty() {
        answer["note"] = json!(unsaid.join(" "));
    }
    Ok(answer)
}

/// The operation that works out the frame of the roof.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 5,
        kind: Kind::Write(roof_run),
        args: parse_args::<RoofRunArgs>,
        schema: schema_of::<RoofRunArgs>,
        prepare: None,
    }]
}
