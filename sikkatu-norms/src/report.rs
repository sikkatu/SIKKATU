// SPDX-License-Identifier: AGPL-3.0-or-later
//! The capacity of a pile by the site investigation report of the user (PR 4.1).
//!
//! A laboratory gives, for each borehole and way of driving, the friction of each layer
//! per metre of the perimeter of a pile and the bearing under its tip at a few depths.
//! Sikkatu repeats the arithmetic of the report and does not put formulas of its own in
//! its place:
//!
//! `Qu = u * sum(fs * h / t) + qb * A - W`, `Qa = Qu / FS`,
//!
//! `u` and `A` are the perimeter and the area of the pile, `fs` the friction of a layer
//! `t` thick over its whole thickness, `h` the part of it the pile passes, from the depth
//! the report counts friction from, `qb` the bearing at the depth of the tip, `W` the
//! weight of the pile. A tip stands only at a depth the report gives: there is no
//! interpolation. The numbers stay in the tons of the report up to the last step.
//!
//! A pile may be driven into a leader hole as wide as its side; whether it is, the
//! contractor decides. The hole ends [`LEADER_ABOVE_TIP_MM`] above the tip. Along it the
//! soil holds as it holds a bored pile, below it and under the tip as a driven one.

use serde::Serialize;
use sikkatu_model::{BhId, Geology, PileInstall, PileTable};

use crate::seismic::G;

/// How far above the tip a leader hole ends.
pub const LEADER_ABOVE_TIP_MM: i64 = 1000;

/// The section of a pile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PileShape {
    Square { side_mm: i64 },
    Round { dia_mm: i64 },
}

impl PileShape {
    /// The perimeter, m, and the area, m².
    pub fn perimeter_and_area(self) -> (f64, f64) {
        match self {
            PileShape::Square { side_mm } => {
                let a = side_mm as f64 / 1000.0;
                (4.0 * a, a * a)
            }
            PileShape::Round { dia_mm } => {
                let d = dia_mm as f64 / 1000.0;
                let pi = std::f64::consts::PI;
                (pi * d, pi * d * d / 4.0)
            }
        }
    }
}

/// The capacity of a pile by the report, in its tons, and what it may carry, in kN.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReportCapacity {
    pub friction_t: f64,
    pub tip_t: f64,
    pub weight_t: f64,
    pub ultimate_t: f64,
    /// Each factor of safety the report gives, with the load it allows.
    pub allowable: Vec<(f64, f64)>,
}

/// The friction per metre of perimeter from the depth `from` to `to`; `None` where the
/// layers of the table leave a part of it out.
fn friction(t: &PileTable, from: i64, to: i64) -> Option<f64> {
    let (mut sum, mut covered) = (0.0, 0);
    for l in &t.fs_t_per_m {
        let (a, b) = (l.from_mm.0, l.to_mm.0);
        let h = b.min(to) - a.max(from);
        if h > 0 {
            covered += h;
            sum += l.v.0 * h as f64 / (b - a) as f64;
        }
    }
    (covered == (to - from).max(0)).then_some(sum)
}

fn table<'a>(g: &'a Geology, bh: &BhId, install: PileInstall) -> Option<&'a PileTable> {
    g.piles
        .iter()
        .find(|t| t.borehole == *bh && t.install == install)
}

/// The depths of the tip the report gives for this borehole and way of driving, mm.
pub fn tips(g: &Geology, bh: &BhId, install: PileInstall) -> Vec<i64> {
    let under = match install {
        PileInstall::Prebored => PileInstall::Driven,
        other => other,
    };
    table(g, bh, under)
        .map(|t| t.qb_t_m2.iter().map(|q| q.tip_mm.0).collect())
        .unwrap_or_default()
}

/// The capacity of a pile of `shape` with its tip `tip_mm` deep at the borehole `bh`, put
/// in as `install` says; `None` when the report does not give it.
pub fn capacity(
    g: &Geology,
    bh: &BhId,
    install: PileInstall,
    shape: PileShape,
    tip_mm: i64,
) -> Option<ReportCapacity> {
    let (main, per_m) = match install {
        PileInstall::Driven | PileInstall::Bored => {
            let t = table(g, bh, install)?;
            (t, friction(t, t.friction_from_mm.0, tip_mm)?)
        }
        PileInstall::Prebored => {
            let driven = table(g, bh, PileInstall::Driven)?;
            let bored = table(g, bh, PileInstall::Bored)?;
            let hole = (tip_mm - LEADER_ABOVE_TIP_MM).max(0);
            let along = friction(bored, bored.friction_from_mm.0, hole)?;
            let below = friction(driven, driven.friction_from_mm.0.max(hole), tip_mm)?;
            (driven, along + below)
        }
    };
    let qb = main.qb_t_m2.iter().find(|q| q.tip_mm.0 == tip_mm)?.v.0;
    let (u, a) = shape.perimeter_and_area();
    let friction_t = u * per_m;
    let tip_t = qb * a;
    let weight_t = main.concrete_t_m3.0 * a * tip_mm as f64 / 1000.0;
    let ultimate_t = friction_t + tip_t - weight_t;
    let allowable = main
        .fs_options
        .iter()
        .map(|fs| (fs.0, ultimate_t / fs.0 * G))
        .collect();
    Some(ReportCapacity {
        friction_t,
        tip_t,
        weight_t,
        ultimate_t,
        allowable,
    })
}
