// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a person can walk (PR 3.16). The graph of doors and stairs says which rooms are
//! joined; it does not see that a door opens onto the side of a flight, or that a stair
//! ends 400 mm in front of a wall. Here a person is a square `passage_min_mm` wide
//! (`data/openings.json`) that stays on the floor of the rooms one walks through, clear of
//! the walls and of the stairs: a door leads somewhere only when the square stands before
//! it, a stair only when the square stands before its first riser and after its last one,
//! and the places between them must hang together.
//!
//! The places of the middle of the square are found exactly, in whole millimetres:
//! everything it may not touch grows by half its side ([`Floor`]), a passage exactly as
//! wide as the square included. The rooms one does not walk through (a bedroom, a
//! bathroom, a kitchen) are entered by their doors and not measured inside.

use std::collections::BTreeSet;

use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::{opening_rules, stair_extent};
use sikkatu_model::program::plan_rules;
use sikkatu_model::{
    LvlId, OpeningKind, Project, RoomKind, Space, Stair, StairHand, StairKind, StairStart, Wall, Xy,
};

use crate::layout::{holds_point, open_stretches, outside_stretches, room_at, wall_line};
use crate::plan::{ensuite_pairs, levels_in_order, may_enter, wall_thickness};

/// A box of places, its sides included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub x: (i64, i64),
    pub y: (i64, i64),
}

impl Place {
    /// The places `a` along a line and `t` across it.
    fn on(along_x: bool, a: (i64, i64), t: i64) -> Place {
        if along_x {
            Place { x: a, y: (t, t) }
        } else {
            Place { x: (t, t), y: a }
        }
    }
}

/// The places the middle of a square may take on a floor, in parts that hang together.
#[derive(Clone, Debug)]
pub struct Floor {
    xs: Vec<i64>,
    ys: Vec<i64>,
    /// Lines and the gaps between them, both ways: index `2k` is the line `k`, `2k + 1`
    /// the gap after it. Zero: nobody stands there; else the number of the part.
    part: Vec<u32>,
    parts: usize,
}

impl Floor {
    /// The floor of `rooms` less `bodies` for a square with the side `side` (even).
    pub fn new(rooms: &[Rect], bodies: &[Rect], side: i64) -> Floor {
        let half = side / 2;
        // What is not a room, as rectangles: the cells of the rooms' own lines, with a
        // margin round them no square crosses.
        let lines = |f: fn(&Rect) -> [i64; 2]| -> Vec<i64> {
            let mut v: Vec<i64> = rooms.iter().flat_map(f).collect();
            v.sort_unstable();
            v.dedup();
            if let (Some(&a), Some(&b)) = (v.first(), v.last()) {
                v.insert(0, a - 2 * side);
                v.push(b + 2 * side);
            }
            v
        };
        let (rx, ry) = (lines(|r| [r.x0, r.x1]), lines(|r| [r.y0, r.y1]));
        let mut solid: Vec<Rect> = bodies.iter().copied().filter(Rect::is_proper).collect();
        for y in ry.windows(2) {
            let mut run: Option<i64> = None;
            for x in rx.windows(2) {
                let cell = Rect::new(x[0], y[0], x[1], y[1]);
                if rooms.iter().any(|r| r.contains_rect(&cell)) {
                    if let Some(a) = run.take() {
                        solid.push(Rect::new(a, y[0], x[0], y[1]));
                    }
                } else {
                    run.get_or_insert(x[0]);
                }
            }
            if let (Some(a), Some(&b)) = (run, rx.last()) {
                solid.push(Rect::new(a, y[0], b, y[1]));
            }
        }
        let solid: Vec<Rect> = solid.iter().map(|r| r.grow(half)).collect();
        let edges = |f: fn(&Rect) -> [i64; 2]| -> Vec<i64> {
            let mut v: Vec<i64> = solid.iter().flat_map(f).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let (xs, ys) = (edges(|r| [r.x0, r.x1]), edges(|r| [r.y0, r.y1]));
        let nx = (2 * xs.len()).saturating_sub(1);
        let ny = (2 * ys.len()).saturating_sub(1);
        // Free until something covers it: a grown body covers what lies strictly inside.
        const FREE: u32 = u32::MAX;
        let mut part = vec![FREE; nx * ny];
        for r in &solid {
            let at = |v: &[i64], x: i64| 2 * v.binary_search(&x).unwrap_or(0);
            let (i0, i1) = (at(&xs, r.x0), at(&xs, r.x1));
            let (j0, j1) = (at(&ys, r.y0), at(&ys, r.y1));
            for j in j0 + 1..j1 {
                part[j * nx + i0 + 1..j * nx + i1].fill(0);
            }
        }
        // The rim: the outer edge of the margin is no place.
        for (k, v) in part.iter_mut().enumerate() {
            let (i, j) = (k % nx, k / nx);
            if i == 0 || j == 0 || i + 1 == nx || j + 1 == ny {
                *v = 0;
            }
        }
        let mut parts = 0usize;
        let mut stack: Vec<usize> = Vec::new();
        for k in 0..part.len() {
            if part[k] != FREE {
                continue;
            }
            parts += 1;
            part[k] = parts as u32;
            stack.push(k);
            while let Some(c) = stack.pop() {
                let (i, j) = (c % nx, c / nx);
                for (ok, d) in [
                    (i > 0, c.wrapping_sub(1)),
                    (i + 1 < nx, c + 1),
                    (j > 0, c.wrapping_sub(nx)),
                    (j + 1 < ny, c + nx),
                ] {
                    if ok && part[d] == FREE {
                        part[d] = parts as u32;
                        stack.push(d);
                    }
                }
            }
        }
        Floor {
            xs,
            ys,
            part,
            parts,
        }
    }

    /// How many parts the floor has.
    pub fn len(&self) -> usize {
        self.parts
    }

    pub fn is_empty(&self) -> bool {
        self.parts == 0
    }

    /// The stretches of the line `t` across `along_x` where the middle may stand, each
    /// with its part (from 0), in order; a stretch may be one place.
    pub fn stretches(&self, along_x: bool, t: i64) -> Vec<(i64, i64, usize)> {
        let (along, across) = if along_x {
            (&self.xs, &self.ys)
        } else {
            (&self.ys, &self.xs)
        };
        let row = match across.binary_search(&t) {
            Ok(k) => 2 * k,
            Err(0) => return Vec::new(),
            Err(k) if k == across.len() => return Vec::new(),
            Err(k) => 2 * k - 1,
        };
        let nx = (2 * self.xs.len()).saturating_sub(1);
        let n = (2 * along.len()).saturating_sub(1);
        let mut out: Vec<(i64, i64, usize)> = Vec::new();
        for i in 0..n {
            let c = if along_x {
                self.part[row * nx + i]
            } else {
                self.part[i * nx + row]
            };
            if c == 0 {
                continue;
            }
            let (lo, hi) = (along[i / 2], along[i.div_ceil(2)]);
            match out.last_mut() {
                Some(l) if l.1 == lo && l.2 == c as usize - 1 => l.1 = hi,
                _ => out.push((lo, hi, c as usize - 1)),
            }
        }
        out
    }

    /// The parts (from 0) with a place inside `p`, its sides included.
    pub fn meets(&self, p: &Place) -> BTreeSet<usize> {
        // The first and the last index whose line or gap has a point in `[lo, hi]`.
        let span = |v: &[i64], (lo, hi): (i64, i64)| -> Option<(usize, usize)> {
            if v.is_empty() || hi < v[0] || lo > v[v.len() - 1] || lo > hi {
                return None;
            }
            let a = match v.binary_search(&lo) {
                Ok(k) => 2 * k,
                Err(0) => 0,
                Err(k) => 2 * k - 1,
            };
            let b = match v.binary_search(&hi) {
                Ok(k) => 2 * k,
                Err(k) if k == v.len() => 2 * (k - 1),
                Err(k) => 2 * k - 1,
            };
            Some((a, b))
        };
        let mut out = BTreeSet::new();
        let nx = (2 * self.xs.len()).saturating_sub(1);
        if let (Some((i0, i1)), Some((j0, j1))) = (span(&self.xs, p.x), span(&self.ys, p.y)) {
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let c = self.part[j * nx + i];
                    if c > 0 {
                        out.insert(c as usize - 1);
                    }
                }
            }
        }
        out
    }
}

/// The places of a square of side `side` before the stretch `[lo, hi]` of a line, on the
/// side `high` of it, `off` from the line: the square and the stretch cover each other
/// as far as they can.
pub fn before(
    along_x: bool,
    pos: i64,
    (lo, hi): (i64, i64),
    off: i64,
    high: bool,
    side: i64,
) -> Place {
    let mid = (lo + hi).div_euclid(2);
    let play = (hi - lo - side).abs() / 2;
    let d = off + side / 2;
    let t = if high { pos + d } else { pos - d };
    Place::on(along_x, (mid - play, mid + play), t)
}

/// A stair on the floor: what it covers, and the places before its first riser and after
/// its last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StairPlan {
    pub body: Rect,
    pub start: Place,
    pub arrive: Place,
}

/// The parts of a stair by its place: `rect`, the side of its first riser and the hand of
/// the first flight; `run` long and `across` wide by [`stair_extent`].
#[allow(clippy::too_many_arguments)]
pub fn stair_plan(
    kind: StairKind,
    rect: &Rect,
    start: StairStart,
    hand: StairHand,
    width: i64,
    run: i64,
    across: i64,
    side: i64,
) -> StairPlan {
    let along_x = matches!(start, StairStart::XMin | StairStart::XMax);
    let up = matches!(start, StairStart::XMin | StairStart::YMin);
    let (a0, a1, c0, c1) = if along_x {
        (rect.x0, rect.x1, rect.y0, rect.y1)
    } else {
        (rect.y0, rect.y1, rect.x0, rect.x1)
    };
    // The right hand of +x is low y, of -x high y, of +y high x, of -y low x.
    let right_low = along_x == up;
    let low = (hand == StairHand::Right) == right_low;
    // From the first riser: along the run and, across it, from the side of the first
    // flight.
    let (first, far) = if up { (a0, a0 + run) } else { (a1, a1 - run) };
    let lane = |from: i64| -> (i64, i64) {
        if low {
            (c0 + from, c0 + from + width)
        } else {
            (c1 - from - width, c1 - from)
        }
    };
    let whole = match kind {
        StairKind::Straight => lane(0),
        StairKind::UShape => (c0, c1),
    };
    let (b0, b1) = (first.min(far).max(a0), first.max(far).min(a1));
    let body = if along_x {
        Rect::new(b0, whole.0, b1, whole.1)
    } else {
        Rect::new(whole.0, b0, whole.1, b1)
    };
    // Across the run the line of a landing is along the other axis.
    let start_at = before(!along_x, first, lane(0), 0, !up, side);
    let arrive_at = match kind {
        StairKind::Straight => before(!along_x, far, lane(0), 0, up, side),
        StairKind::UShape => {
            let second = lane((across.max(c1 - c0) - width).max(0));
            before(!along_x, first, second, 0, !up, side)
        }
    };
    StairPlan {
        body,
        start: start_at,
        arrive: arrive_at,
    }
}

/// [`stair_plan`] of a stair of the model that rises `height` mm.
pub fn plan_of(s: &Stair, height: i64, side: i64) -> StairPlan {
    let (run, across) = stair_extent(s.kind, s.risers, s.tread_mm.0, s.width_mm.0, height.max(1));
    stair_plan(
        s.kind,
        &Rect::new(
            s.rect.min.0 .0,
            s.rect.min.1 .0,
            s.rect.max.0 .0,
            s.rect.max.1 .0,
        ),
        s.start_or_default(),
        s.hand_or_default(),
        s.width_mm.0,
        run,
        across,
        side,
    )
}

/// An orthogonal contour as rectangles that cover it without overlap; none for another
/// one.
pub fn rects_of(c: &[Xy]) -> Option<Vec<Rect>> {
    let n = c.len();
    if n < 4 || (0..n).any(|i| (c[i].0 == c[(i + 1) % n].0) == (c[i].1 == c[(i + 1) % n].1)) {
        return None;
    }
    let mut xs: Vec<i64> = c.iter().map(|v| v.0 .0).collect();
    let mut ys: Vec<i64> = c.iter().map(|v| v.1 .0).collect();
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    if n == 4 {
        return Some(vec![Rect::new(xs[0], ys[0], xs[1], ys[1])]);
    }
    let mut out = Vec::new();
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            if holds_point(c, (x[0] + x[1]) / 2, (y[0] + y[1]) / 2) {
                out.push(Rect::new(x[0], y[0], x[1], y[1]));
            }
        }
    }
    Some(out)
}

/// The room as rectangles when one walks through it and its sides run along X and Y.
fn pieces_of(s: &Space) -> Option<Vec<Rect>> {
    plan_rules()
        .is_transit(s.kind)
        .then(|| rects_of(&s.contour))
        .flatten()
}

/// The body of a wall in plan; none for a slanted one.
fn wall_body(p: &Project, w: &Wall) -> Option<Rect> {
    let g = wall_line(w)?;
    let h = wall_thickness(p, w) / 2;
    Some(if g.along_x {
        Rect::new(g.lo, g.pos - h, g.hi, g.pos + h)
    } else {
        Rect::new(g.pos - h, g.lo, g.pos + h, g.hi)
    })
}

/// The floor of storey `level` a person walks on: its rooms one walks through less the
/// walls and less `stairs`.
pub fn level_floor(p: &Project, level: &LvlId, stairs: &[Rect]) -> Floor {
    let floor: Vec<Rect> = p
        .arch
        .spaces
        .iter()
        .filter(|s| &s.level == level)
        .filter_map(pieces_of)
        .flatten()
        .collect();
    let bodies: Vec<Rect> = p
        .arch
        .walls
        .iter()
        .filter(|w| &w.level == level)
        .filter_map(|w| wall_body(p, w))
        .chain(stairs.iter().copied())
        .collect();
    Floor::new(&floor, &bodies, opening_rules().passage_min_mm / 2 * 2)
}

/// How a person comes into a room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Walked {
    /// From the outside of the lowest storey, through the rooms one may walk through
    /// ([`may_enter`]).
    pub reached: bool,
    /// A bedroom, a study, a bathroom or a toilet reached only from outdoors: from the
    /// outside, a terrace or a carport, by no way inside the house.
    pub from_outside: bool,
}

/// How a person comes into each room of `p` (by the index in `p.arch.spaces`).
pub fn walked(p: &Project) -> Vec<Walked> {
    let side = opening_rules().passage_min_mm / 2 * 2;
    let rules = plan_rules();
    let spaces: Vec<&Space> = p.arch.spaces.iter().collect();
    let n = spaces.len();
    let outside = n;
    let ensuite = ensuite_pairs(p);
    let order = levels_in_order(p);
    let height = |s: &Stair| -> i64 {
        let at = |id| {
            order
                .iter()
                .find(|l| &l.id == id)
                .map_or(0, |l| l.elevation_mm.0)
        };
        at(&s.to) - at(&s.from)
    };
    // A room one walks through is the parts of its storey's floor inside it; every other
    // room, and one with slanted sides, is one place.
    let pieces: Vec<Option<Vec<Rect>>> = spaces.iter().map(|s| pieces_of(s)).collect();
    // Places: the rooms, the outside, then the parts of the floors.
    let mut first = n + 1;
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut floors: Vec<(Floor, usize)> = Vec::new();
    for (k, l) in order.iter().enumerate() {
        let lowest = k == 0;
        let rooms: Vec<usize> = (0..n).filter(|&i| spaces[i].level == l.id).collect();
        let walls: Vec<&Wall> = p.arch.walls.iter().filter(|w| w.level == l.id).collect();
        let stairs: Vec<Rect> = p
            .arch
            .stairs
            .iter()
            .filter(|s| s.from == l.id || s.to == l.id)
            .map(|s| plan_of(s, height(s), side).body)
            .collect();
        let f = level_floor(p, &l.id, &stairs);
        // The places at `at` in room `i`, on its side of a line.
        let into = |i: usize, at: Place| -> Vec<usize> {
            if pieces[i].is_some() {
                f.meets(&at).into_iter().map(|c| first + c).collect()
            } else {
                vec![i]
            }
        };
        let mut join = |a: &[usize], b: &[usize]| {
            for &x in a {
                for &y in b {
                    edges.push((x, y));
                }
            }
        };
        // The doors.
        for o in p
            .arch
            .openings
            .iter()
            .filter(|o| o.kind == OpeningKind::Door)
        {
            let Some(w) = walls.iter().find(|w| w.id == o.host) else {
                continue;
            };
            let Some(g) = wall_line(w) else { continue };
            let span = g.span_of(o);
            let half = wall_thickness(p, w) / 2;
            let face = |high: bool| -> Option<Vec<usize>> {
                room_at(&spaces, &rooms, g.along_x, g.pos, span.0, span.1, high)
                    .map(|i| into(i, before(g.along_x, g.pos, span, half, high, side)))
            };
            match (face(false), face(true)) {
                (Some(a), Some(b)) => join(&a, &b),
                (Some(a), None) | (None, Some(a)) if lowest => join(&a, &[outside]),
                _ => {}
            }
        }
        // The stretches without a wall: between two rooms, and to the outside below. Two
        // rooms one walks through are one floor there already.
        for (m, &i) in rooms.iter().enumerate() {
            for &j in &rooms[m + 1..] {
                if pieces[i].is_some() && pieces[j].is_some() {
                    continue;
                }
                for s in open_stretches(spaces[i], spaces[j], &walls) {
                    if s.hi - s.lo >= side {
                        let along = |high: bool| {
                            let h = side / 2;
                            let t = if high { s.pos + h } else { s.pos - h };
                            Place::on(s.along_x, (s.lo + h, s.hi - h), t)
                        };
                        let a = into(i, along(s.inside_high));
                        let b = into(j, along(!s.inside_high));
                        join(&a, &b);
                    }
                }
            }
            if lowest {
                let others: Vec<&Space> = rooms
                    .iter()
                    .filter(|&&j| j != i)
                    .map(|&j| spaces[j])
                    .collect();
                for s in outside_stretches(spaces[i], &others, &walls) {
                    if s.hi - s.lo >= side {
                        let h = side / 2;
                        let t = if s.inside_high { s.pos + h } else { s.pos - h };
                        let a = into(i, Place::on(s.along_x, (s.lo + h, s.hi - h), t));
                        join(&a, &[outside]);
                    }
                }
            }
        }
        let parts = f.len();
        floors.push((f, first));
        first += parts;
    }
    // The stairs: from the place before the first riser to the one after the last.
    for s in &p.arch.stairs {
        let plan = plan_of(s, height(s), side);
        let mid = (
            (plan.body.x0 + plan.body.x1) / 2,
            (plan.body.y0 + plan.body.y1) / 2,
        );
        let ends = |lvl: &LvlId, at: Place| -> Vec<usize> {
            let Some(k) = order.iter().position(|l| &l.id == lvl) else {
                return Vec::new();
            };
            let room = (0..n).find(|&i| {
                &spaces[i].level == lvl && holds_point(&spaces[i].contour, mid.0, mid.1)
            });
            match room {
                Some(i) if pieces[i].is_none() => vec![i],
                Some(_) => {
                    let (f, base) = &floors[k];
                    f.meets(&at).into_iter().map(|c| base + c).collect()
                }
                None => Vec::new(),
            }
        };
        for &a in &ends(&s.from, plan.start) {
            for &b in &ends(&s.to, plan.arrive) {
                edges.push((a, b));
            }
        }
    }
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); first];
    for (a, b) in edges {
        next[a].push(b);
        next[b].push(a);
    }
    // The parts of a floor that lie in open rooms only are outdoors.
    let mut outdoors = vec![false; first];
    outdoors[outside] = true;
    let parts_in = |i: usize| -> Vec<usize> {
        let (Some(rs), Some(k)) = (
            &pieces[i],
            order.iter().position(|l| l.id == spaces[i].level),
        ) else {
            return vec![i];
        };
        let (f, base) = &floors[k];
        let mut v: Vec<usize> = rs
            .iter()
            .flat_map(|r| {
                f.meets(&Place {
                    x: (r.x0, r.x1),
                    y: (r.y0, r.y1),
                })
            })
            .map(|c| base + c)
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let places: Vec<Vec<usize>> = (0..n).map(parts_in).collect();
    for open in [true, false] {
        for (i, s) in spaces.iter().enumerate() {
            if pieces[i].is_some() && rules.is_open(s.kind) == open {
                for &c in &places[i] {
                    outdoors[c] = open;
                }
            }
        }
    }
    let inner = |i: usize| rules.private_kinds.contains(&spaces[i].kind) || wet(spaces[i].kind);
    let reach = |indoors: bool| -> Vec<bool> {
        let mut seen = vec![false; first];
        seen[outside] = true;
        let mut stack = vec![outside];
        while let Some(v) = stack.pop() {
            for &u in &next[v] {
                // On from a room only into a room it may lead to; a floor leads
                // everywhere.
                let may = v >= n || u > n || may_enter(p, &ensuite, v, u);
                let skip = indoors && outdoors[v] && u < n && inner(u);
                if !seen[u] && may && !skip {
                    seen[u] = true;
                    stack.push(u);
                }
            }
        }
        seen
    };
    let (all, indoors) = (reach(false), reach(true));
    (0..n)
        .map(|i| {
            let reached = places[i].iter().any(|&c| all[c]);
            Walked {
                reached,
                from_outside: reached && !places[i].iter().any(|&c| indoors[c]),
            }
        })
        .collect()
}

fn wet(k: RoomKind) -> bool {
    matches!(k, RoomKind::Bathroom | RoomKind::Toilet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{from_json_str, patch::apply_patch, Code, Mm};

    fn house(name: &str) -> Project {
        let path = format!(
            "{}/../tests/fixtures/{name}/project.json",
            env!("CARGO_MANIFEST_DIR")
        );
        from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn missed(p: &Project) -> Vec<String> {
        let w = walked(p);
        p.arch
            .spaces
            .iter()
            .zip(&w)
            .filter(|(_, w)| !w.reached)
            .map(|(s, _)| s.id.to_string())
            .collect()
    }

    /// A square of 800 mm on a floor of 4 × 2 m with a body on it: a passage exactly as
    /// wide as the square holds it, one 2 mm narrower parts the floor.
    #[test]
    fn a_square_passes_where_it_fits_exactly() {
        let floor = [Rect::new(0, 0, 4000, 2000)];
        let f = Floor::new(&floor, &[Rect::new(1500, 0, 2500, 1200)], 800);
        assert_eq!(f.len(), 1);
        // The middle stands from 400 to 1600 across, over the body at 1600 only.
        let at = |x: i64, y: i64| {
            f.meets(&Place {
                x: (x, x),
                y: (y, y),
            })
        };
        assert!(at(400, 400).contains(&0) && at(2000, 1600).contains(&0));
        assert!(at(2000, 1500).is_empty() && at(399, 400).is_empty());
        assert_eq!(
            f.stretches(true, 400),
            vec![(400, 1100, 0), (2900, 3600, 0)]
        );
        assert_eq!(f.stretches(true, 1600), vec![(400, 3600, 0)]);
        let g = Floor::new(&floor, &[Rect::new(1500, 0, 2500, 1202)], 800);
        assert_eq!(g.len(), 2);
        assert!(Floor::new(&[Rect::new(0, 0, 700, 5000)], &[], 800).is_empty());
    }

    /// The first riser and the last one of the two kinds of stairs, and the places before
    /// them, whichever way they turn.
    #[test]
    fn the_ends_of_a_stair() {
        // Up along +y from y = 0, the first flight on the right (high x).
        let r = Rect::new(0, 0, 1900, 2900);
        let u = stair_plan(
            StairKind::UShape,
            &r,
            StairStart::YMin,
            StairHand::Right,
            900,
            2900,
            1900,
            800,
        );
        assert_eq!(u.body, r);
        assert_eq!((u.start.x, u.start.y), ((1400, 1500), (-400, -400)));
        assert_eq!((u.arrive.x, u.arrive.y), ((400, 500), (-400, -400)));
        // Straight along -x from x = 5000 on the left (low y): it arrives at x = 1000.
        let s = stair_plan(
            StairKind::Straight,
            &Rect::new(1000, 0, 5000, 900),
            StairStart::XMax,
            StairHand::Left,
            900,
            4000,
            900,
            800,
        );
        assert_eq!(s.body, Rect::new(1000, 0, 5000, 900));
        assert_eq!((s.start.x, s.start.y), ((5400, 5400), (400, 500)));
        assert_eq!((s.arrive.x, s.arrive.y), ((600, 600), (400, 500)));
    }

    /// The samples can be walked. The stair of house-a turned to the wall of its hall, as
    /// it stood before PR 3.16, ends 50 mm in front of the wall: nobody comes upstairs, by
    /// the doors alone everybody does. Pushed to the bedroom, it covers the bedroom's
    /// door; moved 1 m down the hall it leaves the doors of the bathrooms behind it.
    #[test]
    fn a_stair_at_a_wall_and_a_door_onto_a_flight() {
        let p = house("house-a");
        assert!(missed(&p).is_empty() && missed(&house("house-b")).is_empty());
        let stand = |start: StairStart, r: [i64; 4]| {
            let mut q = p.clone();
            let s = &mut q.arch.stairs[0];
            s.start = Some(start);
            s.rect.min = Xy::new(r[0], r[1]);
            s.rect.max = Xy::new(r[2], r[3]);
            q
        };
        let mut old = stand(StairStart::XMin, [6100, 8750, 9200, 11050]);
        old.arch.stairs[0].width_mm = Mm(1000);
        assert_eq!(missed(&old), ["spc-5", "spc-6", "spc-7", "spc-8", "spc-9"]);
        let (issues, _) = crate::plan_issues(&old);
        let blocked: Vec<&sikkatu_model::Issue> = issues
            .iter()
            .filter(|i| i.code == Code::RoomUnreachable)
            .collect();
        assert_eq!(blocked.len(), 5);
        assert!(blocked.iter().all(|i| {
            let d = i.data.as_ref().unwrap();
            d["reason"] == "blocked" && d["need_mm"] == 800 && i.message.contains("800")
        }));
        let beside = stand(StairStart::YMin, [6050, 8200, 7950, 11100]);
        assert_eq!(missed(&beside), ["spc-6"]);
    }

    /// A bathroom with its only door in an outside wall is reached, but only from
    /// outdoors; the kitchen so entered is not said (a back door).
    #[test]
    fn a_room_entered_only_from_outdoors() {
        let p = house("house-a");
        let text = std::fs::read_to_string(format!(
            "{}/../tests/fixtures/bad/room-from-outside.patch.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let mut v = serde_json::to_value(&p).unwrap();
        apply_patch(&mut v, &serde_json::from_str(&text).unwrap()).unwrap();
        let q: Project = serde_json::from_value(v).unwrap();
        let outside: Vec<String> = q
            .arch
            .spaces
            .iter()
            .zip(walked(&q))
            .filter(|(_, w)| w.from_outside && w.reached)
            .map(|(s, _)| s.id.to_string())
            .collect();
        assert_eq!(outside, ["spc-4"]);
    }
}
