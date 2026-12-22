// SPDX-License-Identifier: AGPL-3.0-or-later
//! The seismicity of a site abroad in the points of the norm package.
//!
//! A national standard of the ASCE 7 kind gives the spectral accelerations of the largest
//! considered earthquake on rock, `Ss` and `S1`, in g; the package works in points. The
//! two spectra are matched by their plateaus: that of the standard is
//! `SDS = 2/3 * Fa * Ss`, that of the package `beta_max * A`, so `A = SDS * g / beta_max`.
//! One point more is twice the acceleration, 7 points are `a_7`; a fraction of a point
//! rounds to the nearest whole one, a half up.
//!
//! There is no logarithm: the border between `k` and `k + 1` points is
//! `a_7 * 2^(k - 6.5)`, so the squares are compared, and a value on the border goes up on
//! every machine alike.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::sp_ru::SeismicScale;
use crate::Source;

/// The acceleration of gravity, m/s².
pub const G: f64 = 9.80665;

/// The class of the ground of a site: hard rock, rock, dense, ordinary and soft soil.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SiteClass {
    A,
    B,
    C,
    D,
    E,
}

/// A table of a site coefficient: its values at the accelerations `at_g`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Coefficient {
    clause: String,
    at_g: Vec<f64>,
    #[serde(rename = "A")]
    a: Vec<f64>,
    #[serde(rename = "B")]
    b: Vec<f64>,
    #[serde(rename = "C")]
    c: Vec<f64>,
    #[serde(rename = "D")]
    d: Vec<f64>,
    #[serde(rename = "E")]
    e: Vec<f64>,
}

impl Coefficient {
    fn row(&self, class: SiteClass) -> &[f64] {
        match class {
            SiteClass::A => &self.a,
            SiteClass::B => &self.b,
            SiteClass::C => &self.c,
            SiteClass::D => &self.d,
            SiteClass::E => &self.e,
        }
    }

    /// The value at `s`: linear between the columns, the outer ones beyond them.
    fn at(&self, class: SiteClass, s: f64) -> f64 {
        let row = self.row(class);
        let i = self.at_g.iter().take_while(|&&x| x < s).count();
        if i == 0 {
            return row[0];
        }
        if i == self.at_g.len() {
            return row[i - 1];
        }
        let (x0, x1) = (self.at_g[i - 1], self.at_g[i]);
        row[i - 1] + (row[i] - row[i - 1]) * (s - x0) / (x1 - x0)
    }

    fn sound(&self) -> bool {
        let rows = [&self.a, &self.b, &self.c, &self.d, &self.e];
        !self.at_g.is_empty()
            && self.at_g.windows(2).all(|w| w[0] < w[1])
            && rows.iter().all(|r| r.len() == self.at_g.len())
            && !self.clause.trim().is_empty()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    doc: String,
    edition: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Share {
    num: f64,
    den: f64,
    clause: String,
}

/// The site coefficients of a national standard, `data/hazards/<country>/site.json`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NationalSpectrum {
    #[allow(dead_code)]
    note: String,
    document: Document,
    fa: Coefficient,
    fv: Coefficient,
    design_share: Share,
}

/// The seismicity of a site and the steps to it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Seismicity {
    pub fa: f64,
    pub fv: f64,
    /// The plateau of the design spectrum and its value at 1 s, in g.
    pub sds_g: f64,
    pub sd1_g: f64,
    /// The acceleration of the ground of the same plateau in the package.
    pub a_eq_mps2: f64,
    /// Whole points. Below the least of the package no seismic loads are counted, above
    /// the greatest the package does not apply.
    pub points: u8,
}

/// The country packages built into the program.
const BUILT_IN: [(&str, &str); 1] = [("th", include_str!("../../data/hazards/th/site.json"))];

/// The spectrum of the standard of a country, by its two letters.
pub fn national(country: &str) -> Option<&'static NationalSpectrum> {
    static N: OnceLock<Vec<(&str, NationalSpectrum)>> = OnceLock::new();
    N.get_or_init(|| {
        BUILT_IN
            .iter()
            .map(|(c, text)| {
                let n: NationalSpectrum = serde_json::from_str(text)
                    .unwrap_or_else(|e| panic!("data/hazards/{c}/site.json: {e}"));
                assert!(n.sound(), "data/hazards/{c}/site.json");
                (*c, n)
            })
            .collect()
    })
    .iter()
    .find(|(c, _)| *c == country)
    .map(|(_, n)| n)
}

/// Whole points for the acceleration of the ground `a`, m/s²; from 0 to 12.
pub fn points_of(a: f64, scale: &SeismicScale) -> u8 {
    // The square over that of 7 points is 1/2 at 6.5 points and four times more each point.
    let r = (a / scale.a_7_mps2) * (a / scale.a_7_mps2);
    let mut points = 7u8;
    let mut border = 0.5;
    if r >= border {
        while points < 12 && r >= border * 4.0 {
            border *= 4.0;
            points += 1;
        }
        return points;
    }
    while points > 0 && r < border {
        border /= 4.0;
        points -= 1;
    }
    points
}

impl NationalSpectrum {
    fn sound(&self) -> bool {
        let words = [
            &self.document.doc,
            &self.document.edition,
            &self.design_share.clause,
        ];
        self.fa.sound()
            && self.fv.sound()
            && self.design_share.den > 0.0
            && words.iter().all(|w| !w.trim().is_empty())
    }

    /// Where the coefficients come from.
    pub fn sources(&self) -> Vec<Source> {
        [&self.fa.clause, &self.fv.clause, &self.design_share.clause]
            .into_iter()
            .map(|clause| Source {
                doc: self.document.doc.clone(),
                edition: self.document.edition.clone(),
                clause: clause.clone(),
            })
            .collect()
    }

    /// The seismicity of a site with `ss` and `s1` (g, on rock) and the ground `class`, in
    /// the points of `scale`.
    pub fn seismicity(
        &self,
        ss: f64,
        s1: f64,
        class: SiteClass,
        scale: &SeismicScale,
    ) -> Seismicity {
        let (fa, fv) = (self.fa.at(class, ss), self.fv.at(class, s1));
        let share = |v: f64| v * self.design_share.num / self.design_share.den;
        let (sds_g, sd1_g) = (share(fa * ss), share(fv * s1));
        let a_eq_mps2 = sds_g * G / scale.beta_max;
        Seismicity {
            fa,
            fv,
            sds_g,
            sd1_g,
            a_eq_mps2,
            points: points_of(a_eq_mps2, scale),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sp_ru::sp_ru;

    #[test]
    fn points_double_the_acceleration() {
        let s = sp_ru().seismic_scale();
        for (a, points) in [
            (0.25, 5),
            (0.5, 6),
            (0.7, 6),
            (0.5f64.sqrt(), 7),
            (1.0, 7),
            (1.41, 7),
            (2.0f64.sqrt() + 1e-12, 8),
            (2.0, 8),
            (4.0, 9),
            (8.0, 10),
            (1000.0, 12),
            (0.0, 0),
        ] {
            assert_eq!(points_of(a, s), points, "{a}");
        }
    }

    #[test]
    fn coefficients_run_straight_between_the_columns() {
        let n = national("th").unwrap();
        assert_eq!(n.fa.at(SiteClass::D, 0.1), 1.6);
        assert_eq!(n.fa.at(SiteClass::D, 0.25), 1.6);
        assert!((n.fa.at(SiteClass::D, 0.375) - 1.5).abs() < 1e-12);
        assert_eq!(n.fa.at(SiteClass::E, 2.0), 0.9);
        assert!((n.fv.at(SiteClass::C, 0.117) - 1.683).abs() < 1e-12);
        assert_eq!(n.sources().len(), 3);
        assert!(national("zz").is_none());
    }
}
