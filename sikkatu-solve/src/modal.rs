// SPDX-License-Identifier: AGPL-3.0-or-later
//! How a house sways by itself (PR 6.1): its forms of free vibration ([`crate::modes`]) with its
//! mass ([`crate::mass`]), and what part of the mass each of them moves.
//!
//! * The scheme is the one of the forces, as stiff and on the same piles. The walls between the
//!   columns are not in it: they weigh and do not hold.
//! * The norm package says how many forms count: as many as move nine tenths of the mass along X
//!   and along Y, and all that move more than a twentieth of it. So the search goes on until less
//!   than a twentieth is left for the forms not found.
//! * A form turns the house by what it moves round the upright line through the middle of the
//!   mass, beside all that a turn as of one piece would move.

use sikkatu_model::modal::{CaseMass, LevelMass, Modal, Mode, MODAL_FORMAT};
use sikkatu_model::results::{Ways, VERSION};
use sikkatu_model::{Project, Real, Sha256Hex};
use sikkatu_norms::Vibration;

use crate::house::{House, Unfit};
use crate::mass::{mass, Mass};
use crate::modes::{Form, Forms};
use crate::scheme::V3;
use crate::statics::Structure;

/// A house in its forms of free vibration.
pub struct Swaying {
    pub mass: Mass,
    /// The middle of the mass, mm.
    pub centre: V3,
    pub found: Forms,
}

/// What a form moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moves {
    /// The factors of participation along X, along Y and up, t^½: their squares are masses.
    pub gamma: V3,
    /// Of what the house resists a turn round the upright line through its middle, the share
    /// that this form turns.
    pub twist: f64,
}

impl Swaying {
    pub fn new(
        house: &House,
        structure: &Structure,
        p: &Project,
        rule: &Vibration,
    ) -> Result<Swaying, Unfit> {
        let mass = mass(house, p, rule);
        let mut found = None;
        for count in &rule.counts {
            let forms = structure.forms(&mass.at, *count);
            let forms = forms.map_err(|e| Unfit::Broken(format!("{e:?}")))?;
            let all: f64 = mass.at.iter().sum();
            let left = [0, 1].map(|k| 1.0 - forms.moved(&mass.at, k) / all);
            let whole = forms.missed == 0 && forms.all;
            found = Some(forms);
            if whole || left.iter().all(|l| *l <= rule.each.min(1.0 - rule.enough)) {
                break;
            }
        }
        let centre = middle(&house.scheme.joints, &mass.at);
        Ok(Swaying {
            mass,
            centre,
            found: found.ok_or_else(|| Unfit::Broken("no number of forms".to_string()))?,
        })
    }

    /// What the form moves of the house whose joints stand `at`.
    pub fn moves(&self, at: &[V3], form: &Form) -> Moves {
        let [x, y, _] = self.centre;
        let mut gamma = [0.0; 3];
        let (mut turned, mut whole) = (0.0, 0.0);
        for ((joint, s), m) in at.iter().zip(&form.shifts).zip(&self.mass.at) {
            for (to, v) in gamma.iter_mut().zip(s) {
                *to += m * v;
            }
            let (dx, dy) = (joint[0] - x, joint[1] - y);
            turned += m * (dx * s[1] - dy * s[0]);
            whole += m * (dx * dx + dy * dy);
        }
        let twist = if whole > 0.0 {
            turned * turned / whole
        } else {
            0.0
        };
        Moves { gamma, twist }
    }

    /// `modal.json` of the house.
    pub fn file(&self, at: &[V3], rule: &Vibration, scheme: &Sha256Hex) -> Modal {
        let all: f64 = self.mass.at.iter().sum();
        let pct = |part: f64| near(100.0 * part / all, 100.0);
        let mut modes = Vec::new();
        for (i, form) in self.found.forms.iter().enumerate() {
            let hz = form.hz();
            let Moves { gamma, twist } = self.moves(at, form);
            modes.push(Mode {
                n: i as u32 + 1,
                f_hz: near(hz, 1e4),
                period_s: near(1.0 / hz, 1e4),
                gamma: gamma.map(|g| near(g, 1e3)),
                eff_mass_t: gamma.map(|g| near(g * g, 1e3)),
                eff_mass_pct: gamma.map(|g| pct(g * g)),
                twist_pct: near(100.0 * twist, 100.0),
            });
        }
        let moved = [0, 1].map(|k| pct(self.found.moved(&self.mass.at, k)));
        let cases = self.mass.cases.iter().map(|c| CaseMass {
            case: c.case.clone(),
            share: near(c.share, 1e6),
        });
        Modal {
            format: MODAL_FORMAT.to_string(),
            version: VERSION,
            scheme_hash: scheme.clone(),
            total_mass_t: near(all, 1e3),
            centre_mm: self.centre.map(|v| near(v, 1.0)),
            cases: cases.collect(),
            levels: self.levels(at),
            modes,
            moved_pct: Ways {
                x: moved[0],
                y: moved[1],
            },
            need_pct: near(100.0 * rule.enough, 100.0),
            missed: self.found.missed as u64,
        }
    }

    /// What sways at each height, from the lowest up.
    fn levels(&self, at: &[V3]) -> Vec<LevelMass> {
        let heavy = || at.iter().zip(&self.mass.at).filter(|(_, m)| **m > 0.0);
        let mut heights: Vec<f64> = heavy().map(|(j, _)| j[2]).collect();
        heights.sort_by(f64::total_cmp);
        heights.dedup();
        let of = |z: f64| {
            let (mut t, mut x, mut y) = (0.0, 0.0, 0.0);
            for (j, m) in heavy().filter(|(j, _)| j[2] == z) {
                (t, x, y) = (t + m, x + m * j[0], y + m * j[1]);
            }
            LevelMass {
                z_mm: near(z, 1.0),
                mass_t: near(t, 1e3),
                x_mm: near(x / t, 1.0),
                y_mm: near(y / t, 1.0),
            }
        };
        heights.into_iter().map(of).collect()
    }
}

/// The middle of the masses at the joints.
fn middle(at: &[V3], mass: &[f64]) -> V3 {
    let all: f64 = mass.iter().sum();
    let of = |k: usize| at.iter().zip(mass).map(|(j, m)| j[k] * m).sum::<f64>() / all;
    [of(0), of(1), of(2)]
}

/// Rounded, and never minus zero.
fn near(v: f64, step: f64) -> Real {
    Real((v * step).round() / step + 0.0)
}
