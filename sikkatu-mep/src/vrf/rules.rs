// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the machines are chosen and placed by beside the papers of their makers (PR 8.5):
//! `data/mep/idu_rules.json`, `data/mep/odu_rules.json` and `data/mep/placement.json`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_model::mep::UnitForm;
use sikkatu_model::vrf::Look;
use sikkatu_model::RoomKind;

/// One number with where it is from.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Told {
    pub value: f64,
}

/// By day and by night, dB(A).
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Loud {
    pub day: f64,
    pub night: f64,
}

/// What a kind of room takes.
#[derive(Clone, Debug, Deserialize)]
pub struct InRoom {
    /// One sleeps in it.
    #[serde(default)]
    pub night: bool,
    /// The kinds of units, as the papers call them, the better for the room the sooner.
    pub kinds: Vec<String>,
}

/// `idu_rules.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct IduRules {
    pub reserve_pct: Told,
    pub oversized_pct: Told,
    pub units_max: u32,
    pub sound_db: Loud,
    looks: BTreeMap<Look, Vec<Vec<UnitForm>>>,
    forms: BTreeMap<UnitForm, Vec<String>>,
    /// By the name of the kind of a room.
    rooms: BTreeMap<String, InRoom>,
}

/// The rule of the rooms that have none of their own.
const OTHER: &str = "other";

impl IduRules {
    /// What a unit of the kind `kind` looks like; none of a kind that is not for a dwelling.
    pub fn form_of(&self, kind: &str) -> Option<UnitForm> {
        let own = self
            .forms
            .iter()
            .find(|(_, all)| all.iter().any(|k| k == kind));
        own.map(|(form, _)| *form)
    }

    pub fn room(&self, kind: RoomKind) -> &InRoom {
        let name = serde_json::to_value(kind).unwrap_or_default();
        let own = name.as_str().and_then(|n| self.rooms.get(n));
        own.unwrap_or_else(|| &self.rooms[OTHER])
    }

    /// The forms of a look: those it is about, and then those that stand in for them.
    pub fn look(&self, look: Look) -> &[Vec<UnitForm>] {
        self.looks.get(&look).map_or(&[], Vec::as_slice)
    }
}

/// The part of what a unit is called by that it can still take out without stopping.
#[derive(Clone, Copy, Debug, Deserialize)]
struct Low {
    /// Of units up to so many kW.
    to_kw: f64,
    share: f64,
}

/// `odu_rules.json`: what the papers of outdoor units leave out.
#[derive(Clone, Debug, Deserialize)]
pub struct OduRules {
    low: Vec<Low>,
    /// At night a unit has to run so much of the time at least, per cent.
    pub night_pct: Told,
}

impl OduRules {
    /// The least a unit of `kw` takes out without stopping, kW, by the papers of others like it.
    pub fn low_kw(&self, kw: f64) -> f64 {
        let own = self.low.iter().find(|l| kw <= l.to_kw);
        own.or(self.low.last()).map_or(0.0, |l| l.share * kw)
    }
}

/// The lowest ceilings, mm over the floor.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Lowest {
    /// Of a whole room.
    pub room: i64,
    /// Of a strip of a room along one wall.
    pub strip: i64,
    /// Of a room nobody lives in.
    pub other: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct DuctRoom {
    pub over: i64,
    pub under: i64,
    pub back: i64,
    pub front: i64,
    pub side: i64,
    pub hatch: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct CassetteRoom {
    pub over: i64,
    pub from_wall: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct WallRoom {
    pub under_ceiling: i64,
    pub side: i64,
    pub ceiling: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct FloorRoom {
    pub side: i64,
    pub over_floor: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Way {
    pub least: i64,
    pub good: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct BoxRoom {
    pub over: i64,
    pub under: i64,
    pub side: i64,
    pub hatch: i64,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct OutdoorRoom {
    pub base: i64,
    pub back: i64,
    pub side: i64,
    pub between: i64,
    pub front: i64,
    pub opening: i64,
    pub step: i64,
}

/// `placement.json`, mm.
#[derive(Clone, Debug, Deserialize)]
pub struct Placement {
    pub slab_mm: i64,
    pub rafters_mm: i64,
    pub lowest_mm: Lowest,
    pub duct_mm: DuctRoom,
    pub cassette_mm: CassetteRoom,
    pub wall_mm: WallRoom,
    pub floor_mm: FloorRoom,
    pub way_mm: Way,
    pub from_each_mm: i64,
    pub box_mm: BoxRoom,
    pub box_quiet_m: Told,
    pub outdoor_mm: OutdoorRoom,
    pub outdoor_places: usize,
    pub outdoor_sound_db: Loud,
}

pub fn idu_rules() -> &'static IduRules {
    static R: OnceLock<IduRules> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/mep/idu_rules.json"))
            .unwrap_or_else(|e| panic!("data/mep/idu_rules.json: {e}"))
    })
}

pub fn odu_rules() -> &'static OduRules {
    static R: OnceLock<OduRules> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/mep/odu_rules.json"))
            .unwrap_or_else(|e| panic!("data/mep/odu_rules.json: {e}"))
    })
}

pub fn placement() -> &'static Placement {
    static P: OnceLock<Placement> = OnceLock::new();
    P.get_or_init(|| {
        serde_json::from_str(include_str!("../../../data/mep/placement.json"))
            .unwrap_or_else(|e| panic!("data/mep/placement.json: {e}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The kinds of units are those a paper can name, each looks like something, and every room
    /// takes only such.
    #[test]
    fn every_kind_of_unit_is_one_of_the_papers() {
        let r = idu_rules();
        let spec = include_str!("../../../data/mep/vendor_kinds.json");
        let named: BTreeSet<&String> = r.forms.values().flatten().collect();
        for kind in &named {
            assert!(spec.contains(&format!("\"{kind}\"")), "{kind}");
        }
        for (room, own) in &r.rooms {
            serde_json::from_value::<RoomKind>(room.as_str().into()).unwrap();
            for kind in &own.kinds {
                assert!(named.contains(kind), "{room}: {kind}");
            }
        }
        for look in [Look::Hidden, Look::Wall] {
            let forms: BTreeSet<UnitForm> = r.look(look).iter().flatten().copied().collect();
            assert_eq!(forms.len(), UnitForm::ALL.len(), "{look:?}");
        }
        assert!(r.room(RoomKind::Bedroom).night && !r.room(RoomKind::Living).night);
        assert_eq!(r.form_of("duct_high"), None);
        let p = placement();
        assert!(p.lowest_mm.strip < p.lowest_mm.room);
    }
}
