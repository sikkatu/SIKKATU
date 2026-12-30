// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a plan has when it is whole, beside its rules (PR 3.14), part of the check
//! `plan`. The edits and the generator never break these; a model edited by hand or by
//! an outside tool can, and the check names it:
//!
//! - `wall-missing`: a wall stands wherever the generator puts one: between two rooms
//!   unless both are open or a stair meets a room one passes through, between a room
//!   and an open one, and round the rooms that are not open.
//! - `wall-height-mismatch`: a wall runs from the floor to the slab of its storey; on
//!   the highest storey an outside wall may rise to the underside of the roof, no
//!   higher, all along its top (PR 5.7: a gable, and a wall that two slopes meet over); a
//!   wall with no room of its storey on one side, over a room two storeys high below, may
//!   be as low as the guard of a gallery (PR 3.15).
//! - `room-area-mismatch`: the area of a room is its contour less the strips of the
//!   walls ([`net_area_mm2`]), within 0.01 m².
//! - `roof-misplaced`: a roof covers the highest storey by the axes of its walls, with
//!   the opening over a room two storeys high below it (PR 3.15), its underside is not
//!   below the top of those walls, and its edge does not go over the boundary of the plot
//!   (PR 5.7).
//! - `door-to-void`: a door has a room (an open terrace counts) on both sides, but the
//!   entrance from outside, on the lowest storey only; so a door on an upper storey is
//!   never an entrance.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use sikkatu_geom::ortho::{minus, or, Raster};
use sikkatu_geom::Poly;
use sikkatu_model::facade::body;
use sikkatu_model::lang::{num, num2};
use sikkatu_model::program::plan_rules;
use sikkatu_model::terrace;
use sikkatu_model::units::poly;
use sikkatu_model::{Code, Issue, LvlId, OpeningKind, Project, Roof, Space};

use crate::layout::{holds_point, room_at, room_sides, wall_line};
use crate::plan::{double_height, fill, levels_in_order, plan_texts};
use crate::slopes;

/// The net area of each room of storey `level` in mm², as the generator and the edits
/// work it out: the contour less the strips of the walls of the storey, counted in
/// cells. Indices are into `p.arch.spaces`.
pub fn net_areas(p: &Project, level: &LvlId) -> Vec<(usize, i128)> {
    let strips: Vec<Poly> = p
        .arch
        .walls
        .iter()
        .filter(|w| &w.level == level)
        .filter_map(|w| Some(body(p, w)?.poly()))
        .collect();
    let rooms: Vec<(usize, Poly)> = p
        .arch
        .spaces
        .iter()
        .enumerate()
        .filter(|(_, s)| &s.level == level)
        .map(|(i, s)| (i, poly(&s.contour)))
        .collect();
    let refs: Vec<&Poly> = strips.iter().chain(rooms.iter().map(|(_, q)| q)).collect();
    if refs.is_empty() {
        return Vec::new();
    }
    let ras = Raster::new(&refs, &[]);
    let walled = strips
        .iter()
        .fold(ras.empty(), |acc, s| or(&acc, &ras.mask(s)));
    rooms
        .iter()
        .map(|(i, q)| (*i, ras.area(&minus(&ras.mask(q), &walled))))
        .collect()
}

/// The net area of room `s` in mm² ([`net_areas`]).
pub fn net_area_mm2(p: &Project, s: &Space) -> i128 {
    let at = p.arch.spaces.iter().position(|x| x.id == s.id);
    net_areas(p, &s.level)
        .into_iter()
        .find(|(i, _)| Some(*i) == at)
        .map_or(0, |(_, a)| a)
}

/// The tolerance of a height, mm: the generator rounds the points of a roof and the heights
/// of the walls under it to whole mm each.
const HEIGHT_TOL: f64 = 2.0;

/// Less than this of a room without a roof, or of a roof over the boundary, is rounding,
/// mm²: the corners of a plot stand anywhere, those of a plan on whole millimetres.
const SLIVER_MM2: i128 = 10_000;

/// m² to two decimals, as the tolerance of an area is 0.01 m².
fn m2_fine(mm2: i128) -> String {
    let s = format!("{:.2}", mm2 as f64 / 1e6);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

/// Whether `(x, y)` lies inside the polygon `c` or on it; any polygon, not only an
/// orthogonal one (the planes of a hip roof).
fn in_polygon(c: &[(i64, i64)], x: i64, y: i64) -> bool {
    let n = c.len();
    let (x, y) = (i128::from(x), i128::from(y));
    let mut inside = false;
    for i in 0..n {
        let (ax, ay) = (i128::from(c[i].0), i128::from(c[i].1));
        let (bx, by) = (i128::from(c[(i + 1) % n].0), i128::from(c[(i + 1) % n].1));
        let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
        if cross == 0 && ax.min(bx) <= x && x <= ax.max(bx) && ay.min(by) <= y && y <= ay.max(by) {
            return true;
        }
        // The side crosses the ray to +x: one end above y, the other not.
        if (ay > y) != (by > y) {
            // x of the crossing > x, without division: sign of the cross product.
            let right = if by > ay { cross > 0 } else { cross < 0 };
            if right {
                inside = !inside;
            }
        }
    }
    inside
}

/// The storeys whose rooms overlap or leave a gap (`plan-room-overlap`, `plan-gap`
/// among `found`): their walls, areas and doors follow from that fault, so they are not
/// judged again.
fn broken_levels(p: &Project, found: &[Issue]) -> BTreeSet<LvlId> {
    let mut out = BTreeSet::new();
    for i in found {
        if !matches!(i.code, Code::PlanRoomOverlap | Code::PlanGap) {
            continue;
        }
        for id in &i.ids {
            if let Some(l) = p.levels.iter().find(|l| l.id.as_str() == id) {
                out.insert(l.id.clone());
            }
            if let Some(s) = p.arch.spaces.iter().find(|s| s.id.as_str() == id) {
                out.insert(s.level.clone());
            }
        }
    }
    out
}

/// A side of a room on a line: from, to, the room, and whether the room lies on the high
/// side of the line.
type SideOn = (i64, i64, usize, bool);

fn walls_missing(p: &Project, broken: &BTreeSet<LvlId>, out: &mut Vec<Issue>) {
    let rules = plan_rules();
    for level in levels_in_order(p) {
        if broken.contains(&level.id) {
            continue;
        }
        let rooms: Vec<&Space> = p
            .arch
            .spaces
            .iter()
            .filter(|s| s.level == level.id)
            .collect();
        let open = |s: &Space| rules.is_open(s.kind);
        // Line -> the sides of rooms on it: (lo, hi, room, the room on the high side).
        let mut lines: BTreeMap<(bool, i64), Vec<SideOn>> = BTreeMap::new();
        for (i, s) in rooms.iter().enumerate() {
            for sd in room_sides(&s.contour) {
                lines.entry((sd.along_x, sd.pos)).or_default().push((
                    sd.lo,
                    sd.hi,
                    i,
                    sd.inside_high,
                ));
            }
        }
        let walls: Vec<_> = p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == level.id)
            .filter_map(wall_line)
            .collect();
        for (&(along_x, pos), sides) in &lines {
            let mut cuts: Vec<i64> = sides.iter().flat_map(|s| [s.0, s.1]).collect();
            cuts.sort_unstable();
            cuts.dedup();
            let walled: Vec<(i64, i64)> = walls
                .iter()
                .filter(|l| l.along_x == along_x && l.pos == pos)
                .map(|l| (l.lo, l.hi))
                .collect();
            // Stretches that need a wall and have none, joined while the rooms stay.
            let mut gaps: Vec<(i64, i64, Option<usize>, Option<usize>)> = Vec::new();
            for c in cuts.windows(2) {
                let (a, b) = (c[0], c[1]);
                let side = |high: bool| {
                    sides
                        .iter()
                        .find(|s| s.3 == high && s.0 <= a && b <= s.1)
                        .map(|s| s.2)
                };
                let (low, high) = (side(false), side(true));
                let needs = match (low, high) {
                    (Some(x), Some(y)) => {
                        let (x, y) = (rooms[x], rooms[y]);
                        match (open(x), open(y)) {
                            (false, false) => !rules.merged(x.kind, y.kind),
                            (true, true) => false,
                            _ => true,
                        }
                    }
                    // Round a terrace on a roof a parapet (PR 5.7).
                    (Some(x), None) | (None, Some(x)) => {
                        !open(rooms[x]) || rooms[x].open_sky.is_some()
                    }
                    (None, None) => false,
                };
                if !needs {
                    continue;
                }
                for (x0, x1) in crate::layout::uncovered(a, b, &walled) {
                    match gaps.last_mut() {
                        Some(g) if g.1 == x0 && g.2 == low && g.3 == high => g.1 = x1,
                        _ => gaps.push((x0, x1, low, high)),
                    }
                }
            }
            for (lo, hi, low, high) in gaps {
                let mut ids: Vec<String> = [low, high]
                    .iter()
                    .flatten()
                    .map(|&i| rooms[i].id.to_string())
                    .collect();
                ids.sort();
                let a = ids[0].clone();
                let b = ids
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| plan_texts().the_street.clone());
                out.push(
                    Issue::new(
                        Code::WallMissing,
                        ids,
                        &[
                            ("a", a),
                            ("b", b),
                            ("len", (hi - lo).to_string()),
                            ("axis", if along_x { "y" } else { "x" }.to_string()),
                            ("pos", pos.to_string()),
                            ("lo", lo.to_string()),
                            ("hi", hi.to_string()),
                        ],
                    )
                    .with_data("level", json!(level.id.as_str())),
                );
            }
        }
    }
}

/// The underside of roof `r` at (x, y): the plane it lies in, through the first three of
/// its points that are not on one line; none where no plane of it lies over the point.
fn underside(r: &Roof, x: i64, y: i64) -> Option<f64> {
    for pl in &r.planes {
        let flat: Vec<(i64, i64)> = pl.points.iter().map(|q| (q.0 .0, q.1 .0)).collect();
        if flat.len() < 3 || !in_polygon(&flat, x, y) {
            continue;
        }
        let pts: Vec<[f64; 3]> = pl
            .points
            .iter()
            .map(|q| [q.0 .0 as f64, q.1 .0 as f64, q.2 .0 as f64])
            .collect();
        let o = pts[0];
        for k in 1..pts.len() {
            for j in k + 1..pts.len() {
                let u = [pts[k][0] - o[0], pts[k][1] - o[1], pts[k][2] - o[2]];
                let v = [pts[j][0] - o[0], pts[j][1] - o[1], pts[j][2] - o[2]];
                let n = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                if n[2] != 0.0 {
                    return Some(
                        o[2] - (n[0] * (x as f64 - o[0]) + n[1] * (y as f64 - o[1])) / n[2],
                    );
                }
            }
        }
    }
    None
}

/// Whether wall `w` has no room of its storey on one side and there, below, a room two
/// storeys high: the guard of a gallery along the opening over that room.
fn guards_opening(p: &Project, w: &sikkatu_model::Wall, high: &[(LvlId, &Space)]) -> bool {
    let Some(l) = wall_line(w) else { return false };
    let below: Vec<&Space> = high
        .iter()
        .filter(|(above, _)| above == &w.level)
        .map(|(_, s)| *s)
        .collect();
    if below.is_empty() {
        return false;
    }
    let spaces: Vec<&Space> = p.arch.spaces.iter().collect();
    let rooms: Vec<usize> = (0..spaces.len())
        .filter(|&i| spaces[i].level == w.level)
        .collect();
    let mid = (l.lo + l.hi) / 2;
    [false, true].iter().any(|&side| {
        let off = if side { 1 } else { -1 };
        let (x, y) = if l.along_x {
            (mid, l.pos + off)
        } else {
            (l.pos + off, mid)
        };
        room_at(&spaces, &rooms, l.along_x, l.pos, mid - 1, mid + 1, side).is_none()
            && below.iter().any(|s| holds_point(&s.contour, x, y))
    })
}

/// Where the top of `w` is held against its storey and the roof: how far along its axis,
/// the point and the height there, mm. Its ends, the bends of its top, and between them the
/// places where the slopes of a roof part over it: from one to the next both go straight.
fn along_top(p: &Project, w: &sikkatu_model::Wall) -> Vec<(i64, i64, i64)> {
    let mut at: Vec<f64> = w.top().iter().map(|q| q.0).collect();
    let len = w.length();
    let (ax, ay) = (w.a.0 .0 as f64, w.a.1 .0 as f64);
    let (dx, dy) = (w.b.0 .0 as f64 - ax, w.b.1 .0 as f64 - ay);
    let planes = p.arch.roofs.iter().flat_map(|r| &r.planes);
    for ring in planes.map(|q| &q.points).filter(|_| w.external) {
        for (i, c) in ring.iter().enumerate() {
            let d = ring[(i + 1) % ring.len()];
            let (cx, cy) = (c.0 .0 as f64, c.1 .0 as f64);
            let (ex, ey) = (d.0 .0 as f64 - cx, d.1 .0 as f64 - cy);
            let det = dx * ey - dy * ex;
            if det == 0.0 {
                continue;
            }
            let t = ((cx - ax) * ey - (cy - ay) * ex) / det;
            let u = ((cx - ax) * dy - (cy - ay) * dx) / det;
            // A millimetre from an end or from a bend is that end or bend.
            let t = t * len;
            let inside = (0.0..=1.0).contains(&u) && 1.0 < t && t < len - 1.0;
            if inside && at.iter().all(|q| (q - t).abs() > 1.0) {
                at.push(t);
            }
        }
    }
    at.sort_by(f64::total_cmp);
    let point = |t: f64| {
        let s = if len > 0.0 { t / len } else { 0.0 };
        let (x, y) = ((ax + dx * s).round(), (ay + dy * s).round());
        (x as i64, y as i64, w.top_at(t).round() as i64)
    };
    at.into_iter().map(point).collect()
}

fn wall_heights(p: &Project, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let order = levels_in_order(p);
    let Some(top) = order.last().map(|l| l.id.clone()) else {
        return;
    };
    let high = double_height(p);
    let railing = crate::brief::railing_mm();
    for w in &p.arch.walls {
        let Some(level) = p.levels.iter().find(|l| l.id == w.level) else {
            continue;
        };
        let parapet = terrace::parapet_of(p, w).is_some();
        let guard = parapet || guards_opening(p, w, &high);
        // The guard of a gallery reaches at least `railing_mm`, the parapet of a terrace on a
        // roof `parapet_top_mm`.
        let h = if parapet {
            terrace::parapet_top_mm().min(level.height_mm.0)
        } else if guard {
            railing.min(level.height_mm.0)
        } else {
            level.height_mm.0
        };
        let mut problems = Vec::new();
        for (x, y, got) in along_top(p, w) {
            let say = |tpl: &str, want: i64| {
                fill(
                    tpl,
                    &[
                        ("x", x.to_string()),
                        ("y", y.to_string()),
                        ("got", got.to_string()),
                        ("want", want.to_string()),
                    ],
                )
            };
            if got < h {
                problems.push(say(&t.wall_low, h));
                continue;
            }
            if got == h || (guard && got <= level.height_mm.0) {
                continue;
            }
            // Higher than the storey: only an outside wall of the highest storey, and no
            // higher than the underside of the roof over it.
            let under = p
                .arch
                .roofs
                .iter()
                .filter_map(|r| underside(r, x, y))
                .min_by(f64::total_cmp)
                .map(|z| z - level.elevation_mm.0 as f64);
            match under {
                Some(u) if w.external && w.level == top && (got as f64) <= u + HEIGHT_TOL => {}
                Some(u) if w.external && w.level == top => {
                    problems.push(say(&t.wall_high_roof, u.round() as i64));
                }
                _ => problems.push(say(&t.wall_high, h)),
            }
        }
        if !problems.is_empty() {
            out.push(Issue::new(
                Code::WallHeightMismatch,
                vec![w.id.to_string()],
                &[
                    ("id", w.id.to_string()),
                    ("level", level.id.to_string()),
                    ("detail", problems.join("; ")),
                ],
            ));
        }
    }
}

fn room_areas(p: &Project, broken: &BTreeSet<LvlId>, out: &mut Vec<Issue>) {
    for level in levels_in_order(p) {
        if broken.contains(&level.id) {
            continue;
        }
        for (i, net) in net_areas(p, &level.id) {
            let s = &p.arch.spaces[i];
            let have = (s.net_area_m2.0 * 1e6).round() as i128;
            if (have - net).abs() > 10_000 {
                out.push(
                    Issue::new(
                        Code::RoomAreaMismatch,
                        vec![s.id.to_string()],
                        &[
                            ("id", s.id.to_string()),
                            ("have", m2_fine(have)),
                            ("want", m2_fine(net)),
                        ],
                    )
                    .with_data("net_area_mm2", json!(net as i64)),
                );
            }
        }
    }
}

/// What is wrong with the slopes of a roof, in words.
fn told_of(w: &slopes::Wrong) -> String {
    use slopes::Wrong;
    let t = plan_texts();
    let area = |tpl: &str, mm2: i128| fill(tpl, &[("area", num2(mm2 as f64 / 1e6))]);
    let at = |tpl: &str, [x, y]: [i64; 2], more: [(&str, String); 2]| {
        let [a, b] = more;
        fill(tpl, &[("x", x.to_string()), ("y", y.to_string()), a, b])
    };
    match w {
        Wrong::Twice { mm2 } => area(&t.roof_twice, *mm2),
        Wrong::Hole { mm2 } => area(&t.roof_hole, *mm2),
        Wrong::Step { at: q, z: [a, b] } => {
            let z = [("one", a.to_string()), ("other", b.to_string())];
            at(&t.roof_step, *q, z)
        }
        Wrong::Angle { n, have, want } => fill(
            &t.roof_angle,
            &[
                ("n", n.to_string()),
                ("have", num(*have)),
                ("want", num(*want)),
            ],
        ),
        Wrong::High { at: q, z, want } => {
            let z = [("z", z.to_string()), ("want", want.to_string())];
            at(&t.roof_height, *q, z)
        }
        Wrong::Water { at: [x, y] } => {
            fill(&t.roof_water, &[("x", x.to_string()), ("y", y.to_string())])
        }
    }
}

fn roofs(p: &Project, out: &mut Vec<Issue>) {
    let t = plan_texts();
    let rules = plan_rules();
    let order = levels_in_order(p);
    let Some(top) = order.last() else { return };
    // A plan may be without one yet; a house with a frame has none only by mistake.
    if p.arch.roofs.is_empty() && p.structure.beams.is_empty() {
        return;
    }
    let z_top = (top.elevation_mm.0 + top.height_mm.0) as f64;
    // The rooms the roofs cover: the closed rooms of the highest storey (a terrace up
    // there may stay open to the sky).
    // With the rooms two storeys high under the highest storey: over them the roof is
    // the ceiling.
    let high = double_height(p);
    let rooms: Vec<&Space> = p
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == top.id && !rules.is_open(s.kind))
        .chain(
            high.iter()
                .filter(|(above, _)| above == &top.id)
                .map(|(_, s)| *s),
        )
        .collect();
    if rooms.is_empty() {
        return;
    }
    let ids: Vec<String> = match p.arch.roofs.is_empty() {
        true => vec![top.id.to_string()],
        false => p.arch.roofs.iter().map(|r| r.id.to_string()).collect(),
    };
    let planes: Vec<Poly> = p
        .arch
        .roofs
        .iter()
        .flat_map(|r| r.planes.iter())
        .map(|f| {
            let points = f.points.iter();
            poly(
                &points
                    .map(|q| sikkatu_model::Xy(q.0, q.1))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    // The slopes of each are what the roof says they are.
    for r in &p.arch.roofs {
        let all: Vec<String> = slopes::wrong(r).iter().map(told_of).collect();
        if !all.is_empty() {
            out.push(Issue::new(
                Code::RoofMisplaced,
                vec![r.id.to_string()],
                &[("id", r.id.to_string()), ("detail", all.join("; "))],
            ));
        }
    }
    let mut problem = |detail: String| {
        out.push(Issue::new(
            Code::RoofMisplaced,
            ids.clone(),
            &[
                ("id", ids.join(sikkatu_model::lang::list_sep())),
                ("detail", detail),
            ],
        ));
    };
    // Every roof together covers the rooms.
    let area = |r: Result<sikkatu_geom::Region, _>| r.map_or(0, |r| r.area());
    let bare = |s: &&Space| area(sikkatu_geom::without(&poly(&s.contour), &planes));
    let bare: i128 = rooms.iter().map(bare).sum();
    if bare > SLIVER_MM2 {
        problem(fill(&t.roof_bare, &[("area", num2(bare as f64 / 1e6))]));
    }
    // And no part of them hangs over the land of a neighbour.
    if let Some(plot) = p.site.boundary.as_ref().map(|b| poly(&b.value)) {
        let over = |f: &Poly| area(sikkatu_geom::difference(f, &plot));
        let over: i128 = planes.iter().map(over).sum();
        if over > SLIVER_MM2 {
            problem(fill(
                &t.roof_over_boundary,
                &[("area", num2(over as f64 / 1e6))],
            ));
        }
    }
    // Each roof rests no lower than the top of the walls, at the corners of the rooms
    // under it (by the axes of the walls, as the generator sets it).
    for r in &p.arch.roofs {
        let low = rooms
            .iter()
            .flat_map(|s| s.contour.iter())
            .filter_map(|v| Some((underside(r, v.0 .0, v.1 .0)?, v)))
            .filter(|(z, _)| *z + HEIGHT_TOL < z_top)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((z, v)) = low {
            out.push(Issue::new(
                Code::RoofMisplaced,
                vec![r.id.to_string()],
                &[
                    ("id", r.id.to_string()),
                    (
                        "detail",
                        fill(
                            &t.roof_low,
                            &[
                                ("x", v.0 .0.to_string()),
                                ("y", v.1 .0.to_string()),
                                ("z", (z.round() as i64).to_string()),
                                ("top", (z_top as i64).to_string()),
                            ],
                        ),
                    ),
                ],
            ));
        }
    }
}

fn doors_to_void(p: &Project, broken: &BTreeSet<LvlId>, out: &mut Vec<Issue>) {
    let spaces: Vec<&Space> = p.arch.spaces.iter().collect();
    let order = levels_in_order(p);
    for o in p
        .arch
        .openings
        .iter()
        .filter(|o| o.kind == OpeningKind::Door)
    {
        let Some(w) = p.arch.walls.iter().find(|w| w.id == o.host) else {
            continue;
        };
        let Some(l) = wall_line(w) else { continue };
        if broken.contains(&w.level) {
            continue;
        }
        let lowest = order.first().is_some_and(|x| x.id == w.level);
        let rooms: Vec<usize> = (0..spaces.len())
            .filter(|&i| spaces[i].level == w.level)
            .collect();
        let (a, b) = l.span_of(o);
        let low = room_at(&spaces, &rooms, l.along_x, l.pos, a, b, false);
        let high = room_at(&spaces, &rooms, l.along_x, l.pos, a, b, true);
        let void = match (low, high) {
            (Some(_), Some(_)) => false,
            (Some(_), None) | (None, Some(_)) => !lowest,
            (None, None) => true,
        };
        if void {
            out.push(Issue::new(
                Code::DoorToVoid,
                vec![o.id.to_string()],
                &[("id", o.id.to_string()), ("level", w.level.to_string())],
            ));
        }
    }
}

/// The findings of a plan that is not whole, as the module says; `out` holds the
/// findings of the check so far (a storey whose rooms overlap or leave a gap is judged by
/// that alone).
pub fn whole_issues(p: &Project, out: &mut Vec<Issue>) {
    if p.arch.spaces.is_empty() {
        return;
    }
    let broken = broken_levels(p, out);
    walls_missing(p, &broken, out);
    wall_heights(p, out);
    room_areas(p, &broken, out);
    roofs(p, out);
    doors_to_void(p, &broken, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{from_json_str, Mm, OpeningKind, OtpId, RoomKind, WalId, Xy};

    fn house(name: &str) -> Project {
        let text = std::fs::read_to_string(format!(
            "{}/../tests/fixtures/{name}/project.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        from_json_str(&text).unwrap()
    }

    /// The areas of the rooms as their walls leave them, after walls are taken away.
    fn recount(p: &mut Project) {
        let levels: Vec<LvlId> = p.levels.iter().map(|l| l.id.clone()).collect();
        for l in levels {
            for (i, net) in net_areas(p, &l) {
                p.arch.spaces[i].net_area_m2 = sikkatu_model::Real(net as f64 / 1e6);
            }
        }
    }

    fn found(p: &Project) -> Vec<(Code, Vec<String>)> {
        let mut out = Vec::new();
        whole_issues(p, &mut out);
        out.into_iter().map(|i| (i.code, i.ids)).collect()
    }

    fn space<'a>(p: &'a mut Project, id: &str) -> &'a mut Space {
        p.arch
            .spaces
            .iter_mut()
            .find(|s| s.id.as_str() == id)
            .unwrap()
    }

    fn wall<'a>(p: &'a mut Project, id: &str) -> &'a mut sikkatu_model::Wall {
        p.arch
            .walls
            .iter_mut()
            .find(|w| w.id.as_str() == id)
            .unwrap()
    }

    #[test]
    fn the_houses_drawn_by_hand_are_whole() {
        for name in ["house-a", "house-b"] {
            assert!(found(&house(name)).is_empty(), "{name}");
        }
        // The kitchen of house-a: 3000 x 3600 by axes less the strips of the walls.
        let p = house("house-a");
        let kitchen = p.arch.spaces.iter().find(|s| s.id.as_str() == "spc-3");
        assert_eq!(net_area_mm2(&p, kitchen.unwrap()), 2850 * 3450);
    }

    /// No wall between a stair and a room one passes through; a wall between two other
    /// rooms, between a room and a terrace, and round a room, but not round a terrace.
    #[test]
    fn a_wall_stands_where_the_generator_puts_one() {
        let mut p = house("house-a");
        p.arch
            .walls
            .retain(|w| !["wal-11", "wal-12"].contains(&w.id.as_str()));
        p.arch.openings.retain(|o| o.id.as_str() != "opn-2");
        recount(&mut p);
        // The living room and the hall: both pass-through rooms, still a wall between.
        assert_eq!(
            found(&p),
            vec![(Code::WallMissing, vec!["spc-1".into(), "spc-2".into()])]
        );
        // A stair in place of the living room opens into the hall.
        space(&mut p, "spc-1").kind = RoomKind::Stair;
        assert!(found(&p).is_empty());
        // A terrace: a wall to the hall, none needed to the outside.
        space(&mut p, "spc-1").kind = RoomKind::Terrace;
        let mut f = found(&p);
        f.sort();
        assert_eq!(
            f,
            vec![(Code::WallMissing, vec!["spc-1".into(), "spc-2".into()])]
        );
        // Its outside walls taken away, with their windows: nothing more is missing.
        let outer = ["wal-1", "wal-8", "wal-9", "wal-10"];
        p.arch.walls.retain(|w| !outer.contains(&w.id.as_str()));
        p.arch
            .openings
            .retain(|o| !outer.contains(&o.host.as_str()));
        recount(&mut p);
        assert_eq!(
            found(&p),
            vec![(Code::WallMissing, vec!["spc-1".into(), "spc-2".into()])]
        );
    }

    /// A wall reaches the slab of its storey; an outside wall of the highest storey may
    /// rise to the underside of the roof, an inside one may not.
    #[test]
    fn a_wall_may_rise_to_the_roof_and_no_higher() {
        let mut p = house("house-a");
        // The roof over the north wall upstairs (y = 11200): 6148 + 7800 / 8400 * 734.
        let under: f64 = 6148.0 + 7800.0 / 8400.0 * 734.0 - 3100.0;
        wall(&mut p, "wal-22").height_mm = Mm(under.floor() as i64);
        assert!(found(&p).is_empty());
        wall(&mut p, "wal-22").height_mm = Mm(under as i64 + 10);
        assert_eq!(
            found(&p),
            vec![(Code::WallHeightMismatch, vec!["wal-22".into()])]
        );
        let mut p = house("house-a");
        wall(&mut p, "wal-26").height_mm = Mm(3200);
        wall(&mut p, "wal-1").height_mm = Mm(3200);
        let mut f = found(&p);
        f.sort();
        assert_eq!(
            f,
            vec![
                (Code::WallHeightMismatch, vec!["wal-1".into()]),
                (Code::WallHeightMismatch, vec!["wal-26".into()]),
            ]
        );
    }

    /// A gable over house-a (PR 5.7): its ridge along the house, over the partition of the
    /// walls at y = 7600, 2 m above them; the walls of the gables are one wall each here.
    fn under_a_gable() -> Project {
        let mut p = house("house-a");
        let up = |y: i64| 6200 + 2000 - (y - 7600).abs() * 2000 / 3600;
        let ring = |ys: [i64; 2]| sikkatu_model::RoofPlane {
            points: [
                (2400, ys[0]),
                (13_200, ys[0]),
                (13_200, ys[1]),
                (2400, ys[1]),
            ]
            .map(|(x, y)| sikkatu_model::Xyz::new(x, y, up(y)))
            .to_vec(),
        };
        p.arch.roofs[0].kind = sikkatu_model::RoofKind::Gable;
        p.arch.roofs[0].slope_deg = sikkatu_model::Deg(29.055);
        p.arch.roofs[0].planes = vec![ring([3400, 7600]), ring([7600, 11_800])];
        for w in p
            .arch
            .walls
            .iter_mut()
            .filter(|w| w.level.as_str() == "lvl-2")
        {
            (w.height_mm, w.height_b_mm) = (Mm(3100), None);
        }
        p
    }

    /// A gable may rise to the ridge between its ends, and no point of it through the roof:
    /// neither its peak nor, where the slopes fall away under it, a stretch between two
    /// points that are low enough themselves.
    #[test]
    fn a_gable_rises_to_the_ridge_and_no_higher() {
        let mut p = under_a_gable();
        assert_eq!(found(&p), vec![], "the walls as high as their storey");
        // The two walls of the west side as one, with a bend under the ridge.
        let west = |w: &sikkatu_model::Wall| {
            w.external && w.level.as_str() == "lvl-2" && w.a.0 .0 == 3000 && w.b.0 .0 == 3000
        };
        let ids: Vec<_> = p
            .arch
            .walls
            .iter()
            .filter(|w| west(w))
            .map(|w| w.id.clone())
            .collect();
        assert_eq!(ids.len(), 2);
        p.arch.openings.retain(|o| !ids.contains(&o.host));
        p.arch.walls.retain(|w| w.id != ids[1]);
        let id = ids[0].to_string();
        let w = wall(&mut p, &id);
        (w.a, w.b) = (Xy::new(3000, 4000), Xy::new(3000, 11_200));
        let bend = |at: i64, height: i64| sikkatu_model::Bend {
            at_mm: Mm(at),
            height_mm: Mm(height),
        };
        let mut with = |bends: Vec<sikkatu_model::Bend>| {
            wall(&mut p, &id).bends = bends;
            found(&p)
        };
        let high = vec![(Code::WallHeightMismatch, vec![id.clone()])];
        assert_eq!(with(vec![bend(3600, 5100)]), vec![]);
        assert_eq!(with(vec![bend(3600, 5120)]), high);
        // The peak beside the ridge.
        assert_eq!(with(vec![bend(3000, 5100)]), high);
        // Lower than the storey at the bend.
        assert_eq!(with(vec![bend(3600, 3000)]), high);
        // Upside down the slopes make a trough: a wall straight from one low place to the
        // other is above it in the middle.
        for q in p.arch.roofs[0]
            .planes
            .iter_mut()
            .flat_map(|f| &mut f.points)
        {
            q.2 = Mm(2 * 7200 + 1000 - q.2 .0);
        }
        let w = wall(&mut p, &id);
        w.bends.clear();
        (w.height_mm, w.height_b_mm) = (Mm(6000), Some(Mm(6000)));
        assert!(found(&p).contains(&high[0]), "{:?}", found(&p));
    }

    /// The slopes of a hip cover the house together, by area: with one of them away the
    /// check says how much lies bare.
    #[test]
    fn a_hip_covers_by_all_its_slopes() {
        let mut p = house("house-a");
        for w in p
            .arch
            .walls
            .iter_mut()
            .filter(|w| w.level.as_str() == "lvl-2")
        {
            (w.height_mm, w.height_b_mm) = (Mm(3100), None);
        }
        let at = |x: i64, y: i64, z: i64| sikkatu_model::Xyz::new(x, y, z);
        let (sw, se) = (at(2400, 3400, 5900), at(13_200, 3400, 5900));
        let (nw, ne) = (at(2400, 11_800, 5900), at(13_200, 11_800, 5900));
        let (e, f) = (at(6600, 7600, 8000), at(9000, 7600, 8000));
        let plane = |points: Vec<sikkatu_model::Xyz>| sikkatu_model::RoofPlane { points };
        p.arch.roofs[0].kind = sikkatu_model::RoofKind::Hip;
        p.arch.roofs[0].slope_deg = sikkatu_model::Deg(26.565);
        p.arch.roofs[0].planes = vec![
            plane(vec![sw, se, f, e]),
            plane(vec![se, ne, f]),
            plane(vec![ne, nw, e, f]),
            plane(vec![nw, sw, e]),
        ];
        assert_eq!(found(&p), vec![]);
        p.arch.roofs[0].planes.remove(1);
        let mut out = Vec::new();
        whole_issues(&p, &mut out);
        // The east slope over the rooms: a triangle 7.2 m wide and 3.6 deep.
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].message.contains(&num2(12.96)), "{}", out[0].message);
    }

    /// The roof may not hang over the land of a neighbour.
    #[test]
    fn a_roof_ends_at_the_boundary() {
        let mut p = house("house-a");
        // Its west edge is at x = 2400: a boundary at 2300, and one at 2500.
        for (x, over) in [(2300, false), (2500, true)] {
            let plot = [(x, 0), (20_000, 0), (20_000, 20_000), (x, 20_000)];
            p.site.boundary.as_mut().unwrap().value = plot.map(|(x, y)| Xy::new(x, y)).to_vec();
            let mut out = Vec::new();
            whole_issues(&p, &mut out);
            let codes: Vec<Code> = out.iter().map(|i| i.code).collect();
            assert_eq!(codes, vec![Code::RoofMisplaced; usize::from(over)]);
            // 0.1 m by the 8.4 m of its depth.
            assert!(!over || out[0].message.contains(&num2(0.84)), "{out:?}");
        }
    }

    /// Two roofs may cover the highest storey together (house-b); a roof lower than the
    /// top of the walls is misplaced.
    #[test]
    fn the_roofs_cover_the_house_together_and_rest_on_its_walls() {
        let mut p = house("house-b");
        assert!(found(&p).is_empty());
        p.arch.roofs.truncate(1);
        assert_eq!(found(&p), vec![(Code::RoofMisplaced, vec!["rof-1".into()])]);
        let mut p = house("house-a");
        for q in p.arch.roofs[0].planes[0].points.iter_mut() {
            q.2 = Mm(q.2 .0 - 300);
        }
        assert_eq!(found(&p), vec![(Code::RoofMisplaced, vec!["rof-1".into()])]);
        // A plan may have no roof yet; a house with its frame may not.
        p.arch.roofs.clear();
        let bare = found(&p);
        assert_eq!(bare.len(), 1);
        assert_eq!(bare[0].0, Code::RoofMisplaced);
        p.structure = Default::default();
        assert!(found(&p).is_empty());
    }

    /// A door upstairs to the outside leads into the void and is no entrance: without the
    /// door downstairs the house has none (`room-unreachable`, `no-entry`).
    #[test]
    fn a_door_upstairs_to_the_outside_is_no_entrance() {
        let mut p = house("house-a");
        p.arch.openings.retain(|o| o.id.as_str() != "opn-1");
        let o = p
            .arch
            .openings
            .iter_mut()
            .find(|o| o.id.as_str() == "opn-15")
            .unwrap();
        o.kind = OpeningKind::Door;
        o.width_mm = Mm(900);
        o.sill_mm = Mm(0);
        o.opening_type = OtpId::new(1);
        assert_eq!(o.host, WalId::new(16));
        let (issues, _) = crate::plan::plan_issues(&p);
        assert!(issues
            .iter()
            .any(|i| i.code == Code::DoorToVoid && i.ids == vec!["opn-15".to_string()]));
        let unreachable: Vec<&Issue> = issues
            .iter()
            .filter(|i| i.code == Code::RoomUnreachable)
            .collect();
        assert_eq!(unreachable.len(), p.arch.spaces.len(), "{issues:?}");
        assert!(unreachable
            .iter()
            .all(|i| i.data.as_ref().unwrap()["reason"] == json!("no-entry")));
    }

    /// A storey whose rooms overlap is judged by that alone: its walls and areas follow.
    #[test]
    fn a_broken_storey_is_judged_by_its_layout_alone() {
        let mut p = house("house-a");
        space(&mut p, "spc-3").contour = vec![
            Xy::new(9400, 4000),
            Xy::new(12600, 4000),
            Xy::new(12600, 7600),
            Xy::new(9400, 7600),
        ];
        let (issues, _) = crate::plan::plan_issues(&p);
        let codes: BTreeSet<Code> = issues.iter().map(|i| i.code).collect();
        assert_eq!(codes, BTreeSet::from([Code::PlanRoomOverlap]), "{issues:?}");
    }

    #[test]
    fn a_point_in_any_polygon() {
        let tri = [(0, 0), (10, 0), (0, 10)];
        assert!(in_polygon(&tri, 1, 1));
        assert!(in_polygon(&tri, 5, 5));
        assert!(in_polygon(&tri, 0, 7));
        assert!(!in_polygon(&tri, 6, 6));
        assert!(!in_polygon(&tri, -1, 0));
        assert_eq!(m2_fine(19_950_000), "19,95");
        assert_eq!(m2_fine(20_000_000), "20");
        assert_eq!(m2_fine(9_832_500), "9,83");
    }
}
