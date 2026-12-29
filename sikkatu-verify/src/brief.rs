// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `brief`: what the user asked for in words and the plan does not do
//! (PR 3.14). A requirement comes from a fact of the brief whose source is the user; each
//! one the plan does not meet is the error `brief-unmet` with the user's words in
//! `quote`, so neither `verify.all` nor the dialogue calls such a plan free of errors.
//!
//! - The area of the house (`total_area_m2`): within `area_share` of the area named, the
//!   area of each storey within the inner faces of its outside walls around the rooms
//!   that are not open (a terrace, a carport), as the area of a house is measured for
//!   its registration ([`house_area_m2`]).
//! - No daylight (`daylight: false`): no window or glazed door in the outside walls of
//!   the room.
//! - A window down to the floor (`glazing.to_floor`): a window or glazed door with its
//!   sill at most `floor_sill_mm` above the floor, on the facade the user names when they
//!   name one (with no window on that facade at all, the facade is the one finding).
//! - The facade of the windows (`glazing.side`): a window or glazed door of the room on
//!   that facade. The front is the side of the entrance of the plan (the brief's
//!   `entry_side` without one); the back is the side opposite.
//! - The sides of the windows (`glazing.sides`, PR 3.15): windows or glazed doors on at
//!   least that many sides of the room.
//! - The share of glass (`glazing.share`, PR 3.15): the widths of the windows and glazed
//!   doors on the sides the user names (as many as `sides`, the facade named first, then
//!   the sides with the most glass), all the outside walls without a number of sides, are
//!   that share of the length of the outside walls there, `share_slack` of it less: the
//!   ends of the walls and the columns keep their clearance from every window.
//! - A second light (`double_height`): the storey above leaves at least `open_share` of
//!   the room without a floor, and every stretch where a room of that storey meets the
//!   opening has a wall at least `railing_mm` high on it, the guard of the gallery
//!   (SP 55.13330.2016, clause 8.3).
//! - A `must` link the user named: a door, an open stretch or the stair between the two
//!   rooms ([`passages`]).
//! - A living room: when the user has not refused one and the program has none, the plan
//!   has one all the same.
//!
//! The storey of a room and the least area of a room the user names stay with the check
//! `plan` (`program-mismatch`, `room-area-low`): they are errors there already, the
//! generator keeps no variant with them and an edit that makes one is rolled back. The
//! numbers and the words are in `data/brief_check.json`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sikkatu_geom::ortho::{is_orthogonal, minus, or, Raster};
use sikkatu_geom::Poly;
use sikkatu_model::input::num;
use sikkatu_model::program::plan_rules;
use sikkatu_model::units::poly;
use sikkatu_model::{
    AdjacencyRule, Code, EavesWish, Facade, FootprintShape, Issue, Mm, Opening, OpeningKind,
    Project, RoofKind, RoofWishKind, RoomKind, Side, Source, Space, YardWish,
};

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::layout::{holds_point, room_sides, wall_line, RoomSide};
use crate::plan::{
    fill, glazed, levels_in_order, passages, program_applies, roof_name, roof_top, wall_half,
};

/// The id of the check.
pub const BRIEF: &str = "brief";

#[derive(Deserialize)]
struct Rules {
    #[allow(dead_code)]
    note: String,
    area_share: f64,
    floor_sill_mm: i64,
    open_share: f64,
    railing_mm: i64,
    share_slack: f64,
}

/// The words of the check in the language of the call (`data/texts_<lang>.json`, object
/// `brief_check`, PR 3.17).
fn texts() -> &'static Texts {
    static T: sikkatu_model::lang::ByLang<Texts> = sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Texts, "brief_check", &T)
}

/// The words for a feature of the brief (`pool`), as the summary names it; the user's own
/// for one the program has no name for (PR 3.16).
fn feature_name(key: &str) -> String {
    static T: sikkatu_model::lang::ByLang<BTreeMap<String, String>> =
        sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Summary, "feature_names", &T)
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

#[derive(Deserialize)]
struct Texts {
    area: String,
    area_hint: String,
    dark: String,
    dark_hint: String,
    to_floor: String,
    to_floor_hint: String,
    facade: String,
    facade_hint: String,
    sides: String,
    sides_hint: String,
    share: String,
    share_hint: String,
    #[serde(rename = "where")]
    where_: String,
    single_storey: String,
    covered: String,
    railing: String,
    double_hint: String,
    passage: String,
    passage_hint: String,
    living: String,
    living_quote: String,
    living_hint: String,
    explain: String,
    times: String,
    levels: String,
    entry: String,
    storey_height: String,
    roof: String,
    /// How far its eaves go and how high its top is, beside its name.
    roof_eaves: String,
    roof_top: String,
    /// The outline of the plan is another than the one asked for: no rectangle, no L, no U; where
    /// its yard is open to (PR 5.7).
    shape_rect: String,
    shape_l: String,
    shape_u: String,
    yard: String,
    footprint: String,
    refused: String,
    unchecked: String,
    more: String,
    what: BTreeMap<String, String>,
    facades: BTreeMap<String, String>,
}

/// How far the area of the house may be from the one the user names (`area_share`).
pub fn area_share() -> f64 {
    rules().area_share
}

/// The least share of a room two storeys high the storey above leaves without a floor
/// (`open_share`): the generator cuts the opening at least this large (PR 3.15).
pub fn open_share() -> f64 {
    rules().open_share
}

/// The least height of the guard of a gallery along the opening over a room two storeys
/// high (`railing_mm`, SP 55.13330.2016, clause 8.3).
pub fn railing_mm() -> i64 {
    rules().railing_mm
}

fn rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/brief_check.json"))
            .expect("data/brief_check.json holds the numbers and the words of the check brief")
    })
}

/// The kinds of requirements, in the order of the explanation of a variant.
const KINDS: [&str; 9] = [
    "area",
    "dark",
    "to_floor",
    "facade",
    "sides",
    "share",
    "double_height",
    "passage",
    "living",
];

/// Whether the roof of the plan is the one of the wish `f`, and what it is where it is not:
/// its kind; but for a flat one, that has none to see, its slopes; its eaves; its height.
fn roof_wish(p: &Project, f: &sikkatu_model::RoofWish) -> (bool, String) {
    let t = texts();
    let Some(r) = p.arch.roofs.first() else {
        let any = f.kind == RoofWishKind::Any;
        return (any, fill(&t.roof, &[("have", String::new())]));
    };
    let flat = r.kind == RoofKind::Flat;
    let kind = match f.kind {
        RoofWishKind::Any => true,
        RoofWishKind::Gable => r.kind == RoofKind::Gable,
        RoofWishKind::Hip => r.kind == RoofKind::Hip,
        RoofWishKind::Shed => r.kind == RoofKind::Shed,
        RoofWishKind::Flat => flat,
    };
    let slope = f.slope_deg.is_none_or(|d| r.slope_deg == d);
    let edge = f.edge.as_ref().is_none_or(|e| {
        let of = r.edge.map_or(r.slope_deg, |x| x.slope_deg);
        let steps = sikkatu_model::catalog::roof_rules().eaves.step_mm;
        let wide = |w: Mm| {
            r.edge
                .is_some_and(|x| (r.overhang_mm.0 + x.depth_mm.0 - w.0).abs() < steps)
        };
        let same = e.slope_deg.is_some_and(|d| d == r.slope_deg);
        same || e.slope_deg.map_or(r.edge.is_some(), |d| d == of) && e.width_mm.is_none_or(wide)
    });
    let face = sikkatu_model::facade::outside_mm(p);
    // That of the data is from the axis of a bare wall.
    let past = face - plan_rules().wall_external_mm / 2;
    let usual = sikkatu_model::catalog::roof_rules().of(r.kind).overhang_mm + past;
    let eaves = f.overhang_mm.is_none_or(|o| r.overhang_mm.0 - face == o.0)
        && match f.eaves {
            Some(EavesWish::Short) => r.overhang_mm.0 < usual,
            Some(EavesWish::Long) => r.overhang_mm.0 > usual,
            None => true,
        };
    let top = roof_top(p, r);
    let low = f.top_mm.is_none_or(|m| top <= m.0 as f64);
    let ok = kind && (flat || slope && edge) && eaves && low;
    let mut have = vec![roof_name(r)];
    if !eaves {
        let m = num((r.overhang_mm.0 - face) as f64 / 1000.0);
        have.push(fill(&t.roof_eaves, &[("m", m)]));
    }
    if !low {
        let m = num((top / 100.0).round() / 10.0);
        have.push(fill(&t.roof_top, &[("m", m)]));
    }
    let have = have.join(sikkatu_model::lang::list_sep());
    (ok, fill(&t.roof, &[("have", have)]))
}

/// The corner missing in the outline of the lowest storey of `p`, as the way from the middle
/// of the box round its rooms to the middle of what is missing in it: the yard of an L (PR
/// 5.7). None for a rectangle; `closed` rooms are those without a terrace and a carport.
fn yard_of(p: &Project, closed: bool) -> Option<(f64, f64)> {
    let ground = &levels_in_order(p).first()?.id;
    let open = |k: RoomKind| closed && plan_rules().is_open(k);
    let rooms: Vec<sikkatu_geom::Poly> = p
        .arch
        .spaces
        .iter()
        .filter(|s| &s.level == ground && !open(s.kind))
        .map(|s| poly(&s.contour))
        .collect();
    let all = || rooms.iter().flat_map(|r| r.points().iter());
    let (x0, x1) = (all().map(|q| q.x).min()?, all().map(|q| q.x).max()?);
    let (y0, y1) = (all().map(|q| q.y).min()?, all().map(|q| q.y).max()?);
    let whole = (x1 - x0) as f64 * (y1 - y0) as f64;
    let have: f64 = rooms.iter().map(|r| r.area() as f64).sum();
    // Less than a hundredth missing is the rounding of a sketch.
    if whole - have <= whole / 100.0 {
        return None;
    }
    // The middle of the rooms, by their areas, lies away from what is missing.
    let (mut mx, mut my) = (0.0, 0.0);
    for r in &rooms {
        let (cx, cy) = middle(r);
        mx += cx * r.area() as f64;
        my += cy * r.area() as f64;
    }
    let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    let k = 1.0 / (whole - have);
    Some(((cx * whole - mx) * k - cx, (cy * whole - my) * k - cy))
}

/// Whether the lowest storey of `p` is a U: one piece with a yard in the middle of a side of it, two
/// corners turned inwards one after the other (PR 5.7).
fn two_wings(p: &Project) -> bool {
    let order = levels_in_order(p);
    let ground = order.first().map(|l| &l.id);
    let rooms = p.arch.spaces.iter();
    let rooms = rooms.filter(|s| Some(&s.level) == ground && !plan_rules().is_open(s.kind));
    let rooms: Vec<Poly> = rooms.map(|s| poly(&s.contour)).collect();
    if !rooms.iter().all(is_orthogonal) {
        return false;
    }
    let ras = Raster::new(&rooms.iter().collect::<Vec<_>>(), &[]);
    let whole = rooms
        .iter()
        .fold(ras.empty(), |all, r| or(&all, &ras.mask(r)));
    let Some(ring) = ras.outline(&whole) else {
        return false;
    };
    let v = ring.points();
    let n = v.len();
    let turn = |k: usize| {
        let (a, b, c) = (v[(k + n - 1) % n], v[k], v[(k + 1) % n]);
        (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x)
    };
    let inwards: Vec<usize> = (0..n).filter(|k| turn(*k) < 0).collect();
    matches!(inwards[..], [i, j] if n == 8 && (j - i == 1 || (i, j) == (0, n - 1)))
}

/// The centre of the area of `r`.
fn middle(r: &sikkatu_geom::Poly) -> (f64, f64) {
    let v = r.points();
    let (x0, y0) = v.first().map_or((0, 0), |q| (q.x, q.y));
    let (mut a, mut mx, mut my) = (0.0, 0.0, 0.0);
    for (i, p) in v.iter().enumerate() {
        let q = v[(i + 1) % v.len()];
        let (px, py) = ((p.x - x0) as f64, (p.y - y0) as f64);
        let (qx, qy) = ((q.x - x0) as f64, (q.y - y0) as f64);
        let c = px * qy - qx * py;
        a += c;
        mx += (px + qx) * c;
        my += (py + qy) * c;
    }
    (x0 as f64 + mx / (3.0 * a), y0 as f64 + my / (3.0 * a))
}

/// Whether the yard on the way `at` from the middle of the house looks where the user wants
/// it: to the sun, in the south north of the equator, away from it, or not to the road.
fn yard_wish(p: &Project, wish: YardWish, at: (f64, f64)) -> bool {
    let t = p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0);
    let t = t / 180.0 * core::f64::consts::PI;
    let to_north = at.1 * libm::cos(t) - at.0 * libm::sin(t);
    let south = p.site.utm_origin.as_ref();
    let south = south.is_some_and(|o| o.value.hemisphere == sikkatu_model::Hemisphere::S);
    let sunny = if south { to_north } else { -to_north };
    match wish {
        YardWish::Sun => sunny > 0.0,
        YardWish::Shade => sunny < 0.0,
        YardWish::Away => match p.brief.entry_side.as_ref().map(|e| e.value) {
            Some(Side::S) => at.1 > 0.0,
            Some(Side::N) => at.1 < 0.0,
            Some(Side::W) => at.0 > 0.0,
            Some(Side::E) => at.0 < 0.0,
            None => true,
        },
    }
}

/// The words of the user behind a fact.
fn said(s: &Source) -> Option<&str> {
    match s {
        Source::User { quote, .. } => Some(quote.as_str()),
        _ => None,
    }
}

fn unmet(kind: &str, ids: Vec<String>, quote: &str, detail: String, hint: &str) -> Issue {
    Issue::new(
        Code::BriefUnmet,
        ids,
        &[
            ("quote", quote.to_string()),
            ("detail", detail),
            ("hint", hint.to_string()),
        ],
    )
    .with_data("requirement", json!(kind))
    .with_data("quote", json!(quote))
}

/// The side an outside wall of a room faces: away from the room.
fn facing(sd: &RoomSide) -> Side {
    match (sd.along_x, sd.inside_high) {
        (true, true) => Side::S,
        (true, false) => Side::N,
        (false, true) => Side::W,
        (false, false) => Side::E,
    }
}

fn opposite(s: Side) -> Side {
    match s {
        Side::N => Side::S,
        Side::S => Side::N,
        Side::E => Side::W,
        Side::W => Side::E,
    }
}

fn side_key(s: Side) -> &'static str {
    match s {
        Side::N => "N",
        Side::E => "E",
        Side::S => "S",
        Side::W => "W",
    }
}

/// The openings in the outside walls of `s` and the side each faces.
fn outer_openings<'a>(p: &'a Project, s: &Space) -> Vec<(&'a Opening, Side)> {
    let sides = room_sides(&s.contour);
    let mut out = Vec::new();
    for o in &p.arch.openings {
        let Some(w) = p
            .arch
            .walls
            .iter()
            .find(|w| w.id == o.host && w.level == s.level && w.external)
        else {
            continue;
        };
        let Some(l) = wall_line(w) else { continue };
        let (a, b) = l.span_of(o);
        if let Some(sd) = sides
            .iter()
            .find(|sd| sd.along_x == l.along_x && sd.pos == l.pos && sd.lo <= a && b <= sd.hi)
        {
            out.push((o, facing(sd)));
        }
    }
    out
}

/// The sides of the world in a fixed order, for tables by side.
const SIDES: [Side; 4] = [Side::N, Side::E, Side::S, Side::W];

fn side_index(s: Side) -> usize {
    match s {
        Side::N => 0,
        Side::E => 1,
        Side::S => 2,
        Side::W => 3,
    }
}

/// The length of the outside walls of `s` on each side it faces, by [`side_index`]
/// (PR 3.15).
fn outer_lengths(p: &Project, s: &Space) -> [i64; 4] {
    let lines: Vec<_> = p
        .arch
        .walls
        .iter()
        .filter(|w| w.level == s.level && w.external)
        .filter_map(wall_line)
        .collect();
    let mut out = [0i64; 4];
    for sd in room_sides(&s.contour) {
        let len: i64 = lines
            .iter()
            .filter(|l| l.along_x == sd.along_x && l.pos == sd.pos)
            .map(|l| (l.hi.min(sd.hi) - l.lo.max(sd.lo)).max(0))
            .sum();
        out[side_index(facing(&sd))] += len;
    }
    out
}

/// The side of the entrance: the door in an outside wall of the lowest storey into a
/// hall, a corridor, a living or a dining room before any other (a glazed door opens
/// onto a terrace, not into the house), else the side the brief names.
pub fn front(p: &Project) -> Option<Side> {
    let lowest = levels_in_order(p).first().map(|l| l.id.clone());
    let order = [
        RoomKind::Hall,
        RoomKind::Corridor,
        RoomKind::Living,
        RoomKind::Dining,
    ];
    let mut best: Option<(usize, usize, Side)> = None;
    for s in p
        .arch
        .spaces
        .iter()
        .filter(|s| Some(&s.level) == lowest.as_ref())
    {
        let rank = order
            .iter()
            .position(|&k| k == s.kind)
            .unwrap_or(order.len());
        for (o, side) in outer_openings(p, s) {
            if o.kind != OpeningKind::Door || glazed(p, o) {
                continue;
            }
            let at = p
                .arch
                .openings
                .iter()
                .position(|x| x.id == o.id)
                .unwrap_or(0);
            if best.is_none_or(|(r, k, _)| (rank, at) < (r, k)) {
                best = Some((rank, at, side));
            }
        }
    }
    best.map(|(_, _, s)| s)
        .or_else(|| p.brief.entry_side.as_ref().map(|e| e.value))
}

fn facade_side(p: &Project, f: Facade) -> Option<Side> {
    match f {
        Facade::N => Some(Side::N),
        Facade::E => Some(Side::E),
        Facade::S => Some(Side::S),
        Facade::W => Some(Side::W),
        Facade::Front => front(p),
        Facade::Back => front(p).map(opposite),
    }
}

fn facade_key(f: Facade) -> &'static str {
    match f {
        Facade::N => "N",
        Facade::E => "E",
        Facade::S => "S",
        Facade::W => "W",
        Facade::Front => "front",
        Facade::Back => "back",
    }
}

/// The area of the house the way the brief names it: storey by storey, the area within
/// the inner faces of the outside walls around the rooms that are not open (a terrace,
/// a carport), with the inner walls; a second light counts on its lowest storey only.
/// The outline of the rooms by the axes less the strip of half the outside wall along
/// its perimeter: `A - P h + 4 h^2` for each piece (less `4 h^2` for each hole), `h` the
/// half thickness of the outside walls of the storey by their length. A storey with a
/// slanted contour counts the net areas of its rooms.
pub fn house_area_m2(p: &Project) -> f64 {
    let rules = plan_rules();
    let mut total = 0.0;
    for l in levels_in_order(p) {
        let rooms: Vec<&Space> = p
            .arch
            .spaces
            .iter()
            .filter(|s| s.level == l.id && !rules.is_open(s.kind))
            .collect();
        let polys: Vec<Poly> = rooms.iter().map(|s| poly(&s.contour)).collect();
        if rooms.is_empty() {
            continue;
        }
        if polys.iter().any(|q| !is_orthogonal(q)) {
            total += rooms.iter().map(|s| s.net_area_m2.0).sum::<f64>();
            continue;
        }
        let refs: Vec<&Poly> = polys.iter().collect();
        let ras = Raster::new(&refs, &[]);
        let m = polys
            .iter()
            .fold(ras.empty(), |acc, q| or(&acc, &ras.mask(q)));
        let area = ras.area(&m) as f64;
        let (nx, ny) = ras.dims();
        let on = |i: i64, j: i64| {
            i >= 0
                && j >= 0
                && (i as usize) < nx
                && (j as usize) < ny
                && m[j as usize * nx + i as usize]
        };
        let mut perimeter = 0.0;
        for (k, _) in m.iter().enumerate().filter(|(_, &c)| c) {
            let (i, j) = ((k % nx) as i64, (k / nx) as i64);
            let c = ras.cell(k);
            for (di, dj, len) in [
                (-1, 0, c.height()),
                (1, 0, c.height()),
                (0, -1, c.width()),
                (0, 1, c.width()),
            ] {
                if !on(i + di, j + dj) {
                    perimeter += len as f64;
                }
            }
        }
        let (mut run, mut thick) = (0i64, 0i64);
        for w in p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == l.id && w.external)
        {
            if let Some(line) = wall_line(w) {
                run += line.len();
                thick += line.len() * wall_half(p, w);
            }
        }
        let h = if run > 0 {
            thick as f64 / run as f64
        } else {
            rules.wall_external_mm as f64 / 2.0
        };
        let rings = ras.pieces(&m) as f64 - ras.pieces(&ras.holes(&m)) as f64;
        total += (area - perimeter * h + 4.0 * h * h * rings) / 1e6;
    }
    total
}

/// The rooms of the storey above `s`, the share of `s` they leave open, and the
/// stretches where one of them meets the opening without a guard as high as `railing`:
/// `None` when a contour is not orthogonal (the check of the model judges it).
fn opening_above<'a>(
    p: &'a Project,
    s: &Space,
    up: &[&'a Space],
    railing: i64,
) -> Option<(f64, Vec<&'a Space>)> {
    let ps: Poly = poly(&s.contour);
    let ups: Vec<Poly> = up.iter().map(|u| poly(&u.contour)).collect();
    if !is_orthogonal(&ps) || ups.iter().any(|q| !is_orthogonal(q)) {
        return None;
    }
    let mut all: Vec<&Poly> = vec![&ps];
    all.extend(ups.iter());
    let ras = Raster::new(&all, &[]);
    let room = ras.mask(&ps);
    let covered = ups
        .iter()
        .fold(ras.empty(), |acc, q| or(&acc, &ras.mask(q)));
    let total = ras.area(&room);
    if total == 0 {
        return None;
    }
    let open = ras.area(&minus(&room, &covered)) as f64 / total as f64;
    // Where a room above meets the opening: a stretch of one of its sides with the room
    // below just across it and no room of the storey above there.
    let mut cuts: BTreeSet<i64> = BTreeSet::new();
    for c in std::iter::once(&s.contour).chain(up.iter().map(|u| &u.contour)) {
        for v in c {
            cuts.insert(v.0 .0);
            cuts.insert(v.1 .0);
        }
    }
    let level = up.first().map(|u| u.level.clone());
    let guards: Vec<_> = p
        .arch
        .walls
        .iter()
        .filter(|w| Some(&w.level) == level.as_ref() && w.least_height().0 >= railing)
        .filter_map(wall_line)
        .collect();
    let mut bare: Vec<&Space> = Vec::new();
    for u in up {
        let mut unguarded = false;
        for sd in room_sides(&u.contour) {
            let across = if sd.inside_high {
                sd.pos - 1
            } else {
                sd.pos + 1
            };
            let marks: Vec<i64> = cuts
                .iter()
                .copied()
                .filter(|&c| sd.lo <= c && c <= sd.hi)
                .collect();
            for w in marks.windows(2) {
                let (a, b) = (w[0], w[1]);
                let m = (a + b) / 2;
                let (x, y) = if sd.along_x { (m, across) } else { (across, m) };
                let over = holds_point(&s.contour, x, y)
                    && !up.iter().any(|v| holds_point(&v.contour, x, y));
                if !over {
                    continue;
                }
                let guarded = guards
                    .iter()
                    .any(|g| g.along_x == sd.along_x && g.pos == sd.pos && g.lo <= a && b <= g.hi);
                unguarded |= !guarded;
            }
        }
        if unguarded {
            bare.push(*u);
        }
    }
    Some((open, bare))
}

/// The requirements of the user's words the plan of `p` does not meet; none for a plan
/// not made from the brief. The second value is how many requirements were checked.
pub fn brief_check(p: &Project) -> (Vec<Issue>, usize) {
    let (out, wishes) = checked_wishes(p);
    (out, wishes.len())
}

/// The findings of [`brief_check`] and every requirement it checks, met or not.
fn checked_wishes(p: &Project) -> (Vec<Issue>, Vec<Wish>) {
    let mut out = Vec::new();
    let mut wishes: Vec<Wish> = Vec::new();
    if !program_applies(p) || p.arch.spaces.is_empty() {
        return (out, wishes);
    }
    let r = rules();
    let t = texts();
    let spaces: BTreeMap<&str, (usize, &Space)> = p
        .arch
        .spaces
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.as_str(), (i, s)))
        .collect();
    let facade_name = |key: &str| {
        t.facades
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
    };
    // The area of the house.
    if let Some(total) = &p.brief.total_area_m2 {
        if let Some(q) = said(&total.source) {
            wishes.push(Wish::met("area", Vec::new(), q));
            let have = house_area_m2(p);
            let want = total.value.0;
            if (have - want).abs() > r.area_share * want + 1e-9 {
                out.push(
                    unmet(
                        "area",
                        Vec::new(),
                        q,
                        fill(
                            &t.area,
                            &[
                                ("have", num(have)),
                                ("want", num(want)),
                                ("pct", num(r.area_share * 100.0)),
                            ],
                        ),
                        &t.area_hint,
                    )
                    .with_data("have_m2", json!(have))
                    .with_data("want_m2", json!(want)),
                );
            }
        }
    }
    let order = levels_in_order(p);
    let links = passages(p);
    let mut pairs: BTreeSet<(String, String)> = BTreeSet::new();
    for room in &p.brief.program {
        let Some(&(si, s)) = spaces.get(room.id.as_str()) else {
            continue;
        };
        let id = s.id.to_string();
        let name = s.name.clone();
        let outer = outer_openings(p, s);
        let lit: Vec<&(&Opening, Side)> = outer.iter().filter(|(o, _)| glazed(p, o)).collect();
        // No daylight.
        if let Some(d) = &room.daylight {
            if let (false, Some(q)) = (d.value, said(&d.source)) {
                wishes.push(Wish::met("dark", vec![id.clone()], q));
                if !lit.is_empty() {
                    let ids: Vec<String> = lit.iter().map(|(o, _)| o.id.to_string()).collect();
                    out.push(
                        unmet(
                            "dark",
                            vec![id.clone()],
                            q,
                            fill(
                                &t.dark,
                                &[
                                    ("name", name.clone()),
                                    ("openings", ids.join(sikkatu_model::lang::list_sep())),
                                ],
                            ),
                            &t.dark_hint,
                        )
                        .with_data("openings", json!(ids)),
                    );
                }
            }
        }
        // The windows: down to the floor, on a facade.
        if let Some(g) = &room.glazing {
            if let Some(q) = said(&g.source) {
                let named = g.value.side.map(|f| (f, facade_side(p, f)));
                // No window on the facade at all: the one down to the floor there is the
                // same wish left undone, said once.
                let mut no_facade = false;
                if let Some((f, Some(side))) = named {
                    wishes.push(Wish::met("facade", vec![id.clone()], q));
                    if !lit.iter().any(|(_, sd)| *sd == side) {
                        no_facade = true;
                        out.push(
                            unmet(
                                "facade",
                                vec![id.clone()],
                                q,
                                fill(
                                    &t.facade,
                                    &[("name", name.clone()), ("want", facade_name(facade_key(f)))],
                                ),
                                &t.facade_hint,
                            )
                            .with_data("side", json!(side_key(side))),
                        );
                    }
                }
                if g.value.to_floor == Some(true) {
                    wishes.push(Wish::met("to_floor", vec![id.clone()], q));
                    let side = named.and_then(|(_, s)| s);
                    let low = lit.iter().any(|(o, sd)| {
                        o.sill_mm.0 <= r.floor_sill_mm && side.is_none_or(|w| *sd == w)
                    });
                    if !low && !no_facade {
                        let place = match named {
                            Some((f, Some(_))) => {
                                fill(&t.where_, &[("want", facade_name(facade_key(f)))])
                            }
                            _ => String::new(),
                        };
                        out.push(unmet(
                            "to_floor",
                            vec![id.clone()],
                            q,
                            fill(&t.to_floor, &[("name", name.clone()), ("where", place)]),
                            &t.to_floor_hint,
                        ));
                    }
                }
                // The sides of the room under glass, and the share of their length (all
                // the outside walls without a number of sides), PR 3.15. With too few
                // sides under glass the share is the same wish left undone, said once.
                let lengths = outer_lengths(p, s);
                let mut glass = [0i64; 4];
                for (o, sd) in &lit {
                    glass[side_index(*sd)] += o.width_mm.0;
                }
                let want_sides = g.value.sides.map(usize::from);
                let mut few = false;
                if let Some(n) = want_sides {
                    wishes.push(Wish::met("sides", vec![id.clone()], q));
                    let have = glass.iter().filter(|&&w| w > 0).count();
                    if have < n {
                        few = true;
                        out.push(
                            unmet(
                                "sides",
                                vec![id.clone()],
                                q,
                                fill(
                                    &t.sides,
                                    &[
                                        ("name", name.clone()),
                                        ("have", have.to_string()),
                                        ("want", n.to_string()),
                                    ],
                                ),
                                &t.sides_hint,
                            )
                            .with_data("sides", json!(have)),
                        );
                    }
                }
                if let Some(share) = g.value.share {
                    wishes.push(Wish::met("share", vec![id.clone()], q));
                    // The sides the share counts along: the facade named first, then the
                    // most glass, then the longest walls.
                    let first = named.and_then(|(_, sd)| sd);
                    let mut order: Vec<Side> = SIDES
                        .iter()
                        .copied()
                        .filter(|&sd| lengths[side_index(sd)] > 0)
                        .collect();
                    order.sort_by_key(|&sd| {
                        let k = side_index(sd);
                        (
                            Some(sd) != first,
                            std::cmp::Reverse(glass[k]),
                            std::cmp::Reverse(lengths[k]),
                            k,
                        )
                    });
                    order.truncate(want_sides.unwrap_or(order.len()));
                    let len: i64 = order.iter().map(|&sd| lengths[side_index(sd)]).sum();
                    let gl: i64 = order.iter().map(|&sd| glass[side_index(sd)]).sum();
                    let have = if len > 0 { gl as f64 / len as f64 } else { 0.0 };
                    if !few && !no_facade && have + 1e-9 < share.0 * (1.0 - r.share_slack) {
                        out.push(
                            unmet(
                                "share",
                                vec![id.clone()],
                                q,
                                fill(
                                    &t.share,
                                    &[
                                        ("name", name.clone()),
                                        ("have", num((have * 100.0).round())),
                                        ("want", num((share.0 * 100.0).round())),
                                    ],
                                ),
                                &t.share_hint,
                            )
                            .with_data("share", json!(have)),
                        );
                    }
                }
            }
        }
        // A second light.
        if let Some(d) = &room.double_height {
            if let (true, Some(q)) = (d.value, said(&d.source)) {
                wishes.push(Wish::met("double_height", vec![id.clone()], q));
                let k = order.iter().position(|l| l.id == s.level);
                let above = k.and_then(|k| order.get(k + 1));
                let detail = match above {
                    None => Some((
                        fill(&t.single_storey, &[("name", name.clone())]),
                        json!({"single_storey": true}),
                    )),
                    Some(l) => {
                        let up: Vec<&Space> =
                            p.arch.spaces.iter().filter(|u| u.level == l.id).collect();
                        match opening_above(p, s, &up, r.railing_mm) {
                            None => None,
                            Some((open, _)) if open + 1e-9 < r.open_share => Some((
                                fill(
                                    &t.covered,
                                    &[
                                        ("name", name.clone()),
                                        ("pct", num(open * 100.0)),
                                        ("need", num(r.open_share * 100.0)),
                                    ],
                                ),
                                json!({"open_share": open}),
                            )),
                            Some((_, bare)) if !bare.is_empty() => Some((
                                fill(
                                    &t.railing,
                                    &[
                                        ("name", name.clone()),
                                        ("need", r.railing_mm.to_string()),
                                        (
                                            "spaces",
                                            bare.iter()
                                                .map(|u| u.name.clone())
                                                .collect::<Vec<_>>()
                                                .join(sikkatu_model::lang::list_sep()),
                                        ),
                                    ],
                                ),
                                json!({"unguarded": bare.iter().map(|u| u.id.as_str()).collect::<Vec<_>>()}),
                            )),
                            Some(_) => None,
                        }
                    }
                };
                if let Some((detail, why)) = detail {
                    out.push(
                        unmet("double_height", vec![id.clone()], q, detail, &t.double_hint)
                            .with_data("why", why),
                    );
                }
            }
        }
        // The links the user named.
        for l in room
            .adjacent
            .iter()
            .filter(|l| l.rel == AdjacencyRule::Must)
        {
            let Some(q) = said(&l.source) else { continue };
            let Some(&(oi, o)) = spaces.get(l.to.as_str()) else {
                continue;
            };
            let (a, b) = if s.id.as_str() <= o.id.as_str() {
                (s, o)
            } else {
                (o, s)
            };
            if !pairs.insert((a.id.to_string(), b.id.to_string())) {
                continue;
            }
            wishes.push(Wish::met(
                "passage",
                vec![a.id.to_string(), b.id.to_string()],
                q,
            ));
            let joined = links
                .iter()
                .any(|&(x, y)| (x, y) == (si, oi) || (x, y) == (oi, si));
            if !joined {
                out.push(unmet(
                    "passage",
                    vec![a.id.to_string(), b.id.to_string()],
                    q,
                    fill(&t.passage, &[("a", a.name.clone()), ("b", b.name.clone())]),
                    &t.passage_hint,
                ));
            }
        }
    }
    // A living room nobody refused, when the program has none.
    let refused = p
        .brief
        .refused_rooms
        .iter()
        .any(|k| k.value == RoomKind::Living);
    let in_program = p.brief.program.iter().any(|r| r.kind == RoomKind::Living);
    if !refused && !in_program {
        wishes.push(Wish::met("living", Vec::new(), &t.living_quote));
        if !p.arch.spaces.iter().any(|s| s.kind == RoomKind::Living) {
            out.push(unmet(
                "living",
                Vec::new(),
                &t.living_quote,
                t.living.clone(),
                &t.living_hint,
            ));
        }
    }
    sikkatu_model::sort_issues(&mut out);
    // A requirement with its finding is not met.
    for i in &out {
        let d = i.data.as_ref();
        let key = d.and_then(|d| d.get("requirement")?.as_str());
        let quote = d.and_then(|d| d.get("quote")?.as_str());
        if let Some(w) = wishes.iter_mut().find(|w| {
            Some(w.requirement.as_str()) == key
                && Some(w.quote.as_str()) == quote
                && w.ids == i.ids
                && w.status == WishStatus::Met
        }) {
            w.status = WishStatus::Unmet;
            w.detail = Some(i.message.clone());
        }
    }
    (out, wishes)
}

/// What became of a wish of the user's words in a plan (PR 3.15).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WishStatus {
    Met,
    Unmet,
    /// The program does not check it (yet): a note, a feature, the budget, the style.
    Unchecked,
}

/// A wish the user said, with their words and what the plan does with it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Wish {
    /// The kind of the wish (`area`, `facade`, `note`, ...).
    pub requirement: String,
    pub status: WishStatus,
    pub quote: String,
    /// The rooms or openings it is about.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// Why it is not met, or what it is when not checked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Wish {
    fn met(requirement: &str, ids: Vec<String>, quote: &str) -> Wish {
        Wish {
            requirement: requirement.to_string(),
            status: WishStatus::Met,
            quote: quote.to_string(),
            ids,
            detail: None,
        }
    }
}

/// Every wish of the user's words and what plan `p` does with it (PR 3.15): the
/// requirements of [`brief_check`]; the storeys, the side of the entrance, the storey
/// height, the roof, the footprint, the rooms refused and the areas of the rooms the
/// user named, met or not; the notes, the features, the style, the budget and the
/// structure as not checked. Empty for a plan not made from the brief.
pub fn wishes(p: &Project) -> Vec<Wish> {
    let (_, mut out) = checked_wishes(p);
    if !program_applies(p) || p.arch.spaces.is_empty() {
        return out;
    }
    let t = texts();
    let b = &p.brief;
    let judged = |what: &str, quote: &str, ok: bool, why: &str| Wish {
        requirement: what.to_string(),
        status: if ok {
            WishStatus::Met
        } else {
            WishStatus::Unmet
        },
        quote: quote.to_string(),
        ids: Vec::new(),
        detail: (!ok).then(|| why.to_string()),
    };
    let order = levels_in_order(p);
    if let Some(f) = &b.levels_count {
        if let Some(q) = said(&f.source) {
            let have = order.len();
            let why = fill(&t.levels, &[("have", have.to_string())]);
            out.push(judged("levels", q, have == usize::from(f.value), &why));
        }
    }
    if let Some(f) = &b.entry_side {
        if let Some(q) = said(&f.source) {
            let have = front(p);
            let why = fill(
                &t.entry,
                &[(
                    "have",
                    have.map(|s| t.facades.get(side_key(s)).cloned().unwrap_or_default())
                        .unwrap_or_default(),
                )],
            );
            out.push(judged("entry", q, have == Some(f.value), &why));
        }
    }
    if let Some(f) = &b.storey_height_mm {
        if let Some(q) = said(&f.source) {
            let ok = order.iter().all(|l| l.height_mm == f.value);
            let have = order.first().map_or(0, |l| l.height_mm.0);
            let why = fill(&t.storey_height, &[("have", have.to_string())]);
            out.push(judged("storey_height", q, ok, &why));
        }
    }
    if let Some(f) = &b.roof {
        if let Some(q) = said(&f.source) {
            let (ok, why) = roof_wish(p, &f.value);
            out.push(judged("roof", q, ok, &why));
        }
    }
    if let Some(f) = &b.footprint {
        if let Some(q) = said(&f.source) {
            let order_ids: Vec<&sikkatu_model::LvlId> = order.iter().map(|l| &l.id).collect();
            let ground: Vec<&Space> = p
                .arch
                .spaces
                .iter()
                .filter(|s| order_ids.first() == Some(&&s.level))
                .collect();
            let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
            for v in ground.iter().flat_map(|s| s.contour.iter()) {
                x0 = x0.min(v.0 .0);
                y0 = y0.min(v.1 .0);
                x1 = x1.max(v.0 .0);
                y1 = y1.max(v.1 .0);
            }
            let (w, d) = ((x1 - x0).max(0), (y1 - y0).max(0));
            let have: i128 = ground.iter().map(|s| poly(&s.contour).area()).sum();
            let ok = f
                .value
                .max_area_m2
                .is_none_or(|m| have as f64 / 1e6 <= m.0 + 1e-9)
                && f.value.max_side_mm.is_none_or(|m| w.max(d) <= m.0);
            if f.value.max_area_m2.is_some() || f.value.max_side_mm.is_some() {
                out.push(judged("footprint", q, ok, &t.footprint));
            }
            // The yard may have a terrace in it, or be round one.
            let yard = yard_of(p, true);
            match f.value.shape {
                FootprintShape::Any => {}
                FootprintShape::Rect => {
                    // A terrace may lie in a corner of the rectangle.
                    let whole = have == i128::from(w) * i128::from(d);
                    let ok = whole || yard.is_none();
                    out.push(judged("shape", q, ok, &t.shape_rect));
                }
                FootprintShape::L | FootprintShape::U => {
                    let yard = yard.or_else(|| yard_of(p, false));
                    let (ok, why) = match f.value.shape {
                        FootprintShape::U => (two_wings(p), &t.shape_u),
                        _ => (yard.is_some(), &t.shape_l),
                    };
                    out.push(judged("shape", q, ok, why));
                    if let (Some(wish), Some(at)) = (f.value.yard, yard) {
                        let north = p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0);
                        let looks = &crate::plan::plan_texts().corner.looks;
                        let have = looks.get(crate::plan::compass(at, north));
                        let have = have.cloned().unwrap_or_default();
                        let why = fill(&t.yard, &[("have", have)]);
                        out.push(judged("yard", q, yard_wish(p, wish, at), &why));
                    }
                }
            }
        }
    }
    for f in &b.refused_rooms {
        if let Some(q) = said(&f.source) {
            let ok = !p.arch.spaces.iter().any(|s| s.kind == f.value);
            out.push(judged("refused", q, ok, &t.refused));
        }
    }
    for r in &b.program {
        if let Some(q) = said(&r.area_m2.source) {
            let mut w = Wish::met("room_area", vec![r.id.to_string()], q);
            if !p.arch.spaces.iter().any(|s| s.id == r.id) {
                w.status = WishStatus::Unmet;
            }
            out.push(w);
        }
    }
    // What the program does not check.
    let unchecked = |what: &str, quote: &str, detail: String| Wish {
        requirement: what.to_string(),
        status: WishStatus::Unchecked,
        quote: quote.to_string(),
        ids: Vec::new(),
        detail: Some(detail),
    };
    for f in &b.notes {
        if let Some(q) = said(&f.source) {
            out.push(unchecked("note", q, f.value.clone()));
        }
    }
    for f in &b.features {
        if let Some(q) = said(&f.source) {
            out.push(unchecked("feature", q, feature_name(&f.value)));
        }
    }
    for f in &b.refused_features {
        if let Some(q) = said(&f.source) {
            out.push(unchecked("refused_feature", q, feature_name(&f.value)));
        }
    }
    if let Some(f) = &b.style {
        if let Some(q) = said(&f.source) {
            out.push(unchecked("style", q, f.value.clone()));
        }
    }
    if let Some(f) = &b.budget {
        if let Some(q) = said(&f.source) {
            let what = t.what.get("budget").cloned().unwrap_or_default();
            out.push(unchecked("budget", q, what));
        }
    }
    if let Some(f) = &b.structure {
        if let Some(q) = said(&f.source) {
            let what = t.what.get("structure").cloned().unwrap_or_default();
            out.push(unchecked("structure", q, what));
        }
    }
    out
}

/// One sentence for the wishes the program does not check: what they are, the first
/// few; none when there are none (PR 3.15).
pub fn unchecked_sentence(wishes: &[Wish]) -> Option<String> {
    let t = texts();
    let what: Vec<&str> = wishes
        .iter()
        .filter(|w| w.status == WishStatus::Unchecked)
        .filter_map(|w| w.detail.as_deref())
        .collect();
    if what.is_empty() {
        return None;
    }
    let shown = what.len().min(5);
    let mut list = what[..shown].join(sikkatu_model::lang::list_sep());
    if what.len() > shown {
        list.push_str(&fill(&t.more, &[("n", (what.len() - shown).to_string())]));
    }
    Some(fill(&t.unchecked, &[("what", list)]))
}

/// [`brief_check`] without the count.
pub fn brief_issues(p: &Project) -> Vec<Issue> {
    brief_check(p).0
}

/// One sentence for a variant that does not do what the user asked: how many wishes and
/// which kinds; none when it does them all.
pub fn unmet_sentence(issues: &[Issue]) -> Option<String> {
    let t = texts();
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for i in issues.iter().filter(|i| i.code == Code::BriefUnmet) {
        if let Some(k) = i.data.as_ref().and_then(|d| d.get("requirement")?.as_str()) {
            *kinds.entry(k).or_default() += 1;
        }
    }
    let n: usize = kinds.values().sum();
    if n == 0 {
        return None;
    }
    // A kind left undone in more rooms than one says how many (PR 3.14).
    let what: Vec<String> = KINDS
        .iter()
        .filter_map(|k| {
            let c = *kinds.get(*k)?;
            let w = t.what.get(*k)?.clone();
            Some(if c > 1 {
                fill(&t.times, &[("what", w), ("n", c.to_string())])
            } else {
                w
            })
        })
        .collect();
    Some(fill(
        &t.explain,
        &[
            ("n", n.to_string()),
            ("what", what.join(sikkatu_model::lang::list_sep())),
        ],
    ))
}

/// The requirements of the user's words a plan does not meet.
pub struct BriefCheck;

impl Check for BriefCheck {
    fn id(&self) -> &'static str {
        BRIEF
    }

    fn scope(&self) -> Scope {
        Scope::Plan
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::BriefUnmet]
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let p = ctx.model;
        let (issues, checked) = brief_check(p);
        let mut stats = BTreeMap::new();
        stats.insert("requirements".to_string(), checked as f64);
        CheckReport {
            check: BRIEF,
            scope: Scope::Plan,
            model_hash: p.model_hash().ok(),
            issues,
            stats,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{
        content_hash, from_json_str, Adjacency, AnyLevel, AreaRange, Fact, Glazing, Mm,
        ProgramLevel, ProgramRoom, Real, SpcId,
    };
    use std::num::NonZeroU64;

    fn user(q: &str) -> Source {
        Source::User {
            op: NonZeroU64::new(1).unwrap(),
            quote: q.to_string(),
        }
    }

    /// `house-a` as a plan made from a brief of its own rooms, none of them with a wish.
    /// Its entrance is in the south wall of the hall; the living room `spc-1` has a
    /// window south and two west, the rooms `spc-5` and `spc-6` above it.
    fn house() -> Project {
        let mut p =
            from_json_str(include_str!("../../tests/fixtures/house-a/project.json")).unwrap();
        p.brief.program = p
            .arch
            .spaces
            .iter()
            .map(|s| ProgramRoom {
                id: s.id.clone(),
                kind: s.kind,
                name: s.name.clone(),
                level: ProgramLevel::Any(AnyLevel::Any),
                area_m2: Fact::new(
                    AreaRange {
                        min: Real(1.0),
                        target: s.net_area_m2,
                        max: Real(100.0),
                    },
                    Source::Default {
                        rule: "test".into(),
                    },
                ),
                min_width_mm: None,
                adjacent: Vec::new(),
                daylight: None,
                glazing: None,
                ensuite_of: None,
                double_height: None,
                contour: None,
            })
            .collect();
        p.arch.derived_from = Some(content_hash(&p.brief).unwrap());
        p
    }

    fn room<'a>(p: &'a mut Project, id: &str) -> &'a mut ProgramRoom {
        p.brief
            .program
            .iter_mut()
            .find(|r| r.id.as_str() == id)
            .unwrap()
    }

    fn glass(to_floor: bool, side: Option<Facade>) -> Option<Fact<Glazing>> {
        Some(Fact::new(
            Glazing {
                share: None,
                to_floor: Some(to_floor),
                operation: None,
                side,
                sides: None,
            },
            user("windows"),
        ))
    }

    /// The kinds of the wishes left undone, with the rooms.
    fn undone(p: &Project) -> Vec<(String, Vec<String>)> {
        brief_issues(p)
            .iter()
            .map(|i| {
                assert_eq!(i.code, Code::BriefUnmet);
                assert_eq!(i.severity, sikkatu_model::Severity::Error);
                let kind = i.data.as_ref().unwrap()["requirement"].as_str().unwrap();
                (kind.to_string(), i.ids.clone())
            })
            .collect()
    }

    fn one(kind: &str, ids: &[&str]) -> Vec<(String, Vec<String>)> {
        vec![(
            kind.to_string(),
            ids.iter().map(|s| s.to_string()).collect(),
        )]
    }

    #[test]
    fn a_plan_with_no_wishes_does_them_all() {
        let p = house();
        assert_eq!(brief_check(&p), (Vec::new(), 0));
        assert_eq!(front(&p), Some(Side::S));
        // A plan not made from the brief is not held against it.
        let mut q = house();
        q.arch.derived_from = None;
        q.brief.total_area_m2 = Some(Fact::new(Real(500.0), user("500 m2")));
        assert!(brief_issues(&q).is_empty());
    }

    #[test]
    fn the_area_of_the_house_is_within_its_share() {
        let mut p = house();
        // Two storeys of 9.6 x 7.2 m by the axes in walls of 200 mm: 9.4 x 7.0 m each
        // within their inner faces, 131.6 m2. The rooms upstairs over the living room
        // taken away (a second light) leave the strip of the west wall and 9.4 x 7.0
        // less 3 x 7.2 by the axes.
        assert!(
            (house_area_m2(&p) - 131.6).abs() < 1e-9,
            "{}",
            house_area_m2(&p)
        );
        let mut open = p.clone();
        open.arch
            .spaces
            .retain(|s| !["spc-5", "spc-6"].contains(&s.id.as_str()));
        let upper = (6.6 - 0.2) * (7.2 - 0.2);
        assert!((house_area_m2(&open) - (65.8 + upper)).abs() < 1e-9);
        // 128 is met, 200 is not, and the words go into the message.
        p.brief.total_area_m2 = Some(Fact::new(Real(128.0), user("about 128 square metres")));
        assert!(brief_issues(&p).is_empty());
        p.brief.total_area_m2 = Some(Fact::new(Real(200.0), user("about 200 square metres")));
        let found = brief_issues(&p);
        assert_eq!(undone(&p), one("area", &[]));
        assert!(
            found[0].message.contains("«about 200 square metres»"),
            "{}",
            found[0].message
        );
        assert!(found[0].message.contains("131,6"), "{}", found[0].message);
        // An area the agent assumed is not the user's word.
        p.brief.total_area_m2 = Some(Fact::new(
            Real(200.0),
            Source::Assumption {
                reason: "tier".into(),
            },
        ));
        assert!(brief_issues(&p).is_empty());
    }

    #[test]
    fn a_room_without_windows_has_none() {
        let mut p = house();
        room(&mut p, "spc-2").daylight = Some(Fact::new(false, user("no windows in the hall")));
        assert!(brief_issues(&p).is_empty());
        room(&mut p, "spc-4").daylight = Some(Fact::new(false, user("no windows in the bath")));
        assert_eq!(undone(&p), one("dark", &["spc-4"]));
        assert_eq!(
            brief_issues(&p)[0].data.as_ref().unwrap()["openings"],
            json!(["opn-10"])
        );
    }

    #[test]
    fn windows_face_the_facade_named() {
        let mut p = house();
        for (side, met) in [
            (Facade::Front, true),
            (Facade::S, true),
            (Facade::W, true),
            (Facade::Back, false),
            (Facade::E, false),
        ] {
            room(&mut p, "spc-1").glazing = Some(Fact::new(
                Glazing {
                    share: None,
                    to_floor: None,
                    operation: None,
                    side: Some(side),
                    sides: None,
                },
                user("windows to the front"),
            ));
            let want = if met {
                Vec::new()
            } else {
                one("facade", &["spc-1"])
            };
            assert_eq!(undone(&p), want, "{side:?}");
        }
    }

    #[test]
    fn a_window_down_to_the_floor_on_its_facade() {
        let mut p = house();
        room(&mut p, "spc-1").glazing = glass(true, None);
        assert_eq!(undone(&p), one("to_floor", &["spc-1"]));
        // The west window down to the floor: met without a facade and for the west one,
        // not for the front.
        let w = p
            .arch
            .openings
            .iter_mut()
            .find(|o| o.id.as_str() == "opn-6")
            .unwrap();
        w.sill_mm = Mm(0);
        assert!(brief_issues(&p).is_empty());
        room(&mut p, "spc-1").glazing = glass(true, Some(Facade::W));
        assert!(brief_issues(&p).is_empty());
        room(&mut p, "spc-1").glazing = glass(true, Some(Facade::Front));
        assert_eq!(undone(&p), one("to_floor", &["spc-1"]));
        // No window on the back at all: the facade is the one wish left undone.
        room(&mut p, "spc-1").glazing = glass(true, Some(Facade::Back));
        assert_eq!(undone(&p), one("facade", &["spc-1"]));
    }

    /// Windows on a number of sides of the room, and the share of glass along them: the
    /// living room `spc-1` has a window of 1.2 m in its south wall of 3 m and two in its
    /// west walls of 7.2 m (PR 3.15).
    #[test]
    fn the_sides_of_the_windows_and_their_share() {
        let mut p = house();
        let wish = |share: Option<f64>, sides: Option<u8>, side: Option<Facade>| {
            Some(Fact::new(
                Glazing {
                    share: share.map(Real),
                    to_floor: None,
                    operation: None,
                    side,
                    sides,
                },
                user("windows across one side"),
            ))
        };
        room(&mut p, "spc-1").glazing = wish(None, Some(2), None);
        assert!(brief_issues(&p).is_empty());
        room(&mut p, "spc-1").glazing = wish(None, Some(3), None);
        assert_eq!(undone(&p), one("sides", &["spc-1"]));
        // Too few sides: the share is the same wish, said once.
        room(&mut p, "spc-1").glazing = wish(Some(1.0), Some(3), None);
        assert_eq!(undone(&p), one("sides", &["spc-1"]));
        // One side, the one with the most glass (the west, a third of it).
        room(&mut p, "spc-1").glazing = wish(Some(0.3), Some(1), None);
        assert!(brief_issues(&p).is_empty());
        room(&mut p, "spc-1").glazing = wish(Some(1.0), Some(1), None);
        assert_eq!(undone(&p), one("share", &["spc-1"]));
        // The facade named counts first: the south, 1.2 m of 3 m.
        room(&mut p, "spc-1").glazing = wish(Some(0.5), Some(1), Some(Facade::S));
        assert!(brief_issues(&p).is_empty());
        room(&mut p, "spc-1").glazing = wish(Some(0.6), Some(1), Some(Facade::S));
        assert_eq!(undone(&p), one("share", &["spc-1"]));
        let w = wishes(&p);
        let of = |what: &str| w.iter().find(|x| x.requirement == what).map(|x| x.status);
        assert_eq!(of("sides"), Some(WishStatus::Met));
        assert_eq!(of("share"), Some(WishStatus::Unmet));
    }

    #[test]
    fn a_second_light_has_no_floor_above_and_a_guarded_gallery() {
        let mut p = house();
        room(&mut p, "spc-1").double_height = Some(Fact::new(true, user("a second light")));
        // Both bedrooms above: covered.
        assert_eq!(undone(&p), one("double_height", &["spc-1"]));
        assert_eq!(
            brief_issues(&p)[0].data.as_ref().unwrap()["why"],
            json!({"open_share": 0.0})
        );
        // Without the bedroom over the south half: half open, the walls on the edges of
        // the opening (between the other bedroom and the hall of the upper storey) guard
        // the gallery.
        p.arch.spaces.retain(|s| s.id.as_str() != "spc-5");
        assert!(brief_issues(&p).is_empty());
        // Without the wall between the opening and the upper hall the gallery is bare.
        p.arch.walls.retain(|w| w.id.as_str() != "wal-26");
        assert_eq!(undone(&p), one("double_height", &["spc-1"]));
        assert_eq!(
            brief_issues(&p)[0].data.as_ref().unwrap()["why"],
            json!({"unguarded": ["spc-7"]})
        );
        // A low wall of 900 mm is a guard; one of 800 mm is not.
        let mut low = p
            .arch
            .walls
            .iter()
            .find(|w| w.id.as_str() == "wal-25")
            .unwrap()
            .clone();
        low.id = sikkatu_model::WalId::new(99);
        low.a = sikkatu_model::Xy(Mm(6000), Mm(4000));
        low.b = sikkatu_model::Xy(Mm(6000), Mm(7600));
        low.external = false;
        low.height_mm = Mm(800);
        p.arch.walls.push(low);
        assert_eq!(undone(&p), one("double_height", &["spc-1"]));
        p.arch.walls.last_mut().unwrap().height_mm = Mm(900);
        assert!(brief_issues(&p).is_empty());
    }

    #[test]
    fn rooms_the_user_joins_have_a_way_between_them() {
        let mut p = house();
        let link = |to: u64| Adjacency {
            to: SpcId::new(to),
            rel: AdjacencyRule::Must,
            source: user("next to each other"),
        };
        room(&mut p, "spc-1").adjacent = vec![link(2)];
        room(&mut p, "spc-2").adjacent = vec![link(1)];
        assert_eq!(brief_check(&p).1, 1);
        assert!(brief_issues(&p).is_empty());
        room(&mut p, "spc-1").adjacent.push(link(3));
        assert_eq!(undone(&p), one("passage", &["spc-1", "spc-3"]));
        // A link of the rules of the program is not the user's word.
        room(&mut p, "spc-1").adjacent[1].source = Source::Default {
            rule: "kitchen-living".into(),
        };
        assert!(brief_issues(&p).is_empty());
    }

    /// The roof the user names (PR 5.7): the plan says which one it has instead; over an
    /// outline of more than four corners no other than a flat one is built yet.
    #[test]
    fn the_roof_named_and_the_one_there() {
        let mut p = house();
        let asked = |p: &mut Project, kind, deg: Option<f64>| -> Option<String> {
            let mut wish = sikkatu_model::RoofWish::of(kind);
            wish.slope_deg = deg.map(sikkatu_model::Deg);
            p.brief.roof = Some(Fact::new(wish, user("the roof")));
            p.arch.derived_from = Some(content_hash(&p.brief).unwrap());
            let all = wishes(p);
            let w = all.iter().find(|w| w.requirement == "roof").unwrap();
            assert_eq!(w.detail.is_none(), w.status == WishStatus::Met);
            w.detail.clone()
        };
        // A shed roof of 5 degrees stands there.
        let have = roof_name(&p.arch.roofs[0]);
        assert_eq!(asked(&mut p, RoofWishKind::Shed, None), None);
        assert_eq!(asked(&mut p, RoofWishKind::Any, Some(5.0)), None);
        for (kind, deg) in [(RoofWishKind::Hip, None), (RoofWishKind::Shed, Some(12.0))] {
            let why = asked(&mut p, kind, deg).unwrap();
            assert!(why.contains(&have), "{why}");
        }
        // What more is asked of it: its eaves, shorter than the usual 0.9 m, a gentler band
        // along them, its height.
        let more = |f: &dyn Fn(&mut sikkatu_model::RoofWish)| -> bool {
            let mut wish = sikkatu_model::RoofWish::of(RoofWishKind::Any);
            f(&mut wish);
            let (ok, why) = roof_wish(&p, &wish);
            assert!(ok || why.contains(&have), "{why}");
            ok
        };
        let out = p.arch.roofs[0].overhang_mm.0 - plan_rules().wall_external_mm / 2;
        assert!(more(&|w| w.overhang_mm = Some(Mm(out))));
        assert!(!more(&|w| w.overhang_mm = Some(Mm(out - 100))));
        assert!(out < 800);
        assert!(more(&|w| w.eaves = Some(EavesWish::Short)));
        assert!(!more(&|w| w.eaves = Some(EavesWish::Long)));
        let top = roof_top(&p, &p.arch.roofs[0]).ceil() as i64;
        assert!(more(&|w| w.top_mm = Some(Mm(top))));
        assert!(!more(&|w| w.top_mm = Some(Mm(top - 1))));
        let band = |deg: Option<f64>, width: Option<i64>| sikkatu_model::EdgeWish {
            slope_deg: deg.map(sikkatu_model::Deg),
            width_mm: width.map(Mm),
        };
        assert!(!more(&|w| w.edge = Some(band(None, None))));
        // The slope of the band the same as that of the roof is one slope.
        assert!(more(&|w| w.edge = Some(band(Some(5.0), None))));
        let o = p.arch.roofs[0].overhang_mm.0;
        p.arch.roofs[0].edge = Some(sikkatu_model::RoofEdge {
            slope_deg: sikkatu_model::Deg(3.0),
            depth_mm: Mm(1_000),
        });
        let have = roof_name(&p.arch.roofs[0]);
        for (deg, width, ok) in [
            (None, None, true),
            (Some(3.0), Some(o + 1_000), true),
            (Some(4.0), None, false),
            (None, Some(o + 1_100), false),
        ] {
            let mut wish = sikkatu_model::RoofWish::of(RoofWishKind::Any);
            wish.edge = Some(band(deg, width));
            let (met, why) = roof_wish(&p, &wish);
            assert_eq!(met, ok, "{deg:?} {width:?}");
            assert!(why.contains(&have), "{why}");
        }
        p.arch.roofs[0].edge = None;
        p.arch.roofs[0].kind = RoofKind::Flat;
        let why = asked(&mut p, RoofWishKind::Hip, None).unwrap();
        assert!(why.contains(&roof_name(&p.arch.roofs[0])), "{why}");
        assert_eq!(asked(&mut p, RoofWishKind::Flat, Some(2.0)), None);
    }

    #[test]
    fn a_living_room_nobody_refused() {
        let mut p = house();
        p.brief.program.retain(|r| r.kind != RoomKind::Living);
        assert!(brief_issues(&p).is_empty());
        p.arch.spaces.retain(|s| s.kind != RoomKind::Living);
        assert_eq!(undone(&p), one("living", &[]));
        p.brief
            .refused_rooms
            .push(Fact::new(RoomKind::Living, user("no living room")));
        assert!(brief_issues(&p).is_empty());
    }

    #[test]
    fn the_sentence_of_a_variant_names_the_wishes() {
        let mut p = house();
        p.brief.total_area_m2 = Some(Fact::new(Real(200.0), user("200 m2")));
        room(&mut p, "spc-1").double_height = Some(Fact::new(true, user("a second light")));
        room(&mut p, "spc-4").daylight = Some(Fact::new(false, user("no windows")));
        let t = texts();
        let what = ["area", "dark", "double_height"].map(|k| t.what[k].clone());
        assert_eq!(
            unmet_sentence(&brief_issues(&p)).unwrap(),
            fill(
                &t.explain,
                &[
                    ("n", "3".into()),
                    ("what", what.join(sikkatu_model::lang::list_sep()))
                ]
            )
        );
        // The kitchen without windows too: the kind left undone twice says so.
        room(&mut p, "spc-3").daylight = Some(Fact::new(false, user("no windows")));
        let twice = fill(
            &t.times,
            &[("what", t.what["dark"].clone()), ("n", "2".into())],
        );
        let what = [
            t.what["area"].clone(),
            twice,
            t.what["double_height"].clone(),
        ];
        assert_eq!(
            unmet_sentence(&brief_issues(&p)).unwrap(),
            fill(
                &t.explain,
                &[
                    ("n", "4".into()),
                    ("what", what.join(sikkatu_model::lang::list_sep()))
                ]
            )
        );
        assert_eq!(unmet_sentence(&[]), None);
    }
}
