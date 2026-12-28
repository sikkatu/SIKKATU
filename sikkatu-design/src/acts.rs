// SPDX-License-Identifier: AGPL-3.0-or-later
//! What acts on the sections of a column or a beam (PR 5.2): from the forces of the analysis
//! by load cases, the forces at each place under each combination of the package.
//!
//! People may be on some slabs and not on others, so a force under a combination has two ends,
//! the least and the most. The ends of two forces need not come from the same people; taking
//! them together is on the safe side, and the most and the least of each are then all there is
//! to look at.
//!
//! What a pitched roof does to the frame ([`Brought`], PR 5.4) comes on top: what its feet push
//! sideways goes to every combination, with its two ends as well. When the wind lifts the roof
//! there is one act more: all the roof does then, and the least of what always lies on the rest
//! of the house.

use sikkatu_model::brought::{Brought, BroughtBar, Ranges};
use sikkatu_model::results::{BarForces, Forces};
use sikkatu_model::{LoadCase, LoadNature, LoadWhat, Project, Real};
use sikkatu_norms::ends::{Ends, Factors};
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
    /// Its place among all the combinations of the package; past all of them, that of the wind
    /// that lifts the roof.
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

/// What always lies on a house but its roof, each case `least` times.
fn without_roof(cases: &[LoadCase], least: f64) -> Factors {
    let of = |c: &LoadCase| {
        let roof = !c.loads.is_empty() && c.loads.iter().all(|l| l.what() == LoadWhat::Roof);
        let stays = c.nature == LoadNature::Permanent && !roof;
        if stays {
            least
        } else {
            0.0
        }
    };
    cases.iter().map(of).collect()
}

impl Acts {
    /// None when the forces are not of the load cases of the project. `roof` is what a pitched
    /// roof does to the frame.
    pub fn new(
        p: &Project,
        forces: &Forces,
        norms: &dyn NormPackage,
        roof: Option<&Brought>,
    ) -> Option<Acts> {
        let ends = Ends::new(&p.loads.cases, &forces.rows, norms)?;
        let stays = roof.map(|r| without_roof(&p.loads.cases, r.least.0));
        let of = |b: &BarForces| {
            let own = roof.and_then(|r| r.of(&b.id)).zip(stays.as_ref());
            run(b, &ends, own)
        };
        let runs = forces.bars.iter().map(of).collect();
        Some(Acts { runs, ends })
    }

    pub fn of(&self, id: &str) -> Option<&Run> {
        self.runs.iter().find(|r| r.id == id)
    }
}

/// The ends of a number with those of another that comes on top of it.
fn with(a: Range, b: Range) -> Range {
    [a[0] + b[0], a[1] + b[1]]
}

/// What the roof does at a place of a bar, in the order and with the signs of an [`Act`].
struct Roof {
    all: [Range; 6],
    lasts: [Range; 6],
    full: [Range; 6],
    long: [Range; 6],
    lifts: [Range; 6],
}

impl Roof {
    /// At the place that has the numbers `i` and `j` in the forces of the bar.
    fn at(b: &BroughtBar, (i, j): (usize, usize)) -> Roof {
        let of = |r: &Ranges| -> [Range; 6] {
            let row = |of: &Vec<[Real; 2]>, k: f64| -> Range {
                let [a, b] = [0, 1].map(|e| k * 0.5 * (of[i][e].0 + of[j][e].0));
                [a.min(b), a.max(b)]
            };
            [
                row(&r.n, -1e3),
                row(&r.my, 1e6),
                row(&r.mz, 1e6),
                row(&r.vz, 1e3),
                row(&r.vy, 1e3),
                row(&r.t, 1e6),
            ]
        };
        Roof {
            all: of(&b.all),
            lasts: of(&b.lasts),
            full: of(&b.full),
            long: of(&b.long),
            lifts: of(&b.lifts),
        }
    }
}

impl Act {
    /// With what comes on top of it, `long` being the part of that which acts long.
    fn roofed(&self, by: &[Range; 6], long: &[Range; 6]) -> Act {
        Act {
            n: with(self.n, by[0]),
            m: with(self.m, by[1]),
            side: with(self.side, by[2]),
            v: with(self.v, by[3]),
            v_side: with(self.v_side, by[4]),
            twist: with(self.twist, by[5]),
            n_long: with(self.n_long, long[0]),
            m_long: with(self.m_long, long[1]),
            side_long: with(self.side_long, long[2]),
            ..self.clone()
        }
    }
}

fn run(b: &BarForces, ends: &Ends, roof: Option<(&BroughtBar, &Factors)>) -> Run {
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
        let own = roof.map(|(r, stays)| (Roof::at(r, (i, j)), stays));
        // By what the roof does in all, or by what always lies on it.
        let pushed = |a: Act, by: &dyn Fn(&Roof) -> &[Range; 6]| match &own {
            Some((r, _)) => a.roofed(by(r), &r.lasts),
            None => a,
        };
        let strength = ends.strength.iter().enumerate().map(|(k, f)| {
            let lasts = ends.strength_long[k];
            let a = act(f, lasts, ends.strength_at[k]);
            pushed(a, &|r| if lasts { &r.lasts } else { &r.all })
        });
        // The wind has lifted the roof: what is left of the house, and what the roof does then.
        let lifted = own.as_ref().map(|(r, stays)| {
            let a = act(stays, false, ends.ids.len());
            a.roofed(&r.lifts, &[[0.0; 2]; 6])
        });
        let long = ends.long.iter().map(|f| act(f, true, 0));
        let full = ends.full.iter().map(|f| act(f, false, 0));
        Place {
            at: b.at_mm[i].0,
            strength: strength.chain(lifted).collect(),
            long: long.map(|a| pushed(a, &|r| &r.long)).collect(),
            full: full.map(|a| pushed(a, &|r| &r.full)).collect(),
        }
    });
    Run {
        id: b.id.clone(),
        places: places.collect(),
        free: b.free_mm.iter().map(|f| [f[0].0, f[1].0]).collect(),
        meets: b.meets_mm.iter().map(|m| m.0).collect(),
    }
}
