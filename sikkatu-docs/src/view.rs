// SPDX-License-Identifier: AGPL-3.0-or-later
//! What is seen of bodies in space from one side (PR 5.7): the edges no other body hides, and
//! where a plane cuts them, the outline of the cut. A drawing of a joint is made of the bodies
//! themselves, so its views never say different things.

use std::collections::BTreeSet;

use sikkatu_model::solid::{cross, dot, normal, sub, unit, Solid, P3};

pub type P2 = [f64; 2];

/// Where one looks from: `right` and `up` lie on the paper, what is nearer to the eye is
/// farther along the third way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub from: P3,
    pub right: P3,
    pub up: P3,
}

impl Eye {
    pub fn new(from: P3, right: P3, up: P3) -> Eye {
        let right = unit(right);
        // As upright as it can be beside the first.
        let up = unit(sub(up, right.map(|v| v * dot(up, right))));
        Eye { from, right, up }
    }

    /// From above one corner: every edge along an axis is seen at a slant.
    pub fn aslant(from: P3, side: P2) -> Eye {
        let [x, y] = side;
        let right = unit([-y, x, 0.0]);
        let flat = unit([x, y, 0.0]);
        // As much from above as a sine of 0.5 is.
        let (sin, cos) = (0.5, 0.75f64.sqrt());
        Eye {
            from,
            right,
            up: [-flat[0] * sin, -flat[1] * sin, cos],
        }
    }

    pub fn toward(&self) -> P3 {
        cross(self.right, self.up)
    }

    /// A way as it goes on the paper.
    pub fn across(&self, way: P3) -> P2 {
        [dot(way, self.right), dot(way, self.up)]
    }

    /// On the paper, and how near to the eye.
    pub fn see(&self, p: P3) -> P3 {
        let d = sub(p, self.from);
        [dot(d, self.right), dot(d, self.up), dot(d, self.toward())]
    }

    pub fn flat(&self, p: P3) -> P2 {
        let [x, y, _] = self.see(p);
        [x, y]
    }
}

/// A line on the paper, of the body with this number; `cut`: the plane goes through there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub a: P2,
    pub b: P2,
    pub of: usize,
    pub cut: bool,
}

/// What one sees: the lines, and the outlines of what is cut, by the body.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub strokes: Vec<Stroke>,
    pub cuts: Vec<(usize, Vec<P2>)>,
    faces: Vec<(usize, Face)>,
}

impl Seen {
    /// The body that is seen at a point of the paper, and how near to the eye it is there.
    pub fn front(&self, p: P2) -> Option<(usize, f64)> {
        let here = |(n, f): &(usize, Face)| {
            let inside = (0..2).all(|k| f.lo[k] <= p[k] && p[k] <= f.hi[k]);
            (inside && f.holds(p)).then(|| (*n, f.near(p)))
        };
        let all = self.faces.iter().filter_map(here);
        all.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
    }

    /// Whether nothing stands between the eye and a point, that the eye sees so on the paper
    /// and so near.
    pub fn shows(&self, [x, y, near]: P3) -> bool {
        self.front([x, y]).is_none_or(|(_, z)| z <= near + BEHIND)
    }
}

/// Things nearer to each other than this are at one place.
const NEAR: f64 = 0.02;
/// A face hides a line that is so much farther away; bodies touch each other to a millimetre.
const BEHIND: f64 = 1.1;
/// Shorter lines are not drawn.
const LEAST: f64 = 1.5;

/// A face as it is seen, with its box and its plane: how near it is over a point.
#[derive(Clone, Debug, PartialEq)]
struct Face {
    ring: Vec<P2>,
    lo: P2,
    hi: P2,
    slope: P3,
}

impl Face {
    fn new(points: &[P3]) -> Option<Face> {
        let n = normal(points);
        // Seen from its edge it hides nothing.
        if n[2].abs() <= 1e-6 * dot(n, n).sqrt() || points.len() < 3 {
            return None;
        }
        let ring: Vec<P2> = points.iter().map(|p| [p[0], p[1]]).collect();
        let of =
            |k: usize, f: fn(f64, f64) -> f64, from: f64| ring.iter().map(|p| p[k]).fold(from, f);
        let p = points[0];
        let (a, b) = (-n[0] / n[2], -n[1] / n[2]);
        Some(Face {
            lo: [of(0, f64::min, f64::MAX), of(1, f64::min, f64::MAX)],
            hi: [of(0, f64::max, f64::MIN), of(1, f64::max, f64::MIN)],
            slope: [a, b, p[2] - a * p[0] - b * p[1]],
            ring,
        })
    }

    fn near(&self, p: P2) -> f64 {
        self.slope[0] * p[0] + self.slope[1] * p[1] + self.slope[2]
    }

    /// Whether a point is well inside it, not on its outline.
    fn holds(&self, p: P2) -> bool {
        let mut inside = false;
        for (i, a) in self.ring.iter().enumerate() {
            let b = self.ring[(i + 1) % self.ring.len()];
            let d = [b[0] - a[0], b[1] - a[1]];
            let e = [p[0] - a[0], p[1] - a[1]];
            let long = d[0] * d[0] + d[1] * d[1];
            let k = if long > 0.0 {
                ((d[0] * e[0] + d[1] * e[1]) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let off = [e[0] - k * d[0], e[1] - k * d[1]];
            if off[0] * off[0] + off[1] * off[1] < NEAR * NEAR {
                return false;
            }
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = a[0] + (p[1] - a[1]) * d[0] / d[1];
                if x > p[0] {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// The parts of the way from `a` to `b` it hides, from nought to one.
    fn hides(&self, a: P3, b: P3, out: &mut Vec<[f64; 2]>) {
        for k in 0..2 {
            let (lo, hi) = (a[k].min(b[k]), a[k].max(b[k]));
            if hi < self.lo[k] || lo > self.hi[k] {
                return;
            }
        }
        let d = [b[0] - a[0], b[1] - a[1]];
        let mut at = vec![0.0, 1.0];
        for (i, p) in self.ring.iter().enumerate() {
            let q = self.ring[(i + 1) % self.ring.len()];
            let e = [q[0] - p[0], q[1] - p[1]];
            let turn = d[0] * e[1] - d[1] * e[0];
            if turn.abs() < 1e-12 {
                continue;
            }
            let f = [p[0] - a[0], p[1] - a[1]];
            let t = (f[0] * e[1] - f[1] * e[0]) / turn;
            let u = (f[0] * d[1] - f[1] * d[0]) / turn;
            if (0.0..=1.0).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u) {
                at.push(t);
            }
        }
        at.sort_by(f64::total_cmp);
        let on = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
        // How much nearer than the line the face is.
        let over = |t: f64| self.near(on(t)) - (a[2] + (b[2] - a[2]) * t);
        for w in at.windows(2) {
            let (t, u) = (w[0], w[1]);
            if u - t < 1e-9 || !self.holds(on((t + u) / 2.0)) {
                continue;
            }
            let (x, y) = (over(t) - BEHIND, over(u) - BEHIND);
            match (x > 0.0, y > 0.0) {
                (true, true) => out.push([t, u]),
                (false, false) => {}
                (true, false) => out.push([t, t + (u - t) * x / (x - y)]),
                (false, true) => out.push([t + (u - t) * x / (x - y), u]),
            }
        }
    }
}

/// The part of a face on the far side of the plane at the eye's distance `at`.
fn beyond(face: &[P3], at: f64) -> Vec<P3> {
    let mut out: Vec<P3> = Vec::new();
    for (i, a) in face.iter().enumerate() {
        let b = face[(i + 1) % face.len()];
        let (x, y) = (a[2] - at, b[2] - at);
        if x <= 0.0 {
            out.push(*a);
        }
        if (x < 0.0 && y > 0.0) || (x > 0.0 && y < 0.0) {
            let k = x / (x - y);
            out.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, at]);
        }
    }
    out
}

/// The outlines of a body where the plane goes through it.
fn section(faces: &[Vec<P3>], at: f64) -> Vec<Vec<P2>> {
    let mut ways: Vec<[P2; 2]> = Vec::new();
    for face in faces {
        let mut on: Vec<P2> = Vec::new();
        for (i, a) in face.iter().enumerate() {
            let b = face[(i + 1) % face.len()];
            let (x, y) = (a[2] - at, b[2] - at);
            if (x < 0.0) != (y < 0.0) {
                let k = x / (x - y);
                on.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
            }
        }
        let n = normal(face);
        // Along the line where the two planes meet every second stretch is inside.
        let along = [-n[1], n[0]];
        on.sort_by(|p, q| {
            let of = |p: &P2| p[0] * along[0] + p[1] * along[1];
            of(p).total_cmp(&of(q))
        });
        ways.extend(on.as_chunks::<2>().0);
    }
    let near = |p: P2, q: P2| (p[0] - q[0]).abs() < NEAR && (p[1] - q[1]).abs() < NEAR;
    ways.retain(|w| !near(w[0], w[1]));
    let mut out = Vec::new();
    while let Some([from, mut to]) = ways.pop() {
        let mut ring = vec![from];
        while !near(from, to) {
            ring.push(to);
            let next = ways.iter().position(|w| near(w[0], to) || near(w[1], to));
            let Some(k) = next else { break };
            let w = ways.swap_remove(k);
            to = if near(w[0], to) { w[1] } else { w[0] };
        }
        if ring.len() > 2 {
            out.push(straight(ring));
        }
    }
    out
}

/// Without the corners that lie on a straight side.
fn straight(ring: Vec<P2>) -> Vec<P2> {
    let n = ring.len();
    let bends = |i: usize| {
        let (a, p, b) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let (d, e) = ([p[0] - a[0], p[1] - a[1]], [b[0] - p[0], b[1] - p[1]]);
        let turn = d[0] * e[1] - d[1] * e[0];
        let long = ((d[0] * d[0] + d[1] * d[1]) * (e[0] * e[0] + e[1] * e[1])).sqrt();
        turn.abs() > 1e-4 * long
    };
    let keep: Vec<P2> = (0..n).filter(|i| bends(*i)).map(|i| ring[i]).collect();
    if keep.len() > 2 {
        keep
    } else {
        ring
    }
}

/// The part of a body on the inner side of the plane through `at` that `out` looks out of.
pub fn inside(s: &Solid, at: P3, out: P3) -> Solid {
    let right = if out[2].abs() > 0.5 {
        [1.0, 0.0, 0.0]
    } else {
        unit([-out[1], out[0], 0.0])
    };
    let eye = Eye::new(at, right, cross(out, right));
    let seen = s.moved(|p| eye.see(p));
    let back = |p: P3| {
        let of = |k: usize| at[k] + eye.right[k] * p[0] + eye.up[k] * p[1] + eye.toward()[k] * p[2];
        [of(0), of(1), of(2)]
    };
    let all = |f: &dyn Fn(f64) -> bool| seen.faces.iter().flatten().all(|p| f(p[2]));
    if all(&|z| z <= 1e-6) {
        return s.clone();
    }
    let mut out = Solid::default();
    if all(&|z| z >= -1e-6) {
        return out;
    }
    for f in &seen.faces {
        let f = beyond(f, 0.0);
        if f.len() > 2 {
            out.faces.push(f.into_iter().map(back).collect());
        }
    }
    for ring in section(&seen.faces, 0.0) {
        let lid: Vec<P3> = ring.iter().map(|p| back([p[0], p[1], 0.0])).collect();
        let next = |i: usize| lid[(i + 1) % lid.len()];
        out.edges
            .extend(lid.iter().enumerate().map(|(i, p)| [*p, next(i)]));
        out.faces.push(lid);
    }
    for [a, b] in &seen.edges {
        let (mut a, mut b) = (*a, *b);
        if a[2] > -1e-6 && b[2] > -1e-6 {
            continue;
        }
        if a[2] > 0.0 || b[2] > 0.0 {
            let k = a[2] / (a[2] - b[2]);
            let mid = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
            if a[2] > 0.0 {
                a = mid;
            } else {
                b = mid;
            }
        }
        out.edges.push([back(a), back(b)]);
    }
    out
}

/// What `eye` sees of `bodies`; with `cut` everything nearer than the plane through that
/// distance is taken away. Of what is farther than `deep` behind it nothing is drawn.
pub fn look(bodies: &[Solid], eye: &Eye, cut: Option<f64>, deep: f64) -> Seen {
    let mut out = Seen::default();
    let mut faces: Vec<(usize, Face)> = Vec::new();
    // The edges with their body; those of the cut come first.
    let mut edges: Vec<(P3, P3, usize)> = Vec::new();
    let front = cut.unwrap_or(f64::MAX);
    for (n, s) in bodies.iter().enumerate() {
        let seen = s.moved(|p| eye.see(p));
        let far = seen.faces.iter().flatten();
        let (lo, hi) = far.fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[2]), b.max(p[2])));
        if lo > front || cut.is_some() && hi < front - deep {
            continue;
        }
        if hi > front && lo < front {
            for ring in section(&seen.faces, front) {
                for (i, a) in ring.iter().enumerate() {
                    let b = ring[(i + 1) % ring.len()];
                    out.strokes.push(Stroke {
                        a: *a,
                        b,
                        of: n,
                        cut: true,
                    });
                }
                let lid: Vec<P3> = ring.iter().map(|p| [p[0], p[1], front]).collect();
                faces.extend(Face::new(&lid).map(|f| (n, f)));
                out.cuts.push((n, ring));
            }
        }
        for f in &seen.faces {
            let f = if hi > front {
                beyond(f, front)
            } else {
                f.clone()
            };
            faces.extend(Face::new(&f).map(|f| (n, f)));
        }
        for [a, b] in &seen.edges {
            let (mut a, mut b) = (*a, *b);
            if a[2] > front && b[2] > front {
                continue;
            }
            if a[2] > front || b[2] > front {
                let k = (front - a[2]) / (b[2] - a[2]);
                let mid = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, front];
                if a[2] > front {
                    a = mid;
                } else {
                    b = mid;
                }
            }
            edges.push((a, b, n));
        }
    }
    let mut told: BTreeSet<[i64; 4]> = BTreeSet::new();
    let key = |a: P2, b: P2| {
        let [p, q] = [a, b].map(|p| p.map(|v| (v * 20.0).round() as i64));
        let (p, q) = if p <= q { (p, q) } else { (q, p) };
        [p[0], p[1], q[0], q[1]]
    };
    for s in &out.strokes {
        told.insert(key(s.a, s.b));
    }
    for (a, b, n) in edges {
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if long < LEAST {
            continue;
        }
        let mut hidden: Vec<[f64; 2]> = Vec::new();
        for (_, f) in &faces {
            f.hides(a, b, &mut hidden);
        }
        hidden.sort_by(|x, y| x[0].total_cmp(&y[0]));
        let mut from = 0.0f64;
        hidden.push([1.0, 1.0]);
        for [t, u] in hidden {
            if (t - from) * long > LEAST {
                let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
                let (p, q) = (at(from), at(t));
                if told.insert(key(p, q)) {
                    out.strokes.push(Stroke {
                        a: p,
                        b: q,
                        of: n,
                        cut: false,
                    });
                }
            }
            from = from.max(u);
        }
    }
    out.faces = faces;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye() -> Eye {
        // From the south: X to the right, Z up, the eye on the side of small Y.
        Eye::new([0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0])
    }

    fn long(s: &Seen, of: usize) -> f64 {
        let mine = s.strokes.iter().filter(|x| x.of == of);
        mine.map(|x| {
            let d = [x.a[0] - x.b[0], x.a[1] - x.b[1]];
            (d[0] * d[0] + d[1] * d[1]).sqrt()
        })
        .sum()
    }

    #[test]
    fn a_box_hides_what_is_behind_it() {
        let near = Solid::upright([0.0, 0.0, 0.0], [100.0, 50.0, 100.0]);
        let far = Solid::upright([50.0, 60.0, 50.0], [200.0, 100.0, 150.0]);
        let s = look(&[near.clone(), far.clone()], &eye(), None, 0.0);
        assert_eq!(long(&s, 0), 400.0);
        // Its lower left corner is behind the first one: 50 of the left side, 50 of the lower.
        assert!(
            (long(&s, 1) - (500.0 - 100.0)).abs() < 0.1,
            "{}",
            long(&s, 1)
        );
        // Cut between the two only the farther one is left, whole.
        let s = look(&[near.clone(), far.clone()], &eye(), Some(-55.0), 1e6);
        assert_eq!((long(&s, 0), long(&s, 1)), (0.0, 500.0));
        // Cut through the first one: its outline is a cut.
        let s = look(&[near, far], &eye(), Some(-20.0), 30.0);
        assert_eq!(s.cuts.len(), 1);
        assert!(s.strokes.iter().all(|x| x.of == 0 && x.cut));
    }

    #[test]
    fn a_cut_through_a_channel_has_all_its_corners() {
        // A U open upwards, 100 wide, 50 high, 10 thick, along Y.
        let u = [
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 50.0],
            [90.0, 50.0],
            [90.0, 10.0],
            [10.0, 10.0],
            [10.0, 50.0],
            [0.0, 50.0],
        ];
        let face: Vec<P3> = u.iter().map(|[x, z]| [*x, 0.0, *z]).collect();
        let s = Solid::pushed(&face, [0.0, 300.0, 0.0]);
        let seen = look(&[s], &eye(), Some(-100.0), 1e6);
        assert_eq!(seen.cuts.len(), 1);
        assert_eq!(seen.cuts[0].1.len(), 8);
        let sum: f64 = 100.0 + 50.0 + 50.0 + 10.0 + 10.0 + 40.0 + 40.0 + 80.0;
        assert!((long(&seen, 0) - sum).abs() < 0.1);
    }

    #[test]
    fn a_body_is_broken_off_at_a_plane() {
        let b = Solid::upright([0.0; 3], [100.0, 50.0, 20.0]);
        let s = inside(&b, [60.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert!(
            (s.volume() - 60.0 * 50.0 * 20.0).abs() < 1e-6,
            "{}",
            s.volume()
        );
        assert_eq!(s.faces.len(), 6);
        // From below: what is left lies over the plane.
        let s = inside(&b, [0.0, 0.0, 5.0], [0.0, 0.0, -1.0]);
        assert!((s.volume() - 100.0 * 50.0 * 15.0).abs() < 1e-6);
        assert_eq!(inside(&b, [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]).faces.len(), 0);
        assert_eq!(inside(&b, [200.0, 0.0, 0.0], [1.0, 0.0, 0.0]), b);
    }

    #[test]
    fn what_stands_in_front_is_told() {
        let near = Solid::upright([0.0, 0.0, 0.0], [100.0, 50.0, 100.0]);
        let far = Solid::upright([50.0, 60.0, 50.0], [200.0, 100.0, 150.0]);
        let s = look(&[near, far], &eye(), None, 0.0);
        assert_eq!(s.front([75.0, 75.0]).map(|f| f.0), Some(0));
        assert_eq!(s.front([150.0, 75.0]).map(|f| f.0), Some(1));
        assert_eq!(s.front([150.0, 20.0]), None);
        // On the front side of the farther one: behind the nearer one, or beside it.
        assert!(!s.shows([75.0, 75.0, -60.0]) && s.shows([150.0, 75.0, -60.0]));
    }

    #[test]
    fn seen_from_above_a_corner_three_sides_show() {
        let b = Solid::upright([0.0; 3], [100.0, 100.0, 100.0]);
        let e = Eye::aslant([0.0; 3], [1.0, 0.7]);
        let s = look(&[b], &e, None, 0.0);
        // Nine of the twelve edges.
        assert_eq!(s.strokes.len(), 9, "{:#?}", s.strokes);
    }
}
