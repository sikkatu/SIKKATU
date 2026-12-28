// SPDX-License-Identifier: AGPL-3.0-or-later
//! How much of its strength a section needs for the forces at a place of it: of timber by SP 64,
//! of thin-walled steel by SP 16, elastic.

use sikkatu_model::rafters::{RafterKind, Why};

use super::data::{rules, Profile};

/// How long the loads of a combination last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasts {
    Always,
    Snow,
    Wind,
    Short,
}

/// The forces at a place, N and N mm: a pull is above zero, a moment that sags too.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Force {
    pub n: f64,
    pub v: f64,
    pub my: f64,
    pub mz: f64,
}

/// What keeps a member from buckling: its length between supports, that between what holds it
/// aside, and that of its lower edge where it is pressed, which battens do not hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Free {
    pub up: f64,
    pub aside: f64,
    pub below: f64,
}

/// What a frame is made of and where: the strength of timber under a hot roof is less.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stuff {
    pub kind: RafterKind,
    pub hot: bool,
}

/// How much is left of the strength of a member pressed along it, by how slender it is.
fn buckles(s: Stuff, l: f64, strong: f64) -> f64 {
    let r = rules();
    match s.kind {
        RafterKind::Timber => {
            let t = &r.timber.stable;
            if l <= t.limit {
                1.0 - t.a * (l / 100.0) * (l / 100.0)
            } else {
                t.big / (l * l)
            }
        }
        // SP 16, 7.1.3, sections of the type "c".
        RafterKind::Steel => {
            let x = l * (strong / r.steel.e_mpa).sqrt();
            if x < 0.4 {
                return 1.0;
            }
            let d = 9.87 * (1.0 - 0.04 + 0.14 * x) + x * x;
            let f = 0.5 * (d - (d * d - 39.48 * x * x).sqrt()) / (x * x);
            f.min(7.6 / (x * x)).min(1.0)
        }
    }
}

impl Stuff {
    fn lasts(self, l: Lasts) -> f64 {
        let t = &rules().timber.lasts;
        match l {
            Lasts::Always => t.always,
            Lasts::Snow => t.snow,
            Lasts::Wind => t.wind,
            Lasts::Short => t.short,
        }
    }

    /// The share of the strength of timber that is left; of steel all of it.
    pub fn share(self, l: Lasts) -> f64 {
        match (self.kind, self.hot) {
            (RafterKind::Steel, _) => 1.0,
            (_, true) => self.lasts(l) * rules().timber.hot,
            (_, false) => self.lasts(l),
        }
    }

    pub fn e(self) -> f64 {
        match self.kind {
            RafterKind::Timber => rules().timber.e_mpa,
            RafterKind::Steel => rules().steel.e_mpa,
        }
    }

    pub fn g(self) -> f64 {
        match self.kind {
            RafterKind::Timber => rules().timber.g_mpa,
            RafterKind::Steel => rules().steel.g_mpa,
        }
    }

    pub fn density(self) -> f64 {
        match self.kind {
            RafterKind::Timber => rules().timber.density_kg_m3,
            RafterKind::Steel => rules().steel.density_kg_m3,
        }
    }

    /// The part of the strength of `p` the force `f` needs, and in what way; `notch` is how deep
    /// the member is cut there from below, or how much of its upper corner is cut off.
    pub fn used(self, p: &Profile, f: &Force, l: Lasts, free: &Free, notch: f64) -> (f64, Why) {
        let r = rules();
        let share = self.share(l);
        let strong = p.strong * share;
        let (iy, iz) = ((p.iy / p.area).sqrt(), (p.iz / p.area).sqrt());
        let press = (-f.n).max(0.0);
        let pull = f.n.max(0.0);
        // Hogging presses the lower edge, that may go aside; what lies on the member holds the
        // upper one.
        let low = f.my < 0.0;
        let edge = if low { free.below } else { free.aside };
        let bend = match self.kind {
            RafterKind::Timber => {
                let turns = r.timber.turns(p.made.b_mm, p.high, edge, low);
                let left = 1.0 - notch / p.high;
                let phi = buckles(self, free.up / iy, strong);
                // A pressed member that bends bends the more.
                let more = 1.0 - press / (phi * strong * p.area);
                if more <= 0.05 {
                    return (9.0, Why::Bend);
                }
                let my = f.my.abs() / (more * p.wy * left * left) / turns;
                let across = my + f.mz.abs() / p.wz;
                let along =
                    press / p.area / strong + pull / (p.area * left) / (r.timber.pull_mpa * share);
                along + across / strong
            }
            RafterKind::Steel => {
                let left = 1.0 - notch / p.high;
                let slender = (free.up / iy).max(free.aside / iz);
                let phi = buckles(self, slender, p.strong);
                let turns = if p.made.n > 1 || p.made.tube {
                    // A box does not turn over.
                    1.0
                } else {
                    // Where a moment changes its sign it presses no edge for long.
                    let edge = edge.max(p.high);
                    let a = 1.54 * p.it / p.iz * (edge / p.high) * (edge / p.high);
                    let k = 1.6 + 0.08 * a;
                    let e = r.steel.e_mpa / p.strong;
                    let q = p.high / edge;
                    // A channel is loaded beside its middle.
                    let own = if p.made.flange_mm.is_some() { 1.0 } else { 0.7 };
                    let one = own * k * p.iz / p.iy * q * q * e;
                    let one = if one > 0.85 {
                        (0.68 + 0.21 * one).min(1.0)
                    } else {
                        one
                    };
                    let least = if low { r.steel.turns_held } else { 0.0 };
                    one.max(least)
                };
                press / (phi * p.area) / p.strong
                    + pull / p.area / p.strong
                    + f.my.abs() / (turns * p.wy * left * left) / p.strong
                    + f.mz.abs() / p.wz / p.strong
            }
        };
        let shear = match self.kind {
            RafterKind::Timber => {
                let left = 1.0 - notch / p.high;
                f.v.abs() / (p.web * left) / (r.timber.shear_mpa * share)
            }
            RafterKind::Steel => {
                let left = 1.0 - notch / p.high;
                f.v.abs() / (p.web * left) / (0.58 * p.strong)
            }
        };
        if shear > bend {
            (shear, Why::Shear)
        } else {
            (bend, Why::Bend)
        }
    }

    /// The part of the strength of timber pressed across its grain by `n` on `area`; steel
    /// feels nothing of it.
    pub fn crush(self, n: f64, area: f64, l: Lasts) -> f64 {
        match self.kind {
            RafterKind::Timber => {
                let strong = rules().timber.crush_across_mpa * self.share(l);
                n.max(0.0) / area / strong
            }
            RafterKind::Steel => 0.0,
        }
    }

    /// A post `long` between its ends pressed by `n`.
    pub fn post(self, p: &Profile, n: f64, l: Lasts, long: f64, most: f64) -> (f64, Why) {
        let i = (p.iy.min(p.iz) / p.area).sqrt();
        let slender = long / i;
        let strong = p.strong * self.share(l);
        let phi = buckles(self, slender, p.strong);
        let used = n.max(0.0) / (phi * p.area * strong);
        let thin = slender / most;
        if thin > used {
            (thin, Why::Slender)
        } else {
            (used, Why::Bend)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::rafters::PartKind;

    const COLD: Stuff = Stuff {
        kind: RafterKind::Timber,
        hot: false,
    };

    fn board(k: usize) -> Profile {
        rules().sections(RafterKind::Timber, PartKind::Rafter)[k].clone()
    }

    /// A board 50 x 200 under 2.5 kN m of snow: 2.5e6 / 333333 = 7.5 MPa of 19.5 * 0.66.
    #[test]
    fn a_board_that_bends() {
        let p = board(3);
        assert_eq!((p.side, p.high), (50.0, 200.0));
        let free = Free {
            up: 3_000.0,
            aside: 340.0,
            below: 3_000.0,
        };
        let f = Force {
            my: 2.5e6,
            v: 3_000.0,
            ..Force::default()
        };
        let (used, why) = COLD.used(&p, &f, Lasts::Snow, &free, 0.0);
        assert!((used - 7.5 / (19.5 * 0.66)).abs() < 1e-6, "{used}");
        assert_eq!(why, Why::Bend);
        // Cut to three quarters of its height over a support it has nine sixteenths of it.
        let (cut, _) = COLD.used(&p, &f, Lasts::Snow, &free, 50.0);
        assert!((cut - used * 16.0 / 9.0).abs() < 1e-6);
        // Pressed by 10 kN as well: slender 3000 / 57.7 = 52, 0.784 of its strength.
        let g = Force { n: -10_000.0, ..f };
        let (pressed, _) = COLD.used(&p, &g, Lasts::Snow, &free, 0.0);
        let l: f64 = 3_000.0 / (200.0 / 12f64.sqrt());
        let phi = 1.0 - 0.8 * (l / 100.0) * (l / 100.0);
        let r = 19.5 * 0.66;
        let want = 1.0 / r + 7.5 / r / (1.0 - 1.0 / (phi * r));
        assert!((pressed - want).abs() < 1e-6, "{pressed} {want}");
    }

    #[test]
    fn a_post_that_is_pressed() {
        // 100 x 100, 2.4 m: slender 83, 3000 / 83^2 = 0.434 of 19.5 * 0.66 MPa over 100 cm2.
        let p = rules().sections(RafterKind::Timber, PartKind::Post)[0].clone();
        let (used, why) = COLD.post(&p, 20_000.0, Lasts::Snow, 2_400.0, 120.0);
        let l: f64 = 2_400.0 / (100.0 / 12f64.sqrt());
        let own = 20_000.0 / (3000.0 / (l * l) * 10_000.0 * 19.5 * 0.66);
        assert!(own < l / 120.0);
        assert!((used - l / 120.0).abs() < 1e-9 && why == Why::Slender);
    }

    /// SP 16, 7.1.3, by hand for sections of the type "c": at a slenderness of 1 the number d is
    /// 9.87 * 1.1 + 1 = 11.857, and half of 11.857 - sqrt(11.857^2 - 39.48) is 0.901.
    #[test]
    fn steel_buckles_as_the_code_says() {
        let steel = Stuff {
            kind: RafterKind::Steel,
            hot: true,
        };
        let e = rules().steel.e_mpa;
        for (x, want) in [(0.3, 1.0), (1.0, 0.901), (2.6, 0.635), (5.0, 0.289)] {
            let got = buckles(steel, x * (e / 227.0f64).sqrt(), 227.0);
            assert!((got - want).abs() < 0.001, "{x}: {got} for {want}");
        }
    }
}
