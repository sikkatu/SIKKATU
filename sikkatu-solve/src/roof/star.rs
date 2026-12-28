// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where hips, valleys and ridges end: what meets at one place of the plan, and where the sides
//! of two that are next to each other cross. At the top of a valley of timber every one of them
//! has a steel plate on both sides, and those of neighbours are welded to each other there: a
//! star of plates with a member between each two of them.

use sikkatu_model::rafters::PartKind;

use super::net::{along_crease, Net, Stop};
use super::shape::Shape;

/// A hip no longer than that, seen from above, has its plates from one end to the other: between
/// two pairs of them there would be no room for the rafters that come to its sides.
pub const SHORT_HIP_MM: f64 = 750.0;

/// One of those that meet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    /// A hip or a valley, by its upper end or by the lower one.
    Leg(usize, bool),
    /// A ridge, by its far end or by the near one.
    Ridge(usize, bool),
    /// A rafter that comes up right to that place.
    Rafter(usize),
}

/// What ends at one place of the plan, each with its way from there; the first of the ridges
/// first, the others after it against the clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Meet {
    pub at: [f64; 2],
    pub all: Vec<(Who, [f64; 2])>,
}

impl Meet {
    /// Whether a valley ends there.
    pub fn star(&self, s: &Shape) -> bool {
        let valley = |w: &Who| matches!(w, Who::Leg(k, true) if s.creases[*k].valley);
        self.all.iter().any(|(w, _)| valley(w))
    }

    /// The hip there that goes on to another such place and is too short for plates of its own at
    /// both ends.
    pub fn short(&self, s: &Shape) -> Option<usize> {
        self.all.iter().find_map(|(w, _)| match w {
            Who::Leg(k, _) if short(s, *k) => Some(*k),
            _ => None,
        })
    }

    pub fn ridges(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.all.iter().filter_map(|(w, _)| match w {
            Who::Ridge(r, far) => Some((*r, *far)),
            _ => None,
        })
    }

    pub fn legs(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        self.all.iter().filter_map(|(w, _)| match w {
            Who::Leg(k, upper) => Some((*k, *upper)),
            _ => None,
        })
    }

    pub fn rafters(&self) -> impl Iterator<Item = usize> + '_ {
        self.all.iter().filter_map(|(w, _)| match w {
            Who::Rafter(n) => Some(*n),
            _ => None,
        })
    }
}

/// Whether a hip has its plates from one end to the other.
pub fn short(s: &Shape, k: usize) -> bool {
    let c = &s.creases[k];
    let long = (c.to - c.from) * std::f64::consts::SQRT_2;
    !c.valley && c.from >= 0.0 && long <= SHORT_HIP_MM
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1.0
}

/// How far a way is turned against the clock from another one, by something that grows with the
/// angle from nought to four.
fn turned(from: [f64; 2], to: [f64; 2]) -> f64 {
    let [x, y] = [
        from[0] * to[0] + from[1] * to[1],
        from[0] * to[1] - from[1] * to[0],
    ];
    let part = y.abs() / (x.abs() + y.abs());
    match (x >= 0.0, y >= -1e-9) {
        (true, true) => part,
        (false, true) => 2.0 - part,
        (false, false) => 2.0 + part,
        (true, false) => 4.0 - part,
    }
}

/// The places hips and valleys end at over the walls.
pub fn meets(s: &Shape, net: &Net) -> Vec<Meet> {
    let mut out: Vec<Meet> = Vec::new();
    let mut put = |at: [f64; 2], who: Who, way: [f64; 2]| {
        if let Some(m) = out.iter_mut().find(|m| near(m.at, at)) {
            m.all.push((who, way));
        } else if matches!(who, Who::Leg(..)) {
            out.push(Meet {
                at,
                all: vec![(who, way)],
            });
        }
    };
    let half = std::f64::consts::FRAC_1_SQRT_2;
    for (k, c) in s.creases.iter().enumerate() {
        let way = c.way.map(|v| v * half);
        put(along_crease(c, c.to), Who::Leg(k, true), way.map(|v| -v));
        if c.from >= 0.0 {
            put(along_crease(c, c.from), Who::Leg(k, false), way);
        }
    }
    for (i, r) in s.ridges.iter().enumerate() {
        for (at, far) in [(r.lo, false), (r.hi, true)] {
            let on = if far { -1.0 } else { 1.0 };
            let (p, way) = if r.along_x {
                ([at, r.pos], [on, 0.0])
            } else {
                ([r.pos, at], [0.0, on])
            };
            put(p, Who::Ridge(i, far), way);
        }
    }
    for (n, x) in net.sticks.iter().enumerate() {
        let own = matches!(x.kind, PartKind::Rafter | PartKind::Edge | PartKind::Jack);
        let Some(f) = x.face.filter(|_| own).map(|i| &s.faces[i]) else {
            continue;
        };
        if x.stops.last() == Some(&Stop::Top) {
            let way = if f.along_x {
                [0.0, -f.inwards]
            } else {
                [-f.inwards, 0.0]
            };
            let [x, y, _] = f.at(x.s, f.top(x.s));
            put([x, y], Who::Rafter(n), way);
        }
    }
    for m in &mut out {
        let first = m.all.iter().find(|(w, _)| matches!(w, Who::Ridge(..)));
        let first = first.unwrap_or(&m.all[0]).1;
        m.all
            .sort_by(|a, b| turned(first, a.1).total_cmp(&turned(first, b.1)));
    }
    out
}

/// The cosine and the sine of the angle from one way against the clock to another.
pub fn angle(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] * b[0] + a[1] * b[1], a[0] * b[1] - a[1] * b[0]]
}

/// Of two that go out from one place, the second turned by such an angle to the left of the
/// first and each so thick on the side that looks at the other: how far out along each of them
/// those sides cross.
pub fn cross([cos, sin]: [f64; 2], [a, b]: [f64; 2]) -> [f64; 2] {
    [(b + a * cos) / sin, (a + b * cos) / sin]
}

/// Where a plate on the side of a member begins, along that from the place: its inner face, and
/// how much farther its outer one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Begins {
    pub inner: f64,
    pub skew: f64,
}

/// The plates `t` thick on the two sides that look at each other. In a corner one of them goes
/// on to the other member, the first where `goes_on` says so, and that one ends on it; around a
/// corner they meet in the middle.
pub fn plates(turn: [f64; 2], [a, b]: [f64; 2], t: f64, goes_on: bool) -> [Begins; 2] {
    let [cos, sin] = turn;
    if sin < 0.0 {
        let skew = t * (1.0 + cos) / sin;
        return cross(turn, [a, b]).map(|inner| Begins { inner, skew });
    }
    let skew = t * cos / sin;
    let [first, _] = cross(turn, [a, if goes_on { b } else { b + t }]);
    let [_, second] = cross(turn, [if goes_on { a + t } else { a }, b]);
    [first, second].map(|inner| Begins { inner, skew })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand, on squared paper: a ridge 80 thick and a valley 100 thick at half of a right
    /// angle. The side of the ridge is the line y = 40, that of the valley y = x - 70.71: they
    /// cross at x = 110.71, y = 40, which is 106.57 along the valley.
    #[test]
    fn the_sides_of_a_ridge_and_a_valley_cross() {
        let k = std::f64::consts::FRAC_1_SQRT_2;
        let [ridge, valley] = cross(angle([1.0, 0.0], [k, k]), [40.0, 50.0]);
        assert!((ridge - 110.71).abs() < 0.01, "{ridge}");
        assert!((valley - 106.57).abs() < 0.01, "{valley}");
        // The plate on the valley ends on that of the ridge, 6 mm nearer to it: the outer side
        // of that is y = 46, and the valley crosses it at x = 116.71, y = 46.
        let [r, v] = plates(angle([1.0, 0.0], [k, k]), [40.0, 50.0], 6.0, true);
        assert!((r.inner - 110.71).abs() < 0.01 && (r.skew - 6.0).abs() < 0.01);
        assert!((v.inner - 115.05).abs() < 0.01, "{v:?}");
    }

    /// At a right angle the one that ends on the other ends square.
    #[test]
    fn square_ones_end_square() {
        let [a, b] = plates([0.0, 1.0], [50.0, 40.0], 6.0, true);
        assert_eq!([a.inner, a.skew], [40.0, 0.0]);
        assert_eq!([b.inner, b.skew], [56.0, 0.0]);
    }

    /// Around a corner of 225 degrees both begin a little before their members cross.
    #[test]
    fn around_a_corner_they_meet_in_the_middle() {
        let k = std::f64::consts::FRAC_1_SQRT_2;
        let turn = angle([-k, k], [1.0, 0.0]);
        let [a, b] = plates(turn, [50.0, 40.0], 6.0, true);
        assert!((a.inner - (50.0 - 40.0 / k)).abs() < 0.01, "{a:?}");
        assert!((a.skew + 2.485).abs() < 0.01 && a.skew == b.skew);
    }

    #[test]
    fn ways_come_in_their_order() {
        let k = std::f64::consts::FRAC_1_SQRT_2;
        let all = [
            [1.0, 0.0],
            [k, k],
            [0.0, 1.0],
            [-k, k],
            [-1.0, 0.0],
            [0.0, -1.0],
            [k, -k],
        ];
        let at: Vec<f64> = all.iter().map(|w| turned([1.0, 0.0], *w)).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");
        assert_eq!(turned([0.0, 1.0], [0.0, 1.0]), 0.0);
    }
}
