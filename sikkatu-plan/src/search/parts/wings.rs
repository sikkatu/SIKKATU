// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lower storey of a U in three parts (PR 5.7): a middle one and one on each side of it. They
//! are the bar and the two wings; or a side is as deep as the wing and the bar together, and the
//! middle one is what is left of the bar between them.
//!
//! The rooms are shared between the three parts first, as between the two of an L; each part is cut
//! alone; then to every cut of the middle one the best cuts of the sides are put whose rooms have a
//! door to it.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::program::fair_targets;
use sikkatu_model::{AdjacencyRule, RoomKind};

use super::super::{shared, touch, Budget, Leaf, LevelCtx, State};
use super::{hall, rooms_of, Half};
use crate::build::level_holds;
use crate::wet;
use crate::zoning::Room;

/// One way to share the rooms of the storey: the middle part and the two on its sides.
struct Three {
    cost: f64,
    middle: Leaf,
    sides: [Leaf; 2],
}

impl LevelCtx<'_> {
    /// The finished cuts of the lower storey of a U, the cheapest first.
    pub fn in_wings(&mut self, budget: &mut Budget, want: usize) -> Vec<State> {
        let shares = self.shares_of_three();
        let per = (budget.0 / (3 * self.w.wings.shares.max(1) as u64)).max(1);
        let mut done: Vec<State> = Vec::new();
        for s in &shares {
            let around = std::slice::from_ref(&s.middle);
            let a = self.half(&s.sides[0], around, budget, per);
            if a.is_empty() {
                continue;
            }
            let b = self.half(&s.sides[1], around, budget, per);
            if b.is_empty() {
                continue;
            }
            let m = self.half(&s.middle, &s.sides, budget, per);
            if !m.is_empty() {
                self.join_three(s, &m, [&a, &b], &mut done);
            }
        }
        done.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.key.cmp(&b.key)));
        done.dedup_by(|a, b| a.key == b.key);
        done.truncate(2 * want.max(1));
        done
    }

    /// The three parts of the outline, every way: the middle one, then its sides.
    fn threes(&self) -> Vec<(Rect, [Rect; 2])> {
        let parts = self
            .notch
            .and_then(|n| crate::wings::parts_of(&self.fp, &n));
        let Some((bar, [a, b])) = parts else {
            return Vec::new();
        };
        // The bar without what is behind the wing `w`, and the wing with it.
        let along_x = bar.x0 == self.fp.x0 && bar.x1 == self.fp.x1;
        let deep = |w: &Rect, bar: &Rect| -> (Rect, Rect) {
            let whole = Rect::new(
                if along_x { w.x0 } else { w.x0.min(bar.x0) },
                if along_x { w.y0.min(bar.y0) } else { w.y0 },
                if along_x { w.x1 } else { w.x1.max(bar.x1) },
                if along_x { w.y1.max(bar.y1) } else { w.y1 },
            );
            let left = if along_x {
                if w.x0 == bar.x0 {
                    Rect::new(w.x1, bar.y0, bar.x1, bar.y1)
                } else {
                    Rect::new(bar.x0, bar.y0, w.x0, bar.y1)
                }
            } else if w.y0 == bar.y0 {
                Rect::new(bar.x0, w.y1, bar.x1, bar.y1)
            } else {
                Rect::new(bar.x0, bar.y0, bar.x1, w.y0)
            };
            (left, whole)
        };
        let (no_a, whole_a) = deep(&a, &bar);
        let (no_b, whole_b) = deep(&b, &bar);
        let (none, _) = deep(&b, &no_a);
        vec![
            (bar, [a, b]),
            (no_a, [whole_a, b]),
            (no_b, [a, whole_b]),
            (none, [whole_a, whole_b]),
        ]
    }

    /// The ways to share the rooms between the three parts that promise most.
    fn shares_of_three(&self) -> Vec<Three> {
        let rs = &self.prog.rooms;
        let on = self.prog.cut_on_level(self.level);
        let m = on.len();
        if !(3..=16).contains(&m) {
            return Vec::new();
        }
        // The least and the largest floors, the walls round the rooms and the widest of their
        // least widths, over every set of rooms.
        let round = |r: &Room| 4.1 * (r.target * 1e6).sqrt();
        let sets = 1usize << m;
        let mut of: Vec<(f64, f64, f64, i64)> = vec![(0.0, 0.0, 0.0, 0); sets];
        for s in 1..sets {
            let r = &rs[on[s.trailing_zeros() as usize]];
            let rest = of[s & (s - 1)];
            of[s] = (
                rest.0 + r.min,
                rest.1 + r.max,
                rest.2 + round(r),
                rest.3.max(r.min_w),
            );
        }
        let ti = 2.0 * self.hi() as f64;
        let floor = |r: &Rect, s: usize| -> Option<f64> {
            let (least, most, walls, widest) = of[s];
            let (w, d) = self.net(r, false);
            let inner = ((walls - 2.0 * (w + d) as f64) / 2.0).max(0.0);
            let floor = ((w * d) as f64 - ti * inner) / 1e6;
            let holds = w.min(d) >= widest && (w * d) as f64 / 1e6 >= least && floor <= most * 1.05;
            holds.then_some(floor)
        };
        let bit = |i: usize| on.iter().position(|&j| j == i).map(|k| 1usize << k);
        // An ensuite bathroom and what the brief binds stay in one part, or meet across a line
        // to the middle one; of rooms alike the first ones go to the first side.
        let tied: Vec<(usize, usize)> = on
            .iter()
            .filter_map(|&i| Some((bit(i)?, bit(rs[i].ensuite_of?)?)))
            .collect();
        let bound: Vec<(usize, usize)> = (self.prog.links.iter())
            .filter(|l| l.rel == AdjacencyRule::Must)
            .filter_map(|l| Some((bit(l.a)?, bit(l.b)?)))
            .collect();
        let order: Vec<(usize, usize)> = (0..m)
            .filter_map(|b| {
                let twin = |&a: &usize| self.alike[on[a]] == self.alike[on[b]];
                Some((1 << (0..b).rev().find(twin)?, 1 << b))
            })
            .collect();
        let mask = |f: &dyn Fn(&Room) -> bool| -> usize {
            (0..m).filter(|k| f(&rs[on[*k]])).map(|k| 1 << k).sum()
        };
        let stair = mask(&|r| r.kind == RoomKind::Stair);
        let through = mask(&|r| self.rules.is_transit(r.kind) && !r.open);
        let pick = |s: usize| -> Vec<usize> {
            (0..m)
                .filter(|k| s & (1 << k) != 0)
                .map(|k| on[k])
                .collect()
        };
        let threes = self.threes();
        let door = 2 * sikkatu_model::catalog::opening_rules().node_clear_mm + 700;
        // What the wishes on neighbours cost when their rooms part.
        let p = &self.w.penalties;
        let wishes: Vec<(usize, usize, AdjacencyRule)> = (self.prog.links.iter())
            .filter_map(|l| Some((bit(l.a)?, bit(l.b)?, l.rel)))
            .collect();
        let parted = |a: usize, b: usize| -> f64 {
            let part = |x: usize| u8::from(b & x != 0) * 2 + u8::from(a & x != 0);
            let one = |&(x, y, rel): &(usize, usize, AdjacencyRule)| {
                let (x, y) = (part(x), part(y));
                let far = if x != 0 && y != 0 { 2.0 } else { 1.0 };
                match rel {
                    AdjacencyRule::Must if x != y => p.must_cut,
                    AdjacencyRule::Prefer if x != y => p.prefer_cut * far,
                    AdjacencyRule::Avoid if x == y => p.avoid_kept,
                    _ => 0.0,
                }
            };
            wishes.iter().map(one).sum()
        };
        let mut picks: Vec<(f64, usize, usize, usize)> = Vec::new();
        for (at, (middle, sides)) in threes.iter().enumerate() {
            // What a side may hold: its rooms fill it, and those no room of its own leads to
            // stand along the line to the middle.
            let held: Vec<Vec<(usize, f64)>> = sides
                .iter()
                .map(|r| {
                    let line = touch(r, middle).map_or(0, |t| t.3 - t.2);
                    let fits = |s: &usize| {
                        let s = *s;
                        let cut = |&(a, b): &(usize, usize)| (s & a == 0) != (s & b == 0);
                        let led = s & through != 0;
                        let alone = (s.count_ones() as i64) * door <= line;
                        let home = match self.pinned {
                            Some((_, place)) if s & stair != 0 => r.contains_rect(&place),
                            Some((_, place)) => r.overlap(&place) == 0,
                            None => true,
                        };
                        home && !tied.iter().any(cut) && (led || alone)
                    };
                    let sets = (1..sets - 1).filter(fits);
                    let sets = sets.filter_map(|s| Some((s, floor(r, s)?)));
                    sets.map(|(s, m2)| (s, self.part_cost(&pick(s), m2, true)))
                        .collect()
                })
                .collect();
            let astray = |c: usize| {
                let place = self.pinned.map(|(_, q)| q);
                stair & c != 0 && place.is_some_and(|q| !middle.contains_rect(&q))
            };
            // What the middle one costs with each set of rooms, once.
            let mut of_middle: Vec<Option<Option<f64>>> = vec![None; sets];
            for &(a, ca) in &held[0] {
                for &(b, cb) in &held[1] {
                    let c = (sets - 1) & !(a | b);
                    if a & b != 0 || c & through == 0 || astray(c) {
                        continue;
                    }
                    let apart = |&(x, y): &(usize, usize)| {
                        (a & x != 0 && b & y != 0) || (a & y != 0 && b & x != 0)
                    };
                    let part = |x: usize| u8::from(b & x != 0) * 2 + u8::from(c & x != 0);
                    if bound.iter().any(apart) || order.iter().any(|&(x, y)| part(y) < part(x)) {
                        continue;
                    }
                    let own = of_middle[c].get_or_insert_with(|| {
                        floor(middle, c).map(|m2| self.part_cost(&pick(c), m2, false))
                    });
                    if let Some(cc) = own {
                        picks.push((ca + cb + *cc + parted(a, b), at, a, b));
                    }
                }
            }
        }
        picks.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then((a.1, a.2, a.3).cmp(&(b.1, b.2, b.3)))
        });
        // The best of every way to part the outline first, then the rest.
        let n = self.w.wings.shares.max(1);
        let mut taken: Vec<(f64, usize, usize, usize)> = Vec::new();
        for at in 0..threes.len() {
            let own = picks.iter().filter(|p| p.1 == at);
            taken.extend(own.take(n / (2 * threes.len())).copied());
        }
        for p in &picks {
            if taken.len() >= n {
                break;
            }
            if !taken.iter().any(|t| (t.1, t.2, t.3) == (p.1, p.2, p.3)) {
                taken.push(*p);
            }
        }
        taken.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then((a.1, a.2, a.3).cmp(&(b.1, b.2, b.3)))
        });
        let share = |(cost, at, a, b): (f64, usize, usize, usize)| {
            let (middle, sides) = &threes[at];
            Three {
                cost,
                middle: Leaf::free(*middle, pick((sets - 1) & !(a | b))),
                sides: [Leaf::free(sides[0], pick(a)), Leaf::free(sides[1], pick(b))],
            }
        };
        taken.into_iter().map(share).collect()
    }

    /// What the rooms `g` cost in one of the three parts, wherever in it they come to stand: how far
    /// from their shares they fill its floor of `m2`, the day beside the night, a bedroom without a
    /// bathroom, two halls; in a `side`, a wing, a wet room too: a riser goes up through the bar and
    /// not through a terrace.
    fn part_cost(&self, g: &[usize], m2: f64, side: bool) -> f64 {
        let rs = &self.prog.rooms;
        let p = &self.w.parts;
        let count = |f: &dyn Fn(&Room) -> bool| g.iter().filter(|&&i| f(&rs[i])).count();
        let sum = |f: &dyn Fn(&Room) -> bool| -> f64 {
            g.iter()
                .filter(|&&i| f(&rs[i]))
                .map(|&i| rs[i].target)
                .sum()
        };
        let bands: Vec<(f64, f64, f64)> = g.iter().map(|&i| self.prog.band(i)).collect();
        let mut cost = 0.0;
        for (&i, v) in g.iter().zip(fair_targets(&bands, m2)) {
            let fair = self.fair[i].max(rs[i].min).min(rs[i].max);
            cost += (v - fair).abs() / fair;
        }
        let day = sum(&|r| r.public && !r.entry && !r.open);
        let night = sum(&|r| r.private);
        cost += p.day_night * day.min(night) / (day + night).max(1.0);
        let bath = |r: &Room| wet::closet(r.kind) && r.ensuite_of.is_none();
        let baths = self.prog.on_level(self.level);
        let baths = baths.iter().any(|&i| bath(&rs[i]));
        if baths && count(&|r| r.kind == RoomKind::Bedroom) > 0 && count(&bath) == 0 {
            cost += p.no_bath / 2.0;
        }
        if count(&|r| hall(r.kind)) > 1 {
            cost += p.two_halls;
        }
        if side {
            cost += self.w.wings.wet_wing * count(&|r| wet::heavy(r.kind)) as f64;
        }
        cost
    }

    /// Whether every room of a side part has its door: from a room one passes through of its own
    /// part or of the middle one, an ensuite bathroom from its bedroom.
    fn served(&self, side: &[(usize, Rect)], middle: &[(usize, Rect)]) -> bool {
        let rs = &self.prog.rooms;
        let hub = |i: usize| self.rules.is_transit(rs[i].kind) && !rs[i].open;
        let led = |i: usize, r: &Rect| {
            let all = side.iter().chain(middle);
            all.filter(|(j, _)| *j != i && hub(*j))
                .any(|(j, q)| shared(r, q) >= self.way(i, *j))
        };
        side.iter().all(|&(i, r)| {
            let from = |j: usize| match rs[i].ensuite_of {
                Some(b) => b == j,
                None => self.rules.enters_from(rs[j].kind, rs[i].kind),
            };
            rs[i].open
                || (rs[i].ensuite_of.is_none() && led(i, &r))
                || side
                    .iter()
                    .chain(middle)
                    .any(|&(j, q)| j != i && from(j) && shared(&r, &q) >= self.way(i, j))
        })
    }

    /// Puts the cuts of the three parts together: to each cut of the middle one the best of each
    /// side, the cheapest looked at whole.
    fn join_three(&self, s: &Three, m: &[Half], sides: [&[Half]; 2], done: &mut Vec<State>) {
        let rs = &self.prog.rooms;
        let p = &self.w.parts;
        let through = |l: &Leaf| l.rooms.iter().any(|&i| self.rules.is_transit(rs[i].kind));
        let lines = s.sides.iter().map(|l| touch(&l.r, &s.middle.r));
        let lines: Vec<(bool, i64, i64, i64)> = lines.flatten().collect();
        if lines.len() != 2 {
            return;
        }
        let rooms: [Vec<Vec<(usize, Rect)>>; 2] =
            sides.map(|v| v.iter().map(|h| rooms_of(&h.state.leaves)).collect());
        let mut all: Vec<(f64, usize, usize, usize, f64)> = Vec::new();
        for (k, x) in m.iter().enumerate() {
            let own = rooms_of(&x.state.leaves);
            let mut best: Vec<Vec<(f64, usize, f64)>> = Vec::new();
            for side in 0..2 {
                let mut fit: Vec<(f64, usize, f64)> = Vec::new();
                for (i, h) in sides[side].iter().enumerate() {
                    let meet =
                        !through(&s.sides[side]) || self.doors_meet(&x.doors[side], &h.doors[0]);
                    if meet && self.served(&rooms[side][i], &own) {
                        let aside = self.not_in_line(&x.state.leaves, &h.state.leaves, lines[side]);
                        fit.push((h.state.cost + aside, i, aside));
                    }
                }
                fit.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                fit.truncate(self.w.wings.each);
                best.push(fit);
            }
            for &(ca, i, aa) in &best[0] {
                for &(cb, j, ab) in &best[1] {
                    all.push((x.state.cost + ca + cb, k, i, j, aa + ab));
                }
            }
        }
        type Trio = (f64, usize, usize, usize, f64);
        let first = |p: &Trio, q: &Trio| {
            p.0.total_cmp(&q.0)
                .then((p.1, p.2, p.3).cmp(&(q.1, q.2, q.3)))
        };
        all.sort_by(first);
        all.truncate(p.pairs_looked.max(p.pairs));
        let leaves = |k: usize, i: usize, j: usize| -> Vec<Leaf> {
            let of = [&m[k], &sides[0][i], &sides[1][j]];
            of.iter().flat_map(|h| h.state.leaves.clone()).collect()
        };
        for (cost, k, i, j, _) in &mut all {
            let rooms = rooms_of(&leaves(*k, *i, *j));
            let alone = m[*k].alone + sides[0][*i].alone + sides[1][*j].alone;
            *cost += self.pipes(&rooms) + self.twins(&rooms) - alone;
        }
        all.sort_by(first);
        for &(_, k, i, j, aside) in all.iter().take(p.pairs) {
            let leaves = leaves(k, i, j);
            let rooms = rooms_of(&leaves);
            if self.access_misses(&rooms) != 0
                || !self.musts_held(&rooms)
                || !self.entry_ok(&rooms)
                || !level_holds(self.prog, self.level, &rooms, &self.shapes)
                || self.stair_ways(&rooms) == 0
            {
                continue;
            }
            let own = |h: &Half| h.state.cost - h.alone;
            let cost = s.cost
                + own(&m[k])
                + own(&sides[0][i])
                + own(&sides[1][j])
                + self.worth(&rooms)
                + self.idle(&rooms)
                + aside;
            done.push(State {
                key: Self::key(&leaves),
                leaves,
                cost,
                rest: 0.0,
            });
        }
    }

    /// The upper storey of a U: every terrace has a room beside it one goes out of, a bedroom, a
    /// hall or a bathroom, with a wall long enough for the door.
    pub(super) fn no_way_out(&self, rooms: &[(usize, Rect)]) -> f64 {
        let rs = &self.prog.rooms;
        let door = sikkatu_model::catalog::opening_rules();
        let long = door.by_key("garden").width_mm + 2 * door.node_clear_mm;
        let goes = |i: usize| {
            matches!(
                rs[i].kind,
                RoomKind::Bedroom
                    | RoomKind::Bathroom
                    | RoomKind::Hall
                    | RoomKind::Corridor
                    | RoomKind::Living
            )
        };
        let none = |t: &&Rect| !rooms.iter().any(|(i, r)| goes(*i) && shared(r, t) >= long);
        self.w.wings.no_way_out * self.terraces.iter().filter(none).count() as f64
    }
}
