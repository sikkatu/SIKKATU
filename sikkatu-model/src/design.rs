// SPDX-License-Identifier: AGPL-3.0-or-later
//! What `design.run` chooses for a house (PR 5.2), in the directory of its run,
//! `runs/design-<hash>/design.json`: the bars of its columns, beams and slabs, how much of
//! their strength is used and by what, and what becomes of each part when the bars are placed
//! with a mistake.
//!
//! Beams that go on in one line are one entry, as they are built: their bars go over the
//! columns from one span into the next. So are the slabs that are poured at once: two nets go
//! through all of them.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::{CmbId, ColId, Sha256Hex, StrId};
use crate::units::{Real, Xy};

/// The name of the file in the directory of a run.
pub const DESIGN: &str = "design.json";
/// What the name of a run of the design begins with.
pub const DESIGN_PREFIX: &str = "design-";
/// The value of `format`, and the version of the file.
pub const DESIGN_FORMAT: &str = "sikkatu-design";
pub const DESIGN_VERSION: u32 = 1;
/// The version of the choice itself: raised when the program begins to choose other bars for
/// the same forces.
pub const CHOOSER: u32 = 2;

/// `design.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Design {
    /// Always `sikkatu-design`.
    pub format: String,
    pub version: u32,
    pub chooser: u32,
    /// The run of the analysis the forces are from, and the house it was made for.
    pub analysis: String,
    pub scheme_hash: Sha256Hex,
    /// Of the numbers the bars are chosen by: those of the norm package, our own and what is
    /// sold in the country.
    pub rules_hash: Sha256Hex,
    pub steel: Steel,
    pub summary: DesignSummary,
    pub columns: Vec<ColumnBars>,
    pub lines: Vec<LineBars>,
    /// The floors, the flat roofs and the rafts, from the lowest up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plates: Vec<PlateBars>,
    /// The flights of the stairs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flights: Vec<FlightBars>,
    /// The floor on the ground, where there is no raft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<GroundBars>,
}

/// The steel of the house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Steel {
    /// Of the bars that carry: the grade in the shops and the class it is reckoned by.
    pub grade: String,
    pub class: String,
    /// Their diameters, the thinner first.
    pub diameters_mm: Vec<i64>,
    /// Of the stirrups.
    pub ties: TieSteel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TieSteel {
    pub grade: String,
    pub class: String,
    pub d_mm: i64,
    /// With ribs, or smooth.
    pub ribbed: bool,
    /// What it carries across a beam, MPa.
    pub mpa: Real,
}

/// The few numbers to say first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DesignSummary {
    /// The steel of the columns, of the beams and of the slabs with the stairs, kg, with laps
    /// and hooks.
    pub kg: Real,
    pub columns_kg: Real,
    pub beams_kg: Real,
    #[serde(default)]
    pub slabs_kg: Real,
    /// What it takes one man to tie it, hours.
    pub hours: Real,
    pub by_diameter: Vec<SteelSum>,
    /// How many columns have the same bars.
    pub columns: Vec<ColumnKind>,
    /// How many pairs of steps the stirrups of the beams have.
    pub steps: Vec<StepKind>,
    /// The nets of the slabs: one kind, or one for the raft and one for the rest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nets: Vec<NetKind>,
    /// The part whose strength is used the most.
    pub most_used: Option<MostUsed>,
    /// The mistake that leaves the least of a part, of all the mistakes and all the parts.
    pub forgives: Option<Watch>,
    /// Where a mistake on the site brings a part down, the worst first: empty in a house that
    /// forgives every one of them.
    pub watch: Vec<Watch>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SteelSum {
    pub d_mm: i64,
    /// Bent into stirrups.
    pub ties: bool,
    pub m: Real,
    pub kg: Real,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnKind {
    pub columns: u64,
    /// The bars of one.
    pub n: u32,
    pub d_mm: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StepKind {
    pub spans: u64,
    pub near_mm: i64,
    pub between_mm: i64,
}

/// A net of a house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NetKind {
    /// Of the raft; else of the floors, the flat roofs and the stairs.
    pub raft: bool,
    pub d_mm: i64,
    pub step_mm: i64,
    /// In how many places one more bar goes between every two.
    pub more: u64,
}

/// What is used of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    /// Its strength in bending, with the force along it.
    Strength,
    /// The width of a crack.
    Crack,
    /// Its strength against being sheared.
    Shear,
    /// The strength of a raft against a column or a pile that goes through it.
    Punch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MostUsed {
    pub id: String,
    pub of: Of,
    /// 1 when all of it is.
    pub used: Real,
}

/// A mistake of those who build.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Mistake {
    /// One bar is forgotten, or thinner than it should be: of a column, at the bottom of a
    /// beam, at its top over a support. Of a slab every second bar of one way, or all those
    /// that go between the bars of its net.
    Bar,
    Bottom,
    Top,
    /// The top bars are trodden down.
    Trodden,
    /// The stirrups stand twice as far apart.
    Ties,
    /// The concrete is weaker than was ordered: water was added to it.
    Concrete,
}

/// What the mistakes leave of a part: how many times all the loads of use it still carries with
/// each, by the strengths concrete and steel really have. Under one it falls.
pub type Left = BTreeMap<Mistake, Real>;

/// A part and what a mistake leaves of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Watch {
    pub id: String,
    pub mistake: Mistake,
    pub carries: Real,
}

/// Bars of one diameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Bars {
    pub n: u32,
    pub d_mm: i64,
}

/// The bars of a face of a beam between the two in its corners. Those of the first row stand
/// evenly between them, `second` of all, when there are such, evenly from side to side in a row
/// deeper ([`LineBars::row_mm`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MoreBars {
    pub n: u32,
    pub d_mm: i64,
    pub second: u32,
}

/// The forces that use a section the most: from the start of the part, mm; a thrust above
/// zero.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Acting {
    pub at_mm: Real,
    pub combination: CmbId,
    pub kn: Real,
    /// Along X and along Y of the plan.
    pub x_knm: Real,
    pub y_knm: Real,
}

/// The bars of a column, from its foot to its top. The same number stands at every side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnBars {
    pub id: ColId,
    pub bars: Bars,
    /// The steps of the stirrups: along the column, and along a lap and next to the beams.
    pub step_mm: i64,
    pub dense_mm: i64,
    /// The concrete over the stirrups.
    pub cover_mm: i64,
    pub used: Real,
    pub shear: Real,
    pub acting: Acting,
    /// How much a moment grew at the most as the column bent under it.
    pub grown: Real,
    /// `l0/i`.
    pub slender: Real,
    /// Its bars in % of its section.
    pub pct: Real,
    pub kg: Real,
    pub left: Left,
}

/// Beams in one line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LineBars {
    /// Along X of the plan, or along Y.
    pub along_x: bool,
    /// From face to face of its last supports, with their widths.
    pub length_mm: Real,
    /// The two bars at the top and the two at the bottom that go all along it, in the corners
    /// of the stirrups.
    pub top_d_mm: i64,
    pub bottom_d_mm: i64,
    /// The concrete over, under and beside the stirrups. The bars of the beams along Y pass
    /// under those along X, so the first two differ.
    pub over_mm: i64,
    pub under_mm: i64,
    pub beside_mm: i64,
    /// How much deeper than the first row of a face the second one lies, where there is one:
    /// bars of the other direction pass between the two.
    pub row_mm: i64,
    pub spans: Vec<SpanBars>,
    /// What stands at the top over each support: one more than there are spans.
    pub supports: Vec<SupportBars>,
    pub kg: Real,
}

/// How a face of a beam is used.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FaceUsed {
    /// Of the strength, and of the width of a crack the norms allow.
    pub used: Real,
    pub crack: Real,
    /// The largest moment that pulls it, where, and under which combination.
    pub knm: Real,
    pub at_mm: Real,
    pub combination: CmbId,
}

/// A beam of a line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SpanBars {
    pub id: String,
    /// The bars at the bottom between those in the corners, from support to support.
    pub more: Option<MoreBars>,
    pub bottom: Option<FaceUsed>,
    /// Its top at the two ends.
    pub top: [Option<FaceUsed>; 2],
    pub ties: BeamTies,
    /// The stirrups beside the beams that lie on it.
    pub hung: Vec<HungTies>,
    /// How many times larger a load has to be to bend it until it falls.
    pub bends_at: Option<Real>,
    pub left: Left,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BeamTies {
    pub n: u32,
    /// The step near the supports, how far from their faces, and the one between.
    pub near_mm: i64,
    pub zone_mm: Real,
    pub between_mm: i64,
    pub used: Real,
}

/// Stirrups more where another beam lies on this one: half of them to each side of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HungTies {
    pub id: String,
    pub at_mm: Real,
    pub kn: Real,
    pub n: u32,
}

/// The top bars over a support between those in the corners.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SupportBars {
    pub more: Option<MoreBars>,
    /// How far they go past both its faces.
    pub reach_mm: Real,
}

/// What is poured at once: the slabs of a floor or of a flat roof, or a raft. Two nets go over
/// all of it, one near its bottom and one near its top, their bars both ways as thick and as far
/// apart. At the bottom the bars along X are the lower ones, at the top those along Y the upper
/// ones: they lie on the bars of the beams along X.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlateBars {
    pub raft: bool,
    pub d_mm: i64,
    pub step_mm: i64,
    /// The concrete under the lowest bars, and over the highest.
    pub under_mm: Real,
    pub over_mm: Real,
    /// Where one more bar goes between every two.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<MoreNet>,
    /// The edges of its openings that no beam holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<EdgeBars>,
    /// How far apart the chairs of the top net stand: so that who steps on a bar does not bend
    /// it.
    pub chairs_mm: i64,
    pub slabs: Vec<SlabUsed>,
    pub kg: Real,
}

/// A rectangle of the plan with one more bar between every two of a net, of the same bars.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MoreNet {
    /// Of the top net; else of the bottom one.
    pub top: bool,
    /// The way its bars lie; they are as long as the rectangle.
    pub along_x: bool,
    pub min: Xy,
    pub max: Xy,
    pub n: u32,
}

/// The bars along an edge of an opening: two at the bottom and two at the top along it, and bars
/// bent like the letter U round it, as far apart as those of the nets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct EdgeBars {
    pub a: Xy,
    pub b: Xy,
    pub along: Bars,
    pub round: Bars,
}

/// How the nets are used in a slab.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SlabUsed {
    /// Of a slab, or of the raft.
    pub id: String,
    /// The bars along X and along Y.
    pub bottom: [NetUsed; 2],
    pub top: [NetUsed; 2],
    /// Of what its concrete carries across it.
    pub shear: Real,
    /// Of a raft: the column and the pile nearest to going through it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub punched: Vec<Punched>,
    pub left: Left,
}

/// What a net must take where the most of it is used, with the twist of the slab in it: by the
/// metre of the width, a mean across the bars.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct NetUsed {
    pub used: Real,
    pub crack: Real,
    pub knm_m: Real,
    pub at: Xy,
    pub combination: CmbId,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Punched {
    pub id: String,
    pub kn: Real,
    pub used: Real,
}

/// The flights of a stair: the bars along their bottom; along their top and across them the
/// bars are those of the floors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FlightBars {
    pub id: StrId,
    pub flights: u32,
    pub d_mm: i64,
    pub step_mm: i64,
    pub net: NetOf,
    /// The concrete over the bars at both faces.
    pub cover_mm: i64,
    pub knm_m: Real,
    pub used: Real,
    pub crack: Real,
    pub left: Left,
    pub kg: Real,
}

/// Bars of one diameter at one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NetOf {
    pub d_mm: i64,
    pub step_mm: i64,
}

/// The floor on the ground: a joint parts it from the frame, and one net keeps its cracks thin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GroundBars {
    pub thickness_mm: i64,
    pub net: NetOf,
    /// The concrete over the net: it lies nearer to the top.
    pub over_mm: i64,
    pub area_m2: Real,
    pub kg: Real,
}

/// A slab with its nets, as one thing: what an answer about it needs ([`Design::slab_rows`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SlabRow<'a> {
    pub id: &'a str,
    pub raft: bool,
    pub d_mm: i64,
    pub step_mm: i64,
    pub under_mm: Real,
    pub over_mm: Real,
    pub chairs_mm: i64,
    /// Of all that is poured with it.
    pub more: &'a [MoreNet],
    pub edges: &'a [EdgeBars],
    pub bottom: &'a [NetUsed; 2],
    pub top: &'a [NetUsed; 2],
    pub shear: Real,
    pub punched: &'a [Punched],
    pub left: &'a Left,
}

impl Design {
    /// Every slab and raft with the nets of the plate it is in.
    pub fn slab_rows(&self) -> Vec<SlabRow<'_>> {
        let mut out = Vec::new();
        for p in &self.plates {
            out.extend(p.slabs.iter().map(|s| SlabRow {
                id: &s.id,
                raft: p.raft,
                d_mm: p.d_mm,
                step_mm: p.step_mm,
                under_mm: p.under_mm,
                over_mm: p.over_mm,
                chairs_mm: p.chairs_mm,
                more: &p.more,
                edges: &p.edges,
                bottom: &s.bottom,
                top: &s.top,
                shear: s.shear,
                punched: &s.punched,
                left: &s.left,
            }));
        }
        out
    }

    /// The nets a slab or a raft is in, and how they are used there.
    pub fn slab(&self, id: &str) -> Option<(&PlateBars, &SlabUsed)> {
        self.plates.iter().find_map(|p| {
            let s = p.slabs.iter().find(|s| s.id == id)?;
            Some((p, s))
        })
    }

    /// The line of a beam and its place in it.
    pub fn beam(&self, id: &str) -> Option<(&LineBars, usize)> {
        self.lines.iter().find_map(|l| {
            let i = l.spans.iter().position(|s| s.id == id)?;
            Some((l, i))
        })
    }
}
