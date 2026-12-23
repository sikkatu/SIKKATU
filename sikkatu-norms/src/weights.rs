// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the parts of a house weigh that are not in its frame (PR 4.3, `data/loads.json`):
//! floors, ceilings, doors and windows, roofs, the finish of a stair, the soil on a cap.
//! They are practice, not a norm; every number names where it was taken from.
//!
//! A weight is made of layers: a thickness times a density, or the mass of a square metre
//! as the maker gives it. The words for the layers are in `data/texts_<lang>.json`.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value;
use sikkatu_model::{RoofKind, RoomKind};

use crate::cite::{every_number_cited, whole, Cite, Documents};
use crate::Source;

/// The acceleration that turns a mass into a weight, m/s²: the loads are counted with it.
pub const G: f64 = 9.81;

/// A layer: what it is, how thick where that is known, what a square metre of it weighs.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub key: String,
    pub t_mm: Option<f64>,
    pub kg_m2: f64,
}

/// Something laid in layers.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub layers: Vec<Layer>,
    pub source: Source,
}

impl Laid {
    pub fn kg_m2(&self) -> f64 {
        self.layers.iter().map(|l| l.kg_m2).sum()
    }

    /// The weight of a square metre, kPa.
    pub fn kpa(&self) -> f64 {
        self.kg_m2() * G / 1000.0
    }
}

/// `data/loads.json`.
#[derive(Debug)]
pub struct Weights {
    floors: Vec<(Vec<RoomKind>, Laid)>,
    /// Under a slab: the ceiling with its lamps.
    pub ceiling: Laid,
    /// A door or a window in its wall.
    pub opening: Laid,
    roofs: [(RoofKind, Laid); 4],
    /// What lies on the concrete of a stair, by the metre of its plan.
    pub stair: Laid,
    pub soil_kg_m3: f64,
    pub soil_source: Source,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayerRow {
    key: String,
    #[serde(default)]
    t_mm: Option<f64>,
    #[serde(default)]
    kg_m3: Option<f64>,
    #[serde(default)]
    kg_m2: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LaidRow {
    layers: Vec<LayerRow>,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FloorRow {
    kinds: Vec<RoomKind>,
    layers: Vec<LayerRow>,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoofRows {
    flat: LaidRow,
    shed: LaidRow,
    gable: LaidRow,
    hip: LaidRow,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Soil {
    density_kg_m3: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(dead_code)]
    note: String,
    documents: Documents,
    floors: Vec<FloorRow>,
    ceiling: LaidRow,
    opening: LaidRow,
    roofs: RoofRows,
    stair: LaidRow,
    soil: Soil,
}

impl Weights {
    fn read(text: &str) -> Result<Weights, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let f: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
        every_number_cited(&f.documents, "loads.json", &v)?;
        let laid = |layers: Vec<LayerRow>, source: &Cite| -> Result<Laid, String> {
            let layers = layers
                .into_iter()
                .map(|l| {
                    let kg_m2 = match (l.t_mm, l.kg_m3, l.kg_m2) {
                        (Some(t), Some(rho), None) => t / 1000.0 * rho,
                        (_, None, Some(m)) => m,
                        _ => return Err(format!("{}: t_mm with kg_m3, or kg_m2", l.key)),
                    };
                    if kg_m2 <= 0.0 {
                        return Err(format!("{}: weighs nothing", l.key));
                    }
                    Ok(Layer {
                        key: l.key,
                        t_mm: l.t_mm,
                        kg_m2,
                    })
                })
                .collect::<Result<Vec<Layer>, String>>()?;
            if layers.is_empty() {
                return Err("no layers".into());
            }
            Ok(Laid {
                layers,
                source: whole(&f.documents, source)?,
            })
        };
        let mut floors: Vec<(Vec<RoomKind>, Laid)> = Vec::new();
        for r in f.floors {
            let twice = r
                .kinds
                .iter()
                .find(|k| floors.iter().any(|(had, _)| had.contains(k)));
            if let Some(k) = twice {
                return Err(format!("floors: {k:?} twice"));
            }
            floors.push((r.kinds, laid(r.layers, &r.source)?));
        }
        let r = f.roofs;
        let roof = |x: LaidRow| laid(x.layers, &x.source);
        Ok(Weights {
            floors,
            ceiling: roof(f.ceiling)?,
            opening: roof(f.opening)?,
            roofs: [
                (RoofKind::Flat, roof(r.flat)?),
                (RoofKind::Shed, roof(r.shed)?),
                (RoofKind::Gable, roof(r.gable)?),
                (RoofKind::Hip, roof(r.hip)?),
            ],
            stair: roof(f.stair)?,
            soil_kg_m3: f.soil.density_kg_m3,
            soil_source: whole(&f.documents, &f.soil.source)?,
        })
    }

    /// The rows of floors: the kinds of rooms each is laid in.
    pub fn floors(&self) -> impl Iterator<Item = (&[RoomKind], &Laid)> {
        self.floors.iter().map(|(k, l)| (k.as_slice(), l))
    }

    /// What lies on the concrete of the floor of a room.
    pub fn floor(&self, kind: RoomKind) -> &Laid {
        let row = self.floors.iter().find(|(k, _)| k.contains(&kind));
        &row.unwrap_or(&self.floors[0]).1
    }

    /// A roof by the square metre of its slope; of a flat one what lies on the slab.
    pub fn roof(&self, kind: RoofKind) -> &Laid {
        let row = self.roofs.iter().find(|(k, _)| *k == kind);
        &row.unwrap_or(&self.roofs[0]).1
    }
}

/// The weights, read once.
pub fn weights() -> &'static Weights {
    static W: OnceLock<Weights> = OnceLock::new();
    W.get_or_init(|| {
        Weights::read(include_str!("../../data/loads.json"))
            .expect("data/loads.json weighs every part of a house")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_of_a_house_has_its_weight() {
        let w = weights();
        // By hand: 12 mm x 2200 + 50 mm x 2000 = 126.4 kg; 12 x 2200 + 60 x 2000 + 4 =
        // 150.4 kg; 12.5 x 800 + 10 + 5 = 25 kg.
        assert!((w.floor(RoomKind::Bedroom).kg_m2() - 126.4).abs() < 1e-9);
        assert!((w.floor(RoomKind::Bathroom).kg_m2() - 150.4).abs() < 1e-9);
        assert!((w.ceiling.kg_m2() - 25.0).abs() < 1e-9);
        assert!((w.ceiling.kpa() - 0.24525).abs() < 1e-9);
        // 10 + 80 x 2000 + 150 x 35 = 175.25; 10 + 30 + 200 x 45 + 25 = 74.
        assert!((w.roof(RoofKind::Flat).kg_m2() - 175.25).abs() < 1e-9);
        assert!((w.roof(RoofKind::Shed).kg_m2() - 74.0).abs() < 1e-9);
        assert_eq!(
            w.roof(RoofKind::Hip).kg_m2(),
            w.roof(RoofKind::Gable).kg_m2()
        );
        // Every kind of room is in a row of its own words, none falls back to the first.
        let named: Vec<RoomKind> = w.floors().flat_map(|(k, _)| k.to_vec()).collect();
        assert_eq!(named.len(), 15);
    }

    #[test]
    fn a_weight_names_its_source_and_its_layers() {
        let text = include_str!("../../data/loads.json");
        for (from, to) in [
            ("\"doc\": \"swu\"", "\"doc\": \"smu\""),
            ("\"kg_m2\": 4", "\"kg_m2\": 0"),
            (
                "{\"key\": \"tile\", \"t_mm\": 12, \"kg_m3\": 2200}",
                "{\"key\": \"tile\", \"t_mm\": 12}",
            ),
            ("\"dining\"", "\"terrace\""),
            (
                "\"density_kg_m3\": 1800,",
                "\"density_kg_m3\": 1800, \"x\": 1,",
            ),
        ] {
            assert!(text.contains(from), "{from}");
            assert!(
                Weights::read(&text.replacen(from, to, 1)).is_err(),
                "{from}"
            );
        }
    }
}
