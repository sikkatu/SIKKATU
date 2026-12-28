// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the roof of a house does to the frame under it (PR 5.4), beside the bars that were chosen
//! for it: `runs/design-<hash>/brought.json`.
//!
//! Rafters push the beams they stand on aside, a hip pushes the corner of the house out, and the
//! wind lifts all of them. The loads of the analysis are what a roof weighs, laid on the beams
//! from above; what it does sideways, and what it does when it is lifted, comes from the frame of
//! the roof itself ([`crate::rafters::Brings`]), foot by foot, and goes through the whole house.
//!
//! The numbers are the ends of each force under the combinations of the roof, at the places the
//! same bar has in `forces.json`, kN and kN·m, with the signs of [`crate::results::BarForces`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::Sha256Hex;
use crate::units::Real;

/// The name of the file in the directory of a run of the design.
pub const BROUGHT: &str = "brought.json";
/// The value of `format`, and the version of the file.
pub const BROUGHT_FORMAT: &str = "sikkatu-brought";
pub const BROUGHT_VERSION: u32 = 1;

/// `brought.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Brought {
    /// Always `sikkatu-brought`.
    pub format: String,
    pub version: u32,
    /// The hash of the frame of the roof it is of.
    pub roof: Sha256Hex,
    /// What part of the rest of the house is there at the least when the wind lifts the roof.
    pub least: Real,
    /// The columns and the beams it reaches.
    pub bars: Vec<BroughtBar>,
}

/// What a roof does to a column or a beam.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BroughtBar {
    pub id: String,
    /// By what it pushes sideways alone, beside the forces of the analysis: under its
    /// combinations for strength, all of them and that of what always lies on it. Nought is among
    /// them: what holds the feet may give way.
    pub all: Ranges,
    pub lasts: Ranges,
    /// The same without the factors of the loads.
    pub full: Ranges,
    pub long: Ranges,
    /// When the wind lifts it: by all it does, up, down and sideways, in place of the loads the
    /// analysis has of it.
    pub lifts: Ranges,
}

/// The least and the most of each of the six forces, by the places of the bar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ranges {
    pub n: Vec<[Real; 2]>,
    pub vy: Vec<[Real; 2]>,
    pub vz: Vec<[Real; 2]>,
    pub t: Vec<[Real; 2]>,
    pub my: Vec<[Real; 2]>,
    pub mz: Vec<[Real; 2]>,
}

impl Brought {
    pub fn of(&self, id: &str) -> Option<&BroughtBar> {
        self.bars.iter().find(|b| b.id == id)
    }
}
