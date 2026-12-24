// SPDX-License-Identifier: AGPL-3.0-or-later
//! How a beam or a column carries a shear force: the strip of concrete between two inclined
//! cracks must not be crushed, and what crosses a crack, the concrete over it and the
//! stirrups, must hold the force that would part it. The longer a crack, the less its
//! concrete carries and the more stirrups it crosses, so the worst one is looked for: its
//! length has a formula, no trial of many is needed.
//!
//! Forces are in N, lengths in mm, strengths in MPa. The shares of the code are those of
//! [`sikkatu_norms::sections::Shear`].

use sikkatu_norms::sections::Shear;

/// The part of a section that carries a shear force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Web {
    pub b: f64,
    /// From the edge pressed to the middle of the bars pulled.
    pub h0: f64,
    /// The strength of concrete in compression and in tension.
    pub rb: f64,
    pub rbt: f64,
    /// The mean stress along the element, a thrust above zero.
    pub along: f64,
}

/// Stirrups: the area of all the legs of one, the step between two and the strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stirrups {
    pub area: f64,
    pub step: f64,
    pub rsw: f64,
}

impl Stirrups {
    /// What they carry by the millimetre of the element.
    pub fn by_mm(&self) -> f64 {
        self.rsw * self.area / self.step
    }
}

/// What a crack takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crack {
    /// Its length along the element.
    pub c: f64,
    pub concrete: f64,
    pub stirrups: f64,
}

impl Crack {
    pub fn force(&self) -> f64 {
        self.concrete + self.stirrups
    }
}

impl Web {
    /// By how much a thrust makes the concrete stronger, over a crack and in the strip between
    /// two, or a pull weaker.
    pub fn helped(&self, by: &Shear) -> f64 {
        if self.along < 0.0 {
            return (1.0 + self.along / (by.tension * self.rbt)).max(0.0);
        }
        let share = self.along / self.rb;
        if share <= by.rise {
            1.0 + share
        } else if share <= by.fall {
            1.0 + by.rise
        } else {
            ((1.0 + by.rise) * (1.0 - share) / (1.0 - by.fall)).max(0.0)
        }
    }

    /// The largest shear force the strip between two cracks takes.
    pub fn strip(&self, by: &Shear) -> f64 {
        by.strip * self.rb * self.b * self.h0 * self.helped(by)
    }

    /// What a crack `c` long takes. Stirrups too weak to count are left out.
    pub fn crack(&self, by: &Shear, s: Option<&Stirrups>, c: f64) -> Crack {
        let unit = self.rbt * self.b * self.h0;
        let share = (by.concrete * self.h0 / c).clamp(by.least, by.most);
        Crack {
            c,
            concrete: share * unit * self.helped(by),
            stirrups: by.stirrups * self.counted(by, s) * c,
        }
    }

    /// The crack that takes the least.
    pub fn weakest(&self, by: &Shear, s: Option<&Stirrups>) -> Crack {
        let (from, to) = (by.from * self.h0, by.to * self.h0);
        let q = by.stirrups * self.counted(by, s);
        // `a/c + q·c` is least where both are equal; between the ends of the range the sum
        // has no other low place, so past them it is at an end.
        let a = by.concrete * self.rbt * self.b * self.h0 * self.h0 * self.helped(by);
        let c = if q > 0.0 { (a / q).sqrt() } else { to };
        self.crack(by, s, c.clamp(from, to))
    }

    /// The largest shear force the web takes with these stirrups.
    pub fn takes(&self, by: &Shear, s: Option<&Stirrups>) -> f64 {
        self.strip(by).min(self.weakest(by, s).force())
    }

    /// What the stirrups must carry by the millimetre for the web to take the force `q`: zero
    /// when the concrete does it, none when the strip is crushed whatever they are.
    pub fn needs(&self, by: &Shear, q: f64) -> Option<f64> {
        if q > self.strip(by) {
            return None;
        }
        if q <= self.weakest(by, None).force() {
            return Some(0.0);
        }
        let (h0, k) = (self.h0, by.stirrups);
        let a = by.concrete * self.rbt * self.b * h0 * h0 * self.helped(by);
        // The least of `a/c + k·w·c` is `2·√(a·k·w)` at `√(a/(k·w))`; past an end of the
        // range, the sum at that end.
        let free = q * q / (4.0 * a * k);
        let c = (a / (k * free)).sqrt();
        let (from, to) = (by.from * h0, by.to * h0);
        let w = if c < from {
            (q - a / from) / (k * from)
        } else if c > to {
            (q - a / to) / (k * to)
        } else {
            free
        };
        Some(w.max(by.counted * self.rbt * self.b))
    }

    /// The widest step of stirrups that count at the force `q`: a crack between two of them
    /// would meet none.
    pub fn widest_step(&self, q: f64) -> f64 {
        if q > 0.0 {
            self.rbt * self.b * self.h0 * self.h0 / q
        } else {
            f64::INFINITY
        }
    }

    fn counted(&self, by: &Shear, s: Option<&Stirrups>) -> f64 {
        let w = s.map_or(0.0, Stirrups::by_mm);
        // The need of the last line of `needs` must count: it is the bound itself.
        if w >= by.counted * self.rbt * self.b * (1.0 - 1e-12) {
            w
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_norms::package;

    fn by() -> Shear {
        package("sp-ru").unwrap().sections().shear.clone()
    }

    fn near(a: f64, b: f64) {
        assert!(
            (a - b).abs() <= 1e-9 * a.abs().max(b.abs()),
            "{a} is not {b}"
        );
    }

    const B25: Web = Web {
        b: 300.0,
        h0: 460.0,
        rb: 14.5,
        rbt: 1.05,
        along: 0.0,
    };

    /// Without stirrups the longest crack is the worst; the strip is far stronger.
    #[test]
    fn concrete_alone() {
        let by = by();
        near(B25.strip(&by), 0.3 * 14.5 * 300.0 * 460.0);
        let c = B25.weakest(&by, None);
        near(c.c, 920.0);
        near(c.force(), 0.75 * 1.05 * 300.0 * 460.0);
        // A crack shorter than the code looks at has no more than the most.
        near(B25.crack(&by, None, 100.0).concrete, 2.5 * 1.05 * 138_000.0);
        assert_eq!(B25.needs(&by, 100e3), Some(0.0));
        assert_eq!(B25.needs(&by, 700e3), None);
    }

    /// Two legs of 8 mm every 150 mm, by hand: `Asw` 100.5 mm², `Rsw` 300 MPa, so 201 N/mm.
    #[test]
    fn stirrups_by_hand() {
        let by = by();
        let s = Stirrups {
            area: 2.0 * core::f64::consts::FRAC_PI_4 * 64.0,
            step: 150.0,
            rsw: 300.0,
        };
        let q = 300.0 * 32.0 * core::f64::consts::PI / 150.0;
        near(s.by_mm(), q);
        let a: f64 = 1.5 * 1.05 * 300.0 * 460.0 * 460.0;
        let c = (a / (0.75 * q)).sqrt();
        assert!(460.0 < c && c < 920.0);
        near(B25.weakest(&by, Some(&s)).c, c);
        near(B25.takes(&by, Some(&s)), 2.0 * (a * 0.75 * q).sqrt());
        // No crack takes less.
        for k in 0..=100 {
            let c = 460.0 * (1.0 + f64::from(k) / 100.0);
            let least = B25.takes(&by, Some(&s)) * (1.0 - 1e-12);
            assert!(B25.crack(&by, Some(&s), c).force() >= least);
        }
        near(B25.widest_step(150e3), 1.05 * 300.0 * 460.0 * 460.0 / 150e3);
    }

    /// Stirrups as strong as they need to be carry the force, whatever it is; weaker ones do
    /// not.
    #[test]
    fn what_is_needed_carries() {
        let by = by();
        for along in [-0.8, 0.0, 2.0, 8.0, 12.0] {
            let web = Web { along, ..B25 };
            for k in 1..60 {
                let q = 10e3 * f64::from(k);
                let Some(w) = web.needs(&by, q) else {
                    assert!(q > web.strip(&by));
                    continue;
                };
                let with = |w: f64| Stirrups {
                    area: w,
                    step: 1.0,
                    rsw: 1.0,
                };
                assert!(
                    web.takes(&by, Some(&with(w))) >= q * (1.0 - 1e-9),
                    "{along} {q}"
                );
                if w > 0.0 {
                    let less = web.takes(&by, Some(&with(0.99 * w)));
                    assert!(less < q, "{along} {q}: {less}");
                }
            }
        }
    }

    /// A thrust helps up to a point, a pull never does.
    #[test]
    fn a_force_along_the_element() {
        let by = by();
        let k = |along: f64| Web { along, ..B25 }.helped(&by);
        near(k(0.0), 1.0);
        near(k(0.1 * 14.5), 1.1);
        near(k(0.5 * 14.5), 1.25);
        near(k(0.75 * 14.5), 0.625);
        near(k(0.9 * 14.5), 0.25);
        near(k(14.5) + 1.0, 1.0);
        near(k(-1.05), 0.5);
        near(k(-3.0) + 1.0, 1.0);
        // The strip between two cracks too.
        let pressed = Web { along: 1.45, ..B25 };
        near(pressed.strip(&by), 1.1 * B25.strip(&by));
    }
}
