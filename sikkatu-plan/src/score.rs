// SPDX-License-Identifier: AGPL-3.0-or-later
//! The criteria of quality: each from 0 to 1, 1 the better, folded into
//! `score` by the weights of `data/plan_weights.json` (the fold of `suite_reward`). Two
//! criteria join the ten first ones: `access` (a room is entered from a room one passes
//! through, an ensuite bathroom from its bedroom, by its doors) and `zoning` (the common
//! rooms in the half at the entrance, the bedrooms in the far half, a room one passes
//! through on the side of the entrance). `cross_vent` counts the habitable rooms with
//! windows on two sides.
//!
//! `cost_proxy` is first the length of walls per m² of floor; [`relative_cost`] turns
//! it into the share of the best candidate once all are known.

use std::collections::BTreeMap;

use sikkatu_geom::ortho::Rect;
use sikkatu_model::frame::Frame;
use sikkatu_model::program::{fair_targets, plan_rules};
use sikkatu_model::{Arch, OpeningKind, Project, RoomKind};
use sikkatu_struct::counts;
use sikkatu_verify::layout::{room_sides, wall_line};
use sikkatu_verify::plan::{passages, shared_len};

use crate::build::Layout;
use crate::footprint::east_west;
use crate::search::LevelCtx;
use crate::weights::{Weights, CRITERIA};
use crate::zoning::Program;

/// The criteria of a variant by name.
pub type Scores = BTreeMap<String, f64>;

/// The net sizes of a room of the variant, from its space.
fn net_of(arch: &Arch, prog: &Program, i: usize) -> f64 {
    arch.spaces
        .iter()
        .find(|s| s.id == prog.rooms[i].id)
        .map_or(0.0, |s| s.net_area_m2.0)
}

fn shares(arch: &Arch, prog: &Program, i: usize, j: usize, need: i64) -> bool {
    let (a, b) = (&prog.rooms[i], &prog.rooms[j]);
    let sa = arch.spaces.iter().find(|s| s.id == a.id);
    let sb = arch.spaces.iter().find(|s| s.id == b.id);
    match (sa, sb) {
        (Some(x), Some(y)) if x.level == y.level => shared_len(&x.contour, &y.contour) >= need,
        _ => false,
    }
}

/// Directions (0 west, 1 east, 2 south, 3 north) in which `r` lies on the outline.
fn outside_sides(fp: &Rect, r: &Rect) -> [bool; 4] {
    [r.x0 == fp.x0, r.x1 == fp.x1, r.y0 == fp.y0, r.y1 == fp.y1]
}

/// Every criterion of a variant; `ctx0` is the search context of its ground storey.
pub fn criteria(
    prog: &Program,
    lay: &Layout,
    q: &Project,
    frame: &Frame,
    ctx0: &LevelCtx,
    north_deg: f64,
) -> Scores {
    let arch = &q.arch;
    let rules = plan_rules();
    let door = rules.door_mm;
    let rs = &prog.rooms;
    let mut out = Scores::new();
    let fp = lay.fp;
    // Net sizes from the layout.
    let dims = |l: usize, i: usize| -> (i64, i64) {
        let r = lay.levels[l].iter().find(|(k, _)| *k == i).map(|(_, r)| *r);
        r.map_or((1, 1), |r| ctx0.net(&r, rs[i].open))
    };
    // area_fit: distance from the fair shares of the rooms of the program, nothing for a
    // room `area_fit_zero` off its share or more (PR 3.15).
    let mut devs = Vec::new();
    for l in 0..prog.levels {
        let own: Vec<usize> = prog
            .on_level(l)
            .into_iter()
            .filter(|&i| !rs[i].added)
            .collect();
        if own.is_empty() {
            continue;
        }
        let bands: Vec<(f64, f64, f64)> = own
            .iter()
            .map(|&i| (rs[i].target, rs[i].min, rs[i].max))
            .collect();
        let actual: Vec<f64> = own.iter().map(|&i| net_of(arch, prog, i)).collect();
        let fair = fair_targets(&bands, actual.iter().sum());
        for (a, f) in actual.iter().zip(fair) {
            let dev = (a - f).abs() / f;
            devs.push((dev / ctx0.w.search.area_fit_zero).min(1.0));
        }
    }
    let mean = |v: &[f64]| {
        if v.is_empty() {
            1.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    out.insert(
        "area_fit".into(),
        if devs.is_empty() {
            1.0
        } else {
            (1.0 - mean(&devs)).max(0.0)
        },
    );
    // aspect and compactness.
    let mut aspect_ok = Vec::new();
    let mut compact = Vec::new();
    for (l, rooms) in lay.levels.iter().enumerate() {
        for &(i, _) in rooms {
            let (w, d) = dims(l, i);
            let (w, d) = (w.max(1) as f64, d.max(1) as f64);
            compact.push(4.0 * w * d / ((w + d) * (w + d)));
            if !matches!(rs[i].kind, RoomKind::Corridor | RoomKind::Stair) {
                aspect_ok.push(if w.max(d) / w.min(d) <= rules.room_aspect_ok {
                    1.0
                } else {
                    0.0
                });
            }
        }
    }
    out.insert("aspect".into(), mean(&aspect_ok));
    out.insert("compactness".into(), mean(&compact));
    // adjacency: kept wishes of the program and of good practice.
    let (mut good, mut all) = (0.0, 0.0);
    for l in &prog.links {
        match l.rel {
            sikkatu_model::AdjacencyRule::Prefer | sikkatu_model::AdjacencyRule::Must => {
                all += 1.0;
                if shares(arch, prog, l.a, l.b, door) {
                    good += 1.0;
                }
            }
            sikkatu_model::AdjacencyRule::Avoid => {
                all += 1.0;
                if !shares(arch, prog, l.a, l.b, 1) {
                    good += 1.0;
                }
            }
        }
    }
    out.insert("adjacency".into(), if all > 0.0 { good / all } else { 1.0 });
    // wet_grouping: wet rooms of a storey in at most two groups; upstairs over wet ones.
    let mut groups_part = Vec::new();
    let mut stack_part = Vec::new();
    for l in 0..prog.levels {
        let wet: Vec<usize> = prog
            .on_level(l)
            .into_iter()
            .filter(|&i| rs[i].wet)
            .collect();
        if wet.is_empty() {
            continue;
        }
        let mut group: Vec<usize> = (0..wet.len()).collect();
        for x in 0..wet.len() {
            for y in (x + 1)..wet.len() {
                if shares(arch, prog, wet[x], wet[y], 1) {
                    let (gx, gy) = (group[x], group[y]);
                    for g in group.iter_mut() {
                        if *g == gy {
                            *g = gx;
                        }
                    }
                }
            }
        }
        let mut ids = group.clone();
        ids.sort_unstable();
        ids.dedup();
        groups_part.push((2.0 / ids.len() as f64).min(1.0));
        if l > 0 {
            let below: Vec<Rect> = lay.levels[l - 1]
                .iter()
                .filter(|(i, _)| rs[*i].wet)
                .map(|(_, r)| *r)
                .collect();
            for &(i, r) in &lay.levels[l] {
                if rs[i].wet {
                    let over: i128 = below.iter().map(|b| b.overlap(&r)).sum();
                    stack_part.push((over as f64 / r.area() as f64).min(1.0));
                }
            }
        }
    }
    let wet_score = if stack_part.is_empty() {
        mean(&groups_part)
    } else {
        0.5 * mean(&groups_part) + 0.5 * mean(&stack_part)
    };
    out.insert("wet_grouping".into(), wet_score);
    // orientation: the long side east-west, bedrooms not to the west.
    let t = north_deg / 180.0 * core::f64::consts::PI;
    let (ex, ey) = (libm::cos(t), libm::sin(t));
    let mut beds = Vec::new();
    let mut vent = Vec::new();
    for rooms in &lay.levels {
        for &(i, r) in rooms {
            let o = outside_sides(&fp, &r);
            // Outward normals of the four sides: west, east, south, north.
            let normals = [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];
            if rs[i].kind == RoomKind::Bedroom {
                let west = (0..4).any(|k| {
                    o[k] && {
                        let (nx, ny) = normals[k];
                        -(nx * ex + ny * ey) > core::f64::consts::FRAC_1_SQRT_2
                    }
                });
                beds.push(if west { 0.0 } else { 1.0 });
            }
            if rs[i].kind.habitable() {
                let dirs = window_sides(arch, &rs[i].id);
                vent.push(if dirs >= 2 { 1.0 } else { 0.0 });
            }
        }
    }
    out.insert(
        "orientation".into(),
        0.5 * east_west(&fp, north_deg) + 0.5 * mean(&beds),
    );
    out.insert("cross_vent".into(), mean(&vent));
    // circulation: halls and corridors within their share of the floor.
    let mut circ = Vec::new();
    for l in 0..prog.levels {
        let on = prog.on_level(l);
        let total: f64 = on.iter().map(|&i| net_of(arch, prog, i)).sum();
        let c: f64 = on
            .iter()
            .filter(|&&i| matches!(rs[i].kind, RoomKind::Hall | RoomKind::Corridor))
            .map(|&i| net_of(arch, prog, i))
            .sum();
        let share = if total > 0.0 { c / total } else { 0.0 };
        let m = rules.circulation_max_share;
        circ.push(if share <= m {
            1.0
        } else {
            (1.0 - (share - m) / m).max(0.0)
        });
    }
    out.insert("circulation".into(), mean(&circ));
    // structure: columns inside rooms and long spans, columns per wall length.
    let c = counts(frame);
    let wall_m: f64 = arch
        .walls
        .iter()
        .map(|w| ((w.b.0 .0 - w.a.0 .0).abs() + (w.b.1 .0 - w.a.1 .0).abs()) as f64 / 1000.0)
        .sum();
    let extra_cols = (c.columns as f64 - wall_m / 4.0).max(0.0);
    out.insert(
        "structure".into(),
        1.0 / (1.0 + c.in_rooms as f64 + c.over_soft as f64 + 0.05 * extra_cols),
    );
    // cost_proxy, first raw: metres of wall per m² of floor.
    let floor: f64 = arch.spaces.iter().map(|s| s.net_area_m2.0).sum();
    out.insert(
        "cost_proxy".into(),
        if floor > 0.0 { wall_m / floor } else { 1.0 },
    );
    // zoning: on the ground storey.
    let mut zone = Vec::new();
    // One comes in at the entrance: into the hall when the storey has one, else into a
    // common room; past the hall into a common room is half of it (PR 3.16).
    let entry_ok = match (
        ctx0.entry_ok(&lay.levels[0]),
        ctx0.hall_at_entry(&lay.levels[0]),
    ) {
        (true, true) => 1.0,
        (true, false) => 0.5,
        _ => 0.0,
    };
    for &(i, r) in &lay.levels[0] {
        let far = ctx0.from_entry(&r);
        if rs[i].public && !rs[i].entry {
            zone.push(if far <= 0.5 { 1.0 } else { 0.0 });
        }
        if rs[i].private {
            zone.push(if far >= 0.5 { 1.0 } else { 0.0 });
        }
    }
    out.insert("zoning".into(), 0.5 * mean(&zone) + 0.5 * entry_ok);
    // access: every room is entered from a room one passes through (a hall, a corridor,
    // a living or dining room, upstairs the stair), an ensuite bathroom from its bedroom,
    // by its doors and passages.
    let ways = passages(q);
    let index = |i: usize| arch.spaces.iter().position(|s| s.id == rs[i].id);
    let joined = |i: usize, j: usize| match (index(i), index(j)) {
        (Some(a), Some(b)) => ways.contains(&(a.min(b), a.max(b))),
        _ => false,
    };
    let mut acc = Vec::new();
    for l in 0..prog.levels {
        let on = prog.on_level(l);
        let hubs: Vec<usize> = on
            .iter()
            .copied()
            .filter(|&i| {
                matches!(
                    rs[i].kind,
                    RoomKind::Hall | RoomKind::Corridor | RoomKind::Living | RoomKind::Dining
                ) || (rs[i].kind == RoomKind::Stair && l > 0)
            })
            .collect();
        for &i in &on {
            let r = &rs[i];
            if hubs.contains(&i) && r.kind != RoomKind::Stair {
                continue;
            }
            let ok = if let Some(b) = r.ensuite_of {
                joined(i, b)
            } else {
                hubs.iter().any(|&h| h != i && joined(i, h))
            };
            acc.push(if ok { 1.0 } else { 0.0 });
        }
    }
    out.insert("access".into(), mean(&acc));
    for c in CRITERIA {
        assert!(out.contains_key(c), "criterion {c}");
    }
    out
}

/// On how many sides of the room `id` its windows look out.
fn window_sides(arch: &Arch, id: &sikkatu_model::SpcId) -> usize {
    let Some(s) = arch.spaces.iter().find(|s| &s.id == id) else {
        return 0;
    };
    let sides = room_sides(&s.contour);
    let mut dirs: Vec<(bool, i64)> = Vec::new();
    for o in arch
        .openings
        .iter()
        .filter(|o| o.kind == OpeningKind::Window)
    {
        let Some(w) = arch
            .walls
            .iter()
            .find(|w| w.id == o.host && w.level == s.level)
        else {
            continue;
        };
        let Some(l) = wall_line(w) else { continue };
        let (a, b) = l.span_of(o);
        if sides
            .iter()
            .any(|sd| sd.along_x == l.along_x && sd.pos == l.pos && sd.lo <= a && b <= sd.hi)
            && !dirs.contains(&(l.along_x, l.pos))
        {
            dirs.push((l.along_x, l.pos));
        }
    }
    dirs.len()
}

/// `cost_proxy` as the share of the best candidate (the least wall per m²).
pub fn relative_cost(all: &mut [Scores]) {
    let best = all
        .iter()
        .filter_map(|s| s.get("cost_proxy").copied())
        .fold(f64::INFINITY, f64::min);
    for s in all.iter_mut() {
        if let Some(v) = s.get_mut("cost_proxy") {
            *v = if *v > 0.0 && best.is_finite() {
                best / *v
            } else {
                1.0
            };
        }
    }
}

/// The weighted sum of the criteria over the sum of the weights.
pub fn fold(s: &Scores, w: &Weights) -> f64 {
    let mut num = 0.0;
    let mut den = 0.0;
    for c in CRITERIA {
        let k = w.weight(c);
        num += k * s.get(c).copied().unwrap_or(0.0);
        den += k;
    }
    if den > 0.0 {
        num / den
    } else {
        0.0
    }
}
