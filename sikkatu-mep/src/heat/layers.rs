// SPDX-License-Identifier: AGPL-3.0-or-later
//! How heat goes through layers that lie one behind another, on a day that comes again and
//! again.
//!
//! Such a day is a mean and swings of a whole number of rounds a day. For each of them the
//! equation of heat has an exact answer in every layer, so a wall is reckoned as it is, with no
//! steps in its thickness and none in time (the method of ISO 13786). The layers of a wall are
//! four numbers for each swing; the wall as a whole is their product.

use super::cx::Cx;

/// One layer: how it holds the heat up, m² K/W, and how much of it it takes in, J/(m² K).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub r: f64,
    pub c: f64,
}

impl Layer {
    /// A layer `mm` thick of what conducts `lambda` W/(m K), weighs `density` kg/m³ and takes
    /// `heat` J/(kg K).
    pub fn of(mm: f64, lambda: f64, density: f64, heat: f64) -> Layer {
        let d = mm / 1000.0;
        Layer {
            r: d / lambda,
            c: density * heat * d,
        }
    }

    /// What holds heat up and takes none in: air, a face.
    pub fn bare(r: f64) -> Layer {
        Layer { r, c: 0.0 }
    }
}

/// How the heat that goes into the layers at their two faces follows from the temperatures
/// there: `first * t1 - across * t2` at the first face and `second * t2 - across * t1` at the
/// second, W/m².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pass {
    pub first: Cx,
    pub second: Cx,
    pub across: Cx,
}

/// The layers at `omega` radians a second; 0 is the mean. None where nothing holds the heat up.
pub fn pass(layers: &[Layer], omega: f64) -> Option<Pass> {
    // [a b; c d]: what is at the first face by what is at the last one.
    let mut m = [Cx::ONE, Cx::ZERO, Cx::ZERO, Cx::ONE];
    for l in layers {
        let next = if omega * l.r * l.c > 0.0 {
            // The root of i omega r c.
            let half = (omega * l.r * l.c / 2.0).sqrt();
            let z = Cx { re: half, im: half };
            let (c, s) = z.cosh_sinh();
            [c, (s / z).times(l.r), (s * z).times(1.0 / l.r), c]
        } else {
            // A thin layer of metal takes heat in and does not hold it up.
            let i = Cx {
                re: 0.0,
                im: omega * l.c,
            };
            [Cx::ONE, Cx::real(l.r), i, Cx::ONE]
        };
        m = [
            m[0] * next[0] + m[1] * next[2],
            m[0] * next[1] + m[1] * next[3],
            m[2] * next[0] + m[3] * next[2],
            m[2] * next[1] + m[3] * next[3],
        ];
    }
    let [a, b, _, d] = m;
    (b.size2() > 0.0).then(|| Pass {
        first: d / b,
        second: a / b,
        across: Cx::ONE / b,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 2.0 * core::f64::consts::PI / 86_400.0;

    #[test]
    fn the_mean_goes_by_the_resistances() {
        let wall = [
            Layer::bare(0.13),
            Layer::of(200.0, 0.5, 1200.0, 900.0),
            Layer::of(50.0, 0.04, 90.0, 840.0),
            Layer::bare(0.04),
        ];
        let p = pass(&wall, 0.0).unwrap();
        let u = 1.0 / (0.13 + 0.4 + 1.25 + 0.04);
        for v in [p.first, p.second, p.across] {
            assert!((v.re - u).abs() < 1e-12 && v.im == 0.0, "{v:?}");
        }
        assert_eq!(pass(&[], 0.0), None);
    }

    /// A slab too thick to be warmed through within a day answers as an endless one: with the
    /// root of i omega lambda rho c, W/(m² K), and lets nothing through.
    #[test]
    fn a_thick_slab_is_an_endless_one() {
        let slab = [Layer::of(2000.0, 2.0, 2400.0, 880.0)];
        let p = pass(&slab, DAY).unwrap();
        let s = (DAY * 2.0 * 2400.0 * 880.0 / 2.0).sqrt();
        assert!((p.first.re / s - 1.0).abs() < 1e-3 && (p.first.im / s - 1.0).abs() < 1e-3);
        assert!(p.across.size2().sqrt() / s < 1e-3);
    }

    /// 200 mm of concrete between its two faces.
    #[test]
    fn a_slab_split_in_two_is_the_same_slab() {
        let wall = [
            Layer::bare(0.13),
            Layer::of(200.0, 1.8, 2400.0, 1000.0),
            Layer::bare(0.04),
        ];
        let p = pass(&wall, DAY).unwrap();
        let size = |c: Cx| c.size2().sqrt();
        let two = [
            Layer::bare(0.13),
            Layer::of(80.0, 1.8, 2400.0, 1000.0),
            Layer::of(120.0, 1.8, 2400.0, 1000.0),
            Layer::bare(0.04),
        ];
        let q = pass(&two, DAY).unwrap();
        assert!(size(p.first - q.first) < 1e-9 && size(p.across - q.across) < 1e-9);
        // It lets through half of the swing, about.
        let u = 1.0 / (0.13 + 0.2 / 1.8 + 0.04);
        assert!(
            (size(p.across) / u - 0.5).abs() < 0.05,
            "{}",
            size(p.across) / u
        );
    }
}
