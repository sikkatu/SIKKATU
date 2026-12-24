// SPDX-License-Identifier: AGPL-3.0-or-later
//! `out/model.loads.json`: the loads of a house beside its `model.ifc`, for a program that
//! draws them (PR 4.3). The schema is `schema/loads.schema.json`.
//!
//! Everything a drawing needs stands here ready: the points are in the coordinates of the
//! IFC file, in millimetres, the elements are named by their `GlobalId`, the words are in
//! the language of the project. Nothing has to be worked out but colours.
//!
//! * `surfaces` and the areas and lines of `loads` that lie on slabs and beams show what
//!   lies on the house. A roof on rafters and a stair are not parts of the frame: what lies
//!   on them stands in `surfaces`, and once more in `loads` where the frame gets it. Draw
//!   one of the two.
//! * `passes` show the way of the loads to the ground: what each part of the frame hands to
//!   the part it rests on.
//! * `elements` hold what goes through each part, to colour it by; of a pile also what it
//!   may carry, to colour it by the share.
//! * `values` of a load say what it is made of: the places of its numbers in the `values` of
//!   its case, each with its words and its source.
//! * `storey` (PR 4.5) is the part of the house to show a load or an element with: the
//!   `GlobalId` of a storey, [`BASE`] or [`ROOF`].
//! * `run` (PR 4.8) stands there when the house has been analysed: the piles carry then what
//!   they give back in the analysis, as in `model.results.json`, and `most_kn` is what to hold
//!   against `allow_kn`. All above them stays by the levers.
//!
//! Numbers by cases stand in the order of `cases`. A combination is the sum of the cases
//! times its factors. Snow may lie in several ways, a case for each: one that has
//! `instead_of` stands in place of that case, so a sum over the cases takes one of them, the
//! named one until the reader is asked for another. A reader skips the fields it does not know;
//! a change that would mislead it raises `version`: a file with such cases is of the version
//! [`ONE_OF`], any other stays of the version [`VERSION`].

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::*;
use crate::model::{LoadCase, LoadNature, LoadValue, LoadWhat};
use crate::units::{Real, Xyz};

/// The name of the file in a release.
pub const MODEL_LOADS: &str = "model.loads.json";
/// The value of `format`.
pub const FORMAT: &str = "sikkatu-loads";
/// The version of the format this program writes.
pub const VERSION: u32 = 1;
/// The version of a file some of whose cases stand in place of each other: a reader that adds
/// all of them up would count the snow more than once.
pub const ONE_OF: u32 = 2;

/// The version of a file with these cases.
pub fn version_of(cases: &[LoadCase]) -> u32 {
    match cases.iter().any(|c| c.instead_of.is_some()) {
        true => ONE_OF,
        false => VERSION,
    }
}

/// The parts of a house that are no storeys: the foundation, and the roof with the beams and
/// slabs under it.
pub const BASE: &str = "base";
pub const ROOF: &str = "roof";

/// The loads of a house for a program that draws them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LoadsFile {
    /// Always `sikkatu-loads`.
    pub format: String,
    pub version: u32,
    pub model: ModelFile,
    pub project: ProjectOf,
    /// The tag of the language of every text here (`ru`, `en`, `zh-CN`, `th`, `es-MX`).
    pub language: String,
    pub units: Units,
    /// The way every load acts: straight down.
    pub direction: [i8; 3],
    /// The mass of the house itself, without people, furniture and snow, tonnes.
    pub house_t: Real,
    /// The words for each kind of load, for a legend.
    pub names: BTreeMap<LoadWhat, String>,
    pub cases: Vec<CaseOf>,
    pub combinations: Vec<CombinationOf>,
    /// What each part of the frame takes, as the analysis gets it.
    pub loads: Vec<LoadOf>,
    /// What lies on the parts that are not of the frame: roofs on rafters and stairs.
    pub surfaces: Vec<SurfaceOf>,
    /// The way down, from the roof to the ground, reckoned by the levers.
    pub passes: Vec<PassOf>,
    /// What goes through each part of the frame, by its `GlobalId`.
    pub elements: BTreeMap<String, ElementOf>,
    /// The analysis that `kn` of the piles and the passes to them are of; without it they are
    /// by the levers like the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

/// The file the `GlobalId`s and the points belong to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModelFile {
    /// Beside this one.
    pub file: String,
    /// Of its bytes: another model has other loads.
    pub sha256: Sha256Hex,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectOf {
    pub uuid: String,
    pub title: String,
}

/// The units of the numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Units {
    /// `mm`: of every point.
    pub length: String,
    /// `kN`: of `kn`.
    pub force: String,
    /// `kN/m`: of `kn_m`.
    pub line: String,
    /// `kPa` (kN/m2): of `kpa`.
    pub area: String,
    /// `t`: of `house_t` and `total_t`.
    pub mass: String,
}

impl Default for Units {
    fn default() -> Units {
        let [length, force, line, area, mass] =
            ["mm", "kN", "kN/m", "kPa", "t"].map(str::to_string);
        Units {
            length,
            force,
            line,
            area,
            mass,
        }
    }
}

/// A load case.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaseOf {
    pub id: LcId,
    pub name: String,
    pub nature: LoadNature,
    /// The factor that makes a design load of a characteristic one, and its source.
    pub gamma_f: Real,
    pub source: String,
    /// The part of the loads that acts long.
    pub long_share: Real,
    /// The case it stands in place of, never beside it: the same snow, lying otherwise. The
    /// house bears one of them at a time, so a sum over the cases takes one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead_of: Option<LcId>,
    pub total_kn: Real,
    pub total_t: Real,
    /// The numbers the loads are made with, each with its source.
    pub values: Vec<LoadValue>,
}

/// Cases that act together, each with its factor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CombinationOf {
    pub id: CmbId,
    /// What it is for and what acts in it, in words (PR 4.5).
    #[serde(default)]
    pub name: String,
    /// `ULS` for strength, `SLS` for deflections and cracks.
    pub state: String,
    /// `full` for all of the loads, `long` for what acts long.
    pub duration: String,
    /// By the cases; 0 for one that is not in it.
    pub factors: Vec<Real>,
    pub total_kn: Real,
}

/// The shape of a load.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LoadShape {
    /// `kpa` over the contour `points` without `holes`, by the square metre of the plan.
    Area,
    /// `kn_m` along the line from the first of `points` to the second, a straight line
    /// between its two ends.
    Line,
    /// The same along the height of a column.
    Height,
    /// `kn` at the one of `points`.
    Point,
}

/// One load on one part of the frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LoadOf {
    pub case: LcId,
    pub kind: LoadShape,
    pub what: LoadWhat,
    /// The `GlobalId` of the part of the frame that takes it.
    pub on: String,
    /// The `GlobalId` of what it comes from: a room, a wall, a stair, a roof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// The part of the house it lies on: a storey by its `GlobalId`, `base` or `roof`.
    #[serde(default)]
    pub storey: String,
    pub points: Vec<Xyz>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<Xyz>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kpa: Option<Real>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kn_m: Option<[Real; 2]>,
    /// All of it.
    pub kn: Real,
    /// The numbers it is made with: their places in `values` of its case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<usize>,
}

/// An even load on a roof or a stair.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SurfaceOf {
    pub case: LcId,
    pub what: LoadWhat,
    /// The `GlobalId` of the roof or the stair.
    pub on: String,
    /// `roof`, or the storey the stair goes up from.
    #[serde(default)]
    pub storey: String,
    pub points: Vec<Xyz>,
    /// By the square metre of the plan.
    pub kpa: Real,
    pub kn: Real,
    /// As those of a load.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<usize>,
}

/// What one part of the frame hands to the part it rests on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PassOf {
    /// `GlobalId`s.
    pub from: String,
    pub to: String,
    /// The middle of the place where it comes over.
    pub at: Xyz,
    /// By the cases; below zero where it lifts.
    pub kn: Vec<Real>,
}

/// A part of the frame and what goes through it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ElementOf {
    /// Its id in the project.
    pub id: String,
    /// Where it is by the labels of the axes: a column or its cap at `2/B`, a beam along
    /// `1–3/B`, a slab over `1–3/A–C`; a pile where its cap is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axes: Option<String>,
    /// The part of the house: the storey whose floor it holds or a column stands on, by its
    /// `GlobalId`; `roof` for what holds the roof only, `base` for the foundation.
    #[serde(default)]
    pub storey: String,
    /// By the cases, its own loads with it; of a column at its foot.
    pub kn: Vec<Real>,
    /// Of a pile, what it may carry, without factors: against `most_kn`, or against the sum of
    /// `kn` where there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_kn: Option<Real>,
    /// Of a pile by the analysis: the most it carries, with people only where they load it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most_kn: Option<Real>,
}

impl LoadsFile {
    /// The text of the file: canonical JSON with every item of a list on a line of its own,
    /// so that a person can read it and a change shows where it is.
    pub fn to_text(&self) -> Result<String, serde_json::Error> {
        lines(&serde_json::to_value(self)?)
    }
}

/// Canonical JSON with every item of a list of objects on a line of its own.
pub(crate) fn lines(v: &serde_json::Value) -> Result<String, serde_json::Error> {
    let mut out = String::from("{\n");
    let fields = v.as_object().into_iter().flatten();
    let one = |v: &serde_json::Value| -> Result<String, serde_json::Error> {
        Ok(crate::to_canonical_line(v)?.trim_end().to_string())
    };
    let mut first = true;
    for (key, v) in fields {
        if !std::mem::take(&mut first) {
            out.push_str(",\n");
        }
        out.push_str(&format!("{}:", serde_json::to_string(key)?));
        match v {
            serde_json::Value::Array(items) if items.iter().any(|x| x.is_object()) => {
                let lines: Result<Vec<String>, _> = items.iter().map(one).collect();
                out.push_str(&format!("[\n{}\n]", lines?.join(",\n")));
            }
            serde_json::Value::Object(items) if items.values().any(|x| x.is_object()) => {
                let line = |(k, x): (&String, &serde_json::Value)| {
                    Ok(format!("{}:{}", serde_json::to_string(k)?, one(x)?))
                };
                let lines: Result<Vec<String>, serde_json::Error> =
                    items.iter().map(line).collect();
                out.push_str(&format!("{{\n{}\n}}", lines?.join(",\n")));
            }
            other => out.push_str(&one(other)?),
        }
    }
    out.push_str("\n}\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_reads_back_and_has_a_line_for_each_item() {
        let pass = PassOf {
            from: "a".into(),
            to: "b".into(),
            at: Xyz::new(0, 1, 2),
            kn: vec![Real(1.5)],
        };
        let f = LoadsFile {
            format: FORMAT.into(),
            version: VERSION,
            model: ModelFile {
                file: "model.ifc".into(),
                sha256: crate::sha256_hex(b"model"),
            },
            project: ProjectOf {
                uuid: "u".into(),
                title: "House".into(),
            },
            language: "en".into(),
            units: Units::default(),
            direction: [0, 0, -1],
            house_t: Real(1.0),
            names: BTreeMap::from([(LoadWhat::Roof, "Roof".to_string())]),
            cases: Vec::new(),
            combinations: Vec::new(),
            loads: Vec::new(),
            surfaces: Vec::new(),
            passes: vec![pass.clone(), pass],
            elements: BTreeMap::from([(
                "a".to_string(),
                ElementOf {
                    id: "col-1".into(),
                    axes: Some("2/B".into()),
                    storey: "s".into(),
                    kn: vec![Real(1.5)],
                    allow_kn: None,
                    most_kn: None,
                },
            )]),
            run: None,
        };
        let text = f.to_text().unwrap();
        assert_eq!(serde_json::from_str::<LoadsFile>(&text).unwrap(), f);
        let line = r#"{"at":[0,1,2],"from":"a","kn":[1.5],"to":"b"}"#;
        assert_eq!(text.lines().filter(|l| l.starts_with(line)).count(), 2);
        assert!(
            text.contains(
                "\"a\":{\"axes\":\"2/B\",\"id\":\"col-1\",\"kn\":[1.5],\"storey\":\"s\"}\n"
            ),
            "{text}"
        );
        assert!(text.ends_with("}\n"));
    }
}
