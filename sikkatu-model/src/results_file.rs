// SPDX-License-Identifier: AGPL-3.0-or-later
//! `out/model.results.json`: what the analysis of a house gives, beside its `model.ifc` and
//! `model.loads.json`, for a program that draws it (PR 4.6). The schema is
//! `schema/model-results.schema.json`.
//!
//! The same rules as in the file of the loads ([`crate::loads_file`]): points are in the
//! coordinates of the IFC file, in millimetres, elements go by their `GlobalId`, words are in
//! the language of the project, `cases` and `combinations` are those of the loads. The
//! analysis is linear: a number under a combination is the sum of the cases times its
//! factors.
//!
//! * `summary`: what the analysis says, in sentences, each with the part of the house it is
//!   of: the first thing to show.
//! * `elements`: each part of the frame with what has been compared with a limit so far. A
//!   part without `checks` has not been checked, which is not the same as good.
//! * `bars`: the forces along columns, beams and grade beams, and how far they move.
//! * `slabs`: the moments of slabs and rafts by their cells, and how far their corners move.
//! * `piles`: what each pile gives back.
//! * `design`: the bars that were chosen for the house (PR 5.6), when they were: what of the
//!   strength of a part they leave unused is among its `checks`, as `strength`; here is what a
//!   mistake of those who build would leave of it. The bars themselves are in `model.ifc`.
//! * `most` and `least` are the ends of a number under all the combinations for strength,
//!   with people on those slabs only where they make it larger or smaller: by them the
//!   reinforcement is chosen. `peaks` are the largest of them, with the place and the
//!   combination: the numbers to write on the drawing.
//!
//! Near a point that holds a slab its moments grow without an end, the finer it is cut the
//! larger, and so does the shear of a beam at the axis of its column. Reinforcement is chosen
//! at the faces of what holds a part: `free_mm` of a bar and `over` of a slab say where the
//! numbers count, and `peaks` are taken there.
//!
//! The movements (`shift_mm`) are those of concrete with cracks, larger than what would
//! belong to the forces: norms ask for forces and for sags with different stiffness.
//!
//! A reader skips the fields it does not know; a change that would mislead it raises
//! `version`: as in the file of the loads, where some cases stand in place of each other
//! ([`crate::loads_file::version_of`]).

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::design::{Left, Mistake};
use crate::loads_file::{CaseOf, CombinationOf, ModelFile, ProjectOf};
use crate::units::{Real, Xyz};

/// The name of the file in a release.
pub const MODEL_RESULTS: &str = "model.results.json";
/// The value of `format`.
pub const FORMAT: &str = "sikkatu-model-results";
/// The version of the format this program writes.
pub const VERSION: u32 = 1;

/// The results of the analysis of a house for a program that draws them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ResultsFile {
    /// Always `sikkatu-model-results`.
    pub format: String,
    pub version: u32,
    pub model: ModelFile,
    pub project: ProjectOf,
    /// The analysis these numbers are of: the directory `runs/<run>/` of the project.
    pub run: String,
    /// The tag of the language of every text here (`ru`, `en`, `zh-CN`, `th`, `es-MX`).
    pub language: String,
    pub units: Units,
    /// The words for each `what` below.
    pub names: BTreeMap<String, String>,
    /// What these numbers do not say. To be shown with them, as they are.
    pub notes: Vec<String>,
    /// What they say, the most important first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summary: Vec<Said>,
    /// The cases and the combinations of the file of the loads, in the same order.
    pub cases: Vec<CaseOf>,
    pub combinations: Vec<CombinationOf>,
    /// Every part of the frame, by its `GlobalId`.
    pub elements: BTreeMap<String, ElementResult>,
    pub bars: Vec<BarResult>,
    pub slabs: Vec<SlabField>,
    pub piles: Vec<PileBack>,
    /// The bars that were chosen for the house as it stands; none before there are any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<DesignOf>,
}

/// The reinforcement of a house: what it takes and what it forgives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DesignOf {
    /// The directory `runs/<run>/` of the project.
    pub run: String,
    /// All the bars of the house as they are cut, kg.
    pub kg: Real,
    /// The grade in the shops and the class: of the bars that carry, and of the stirrups.
    pub steel: [SteelOf; 2],
    /// How long the bars of the shops are.
    pub stock_mm: Vec<i64>,
    /// The mistake that leaves the least of a part, of all the mistakes and all the parts.
    pub forgives: Option<WeakPlace>,
    /// Where a mistake brings a part down, the worst first: empty in a house that forgives every
    /// one of them. These places are to be looked at twice.
    pub watch: Vec<WeakPlace>,
    /// The parts by their `GlobalId`.
    pub parts: BTreeMap<String, PartOf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SteelOf {
    pub grade: String,
    pub class: String,
}

/// A part of the house and what a mistake on the site leaves of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct WeakPlace {
    /// Its id in the project and its `GlobalId`.
    pub id: String,
    pub guid: String,
    pub mistake: Mistake,
    /// How many times all the loads of use it still carries: under one it falls.
    pub carries: Real,
}

/// What the design says of a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PartOf {
    /// As the drawings, the schedules and the `Tag` of the element have it: parts that are built
    /// alike have the same.
    pub mark: String,
    /// What each mistake leaves of it, as `carries` above.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub left: Left,
}

/// A sentence of the summary, in the language of the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Said {
    pub text: String,
    /// The `GlobalId` of the part it is of: the one to show to whoever touches the sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// Something is wrong there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bad: bool,
}

/// The units of the numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Units {
    /// `mm`: of points, places, movements and sags.
    pub length: String,
    /// `kN`: of `shear`, `axial` and piles.
    pub force: String,
    /// `kN·m`: of `moment` and `twist` of bars.
    pub moment: String,
    /// `kN·m/m`: of the moments of slabs, by the metre of width.
    pub slab_moment: String,
}

impl Default for Units {
    fn default() -> Units {
        let [length, force, moment, slab_moment] =
            ["mm", "kN", "kN\u{b7}m", "kN\u{b7}m/m"].map(str::to_string);
        Units {
            length,
            force,
            moment,
            slab_moment,
        }
    }
}

/// A part of the frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ElementResult {
    /// Its id in the project.
    pub id: String,
    /// Where it is, as in the file of the loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axes: Option<String>,
    pub storey: String,
    /// What has been compared with a limit; empty for a part nothing has been checked of.
    pub checks: Vec<CheckOf>,
}

/// A number and its limit. Above the limit is bad, whatever it is of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CheckOf {
    /// `pile`: what a pile carries; `sag`: how far a beam or a slab goes down between its
    /// supports; `strength`: how much of what a part can carry with its bars the loads take
    /// (PR 5.6). More will come: a reader needs only `names`, the two numbers and the unit.
    pub what: String,
    pub value: Real,
    pub limit: Real,
    /// Of the two numbers: `kN`, `mm`, `%`.
    pub unit: String,
    /// The place it is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Xyz>,
    /// Of a sag: between the supports, or twice the length of a free end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_mm: Option<Real>,
    /// The combination `value` is under, by its place in `combinations`; none for a pile, which
    /// is held against all the loads together without factors (PR 4.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combination: Option<u32>,
}

/// The forces of a bar.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ForceKind {
    /// Bends it.
    Moment,
    Shear,
    /// Above zero pulls it, below zero presses it.
    Axial,
    Twist,
}

/// A column, a beam or a grade beam: the forces along it and how far it moves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BarResult {
    /// Its `GlobalId`.
    pub on: String,
    /// Its axis: the beginning and the end.
    pub points: [Xyz; 2],
    /// Places along it from the beginning; a place where a force jumps stands twice.
    pub at_mm: Vec<Real>,
    /// Its parts between the faces of what holds it, from place to place: what is inside a
    /// column is not bent like a beam, and the numbers there say nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub free_mm: Vec<[Real; 2]>,
    pub forces: Vec<ForceOf>,
    /// How far each place moves, mm along X, along Y and up, by the cases and then by the
    /// places.
    pub shift_mm: Vec<Vec<[Real; 3]>>,
}

/// One force of a bar in one plane. A force below 1 kN or 1 kN·m all along is left out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ForceOf {
    pub what: ForceKind,
    /// Where to draw a value above zero, from the axis: of a moment to the side it
    /// stretches.
    pub side: [i8; 3],
    /// By the cases and then by the places.
    pub cases: Vec<Vec<Real>>,
    /// By the places.
    pub most: Vec<Real>,
    pub least: Vec<Real>,
    /// The largest of `most` above zero and of `least` below zero in `free_mm`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peaks: Vec<Peak>,
}

/// The largest number of a part and where it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Peak {
    /// Its sign is that of `most` and `least`.
    pub value: Real,
    pub at: Xyz,
    /// The combination that makes it so large, by its place in `combinations`.
    pub combination: u32,
}

/// The moments of a slab.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SlabMoment {
    /// What bars along X take, what bars along Y take; above zero stretches the bottom.
    MomentX,
    MomentY,
    /// What twists it.
    MomentXy,
}

/// A slab or a raft: the moments in the middles of its cells and how far it moves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SlabField {
    /// Its `GlobalId`.
    pub on: String,
    /// The corners of the cells, at its top.
    pub points: Vec<Xyz>,
    /// The corners of each cell by their places in `points`, counterclockwise from above.
    pub cells: Vec<[u32; 4]>,
    /// The cells over beams, columns and piles, by their places in `cells`: their moments say
    /// nothing. To be left out of the scale of colours.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub over: Vec<u32>,
    pub moments: Vec<MomentOf>,
    /// How far each of `points` moves, as of a bar.
    pub shift_mm: Vec<Vec<[Real; 3]>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MomentOf {
    pub what: SlabMoment,
    /// By the cases and then by the cells.
    pub cases: Vec<Vec<Real>>,
    /// By the cells.
    pub most: Vec<Real>,
    pub least: Vec<Real>,
    /// The largest above and below zero, in the middles of the cells that are not `over` and at
    /// the faces of what the slab meets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peaks: Vec<Peak>,
}

/// What a pile gives back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PileBack {
    /// Its `GlobalId`.
    pub on: String,
    /// Its head.
    pub at: Xyz,
    /// The force on the house along X, along Y and up, by the cases; below zero up it holds
    /// the house down.
    pub kn: Vec<[Real; 3]>,
    /// How far its head goes down, by the cases.
    pub down_mm: Vec<Real>,
}

impl ResultsFile {
    /// The text of the file, laid out as that of the loads: an item of a list on a line.
    pub fn to_text(&self) -> Result<String, serde_json::Error> {
        crate::loads_file::lines(&serde_json::to_value(self)?)
    }
}
