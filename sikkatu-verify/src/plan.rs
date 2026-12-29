// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `plan`: the hard requirements of a plan and its two warnings,
//! and the check `stale-plan`. The generator of plans (`sikkatu-plan`) keeps only
//! variants this check passes, by calling [`plan_issues`] on each.
//!
//! - Rooms: the rooms of a storey do not overlap (`plan-room-overlap`) and leave no hole
//!   and no separate piece (`plan-gap`).
//! - Setbacks: the rooms with the outer half of the outside walls lie inside the plot minus
//!   its setbacks, and the plot keeps the free share of land of `data/plan_rules.json`
//!   (Thai Ministerial Regulation 55, clause 33) (`plan-outside-buildable`).
//! - One outline: every storey has the outline of the lowest one (`plan-footprint-mismatch`).
//! - The grid: every wall lies on an axis of the grid within its extent (`wall-off-grid`).
//! - Spans: no span of the light frame is longer than the hard limit (`span-over-limit`);
//!   a column of the frame inside a room of any storey is `column-in-room`.
//! - For a plan made from the brief (`arch.derived_from` is set): the net area of a
//!   room of the program within its `min…max` (`room-area-low`, `room-area-high`),
//!   its width by the inner faces, of the largest rectangle in it when it is not a
//!   rectangle ([`body_of`], PR 3.14) (`room-width-low`), the rooms, their kinds,
//!   storeys and `must` neighbours as the program says (`program-mismatch`), and a room
//!   out of proportion with its fair share (`room-area-off-target`). A plan drawn by
//!   hand without a brief (`house-a`) has no program to hold against.
//!
//! The thresholds of the norms come from the rules of the norm package of the project
//! (`data/rules/<package>.json`, [`PlanNorms`]), each with its document, edition and
//! clause:
//!
//! - Daylight (`daylight-ratio`): a room that needs it (a habitable one, or as the
//!   brief says) has windows in its outside walls of at least the ratio of its net floor
//!   (`room-no-daylight`); a glazed sliding door counts as a window.
//! - The sun (`insolation`, PR 3.19): in a house in Russia whose place and north are known,
//!   as many rooms have it as long as the norm wants (`plan-no-sun`, [`crate::sun`]).
//! - Stairs: the height of a riser and the least tread (`stair-riser-tread`), the risers
//!   of each flight (`stair-flight-risers`), from the storeys the rule names the width and
//!   the slope (`stair-internal-width-slope`), all in whole numbers; the flights and their
//!   landings, each as long as the stair is wide (`stair-landing-width`), inside the
//!   rectangle; the rectangle inside a room of both its storeys (`stair-geometry`).
//!
//! The way in: from the outside of the lowest storey every room is reached through
//! doors, stretches two rooms share without a wall, the open sides of a room of the
//! lowest storey and the stairs, and through rooms one passes through only (a hall, a
//! corridor, a living or dining room, a stair, a terrace, a carport): a bedroom, a
//! bathroom, a kitchen is never on the way to another room, but for an ensuite bathroom
//! from its bedroom and the rooms of `entered_from` of `data/plan_rules.json`
//! (`room-unreachable`, with `reason` `no-way`, `no-entry`, `blocked` or `through-room` and the
//! rooms in `via`).
//!
//! - Openings: no nearer than `node_clear_mm` to an end of the wall or a column of the
//!   light frame on it, the head under the beam over the wall, or before the frame
//!   `head_margin_mm` under the storey (`opening-near-node`).
//! - A whole plan ([`crate::whole`], PR 3.14): the walls where the generator puts them
//!   (`wall-missing`), their heights to the storey and the roof
//!   (`wall-height-mismatch`), the areas to the contours (`room-area-mismatch`), the
//!   roofs over the house and their slopes as the roof says they are ([`crate::slopes`],
//!   PR 5.7; `roof-misplaced`), no door into the void (`door-to-void`).
//! - `stale-plan`: a plan made from the brief whose brief has changed since.
//!
//! The geometry is orthogonal, as the plans of v1 are: rooms are cut into the cells of a
//! [`Raster`] and every area is an exact sum. A contour with a slanted side is left to
//! the checks of the model.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::json;
use sikkatu_geom::ortho::{is_orthogonal, minus, or, Mask, Raster, Rect};
use sikkatu_geom::{difference, Poly};
use sikkatu_model::catalog::{flights, opening_rules, stair_extent};
use sikkatu_model::frame::{frame_rules, light_frame, Frame};
use sikkatu_model::input::num;
use sikkatu_model::program::{fair_targets, kind_data, plan_rules, room_min_width_mm};
use sikkatu_model::units::poly;
use sikkatu_model::{
    content_hash, AdjacencyRule, Code, GridDir, Issue, Level, LvlId, OpeningKind, Operation,
    ProgramLevel, Project, Space, StairStart, Wall,
};

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::layout::{
    holds_rect, open_between, open_to_outside, room_at, room_sides, wall_line, RoomSide, WallLine,
};
use crate::rules::{Rule, RulePack};
use crate::sun::{house_sun, HouseSun, RoomSun, SunNorm};

/// The id of the check.
pub const PLAN: &str = "plan";

/// The steps of a stair: the height of a riser and the least tread
/// (`stair-riser-tread`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepNorm {
    pub riser_min_mm: i64,
    pub riser_max_mm: i64,
    pub tread_min_mm: i64,
}

/// The risers of a flight (`stair-flight-risers`): at least, at most, at most in a stair
/// of one flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightNorm {
    pub risers_min: u32,
    pub risers_max: u32,
    pub risers_max_single: u32,
}

/// The width and the slope of a stair inside a dwelling, from `levels_from` storeys up
/// (`stair-internal-width-slope`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InternalStairNorm {
    pub width_min_mm: i64,
    pub slope_max: f64,
    pub levels_from: usize,
}

/// The thresholds the check holds a plan to, read from the rules of the norm package
/// (`data/rules/<package>.json`), where each number stands with its document, edition
/// and clause. A rule the pack does not have is not checked.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanNorms {
    /// The windows of a room that needs daylight against its floor
    /// (`daylight-ratio`).
    pub daylight_ratio: Option<f64>,
    pub step: Option<StepNorm>,
    pub flight: Option<FlightNorm>,
    pub internal: Option<InternalStairNorm>,
    /// The sun in the rooms (`insolation`, PR 3.19).
    pub sun: Option<SunNorm>,
}

fn param_f(r: &Rule, key: &str) -> Option<f64> {
    r.params.get(key)?.as_f64()
}

fn param_i(r: &Rule, key: &str) -> Option<i64> {
    let v = r.params.get(key)?;
    v.as_i64().or_else(|| v.as_f64().map(|x| x.round() as i64))
}

impl PlanNorms {
    /// The thresholds of the rules of `rules`.
    pub fn of(rules: &RulePack) -> PlanNorms {
        let rule = |id: &str| rules.get(id);
        let count = |r: &Rule, key: &str| param_i(r, key).map(|x| x.max(0) as u32);
        PlanNorms {
            daylight_ratio: rule("daylight-ratio").and_then(|r| param_f(r, "ratio_min")),
            step: rule("stair-riser-tread").and_then(|r| {
                Some(StepNorm {
                    riser_min_mm: param_i(r, "riser_min_mm")?,
                    riser_max_mm: param_i(r, "riser_max_mm")?,
                    tread_min_mm: param_i(r, "tread_min_mm")?,
                })
            }),
            flight: rule("stair-flight-risers").and_then(|r| {
                Some(FlightNorm {
                    risers_min: count(r, "risers_min")?,
                    risers_max: count(r, "risers_max")?,
                    risers_max_single: count(r, "risers_max_single")?,
                })
            }),
            internal: rule("stair-internal-width-slope").and_then(|r| {
                Some(InternalStairNorm {
                    width_min_mm: param_i(r, "width_min_mm")?,
                    slope_max: param_f(r, "slope_max")?,
                    levels_from: count(r, "levels_from")? as usize,
                })
            }),
            sun: SunNorm::of(rules),
        }
    }

    /// The thresholds of the pack of the norm package of `p`, else of `sp-ru`.
    pub fn of_project(p: &Project) -> PlanNorms {
        let pack = |id: &str| match RulePack::built_in(id) {
            Some(Ok(r)) => Some(r),
            _ => None,
        };
        pack(p.meta.norm_package.as_str())
            .or_else(|| pack("sp-ru"))
            .map_or(
                PlanNorms {
                    daylight_ratio: None,
                    step: None,
                    flight: None,
                    internal: None,
                    sun: None,
                },
                PlanNorms::of,
            )
    }
}

/// The texts of the details (`data/plan_texts_<lang>.json`).
#[derive(Deserialize)]
pub struct PlanTexts {
    /// What lies past an outside wall, in a finding about two sides of it (PR 3.14).
    pub the_street: String,
    /// The details of `wall-height-mismatch` and `roof-misplaced` (PR 3.14).
    pub wall_low: String,
    pub wall_high: String,
    pub wall_high_roof: String,
    pub roof_bare: String,
    pub roof_over_boundary: String,
    pub roof_low: String,
    /// What [`crate::slopes`] finds, see [`crate::slopes::Wrong`] (PR 5.7).
    pub roof_twice: String,
    pub roof_hole: String,
    pub roof_step: String,
    pub roof_angle: String,
    pub roof_height: String,
    pub roof_water: String,
    pub overlap: String,
    pub gap_hole: String,
    pub gap_pieces: String,
    pub outside: String,
    pub open_space: String,
    pub area_low: String,
    pub area_high: String,
    pub width_low: String,
    pub off_grid: String,
    pub off_grid_slanted: String,
    pub mismatch_levels: String,
    pub missing_room: String,
    pub wrong_kind: String,
    pub extra_room: String,
    pub wrong_level: String,
    pub not_neighbours: String,
    pub span: String,
    pub off_target: String,
    pub column: String,
    pub daylight: String,
    /// The sun in the rooms (PR 3.19): too little of it, and enough; one room and its time;
    /// a time in hours and minutes, in whole hours, in minutes; the days of the norm by
    /// month and day.
    pub sun: String,
    pub sun_fine: String,
    pub sun_room: String,
    pub sun_time: String,
    pub sun_hours: String,
    pub sun_minutes: String,
    pub sun_days: BTreeMap<String, String>,
    pub unreachable: String,
    pub unreachable_no_entry: String,
    pub unreachable_through: String,
    pub unreachable_blocked: String,
    pub stair: String,
    pub stair_reasons: BTreeMap<String, String>,
    pub near_node: String,
    pub head_over_beam: String,
    pub stale: String,
    pub custom_window: String,
    pub hall_name: String,
    /// A hall above the lowest storey: the landing of the stair.
    pub hall_up_name: String,
    pub stair_name: String,
    pub level_name: String,
    pub axis_letters: Vec<String>,
    pub explain: String,
    pub roof_names: BTreeMap<String, String>,
    /// The name of a roof with another slope along its eaves.
    pub roof_edge: String,
    pub roof: RoofTexts,
    pub corner: CornerTexts,
    pub wings: WingsTexts,
    pub pipes: PipesTexts,
    /// A house longer for its width than the usual ones (PR 3.19).
    pub long_house: String,
    /// The opening over a room two storeys high (PR 3.16) and the words of its forms:
    /// `box`, a rectangle, and `bent`, one with more corners.
    pub second_light: String,
    pub second_light_forms: BTreeMap<String, String>,
    pub criteria: BTreeMap<String, String>,
    /// The words of the sheet of the variants (`sikkatu_docs::sheet`, which reads them).
    pub sheet: BTreeMap<String, String>,
    pub no_candidate: String,
    pub no_footprint: String,
    pub no_layout: String,
    /// Two rooms the brief binds on different storeys (PR 3.15).
    pub apart: String,
    /// Two rooms named together.
    pub pair: String,
    /// The variants came from another seed than the one asked for (PR 3.15).
    pub other_seed: String,
    /// The house smaller than the brief names: its rooms take no more (PR 3.15).
    pub area_short: String,
    /// The house larger than the brief names: its rooms take no less.
    pub area_over: String,
    pub relax: BTreeMap<String, String>,
    /// What to change after a refusal, each checked by building the house (PR 3.19).
    pub ways: WaysTexts,
}

/// What is said of a gable or hip roof (`sikkatu_plan::roof`, PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct RoofTexts {
    /// Where the ridge runs, how high the roof is, its area and its eaves.
    pub ridge: String,
    /// The same of a pyramid, which has no ridge.
    pub peak: String,
    /// The same of a shed the user asked more of than its kind and slope.
    pub shed: String,
    /// The same of a gable or a hip roof over an outline that is no rectangle.
    pub wings: String,
    /// The band along the eaves with a slope of its own, and why it is wider than the user has
    /// named.
    pub edge: String,
    pub edge_wider: String,
    /// The overhang at the gables, where it is another than at the eaves.
    pub rake: String,
    /// Why the eaves are shorter than the usual ones: `boundary`, `setback`, `openings`; and
    /// than those the user has named.
    pub short: BTreeMap<String, String>,
    pub short_of: BTreeMap<String, String>,
    /// The slope was lowered for the height the user has named; the roof is higher still.
    pub top_kept: String,
    pub top_over: String,
    /// How much of the sky the eaves leave to a window, against the usual ones.
    pub sky: String,
    /// What may be laid on the slope, by the keys of `covers` of `data/roof.json` and
    /// `rolls`.
    pub covers: BTreeMap<String, String>,
}

/// The side of the world the way `at` of the plan goes to, one of eight, by the key of its
/// name in the texts: the north is +y turned by `north` degrees (PR 5.7).
pub fn compass(at: (f64, f64), north: f64) -> &'static str {
    let t = north / 180.0 * core::f64::consts::PI;
    let (sin, cos) = (libm::sin(t), libm::cos(t));
    let (to_north, to_east) = (at.1 * cos - at.0 * sin, at.0 * cos + at.1 * sin);
    let half = core::f64::consts::FRAC_1_SQRT_2;
    let all = [
        ("N", to_north),
        ("NE", (to_north + to_east) * half),
        ("E", to_east),
        ("SE", (to_east - to_north) * half),
        ("S", -to_north),
        ("SW", -(to_north + to_east) * half),
        ("W", -to_east),
        ("NW", (to_north - to_east) * half),
    ];
    let best = all.iter().max_by(|a, b| a.1.total_cmp(&b.1));
    best.map_or("N", |b| b.0)
}

/// What is told of an L-shaped house (PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct CornerTexts {
    /// Its yard and where it is open to.
    pub yard: String,
    /// The terrace that takes a part of the yard, and one that takes all of it.
    pub terrace: String,
    pub covered: String,
    /// How much more outside wall it has than another variant.
    pub walls: String,
    /// The sides of the world, by `N`, `NE` and so on.
    pub looks: BTreeMap<String, String>,
}

/// What is told of a U-shaped house and of the terraces on the roofs of its wings (PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct WingsTexts {
    /// Its yard and where it is open to.
    pub yard: String,
    /// The terraces, and the rooms with a door to them.
    pub terraces: String,
    /// The plot has no place for the least house of this shape.
    pub least: String,
    /// The brief wants another number of storeys than two.
    pub storeys: String,
    /// What is wrong with a terrace on a roof.
    pub unsound: UnsoundTexts,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UnsoundTexts {
    pub drains: String,
    pub overflow: String,
    pub astray: String,
    pub before: String,
    pub low: String,
    pub eaves: String,
}

/// What is told of the waste pipes of a plan (PR 5.7).
#[derive(Clone, Debug, Deserialize)]
pub struct PipesTexts {
    /// How many risers, and the wet room farthest from one; all of them at one.
    pub far: String,
    pub close: String,
    /// A wet room over a room one lives in.
    pub over: String,
}

/// The words of the ways out of a refusal (`sikkatu_plan::ways`, PR 3.19).
#[derive(Clone, Debug, Deserialize)]
pub struct WaysTexts {
    /// Why no plan holds, then what helps.
    pub told: String,
    pub checked: String,
    pub checked_two: String,
    pub none: String,
    /// A change and the house it gives.
    pub way: String,
    /// Two changes at once.
    pub both: String,
    pub area: String,
    pub area_unnamed: String,
    pub storeys: String,
    pub setbacks: String,
    /// Of setbacks the program took by itself.
    pub setbacks_assumed: String,
    pub room: String,
    pub neighbours: String,
    pub storey: String,
    pub any_storey: String,
    pub footprint: String,
    /// In place of an L (PR 5.7).
    pub rectangle: String,
    /// The same in place of a U.
    pub rectangle_u: String,
    /// `N`, `E`, `S`, `W` and `all`.
    pub sides: BTreeMap<String, String>,
}

/// The texts in the language of the call, read once per language (PR 3.17).
pub fn plan_texts() -> &'static PlanTexts {
    static T: sikkatu_model::lang::ByLang<PlanTexts> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Plan, "", &T)
}

/// The kind and the slope of a roof in words.
pub fn roof_name(r: &sikkatu_model::Roof) -> String {
    let key = match r.kind {
        sikkatu_model::RoofKind::Flat => "flat",
        sikkatu_model::RoofKind::Shed => "shed",
        sikkatu_model::RoofKind::Gable => "gable",
        sikkatu_model::RoofKind::Hip => "hip",
    };
    let name = plan_texts().roof_names.get(key);
    let name = fill(
        name.map_or("", String::as_str),
        &[("deg", num(r.slope_deg.0))],
    );
    let Some(e) = &r.edge else { return name };
    let width = (r.overhang_mm.0 + e.depth_mm.0) as f64;
    fill(
        &plan_texts().roof_edge,
        &[
            ("name", name),
            ("edge", num(e.slope_deg.0)),
            ("width", num((width / 100.0).round() / 10.0)),
        ],
    )
}

/// The top of the covering of the roof `r` above the floor of the first storey, mm.
pub fn roof_top(p: &Project, r: &sikkatu_model::Roof) -> f64 {
    let slopes = sikkatu_model::roof::slopes_of(r);
    let floor = levels_in_order(p).first().map_or(0, |l| l.elevation_mm.0);
    let long = slopes.iter().map(|s| s.long()).fold(1.0, f64::max);
    let high = sikkatu_model::roof::measure(&slopes).high_mm;
    high + r.thickness_or_default().0 as f64 * long - floor as f64
}

/// `template` with `{key}` replaced by the values.
pub fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut s = template.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

fn m2(mm2: i128) -> String {
    num(mm2 as f64 / 1e6)
}

/// The storeys from the lowest up.
pub fn levels_in_order(p: &Project) -> Vec<&Level> {
    let mut v: Vec<&Level> = p.levels.iter().collect();
    v.sort_by(|a, b| {
        a.elevation_mm
            .cmp(&b.elevation_mm)
            .then_with(|| a.id.cmp(&b.id))
    });
    v
}

/// The rooms two storeys high (a second light, `double_height` of the brief) that have a
/// storey over them, each with the id of that storey (PR 3.15): there the floor of the
/// storey above may be open, round the opening the storey has no room.
pub fn double_height(p: &Project) -> Vec<(LvlId, &Space)> {
    let order = levels_in_order(p);
    p.brief
        .program
        .iter()
        .filter(|r| r.double_height.as_ref().is_some_and(|d| d.value))
        .filter_map(|r| p.arch.spaces.iter().find(|s| s.id == r.id))
        .filter_map(|s| {
            let at = order.iter().position(|l| l.id == s.level)?;
            Some((order.get(at + 1)?.id.clone(), s))
        })
        .collect()
}

/// How far a wall comes into the rooms from its axis: half its thickness, less of a wall that
/// stands farther out under its insulation and its facing (PR 4.9); half the internal default
/// when its type is unknown.
pub fn wall_half(p: &Project, w: &Wall) -> i64 {
    sikkatu_model::facade::inside_mm(p, w).unwrap_or(plan_rules().wall_internal_mm / 2)
}

/// How far a wall with all that covers it goes from its axis on the side of the larger
/// coordinate (`high`) or on the other: what a room or a terrace there loses.
pub fn wall_reach(p: &Project, w: &Wall, high: bool) -> i64 {
    let (Some(r), true) = (sikkatu_model::facade::body(p, w), w.external) else {
        return wall_half(p, w);
    };
    match (w.a.1 == w.b.1, high) {
        (true, true) => r.y1 - w.a.1 .0,
        (true, false) => w.a.1 .0 - r.y0,
        (false, true) => r.x1 - w.a.0 .0,
        (false, false) => w.a.0 .0 - r.x0,
    }
}

/// The largest rectangle inside an orthogonal contour, by area (of equal ones the first
/// by its left, lower, right and upper side): the body of a room that is not a
/// rectangle, as an L of two wings or a room with a niche (PR 3.14). None for a contour
/// that is not orthogonal.
pub fn body_of(c: &[sikkatu_model::Xy]) -> Option<Rect> {
    let pl = poly(c);
    if !sikkatu_geom::ortho::is_orthogonal(&pl) {
        return None;
    }
    if let Some(r) = Rect::of_poly(&pl) {
        return Some(r);
    }
    let mut xs: Vec<i64> = c.iter().map(|v| v.0 .0).collect();
    let mut ys: Vec<i64> = c.iter().map(|v| v.1 .0).collect();
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    let (nx, ny) = (xs.len() - 1, ys.len() - 1);
    // Whether each cell of the lattice of its corners is inside, by its middle.
    let inside: Vec<Vec<bool>> = (0..nx)
        .map(|i| {
            (0..ny)
                .map(|j| {
                    crate::layout::holds_point(c, (xs[i] + xs[i + 1]) / 2, (ys[j] + ys[j + 1]) / 2)
                })
                .collect()
        })
        .collect();
    let mut best: Option<(i128, Rect)> = None;
    for i0 in 0..nx {
        for j0 in 0..ny {
            for i1 in i0..nx {
                for j1 in j0..ny {
                    let full = (i0..=i1).all(|i| (j0..=j1).all(|j| inside[i][j]));
                    if !full {
                        continue;
                    }
                    let r = Rect::new(xs[i0], ys[j0], xs[i1 + 1], ys[j1 + 1]);
                    let a = r.area();
                    if best.as_ref().is_none_or(|(b, _)| a > *b) {
                        best = Some((a, r));
                    }
                }
            }
        }
    }
    best.map(|(_, r)| r)
}

/// The width and the depth of a room by the inner faces: of its rectangle, or of its body
/// when it is not a rectangle ([`body_of`], PR 3.14), the axis sizes less half the
/// thickness of the thickest wall along each side (nothing where a side has no wall, as
/// the open side of a carport or the side of a body inside the room).
pub fn net_dims(p: &Project, s: &Space) -> Option<(i64, i64)> {
    let r = body_of(&s.contour)?;
    // `high`: the room is on the side of the larger coordinate.
    let half = |along_x: bool, pos: i64, (lo, hi): (i64, i64), high: bool| -> i64 {
        p.arch
            .walls
            .iter()
            .filter(|w| w.level == s.level)
            .filter(|w| {
                let (a, b) = (w.a, w.b);
                if along_x {
                    a.1 .0 == pos
                        && b.1 .0 == pos
                        && a.0 .0.min(b.0 .0) < hi
                        && lo < a.0 .0.max(b.0 .0)
                } else {
                    a.0 .0 == pos
                        && b.0 .0 == pos
                        && a.1 .0.min(b.1 .0) < hi
                        && lo < a.1 .0.max(b.1 .0)
                }
            })
            .map(|w| wall_reach(p, w, high))
            .max()
            .unwrap_or(0)
    };
    let (x, y) = ((r.x0, r.x1), (r.y0, r.y1));
    let w = r.width() - half(false, r.x0, y, true) - half(false, r.x1, y, false);
    let d = r.height() - half(true, r.y0, x, true) - half(true, r.y1, x, false);
    Some((w, d))
}

/// The length two orthogonal contours share along their sides.
pub fn shared_len(a: &[sikkatu_model::Xy], b: &[sikkatu_model::Xy]) -> i64 {
    let sides = |c: &[sikkatu_model::Xy]| -> Vec<(bool, i64, i64, i64)> {
        let n = c.len();
        (0..n)
            .filter_map(|i| {
                let (p, q) = (c[i], c[(i + 1) % n]);
                if p.1 == q.1 && p.0 != q.0 {
                    Some((true, p.1 .0, p.0 .0.min(q.0 .0), p.0 .0.max(q.0 .0)))
                } else if p.0 == q.0 && p.1 != q.1 {
                    Some((false, p.0 .0, p.1 .0.min(q.1 .0), p.1 .0.max(q.1 .0)))
                } else {
                    None
                }
            })
            .collect()
    };
    let (sa, sb) = (sides(a), sides(b));
    let mut total = 0;
    for &(xa, pa, la, ha) in &sa {
        for &(xb, pb, lb, hb) in &sb {
            if xa == xb && pa == pb {
                total += (ha.min(hb) - la.max(lb)).max(0);
            }
        }
    }
    total
}

/// The rooms of each storey as cells of one raster.
struct Cells {
    raster: Raster,
    /// Per storey (lowest first): its id and the cells of each orthogonal room.
    levels: Vec<(String, Vec<(String, Mask)>)>,
    /// Per storey: the cells of the rooms two storeys high below it, where its floor may
    /// be open (PR 3.15).
    open: Vec<Mask>,
}

fn cells(p: &Project) -> Cells {
    let order = levels_in_order(p);
    let polys: Vec<(String, String, Poly)> = p
        .arch
        .spaces
        .iter()
        .map(|s| (s.level.to_string(), s.id.to_string(), poly(&s.contour)))
        .filter(|(_, _, q)| is_orthogonal(q))
        .collect();
    let refs: Vec<&Poly> = polys.iter().map(|(_, _, q)| q).collect();
    let raster = Raster::new(&refs, &[]);
    let levels = order
        .iter()
        .map(|l| {
            let rooms = polys
                .iter()
                .filter(|(lv, _, _)| lv == l.id.as_str())
                .map(|(_, id, q)| (id.clone(), raster.mask(q)))
                .collect();
            (l.id.to_string(), rooms)
        })
        .collect();
    let high = double_height(p);
    let open = order
        .iter()
        .map(|l| {
            high.iter()
                .filter(|(above, _)| above == &l.id)
                .map(|(_, s)| poly(&s.contour))
                .filter(is_orthogonal)
                .fold(raster.empty(), |acc, q| or(&acc, &raster.mask(&q)))
        })
        .collect();
    Cells {
        raster,
        levels,
        open,
    }
}

/// Overlaps, gaps and one outline.
fn layout_issues(c: &Cells, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let ras = &c.raster;
    let mut outlines: Vec<(&str, Mask)> = Vec::new();
    for (k, (level, rooms)) in c.levels.iter().enumerate() {
        if rooms.is_empty() {
            continue;
        }
        let mut pairs: BTreeMap<(usize, usize), i128> = BTreeMap::new();
        for i in 0..rooms.len() {
            for j in (i + 1)..rooms.len() {
                let both: Mask = rooms[i]
                    .1
                    .iter()
                    .zip(&rooms[j].1)
                    .map(|(&a, &b)| a && b)
                    .collect();
                let a = ras.area(&both);
                if a > 0 {
                    pairs.insert((i, j), a);
                }
            }
        }
        for ((i, j), a) in pairs {
            out.push(
                Issue::new(
                    Code::PlanRoomOverlap,
                    vec![rooms[i].0.clone(), rooms[j].0.clone()],
                    &[("detail", fill(&t.overlap, &[("area", m2(a))]))],
                )
                .with_data("area_mm2", json!(a as i64)),
            );
        }
        // The opening over a room two storeys high is no gap and keeps the outline.
        let mut all = c.open[k].clone();
        for (_, m) in rooms {
            all = or(&all, m);
        }
        let holes = ras.area(&ras.holes(&all));
        if holes > 0 {
            out.push(
                Issue::new(
                    Code::PlanGap,
                    vec![level.clone()],
                    &[(
                        "detail",
                        fill(
                            &t.gap_hole,
                            &[("area", m2(holes)), ("level", level.clone())],
                        ),
                    )],
                )
                .with_data("area_mm2", json!(holes as i64)),
            );
        }
        let pieces = ras.pieces(&all);
        if pieces > 1 {
            out.push(
                Issue::new(
                    Code::PlanGap,
                    vec![level.clone()],
                    &[(
                        "detail",
                        fill(
                            &t.gap_pieces,
                            &[("level", level.clone()), ("n", pieces.to_string())],
                        ),
                    )],
                )
                .with_data("pieces", json!(pieces)),
            );
        }
        outlines.push((level.as_str(), ras.filled(&all)));
    }
    if let Some((first, base)) = outlines.first() {
        for (level, m) in &outlines[1..] {
            let diff = ras.area(&or(&minus(base, m), &minus(m, base)));
            if diff > 0 {
                out.push(
                    Issue::new(
                        Code::PlanFootprintMismatch,
                        vec![first.to_string(), level.to_string()],
                        &[(
                            "detail",
                            fill(
                                &t.mismatch_levels,
                                &[
                                    ("a", first.to_string()),
                                    ("b", level.to_string()),
                                    ("area", m2(diff)),
                                ],
                            ),
                        )],
                    )
                    .with_data("area_mm2", json!(diff as i64)),
                );
            }
        }
    }
}

/// Inside the setbacks, and the free share of the plot.
fn site_issues(p: &Project, out: &mut Vec<Issue>) {
    let Some(boundary) = p.site.boundary.as_ref() else {
        return;
    };
    let plot = poly(&boundary.value);
    let offs: Vec<i64> = match &p.site.setbacks {
        Some(s) => s.value.iter().map(|m| m.0).collect(),
        None => vec![0; plot.len()],
    };
    let Ok(region) = plot.buildable(&offs) else {
        return;
    };
    let t = plan_texts();
    // As far as the outside walls stick out of the rooms, with all that covers them.
    let h = sikkatu_model::facade::outside_mm(p);
    let rects: Vec<(&Space, Rect)> = p
        .arch
        .spaces
        .iter()
        .filter_map(|s| {
            let q = poly(&s.contour);
            if !is_orthogonal(&q) {
                return None;
            }
            let xs = s.contour.iter().map(|v| v.0 .0);
            let ys = s.contour.iter().map(|v| v.1 .0);
            let r = Rect::new(xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?);
            Some((s, r.grow(h)))
        })
        .collect();
    let mut outside: Vec<(String, i128)> = Vec::new();
    for (s, r) in &rects {
        let rp = r.poly();
        let left = region
            .shapes
            .iter()
            .filter_map(|sh| difference(&rp, &sh.outer).ok().map(|d| d.area()))
            .min()
            .unwrap_or_else(|| r.area());
        if left > 0 {
            outside.push((s.id.to_string(), left));
        }
    }
    if !outside.is_empty() {
        let area: i128 = outside.iter().map(|o| o.1).max().unwrap_or(0);
        out.push(
            Issue::new(
                Code::PlanOutsideBuildable,
                outside.iter().map(|o| o.0.clone()).collect(),
                &[("detail", fill(&t.outside, &[("area", m2(area))]))],
            )
            .with_data("reason", json!("setback")),
        );
    }
    // The free share: the plot less what the house covers, against the largest storey.
    let grown: Vec<Poly> = rects.iter().map(|(_, r)| r.poly()).collect();
    if grown.is_empty() {
        return;
    }
    let refs: Vec<&Poly> = grown.iter().collect();
    let ras = Raster::new(&refs, &[]);
    let mut covered = ras.empty();
    let mut largest: i128 = 0;
    for l in levels_in_order(p) {
        let mut m = ras.empty();
        for ((s, _), q) in rects.iter().zip(&grown) {
            if s.level == l.id {
                m = or(&m, &ras.mask(q));
            }
        }
        largest = largest.max(ras.area(&m));
        covered = or(&covered, &m);
    }
    let free = plot.area() - ras.area(&covered);
    let share = plan_rules().open_space_share;
    let need = largest as f64 * share;
    if (free as f64) < need {
        out.push(
            Issue::new(
                Code::PlanOutsideBuildable,
                Vec::new(),
                &[(
                    "detail",
                    fill(
                        &t.open_space,
                        &[
                            ("free", m2(free)),
                            ("need", num(need / 1e6)),
                            ("share", num(share * 100.0)),
                            ("floor", m2(largest)),
                        ],
                    ),
                )],
            )
            .with_data("reason", json!("open_space")),
        );
    }
}

/// Walls on the grid.
fn grid_issues(p: &Project, out: &mut Vec<Issue>) {
    let t = plan_texts();
    for w in &p.arch.walls {
        let (a, b) = (w.a, w.b);
        let detail = if a.1 == b.1 && a.0 != b.0 {
            let (lo, hi) = (a.0 .0.min(b.0 .0), a.0 .0.max(b.0 .0));
            let ok = p.grid.iter().any(|g| {
                g.dir == GridDir::Y && g.pos_mm == a.1 && g.from_mm.0 <= lo && hi <= g.to_mm.0
            });
            (!ok).then(|| {
                fill(
                    &t.off_grid,
                    &[("axis", "y".into()), ("pos", a.1 .0.to_string())],
                )
            })
        } else if a.0 == b.0 && a.1 != b.1 {
            let (lo, hi) = (a.1 .0.min(b.1 .0), a.1 .0.max(b.1 .0));
            let ok = p.grid.iter().any(|g| {
                g.dir == GridDir::X && g.pos_mm == a.0 && g.from_mm.0 <= lo && hi <= g.to_mm.0
            });
            (!ok).then(|| {
                fill(
                    &t.off_grid,
                    &[("axis", "x".into()), ("pos", a.0 .0.to_string())],
                )
            })
        } else {
            Some(t.off_grid_slanted.clone())
        };
        if let Some(d) = detail {
            out.push(Issue::new(
                Code::WallOffGrid,
                vec![w.id.to_string()],
                &[("detail", d)],
            ));
        }
    }
}

/// Spans and the columns inside rooms.
fn frame_issues(f: &Frame, out: &mut Vec<Issue>, stats: &mut BTreeMap<String, f64>) {
    let t = plan_texts();
    let r = frame_rules();
    for s in f.over_hard(&r) {
        out.push(
            Issue::new(
                Code::SpanOverLimit,
                s.walls.iter().map(|w| w.to_string()).collect(),
                &[(
                    "detail",
                    fill(
                        &t.span,
                        &[
                            ("len", s.len_mm.to_string()),
                            ("max", r.span_hard_mm.to_string()),
                            ("x0", s.a.0.to_string()),
                            ("y0", s.a.1.to_string()),
                            ("x1", s.b.0.to_string()),
                            ("y1", s.b.1.to_string()),
                        ],
                    ),
                )],
            )
            .with_data("span_mm", json!(s.len_mm)),
        );
    }
    for ((x, y), spc) in &f.in_room {
        out.push(
            Issue::new(
                Code::ColumnInRoom,
                vec![spc.to_string()],
                &[(
                    "detail",
                    fill(&t.column, &[("x", x.to_string()), ("y", y.to_string())]),
                )],
            )
            .with_data("node", json!([x, y])),
        );
    }
    stats.insert("columns".into(), f.columns.len() as f64);
    stats.insert("columns_in_rooms".into(), f.in_room.len() as f64);
    stats.insert("spans_over_soft".into(), f.over_soft(&r) as f64);
}

/// The rooms and walls of one storey.
struct Storey<'a> {
    id: &'a str,
    lowest: bool,
    /// Indices into `p.arch.spaces`.
    rooms: Vec<usize>,
    walls: Vec<&'a Wall>,
}

fn storeys(p: &Project) -> Vec<Storey<'_>> {
    let order = levels_in_order(p);
    order
        .iter()
        .enumerate()
        .map(|(k, l)| Storey {
            id: l.id.as_str(),
            lowest: k == 0,
            rooms: (0..p.arch.spaces.len())
                .filter(|&i| p.arch.spaces[i].level == l.id)
                .collect(),
            walls: p.arch.walls.iter().filter(|w| w.level == l.id).collect(),
        })
        .collect()
}

/// Whether a room must have daylight: as the brief says for a room of the program of a
/// plan made from it, else when its kind needs it (`needs_daylight` of
/// `data/room_kinds.json`: the habitable rooms and the kitchen, PR 3.15).
pub fn needs_daylight(p: &Project, s: &Space) -> bool {
    if program_applies(p) {
        if let Some(r) = p.brief.program.iter().find(|r| r.id == s.id) {
            if let Some(d) = &r.daylight {
                return d.value;
            }
        }
    }
    sikkatu_model::program::kind_data(s.kind).needs_daylight
}

/// Whether an opening lets daylight in: a window, or a glazed sliding door.
pub fn glazed(p: &Project, o: &sikkatu_model::Opening) -> bool {
    match o.kind {
        OpeningKind::Window => true,
        OpeningKind::Door => p
            .lib
            .opening_types
            .iter()
            .find(|t| t.id == o.opening_type)
            .is_some_and(|t| {
                matches!(
                    t.operation_or_default(),
                    Operation::Sliding | Operation::LiftSlide
                )
            }),
    }
}

/// A window of a room with the wall it stands in, the line of that wall and the side of the
/// room it is on.
pub type WindowOf<'a> = (&'a sikkatu_model::Opening, &'a Wall, WallLine, RoomSide);

/// The windows in the outside walls of `s`; of a room two storeys high also those of the
/// storey above along the opening over it, where that storey has no room (the second light,
/// PR 3.15).
pub fn windows_of<'a>(p: &'a Project, s: &Space) -> Vec<WindowOf<'a>> {
    let above: Option<LvlId> = double_height(p)
        .into_iter()
        .find(|(_, d)| d.id == s.id)
        .map(|(l, _)| l);
    let walls: BTreeMap<&str, &Wall> = p
        .arch
        .walls
        .iter()
        .filter(|w| w.external && (w.level == s.level || above.as_ref() == Some(&w.level)))
        .map(|w| (w.id.as_str(), w))
        .collect();
    let spaces: Vec<&Space> = p.arch.spaces.iter().collect();
    let sides = room_sides(&s.contour);
    p.arch
        .openings
        .iter()
        .filter(|o| glazed(p, o))
        .filter_map(|o| {
            let w = *walls.get(o.host.as_str())?;
            let l = wall_line(w)?;
            let (a, b) = l.span_of(o);
            let sd = sides.iter().find(|sd| {
                sd.along_x == l.along_x && sd.pos == l.pos && sd.lo <= a && b <= sd.hi
            })?;
            if w.level != s.level {
                // Upstairs only where no room of that storey lies behind the window.
                let rooms: Vec<usize> = (0..spaces.len())
                    .filter(|&i| spaces[i].level == w.level)
                    .collect();
                if room_at(&spaces, &rooms, l.along_x, l.pos, a, b, sd.inside_high).is_some() {
                    return None;
                }
            }
            Some((o, w, l, *sd))
        })
        .collect()
}

/// The area of the windows of `s` ([`windows_of`]), mm².
pub fn daylight_mm2(p: &Project, s: &Space) -> i128 {
    windows_of(p, s)
        .into_iter()
        .map(|(o, ..)| i128::from(o.width_mm.0) * i128::from((o.head_mm.0 - o.sill_mm.0).max(0)))
        .sum()
}

/// `1/x` of a share and `1:x` of a slope, to two places, with a decimal comma.
fn one_over(x: f64) -> String {
    let r = (100.0 / x).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        format!("{r}").replace('.', ",")
    }
}

/// Windows of the rooms that need daylight.
fn daylight_issues(p: &Project, norms: &PlanNorms, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let Some(ratio) = norms.daylight_ratio else {
        return;
    };
    for s in &p.arch.spaces {
        if !needs_daylight(p, s) {
            continue;
        }
        let have = daylight_mm2(p, s) as f64 / 1e6;
        let need = ratio * s.net_area_m2.0;
        if have + 1e-9 < need {
            out.push(
                Issue::new(
                    Code::RoomNoDaylight,
                    vec![s.id.to_string()],
                    &[(
                        "detail",
                        fill(
                            &t.daylight,
                            &[
                                ("have", num(have)),
                                ("need", num(need)),
                                ("ratio", format!("1/{}", one_over(ratio))),
                                ("floor", num(s.net_area_m2.0)),
                            ],
                        ),
                    )],
                )
                .with_data("have_m2", json!(have))
                .with_data("need_m2", json!(need))
                .with_data("rule", json!("daylight-ratio")),
            );
        }
    }
}

/// The ways between the rooms (indices of `p.arch.spaces`; `n` is the outside): doors,
/// open stretches, open sides of the lowest storey, stairs.
pub fn passages(p: &Project) -> Vec<(usize, usize)> {
    let spaces: Vec<&Space> = p.arch.spaces.iter().collect();
    let outside = spaces.len();
    let min = opening_rules().passage_min_mm;
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let walls: BTreeMap<&str, &Wall> = p.arch.walls.iter().map(|w| (w.id.as_str(), w)).collect();
    let st = storeys(p);
    for lv in &st {
        // Doors.
        for o in p
            .arch
            .openings
            .iter()
            .filter(|o| o.kind == OpeningKind::Door)
        {
            let Some(w) = walls.get(o.host.as_str()) else {
                continue;
            };
            if w.level.as_str() != lv.id {
                continue;
            }
            let Some(l) = wall_line(w) else {
                continue;
            };
            let (a, b) = l.span_of(o);
            let low = room_at(&spaces, &lv.rooms, l.along_x, l.pos, a, b, false);
            let high = room_at(&spaces, &lv.rooms, l.along_x, l.pos, a, b, true);
            match (low, high) {
                (Some(x), Some(y)) => edges.push((x, y)),
                (Some(x), None) | (None, Some(x)) if lv.lowest => edges.push((x, outside)),
                _ => {}
            }
        }
        // Stretches with no wall between two rooms, and to the outside below.
        for (k, &i) in lv.rooms.iter().enumerate() {
            for &j in &lv.rooms[k + 1..] {
                if open_between(spaces[i], spaces[j], &lv.walls) >= min {
                    edges.push((i, j));
                }
            }
            if lv.lowest {
                let others: Vec<&Space> = lv
                    .rooms
                    .iter()
                    .filter(|&&j| j != i)
                    .map(|&j| spaces[j])
                    .collect();
                if open_to_outside(spaces[i], &others, &lv.walls) >= min {
                    edges.push((i, outside));
                }
            }
        }
    }
    // Stairs.
    for s in &p.arch.stairs {
        let (x0, y0, x1, y1) = (
            s.rect.min.0 .0,
            s.rect.min.1 .0,
            s.rect.max.0 .0,
            s.rect.max.1 .0,
        );
        let room_on = |lvl: &sikkatu_model::LvlId| {
            spaces
                .iter()
                .position(|sp| &sp.level == lvl && holds_rect(&sp.contour, x0, y0, x1, y1))
        };
        if let (Some(a), Some(b)) = (room_on(&s.from), room_on(&s.to)) {
            edges.push((a, b));
        }
    }
    edges.sort_unstable();
    edges.dedup();
    edges
}

/// The rooms of the brief's ensuite bathrooms (indices of `p.arch.spaces`), each with
/// its bedroom.
pub fn ensuite_pairs(p: &Project) -> BTreeMap<usize, usize> {
    let index: BTreeMap<&str, usize> = p
        .arch
        .spaces
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), i))
        .collect();
    p.brief
        .program
        .iter()
        .filter_map(|r| {
            let e = r.ensuite_of.as_ref()?;
            Some((*index.get(r.id.as_str())?, *index.get(e.as_str())?))
        })
        .collect()
}

/// Whether the room `to` may be entered from the room `from` (indices of
/// `p.arch.spaces`; `n` is the outside): from the outside or a room one passes through
/// always; from another room only an ensuite bathroom from its bedroom, the rooms of
/// `entered_from` of `data/plan_rules.json` and a terrace on a roof, onto which one goes from a
/// bedroom, a bathroom or a study too (PR 5.7).
pub fn may_enter(p: &Project, ensuite: &BTreeMap<usize, usize>, from: usize, to: usize) -> bool {
    let spaces = &p.arch.spaces;
    let r = plan_rules();
    from == spaces.len()
        || r.is_transit(spaces[from].kind)
        || ensuite.get(&to) == Some(&from)
        || (to < spaces.len()
            && (r.enters_from(spaces[from].kind, spaces[to].kind)
                || spaces[to].open_sky.is_some() && goes_out(spaces[from].kind)))
}

/// Whether one goes from a room of kind `k` onto a terrace on a roof beside it (PR 5.7).
pub fn goes_out(k: sikkatu_model::RoomKind) -> bool {
    use sikkatu_model::RoomKind;
    matches!(
        k,
        RoomKind::Bedroom
            | RoomKind::Bathroom
            | RoomKind::Office
            | RoomKind::Living
            | RoomKind::Dining
            | RoomKind::Kitchen
            | RoomKind::Hall
            | RoomKind::Corridor
    )
}

/// Every room is reached from the outside of the lowest storey, and through rooms one
/// passes through only: a bedroom, a bathroom, a kitchen is never on the way to another
/// room, but for an ensuite bathroom from its bedroom and the rooms of `entered_from`.
/// A way that is there but that a person cannot walk (`walk`: a door onto the side of a
/// flight, a stair that ends at a wall) counts for nothing (`blocked`), and a room
/// entered only from outdoors is said (`room-from-outside`; PR 3.16).
fn reach_issues(p: &Project, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let n = p.arch.spaces.len();
    if n == 0 {
        return;
    }
    let spaces = &p.arch.spaces;
    let edges = passages(p);
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n + 1];
    for &(a, b) in &edges {
        adj[a].push(b);
        adj[b].push(a);
    }
    // Every way, the nearest first, with the room each is reached from.
    let mut seen = vec![false; n + 1];
    let mut parent: Vec<Option<usize>> = vec![None; n + 1];
    let mut queue = std::collections::VecDeque::from([n]);
    seen[n] = true;
    while let Some(v) = queue.pop_front() {
        for &u in &adj[v] {
            if !seen[u] {
                seen[u] = true;
                parent[u] = Some(v);
                queue.push_back(u);
            }
        }
    }
    // The ways that keep to the rules: on from a room only into a room it may lead to.
    let ensuite = ensuite_pairs(p);
    let mut fine = vec![false; n + 1];
    let mut stack = vec![n];
    fine[n] = true;
    while let Some(v) = stack.pop() {
        for &u in &adj[v] {
            if !fine[u] && may_enter(p, &ensuite, v, u) {
                fine[u] = true;
                stack.push(u);
            }
        }
    }
    let entry = !adj[n].is_empty();
    let walked = crate::walk::walked(p);
    let name = |i: usize| format!("{} ({})", spaces[i].name, spaces[i].id);
    for (i, s) in spaces.iter().enumerate() {
        if fine[i] && !walked[i].reached {
            let mm = opening_rules().passage_min_mm;
            out.push(
                Issue::new(
                    Code::RoomUnreachable,
                    vec![s.id.to_string()],
                    &[(
                        "detail",
                        fill(&t.unreachable_blocked, &[("mm", mm.to_string())]),
                    )],
                )
                .with_data("reason", json!("blocked"))
                .with_data("need_mm", json!(mm)),
            );
            continue;
        }
        if fine[i] {
            if walked[i].from_outside {
                out.push(Issue::new(
                    Code::RoomFromOutside,
                    vec![s.id.to_string()],
                    &[],
                ));
            }
            continue;
        }
        if !seen[i] {
            let detail = if entry {
                t.unreachable.clone()
            } else {
                t.unreachable_no_entry.clone()
            };
            out.push(
                Issue::new(
                    Code::RoomUnreachable,
                    vec![s.id.to_string()],
                    &[("detail", detail)],
                )
                .with_data("reason", json!(if entry { "no-way" } else { "no-entry" })),
            );
            continue;
        }
        // The rooms the nearest way passes through against the rules.
        let mut via: Vec<usize> = Vec::new();
        let mut v = i;
        while let Some(u) = parent[v] {
            if u != n && !may_enter(p, &ensuite, u, v) {
                via.push(u);
            }
            v = u;
        }
        via.reverse();
        let words: Vec<String> = via.iter().map(|&u| name(u)).collect();
        out.push(
            Issue::new(
                Code::RoomUnreachable,
                vec![s.id.to_string()],
                &[(
                    "detail",
                    fill(
                        &t.unreachable_through,
                        &[("via", words.join(sikkatu_model::lang::list_sep()))],
                    ),
                )],
            )
            .with_data("reason", json!("through-room"))
            .with_data(
                "via",
                json!(via
                    .iter()
                    .map(|&u| spaces[u].id.to_string())
                    .collect::<Vec<_>>()),
            ),
        );
    }
}

/// The stairs: the steps, the risers of each flight and, from `levels_from` storeys,
/// the width and the slope by the rules of the pack; the flights and their landings
/// (each as long as the stair is wide) inside the rectangle; the rectangle inside a
/// room of both its storeys.
fn stair_issues(p: &Project, norms: &PlanNorms, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let storeys = p.levels.len();
    for s in &p.arch.stairs {
        let lv = |id: &sikkatu_model::LvlId| p.levels.iter().find(|l| &l.id == id);
        let mut reasons: Vec<&str> = Vec::new();
        let (Some(from), Some(to)) = (lv(&s.from), lv(&s.to)) else {
            continue;
        };
        let h = to.elevation_mm.0 - from.elevation_mm.0;
        let n = i64::from(s.risers);
        let b = s.tread_mm.0;
        if h <= 0 || n == 0 {
            reasons.push("levels");
        } else {
            if let Some(st) = norms.step {
                // Whole numbers: riser_min <= h / n <= riser_max.
                if st.riser_max_mm * n < h || h < st.riser_min_mm * n {
                    reasons.push("riser");
                }
                if b < st.tread_min_mm {
                    reasons.push("tread");
                }
            }
            if let Some(f) = norms.flight {
                let parts = flights(s.kind, s.risers, h);
                let max = if parts.len() == 1 {
                    f.risers_max_single
                } else {
                    f.risers_max
                };
                if parts.iter().any(|&k| k < f.risers_min || k > max) {
                    reasons.push("flight");
                }
            }
            if let Some(i) = norms.internal.filter(|i| storeys >= i.levels_from) {
                if s.width_mm.0 < i.width_min_mm {
                    reasons.push("width");
                }
                if h as f64 > i.slope_max * (b * n) as f64 + 1e-9 {
                    reasons.push("slope");
                }
            }
            let (run, across) = stair_extent(s.kind, s.risers, b, s.width_mm.0, h);
            let (w, d) = (
                s.rect.max.0 .0 - s.rect.min.0 .0,
                s.rect.max.1 .0 - s.rect.min.1 .0,
            );
            let (len, side) = match s.start_or_default() {
                StairStart::XMin | StairStart::XMax => (w, d),
                StairStart::YMin | StairStart::YMax => (d, w),
            };
            if len < run || side < across {
                reasons.push("size");
            }
        }
        let (x0, y0, x1, y1) = (
            s.rect.min.0 .0,
            s.rect.min.1 .0,
            s.rect.max.0 .0,
            s.rect.max.1 .0,
        );
        let inside = |lvl: &sikkatu_model::LvlId| {
            p.arch
                .spaces
                .iter()
                .any(|sp| &sp.level == lvl && holds_rect(&sp.contour, x0, y0, x1, y1))
        };
        if !(inside(&s.from) && inside(&s.to)) {
            reasons.push("outside-room");
        }
        if reasons.is_empty() {
            continue;
        }
        let mut limits: Vec<(&str, String)> = Vec::new();
        if let Some(st) = norms.step {
            limits.push(("riser_min", st.riser_min_mm.to_string()));
            limits.push(("riser_max", st.riser_max_mm.to_string()));
            limits.push(("tread_min", st.tread_min_mm.to_string()));
        }
        if let Some(f) = norms.flight {
            limits.push(("risers_min", f.risers_min.to_string()));
            limits.push(("risers_max", f.risers_max.to_string()));
            limits.push(("risers_max_single", f.risers_max_single.to_string()));
        }
        if let Some(i) = norms.internal {
            limits.push(("width_min", i.width_min_mm.to_string()));
            limits.push(("slope", format!("1:{}", one_over(i.slope_max))));
            limits.push(("levels_from", i.levels_from.to_string()));
        }
        let words: Vec<String> = reasons
            .iter()
            .map(|k| {
                let tpl = t
                    .stair_reasons
                    .get(*k)
                    .cloned()
                    .unwrap_or_else(|| k.to_string());
                fill(&tpl, &limits)
            })
            .collect();
        let riser = if n > 0 { h as f64 / n as f64 } else { 0.0 };
        let parts = if n > 0 && h > 0 {
            flights(s.kind, s.risers, h)
        } else {
            Vec::new()
        };
        out.push(
            Issue::new(
                Code::StairGeometry,
                vec![s.id.to_string()],
                &[(
                    "detail",
                    fill(
                        &t.stair,
                        &[
                            ("what", words.join("; ")),
                            ("n", n.to_string()),
                            ("riser", num((riser * 10.0).round() / 10.0)),
                            ("tread", b.to_string()),
                        ],
                    ),
                )],
            )
            .with_data("reasons", json!(reasons))
            .with_data("flights", json!(parts)),
        );
    }
}

/// The underside of what is over a wall of a storey with the top `top` (absolute): the
/// lowest underside of a beam along the wall over `[a, b]` of its line, if the frame has
/// one.
fn beam_under(p: &Project, w: &Wall, top: i64, a: i64, b: i64) -> Option<i64> {
    let l = wall_line(w)?;
    let pos = |id: &sikkatu_model::GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    p.structure
        .beams
        .iter()
        .filter_map(|bm| {
            let bl = p.levels.iter().find(|x| x.id == bm.level)?;
            // A beam higher up, under a pitched roof, is not over the wall.
            let btop = bm.top(bl).0;
            if btop != top {
                return None;
            }
            let (ax, ay, bx, by) = (pos(&bm.a.x)?, pos(&bm.a.y)?, pos(&bm.b.x)?, pos(&bm.b.y)?);
            let (on, lo, hi) = if l.along_x {
                (ay == l.pos && by == l.pos, ax.min(bx), ax.max(bx))
            } else {
                (ax == l.pos && bx == l.pos, ay.min(by), ay.max(by))
            };
            if !on || hi <= a || b <= lo {
                return None;
            }
            let depth = p
                .lib
                .sections
                .iter()
                .find(|s| s.id == bm.section)
                .map(|s| s.h_mm.0)?;
            Some(btop - depth)
        })
        .min()
}

/// Openings clear of the nodes and under the beams.
fn opening_issues(p: &Project, f: &Frame, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let o_rules = opening_rules();
    let clear = o_rules.node_clear_mm;
    let walls: BTreeMap<&str, &Wall> = p.arch.walls.iter().map(|w| (w.id.as_str(), w)).collect();
    for o in &p.arch.openings {
        let Some(w) = walls.get(o.host.as_str()) else {
            continue;
        };
        let Some(l) = wall_line(w) else {
            continue;
        };
        let Some(level) = p.levels.iter().find(|x| x.id == w.level) else {
            continue;
        };
        let (a, b) = l.span_of(o);
        let mut nodes = vec![l.lo, l.hi];
        for &(x, y) in &f.columns {
            let (tt, pp) = if l.along_x { (x, y) } else { (y, x) };
            if pp == l.pos && l.lo < tt && tt < l.hi {
                nodes.push(tt);
            }
        }
        nodes.sort_unstable();
        nodes.dedup();
        let near = nodes
            .iter()
            .filter(|&&c| a - clear < c && c < b + clear)
            .map(|&c| {
                if c <= a {
                    a - c
                } else if c >= b {
                    c - b
                } else {
                    0
                }
            })
            .min();
        if let Some(gap) = near {
            out.push(
                Issue::new(
                    Code::OpeningNearNode,
                    vec![o.id.to_string()],
                    &[(
                        "detail",
                        fill(
                            &t.near_node,
                            &[("gap", gap.to_string()), ("min", clear.to_string())],
                        ),
                    )],
                )
                .with_data("reason", json!("node"))
                .with_data("gap_mm", json!(gap)),
            );
        }
        let top = level.elevation_mm.0 + level.height_mm.0;
        let limit = match beam_under(p, w, top, a, b) {
            Some(u) => u - level.elevation_mm.0,
            None => level.height_mm.0 - o_rules.head_margin_mm,
        };
        if o.head_mm.0 > limit {
            out.push(
                Issue::new(
                    Code::OpeningNearNode,
                    vec![o.id.to_string()],
                    &[(
                        "detail",
                        fill(
                            &t.head_over_beam,
                            &[
                                ("head", o.head_mm.0.to_string()),
                                ("max", limit.to_string()),
                            ],
                        ),
                    )],
                )
                .with_data("reason", json!("head-over-beam"))
                .with_data("max_mm", json!(limit)),
            );
        }
    }
}

/// Areas, widths, the program and the fair shares, for a plan made from the brief.
fn program_issues(p: &Project, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let rules = plan_rules();
    let order = levels_in_order(p);
    let level_no = |id: &str| order.iter().position(|l| l.id.as_str() == id);
    let spaces: BTreeMap<&str, &Space> = p.arch.spaces.iter().map(|s| (s.id.as_str(), s)).collect();
    let program: BTreeSet<&str> = p.brief.program.iter().map(|r| r.id.as_str()).collect();
    let kind = |k| {
        kind_data(k)
            .name(sikkatu_model::lang::current())
            .to_string()
    };
    let mismatch = |ids: Vec<String>, detail: String| {
        Issue::new(Code::ProgramMismatch, ids, &[("detail", detail)])
    };
    for r in &p.brief.program {
        let id = r.id.to_string();
        let Some(s) = spaces.get(r.id.as_str()) else {
            out.push(mismatch(
                vec![id.clone()],
                fill(&t.missing_room, &[("id", id), ("kind", kind(r.kind))]),
            ));
            continue;
        };
        if s.kind != r.kind {
            out.push(mismatch(
                vec![id.clone()],
                fill(
                    &t.wrong_kind,
                    &[
                        ("id", id.clone()),
                        ("want", kind(r.kind)),
                        ("got", kind(s.kind)),
                    ],
                ),
            ));
        }
        if let ProgramLevel::Index(want) = r.level {
            let got = level_no(s.level.as_str());
            if got != Some(usize::from(want)) {
                out.push(mismatch(
                    vec![id.clone()],
                    fill(
                        &t.wrong_level,
                        &[
                            ("id", id.clone()),
                            ("want", (usize::from(want) + 1).to_string()),
                            ("got", got.map_or("?".into(), |g| (g + 1).to_string())),
                        ],
                    ),
                ));
            }
        }
        let a = r.area_m2.value.clone();
        let area = s.net_area_m2.0;
        // A room that may grow in a house larger than its rooms: up to `cap` times its
        // largest area (`area_fill`, PR 3.15).
        let max = if sikkatu_model::program::may_grow(r) {
            a.max.0 * rules.area_fill.cap(r.kind)
        } else {
            a.max.0
        };
        if area < a.min.0 - 1e-9 {
            out.push(Issue::new(
                Code::RoomAreaLow,
                vec![id.clone()],
                &[(
                    "detail",
                    fill(&t.area_low, &[("area", num(area)), ("min", num(a.min.0))]),
                )],
            ));
        }
        // A terrace on a roof takes all of the roof (PR 5.7).
        if area > max + 1e-9 && s.open_sky.is_none() {
            out.push(Issue::new(
                Code::RoomAreaHigh,
                vec![id.clone()],
                &[(
                    "detail",
                    fill(&t.area_high, &[("area", num(area)), ("max", num(max))]),
                )],
            ));
        }
        if let Some((w, d)) = net_dims(p, s) {
            let need = room_min_width_mm(r);
            let got = w.min(d);
            if got < need {
                out.push(Issue::new(
                    Code::RoomWidthLow,
                    vec![id.clone()],
                    &[(
                        "detail",
                        fill(
                            &t.width_low,
                            &[("width", got.to_string()), ("min", need.to_string())],
                        ),
                    )],
                ));
            }
        }
        // Neighbours the brief requires: `must` links and an ensuite with its bedroom.
        let mut musts: Vec<&sikkatu_model::SpcId> = r
            .adjacent
            .iter()
            .filter(|l| l.rel == AdjacencyRule::Must)
            .map(|l| &l.to)
            .collect();
        if let Some(e) = &r.ensuite_of {
            musts.push(e);
        }
        for other in musts {
            let Some(o) = spaces.get(other.as_str()) else {
                continue;
            };
            let len = if o.level == s.level {
                shared_len(&s.contour, &o.contour)
            } else {
                0
            };
            if len < rules.door_mm {
                let (x, y) = if id.as_str() < other.as_str() {
                    (id.clone(), other.to_string())
                } else {
                    (other.to_string(), id.clone())
                };
                let issue = mismatch(
                    vec![x.clone(), y.clone()],
                    fill(
                        &t.not_neighbours,
                        &[
                            ("a", x),
                            ("b", y),
                            ("len", len.to_string()),
                            ("need", rules.door_mm.to_string()),
                        ],
                    ),
                );
                if !out.contains(&issue) {
                    out.push(issue);
                }
            }
        }
    }
    for s in &p.arch.spaces {
        // The generator makes a terrace of every roof of a wing (PR 5.7).
        let added = rules.is_circulation(s.kind) || s.open_sky.is_some();
        if !program.contains(s.id.as_str()) && !added {
            out.push(mismatch(
                vec![s.id.to_string()],
                fill(
                    &t.extra_room,
                    &[("id", s.id.to_string()), ("kind", kind(s.kind))],
                ),
            ));
        }
    }
    // Fair shares, storey by storey, among the rooms of the program.
    for l in &order {
        let rooms: Vec<(&sikkatu_model::ProgramRoom, &Space)> = p
            .brief
            .program
            .iter()
            .filter_map(|r| spaces.get(r.id.as_str()).map(|s| (r, *s)))
            .filter(|(_, s)| s.level == l.id && s.open_sky.is_none())
            .collect();
        if rooms.is_empty() {
            continue;
        }
        let actual: f64 = rooms.iter().map(|(_, s)| s.net_area_m2.0).sum();
        // The rooms that may grow do, as the generator lets them (`area_fill`).
        let grows: Vec<(sikkatu_model::RoomKind, f64, bool)> = rooms
            .iter()
            .map(|(r, _)| {
                (
                    r.kind,
                    r.area_m2.value.target.0,
                    sikkatu_model::program::may_grow(r) && !rules.is_open(r.kind),
                )
            })
            .collect();
        let f = rules.area_fill.factors(&grows, actual);
        let bands: Vec<(f64, f64, f64)> = rooms
            .iter()
            .zip(&f)
            .map(|((r, _), f)| {
                let a = &r.area_m2.value;
                (a.target.0 * f, a.min.0, a.max.0 * f)
            })
            .collect();
        let fair = fair_targets(&bands, actual);
        for ((r, s), f) in rooms.iter().zip(fair) {
            let dev = (s.net_area_m2.0 - f).abs() / f;
            if dev > rules.off_target_share {
                out.push(Issue::new(
                    Code::RoomAreaOffTarget,
                    vec![r.id.to_string()],
                    &[(
                        "detail",
                        fill(
                            &t.off_target,
                            &[
                                ("area", num(s.net_area_m2.0)),
                                ("fair", num(f)),
                                ("pct", num(dev * 100.0)),
                            ],
                        ),
                    )],
                ));
            }
        }
    }
}

/// The rooms with their sun as a list of words: Living room 5 h 10 min and so on.
fn sun_list(sun: &HouseSun) -> String {
    let t = plan_texts();
    let of = |r: &RoomSun| {
        fill(
            &t.sun_room,
            &[("name", r.name.clone()), ("time", sun_time(r.minutes))],
        )
    };
    let all: Vec<String> = sun.rooms.iter().map(of).collect();
    all.join(sikkatu_model::lang::list_sep())
}

/// Minutes as hours and minutes in words, to five minutes below: the way they are counted
/// is good to ten.
fn sun_time(minutes: i64) -> String {
    let t = plan_texts();
    let (h, m) = (minutes / 60, minutes % 60 / 5 * 5);
    let tpl = match (h, m) {
        (_, 0) => &t.sun_hours,
        (0, _) => &t.sun_minutes,
        _ => &t.sun_time,
    };
    fill(tpl, &[("h", h.to_string()), ("m", m.to_string())])
}

/// What the norm wants of the sun and what the house has, by the template `tpl`.
fn sun_words(sun: &HouseSun, tpl: &str) -> String {
    let t = plan_texts();
    let key = format!("{}-{}", sun.zone.month, sun.zone.day);
    fill(
        tpl,
        &[
            ("day", t.sun_days.get(&key).cloned().unwrap_or(key)),
            ("need", sun_time(sun.zone.minutes)),
            ("rooms", sun.home.rooms.to_string()),
            ("have", sun.with(sun.zone.minutes).to_string()),
            ("list", sun_list(sun)),
        ],
    )
}

/// The sun in the rooms of the house of `p` as a sentence, where the norm speaks of it and
/// the house has as much as it wants (PR 3.19).
pub fn sun_sentence(p: &Project) -> Option<String> {
    let norms = PlanNorms::of_project(p);
    let sun = house_sun(p, norms.sun.as_ref()?)?;
    sun.enough()
        .then(|| sun_words(&sun, &plan_texts().sun_fine))
}

/// Fewer rooms with the sun than the norm wants (`insolation`, PR 3.19).
fn sun_issues(sun: &HouseSun, out: &mut Vec<Issue>, stats: &mut BTreeMap<String, f64>) {
    stats.insert("sunny_rooms".to_string(), sun.with(sun.zone.minutes) as f64);
    if sun.enough() {
        return;
    }
    let short = sun.rooms.iter().filter(|r| r.minutes < sun.zone.minutes);
    out.push(
        Issue::new(
            Code::PlanNoSun,
            short.map(|r| r.id.to_string()).collect(),
            &[("detail", sun_words(sun, &plan_texts().sun))],
        )
        .with_data("rule", json!(crate::sun::RULE))
        .with_data("need_minutes", json!(sun.zone.minutes))
        .with_data("need_rooms", json!(sun.home.rooms))
        .with_data(
            "minutes",
            json!(sun
                .rooms
                .iter()
                .map(|r| (r.id.to_string(), r.minutes))
                .collect::<BTreeMap<String, i64>>()),
        ),
    );
}

/// Whether the plan was made from the brief, so the program applies.
pub fn program_applies(p: &Project) -> bool {
    p.arch.derived_from.is_some() && !p.brief.program.is_empty()
}

/// Every finding of the check and its counts, by the rules of the norm package of `p`.
pub fn plan_issues(p: &Project) -> (Vec<Issue>, BTreeMap<String, f64>) {
    plan_issues_with(p, &PlanNorms::of_project(p))
}

/// Every finding of the check and its counts, by the thresholds `norms`.
pub fn plan_issues_with(p: &Project, norms: &PlanNorms) -> (Vec<Issue>, BTreeMap<String, f64>) {
    let mut out = Vec::new();
    let mut stats = BTreeMap::new();
    stats.insert("rooms".to_string(), p.arch.spaces.len() as f64);
    if p.arch.spaces.is_empty() && p.arch.walls.is_empty() {
        return (out, stats);
    }
    let c = cells(p);
    layout_issues(&c, &mut out);
    site_issues(p, &mut out);
    grid_issues(p, &mut out);
    let f = light_frame(&p.levels, &p.grid, &p.arch, &frame_rules());
    frame_issues(&f, &mut out, &mut stats);
    if program_applies(p) {
        program_issues(p, &mut out);
    }
    daylight_issues(p, norms, &mut out);
    if let Some(sun) = norms.sun.as_ref().and_then(|n| house_sun(p, n)) {
        sun_issues(&sun, &mut out, &mut stats);
    }
    reach_issues(p, &mut out);
    stair_issues(p, norms, &mut out);
    opening_issues(p, &f, &mut out);
    crate::whole::whole_issues(p, &mut out);
    crate::terrace::terrace_issues(p, &mut out);
    stats.insert(
        "program_checked".to_string(),
        if program_applies(p) { 1.0 } else { 0.0 },
    );
    sikkatu_model::sort_issues(&mut out);
    (out, stats)
}

/// The hard requirements of phase 3 and the warnings of a plan.
pub struct PlanCheck;

impl Check for PlanCheck {
    fn id(&self) -> &'static str {
        PLAN
    }

    fn scope(&self) -> Scope {
        Scope::Plan
    }

    fn codes(&self) -> Vec<Code> {
        vec![
            Code::PlanRoomOverlap,
            Code::PlanGap,
            Code::PlanOutsideBuildable,
            Code::RoomAreaLow,
            Code::RoomAreaHigh,
            Code::RoomWidthLow,
            Code::WallOffGrid,
            Code::PlanFootprintMismatch,
            Code::ProgramMismatch,
            Code::TerraceUnsound,
            Code::SpanOverLimit,
            Code::RoomAreaOffTarget,
            Code::ColumnInRoom,
            Code::RoomNoDaylight,
            Code::PlanNoSun,
            Code::RoomUnreachable,
            Code::RoomFromOutside,
            Code::StairGeometry,
            Code::OpeningNearNode,
            Code::WallMissing,
            Code::WallHeightMismatch,
            Code::RoomAreaMismatch,
            Code::RoofMisplaced,
            Code::DoorToVoid,
        ]
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let p = ctx.model;
        let (issues, stats) = plan_issues_with(p, &PlanNorms::of(ctx.rules));
        CheckReport {
            check: PLAN,
            scope: Scope::Plan,
            model_hash: p.model_hash().ok(),
            issues,
            stats,
        }
    }
}

/// The id of the check of a plan that no longer follows its brief.
pub const STALE_PLAN: &str = "stale-plan";

/// The finding `stale-plan` of a plan made from inputs that have changed since:
/// `arch.derived_from` is not the `plan_inputs_hash` of the project (PR 3.15: a late
/// note or answer that the plan does not depend on leaves it current), nor, for a plan
/// made before, the `content_hash` of the brief.
pub fn stale_plan_issues(p: &Project) -> Vec<Issue> {
    let Some(from) = &p.arch.derived_from else {
        return Vec::new();
    };
    let Ok(now) = sikkatu_model::plan_inputs_hash(p) else {
        return Vec::new();
    };
    if &now == from || content_hash(&p.brief).is_ok_and(|b| &b == from) {
        return Vec::new();
    }
    vec![Issue::new(
        Code::StalePlan,
        Vec::new(),
        &[("detail", plan_texts().stale.clone())],
    )
    .with_data("block", json!("arch"))
    .with_data("derived_from", json!(from.as_str()))
    .with_data("inputs", json!(now.as_str()))]
}

/// Whether each block was built from the current inputs; in phase 3 the plan against
/// the brief (the frame and the loads join with phase 4).
pub struct StalePlanCheck;

impl Check for StalePlanCheck {
    fn id(&self) -> &'static str {
        STALE_PLAN
    }

    fn scope(&self) -> Scope {
        Scope::Plan
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::StalePlan]
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let p = ctx.model;
        CheckReport {
            check: STALE_PLAN,
            scope: Scope::Plan,
            model_hash: p.model_hash().ok(),
            issues: stale_plan_issues(p),
            stats: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::catalog::opening_rules;
    use sikkatu_model::from_json_str;
    use sikkatu_model::program::{stair_rules, stair_shapes};
    use sikkatu_model::{RoomKind, StairKind};

    /// The numbers the generator builds by (`data/stairs.json`, `data/openings.json`)
    /// keep within the rules of the pack the check holds them to.
    #[test]
    fn the_generator_keeps_within_the_norms() {
        let pack = RulePack::built_in("sp-ru").unwrap().as_ref().unwrap();
        let n = PlanNorms::of(pack);
        assert_eq!(n, PlanNorms::of_project(&house("house-a")));
        let (st, fl, inside) = (n.step.unwrap(), n.flight.unwrap(), n.internal.unwrap());
        let s = stair_rules();
        assert!(st.riser_min_mm <= s.riser_max_mm && s.riser_max_mm <= st.riser_max_mm);
        assert!(s.tread_min_mm >= st.tread_min_mm);
        assert!(s.slope_max <= inside.slope_max);
        assert!(s.flight_width_mm >= inside.width_min_mm);
        assert!(s.flight_risers_max <= fl.risers_max);
        assert!(s.flight_risers_max_single <= fl.risers_max_single);
        assert!(opening_rules().daylight_ratio >= n.daylight_ratio.unwrap());
        // Every storey height from 2.5 m to 4 m gives a stair the check passes.
        for h in (2500..=4000).step_by(100) {
            let sh = stair_shapes(h);
            let n_r = sh.risers;
            assert!(
                st.riser_max_mm * n_r >= h && h >= st.riser_min_mm * n_r,
                "{h}"
            );
            assert!(sh.tread_mm >= st.tread_min_mm, "{h}");
            assert!(
                h as f64 <= inside.slope_max * (sh.tread_mm * n_r) as f64,
                "{h}"
            );
            for kind in [StairKind::Straight, StairKind::UShape] {
                let parts = flights(kind, n_r as u32, h);
                let max = if parts.len() == 1 {
                    fl.risers_max_single
                } else {
                    fl.risers_max
                };
                assert!(
                    parts.iter().all(|&k| fl.risers_min <= k && k <= max),
                    "{h} {kind:?} {parts:?}"
                );
            }
        }
    }

    fn house(name: &str) -> Project {
        let text = std::fs::read_to_string(format!(
            "{}/../tests/fixtures/{name}/project.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        from_json_str(&text).unwrap()
    }

    #[test]
    fn the_houses_drawn_by_hand_pass() {
        for name in ["house-a", "house-b"] {
            let p = house(name);
            let (issues, stats) = plan_issues(&p);
            assert!(issues.is_empty(), "{name}: {issues:?}");
            assert_eq!(stats["program_checked"], 0.0);
            assert!(stats["columns"] >= 12.0, "{name}");
        }
    }

    /// A kitchen needs daylight, as the rooms one lives in do (SP 55.13330.2016, clause
    /// 9.18: the living rooms and the kitchens); a bathroom does not (PR 3.15).
    #[test]
    fn a_kitchen_needs_daylight() {
        let mut p = house("house-a");
        let kitchen = p.arch.spaces.iter().find(|s| s.kind == RoomKind::Kitchen);
        let kitchen = kitchen.unwrap().clone();
        assert!(needs_daylight(&p, &kitchen));
        let bathroom = p.arch.spaces.iter().find(|s| s.kind == RoomKind::Bathroom);
        assert!(!needs_daylight(&p, bathroom.unwrap()));
        // Its windows taken away: too few windows.
        let all = daylight_mm2(&p, &kitchen);
        assert!(all > 0);
        let ids: Vec<String> = p
            .arch
            .openings
            .iter()
            .filter(|o| {
                let mut q = p.clone();
                q.arch.openings.retain(|x| x.id != o.id);
                daylight_mm2(&q, &kitchen) < all
            })
            .map(|o| o.id.to_string())
            .collect();
        p.arch.openings.retain(|o| !ids.contains(&o.id.to_string()));
        let (issues, _) = plan_issues(&p);
        let dark: Vec<&Vec<String>> = issues
            .iter()
            .filter(|i| i.code == Code::RoomNoDaylight)
            .map(|i| &i.ids)
            .collect();
        assert_eq!(dark, vec![&vec![kitchen.id.to_string()]]);
    }

    /// The bathroom upstairs entered only through a bedroom: `through-room`, by way of
    /// that bedroom (the sample `room-unreachable`); from its bedroom as the ensuite of
    /// the brief it is right. A kitchen without its door: `no-way`.
    #[test]
    fn a_bathroom_through_a_bedroom() {
        let mut p = house("house-a");
        let o = p
            .arch
            .openings
            .iter_mut()
            .find(|o| o.id.as_str() == "opn-14")
            .unwrap();
        o.host = sikkatu_model::WalId::new(31);
        o.offset_mm = sikkatu_model::Mm(1100);
        let (issues, _) = plan_issues(&p);
        assert_eq!(issues.len(), 1, "{issues:?}");
        let i = &issues[0];
        assert_eq!(
            (i.code, i.ids.clone()),
            (Code::RoomUnreachable, vec!["spc-9".to_string()])
        );
        let data = i.data.as_ref().unwrap();
        assert_eq!(data["reason"], json!("through-room"));
        assert_eq!(data["via"], json!(["spc-8"]));
        let spaces = p.arch.spaces.clone();
        let ensuite = BTreeMap::from([(8usize, 7usize)]);
        assert_eq!(spaces[8].id.as_str(), "spc-9");
        assert!(may_enter(&p, &ensuite, 7, 8) && !may_enter(&p, &ensuite, 8, 7));
        assert!(!may_enter(&p, &BTreeMap::new(), 7, 8));
        // Without the door of the kitchen: no way at all.
        let mut p = house("house-a");
        p.arch.openings.retain(|o| o.id.as_str() != "opn-3");
        let (issues, _) = plan_issues(&p);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].ids, vec!["spc-3".to_string()]);
        assert_eq!(issues[0].data.as_ref().unwrap()["reason"], json!("no-way"));
    }

    #[test]
    fn net_sizes_and_shared_sides() {
        let p = house("house-a");
        let kitchen = p
            .arch
            .spaces
            .iter()
            .find(|s| s.id.as_str() == "spc-3")
            .unwrap();
        // 3000 x 3600 by axes; an internal wall of 100 on the west and the north, outside
        // walls of 200 on the east and the south.
        assert_eq!(net_dims(&p, kitchen), Some((2850, 3450)));
        let bath = p
            .arch
            .spaces
            .iter()
            .find(|s| s.id.as_str() == "spc-4")
            .unwrap();
        assert_eq!(shared_len(&kitchen.contour, &bath.contour), 3000);
    }

    /// A room that is not a rectangle is measured by its body, the largest rectangle in
    /// it (PR 3.14): an L of two wings by the larger wing, a room with a niche without
    /// the niche.
    #[test]
    fn a_room_that_is_not_a_rectangle_is_measured_by_its_body() {
        let xy = |v: &[(i64, i64)]| -> Vec<sikkatu_model::Xy> {
            v.iter()
                .map(|&(x, y)| sikkatu_model::Xy::new(x, y))
                .collect()
        };
        let l = xy(&[
            (0, 0),
            (6000, 0),
            (6000, 2000),
            (2000, 2000),
            (2000, 5000),
            (0, 5000),
        ]);
        assert_eq!(body_of(&l), Some(Rect::new(0, 0, 6000, 2000)));
        // Two equal wings: the first by its sides.
        let l = xy(&[
            (0, 0),
            (6000, 0),
            (6000, 2000),
            (2000, 2000),
            (2000, 6000),
            (0, 6000),
        ]);
        assert_eq!(body_of(&l), Some(Rect::new(0, 0, 2000, 6000)));
        let niche = xy(&[
            (0, 0),
            (4000, 0),
            (4000, 1000),
            (4500, 1000),
            (4500, 2000),
            (4000, 2000),
            (4000, 3000),
            (0, 3000),
        ]);
        assert_eq!(body_of(&niche), Some(Rect::new(0, 0, 4000, 3000)));
        assert_eq!(body_of(&xy(&[(0, 0), (10, 0), (0, 10)])), None);
        // The kitchen of house-a with a wing into the bathroom: its body is the kitchen
        // as it was, its sides less half the walls along them.
        let mut p = house("house-a");
        let k = p
            .arch
            .spaces
            .iter_mut()
            .find(|s| s.id.as_str() == "spc-3")
            .unwrap();
        k.contour = xy(&[
            (9600, 4000),
            (12600, 4000),
            (12600, 7600),
            (11100, 7600),
            (11100, 9100),
            (9600, 9100),
        ]);
        let k = p.arch.spaces.iter().find(|s| s.id.as_str() == "spc-3");
        assert_eq!(net_dims(&p, k.unwrap()), Some((2850, 3450)));
    }
}
