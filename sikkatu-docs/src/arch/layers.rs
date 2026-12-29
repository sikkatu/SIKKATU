// SPDX-License-Identifier: AGPL-3.0-or-later
//! What lies on the floors and on the roofs, layer by layer from above: the same layers their loads
//! are taken by (`data/loads.json`, `data/terrace.json`), so the sheet shows what the house was
//! reckoned with.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_model::terrace::buildup;
use sikkatu_model::{OpenSky, RoofKind, RoomKind, Space};

use crate::paper::Fill;

/// A layer: its name among the words, how thick it is, and how it is hatched where a plane goes
/// through it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Laid {
    pub key: String,
    /// On average, where it lies in falls.
    pub mm: f64,
    /// From and to, where that changes.
    pub range: [i64; 2],
    pub fill: Option<Fill>,
}

#[derive(Deserialize)]
struct One {
    key: String,
    #[serde(default)]
    t_mm: f64,
}

#[derive(Deserialize)]
struct Floor {
    kinds: Vec<RoomKind>,
    layers: Vec<One>,
}

#[derive(Deserialize)]
struct Of {
    layers: Vec<One>,
}

#[derive(Deserialize)]
struct Loads {
    floors: Vec<Floor>,
    roofs: BTreeMap<String, Of>,
}

fn loads() -> &'static Loads {
    static L: OnceLock<Loads> = OnceLock::new();
    let file = include_str!("../../../data/loads.json");
    L.get_or_init(|| serde_json::from_str(file).expect("data/loads.json"))
}

fn fill(key: &str) -> Option<Fill> {
    match key {
        "screed" | "falls" | "mortar" => Some(Fill::Mortar),
        "insulation" => Some(Fill::Foam),
        "membrane" | "barrier" | "drainage" | "polyurethane" => Some(Fill::Solid),
        "concrete" => Some(Fill::Concrete),
        "decking" | "rafters" => Some(Fill::Wood),
        _ => None,
    }
}

impl Laid {
    fn new(key: &str, mm: f64, range: [i64; 2]) -> Laid {
        Laid {
            key: key.to_string(),
            mm,
            range,
            fill: fill(key),
        }
    }

    fn of(one: &One) -> Laid {
        let mm = (one.t_mm + 0.5).floor() as i64;
        Laid::new(&one.key, one.t_mm, [mm; 2])
    }
}

/// What lies on the slab of a room.
pub(super) fn of_room(kind: RoomKind) -> Vec<Laid> {
    let all = &loads().floors;
    let own = all.iter().find(|f| f.kinds.contains(&kind)).or(all.first());
    own.map_or(Vec::new(), |f| f.layers.iter().map(Laid::of).collect())
}

/// What lies on the slab of a terrace on a roof.
pub(super) fn of_terrace(s: &Space, sky: &OpenSky) -> Vec<Laid> {
    let all = buildup(s, sky).layers.into_iter().rev();
    all.map(|l| {
        let [a, b] = l.mm;
        Laid::new(l.key, (a + b) as f64 / 2.0, [a.min(b), a.max(b)])
    })
    .collect()
}

/// What a roof is made of, from its covering to the ceiling under it.
pub(super) fn of_roof(kind: RoofKind) -> Vec<Laid> {
    let own = loads().roofs.get(match kind {
        RoofKind::Flat => "flat",
        RoofKind::Shed => "shed",
        RoofKind::Gable => "gable",
        RoofKind::Hip => "hip",
    });
    own.map_or(Vec::new(), |f| f.layers.iter().map(Laid::of).collect())
}
