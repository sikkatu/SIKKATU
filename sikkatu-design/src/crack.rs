// SPDX-License-Identifier: AGPL-3.0-or-later
//! How wide a crack opens in a beam at its bars (PR 5.2), by the loads without factors.
//!
//! The stress of the bars at a crack is that of the same section as for strength
//! ([`crate::section`]), with the strengths concrete and steel are made with: under loads of
//! use concrete follows the first line of its diagram, and that is the elastic section with a
//! crack the codes describe. Between two cracks the concrete hangs on the bars and takes a part
//! of it off them.

use sikkatu_norms::details::Crack;
use sikkatu_norms::{Concrete as Cube, NormPackage};

use crate::section::{Concrete, Forces, Section, Steel};
use crate::shape::{Bar, Shape};

/// Concrete and steel as they are made, without the factors of safety: what stands under the
/// loads of use, and what is left when a mistake has eaten the margin.
pub fn as_made(norms: &dyn NormPackage, concrete: &str, rebar: &str) -> Option<(Concrete, Steel)> {
    let (c, r, s) = (
        norms.concrete(concrete)?,
        norms.rebar(rebar)?,
        norms.sections(),
    );
    Some((
        Concrete {
            rb: c.rb_n_mpa,
            eps_red: s.eps_b1_red,
            eps_even: s.eps_b0,
            eps_edge: s.eps_b2,
        },
        Steel {
            rs: r.rs_n_mpa,
            rsc: r.rs_n_mpa.min(r.rsc_long_mpa),
            es: r.es_mpa,
            eps_ult: s.eps_s,
        },
    ))
}

/// A rectangle with the bars that are pulled at one of its faces.
#[derive(Clone, Debug)]
pub struct Pulled<'a> {
    pub by: &'a Crack,
    pub b: f64,
    pub h: f64,
    /// All the bars, about the middle of the rectangle.
    pub bars: &'a [Bar],
    /// The bars pulled: their area, their diameter, and from the face to their middle.
    pub steel: f64,
    pub d: f64,
    pub a: f64,
    pub ribbed: bool,
    pub section: &'a Section,
    pub es: f64,
    pub concrete: &'a Cube,
    /// The bars are at the top.
    pub top: bool,
}

/// Forces a crack opens under: the thrust, and the moment that pulls the bars, above zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opens {
    pub n: f64,
    pub m: f64,
}

impl<'a> Pulled<'a> {
    /// The section with the strengths of [`as_made`].
    pub fn section(b: f64, h: f64, bars: &[Bar], made: (Concrete, Steel)) -> Option<Section> {
        Some(Section::new(
            Shape::rect(b, h, bars.to_vec())?,
            made.0,
            made.1,
        ))
    }

    /// The moment at which the section cracks under a thrust: the elastic one of the concrete
    /// with its bars, more by what concrete gives before it parts.
    pub fn cracks_at(&self, n: f64) -> f64 {
        let k = self.es / self.concrete.eb_mpa;
        let (mut area, mut first) = (self.b * self.h, 0.0);
        for b in self.bars {
            area += k * b.area;
            first += k * b.area * b.y;
        }
        let y = first / area;
        let mut i = self.b * self.h * self.h * self.h / 12.0 + self.b * self.h * y * y;
        for b in self.bars {
            i += k * b.area * (b.y - y) * (b.y - y);
        }
        let far = match self.top {
            true => self.h / 2.0 - y,
            false => self.h / 2.0 + y,
        };
        let w = i / far;
        self.concrete.rbt_n_mpa * self.by.plastic * w + n * w / area
    }

    /// The stress of the bars at a crack, MPa.
    pub fn stress(&self, f: Opens) -> f64 {
        let mx = if self.top { -f.m } else { f.m };
        let state = self.section.answer(&Forces {
            n: f.n,
            mx,
            my: 0.0,
        });
        state.map_or(f64::INFINITY, |s| s.bar * self.es)
    }

    /// How far apart two cracks are, mm.
    pub fn between(&self) -> f64 {
        let c = self.by;
        // The height that is pulled just before a crack opens is a little less than half.
        let deep = (c.zone * self.h / 2.0)
            .max(c.covers * self.a)
            .min(c.half * self.h);
        let of = c.between * self.b * deep / self.steel * self.d;
        let least = (c.least_bars * self.d).max(c.least_mm);
        let most = (c.most_bars * self.d).min(c.most_mm);
        of.max(least).min(most.max(least))
    }

    /// How wide a crack opens, mm: at once, or after the loads have `lasted`.
    pub fn width(&self, f: Opens, lasted: bool) -> f64 {
        let c = self.by;
        let from = self.cracks_at(f.n);
        if f.m <= from {
            return 0.0;
        }
        let stress = self.stress(f);
        let at_once = self.stress(Opens {
            n: f.n,
            m: from.max(0.0),
        });
        let helped = (1.0 - c.relief * at_once / stress).max(1.0 - c.relief);
        let bond = if self.ribbed { c.ribbed } else { c.plain };
        let pulled = if f.n < 0.0 && self.m_small(f) {
            c.pulled
        } else {
            c.bent
        };
        let long = if lasted { c.long } else { 1.0 };
        long * bond * pulled * helped * stress / self.es * self.between()
    }

    /// The pull goes through the section between its bars: all of it is pulled.
    fn m_small(&self, f: Opens) -> bool {
        f.m < -f.n * (self.h / 2.0 - self.a)
    }

    /// The two widths the code limits, mm: after long, and under all the loads at once on top
    /// of that. `long` is what acts long, `all` is all of it.
    pub fn widths(&self, long: Opens, all: Opens) -> [f64; 2] {
        let after = self.width(long, true);
        let short = after + self.width(all, false) - self.width(long, false);
        [after, short.max(after)]
    }

    /// The larger of the two against what the code allows.
    pub fn used(&self, long: Opens, all: Opens) -> f64 {
        let [after, short] = self.widths(long, all);
        (after / self.by.long_mm).max(short / self.by.short_mm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice::area;
    use sikkatu_norms::package;

    /// A beam 200 by 500 of B25 with two bars of 16 mm of A400 under 50 kN·m, by hand: the
    /// elastic section with a crack (`α = Es/(Rb,n/0.0015) = 16.2`), `z`, the stress, then the
    /// formula of the width.
    #[test]
    fn by_hand() {
        let norms = package("sp-ru").unwrap();
        let (b, h, a) = (200.0, 500.0, 42.0);
        let one = area(16.0);
        let y = -h / 2.0 + a;
        let bars = [
            Bar {
                x: -50.0,
                y,
                area: one,
            },
            Bar {
                x: 50.0,
                y,
                area: one,
            },
        ];
        let made = as_made(norms, "B25", "A400").unwrap();
        let section = Pulled::section(b, h, &bars, made).unwrap();
        let p = Pulled {
            by: &norms.details().crack,
            b,
            h,
            bars: &bars,
            steel: 2.0 * one,
            d: 16.0,
            a,
            ribbed: true,
            section: &section,
            es: 2e5,
            concrete: norms.concrete("B25").unwrap(),
            top: false,
        };
        let h0 = h - a;
        let k = 2e5 / (18.5 / 0.0015);
        let mu = 2.0 * one / (b * h0);
        let x = h0 * ((k * mu * (k * mu + 2.0)).sqrt() - k * mu);
        let stress = 50e6 / (2.0 * one * (h0 - x / 3.0));
        let f = Opens { n: 0.0, m: 50e6 };
        assert!(
            (p.stress(f) / stress - 1.0).abs() < 1e-9,
            "{} {stress}",
            p.stress(f)
        );
        // Cracks 400 mm apart: the bars are few.
        assert_eq!(p.between(), 400.0);
        // The section of concrete alone cracks at 1.3·bh²/6·1.55 = 16.8 kN·m, with its bars a
        // little later.
        let crc = p.cracks_at(0.0);
        assert!((16.8e6..18.5e6).contains(&crc), "{crc}");
        let hangs = 1.0 - 0.8 * crc / 50e6;
        let by_hand = 0.5 * hangs * stress / 2e5 * 400.0;
        assert!((p.width(f, false) / by_hand - 1.0).abs() < 1e-9);
        assert!((p.width(f, true) / (1.4 * by_hand) - 1.0).abs() < 1e-9);
        // Under less than cracks it there is no crack, and the two widths of the code meet
        // when all the loads act long.
        assert_eq!(p.width(Opens { n: 0.0, m: 15e6 }, true), 0.0);
        let [after, short] = p.widths(f, f);
        assert_eq!(after, short);
        // A thrust closes a crack, a pull opens it.
        let with = |n: f64| p.width(Opens { n, m: 50e6 }, true);
        assert!(with(50e3) < with(0.0) && with(0.0) < with(-50e3));
    }
}
