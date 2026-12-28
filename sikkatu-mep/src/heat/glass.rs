// SPDX-License-Identifier: AGPL-3.0-or-later
//! A window by the two numbers its maker tells: how much heat it lets through and what share of
//! the heat of the sun comes in by it.
//!
//! From the two follow the rest that is needed: what of the sun goes straight through, what the
//! glass takes in and gives off to both sides, and how all of it falls at a slant, for the sun of
//! the south stands high and the numbers of the maker are for one that shines square on. The
//! formulas are those of the Lawrence Berkeley laboratory for EnergyPlus (LBNL-2804E); the
//! curves of ten kinds of glass are weighed by the two numbers.

use serde::Deserialize;

/// The powers of the cosine a curve is made of, from the first to the fourth.
type Powers = [f64; 4];

/// How what goes through falls as the sun comes at a slant, by kind of glass: one pane of clear,
/// of bronze thin and thick, of coated glass; two panes clear, coated, tinted, coated thick,
/// tinted thick; three panes.
// One of the numbers looks like that of a circle and is none.
#[allow(clippy::approx_constant)]
const THROUGH: [Powers; 10] = [
    [3.36, -3.85, 1.49, 0.01],
    [2.83, -2.42, 0.04, 0.55],
    [2.45, -1.58, -0.64, 0.77],
    [2.85, -2.58, 0.40, 0.35],
    [1.51, 2.49, -5.87, 2.88],
    [1.21, 3.14, -6.37, 3.03],
    [1.09, 3.54, -6.84, 3.23],
    [0.98, 3.83, -7.13, 3.33],
    [0.79, 3.93, -6.86, 3.15],
    [0.08, 6.02, -8.84, 3.74],
];

/// The same of what the glass throws back, over its share at a square sun; the first term is 1.
const BACK: [Powers; 10] = [
    [-0.70, 2.57, -3.20, 1.33],
    [-1.87, 6.50, -7.86, 3.23],
    [-2.52, 8.40, -9.86, 3.99],
    [-1.85, 6.40, -7.64, 3.11],
    [-1.57, 5.60, -6.82, 2.80],
    [-3.15, 10.98, -13.14, 5.32],
    [-3.25, 11.32, -13.54, 5.49],
    [-3.39, 11.70, -13.94, 5.64],
    [-4.06, 13.55, -15.74, 6.27],
    [-4.35, 14.27, -16.32, 6.39],
];

/// How much of each kind a window is.
type Mix = [f64; 10];

const E: Mix = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const J: Mix = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
const FH: Mix = [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.5, 0.0, 0.0];
const FGHI: Mix = [0.0, 0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.25, 0.25, 0.0];
const D: Mix = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const BDCD: Mix = [0.0, 0.25, 0.25, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const A: Mix = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// The kinds by the two numbers: at each heat let through, those at rising shares of the sun.
/// Between two of them the mix goes evenly, beyond the last ones it stays.
const KINDS: [(f64, &[(f64, Mix)]); 4] = [
    (1.4195, &[(0.35, J), (0.45, E)]),
    (1.7034, &[(0.25, FH), (0.30, FGHI), (0.50, FGHI), (0.55, E)]),
    (3.4068, &[(0.25, FH), (0.30, FGHI), (0.50, FGHI), (0.55, E)]),
    (4.5424, &[(0.30, D), (0.45, BDCD), (0.60, BDCD), (0.65, A)]),
];

/// The value at `x` of what is known at rising places, evenly between them.
fn between(at: &[(f64, Mix)], x: f64) -> Mix {
    let next = at.iter().position(|p| x <= p.0).unwrap_or(at.len());
    match (next.checked_sub(1).map(|i| &at[i]), at.get(next)) {
        (Some(a), Some(b)) => {
            let t = (x - a.0) / (b.0 - a.0);
            std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * t)
        }
        (Some(last), None) => last.1,
        (None, first) => first.map_or(E, |f| f.1),
    }
}

fn kinds(u: f64, shgc: f64) -> Mix {
    let rows = KINDS.map(|(u, by_sun)| (u, between(by_sun, shgc)));
    between(&rows, u)
}

/// What the maker tells of a window with its frame.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Told {
    /// The heat it lets through, W/(m² K), with the usual air on both sides.
    pub u: f64,
    /// The share of the heat of a square sun that comes in.
    pub shgc: f64,
}

/// A window as the balance needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    /// How it holds the heat up between its faces, m² K/W.
    pub r: f64,
    /// What goes through and what is thrown back of a square sun.
    square: [f64; 2],
    through: Powers,
    back: Powers,
    /// What goes through, what it takes in, of light from all sides.
    pub all_round: [f64; 2],
}

/// The most a window can let through: the air on its two faces alone holds up as much.
pub const MOST_U: f64 = 7.0;

impl Glass {
    /// None for numbers no window has.
    pub fn of(told: Told) -> Option<Glass> {
        let Told { u, shgc } = told;
        if !(0.1..=MOST_U).contains(&u) || !(0.02..0.95).contains(&shgc) {
            return None;
        }
        // How the air holds the heat up on the two faces on the day of the maker, in winter.
        let inside = match u < 5.85 {
            true => 1.0 / (0.359073 * libm::log(u) + 6.949915),
            false => 1.0 / (1.788041 * u - 2.886625),
        };
        let outside = 1.0 / (0.025342 * u + 29.163853);
        // A window of 7 has some thousandths left of it.
        let r = (1.0 / u - inside - outside).max(0.001);
        // Between one pane and two the numbers go evenly.
        let one = ((u - 3.4) / (4.5 - 3.4)).clamp(0.0, 1.0);
        let even = |single: f64, double: f64| double + (single - double) * one;
        let single = match shgc < 0.7206 {
            true => 0.939998 * shgc * shgc + 0.20332 * shgc,
            false => 1.30415 * shgc - 0.30515,
        };
        let double = match shgc <= 0.15 {
            true => 0.41040 * shgc,
            false => 0.085775 * shgc * shgc + 0.963954 * shgc - 0.084958,
        };
        let through = even(single, double);
        let rest = shgc - through;
        let by = |a: f64, b: f64, c: f64, d: f64| ((a * rest + b) * rest + c) * rest + d;
        let r_in = even(
            1.0 / by(29.436546, -21.943415, 9.945872, 7.426151),
            1.0 / by(199.8208128, -90.639733, 19.737055, 6.766575),
        );
        let r_out = even(
            1.0 / (2.225824 * rest + 20.57708),
            1.0 / (5.763355 * rest + 20.541528),
        );
        let inwards = (r_out + 0.5 * r) / (r_out + r + r_in);
        let back = (1.0 - through - rest / inwards).max(0.0);
        let mix = kinds(u, shgc);
        let blend = |of: &[Powers; 10]| -> Powers {
            std::array::from_fn(|i| of.iter().zip(mix).map(|(p, w)| p[i] * w).sum())
        };
        let mut g = Glass {
            r,
            square: [through, back],
            through: blend(&THROUGH),
            back: blend(&BACK),
            all_round: [0.0; 2],
        };
        // Light from all sides: each slant by the share of the half sky that is there.
        const PARTS: usize = 90;
        for i in 0..PARTS {
            let step = core::f64::consts::FRAC_PI_2 / PARTS as f64;
            let slant = (i as f64 + 0.5) * step;
            let weight = libm::sin(2.0 * slant) * step;
            let at = g.at(libm::cos(slant));
            for (sum, v) in g.all_round.iter_mut().zip(at) {
                *sum += v * weight;
            }
        }
        Some(g)
    }

    /// What goes through and what the glass takes in of a beam whose slant has this cosine.
    pub fn at(&self, cos: f64) -> [f64; 2] {
        if cos <= 0.0 {
            return [0.0; 2];
        }
        let curve = |p: &Powers| cos * (p[0] + cos * (p[1] + cos * (p[2] + cos * p[3])));
        let through = (self.square[0] * curve(&self.through)).clamp(0.0, 1.0);
        let back = (self.square[1] * (1.0 + curve(&self.back))).clamp(0.0, 1.0);
        [through, (1.0 - through - back).max(0.0)]
    }

    /// What of the light in the room does not come back from the glass: it goes out by it or
    /// warms it.
    pub fn lost(&self) -> [f64; 2] {
        self.all_round
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glass(u: f64, shgc: f64) -> Glass {
        Glass::of(Told { u, shgc }).unwrap()
    }

    /// The share of the sun that comes in: what goes through and what the glass gives off
    /// inwards, with the air of the summer of the makers.
    fn comes_in(g: &Glass, cos: f64) -> f64 {
        let [through, taken] = g.at(cos);
        let (r_in, r_out) = (1.0 / 8.0, 1.0 / 20.0);
        through + taken * (r_out + 0.5 * g.r) / (r_out + g.r + r_in)
    }

    #[test]
    fn a_window_has_the_numbers_of_its_maker() {
        for (u, shgc) in [
            (5.8, 0.82),
            (5.7, 0.6),
            (2.8, 0.7),
            (1.8, 0.4),
            (1.1, 0.3),
            (1.0, 0.5),
        ] {
            let g = glass(u, shgc);
            assert!(
                (comes_in(&g, 1.0) - shgc).abs() < 0.03,
                "{u} {shgc}: {}",
                comes_in(&g, 1.0)
            );
            let [through, taken] = g.at(1.0);
            assert!(through > 0.0 && taken > 0.0 && through + taken < 1.0);
            // Less at a slant, and nothing along the glass.
            assert!(g.at(0.5)[0] < through && g.at(0.05)[0] < 0.2 * through);
            assert!(g.all_round[0] < through && g.all_round[0] > 0.7 * through);
        }
        for (u, shgc) in [
            (7.5, 0.5),
            (0.0, 0.5),
            (3.0, 1.0),
            (3.0, 0.0),
            (f64::NAN, 0.5),
        ] {
            assert_eq!(Glass::of(Told { u, shgc }), None);
        }
    }

    /// The mixes at the corners of the table and between them.
    #[test]
    fn the_kinds_go_over_into_each_other() {
        assert_eq!(kinds(1.0, 0.6), E);
        assert_eq!(kinds(1.0, 0.2), J);
        assert_eq!(kinds(2.5, 0.4), FGHI);
        assert_eq!(kinds(5.8, 0.82), A);
        assert_eq!(kinds(5.8, 0.2), D);
        let half = kinds((3.4068 + 4.5424) / 2.0, 0.7);
        assert!((half[0] - 0.5).abs() < 1e-9 && (half[4] - 0.5).abs() < 1e-9);
        for (u, shgc) in [(1.5, 0.33), (1.6, 0.52), (4.0, 0.28), (4.1, 0.62)] {
            let sum: f64 = kinds(u, shgc).iter().sum();
            assert!((sum - 1.0).abs() < 1e-12, "{u} {shgc}");
        }
    }
}
