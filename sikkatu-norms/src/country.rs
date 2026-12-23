// SPDX-License-Identifier: AGPL-3.0-or-later
//! What is sold in a country (PR 4.1, `data/countries/<country>.json`): its grades of
//! concrete and steel with the class of the norm package each stands for, and its driven
//! piles. A house is built of what the shops there have; the codes count in their own
//! classes, so the data keep both. The files `inputs/local/<country>-materials.json` and
//! `-piles.json` of a project go before these.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;

use crate::cite::{every_number_cited, Cite, Documents, Number};
use crate::pile::PileSpec;
use crate::seismic::G;

/// A grade of concrete by the strength of a cylinder.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcreteGrade {
    pub grade: String,
    /// kgf/cm².
    pub fc_ksc: f64,
    /// The class of the norm package.
    pub class: String,
}

/// A grade of reinforcement.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RebarGrade {
    pub grade: String,
    pub fy_mpa: f64,
    pub fu_mpa: f64,
    pub elongation_pct: f64,
    pub class: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConcreteTable {
    #[allow(dead_code)]
    source: Cite,
    rows: Vec<ConcreteGrade>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RebarTable {
    #[allow(dead_code)]
    source: Cite,
    rows: Vec<RebarGrade>,
    diameters_mm: Vec<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PileRow {
    id: String,
    side_mm: i64,
    from_mm: i64,
    to_mm: i64,
    jointed_to_mm: i64,
    /// A grade of this file, or
    #[serde(default)]
    concrete: Option<String>,
    /// a class of the package.
    #[serde(default)]
    class: Option<String>,
    /// Tons.
    #[serde(default)]
    maker_t: Option<f64>,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PileTable {
    rows: Vec<PileRow>,
    step_mm: Number,
    #[serde(default)]
    prestress_mpa: Option<Number>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CountryFile {
    #[allow(dead_code)]
    note: String,
    country: String,
    documents: Documents,
    #[serde(default)]
    to_five_pct_mpa: Option<Number>,
    #[serde(default)]
    concrete: Option<ConcreteTable>,
    #[serde(default)]
    rebar: Option<RebarTable>,
    piles: PileTable,
}

/// A pile of a catalogue: its section and the lengths it comes in.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogPile {
    pub id: String,
    pub spec: PileSpec,
    /// The lengths of one piece, `step_mm` apart.
    pub from_mm: i64,
    pub to_mm: i64,
    pub step_mm: i64,
    /// The longest pile of pieces joined on the site.
    pub jointed_to_mm: i64,
}

/// The materials and the piles of a country.
#[derive(Debug)]
pub struct Country {
    pub code: String,
    pub concrete: Vec<ConcreteGrade>,
    pub rebar: Vec<RebarGrade>,
    pub bars_mm: Vec<i64>,
    pub piles: Vec<CatalogPile>,
}

/// The pairs of strengths of EN 206, a cylinder and a cube of the same concrete, MPa.
const PAIRS: [(f64, f64); 7] = [
    (12.0, 15.0),
    (16.0, 20.0),
    (20.0, 25.0),
    (25.0, 30.0),
    (30.0, 37.0),
    (35.0, 45.0),
    (40.0, 50.0),
];

/// The strength of a cube a class of the package (`B25`) stands for, MPa.
fn cube(class: &str) -> Option<f64> {
    class.strip_prefix('B')?.parse().ok()
}

impl Country {
    fn read(text: &str) -> Result<Country, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let f: CountryFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        every_number_cited(&f.documents, &f.country, &v)?;
        let concrete = f.concrete.map(|t| t.rows).unwrap_or_default();
        let less = f.to_five_pct_mpa.map_or(0.0, |n| n.v);
        for c in &concrete {
            // The highest class whose cube is not stronger than the one the cylinder gives.
            let cylinder = c.fc_ksc * G / 100.0 - less;
            let own = PAIRS.iter().rev().find(|(cyl, _)| *cyl <= cylinder);
            let safe = match (own, cube(&c.class)) {
                (Some((_, a)), Some(b)) => b <= *a,
                _ => false,
            };
            if !safe {
                return Err(format!("{}: {} is too much", c.grade, c.class));
            }
        }
        let mut piles = Vec::new();
        for p in f.piles.rows {
            let class = match (&p.concrete, &p.class) {
                (Some(g), None) => concrete
                    .iter()
                    .find(|c| c.grade == *g)
                    .map(|c| c.class.clone())
                    .ok_or_else(|| format!("{}: no grade {g}", p.id))?,
                (None, Some(c)) => c.clone(),
                _ => return Err(format!("{}: a grade or a class, not both", p.id)),
            };
            if p.from_mm > p.to_mm || p.to_mm > p.jointed_to_mm {
                return Err(format!("{}: lengths", p.id));
            }
            piles.push(CatalogPile {
                spec: PileSpec {
                    side_mm: p.side_mm,
                    concrete: class,
                    rebar: None,
                    prestress_mpa: f.piles.prestress_mpa.as_ref().map(|n| n.v),
                    maker_kn: p.maker_t.map(|t| t * G),
                },
                id: p.id,
                from_mm: p.from_mm,
                to_mm: p.to_mm,
                step_mm: f.piles.step_mm.v as i64,
                jointed_to_mm: p.jointed_to_mm,
            });
        }
        let (rebar, bars_mm) = f
            .rebar
            .map(|t| (t.rows, t.diameters_mm))
            .unwrap_or_default();
        Ok(Country {
            code: f.country,
            concrete,
            rebar,
            bars_mm,
            piles,
        })
    }
}

/// The countries with data.
pub fn countries() -> &'static [Country] {
    static C: OnceLock<Vec<Country>> = OnceLock::new();
    C.get_or_init(|| {
        [
            include_str!("../../data/countries/ru.json"),
            include_str!("../../data/countries/th.json"),
        ]
        .iter()
        .map(|t| Country::read(t).unwrap_or_else(|e| panic!("data/countries: {e}")))
        .collect()
    })
}

/// The country with this code (`th`).
pub fn country(code: &str) -> Option<&'static Country> {
    countries().iter().find(|c| c.code == code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{package, NormPackage};

    /// Every grade stands for a class the package has and is no weaker than it.
    #[test]
    fn grades_stand_for_classes_of_the_package() {
        let p: &dyn NormPackage = package("sp-ru").unwrap();
        for c in countries() {
            for g in &c.concrete {
                assert!(p.concrete(&g.class).is_some(), "{}", g.class);
            }
            for g in &c.rebar {
                let r = p.rebar(&g.class).unwrap();
                assert!(r.rs_n_mpa <= g.fy_mpa && g.fy_mpa < g.fu_mpa, "{}", g.grade);
            }
            assert!(!c.piles.is_empty());
            for x in &c.piles {
                assert!(p.concrete(&x.spec.concrete).is_some(), "{}", x.id);
                assert!(x.spec.side_mm >= 180 && x.step_mm > 0, "{}", x.id);
            }
        }
        assert!(country("xx").is_none());
    }

    /// 240 ksc is 23.5 MPa of a cylinder, C20/25 after the change of the fractile: B25,
    /// and never B30.
    #[test]
    fn a_class_is_never_above_its_cylinder() {
        let th = include_str!("../../data/countries/th.json");
        assert!(Country::read(th).is_ok());
        for (from, to) in [
            (
                "\"fc_ksc\": 240, \"class\": \"B25\"",
                "\"fc_ksc\": 240, \"class\": \"B30\"",
            ),
            (
                "\"fc_ksc\": 320, \"class\": \"B35\"",
                "\"fc_ksc\": 320, \"class\": \"B40\"",
            ),
            (
                "\"concrete\": \"fc' 350 ksc\"",
                "\"concrete\": \"fc' 360 ksc\"",
            ),
            ("\"doc\": \"tis24\"", "\"doc\": \"tis25\""),
        ] {
            assert!(th.contains(from), "{from}");
            assert!(Country::read(&th.replacen(from, to, 1)).is_err(), "{to}");
        }
    }
}
