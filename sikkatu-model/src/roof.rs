// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the planes of a roof make together (PR 5.7): the edges where two of them meet (a
//! ridge, a hip, a valley) and those where the roof ends (the eaves, the rake of a gable,
//! the top edge of a shed), and what a roof measures: its slopes, their outline from above
//! and the length of every kind of edge.
//!
//! The generator of plans says these numbers to the user, the loads find the rafters along
//! the hips and valleys by these edges, the file for Google Earth draws the edge of the roof
//! by them. The planes are taken as they are given, whole millimetres of a model or the
//! exact numbers a roof is worked out in before its corners are rounded.

use crate::{Roof, RoofPlane};

/// A point: x, y and the height, mm.
pub type Point = [f64; 3];

/// Two sides nearer to each other than this are one, mm: corners are rounded each on its
/// own.
const NEAR_MM: f64 = 1.5;

/// Two planes that turn less than this by the metre where they meet are one: their corners
/// are whole millimetres.
const FLAT: f64 = 0.005;

/// A plane of a roof with its outline from above, counterclockwise.
#[derive(Clone, Debug, PartialEq)]
pub struct Slope {
    ring: Vec<Point>,
    /// How far the plane rises by a millimetre along x and along y.
    pub rise: [f64; 2],
}

/// Twice the signed area of a ring from above.
fn area2(ring: &[Point]) -> f64 {
    let n = ring.len();
    let of = |i: usize| {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        a[0] * b[1] - b[0] * a[1]
    };
    (0..n).map(of).sum()
}

impl Slope {
    /// The plane of `ring`; `None` for fewer than three points or an upright one.
    pub fn new(mut ring: Vec<Point>) -> Option<Slope> {
        if ring.len() < 3 {
            return None;
        }
        if area2(&ring) < 0.0 {
            ring.reverse();
        }
        // The normal of all the points together: no three of them in line spoil it.
        let o = ring[0];
        let at = |i: usize| {
            let q = ring[i % ring.len()];
            [q[0] - o[0], q[1] - o[1], q[2] - o[2]]
        };
        let mut n = [0.0f64; 3];
        for i in 0..ring.len() {
            let (a, b) = (at(i), at(i + 1));
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        if n[2].abs() < 1.0 {
            return None;
        }
        Some(Slope {
            ring,
            rise: [-n[0] / n[2], -n[1] / n[2]],
        })
    }

    pub fn of(plane: &RoofPlane) -> Option<Slope> {
        let points = plane.points.iter();
        Slope::new(
            points
                .map(|q| [q.0 .0, q.1 .0, q.2 .0].map(|v| v as f64))
                .collect(),
        )
    }

    pub fn ring(&self) -> &[Point] {
        &self.ring
    }

    /// The height of the plane over a point.
    pub fn z(&self, x: f64, y: f64) -> f64 {
        let o = self.ring[0];
        o[2] + self.rise[0] * (x - o[0]) + self.rise[1] * (y - o[1])
    }

    /// Its square metre by that of the plan.
    pub fn long(&self) -> f64 {
        let [x, y] = self.rise;
        (1.0 + x * x + y * y).sqrt()
    }

    /// Its angle, degrees to a tenth.
    pub fn degrees(&self) -> f64 {
        let [x, y] = self.rise;
        sikkatu_geom::slope_deg((x * x + y * y).sqrt())
    }

    /// Its area from above, mm².
    pub fn plan_mm2(&self) -> f64 {
        area2(&self.ring) / 2.0
    }

    pub fn area_mm2(&self) -> f64 {
        self.plan_mm2() * self.long()
    }

    /// Its sides, each from its beginning to its end with the inside on the left.
    fn sides(&self) -> impl Iterator<Item = (Point, Point)> + '_ {
        let n = self.ring.len();
        (0..n).map(move |i| (self.ring[i], self.ring[(i + 1) % n]))
    }
}

/// The planes of a roof, without those that are no plane.
pub fn slopes_of(r: &Roof) -> Vec<Slope> {
    r.planes.iter().filter_map(Slope::of).collect()
}

/// How high the upper side of a roof with two slopes stands over its underside, straight up:
/// as over the steeper of them all along, or the two would not meet where they change.
/// `None` where each slope is as thick as it is by itself.
pub fn upright_mm(r: &Roof) -> Option<f64> {
    r.edge?;
    let long = slopes_of(r).iter().map(Slope::long).fold(1.0, f64::max);
    Some(r.thickness_or_default().0 as f64 * long)
}

/// What an edge of a roof is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeKind {
    /// The level edge the water runs to; every edge of a flat roof.
    Eaves,
    /// The sloping edge of a gable or of a shed.
    Rake,
    /// The level edge at the high side of a shed.
    Top,
    /// Two planes meet level and fall away from it.
    Ridge,
    /// Two planes meet along a sloping line and fall away from it.
    Hip,
    /// Two planes fall to the line where they meet.
    Valley,
    /// A level line where a slope goes on at another pitch.
    Break,
}

/// An edge of a roof; its lower end first where it slopes.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub kind: EdgeKind,
    pub a: Point,
    pub b: Point,
    /// The plane it is of, and the other one it shares it with.
    pub plane: usize,
    pub with: Option<usize>,
}

fn far(a: Point, b: Point) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

impl Edge {
    pub fn length_mm(&self) -> f64 {
        far(self.a, self.b)
    }
}

/// The point `t` of the way from `a` to `b`.
fn between(a: Point, b: Point, t: f64) -> Point {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

/// The part of the side `a`-`b` that the side `c`-`d` of another plane runs along, as two
/// shares of its length.
fn along(a: Point, b: Point, c: Point, d: Point) -> Option<(f64, f64)> {
    let len = far(a, b);
    if len < NEAR_MM {
        return None;
    }
    let dir = [0, 1, 2].map(|k| (b[k] - a[k]) / len);
    let on = |q: Point| {
        let t: f64 = (0..3).map(|k| (q[k] - a[k]) * dir[k]).sum();
        let foot = [0, 1, 2].map(|k| a[k] + dir[k] * t);
        (far(q, foot) <= NEAR_MM).then_some(t)
    };
    let (u, v) = (on(c)?, on(d)?);
    let (lo, hi) = (u.min(v).max(0.0), u.max(v).min(len));
    (hi - lo > NEAR_MM).then_some((lo / len, hi / len))
}

/// The edges of a roof: those two planes share once, by the first of them, and the rest of
/// the outline of each plane. Where a slope is drawn as two planes side by side there is no
/// edge between them.
pub fn edges(slopes: &[Slope]) -> Vec<Edge> {
    let mut out = Vec::new();
    for (i, s) in slopes.iter().enumerate() {
        for (a, b) in s.sides() {
            // How the plane goes from the edge inwards: up above zero.
            let inward = |s: &Slope, a: Point, b: Point| {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = (dx * dx + dy * dy).sqrt().max(1e-9);
                (s.rise[1] * dx - s.rise[0] * dy) / len
            };
            let level = (b[2] - a[2]).abs() <= NEAR_MM;
            let edge = |kind, from: f64, to: f64, with| {
                let (p, q) = (between(a, b, from), between(a, b, to));
                let (a, b) = if !level && p[2] > q[2] {
                    (q, p)
                } else {
                    (p, q)
                };
                Edge {
                    kind,
                    a,
                    b,
                    plane: i,
                    with,
                }
            };
            let mut shared: Vec<(f64, f64)> = Vec::new();
            for (j, o) in slopes.iter().enumerate().filter(|(j, _)| *j != i) {
                for (c, d) in o.sides() {
                    let Some((u, v)) = along(a, b, c, d) else {
                        continue;
                    };
                    shared.push((u, v));
                    if j < i {
                        continue;
                    }
                    let (here, there) = (inward(s, a, b), inward(o, c, d));
                    let turn = here + there;
                    if turn.abs() < FLAT {
                        continue;
                    }
                    let kind = match (turn < 0.0, level) {
                        // Up on one side of the line and down on the other.
                        (_, true) if here * there < 0.0 => EdgeKind::Break,
                        (true, true) => EdgeKind::Ridge,
                        (true, false) => EdgeKind::Hip,
                        (false, _) => EdgeKind::Valley,
                    };
                    out.push(edge(kind, u, v, Some(j)));
                }
            }
            // What no other plane runs along is where the roof ends.
            shared.sort_by(|x, y| x.0.total_cmp(&y.0));
            let kind = match (level, inward(s, a, b) >= 0.0) {
                (false, _) => EdgeKind::Rake,
                (true, true) => EdgeKind::Eaves,
                (true, false) => EdgeKind::Top,
            };
            let mut from = 0.0;
            for (u, v) in shared.into_iter().chain([(1.0, 1.0)]) {
                if (u - from) * far(a, b) > NEAR_MM {
                    out.push(edge(kind, from, u, None));
                }
                from = f64::max(from, v);
            }
        }
    }
    out
}

/// What a roof measures, mm and mm².
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measure {
    /// The slopes themselves, what is covered with tiles or sheets.
    pub area_mm2: f64,
    /// The same from above.
    pub plan_mm2: f64,
    pub ridge_mm: f64,
    pub hip_mm: f64,
    pub valley_mm: f64,
    pub eaves_mm: f64,
    pub rake_mm: f64,
    pub top_mm: f64,
    pub break_mm: f64,
    /// The heights of its lowest and of its highest point.
    pub low_mm: f64,
    pub high_mm: f64,
}

/// What the roof of these planes measures.
pub fn measure(slopes: &[Slope]) -> Measure {
    let heights = || slopes.iter().flat_map(|s| s.ring.iter().map(|q| q[2]));
    let mut m = Measure {
        area_mm2: slopes.iter().map(Slope::area_mm2).sum(),
        plan_mm2: slopes.iter().map(Slope::plan_mm2).sum(),
        low_mm: heights().reduce(f64::min).unwrap_or(0.0),
        high_mm: heights().reduce(f64::max).unwrap_or(0.0),
        ..Measure::default()
    };
    for e in edges(slopes) {
        *match e.kind {
            EdgeKind::Eaves => &mut m.eaves_mm,
            EdgeKind::Rake => &mut m.rake_mm,
            EdgeKind::Top => &mut m.top_mm,
            EdgeKind::Ridge => &mut m.ridge_mm,
            EdgeKind::Hip => &mut m.hip_mm,
            EdgeKind::Valley => &mut m.valley_mm,
            EdgeKind::Break => &mut m.break_mm,
        } += e.length_mm();
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slope(points: &[[i64; 3]]) -> Slope {
        Slope::new(points.iter().map(|q| q.map(|v| v as f64)).collect()).unwrap()
    }

    fn lengths(slopes: &[Slope]) -> Vec<(EdgeKind, i64)> {
        let mut v: Vec<(EdgeKind, i64)> = edges(slopes)
            .iter()
            .map(|e| (e.kind, e.length_mm().round() as i64))
            .collect();
        v.sort();
        v
    }

    /// Two slopes of 3-4-5 over 10 x 8 m lean on each other.
    #[test]
    fn a_gable_has_a_ridge_two_eaves_and_four_rakes() {
        let roof = [
            slope(&[
                [0, 0, 0],
                [10000, 0, 0],
                [10000, 4000, 3000],
                [0, 4000, 3000],
            ]),
            slope(&[
                [10000, 8000, 0],
                [0, 8000, 0],
                [0, 4000, 3000],
                [10000, 4000, 3000],
            ]),
        ];
        use EdgeKind::*;
        let want = [
            (Eaves, 10000),
            (Eaves, 10000),
            (Rake, 5000),
            (Rake, 5000),
            (Rake, 5000),
            (Rake, 5000),
            (Ridge, 10000),
        ];
        assert_eq!(lengths(&roof), want);
        let m = measure(&roof);
        assert_eq!((m.area_mm2, m.plan_mm2), (100e6, 80e6));
        assert_eq!((m.low_mm, m.high_mm), (0.0, 3000.0));
        assert_eq!((m.eaves_mm, m.rake_mm, m.top_mm), (20000.0, 20000.0, 0.0));
        // A slope alone is a shed: its high edge is no ridge.
        let shed = lengths(&roof[..1]);
        assert_eq!(
            shed,
            [(Eaves, 10000), (Rake, 5000), (Rake, 5000), (Top, 10000)]
        );
        // The same one drawn as two side by side, one of them a millimetre off.
        let halves = [
            slope(&[[0, 0, 0], [6000, 0, 0], [6000, 4000, 3000], [0, 4000, 3000]]),
            slope(&[
                [6000, 0, 0],
                [10000, 0, 1],
                [10000, 4000, 3000],
                [6000, 4000, 3000],
            ]),
        ];
        let parts = measure(&halves);
        assert_eq!(
            (parts.valley_mm, parts.hip_mm, parts.ridge_mm),
            (0.0, 0.0, 0.0)
        );
        assert!((parts.rake_mm - 10000.0).abs() < 1.0, "{parts:?}");
        assert_eq!((parts.eaves_mm.round(), parts.top_mm), (10000.0, 10000.0));
        // Whichever way round its points are given.
        let mut back = roof[0].ring().to_vec();
        back.reverse();
        assert_eq!(Slope::new(back).unwrap().rise, roof[0].rise);
    }

    /// An L of two gables, the smaller one against a slope of the larger: two valleys, and
    /// the edge of the large slope is parted into the free eaves and the valleys.
    #[test]
    fn a_wing_meets_the_roof_in_valleys() {
        let main = [
            // The south slope with a bite where the wing comes in.
            slope(&[
                [0, 0, 0],
                [2000, 0, 0],
                [4000, 2000, 2000],
                [6000, 0, 0],
                [10000, 0, 0],
                [10000, 4000, 4000],
                [0, 4000, 4000],
            ]),
            slope(&[
                [10000, 8000, 0],
                [0, 8000, 0],
                [0, 4000, 4000],
                [10000, 4000, 4000],
            ]),
        ];
        let wing = [
            slope(&[
                [2000, -3000, 0],
                [4000, -3000, 2000],
                [4000, 2000, 2000],
                [2000, 0, 0],
            ]),
            slope(&[
                [6000, 0, 0],
                [4000, 2000, 2000],
                [4000, -3000, 2000],
                [6000, -3000, 0],
            ]),
        ];
        let all: Vec<Slope> = main.into_iter().chain(wing).collect();
        let m = measure(&all);
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        assert!(near(m.valley_mm, 2.0 * 12e6f64.sqrt()), "{m:?}");
        assert!(near(m.ridge_mm, 10000.0 + 5000.0), "{m:?}");
        assert!(
            near(m.eaves_mm, 2000.0 + 4000.0 + 10000.0 + 6000.0),
            "{m:?}"
        );
        assert!(near(m.hip_mm, 0.0) && near(m.top_mm, 0.0), "{m:?}");
        // The lower end of a valley comes first.
        let v = edges(&all).into_iter().find(|e| e.kind == EdgeKind::Valley);
        let v = v.unwrap();
        assert_eq!((v.a[2], v.b[2]), (0.0, 2000.0));
        assert!(v.with.is_some());
        // The plan is covered once.
        assert!(near(m.plan_mm2, 80e6 + 12e6), "{m:?}");
        assert!(near(m.area_mm2 / m.plan_mm2, 2f64.sqrt()), "{m:?}");
    }
}
