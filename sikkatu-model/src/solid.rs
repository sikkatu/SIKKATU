// SPDX-License-Identifier: AGPL-3.0-or-later
//! Bodies with flat sides in space, mm: a board cut at an angle, a channel, a steel plate. The
//! members of the frame of a roof and what holds them together are told as such bodies
//! ([`crate::rafters::bodies`]) to the drawings, to `model.ifc` and to the check.

/// A point, or a way from one to another.
pub type P3 = [f64; 3];

pub fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: P3, k: f64) -> P3 {
    a.map(|v| v * k)
}

pub fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn length(a: P3) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: P3) -> P3 {
    let l = length(a);
    if l > 0.0 {
        scale(a, 1.0 / l)
    } else {
        a
    }
}

/// Twice the area of a flat outline, along its normal (Newell).
pub fn normal(face: &[P3]) -> P3 {
    let mut out = [0.0; 3];
    for (i, a) in face.iter().enumerate() {
        out = add(out, cross(*a, face[(i + 1) % face.len()]));
    }
    out
}

/// The outlines of the room that upright rectangles take together, each told by its two
/// corners.
pub fn around(all: &[[f64; 4]]) -> Vec<Vec<[f64; 2]>> {
    let cuts = |k: usize| {
        let mut v: Vec<f64> = all.iter().flat_map(|r| [r[k], r[k + 2]]).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        v
    };
    let (xs, ys) = (cuts(0), cuts(1));
    let (n, m) = (xs.len() - 1, ys.len() - 1);
    let taken = |i: usize, j: usize| {
        if i >= n || j >= m {
            return false;
        }
        let (x, y) = ((xs[i] + xs[i + 1]) / 2.0, (ys[j] + ys[j + 1]) / 2.0);
        all.iter()
            .any(|r| r[0] < x && x < r[2] && r[1] < y && y < r[3])
    };
    // The sides of the cells with what is taken on their left only, from corner to corner.
    let mut ways: Vec<[[usize; 2]; 2]> = Vec::new();
    for i in 0..=n {
        for j in 0..=m {
            let below = j > 0 && taken(i, j - 1);
            let left = i > 0 && taken(i - 1, j);
            match (taken(i, j), below) {
                (true, false) if i < n => ways.push([[i, j], [i + 1, j]]),
                (false, true) if i < n => ways.push([[i + 1, j], [i, j]]),
                _ => {}
            }
            match (taken(i, j), left) {
                (true, false) if j < m => ways.push([[i, j + 1], [i, j]]),
                (false, true) if j < m => ways.push([[i, j], [i, j + 1]]),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    while let Some([from, mut to]) = ways.pop() {
        let mut ring = vec![from];
        while to != from {
            ring.push(to);
            let Some(k) = ways.iter().position(|w| w[0] == to) else {
                break;
            };
            to = ways.swap_remove(k)[1];
        }
        // Without the corners on a straight side.
        let len = ring.len();
        let bends = |k: &usize| {
            let (a, b) = (ring[(k + len - 1) % len], ring[(k + 1) % len]);
            a[0] != b[0] && a[1] != b[1]
        };
        let keep = (0..len)
            .filter(bends)
            .map(|k| [xs[ring[k][0]], ys[ring[k][1]]]);
        out.push(keep.collect());
    }
    out
}

/// Whether a point of the plane of a flat outline, whose normal is `n`, is inside that.
fn covers(face: &[P3], n: P3, p: P3) -> bool {
    // As it is seen along the axis it is turned to the most.
    let k = (0..3).fold(0, |k, i| if n[i].abs() > n[k].abs() { i } else { k });
    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
    let mut inside = false;
    for (i, a) in face.iter().enumerate() {
        let b = face[(i + 1) % face.len()];
        if (a[v] > p[v]) != (b[v] > p[v]) {
            let at = a[u] + (b[u] - a[u]) * (p[v] - a[v]) / (b[v] - a[v]);
            inside ^= p[u] < at;
        }
    }
    inside
}

/// A body: its flat sides and the edges it is drawn by.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solid {
    pub faces: Vec<Vec<P3>>,
    pub edges: Vec<[P3; 2]>,
}

impl Solid {
    /// The body between two outlines with as many corners, each joined to that of the other by a
    /// straight edge; its sides have to be flat.
    pub fn between(a: &[P3], b: &[P3]) -> Solid {
        assert_eq!(a.len(), b.len(), "outlines of one body");
        let n = a.len();
        let mut out = Solid::default();
        let mut put = |face: Vec<P3>| {
            if length(normal(&face)) > 1e-6 {
                out.faces.push(face);
            }
        };
        put(a.iter().rev().copied().collect());
        put(b.to_vec());
        for i in 0..n {
            let j = (i + 1) % n;
            put(vec![a[i], a[j], b[j], b[i]]);
        }
        let mut edge = |p: P3, q: P3| {
            if length(sub(p, q)) > 1e-6 {
                out.edges.push([p, q]);
            }
        };
        for i in 0..n {
            let j = (i + 1) % n;
            edge(a[i], a[j]);
            edge(b[i], b[j]);
            edge(a[i], b[i]);
        }
        out
    }

    /// A flat outline pushed through space.
    pub fn pushed(face: &[P3], by: P3) -> Solid {
        let there: Vec<P3> = face.iter().map(|p| add(*p, by)).collect();
        Solid::between(face, &there)
    }

    /// A box between two corners, along the axes.
    pub fn upright(lo: P3, hi: P3) -> Solid {
        let [x0, y0, z0] = lo;
        let face = [
            [x0, y0, z0],
            [hi[0], y0, z0],
            [hi[0], hi[1], z0],
            [x0, hi[1], z0],
        ];
        Solid::pushed(&face, [0.0, 0.0, hi[2] - z0])
    }

    /// The same body elsewhere.
    pub fn moved(&self, to: impl Fn(P3) -> P3) -> Solid {
        Solid {
            faces: self
                .faces
                .iter()
                .map(|f| f.iter().map(|p| to(*p)).collect())
                .collect(),
            edges: self.edges.iter().map(|e| e.map(&to)).collect(),
        }
    }

    /// Without the edges both ends of which `hidden` tells: where two halves of one body meet.
    pub fn joined(mut self, hidden: impl Fn(P3) -> bool) -> Solid {
        self.edges.retain(|e| !(hidden(e[0]) && hidden(e[1])));
        self
    }

    /// Its two opposite corners along the axes.
    pub fn reach(&self) -> (P3, P3) {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in self.faces.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    /// Whether a point is inside: a ray from it leaves the body as often as it is told by an odd
    /// number. The corners are told by tenths of a millimetre, so that the sides do not meet to
    /// the last digit, and a ray that goes right through an edge may miss both of them: where two
    /// rays do not agree a third one tells.
    pub fn holds(&self, p: P3) -> bool {
        // Along no side and no edge a body of a house may have.
        const RAYS: [P3; 3] = [
            [0.361_7, 0.482_9, 0.797_5],
            [-0.812_3, 0.274_1, 0.514_7],
            [0.551_9, -0.713_3, 0.432_1],
        ];
        let odd = |ray: P3| {
            let through = |f: &&Vec<P3>| {
                let n = normal(f);
                let steep = dot(n, ray);
                if steep.abs() < 1e-9 {
                    return false;
                }
                let t = dot(n, sub(f[0], p)) / steep;
                t > 0.0 && covers(f, n, add(p, scale(ray, t)))
            };
            self.faces.iter().filter(through).count() % 2 == 1
        };
        let one = odd(RAYS[0]);
        if odd(RAYS[1]) == one {
            one
        } else {
            odd(RAYS[2])
        }
    }

    /// Whether a point is inside with a box around it that goes `r` mm from it every way.
    pub fn holds_well(&self, p: P3, r: f64) -> bool {
        let corner =
            |i: usize| -> P3 { [0, 1, 2].map(|k| p[k] + if i >> k & 1 == 0 { r } else { -r }) };
        self.holds(p) && (0..8).all(|i| self.holds(corner(i)))
    }

    /// Where the way from `a` to `b` goes through its sides: parts of that way.
    pub fn crossed(&self, a: P3, b: P3) -> Vec<f64> {
        let way = sub(b, a);
        let at = |f: &Vec<P3>| {
            let n = normal(f);
            let steep = dot(n, way);
            if steep.abs() <= 1e-9 * length(n) * length(way) {
                return None;
            }
            let t = dot(n, sub(f[0], a)) / steep;
            ((0.0..=1.0).contains(&t) && covers(f, n, add(a, scale(way, t)))).then_some(t)
        };
        let mut all: Vec<f64> = self.faces.iter().filter_map(at).collect();
        all.sort_by(f64::total_cmp);
        all
    }

    /// The lines along which the plane through `at`, square to `out`, cuts its sides.
    pub fn sliced(&self, at: P3, out: P3) -> Vec<[P3; 2]> {
        let mut lines = Vec::new();
        for f in &self.faces {
            let along = cross(normal(f), out);
            let mut on: Vec<P3> = Vec::new();
            for (i, a) in f.iter().enumerate() {
                let b = f[(i + 1) % f.len()];
                let (s, t) = (dot(sub(*a, at), out), dot(sub(b, at), out));
                if (s >= 0.0) != (t >= 0.0) {
                    on.push(add(*a, scale(sub(b, *a), s / (s - t))));
                }
            }
            on.sort_by(|a, b| dot(*a, along).total_cmp(&dot(*b, along)));
            lines.extend(on.as_chunks().0);
        }
        lines
    }

    /// The outlines of the cut along that plane, without the corners on a straight side.
    pub fn section(&self, at: P3, out: P3) -> Vec<Vec<P3>> {
        /// Points nearer to each other than this are one.
        const NEAR: f64 = 0.02;
        let near = |p: P3, q: P3| length(sub(p, q)) < NEAR;
        let mut ways = self.sliced(at, out);
        ways.retain(|[a, b]| !near(*a, *b));
        let mut rings = Vec::new();
        while let Some([from, mut to]) = ways.pop() {
            let mut ring = vec![from];
            while !near(from, to) {
                ring.push(to);
                let next = ways.iter().position(|w| near(w[0], to) || near(w[1], to));
                let Some(k) = next else { break };
                let w = ways.swap_remove(k);
                to = if near(w[0], to) { w[1] } else { w[0] };
            }
            let n = ring.len();
            let bends = |i: &usize| {
                let p = ring[*i];
                let (d, e) = (sub(p, ring[(i + n - 1) % n]), sub(ring[(i + 1) % n], p));
                length(cross(d, e)) > 1e-4 * length(d) * length(e)
            };
            let keep: Vec<P3> = (0..n).filter(bends).map(|i| ring[i]).collect();
            if keep.len() > 2 {
                rings.push(keep);
            }
        }
        rings
    }

    /// What is left of it on the inner side of the plane through `at` that `out` looks out of.
    pub fn inside(&self, at: P3, out: P3) -> Solid {
        let far = |p: P3| dot(sub(p, at), out);
        let all = |f: &dyn Fn(f64) -> bool| self.faces.iter().flatten().all(|p| f(far(*p)));
        if all(&|d| d <= 1e-6) {
            return self.clone();
        }
        let mut left = Solid::default();
        if all(&|d| d >= -1e-6) {
            return left;
        }
        let through = |a: P3, b: P3| add(a, scale(sub(b, a), far(a) / (far(a) - far(b))));
        for f in &self.faces {
            let mut ring = Vec::new();
            for (i, a) in f.iter().enumerate() {
                let b = f[(i + 1) % f.len()];
                if far(*a) <= 0.0 {
                    ring.push(*a);
                }
                if far(*a) * far(b) < 0.0 {
                    ring.push(through(*a, b));
                }
            }
            if ring.len() > 2 {
                left.faces.push(ring);
            }
        }
        for mut lid in self.section(at, out) {
            let next = |i: usize| lid[(i + 1) % lid.len()];
            let sides = lid.iter().enumerate().map(|(i, p)| [*p, next(i)]);
            left.edges.extend(sides);
            // It looks out of the body as the other sides do.
            if (dot(normal(&lid), out) > 0.0) != (self.signed() > 0.0) {
                lid.reverse();
            }
            left.faces.push(lid);
        }
        for [a, b] in &self.edges {
            match (far(*a) > -1e-6, far(*b) > -1e-6) {
                (true, true) => {}
                (true, false) if far(*a) > 0.0 => left.edges.push([through(*a, *b), *b]),
                (false, true) if far(*b) > 0.0 => left.edges.push([*a, through(*a, *b)]),
                _ => left.edges.push([*a, *b]),
            }
        }
        left
    }

    /// More than nothing where its sides are told as one goes round them from outside.
    fn signed(&self) -> f64 {
        let of = |f: &Vec<P3>| dot(normal(f), f[0]) / 6.0;
        self.faces.iter().map(of).sum()
    }

    /// How much room it takes, mm3.
    pub fn volume(&self) -> f64 {
        self.signed().abs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_cut_at_both_ends() {
        // 50 by 200 mm, a metre along its axis, the ends upright on a slope of 3 in 4.
        let side = |x: f64| [[x, 0.0, x * 0.75], [x, 0.0, x * 0.75 + 250.0]];
        let [a, b] = side(0.0);
        let [c, d] = side(800.0);
        let s = Solid::pushed(&[a, c, d, b], [0.0, 50.0, 0.0]);
        assert_eq!((s.faces.len(), s.edges.len()), (6, 12));
        assert!(
            (s.volume() - 50.0 * 200.0 * 1_000.0).abs() < 1.0,
            "{}",
            s.volume()
        );
        assert_eq!(s.reach(), ([0.0, 0.0, 0.0], [800.0, 50.0, 850.0]));
        let half = s.clone().joined(|p| p[1] < 1.0);
        assert_eq!(half.edges.len(), 8);
        let there = s.moved(|p| [p[0] + 5.0, p[1], p[2]]);
        assert!((there.volume() - s.volume()).abs() < 1e-3);
    }

    #[test]
    fn a_body_is_broken_off_at_a_plane() {
        let b = Solid::upright([0.0; 3], [100.0, 50.0, 20.0]);
        let s = b.inside([60.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert!((s.volume() - 60.0 * 50.0 * 20.0).abs() < 1e-6, "{s:?}");
        assert_eq!((s.faces.len(), s.edges.len()), (6, 12));
        // From below: what is left lies over the plane.
        let s = b.inside([0.0, 0.0, 5.0], [0.0, 0.0, -1.0]);
        assert!((s.volume() - 100.0 * 50.0 * 15.0).abs() < 1e-6);
        assert_eq!(b.inside([-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]).faces.len(), 0);
        assert_eq!(b.inside([200.0, 0.0, 0.0], [1.0, 0.0, 0.0]), b);
        // A corner of it, aslant.
        let k = 0.5f64.sqrt();
        let s = b.inside([90.0, 50.0, 0.0], [k, k, 0.0]);
        assert!((s.volume() - 20.0 * (5_000.0 - 50.0)).abs() < 1e-6);
        assert_eq!((s.faces.len(), s.edges.len()), (7, 15));
    }

    #[test]
    fn what_is_inside_a_body() {
        // An angle: 100 by 100 mm, its legs 20 mm thick, a metre long.
        let ring = [
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 20.0],
            [20.0, 20.0],
            [20.0, 100.0],
            [0.0, 100.0],
        ];
        let s = Solid::pushed(&ring.map(|[x, z]| [x, 0.0, z]), [0.0, 1_000.0, 0.0]);
        for (p, want) in [
            ([10.0, 500.0, 90.0], true),
            ([90.0, 500.0, 10.0], true),
            ([60.0, 500.0, 60.0], false),
            ([10.0, 1_001.0, 10.0], false),
        ] {
            assert_eq!(s.holds(p), want, "{p:?}");
        }
        assert!(s.holds_well([10.0, 500.0, 90.0], 9.0) && !s.holds_well([10.0, 500.0, 90.0], 11.0));
        // Across both legs, out of the first one and into the second one.
        let at = s.crossed([-10.0, 500.0, 110.0], [110.0, 500.0, -10.0]);
        let want = [10.0, 30.0, 90.0, 110.0].map(|x| x / 120.0);
        assert_eq!(at.len(), 4);
        assert!(
            at.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9),
            "{at:?}"
        );
        // Six sides of a section.
        let cut = s.sliced([0.0, 300.0, 0.0], [0.0, 1.0, 0.0]);
        let long: f64 = cut.iter().map(|[a, b]| length(sub(*b, *a))).sum();
        assert_eq!((cut.len(), long), (6, 400.0));
    }
}
