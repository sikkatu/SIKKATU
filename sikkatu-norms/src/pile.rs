// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a driven pile may carry (PR 4.1), whatever the package of norms.
//!
//! Four limits stand side by side, each for a pile driven as it is and for one driven into
//! a leader hole; which of the two the contractor takes is not known, so the least counts.
//! Two of them are loads allowed with a factor of safety and are set against the
//! service load: the method of the site investigation report ([`crate::report`]) and the
//! load the maker of the pile gives. The other two come from a code of limit states and
//! are set against the design load: the soil by the tables of the code and the pile
//! itself as a concrete member. [`allowed`] brings them to one number, the service load,
//! by the ratio of the design load to the service load.

use serde::{Deserialize, Serialize};
use sikkatu_model::PileInstall;

/// A square pile of a catalogue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PileSpec {
    pub side_mm: i64,
    /// The class of its concrete in the package of norms.
    pub concrete: String,
    /// Its bars, when they are not prestressed: the class and the area of all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rebar: Option<(String, f64)>,
    /// The stress the wires of a prestressed pile leave in its concrete, MPa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prestress_mpa: Option<f64>,
    /// The load the maker allows, kN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker_kn: Option<f64>,
}

/// The soil by the tables of the code, kN: the design value under the tip and along the
/// shaft, and what is left for the head after the factor and the weight of the pile.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SoilCapacity {
    /// The design resistance under the tip, kPa; `None` where the code lets no tip stand.
    pub tip_kpa: Option<f64>,
    pub tip_kn: f64,
    pub shaft_kn: f64,
    pub weight_kn: f64,
    /// Nothing where no tip may stand.
    pub design_kn: f64,
    /// The report names every soil along the shaft. Where it does not, their friction is
    /// left out, and the value is only used when there is no method of the report.
    pub whole: bool,
}

/// The limits of a pile put in one way.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PileCapacity {
    pub install: PileInstall,
    /// By the report at its largest factor of safety, against the service load; `None`
    /// when the report has no table for it.
    pub report_kn: Option<f64>,
    /// `None` when the report does not say what the soil under the tip is.
    pub soil: Option<SoilCapacity>,
    pub body_kn: f64,
    pub maker_kn: Option<f64>,
}

/// Which limit is the least.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    Report,
    Maker,
    Soil,
    Body,
}

/// The service load a pile may carry and what sets it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Allowed {
    pub kn: f64,
    pub by: Limit,
    pub install: PileInstall,
}

/// The least of the limits as a service load, the design load being `ratio` times as
/// large. `None` when nothing is known of the soil: neither a table of the report nor a
/// row of the code.
pub fn allowed(all: &[PileCapacity], ratio: f64) -> Option<Allowed> {
    let mut least: Option<Allowed> = None;
    for c in all {
        if c.report_kn.is_none() && c.soil.is_none() {
            return None;
        }
        let soil = c
            .soil
            .as_ref()
            .filter(|s| s.whole || c.report_kn.is_none())
            .map(|s| s.design_kn / ratio);
        for (by, kn) in [
            (Limit::Report, c.report_kn),
            (Limit::Maker, c.maker_kn),
            (Limit::Soil, soil),
            (Limit::Body, Some(c.body_kn / ratio)),
        ] {
            let Some(kn) = kn else { continue };
            if least.is_none_or(|l| kn < l.kn) {
                least = Some(Allowed {
                    kn: kn.max(0.0),
                    by,
                    install: c.install,
                });
            }
        }
    }
    least
}

/// How a pile stands against a sideways load, by a bed whose stiffness grows with depth.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PileSide {
    /// The growth of the bed, kN/m4, over the depth that matters.
    pub k_kn_m4: f64,
    /// The width the soil resists by, m.
    pub width_m: f64,
    /// The coefficient of deformation, 1/m.
    pub alpha_per_m: f64,
    /// The part below the head nothing holds from the side, m.
    pub free_m: f64,
    /// The depth under the head at which the pile stands as if built in, m.
    pub fixed_m: f64,
    /// How long the part of it in the soil that holds is, m.
    pub long_m: f64,
    /// The force that moves a hinged head by a millimetre, kN.
    pub head_kn_per_mm: f64,
}

impl PileSide {
    /// How the pile bends along its length under the level force `kn` and the moment `knm` at
    /// its head.
    pub fn bent(&self, kn: f64, knm: f64) -> PileBent {
        // Above the soil that holds it the moment grows as the force has it.
        let at_bed = knm + kn * self.free_m;
        let alpha = self.alpha_per_m;
        let (m, x) = crate::sp24::bent(alpha * self.long_m, kn / alpha, at_bed);
        PileBent {
            knm: m,
            at_m: self.free_m + x / alpha,
        }
    }
}

/// The largest moment along a pile and how deep under its head it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PileBent {
    pub knm: f64,
    pub at_m: f64,
}
