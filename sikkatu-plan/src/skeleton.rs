// SPDX-License-Identifier: AGPL-3.0-or-later
//! The slopes of a hip roof of one pitch over an outline of any shape whose sides run along
//! x or along y: an L, a T, a U (PR 5.7). Every side of the outline has a slope of its own
//! that goes up from it; a point of the plan belongs to the side it lies nearest to, where
//! the distance is the larger of the two along x and along y. Slopes meet in a hip at an
//! outward corner, in a valley at an inward one and in a ridge half way between two sides
//! that look at each other.
//!
//! The outline is walked inwards from level to level. Between two levels its sides only
//! move, each at the pace of the others, and every corner runs along a diagonal; the levels
//! are where two sides that look at each other meet: half the distance between them. So
//! every corner of a slope is a whole quarter of a millimetre, and the slopes are exact.

use sikkatu_geom::ortho::{minus, or, Raster, Rect};
use sikkatu_geom::{union, Poly, Pt};

/// The parts of a millimetre the slopes are worked out in.
pub const PARTS: i64 = 4;

/// A side of an outline: along x or not, its line, the way inwards along the other axis and
/// its stretch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Side {
    pub along_x: bool,
    pub pos: i64,
    pub inwards: i64,
    pub lo: i64,
    pub hi: i64,
}

impl Side {
    /// The line it moves to `d` further in.
    fn at(&self, d: i64) -> i64 {
        self.pos + self.inwards * d
    }

    /// Whether it looks at `o` across the inside: how far apart they are.
    fn facing(&self, o: &Side) -> Option<i64> {
        let gap = o.pos - self.pos;
        let ok = self.along_x == o.along_x && self.inwards == 1 && o.inwards == -1 && gap > 0;
        ok.then_some(gap)
    }
}

/// The sides of the ring `pts`, counterclockwise: the inside on the left of each.
pub fn sides(pts: &[Pt]) -> Vec<Side> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            if a.y == b.y {
                Side {
                    along_x: true,
                    pos: a.y,
                    inwards: (b.x - a.x).signum(),
                    lo: a.x.min(b.x),
                    hi: a.x.max(b.x),
                }
            } else {
                Side {
                    along_x: false,
                    pos: a.x,
                    inwards: -(b.y - a.y).signum(),
                    lo: a.y.min(b.y),
                    hi: a.y.max(b.y),
                }
            }
        })
        .collect()
}

/// The corner of two sides, one along x and one along y, both `d` further in.
fn corner(a: &Side, b: &Side, d: i64) -> Pt {
    if a.along_x {
        Pt::new(b.at(d), a.at(d))
    } else {
        Pt::new(a.at(d), b.at(d))
    }
}

/// The strips `d` to each side of the sides `all`, and past their ends.
fn strips(all: &[Side], d: i64) -> Vec<Poly> {
    let strip = |s: &Side| {
        if s.along_x {
            Rect::new(s.lo - d, s.pos - d, s.hi + d, s.pos + d).poly()
        } else {
            Rect::new(s.pos - d, s.lo - d, s.pos + d, s.hi + d).poly()
        }
    };
    all.iter().map(strip).collect()
}

/// The outline `ring` with the slits no wider than twice `d` filled; as it is when that
/// closes a court.
pub fn without_slits(ring: &Poly, d: i64) -> Poly {
    let strips = strips(&sides(ring.points()), d);
    let refs: Vec<&Poly> = strips.iter().chain([ring]).collect();
    let ras = Raster::new(&refs, &[]);
    let whole = refs.iter().fold(ras.empty(), |m, p| or(&m, &ras.mask(p)));
    let Some(out) = ras.outline(&whole) else {
        return ring.clone();
    };
    match moved(&out, &sides(out.points()), d).as_slice() {
        [one] => Poly::new(tidy(one)),
        _ => ring.clone(),
    }
}

/// The outline `ring` (counterclockwise, in parts of a millimetre) moved `d` inwards: its
/// pieces, each counterclockwise.
fn moved(ring: &Poly, all: &[Side], d: i64) -> Vec<Poly> {
    let strips = strips(all, d);
    let refs: Vec<&Poly> = strips.iter().chain([ring]).collect();
    let ras = Raster::new(&refs, &[]);
    let mut taken = ras.empty();
    for s in &strips {
        taken = or(&taken, &ras.mask(s));
    }
    let mut left = minus(&ras.mask(ring), &taken);
    let mut out = Vec::new();
    while let Some(k) = left.iter().position(|&on| on) {
        let piece = ras.piece_of(&left, k);
        out.extend(ras.outline(&piece));
        left = minus(&left, &piece);
    }
    out
}

/// The ring without the corners that lie on a straight side.
pub fn tidy(p: &Poly) -> Vec<Pt> {
    let mut v: Vec<Pt> = p.to_ccw().points().to_vec();
    v.dedup();
    while v.len() > 1 && v.first() == v.last() {
        v.pop();
    }
    loop {
        let n = v.len();
        if n < 3 {
            return v;
        }
        let straight = (0..n).find(|&i| {
            let (a, b, c) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
            let x1 = i128::from(b.x - a.x) * i128::from(c.y - b.y);
            let x2 = i128::from(b.y - a.y) * i128::from(c.x - b.x);
            x1 == x2
        });
        match straight {
            Some(i) => {
                v.remove(i);
            }
            None => return v,
        }
    }
}

/// The slopes over the outline `ring`, counterclockwise and in parts of a millimetre: each
/// with the line its side lies on (`pos` before it moves, `lo` and `hi` of no use) and its
/// outline from above. Sides on one line that look the same way have one slope where their
/// slopes meet.
pub fn slopes(ring: &Poly) -> Vec<(Side, Poly)> {
    let all = sides(ring.points());
    let mut levels: Vec<i64> = all
        .iter()
        .flat_map(|a| all.iter().filter_map(|b| a.facing(b)))
        .map(|gap| gap / 2)
        .collect();
    levels.push(0);
    levels.sort_unstable();
    levels.dedup();
    let mut parts: Vec<(Side, Vec<Poly>)> = Vec::new();
    for pair in levels.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let mid = (from + to) / 2;
        for piece in moved(ring, &all, mid) {
            let now: Vec<Side> = sides(piece.points())
                .into_iter()
                .map(|s| Side {
                    pos: s.pos - s.inwards * mid,
                    ..s
                })
                .collect();
            let n = now.len();
            for i in 0..n {
                let (before, s, after) = (&now[(i + n - 1) % n], &now[i], &now[(i + 1) % n]);
                let quad = vec![
                    corner(before, s, from),
                    corner(s, after, from),
                    corner(s, after, to),
                    corner(before, s, to),
                ];
                let quad = Poly::new(tidy(&Poly::new(quad)));
                if quad.len() < 3 || quad.area() == 0 {
                    continue;
                }
                let foot = Side { lo: 0, hi: 0, ..*s };
                match parts.iter_mut().find(|(f, _)| *f == foot) {
                    Some((_, v)) => v.push(quad),
                    None => parts.push((foot, vec![quad])),
                }
            }
        }
    }
    let mut out = Vec::new();
    for (foot, polys) in parts {
        for p in joined(polys) {
            out.push((foot, p));
        }
    }
    out
}

/// The parts joined where they share a side.
fn joined(parts: Vec<Poly>) -> Vec<Poly> {
    let mut out: Vec<Poly> = Vec::new();
    for p in parts {
        let mut p = p;
        loop {
            let hit = out.iter().enumerate().find_map(|(i, q)| {
                let r = union(q, &p).ok()?;
                (r.shapes.len() == 1).then(|| (i, r.shapes[0].outer.clone()))
            });
            match hit {
                Some((i, whole)) => {
                    out.remove(i);
                    p = Poly::new(tidy(&whole));
                }
                None => break,
            }
        }
        out.push(p);
    }
    out
}

/// How far inside the outline of `all` the point lies: the distance to its nearest side, the
/// larger of the two along x and along y; below zero outside.
pub fn depth(all: &[Side], q: (i64, i64)) -> i64 {
    let far = |s: &Side| {
        let (along, across) = if s.along_x { (q.0, q.1) } else { (q.1, q.0) };
        let past = (s.lo - along).max(along - s.hi).max(0);
        past.max((across - s.pos).abs())
    };
    let d = all.iter().map(far).min().unwrap_or(0);
    // Inside: an odd number of the sides along y lie to the left, half a millimetre above.
    let crossed = all
        .iter()
        .filter(|s| !s.along_x && s.lo <= q.1 && q.1 < s.hi && s.pos < q.0)
        .count();
    if crossed % 2 == 1 {
        d
    } else {
        -d
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::SplitMix64;

    fn ring(pts: &[(i64, i64)]) -> Poly {
        Poly::new(
            pts.iter()
                .map(|&(x, y)| Pt::new(x * PARTS, y * PARTS))
                .collect(),
        )
    }

    fn holds(p: &Poly, q: Pt) -> bool {
        p.contains(q)
    }

    /// The nearest side and the slope found agree, and the slopes cover the outline once.
    fn checked(r: &Poly) -> Vec<(Side, Poly)> {
        let out = slopes(r);
        let area: i128 = out.iter().map(|(_, p)| p.area()).sum();
        // Diagonals through odd parts leave half a square part here and there.
        assert_eq!(area, r.area(), "the slopes cover {:?}", r.points());
        let all = sides(r.points());
        for (foot, p) in &out {
            for q in p.points() {
                let d = (if foot.along_x { q.y } else { q.x } - foot.pos) * foot.inwards;
                assert_eq!(d, depth(&all, (q.x, q.y)).abs(), "{foot:?} {q:?}");
            }
        }
        out
    }

    #[test]
    fn an_l_of_equal_wings() {
        let r = ring(&[
            (0, 0),
            (10000, 0),
            (10000, 5000),
            (5000, 5000),
            (5000, 10000),
            (0, 10000),
        ]);
        let s = checked(&r);
        // Two triangles at the ends of the wings, four slopes along them.
        let mut corners: Vec<usize> = s.iter().map(|(_, p)| p.len()).collect();
        corners.sort_unstable();
        assert_eq!(corners, [3, 3, 4, 4, 4, 4]);
        // The ridges meet in the middle of the corner: nothing is deeper than half a wing.
        let deep = |(f, p): &(Side, Poly)| {
            let of = |q: &Pt| (if f.along_x { q.y } else { q.x } - f.pos) * f.inwards;
            p.points().iter().map(of).max()
        };
        assert_eq!(s.iter().filter_map(deep).max(), Some(2500 * PARTS));
    }

    #[test]
    fn a_slit_is_filled_and_a_yard_is_not() {
        let l = ring(&[
            (0, 0),
            (9000, 0),
            (9000, 4000),
            (4000, 4000),
            (4000, 9000),
            (0, 9000),
        ]);
        assert_eq!(without_slits(&l, 300 * PARTS).area(), l.area());
        let with = |deep: i64, wide: i64| {
            ring(&[
                (0, 0),
                (9000, 0),
                (9000, 5000),
                (9000 - deep, 5000),
                (9000 - deep, 5000 + wide),
                (9000, 5000 + wide),
                (9000, 9000),
                (0, 9000),
            ])
        };
        let whole = ring(&[(0, 0), (9000, 0), (9000, 9000), (0, 9000)]);
        assert_eq!(without_slits(&with(2000, 500), 300 * PARTS), whole);
        let court = with(2000, 700);
        assert_eq!(without_slits(&court, 300 * PARTS).area(), court.area());
    }

    #[test]
    fn a_thousand_outlines() {
        let mut rng = SplitMix64::new(7);
        let mut seen = 0;
        while seen < 1000 {
            // A few rectangles on a coarse lattice, their union when it is one ring.
            let n = 1 + (rng.next_u64() % 4) as usize;
            let polys: Vec<Poly> = (0..n)
                .map(|_| {
                    let x = (rng.next_u64() % 12) as i64 * 700;
                    let y = (rng.next_u64() % 12) as i64 * 700;
                    let w = 1300 + (rng.next_u64() % 9) as i64 * 900;
                    let h = 1300 + (rng.next_u64() % 9) as i64 * 900;
                    Rect::new(x * PARTS, y * PARTS, (x + w) * PARTS, (y + h) * PARTS).poly()
                })
                .collect();
            let refs: Vec<&Poly> = polys.iter().collect();
            let ras = Raster::new(&refs, &[]);
            let mut m = ras.empty();
            for p in &polys {
                m = or(&m, &ras.mask(p));
            }
            let Some(o) = ras.outline(&m) else { continue };
            seen += 1;
            let s = checked(&o);
            // A point of every slope at random lies nearest its side.
            let all = sides(o.points());
            for (f, p) in &s {
                let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
                for q in p.points() {
                    x0 = x0.min(q.x);
                    y0 = y0.min(q.y);
                    x1 = x1.max(q.x);
                    y1 = y1.max(q.y);
                }
                for _ in 0..6 {
                    let q = Pt::new(
                        x0 + (rng.next_u64() % (x1 - x0) as u64) as i64,
                        y0 + (rng.next_u64() % (y1 - y0) as u64) as i64,
                    );
                    if holds(p, q) {
                        let d = (if f.along_x { q.y } else { q.x } - f.pos) * f.inwards;
                        assert_eq!(d, depth(&all, (q.x, q.y)), "{f:?} {q:?}");
                    }
                }
            }
        }
    }
}
