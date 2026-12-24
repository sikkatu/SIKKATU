// SPDX-License-Identifier: AGPL-3.0-or-later
//! What acts on the sections of a column or a beam (PR 5.2): from the forces of the analysis
//! by load cases, the forces at each place under each combination of the package.
//!
//! People may be on some slabs and not on others, so a force under a combination has two ends,
//! the least and the most. The ends of two forces need not come from the same people; taking
//! them together is on the safe side, and the most and the least of each are then all there is
//! to look at.

use sikkatu_model::results::{BarForces, Forces};
use sikkatu_model::{Project, Real};
use sikkatu_norms::ends::Ends;
use sikkatu_norms::NormPackage;

/// The least and the most a force is under one combination.
pub type Range = [f64; 2];

/// The larger of the two whatever its sign.
pub fn largest(r: Range) -> f64 {
    r[0].abs().max(r[1].abs())
}

/// The forces at a place under a combination, N and N·mm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Act {
    /// The combination has only what acts long.
    pub lasts: bool,
    /// Its place among all the combinations of the package.
    pub combination: usize,
    /// Along the bar, a thrust above zero.
    pub n: Range,
    /// Of a beam in its upright plane, above zero where it presses the top; of a column along
    /// Y of the plan.
    pub m: Range,
    /// Of a beam in its level plane; of a column along X of the plan.
    pub side: Range,
    /// The shear forces of the two.
    pub v: Range,
    pub v_side: Range,
    pub twist: Range,
    /// The part of the thrust and of the two moments that acts long.
    pub n_long: Range,
    pub m_long: Range,
    pub side_long: Range,
}

/// A place of a bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// From its start, mm.
    pub at: f64,
    /// Under the combinations for strength.
    pub strength: Vec<Act>,
    /// Without factors: under what acts long and under all.
    pub long: Vec<Act>,
    pub full: Vec<Act>,
}

/// A column or a beam with what acts on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: String,
    /// The places between the faces of what holds it.
    pub places: Vec<Place>,
    /// Its parts between those faces.
    pub free: Vec<[f64; 2]>,
    /// Where other bars meet it.
    pub meets: Vec<f64>,
}

/// The forces of all the bars of a house by the combinations of its package.
pub struct Acts {
    pub runs: Vec<Run>,
    pub ends: Ends,
}

impl Acts {
    /// None when the forces are not of the load cases of the project.
    pub fn new(p: &Project, forces: &Forces, norms: &dyn NormPackage) -> Option<Acts> {
        let ends = Ends::new(&p.loads.cases, &forces.rows, norms)?;
        let runs = forces.bars.iter().map(|b| run(b, &ends)).collect();
        Some(Acts { runs, ends })
    }

    pub fn of(&self, id: &str) -> Option<&Run> {
        self.runs.iter().find(|r| r.id == id)
    }
}

fn run(b: &BarForces, ends: &Ends) -> Run {
    let places = b.places(false).into_iter().map(|(i, j)| {
        // By rows: along the bar, two moments, two shears, the twist.
        let row = |of: &Vec<Vec<Real>>, k: f64| -> Vec<f64> {
            of.iter().map(|r| k * 0.5 * (r[i].0 + r[j].0)).collect()
        };
        let all = [
            row(&b.n, -1e3),
            row(&b.my, 1e6),
            row(&b.mz, 1e6),
            row(&b.vz, 1e3),
            row(&b.vy, 1e3),
            row(&b.t, 1e6),
        ];
        let act = |f: &Vec<f64>, lasts: bool, combination: usize| -> Act {
            let range = |k: usize| -> Range {
                let (most, least) = ends.under(std::slice::from_ref(f), &all[k]);
                [least, most]
            };
            let part: Vec<f64> = f.iter().zip(&ends.shares).map(|(f, s)| f * s).collect();
            let long = |k: usize| -> Range {
                if lasts {
                    return range(k);
                }
                let (most, least) = ends.under(std::slice::from_ref(&part), &all[k]);
                [least, most]
            };
            Act {
                lasts,
                combination,
                n: range(0),
                m: range(1),
                side: range(2),
                v: range(3),
                v_side: range(4),
                twist: range(5),
                n_long: long(0),
                m_long: long(1),
                side_long: long(2),
            }
        };
        let strength = ends.strength.iter().enumerate();
        Place {
            at: b.at_mm[i].0,
            strength: strength
                .map(|(k, f)| act(f, ends.strength_long[k], ends.strength_at[k]))
                .collect(),
            long: ends.long.iter().map(|f| act(f, true, 0)).collect(),
            full: ends.full.iter().map(|f| act(f, false, 0)).collect(),
        }
    });
    Run {
        id: b.id.clone(),
        places: places.collect(),
        free: b.free_mm.iter().map(|f| [f[0].0, f[1].0]).collect(),
        meets: b.meets_mm.iter().map(|m| m.0).collect(),
    }
}
