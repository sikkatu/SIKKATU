// SPDX-License-Identifier: AGPL-3.0-or-later
//! Hand solutions of the reference models. Units: N, mm, MPa, t, s.

use std::f64::consts::PI;

/// Concrete of every task: E = 30 000 MPa.
pub const E: f64 = 30_000.0;
/// Section B, 300 x 500 mm with the 500 mm side in the bending plane.
pub const I_B: f64 = 300.0 * 500.0 * 500.0 * 500.0 / 12.0;
/// Section B about the other axis.
pub const I_B_WEAK: f64 = 500.0 * 300.0 * 300.0 * 300.0 / 12.0;
pub const A_B: f64 = 300.0 * 500.0;
/// Section K, 400 x 400 mm.
pub const I_K: f64 = 400.0 * 400.0 * 400.0 * 400.0 / 12.0;
pub const A_K: f64 = 400.0 * 400.0;

/// ref-01: cantilever, L = 3000 mm, P = 10 kN at the tip.
pub mod ref01 {
    pub const L: f64 = 3000.0;
    pub const P: f64 = 10_000.0;
    pub fn tip_deflection() -> f64 {
        P * L.powi(3) / (3.0 * super::E * super::I_B)
    }
    /// Moment at distance x from the support.
    pub fn moment(x: f64) -> f64 {
        P * (L - x)
    }
}

/// ref-02: beam on two supports, L = 6000 mm, q = 10 N/mm.
pub mod ref02 {
    pub const L: f64 = 6000.0;
    pub const Q: f64 = 10.0;
    pub fn mid_deflection() -> f64 {
        5.0 * Q * L.powi(4) / (384.0 * super::E * super::I_B)
    }
    /// Mid-span deflection with the load lumped to the nodes of n equal segments (n even):
    /// 1 - 0.8/n^2 of the exact one.
    pub fn mid_deflection_lumped(n: u32) -> f64 {
        mid_deflection() * (1.0 - 0.8 / f64::from(n * n))
    }
    pub fn moment(x: f64) -> f64 {
        Q * x * (L - x) / 2.0
    }
    pub fn reaction() -> f64 {
        Q * L / 2.0
    }
}

/// ref-05: portal frame, h = 3000, L = 6000, P = 20 kN at the beam level.
pub mod ref05 {
    pub const H: f64 = 3000.0;
    pub const L: f64 = 6000.0;
    pub const P: f64 = 20_000.0;
    pub fn k() -> f64 {
        (super::I_B / L) / (super::I_K / H)
    }
    pub fn sway() -> f64 {
        let k = k();
        P * H.powi(3) * (4.0 + 6.0 * k) / (24.0 * super::E * super::I_K * (1.0 + 6.0 * k))
    }
    pub fn base_moment() -> f64 {
        let k = k();
        P * H * (1.0 + 3.0 * k) / (2.0 * (1.0 + 6.0 * k))
    }
    pub fn top_moment() -> f64 {
        let k = k();
        P * H * 3.0 * k / (2.0 * (1.0 + 6.0 * k))
    }
    pub fn reaction() -> f64 {
        P / 2.0
    }
}

/// ref-06: column K on springs (axial 100 kN/mm, along X 20 kN/mm).
pub mod ref06 {
    pub const L: f64 = 3000.0;
    pub const N: f64 = 400_000.0;
    pub const H: f64 = 40_000.0;
    pub const KZ: f64 = 100_000.0;
    pub const KX: f64 = 20_000.0;
    pub fn settlement() -> f64 {
        N / KZ + N * L / (super::E * super::A_K)
    }
    pub fn sway() -> f64 {
        H / KX + H * L.powi(3) / (3.0 * super::E * super::I_K)
    }
}

/// ref-09: rigid pile cap on four springs at +-750 mm.
pub mod ref09 {
    pub const Y: f64 = 750.0;
    pub const N: f64 = 800_000.0;
    pub const M: f64 = 200_000_000.0;
    pub const H: f64 = 80_000.0;
    pub const KZ: f64 = 100_000.0;
    pub const KH: f64 = 20_000.0;
    pub fn sum_y2() -> f64 {
        4.0 * Y * Y
    }
    pub fn settlement() -> f64 {
        N / (4.0 * KZ)
    }
    pub fn rotation() -> f64 {
        M / (KZ * sum_y2())
    }
    pub fn reaction_high() -> f64 {
        N / 4.0 + M * Y / sum_y2()
    }
    pub fn reaction_low() -> f64 {
        N / 4.0 - M * Y / sum_y2()
    }
    pub fn sway() -> f64 {
        H / (4.0 * KH)
    }
    pub fn shear_per_pile() -> f64 {
        H / 4.0
    }
    /// Point mass on the node of ref-09-stiff-modal, t.
    pub const MASS: f64 = 10.0;
    /// Two horizontal modes and the vertical one of the cap on its four piles, Hz.
    pub fn frequencies() -> [f64; 3] {
        let f = |k: f64| (4.0 * k / MASS).sqrt() / (2.0 * std::f64::consts::PI);
        [f(KH), f(KH), f(KZ)]
    }
}

/// Raft: square plate of side A on four corner springs, column with N and M at the centre.
pub mod raft {
    pub const A: f64 = 3000.0;
    pub const N: f64 = 500_000.0;
    pub const M: f64 = 100_000_000.0;
    pub fn reaction_high() -> f64 {
        N / 4.0 + M / (2.0 * A)
    }
    pub fn reaction_low() -> f64 {
        N / 4.0 - M / (2.0 * A)
    }
}

/// ref-11: cantilever 300 x 500, h = 3000 mm, point mass 2.0 t.
pub mod ref11 {
    use super::PI;
    pub const L: f64 = 3000.0;
    pub const M: f64 = 2.0;
    /// f1 (bending along X, I = 1.125e9), f2 (along Y, I = 3.125e9), f3 (axial), Hz.
    pub fn frequencies() -> [f64; 3] {
        let fb = |i: f64| (3.0 * super::E * i / (M * L.powi(3))).sqrt() / (2.0 * PI);
        let fa = (super::E * super::A_B / (L * M)).sqrt() / (2.0 * PI);
        [fb(super::I_B_WEAK), fb(super::I_B), fa]
    }
}

/// ref-12: two-storey shear frame, two K columns per storey, 20.0 t per floor.
pub mod ref12 {
    use super::PI;
    pub const H: f64 = 3000.0;
    pub const M: f64 = 20.0;
    /// Storey stiffness of two fixed-fixed K columns.
    pub fn k() -> f64 {
        24.0 * super::E * super::I_K / H.powi(3)
    }
    /// Frequencies, Hz.
    pub fn frequencies() -> [f64; 2] {
        let r = k() / M;
        let s5 = 5f64.sqrt();
        [
            (r * (3.0 - s5) / 2.0).sqrt() / (2.0 * PI),
            (r * (3.0 + s5) / 2.0).sqrt() / (2.0 * PI),
        ]
    }
    /// Upper-floor amplitude of each mode with the lower floor at 1.
    pub fn shapes() -> [f64; 2] {
        let s5 = 5f64.sqrt();
        [(1.0 + s5) / 2.0, (1.0 - s5) / 2.0]
    }
    /// Participation factors (phi^T*M*phi = 1), t^0.5, by absolute value.
    pub fn participation() -> [f64; 2] {
        shapes().map(|r| (M.sqrt() * (1.0 + r) / (1.0 + r * r).sqrt()).abs())
    }
    /// Effective masses, t.
    pub fn effective_masses() -> [f64; 2] {
        participation().map(|g| g * g)
    }
}

/// Torsion constant of a rectangle with the sides `b <= h`, mm^4.
pub fn torsion_constant(b: f64, h: f64) -> f64 {
    b.powi(3) * h * (1.0 / 3.0 - 0.21 * (b / h) * (1.0 - b.powi(4) / (12.0 * h.powi(4))))
}

/// Item 9, the grid: a main beam along X of 2*A, built in at both ends, and a cross beam along Y of
/// length B from its middle to a built-in end, both of section B; P downwards where they meet. The
/// cross beam turns the main one, so the answer needs the main beam's torsion.
pub mod grid {
    pub const A: f64 = 3000.0;
    pub const B: f64 = 4000.0;
    pub const P: f64 = 100_000.0;
    /// Shear modulus with Poisson's ratio 0.2.
    pub const G: f64 = super::E / 2.4;

    /// The settlement of the joint, mm, and its turn about X, rad (UR1), when the main beam's
    /// torsional stiffness is `share` of G*J.
    pub fn joint(share: f64) -> (f64, f64) {
        let ei = super::E * super::I_B;
        let gj = G * super::torsion_constant(300.0, 500.0) * share;
        let k11 = 24.0 * ei / A.powi(3) + 12.0 * ei / B.powi(3);
        let k12 = 6.0 * ei / B.powi(2);
        let k22 = 4.0 * ei / B + 2.0 * gj / A;
        // k11*w + k12*s = P, k12*w + k22*s = 0; s is the slope of the settlement along Y
        let w = P * k22 / (k11 * k22 - k12 * k12);
        let s = -k12 * w / k22;
        (w, -s)
    }
    /// Torsion in each half of the main beam, N*mm; twice as much bends the cross beam there.
    pub fn torsion(share: f64) -> f64 {
        G * super::torsion_constant(300.0, 500.0) * share / A * joint(share).1
    }
}
