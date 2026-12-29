// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every bar of a house (PR 5.3): `rebar.json`, beside [`crate::design::DESIGN`] in the directory
//! of a run. The design says how many bars of what thickness a part has; here each of them has
//! its shape, its length and its place, and there is a list of what to buy and how to cut it.
//!
//! Bars that are cut and bent alike are one position, whatever part of the house they are in: a
//! bundle with a number on it. The bars of a position that stand in a row in one part are one
//! set. Lengths are measured along the middle of a bar with its corners rounded, as it is cut;
//! the sides of a bent bar are measured over its outer faces and those of a stirrup between its
//! inner ones (GOST 21.501-2018, 6.4.7).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::Sha256Hex;
use crate::units::Real;

/// The name of the file in the directory of a run.
pub const REBAR: &str = "rebar.json";
/// The value of `format`, and the version of the file.
pub const REBAR_FORMAT: &str = "sikkatu-rebar";
pub const REBAR_VERSION: u32 = 1;

/// A place or a direction in the coordinates of the model.
pub type Point = [Real; 3];

/// `rebar.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Rebar {
    /// Always `sikkatu-rebar`.
    pub format: String,
    pub version: u32,
    /// The SHA-256 of the file of the design these are the bars of.
    pub design: Sha256Hex,
    pub summary: RebarSummary,
    /// By their numbers, from one.
    pub positions: Vec<Position>,
    pub sets: Vec<BarSet>,
    /// How the bars of the shops are cut, by thickness, the longest pieces first.
    pub cuts: Vec<Cut>,
}

/// The few numbers to say first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RebarSummary {
    pub positions: u32,
    pub bars: u64,
    /// How many times one bar goes on in place of another.
    pub laps: u64,
    /// What the bars weigh, and what those they are cut of do.
    pub kg: Real,
    pub bought_kg: Real,
    /// What is left over, % of what is bought.
    pub waste_pct: Real,
    pub buy: Vec<Buy>,
}

/// Bars to buy.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Buy {
    pub d_mm: i64,
    /// Of the steel of the stirrups, else of that of the bars that carry.
    pub ties: bool,
    pub length_mm: i64,
    pub n: u32,
}

/// How a bar is bent.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BarShape {
    Straight,
    /// One end is bent.
    Leg,
    /// Both ends are.
    TwoLegs,
    /// Closed round other bars, with both ends turned in between them.
    Ring,
    /// Anyhow else.
    Bent,
}

/// Bars that are cut and bent alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Position {
    pub pos: u32,
    pub d_mm: i64,
    pub ties: bool,
    pub shape: BarShape,
    /// The straight parts one after another, mm; of a stirrup its two sides, the shorter first.
    pub sides_mm: Vec<i64>,
    /// What it is bent round.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mandrel_mm: Option<Real>,
    /// What to cut.
    pub length_mm: i64,
    /// Of the whole house.
    pub n: u32,
    pub kg: Real,
    /// The middle of the bar with sharp corners, in its own axes: X along its longest part, it
    /// is bent in the plane of X and Y.
    pub axis_mm: Vec<Point>,
}

/// What a bar is there for.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Along a column, and the stirrups round these.
    Column,
    ColumnTie,
    /// All along a line of beams, at its top and at its bottom.
    Top,
    Bottom,
    /// Between those: over a support, and along a span.
    OverSupport,
    InSpan,
    /// The stirrups of a beam, and those beside a beam that lies on it.
    Tie,
    /// The nets of a slab, a raft or a floor on the ground.
    NetBottom,
    NetTop,
    /// Between the bars of a net.
    MoreBottom,
    MoreTop,
    /// Along an edge no beam holds, and round it.
    Edge,
    RoundEdge,
    /// Of the cap of piles: the basket and the rings round it.
    Basket,
    BasketRing,
    /// Along a flight of a stair, and across it.
    Flight,
    FlightAcross,
    /// Of the flank of a grade beam a facing stands on (PR 4.9): the rings round it and the beam,
    /// the bars along it, and the hooks that hang it on the columns.
    FlankRing,
    Flank,
    FlankHook,
    /// Of a post under the landing of a stair (PR 5.4), and the stirrups round these.
    Post,
    PostTie,
    /// Round such a post in the ledge of a grade beam, and into the beam.
    Ledge,
    /// Up a parapet of a terrace out of the beam under it (PR 5.6), and along the parapet.
    Parapet,
    ParapetAlong,
}

impl Role {
    /// The number of the first bar of this kind in a part. Each kind has numbers of its own: one
    /// more stirrup in a beam does not change those of its other bars.
    pub fn first(self) -> u32 {
        let (kind, numbers) = match self {
            Role::Column | Role::Top | Role::Basket | Role::Flight | Role::Parapet => (0, 1000),
            Role::ColumnTie
            | Role::Bottom
            | Role::BasketRing
            | Role::FlightAcross
            | Role::ParapetAlong => (1, 1000),
            Role::OverSupport | Role::Post => (2, 1000),
            Role::InSpan | Role::PostTie => (3, 1000),
            Role::Tie => (4, 1000),
            Role::FlankRing => (5, 1000),
            Role::Flank => (6, 1000),
            Role::FlankHook => (7, 1000),
            Role::Ledge => (8, 1000),
            Role::NetBottom => (0, 10_000),
            Role::NetTop => (1, 10_000),
            Role::MoreBottom => (2, 10_000),
            Role::MoreTop => (3, 10_000),
            Role::Edge => (4, 10_000),
            Role::RoundEdge => (5, 10_000),
        };
        kind * numbers + 1
    }
}

/// Bars of one position that follow one another in a part of the house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BarSet {
    /// The part, and the number of the first of the bars in it: `bem-3.b1`. The next ones have
    /// the next numbers; the bars of another role have numbers of their own
    /// ([`Role::first`]).
    pub id: String,
    pub pos: u32,
    pub role: Role,
    /// Where the axes of the first bar begin, and which way its X and Y go.
    pub at_mm: Point,
    pub x: Point,
    pub y: Point,
    /// Which way the bars follow one another, and how far each is from the first.
    pub along: Point,
    pub places_mm: Vec<Real>,
}

/// So many bars of the shop cut alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Cut {
    pub d_mm: i64,
    pub ties: bool,
    pub stock_mm: i64,
    pub n: u32,
    pub pieces: Vec<Piece>,
    /// What is left of each.
    pub left_mm: i64,
}

/// Pieces of one position in a bar of the shop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Piece {
    pub pos: u32,
    pub n: u32,
}

impl BarSet {
    /// The part of the house the bars are in.
    pub fn part(&self) -> &str {
        self.id.split_once(".b").map_or(self.id.as_str(), |p| p.0)
    }

    /// The number of the first bar in its part.
    pub fn first(&self) -> u32 {
        let n = self.id.split_once(".b").and_then(|p| p.1.parse().ok());
        n.unwrap_or(1)
    }

    /// The middle of the bar `i` of the set with sharp corners, in the coordinates of the model.
    pub fn axis(&self, position: &Position, i: usize) -> Vec<[f64; 3]> {
        let of = |p: &Point| p.map(|v| v.0);
        let ([x, y], at) = ([of(&self.x), of(&self.y)], of(&self.at_mm));
        let z = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        let (along, far) = (of(&self.along), self.places_mm.get(i).map_or(0.0, |v| v.0));
        let put = |q: &Point| {
            let [u, v, w] = of(q);
            [0, 1, 2].map(|k| at[k] + u * x[k] + v * y[k] + w * z[k] + far * along[k])
        };
        position.axis_mm.iter().map(put).collect()
    }
}

impl Rebar {
    pub fn position(&self, pos: u32) -> Option<&Position> {
        self.positions.get((pos as usize).checked_sub(1)?)
    }
}
