// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plate: a level rectangle of uniform thickness.
//!
//! It bends as the rectangle of Adini, Clough and Melosh: twelve powers of x and y, a shift
//! and two turns at each corner, the theory of thin plates. In its own plane it is the
//! bilinear rectangle. The turn of a corner about Z has no stiffness in either; a small share
//! of the stiffness in shear ties it to the turn of the plate, so a corner that nothing else
//! holds does not spin.
//!
//! Inside, the distances from the middle in halves of the sides: `xi` and `eta`, -1 to 1.

use crate::scheme::{gauss3, V3};

/// Corners of the rectangle by `xi` and `eta`.
const CORNERS: [(f64, f64); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
/// The share of the stiffness in shear that holds the turn about Z.
const SPIN: f64 = 1e-3;

/// A rectangle `a` by `b` (mm) with its stiffness.
#[derive(Clone, Debug)]
pub struct Sheet {
    a: f64,
    b: f64,
    t: f64,
    e: f64,
    nu: f64,
}

/// What the shapes of bending give at a point: by corners, for the shift and the turns
/// about X and Y.
type Shapes = [[f64; 3]; 4];

impl Sheet {
    pub fn new(a: f64, b: f64, t: f64, e: f64, nu: f64) -> Sheet {
        Sheet { a, b, t, e, nu }
    }

    /// The shift along Z.
    fn shift(&self, xi: f64, eta: f64) -> Shapes {
        CORNERS.map(|(ci, cj)| {
            let (p, q) = (ci * xi, cj * eta);
            let hermite = |c: f64, s: f64| c * (1.0 + s) * (1.0 + s) * (s - 1.0) / 4.0;
            [
                (1.0 + p) * (1.0 + q) * (2.0 + p + q - xi * xi - eta * eta) / 8.0,
                self.b / 2.0 * (1.0 + p) / 2.0 * hermite(cj, q),
                -self.a / 2.0 * (1.0 + q) / 2.0 * hermite(ci, p),
            ]
        })
    }

    /// The second derivatives of the shift by x twice, by y twice, by both.
    fn bends(&self, xi: f64, eta: f64) -> [Shapes; 3] {
        let (ha, hb) = (self.a / 2.0, self.b / 2.0);
        let mut out = [[[0.0; 3]; 4]; 3];
        for (n, (ci, cj)) in CORNERS.into_iter().enumerate() {
            let (p, q) = (ci * xi, cj * eta);
            // The derivatives of a Hermite shape by its variable.
            let d1 = |s: f64| (1.0 + s) * (3.0 * s - 1.0) / 4.0;
            let d2 = |c: f64, s: f64| c * (1.0 + 3.0 * s) / 2.0;
            out[0][n] = [
                -0.75 * p * (1.0 + q) / (ha * ha),
                0.0,
                -(1.0 + q) / 2.0 * d2(ci, p) / ha,
            ];
            out[1][n] = [
                -0.75 * q * (1.0 + p) / (hb * hb),
                (1.0 + p) / 2.0 * d2(cj, q) / hb,
                0.0,
            ];
            out[2][n] = [
                ci * cj * (4.0 - 3.0 * xi * xi - 3.0 * eta * eta) / 8.0 / (ha * hb),
                ci / 2.0 * d1(q) / ha,
                -cj / 2.0 * d1(p) / hb,
            ];
        }
        out
    }

    /// The stiffness: shifts and turns of the corners in turn.
    pub fn stiffness(&self) -> Box<[[f64; 24]; 24]> {
        let mut k = Box::new([[0.0; 24]; 24]);
        let (ha, hb) = (self.a / 2.0, self.b / 2.0);
        let area = ha * hb;
        let plane = self.e * self.t / (1.0 - self.nu * self.nu);
        let d = plane * self.t * self.t / 12.0;
        let half = (1.0 - self.nu) / 2.0;
        // Bending: 3 x 3 points are exact for the squares of these powers.
        for (xi, wx) in gauss3() {
            for (eta, wy) in gauss3() {
                let s = self.bends(xi, eta);
                let w = wx * wy * area * d;
                let at = |m: usize| (m / 3, m % 3);
                for i in 0..12 {
                    let (n, c) = at(i);
                    let (x, y, xy) = (s[0][n][c], s[1][n][c], s[2][n][c]);
                    let to = 6 * n + 2 + c;
                    for j in 0..12 {
                        let (m, e) = at(j);
                        let (x2, y2, xy2) = (s[0][m][e], s[1][m][e], s[2][m][e]);
                        k[to][6 * m + 2 + e] += w
                            * (x * (x2 + self.nu * y2)
                                + y * (y2 + self.nu * x2)
                                + 4.0 * half * xy * xy2);
                    }
                }
            }
        }
        // In its plane, and the turn about Z.
        let g = 1.0 / 3.0f64.sqrt();
        for (xi, eta) in CORNERS.map(|(i, j)| (i * g, j * g)) {
            let dx = CORNERS.map(|(ci, cj)| ci * (1.0 + cj * eta) / 4.0 / ha);
            let dy = CORNERS.map(|(ci, cj)| cj * (1.0 + ci * xi) / 4.0 / hb);
            let n = CORNERS.map(|(ci, cj)| (1.0 + ci * xi) * (1.0 + cj * eta) / 4.0);
            let (w, spin) = (plane * area, plane * half * SPIN * area);
            for i in 0..4 {
                for j in 0..4 {
                    let (a, b) = (6 * i, 6 * j);
                    k[a][b] += w * (dx[i] * dx[j] + half * dy[i] * dy[j]);
                    k[a][b + 1] += w * (self.nu * dx[i] * dy[j] + half * dy[i] * dx[j]);
                    k[a + 1][b] += w * (self.nu * dy[i] * dx[j] + half * dx[i] * dy[j]);
                    k[a + 1][b + 1] += w * (dy[i] * dy[j] + half * dx[i] * dx[j]);
                    // The turn less that of the plate: (dv/dx - du/dy) / 2.
                    let (ri, rj) = ([dy[i] / 2.0, -dx[i] / 2.0], [dy[j] / 2.0, -dx[j] / 2.0]);
                    let (ri, rj) = ([ri[0], ri[1], n[i]], [rj[0], rj[1], n[j]]);
                    for (u, c) in [0, 1, 5].into_iter().enumerate() {
                        for (v, e) in [0, 1, 5].into_iter().enumerate() {
                            k[a + c][b + e] += spin * ri[u] * rj[v];
                        }
                    }
                }
            }
        }
        k
    }

    /// The bending moments at a point, N·mm per mm of width, when the corners have moved by
    /// `d`: across X, across Y and the twisting one. Above zero the bottom is stretched.
    pub fn moments(&self, d: &[f64; 24], xi: f64, eta: f64) -> V3 {
        let s = self.bends(xi, eta);
        let mut c = [0.0; 3];
        for (to, s) in c.iter_mut().zip(&s) {
            for (n, s) in s.iter().enumerate() {
                for (e, s) in s.iter().enumerate() {
                    *to += s * d[6 * n + 2 + e];
                }
            }
        }
        let stiff = self.e * self.t * self.t * self.t / 12.0 / (1.0 - self.nu * self.nu);
        [
            stiff * (c[0] + self.nu * c[1]),
            stiff * (c[1] + self.nu * c[0]),
            stiff * (1.0 - self.nu) * c[2],
        ]
    }

    /// The forces a load at a point (mm from the first corner) puts on the corners.
    pub fn put_point(&self, x: f64, y: f64, f: V3, to: &mut [f64; 24]) {
        let (xi, eta) = (2.0 * x / self.a - 1.0, 2.0 * y / self.b - 1.0);
        let s = self.shift(xi, eta);
        for (n, (ci, cj)) in CORNERS.into_iter().enumerate() {
            let flat = (1.0 + ci * xi) * (1.0 + cj * eta) / 4.0;
            to[6 * n] += flat * f[0];
            to[6 * n + 1] += flat * f[1];
            for (c, s) in s[n].iter().enumerate() {
                to[6 * n + 2 + c] += s * f[2];
            }
        }
    }

    /// The same of a pressure along Z on a part of it.
    pub fn put_pressure(&self, x: [f64; 2], y: [f64; 2], p: f64, to: &mut [f64; 24]) {
        let (mx, hx) = ((x[0] + x[1]) / 2.0, (x[1] - x[0]) / 2.0);
        let (my, hy) = ((y[0] + y[1]) / 2.0, (y[1] - y[0]) / 2.0);
        for (gx, wx) in gauss3() {
            for (gy, wy) in gauss3() {
                let f = p * wx * wy * hx * hy;
                self.put_point(mx + gx * hx, my + gy * hy, [0.0, 0.0, f], to);
            }
        }
    }
}
