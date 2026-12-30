// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the columns where they stand (PR 5.3).
//!
//! They stand in the foundation, on the bars along its bottom, and go up to the roof in one
//! piece: a bar that is not lapped cannot be lapped wrong, and most houses are no higher than a
//! bar of the shop is long. The feet of the four bars in the corners are turned one after
//! another round the column: the cage stands by itself. Under the roof they are straight, among
//! the bars of the beams that turn down there. A higher column has its laps in the middle of a
//! storey, where it bends the least, in every second bar higher than in the others; the end of
//! the lower bar is bent aside there, so that both of them sit in the corner of the stirrups.
//! Two bars side by side take the way of the bars of a beam: no lap goes into one. Where a deep
//! beam leaves a storey too low for two places all the bars are lapped in one, for longer; where
//! it leaves too little for that too, bars that come whole from the shop stay whole.

use sikkatu_model::rebar::Role;
use sikkatu_model::ColId;

use crate::column::{Foot, Held, Judge, Post};
use crate::practice::practice;
use crate::rod::{length, longer, plus, times, way, P3};
use crate::space::Body;
use crate::yard::{stations, Lay, Stirrups, Yard};

/// A column where it stands.
pub struct Stand<'s, 'a> {
    pub id: &'a ColId,
    pub post: &'s Post<'a>,
    pub held: &'s Held,
    /// Its middle on the plan, and from where to where it is high.
    pub at: [f64; 2],
    pub z: [f64; 2],
    /// From where to where each of its storeys has no beam at all, however deep, mm.
    pub clear: Vec<[f64; 2]>,
    /// How high the bars along the bottom of its foundation are, mm.
    pub floor: f64,
}

/// A bar of a column on the plan.
#[derive(Clone, Copy, Debug)]
struct Upright {
    at: [f64; 2],
    /// Which way the ends of a bar in a corner turn: along a side, to the next corner.
    turns: Option<P3>,
    /// To the middle of the column.
    inward: P3,
    /// Every second one round the column.
    second: bool,
}

/// The heights the bars begin and end at, how far their feet go sideways at the least, and how
/// much longer the two ends may be.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tips {
    z: [f64; 2],
    leg: f64,
    room: [f64; 2],
    /// Every second bar stands a thickness higher.
    past: bool,
}

/// Where the bars of a high column are lapped.
struct Splice {
    /// The storeys, and the heights the laps of the first bars and of the second begin at.
    storeys: Vec<usize>,
    from: Vec<[f64; 2]>,
    laps: Vec<f64>,
}

impl Stand<'_, '_> {
    fn uprights(&self, judge: &Judge) -> Vec<Upright> {
        let k = self.held.cage.side - 1;
        let edge = judge.edge(self.held.cage.d);
        let half = self.post.sides.map(|s| s / 2.0 - edge);
        let [x, y] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let back = |v: P3| times(v, -1.0);
        // Round the column: from each corner along a side to the next.
        let sides = [(x, y), (y, back(x)), (back(x), back(y)), (back(y), x)];
        let mut out = Vec::new();
        for (n, (along, inward)) in sides.into_iter().enumerate() {
            for i in 0..k {
                let [u, v] = [along, inward].map(|w| (w[0] * half[0] + w[1] * half[1]).abs());
                let far = -u + 2.0 * u * f64::from(i) / f64::from(k);
                let at = plus(times(along, far), times(inward, -v));
                let corner = i == 0;
                out.push(Upright {
                    at: [self.at[0] + at[0], self.at[1] + at[1]],
                    turns: corner.then_some(along),
                    inward: match corner {
                        true => way([0.0; 3], plus(along, inward)),
                        false => inward,
                    },
                    second: (n as u32 * k + i) % 2 == 1,
                });
            }
        }
        out
    }

    fn thick(&self) -> f64 {
        practice().spacer_mm.ribs * self.held.cage.d as f64
    }

    fn tips(&self, judge: &Judge) -> Tips {
        let c = self.held.cage;
        let (leg, past) = match judge.foot(self.post, c) {
            Some(Foot::Turned { leg, past }) => (leg, past),
            _ => ([0.0; 2], false),
        };
        Tips {
            z: [self.floor + self.thick() / 2.0, self.z[1] - judge.top(c.d)],
            leg: leg[0],
            room: [leg[1] - leg[0], judge.head(self.post, c).unwrap_or(0.0)],
            past,
        }
    }

    /// Where the bars are lapped: none of a column that is not too high for whole ones.
    fn splice(&self, judge: &Judge, t: &Tips, stock: f64) -> Option<Splice> {
        let own = &practice().bars;
        let long = |a: f64, b: f64| b - a;
        let whole = t.z[1] - t.z[0] + t.leg;
        let high = |z: f64, from: f64| z - from.max(self.z[0]);
        let sold = whole <= stock;
        if sold && high(t.z[1], t.z[0]) <= own.column_mm {
            return None;
        }
        let d = self.held.cage.d as f64;
        let rules = judge.norms.details();
        let up = |v: f64| (v / own.round_mm - 1e-6).ceil() * own.round_mm;
        let whole = judge.whole_length(d, self.post.concrete);
        let laps = [false, true].map(|all| up(rules.lapped(d, whole, all)));
        let apart = up(rules.lap.zone * laps[0]);
        // In the middle of a storey, both laps between its first stirrup and the beams over it,
        // or one of all the bars where there is no room for two; there may be none for that.
        let places: Vec<([f64; 2], f64, bool)> = self
            .clear
            .iter()
            .map(|[low, high]| {
                let low = low + own.first_mm;
                let two = laps[0] + apart <= high - low || laps[1] > high - low;
                let (lap, apart) = if two {
                    (laps[0], apart)
                } else {
                    (laps[1], 0.0)
                };
                let from = (low - own.first_mm + high - lap - apart) / 2.0;
                let from = from.max(low).min(high - lap - apart);
                ([from, from + apart], lap, lap + apart <= high - low)
            })
            .collect();
        let one = |i: &&usize| {
            let [a, b] = places[**i].0;
            a == b
        };
        // Where there is room, as few laps as there may be, and pieces as alike as there may be.
        let mut best: Option<([usize; 3], f64, Vec<usize>)> = None;
        for set in 1u32..1 << places.len().min(16) {
            let storeys: Vec<usize> = (0..places.len()).filter(|i| set >> i & 1 == 1).collect();
            let mut longest = 0.0f64;
            let mut fits = true;
            for k in [0usize, 1] {
                let mut from = t.z[0] - t.leg;
                for (at, lap, _) in storeys.iter().map(|s| &places[*s]) {
                    let to = at[k] + lap;
                    longest = longest.max(long(from, to));
                    fits &= long(from, to) <= stock && high(to, from) <= own.column_mm;
                    from = at[k];
                }
                longest = longest.max(long(from, t.z[1]));
                fits &= long(from, t.z[1]) <= stock && high(t.z[1], from) <= own.column_mm;
            }
            let tight = storeys.iter().filter(|i| !places[**i].2).count();
            let count = [tight, storeys.len(), storeys.iter().filter(one).count()];
            let better = |b: &([usize; 3], f64, Vec<usize>)| (count, longest) < (b.0, b.1);
            if fits && best.as_ref().is_none_or(better) {
                best = Some((count, longest, storeys));
            }
        }
        let ([tight, ..], _, storeys) = best?;
        if tight > 0 && sold {
            return None;
        }
        Some(Splice {
            from: storeys.iter().map(|s| places[*s].0).collect(),
            laps: storeys.iter().map(|s| places[*s].1).collect(),
            storeys,
        })
    }
}

/// Sets the columns up, straight from the foundation to the roof; the bodies of their bars.
pub fn raise(yard: &mut Yard, judge: &Judge, stands: &[Stand]) -> Vec<Vec<u32>> {
    let one = |s: &Stand| {
        let high = s.z[1] - judge.top(s.held.cage.d);
        let bodies = s.uprights(judge).into_iter().map(|u| {
            let line = [[u.at[0], u.at[1], s.floor], [u.at[0], u.at[1], high]];
            let body = yard.body(s.held.cage.d, false, &line, 0.0);
            yard.space.put(body)
        });
        bodies.collect()
    };
    stands.iter().map(one).collect()
}

/// Gives the bars of the columns their feet, and cuts those that are too long.
pub fn finish(yard: &mut Yard, judge: &Judge, stands: &[Stand], bodies: &[Vec<u32>], stock: f64) {
    for (s, own) in stands.iter().zip(bodies) {
        s.bars(yard, judge, own, stock);
    }
}

impl Stand<'_, '_> {
    /// The bars of the column. `own` are their bodies.
    fn bars(&self, yard: &mut Yard, judge: &Judge, own: &[u32], stock: f64) {
        let c = self.held.cage;
        let (r, thick) = (judge.radius(c.d), self.thick());
        let t = self.tips(judge);
        let splice = self.splice(judge, &t, stock);
        let crank = judge.norms.details().frame.crank;
        for (u, body) in self.uprights(judge).iter().zip(own) {
            yard.space.take(*body);
            // They are all alike: those that stand higher end higher.
            let [up, less] = match (t.past, u.second) {
                (true, true) => [thick, 0.0],
                (true, false) => [0.0, thick],
                (false, _) => [0.0, 0.0],
            };
            let at = |z: f64| [u.at[0], u.at[1], z];
            let mut cuts: Vec<(f64, f64)> = Vec::new();
            if let Some(s) = &splice {
                let from = s.from.iter().map(|f| f[usize::from(u.second)]);
                cuts.extend(from.zip(s.laps.iter().copied()));
            }
            for i in 0..=cuts.len() {
                let mut line = Vec::new();
                let mut room = [0.0; 2];
                if i == 0 {
                    let foot = at(t.z[0] + up);
                    if let Some(way) = u.turns.filter(|_| t.leg > 0.0) {
                        line.push(plus(foot, times(way, t.leg)));
                        room[0] = t.room[0];
                    }
                    line.push(foot);
                } else {
                    line.push(at(cuts[i - 1].0));
                }
                if let Some((z, lap)) = cuts.get(i) {
                    // Bent aside where the next piece begins, and on beside it.
                    let aside = times(u.inward, thick + 1.0);
                    line.push(at(z - crank * (thick + 1.0)));
                    line.push(plus(at(*z), aside));
                    line.push(plus(at(z + lap), aside));
                } else {
                    line.push(at(t.z[1] - less - t.room[1]));
                    room[1] = t.room[1];
                }
                let long = length(&line, r);
                let sum: f64 = room[0] + room[1];
                let lay = Lay {
                    part: self.id.to_string(),
                    role: Role::Column,
                    d: c.d,
                    ties: false,
                    line,
                    r,
                    room: (stock - long).clamp(0.0, sum),
                    start: if sum > 0.0 { room[0] / sum } else { 0.5 },
                    along: [1.0, 0.0, 0.0],
                    places: vec![0.0],
                };
                let longest = longer(&lay.line, lay.room, lay.start);
                let solid = yard.body(c.d, false, &longest, r);
                yard.space.put(solid);
                yard.lays.push(lay);
            }
            yard.laps += cuts.len() as u64;
        }
    }

    /// How far to each side of its middle its stirrups go.
    fn half(&self, judge: &Judge) -> [f64; 2] {
        let out = judge.over + judge.tie.d / 2.0;
        self.post.sides.map(|s| s / 2.0 - out)
    }

    /// Where its stirrups will go round it at a height, if it stands there: what turns down there
    /// before these are laid keeps out of the way of all of them.
    pub fn round(&self, yard: &Yard, judge: &Judge, z: f64) -> Option<Body> {
        if z <= self.z[0] || self.z[1] <= z {
            return None;
        }
        let [a, b] = self.half(judge);
        let corners = [[a, b], [-a, b], [-a, -b], [a, -b], [a, b]];
        let line = corners.map(|[x, y]| [self.at[0] + x, self.at[1] + y, z]);
        let r = yard.corner(self.held.cage.d);
        Some(yard.body(judge.tie.d as i64, true, &line, r))
    }

    /// The middle of its last beam.
    pub fn head(&self) -> f64 {
        let last = self.post.run.free.last();
        let from = last.map_or(self.z[0], |f| self.z[0] + f[1]);
        (from + self.z[1]) / 2.0
    }

    /// The stirrups round the bars of the column.
    pub fn stirrups(&self, yard: &mut Yard, judge: &Judge, stock: f64) {
        let rules = &practice().bars;
        let (dense, step) = (self.held.dense as f64, self.held.step as f64);
        let side = self.post.sides[0].max(self.post.sides[1]);
        let first = rules.first_mm;
        let free = self.post.run.free.iter();
        let free: Vec<[f64; 2]> = free.map(|f| f.map(|v| self.z[0] + v)).collect();
        let splice = self.splice(judge, &self.tips(judge), stock);
        let lapped = |i: usize| splice.as_ref().is_some_and(|s| s.storeys.contains(&i));
        // Between the beams, and in them: there the bars of the beams are in the way.
        let mut at = Vec::new();
        let mut inside = Vec::new();
        for (i, f) in free.iter().enumerate() {
            let between = if lapped(i) { dense } else { step };
            at.extend(stations(f[0], f[1], first, [dense, side, between]));
        }
        let mut fill = |a: f64, b: f64| {
            let gaps = ((b - a) / step - 1e-9).ceil().max(1.0);
            for i in 1..gaps as u32 {
                inside.push(a + (b - a) * f64::from(i) / gaps);
            }
        };
        for w in free.windows(2) {
            fill(w[0][1] - first, w[1][0] + first);
        }
        if let Some((low, high)) = free.first().zip(free.last()) {
            // In the foundation one over the bends of the feet; in the last beam one under its
            // top bars.
            let feet = self.floor + 2.0 * self.thick() + judge.radius(self.held.cage.d) + first;
            if feet + first < low[0] {
                fill(feet - step, low[0] + first);
            }
            fill(high[1] - first, self.z[1] - first / 2.0);
        }
        let half = self.half(judge);
        let square = half[0] == half[1];
        let middle = self.at;
        let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let back = |v: P3| times(v, -1.0);
        // A quarter of a turn from one to the next; round a flat column half of it, and then the
        // same two turned over.
        let ways = match square {
            true => vec![[x, y], [y, back(x)], [back(x), back(y)], [back(y), x]],
            false => vec![[x, y], [back(x), back(y)], [back(x), y], [x, back(y)]],
        };
        let mut stirrups = Stirrups {
            part: self.id.as_str(),
            role: Role::ColumnTie,
            along: [0.0, 0.0, 1.0],
            far: 4.0 * rules.aside_mm,
            gap: step,
            r: yard.corner(self.held.cage.d),
            turns: ways.len(),
            back: false,
            ways,
        };
        let r = stirrups.r;
        let line = |yard: &Yard, z: f64, ways: [P3; 2], end: (f64, bool)| {
            yard.ring([middle[0], middle[1], z], half, ways, r, end)
        };
        yard.stirrups(&stirrups, &at, line);
        stirrups.far = 5.0 * rules.aside_mm;
        yard.stirrups(&stirrups, &inside, line);
        // The bars of the beams push them aside. Where they leave more of the bars free than these
        // may be pressed without a stirrup (SP 63, 10.3.14), or the upper ends of these, there is one
        // more between them.
        let held = &judge.norms.details().held;
        let most = (held.bars * self.held.cage.d as f64).min(held.mm).max(step);
        let of = |yard: &Yard, role: Role| -> Vec<Lay> {
            let mine = yard.lays.iter();
            let mine = mine.filter(|l| l.part == self.id.as_str() && l.role == role);
            mine.cloned().collect()
        };
        let bars = of(yard, Role::Column);
        let top = bars.iter().map(|l| {
            let longest = longer(&l.line, l.room, l.start);
            let high = longest.iter().map(|p| p[2]);
            high.fold(f64::NEG_INFINITY, f64::max)
        });
        let top = top.fold(f64::NEG_INFINITY, f64::max);
        for _ in 0..3 {
            let mut z: Vec<f64> = of(yard, Role::ColumnTie)
                .iter()
                .flat_map(|l| {
                    let middle = l.line.iter().map(|p| p[2]).sum::<f64>() / l.line.len() as f64;
                    l.places.iter().map(move |v| middle + v)
                })
                .chain([top])
                .collect();
            z.sort_by(f64::total_cmp);
            let wide = z.windows(2).filter(|w| w[1] - w[0] > most);
            let wide: Vec<[f64; 2]> = wide.map(|w| [w[0], w[1]]).collect();
            if wide.is_empty() {
                break;
            }
            for [a, b] in wide {
                stirrups.far = (b - a) / 4.0;
                yard.one_more(&stirrups, (a + b) / 2.0, line);
            }
        }
    }
}
