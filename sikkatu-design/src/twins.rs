// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bars that may be alike are made alike (PR 5.8).
//!
//! One bar ends some millimetres farther than another, because what is beside it there is a little
//! thicker. Each could have a length and a leg of its own, and each would be a position of its own
//! to cut, to bend, to tie on a label and to look for on the site. But most ends may be a little
//! longer than they have to be, so that both can often be the same: these are settled together,
//! once for all of them. So are the straight bars at the same place of parts that are built alike:
//! a mark on a drawing stands for one set of bars.

use crate::rod::{cross, dot, length, minus, size, way, P3};
use crate::yard::Lay;

/// Two sides between bends are the same when they differ by less, mm.
const SAME: f64 = 0.6;
/// The same of what a bend turns by: its cosine, and its way out of the plane.
const TURNED: f64 = 1e-3;
/// A leg is measured in whole centimetres where that goes, or in halves of them, mm.
const ROUND: [f64; 2] = [10.0, 5.0];

/// A bar by its sides, wherever it lies.
#[derive(Clone, Debug)]
struct Twin {
    /// The least and the most of its first side and of its last one; of a straight bar the first
    /// is all of it.
    ends: [[f64; 2]; 2],
    /// The sides between its bends.
    inner: Vec<f64>,
    /// What each bend turns by, and how each side between two of them twists it.
    turns: Vec<f64>,
    twists: Vec<f64>,
}

impl Twin {
    fn of(lay: &Lay) -> Twin {
        let line = &lay.line;
        let sides: Vec<P3> = line.windows(2).map(|w| minus(w[1], w[0])).collect();
        let long: Vec<f64> = sides.iter().map(|s| size(*s)).collect();
        let ways: Vec<P3> = sides.iter().map(|s| way([0.0; 3], *s)).collect();
        let (n, room) = (long.len(), lay.room);
        if n == 1 {
            return Twin {
                ends: [[long[0], long[0] + room], [0.0; 2]],
                inner: Vec::new(),
                turns: Vec::new(),
                twists: Vec::new(),
            };
        }
        let first = [long[0], long[0] + room * lay.start];
        let last = [long[n - 1], long[n - 1] + room * (1.0 - lay.start)];
        // The angle between the planes before and after a side, as its sine and its cosine.
        let twist = ways.windows(3).flat_map(|w| {
            let (a, b) = (cross(w[0], w[1]), cross(w[1], w[2]));
            let (a, b) = (way([0.0; 3], a), way([0.0; 3], b));
            [dot(cross(a, b), w[1]), dot(a, b)]
        });
        Twin {
            ends: [first, last],
            inner: long[1..n - 1].to_vec(),
            turns: ways.windows(2).map(|w| dot(w[0], w[1])).collect(),
            twists: twist.collect(),
        }
    }

    /// The same bar from its other end.
    fn turned(&self) -> Twin {
        let back = |v: &[f64]| v.iter().rev().copied().collect::<Vec<f64>>();
        let pairs = self.twists.chunks(2).rev();
        Twin {
            ends: [self.ends[1], self.ends[0]],
            inner: back(&self.inner),
            turns: back(&self.turns),
            twists: pairs.flatten().copied().collect(),
        }
    }

    /// The bar both of them may be.
    fn both(&self, o: &Twin) -> Option<Twin> {
        let near = |a: &[f64], b: &[f64], by: f64| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < by)
        };
        let same = near(&self.inner, &o.inner, SAME)
            && near(&self.turns, &o.turns, TURNED)
            && near(&self.twists, &o.twists, 20.0 * TURNED);
        let ends = [0, 1].map(|e| {
            let (a, b) = (self.ends[e], o.ends[e]);
            [a[0].max(b[0]), a[1].min(b[1])]
        });
        (same && ends.iter().all(|e| e[0] <= e[1] + 0.05)).then(|| Twin {
            ends: ends.map(|[a, b]| [a, b.max(a)]),
            ..self.clone()
        })
    }

    fn straight(&self) -> bool {
        self.turns.is_empty()
    }
}

/// Bars that are cut and bent alike.
#[derive(Clone, Debug)]
pub struct Group {
    like: Twin,
    /// Which ones, and whether they lie the other way round.
    pub of: Vec<(usize, bool)>,
    /// What all of them have to be as long as, and may be: along the middle, with round corners.
    pub lengths: [f64; 2],
    /// How much shorter than its first and its last side together that is.
    less: f64,
    /// Whether the first side is measured from the outside of a bend, and by how much more.
    out: f64,
}

/// What is told of the place of a straight bar: those with the same are to be alike.
pub type Place = Option<u64>;

/// Puts the bars together that may be alike: bent ones wherever they are, straight ones at the
/// same place of parts that are built alike.
pub fn groups(lays: &[&Lay], places: &[Place]) -> Vec<Group> {
    let mut out: Vec<(Group, Place)> = Vec::new();
    for (i, (lay, place)) in lays.iter().zip(places).enumerate() {
        let own = Twin::of(lay);
        let back = own.turned();
        let straight = own.straight();
        let found = out.iter_mut().find_map(|(g, at)| {
            if straight && (place.is_none() || at != place) {
                return None;
            }
            let ways = [(&own, false), (&back, true)];
            let both = |(o, turned): (&Twin, bool)| Some((g.like.both(o)?, turned));
            let ways = &ways[..if straight { 1 } else { 2 }];
            let (like, turned) = ways.iter().copied().find_map(both)?;
            Some((g, like, turned))
        });
        if let Some((g, like, turned)) = found {
            g.like = like;
            g.of.push((i, turned));
            continue;
        }
        let least = length(&lay.line, lay.r);
        let right = own.turns.iter().all(|t| t.abs() < 1e-6);
        let less = own.ends[0][0] + own.ends[1][0] - least;
        out.push((
            Group {
                out: if right { lay.d as f64 / 2.0 } else { 0.0 },
                like: own,
                of: vec![(i, false)],
                lengths: [least; 2],
                less,
            },
            *place,
        ));
    }
    let settled = |(mut g, _): (Group, Place)| {
        g.lengths = [0, 1].map(|m| g.like.ends[0][m] + g.like.ends[1][m] - g.less);
        g
    };
    out.into_iter().map(settled).collect()
}

impl Group {
    /// How much longer than it has to be each of its bars is at its first end, when all are
    /// `long`: the same leg for all, a round one where there is room for that.
    pub fn starts(&self, lays: &[&Lay], long: f64) -> Vec<(usize, f64)> {
        let [first, last] = self.like.ends;
        let both = long + self.less;
        let [low, high] = [
            first[0].max(both - last[1]),
            first[1].min(both - last[0]).max(first[0]),
        ];
        let middle = {
            let rooms = [first[1] - first[0], last[1] - last[0]];
            let all = rooms[0] + rooms[1];
            let share = if all > 0.0 { rooms[0] / all } else { 0.5 };
            first[0] + (long - self.lengths[0]) * share
        };
        // Two legs alike, or a round one: the shorter of the two.
        let at = |v: f64| (low - 0.01..=high + 0.01).contains(&v).then_some(v);
        let round = |v: f64, from_last: bool| {
            let own = |a: f64| if from_last { both - a } else { a };
            ROUND.iter().find_map(|by| {
                let near = ((own(v) + self.out) / by).round() * by - self.out;
                [0.0, -1.0, 1.0].iter().find_map(|k| at(own(near + k * by)))
            })
        };
        let side = match self.like.turns.len() {
            0 => middle,
            1 => round(middle, middle > both / 2.0).unwrap_or(middle),
            _ => at(both / 2.0).or(round(middle, false)).unwrap_or(middle),
        };
        let side = side.clamp(low.min(high), high);
        let of = self.of.iter().map(|(i, turned)| {
            let lay = lays[*i];
            let own = length(&lay.line, lay.r);
            let sides = Twin::of(lay).ends;
            let more = (long - own).max(0.0);
            if self.like.straight() {
                return (*i, more * lay.start);
            }
            let start = match turned {
                false => side - sides[0][0],
                true => more - (side - sides[1][0]),
            };
            (*i, start.clamp(0.0, more))
        });
        of.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::rebar::Role;

    /// A bar of 16 mm with a leg along x of `leg` mm and `high` mm up, with room at both ends.
    fn bar(leg: f64, high: f64, room: [f64; 2]) -> Lay {
        Lay {
            part: "col-1".into(),
            role: Role::Column,
            d: 16,
            ties: false,
            line: vec![[leg, 0.0, 0.0], [0.0; 3], [0.0, 0.0, high]],
            r: 48.0,
            room: room[0] + room[1],
            start: room[0] / (room[0] + room[1]),
            along: [1.0, 0.0, 0.0],
            places: vec![0.0],
        }
    }

    fn sides(l: &Lay, long: f64, start: f64) -> Vec<f64> {
        let line = l.cut_to(long, start);
        line.windows(2).map(|w| size(minus(w[1], w[0]))).collect()
    }

    /// The bars of three columns whose upper ends are 4 mm apart, by hand: with 20 mm of room at
    /// the leg and 30 at the top they are one position, with a leg of 170 mm from the outside of
    /// its bend.
    #[test]
    fn bars_that_may_be_alike_are() {
        let all = [
            bar(150.0, 4160.0, [20.0, 30.0]),
            bar(150.0, 4164.0, [20.0, 30.0]),
            bar(152.0, 4167.0, [20.0, 30.0]),
        ];
        let lays: Vec<&Lay> = all.iter().collect();
        let g = groups(&lays, &[None; 3]);
        assert_eq!(g.len(), 1);
        // A right angle saves 2·48 − 48·π/2 = 20.6 mm.
        let less = 96.0 - 24.0 * std::f64::consts::PI;
        let [from, to] = g[0].lengths;
        assert!((from - (152.0 + 4167.0 - less)).abs() < 1e-6, "{from}");
        assert!((to - (170.0 + 4190.0 - less)).abs() < 1e-6, "{to}");
        let starts = g[0].starts(&lays, 4320.0);
        for (i, start) in starts {
            let s = sides(lays[i], 4320.0, start);
            assert!((s[0] - 162.0).abs() < 1e-6, "{s:?}");
            assert!((s[1] - (4320.0 + less - 162.0)).abs() < 1e-6, "{s:?}");
        }
        // One whose top is too far down is not.
        let far = bar(150.0, 4210.0, [20.0, 30.0]);
        assert_eq!(groups(&[&all[0], &far], &[None; 2]).len(), 2);
    }

    /// The same bar the other way round is still the same.
    #[test]
    fn a_bar_from_its_other_end() {
        let a = bar(150.0, 900.0, [40.0, 0.0001]);
        let mut b = a.clone();
        b.line.reverse();
        b.start = 1.0 - a.start;
        let g = groups(&[&a, &b], &[None; 2]);
        assert_eq!(g.len(), 1);
        let long = g[0].lengths[0] + 13.0;
        let s = g[0].starts(&[&a, &b], long);
        let (one, other) = (sides(&a, long, s[0].1), sides(&b, long, s[1].1));
        assert!((one[0] - other[1]).abs() < 1e-6 && (one[1] - other[0]).abs() < 1e-6);
    }

    /// Straight bars are alike only where parts built alike have them at the same place.
    #[test]
    fn straight_bars_of_parts_built_alike() {
        let mut a = bar(150.0, 900.0, [40.0, 0.0001]);
        a.line = vec![[0.0; 3], [7700.0, 0.0, 0.0]];
        a.room = 3900.0;
        let b = a.clone();
        assert_eq!(groups(&[&a, &b], &[Some(1), Some(1)]).len(), 1);
        assert_eq!(groups(&[&a, &b], &[Some(1), Some(2)]).len(), 2);
        assert_eq!(groups(&[&a, &b], &[None, None]).len(), 2);
    }
}
