// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan from a sketch (decision 23, PR 3.7): the plan the owner of the house drew,
//! taken as it is within a tolerance, with the list of what was moved or added. No
//! language model takes part; the same sketch and data give the same bytes everywhere.
//!
//! 1. The sides of the rooms and the stairs of every storey, each along x or y within
//!    `ortho_deg` (else `sketch-shift-over`, `reason: angle`), are joined into lines of
//!    walls: sides nearer to each other than `merge_mm` (across the line and along it)
//!    are one line, on every storey, so the walls of a storey stand on those below.
//! 2. A line lies where the mean of its sides, weighted by their length, falls on the
//!    lattice, but never farther than `tolerance_mm` from any end of any of its sides;
//!    when no point of the lattice is that near to all of them, the plan is refused with
//!    `sketch-shift-over` (`reason: line`), the rooms, the shift needed and one or two
//!    ways out.
//! 3. The corners of each contour go onto the lines of their two sides: neighbours drawn
//!    with a gap for the wall, or over each other, now share a wall. A contour that loses
//!    its area so is refused (`reason: collapsed`).
//! 4. Walls, the grid and the rooms with their areas inside the walls as the generator
//!    builds them ([`crate::build::build_rooms`]); the rooms keep the ids of the program
//!    the sketch gave.
//! 5. A stair stands in the rectangle drawn for it (`SKT_STAIR` of its storey, else a
//!    room of a stair), the way the generator arranges one (step 7); a rectangle too
//!    short is lengthened within the tolerance, else the plan is refused with
//!    `stair-geometry` and the sizes a straight or a U-shaped stair needs.
//! 6. A door or a window lies on the nearest wall of its storey within
//!    `opening_reach_mm`, its place on `opening_snap_mm`, clear of the columns and the
//!    ends of the wall; a door takes the nearest type, a window keeps its width (a type
//!    made to order). Then the rules of step 6 add only what the plan cannot do
//!    without: a door into a room the way does not reach, an entrance, windows for
//!    daylight ([`crate::openings::place_with`]).
//! 7. The roof (step 8): over a rectangle as the generator's; over another outline flat,
//!    pitched roofs over such outlines wait for PR 5.7.
//!
//! The result is one candidate, `c1`, with `changes` (every move and every addition, in
//! words) and `areas` (each room as drawn, by the axes in the model, inside the walls),
//! and the errors of the check `plan` it still has.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{union, Poly, Pt};
use sikkatu_model::catalog::{opening_rules, sketch_plan_rules, stair_extent};
use sikkatu_model::frame::{frame_rules, light_frame};
use sikkatu_model::program::{plan_rules, stair_shapes};
use sikkatu_model::units::poly;
use sikkatu_model::{
    Code, Issue, OpeningKind, ProgramRoom, Project, RoomKind, Severity, Source, StairKind, StrId,
    Xy,
};
use sikkatu_struct::{counts, derive_frame};
use sikkatu_verify::layout::{holds_rect, room_at, wall_line, WallLine};
use sikkatu_verify::plan::{fill, levels_in_order, plan_issues, plan_texts};

use crate::build::{build_rooms, merged_kinds, RoomIn};
use crate::openings::{free_stretches, place_with, Given};
use crate::stairs::{arrange, arrangements, inner_box, stair_of};
use crate::{roof, Candidate, FrameSummary, LibAdd};

/// A room or a stair of the sketch: the handle of its object, its storey (as numbered in
/// the sketch, 1 the lowest), its corners in millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub handle: String,
    pub storey: u8,
    pub pts: Vec<(i64, i64)>,
}

/// A door or a window of the sketch: the ends of its line.
#[derive(Clone, Debug, PartialEq)]
pub struct OpeningIn {
    pub handle: String,
    pub storey: u8,
    pub door: bool,
    pub a: (i64, i64),
    pub b: (i64, i64),
}

/// What the plan is built from: the rooms, the stairs and the openings of a sketch read
/// without errors.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SketchIn {
    pub rooms: Vec<Mark>,
    pub stairs: Vec<Mark>,
    pub openings: Vec<OpeningIn>,
}

/// One move or addition of the plan from a sketch.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    /// `wall`, `opening` or `stair`.
    pub kind: &'static str,
    /// The rooms a wall bounds, the opening, the stair.
    pub ids: Vec<String>,
    /// The object of the sketch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle: Option<String>,
    /// `x` for a line x = const, `y` for a line y = const.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub axis: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_mm: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_mm: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift_mm: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_from_mm: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_to_mm: Option<i64>,
    /// A stair: its rectangle as drawn and in the plan, x0, y0, x1, y1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_from: Option<[i64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_to: Option<[i64; 4]>,
    /// `lattice`, `align`, `merge`, `added`, `clear`, `type`, `dropped`, `lengthen`.
    pub reason: &'static str,
    pub text: String,
}

impl Change {
    fn new(kind: &'static str, reason: &'static str) -> Change {
        Change {
            kind,
            ids: Vec::new(),
            handle: None,
            axis: None,
            from_mm: None,
            to_mm: None,
            shift_mm: None,
            width_from_mm: None,
            width_to_mm: None,
            rect_from: None,
            rect_to: None,
            reason,
            text: String::new(),
        }
    }
}

/// The area of a room as drawn and in the plan, m².
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AreaRow {
    pub id: String,
    pub name: String,
    /// 1 the lowest.
    pub storey: u8,
    /// The contour as drawn.
    pub sketch_m2: f64,
    /// The contour by the axes of the walls in the plan.
    pub model_m2: f64,
    /// Inside the walls.
    pub net_m2: f64,
}

/// The plan of a sketch.
#[derive(Clone, Debug)]
pub struct SketchPlan {
    pub candidate: Candidate,
    /// Errors of the check `plan` the plan still has: the operation refuses with them.
    pub errors: Vec<Issue>,
    /// The largest move of a side of a room, mm.
    pub max_shift_mm: i64,
}

/// Why there is no plan.
#[derive(Clone, Debug, PartialEq)]
pub enum SketchFailure {
    /// The sketch has no room of the program.
    NoRooms,
    /// `sketch-shift-over` or `stair-geometry`, with its data and its ways out.
    Refused(Box<Issue>),
}

fn refused(i: Issue) -> SketchFailure {
    SketchFailure::Refused(Box::new(i))
}

/// The room a side belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Room(usize),
}

/// A side of a contour after the sides along one axis in a row are joined.
#[derive(Clone, Copy, Debug)]
struct Side {
    along_x: bool,
    a: (i64, i64),
    b: (i64, i64),
}

impl Side {
    /// The coordinates across the line at its two ends.
    fn across(&self) -> (i64, i64) {
        if self.along_x {
            (self.a.1, self.b.1)
        } else {
            (self.a.0, self.b.0)
        }
    }

    /// Its extent along the line.
    fn extent(&self) -> (i64, i64) {
        let (p, q) = if self.along_x {
            (self.a.0, self.b.0)
        } else {
            (self.a.1, self.b.1)
        };
        (p.min(q), p.max(q))
    }

    fn len(&self) -> f64 {
        let (dx, dy) = ((self.b.0 - self.a.0) as f64, (self.b.1 - self.a.1) as f64);
        (dx * dx + dy * dy).sqrt()
    }

    /// The room lies on the high side of the line (the contour runs counterclockwise).
    fn inside_high(&self) -> bool {
        if self.along_x {
            self.b.0 > self.a.0
        } else {
            self.b.1 < self.a.1
        }
    }
}

/// Why a contour is not orthogonal.
enum Shape {
    /// A side slanted by this many degrees.
    Angle(f64),
    /// Fewer than four sides along the axes one after another.
    Broken,
}

/// The sides of a contour, counterclockwise, each along x or y, alternating.
fn sides_of(pts: &[(i64, i64)], tan_max: f64) -> Result<Vec<Side>, Shape> {
    let mut v: Vec<(i64, i64)> = Vec::new();
    for &p in pts {
        if v.last() != Some(&p) {
            v.push(p);
        }
    }
    while v.len() >= 2 && v.first() == v.last() {
        v.pop();
    }
    if v.len() < 3 {
        return Err(Shape::Broken);
    }
    let ring: Vec<Pt> = v.iter().map(|&(x, y)| Pt::new(x, y)).collect();
    if !Poly::new(ring).is_ccw() {
        v.reverse();
    }
    let n = v.len();
    let mut sides: Vec<Side> = Vec::new();
    for i in 0..n {
        let (a, b) = (v[i], v[(i + 1) % n]);
        let (dx, dy) = (((b.0 - a.0) as f64).abs(), ((b.1 - a.1) as f64).abs());
        let along_x = if dy <= dx * tan_max {
            true
        } else if dx <= dy * tan_max {
            false
        } else {
            let deg = libm::atan(dx.min(dy) / dx.max(dy)) * 180.0 / core::f64::consts::PI;
            return Err(Shape::Angle((deg * 10.0).round() / 10.0));
        };
        sides.push(Side { along_x, a, b });
    }
    // Sides along one axis in a row are one side.
    let mut changed = true;
    while changed && sides.len() > 1 {
        changed = false;
        let mut out: Vec<Side> = Vec::new();
        for s in sides {
            match out.last_mut() {
                Some(last) if last.along_x == s.along_x => {
                    last.b = s.b;
                    changed = true;
                }
                _ => out.push(s),
            }
        }
        if out.len() > 1 && out[0].along_x == out[out.len() - 1].along_x {
            let last = out.pop().expect("more than one");
            out[0].a = last.a;
            changed = true;
        }
        sides = out;
    }
    if sides.len() < 4 || sides.len() % 2 == 1 {
        return Err(Shape::Broken);
    }
    Ok(sides)
}

fn round_to(x: f64, step: i64) -> i64 {
    (x / step as f64).round() as i64 * step
}

/// The number of whole metres and tenths, as the texts write them.
fn metres(mm: i64) -> String {
    sikkatu_model::input::num(mm as f64 / 1000.0)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A line of walls: the sides it joins and where it lies.
struct Line {
    along_x: bool,
    members: Vec<(Owner, usize)>,
    pos: i64,
}

/// The plan of the sketch `s` for the project `p` (its confirmed brief read from that
/// sketch), with `tolerance_mm` for the sides.
pub fn from_sketch(
    p: &Project,
    s: &SketchIn,
    tolerance_mm: i64,
) -> Result<SketchPlan, SketchFailure> {
    let _lang = sikkatu_model::lang::Scope::enter(crate::zoning::lang_of(p));
    let r = sketch_plan_rules();
    let t = sikkatu_model::catalog::sketch_plan_texts();
    let rules = plan_rules();
    let tol = tolerance_mm.max(0);
    let lat = r.lattice_mm.max(1);
    let tan_max = libm::tan(r.ortho_deg * core::f64::consts::PI / 180.0);
    // The rooms of the program by the handle of the contour they were read from: kept
    // apart when the user named the area of the room in words (schema 1.5).
    let by_handle: BTreeMap<&str, &ProgramRoom> = p
        .brief
        .program
        .iter()
        .filter_map(|r| match (&r.contour, &r.area_m2.source) {
            (Some(handle), _) | (None, Source::Sketch { handle, .. }) => Some((handle.as_str(), r)),
            _ => None,
        })
        .collect();
    let rooms: Vec<(&Mark, &ProgramRoom)> = s
        .rooms
        .iter()
        .filter_map(|m| by_handle.get(m.handle.as_str()).map(|r| (m, *r)))
        .collect();
    if rooms.is_empty() {
        return Err(SketchFailure::NoRooms);
    }
    let mut storeys: Vec<u8> = rooms.iter().map(|(m, _)| m.storey).collect();
    storeys.sort_unstable();
    storeys.dedup();
    let level_of = |storey: u8| storeys.iter().position(|&k| k == storey);
    let name_of = |i: usize| -> String {
        let r = rooms[i].1;
        if r.name.is_empty() {
            r.id.to_string()
        } else {
            r.name.clone()
        }
    };
    let ways = |v: &[String]| v.join("; ");
    let shift_issue = |detail: String, w: Vec<String>, ids: Vec<String>| -> Issue {
        Issue::new(
            Code::SketchShiftOver,
            ids,
            &[
                ("tolerance", tol.to_string()),
                ("detail", detail),
                ("ways", ways(&w)),
            ],
        )
        .with_data("tolerance_mm", serde_json::json!(tol))
    };
    // ---------------------------------------------------------------- the sides
    let mut shapes: BTreeMap<Owner, Vec<Side>> = BTreeMap::new();
    for (i, (m, room)) in rooms.iter().enumerate() {
        match sides_of(&m.pts, tan_max) {
            Ok(v) => {
                shapes.insert(Owner::Room(i), v);
            }
            Err(Shape::Angle(deg)) => {
                return Err(refused(
                    shift_issue(
                        fill(
                            &t.shift_angle,
                            &[
                                ("room", name_of(i)),
                                ("deg", sikkatu_model::input::num(deg)),
                                ("max", sikkatu_model::input::num(r.ortho_deg)),
                            ],
                        ),
                        vec![t.way_straighten.clone()],
                        vec![room.id.to_string()],
                    )
                    .with_data("reason", serde_json::json!("angle"))
                    .with_data("handle", serde_json::json!(m.handle)),
                ));
            }
            Err(Shape::Broken) => {
                return Err(refused(
                    shift_issue(
                        fill(&t.shift_collapsed, &[("room", name_of(i))]),
                        vec![t.way_redraw.clone()],
                        vec![room.id.to_string()],
                    )
                    .with_data("reason", serde_json::json!("collapsed"))
                    .with_data("handle", serde_json::json!(m.handle)),
                ));
            }
        }
    }
    // The stairs between storeys that both have rooms.
    let stairs: Vec<&Mark> = s
        .stairs
        .iter()
        .filter(|m| level_of(m.storey).is_some_and(|l| l + 1 < storeys.len()))
        .collect();
    let mut stair_sides: Vec<Vec<Side>> = Vec::new();
    for m in &stairs {
        let v = sides_of(&m.pts, tan_max).ok().filter(|v| v.len() == 4);
        let Some(v) = v else {
            return Err(refused(stair_issue(
                t.stair_shape.clone(),
                &m.handle,
                vec![t.way_stair_rect.clone()],
            )));
        };
        stair_sides.push(v);
    }
    // ---------------------------------------------------------------- the lines
    let all: Vec<(Owner, usize, Side)> = shapes
        .iter()
        .flat_map(|(o, v)| v.iter().enumerate().map(move |(k, s)| (*o, k, *s)))
        .collect();
    let mut parent: Vec<usize> = (0..all.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let merge = r.merge_mm;
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            let (a, b) = (&all[i].2, &all[j].2);
            if a.along_x != b.along_x {
                continue;
            }
            let (pa, pb) = (a.across(), b.across());
            let (ma, mb) = ((pa.0 + pa.1) as f64 / 2.0, (pb.0 + pb.1) as f64 / 2.0);
            let (ea, eb) = (a.extent(), b.extent());
            let gap = (eb.0 - ea.1).max(ea.0 - eb.1).max(0);
            if (ma - mb).abs() <= merge as f64 && gap <= merge {
                let (x, y) = (root(&mut parent, i), root(&mut parent, j));
                if x != y {
                    parent[x.max(y)] = x.min(y);
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..all.len() {
        let g = root(&mut parent, i);
        groups.entry(g).or_default().push(i);
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut failures: Vec<(bool, i64, Issue)> = Vec::new();
    for members in groups.values() {
        let along_x = all[members[0]].2.along_x;
        let coords: Vec<i64> = members
            .iter()
            .flat_map(|&i| {
                let (a, b) = all[i].2.across();
                [a, b]
            })
            .collect();
        let lo = *coords.iter().min().expect("a side");
        let hi = *coords.iter().max().expect("a side");
        let weight: f64 = members.iter().map(|&i| all[i].2.len()).sum();
        let mean = if weight > 0.0 {
            members
                .iter()
                .map(|&i| {
                    let (a, b) = all[i].2.across();
                    all[i].2.len() * (a + b) as f64 / 2.0
                })
                .sum::<f64>()
                / weight
        } else {
            (lo + hi) as f64 / 2.0
        };
        let kmin = (hi - tol).div_euclid(lat) + i64::from((hi - tol).rem_euclid(lat) != 0);
        let kmax = (lo + tol).div_euclid(lat);
        if kmin > kmax {
            let ids: BTreeSet<String> = members
                .iter()
                .map(|&i| {
                    let Owner::Room(k) = all[i].0;
                    rooms[k].1.id.to_string()
                })
                .collect();
            let names: Vec<String> = {
                let mut v: Vec<(usize, String)> = members
                    .iter()
                    .map(|&i| {
                        let Owner::Room(k) = all[i].0;
                        (k, name_of(k))
                    })
                    .collect();
                v.sort();
                v.dedup();
                v.into_iter().map(|(_, n)| n).collect()
            };
            // The side farthest from the others, and how far it must come.
            let far = members
                .iter()
                .copied()
                .max_by(|&x, &y| {
                    let d = |i: usize| {
                        let (a, b) = all[i].2.across();
                        ((a + b) as f64 / 2.0 - mean).abs()
                    };
                    d(x).total_cmp(&d(y)).then(y.cmp(&x))
                })
                .expect("a side");
            let Owner::Room(far_room) = all[far].0;
            let far_name = name_of(far_room);
            let span = hi - lo;
            // The tolerance the nearest line of the lattice would need, and how much
            // nearer the sides must come for this one.
            let mid = (lo + hi) as f64 / 2.0;
            let k0 = (mid / lat as f64).round() as i64;
            let best = (k0 - 1..=k0 + 1)
                .map(|k| (hi - k * lat).max(k * lat - lo))
                .min()
                .unwrap_or(span);
            // The farthest side alone must come this much nearer when the others have a
            // line within the tolerance; else every side must, by the excess.
            let others: Vec<i64> = members
                .iter()
                .filter(|&&i| i != far)
                .flat_map(|&i| {
                    let (a, b) = all[i].2.across();
                    [a, b]
                })
                .collect();
            let (fa, fb) = all[far].2.across();
            let need = match (others.iter().min(), others.iter().max()) {
                (Some(&lo2), Some(&hi2)) => {
                    let k0 =
                        (hi2 - tol).div_euclid(lat) + i64::from((hi2 - tol).rem_euclid(lat) != 0);
                    let k1 = (lo2 + tol).div_euclid(lat);
                    (k0..=k1)
                        .map(|k| (fa - k * lat).abs().max((fb - k * lat).abs()) - tol)
                        .min()
                        .unwrap_or(best - tol)
                }
                _ => best - tol,
            };
            let wider = (best + 9) / 10 * 10;
            let axis = if along_x { "y" } else { "x" };
            let issue = shift_issue(
                fill(
                    &t.shift_line,
                    &[
                        ("rooms", names.join(sikkatu_model::lang::list_sep())),
                        ("axis", axis.to_string()),
                        ("from", lo.to_string()),
                        ("to", hi.to_string()),
                        ("span", span.to_string()),
                        ("tol", tol.to_string()),
                    ],
                ),
                vec![
                    fill(
                        &t.way_move,
                        &[("room", far_name), ("need", need.to_string())],
                    ),
                    fill(&t.way_split, &[("merge", merge.to_string())]),
                    fill(&t.way_tolerance, &[("tol", wider.to_string())]),
                ],
                ids.into_iter().collect(),
            )
            .with_data("reason", serde_json::json!("line"))
            .with_data("axis", serde_json::json!(axis))
            .with_data("from_mm", serde_json::json!(lo))
            .with_data("to_mm", serde_json::json!(hi))
            .with_data("need_mm", serde_json::json!(need))
            .with_data("tolerance_ok_mm", serde_json::json!(wider));
            failures.push((along_x, lo, issue));
            continue;
        }
        let k = ((mean / lat as f64).round() as i64).clamp(kmin, kmax);
        lines.push(Line {
            along_x,
            members: members.iter().map(|&i| (all[i].0, all[i].1)).collect(),
            pos: k * lat,
        });
    }
    if let Some((_, _, issue)) = failures
        .into_iter()
        .min_by(|a, b| (!a.0, a.1).cmp(&(!b.0, b.1)).then(a.2.ids.cmp(&b.2.ids)))
    {
        return Err(refused(issue));
    }
    // The line of each side.
    let mut line_of: BTreeMap<(Owner, usize), i64> = BTreeMap::new();
    for l in &lines {
        for &m in &l.members {
            line_of.insert(m, l.pos);
        }
    }
    // ---------------------------------------------------------------- the contours
    let snapped = |o: Owner| -> Vec<(i64, i64)> {
        let v = &shapes[&o];
        let n = v.len();
        (0..n)
            .map(|k| {
                let (prev, here) = (k.checked_sub(1).unwrap_or(n - 1), k);
                let (x, y) = if v[here].along_x {
                    (line_of[&(o, prev)], line_of[&(o, here)])
                } else {
                    (line_of[&(o, here)], line_of[&(o, prev)])
                };
                (x, y)
            })
            .collect()
    };
    let clean = |pts: Vec<(i64, i64)>| -> Option<Vec<Xy>> {
        let mut v: Vec<(i64, i64)> = Vec::new();
        for p in pts {
            if v.last() != Some(&p) {
                v.push(p);
            }
        }
        while v.len() >= 2 && v.first() == v.last() {
            v.pop();
        }
        // Corners on a straight side go.
        let mut changed = true;
        while changed && v.len() >= 3 {
            changed = false;
            let n = v.len();
            for k in 0..n {
                let (a, b, c) = (v[(k + n - 1) % n], v[k], v[(k + 1) % n]);
                if (a.0 == b.0 && b.0 == c.0) || (a.1 == b.1 && b.1 == c.1) {
                    v.remove(k);
                    changed = true;
                    break;
                }
            }
        }
        if v.len() < 4 {
            return None;
        }
        let ring = Poly::new(v.iter().map(|&(x, y)| Pt::new(x, y)).collect());
        if ring.area() == 0 || ring.self_intersects() {
            return None;
        }
        let ring = ring.to_ccw();
        // From the lowest corner, then the leftmost of those.
        let pts = ring.points();
        let first = (0..pts.len())
            .min_by_key(|&k| (pts[k].y, pts[k].x))
            .expect("four corners");
        Some(
            (0..pts.len())
                .map(|k| {
                    let q = pts[(first + k) % pts.len()];
                    Xy::new(q.x, q.y)
                })
                .collect(),
        )
    };
    let mut ins: Vec<RoomIn> = Vec::new();
    for (i, (m, r)) in rooms.iter().enumerate() {
        let Some(contour) = clean(snapped(Owner::Room(i))) else {
            return Err(refused(
                shift_issue(
                    fill(&t.shift_collapsed, &[("room", name_of(i))]),
                    vec![t.way_redraw.clone()],
                    vec![r.id.to_string()],
                )
                .with_data("reason", serde_json::json!("collapsed"))
                .with_data("handle", serde_json::json!(m.handle)),
            ));
        };
        ins.push(RoomIn {
            id: r.id.clone(),
            kind: r.kind,
            name: r.name.clone(),
            open: rules.is_open(r.kind),
            level: level_of(m.storey).expect("a storey of the rooms"),
            contour,
            void: false,
        });
    }
    let n_levels = storeys.len();
    let xs = ins.iter().flat_map(|r| r.contour.iter().map(|v| v.0 .0));
    let ys = ins.iter().flat_map(|r| r.contour.iter().map(|v| v.1 .0));
    let fp = Rect::new(
        xs.clone().min().unwrap_or(0),
        ys.clone().min().unwrap_or(0),
        xs.max().unwrap_or(0),
        ys.max().unwrap_or(0),
    );
    let kinds: Vec<RoomKind> = ins.iter().map(|r| r.kind).collect();
    let merged = |a: usize, b: usize| merged_kinds(kinds[a], kinds[b]);
    let built = build_rooms(p, n_levels, &ins, &fp, &merged);
    let mut q = built.project(p);
    let order: Vec<sikkatu_model::Level> = levels_in_order(&q).into_iter().cloned().collect();
    let mut changes: Vec<Change> = Vec::new();
    // The moves of the walls: the sides drawn at one place on a line, together.
    let mut max_shift = 0i64;
    for l in &lines {
        let mut at: BTreeMap<i64, (BTreeSet<usize>, Vec<bool>)> = BTreeMap::new();
        for &(o, k) in &l.members {
            let side = &shapes[&o][k];
            let (a, b) = side.across();
            let drawn = ((a + b) as f64 / 2.0).round() as i64;
            let e = at.entry(drawn).or_default();
            let Owner::Room(i) = o;
            e.0.insert(i);
            e.1.push(side.inside_high());
        }
        let facing = l.members.iter().any(|&(o, k)| {
            l.members.iter().any(|&(o2, k2)| {
                o2 != o && shapes[&o][k].inside_high() != shapes[&o2][k2].inside_high()
            })
        });
        for (&drawn, (owners, _)) in &at {
            let shift = l.pos - drawn;
            if shift == 0 || owners.is_empty() {
                continue;
            }
            max_shift = max_shift.max(shift.abs());
            let reason = if at.len() == 1 && round_to(drawn as f64, lat) == l.pos {
                "lattice"
            } else if facing {
                "merge"
            } else {
                "align"
            };
            let axis = if l.along_x { "y" } else { "x" };
            let mut ch = Change::new("wall", reason);
            ch.ids = owners.iter().map(|&i| rooms[i].1.id.to_string()).collect();
            ch.ids.sort();
            ch.axis = Some(axis);
            ch.from_mm = Some(drawn);
            ch.to_mm = Some(l.pos);
            ch.shift_mm = Some(shift);
            let names: Vec<String> = owners.iter().map(|&i| name_of(i)).collect();
            ch.text = fill(
                &t.wall,
                &[
                    ("rooms", names.join(sikkatu_model::lang::list_sep())),
                    ("axis", axis.to_string()),
                    ("from", drawn.to_string()),
                    ("to", l.pos.to_string()),
                    ("shift", shift.abs().to_string()),
                    ("reason", reason_text(reason, lat)),
                ],
            );
            changes.push(ch);
        }
    }
    // ---------------------------------------------------------------- the stairs
    let spaces_on = |q: &Project, lv: &sikkatu_model::LvlId| -> Vec<usize> {
        (0..q.arch.spaces.len())
            .filter(|&i| &q.arch.spaces[i].level == lv)
            .collect()
    };
    let str0 = q.meta.next_id.get("str").copied().unwrap_or(1).max(1);
    let mut placed_stairs = Vec::new();
    // The other ways each stair may stand in its rectangle.
    let mut stair_ways: Vec<Vec<crate::stairs::Arranged>> = Vec::new();
    for lv in 0..n_levels.saturating_sub(1) {
        let pair = [&order[lv], &order[lv + 1]];
        let drawn = stairs.iter().position(|m| level_of(m.storey) == Some(lv));
        let (rect, handle, drawn_rect) = match drawn {
            Some(k) => {
                // A side of the stair goes onto a line of walls within the tolerance (a
                // stair drawn against a wall), else onto the lattice: the stair does not
                // move the walls.
                let mut xs: Vec<i64> = Vec::new();
                let mut ys: Vec<i64> = Vec::new();
                let mut on_walls = false;
                for side in &stair_sides[k] {
                    let (a, b) = side.across();
                    let m = (a + b) as f64 / 2.0;
                    let (lo, hi) = side.extent();
                    let on = lines
                        .iter()
                        .filter(|l| l.along_x == side.along_x)
                        .filter(|l| {
                            l.members.iter().any(|&(o, kk)| {
                                let (x, y) = shapes[&o][kk].extent();
                                x < hi && lo < y
                            })
                        })
                        .map(|l| ((l.pos as f64 - m).abs(), l.pos))
                        .filter(|(d, _)| *d <= tol as f64)
                        .min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)))
                        .map(|(_, pos)| pos);
                    on_walls |= on.is_some();
                    let on = on.unwrap_or_else(|| round_to(m, lat));
                    if side.along_x {
                        ys.push(on);
                    } else {
                        xs.push(on);
                    }
                }
                let rr = Rect::new(
                    xs.iter().copied().min().unwrap_or(0),
                    ys.iter().copied().min().unwrap_or(0),
                    xs.iter().copied().max().unwrap_or(0),
                    ys.iter().copied().max().unwrap_or(0),
                );
                if !rr.is_proper() {
                    return Err(refused(stair_issue(
                        t.stair_shape.clone(),
                        &stairs[k].handle,
                        vec![t.way_stair_rect.clone()],
                    )));
                }
                let m = stairs[k];
                let dx = m.pts.iter().map(|v| v.0);
                let dy = m.pts.iter().map(|v| v.1);
                let drawn = [
                    dx.clone().min().unwrap_or(0),
                    dy.clone().min().unwrap_or(0),
                    dx.max().unwrap_or(0),
                    dy.max().unwrap_or(0),
                ];
                (rr, m.handle.clone(), Some((drawn, on_walls)))
            }
            None => {
                // A room of a stair on that storey stands for it.
                let room = ins
                    .iter()
                    .find(|r| r.level == lv && r.kind == RoomKind::Stair)
                    .and_then(|r| {
                        Rect::of_poly(&poly(&r.contour)).map(|rr| (rr, r.id.to_string()))
                    });
                let Some((rr, id)) = room else {
                    let from = [("from", storeys[lv].to_string())];
                    return Err(refused(stair_issue(
                        fill(
                            &t.stair_missing,
                            &[from[0].clone(), ("to", storeys[lv + 1].to_string())],
                        ),
                        "",
                        vec![fill(&t.way_stair_draw, &from)],
                    )));
                };
                (rr, id, None)
            }
        };
        let holds = |rr: &Rect| -> bool {
            pair.iter().all(|l| {
                spaces_on(&q, &l.id)
                    .iter()
                    .any(|&i| holds_rect(&q.arch.spaces[i].contour, rr.x0, rr.y0, rr.x1, rr.y1))
            })
        };
        if !holds(&rect) {
            let storey = pair
                .iter()
                .position(|l| {
                    !spaces_on(&q, &l.id).iter().any(|&i| {
                        holds_rect(
                            &q.arch.spaces[i].contour,
                            rect.x0,
                            rect.y0,
                            rect.x1,
                            rect.y1,
                        )
                    })
                })
                .map_or(storeys[lv], |k| storeys[lv + k]);
            return Err(refused(stair_issue(
                fill(&t.stair_room, &[("storey", storey.to_string())]),
                &handle,
                vec![t.way_stair_inside.clone()],
            )));
        }
        let pair_refs: Vec<&sikkatu_model::Level> = pair.to_vec();
        let mut others = arrangements(&q, &rect, &pair_refs);
        let mut got = (!others.is_empty()).then(|| (others.remove(0), rect));
        if got.is_none() {
            // Longer within the tolerance, on one end or both.
            'grow: for e in (1..=2 * tol / lat).map(|k| k * lat) {
                for along_x in [true, false] {
                    for a in (0..=e).step_by(lat as usize) {
                        let b = e - a;
                        if a > tol || b > tol {
                            continue;
                        }
                        let rr = if along_x {
                            Rect::new(rect.x0 - a, rect.y0, rect.x1 + b, rect.y1)
                        } else {
                            Rect::new(rect.x0, rect.y0 - a, rect.x1, rect.y1 + b)
                        };
                        if !holds(&rr) {
                            continue;
                        }
                        if let Some(x) = arrange(&q, &rr, &pair_refs) {
                            got = Some((x, rr));
                            break 'grow;
                        }
                    }
                }
            }
        }
        let Some((a, used)) = got else {
            return Err(refused(stair_short(&q, &rect, &pair_refs, &handle, lv)));
        };
        let id = StrId::new(str0 + lv as u64);
        let st = stair_of(&a, id.clone(), &pair[0].id, &pair[1].id);
        if let Some((d, on_walls)) = drawn_rect {
            let to = [used.x0, used.y0, used.x1, used.y1];
            if d != to {
                let reason = if used != rect {
                    "lengthen"
                } else if on_walls {
                    "align"
                } else {
                    "lattice"
                };
                let mut ch = Change::new("stair", reason);
                ch.ids = vec![id.to_string()];
                ch.handle = Some(handle.clone());
                ch.rect_from = Some(d);
                ch.rect_to = Some(to);
                let r4 = |v: [i64; 4]| format!("{}, {} \u{2013} {}, {}", v[0], v[1], v[2], v[3]);
                ch.text = fill(
                    &t.stair,
                    &[
                        ("id", id.to_string()),
                        ("from", r4(d)),
                        ("to", r4(to)),
                        ("reason", reason_text(reason, lat)),
                    ],
                );
                changes.push(ch);
            }
        }
        placed_stairs.push(st);
        stair_ways.push(others);
    }
    q.arch.stairs = placed_stairs;
    // ---------------------------------------------------------------- the openings
    let o_rules = opening_rules();
    let snap = r.opening_snap_mm.max(1);
    let clear = o_rules.node_clear_mm;
    let frame = light_frame(&q.levels, &q.grid, &q.arch, &frame_rules());
    let cols_on = |l: &WallLine| -> Vec<i64> {
        frame
            .columns
            .iter()
            .filter_map(|&(x, y)| {
                let (t, q) = if l.along_x { (x, y) } else { (y, x) };
                (q == l.pos).then_some(t)
            })
            .collect()
    };
    let walls: Vec<(usize, WallLine)> = q
        .arch
        .walls
        .iter()
        .enumerate()
        .filter_map(|(k, w)| wall_line(w).map(|l| (k, l)))
        .collect();
    let level_ix: BTreeMap<String, usize> = order
        .iter()
        .enumerate()
        .map(|(i, l)| (l.id.to_string(), i))
        .collect();
    let spaces: Vec<&sikkatu_model::Space> = q.arch.spaces.iter().collect();
    let room_ids = |k: usize| -> (Option<usize>, Option<usize>) {
        let w = &q.arch.walls[k];
        let Some(l) = wall_line(w) else {
            return (None, None);
        };
        let on: Vec<usize> = (0..spaces.len())
            .filter(|&i| spaces[i].level == w.level)
            .collect();
        (
            room_at(&spaces, &on, l.along_x, l.pos, l.lo, l.hi, false),
            room_at(&spaces, &on, l.along_x, l.pos, l.lo, l.hi, true),
        )
    };
    let names_of = |rs: &[Option<usize>]| -> String {
        rs.iter()
            .map(|r| match r {
                Some(i) => {
                    let s = spaces[*i];
                    if s.name.is_empty() {
                        s.id.to_string()
                    } else {
                        s.name.clone()
                    }
                }
                None => t.outside.clone(),
            })
            .collect::<Vec<_>>()
            .join(sikkatu_model::lang::list_sep())
    };
    let mut taken: BTreeMap<usize, Vec<(i64, i64)>> = BTreeMap::new();
    let mut given: Vec<Given> = Vec::new();
    // Per given opening: (handle, its change before it has an id).
    let mut pending: Vec<(String, Change)> = Vec::new();
    for o in &s.openings {
        let what = if o.door { &t.door } else { &t.window };
        let mid = ((o.a.0 + o.b.0) as f64 / 2.0, (o.a.1 + o.b.1) as f64 / 2.0);
        let (dx, dy) = ((o.b.0 - o.a.0) as f64, (o.b.1 - o.a.1) as f64);
        let drawn_w = (dx * dx + dy * dy).sqrt();
        // The walls along the drawn line come first (PR 3.13): at a junction the line
        // of a door is as near to the wall that ends there as to its own.
        let across_of = |l: &WallLine| drawn_w >= 1.0 && l.along_x != (dx.abs() >= dy.abs());
        let lv = level_of(o.storey);
        let near = lv.and_then(|lv| {
            walls
                .iter()
                .filter(|(k, _)| level_ix.get(q.arch.walls[*k].level.as_str()) == Some(&lv))
                .map(|&(k, l)| {
                    let (along, across) = if l.along_x {
                        (mid.0, mid.1)
                    } else {
                        (mid.1, mid.0)
                    };
                    let off = (across - l.pos as f64).abs();
                    let beyond = (l.lo as f64 - along).max(along - l.hi as f64).max(0.0);
                    ((off * off + beyond * beyond).sqrt(), k, l)
                })
                .filter(|(d, _, _)| *d <= r.opening_reach_mm as f64)
                .min_by(|a, b| {
                    across_of(&a.2)
                        .cmp(&across_of(&b.2))
                        .then(a.0.total_cmp(&b.0))
                        .then(a.1.cmp(&b.1))
                })
        });
        let dropped = |why: String| -> Change {
            let mut ch = Change::new("opening", "dropped");
            ch.handle = Some(o.handle.clone());
            ch.text = fill(
                &t.dropped,
                &[
                    ("what", what.clone()),
                    ("handle", o.handle.clone()),
                    ("why", why),
                ],
            );
            ch
        };
        let Some((_, k, l)) = near else {
            changes.push(dropped(fill(
                &t.dropped_far,
                &[("reach", r.opening_reach_mm.to_string())],
            )));
            continue;
        };
        let along = if l.along_x { mid.0 } else { mid.1 };
        let (low, high) = room_ids(k);
        let lv = lv.expect("a wall of the storey");
        let storey_h = order[lv].height_mm.0;
        let (kind, width, door_key, sill, head) = if o.door {
            let kinds_of = |r: Option<usize>| r.map(|i| spaces[i].kind);
            let garden =
                |x: Option<RoomKind>| matches!(x, Some(RoomKind::Living | RoomKind::Dining));
            let terrace = |x: Option<RoomKind>| matches!(x, Some(RoomKind::Terrace) | None);
            let (ka, kb) = (kinds_of(low), kinds_of(high));
            let open = |x: Option<RoomKind>| x.is_none_or(|k| rules.is_open(k));
            let outside = open(ka) || open(kb);
            let may_garden = (garden(ka) && terrace(kb)) || (garden(kb) && terrace(ka));
            let best = o_rules
                .types
                .iter()
                .filter(|ty| ty.kind == OpeningKind::Door)
                .filter(|ty| match ty.key.as_str() {
                    "garden" => may_garden,
                    "entry" => outside,
                    _ => true,
                })
                .min_by(|a, b| {
                    (a.width_mm as f64 - drawn_w)
                        .abs()
                        .total_cmp(&(b.width_mm as f64 - drawn_w).abs())
                        .then(b.width_mm.cmp(&a.width_mm))
                })
                .expect("data/openings.json has doors");
            (
                OpeningKind::Door,
                best.width_mm,
                Some(best.key.clone()),
                0,
                best.height_mm,
            )
        } else {
            let w = round_to(drawn_w, snap).max(o_rules.window_min_mm);
            let head = o_rules
                .window_head_mm
                .min(storey_h - o_rules.head_margin_mm);
            (OpeningKind::Window, w, None, o_rules.window_sill_mm, head)
        };
        let want_lo = round_to(along - width as f64 / 2.0, snap);
        let free = free_stretches(
            &l,
            &cols_on(&l),
            taken.get(&k).map_or(&[][..], Vec::as_slice),
            clear,
        );
        // The stretch nearest to where it was drawn that holds it, on the snap.
        let fit = |w: i64| -> Option<i64> {
            free.iter()
                .filter_map(|&(a, b)| {
                    let lo_min = a + (snap - a.rem_euclid(snap)) % snap;
                    let lo_max = (b - w) - (b - w).rem_euclid(snap);
                    (lo_min <= lo_max).then(|| want_lo.clamp(lo_min, lo_max))
                })
                .min_by_key(|&lo| ((lo - want_lo).abs(), lo))
        };
        let mut width = width;
        let mut lo = fit(width);
        if lo.is_none() && kind == OpeningKind::Window {
            // Narrower, but not by more than allowed.
            let longest = free.iter().map(|(a, b)| b - a).max().unwrap_or(0);
            let w2 = longest - longest.rem_euclid(snap);
            if width - w2 <= r.opening_max_resize_mm && w2 >= o_rules.window_min_mm {
                width = w2;
                lo = fit(width);
            }
        }
        let Some(lo) = lo else {
            changes.push(dropped(fill(
                &t.dropped_narrow,
                &[("width", width.to_string())],
            )));
            continue;
        };
        taken.entry(k).or_default().push((lo, lo + width));
        let into = if kind == OpeningKind::Door {
            match (low, high) {
                (Some(a), Some(b)) => {
                    let hub = |i: usize| rules.is_hub(spaces[i].kind);
                    Some(match (hub(a), hub(b)) {
                        (true, false) => b,
                        (false, true) => a,
                        _ if spaces[b].net_area_m2.0 < spaces[a].net_area_m2.0 => b,
                        _ => a,
                    })
                }
                (Some(a), None) | (None, Some(a)) => Some(a),
                (None, None) => None,
            }
        } else {
            None
        };
        given.push(Given {
            wall: k,
            lo,
            hi: lo + width,
            kind,
            sill,
            head,
            door_key,
            into,
            handle: o.handle.clone(),
        });
        let centre_from = along.round() as i64;
        let centre_to = lo + width / 2;
        let w_from = drawn_w.round() as i64;
        let shift = centre_to - centre_from;
        let reason = if shift.abs() > snap {
            "clear"
        } else if width != w_from && o.door {
            "type"
        } else if shift != 0 || width != w_from {
            "lattice"
        } else {
            ""
        };
        if !reason.is_empty() {
            let mut ch = Change::new("opening", reason);
            ch.handle = Some(o.handle.clone());
            ch.axis = Some(if l.along_x { "x" } else { "y" });
            ch.from_mm = Some(centre_from);
            ch.to_mm = Some(centre_to);
            ch.shift_mm = Some(shift);
            ch.width_from_mm = Some(w_from);
            ch.width_to_mm = Some(width);
            ch.text = names_of(&[low, high]);
            pending.push((o.handle.clone(), ch));
        }
    }
    let (mut placed, mut handles) = place_with(&q, Some(&given));
    // Where a person cannot walk to a room past a stair, the stair stands another way in
    // the rectangle the user drew, if one lets every room be walked to (PR 3.16).
    let walks = |q: &Project, placed: &crate::openings::Placed| -> bool {
        let mut r = q.clone();
        r.arch.openings = placed.openings.clone();
        sikkatu_verify::walk::walked(&r).iter().all(|w| w.reached)
    };
    if !walks(&q, &placed) {
        let first = q.arch.stairs.clone();
        'ways: for (k, others) in stair_ways.iter().enumerate() {
            for a in others {
                let s = &first[k];
                q.arch.stairs = first.clone();
                q.arch.stairs[k] = stair_of(a, s.id.clone(), &s.from, &s.to);
                let (p2, h2) = place_with(&q, Some(&given));
                if walks(&q, &p2) {
                    (placed, handles) = (p2, h2);
                    break 'ways;
                }
            }
            q.arch.stairs = first.clone();
        }
    }
    q.arch.openings = placed.openings.clone();
    q.lib.opening_types.extend(placed.types.iter().cloned());
    for (o, h) in placed.openings.iter().zip(&handles) {
        let w = q.arch.walls.iter().position(|w| w.id == o.host);
        let (low, high) = w.map_or((None, None), room_ids);
        match h {
            Some(h) => {
                if let Some((_, ch)) = pending.iter_mut().find(|(x, _)| x == h) {
                    let what = if o.kind == OpeningKind::Door {
                        &t.door
                    } else {
                        &t.window
                    };
                    ch.ids = vec![o.id.to_string()];
                    ch.text = fill(
                        &t.opening,
                        &[
                            ("what", what.clone()),
                            ("id", o.id.to_string()),
                            ("rooms", ch.text.clone()),
                            ("from", ch.from_mm.unwrap_or(0).to_string()),
                            ("to", ch.to_mm.unwrap_or(0).to_string()),
                            ("axis", ch.axis.unwrap_or("x").to_string()),
                            ("wfrom", ch.width_from_mm.unwrap_or(0).to_string()),
                            ("wto", ch.width_to_mm.unwrap_or(0).to_string()),
                            ("reason", reason_text(ch.reason, snap)),
                        ],
                    );
                }
            }
            None => {
                let mut ch = Change::new("opening", "added");
                ch.ids = vec![o.id.to_string()];
                ch.width_to_mm = Some(o.width_mm.0);
                let room = |r: Option<usize>| names_of(&[r]);
                ch.text = if o.kind == OpeningKind::Window {
                    fill(
                        &t.added_window,
                        &[("id", o.id.to_string()), ("room", room(low.or(high)))],
                    )
                } else if low.is_none() || high.is_none() {
                    fill(
                        &t.added_entry,
                        &[("id", o.id.to_string()), ("room", room(low.or(high)))],
                    )
                } else {
                    // The room the door was added for: the one one does not pass through,
                    // else the smaller.
                    let into = match (low, high) {
                        (Some(a), Some(b)) => {
                            let hub = |i: usize| rules.is_hub(spaces[i].kind);
                            match (hub(a), hub(b)) {
                                (true, false) => high,
                                (false, true) => low,
                                _ if spaces[b].net_area_m2.0 < spaces[a].net_area_m2.0 => high,
                                _ => low,
                            }
                        }
                        _ => high,
                    };
                    fill(
                        &t.added_door,
                        &[
                            ("id", o.id.to_string()),
                            ("rooms", names_of(&[low, high])),
                            ("room", room(into)),
                        ],
                    )
                };
                changes.push(ch);
            }
        }
    }
    changes.extend(pending.into_iter().map(|(_, c)| c));
    // ---------------------------------------------------------------- the roof
    let ground: Vec<&RoomIn> = ins.iter().filter(|r| r.level == 0).collect();
    let ground_area: i128 = ground.iter().map(|r| poly(&r.contour).area()).sum();
    let roofed = if ground_area == fp.area() {
        roof::place(&q, &fp)
    } else {
        outline(&ground).and_then(|o| roof::place_outline(&q, &o))
    };
    let mut roof_later = false;
    let mut roof_note = String::new();
    if let Some(rf) = roofed {
        for (id, ha, hb) in &rf.raised {
            if let Some(wl) = q.arch.walls.iter_mut().find(|x| &x.id == id) {
                wl.height_mm = *ha;
                wl.height_b_mm = *hb;
            }
        }
        roof_later = rf.pitched_later;
        if rf.pitched_later {
            roof_note = if ground_area == fp.area() {
                plan_texts().roof_later.clone()
            } else {
                t.roof_outline.clone()
            };
        }
        q.arch.roofs = vec![rf.roof];
    }
    q.normalize();
    // ---------------------------------------------------------------- the result
    let (issues, _) = plan_issues(&q);
    let errors: Vec<Issue> = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .cloned()
        .collect();
    // With the wishes of the user's words the plan leaves undone (PR 3.14).
    let mut warnings: Vec<Issue> = issues
        .into_iter()
        .filter(|i| i.severity != Severity::Error)
        .collect();
    warnings.extend(sikkatu_verify::brief_issues(&q));
    let fr = derive_frame(&q.levels, &q.grid, &q.arch);
    let fc = counts(&fr);
    let mut areas: Vec<AreaRow> = Vec::new();
    for (i, (m, r)) in rooms.iter().enumerate() {
        let drawn = Poly::new(m.pts.iter().map(|&(x, y)| Pt::new(x, y)).collect()).area();
        let model = poly(&ins[i].contour).area();
        let net = q
            .arch
            .spaces
            .iter()
            .find(|s| s.id == r.id)
            .map_or(0.0, |s| s.net_area_m2.0);
        areas.push(AreaRow {
            id: r.id.to_string(),
            name: r.name.clone(),
            storey: m.storey,
            sketch_m2: round2(drawn as f64 / 1e6),
            model_m2: round2(model as f64 / 1e6),
            net_m2: round2(net),
        });
    }
    areas.sort_by(|a, b| sikkatu_model::cmp_ids(&a.id, &b.id));
    let count = |k: OpeningKind| q.arch.openings.iter().filter(|o| o.kind == k).count();
    let roof_word = q.arch.roofs.first().map_or(String::new(), |rf| {
        let key = match rf.kind {
            sikkatu_model::RoofKind::Flat => "flat",
            sikkatu_model::RoofKind::Shed => "shed",
            sikkatu_model::RoofKind::Gable => "gable",
            sikkatu_model::RoofKind::Hip => "hip",
        };
        fill(
            plan_texts().roof_names.get(key).map_or("", |s| s.as_str()),
            &[("deg", sikkatu_model::input::num(rf.slope_deg.0))],
        )
    });
    let mut explain = fill(
        &t.explain,
        &[
            ("w", metres(fp.width())),
            ("d", metres(fp.height())),
            ("levels", n_levels.to_string()),
            ("rooms", ins.len().to_string()),
            ("doors", count(OpeningKind::Door).to_string()),
            ("windows", count(OpeningKind::Window).to_string()),
            ("roof", roof_word),
            ("columns", fc.columns.to_string()),
            ("changes", changes.len().to_string()),
            ("max", max_shift.to_string()),
        ],
    );
    if !roof_note.is_empty() {
        explain.push(' ');
        explain.push_str(&roof_note);
    }
    if let Some(unmet) = sikkatu_verify::brief::unmet_sentence(&warnings) {
        explain.push(' ');
        explain.push_str(&unmet);
    }
    let wishes = sikkatu_verify::brief::wishes(&q);
    if let Some(left) = sikkatu_verify::brief::unchecked_sentence(&wishes) {
        explain.push(' ');
        explain.push_str(&left);
    }
    let candidate = Candidate {
        id: "c1".into(),
        score: 0.0,
        scores: Default::default(),
        issues: warnings,
        explain,
        footprint: [fp.x0, fp.y0, fp.x1, fp.y1],
        frame: FrameSummary {
            columns: fc.columns,
            in_rooms: fc.in_rooms,
            over_soft: fc.over_soft,
        },
        roof_later,
        levels: built.levels,
        grid: built.grid,
        lib: LibAdd {
            materials: built.materials,
            wall_types: built.wall_types,
            opening_types: placed.types,
        },
        arch: q.arch,
        changes,
        areas,
        wishes,
    };
    Ok(SketchPlan {
        candidate,
        errors,
        max_shift_mm: max_shift,
    })
}

/// The words of a reason.
fn reason_text(reason: &str, step: i64) -> String {
    let t = sikkatu_model::catalog::sketch_plan_texts();
    fill(
        t.reasons.get(reason).map_or(reason, |s| s.as_str()),
        &[("lattice", step.to_string())],
    )
}

fn stair_issue(detail: String, handle: &str, ways: Vec<String>) -> Issue {
    let t = sikkatu_model::catalog::sketch_plan_texts();
    let ids = if handle.is_empty() {
        Vec::new()
    } else {
        vec![handle.to_string()]
    };
    let mut i = Issue::new(Code::StairGeometry, ids, &[("detail", detail.clone())]);
    // The stair of a sketch is named by its object; it has no id of the model yet.
    i.message = if handle.is_empty() {
        fill(&t.stair_unnamed, &[("detail", detail)])
    } else {
        fill(
            &t.stair_named,
            &[("handle", handle.to_string()), ("detail", detail)],
        )
    };
    if !ways.is_empty() {
        i.hint = ways.join("; ");
    }
    i
}

/// The refusal of a stair too short for its rectangle: the sizes a straight and a
/// U-shaped stair need, and the cheapest way to get one.
fn stair_short(
    q: &Project,
    rect: &Rect,
    pair: &[&sikkatu_model::Level],
    handle: &str,
    lv: usize,
) -> Issue {
    let t = sikkatu_model::catalog::sketch_plan_texts();
    let (inner, _) = inner_box(q, rect, pair);
    let height = pair[1].elevation_mm.0 - pair[0].elevation_mm.0;
    let shapes = stair_shapes(height);
    let w = plan_rules().stair.flight_width_mm;
    // The walls around the rectangle take this much of each size.
    let (lose_x, lose_y) = (rect.width() - inner.width(), rect.height() - inner.height());
    let holds = |rr: &Rect| -> bool {
        pair.iter().all(|l| {
            q.arch
                .spaces
                .iter()
                .any(|s| s.level == l.id && holds_rect(&s.contour, rr.x0, rr.y0, rr.x1, rr.y1))
        })
    };
    let room_at_point = |x: i64, y: i64| -> String {
        q.arch
            .spaces
            .iter()
            .find(|s| {
                s.level == pair[0].id
                    && Poly::new(s.contour.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect())
                        .contains(Pt::new(x, y))
            })
            .map_or_else(
                || t.outside.clone(),
                |s| {
                    if s.name.is_empty() {
                        s.id.to_string()
                    } else {
                        s.name.clone()
                    }
                },
            )
    };
    // (wider, stays in its room, longer, kind key, kind, along x, length, width, room)
    type Opt = (
        i64,
        bool,
        i64,
        &'static str,
        StairKind,
        bool,
        i64,
        i64,
        String,
    );
    let mut options: Vec<Opt> = Vec::new();
    for kind in [StairKind::Straight, StairKind::UShape] {
        let (run, across) = stair_extent(kind, shapes.risers as u32, shapes.tread_mm, w, height);
        for along_x in [true, false] {
            let (len, wid) = if along_x {
                (run + lose_x, across + lose_y)
            } else {
                (run + lose_y, across + lose_x)
            };
            let (have_len, have_wid) = if along_x {
                (rect.width(), rect.height())
            } else {
                (rect.height(), rect.width())
            };
            let longer = (len - have_len).max(0);
            let wider = (wid - have_wid).max(0);
            let key = match kind {
                StairKind::Straight => "straight",
                StairKind::UShape => "u_shape",
            };
            // The rectangle grown at its far end, else at its near end: inside the room
            // it stands in, or into the room beyond.
            let grown = |far: bool| -> Rect {
                match (along_x, far) {
                    (true, true) => Rect::new(rect.x0, rect.y0, rect.x1 + longer, rect.y1),
                    (true, false) => Rect::new(rect.x0 - longer, rect.y0, rect.x1, rect.y1),
                    (false, true) => Rect::new(rect.x0, rect.y0, rect.x1, rect.y1 + longer),
                    (false, false) => Rect::new(rect.x0, rect.y0 - longer, rect.x1, rect.y1),
                }
            };
            let end = [true, false].into_iter().find(|&far| holds(&grown(far)));
            let far = end.unwrap_or(true);
            let probe = match (along_x, far) {
                (true, true) => (rect.x1 + longer / 2, (rect.y0 + rect.y1) / 2),
                (true, false) => (rect.x0 - longer / 2, (rect.y0 + rect.y1) / 2),
                (false, true) => ((rect.x0 + rect.x1) / 2, rect.y1 + longer / 2),
                (false, false) => ((rect.x0 + rect.x1) / 2, rect.y0 - longer / 2),
            };
            let room = room_at_point(probe.0, probe.1);
            options.push((
                wider,
                end.is_none(),
                longer,
                key,
                kind,
                along_x,
                len,
                wid,
                room,
            ));
        }
    }
    options.sort_by(|a, b| (a.0, a.1, a.2, a.3, !a.5).cmp(&(b.0, b.1, b.2, b.3, !b.5)));
    let mut ways: Vec<String> = Vec::new();
    // A longer rectangle, at the cost of the room it grows into; then the stair of the
    // other kind in the rectangle it needs.
    let first = options.iter().find(|o| o.0 == 0 && o.2 > 0);
    if let Some(o) = first {
        ways.push(fill(
            &t.way_longer,
            &[
                ("mm", o.2.to_string()),
                ("len", o.6.to_string()),
                ("axis", if o.5 { "x" } else { "y" }.to_string()),
                ("room", o.8.clone()),
            ],
        ));
    }
    let other = options.iter().find(|o| first.is_none_or(|f| f.4 != o.4));
    if let Some(o) = other {
        let (wx, wy) = if o.5 { (o.6, o.7) } else { (o.7, o.6) };
        let tpl = if o.4 == StairKind::UShape {
            &t.way_u
        } else {
            &t.way_straight
        };
        ways.push(fill(tpl, &[("w", wx.to_string()), ("d", wy.to_string())]));
    }
    let detail = fill(
        &t.stair_short,
        &[
            ("from", (lv + 1).to_string()),
            ("to", (lv + 2).to_string()),
            ("w", rect.width().to_string()),
            ("d", rect.height().to_string()),
            ("h", height.to_string()),
        ],
    );
    let need: Vec<serde_json::Value> = options
        .iter()
        .map(|o| {
            serde_json::json!({
                "kind": o.3,
                "along": if o.5 { "x" } else { "y" },
                "length_mm": o.6,
                "width_mm": o.7,
                "longer_mm": o.2,
                "wider_mm": o.0,
                "room": o.8,
            })
        })
        .collect();
    stair_issue(detail, handle, ways)
        .with_data("reason", serde_json::json!("short"))
        .with_data("storey", serde_json::json!(lv + 1))
        .with_data(
            "rect",
            serde_json::json!([rect.x0, rect.y0, rect.x1, rect.y1]),
        )
        .with_data("need", serde_json::json!(need))
}

/// The outline of the rooms of the lowest storey, counterclockwise; none when they are
/// not one piece without holes.
fn outline(ground: &[&RoomIn]) -> Option<Vec<Xy>> {
    outline_of(
        &ground
            .iter()
            .map(|r| r.contour.as_slice())
            .collect::<Vec<_>>(),
    )
}

/// The outline of contours that make one piece without holes, counterclockwise, with no
/// corner on a straight side; none otherwise. The edits roof a storey by it (PR 3.14).
pub(crate) fn outline_of(contours: &[&[Xy]]) -> Option<Vec<Xy>> {
    // Joined two at a time, any two that make one piece without a hole, until one is
    // left: rooms in any order (two that only meet through a third join later, PR 3.14;
    // a ring of rooms round a room joins that room before it closes, PR 3.15).
    let mut pieces: Vec<Poly> = contours.iter().map(|c| poly(c)).collect();
    while pieces.len() > 1 {
        let mut joined = None;
        'pairs: for i in 0..pieces.len() {
            for j in i + 1..pieces.len() {
                let u = union(&pieces[i], &pieces[j]).ok()?;
                if u.shapes.len() == 1 && u.shapes[0].holes.is_empty() {
                    joined = Some((i, j, u.shapes[0].outer.clone()));
                    break 'pairs;
                }
            }
        }
        let (i, j, outer) = joined?;
        pieces[i] = outer;
        pieces.remove(j);
    }
    let acc = pieces.pop();
    let ring = acc?.to_ccw();
    // Corners on a straight side go.
    let mut v: Vec<Pt> = ring.points().to_vec();
    let mut changed = true;
    while changed && v.len() > 4 {
        changed = false;
        let n = v.len();
        for k in 0..n {
            let (a, b, c) = (v[(k + n - 1) % n], v[k], v[(k + 1) % n]);
            if (a.x == b.x && b.x == c.x) || (a.y == b.y && b.y == c.y) {
                v.remove(k);
                changed = true;
                break;
            }
        }
    }
    Some(v.iter().map(|p| Xy::new(p.x, p.y)).collect())
}
