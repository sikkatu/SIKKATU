// SPDX-License-Identifier: AGPL-3.0-or-later
//! `modal.json` (PR 6.1): how a house sways by itself, in the directory of its run beside
//! `results.json`, which has its hash ([`crate::results`]).
//!
//! Pushed once and left alone, a house swings to and fro in its modes. Each has a frequency of
//! its own and moves a part of the mass of the house: along X, along Y, up, or round the middle
//! of the house. What an earthquake and the gusts of the wind do to a house is told by them.
//!
//! The walls between the columns weigh here and do not stiffen the frame, and its concrete is as
//! soft as after years under its loads: a real house sways several times faster.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::ids::{LcId, Sha256Hex};
use crate::results::{Sway, Sways, Ways};
use crate::units::Real;

/// The name of the file in the directory of a run, and the value of its `format`.
pub const MODAL: &str = "modal.json";
pub const MODAL_FORMAT: &str = "sikkatu-modal";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Modal {
    /// Always `sikkatu-modal`.
    pub format: String,
    pub version: u32,
    /// The hash of all the analysis reads of the project, as in `results.json`.
    pub scheme_hash: Sha256Hex,
    /// All that sways, tonnes, and where its middle is: along X, along Y and up, mm.
    pub total_mass_t: Real,
    pub centre_mm: [Real; 3],
    /// How much of each load case sways with the house.
    pub cases: Vec<CaseMass>,
    /// What sways at each level, from the foundation up.
    pub levels: Vec<LevelMass>,
    /// The slowest first.
    pub modes: Vec<Mode>,
    /// The part of the mass that the modes move together along X and along Y, %, and the least
    /// the norms ask for.
    pub moved_pct: Ways,
    pub need_pct: Real,
    /// Modes slower than the last of these that were counted and not found. Any but none is an
    /// error of the program.
    pub missed: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaseMass {
    pub case: LcId,
    /// In shares of its loads without factors.
    pub share: Real,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LevelMass {
    /// The height of the slabs and beams it is at, mm.
    pub z_mm: Real,
    pub mass_t: Real,
    /// Its middle on the plan, mm.
    pub x_mm: Real,
    pub y_mm: Real,
}

/// A form of free vibration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Mode {
    /// Its number, from 1.
    pub n: u32,
    pub f_hz: Real,
    pub period_s: Real,
    /// The factors of participation along X, along Y and up, t^½, of the form whose shifts
    /// squared times their masses add up to one. A form is as good with the other sign: here its
    /// largest shift is above zero.
    pub gamma: [Real; 3],
    /// The mass that moves in it along X, along Y and up, tonnes and % of all.
    pub eff_mass_t: [Real; 3],
    pub eff_mass_pct: [Real; 3],
    /// The part of what the house resists a turn round its middle with that this form turns, %.
    pub twist_pct: Real,
}

impl Mode {
    /// Whether it turns the house more than it shifts it.
    pub fn twists(&self) -> bool {
        self.twist_pct.0 > self.eff_mass_pct[0].0 + self.eff_mass_pct[1].0
    }
}

impl Modal {
    /// Whether the modes move as much of the house as the norms ask for, and none was missed.
    pub fn enough(&self) -> bool {
        let need = self.need_pct.0;
        self.missed == 0 && self.moved_pct.x.0 >= need && self.moved_pct.y.0 >= need
    }

    /// The few numbers to say first; none without a mode.
    pub fn sways(&self) -> Option<Sways> {
        let most = |of: &dyn Fn(&Mode) -> f64| -> Option<Sway> {
            let mut best: Option<&Mode> = None;
            for m in &self.modes {
                if best.is_none_or(|b| of(m) > of(b)) {
                    best = Some(m);
                }
            }
            best.map(|m| Sway {
                mode: m.n,
                period_s: Real((m.period_s.0 * 100.0).round() / 100.0),
            })
        };
        Some(Sways {
            x: most(&|m| m.eff_mass_pct[0].0)?,
            y: most(&|m| m.eff_mass_pct[1].0)?,
            twist: most(&|m| m.twist_pct.0)?,
            twists_first: self.modes.iter().take(2).any(Mode::twists),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(n: u32, period: f64, pct: [f64; 3], twist: f64) -> Mode {
        Mode {
            n,
            f_hz: Real(1.0 / period),
            period_s: Real(period),
            gamma: [Real(0.0); 3],
            eff_mass_t: [Real(0.0); 3],
            eff_mass_pct: pct.map(Real),
            twist_pct: Real(twist),
        }
    }

    fn modal(modes: Vec<Mode>, x: f64, y: f64) -> Modal {
        Modal {
            format: MODAL_FORMAT.to_string(),
            version: 1,
            scheme_hash: crate::sha256_hex(b""),
            total_mass_t: Real(100.0),
            centre_mm: [Real(0.0); 3],
            cases: Vec::new(),
            levels: Vec::new(),
            modes,
            moved_pct: Ways {
                x: Real(x),
                y: Real(y),
            },
            need_pct: Real(90.0),
            missed: 0,
        }
    }

    #[test]
    fn what_is_said_first() {
        let m = modal(
            vec![
                mode(1, 0.914, [2.0, 80.0, 0.0], 4.0),
                mode(2, 0.866, [81.0, 2.0, 0.0], 1.0),
                mode(3, 0.7, [1.0, 3.0, 0.0], 85.0),
                mode(4, 0.3, [9.0, 9.0, 0.0], 5.0),
            ],
            93.0,
            94.0,
        );
        let s = m.sways().unwrap();
        assert_eq!((s.x.mode, s.x.period_s), (2, Real(0.87)));
        assert_eq!((s.y.mode, s.y.period_s), (1, Real(0.91)));
        assert_eq!((s.twist.mode, s.twist.period_s), (3, Real(0.7)));
        assert!(!s.twists_first && m.enough());
        assert_eq!(modal(Vec::new(), 0.0, 0.0).sways(), None);
    }

    /// A house whose columns all stand at one side turns before it shifts.
    #[test]
    fn a_twist_among_the_first_two_is_said() {
        let of = |modes| modal(modes, 95.0, 95.0).sways().unwrap().twists_first;
        let (shift, twist) = ([80.0, 0.0, 0.0], [10.0, 20.0, 0.0]);
        assert!(of(vec![
            mode(1, 0.9, shift, 5.0),
            mode(2, 0.8, twist, 60.0)
        ]));
        assert!(!of(vec![
            mode(1, 0.9, shift, 5.0),
            mode(2, 0.8, [0.0, 80.0, 0.0], 5.0),
            mode(3, 0.7, twist, 60.0)
        ]));
        // As much of both is no twist.
        assert!(!of(vec![mode(1, 0.9, twist, 30.0)]));
    }

    #[test]
    fn too_little_along_one_way_is_too_little() {
        assert!(!modal(Vec::new(), 89.9, 95.0).enough());
        assert!(!modal(Vec::new(), 95.0, 89.9).enough());
        let mut m = modal(Vec::new(), 90.0, 90.0);
        assert!(m.enough());
        m.missed = 1;
        assert!(!m.enough());
    }
}
