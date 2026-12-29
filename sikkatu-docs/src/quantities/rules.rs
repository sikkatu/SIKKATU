// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rules a house is measured by: `data/quantity_rules.json`.

use std::sync::OnceLock;

use serde::Deserialize;

use super::cast::Sort;

/// The text of `data/quantity_rules.json`.
const RULES: &str = include_str!("../../../data/quantity_rules.json");

/// `data/quantity_rules.json`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    #[allow(dead_code)]
    note: String,
    /// Whose a place is where two parts of the concrete overlap: that of the first.
    pub overlap_priority: Vec<Sort>,
    pub concrete: ConcreteRules,
    pub steel: SteelRules,
    /// What follows from other quantities, one after another.
    pub steps: Vec<Step>,
}

/// A quantity that follows from others.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    /// `m3`, `m2`, `kg` or `pieces`.
    pub unit: String,
    pub formula: String,
}

/// How concrete is ordered.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConcreteRules {
    /// What more than its volume a pour takes, and the least the order grows by.
    pub loss_pct: f64,
    pub step_m3: f64,
}

/// What steel weighs, and how many bars are bought beyond those that are cut.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteelRules {
    pub kg_m3: f64,
    pub spare_pct: f64,
    pub chair: ChairRules,
}

/// A chair the top net of a slab stands on: a bar bent down to two feet.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChairRules {
    pub top_mm: i64,
    pub foot_mm: i64,
    /// How thick a bar it may be bent of.
    pub d_mm: [i64; 2],
}

/// A number of another file of data by its place there.
fn number(file: &str, at: &str) -> f64 {
    let of: serde_json::Value = serde_json::from_str(file).expect("a file of data");
    of.pointer(at)
        .and_then(serde_json::Value::as_f64)
        .unwrap_or_else(|| panic!("no {at}"))
}

/// How thick the floor on the ground is, mm, before there is a design.
pub fn ground_mm() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    *V.get_or_init(|| number(include_str!("../../../data/rebar.json"), "/net/ground_mm"))
}

/// The height of the ground where nobody has said it, mm.
pub fn ground_z_mm() -> i64 {
    static V: OnceLock<f64> = OnceLock::new();
    let file = include_str!("../../../data/struct_rules.json");
    *V.get_or_init(|| number(file, "/ground_floor/ground_z_mm")) as i64
}

/// How thick the bed under the floor on the ground is, mm.
pub fn bedding_mm() -> f64 {
    static V: OnceLock<f64> = OnceLock::new();
    let file = include_str!("../../../data/struct_rules.json");
    *V.get_or_init(|| number(file, "/ground_floor/bedding_mm"))
}

pub fn rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| serde_json::from_str(RULES).expect("data/quantity_rules.json"))
}
