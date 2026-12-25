// SPDX-License-Identifier: AGPL-3.0-or-later
//! What is sold in a country (PR 4.1, `data/countries/<country>.json`): its grades of
//! concrete and steel with the class of the norm package each stands for, and its driven
//! piles. A house is built of what the shops there have; the codes count in their own
//! classes, so the data keep both.
//!
//! The files `inputs/local/<country>-materials.json` and `-piles.json` of a project go
//! before these ([`Country::with_local`], PR 4.2): what the builder of the house can buy. So
//! does `-rebar.json`, the bars he can buy ([`Country::with_bars`], PR 5.2). They need no
//! sources; a grade that stands for a class it does not reach is refused as in the data of
//! the program.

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

/// Bars that stirrups are bent of. Steel that does not reach the class it is reckoned by has a
/// `share` of its strength.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StirrupGrade {
    pub grade: String,
    pub class: String,
    #[serde(default = "whole_share")]
    pub share: f64,
    #[serde(default = "yes")]
    pub ribbed: bool,
    pub diameters_mm: Vec<i64>,
}

fn whole_share() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// The bars a house is reinforced with there (PR 5.2).
#[derive(Clone, Debug, PartialEq)]
pub struct BarShop {
    /// Of the bars that carry, and of those that nets of slabs are tied of; none where nobody
    /// has said which.
    pub main_mm: Vec<i64>,
    pub net_mm: Option<Vec<i64>>,
    pub stirrups: Vec<StirrupGrade>,
    /// How long a bar comes.
    pub stock_mm: Vec<i64>,
    /// The price of an hour of the one who ties them, in kilograms of steel; none where
    /// nobody has said it.
    pub hour_kg: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShopFile {
    #[allow(dead_code)]
    #[serde(default)]
    note: String,
    main_mm: Vec<i64>,
    #[serde(default)]
    net_mm: Option<Vec<i64>>,
    stirrups: Vec<StirrupGrade>,
    stock_mm: Vec<i64>,
    #[serde(default)]
    hour_kg: Option<f64>,
    #[allow(dead_code)]
    #[serde(default)]
    source: Option<Cite>,
}

impl ShopFile {
    fn read(self) -> Result<BarShop, String> {
        let thick = |d: &i64| (5..=50).contains(d);
        let sound = !self.main_mm.is_empty()
            && self
                .main_mm
                .iter()
                .chain(self.net_mm.iter().flatten())
                .all(thick)
            && self.net_mm.as_ref().is_none_or(|n| !n.is_empty())
            && !self.stirrups.is_empty()
            && self.stirrups.iter().all(|s| {
                !s.diameters_mm.is_empty()
                    && s.diameters_mm.iter().all(thick)
                    && 0.0 < s.share
                    && s.share <= 1.0
            })
            && !self.stock_mm.is_empty()
            && self.stock_mm.iter().all(|l| (3_000..=18_000).contains(l))
            && self.hour_kg.is_none_or(|h| (0.0..=200.0).contains(&h));
        let shop = BarShop {
            main_mm: self.main_mm,
            net_mm: self.net_mm,
            stirrups: self.stirrups,
            stock_mm: self.stock_mm,
            hour_kg: self.hour_kg,
        };
        sound.then_some(shop).ok_or_else(|| "bars: sizes".into())
    }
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

/// A rectangle of latitudes and longitudes the country lies in.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bounds {
    lat: [f64; 2],
    lon: [f64; 2],
    #[allow(dead_code)]
    #[serde(rename = "source", deserialize_with = "skip")]
    source: (),
}

fn skip<'de, D: serde::Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    serde::de::IgnoredAny::deserialize(d).map(|_| ())
}

/// Whether snow falls in the country at all (PR 4.3).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowOf {
    falls: bool,
    #[allow(dead_code)]
    source: Cite,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CountryFile {
    #[allow(dead_code)]
    note: String,
    country: String,
    bounds: Bounds,
    #[serde(default)]
    snow: Option<SnowOf>,
    documents: Documents,
    #[serde(default)]
    to_five_pct_mpa: Option<Number>,
    #[serde(default)]
    concrete: Option<ConcreteTable>,
    #[serde(default)]
    rebar: Option<RebarTable>,
    #[serde(default)]
    shop: Option<ShopFile>,
    piles: PileTable,
}

/// A pile of a catalogue: its section and the lengths it comes in.
#[derive(Clone, Debug, PartialEq)]
pub struct CatalogPile {
    pub id: String,
    /// The grade of its concrete, where the catalogue names one.
    pub grade: Option<String>,
    pub spec: PileSpec,
    /// The lengths of one piece, `step_mm` apart.
    pub from_mm: i64,
    pub to_mm: i64,
    pub step_mm: i64,
    /// The longest pile of pieces joined on the site.
    pub jointed_to_mm: i64,
}

/// `inputs/local/<country>-materials.json`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalMaterials {
    #[allow(dead_code)]
    #[serde(default)]
    note: String,
    #[serde(default)]
    concrete: Vec<ConcreteGrade>,
    #[serde(default)]
    rebar: Vec<RebarGrade>,
    #[serde(default)]
    diameters_mm: Vec<i64>,
}

/// A row of `inputs/local/<country>-piles.json`: a square driven pile, its lengths in one
/// piece from `from_mm` to `to_mm` every `step_mm`, joined up to `jointed_to_mm`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalPile {
    id: String,
    side_mm: i64,
    from_mm: i64,
    to_mm: i64,
    #[serde(default)]
    step_mm: Option<i64>,
    #[serde(default)]
    jointed_to_mm: Option<i64>,
    #[serde(default)]
    concrete: Option<String>,
    #[serde(default)]
    class: Option<String>,
    #[serde(default)]
    maker_t: Option<f64>,
    #[serde(default)]
    prestress_mpa: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalPiles {
    #[allow(dead_code)]
    #[serde(default)]
    note: String,
    piles: Vec<LocalPile>,
}

/// The materials and the piles of a country.
#[derive(Clone, Debug)]
pub struct Country {
    pub code: String,
    bounds: Bounds,
    /// No snow falls anywhere in it: a roof there bears none.
    pub snow_free: bool,
    pub concrete: Vec<ConcreteGrade>,
    pub rebar: Vec<RebarGrade>,
    pub bars_mm: Vec<i64>,
    /// None where nothing is known of it.
    pub shop: Option<BarShop>,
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

/// Every grade reaches the class it stands for: the highest class whose cube is not
/// stronger than the one the cylinder gives, `less` MPa taken off it.
fn reach(concrete: &[ConcreteGrade], less: f64) -> Result<(), String> {
    for c in concrete {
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
    Ok(())
}

/// What a local file leaves out of a pile.
const LOCAL_STEP_MM: i64 = 1000;
/// The margin of [`reach`] for local grades: that of the countries.
const LOCAL_LESS_MPA: f64 = 1.1;

impl Country {
    /// Whether a point lies in the rectangle of the country.
    pub fn holds(&self, lat: f64, lon: f64) -> bool {
        let (a, b) = (self.bounds.lat, self.bounds.lon);
        (a[0]..=a[1]).contains(&lat) && (b[0]..=b[1]).contains(&lon)
    }

    /// The country with the materials and the piles of the files of a project before its
    /// own: a list a file has takes the place of the whole list of the country.
    pub fn with_local(
        &self,
        materials: Option<&str>,
        piles: Option<&str>,
    ) -> Result<Country, String> {
        let mut c = self.clone();
        if let Some(text) = materials {
            let f: LocalMaterials = serde_json::from_str(text).map_err(|e| e.to_string())?;
            if !f.concrete.is_empty() {
                reach(&f.concrete, LOCAL_LESS_MPA)?;
                c.concrete = f.concrete;
            }
            if !f.rebar.is_empty() {
                c.rebar = f.rebar;
            }
            if !f.diameters_mm.is_empty() {
                // What the builder can buy goes before what is sold in the country.
                if let Some(shop) = &mut c.shop {
                    shop.main_mm.clone_from(&f.diameters_mm);
                    shop.net_mm = Some(f.diameters_mm.clone());
                }
                c.bars_mm = f.diameters_mm;
            }
        }
        if let Some(text) = piles {
            let f: LocalPiles = serde_json::from_str(text).map_err(|e| e.to_string())?;
            if f.piles.is_empty() {
                return Err("piles: empty".into());
            }
            c.piles = f
                .piles
                .into_iter()
                .map(|p| {
                    let concrete = match (&p.concrete, &p.class) {
                        (Some(g), None) => c
                            .concrete
                            .iter()
                            .find(|x| x.grade == *g)
                            .map(|x| x.class.clone())
                            .ok_or_else(|| format!("{}: no grade {g}", p.id))?,
                        (None, Some(class)) => class.clone(),
                        _ => return Err(format!("{}: a grade or a class, not both", p.id)),
                    };
                    let jointed_to_mm = p.jointed_to_mm.unwrap_or(p.to_mm);
                    let step_mm = p.step_mm.unwrap_or(LOCAL_STEP_MM);
                    let sound = (100..=1000).contains(&p.side_mm)
                        && 0 < p.from_mm
                        && p.from_mm <= p.to_mm
                        && p.to_mm <= jointed_to_mm
                        && step_mm > 0
                        && p.maker_t.is_none_or(|t| t > 0.0)
                        && p.prestress_mpa.is_none_or(|s| s >= 0.0);
                    if !sound {
                        return Err(format!("{}: sizes", p.id));
                    }
                    Ok(CatalogPile {
                        grade: p.concrete,
                        spec: PileSpec {
                            side_mm: p.side_mm,
                            concrete,
                            rebar: None,
                            prestress_mpa: p.prestress_mpa,
                            maker_kn: p.maker_t.map(|t| t * G),
                        },
                        id: p.id,
                        from_mm: p.from_mm,
                        to_mm: p.to_mm,
                        step_mm,
                        jointed_to_mm,
                    })
                })
                .collect::<Result<_, String>>()?;
        }
        Ok(c)
    }

    /// The country with the bars of the file `inputs/local/<country>-rebar.json` of a project
    /// in place of those its shops have (PR 5.2).
    pub fn with_bars(&self, text: &str) -> Result<Country, String> {
        let f: ShopFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let mut shop = f.read()?;
        // A file that does not speak of nets leaves them to the shops of the country.
        shop.net_mm = shop
            .net_mm
            .or(self.shop.as_ref().and_then(|s| s.net_mm.clone()));
        let mut c = self.clone();
        c.shop = Some(shop);
        Ok(c)
    }

    fn read(text: &str) -> Result<Country, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let f: CountryFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
        every_number_cited(&f.documents, &f.country, &v)?;
        let concrete = f.concrete.map(|t| t.rows).unwrap_or_default();
        let less = f.to_five_pct_mpa.map_or(0.0, |n| n.v);
        reach(&concrete, less)?;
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
                grade: p.concrete,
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
            bounds: f.bounds,
            snow_free: f.snow.is_some_and(|s| !s.falls),
            concrete,
            rebar,
            bars_mm,
            shop: f.shop.map(ShopFile::read).transpose()?,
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

    #[test]
    fn a_point_lies_in_a_country() {
        let (ru, th) = (country("ru").unwrap(), country("th").unwrap());
        assert!(th.holds(8.6, 98.4) && !ru.holds(8.6, 98.4));
        assert!(ru.holds(55.7, 37.6) && !th.holds(55.7, 37.6));
        assert!(!ru.holds(19.4, -99.1) && !th.holds(19.4, -99.1));
        assert!(th.snow_free && !ru.snow_free);
    }

    /// The files of a project take the place of the lists they have, and only of those.
    #[test]
    fn local_files_go_first() {
        let th = country("th").unwrap();
        let m = r#"{"concrete": [{"grade": "fc' 240 ksc", "fc_ksc": 240, "class": "B25"},
                                 {"grade": "fc' 400 ksc", "fc_ksc": 400, "class": "B45"}]}"#;
        let p = r#"{"note": "the yard next door", "piles": [
            {"id": "P-30", "side_mm": 300, "from_mm": 6000, "to_mm": 9000, "step_mm": 1500,
             "jointed_to_mm": 24000, "concrete": "fc' 400 ksc", "maker_t": 60}]}"#;
        let c = th.with_local(Some(m), Some(p)).unwrap();
        assert_eq!((c.concrete.len(), c.rebar.len()), (2, th.rebar.len()));
        assert_eq!(c.piles.len(), 1);
        assert_eq!(c.piles[0].spec.concrete, "B45");
        assert_eq!(
            (c.piles[0].step_mm, c.piles[0].jointed_to_mm),
            (1500, 24000)
        );
        assert_eq!(th.with_local(None, None).unwrap().piles, th.piles);
        for (a, b) in [
            ("\"class\": \"B45\"", "\"class\": \"B50\""),
            ("\"fc_ksc\": 240", "\"fck\": 240"),
        ] {
            assert!(
                th.with_local(Some(&m.replacen(a, b, 1)), None).is_err(),
                "{b}"
            );
        }
        for (a, b) in [
            ("fc' 400 ksc", "fc' 500 ksc"),
            ("\"to_mm\": 9000", "\"to_mm\": 5000"),
            ("\"side_mm\": 300", "\"side_mm\": 30"),
            ("\"id\"", "\"name\""),
        ] {
            assert!(
                th.with_local(Some(m), Some(&p.replacen(a, b, 1))).is_err(),
                "{b}"
            );
        }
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
