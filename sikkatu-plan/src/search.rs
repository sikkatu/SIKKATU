// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 3 of the candidates: the cuts. The outline of a storey is cut by a vertical or a
//! horizontal line into two parts and the rooms into two groups, the line placed where
//! the fair shares of the groups put it (the floor shared by water filling), rounded to
//! the lattice and held where both parts can still take their rooms; then each part
//! again, until every part holds one room. A beam search keeps the `beam` cheapest
//! states at each depth; the cost of a state adds up the distance of its finished rooms
//! from their share, their shape, their place against the entrance and the wishes the
//! cuts have broken. A finished room that breaks its area, its width, (the stair) the
//! stair it must hold or (a room that needs daylight) the outside walls for its windows
//! is dropped at once by a first guess of its walls; a finished storey counts only when
//! every room holds by the exact walls and every room can have its door from a room one
//! passes through (an ensuite bathroom from its bedroom, a pantry from the kitchen, the
//! stair open into one: [`LevelCtx::access_misses`]) and when the stair can stand so that a
//! person walks from its end to every room ([`LevelCtx::stair_ways`], PR 3.16); it costs
//! more when no room of the entrance is on the side of the entrance, or the hall is not.
//!
//! Besides the whole outline, the search starts from spines: the hall or corridor of the
//! storey as a strip across the outline with the other rooms in bands on its sides, each
//! band cut only across the strip ([`LevelCtx::spine_starts`]), so that every room opens
//! onto it.
//!
//! On a storey that follows another, the room of the stair is pinned to its rectangle
//! below: a cut never crosses it, may run along its edge, and cuts it out exactly. The
//! cuts of such a storey may also run along the walls of the storeys placed already, so
//! the walls stack, and the opening in its floor over a room two storeys high ends inside
//! that room (PR 3.15).
//! When a whole beam runs into dead ends, the search goes back to the states it did not
//! keep. The budget counts the states the search builds, not the time, so the result
//! does not depend on the speed of the machine. Every number is a whole millimetre or an
//! `f64` sum in a fixed order; ties go by the key of the state.

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_geom::ortho::Rect;
use sikkatu_model::program::{fair_targets, PlanRules, StairShapes};
use sikkatu_model::{AdjacencyRule, RoomKind, Side};
use sikkatu_verify::walk::{stair_plan, Floor, Place, StairPlan};

use crate::build::level_holds;
use crate::rng::{fnv, SplitMix64};
use crate::stairs::{way_rect, ways, Steps};
use crate::weights::Weights;
use crate::wet;
use crate::zoning::Program;

mod parts;

pub use parts::{evenly, Near};

/// The length of the side two rectangles share, zero when they do not touch.
fn shared(a: &Rect, b: &Rect) -> i64 {
    let ox = a.x1.min(b.x1) - a.x0.max(b.x0);
    let oy = a.y1.min(b.y1) - a.y0.max(b.y0);
    if (a.x1 == b.x0 || b.x1 == a.x0) && oy > 0 {
        oy
    } else if (a.y1 == b.y0 || b.y1 == a.y0) && ox > 0 {
        ox
    } else {
        0
    }
}

/// The line two rectangles share a stretch of: along x or not, its position, the stretch.
fn touch(a: &Rect, b: &Rect) -> Option<(bool, i64, i64, i64)> {
    let (x0, x1) = (a.x0.max(b.x0), a.x1.min(b.x1));
    let (y0, y1) = (a.y0.max(b.y0), a.y1.min(b.y1));
    if (a.x1 == b.x0 || b.x1 == a.x0) && y0 < y1 {
        Some((false, if a.x1 == b.x0 { a.x1 } else { a.x0 }, y0, y1))
    } else if (a.y1 == b.y0 || b.y1 == a.y0) && x0 < x1 {
        Some((true, if a.y1 == b.y0 { a.y1 } else { a.y0 }, x0, x1))
    } else {
        None
    }
}

/// A part of the outline and the rooms it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaf {
    pub r: Rect,
    pub rooms: Vec<usize>,
    /// A band along a spine: cut only by vertical lines (`true`) or only by horizontal
    /// ones, so that each of its rooms keeps the side on the spine; its parts too.
    pub across: Option<bool>,
}

impl Leaf {
    /// The rooms as bits.
    fn mask(&self) -> u64 {
        self.rooms.iter().fold(0, |m, &i| m | 1 << i)
    }

    /// A part cut every way.
    pub fn free(r: Rect, rooms: Vec<usize>) -> Leaf {
        Leaf {
            r,
            rooms,
            across: None,
        }
    }
}

/// A state of the search.
#[derive(Clone, Debug)]
pub struct State {
    pub leaves: Vec<Leaf>,
    pub cost: f64,
    /// The least its small parts still cost (worked out before they are cut).
    pub rest: f64,
    pub key: u64,
}

impl State {
    fn done(&self) -> bool {
        self.leaves.iter().all(|l| l.rooms.len() == 1)
    }
}

/// What the search of one storey reads.
pub struct LevelCtx<'a> {
    pub prog: &'a Program,
    pub level: usize,
    pub fp: Rect,
    /// The corner cut out of an L-shaped house: its sides are outside walls.
    pub notch: Option<Rect>,
    pub w: &'a Weights,
    pub rules: &'a PlanRules,
    pub entry: Side,
    pub shapes: StairShapes,
    /// Cut in two parts, each alone ([`parts`], PR 5.7).
    pub parts: bool,
    /// What the storeys above and below that are placed already want of this one.
    pub near: Near,
    /// The fair share of each room of this storey, net m², by the first guess of the
    /// floor its rooms get (indexed by room; other storeys hold zero).
    pub fair: Vec<f64>,
    pub seed: u64,
    /// The room of the stair of this storey and the rectangle it has below: every cut
    /// keeps it whole and it ends in exactly that rectangle.
    pub pinned: Option<(usize, Rect)>,
    /// The opening over a room two storeys high and the rectangle of that room: the
    /// opening ends inside it and covers at least `open_share` of it (PR 3.15).
    pub within: Vec<(usize, Rect)>,
    /// The lines of the walls of the storeys placed already (x, then y): cuts along them
    /// stack the walls (PR 3.15).
    pub below: (Vec<i64>, Vec<i64>),
    /// The steps of the stair, and the ways it may stand by the storeys placed already (a
    /// mask of [`ways`], PR 3.16).
    pub steps: Steps,
    pub ways: u32,
    /// Of each room the first one that may stand in its place without making another plan.
    pub alike: Vec<usize>,
    /// While one of the parts is cut alone: the others that touch it, and their rooms.
    pub others: Vec<Leaf>,
    /// The bar of a U, on its lower storey: the room of the stair stays in it, as the storey
    /// above is over it alone (PR 5.7).
    pub bar: Option<Rect>,
    /// The terraces on the roofs of its wings, beside its upper storey.
    pub terraces: Vec<Rect>,
}

/// The parts [`LevelCtx::rest`] has worked out: the rectangle, the rooms, the band.
type Seen = std::collections::HashMap<(Rect, u64, Option<bool>), f64>;

/// The two parts of `r` cut at `pos`.
fn split(r: &Rect, vertical: bool, pos: i64) -> (Rect, Rect) {
    if vertical {
        (
            Rect::new(r.x0, r.y0, pos, r.y1),
            Rect::new(pos, r.y0, r.x1, r.y1),
        )
    } else {
        (
            Rect::new(r.x0, r.y0, r.x1, pos),
            Rect::new(r.x0, pos, r.x1, r.y1),
        )
    }
}

/// The states the search may still build.
pub struct Budget(pub u64);

impl Budget {
    fn take(&mut self) -> bool {
        if self.0 == 0 {
            false
        } else {
            self.0 -= 1;
            true
        }
    }
}

impl LevelCtx<'_> {
    fn hx(&self) -> i64 {
        self.prog.half[0]
    }

    fn hi(&self) -> i64 {
        self.prog.half[1]
    }

    /// The half walls of the four sides of `r` (left, right, bottom, top): outside
    /// walls on the outline, partitions inside; an open room has no wall on the outline
    /// and an outside one to its neighbours. A first guess; the plan check is exact.
    pub fn halves(&self, r: &Rect, open: bool) -> [i64; 4] {
        let side = |on_outline: bool| match (on_outline, open) {
            (true, true) => 0,
            (true, false) => self.hx(),
            (false, true) => self.hx(),
            (false, false) => self.hi(),
        };
        let mostly = |s: Side| {
            let len = match s {
                Side::W | Side::E => r.height(),
                Side::S | Side::N => r.width(),
            };
            2 * self.outer(r, s) >= len
        };
        [
            side(mostly(Side::W)),
            side(mostly(Side::E)),
            side(mostly(Side::S)),
            side(mostly(Side::N)),
        ]
    }

    /// How much of the side `s` of `r` runs along the outline.
    pub fn outer(&self, r: &Rect, s: Side) -> i64 {
        let fp = &self.fp;
        let (on, len) = match s {
            Side::W => (r.x0 == fp.x0, r.height()),
            Side::E => (r.x1 == fp.x1, r.height()),
            Side::S => (r.y0 == fp.y0, r.width()),
            Side::N => (r.y1 == fp.y1, r.width()),
        };
        if on {
            return len;
        }
        let Some(n) = &self.notch else { return 0 };
        let (at, lo, hi) = match s {
            Side::W => (r.x0 == n.x1, r.y0.max(n.y0), r.y1.min(n.y1)),
            Side::E => (r.x1 == n.x0, r.y0.max(n.y0), r.y1.min(n.y1)),
            Side::S => (r.y0 == n.y1, r.x0.max(n.x0), r.x1.min(n.x1)),
            Side::N => (r.y1 == n.y0, r.x0.max(n.x0), r.x1.min(n.x1)),
        };
        if at {
            (hi - lo).max(0)
        } else {
            0
        }
    }

    /// Net width and depth of a room in `r`.
    pub fn net(&self, r: &Rect, open: bool) -> (i64, i64) {
        let h = self.halves(r, open);
        (r.width() - h[0] - h[1], r.height() - h[2] - h[3])
    }

    /// How far the centre of `r` is from the side of the entrance, as a share of the
    /// depth of the outline in that direction.
    pub fn from_entry(&self, r: &Rect) -> f64 {
        let fp = &self.fp;
        let (d, depth) = match self.entry {
            Side::S => (r.y0 + r.y1 - 2 * fp.y0, fp.height()),
            Side::N => (2 * fp.y1 - r.y0 - r.y1, fp.height()),
            Side::W => (r.x0 + r.x1 - 2 * fp.x0, fp.width()),
            Side::E => (2 * fp.x1 - r.x0 - r.x1, fp.width()),
        };
        d as f64 / (2 * depth) as f64
    }

    /// `r` touches the side of the entrance.
    pub fn at_entry(&self, r: &Rect) -> bool {
        self.on_side(r, self.entry)
    }

    /// `r` touches side `s` of the outline.
    pub fn on_side(&self, r: &Rect, s: Side) -> bool {
        let on = match s {
            Side::S => r.y0 == self.fp.y0,
            Side::N => r.y1 == self.fp.y1,
            Side::W => r.x0 == self.fp.x0,
            Side::E => r.x1 == self.fp.x1,
        };
        on || self.outer(r, s) >= self.rules.door_mm
    }

    /// On the ground storey the entrance must lead into a room one passes through (a
    /// hall, a corridor, the living or the dining room) on the side of the entrance: a
    /// hard rule, where the storey has such a room (PR 3.16).
    pub fn entry_ok(&self, rooms: &[(usize, Rect)]) -> bool {
        let common = |i: usize| {
            matches!(
                self.prog.rooms[i].kind,
                RoomKind::Hall | RoomKind::Corridor | RoomKind::Living | RoomKind::Dining
            )
        };
        self.level != 0
            || !rooms.iter().any(|(i, _)| common(*i))
            || rooms.iter().any(|&(i, r)| common(i) && self.at_entry(&r))
    }

    /// The hall of the ground storey lies on the side of the entrance, when the storey has
    /// one: one comes into the hall, not past it (PR 3.16).
    pub fn hall_at_entry(&self, rooms: &[(usize, Rect)]) -> bool {
        self.level != 0
            || rooms.iter().all(|&(i, r)| {
                let room = &self.prog.rooms[i];
                !(room.entry && matches!(room.kind, RoomKind::Hall | RoomKind::Corridor))
                    || self.at_entry(&r)
            })
    }

    /// A room that needs daylight in `r` (net `area_m2`) has outside walls long enough
    /// for its windows: their width from the sill to the head of a window, plus the clear
    /// space at the columns of each side. A first guess; the plan check is exact.
    pub fn daylight_ok(&self, r: &Rect, area_m2: f64) -> bool {
        let o = sikkatu_model::catalog::opening_rules();
        let h = (o.window_head_mm - o.window_sill_mm).max(1);
        let need = (o.daylight_ratio * area_m2 * 1e6 / h as f64).ceil() as i64;
        let usable: i64 = [Side::W, Side::E, Side::S, Side::N]
            .iter()
            .map(|&s| (self.outer(r, s) - 2 * o.node_clear_mm).max(0))
            .sum();
        usable >= need
    }

    /// The rooms of a finished storey that cannot have their door from a room the way
    /// may run through (a hall, a corridor, a living or dining room; the room of the
    /// stair, which opens into one): they share no side long enough for the door and the
    /// clear space at the columns. An ensuite bathroom has its door from its bedroom, a
    /// room of `entered_from` may have it from a room of its kinds that has its own door
    /// right (a pantry from the kitchen); a bedroom, a bathroom, a kitchen is never on the
    /// way to another room. The rooms one passes through that do not hang together the
    /// same way count too, and so does a stair that touches none of them. A finished
    /// storey with any of them is dropped.
    pub fn access_misses(&self, rooms: &[(usize, Rect)]) -> usize {
        let rs = &self.prog.rooms;
        let clear = 2 * sikkatu_model::catalog::opening_rules().node_clear_mm;
        let door = |i: usize, j: usize| -> i64 { self.door_width(i, j) + clear };
        let hub = |i: usize| self.rules.is_transit(rs[i].kind) && !rs[i].open;
        let hubs: Vec<&(usize, Rect)> = rooms.iter().filter(|(i, _)| hub(*i)).collect();
        if hubs.is_empty() {
            return rooms.len().saturating_sub(1);
        }
        // The rooms one passes through hang together.
        let mut seen = vec![false; hubs.len()];
        let mut stack = vec![0usize];
        seen[0] = true;
        while let Some(k) = stack.pop() {
            for (m, h) in hubs.iter().enumerate() {
                if !seen[m] && shared(&hubs[k].1, &h.1) >= door(hubs[k].0, h.0) {
                    seen[m] = true;
                    stack.push(m);
                }
            }
        }
        let apart = seen.iter().filter(|&&x| !x).count();
        let touches = |i: usize, r: &Rect, j: usize| {
            rooms
                .iter()
                .any(|&(k, kr)| k == j && shared(r, &kr) >= door(i, j))
        };
        let touches_hub =
            |i: usize, r: &Rect| hubs.iter().any(|&&(h, hr)| shared(r, &hr) >= door(i, h));
        // A room with its door right: from a room one passes through, an ensuite from its
        // bedroom.
        let direct = |i: usize, r: &Rect| -> bool {
            let room = &rs[i];
            if room.kind == RoomKind::Stair {
                hubs.len() == 1
                    || hubs.iter().any(|&&(h, hr)| {
                        h != i && rs[h].kind != RoomKind::Stair && shared(r, &hr) >= door(i, h)
                    })
            } else if hub(i) || room.open {
                true
            } else if let Some(b) = room.ensuite_of {
                touches(i, r, b)
            } else {
                touches_hub(i, r)
            }
        };
        rooms
            .iter()
            .filter(|&&(i, _)| rs[i].void_of.is_none())
            .filter(|&&(i, r)| {
                let ok = direct(i, &r)
                    || (rs[i].ensuite_of.is_none()
                        && rooms.iter().any(|&(j, jr)| {
                            j != i
                                && self.rules.enters_from(rs[j].kind, rs[i].kind)
                                && shared(&r, &jr) >= door(i, j)
                                && direct(j, &jr)
                        }));
                !ok
            })
            .count()
            + apart
    }

    /// The ways the stair may stand in its room on this storey (a mask of [`ways`]) so
    /// that a person walks from its end to every room (PR 3.16): the floor of the rooms
    /// one walks through, less their walls and the stair, holds the place before the first
    /// riser (above the lowest storey also the one after the last), hangs together with
    /// it, and has before a wall of every other room a place for its door; an ensuite
    /// bathroom has its door from its bedroom, a room of `entered_from` may have it from a
    /// room of its kinds. Every way on a storey without a stair. A first guess of the
    /// walls; the plan check is exact.
    pub fn stair_ways(&self, rooms: &[(usize, Rect)]) -> u32 {
        let rs = &self.prog.rooms;
        let Some(&(si, sr)) = rooms.iter().find(|(i, _)| rs[*i].kind == RoomKind::Stair) else {
            return u32::MAX;
        };
        let o = sikkatu_model::catalog::opening_rules();
        let person = o.passage_min_mm / 2 * 2;
        let h = self.halves(&sr, false);
        let inner = Rect::new(sr.x0 + h[0], sr.y0 + h[2], sr.x1 - h[1], sr.y1 - h[3]);
        // The rooms one walks through, and the walls round them: none where the stair
        // opens into a room.
        let on: Vec<(usize, Rect)> = rooms
            .iter()
            .copied()
            .filter(|(i, _)| {
                self.rules.is_transit(rs[*i].kind) && !rs[*i].open && rs[*i].void_of.is_none()
            })
            .collect();
        let floor: Vec<Rect> = on.iter().map(|(_, r)| *r).collect();
        let mut walls: Vec<Rect> = Vec::new();
        for &(i, r) in &on {
            let half = self.halves(&r, false);
            for (side, half) in half.iter().enumerate() {
                let (along_x, pos, lo, hi) = match side {
                    0 => (false, r.x0, r.y0, r.y1),
                    1 => (false, r.x1, r.y0, r.y1),
                    2 => (true, r.y0, r.x0, r.x1),
                    _ => (true, r.y1, r.x0, r.x1),
                };
                let none: Vec<(i64, i64)> = on
                    .iter()
                    .filter(|(j, _)| *j != i && self.prog.merged(i, *j))
                    .filter_map(|(_, q)| touch(&r, q))
                    .filter(|t| t.0 == along_x && t.1 == pos)
                    .map(|t| (t.2, t.3))
                    .collect();
                for (a, b) in sikkatu_verify::layout::uncovered(lo, hi, &none) {
                    walls.push(if along_x {
                        Rect::new(a, pos - half, b, pos + half)
                    } else {
                        Rect::new(pos - half, a, pos + half, b)
                    });
                }
            }
        }
        let top = self.level + 1 == self.prog.levels;
        let mut mask = 0u32;
        let mut tried: Vec<(StairPlan, bool)> = Vec::new();
        for (k, w) in ways().iter().enumerate() {
            if self.ways & (1 << k) == 0 {
                continue;
            }
            let Some(rect) = way_rect(&inner, w, &self.steps) else {
                continue;
            };
            let (run, across) = self.steps.extent(w.kind);
            let plan = stair_plan(
                w.kind,
                &rect,
                w.start,
                w.hand,
                self.steps.width_mm,
                run,
                across,
                person,
            );
            // Two ways with one stair in plan and one end on this storey walk alike.
            let alike = |q: &StairPlan| {
                q.body == plan.body
                    && (self.level == 0 || q.arrive == plan.arrive)
                    && (top || q.start == plan.start)
            };
            let ok = match tried.iter().find(|(q, _)| alike(q)) {
                Some((_, ok)) => *ok,
                None => {
                    let ok = self.walks(rooms, si, &on, &floor, &walls, &plan, person);
                    tried.push((plan, ok));
                    ok
                }
            };
            if ok {
                mask |= 1 << k;
            }
        }
        mask
    }

    /// One way of [`LevelCtx::stair_ways`].
    #[allow(clippy::too_many_arguments)]
    fn walks(
        &self,
        rooms: &[(usize, Rect)],
        si: usize,
        on: &[(usize, Rect)],
        floor: &[Rect],
        walls: &[Rect],
        plan: &StairPlan,
        person: i64,
    ) -> bool {
        let rs = &self.prog.rooms;
        let clear = sikkatu_model::catalog::opening_rules().node_clear_mm;
        let top = self.level + 1 == self.prog.levels;
        let mut bodies = walls.to_vec();
        bodies.push(plan.body);
        let f = Floor::new(floor, &bodies, person);
        // The ends of the stair on this storey, each on the floor.
        let mut ends: Vec<BTreeSet<usize>> = Vec::new();
        if !top {
            ends.push(f.meets(&plan.start));
        }
        if self.level > 0 {
            ends.push(f.meets(&plan.arrive));
        }
        if ends.iter().any(|e| e.is_empty()) {
            return false;
        }
        // The parts of the floor before the wall two rooms share where a door may stand,
        // on the side of `r`.
        let beside = |i: usize, r: &Rect, j: usize, q: &Rect| -> BTreeSet<usize> {
            let Some((along_x, pos, lo, hi)) = touch(r, q) else {
                return BTreeSet::new();
            };
            let w = self.door_width(i, j);
            let (lo, hi) = (lo + clear + w / 2, hi - clear - w / 2);
            if lo > hi {
                return BTreeSet::new();
            }
            let high = if along_x { r.y0 == pos } else { r.x0 == pos };
            let half = if rs[i].open || rs[j].open {
                self.hx()
            } else {
                self.hi()
            };
            let d = half + person / 2;
            let t = if high { pos + d } else { pos - d };
            let play = (w - person).abs() / 2;
            f.stretches(along_x, t)
                .into_iter()
                .filter(|(a, b, _)| a - play <= hi && lo <= b + play)
                .map(|(_, _, c)| c)
                .collect()
        };
        // From the ends of the stair over the floor and through the doors between the
        // rooms one walks through.
        let mut reach: BTreeSet<usize> = ends.iter().flatten().copied().collect();
        let mut doors: Vec<(BTreeSet<usize>, BTreeSet<usize>)> = Vec::new();
        for (k, (i, r)) in on.iter().enumerate() {
            for (j, q) in &on[k + 1..] {
                if !self.prog.merged(*i, *j) && *i != si && *j != si {
                    doors.push((beside(*i, r, *j, q), beside(*j, q, *i, r)));
                }
            }
        }
        loop {
            let before = reach.len();
            for (a, b) in &doors {
                if !a.is_disjoint(&reach) || !b.is_disjoint(&reach) {
                    reach.extend(a.iter().chain(b));
                }
            }
            if reach.len() == before {
                break;
            }
        }
        let enters = |i: usize, r: &Rect| -> bool {
            on.iter()
                .any(|(j, q)| *j != i && !beside(*j, q, i, r).is_disjoint(&reach))
        };
        rooms
            .iter()
            .filter(|(i, _)| rs[*i].void_of.is_none() && !rs[*i].open && *i != si)
            .all(|&(i, r)| {
                if on.iter().any(|(j, _)| *j == i) {
                    return !f
                        .meets(&Place {
                            x: (r.x0, r.x1),
                            y: (r.y0, r.y1),
                        })
                        .is_disjoint(&reach);
                }
                rs[i].ensuite_of.is_some()
                    || enters(i, &r)
                    || rooms.iter().any(|&(j, q)| {
                        j != i && self.rules.enters_from(rs[j].kind, rs[i].kind) && enters(j, &q)
                    })
            })
    }

    /// Whether every finished room of a partial state may still get its door (PR 3.16): it
    /// lies a door wide beside a part that holds a room its door may come from (a room one
    /// passes through, the bedroom of an ensuite bathroom, a room of `entered_from`).
    /// Parts only get smaller, so a room without one never gets a door: a dead end.
    fn enterable(&self, leaves: &[Leaf]) -> bool {
        let rs = &self.prog.rooms;
        let clear = 2 * sikkatu_model::catalog::opening_rules().node_clear_mm;
        let hub =
            |j: usize| self.rules.is_transit(rs[j].kind) && !rs[j].open && rs[j].void_of.is_none();
        let hubs = leaves
            .iter()
            .flat_map(|l| &l.rooms)
            .filter(|&&j| hub(j))
            .count();
        leaves.iter().filter(|l| l.rooms.len() == 1).all(|l| {
            let i = l.rooms[0];
            let room = &rs[i];
            if room.void_of.is_some() || room.open || (hub(i) && hubs == 1) {
                return true;
            }
            let from = |j: usize| {
                if let Some(b) = room.ensuite_of {
                    return j == b;
                }
                hub(j) || self.rules.enters_from(rs[j].kind, room.kind)
            };
            leaves.iter().any(|m| {
                let side = shared(&l.r, &m.r);
                side > 0
                    && m.rooms
                        .iter()
                        .any(|&j| j != i && from(j) && side >= self.door_width(i, j) + clear)
            })
        })
    }

    /// The width of a door between rooms `i` and `j`: the narrower of their kinds' doors.
    fn door_width(&self, i: usize, j: usize) -> i64 {
        [self.prog.rooms[i].kind, self.prog.rooms[j].kind]
            .iter()
            .filter_map(|&k| sikkatu_model::program::kind_data(k).door_width_mm)
            .min()
            .unwrap_or(900)
    }

    /// Whether room `i` in `r` has beside it (a door wide) every finished room of
    /// `leaves` the brief binds to it (`must`, `door_mm`) and its bedroom when it is an
    /// ensuite (a door of its kind).
    fn bound_beside(&self, i: usize, r: &Rect, leaves: &[Leaf]) -> bool {
        let rs = &self.prog.rooms;
        let done = |j: usize| {
            leaves
                .iter()
                .find(|l| l.rooms.len() == 1 && l.rooms[0] == j)
                .map(|l| l.r)
        };
        let musts = self
            .prog
            .links
            .iter()
            .filter(|l| l.rel == AdjacencyRule::Must);
        for l in musts {
            let other = if l.a == i {
                l.b
            } else if l.b == i {
                l.a
            } else {
                continue;
            };
            if let Some(o) = done(other) {
                if shared(r, &o) < self.rules.door_mm {
                    return false;
                }
            }
        }
        let ensuite = |bath: usize, bed: usize| -> Option<(Rect, Rect)> {
            Some((
                if bath == i { *r } else { done(bath)? },
                if bed == i { *r } else { done(bed)? },
            ))
        };
        for (bath, room) in rs.iter().enumerate() {
            let Some(bed) = room.ensuite_of else { continue };
            if bath != i && bed != i {
                continue;
            }
            if let Some((a, b)) = ensuite(bath, bed) {
                let w = sikkatu_model::program::kind_data(room.kind)
                    .door_width_mm
                    .unwrap_or(700);
                if shared(&a, &b) < w {
                    return false;
                }
            }
        }
        true
    }

    /// The rooms of this storey the brief binds (`must`) share a wall a door wide
    /// (`door_mm`): the check `plan` wants it, and the door goes into it (PR 3.15).
    fn musts_held(&self, rooms: &[(usize, Rect)]) -> bool {
        let at = |i: usize| rooms.iter().find(|(k, _)| *k == i).map(|(_, r)| *r);
        self.prog
            .links
            .iter()
            .filter(|l| l.rel == AdjacencyRule::Must)
            .all(|l| match (at(l.a), at(l.b)) {
                (Some(a), Some(b)) => shared(&a, &b) >= self.rules.door_mm,
                _ => true,
            })
    }

    /// How far a room two storeys high of this storey is from what lets the storey above
    /// be cut round the opening over it: in a corner of the outline or across it, and
    /// with the stair on one of its sides, so the gallery runs from the stair along the
    /// opening (0 to 2, PR 3.15).
    fn second_light_misses(&self, rooms: &[(usize, Rect)]) -> f64 {
        let rs = &self.prog.rooms;
        let fp = self.fp;
        let stair = rooms
            .iter()
            .find(|(i, _)| rs[*i].kind == RoomKind::Stair)
            .map(|(_, r)| *r);
        rooms
            .iter()
            .filter(|(i, _)| rs.iter().any(|v| v.void_of == Some(*i)))
            .map(|(_, r)| {
                let (w, e, s, n) = (r.x0 == fp.x0, r.x1 == fp.x1, r.y0 == fp.y0, r.y1 == fp.y1);
                let corner = ((w || e) && (s || n)) || (w && e) || (s && n);
                let by_stair = stair.is_some_and(|sr| shared(r, &sr) >= self.rules.door_mm);
                f64::from(u8::from(!corner)) + f64::from(u8::from(!by_stair))
            })
            .sum()
    }

    /// Every opening over a room two storeys high meets a room one passes through (a
    /// hall, a corridor, a common room) along a door's width at least: the gallery.
    pub fn galleries_ok(&self, rooms: &[(usize, Rect)]) -> bool {
        let rs = &self.prog.rooms;
        rooms
            .iter()
            .filter(|(i, _)| rs[*i].void_of.is_some())
            .all(|(_, v)| {
                rooms.iter().any(|(j, r)| {
                    self.rules.is_hub(rs[*j].kind)
                        && rs[*j].void_of.is_none()
                        && shared(v, r) >= self.rules.door_mm
                })
            })
    }

    /// The cost of a finished room in `r`, or `None` when it breaks a hard rule.
    pub fn finish(&self, i: usize, r: &Rect) -> Option<f64> {
        if let Some((si, sr)) = self.pinned {
            if si == i && *r != sr {
                return None;
            }
        }
        let room = &self.prog.rooms[i];
        if room.void_of.is_some() {
            let inside = self
                .within
                .iter()
                .find(|(v, _)| *v == i)
                .is_some_and(|&(_, wr)| {
                    wr.x0 <= r.x0
                        && r.x1 <= wr.x1
                        && wr.y0 <= r.y0
                        && r.y1 <= wr.y1
                        && r.area() as f64 >= sikkatu_verify::brief::open_share() * wr.area() as f64
                });
            // On an outside wall, so that the second tier of windows lights the room from
            // above (PR 3.16).
            let lit = [Side::N, Side::E, Side::S, Side::W]
                .iter()
                .any(|&s| self.on_side(r, s));
            return (inside && lit).then_some(0.0);
        }
        let (w, d) = self.net(r, room.open);
        if w <= 0 || d <= 0 {
            return None;
        }
        let area = (w * d) as f64 / 1e6;
        if area < room.min - 1e-9 || area > room.max + 1e-9 || w.min(d) < room.min_w {
            return None;
        }
        if room.kind == RoomKind::Stair
            && !(self.shapes.fits(w, d) && self.bar.is_none_or(|b| b.contains_rect(r)))
        {
            return None;
        }
        if !room.open && self.rules.tunnel.is(room.kind, w, d) {
            return None;
        }
        let ratio = w.max(d) as f64 / w.min(d) as f64;
        if room.daylight && !self.daylight_ok(r, area) {
            return None;
        }
        let p = &self.w.penalties;
        let fair = self.fair[i].max(room.min).min(room.max);
        let mut cost = (area - fair).abs() / fair;
        if !matches!(room.kind, RoomKind::Corridor | RoomKind::Stair)
            && ratio > self.rules.room_aspect_ok
        {
            cost += p.aspect * (ratio - self.rules.room_aspect_ok);
        }
        if self.level == 0 {
            // One comes into the hall, not past it (PR 3.16).
            if room.entry
                && matches!(room.kind, RoomKind::Hall | RoomKind::Corridor)
                && !self.at_entry(r)
            {
                cost += self.entry_missed();
            }
            // In an L the wings part the day from the night.
            let far = if self.notch.is_some() {
                0.5
            } else {
                self.from_entry(r)
            };
            if room.public && !room.entry && far > 0.5 {
                cost += p.zone * (far - 0.5) * 2.0;
            }
            if room.private && far < 0.5 {
                cost += p.zone * (0.5 - far) * 2.0;
            }
        }
        if room.facade.is_some_and(|f| !self.on_side(r, f)) {
            cost += p.facade;
        }
        // Windows on two sides and more: the room reaches as many sides of the outline
        // (PR 3.15).
        if room.sides > 1 {
            let reached = [Side::N, Side::E, Side::S, Side::W]
                .iter()
                .filter(|&&s| self.on_side(r, s))
                .count();
            if reached < usize::from(room.sides) {
                cost += p.facade;
            }
        }
        Some(cost + self.over_or_under(room.kind, r))
    }

    /// What it costs to come in past the hall.
    fn entry_missed(&self) -> f64 {
        if self.parts {
            self.w.parts.entry
        } else {
            self.w.penalties.entry
        }
    }

    fn key(leaves: &[Leaf]) -> u64 {
        let mut items: Vec<(Rect, Vec<usize>, u64)> = leaves
            .iter()
            .map(|l| (l.r, l.rooms.clone(), l.across.map_or(2, u64::from)))
            .collect();
        items.sort();
        fnv(items.iter().flat_map(|(r, rooms, across)| {
            [
                r.x0 as u64,
                r.y0 as u64,
                r.x1 as u64,
                r.y1 as u64,
                *across,
                u64::MAX,
            ]
            .into_iter()
            .chain(rooms.iter().map(|&i| i as u64))
        }))
    }

    /// A state from leaves: every one-room leaf finished. `None` when a room breaks a
    /// hard rule.
    pub fn start(&self, leaves: Vec<Leaf>, extra: f64) -> Option<State> {
        let mut cost = extra;
        for l in &leaves {
            if l.rooms.len() == 1 {
                cost += self.finish(l.rooms[0], &l.r)?;
            }
        }
        let key = Self::key(&leaves);
        Some(State {
            leaves,
            cost,
            rest: 0.0,
            key,
        })
    }

    /// Starts with a spine: the hall or the corridor of the storey as a strip of its
    /// least width across the whole outline, the other rooms in a band on one or both
    /// sides of it, each band cut only across the strip so that every room of it opens
    /// onto the strip (the corridor with rooms on its sides). The bands share the floor
    /// by the fair shares of their rooms; with the stair pinned, a band holds it only
    /// when its rectangle spans the band from the outline to the strip. The cheapest
    /// `beam` of them.
    pub fn spine_starts(&self) -> Vec<State> {
        let rs = &self.prog.rooms;
        let on = self.prog.cut_on_level(self.level);
        let Some(h) = on
            .iter()
            .copied()
            .find(|&i| matches!(rs[i].kind, RoomKind::Hall | RoomKind::Corridor))
        else {
            return Vec::new();
        };
        let others: Vec<usize> = on.iter().copied().filter(|&i| i != h).collect();
        let m = others.len();
        if !(2..=10).contains(&m) {
            return Vec::new();
        }
        let lat = self.rules.lattice_mm;
        let ti = 2 * self.hi();
        let hx = self.hx();
        let fp = self.fp;
        let up = |v: i64| v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 };
        let down = |v: i64| v.div_euclid(lat) * lat;
        let share = |i: usize| self.fair[i].max(rs[i].min).min(rs[i].max);
        let widest = |g: &[usize]| g.iter().map(|&i| rs[i].min_w).max().unwrap_or(0);
        let mut out: Vec<State> = Vec::new();
        for along_x in [true, false] {
            // The strip runs along x between `s0` and `s1` in y, else along y.
            let (lo, hi) = if along_x {
                (fp.y0, fp.y1)
            } else {
                (fp.x0, fp.x1)
            };
            let len = if along_x { fp.width() } else { fp.height() };
            let rect = |a: i64, b: i64| {
                if along_x {
                    Rect::new(fp.x0, a, fp.x1, b)
                } else {
                    Rect::new(a, fp.y0, b, fp.y1)
                }
            };
            // The stair pinned at the outline: the band it may stand in, (low band, its
            // edge on the strip).
            let pin: Option<(usize, bool, i64)> = self.pinned.and_then(|(si, sr)| {
                let (a, b) = if along_x {
                    (sr.y0, sr.y1)
                } else {
                    (sr.x0, sr.x1)
                };
                if a == lo {
                    Some((si, true, b))
                } else if b == hi {
                    Some((si, false, a))
                } else {
                    None
                }
            });
            if self.pinned.is_some() && pin.is_none() {
                continue;
            }
            for mask in 0u32..(1 << m) {
                let low: Vec<usize> = (0..m)
                    .filter(|k| mask & (1 << k) != 0)
                    .map(|k| others[k])
                    .collect();
                let high: Vec<usize> = (0..m)
                    .filter(|k| mask & (1 << k) == 0)
                    .map(|k| others[k])
                    .collect();
                let edge = low.is_empty() || high.is_empty();
                let t = if edge {
                    up(rs[h].min_w + hx + ti / 2)
                } else {
                    up(rs[h].min_w + ti)
                };
                let s0 = match pin {
                    Some((si, true, e)) if low.contains(&si) => e,
                    Some((si, false, e)) if high.contains(&si) => e - t,
                    Some(_) => continue,
                    None if low.is_empty() => lo,
                    None if high.is_empty() => hi - t,
                    None => {
                        let (fa, fb) = (
                            low.iter().map(|&i| share(i)).sum::<f64>(),
                            high.iter().map(|&i| share(i)).sum::<f64>(),
                        );
                        let total = (hi - lo - t) as f64;
                        lo + down((total * fa / (fa + fb)) as i64 + lat / 2)
                    }
                };
                let s1 = s0 + t;
                if s0 < lo
                    || s1 > hi
                    || (s0 == lo) != low.is_empty()
                    || (s1 == hi) != high.is_empty()
                {
                    continue;
                }
                // Each band is deep enough for the widest of its rooms and its net floor
                // lies near what its rooms can take.
                let fits = |g: &[usize], a: i64, b: i64| -> bool {
                    if g.is_empty() {
                        return true;
                    }
                    let depth = b - a - hx - ti / 2;
                    let floor = (depth * (len - 2 * hx)) as f64 / 1e6;
                    let min: f64 = g.iter().map(|&i| rs[i].min).sum();
                    let max: f64 = g.iter().map(|&i| rs[i].max).sum();
                    depth >= widest(g) && floor >= min * 0.95 && floor <= max * 1.15
                };
                if !fits(&low, lo, s0) || !fits(&high, s1, hi) {
                    continue;
                }
                let mut leaves = Vec::new();
                if !low.is_empty() {
                    leaves.push(Leaf {
                        r: rect(lo, s0),
                        rooms: low.clone(),
                        across: Some(along_x),
                    });
                }
                leaves.push(Leaf::free(rect(s0, s1), vec![h]));
                if !high.is_empty() {
                    leaves.push(Leaf {
                        r: rect(s1, hi),
                        rooms: high.clone(),
                        across: Some(along_x),
                    });
                }
                if let Some(st) = self.start(leaves, 0.0) {
                    out.push(st);
                }
            }
        }
        out.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.key.cmp(&b.key)));
        out.dedup_by(|a, b| a.key == b.key);
        out.truncate(self.w.search.beam.max(1));
        out
    }

    /// The groups to try for the rooms of a part: every split for a few rooms, else the
    /// cuts of a few orders (by zone, by area, wet first, and one of the seed).
    fn groups(&self, rooms: &[usize]) -> Vec<Vec<usize>> {
        let m = rooms.len();
        let mut out: Vec<Vec<usize>> = Vec::new();
        if self.parts {
            // Rooms alike change places without making another plan: of each kind of them
            // the first ones go to the low side.
            let mut kinds: Vec<Vec<usize>> = Vec::new();
            for &i in rooms {
                match kinds.iter_mut().find(|k| self.alike[k[0]] == self.alike[i]) {
                    Some(k) => k.push(i),
                    None => kinds.push(vec![i]),
                }
            }
            let mut take = vec![0usize; kinds.len()];
            // The next numbers of rooms to take of each kind.
            while let Some(k) = (0..kinds.len()).find(|&k| take[k] < kinds[k].len()) {
                take[k] += 1;
                take[..k].fill(0);
                let mut a: Vec<usize> = kinds
                    .iter()
                    .zip(&take)
                    .flat_map(|(k, &n)| k[..n].iter().copied())
                    .collect();
                if a.len() < m {
                    a.sort_unstable();
                    out.push(a);
                }
            }
            return out;
        }
        if m <= 8 {
            for mask in 1..(1u32 << m) - 1 {
                out.push(
                    (0..m)
                        .filter(|&k| mask & (1 << k) != 0)
                        .map(|k| rooms[k])
                        .collect(),
                );
            }
            return out;
        }
        let rs = &self.prog.rooms;
        let zone = |i: usize| -> u8 {
            let r = &rs[i];
            if r.entry {
                0
            } else if r.public {
                1
            } else if r.circulation {
                2
            } else if r.wet {
                3
            } else if r.private {
                5
            } else {
                4
            }
        };
        let mut by_zone = rooms.to_vec();
        by_zone.sort_by_key(|&i| (zone(i), i));
        let mut by_area = rooms.to_vec();
        by_area.sort_by(|&a, &b| rs[b].target.total_cmp(&rs[a].target).then(a.cmp(&b)));
        let mut wet_first = rooms.to_vec();
        wet_first.sort_by_key(|&i| (!rs[i].wet, zone(i), i));
        let mut seeded = rooms.to_vec();
        let mut rng = SplitMix64::new(self.seed ^ fnv(rooms.iter().map(|&i| i as u64)));
        rng.shuffle(&mut seeded);
        for order in [by_zone, by_area, wet_first, seeded] {
            for k in 1..m {
                let mut a: Vec<usize> = order[..k].to_vec();
                a.sort_unstable();
                let mut b: Vec<usize> = order[k..].to_vec();
                b.sort_unstable();
                out.push(a);
                out.push(b);
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Where a cut of `r` may leave the rooms `a` on the low side and `b` on the high one,
    /// by a vertical line or a horizontal one: in proportion to their fair shares, at the
    /// two bounds, along the walls of the storeys placed already, at the edges of the stair
    /// below and of the room under an opening, at the sizes of a stair and of a corridor.
    fn cuts(&self, r: &Rect, a: &[usize], b: &[usize], vertical: bool) -> Vec<i64> {
        let rs = &self.prog.rooms;
        let lat = self.rules.lattice_mm;
        let ti = 2 * self.hi();
        let sum = |g: &[usize], f: fn(&crate::zoning::Room) -> f64| -> f64 {
            g.iter().map(|&i| f(&rs[i])).sum()
        };
        let widest = |g: &[usize]| g.iter().map(|&i| rs[i].min_w).max().unwrap_or(0);
        let (p0, p1, across) = if vertical {
            (r.x0, r.x1, r.height())
        } else {
            (r.y0, r.y1, r.width())
        };
        let open = a.iter().chain(b).all(|&i| rs[i].open);
        let h = self.halves(r, open);
        let (h0, h1, c0, c1) = if vertical {
            (h[0], h[1], h[2], h[3])
        } else {
            (h[2], h[3], h[0], h[1])
        };
        let across_net = across - c0 - c1;
        if across_net < widest(a).max(widest(b)) {
            return Vec::new();
        }
        let net = (p1 - p0) - h0 - h1 - ti;
        if net <= 0 {
            return Vec::new();
        }
        let span = |g: &[usize], hi: bool| -> i64 {
            let area = sum(g, if hi { |r| r.max } else { |r| r.min }) * 1e6;
            // Partitions inside the group take room too: all of them at most,
            // half of them at least.
            let n = g.len() as i64 - 1;
            let walls = if hi { (n + 1) * ti } else { n * ti / 2 };
            (area / across_net as f64) as i64 + walls
        };
        let (lo_a, hi_a) = (widest(a).max(span(a, false)), span(a, true));
        let (lo_b, hi_b) = (widest(b).max(span(b, false)), span(b, true));
        let base = p0 + h0 + ti / 2;
        // The rooms share the net area of the part by water filling.
        let avail = net as f64 * across_net as f64 / 1e6;
        let bands: Vec<(f64, f64, f64)> = a
            .iter()
            .chain(b.iter())
            .map(|&i| self.prog.band(i))
            .collect();
        let f = fair_targets(&bands, avail);
        let fa: f64 = f[..a.len()].iter().sum();
        let fb: f64 = f[a.len()..].iter().sum();
        let want = base + (net as f64 * fa / (fa + fb)) as i64;
        let up = |v: i64| v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 };
        let down = |v: i64| v.div_euclid(lat) * lat;
        let mut lo = up((base + lo_a).max(p1 - h1 - ti / 2 - hi_b));
        let mut hi = down((base + hi_a).min(p1 - h1 - ti / 2 - lo_b));
        // Where to cut: in proportion; with the stair of the storey below in the
        // part, also flush with its edge, so the stair can be cut out later.
        let mut positions: Vec<i64> = Vec::new();
        let mut free = true;
        // Whatever the position, the cut runs past the stair, never through it.
        let (mut pin_lo, mut pin_hi) = (i64::MIN, i64::MAX);
        if let Some((si, sr)) = self.pinned {
            let in_a = a.contains(&si);
            if in_a || b.contains(&si) {
                let (s0, s1) = if vertical {
                    (sr.x0, sr.x1)
                } else {
                    (sr.y0, sr.y1)
                };
                let edge = if in_a { s1 } else { s0 };
                if in_a {
                    lo = lo.max(s1);
                    pin_lo = pin_lo.max(s1);
                } else {
                    hi = hi.min(s0);
                    pin_hi = pin_hi.min(s0);
                }
                let alone = if in_a { a.len() == 1 } else { b.len() == 1 };
                positions.push(edge);
                free = !alone;
            }
        }
        if free && lo <= hi {
            positions.push((down(want + lat / 2)).max(lo).min(hi));
            // The two bounds too: a part as small or as large as its rooms allow.
            positions.push(lo);
            positions.push(hi);
            // The stair alone on one side: also where it takes the sizes of its
            // straight or U-shaped flights.
            for (g, low) in [(a, true), (b, false)] {
                if g.len() == 1 && rs[g[0]].kind == RoomKind::Stair {
                    let sh = &self.shapes;
                    for d in [sh.u_shape.0, sh.u_shape.1, sh.straight.0, sh.straight.1] {
                        let pos = if low {
                            up(p0 + h0 + d + ti / 2)
                        } else {
                            down(p1 - h1 - ti / 2 - d)
                        };
                        let net = if low {
                            pos - ti / 2 - p0 - h0
                        } else {
                            p1 - h1 - ti / 2 - pos
                        };
                        if p0 < pos && pos < p1 && sh.fits(across_net, net) {
                            positions.push(pos);
                        }
                    }
                }
            }
            // A room one passes through alone on one side: also as a strip of its
            // least width, a corridor the rooms of the other side open into.
            for (g, low) in [(a, true), (b, false)] {
                if g.len() == 1 && self.rules.is_hub(rs[g[0]].kind) && !rs[g[0]].open {
                    let w = rs[g[0]].min_w;
                    let pos = if low {
                        up(base + w)
                    } else {
                        down(p1 - h1 - ti / 2 - w)
                    };
                    if lo <= pos && pos <= hi {
                        positions.push(pos);
                    }
                }
            }
        }
        // An opening over a room two storeys high: also along the edges of that
        // room.
        for &(vi, wr) in &self.within {
            if a.contains(&vi) || b.contains(&vi) {
                let (e0, e1) = if vertical {
                    (wr.x0, wr.x1)
                } else {
                    (wr.y0, wr.y1)
                };
                positions.push(e0);
                positions.push(e1);
            }
        }
        // Along the walls of the storey below, inside the part.
        let lines = if vertical {
            &self.below.0
        } else {
            &self.below.1
        };
        for &q in lines {
            if p0 < q && q < p1 && lo <= q && q <= hi {
                positions.push(q);
            }
        }
        positions.retain(|&q| pin_lo <= q && q <= pin_hi && p0 < q && q < p1);
        positions.sort_unstable();
        positions.dedup();
        positions
    }

    /// What the wishes on neighbours and the pipes cost when a cut puts `a` and `b` apart.
    fn cut_cost(&self, a: &[usize], b: &[usize]) -> f64 {
        self.links_cost(a, b) + self.wet_cut(a, b)
    }

    /// What the wishes on neighbours cost when a cut puts `a` and `b` apart.
    fn links_cost(&self, a: &[usize], b: &[usize]) -> f64 {
        let p = &self.w.penalties;
        let mut cost = 0.0;
        for l in &self.prog.links {
            let split =
                (a.contains(&l.a) && b.contains(&l.b)) || (a.contains(&l.b) && b.contains(&l.a));
            let kept =
                (a.contains(&l.a) && a.contains(&l.b)) || (b.contains(&l.a) && b.contains(&l.b));
            match l.rel {
                AdjacencyRule::Must if split => cost += p.must_cut,
                AdjacencyRule::Prefer if split => cost += p.prefer_cut,
                AdjacencyRule::Avoid if kept => cost += p.avoid_kept,
                _ => {}
            }
        }
        cost
    }

    /// Bathrooms, a toilet and a laundry stay together till they are alone (PR 5.7).
    fn wet_cut(&self, a: &[usize], b: &[usize]) -> f64 {
        let wet = |g: &[usize]| {
            let of = g.iter().filter(|&&i| wet::heavy(self.prog.rooms[i].kind));
            of.count()
        };
        let (x, y) = (wet(a), wet(b));
        if x + y < a.len() + b.len() {
            self.w.wet.cut[usize::from(self.parts)] * x.min(y) as f64
        } else {
            0.0
        }
    }

    /// What the rooms of a part cost by its place alone: no part of it is on a side of the
    /// outline the part does not touch. Infinite when a room that needs daylight (or an
    /// opening, which must reach an outside wall) is in a part without one.
    fn far_from(&self, l: &Leaf) -> f64 {
        let p = &self.w.penalties;
        let outside = [Side::N, Side::E, Side::S, Side::W]
            .iter()
            .any(|&s| self.on_side(&l.r, s));
        let mut cost = 0.0;
        for &i in &l.rooms {
            let room = &self.prog.rooms[i];
            if !outside && (room.daylight || room.void_of.is_some()) {
                return f64::INFINITY;
            }
            if room.facade.is_some_and(|f| !self.on_side(&l.r, f)) {
                cost += p.facade;
            }
            if self.level == 0
                && room.entry
                && matches!(room.kind, RoomKind::Hall | RoomKind::Corridor)
                && !self.at_entry(&l.r)
            {
                cost += self.entry_missed();
            }
        }
        cost + self.misplaced(l)
    }

    /// The least cost at which the rooms of a small part (up to `look` of them) can be cut
    /// out of it, infinite when they cannot, whatever lies around it: what a state still
    /// has to pay (PR 3.16). Of a part of more rooms only
    /// what its place says ([`LevelCtx::far_from`]). Each part is worked out once.
    fn rest(&self, l: &Leaf, seen: &mut Seen) -> f64 {
        let n = l.rooms.len();
        if n < 2 {
            return 0.0;
        }
        if n > self.w.search.look {
            if let (Some(vertical), true) = (l.across, self.parts) {
                let h = self.halves(&l.r, false);
                let (w, d) = (l.r.width() - h[0] - h[1], l.r.height() - h[2] - h[3]);
                let (depth, len) = if vertical { (d, w) } else { (w, d) };
                return self
                    .band_cost(&l.rooms, depth, len)
                    .map_or(f64::INFINITY, |c| c + self.far_from(l));
            }
            return self.far_from(l);
        }
        let key = (l.r, l.mask(), l.across);
        if let Some(&c) = seen.get(&key) {
            return c;
        }
        let mut best = f64::INFINITY;
        for a in self.groups(&l.rooms) {
            let b: Vec<usize> = l.rooms.iter().copied().filter(|i| !a.contains(i)).collect();
            let links = self.cut_cost(&a, &b);
            for vertical in [true, false] {
                if l.across.is_some_and(|v| v != vertical) {
                    continue;
                }
                for pos in self.cuts(&l.r, &a, &b, vertical) {
                    let (ra, rb) = split(&l.r, vertical, pos);
                    let mut cost = links;
                    // The single rooms first: they are the cheapest to refuse.
                    for (g, r) in [(&a, ra), (&b, rb)] {
                        if g.len() == 1 && cost < best {
                            cost += self.finish(g[0], &r).unwrap_or(f64::INFINITY);
                        }
                    }
                    for (g, r) in [(&a, ra), (&b, rb)] {
                        if g.len() > 1 && cost < best {
                            let part = Leaf {
                                r,
                                rooms: g.clone(),
                                across: l.across,
                            };
                            cost += self.rest(&part, seen);
                        }
                    }
                    best = best.min(cost);
                }
            }
        }
        seen.insert(key, best);
        best
    }

    /// The children of `s`: its largest unfinished part cut every way that works.
    fn children(&self, s: &State, budget: &mut Budget, seen: &mut Seen) -> Vec<State> {
        let Some(li) = s
            .leaves
            .iter()
            .enumerate()
            .filter(|(_, l)| l.rooms.len() > 1)
            .max_by(|(_, a), (_, b)| a.r.area().cmp(&b.r.area()).then(b.r.cmp(&a.r)))
            .map(|(i, _)| i)
        else {
            return Vec::new();
        };
        let leaf = &s.leaves[li];
        // What the other parts still cost.
        let others: f64 = s
            .leaves
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != li)
            .map(|(_, l)| self.rest(l, seen))
            .sum();
        let mut out = Vec::new();
        for a in self.groups(&leaf.rooms) {
            let b: Vec<usize> = leaf
                .rooms
                .iter()
                .copied()
                .filter(|i| !a.contains(i))
                .collect();
            let links = self.cut_cost(&a, &b);
            for vertical in [true, false] {
                if leaf.across.is_some_and(|v| v != vertical) {
                    continue;
                }
                if !budget.take() {
                    return out;
                }
                for pos in self.cuts(&leaf.r, &a, &b, vertical) {
                    let (ra, rb) = split(&leaf.r, vertical, pos);
                    let mut cost = s.cost + links;
                    let mut ok = true;
                    for (g, rr) in [(&a, &ra), (&b, &rb)] {
                        if g.len() == 1 {
                            match self.finish(g[0], rr) {
                                Some(c) => cost += c,
                                None => ok = false,
                            }
                        }
                    }
                    if !ok {
                        continue;
                    }
                    let low = Leaf {
                        r: ra,
                        rooms: a.clone(),
                        across: leaf.across,
                    };
                    let high = Leaf {
                        r: rb,
                        rooms: b.clone(),
                        across: leaf.across,
                    };
                    let rest = others + self.rest(&low, seen);
                    if rest.is_infinite() {
                        continue;
                    }
                    let rest = rest + self.rest(&high, seen);
                    if rest.is_infinite() {
                        continue;
                    }
                    let mut leaves = s.leaves.clone();
                    leaves[li] = low;
                    leaves.push(high);
                    // A room just finished with a finished room the brief binds to it
                    // (`must`) or its own bedroom (an ensuite) not beside it: a dead end.
                    if [(&a, &ra), (&b, &rb)]
                        .iter()
                        .any(|(g, rr)| g.len() == 1 && !self.bound_beside(g[0], rr, &leaves))
                    {
                        continue;
                    }
                    let fine = if self.others.is_empty() {
                        self.enterable(&leaves)
                    } else {
                        self.enterable(&[&leaves[..], &self.others[..]].concat())
                    };
                    if !fine {
                        continue;
                    }
                    let key = Self::key(&leaves);
                    out.push(State {
                        leaves,
                        cost,
                        rest,
                        key,
                    });
                }
            }
        }
        out
    }

    /// The beam search from `starts`: the finished states whose rooms hold by the exact
    /// walls, cheapest first. The states a
    /// depth did not keep wait in reserve: when a whole beam runs into dead ends before
    /// `want` states are finished, the next cheapest states of the deepest depth with a
    /// reserve go on instead, while the budget lasts.
    pub fn search(&self, starts: Vec<State>, budget: &mut Budget, want: usize) -> Vec<State> {
        let beam = self.w.search.beam.max(1);
        let order = |a: &State, b: &State| {
            (a.cost + a.rest)
                .total_cmp(&(b.cost + b.rest))
                .then(a.key.cmp(&b.key))
        };
        let mut seen = Seen::new();
        let mut reserve: Vec<Vec<State>> = Vec::new();
        let mut layer = starts;
        let mut depth = 0usize;
        let mut done: Vec<State> = Vec::new();
        let mut closed: Vec<State> = Vec::new();
        loop {
            let mut next: Vec<State> = Vec::new();
            for s in &layer {
                if s.done() && !self.others.is_empty() {
                    let rooms: Vec<(usize, Rect)> =
                        s.leaves.iter().map(|l| (l.rooms[0], l.r)).collect();
                    if self.part_holds(&rooms) {
                        let mut d = s.clone();
                        d.cost += self.alone(&rooms);
                        done.push(d);
                    }
                } else if s.done() {
                    // A finished state counts only when its rooms hold by the exact walls.
                    let rooms: Vec<(usize, Rect)> =
                        s.leaves.iter().map(|l| (l.rooms[0], l.r)).collect();
                    if level_holds(self.prog, self.level, &rooms, &self.shapes)
                        && self.access_misses(&rooms) == 0
                        && self.musts_held(&rooms)
                        && self.entry_ok(&rooms)
                        && self.stair_ways(&rooms) != 0
                    {
                        let mut d = s.clone();
                        d.cost += self.w.penalties.gallery * self.second_light_misses(&rooms);
                        d.cost += self.worth(&rooms);
                        // An opening no gallery meets waits: it goes on only when none
                        // with a gallery is found (PR 3.16).
                        if !self.galleries_ok(&rooms) {
                            closed.push(d);
                            continue;
                        }
                        done.push(d);
                    }
                } else {
                    next.extend(self.children(s, budget, &mut seen));
                }
            }
            next.sort_by(order);
            next.dedup_by(|a, b| a.key == b.key);
            if !next.is_empty() {
                // The cheapest go on, not more than `alike` with the rooms in the same
                // groups (PR 3.16); the others wait in reserve.
                let mut ideas: BTreeMap<Vec<u64>, usize> = BTreeMap::new();
                let mut rest: Vec<State> = Vec::new();
                let mut go: Vec<State> = Vec::new();
                for s in next {
                    let mut groups: Vec<u64> = s.leaves.iter().map(Leaf::mask).collect();
                    groups.sort_unstable();
                    let n = ideas.entry(groups).or_default();
                    if go.len() < beam && *n < self.w.search.alike.max(1) {
                        *n += 1;
                        go.push(s);
                    } else {
                        rest.push(s);
                    }
                }
                let next = go;
                depth += 1;
                if reserve.len() <= depth {
                    reserve.resize_with(depth + 1, Vec::new);
                }
                // The reserve keeps its order: the cheapest first.
                let mut merged = std::mem::take(&mut reserve[depth]);
                merged.extend(rest);
                merged.sort_by(order);
                merged.dedup_by(|a, b| a.key == b.key);
                reserve[depth] = merged;
                layer = next;
                continue;
            }
            if done.len() >= want.max(1) || budget.0 == 0 {
                break;
            }
            // Dead ends everywhere: back to the deepest reserve.
            let Some(d) = (0..reserve.len()).rev().find(|&d| !reserve[d].is_empty()) else {
                break;
            };
            let take = beam.min(reserve[d].len());
            layer = reserve[d].drain(..take).collect();
            depth = d;
        }
        if done.is_empty() {
            done = closed;
        }
        done.sort_by(order);
        done.dedup_by(|a, b| a.key == b.key);
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_runs_out() {
        let mut b = Budget(2);
        assert!(b.take() && b.take() && !b.take());
    }

    fn room(kind: RoomKind, area: (f64, f64, f64), min_w: i64) -> crate::zoning::Room {
        let rules = sikkatu_model::program::plan_rules();
        crate::zoning::Room {
            id: sikkatu_model::SpcId::new(1),
            kind,
            name: format!("{kind:?}"),
            level: 0,
            target: area.1,
            min: area.0,
            max: area.2,
            min_w,
            added: false,
            open: false,
            wet: matches!(kind, RoomKind::Bathroom),
            public: kind == RoomKind::Hall,
            private: kind == RoomKind::Bedroom,
            circulation: rules.is_circulation(kind),
            daylight: false,
            entry: kind == RoomKind::Hall,
            corridor: kind == RoomKind::Hall,
            ensuite_of: None,
            grow: false,
            void_of: None,
            facade: None,
            sides: 0,
            sky: false,
        }
    }

    /// A hall and three rooms on one storey of 9 x 7 m: a bathroom that touches only a
    /// bedroom misses its door; the spines run the hall across the outline with the rooms
    /// in bands cut only across it.
    #[test]
    fn rooms_open_onto_a_spine() {
        let prog = Program {
            rooms: vec![
                room(RoomKind::Hall, (3.0, 8.0, 14.0), 1400),
                room(RoomKind::Bedroom, (8.0, 14.0, 25.0), 2500),
                room(RoomKind::Bedroom, (8.0, 14.0, 25.0), 2500),
                room(RoomKind::Bathroom, (3.0, 4.5, 8.0), 1500),
            ],
            links: Vec::new(),
            levels: 1,
            half: [100, 50],
            out: 100,
            zoned_by: "rules",
            yard_terrace: None,
            wing_terraces: Vec::new(),
        };
        let w = Weights::for_seed(1);
        let rules = sikkatu_model::program::plan_rules();
        let ctx = LevelCtx {
            prog: &prog,
            level: 0,
            fp: Rect::new(0, 0, 9000, 7000),
            notch: None,
            parts: false,
            alike: Vec::new(),
            others: Vec::new(),
            bar: None,
            terraces: Vec::new(),
            w: &w,
            rules,
            entry: Side::S,
            shapes: sikkatu_model::program::stair_shapes(3200),
            near: Near::default(),
            fair: vec![8.0, 20.0, 20.0, 6.0],
            seed: 1,
            pinned: None,
            within: Vec::new(),
            below: (Vec::new(), Vec::new()),
            steps: Steps::of(3200),
            ways: u32::MAX,
        };
        // The hall a strip along x in the middle, the rooms on both sides of it.
        let good = [
            (0, Rect::new(0, 3000, 9000, 4500)),
            (1, Rect::new(0, 0, 4500, 3000)),
            (2, Rect::new(4500, 0, 9000, 3000)),
            (3, Rect::new(0, 4500, 9000, 7000)),
        ];
        assert_eq!(ctx.access_misses(&good), 0);
        // The bathroom behind the second bedroom, away from the hall.
        let bad = [
            (0, Rect::new(0, 0, 1700, 7000)),
            (1, Rect::new(1700, 0, 9000, 3500)),
            (2, Rect::new(1700, 3500, 6500, 7000)),
            (3, Rect::new(6500, 3500, 9000, 7000)),
        ];
        assert_eq!(ctx.access_misses(&bad), 1);
        let spines = ctx.spine_starts();
        assert!(!spines.is_empty());
        for st in &spines {
            let hall = st.leaves.iter().find(|l| l.rooms == vec![0]).unwrap();
            let along_x = hall.r.x0 == 0 && hall.r.x1 == 9000;
            assert!(along_x || (hall.r.y0 == 0 && hall.r.y1 == 7000));
            for l in st.leaves.iter().filter(|l| l.rooms != vec![0]) {
                assert_eq!(l.across, Some(along_x));
            }
        }
    }

    /// Upstairs over a living room two storeys high (PR 3.15): the opening ends inside
    /// that room over `open_share` of it at least; the bound rooms (`must`, an ensuite and
    /// its bedroom) share a wall a door wide or the state is a dead end; a room away from
    /// the facade the user names costs more; the gallery meets a hall.
    #[test]
    fn the_storey_over_a_second_light() {
        let mut bath = room(RoomKind::Bathroom, (3.0, 4.5, 8.0), 1500);
        bath.ensuite_of = Some(1);
        bath.facade = Some(Side::S);
        let mut void = room(RoomKind::Other, (0.0, 30.0, 1e6), 0);
        void.void_of = Some(9);
        let prog = Program {
            rooms: vec![
                room(RoomKind::Hall, (3.0, 8.0, 14.0), 1400),
                room(RoomKind::Bedroom, (8.0, 14.0, 25.0), 2500),
                bath,
                void,
            ],
            links: vec![crate::zoning::Link {
                a: 0,
                b: 1,
                rel: AdjacencyRule::Must,
            }],
            levels: 2,
            half: [100, 50],
            out: 100,
            zoned_by: "rules",
            yard_terrace: None,
            wing_terraces: Vec::new(),
        };
        let w = Weights::for_seed(1);
        let rules = sikkatu_model::program::plan_rules();
        let living = Rect::new(4000, 0, 10000, 6000);
        let ctx = LevelCtx {
            prog: &prog,
            level: 1,
            fp: Rect::new(0, 0, 10000, 9000),
            notch: None,
            parts: false,
            alike: Vec::new(),
            others: Vec::new(),
            bar: None,
            terraces: Vec::new(),
            w: &w,
            rules,
            entry: Side::S,
            shapes: sikkatu_model::program::stair_shapes(3200),
            near: Near::default(),
            fair: vec![8.0, 20.0, 6.0, 30.0],
            seed: 1,
            pinned: None,
            within: vec![(3, living)],
            below: (Vec::new(), Vec::new()),
            steps: Steps::of(3200),
            ways: u32::MAX,
        };
        // The opening: inside the living room, at least half of it.
        assert_eq!(ctx.finish(3, &living), Some(0.0));
        assert_eq!(ctx.finish(3, &Rect::new(4000, 0, 10000, 3000)), Some(0.0));
        assert_eq!(ctx.finish(3, &Rect::new(4000, 0, 10000, 2900)), None);
        assert_eq!(ctx.finish(3, &Rect::new(3900, 0, 10000, 6000)), None);
        // The bathroom on the south, as the user wants its windows, or not.
        let south = ctx.finish(2, &Rect::new(0, 0, 2000, 2500)).unwrap();
        let north = ctx.finish(2, &Rect::new(0, 6500, 2000, 9000)).unwrap();
        assert!((north - south - w.penalties.facade).abs() < 1e-9);
        // The ensuite beside its bedroom; the hall bound to the bedroom beside it.
        let leaf = |r: Rect, i: usize| Leaf::free(r, vec![i]);
        let bed = leaf(Rect::new(0, 2500, 4000, 6000), 1);
        assert!(ctx.bound_beside(2, &Rect::new(0, 0, 4000, 2500), std::slice::from_ref(&bed)));
        assert!(!ctx.bound_beside(
            2,
            &Rect::new(6000, 6000, 10000, 9000),
            std::slice::from_ref(&bed)
        ));
        assert!(!ctx.bound_beside(0, &Rect::new(4000, 6000, 10000, 9000), &[bed]));
        assert_eq!(
            shared(
                &Rect::new(0, 0, 4000, 2500),
                &Rect::new(0, 2500, 4000, 6000)
            ),
            4000
        );
        assert_eq!(
            shared(
                &Rect::new(0, 0, 4000, 2500),
                &Rect::new(4000, 2500, 6000, 6000)
            ),
            0
        );
        // The gallery: the opening meets the hall a door wide.
        let rooms = [
            (0, Rect::new(4000, 6000, 10000, 9000)),
            (1, Rect::new(0, 2500, 4000, 9000)),
            (2, Rect::new(0, 0, 4000, 2500)),
            (3, living),
        ];
        assert!(ctx.galleries_ok(&rooms) && ctx.musts_held(&rooms));
        let mut far = rooms;
        far[0].1 = Rect::new(6000, 6000, 10000, 9000);
        assert!(!ctx.musts_held(&far));
        let apart = [
            (0, Rect::new(0, 6000, 4000, 9000)),
            (1, Rect::new(0, 2500, 4000, 6000)),
            (2, Rect::new(0, 0, 4000, 2500)),
            (3, Rect::new(4000, 0, 10000, 9000)),
        ];
        assert!(ctx.galleries_ok(&apart));
        let closed = [
            (0, Rect::new(0, 6000, 4000, 9000)),
            (1, Rect::new(0, 2500, 4000, 6000)),
            (2, Rect::new(0, 0, 4000, 2500)),
            (3, Rect::new(4000, 0, 10000, 6000)),
        ];
        assert!(!ctx.galleries_ok(&closed));
    }
    /// What a part still costs is known before it is cut (PR 3.16): two rooms cost the
    /// cheapest cut, or cannot be cut at all; a larger part costs what its place says; a
    /// finished room no door can reach is a dead end.
    #[test]
    fn a_part_that_cannot_be_cut_is_seen_at_once() {
        let mut bed = room(RoomKind::Bedroom, (8.0, 14.0, 25.0), 2500);
        bed.daylight = true;
        bed.facade = Some(Side::N);
        let prog = Program {
            rooms: vec![
                room(RoomKind::Hall, (3.0, 8.0, 14.0), 1400),
                bed.clone(),
                room(RoomKind::Bathroom, (3.0, 4.5, 8.0), 1500),
                bed,
            ],
            links: Vec::new(),
            levels: 1,
            half: [100, 50],
            out: 100,
            zoned_by: "rules",
            yard_terrace: None,
            wing_terraces: Vec::new(),
        };
        let w = Weights::for_seed(1);
        let ctx = LevelCtx {
            prog: &prog,
            level: 1,
            fp: Rect::new(0, 0, 9000, 9000),
            notch: None,
            parts: false,
            alike: Vec::new(),
            others: Vec::new(),
            bar: None,
            terraces: Vec::new(),
            w: &w,
            rules: sikkatu_model::program::plan_rules(),
            entry: Side::S,
            shapes: sikkatu_model::program::stair_shapes(3200),
            near: Near::default(),
            fair: vec![8.0, 20.0, 6.0, 20.0],
            seed: 1,
            pinned: None,
            within: Vec::new(),
            below: (Vec::new(), Vec::new()),
            steps: Steps::of(3200),
            ways: u32::MAX,
        };
        let mut seen = Seen::new();
        let mut rest =
            |r: Rect, rooms: &[usize]| ctx.rest(&Leaf::free(r, rooms.to_vec()), &mut seen);
        // A bedroom and a bathroom in 27 m2 at the north side: a price; the same price
        // from what was worked out before.
        let fits = rest(Rect::new(0, 5000, 6000, 9000), &[1, 2]);
        assert!(fits.is_finite() && fits < w.penalties.facade, "{fits}");
        assert_eq!(rest(Rect::new(0, 5000, 6000, 9000), &[1, 2]), fits);
        // At the south side the bedroom pays for its facade.
        assert!(rest(Rect::new(0, 0, 6000, 4000), &[1, 2]) >= w.penalties.facade);
        // Too small for both; too large for both.
        assert!(rest(Rect::new(0, 6000, 3000, 9000), &[1, 2]).is_infinite());
        assert!(rest(Rect::new(0, 0, 9000, 9000), &[1, 2]).is_infinite());
        // Three rooms: by the place alone. No outside wall for a bedroom: never.
        assert_eq!(
            rest(Rect::new(0, 0, 9000, 5000), &[0, 1, 2]),
            w.penalties.facade
        );
        assert_eq!(rest(Rect::new(0, 4000, 9000, 9000), &[0, 1, 2]), 0.0);
        assert!(rest(Rect::new(1000, 1000, 8000, 8000), &[0, 1, 3]).is_infinite());
        // The bathroom has no hall beside it any more, or still may have one.
        let part = |r: Rect, rooms: &[usize]| Leaf::free(r, rooms.to_vec());
        let bath = part(Rect::new(0, 0, 3000, 3000), &[2]);
        let beds = part(Rect::new(0, 3000, 9000, 9000), &[1, 3]);
        let hall = part(Rect::new(3000, 0, 9000, 3000), &[0]);
        assert!(ctx.enterable(&[bath.clone(), beds.clone(), hall]));
        let mixed = part(Rect::new(3000, 0, 9000, 3000), &[1]);
        let above = part(Rect::new(0, 3000, 9000, 9000), &[0, 3]);
        assert!(ctx.enterable(&[bath.clone(), above, mixed.clone()]));
        let high = part(Rect::new(3000, 3000, 9000, 9000), &[0]);
        let left = part(Rect::new(0, 3000, 3000, 9000), &[3]);
        assert!(!ctx.enterable(&[bath, left, mixed, high]));
    }
}
