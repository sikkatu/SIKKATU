// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the heavy things of a user weigh and how large they are when the user has not said it
//! (PR 4.8, `data/things.json`): a tank by its litres, a piano as pianos are, solar panels by
//! the square metre of the roof. Practice, not a norm; every number names where it was taken
//! from.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;
use sikkatu_model::{RoofKind, ThingKind};

use crate::cite::{every_number_cited, whole, Cite, Documents};
use crate::Source;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SizeRow {
    litres: f64,
    size_mm: [i64; 3],
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StandingRow {
    #[serde(default)]
    litres: Option<f64>,
    #[serde(default)]
    kg_per_litre: Option<f64>,
    #[serde(default)]
    base_kg: f64,
    #[serde(default)]
    sizes: Vec<SizeRow>,
    #[serde(default)]
    kg: Option<f64>,
    #[serde(default)]
    size_mm: Option<[i64; 3]>,
    source: Cite,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RoofRow {
    flat_kg_m2: f64,
    /// None for what lies on flat roofs only.
    #[serde(default)]
    pitched_kg_m2: Option<f64>,
    #[serde(default)]
    soil_kg_m3: Option<f64>,
    #[serde(default)]
    soil_base_kg_m2: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(dead_code)]
    note: String,
    documents: Documents,
    standing: BTreeMap<ThingKind, StandingRow>,
    over_roof: BTreeMap<ThingKind, RoofRow>,
}

/// `data/things.json`.
#[derive(Debug)]
pub struct Things {
    standing: BTreeMap<ThingKind, (StandingRow, Source)>,
    over_roof: BTreeMap<ThingKind, (RoofRow, Source)>,
}

/// What the user has said of a thing that stands somewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Said {
    pub litres: Option<f64>,
    pub kg: Option<f64>,
    pub size_mm: Option<[i64; 3]>,
}

/// What a standing thing weighs, how large it is, and what of it the user has not said.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reckoned {
    pub kg: f64,
    pub size_mm: [i64; 3],
    pub mass_assumed: bool,
    pub size_assumed: bool,
}

/// What the user still has to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// Its weight.
    Mass,
    /// Its sides and its depth.
    Size,
}

impl Things {
    fn read(text: &str) -> Result<Things, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let f: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
        every_number_cited(&f.documents, "things.json", &v)?;
        let mut standing = BTreeMap::new();
        for (kind, r) in f.standing {
            let source = whole(&f.documents, &r.source)?;
            let rises = r.sizes.windows(2).all(|w| w[0].litres < w[1].litres);
            let by_litre = r.kg_per_litre.is_some() && r.kg.is_none();
            let by_piece = r.kg_per_litre.is_none() && r.sizes.is_empty() && r.litres.is_none();
            if kind.over_roof() || !rises || !(by_litre || by_piece) {
                return Err(format!("things.json: {}", kind.as_str()));
            }
            standing.insert(kind, (r, source));
        }
        let mut over_roof = BTreeMap::new();
        for (kind, r) in f.over_roof {
            let source = whole(&f.documents, &r.source)?;
            if !kind.over_roof() || r.flat_kg_m2 <= 0.0 {
                return Err(format!("things.json: {}", kind.as_str()));
            }
            over_roof.insert(kind, (r, source));
        }
        Ok(Things {
            standing,
            over_roof,
        })
    }

    /// The weight and the size of a thing that stands somewhere, by what the user has said.
    pub fn standing(&self, kind: ThingKind, said: &Said) -> Result<Reckoned, Wanted> {
        let r = self.standing.get(&kind).map(|x| &x.0).ok_or(Wanted::Mass)?;
        // The litres of a pool are its length by its width by its depth.
        let of_size = |s: [i64; 3]| s.iter().map(|v| *v as f64).product::<f64>() * 1e-6;
        let pool = kind == ThingKind::Pool;
        let own = said.size_mm.filter(|_| pool).map(of_size);
        let litres = said.litres.or(own).or(r.litres);
        let size_mm = match (said.size_mm, litres) {
            (Some(s), _) => s,
            (None, Some(l)) if !r.sizes.is_empty() => size_for(&r.sizes, l),
            _ => r.size_mm.ok_or(Wanted::Size)?,
        };
        let by_litres = r.kg_per_litre.zip(litres).map(|(k, l)| r.base_kg + k * l);
        let kg = said.kg.or(by_litres).or(r.kg).ok_or(Wanted::Mass)?;
        Ok(Reckoned {
            kg: kg.round(),
            size_mm,
            mass_assumed: said.kg.is_none() && said.litres.is_none() && own.is_none(),
            size_assumed: said.size_mm.is_none(),
        })
    }

    /// What lies over a whole roof of a kind, kg by the square metre of its slope; with the
    /// thickness of the soil when the user has said it. None where it cannot lie there.
    pub fn over_roof(&self, kind: ThingKind, roof: RoofKind, soil_mm: Option<f64>) -> Option<f64> {
        let r = &self.over_roof.get(&kind)?.0;
        if roof != RoofKind::Flat {
            return r.pitched_kg_m2;
        }
        let soil = r.soil_kg_m3.zip(soil_mm);
        Some(soil.map_or(r.flat_kg_m2, |(rho, mm)| {
            (r.soil_base_kg_m2 + rho * mm / 1000.0).round()
        }))
    }

    /// Where the numbers of a kind were taken from.
    pub fn source(&self, kind: ThingKind) -> Option<&Source> {
        let a = self.standing.get(&kind).map(|x| &x.1);
        a.or_else(|| self.over_roof.get(&kind).map(|x| &x.1))
    }
}

/// The size of the first row that holds `litres`; beyond the last its sides grow and its
/// height stays.
fn size_for(rows: &[SizeRow], litres: f64) -> [i64; 3] {
    if let Some(r) = rows.iter().find(|r| r.litres >= litres) {
        return r.size_mm;
    }
    let last = &rows[rows.len() - 1];
    let k = (litres / last.litres).sqrt();
    let [w, d, h] = last.size_mm;
    let side = |v: i64| (v as f64 * k / 10.0).round() as i64 * 10;
    [side(w), side(d), h]
}

/// The things, read once.
pub fn things() -> &'static Things {
    static T: OnceLock<Things> = OnceLock::new();
    T.get_or_init(|| {
        Things::read(include_str!("../../data/things.json"))
            .unwrap_or_else(|e| panic!("data/things.json: {e}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(kind: ThingKind, said: Said) -> (f64, [i64; 3]) {
        let r = things().standing(kind, &said).unwrap();
        (r.kg, r.size_mm)
    }

    #[test]
    fn every_kind_has_its_numbers() {
        use ThingKind::*;
        for kind in [
            WaterTank,
            HotTub,
            Aquarium,
            Piano,
            GrandPiano,
            BilliardTable,
            Safe,
            Stove,
        ] {
            let r = things().standing(kind, &Said::default()).unwrap();
            assert!(r.mass_assumed && r.size_assumed, "{kind:?}");
            let kpa = r.kg * 9.81 / (r.size_mm[0] * r.size_mm[1]) as f64 * 1000.0;
            assert!((1.0..70.0).contains(&kpa), "{kind:?}: {kpa} kPa");
            assert!(things().source(kind).is_some());
        }
        for kind in [SolarPanels, GreenRoof] {
            assert!(things().over_roof(kind, RoofKind::Flat, None).unwrap() > 10.0);
            assert!(things().source(kind).is_some());
        }
    }

    #[test]
    fn a_tank_by_its_litres() {
        let litres = |l: f64| Said {
            litres: Some(l),
            ..Said::default()
        };
        assert_eq!(
            of(ThingKind::WaterTank, litres(1000.0)),
            (1030.0, [1100, 1100, 1400])
        );
        assert_eq!(
            of(ThingKind::WaterTank, litres(300.0)),
            (309.0, [870, 870, 980])
        );
        // 10 m3 are twice as wide as 2500 l and no higher.
        assert_eq!(
            of(ThingKind::WaterTank, litres(10_000.0)),
            (10_300.0, [3100, 3100, 1600])
        );
        assert_eq!(
            of(ThingKind::Aquarium, litres(500.0)),
            (750.0, [1500, 600, 1400])
        );
        assert_eq!(
            of(ThingKind::HotTub, litres(1500.0)),
            (2400.0, [2130, 2130, 920])
        );
        // What the user says goes before what is usual.
        let own = Said {
            litres: Some(1000.0),
            kg: Some(1200.0),
            size_mm: Some([900, 2000, 800]),
        };
        assert_eq!(of(ThingKind::WaterTank, own), (1200.0, [900, 2000, 800]));
    }

    #[test]
    fn a_pool_by_its_sides_and_a_nameless_thing_by_its_weight() {
        let t = things();
        assert_eq!(
            t.standing(ThingKind::Pool, &Said::default()),
            Err(Wanted::Size)
        );
        let pool = Said {
            size_mm: Some([3000, 6000, 1400]),
            ..Said::default()
        };
        let r = t.standing(ThingKind::Pool, &pool).unwrap();
        assert_eq!((r.kg, r.mass_assumed), (45_360.0, false));
        assert_eq!(
            t.standing(ThingKind::Other, &Said::default()),
            Err(Wanted::Mass)
        );
        let kg = Said {
            kg: Some(700.0),
            ..Said::default()
        };
        assert_eq!(of(ThingKind::Other, kg), (700.0, [1000, 1000, 1000]));
    }

    #[test]
    fn what_lies_over_a_roof() {
        let over = |k, roof, soil| things().over_roof(k, roof, soil);
        assert_eq!(
            over(ThingKind::SolarPanels, RoofKind::Gable, None),
            Some(15.0)
        );
        assert_eq!(
            over(ThingKind::SolarPanels, RoofKind::Flat, None),
            Some(40.0)
        );
        assert_eq!(over(ThingKind::GreenRoof, RoofKind::Shed, None), None);
        // 300 mm of soil: 570 kg and what lies under it.
        assert_eq!(
            over(ThingKind::GreenRoof, RoofKind::Flat, Some(300.0)),
            Some(590.0)
        );
        assert_eq!(over(ThingKind::Piano, RoofKind::Flat, None), None);
    }
}
