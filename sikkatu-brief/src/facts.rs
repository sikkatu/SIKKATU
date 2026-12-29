// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the words of the user state, before it becomes the brief: the answer the
//! language model gives to the template `brief-parse` (its schema is this type), the
//! `facts` an outside agent passes to `brief.parse`, and what [`crate::parse_fallback`]
//! finds without a model. Every statement carries the user's words it rests on
//! (`source.quote`); the quotes are checked against the text before anything is applied.
//!
//! A field that the user can state once is a list of statements all the same: two
//! different values of one field in one text are a contradiction Rust finds
//! (`brief-conflict`), not one the model settles. Rooms are groups (`count` rooms of one
//! kind with what is said about them); the groups of one kind add up. A group with
//! `of_them` speaks of so many of the rooms of its kind already counted, and one with
//! neither of rooms of its kind the brief already has (PR 3.12): what it says is laid on
//! them, the rest of them stays.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::{
    AdjacencyRule, Facade, FootprintShape, Paving, RoofWishKind, RoomKind, Side, WindowOperation,
    YardWish,
};

/// The words a statement rests on: always the user's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub kind: UserKind,
    /// The user's own words, copied as they are.
    pub quote: String,
}

/// The kind of every source of the facts: `user`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UserKind {
    User,
}

impl Quote {
    pub fn new(quote: &str) -> Quote {
        Quote {
            kind: UserKind::User,
            quote: quote.to_string(),
        }
    }
}

/// One statement of a value with its words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "Said_{T}")]
pub struct Said<T> {
    pub value: T,
    pub source: Quote,
}

impl<T> Said<T> {
    pub fn new(value: T, quote: &str) -> Said<T> {
        Said {
            value,
            source: Quote::new(quote),
        }
    }
}

/// The plot as a rectangle: the side along the road, then the depth, in metres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plot {
    #[schemars(range(min = 3.0, max = 2000.0))]
    pub width_m: f64,
    #[schemars(range(min = 3.0, max = 2000.0))]
    pub depth_m: f64,
}

/// The limit of the footprint of the house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FootprintSaid {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_area_m2: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_side_m: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<FootprintShape>,
    /// Where the yard of an L or of a U looks (PR 5.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yard: Option<YardWish>,
}

/// The roof the user wants: its kind, `any` where the words say none, its slope (of a roof
/// with two, that of the middle) and what more they say of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoofSaid {
    #[serde(rename = "type")]
    pub kind: RoofWishKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_deg: Option<f64>,
    /// A list, not fields of their own: a forced schema may have only so many that can be
    /// left out.
    #[serde(default)]
    pub more: Vec<RoofMore>,
}

impl RoofSaid {
    pub fn of(kind: RoofWishKind) -> RoofSaid {
        RoofSaid {
            kind,
            slope_deg: None,
            more: Vec::new(),
        }
    }

    /// The same with one thing more.
    pub fn and(mut self, what: RoofPart, n: Option<f64>) -> RoofSaid {
        self.more.push(RoofMore { what, n });
        self
    }
}

/// One more thing said of a roof, with its number where it has one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoofMore {
    pub what: RoofPart,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<f64>,
}

/// What can be said of a roof besides its kind and its slope.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RoofPart {
    /// The slope along the edges of the house is gentler than in the middle.
    GentleEdges,
    /// The same slope everywhere, again.
    OneSlope,
    /// That slope along the edges, degrees.
    EdgeSlopeDeg,
    /// How wide the band of it is, metres from the edge of the roof.
    EdgeM,
    /// How far the roof goes beyond the walls, metres; or only shorter or longer than usual.
    OverhangM,
    ShortEaves,
    LongEaves,
    /// The highest the top of the roof may be, metres above the floor of the first storey.
    TopM,
    /// What one walks on over the terraces on the wings of a U: tiles on supports or on mortar,
    /// boards, concrete, polyurethane.
    TerraceTilesOnSupports,
    TerraceTilesOnMortar,
    TerraceDecking,
    TerraceConcrete,
    TerracePolyurethane,
}

impl RoofPart {
    /// Whether it is said with a number.
    pub fn counted(self) -> bool {
        use RoofPart::*;
        matches!(self, EdgeSlopeDeg | EdgeM | OverhangM | TopM)
    }

    /// Its name in the answer of the model.
    pub fn key(self) -> &'static str {
        match self {
            RoofPart::GentleEdges => "gentle_edges",
            RoofPart::OneSlope => "one_slope",
            RoofPart::EdgeSlopeDeg => "edge_slope_deg",
            RoofPart::EdgeM => "edge_m",
            RoofPart::OverhangM => "overhang_m",
            RoofPart::ShortEaves => "short_eaves",
            RoofPart::LongEaves => "long_eaves",
            RoofPart::TopM => "top_m",
            RoofPart::TerraceTilesOnSupports => "terrace_tiles_on_supports",
            RoofPart::TerraceTilesOnMortar => "terrace_tiles_on_mortar",
            RoofPart::TerraceDecking => "terrace_decking",
            RoofPart::TerraceConcrete => "terrace_concrete",
            RoofPart::TerracePolyurethane => "terrace_polyurethane",
        }
    }

    /// The paving of the terraces it names.
    pub fn paving(self) -> Option<Paving> {
        Some(match self {
            RoofPart::TerraceTilesOnSupports => Paving::Pedestals,
            RoofPart::TerraceTilesOnMortar => Paving::Mortar,
            RoofPart::TerraceDecking => Paving::Decking,
            RoofPart::TerraceConcrete => Paving::Concrete,
            RoofPart::TerracePolyurethane => Paving::Polyurethane,
            _ => return None,
        })
    }

    /// The part that names the paving `p`.
    pub fn of_paving(p: Paving) -> RoofPart {
        match p {
            Paving::Pedestals => RoofPart::TerraceTilesOnSupports,
            Paving::Mortar => RoofPart::TerraceTilesOnMortar,
            Paving::Decking => RoofPart::TerraceDecking,
            Paving::Concrete => RoofPart::TerraceConcrete,
            Paving::Polyurethane => RoofPart::TerracePolyurethane,
        }
    }
}

/// The money the user names for the house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetSaid {
    pub total: f64,
    /// ISO 4217: `THB`, `RUB`, `USD`, `EUR`, `MXN`, `CNY` (the last two since PR 3.17).
    pub currency: Currency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Currency {
    #[serde(rename = "THB")]
    Thb,
    #[serde(rename = "RUB")]
    Rub,
    #[serde(rename = "USD")]
    Usd,
    #[serde(rename = "EUR")]
    Eur,
    #[serde(rename = "MXN")]
    Mxn,
    #[serde(rename = "CNY")]
    Cny,
}

impl Currency {
    pub fn as_str(self) -> &'static str {
        match self {
            Currency::Thb => "THB",
            Currency::Rub => "RUB",
            Currency::Usd => "USD",
            Currency::Eur => "EUR",
            Currency::Mxn => "MXN",
            Currency::Cny => "CNY",
        }
    }
}

/// Wishes that are not rooms.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    CrossVentilation,
    Pool,
    SpiritHouse,
    SolarPanels,
    Garden,
}

impl Feature {
    pub fn as_str(self) -> &'static str {
        match self {
            Feature::CrossVentilation => "cross_ventilation",
            Feature::Pool => "pool",
            Feature::SpiritHouse => "spirit_house",
            Feature::SolarPanels => "solar_panels",
            Feature::Garden => "garden",
        }
    }
}

/// A wish about the windows of a room, with its own words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GlazingSaid {
    /// The share of the outside walls of the room under glass, 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub share: Option<f64>,
    /// Windows down to the floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_floor: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<WindowOperation>,
    /// The facade the windows face: a side of the world, `front` (the side of the entry)
    /// or `back`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Facade>,
    /// How many sides of the room the windows take (PR 3.15): "as wide as one side of
    /// the room" is one, a corner of glass two; the share then counts along them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sides: Option<u8>,
    pub source: Quote,
}

/// How the area the user names holds: about it (the default), at least it, at most it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AreaBound {
    About,
    AtLeast,
    AtMost,
}

/// A group of rooms of one kind: how many and what is said about them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoomSaid {
    pub kind: RoomKind,
    /// How many rooms the group has, when the words say it. Without it the words speak of
    /// rooms of the kind the brief already has (one is added when it has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10))]
    pub count: Option<u8>,
    /// How many of the rooms of the kind already counted the words speak of ("two of them
    /// upstairs", "one of them a nursery"), instead of `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10))]
    pub of_them: Option<u8>,
    /// The name the user gives, when it says more than the kind (a nursery, a master bedroom).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The storey as the user counts it, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 3))]
    pub floor: Option<u8>,
    /// The area of one room of the group, m².
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1.0, max = 200.0))]
    pub area_m2: Option<f64>,
    /// "Not less than" (`at_least`) or "not more than" (`at_most`) the area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area_bound: Option<AreaBound>,
    /// A bathroom that belongs to a bedroom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ensuite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daylight: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glazing: Option<GlazingSaid>,
    /// Two storeys high, a "second light".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_height: Option<bool>,
    pub source: Quote,
}

/// Two kinds of rooms the user wants together or apart. When the brief has several rooms
/// of a kind, the storey says which (`a_floor`, `b_floor`, counted from 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkSaid {
    pub a: RoomKind,
    pub b: RoomKind,
    pub rel: AdjacencyRule,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 3))]
    pub a_floor: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 3))]
    pub b_floor: Option<u8>,
    pub source: Quote,
}

/// Every statement of one reply of the user (schema `brief-facts`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefFacts {
    #[serde(default)]
    /// The number of storeys, 1 to 3.
    pub levels_count: Vec<Said<u8>>,
    #[serde(default)]
    pub entry_side: Vec<Said<Side>>,
    #[serde(default)]
    pub plot: Vec<Said<Plot>>,
    /// The distance from the plot boundary to the house, metres.
    #[serde(default)]
    pub setback_m: Vec<Said<f64>>,
    /// The floor area of the whole house, all storeys, m².
    #[serde(default)]
    pub total_area_m2: Vec<Said<f64>>,
    #[serde(default)]
    pub footprint: Vec<Said<FootprintSaid>>,
    #[serde(default)]
    pub roof: Vec<Said<RoofSaid>>,
    #[serde(default)]
    pub rooms: Vec<RoomSaid>,
    #[serde(default)]
    pub links: Vec<LinkSaid>,
    #[serde(default)]
    pub features: Vec<Said<Feature>>,
    #[serde(default)]
    pub style: Vec<Said<String>>,
    #[serde(default)]
    pub budget: Vec<Said<BudgetSaid>>,
    /// The height from floor to floor, metres.
    #[serde(default)]
    pub storey_height_m: Vec<Said<f64>>,
    /// How many people will live in the house.
    #[serde(default)]
    pub occupants: Vec<Said<u8>>,
    /// Kinds of rooms the user does not want.
    #[serde(default)]
    pub refused_rooms: Vec<Said<RoomKind>>,
    /// Wishes that are not rooms the user does not want.
    #[serde(default)]
    pub refused_features: Vec<Said<Feature>>,
    /// Wishes the other fields have no place for, in short words of the user.
    #[serde(default)]
    pub notes: Vec<Said<String>>,
}

impl BriefFacts {
    /// True when nothing is stated.
    pub fn is_empty(&self) -> bool {
        *self == BriefFacts::default()
    }

    /// Every quote found in `text` only with slips (a typo of the user the model
    /// corrected, another dash) becomes the user's own words there (PR 3.12): the brief
    /// keeps what the user wrote. Quotes not in the text stay for the check to refuse.
    pub fn own_words(&mut self, text: &str) {
        fn walk(v: &mut serde_json::Value, text: &str) {
            match v {
                serde_json::Value::Object(o) => {
                    if o.get("kind").and_then(|k| k.as_str()) == Some("user") {
                        if let Some(q) = o.get_mut("quote") {
                            let found = q.as_str().and_then(|s| sikkatu_llm::quote_in(text, s));
                            if let Some(m) = found.filter(|m| !m.exact) {
                                *q = serde_json::Value::from(text[m.span].trim());
                            }
                        }
                    }
                    o.values_mut().for_each(|x| walk(x, text));
                }
                serde_json::Value::Array(a) => a.iter_mut().for_each(|x| walk(x, text)),
                _ => {}
            }
        }
        let Ok(mut v) = serde_json::to_value(&*self) else {
            return;
        };
        walk(&mut v, text);
        if let Ok(f) = serde_json::from_value(v) {
            *self = f;
        }
    }

    /// How many statements there are, of every field.
    pub fn count(&self) -> usize {
        self.levels_count.len()
            + self.entry_side.len()
            + self.plot.len()
            + self.setback_m.len()
            + self.total_area_m2.len()
            + self.footprint.len()
            + self.roof.len()
            + self.rooms.len()
            + self.links.len()
            + self.features.len()
            + self.style.len()
            + self.budget.len()
            + self.storey_height_m.len()
            + self.occupants.len()
            + self.refused_rooms.len()
            + self.refused_features.len()
            + self.notes.len()
    }
}
