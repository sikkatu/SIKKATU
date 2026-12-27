// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where there is room for a bar (PR 5.3): all the bars that are laid, and whether one more goes
//! through any of them. The house is tied here as it is on the site: one bar after another, each
//! in a free place.

use std::collections::HashMap;

use crate::rod::{apart, dot, minus, plus, size, times, P3};

/// A bar as a body: its middle in straight parts, and half of its thickness.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub line: Vec<P3>,
    pub half: f64,
}

/// The side of a cell, mm.
const CELL: f64 = 250.0;
/// Bars this near to each other are looked at, mm.
const NEAR: f64 = 10.0;
/// Bars that go side by side for longer than this need concrete between them, mm.
pub const BESIDE: f64 = 500.0;
/// No lap is longer than so many thicknesses.
const LAP: f64 = 130.0;

/// The bars that are laid.
#[derive(Default)]
pub struct Space {
    bodies: Vec<Option<Body>>,
    /// The straight parts that pass through a cell: the number of the bar and of its part.
    cells: HashMap<[i32; 3], Vec<(u32, u32)>>,
}

/// The cells a straight part passes through or comes near to.
fn cells(a: P3, b: P3, far: f64) -> Vec<[i32; 3]> {
    // A slanting part in short pieces, so that the boxes round them are small.
    let d = minus(b, a);
    let slanting = d.iter().filter(|v| v.abs() > CELL).count() > 1;
    let parts = if slanting {
        (size(d) / CELL).ceil() as u32
    } else {
        1
    };
    let mut out = Vec::new();
    for i in 0..parts {
        let at = |i: u32| plus(a, times(d, f64::from(i) / f64::from(parts)));
        let (p, q) = (at(i), at(i + 1));
        let from = [0, 1, 2].map(|k| ((p[k].min(q[k]) - far) / CELL).floor() as i32);
        let to = [0, 1, 2].map(|k| ((p[k].max(q[k]) + far) / CELL).floor() as i32);
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    out.push([x, y, z]);
                }
            }
        }
    }
    if parts > 1 {
        out.sort_unstable();
        out.dedup();
    }
    out
}

impl Space {
    /// Lays a bar; its number.
    pub fn put(&mut self, b: Body) -> u32 {
        let n = self.bodies.len() as u32;
        for (i, w) in b.line.windows(2).enumerate() {
            for c in cells(w[0], w[1], b.half) {
                self.cells.entry(c).or_default().push((n, i as u32));
            }
        }
        self.bodies.push(Some(b));
        n
    }

    /// Takes a bar away.
    pub fn take(&mut self, n: u32) {
        self.bodies[n as usize] = None;
    }

    /// The clear way between a bar and those that are laid, but for those of `but`: below zero
    /// where it goes through one of them, and never more than [`NEAR`].
    pub fn clear(&self, b: &Body, but: &[u32]) -> f64 {
        let mut out = NEAR;
        for w in b.line.windows(2) {
            for c in cells(w[0], w[1], b.half + NEAR) {
                for (n, i) in self.cells.get(&c).into_iter().flatten() {
                    let Some(o) = &self.bodies[*n as usize] else {
                        continue;
                    };
                    if but.contains(n) {
                        continue;
                    }
                    let i = *i as usize;
                    let way = apart([w[0], w[1]], [o.line[i], o.line[i + 1]]);
                    out = out.min(way - b.half - o.half);
                }
            }
        }
        out
    }

    /// Whether there is as much concrete between a bar and those that go side by side with it
    /// for long as there has to be: `gap` where they lie beside each other, and where one lies
    /// over the other.
    pub fn roomy(&self, b: &Body, but: &[u32], gap: [f64; 2]) -> bool {
        // The gaps are between bars without their ribs.
        const RIBS: f64 = 1.5;
        let far = gap[0].max(gap[1]);
        let parts = b.line.windows(2).map(|w| (w[0], minus(w[1], w[0])));
        let mut parts = parts.filter(|(_, v)| size(*v) >= BESIDE);
        parts.all(|(from, v)| {
            let long = size(v);
            let way = times(v, 1.0 / long);
            let to = plus(from, v);
            let all = cells(from, to, b.half + far).into_iter();
            let mut all = all.filter_map(|c| self.cells.get(&c)).flatten();
            all.all(|(n, i)| {
                let Some(o) = self.bodies[*n as usize]
                    .as_ref()
                    .filter(|_| !but.contains(n))
                else {
                    return true;
                };
                let (p, q) = (o.line[*i as usize], o.line[*i as usize + 1]);
                let other = minus(q, p);
                if dot(way, other).abs() < 0.9999 * size(other) {
                    return true;
                }
                let ends = [p, q].map(|e| dot(minus(e, from), way));
                let (low, high) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
                let common = high.min(long) - low.max(0.0);
                if common < BESIDE {
                    return true;
                }
                // Where one of them ends beside the other it hands its pull over to it: bars
                // that are lapped may touch.
                let ends_here =
                    (low < -1.0 && high < long - 1.0) || (low > 1.0 && high > long + 1.0);
                if ends_here && common < LAP * 2.0 * b.half.min(o.half) {
                    return true;
                }
                let aside = minus(minus(p, from), times(way, ends[0]));
                let over = aside[2] * aside[2] > aside[0] * aside[0] + aside[1] * aside[1];
                size(aside) - b.half - o.half + RIBS >= gap[usize::from(over)]
            })
        })
    }

    /// The bars that one goes through, with how deep.
    pub fn hits(&self, b: &Body, but: &[u32], less: f64) -> Vec<(u32, f64)> {
        let mut out: Vec<(u32, f64)> = Vec::new();
        for w in b.line.windows(2) {
            for c in cells(w[0], w[1], b.half) {
                for (n, i) in self.cells.get(&c).into_iter().flatten() {
                    let Some(o) = &self.bodies[*n as usize] else {
                        continue;
                    };
                    let i = *i as usize;
                    let way = apart([w[0], w[1]], [o.line[i], o.line[i + 1]]);
                    let deep = b.half + o.half - way;
                    if deep <= less || but.contains(n) {
                        continue;
                    }
                    match out.iter_mut().find(|h| h.0 == *n) {
                        Some(h) => h.1 = h.1.max(deep),
                        None => out.push((*n, deep)),
                    }
                }
            }
        }
        out.sort_by_key(|h| h.0);
        out
    }

    /// How many times one of the bars that are laid goes through another by more than `less`.
    pub fn met(&self, less: f64) -> usize {
        let all = self.bodies.iter().enumerate();
        let all = all.filter_map(|(n, b)| Some((n as u32, b.as_ref()?)));
        let of = all.map(|(n, b)| {
            let hits = self.hits(b, &[n], less);
            hits.iter().filter(|h| h.0 < n).count()
        });
        of.sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(line: &[P3], d: f64) -> Body {
        Body {
            line: line.to_vec(),
            half: d / 2.0,
        }
    }

    /// Two bars that cross 12 mm apart touch when they are 12 thick, a third one between them
    /// has no room, and beside them there is.
    #[test]
    fn a_free_place() {
        let mut s = Space::default();
        let a = s.put(bar(&[[0.0; 3], [5000.0, 0.0, 0.0]], 12.0));
        let over = bar(&[[2000.0, -900.0, 12.0], [2000.0, 900.0, 12.0]], 12.0);
        assert_eq!(s.clear(&over, &[]), 0.0);
        s.put(over);
        let along = |z: f64| bar(&[[100.0, 5.0, z], [4000.0, 5.0, z]], 10.0);
        assert!(s.clear(&along(0.0), &[]) < -5.0);
        assert_eq!(s.clear(&along(23.0), &[]), 0.0);
        assert_eq!(s.clear(&along(60.0), &[]), NEAR);
        assert_eq!(s.hits(&along(0.0), &[], 0.5).len(), 1);
        s.take(a);
        assert!(s.hits(&along(0.0), &[], 0.5).is_empty());
        assert_eq!(s.clear(&along(1.0), &[]), 0.0);
        // Side by side with 21 mm between them they are too near to each other, or not where a
        // smaller gap is asked for; for 400 mm they may be.
        let beside = |y: f64, to: f64| bar(&[[100.0, y, 12.0], [to, y, 12.0]], 10.0);
        s.put(bar(&[[0.0, 32.0, 12.0], [5000.0, 32.0, 12.0]], 12.0));
        assert!(!s.roomy(&beside(0.0, 900.0), &[], [25.0, 25.0]));
        assert!(s.roomy(&beside(0.0, 900.0), &[], [20.0, 25.0]));
        assert!(s.roomy(&beside(0.0, 500.0), &[], [25.0, 25.0]));
        assert!(s.roomy(&beside(-5.0, 900.0), &[], [25.0, 25.0]));
        assert!(s.roomy(&beside(0.0, 900.0), &[2], [25.0, 25.0]));
        // A slanting one is found where it goes through.
        let slant = bar(&[[1000.0, -1000.0, 12.0], [3000.0, 1000.0, 12.0]], 10.0);
        assert!(s.clear(&slant, &[]) < 0.0 && s.clear(&slant, &[1, 2]) == NEAR);
        // These two go through each other as well, and laid there it goes through both of them.
        assert_eq!(s.met(0.5), 1);
        let through = s.put(slant);
        assert_eq!(s.met(0.5), 3);
        s.take(through);
        assert_eq!(s.met(0.5), 1);
    }
}
