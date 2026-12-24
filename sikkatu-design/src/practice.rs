// SPDX-License-Identifier: AGPL-3.0-or-later
//! How bars are chosen among all that the code allows (`data/rebar.json`, PR 5.2): what the
//! shops of the country sell, how few diameters a house does with, what an hour of the one who
//! ties them costs. The numbers are our own; those of the code stand in
//! [`sikkatu_norms::details`].

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_norms::country::Country;
use sikkatu_norms::NormPackage;

/// The density of steel, kg/m³.
const STEEL: f64 = 7850.0;

/// The area of a bar, mm².
pub fn area(d: f64) -> f64 {
    core::f64::consts::FRAC_PI_4 * d * d
}

/// The mass of a metre of a bar, kg.
pub fn kg_m(d: f64) -> f64 {
    STEEL * 1e-6 * area(d)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Main {
    pub least_mm: i64,
    pub apart_mm: i64,
    pub kinds: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spacer {
    pub frame: f64,
    pub ground: f64,
    pub between: f64,
    /// How many times thicker a bar with ribs is than its number says.
    pub ribs: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ends {
    pub least_pct: f64,
    pub most_pct: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfBeam {
    pub most_pct: f64,
    /// The farthest two stirrups stand, in diameters of the bars they hold.
    pub tie_bars: f64,
    /// A load this many times larger bends a beam before it shears it.
    pub warns: f64,
}

/// What it costs a house to have more of something, in kilograms of steel.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kinds {
    pub diameter: f64,
    /// Another cage of columns, another pair of steps of stirrups.
    pub column: f64,
    pub ties: f64,
    /// A bar of a column over the four in its corners, a mark more in a beam, a second row.
    pub bar: f64,
    pub piece: f64,
    pub row: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Least {
    pub least_mm: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mistake {
    pub down_mm: f64,
    /// What is left of the strength of concrete.
    pub concrete: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sold {
    main_mm: Vec<i64>,
    stirrup_mm: Vec<i64>,
    stock_mm: Vec<i64>,
}

/// `data/rebar.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Practice {
    #[allow(dead_code)]
    note: String,
    pub main: Main,
    pub stirrup: Least,
    pub steps_mm: Vec<i64>,
    pub spacer_mm: Spacer,
    pub column: Ends,
    pub beam: OfBeam,
    hours_t: BTreeMap<String, Vec<[f64; 2]>>,
    hour_kg: f64,
    pub kind_kg: Kinds,
    pub round_mm: f64,
    pub mistake: Mistake,
    sold: Sold,
}

/// The text of the file: a design remembers its hash.
pub const TEXT: &str = include_str!("../../data/rebar.json");

pub fn practice() -> &'static Practice {
    static P: OnceLock<Practice> = OnceLock::new();
    P.get_or_init(|| {
        let p: Practice = serde_json::from_str(TEXT).unwrap_or_else(|e| panic!("rebar.json: {e}"));
        assert!(
            ["bars", "ties"].iter().all(|k| p.hours_t.contains_key(*k)),
            "rebar.json: hours_t"
        );
        p
    })
}

/// A bar stirrups are bent of.
#[derive(Clone, Debug, PartialEq)]
pub struct TieBar {
    pub grade: String,
    pub class: String,
    pub d: f64,
    pub ribbed: bool,
    /// Its strength across a beam, MPa.
    pub rsw: f64,
}

/// What the bars of a house are chosen from.
#[derive(Clone, Debug)]
pub struct Shop {
    /// The diameters of the bars that carry, the thinner first.
    pub main: Vec<i64>,
    pub ties: Vec<TieBar>,
    /// How long bars come, mm, the shorter first.
    pub stock: Vec<i64>,
    /// The price of an hour of work in kilograms of steel, and of having more of something.
    pub hour_kg: f64,
    pub kinds: Kinds,
}

impl Shop {
    /// The shops of a country, or those of a place nothing is known of. The bars that carry
    /// are of the class `class` and the grade `grade`. None when the package has no such
    /// class.
    pub fn of(
        country: Option<&Country>,
        norms: &dyn NormPackage,
        class: &str,
        grade: &str,
    ) -> Option<Shop> {
        let p = practice();
        let thick = |d: &i64| *d >= p.stirrup.least_mm;
        let known = country.and_then(|c| c.shop.as_ref());
        let mut shop = match known {
            Some(s) => {
                let mut ties = Vec::new();
                for t in &s.stirrups {
                    let rsw = norms.rebar(&t.class)?.rsw_mpa * t.share;
                    ties.extend(t.diameters_mm.iter().filter(|d| thick(d)).map(|d| TieBar {
                        grade: t.grade.clone(),
                        class: t.class.clone(),
                        d: *d as f64,
                        ribbed: t.ribbed,
                        rsw,
                    }));
                }
                Shop {
                    main: s.main_mm.clone(),
                    ties,
                    stock: s.stock_mm.clone(),
                    hour_kg: s.hour_kg.unwrap_or(p.hour_kg),
                    kinds: p.kind_kg,
                }
            }
            None => {
                let rsw = norms.rebar(class)?.rsw_mpa;
                let of = p.sold.stirrup_mm.iter().filter(|d| thick(d));
                Shop {
                    main: p.sold.main_mm.clone(),
                    ties: of
                        .map(|d| TieBar {
                            grade: grade.to_string(),
                            class: class.to_string(),
                            d: *d as f64,
                            ribbed: true,
                            rsw,
                        })
                        .collect(),
                    stock: p.sold.stock_mm.clone(),
                    hour_kg: p.hour_kg,
                    kinds: p.kind_kg,
                }
            }
        };
        shop.main.retain(|d| *d >= p.main.least_mm);
        shop.main.sort_unstable();
        shop.stock.sort_unstable();
        (!shop.main.is_empty() && !shop.ties.is_empty() && !shop.stock.is_empty()).then_some(shop)
    }

    /// The sets of diameters a house may be built of: no more than a few, each to be told from
    /// the next by eye.
    pub fn sets(&self) -> Vec<Vec<i64>> {
        let m = &practice().main;
        let mut out: Vec<Vec<i64>> = vec![Vec::new()];
        for d in &self.main {
            let more: Vec<Vec<i64>> = out
                .iter()
                .filter(|s| s.len() < m.kinds && s.last().is_none_or(|l| d - l >= m.apart_mm))
                .map(|s| s.iter().chain([d]).copied().collect())
                .collect();
            out.extend(more);
        }
        out.retain(|s| !s.is_empty());
        out
    }

    /// The hours it takes one man to tie `metres` of a bar, `bent` into stirrups or not.
    pub fn hours(d: f64, metres: f64, bent: bool) -> f64 {
        let rows = &practice().hours_t[if bent { "ties" } else { "bars" }];
        let after = rows.iter().position(|r| r[0] >= d);
        let hours = match after {
            Some(0) => rows[0][1],
            None => rows[rows.len() - 1][1],
            Some(i) => {
                let ([d0, h0], [d1, h1]) = (rows[i - 1], rows[i]);
                h0 + (h1 - h0) * (d - d0) / (d1 - d0)
            }
        };
        kg_m(d) * metres / 1000.0 * hours
    }

    fn price(&self, d: f64, metres: f64, bent: bool) -> f64 {
        kg_m(d) * metres + Shop::hours(d, metres, bent) * self.hour_kg
    }

    /// What `metres` of a bar cost, bought and tied, in kilograms of steel.
    pub fn bars(&self, d: f64, metres: f64) -> f64 {
        self.price(d, metres, false)
    }

    /// The same of a bar bent into stirrups.
    pub fn ties(&self, d: f64, metres: f64) -> f64 {
        self.price(d, metres, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_norms::country::country;
    use sikkatu_norms::package;

    fn shop(code: &str) -> Shop {
        let norms = package("sp-ru").unwrap();
        Shop::of(country(code), norms, "A400", "SD40").unwrap()
    }

    /// No two diameters of a house look alike, and there are never more than three.
    #[test]
    fn diameters_told_apart() {
        for code in ["th", "ru"] {
            let sets = shop(code).sets();
            assert!(sets.contains(&vec![12, 16, 20]) && sets.contains(&vec![16]));
            for s in sets {
                assert!(
                    s.len() <= 3 && s.windows(2).all(|w| w[1] - w[0] >= 4),
                    "{s:?}"
                );
            }
        }
    }

    /// Thin bars take more hours: a kilogram of them costs more.
    #[test]
    fn a_kilogram_tied() {
        for code in ["th", "ru"] {
            let s = shop(code);
            let kilo = |d: f64| s.bars(d, 1.0) / kg_m(d);
            assert!((1.0..1.4).contains(&kilo(12.0)));
            for w in s.main.windows(2) {
                assert!(kilo(w[0] as f64) >= kilo(w[1] as f64) - 1e-12);
            }
            assert!(s.ties(10.0, 1.0) > s.bars(10.0, 1.0));
            assert!(s.ties.iter().all(|t| t.d >= 8.0 && t.rsw > 100.0));
        }
        assert!(country("ru").unwrap().shop.is_none());
        assert_eq!(shop("th").ties[0].grade, "SR24");
        assert!((kg_m(16.0) - 1.578).abs() < 1e-3);
    }
}
