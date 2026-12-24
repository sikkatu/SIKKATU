// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plot as the user has it (PR 4.8): `site.import` takes a contour from a file of a map or
//! of a registry (GeoJSON, KML, KMZ), `site.corners` the table of a paper, its corners or
//! its sides. The work is `sikkatu_brief::plot`'s; here are the arguments, the file and the
//! answer.
//!
//! Either writes `site.boundary`, `site.north_angle_deg` and, when the place on the map is
//! known, `site.utm_origin`; the boreholes whose coordinates are known go where they are.
//! With `only_place` the shape of the plot stays as a paper, a sketch or the user's words
//! gave it, and the contour says only where it lies. Rooms drawn in the plot of a sketch
//! would lose their place with another contour, so there it is the only way.
//!
//! The answer has the area, the sides with their lengths and the quarters they look to, and
//! what is to be told to the user (`notes`); no coordinate, so it may go to a language model.
//! The plot is drawn back into `inputs/plot.readback.dxf`, with the layers of a sketch:
//! rooms drawn into it are a sketch on that plot.

use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::plot::file::{gap_m, pick, read, MadeOf};
use sikkatu_brief::plot::paper::{check_area, of_corners, of_sides, zone, Corner, Course, Unit};
use sikkatu_brief::plot::{
    about, area_fits, area_m2, take_map, take_paper, AreaFits, PlotError, Take, Taken,
};
use sikkatu_brief::site::QUOTE_MAX;
use sikkatu_brief::sketch::{self, Item};
use sikkatu_brief::{defaults_of, missing};
use sikkatu_model::{sha256_hex, Project, Sha256Hex, Site, Source};
use sikkatu_struct::{place_of, FoundBy};

use crate::call::{reason_text, CallCode, CallError};
use crate::inputs::{file_name, input_path, load, put_blob, read_input, write_file};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::staging::adopt;

/// The largest file of a map, bytes.
pub const PLOT_MAX: u64 = 20 * 1024 * 1024;
/// The most corners or sides of a paper.
pub const ROWS_MAX: usize = 500;
/// The plot drawn back, for the user to look at and to draw rooms into.
pub const READBACK_FILE: &str = "inputs/plot.readback.dxf";
/// The largest area a paper may name, m²: a side of a plot is 2 km at most.
const AREA_MAX_M2: f64 = 4e6;
/// Farther than any grid reaches, in any unit.
const FAR: f64 = 1e8;
/// How far off the area of its papers a contour drawn on a map may be: that is a hand; beyond
/// the second it is another plot, a share of the area.
const TRACED: (f64, f64) = (0.03, 0.15);

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// `site.import {file?, blob?, pick?, area_m2?, only_place?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SiteImportArgs {
    /// The file inside `inputs/` of the project (`inputs/plot.kml`): GeoJSON, KML or KMZ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The file as a blob: of `inputs/blobs/`, or sent to the server before the call
    /// (`POST /blobs`). Sikkatu names the blob of `file` itself before the call is
    /// journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
    /// Which contour of the file is the plot, when there are several: its name or its
    /// number, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<String>,
    /// The area of the plot by its papers, square metres, when the user has said it: the
    /// contour is checked against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_m2: Option<f64>,
    /// `true`: only where the plot is and where north is are taken; its shape stays as its
    /// paper, a sketch or the words of the user gave it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_place: bool,
}

fn area_ok(area_m2: Option<f64>) -> Result<(), ArgsError> {
    match area_m2 {
        Some(a) if !(a > 0.0 && a <= AREA_MAX_M2) => Err(ArgsError::new("/area_m2", "arg-range")),
        _ => Ok(()),
    }
}

impl Args for SiteImportArgs {
    fn check(&self) -> Result<(), ArgsError> {
        match (&self.file, &self.blob) {
            (None, None) => return Err(ArgsError::new("/file", "arg-missing")),
            (Some(f), _) => {
                input_path(f)?;
            }
            _ => {}
        }
        if self.pick.as_ref().is_some_and(|p| p.chars().count() > 200) {
            return Err(ArgsError::new("/pick", "arg-too-long"));
        }
        area_ok(self.area_m2)
    }
}

/// `site.corners {corners? | sides?, unit?, zone?, area_m2?, quote}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SiteCornersArgs {
    /// The corners in the order of the paper, each by its coordinates; or `sides`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<Vec<Corner>>,
    /// The sides one after another, each by its bearing and its length; or `corners`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sides: Option<Vec<Course>>,
    /// What the paper measures in: `m`, `ft` (feet) or `wah` (2 m).
    #[serde(default, skip_serializing_if = "is_metres")]
    pub unit: Unit,
    /// The zone of UTM with its hemisphere (`47N`, `18S`), only when the paper says that its
    /// coordinates are UTM of WGS 84 or of a datum of today (ITRF, SIRGAS, NAD 83, ETRS 89).
    /// Left out for any other grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// The area the paper gives, square metres: it shows a digit that was misread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_m2: Option<f64>,
    /// The words of the user or the heading of the paper the table was taken from.
    pub quote: String,
}

fn is_metres(u: &Unit) -> bool {
    *u == Unit::M
}

impl Args for SiteCornersArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let q = self.quote.trim();
        if q.is_empty() {
            return Err(ArgsError::new("/quote", "arg-missing"));
        }
        if q.chars().count() > QUOTE_MAX {
            return Err(ArgsError::new("/quote", "arg-too-long"));
        }
        let rows = |n: usize, path: &str| match n {
            0..=2 => Err(ArgsError::new(path, "site-boundary-invalid")),
            n if n > ROWS_MAX => Err(ArgsError::new(path, "arg-too-long")),
            _ => Ok(()),
        };
        match (&self.corners, &self.sides) {
            (Some(c), None) => {
                rows(c.len(), "/corners")?;
                let far = |v: f64| !(v.is_finite() && v.abs() <= FAR);
                if let Some(i) = c.iter().position(|c| far(c.n) || far(c.e)) {
                    return Err(ArgsError::new(&format!("/corners/{i}"), "arg-range"));
                }
            }
            (None, Some(s)) => {
                rows(s.len(), "/sides")?;
                if let Some(i) = s.iter().position(|s| !(s.length > 0.0 && s.length <= FAR)) {
                    return Err(ArgsError::new(&format!("/sides/{i}/length"), "arg-range"));
                }
                if self.zone.is_some() {
                    return Err(ArgsError::new("/zone", "arg-unknown"));
                }
            }
            _ => return Err(ArgsError::new("/corners", "plot-one-table")),
        }
        area_ok(self.area_m2)
    }
}

/// The bytes of `file` become a blob named in the arguments.
fn prepare_import(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: SiteImportArgs = typed(args)?;
    match (&a.blob, &a.file) {
        (Some(sha), _) => adopt("site.import", root, sha, PLOT_MAX)?,
        (None, Some(f)) => {
            let bytes = read_input("site.import", root, f, PLOT_MAX)?;
            a.blob = Some(put_blob(root, &bytes)?);
        }
        (None, None) => {}
    }
    serde_json::to_value(a).map_err(internal)
}

fn refused(op: &str) -> impl Fn(PlotError) -> CallError + '_ {
    move |e| op_failed(op, e.reason, &e.vars)
}

/// Rooms were drawn in the plot of a sketch: another contour would take the ground from
/// under them.
fn drawn_on(model: &Project) -> bool {
    let drawn = |s: &Source| matches!(s, Source::Sketch { .. });
    let plot = model.site.boundary.as_ref();
    let rooms = &model.brief.program;
    plot.is_some_and(|b| drawn(&b.source))
        && rooms
            .iter()
            .any(|r| drawn(&r.area_m2.source) || r.contour.is_some())
}

/// The plot as a sketch of its own: the contour and an arrow to the north.
fn draw_back(model: &Project, op: &str, ctx: &OpCtx) -> Result<Option<&'static str>, CallError> {
    let Some(b) = &model.site.boundary else {
        return Ok(None);
    };
    let item = |layer: &str, points: Vec<[f64; 2]>| Item {
        layer: layer.to_string(),
        points,
        text: None,
        kind: None,
    };
    let at = |v: i64| v as f64;
    let contour = b.value.iter().map(|q| [at(q.0 .0), at(q.1 .0)]);
    let mut items = vec![item("SKT_PLOT", contour.collect())];
    if let Some(n) = &model.site.north_angle_deg {
        // Three metres long, two metres to the right of the plot.
        const LONG_MM: f64 = 3000.0;
        let x = b.value.iter().map(|q| q.0 .0).max().unwrap_or(0);
        let from = [at(x) + 2.0 * LONG_MM, LONG_MM];
        let (dx, dy) = sikkatu_geom::from_north(n.value.0);
        let to = [from[0] + LONG_MM * dx, from[1] + LONG_MM * dy];
        items.push(item("SKT_NORTH", vec![from, to]));
    }
    let bytes = sketch::add(None, &items)
        .map_err(|e| op_failed(op, "sketch-file-invalid", &[("detail", e.0)]))?;
    if ctx.touches_files() {
        write_file(ctx.root, READBACK_FILE, &bytes)?;
    }
    Ok(Some(READBACK_FILE))
}

/// The part of the answer both operations have.
fn answer(
    model: &mut Project,
    before: &Project,
    op: &str,
    ctx: &OpCtx,
    taken: &Taken,
    mut notes: Vec<String>,
) -> Result<Value, CallError> {
    let mut facts = Vec::new();
    for (name, changed) in [
        ("site.boundary", model.site.boundary != before.site.boundary),
        (
            "site.north_angle_deg",
            model.site.north_angle_deg != before.site.north_angle_deg,
        ),
        (
            "site.utm_origin",
            model.site.utm_origin != before.site.utm_origin,
        ),
    ] {
        if changed {
            facts.push(name);
        }
    }
    let assumptions = defaults_of(model);
    let mut out = json!({
        "plot": about(&model.site),
        "facts_added": facts,
        "assumptions": assumptions,
        "questions": missing(model).questions,
    });
    if taken.dropped > 0 {
        out["corners_dropped"] = json!(taken.dropped);
    }
    let was = area_m2(&before.site);
    if was > 0.0 && (was - area_m2(&model.site)).abs() > 0.05 {
        out["was"] = json!({"area_m2": (was * 10.0).round() / 10.0});
    }
    let place = place_of(model);
    if let (FoundBy::Coordinates, Some(code)) = (place.by, &place.code) {
        out["country"] = json!(code);
    }
    if taken.holes_moved > 0 {
        out["boreholes_moved"] = json!(taken.holes_moved);
    }
    if taken.holes_left > 0 {
        let n = taken.holes_left.to_string();
        notes.push(reason_text("plot-holes-left").replace("{n}", &n));
    }
    if let Some(file) = draw_back(model, op, ctx)? {
        out["drawing"] = json!(file);
    }
    if !notes.is_empty() {
        out["notes"] = json!(notes);
    }
    Ok(out)
}

/// `site.import`.
fn site_import(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let op = "site.import";
    let a: SiteImportArgs = typed(args)?;
    let bytes = load(op, ctx, a.file.as_deref(), a.blob.as_ref(), PLOT_MAX)?;
    let file = file_name(a.file.as_deref(), a.blob.as_ref());
    let (format, all) = read(&bytes).map_err(refused(op))?;
    let of = all.len();
    let c = pick(all, a.pick.as_deref()).map_err(refused(op))?;
    if !a.only_place && drawn_on(model) {
        return Err(op_failed(op, "plot-over-sketch", &[]));
    }
    let before = model.clone();
    let take = if a.only_place {
        Take::Place
    } else {
        Take::Shape
    };
    let source = Source::File {
        file: file.clone(),
        pointer: c.pointer.clone(),
    };
    let taken = take_map(model, &c.ring, take, source).map_err(refused(op))?;
    let mut notes = Vec::new();
    if let Some(said) = a.area_m2 {
        let got = area_m2(&model.site);
        let fill = |text: String| {
            let tenth = |v: f64| sikkatu_model::lang::num(v);
            text.replace("{got}", &tenth(got))
                .replace("{said}", &tenth(said))
        };
        match area_fits(got, said, TRACED.0, TRACED.1) {
            AreaFits::Yes => {}
            AreaFits::Nearly => notes.push(fill(reason_text("plot-area-traced"))),
            AreaFits::No => {
                let vars = [
                    ("got", sikkatu_model::lang::num(got)),
                    ("said", sikkatu_model::lang::num(said)),
                ];
                return Err(op_failed(op, "plot-area-map", &vars));
            }
        }
    }
    let mut out = answer(model, &before, op, ctx, &taken, notes)?;
    out["file"] = json!(file);
    out["sha256"] = json!(sha256_hex(&bytes).as_str());
    out["format"] = json!(format);
    if of > 1 {
        out["contours"] = json!(of);
    }
    if !c.name.is_empty() {
        out["name"] = json!(c.name);
    }
    if c.made_of != MadeOf::Polygon {
        out["made_of"] = json!(c.made_of);
    }
    let gap = gap_m(&c);
    if gap > 0.1 {
        out["joined_m"] = json!((gap * 10.0).round() / 10.0);
    }
    if let Some(s) = taken.shares {
        out["shares"] = json!((s * 100.0).round() / 100.0);
    }
    Ok(out)
}

/// `site.corners`.
fn site_corners(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let op = "site.corners";
    let a: SiteCornersArgs = typed(args)?;
    let corners = a.corners.as_deref().unwrap_or_default();
    let table = match &a.sides {
        Some(sides) => of_sides(sides, a.unit).map_err(refused(op))?,
        None => of_corners(corners, a.unit),
    };
    let zone = a.zone.as_deref().map(|z| zone(z, &table.ring));
    let zone = zone.transpose().map_err(refused(op))?;
    if zone.is_some() && !on_a_zone(&table.ring) {
        let turned: Vec<(f64, f64)> = table.ring.iter().map(|q| (q.1, q.0)).collect();
        let reason = if on_a_zone(&turned) {
            "plot-swapped"
        } else {
            "plot-off-zone"
        };
        return Err(op_failed(op, reason, &[]));
    }
    if let Some(said) = a.area_m2 {
        check_area(&table.ring, said, corners, a.unit).map_err(refused(op))?;
    }
    if drawn_on(model) {
        return Err(op_failed(op, "plot-over-sketch", &[]));
    }
    let before = model.clone();
    let source = Source::User {
        op: std::num::NonZeroU64::new(ctx.seq).expect("journal lines start at 1"),
        quote: a.quote.trim().to_string(),
    };
    let (taken, tidy) = take_paper(model, &table.ring, zone, source).map_err(refused(op))?;
    let mut notes = Vec::new();
    // Papers list the corners clockwise; the other way round may be a table whose columns
    // were taken for each other: the plot is its own mirror then.
    if a.corners.is_some() && !tidy.clockwise {
        notes.push(reason_text("plot-counter-clockwise"));
    }
    if taken.place_lost {
        notes.push(reason_text("plot-place-lost"));
    } else if model.site.utm_origin.is_none() {
        notes.push(reason_text("plot-no-place"));
    }
    let mut out = answer(model, &before, op, ctx, &taken, notes)?;
    if let Some(gap) = table.gap_m {
        out["closing_gap_m"] = json!((gap * 100.0).round() / 100.0);
    }
    Ok(out)
}

/// The numbers the program measures from the contour of a plot, its area, its size and its
/// sides, as they may be said of it: to a hundredth, to a tenth and whole.
pub fn measures(site: &Site) -> Vec<f64> {
    let v = about(site);
    let mut all = vec![&v["area_m2"]];
    all.extend(v["size_m"].as_array().into_iter().flatten());
    let sides = v["sides"].as_array().into_iter().flatten();
    all.extend(sides.map(|s| &s["length_m"]));
    let all = all.into_iter().filter_map(Value::as_f64);
    all.flat_map(|x| [x, (x * 10.0).round() / 10.0, x.round()])
        .collect()
}

/// Whether the points can be metres of a zone of UTM.
fn on_a_zone(ring: &[(f64, f64)]) -> bool {
    let on = |q: &(f64, f64)| {
        (100_000.0..=900_000.0).contains(&q.0) && (0.0..=10_000_000.0).contains(&q.1)
    };
    ring.iter().all(on)
}

/// `site.import` and `site.corners`, in the order of the catalog.
pub fn ops() -> Vec<OpDef> {
    let def = |name, kind, args, schema, prepare| OpDef {
        name,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 4,
        kind,
        args,
        schema,
        prepare,
    };
    vec![
        def(
            "site.import",
            Kind::Write(site_import),
            parse_args::<SiteImportArgs>,
            schema_of::<SiteImportArgs>,
            Some(prepare_import),
        ),
        def(
            "site.corners",
            Kind::Write(site_corners),
            parse_args::<SiteCornersArgs>,
            schema_of::<SiteCornersArgs>,
            None,
        ),
    ]
}
