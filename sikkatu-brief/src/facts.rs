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
//! kind with what is said about them); the groups of one kind add up.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_model::{AdjacencyRule, FootprintShape, RoofWishKind, RoomKind, Side, WindowOperation};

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
}

/// The roof the user wants.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoofSaid {
    #[serde(rename = "type")]
    pub kind: RoofWishKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_deg: Option<f64>,
}

/// The money the user names for the house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BudgetSaid {
    pub total: f64,
    /// ISO 4217: `THB`, `RUB`, `USD`, `EUR`.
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
}

impl Currency {
    pub fn as_str(self) -> &'static str {
        match self {
            Currency::Thb => "THB",
            Currency::Rub => "RUB",
            Currency::Usd => "USD",
            Currency::Eur => "EUR",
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
    pub source: Quote,
}

/// A group of rooms of one kind: how many and what is said about them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoomSaid {
    pub kind: RoomKind,
    #[schemars(range(min = 1, max = 10))]
    pub count: u8,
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
    /// A bathroom that belongs to a bedroom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ensuite: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daylight: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glazing: Option<GlazingSaid>,
    pub source: Quote,
}

/// Two kinds of rooms the user wants together or apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LinkSaid {
    pub a: RoomKind,
    pub b: RoomKind,
    pub rel: AdjacencyRule,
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
}

impl BriefFacts {
    /// True when nothing is stated.
    pub fn is_empty(&self) -> bool {
        *self == BriefFacts::default()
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
    }
}
