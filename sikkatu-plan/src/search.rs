// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 3 of the candidates: the cuts. The outline of a storey is cut by a vertical or a
//! horizontal line into two parts and the rooms into two groups, the line placed where
//! the fair shares of the groups put it (the floor shared by water filling), rounded to
//! the lattice and held where both parts can still take their rooms; then each part
//! again, until every part holds one room. A beam search keeps the `beam` cheapest
//! states at each depth; the cost of a state adds up the distance of its finished rooms
//! from their share, their shape, their place against the entrance and the wishes the
//! cuts have broken. A finished room that breaks its area, its width or (the stair) the
//! stair it must hold is dropped at once by a first guess of its walls; a finished
//! storey counts only when every room holds by the exact walls, and a storey with no
//! room of the entrance on the side of the entrance costs more.
//!
//! On a storey that follows another, the room of the stair is pinned to its rectangle
//! below: a cut never crosses it, may run along its edge, and cuts it out exactly.
//! When a whole beam runs into dead ends, the search goes back to the states it did not
//! keep. The budget counts the states the search builds, not the time, so the result
//! does not depend on the speed of the machine. Every number is a whole millimetre or an
//! `f64` sum in a fixed order; ties go by the key of the state.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::program::{fair_targets, PlanRules, StairShapes};
use sikkatu_model::{AdjacencyRule, RoomKind, Side};

use crate::build::level_holds;
use crate::rng::{fnv, SplitMix64};
use crate::weights::Weights;
use crate::zoning::Program;

/// A part of the outline and the rooms it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaf {
    pub r: Rect,
    pub rooms: Vec<usize>,
}

/// A state of the search.
#[derive(Clone, Debug)]
pub struct State {
    pub leaves: Vec<Leaf>,
    pub cost: f64,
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
    pub w: &'a Weights,
    pub rules: &'a PlanRules,
    pub entry: Side,
    pub shapes: StairShapes,
    /// Wet rooms of the storeys above and below that are placed already.
    pub stack_wet: Vec<Rect>,
    /// The fair share of each room of this storey, net m², by the first guess of the
    /// floor its rooms get (indexed by room; other storeys hold zero).
    pub fair: Vec<f64>,
    pub seed: u64,
    /// The room of the stair of this storey and the rectangle it has below: every cut
    /// keeps it whole and it ends in exactly that rectangle.
    pub pinned: Option<(usize, Rect)>,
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
        self.rules.wall_external_mm / 2
    }

    fn hi(&self) -> i64 {
        self.rules.wall_internal_mm / 2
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
        [
            side(r.x0 == self.fp.x0),
            side(r.x1 == self.fp.x1),
            side(r.y0 == self.fp.y0),
            side(r.y1 == self.fp.y1),
        ]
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
        match self.entry {
            Side::S => r.y0 == self.fp.y0,
            Side::N => r.y1 == self.fp.y1,
            Side::W => r.x0 == self.fp.x0,
            Side::E => r.x1 == self.fp.x1,
        }
    }

    /// On the ground storey the entrance must lead into a room one passes through (a
    /// hall, a corridor, the living or the dining room) on the side of the entrance.
    pub fn entry_ok(&self, rooms: &[(usize, Rect)]) -> bool {
        self.level != 0
            || rooms.iter().any(|&(i, r)| {
                matches!(
                    self.prog.rooms[i].kind,
                    RoomKind::Hall | RoomKind::Corridor | RoomKind::Living | RoomKind::Dining
                ) && self.at_entry(&r)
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
        let (w, d) = self.net(r, room.open);
        if w <= 0 || d <= 0 {
            return None;
        }
        let area = (w * d) as f64 / 1e6;
        if area < room.min - 1e-9 || area > room.max + 1e-9 || w.min(d) < room.min_w {
            return None;
        }
        if room.kind == RoomKind::Stair && !self.shapes.fits(w, d) {
            return None;
        }
        let p = &self.w.penalties;
        let fair = self.fair[i].max(room.min).min(room.max);
        let mut cost = (area - fair).abs() / fair;
        let ratio = w.max(d) as f64 / w.min(d) as f64;
        if !matches!(room.kind, RoomKind::Corridor | RoomKind::Stair)
            && ratio > self.rules.room_aspect_ok
        {
            cost += p.aspect * (ratio - self.rules.room_aspect_ok);
        }
        if self.level == 0 {
            let far = self.from_entry(r);
            if room.public && !room.entry && far > 0.5 {
                cost += p.zone * (far - 0.5) * 2.0;
            }
            if room.private && far < 0.5 {
                cost += p.zone * (0.5 - far) * 2.0;
            }
        }
        if room.wet && !self.stack_wet.is_empty() {
            let over: i128 = self.stack_wet.iter().map(|q| q.overlap(r)).sum();
            let share = over as f64 / r.area() as f64;
            cost += p.zone * 0.5 * (1.0 - share.min(1.0));
        }
        Some(cost)
    }

    fn key(leaves: &[Leaf]) -> u64 {
        let mut items: Vec<(Rect, Vec<usize>)> =
            leaves.iter().map(|l| (l.r, l.rooms.clone())).collect();
        items.sort();
        fnv(items.iter().flat_map(|(r, rooms)| {
            [r.x0 as u64, r.y0 as u64, r.x1 as u64, r.y1 as u64, u64::MAX]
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
        Some(State { leaves, cost, key })
    }

    /// The groups to try for the rooms of a part: every split for a few rooms, else the
    /// cuts of a few orders (by zone, by area, wet first, and one of the seed).
    fn groups(&self, rooms: &[usize]) -> Vec<Vec<usize>> {
        let m = rooms.len();
        let mut out: Vec<Vec<usize>> = Vec::new();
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

    /// The children of `s`: its largest unfinished part cut every way that works.
    fn children(&self, s: &State, budget: &mut Budget) -> Vec<State> {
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
        let rs = &self.prog.rooms;
        let lat = self.rules.lattice_mm;
        let ti = self.rules.wall_internal_mm;
        let mut out = Vec::new();
        for a in self.groups(&leaf.rooms) {
            let b: Vec<usize> = leaf
                .rooms
                .iter()
                .copied()
                .filter(|i| !a.contains(i))
                .collect();
            let sum = |g: &[usize], f: fn(&crate::zoning::Room) -> f64| -> f64 {
                g.iter().map(|&i| f(&rs[i])).sum()
            };
            let widest = |g: &[usize]| g.iter().map(|&i| rs[i].min_w).max().unwrap_or(0);
            let any_open = |g: &[usize]| g.iter().all(|&i| rs[i].open);
            for vertical in [true, false] {
                if !budget.take() {
                    return out;
                }
                let r = leaf.r;
                let (p0, p1, across) = if vertical {
                    (r.x0, r.x1, r.height())
                } else {
                    (r.y0, r.y1, r.width())
                };
                let h = self.halves(&r, any_open(&leaf.rooms));
                let (h0, h1, c0, c1) = if vertical {
                    (h[0], h[1], h[2], h[3])
                } else {
                    (h[2], h[3], h[0], h[1])
                };
                let across_net = across - c0 - c1;
                if across_net < widest(&a).max(widest(&b)) {
                    continue;
                }
                let net = (p1 - p0) - h0 - h1 - ti;
                if net <= 0 {
                    continue;
                }
                let span = |g: &[usize], hi: bool| -> i64 {
                    let area = sum(g, if hi { |r| r.max } else { |r| r.min }) * 1e6;
                    // Partitions inside the group take room too: all of them at most,
                    // half of them at least.
                    let n = g.len() as i64 - 1;
                    let walls = if hi { (n + 1) * ti } else { n * ti / 2 };
                    (area / across_net as f64) as i64 + walls
                };
                let (lo_a, hi_a) = (widest(&a).max(span(&a, false)), span(&a, true));
                let (lo_b, hi_b) = (widest(&b).max(span(&b, false)), span(&b, true));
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
                let up =
                    |v: i64| v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 };
                let down = |v: i64| v.div_euclid(lat) * lat;
                let mut lo = up((base + lo_a).max(p1 - h1 - ti / 2 - hi_b));
                let mut hi = down((base + hi_a).min(p1 - h1 - ti / 2 - lo_b));
                // Where to cut: in proportion; with the stair of the storey below in the
                // part, also flush with its edge, so the stair can be cut out later.
                let mut positions: Vec<i64> = Vec::new();
                let mut free = true;
                if let Some((si, sr)) = self.pinned {
                    if leaf.rooms.contains(&si) {
                        let (s0, s1) = if vertical {
                            (sr.x0, sr.x1)
                        } else {
                            (sr.y0, sr.y1)
                        };
                        let in_a = a.contains(&si);
                        let edge = if in_a { s1 } else { s0 };
                        if in_a {
                            lo = lo.max(s1);
                        } else {
                            hi = hi.min(s0);
                        }
                        let alone = if in_a { a.len() == 1 } else { b.len() == 1 };
                        positions.push(edge);
                        free = !alone;
                    }
                }
                if free && lo <= hi {
                    positions.push((down(want + lat / 2)).max(lo).min(hi));
                }
                positions.sort_unstable();
                positions.dedup();
                for pos in positions {
                    if pos <= p0 || pos >= p1 {
                        continue;
                    }
                    let (ra, rb) = if vertical {
                        (
                            Rect::new(r.x0, r.y0, pos, r.y1),
                            Rect::new(pos, r.y0, r.x1, r.y1),
                        )
                    } else {
                        (
                            Rect::new(r.x0, r.y0, r.x1, pos),
                            Rect::new(r.x0, pos, r.x1, r.y1),
                        )
                    };
                    let mut cost = s.cost;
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
                    let p = &self.w.penalties;
                    for l in &self.prog.links {
                        let split = (a.contains(&l.a) && b.contains(&l.b))
                            || (a.contains(&l.b) && b.contains(&l.a));
                        let kept = (a.contains(&l.a) && a.contains(&l.b))
                            || (b.contains(&l.a) && b.contains(&l.b));
                        match l.rel {
                            AdjacencyRule::Must if split => cost += p.must_cut,
                            AdjacencyRule::Prefer if split => cost += p.prefer_cut,
                            AdjacencyRule::Avoid if kept => cost += p.avoid_kept,
                            _ => {}
                        }
                    }
                    let mut leaves = s.leaves.clone();
                    leaves[li] = Leaf {
                        r: ra,
                        rooms: a.clone(),
                    };
                    leaves.push(Leaf {
                        r: rb,
                        rooms: b.clone(),
                    });
                    let key = Self::key(&leaves);
                    out.push(State { leaves, cost, key });
                }
            }
        }
        out
    }

    /// The beam search from `starts`: the finished states whose rooms hold by the exact
    /// walls, cheapest first. The states a
    /// depth did not keep wait in reserve: when a whole beam runs into dead ends before
    /// any state is finished, the next cheapest states of the deepest depth with a
    /// reserve go on instead, while the budget lasts.
    pub fn search(&self, starts: Vec<State>, budget: &mut Budget) -> Vec<State> {
        let beam = self.w.search.beam.max(1);
        let order = |a: &State, b: &State| a.cost.total_cmp(&b.cost).then(a.key.cmp(&b.key));
        let mut reserve: Vec<Vec<State>> = Vec::new();
        let mut layer = starts;
        let mut depth = 0usize;
        let mut done: Vec<State> = Vec::new();
        loop {
            let mut next: Vec<State> = Vec::new();
            for s in &layer {
                if s.done() {
                    // A finished state counts only when its rooms hold by the exact walls.
                    let rooms: Vec<(usize, Rect)> =
                        s.leaves.iter().map(|l| (l.rooms[0], l.r)).collect();
                    if level_holds(self.prog, self.level, &rooms, &self.shapes) {
                        let mut d = s.clone();
                        if !self.entry_ok(&rooms) {
                            d.cost += self.w.penalties.entry;
                        }
                        done.push(d);
                    }
                } else {
                    next.extend(self.children(s, budget));
                }
            }
            next.sort_by(order);
            next.dedup_by(|a, b| a.key == b.key);
            if !next.is_empty() {
                let rest = if next.len() > beam {
                    next.split_off(beam)
                } else {
                    Vec::new()
                };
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
            if !done.is_empty() || budget.0 == 0 {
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
}
