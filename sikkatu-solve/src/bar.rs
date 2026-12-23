// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bar: a straight beam of uniform section by the theory of Euler and Bernoulli, with
//! the forces its loads give at its ends when they are held, so the joints move as those of
//! the whole beam would however long the bar is.

use crate::scheme::{cross, dot, gauss3, minus, Bar, V3};

/// The forces in a section of a bar, by its own axes. `n` is tension. `vz` and `my` bend it in
/// the plane of its z: `my` above zero stretches the side of least z (a floor beam sags);
/// `vy` and `mz` do the same in the plane of its y. `t` twists it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Section {
    pub n: f64,
    pub vy: f64,
    pub vz: f64,
    pub t: f64,
    pub my: f64,
    pub mz: f64,
}

impl Section {
    pub fn parts(&self) -> [f64; 6] {
        [self.n, self.vy, self.vz, self.t, self.my, self.mz]
    }
}

/// A load on a bar in its own axes: from one distance to another, or at a point where the two
/// are the same.
#[derive(Clone, Copy, Debug)]
pub struct Along {
    pub from: f64,
    pub to: f64,
    /// N/mm at the two ends; N at a point (the first of the two).
    pub q: [V3; 2],
}

impl Along {
    fn is_point(&self) -> bool {
        self.from == self.to
    }

    /// The load as forces at points that give the same work with any cubic: the point itself,
    /// or three points of a stretch no longer than up to `x`.
    fn forces(&self, x: f64) -> impl Iterator<Item = (f64, V3)> + '_ {
        let to = self.to.min(x);
        let points: Vec<(f64, V3)> = if self.is_point() {
            (self.from <= x)
                .then_some((self.from, self.q[0]))
                .into_iter()
                .collect()
        } else if to > self.from {
            let (mid, half) = ((self.from + to) / 2.0, (to - self.from) / 2.0);
            gauss3()
                .iter()
                .map(|(g, w)| {
                    let s = mid + g * half;
                    let part = (s - self.from) / (self.to - self.from);
                    let f = [0, 1, 2]
                        .map(|k| (self.q[0][k] + (self.q[1][k] - self.q[0][k]) * part) * w * half);
                    (s, f)
                })
                .collect()
        } else {
            Vec::new()
        };
        points.into_iter()
    }
}

/// A bar placed in the scheme.
pub struct Placed {
    pub length: f64,
    /// Its axes x, y, z as rows.
    pub axes: [V3; 3],
    /// Its stiffness by its own axes: shifts and turns of the first joint, then of the second.
    k: [[f64; 12]; 12],
}

/// Below this share of its length sideways a bar is upright.
const UPRIGHT: f64 = 1e-3;

impl Placed {
    pub fn new(bar: &Bar, a: V3, b: V3) -> Placed {
        let along = minus(b, a);
        let length = dot(along, along).sqrt();
        let x = along.map(|v| v / length);
        let flat = (x[0] * x[0] + x[1] * x[1]).sqrt();
        let y = if flat < UPRIGHT {
            // Along X, square to the bar.
            let s = x[0];
            let y = [1.0 - s * x[0], -s * x[1], -s * x[2]];
            let l = dot(y, y).sqrt();
            y.map(|v| v / l)
        } else {
            [-x[1] / flat, x[0] / flat, 0.0]
        };
        let axes = [x, y, cross(x, y)];
        Placed {
            length,
            axes,
            k: stiffness(bar, length),
        }
    }

    /// A vector of the scheme by the axes of the bar.
    pub fn own(&self, v: V3) -> V3 {
        [0, 1, 2].map(|i| dot(self.axes[i], v))
    }

    /// Twelve numbers of the two joints from the axes of the scheme to those of the bar.
    fn turn_in(&self, d: &[f64; 12]) -> [f64; 12] {
        let mut out = [0.0; 12];
        for b in 0..4 {
            let v = self.own([d[3 * b], d[3 * b + 1], d[3 * b + 2]]);
            out[3 * b..3 * b + 3].copy_from_slice(&v);
        }
        out
    }

    /// And back.
    fn turn_out(&self, d: &[f64; 12]) -> [f64; 12] {
        let mut out = [0.0; 12];
        for b in 0..4 {
            for (i, axis) in self.axes.iter().enumerate() {
                for c in 0..3 {
                    out[3 * b + c] += axis[c] * d[3 * b + i];
                }
            }
        }
        out
    }

    /// The stiffness by the axes of the scheme.
    pub fn stiffness(&self) -> [[f64; 12]; 12] {
        // Rows, then columns: R' k R, by blocks of three.
        let mut half = [[0.0; 12]; 12];
        for (row, to) in self.k.iter().zip(half.iter_mut()) {
            *to = self.turn_out(row);
        }
        let mut out = [[0.0; 12]; 12];
        for c in 0..12 {
            let mut column = [0.0; 12];
            for (v, row) in column.iter_mut().zip(&half) {
                *v = row[c];
            }
            for (row, v) in out.iter_mut().zip(self.turn_out(&column)) {
                row[c] = v;
            }
        }
        out
    }

    /// The forces of a load at the two joints, by the axes of the bar: what it would press on
    /// them were they held.
    fn at_ends(&self, load: &Along) -> [f64; 12] {
        let l = self.length;
        let mut out = [0.0; 12];
        for (s, f) in load.forces(l) {
            let x = s / l;
            let (x2, x3) = (x * x, x * x * x);
            let n = [
                1.0 - 3.0 * x2 + 2.0 * x3,
                l * (x - 2.0 * x2 + x3),
                3.0 * x2 - 2.0 * x3,
                l * (x3 - x2),
            ];
            out[0] += f[0] * (1.0 - x);
            out[6] += f[0] * x;
            out[1] += f[1] * n[0];
            out[5] += f[1] * n[1];
            out[7] += f[1] * n[2];
            out[11] += f[1] * n[3];
            out[2] += f[2] * n[0];
            out[4] -= f[2] * n[1];
            out[8] += f[2] * n[2];
            out[10] -= f[2] * n[3];
        }
        out
    }

    /// The same by the axes of the scheme.
    pub fn to_joints(&self, load: &Along) -> [f64; 12] {
        self.turn_out(&self.at_ends(load))
    }

    /// The forces in the section `x` from the first joint, when the joints have moved by `d`
    /// (axes of the scheme) under `loads`. At a point load it is the section just beyond it.
    pub fn section(&self, d: &[f64; 12], loads: &[Along], x: f64) -> Section {
        let d = self.turn_in(d);
        let mut f = [0.0; 6];
        for (row, to) in self.k.iter().zip(f.iter_mut()) {
            *to = row.iter().zip(&d).map(|(k, d)| k * d).sum();
        }
        for load in loads {
            for (to, v) in f.iter_mut().zip(self.at_ends(load)) {
                *to -= v;
            }
        }
        let mut s = Section {
            n: -f[0],
            vy: f[1],
            vz: f[2],
            t: -f[3],
            my: f[4] + f[2] * x,
            mz: f[1] * x - f[5],
        };
        // A load on the far end goes into the joint there, not through the bar.
        let on_end = |l: &&Along| l.is_point() && l.from >= self.length;
        let before = loads.iter().filter(|l| !on_end(l));
        for (at, q) in before.flat_map(|l| l.forces(x)) {
            s.n -= q[0];
            s.vy += q[1];
            s.vz += q[2];
            s.my += q[2] * (x - at);
            s.mz += q[1] * (x - at);
        }
        s
    }
}

fn stiffness(bar: &Bar, l: f64) -> [[f64; 12]; 12] {
    let mut k = [[0.0; 12]; 12];
    let mut put = |i: usize, j: usize, v: f64| {
        k[i][j] = v;
        k[j][i] = v;
    };
    let (a, t) = (bar.e * bar.area / l, bar.g * bar.it / l);
    for (i, v) in [(0, a), (3, t)] {
        put(i, i, v);
        put(i + 6, i + 6, v);
        put(i, i + 6, -v);
    }
    // Shift, turn: along y with a turn about z; along z with a turn about y the other way.
    for (i, shift, turn, sign) in [(bar.iz, 1, 5, 1.0), (bar.iy, 2, 4, -1.0)] {
        let c = bar.e * i / (l * l * l);
        let (s1, r1, s2, r2) = (shift, turn, shift + 6, turn + 6);
        put(s1, s1, 12.0 * c);
        put(s2, s2, 12.0 * c);
        put(s1, s2, -12.0 * c);
        put(s1, r1, 6.0 * l * c * sign);
        put(s1, r2, 6.0 * l * c * sign);
        put(s2, r1, -6.0 * l * c * sign);
        put(s2, r2, -6.0 * l * c * sign);
        put(r1, r1, 4.0 * l * l * c);
        put(r2, r2, 4.0 * l * l * c);
        put(r1, r2, 2.0 * l * l * c);
    }
    k
}
