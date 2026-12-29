// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services of a house (`mep`, schema 1.15, PR 8.2): what they are designed by,
//! the devices, the nets with their runs and fittings, the appliances, and the openings they
//! need in walls, slabs and footings.
//!
//! A run is a broken line of whole millimetres along the middle of its pipe, the way the
//! medium flows. Its length and its fall are reckoned from that line, and the middle and the
//! depth of an opening from its host: nothing that follows from something else is stored.
//!
//! Nothing says in words what is joined to what. Two ends are joined when they are at one
//! point of one net, to the millimetre ([`crate::joints`]), so a pipe that only looks joined is
//! an open end, and the program sees it.
//!
//! The block is left out of the file while it is empty, so a house without services is the
//! same bytes as before.

use std::collections::BTreeMap;
use std::fmt;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::canonical::{content_hash, kinds_only};
use crate::fact::{Fact, Origin};
use crate::ids::*;
use crate::model::{Project, Side};
use crate::units::{Deg, Mm, Real, Xy, Xyz};

/// The building services.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mep {
    pub inputs: MepInputs,
    /// What they were designed from; left out until something is designed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<MepDerivedFrom>,
    /// The loads the air conditioners were chosen by (schema 1.21, PR 8.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_loads: Option<ByLoads>,
    pub equipment: Vec<Equipment>,
    pub nets: Vec<Net>,
    pub segments: Vec<Segment>,
    pub fittings: Vec<Fitting>,
    pub fixtures: Vec<Fixture>,
    pub openings: Vec<MepOpening>,
}

impl Mep {
    /// Nobody has said or designed anything.
    pub fn is_empty(&self) -> bool {
        *self == Mep::default()
    }

    /// Everything with an id of its own.
    pub fn element_count(&self) -> usize {
        self.equipment.len()
            + self.nets.len()
            + self.segments.len()
            + self.fittings.len()
            + self.fixtures.len()
            + self.openings.len()
    }

    /// Takes away what was designed and leaves what was said: a new plan has other walls and
    /// other rooms. Says whether there was anything.
    pub fn clear_designed(&mut self) -> bool {
        let had = self.element_count() > 0 || self.derived_from.is_some();
        let inputs = std::mem::take(&mut self.inputs);
        *self = Mep {
            inputs,
            ..Mep::default()
        };
        had
    }

    /// The canonical order of its lists.
    pub fn normalize(&mut self) {
        self.inputs.cool_rooms.sort_by(|a, b| a.room.cmp(&b.room));
        self.inputs.fixtures.sort_by(|a, b| a.room.cmp(&b.room));
        self.inputs.packs.sort_by(|a, b| a.pack.cmp(&b.pack));
        self.equipment.sort_by(|a, b| a.id.cmp(&b.id));
        self.nets.sort_by(|a, b| a.id.cmp(&b.id));
        self.segments.sort_by(|a, b| a.id.cmp(&b.id));
        self.fittings.sort_by(|a, b| a.id.cmp(&b.id));
        self.fixtures.sort_by(|a, b| a.id.cmp(&b.id));
        self.openings.sort_by(|a, b| a.id.cmp(&b.id));
        for o in &mut self.openings {
            o.serves.sort();
        }
    }

    /// The net with this id.
    pub fn net(&self, id: &NetId) -> Option<&Net> {
        self.nets.iter().find(|n| &n.id == id)
    }
}

// ---------------------------------------------------------------- inputs

/// What the services are designed by. Every value is a fact with its source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MepInputs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indoor: Option<Indoor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dhw: Option<HotWater>,
    /// Rooms that differ from the others in cooling, in the order of their ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cool_rooms: Vec<CoolRoom>,
    /// Rooms whose appliances the user has named, in the order of their ids.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<RoomFixtures>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water_inlet: Option<WaterInlet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sewer_outlet: Option<SewerOutlet>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plant: Option<Plant>,
    /// What keeps the heat out beside the walls (schema 1.20, PR 8.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<Shell>,
    /// Whether one cooks on gas: more air is drawn out then (schema 1.20, PR 8.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gas_hob: Option<Fact<bool>>,
    /// The temperature the pipes are joined at: hot ones grow from there, °C.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_t_c: Option<Fact<Real>>,
    /// The packages of the makers' data, in the order of their names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packs: Vec<PackRef>,
}

/// The air the cooled rooms are kept at in the heat.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Indoor {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_c: Option<Fact<Real>>,
    /// Relative humidity, per cent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rh_pct: Option<Fact<Real>>,
}

/// The hot water of the house.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HotWater {
    /// What the tank is kept at, °C.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_tank_c: Option<Fact<Real>>,
    /// How long a cold tank may take to heat up, hours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_heat_h: Option<Fact<Real>>,
}

/// A room the user wants cooled, or not, or to a temperature of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoolRoom {
    pub room: SpcId,
    pub cool: Fact<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_c: Option<Fact<Real>>,
    /// The indoor unit the user wants there (schema 1.21, PR 8.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<Fact<UnitForm>>,
}

/// What an indoor unit looks like and where it hangs (schema 1.21, PR 8.5).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum UnitForm {
    /// On a wall, under the ceiling.
    Wall,
    /// Out of sight over a lowered ceiling: only its grille is seen.
    Duct,
    /// In the ceiling: only its panel is seen.
    Cassette,
    /// By a wall, on the floor or low over it.
    Floor,
    /// Under the ceiling, in sight.
    Ceiling,
}

impl UnitForm {
    pub const ALL: [UnitForm; 5] = [
        UnitForm::Wall,
        UnitForm::Duct,
        UnitForm::Cassette,
        UnitForm::Floor,
        UnitForm::Ceiling,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            UnitForm::Wall => "wall",
            UnitForm::Duct => "duct",
            UnitForm::Cassette => "cassette",
            UnitForm::Floor => "floor",
            UnitForm::Ceiling => "ceiling",
        }
    }
}

/// The appliances of a room as the user has named them, in place of the usual ones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoomFixtures {
    pub room: SpcId,
    pub kinds: Fact<Vec<FixtureKind>>,
}

/// Where the cold water comes to the house and what it comes with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaterInlet {
    /// The side of the house, where the user names no point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Fact<Side>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_mm: Option<Fact<Xyz>>,
    /// The pressure over that of the air; 1 bar is 100 kPa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure_kpa: Option<Fact<Real>>,
    /// What it gives at that pressure, litres a second; 1 m3/h is 0.28 l/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_l_s: Option<Fact<Real>>,
}

/// Where the sewer leaves the house.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SewerOutlet {
    /// The side of the house, where the user names no point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Fact<Side>>,
    /// The bottom of the pipe inside, at the face of the house.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos_mm: Option<Fact<Xyz>>,
}

/// Where the machines stand.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plant {
    /// The room of the hot water tank and of what heats it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Fact<SpcId>>,
    /// The ground or the roof the outdoor units may stand on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<Fact<Vec<Xy>>>,
}

/// The glass of a window, as one can name it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GlassKind {
    /// One clear pane.
    Single,
    /// One pane of bronze, grey or green glass.
    SingleTinted,
    /// One pane that throws the sun back, or with a film that does.
    SingleMirror,
    /// Two clear panes.
    Double,
    /// Two panes, one with a coating that keeps the heat in.
    DoubleLowE,
    /// Two panes, one with a coating that keeps the sun out too.
    DoubleSolar,
    /// Three panes with two coatings that keep the heat in.
    TripleLowE,
}

impl GlassKind {
    pub fn as_str(self) -> &'static str {
        match self {
            GlassKind::Single => "single",
            GlassKind::SingleTinted => "single_tinted",
            GlassKind::SingleMirror => "single_mirror",
            GlassKind::Double => "double",
            GlassKind::DoubleLowE => "double_low_e",
            GlassKind::DoubleSolar => "double_solar",
            GlassKind::TripleLowE => "triple_low_e",
        }
    }
}

/// Whether a face throws the sun back or takes it in.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// White, cream, light grey.
    Light,
    /// Beige, terracotta, grey: neither.
    Medium,
    /// Dark grey, brown, dark red, black.
    Dark,
}

/// What keeps the heat out of the house beside its walls, as the user has said it. What a maker
/// tells of a window is with its type (`u_w_m2k` and `shgc`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    /// The glass of all the windows whose types do not say more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glass: Option<Fact<GlassKind>>,
    /// How thick the insulation of the roof is; 0 where there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof_insulation_mm: Option<Fact<Mm>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<Fact<Tone>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walls: Option<Fact<Tone>>,
}

/// A package of a maker's data the services are designed by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackRef {
    pub pack: String,
    pub sha256: Sha256Hex,
}

// ---------------------------------------------------------------- freshness

/// The hashes of what the services were designed from ([`basis`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MepDerivedFrom {
    /// The architecture with its storeys and axes.
    pub arch: Sha256Hex,
    #[serde(rename = "struct")]
    pub structure: Sha256Hex,
    pub lib: Sha256Hex,
    pub packs: Sha256Hex,
    /// The inputs and how many people live in the house: their values, not their words.
    pub inputs: Sha256Hex,
}

impl MepDerivedFrom {
    /// The parts that are not as in `now`, by the names they have in the file.
    pub fn differing(&self, now: &MepDerivedFrom) -> Vec<&'static str> {
        [
            ("arch", self.arch != now.arch),
            ("struct", self.structure != now.structure),
            ("lib", self.lib != now.lib),
            ("packs", self.packs != now.packs),
            ("inputs", self.inputs != now.inputs),
        ]
        .into_iter()
        .filter_map(|(name, other)| other.then_some(name))
        .collect()
    }
}

/// What the services would be designed from now. An axis that moves takes its columns along
/// while the frame keeps its words, so the storeys and the axes go with the architecture. Of
/// a fact counts its value and the kind of its source, not what was said: the same said again
/// leaves the services current.
pub fn basis(p: &Project) -> Result<MepDerivedFrom, serde_json::Error> {
    let mut inputs = p.mep.inputs.clone();
    let packs = std::mem::take(&mut inputs.packs);
    let values = |mut v: serde_json::Value| {
        kinds_only(&mut v);
        content_hash(&v)
    };
    Ok(MepDerivedFrom {
        arch: content_hash(&json!({"arch": p.arch, "grid": p.grid, "levels": p.levels}))?,
        structure: content_hash(&p.structure)?,
        lib: values(serde_json::to_value(&p.lib)?)?,
        packs: content_hash(&packs)?,
        inputs: values(json!({"inputs": inputs, "occupants": p.brief.occupants}))?,
    })
}

// ---------------------------------------------------------------- ports

/// What flows through a port and which way it is meant.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PortKind {
    /// Refrigerant: the liquid line.
    Liquid,
    /// The gas line of a system of two pipes.
    Gas,
    /// The gas lines of a system of three pipes.
    GasLow,
    GasHigh,
    Condensate,
    Cold,
    Hot,
    /// Hot water that comes back to be heated again.
    Recirc,
    /// The closed loop between what heats the water and its tank: where its water leaves the
    /// device, and where it comes in.
    LoopOut,
    LoopIn,
    Waste,
    Air,
    Control,
}

impl PortKind {
    pub const ALL: [PortKind; 13] = [
        PortKind::Liquid,
        PortKind::Gas,
        PortKind::GasLow,
        PortKind::GasHigh,
        PortKind::Condensate,
        PortKind::Cold,
        PortKind::Hot,
        PortKind::Recirc,
        PortKind::LoopOut,
        PortKind::LoopIn,
        PortKind::Waste,
        PortKind::Air,
        PortKind::Control,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PortKind::Liquid => "liquid",
            PortKind::Gas => "gas",
            PortKind::GasLow => "gas_low",
            PortKind::GasHigh => "gas_high",
            PortKind::Condensate => "condensate",
            PortKind::Cold => "cold",
            PortKind::Hot => "hot",
            PortKind::Recirc => "recirc",
            PortKind::LoopOut => "loop_out",
            PortKind::LoopIn => "loop_in",
            PortKind::Waste => "waste",
            PortKind::Air => "air",
            PortKind::Control => "control",
        }
    }

    /// The net such a port belongs to.
    pub fn net(self) -> NetKind {
        match self {
            PortKind::Liquid | PortKind::Gas | PortKind::GasLow | PortKind::GasHigh => {
                NetKind::Refrigerant
            }
            PortKind::Condensate => NetKind::Condensate,
            PortKind::Cold => NetKind::ColdWater,
            PortKind::Hot => NetKind::HotWater,
            PortKind::Recirc => NetKind::HotRecirc,
            PortKind::LoopOut | PortKind::LoopIn => NetKind::HydroLoop,
            PortKind::Waste => NetKind::Sewer,
            PortKind::Air => NetKind::ExhaustDuct,
            PortKind::Control => NetKind::Control,
        }
    }

    /// The line of a refrigerant net it takes.
    pub fn line(self) -> Option<Line> {
        match self {
            PortKind::Liquid => Some(Line::Liquid),
            PortKind::Gas => Some(Line::Gas),
            PortKind::GasLow => Some(Line::GasLow),
            PortKind::GasHigh => Some(Line::GasHigh),
            _ => None,
        }
    }
}

/// A port of a device or an appliance: `cold`, or `liquid:2` where it has several of a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PortName {
    pub kind: PortKind,
    /// 0 where there is one of its kind.
    pub n: u8,
}

impl PortName {
    pub fn new(kind: PortKind) -> PortName {
        PortName { kind, n: 0 }
    }
}

impl fmt::Display for PortName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.kind.as_str())?;
        match self.n {
            0 => Ok(()),
            n => write!(f, ":{n}"),
        }
    }
}

impl From<PortName> for String {
    fn from(p: PortName) -> String {
        p.to_string()
    }
}

impl TryFrom<String> for PortName {
    type Error = String;

    fn try_from(s: String) -> Result<PortName, String> {
        let (word, number) = match s.split_once(':') {
            Some((w, n)) => (w, Some(n)),
            None => (s.as_str(), None),
        };
        let kind = PortKind::ALL.into_iter().find(|k| k.as_str() == word);
        let n = match number {
            None => Some(0),
            Some(n) if n.starts_with('0') || n.starts_with('+') => None,
            Some(n) => n.parse::<u8>().ok(),
        };
        match (kind, n) {
            (Some(kind), Some(n)) => Ok(PortName { kind, n }),
            _ => Err(format!(
                "expected a port such as cold or liquid:2, got {s:?}"
            )),
        }
    }
}

impl JsonSchema for PortName {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PortName".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let words: Vec<&str> = PortKind::ALL.iter().map(|k| k.as_str()).collect();
        let pattern = format!("^({})(:[1-9][0-9]{{0,2}})?$", words.join("|"));
        json_schema!({"type": "string", "pattern": pattern})
    }
}

/// The ports of a device or an appliance: where a pipe joins it, in the project.
pub type Ports = BTreeMap<PortName, Xyz>;

// ---------------------------------------------------------------- equipment

/// What a device is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentKind {
    /// The outdoor unit of an air conditioning system.
    Odu,
    /// An indoor unit.
    Idu,
    /// The box that switches indoor units between cooling and heating.
    Ms,
    /// The module that heats water from the refrigerant.
    Hydro,
    Tank,
    Expansion,
    Pump,
    Valve,
    /// Several lines from one, each from an outlet of its own.
    Manifold,
    AirInlet,
    ExhaustFan,
    Hood,
}

impl EquipmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EquipmentKind::Odu => "odu",
            EquipmentKind::Idu => "idu",
            EquipmentKind::Ms => "ms",
            EquipmentKind::Hydro => "hydro",
            EquipmentKind::Tank => "tank",
            EquipmentKind::Expansion => "expansion",
            EquipmentKind::Pump => "pump",
            EquipmentKind::Valve => "valve",
            EquipmentKind::Manifold => "manifold",
            EquipmentKind::AirInlet => "air_inlet",
            EquipmentKind::ExhaustFan => "exhaust_fan",
            EquipmentKind::Hood => "hood",
        }
    }
}

/// What a valve does.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ValveKind {
    /// Shuts the line.
    Isolating,
    /// Lets it flow one way.
    Check,
    /// Opens when the pressure is too high.
    PressureRelief,
    PressureReducing,
    /// Mixes hot water with cold to a set temperature.
    Mixing,
    /// Lets air out of the line.
    AirRelease,
    Drain,
}

impl ValveKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ValveKind::Isolating => "isolating",
            ValveKind::Check => "check",
            ValveKind::PressureRelief => "pressure_relief",
            ValveKind::PressureReducing => "pressure_reducing",
            ValveKind::Mixing => "mixing",
            ValveKind::AirRelease => "air_release",
            ValveKind::Drain => "drain",
        }
    }
}

/// An outlet of a switching box: `eqp-3:2` is the second one of `eqp-3`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Outlet {
    pub of: EqpId,
    pub n: u8,
}

impl From<Outlet> for String {
    fn from(o: Outlet) -> String {
        format!("{}:{}", o.of, o.n)
    }
}

impl TryFrom<String> for Outlet {
    type Error = String;

    fn try_from(s: String) -> Result<Outlet, String> {
        let wrong = || format!("expected an outlet eqp-N:M, got {s:?}");
        let (id, n) = s.split_once(':').ok_or_else(wrong)?;
        let of = match split_id(id) {
            Some((EqpId::PREFIX, number)) => EqpId::new(number),
            _ => return Err(wrong()),
        };
        match n.parse::<u8>() {
            Ok(m) if m > 0 && m.to_string() == n => Ok(Outlet { of, n: m }),
            _ => Err(wrong()),
        }
    }
}

impl JsonSchema for Outlet {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Outlet".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "pattern": "^eqp-[1-9][0-9]*:[1-9][0-9]{0,2}$"})
    }
}

/// By what numbers an air conditioner was chosen (schema 1.21, PR 8.5): what it has to take out,
/// what it takes out at the air it works in, and how that was found. Every power is whole watts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Chosen {
    /// Its index of capacity in the papers of its maker.
    pub index: Real,
    /// What it has to take out, and of it what warms the air.
    pub need_w: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need_sensible_w: Option<i64>,
    /// What it takes out by the table of the maker, all that is told below reckoned with.
    pub gives_w: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gives_sensible_w: Option<i64>,
    /// The air of the rooms: warm so much, and so much with a wet bulb, °C.
    pub inside_c: Real,
    pub wet_c: Real,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of_system: Option<ChosenSystem>,
}

/// The same of the outdoor unit of a system, all its modules together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChosenSystem {
    /// The air outside, °C.
    pub outside_c: Real,
    /// The indexes of the indoor units over its own, per cent, and how many units there are.
    pub ratio_pct: Real,
    pub units: u32,
    /// What the table of the maker gives before the pipes take their part.
    pub table_w: i64,
    /// So much of it is left at the end of the pipes.
    pub keeps: Real,
    /// The way to the farthest indoor unit with its bends and joints as if it were straight, m,
    /// and how far the outdoor unit stands over the lowest of them, or under the highest.
    pub equal_m: Real,
    pub up_m: Real,
}

/// The loads the air conditioners were chosen by (`mep.loads`): who has the model alone sees
/// whether they were final (schema 1.21, PR 8.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ByLoads {
    /// The hash of what they were reckoned from.
    pub made_from: Sha256Hex,
    /// They were a first guess, or by what nobody had said: nothing is ordered by them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preliminary: bool,
}

/// A device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Equipment {
    pub id: EqpId,
    pub kind: EquipmentKind,
    /// Of a valve: what it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valve: Option<ValveKind>,
    /// The package of the maker's data it was chosen from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<SpcId>,
    /// The middle of its underside.
    pub pos_mm: Xyz,
    /// How far it is turned, counter-clockwise from above. The front of an air conditioner, where
    /// the air of an indoor unit leaves it and an outdoor one is opened, looks along −y before it
    /// is turned.
    #[serde(default, skip_serializing_if = "Deg::is_zero")]
    pub rot_deg: Deg,
    /// Its width, its depth and its height before it is turned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[Mm; 3]>,
    /// Of an indoor unit: what it looks like (schema 1.21, PR 8.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<UnitForm>,
    /// By what numbers it was chosen (schema 1.21, PR 8.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Chosen>,
    /// The net whose source it is, of an outdoor unit or a tank; of a switching box and an
    /// indoor unit the one they are on, which is known before its pipes are laid (PR 8.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<NetId>,
    /// Of an indoor unit: the outlet of the switching box it hangs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<Outlet>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ports: Ports,
    /// Frozen: no operation moves it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

// ---------------------------------------------------------------- nets

/// What a net carries.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NetKind {
    Refrigerant,
    Condensate,
    ColdWater,
    HotWater,
    HotRecirc,
    /// The closed loop between what heats the water and its tank.
    HydroLoop,
    Sewer,
    ExhaustDuct,
    Control,
}

impl NetKind {
    pub const ALL: [NetKind; 9] = [
        NetKind::Refrigerant,
        NetKind::Condensate,
        NetKind::ColdWater,
        NetKind::HotWater,
        NetKind::HotRecirc,
        NetKind::HydroLoop,
        NetKind::Sewer,
        NetKind::ExhaustDuct,
        NetKind::Control,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            NetKind::Refrigerant => "refrigerant",
            NetKind::Condensate => "condensate",
            NetKind::ColdWater => "cold_water",
            NetKind::HotWater => "hot_water",
            NetKind::HotRecirc => "hot_recirc",
            NetKind::HydroLoop => "hydro_loop",
            NetKind::Sewer => "sewer",
            NetKind::ExhaustDuct => "exhaust_duct",
            NetKind::Control => "control",
        }
    }

    /// It flows by its own weight, so its runs fall all the way.
    pub fn by_gravity(self) -> bool {
        matches!(self, NetKind::Condensate | NetKind::Sewer)
    }

    /// The medium goes one way in it: refrigerant turns round with the seasons and with what
    /// the rooms ask for, and a control line talks both ways.
    pub fn one_way(self) -> bool {
        !matches!(self, NetKind::Refrigerant | NetKind::Control)
    }
}

/// A net: what is joined into one whole and carries one medium.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Net {
    pub id: NetId,
    pub kind: NetKind,
    /// What the drawings call it: `VRF-1`, or the letters of the norm for water and sewage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    /// The refrigerant to add on the site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge_kg: Option<Charge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl Net {
    /// What it is called: its system, else its id.
    pub fn name(&self) -> &str {
        self.system.as_deref().unwrap_or(self.id.as_str())
    }
}

/// The refrigerant a system is filled up with on the site, kg: for its outdoor units, for its
/// switching boxes, for its liquid pipes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    pub r1: Real,
    pub r2: Real,
    pub r3: Real,
}

/// A line of a refrigerant net.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Line {
    Liquid,
    GasLow,
    GasHigh,
    Gas,
}

impl Line {
    pub fn as_str(self) -> &'static str {
        match self {
            Line::Liquid => "liquid",
            Line::GasLow => "gas_low",
            Line::GasHigh => "gas_high",
            Line::Gas => "gas",
        }
    }
}

/// What a pipe, a duct or a sleeve is made of.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum PipeMaterial {
    Copper,
    Polypropylene,
    /// Rigid, without plasticizer.
    Pvc,
    Polyethylene,
    Steel,
    GalvanizedSteel,
    StainlessSteel,
    Aluminium,
}

impl PipeMaterial {
    pub fn as_str(self) -> &'static str {
        match self {
            PipeMaterial::Copper => "copper",
            PipeMaterial::Polypropylene => "polypropylene",
            PipeMaterial::Pvc => "pvc",
            PipeMaterial::Polyethylene => "polyethylene",
            PipeMaterial::Steel => "steel",
            PipeMaterial::GalvanizedSteel => "galvanized_steel",
            PipeMaterial::StainlessSteel => "stainless_steel",
            PipeMaterial::Aluminium => "aluminium",
        }
    }
}

/// Where a run goes through the house.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RunLevel {
    /// Between the ceiling and the slab over it.
    CeilingVoid,
    /// In the screed of the floor.
    FloorLayer,
    /// In the ground under the slab.
    UnderSlab,
    /// Up and down through the storeys.
    Riser,
    /// Behind the lining of a wall.
    Niche,
}

impl RunLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            RunLevel::CeilingVoid => "ceiling_void",
            RunLevel::FloorLayer => "floor_layer",
            RunLevel::UnderSlab => "under_slab",
            RunLevel::Riser => "riser",
            RunLevel::Niche => "niche",
        }
    }
}

/// A run of pipe or duct between two ends. Where its line turns without a fitting the pipe
/// itself is bent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub id: SegId,
    pub net: NetId,
    /// Of a refrigerant net: the line it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pipe: Option<Line>,
    /// The outside of a round pipe or duct, without its insulation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub d_mm: Option<Real>,
    /// The outside of a rectangular duct: its width and its height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_mm: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<PipeMaterial>,
    /// The middle of the pipe from end to end, the way the medium flows; of refrigerant from
    /// the outdoor unit.
    pub path: Vec<Xyz>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insulation_mm: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<RunLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// The outside of a pipe or a duct, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Round(f64),
    Rect(f64, f64),
}

impl Size {
    /// The larger side.
    pub fn most(self) -> f64 {
        match self {
            Size::Round(d) => d,
            Size::Rect(w, h) => w.max(h),
        }
    }
}

impl Segment {
    /// Its outside; none of a line that carries no size.
    pub fn size(&self) -> Option<Size> {
        match (self.d_mm, self.w_mm, self.h_mm) {
            (Some(d), None, None) => Some(Size::Round(d.0)),
            (None, Some(w), Some(h)) => Some(Size::Rect(w.0 as f64, h.0 as f64)),
            _ => None,
        }
    }

    /// Along its line, mm.
    pub fn length(&self) -> f64 {
        let legs = self.path.windows(2);
        legs.map(|w| {
            let d = [
                w[1].0 .0 - w[0].0 .0,
                w[1].1 .0 - w[0].1 .0,
                w[1].2 .0 - w[0].2 .0,
            ];
            ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f64).sqrt()
        })
        .sum()
    }

    /// The least fall of its legs that lie, mm by the metre; below zero where one climbs.
    /// None of a run that only goes up and down.
    pub fn least_fall(&self) -> Option<f64> {
        let falls = self.path.windows(2).filter_map(|w| {
            let (dx, dy) = (w[1].0 .0 - w[0].0 .0, w[1].1 .0 - w[0].1 .0);
            let level = ((dx * dx + dy * dy) as f64).sqrt();
            (level > 0.0).then(|| (w[0].2 .0 - w[1].2 .0) as f64 * 1000.0 / level)
        });
        falls.reduce(f64::min)
    }
}

// ---------------------------------------------------------------- fittings, fixtures

/// What a fitting does.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FittingKind {
    Bend,
    Tee,
    /// The maker's branch of a refrigerant net.
    BranchJoint,
    /// From one size to another.
    Reducer,
    /// From one material or kind of joint to another.
    Adapter,
    Coupling,
    /// A piece with a door to clean the line through.
    Cleanout,
    Cap,
}

impl FittingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FittingKind::Bend => "bend",
            FittingKind::Tee => "tee",
            FittingKind::BranchJoint => "branch_joint",
            FittingKind::Reducer => "reducer",
            FittingKind::Adapter => "adapter",
            FittingKind::Coupling => "coupling",
            FittingKind::Cleanout => "cleanout",
            FittingKind::Cap => "cap",
        }
    }
}

/// A fitting: the runs of its net that end at its point are joined by it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fitting {
    pub id: FitId,
    pub net: NetId,
    pub kind: FittingKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Where the middles of the pipes it joins meet.
    pub pos_mm: Xyz,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// An appliance that takes water or gives waste.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FixtureKind {
    Wc,
    Washbasin,
    Bath,
    Shower,
    KitchenSink,
    Dishwasher,
    WashingMachine,
    Hob,
    FloorDrain,
    /// A tap for a hose, outside as a rule.
    HoseTap,
}

impl FixtureKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FixtureKind::Wc => "wc",
            FixtureKind::Washbasin => "washbasin",
            FixtureKind::Bath => "bath",
            FixtureKind::Shower => "shower",
            FixtureKind::KitchenSink => "kitchen_sink",
            FixtureKind::Dishwasher => "dishwasher",
            FixtureKind::WashingMachine => "washing_machine",
            FixtureKind::Hob => "hob",
            FixtureKind::FloorDrain => "floor_drain",
            FixtureKind::HoseTap => "hose_tap",
        }
    }
}

/// An appliance in its place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub id: FxtId,
    pub kind: FixtureKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<SpcId>,
    /// The middle of its underside.
    pub pos_mm: Xyz,
    /// How far it is turned, counter-clockwise from above.
    #[serde(default, skip_serializing_if = "Deg::is_zero")]
    pub rot_deg: Deg,
    /// Its width, its depth and its height before it is turned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[Mm; 3]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ports: Ports,
    /// Frozen: no operation moves it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

// ---------------------------------------------------------------- openings

/// What passes through an opening.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum OpeningFor {
    VentIn,
    VentOut,
    Hood,
    Refrig,
    Condensate,
    Water,
    Sewer,
    Riser,
    Cable,
}

impl OpeningFor {
    pub fn as_str(self) -> &'static str {
        match self {
            OpeningFor::VentIn => "vent_in",
            OpeningFor::VentOut => "vent_out",
            OpeningFor::Hood => "hood",
            OpeningFor::Refrig => "refrig",
            OpeningFor::Condensate => "condensate",
            OpeningFor::Water => "water",
            OpeningFor::Sewer => "sewer",
            OpeningFor::Riser => "riser",
            OpeningFor::Cable => "cable",
        }
    }
}

/// What an opening is cut in.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(
    untagged,
    expecting = "expected a wall wal-N, a slab slb-N or a footing ftg-N"
)]
pub enum HostId {
    Wall(WalId),
    Slab(SlbId),
    Footing(FtgId),
}

impl HostId {
    pub fn as_str(&self) -> &str {
        match self {
            HostId::Wall(id) => id.as_str(),
            HostId::Slab(id) => id.as_str(),
            HostId::Footing(id) => id.as_str(),
        }
    }
}

/// A device or a run an opening is made for.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(untagged, expecting = "expected a device eqp-N or a run seg-N")]
pub enum ServedId {
    Equipment(EqpId),
    Segment(SegId),
}

impl ServedId {
    pub fn as_str(&self) -> &str {
        match self {
            ServedId::Equipment(id) => id.as_str(),
            ServedId::Segment(id) => id.as_str(),
        }
    }
}

/// The hole itself, round or a rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged, expecting = "expected d_mm alone, or w_mm and h_mm")]
pub enum Hole {
    Round(RoundHole),
    Rect(RectHole),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoundHole {
    pub d_mm: Mm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RectHole {
    pub w_mm: Mm,
    pub h_mm: Mm,
}

/// A piece of pipe cast into its host for a run to pass through.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sleeve {
    /// Its outside: the opening is as wide.
    pub od_mm: Real,
    pub wall_mm: Real,
    pub length_mm: Mm,
    pub material: PipeMaterial,
    /// The range of pipes it was taken from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
}

/// An opening for a run or a device, ordered with its wall or cast into its slab.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MepOpening {
    pub id: MopId,
    pub host: HostId,
    pub kind: OpeningFor,
    pub shape: Hole,
    /// In a wall and in a grade beam: its middle along the axis from the end `a`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<Mm>,
    /// The height of its middle: in a wall over the floor of the storey, in a grade beam over
    /// 0.000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_z_mm: Option<Mm>,
    /// In a slab, a raft and a pile cap: its middle in the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleeve: Option<Sleeve>,
    /// What passes through it.
    #[serde(rename = "for")]
    pub serves: Vec<ServedId>,
    /// Frozen for the factory: no operation moves it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl MepOpening {
    /// The middle of the opening in the project, mm, halfway through its host; none where the
    /// host or its place is not there.
    pub fn middle(&self, p: &Project) -> Option<[f64; 3]> {
        let mm = |v: Mm| v.0 as f64;
        let side = |a: [f64; 2], b: [f64; 2], z: f64| -> Option<[f64; 3]> {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let share = mm(self.offset_mm?) / (dx * dx + dy * dy).sqrt();
            Some([a[0] + dx * share, a[1] + dy * share, z])
        };
        let down = |top: f64, thickness: Mm| -> Option<[f64; 3]> {
            Some([mm(self.x_mm?), mm(self.y_mm?), top - mm(thickness) / 2.0])
        };
        match &self.host {
            HostId::Wall(id) => {
                let w = p.arch.walls.iter().find(|w| &w.id == id)?;
                let level = p.levels.iter().find(|l| l.id == w.level)?;
                let end = |q: Xy| [mm(q.0), mm(q.1)];
                let z = mm(level.elevation_mm) + mm(self.axis_z_mm?);
                let at = side(end(w.a), end(w.b), z)?;
                // Halfway through all that covers it: the outside is on the right of an outside
                // wall (PR 4.9).
                let out = crate::facade::type_of(p, w).map_or(0.0, |ty| {
                    let [inside, core] = ty.faces();
                    (core + ty.outside_mm() as f64 - inside) / 2.0
                });
                let (_, [x, y]) = crate::facade::ways(w)?;
                Some([at[0] + x * out, at[1] + y * out, z])
            }
            HostId::Slab(id) => {
                let s = p.structure.slabs.iter().find(|s| &s.id == id)?;
                let level = p.levels.iter().find(|l| l.id == s.level)?;
                down(mm(s.top(level)), s.thickness_mm)
            }
            HostId::Footing(id) => {
                let f = p.structure.footings.iter().find(|f| &f.id == id)?;
                let axis = |id: &GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| mm(g.pos_mm));
                match (&f.a, &f.b, f.thickness_mm) {
                    (Some(a), Some(b), _) => {
                        let at = |n: &crate::Node| Some([axis(&n.x)?, axis(&n.y)?]);
                        side(at(a)?, at(b)?, mm(self.axis_z_mm?))
                    }
                    (_, _, Some(thickness)) => down(mm(f.top_z_mm), thickness),
                    _ => None,
                }
            }
        }
    }

    /// How deep it goes: the thickness of its host, mm.
    pub fn depth(&self, p: &Project) -> Option<Mm> {
        match &self.host {
            HostId::Wall(id) => {
                let w = p.arch.walls.iter().find(|w| &w.id == id)?;
                let ty = crate::facade::type_of(p, w)?;
                Some(Mm(ty.thickness_mm.0 + ty.outside_mm()))
            }
            HostId::Slab(id) => {
                let s = p.structure.slabs.iter().find(|s| &s.id == id)?;
                Some(s.thickness_mm)
            }
            HostId::Footing(id) => {
                let f = p.structure.footings.iter().find(|f| &f.id == id)?;
                let across = |id: &SecId| {
                    let all = &p.lib.sections;
                    all.iter().find(|s| &s.id == id).map(|s| s.b_mm)
                };
                f.thickness_mm
                    .or_else(|| f.section.as_ref().and_then(across))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_are_words_with_a_number() {
        let port = |s: &str| PortName::try_from(s.to_string());
        let p = port("liquid:2").unwrap();
        assert_eq!((p.kind, p.n), (PortKind::Liquid, 2));
        assert_eq!(p.to_string(), "liquid:2");
        assert_eq!(port("gas_low").unwrap().to_string(), "gas_low");
        for bad in [
            "", "water", "cold:", "cold:0", "cold:01", "cold:300", "cold:+1",
        ] {
            assert!(port(bad).is_err(), "{bad}");
        }
        for k in PortKind::ALL {
            assert_eq!(port(k.as_str()).unwrap(), PortName::new(k));
            assert_eq!(serde_json::to_value(k).unwrap(), k.as_str());
            assert_eq!(k.line().is_some(), k.net() == NetKind::Refrigerant);
        }
        let ports: Ports = serde_json::from_str(r#"{"waste":[1,2,3],"cold":[4,5,6]}"#).unwrap();
        assert_eq!(
            serde_json::to_string(&ports).unwrap(),
            r#"{"cold":[4,5,6],"waste":[1,2,3]}"#
        );
    }

    #[test]
    fn an_outlet_names_its_box() {
        let o = Outlet::try_from("eqp-3:2".to_string()).unwrap();
        assert_eq!((o.of.as_str(), o.n), ("eqp-3", 2));
        assert_eq!(String::from(o), "eqp-3:2");
        for bad in ["eqp-3", "seg-3:2", "eqp-3:0", "eqp-3:02", "eqp-0:1"] {
            assert!(Outlet::try_from(bad.to_string()).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_run_knows_its_length_and_its_fall() {
        let run = |path: &[[i64; 3]]| -> Segment {
            let v = json!({"id": "seg-1", "net": "net-1", "d_mm": 110, "path": path});
            serde_json::from_value(v).unwrap()
        };
        let s = run(&[[0, 0, 0], [3000, 4000, -100], [3000, 4000, -1100]]);
        assert!(
            (s.length() - (5001.0_f64 + 1000.0)).abs() < 0.01,
            "{}",
            s.length()
        );
        assert_eq!(s.least_fall(), Some(20.0));
        assert_eq!(run(&[[0, 0, 3000], [0, 0, 0]]).least_fall(), None);
        assert_eq!(run(&[[0, 0, 0], [1000, 0, 5]]).least_fall(), Some(-5.0));
        assert_eq!(s.size(), Some(Size::Round(110.0)));
    }

    /// A hole is round or a rectangle, a host a wall, a slab or a footing: nothing else loads.
    #[test]
    fn an_opening_is_of_one_shape_in_one_host() {
        let hole = |s: &str| serde_json::from_str::<Hole>(s);
        assert!(matches!(hole(r#"{"d_mm":125}"#), Ok(Hole::Round(_))));
        assert!(matches!(
            hole(r#"{"w_mm":300,"h_mm":200}"#),
            Ok(Hole::Rect(_))
        ));
        for bad in [r#"{"d_mm":1,"w_mm":2}"#, r#"{"w_mm":300}"#, "{}"] {
            assert!(hole(bad).is_err(), "{bad}");
        }
        let host = |s: &str| serde_json::from_str::<HostId>(s);
        assert_eq!(host(r#""ftg-2""#).unwrap().as_str(), "ftg-2");
        assert!(host(r#""col-2""#).is_err());
    }
}
