// SPDX-License-Identifier: AGPL-3.0-or-later
//! What could cool a house (`runs/mep-<hash>/vrf-candidates.json`, PR 8.5): what `vrf.select`
//! leaves beside the model for the user to look at and choose from. The model itself changes with
//! `vrf.apply`.
//!
//! Powers are whole watts, places and sizes whole millimetres in the axes of the project, sound is
//! dB(A) a metre away, as the papers of the makers tell it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{LvlId, Sha256Hex, SpcId};
use crate::issue::Issue;
use crate::mep::{Chosen, MepDerivedFrom, UnitForm};
use crate::units::{Deg, Xy, Xyz};

/// The file of a run of the choice.
pub const VRF_CANDIDATES: &str = "vrf-candidates.json";

/// The loads a choice was made by.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfLoads {
    pub run: String,
    pub made_from: Sha256Hex,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preliminary: bool,
}

/// The air inside the house and outside it in its worst hour, °C.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Airs {
    pub inside_c: f64,
    pub rh_pct: f64,
    /// By a wet bulb.
    pub wet_c: f64,
    pub outside_c: f64,
}

/// `vrf-candidates.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VrfChoice {
    pub loads: OfLoads,
    /// The house and the papers it was made for: others now, and it is out of date.
    pub house: MepDerivedFrom,
    pub airs: Airs,
    /// The best one first.
    pub candidates: Vec<Candidate>,
    /// What was tried and came to nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused: Vec<Refused>,
}

/// Whether one sees the indoor units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// Over the ceiling and in it.
    Hidden,
    /// On the walls.
    Wall,
}

impl Look {
    pub fn as_str(self) -> &'static str {
        match self {
            Look::Hidden => "hidden",
            Look::Wall => "wall",
        }
    }
}

/// How the rooms are shared out between systems.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Split {
    /// One for the whole house.
    One,
    /// One for every storey.
    Storeys,
    /// Rooms that lie near each other together.
    Near,
    /// The rooms people sleep in on one of their own, the others on another: at night only the
    /// first runs, and it can be a small one.
    Bedrooms,
}

impl Split {
    pub fn as_str(self) -> &'static str {
        match self {
            Split::One => "one",
            Split::Storeys => "storeys",
            Split::Near => "near",
            Split::Bedrooms => "bedrooms",
        }
    }
}

/// A way to cool the house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    /// `c1`, `c2`, `c3`.
    pub id: String,
    pub look: Look,
    pub split: Split,
    pub scores: Scores,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<Issue>,
    /// What the user has to know of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    pub systems: Vec<VrfSystem>,
}

/// What candidates are compared by, in this order; the least is the best but for the reserve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scores {
    pub errors: u32,
    pub warnings: u32,
    /// The indexes of all the outdoor units together, and of all the indoor ones.
    pub outdoor_index: f64,
    pub indoor_index: f64,
    /// The pipe that carries the liquid, as far as one can tell before it is laid, m.
    pub liquid_m: f64,
    pub boxes: u32,
    /// How much more the outdoor units take out than the house needs in its worst hour.
    pub reserve_pct: f64,
}

/// Something the user has to know of a candidate, in numbers; the words are in
/// `data/texts_<lang>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub what: String,
    /// It counts as a warning.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub warns: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<SpcId>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub numbers: BTreeMap<String, f64>,
}

/// An outdoor unit and all that hangs on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VrfSystem {
    /// `VRF-1`.
    pub name: String,
    /// What it has to take out in the worst hour of the house, or, for a part of the house, in the
    /// worst hours of its rooms together, W.
    pub load_w: i64,
    pub outdoor: OutdoorSet,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boxes: Vec<BoxAt>,
    pub units: Vec<UnitAt>,
}

/// The outdoor unit of a system, of one module or of several.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutdoorSet {
    pub pack: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp: Option<f64>,
    /// The models of its modules, one after the other.
    pub modules: Vec<String>,
    pub size_mm: Vec<[i64; 3]>,
    pub chosen: Chosen,
    /// The most indoor units it takes.
    pub units_max: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_db: Option<f64>,
    /// Where it may stand, the best place first.
    pub places: Vec<Place>,
}

/// A place for an outdoor unit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    /// The ground it takes with the way round it: what `mep.set` takes as `plant.pad`.
    pub pad: Vec<Xy>,
    /// The user has named it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub said: bool,
    /// The side of the world of the wall it stands by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    pub modules: Vec<Stands>,
    /// How far the nearest window of a room people live in is, m, and how loud it is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_db: Option<f64>,
    /// The way of the pipes from here, what they leave of its strength, and what it takes out
    /// then, as [`Chosen`] tells it.
    pub equal_m: f64,
    pub up_m: f64,
    pub keeps: f64,
    pub gives_w: i64,
}

/// Where a machine stands or hangs: the middle of its underside, and how far it is turned.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stands {
    pub pos_mm: Xyz,
    pub rot_deg: Deg,
}

/// A box that switches indoor units between cooling and heating.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxAt {
    pub pack: String,
    pub model: String,
    pub size_mm: [i64; 3],
    pub at: Stands,
    pub level: LvlId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<SpcId>,
    pub ports: u32,
    pub used: u32,
    /// The ceiling under it, mm over the floor.
    pub ceiling_mm: i64,
}

/// An indoor unit in its room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnitAt {
    pub room: SpcId,
    pub form: UnitForm,
    /// What the papers call it: `duct_low`, `cassette4_compact`, `wall`.
    pub kind: String,
    pub pack: String,
    pub model: String,
    pub size_mm: [i64; 3],
    pub at: Stands,
    pub chosen: Chosen,
    /// At the lowest speed of its fan and at the highest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_db: Option<[f64; 2]>,
    /// The ceiling under a unit that hides over it, mm over the floor: of the whole room under a
    /// cassette, of a strip along the wall under a duct.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling_mm: Option<i64>,
    /// The box it hangs on, by its number from 1, and the outlet of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_box: Option<[u32; 2]>,
}

/// A way that came to nothing, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refused {
    pub look: Look,
    pub split: Split,
    /// The rule that was not kept: `combination`, `idu-count`, `capacity`, `farthest`, `one-storey`.
    pub rule: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub numbers: BTreeMap<String, f64>,
}
