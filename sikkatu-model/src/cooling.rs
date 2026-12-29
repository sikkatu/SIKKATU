// SPDX-License-Identifier: AGPL-3.0-or-later
//! How much heat has to be taken out of the rooms of a house (`runs/mep-<hash>/loads.json`,
//! PR 8.4): what `mep.loads` leaves beside the model for whoever chooses the machines, draws, or
//! checks. The model itself stays as it is.
//!
//! Every power is whole watts: what warms the air (`sensible_w`), what damps it (`latent_w`) and
//! both. An hour is told by the clock of the place, from it to the next.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::{OpnId, Sha256Hex, SpcId};
use crate::model::RoomKind;

/// What the name of a run of the loads begins with.
pub const LOADS_PREFIX: &str = "mep-";
/// The file of such a run.
pub const COOLING_LOADS: &str = "loads.json";

/// How the loads were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadsMode {
    /// By the balance of heat of every room on the hottest days of the place.
    Detailed,
    /// So many watts for a square metre of each kind of room: a first guess.
    Specific,
}

/// Heat to be taken out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watts {
    pub sensible_w: i64,
    pub latent_w: i64,
}

impl Watts {
    pub fn total_w(&self) -> i64 {
        self.sensible_w + self.latent_w
    }
}

/// The worst hour of a room or of the house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorstHour {
    /// 1 to 12.
    pub month: u32,
    /// From this hour of the clock to the next, 0 to 23.
    pub hour: u32,
    /// The day of design was the dampest of the month and not the hottest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub humid: bool,
}

/// The heat of a room, or of all the cooled rooms together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Load {
    /// None of a first guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<WorstHour>,
    pub sensible_w: i64,
    pub latent_w: i64,
    pub total_w: i64,
    /// What it comes by: `sun` in the windows, `glass`, `walls`, `roof`, `floor`, `people`,
    /// `lamps`, `things`, `air` from outside, `rooms` kept at another temperature.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, Watts>,
}

/// A cooled room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomLoad {
    pub id: SpcId,
    pub name: String,
    pub kind: RoomKind,
    pub m2: f64,
    /// What its air is kept at, °C.
    pub t_c: f64,
    /// The air that comes into it from outside, m³/h.
    pub fresh_m3_h: i64,
    pub people: u32,
    /// Its own worst hour.
    pub load: Load,
    /// Its heat in the worst hour of the house, W: the rooms are not at their worst together.
    pub with_house: Watts,
    /// What it needs while people sleep, the mean of the night, W, in every month: by its days of
    /// design, so a usual night asks for less (PR 8.5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub night_w: Vec<i64>,
}

/// A room without cooling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WarmRoom {
    pub id: SpcId,
    pub name: String,
    /// The warmest it gets, °C.
    pub most_c: f64,
}

/// A window by the heat of the sun it lets in, in the worst hour of its room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowSun {
    pub id: OpnId,
    pub room: SpcId,
    /// Which way it looks: `n`, `ne`, `e`, `se`, `s`, `sw`, `w`, `nw`.
    pub side: String,
    pub m2: f64,
    pub w: i64,
}

/// What the house would be with another part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Saving {
    /// `glass_solar`, `roof_insulation`, `light_roof`, `wall_insulation`, `light_walls`, or
    /// `all` of those named before it.
    pub what: String,
    /// How thick, mm, where it is a thickness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mm: Option<i64>,
    /// So much less in the worst hour of the house, W.
    pub saves_w: i64,
}

/// The days of design and where they are from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClimateOf {
    pub station: String,
    pub wmo: String,
    /// How far it is from the plot, km; none where the plot has no place on the map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub km: Option<f64>,
    pub doc: String,
    pub edition: String,
    pub clause: String,
    /// So many hours of a hundred of the month are hotter than its day of design.
    pub percent: f64,
    /// The air outside in the worst hour of the house, °C.
    pub outside_c: f64,
}

/// `loads.json` of a run of `mep.loads`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoolingLoads {
    /// The hash of what they were reckoned from; another one now, and they are out of date.
    pub made_from: Sha256Hex,
    pub mode: LoadsMode,
    /// A first guess: nothing is ordered by it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preliminary: bool,
    /// What the air of the house is kept at, °C, and how damp it may be, per cent.
    pub t_c: f64,
    pub rh_pct: f64,
    pub people: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub climate: Option<ClimateOf>,
    /// All the cooled rooms in the worst hour of the house.
    pub house: Load,
    pub rooms: Vec<RoomLoad>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warm: Vec<WarmRoom>,
    /// The worst hour of every month, W.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_month_w: Vec<i64>,
    /// The day of the worst hour by the hour, W.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_hour_w: Vec<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<WindowSun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub savings: Vec<Saving>,
    /// What nobody has said and was taken as it usually is: `indoor`, `people`, `walls`, `glass`,
    /// `roof_insulation`, `roof_tone`, `walls_tone`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub taken: Vec<String>,
}
