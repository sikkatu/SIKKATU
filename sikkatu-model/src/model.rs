// SPDX-License-Identifier: AGPL-3.0-or-later
//! The blocks of `project.json`. Field order here is the order of the canonical file.
//! Unknown fields are refused everywhere. An optional field is left out of the file when
//! it is empty, except the few the format writes as `null` on purpose (the lab values of
//! a geology sample, the column of a pile). Element arrays are kept sorted by `id`.
//!
//! Blocks that later work fills in start small: `hazards` is empty until the wind and the
//! earthquakes of the site arrive, `design_settings` holds what the user has settled about
//! the structure. Adding fields there is a minor version of the schema.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::fact::{Fact, Origin, Source};
use crate::ids::*;
use crate::mep::Mep;
use crate::rafters::RafterKind;
use crate::units::{Deg, Mm, Real, Xy, Xyz};
use crate::walls::{WallLayer, WallsSaid};

/// The version of the schema this crate reads and writes.
pub const SCHEMA_VERSION: &str = "1.22.0";

/// The norm package of a new project.
pub const DEFAULT_NORM_PACKAGE: &str = "sp-ru";

/// The whole model, one `project.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub meta: Meta,
    pub site: Site,
    pub geology: Geology,
    pub hazards: Hazards,
    pub brief: Brief,
    pub levels: Vec<Level>,
    pub grid: Vec<GridAxis>,
    pub lib: Lib,
    pub arch: Arch,
    #[serde(rename = "struct")]
    pub structure: StructBlock,
    pub loads: Loads,
    pub design_settings: DesignSettings,
    /// The building services (schema 1.15, PR 8.2), left out while there are none.
    #[serde(default, skip_serializing_if = "Mep::is_empty")]
    pub mep: Mep,
}

// ---------------------------------------------------------------- meta

/// Project identity, versions and id counters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    pub uuid: Uuid,
    pub title: Title,
    pub schema_version: SchemaVersion,
    pub created_at: Timestamp,
    /// `ts` of the last journal line that changed the model.
    pub updated_at: Timestamp,
    pub engine_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub solver_version: Option<String>,
    pub norm_package: String,
    /// The next free number for each id prefix; numbers of deleted elements are not
    /// given out again.
    pub next_id: BTreeMap<String, u64>,
    /// SHA-256 of the current draft of the report's rationale (`inputs/blobs/<sha256>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<Sha256Hex>,
    /// The sketch the facts with source `sketch` were read from (schema 1.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sketch: Option<InputFile>,
}

/// A file of the user the model was read from: its name as the facts give it and its
/// copy in `inputs/blobs/<sha256>`, which never changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputFile {
    pub file: String,
    pub sha256: Sha256Hex,
}

// ---------------------------------------------------------------- site

/// The plot. Every value is a fact with its source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Site {
    /// The plot contour, millimetres from the project origin; the closing side is implied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary: Option<Fact<Vec<Xy>>>,
    /// The project origin on the map: the lower left corner of the plot, or the whole metre
    /// next to a corner in a project of before PR 4.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utm_origin: Option<Fact<UtmOrigin>>,
    /// The side of the boundary along the road: side `i` runs from vertex `i` to `i + 1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub road_edge: Option<Fact<u32>>,
    /// One setback per side of the boundary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setbacks: Option<Fact<Vec<Mm>>>,
    /// The angle of true north from the project Y axis, degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub north_angle_deg: Option<Fact<Deg>>,
    /// The ground level against 0.000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground_z_mm: Option<Fact<Mm>>,
    /// The snow of the place (schema 1.9, PR 4.3); without it the country answers, and
    /// where that cannot either the loads ask for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snow: Option<Fact<Snow>>,
}

/// The snow a house has to bear.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Snow {
    /// The characteristic weight of snow on the ground, kPa; 0 where none falls.
    pub ground_kpa: Real,
    /// The snow region of the norm package the weight was taken from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<u8>,
}

/// The project origin in UTM.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UtmOrigin {
    pub zone: u8,
    pub hemisphere: Hemisphere,
    pub east_mm: i64,
    pub north_mm: i64,
    /// Where the north of the grid lies from the project Y axis, counter-clockwise, degrees;
    /// left out when the axes of the project run along the grid (schema 1.10, PR 4.8). True
    /// north (`north_angle_deg`) lies from it by the convergence of the meridians.
    #[serde(default, skip_serializing_if = "Deg::is_zero")]
    pub grid_angle_deg: Deg,
}

impl UtmOrigin {
    /// A point of the grid, metres east and north, in the project, millimetres.
    pub fn in_project(&self, east_m: f64, north_m: f64) -> Xy {
        let de = east_m * 1000.0 - self.east_mm as f64;
        let dn = north_m * 1000.0 - self.north_mm as f64;
        let (x, y) = sikkatu_geom::from_north(self.grid_angle_deg.0);
        // The north of the grid is (x, y) in the project, its east (y, -x).
        let at = |v: f64| v.round() as i64;
        Xy::new(at(de * y + dn * x), at(dn * y - de * x))
    }

    /// A point of the project, millimetres, on the grid: metres east and north.
    pub fn on_grid(&self, q: Xy) -> (f64, f64) {
        let (px, py) = (q.0 .0 as f64, q.1 .0 as f64);
        let (x, y) = sikkatu_geom::from_north(self.grid_angle_deg.0);
        let (de, dn) = (px * y - py * x, px * x + py * y);
        (
            (self.east_mm as f64 + de) / 1000.0,
            (self.north_mm as f64 + dn) / 1000.0,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Hemisphere {
    N,
    S,
}

// ---------------------------------------------------------------- geology

/// The transfer of the site investigation report (format `sikkatu-geology/3`, a
/// superset of `/2`). Depths are positive downwards from the borehole's ground level.
/// Schema 1.4 adds what reports of other countries give: the layers or soil elements of
/// the report with their values, the cone penetration tests and the parameters of piles
/// by layer; empty, they are left out of the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Geology {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<GeoReport>,
    pub boreholes: Vec<Borehole>,
    pub piles: Vec<PileTable>,
    pub shallow: Vec<ShallowTable>,
    pub recommendations: Vec<Recommendation>,
    /// Schema 1.4.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<GeoLayer>,
    /// Schema 1.4.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cpt: Vec<Cpt>,
    /// Schema 1.4.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pile_params: Vec<PileParam>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeoReport {
    pub id: String,
    pub lab: String,
    pub date: String,
    pub site_text: String,
    pub engineer: String,
    pub licence: String,
    pub file: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Borehole {
    pub id: BhId,
    /// The name the report gives it (`B-1`, `ZK1`), schema 1.4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lon: Option<Real>,
    pub x_mm: Mm,
    pub y_mm: Mm,
    pub ground_z_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gwt_depth_mm: Option<Mm>,
    pub end_mm: Mm,
    pub samples: Vec<Sample>,
    /// The layers of the report in this borehole, top down (schema 1.4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<BhLayer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// One sample of a borehole log. Lab values the report does not give are `null`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub from_mm: Mm,
    pub to_mm: Mm,
    pub method: String,
    pub uscs: Option<String>,
    /// SPT blows per 300 mm.
    pub n: Option<u32>,
    /// Penetration of a refusal such as 50/6''.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pen_mm: Option<Mm>,
    /// A refusal the report marks without its penetration (`R`, `>50`), schema 1.4.
    #[serde(default, skip_serializing_if = "is_false")]
    pub refusal: bool,
    pub w_pct: Option<Real>,
    pub ll_pct: Option<Real>,
    pub pl_pct: Option<Real>,
    pub gamma_kn_m3: Option<Real>,
    pub uc_pocket_kpa: Option<Real>,
    /// The unconfined compressive strength of the laboratory, schema 1.4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qu_kpa: Option<Real>,
    pub src: PageRef,
}

/// A layer or soil element of the report (the engineering-geological element, IGE, of a Russian report, a numbered layer of
/// a Chinese one), schema 1.4.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeoLayer {
    /// The number the report gives it, as printed (`1`, `②`).
    pub id: String,
    /// Its name in the report.
    pub name: String,
    /// The kind of soil its name says (`data/geology_words.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soil: Option<SoilKind>,
    pub values: Vec<SoilValue>,
    pub src: PageRef,
}

/// One value of a layer in the units of the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SoilValue {
    pub param: LayerParam,
    pub kind: ValueKind,
    pub v: Real,
    pub src: PageRef,
}

/// What a value of a layer is, and its unit in the model.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LayerParam {
    /// Unit weight, kN/m3 (a density of the report times g).
    GammaKnM3,
    WPct,
    Il,
    IpPct,
    /// Void ratio.
    E,
    CKpa,
    PhiDeg,
    /// Modulus of deformation.
    EMpa,
    /// Bearing resistance of the report (`fak`, `R0`).
    FakKpa,
    Sr,
}

/// A normative or a design value of a layer, or a value the report does not name either.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    Normative,
    Design,
    Value,
}

/// The kind of soil of a layer.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SoilKind {
    Fill,
    Organic,
    Clay,
    /// loam of a Russian report (suglinok), silty clay.
    Loam,
    /// sandy loam of a Russian report (supes).
    SandyLoam,
    Silt,
    Sand,
    Gravel,
    Rock,
}

/// A layer of the report in a borehole, schema 1.4.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BhLayer {
    /// The `id` of a layer of `geology.layers`.
    pub layer: String,
    pub top_mm: Mm,
    pub bottom_mm: Mm,
    pub src: PageRef,
}

/// A cone penetration test, schema 1.4.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cpt {
    /// Its name in the report (`CPT-1`).
    pub id: String,
    pub points: Vec<CptPoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CptPoint {
    pub depth_mm: Mm,
    pub qc_mpa: Real,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fs_kpa: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u2_kpa: Option<Real>,
    pub src: PageRef,
}

/// The parameters of a pile by layer, as Chinese reports give them (`qsik` along the
/// shaft, `qpk` under the tip), schema 1.4. The method of the report is the same as for
/// a table: friction by layer plus the tip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PileParam {
    /// The `id` of a layer of `geology.layers`.
    pub layer: String,
    pub install: PileInstall,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qsik_kpa: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qpk_kpa: Option<Real>,
    pub src: PageRef,
}

/// A page of the report and a short quote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PageRef {
    pub page: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

/// A pile capacity table of the report, in the report's units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PileTable {
    pub borehole: BhId,
    pub install: PileInstall,
    pub friction_from_mm: Mm,
    pub fs_t_per_m: Vec<LayerValue>,
    pub qb_t_m2: Vec<TipValue>,
    pub fs_options: Vec<Real>,
    pub concrete_t_m3: Real,
    pub src: PageRef,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerValue {
    pub from_mm: Mm,
    pub to_mm: Mm,
    pub v: Real,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TipValue {
    pub tip_mm: Mm,
    pub v: Real,
}

/// An allowable bearing pressure of the report for a shallow foundation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShallowTable {
    pub borehole: BhId,
    pub depth_mm: Mm,
    pub qa_t_m2: Real,
    pub fs: Real,
    pub src: PageRef,
}

/// A recommendation of the report, word for word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recommendation {
    pub text: String,
    pub page: u32,
}

/// How a pile goes into the ground. A table of the report may be for bored piles (its
/// friction serves the pre-bored method); a pile of the design is driven, with or
/// without pre-boring (`bored` there is a schema error).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PileInstall {
    Driven,
    Prebored,
    /// Schema 1.2.
    Bored,
}

// ---------------------------------------------------------------- hazards

/// Wind, seismic and ground category of the site; filled when the site hazards arrive.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hazards {}

// ---------------------------------------------------------------- brief

/// The program of the house. Every value is a fact with its source.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    /// The language of the user (schema 1.7, PR 3.17): taken from the first words of an
    /// empty brief, changed only when the user asks; the texts of the project are in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<crate::Lang>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levels_count: Option<Fact<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_side: Option<Fact<Side>>,
    /// The floor area of the whole house as the user names it, all storeys (schema 1.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_area_m2: Option<Fact<Real>>,
    pub program: Vec<ProgramRoom>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<Fact<Footprint>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<Fact<RoofWish>>,
    pub features: Vec<Fact<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Fact<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<Fact<Budget>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<Fact<StructureSystem>>,
    /// The height from floor to floor the user names (schema 1.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storey_height_mm: Option<Fact<Mm>>,
    /// How many people live in the house (schema 1.15, PR 8.2): hot water, waste and the heat
    /// to take out of the rooms go by them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occupants: Option<Fact<u8>>,
    /// Wishes the brief has no field for, each with the user's words (schema 1.5): nothing
    /// the user says is lost.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Fact<String>>,
    /// Kinds of rooms the user does not want (schema 1.5): no room of such a kind is
    /// assumed or kept until the user names one again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused_rooms: Vec<Fact<RoomKind>>,
    /// Wishes that are not rooms the user does not want (`pool`), schema 1.5.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refused_features: Vec<Fact<String>>,
    pub assumptions: Vec<Assumption>,
    pub open_questions: Vec<OpenQuestion>,
    /// The summary the user confirmed (`brief.confirm`, schema 1.1); it holds while
    /// `summary_hash` equals the hash of the current summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed: Option<Confirmation>,
}

/// A confirmed summary of the brief: its hash and the journal line of the confirmation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub summary_hash: Sha256Hex,
    pub op: std::num::NonZeroU64,
}

/// A side of the project frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Side {
    N,
    E,
    S,
    W,
}

/// A room of the program; the same `spc` id continues in `arch`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramRoom {
    pub id: SpcId,
    pub kind: RoomKind,
    pub name: String,
    pub level: ProgramLevel,
    pub area_m2: Fact<AreaRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width_mm: Option<Fact<Mm>>,
    pub adjacent: Vec<Adjacency>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daylight: Option<Fact<bool>>,
    /// More glass than the daylight minimum, when the user asks for it (schema 1.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glazing: Option<Fact<Glazing>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ensuite_of: Option<SpcId>,
    /// A room two storeys high (a "second light", schema 1.5): above it the floor of the
    /// upper storey is left open, with a gallery along the opening.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub double_height: Option<Fact<bool>>,
    /// The handle of the contour of the sketch the room was read from, kept when the user
    /// names its area in words (schema 1.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contour: Option<String>,
}

/// A wish about the windows of a room: the share of the length of its outside walls
/// under glass (0 to 1), windows down to the floor, the way they open, the facade and the
/// number of sides of the room they take.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Glazing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_floor: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<WindowOperation>,
    /// The facade the windows face (schema 1.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<Facade>,
    /// How many sides of the room the windows take, 1 to 4 (schema 1.6): "a window as
    /// wide as one side of the room" is one side, a corner of glass two. The share counts
    /// along these sides then, not along all the outside walls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 4))]
    pub sides: Option<u8>,
}

/// A facade of the house: a side of the project frame, or the side of the entry
/// (`front`) and the one opposite it (`back`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Facade {
    N,
    E,
    S,
    W,
    #[serde(rename = "front")]
    Front,
    #[serde(rename = "back")]
    Back,
}

/// How a window opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WindowOperation {
    Sliding,
    Casement,
    Awning,
    Fixed,
}

/// The storey of a program room: 0 is the first floor, `any` lets the planner choose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ProgramLevel {
    Index(u8),
    Any(AnyLevel),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum AnyLevel {
    #[serde(rename = "any")]
    Any,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AreaRange {
    pub min: Real,
    pub target: Real,
    pub max: Real,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Adjacency {
    pub to: SpcId,
    pub rel: AdjacencyRule,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AdjacencyRule {
    Must,
    Prefer,
    Avoid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Footprint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_area_m2: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_side_mm: Option<Mm>,
    pub shape: FootprintShape,
    /// Where the yard between the wings of an L looks (schema 1.16, PR 5.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yard: Option<YardWish>,
}

/// Where the yard of an L-shaped or a U-shaped house looks (schema 1.16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum YardWish {
    /// To the sun.
    Sun,
    /// Into the shade of the house.
    Shade,
    /// Away from the road.
    Away,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum FootprintShape {
    #[serde(rename = "rect")]
    Rect,
    #[serde(rename = "L")]
    L,
    /// Two storeys with a wing of one storey at each end, round a yard; people walk on the roofs
    /// of the wings (schema 1.19, PR 5.7).
    #[serde(rename = "U")]
    U,
    #[serde(rename = "any")]
    Any,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoofWish {
    #[serde(rename = "type")]
    pub kind: RoofWishKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_deg: Option<Deg>,
    /// Another slope along the edges of the house, the gentler one as a rule (schema 1.13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<EdgeWish>,
    /// How far the roof goes beyond the outside walls, from their faces (schema 1.13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overhang_mm: Option<Mm>,
    /// The same where the user names no number (schema 1.13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eaves: Option<EavesWish>,
    /// The most the top of the roof may be above the floor of the first storey (schema 1.13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_mm: Option<Mm>,
    /// What one walks on over the wings of a U, whose roofs are terraces of the storey above
    /// (schema 1.19).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paving: Option<Paving>,
}

impl RoofWish {
    /// The wish for a roof of this kind and nothing more.
    pub fn of(kind: RoofWishKind) -> RoofWish {
        RoofWish {
            kind,
            slope_deg: None,
            edge: None,
            overhang_mm: None,
            eaves: None,
            top_mm: None,
            paving: None,
        }
    }
}

/// The slope along the edges of the house that is not the one of the middle (schema 1.13):
/// without numbers the program takes its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EdgeWish {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope_deg: Option<Deg>,
    /// How wide the band of that slope is, seen from above, from the edge of the roof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<Mm>,
}

/// Eaves shorter or longer than the usual ones (schema 1.13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EavesWish {
    Short,
    Long,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoofWishKind {
    Gable,
    Hip,
    Shed,
    Flat,
    Any,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<Real>,
    pub currency: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_m2: Option<Real>,
}

/// The structural system; v1 has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StructureSystem {
    RcFrame,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assumption {
    pub id: AsId,
    pub text: String,
    pub impact: Impact,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    High,
    Low,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenQuestion {
    pub id: QId,
    pub text: String,
}

// ---------------------------------------------------------------- levels and grid

/// A storey: the floor level and the height from floor to floor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub id: LvlId,
    pub name: String,
    pub elevation_mm: Mm,
    pub height_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// A grid axis. `dir: x` is the line x = `pos_mm` (it runs along Y and `from_mm`,
/// `to_mm` are y values); `dir: y` is the line y = `pos_mm`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GridAxis {
    pub id: GrdId,
    pub dir: GridDir,
    pub pos_mm: Mm,
    pub label: String,
    pub from_mm: Mm,
    pub to_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GridDir {
    X,
    Y,
}

/// A grid node: the crossing of an `x` axis and a `y` axis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub x: GrdId,
    pub y: GrdId,
}

// ---------------------------------------------------------------- lib

/// Materials, sections and types shared by elements.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lib {
    pub materials: Vec<Material>,
    pub sections: Vec<Section>,
    pub wall_types: Vec<WallType>,
    pub opening_types: Vec<OpeningType>,
}

/// A material: the local grade as written (cylinder strength, SD40) and the class of
/// the norm package it counts as.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub id: MatId,
    pub kind: MaterialKind,
    pub grade: String,
    pub norm_class: String,
    pub density_kg_m3: Real,
    /// The heat it conducts as it stands in a wall, W/(m K) (schema 1.18, PR 4.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lambda_w_mk: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    Concrete,
    Rebar,
    Masonry,
    /// A precast panel of reinforced concrete that fills the frame (schema 1.18, PR 4.9).
    Panel,
    Insulation,
    Facing,
}

/// A cross-section; v1 has rectangles only.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub id: SecId,
    pub shape: SectionShape,
    pub b_mm: Mm,
    pub h_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SectionShape {
    Rect,
}

/// A wall type: an infill wall of the frame. `infill_gap` is true when the infill is
/// separated from the frame by a gap (it changes the seismic factors). `thickness_mm` and
/// `material` are of its core, the part between the columns; what covers an outside wall is in
/// `outside` ([`crate::walls`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallType {
    pub id: WtpId,
    pub name: String,
    pub thickness_mm: Mm,
    pub material: MatId,
    pub infill_gap: bool,
    /// How far from the axis the outside face of the core is, where layers cover it; without
    /// them it stands in the middle of the frame (schema 1.18, PR 4.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core_out_mm: Option<Mm>,
    /// The layers in front of the core, from it outwards (schema 1.18, PR 4.9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<WallLayer>,
    /// The heat it lets through, W/(m2 K) (schema 1.15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u_w_m2k: Option<Fact<Real>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// A door or window type. `material`, `operation` and `depth_mm` (schema 1.3) say what
/// is ordered: without them a window is an aluminium sliding one and a door a wooden
/// hinged one, and the depth is that of the way it opens (`fill_depth_mm`). `custom` is
/// true for a type made to the size of the project rather than taken from a catalogue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpeningType {
    pub id: OtpId,
    pub name: String,
    pub kind: OpeningKind,
    pub width_mm: Mm,
    pub height_mm: Mm,
    pub sill_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<OpeningMaterial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<Operation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub custom: bool,
    /// The heat it lets through with its frame, W/(m2 K) (schema 1.15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub u_w_m2k: Option<Fact<Real>>,
    /// Of a window: the share of the heat of the sun that comes in through it, 0 to 1
    /// (schema 1.15); of a door of glass too (schema 1.20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shgc: Option<Fact<Real>>,
    /// Of a door: the free area under it or in its grille for the air to pass, cm2
    /// (schema 1.15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer_cm2: Option<Fact<Real>>,
    /// The number in its mark on the drawings, by which it is ordered and built in; doors and
    /// windows are counted each by themselves (schema 1.22). The counters are `door` and `window` of
    /// `meta.next_id`: the number of a type that is gone is not given out again, until there is
    /// another plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl OpeningType {
    /// The material as ordered: the type's, else aluminium for a window and wood for a
    /// door.
    pub fn material_or_default(&self) -> OpeningMaterial {
        self.material.unwrap_or(match self.kind {
            OpeningKind::Window => OpeningMaterial::Aluminium,
            OpeningKind::Door => OpeningMaterial::Wood,
        })
    }

    /// Whether it is of glass: a window, or a door that slides.
    pub fn glazed(&self) -> bool {
        let slides = [Operation::Sliding, Operation::LiftSlide];
        self.kind == OpeningKind::Window || slides.contains(&self.operation_or_default())
    }

    /// The way it opens: the type's, else sliding for a window and hinged for a door.
    pub fn operation_or_default(&self) -> Operation {
        self.operation.unwrap_or(match self.kind {
            OpeningKind::Window => Operation::Sliding,
            OpeningKind::Door => Operation::Hinged,
        })
    }

    /// The depth of the frame: the type's, else by the way it opens (`fill_depth_mm`).
    pub fn depth_or_default(&self) -> Mm {
        self.depth_mm.unwrap_or(Mm(fill_depth_mm(
            self.kind,
            self.operation_or_default(),
            self.material_or_default(),
        )))
    }
}

/// The usual depth of the frame of a door or a window by the way it opens: fixed and
/// hinged 75 mm (warm aluminium systems, Alutech W72, Schüco AWS 75), sliding 100 mm
/// (the ready-made aluminium sliding windows), lift-and-slide 160 mm (Alutech SL160);
/// a wooden hinged door 74 mm (the bars of its box, GOST 6629-88, replaced by GOST 475).
pub fn fill_depth_mm(kind: OpeningKind, op: Operation, material: OpeningMaterial) -> i64 {
    match (kind, op, material) {
        (OpeningKind::Door, Operation::Hinged, OpeningMaterial::Wood) => 74,
        (_, Operation::Fixed | Operation::Hinged, _) => 75,
        (_, Operation::Sliding, _) => 100,
        (_, Operation::LiftSlide, _) => 160,
    }
}

/// What a door or window is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpeningMaterial {
    Aluminium,
    Pvc,
    Wood,
}

/// How a door or window opens; a door is never `fixed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Fixed,
    Hinged,
    Sliding,
    LiftSlide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpeningKind {
    Door,
    Window,
}

// ---------------------------------------------------------------- arch

/// The architecture: rooms, walls, openings, stairs, roofs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arch {
    /// `plan_inputs_hash` of the brief and the site the plan was built from (the
    /// `content_hash` of the whole brief before PR 3.15).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<Sha256Hex>,
    /// `rooms_inputs_hash` of the same: what the rooms were built from, without the roof
    /// (schema 1.13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rooms_from: Option<Sha256Hex>,
    pub spaces: Vec<Space>,
    pub walls: Vec<Wall>,
    pub openings: Vec<Opening>,
    pub stairs: Vec<Stair>,
    pub roofs: Vec<Roof>,
}

/// A room. The contour runs along wall axes; `net_area_m2` is by the inner faces.
/// `open_sides` are the sides without walls (a terrace, a carport).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Space {
    pub id: SpcId,
    pub level: LvlId,
    pub kind: RoomKind,
    pub name: String,
    pub contour: Vec<Xy>,
    pub net_area_m2: Real,
    pub open_sides: Vec<u32>,
    /// Of a terrace on the roof of the storey below (schema 1.19, PR 5.7): nothing is over it, so
    /// it is a roof too, one that people walk on. Its open sides have a parapet, an outside wall
    /// of concrete ([`crate::terrace`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_sky: Option<OpenSky>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// What makes a terrace a roof: its paving and where the water goes (schema 1.19).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenSky {
    pub paving: Paving,
    /// Under the screed, over the rooms of the storey below; none where there is no winter.
    #[serde(default, skip_serializing_if = "OpenSky::is_none")]
    pub insulation_mm: Mm,
    pub drains: Vec<Drain>,
}

impl OpenSky {
    fn is_none(mm: &Mm) -> bool {
        mm.0 == 0
    }
}

/// What people walk on over a roof (schema 1.19).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Paving {
    /// Tiles on supports that are screwed to height: level, and any of them can be lifted.
    Pedestals,
    /// Tiles laid in mortar over a drainage mat.
    Mortar,
    /// Decking boards on joists.
    Decking,
    /// A slab of concrete with a net.
    Concrete,
    /// Polyurethane poured over the screed.
    Polyurethane,
}

impl Paving {
    pub const ALL: [Paving; 5] = [
        Paving::Pedestals,
        Paving::Mortar,
        Paving::Decking,
        Paving::Concrete,
        Paving::Polyurethane,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Paving::Pedestals => "pedestals",
            Paving::Mortar => "mortar",
            Paving::Decking => "decking",
            Paving::Concrete => "concrete",
            Paving::Polyurethane => "polyurethane",
        }
    }
}

/// Where water leaves a terrace on a roof (schema 1.19) or a flat roof (schema 1.22).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Drain {
    pub kind: DrainKind,
    /// Its middle from above: of a gully where it is, of an opening in the parapet on the axis of
    /// that.
    pub at: Xy,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DrainKind {
    /// In the roof, with a pipe down through the house; or, of a flat roof where no winter is, down
    /// beside it, through the overhang.
    Gully,
    /// Through the parapet into a pipe outside.
    Spout,
    /// Through the parapet, higher than the others: the water goes there when leaves stop them.
    Overflow,
}

/// Kinds of rooms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoomKind {
    Living,
    Dining,
    Kitchen,
    Bedroom,
    Bathroom,
    Toilet,
    Hall,
    Corridor,
    Stair,
    Terrace,
    Carport,
    Storage,
    Utility,
    Office,
    Other,
}

impl RoomKind {
    /// A room people live in, which needs daylight.
    pub fn habitable(self) -> bool {
        matches!(
            self,
            RoomKind::Living | RoomKind::Dining | RoomKind::Bedroom | RoomKind::Office
        )
    }

    /// A room with water: bathroom, toilet, kitchen, utility.
    pub fn wet(self) -> bool {
        matches!(
            self,
            RoomKind::Bathroom | RoomKind::Toilet | RoomKind::Kitchen | RoomKind::Utility
        )
    }
}

/// A wall: its axis from `a` to `b` on its level, from the floor up `height_mm`.
/// In v1 every wall is infill of the frame, so `load_bearing` is false. A wall under a
/// slope of the roof has a slanted top: `height_mm` at the end `a`, `height_b_mm` at
/// the end `b` (schema 1.3); without it the top is level. A wall under a ridge, a hip or
/// a valley has a top that bends there: `bends` are those points from `a` to `b`, and the
/// top runs straight from one to the next (schema 1.11). A gable has one, under the ridge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wall {
    pub id: WalId,
    pub level: LvlId,
    pub a: Xy,
    pub b: Xy,
    #[serde(rename = "type")]
    pub wall_type: WtpId,
    pub height_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_b_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<Bend>,
    pub external: bool,
    pub load_bearing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// A point where the top of a wall bends: `at_mm` along the axis from the end `a`,
/// `height_mm` above the floor (schema 1.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bend {
    pub at_mm: Mm,
    pub height_mm: Mm,
}

impl Wall {
    /// The height at the end `b`.
    pub fn height_b(&self) -> Mm {
        self.height_b_mm.unwrap_or(self.height_mm)
    }

    /// The lowest point of the top: at one of the ends or where it bends.
    pub fn least_height(&self) -> Mm {
        let bends = self.bends.iter().map(|q| q.height_mm);
        bends.fold(self.height_mm.min(self.height_b()), Mm::min)
    }

    /// The lowest point of the top between `from` and `to` along the axis.
    pub fn lowest_over(&self, from: f64, to: f64) -> f64 {
        let len = self.length();
        let within = |t: f64| t.clamp(0.0, len);
        let bends = self.bends.iter().map(|q| q.at_mm.0 as f64);
        bends
            .filter(|t| from < *t && *t < to)
            .chain([within(from), within(to)])
            .map(|t| self.top_at(t))
            .fold(f64::INFINITY, f64::min)
    }

    /// The highest point of the top.
    pub fn most_height(&self) -> Mm {
        let bends = self.bends.iter().map(|q| q.height_mm);
        bends.fold(self.height_mm.max(self.height_b()), Mm::max)
    }

    /// The length of the axis, mm.
    pub fn length(&self) -> f64 {
        let (dx, dy) = (self.b.0 .0 - self.a.0 .0, self.b.1 .0 - self.a.1 .0);
        ((dx * dx + dy * dy) as f64).sqrt()
    }

    /// The top from `a` to `b`: how far along the axis and how high, at the ends and where
    /// it bends.
    pub fn top(&self) -> Vec<(f64, f64)> {
        let mut out = Vec::with_capacity(self.bends.len() + 2);
        out.push((0.0, self.height_mm.0 as f64));
        let bends = self.bends.iter();
        out.extend(bends.map(|q| (q.at_mm.0 as f64, q.height_mm.0 as f64)));
        out.push((self.length(), self.height_b().0 as f64));
        out
    }

    /// The height of the top `t` mm from the end `a`; beyond an end as the top goes there.
    pub fn top_at(&self, t: f64) -> f64 {
        on_line(&self.top(), t)
    }
}

/// The height at `t` of the broken line `line`, points in order; beyond its ends the first
/// and the last stretch go on.
pub(crate) fn on_line(line: &[(f64, f64)], t: f64) -> f64 {
    let last = line.len().saturating_sub(1);
    let next = line.iter().position(|q| t <= q.0).unwrap_or(last);
    let i = next.clamp(1, last.max(1));
    let (Some(a), Some(b)) = (line.get(i - 1), line.get(i)) else {
        return line.first().map_or(0.0, |q| q.1);
    };
    if a.0 == b.0 {
        return a.1;
    }
    a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)
}

/// A door or window in a wall: `offset_mm` from the wall's end `a` along its axis to
/// the near jamb; sill and head from the floor. `swing` says how the leaf of a hinged
/// door opens (schema 1.3); other openings ignore it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    pub id: OpnId,
    pub host: WalId,
    pub kind: OpeningKind,
    pub offset_mm: Mm,
    pub width_mm: Mm,
    pub sill_mm: Mm,
    pub head_mm: Mm,
    #[serde(rename = "type")]
    pub opening_type: OtpId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swing: Option<Swing>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl Opening {
    /// How the leaf swings: the opening's own, else to the left of the wall with the
    /// hinges at the jamb nearer `a`.
    pub fn swing_or_default(&self) -> Swing {
        self.swing.unwrap_or(Swing {
            side: SwingSide::Left,
            hinge: Jamb::A,
        })
    }
}

/// How the leaf of a hinged door opens: `side` is the side of the wall, looking from its
/// end `a` to `b`, the leaf swings into; `hinge` the jamb the hinges are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Swing {
    pub side: SwingSide,
    pub hinge: Jamb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SwingSide {
    Left,
    Right,
}

/// A jamb of an opening: the one nearer the wall's end `a` or the one nearer `b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Jamb {
    A,
    B,
}

/// A stair between two levels inside a rectangle. The riser height is not stored: it
/// is the storey height divided by `risers`. `start` is the side of `rect` at the first
/// riser and `hand` the side of the first flight as one faces up it (schema 1.3);
/// without them the stair starts at the lower side of the long axis, first flight on
/// the right.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Stair {
    pub id: StrId,
    pub from: LvlId,
    pub to: LvlId,
    pub kind: StairKind,
    pub rect: Rect,
    pub risers: u32,
    pub tread_mm: Mm,
    pub width_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<StairStart>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hand: Option<StairHand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl Stair {
    /// Where the first riser is: the stair's own side, else the lower side of the long
    /// axis of `rect`.
    pub fn start_or_default(&self) -> StairStart {
        self.start.unwrap_or({
            let (w, d) = (
                self.rect.max.0 .0 - self.rect.min.0 .0,
                self.rect.max.1 .0 - self.rect.min.1 .0,
            );
            if w >= d {
                StairStart::XMin
            } else {
                StairStart::YMin
            }
        })
    }

    pub fn hand_or_default(&self) -> StairHand {
        self.hand.unwrap_or(StairHand::Right)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StairKind {
    Straight,
    UShape,
}

/// A side of the rectangle of a stair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StairStart {
    XMin,
    XMax,
    YMin,
    YMax,
}

/// The side of the first flight as one faces up it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StairHand {
    Left,
    Right,
}

/// An axis-aligned rectangle by its lower-left and upper-right corners.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub min: Xy,
    pub max: Xy,
}

/// A roof: shape and load only; the planes of its slopes with their corners (the
/// underside), and the thickness of the roof above them (schema 1.3; without it 250 mm,
/// a pitched roof on rafters). `overhang_mm` is how far the eaves reach beyond the axes of
/// the outside walls; beyond a gable the planes may reach less far. `slope_deg` is the slope
/// of the middle, down to the eaves unless `edge` says otherwise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Roof {
    pub id: RofId,
    pub kind: RoofKind,
    pub slope_deg: Deg,
    /// The other slope along its eaves (schema 1.13).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<RoofEdge>,
    pub overhang_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<Mm>,
    pub planes: Vec<RoofPlane>,
    /// Where the water of a flat roof goes (schema 1.22): the screed on it falls to these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drains: Vec<Drain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// The slope along the eaves of a roof whose slopes change on their way down (schema 1.13):
/// every slope has a lower plane of this one, up to a line `depth_mm` inside the axis of the
/// outside wall under it, and from there on the one of the roof.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoofEdge {
    pub slope_deg: Deg,
    pub depth_mm: Mm,
}

/// The thickness of a roof without one of its own.
pub const ROOF_THICKNESS_MM: i64 = 250;

impl Roof {
    pub fn thickness_or_default(&self) -> Mm {
        self.thickness_mm.unwrap_or(Mm(ROOF_THICKNESS_MM))
    }

    /// The gentler of its two slopes, or the only one: what lies on it has to hold there.
    pub fn gentlest(&self) -> Deg {
        let edge = self.edge.map_or(self.slope_deg, |e| e.slope_deg);
        Deg(edge.0.min(self.slope_deg.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoofKind {
    Gable,
    Hip,
    Shed,
    Flat,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoofPlane {
    pub points: Vec<Xyz>,
}

// ---------------------------------------------------------------- struct

/// The frame and the foundation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructBlock {
    /// `content_hash` of the blocks the frame was derived from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived_from: Option<StructDerivedFrom>,
    /// Which foundation was chosen and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foundation_choice: Option<FoundationChoice>,
    pub columns: Vec<Column>,
    pub beams: Vec<Beam>,
    pub slabs: Vec<Slab>,
    pub footings: Vec<Footing>,
    pub piles: Vec<Pile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StructDerivedFrom {
    pub arch: Sha256Hex,
    pub grid: Sha256Hex,
    pub levels: Sha256Hex,
    pub geology: Sha256Hex,
    /// The snow and the ground level of the site ([`crate::site_loads_hash`], schema 1.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<Sha256Hex>,
}

/// The kind of foundation: a raft on piles or separate pile caps with grade beams.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FoundationKind {
    Raft,
    PileCaps,
}

/// The rule (1 to 5) that chose the foundation and the reason in plain words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoundationChoice {
    pub kind: FoundationKind,
    pub rule: u8,
    pub reason: String,
}

/// A column at a grid node, from `bottom_z_mm` to `top_z_mm`; turned 0 or 90 degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub id: ColId,
    pub node: Node,
    pub bottom_z_mm: Mm,
    pub top_z_mm: Mm,
    pub section: SecId,
    pub material: MatId,
    pub rotation_deg: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// A beam between two grid nodes: a floor beam at the floor of `level`, a roof beam at
/// the top of `level` or, under a pitched roof, higher (`top_z_mm`); a floor beam under a
/// slab that lies lower than its storey is lower too. An end without a column lies on another
/// beam.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Beam {
    pub id: BemId,
    pub a: Node,
    pub b: Node,
    pub level: LvlId,
    pub kind: BeamKind,
    /// The top of a roof beam on columns that rise above the storey (schema 1.8, PR 4.2), and of a
    /// floor beam under a slab that lies lower (schema 1.19, PR 5.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_z_mm: Option<Mm>,
    pub section: SecId,
    pub material: MatId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl Beam {
    /// The top of the beam, a beam of the storey `level`.
    pub fn top(&self, level: &Level) -> Mm {
        match (self.kind, self.top_z_mm) {
            (_, Some(top)) => top,
            (BeamKind::Floor, None) => level.elevation_mm,
            (_, None) => Mm(level.elevation_mm.0 + level.height_mm.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BeamKind {
    Floor,
    Roof,
    Lintel,
}

/// What a slab is of its storey (schema 1.8, PR 4.2).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, PartialOrd, Ord,
)]
#[serde(rename_all = "snake_case")]
pub enum SlabKind {
    #[default]
    Floor,
    Roof,
}

impl SlabKind {
    fn is_floor(&self) -> bool {
        *self == SlabKind::Floor
    }
}

/// A slab of `level`: a floor, its top at the floor level or, under a terrace on a roof,
/// `drop_mm` lower, or the slab of a flat roof, its top at the top of the storey; holes for
/// stairs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Slab {
    pub id: SlbId,
    pub level: LvlId,
    #[serde(default, skip_serializing_if = "SlabKind::is_floor")]
    pub kind: SlabKind,
    pub contour: Vec<Xy>,
    pub thickness_mm: Mm,
    /// How much lower than its storey its top is, for what lies on it: the insulation and the
    /// falls of a terrace on a roof (schema 1.19, PR 5.7).
    #[serde(default, skip_serializing_if = "Slab::is_level")]
    pub drop_mm: Mm,
    pub span_type: SpanType,
    pub holes: Vec<StrId>,
    pub material: MatId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

impl Slab {
    /// The top of the slab, a slab of the storey `level`.
    pub fn top(&self, level: &Level) -> Mm {
        let of = match self.kind {
            SlabKind::Floor => level.elevation_mm.0,
            SlabKind::Roof => level.elevation_mm.0 + level.height_mm.0,
        };
        Mm(of - self.drop_mm.0)
    }

    fn is_level(drop: &Mm) -> bool {
        drop.0 == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SpanType {
    OneWay,
    TwoWay,
}

/// A raft on piles, a pile cap or a grade beam. A raft and a pile cap have a contour,
/// a thickness and piles; a grade beam has two grid nodes and a section. Every kind
/// has its top level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Footing {
    pub id: FtgId,
    pub kind: FootingKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contour: Option<Vec<Xy>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a: Option<Node>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<Node>,
    pub top_z_mm: Mm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<Mm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<SecId>,
    /// Of a grade beam: what it is wider by under a facing of bricks (schema 1.18, PR 4.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flank: Option<Flank>,
    pub piles: Vec<PilId>,
    pub material: MatId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// The part of a grade beam beside its own section that a facing stands on: the beam is wider
/// there, on the side the outside is on, and as deep as it is. It has bars of its own and carries
/// the wall of bricks by itself from one cap to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Flank {
    /// On which side of the beam it is, going from `a` to `b`.
    pub side: FlankSide,
    /// From the axis of the beam to its outside face.
    pub out_mm: Mm,
    /// Where it begins and ends along the axis, from `a`: beyond the beam at a corner of the
    /// house that sticks out.
    pub from_mm: Mm,
    pub to_mm: Mm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FlankSide {
    Left,
    Right,
}

impl FlankSide {
    /// Which way it is across a line along X or along Y from its lower end: towards the larger
    /// coordinate, 1, or the smaller, -1.
    pub fn sign(self, along_x: bool) -> i64 {
        match (self, along_x) {
            (FlankSide::Left, true) | (FlankSide::Right, false) => 1,
            (FlankSide::Right, true) | (FlankSide::Left, false) => -1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FootingKind {
    Raft,
    PileCap,
    GradeBeam,
}

/// A driven pile: head point, length, section, its cap, its column (`null` for a pile
/// under a wall), the borehole it was designed by and the spring stiffnesses of its head.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pile {
    pub id: PilId,
    pub x_mm: Mm,
    pub y_mm: Mm,
    pub head_z_mm: Mm,
    pub length_mm: Mm,
    pub section: SecId,
    pub material: MatId,
    pub cap: FtgId,
    pub column: Option<ColId>,
    pub borehole: BhId,
    pub install_design: PileInstall,
    /// What it may carry, kN: the least of its limits with their margins, against the sum
    /// of the loads without factors (schema 1.9). None where nobody has reckoned it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_kn: Option<Real>,
    pub k_v_kn_per_mm: Fact<Real>,
    pub k_h_kn_per_mm: Fact<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

// ---------------------------------------------------------------- loads, settings

/// The loads the house is analysed under, by cases (`loads.build`, schema 1.9, PR 4.3):
/// what lies on each part of the frame and how much, not forces at nodes - the solver
/// makes those.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Loads {
    /// `content_hash` of the blocks and the norm package the loads were built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_from: Option<LoadsBuiltFrom>,
    /// The mass of the house itself, without people, furniture and snow, tonnes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub house_t: Option<Real>,
    /// The same were its walls built of each of these.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub house_t_if: BTreeMap<Masonry, Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heaviest: Option<Heaviest>,
    /// What each column brings to the foundation, all cases together, tonnes: the same
    /// levers, no factors.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub at_foot: BTreeMap<ColId, Real>,
    pub cases: Vec<LoadCase>,
}

/// The column the most comes to and the pile nearest to what it may carry, all cases
/// together, tonnes: reckoned by the levers from slab to beam to column, before any
/// analysis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Heaviest {
    pub column: ColId,
    pub column_t: Real,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pile: Option<PilId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pile_t: Option<Real>,
    /// What that pile may carry (`allow_kn` of the pile).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pile_allow_t: Option<Real>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoadsBuiltFrom {
    #[serde(rename = "struct")]
    pub structure: Sha256Hex,
    pub arch: Sha256Hex,
    /// The library but for the heat and the air it lets through ([`crate::lib_loads_hash`]).
    pub lib: Sha256Hex,
    /// The snow and the ground level of the site ([`crate::site_loads_hash`]).
    pub site: Sha256Hex,
    pub norms: Sha256Hex,
}

/// Loads that act together. The forces of a case are found once; a combination adds the
/// cases up with its factors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoadCase {
    pub id: LcId,
    /// In the language of the project.
    pub name: String,
    pub nature: LoadNature,
    /// The factor that makes a design load of a characteristic one.
    pub gamma_f: Real,
    /// The part of the loads that acts long; 1 for a permanent case.
    pub long_share: Real,
    /// The case it stands in place of, never beside it: the same snow, lying otherwise. Two
    /// cases in place of one are not there together either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<LcId>,
    /// Where the factor comes from: the document and its clause.
    pub source: String,
    /// What the loads are made with, each number with where it comes from.
    pub values: Vec<LoadValue>,
    pub loads: Vec<Load>,
    /// All loads of the case, downwards.
    pub total_kn: Real,
    /// The same as a mass, tonnes.
    pub total_t: Real,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// The cases by their places in the list: each that may be there beside all the others, with
/// those that stand in its place.
pub fn one_of(cases: &[LoadCase]) -> Vec<Vec<usize>> {
    let place = |id: &LcId| cases.iter().position(|c| &c.id == id);
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (i, c) in cases.iter().enumerate() {
        let instead = c.instead_of.as_ref().and_then(place);
        let had = out.iter_mut().find(|g| instead.is_some_and(|j| g[0] == j));
        match had {
            Some(g) => g.push(i),
            None => out.push(vec![i]),
        }
    }
    out
}

/// How long the loads of a case act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoadNature {
    /// All the time: the weight.
    Permanent,
    /// For a short time, with a part that acts long (`long_share`).
    Short,
}

/// What a load is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LoadWhat {
    /// The concrete of the frame.
    Frame,
    /// The covering of a floor with what it lies on.
    Floor,
    Ceiling,
    /// A wall with its doors and windows.
    Wall,
    /// The flights and landings of a stair.
    Stair,
    /// The soil on a pile cap.
    Soil,
    /// The covering of a roof, its insulation, rafters and ceiling.
    Roof,
    /// People and furniture.
    People,
    /// Those who mend the roof.
    Repair,
    Snow,
    /// Rain that stands on a terrace whose drains are stopped (schema 1.19, PR 5.7).
    Water,
    /// A heavy thing of the user (`design_settings.things`, schema 1.10).
    Thing,
}

/// One number the loads of a case are made with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoadValue {
    pub what: LoadWhat,
    /// What it is of: kinds of rooms, or an element by its id (a type of wall, a roof, a
    /// material).
    pub of: Vec<String>,
    /// kPa, or kN/m3 of a volume.
    pub value: Real,
    pub per: LoadPer,
    /// What it is made of, in the language of the project.
    pub text: String,
    /// The document and its clause, or the file of the program.
    pub source: String,
}

/// What a number of a load is counted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoadPer {
    /// A square metre of the plan.
    Plan,
    /// A square metre of the slope of a roof.
    Slope,
    /// A square metre of the face of a wall.
    Face,
    /// A cubic metre.
    Volume,
}

/// One load, downwards, on one element of the frame: `on` is a slab, a beam, a column or a
/// footing, `from` the element of the plan it comes from (a room, a wall, a stair, a roof).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Load {
    /// On a part of a slab, a raft or a cap: kPa of the plan.
    Area {
        on: String,
        what: LoadWhat,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        kpa: Real,
        contour: Vec<Xy>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        holes: Vec<Vec<Xy>>,
    },
    /// From `a` to `b` along a beam or across a slab: kN/m at the two ends, a straight
    /// line between.
    Line {
        on: String,
        what: LoadWhat,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        a: Xy,
        b: Xy,
        kn_m: [Real; 2],
    },
    /// Up a column between two heights: kN/m.
    Height {
        on: String,
        what: LoadWhat,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        z_mm: [Mm; 2],
        kn_m: Real,
    },
    /// At a point: kN.
    Point {
        on: String,
        what: LoadWhat,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        at: Xy,
        kn: Real,
    },
}

impl Load {
    /// The element of the frame that takes it.
    pub fn on(&self) -> &str {
        match self {
            Load::Area { on, .. }
            | Load::Line { on, .. }
            | Load::Height { on, .. }
            | Load::Point { on, .. } => on,
        }
    }

    pub fn what(&self) -> LoadWhat {
        match self {
            Load::Area { what, .. }
            | Load::Line { what, .. }
            | Load::Height { what, .. }
            | Load::Point { what, .. } => *what,
        }
    }

    /// The element of the plan it comes from.
    pub fn from(&self) -> Option<&str> {
        match self {
            Load::Area { from, .. }
            | Load::Line { from, .. }
            | Load::Height { from, .. }
            | Load::Point { from, .. } => from.as_deref(),
        }
    }

    /// All of it, kN.
    pub fn kn(&self) -> f64 {
        match self {
            Load::Area {
                kpa,
                contour,
                holes,
                ..
            } => {
                let area = |c: &Vec<Xy>| crate::units::poly(c).area();
                let mm2 = area(contour) - holes.iter().map(area).sum::<i128>();
                kpa.0 * mm2 as f64 * 1e-6
            }
            Load::Line { a, b, kn_m, .. } => {
                let (dx, dy) = ((b.0 .0 - a.0 .0) as f64, (b.1 .0 - a.1 .0) as f64);
                (kn_m[0].0 + kn_m[1].0) / 2.0 * (dx * dx + dy * dy).sqrt() / 1000.0
            }
            Load::Height { z_mm, kn_m, .. } => kn_m.0 * (z_mm[1].0 - z_mm[0].0) as f64 / 1000.0,
            Load::Point { kn, .. } => kn.0,
        }
    }

    /// Where the middle of it is on the plan, mm. `None` for one along a column: it is on the
    /// axis of its column.
    pub fn middle(&self) -> Option<[f64; 2]> {
        match self {
            Load::Area { contour, holes, .. } => {
                // Triangles from the first point, those of the holes taken away.
                let mut sum = [0.0; 3];
                let rings = std::iter::once((contour, 1.0)).chain(holes.iter().map(|h| (h, -1.0)));
                for (ring, sign) in rings {
                    let at = |i: usize| {
                        let q: &Xy = &ring[i % ring.len()];
                        [q.0 .0 as f64, q.1 .0 as f64]
                    };
                    let mut own = [0.0; 3];
                    for i in 0..ring.len() {
                        let (a, b) = (at(i), at(i + 1));
                        let twice = a[0] * b[1] - b[0] * a[1];
                        own[0] += twice / 2.0;
                        own[1] += twice * (a[0] + b[0]) / 6.0;
                        own[2] += twice * (a[1] + b[1]) / 6.0;
                    }
                    // Either way round.
                    let sign = if own[0] < 0.0 { -sign } else { sign };
                    sum.iter_mut().zip(own).for_each(|(s, v)| *s += sign * v);
                }
                (sum[0] != 0.0).then(|| [sum[1] / sum[0], sum[2] / sum[0]])
            }
            Load::Line { a, b, kn_m, .. } => {
                let (q0, q1) = (kn_m[0].0, kn_m[1].0);
                let far = if q0 + q1 == 0.0 {
                    0.5
                } else {
                    (q0 + 2.0 * q1) / (3.0 * (q0 + q1))
                };
                let along = |a: Mm, b: Mm| a.0 as f64 + (b.0 - a.0) as f64 * far;
                Some([along(a.0, b.0), along(a.1, b.1)])
            }
            Load::Point { at, .. } => Some([at.0 .0 as f64, at.1 .0 as f64]),
            Load::Height { .. } => None,
        }
    }
}

/// What the walls of the house are built of: their weight is a third of the load on the
/// foundation.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Masonry {
    /// Blocks of aerated concrete.
    Aac,
    /// Hollow blocks of concrete or clay.
    HollowBlock,
    /// Solid brick.
    Brick,
    /// Precast panels of reinforced concrete (schema 1.18, PR 4.9).
    RcPanel,
}

impl Masonry {
    pub const ALL: [Masonry; 4] = [
        Masonry::Aac,
        Masonry::HollowBlock,
        Masonry::Brick,
        Masonry::RcPanel,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Masonry::Aac => "aac",
            Masonry::HollowBlock => "hollow_block",
            Masonry::Brick => "brick",
            Masonry::RcPanel => "rc_panel",
        }
    }
}

/// What a heavy thing is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ThingKind {
    /// A tank of water, for the house or its heating.
    WaterTank,
    HotTub,
    /// A pool in the house or on its roof, with its bowl. One in the garden is not of the
    /// house.
    Pool,
    Aquarium,
    Piano,
    GrandPiano,
    BilliardTable,
    Safe,
    /// A stove or a fireplace of brick with its chimney.
    Stove,
    /// Solar panels over a whole roof.
    SolarPanels,
    /// Soil and plants over a whole flat roof.
    GreenRoof,
    /// Anything else, by its name.
    Other,
}

impl ThingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ThingKind::WaterTank => "water_tank",
            ThingKind::HotTub => "hot_tub",
            ThingKind::Pool => "pool",
            ThingKind::Aquarium => "aquarium",
            ThingKind::Piano => "piano",
            ThingKind::GrandPiano => "grand_piano",
            ThingKind::BilliardTable => "billiard_table",
            ThingKind::Safe => "safe",
            ThingKind::Stove => "stove",
            ThingKind::SolarPanels => "solar_panels",
            ThingKind::GreenRoof => "green_roof",
            ThingKind::Other => "other",
        }
    }

    /// It lies over a whole roof and has no place of its own.
    pub fn over_roof(self) -> bool {
        matches!(self, ThingKind::SolarPanels | ThingKind::GreenRoof)
    }
}

/// A heavy thing the user brings into the house, which nobody but the user can know of
/// (schema 1.10, PR 4.8). Its load goes with those that stand there for good.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Thing {
    pub id: ThgId,
    pub kind: ThingKind,
    /// What the user calls it, where `kind` does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// All of it as it stands there, a tank full of water; none of what lies over a whole
    /// roof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_kg: Option<Real>,
    /// Of what lies over a whole roof, by the square metre of its slope, when the user has
    /// said it; else as such things weigh on a roof of that kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kg_m2: Option<Real>,
    /// Its two sides on the floor and its height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[Mm; 3]>,
    /// It stands on the roof and not in a room.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_roof: bool,
    /// The room it stands in; of one on the roof the room under it. A room of the program of
    /// the brief keeps its id in every plan, so a thing may have its room before the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<SpcId>,
    /// Its middle, where the user has said it; else the middle of the room
    /// ([`crate::things`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Xy>,
    pub source: Source,
}

/// The size of a part of the frame, or of all the parts of a kind, that a person has fixed
/// (schema 1.17, PR 5.3). A number goes before a word: `columns` of 300 by 300 mm and `col-4` of
/// 300 by 500 live side by side, and the word holds for the columns of the next plan as well.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FixedSize {
    /// The number of a part (`col-4`, `bem-7`, `slb-2`, `ftg-1`) or a word ([`SizeWord`]).
    pub of: String,
    /// How thick: of a floor, of pile caps, of a raft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<Mm>,
    /// Of a column its side along X, of a beam its width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b_mm: Option<Mm>,
    /// Of a column its side along Y, of a beam its depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h_mm: Option<Mm>,
    pub source: Source,
}

/// All the parts of a kind.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SizeWord {
    Columns,
    /// Of the floors and of the roof.
    Beams,
    /// The floors and the flat roofs.
    Slabs,
    GradeBeams,
    Caps,
    Raft,
}

/// What a fixed size is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SizeOf<'a> {
    Word(SizeWord),
    /// The number of a part and its letters: `("col-4", "col")`.
    Part(&'a str, &'a str),
}

impl SizeOf<'_> {
    /// None of a word nobody knows and of a part that has no size of its own.
    pub fn parse(of: &str) -> Option<SizeOf<'_>> {
        let word = |w: &str| serde_json::from_value(serde_json::Value::from(w)).ok();
        if let Some(w) = word(of) {
            return Some(SizeOf::Word(w));
        }
        let (letters, _) = crate::split_id(of)?;
        ["col", "bem", "slb", "ftg"]
            .contains(&letters)
            .then_some(SizeOf::Part(of, letters))
    }
}

impl FixedSize {
    /// Its two sides, or how thick it is.
    pub fn sides(&self) -> Option<[i64; 2]> {
        Some([self.b_mm?.0, self.h_mm?.0])
    }
}

/// The concrete of the frame as a person has chosen it: as it is sold and as the norms call it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FixedConcrete {
    pub grade: String,
    pub class: String,
    pub source: Source,
}

/// Settings of the design and manual choices of the user.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DesignSettings {
    /// The foundation the user asked for; it overrides the automatic choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foundation: Option<FoundationKind>,
    /// The country whose materials and piles the house is built of, two lower case
    /// letters of ISO 3166 (schema 1.8, PR 4.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// What the walls are built of, when the user has said it (schema 1.9, PR 4.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walls: Option<Masonry>,
    /// What the user has said of their layers: the panels, the insulation, the facing (schema
    /// 1.18, PR 4.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_layers: Option<WallsSaid>,
    /// The heavy things of the user (schema 1.10, PR 4.8): an empty list when they have said
    /// that there are none, left out while nobody has asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub things: Option<Vec<Thing>>,
    /// What the user has said of the rafters of the roof (schema 1.14, PR 5.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rafters: Option<RafterWish>,
    /// The sizes a person has fixed (schema 1.17, PR 5.3): the program chooses the others round
    /// them and changes none of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<FixedSize>,
    /// The concrete of the frame a person has chosen (schema 1.17).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concrete: Option<FixedConcrete>,
}

/// What the user has said of the rafters of the roof; what is left out the program takes by
/// the country.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RafterWish {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<RafterKind>,
    /// From one rafter to the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_mm: Option<Mm>,
    /// The pressure of the wind the place reckons with, 10 m above open ground.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind_kpa: Option<Real>,
}

impl DesignSettings {
    /// The heavy things, if any.
    pub fn things(&self) -> &[Thing] {
        self.things.as_deref().unwrap_or_default()
    }
}

// ---------------------------------------------------------------- construction

/// How far from an axis a side still belongs to it, mm.
const NEAR_AXIS_MM: i64 = 500;

/// `1` or `1–3`.
fn labels(from: &str, to: &str) -> String {
    if from == to {
        from.to_string()
    } else {
        format!("{from}\u{2013}{to}")
    }
}

impl Project {
    /// A node of the grid by the labels of its axes: `2/B`.
    pub fn axes_at(&self, n: &Node) -> String {
        self.axes_from(n, n)
    }

    /// A line between two nodes by the labels of the axes: `1–3/B` (PR 4.5).
    pub fn axes_from(&self, a: &Node, b: &Node) -> String {
        let axis = |id: &GrdId| self.grid.iter().find(|g| &g.id == id);
        let label = |id: &GrdId| axis(id).map_or(id.to_string(), |g| g.label.clone());
        let at = |id: &GrdId| axis(id).map_or(0, |g| g.pos_mm.0);
        let span = |a: &GrdId, b: &GrdId| {
            let (lo, hi) = if at(a) <= at(b) { (a, b) } else { (b, a) };
            labels(&label(lo), &label(hi))
        };
        format!("{}/{}", span(&a.x, &b.x), span(&a.y, &b.y))
    }

    /// A rectangle of the plan by the labels of the axes: `1–3/A–C` (PR 4.5). A side belongs
    /// to the axis nearest to it within [`NEAR_AXIS_MM`], or else to the next one outward.
    /// `None` without axes in one of the ways.
    pub fn axes_over(&self, lo: [i64; 2], hi: [i64; 2]) -> Option<String> {
        let span = |dir: GridDir, lo: i64, hi: i64| -> Option<String> {
            let mut axes: Vec<&GridAxis> = self.grid.iter().filter(|g| g.dir == dir).collect();
            axes.sort_by_key(|g| g.pos_mm.0);
            let near = |v: i64| {
                let by = axes
                    .iter()
                    .filter(|g| (g.pos_mm.0 - v).abs() <= NEAR_AXIS_MM);
                by.min_by_key(|g| (g.pos_mm.0 - v).abs())
            };
            let before = axes.iter().rfind(|g| g.pos_mm.0 < lo);
            let after = axes.iter().find(|g| g.pos_mm.0 > hi);
            let from = near(lo).or(before).or(axes.first())?;
            let to = near(hi).or(after).or(axes.last())?;
            Some(labels(&from.label, &to.label))
        };
        let (x, y) = (
            span(GridDir::X, lo[0], hi[0])?,
            span(GridDir::Y, lo[1], hi[1])?,
        );
        Some(format!("{x}/{y}"))
    }

    /// A new project with empty blocks.
    pub fn new(uuid: Uuid, title: Title, now: Timestamp) -> Project {
        Project {
            meta: Meta {
                uuid,
                title,
                schema_version: SchemaVersion::parse(SCHEMA_VERSION).expect("valid version"),
                created_at: now.clone(),
                updated_at: now,
                engine_version: env!("CARGO_PKG_VERSION").to_string(),
                solver_version: None,
                norm_package: DEFAULT_NORM_PACKAGE.to_string(),
                next_id: BTreeMap::new(),
                rationale: None,
                sketch: None,
            },
            site: Site::default(),
            geology: Geology::default(),
            hazards: Hazards::default(),
            brief: Brief::default(),
            levels: Vec::new(),
            grid: Vec::new(),
            lib: Lib::default(),
            arch: Arch::default(),
            structure: StructBlock::default(),
            loads: Loads::default(),
            design_settings: DesignSettings::default(),
            mep: Mep::default(),
        }
    }

    /// Calls `f` on the `origin` of every element, in the order of the file.
    pub fn for_each_origin_mut(&mut self, mut f: impl FnMut(&mut Option<Origin>)) {
        macro_rules! each {
            ($($v:expr),* $(,)?) => { $( for e in $v.iter_mut() { f(&mut e.origin); } )* };
        }
        each!(
            self.geology.boreholes,
            self.levels,
            self.grid,
            self.lib.materials,
            self.lib.sections,
            self.lib.wall_types,
            self.lib.opening_types,
            self.arch.spaces,
            self.arch.walls,
            self.arch.openings,
            self.arch.stairs,
            self.arch.roofs,
            self.structure.columns,
            self.structure.beams,
            self.structure.slabs,
            self.structure.footings,
            self.structure.piles,
            self.loads.cases,
            self.mep.equipment,
            self.mep.nets,
            self.mep.segments,
            self.mep.fittings,
            self.mep.fixtures,
            self.mep.openings,
        );
    }

    /// The number of elements (everything with an id of its own).
    pub fn element_count(&self) -> usize {
        let (l, a, s) = (&self.lib, &self.arch, &self.structure);
        self.geology.boreholes.len()
            + self.levels.len()
            + self.grid.len()
            + l.materials.len()
            + l.sections.len()
            + l.wall_types.len()
            + l.opening_types.len()
            + a.spaces.len()
            + a.walls.len()
            + a.openings.len()
            + a.stairs.len()
            + a.roofs.len()
            + s.columns.len()
            + s.beams.len()
            + s.slabs.len()
            + s.footings.len()
            + s.piles.len()
            + self.loads.cases.len()
            + self.design_settings.things().len()
            + self.mep.element_count()
    }

    /// Sorts every element array and every list of ids by id: the canonical order.
    pub fn normalize(&mut self) {
        self.levels.sort_by(|a, b| a.id.cmp(&b.id));
        self.grid.sort_by(|a, b| a.id.cmp(&b.id));
        self.geology.boreholes.sort_by(|a, b| a.id.cmp(&b.id));
        self.brief.program.sort_by(|a, b| a.id.cmp(&b.id));
        self.brief.assumptions.sort_by(|a, b| a.id.cmp(&b.id));
        self.brief.open_questions.sort_by(|a, b| a.id.cmp(&b.id));
        let lib = &mut self.lib;
        lib.materials.sort_by(|a, b| a.id.cmp(&b.id));
        lib.sections.sort_by(|a, b| a.id.cmp(&b.id));
        lib.wall_types.sort_by(|a, b| a.id.cmp(&b.id));
        lib.opening_types.sort_by(|a, b| a.id.cmp(&b.id));
        let arch = &mut self.arch;
        arch.spaces.sort_by(|a, b| a.id.cmp(&b.id));
        arch.walls.sort_by(|a, b| a.id.cmp(&b.id));
        arch.openings.sort_by(|a, b| a.id.cmp(&b.id));
        arch.stairs.sort_by(|a, b| a.id.cmp(&b.id));
        arch.roofs.sort_by(|a, b| a.id.cmp(&b.id));
        let st = &mut self.structure;
        st.columns.sort_by(|a, b| a.id.cmp(&b.id));
        st.beams.sort_by(|a, b| a.id.cmp(&b.id));
        st.slabs.sort_by(|a, b| a.id.cmp(&b.id));
        for s in &mut st.slabs {
            s.holes.sort();
        }
        st.footings.sort_by(|a, b| a.id.cmp(&b.id));
        for f in &mut st.footings {
            f.piles.sort();
        }
        st.piles.sort_by(|a, b| a.id.cmp(&b.id));
        self.loads.cases.sort_by(|a, b| a.id.cmp(&b.id));
        if let Some(things) = &mut self.design_settings.things {
            things.sort_by(|a, b| a.id.cmp(&b.id));
        }
        self.mep.normalize();
    }

    /// Gives a number to every type of door and window that has none yet: whatever makes a plan or
    /// changes one ends with it. In a plan from before there were numbers the drawings count the same
    /// way.
    pub fn number_openings(&mut self) {
        let mut all: Vec<&mut OpeningType> = self.lib.opening_types.iter_mut().collect();
        all.sort_by(|a, b| crate::ids::cmp_ids(a.id.as_str(), b.id.as_str()));
        for t in all {
            let counter = match t.kind {
                OpeningKind::Door => crate::ids::MARK_COUNTERS[0],
                OpeningKind::Window => crate::ids::MARK_COUNTERS[1],
            };
            let next = self.meta.next_id.entry(counter.to_string()).or_insert(1);
            let mark = *t.mark.get_or_insert(*next);
            *next = (*next).max(mark + 1);
        }
        let now = SchemaVersion::parse(SCHEMA_VERSION).expect("valid version");
        if self.meta.schema_version.numbers() < now.numbers() {
            self.meta.schema_version = now;
        }
    }
}
