// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of a column (PR 5.2).
//!
//! The same number of equal bars at every side: such a cage cannot be put in the wrong way
//! round. Under each combination and at each place between the beams the section must hold the
//! thrust with both moments, each no less than a thrust set aside by accident gives and larger
//! by what the column bends under it. How much it bends depends on its bars, so every cage is
//! judged with its own stiffness.

use sikkatu_model::design::Mistake;
use sikkatu_norms::details::Details;
use sikkatu_norms::sections::Shear;
use sikkatu_norms::{Duration, NormPackage};

use crate::acts::{largest, Act, Place, Range, Run};
use crate::beam::worse;
use crate::crack::as_made;
use crate::practice::{area, practice, Shop, TieBar};
use crate::rod::radius;
use crate::section::{materials, Forces, Section};
use crate::shape::{Bar, Shape};
use crate::shear::{Stirrups, Web};

/// The bars of a column: so many at each side, those of the corners among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cage {
    pub side: u32,
    pub d: i64,
}

impl Cage {
    pub fn count(&self) -> u32 {
        4 * (self.side - 1)
    }

    /// The area of all the bars, mm².
    pub fn steel(&self) -> f64 {
        f64::from(self.count()) * area(self.d as f64)
    }
}

/// The foundation a column stands in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Base<'a> {
    /// From its top down to the bars along its bottom, mm: those of the column stand on them.
    pub deep: f64,
    pub concrete: &'a str,
}

/// How the bars of a column stand in the foundation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Foot {
    Straight,
    /// Those in the corners turn along the sides, so far at the least and at the most.
    Turned {
        leg: [f64; 2],
        /// Past the bars in the next corners: every second one stands a thickness higher.
        past: bool,
    },
}

/// A column to be reinforced.
pub struct Post<'a> {
    pub run: &'a Run,
    pub base: Option<Base<'a>>,
    /// Its sides along X and along Y.
    pub sides: [f64; 2],
    /// All of it, from its foot to its top.
    pub length: f64,
    /// The heights of its storeys between the middles of the beams, by [`Run::free`].
    pub storeys: Vec<f64>,
    /// The class of its concrete.
    pub concrete: &'a str,
}

/// What the columns are judged with.
pub struct Judge<'a> {
    pub norms: &'a dyn NormPackage,
    /// The class of the bars.
    pub rebar: &'a str,
    pub tie: &'a TieBar,
    /// The concrete over the stirrups.
    pub over: f64,
}

/// Where and by how much a part is used the most.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Worst {
    pub used: f64,
    /// From its start, mm.
    pub at: f64,
    pub combination: usize,
    pub forces: Forces,
}

/// What a cage gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub cage: Cage,
    /// The step of the stirrups, and along a lap and next to the beams.
    pub step: i64,
    pub dense: i64,
    pub strength: Worst,
    pub shear: Worst,
    /// The most a moment grew by, and the slenderness.
    pub grown: f64,
    pub slender: f64,
}

/// One of the two ways a column bends, for the moment that grows as it does.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    /// The section across the way it bends, and along it.
    pub b: f64,
    pub h: f64,
    /// Of the bars about its middle, mm⁴, and how far the two outer rows are apart.
    pub steel_i: f64,
    pub arm: f64,
}

impl Way {
    /// The moment `m` with the thrust `n`, larger by what a column `height` high bends under
    /// it, and by how much it grew; none when the thrust alone bends it without an end. `e` are
    /// the moduli of concrete and steel, `long` the thrust and the moment that act long.
    pub fn grown(
        &self,
        d: &Details,
        e: [f64; 2],
        height: f64,
        n: f64,
        m: f64,
        long: [f64; 2],
    ) -> Option<(f64, f64)> {
        if n <= 0.0 {
            return Some((m, 1.0));
        }
        let aside = (height / d.aside.height)
            .max(self.h / d.aside.depth)
            .max(d.aside.mm);
        let e0 = (m / n).max(aside);
        // The moments about the bars least pressed, of all the loads and of what acts long.
        let all = n * e0 + n * self.arm / 2.0;
        let lasts = long[1] + long[0].max(0.0) * self.arm / 2.0;
        let phi = (1.0 + lasts / all).min(d.sway.long_most);
        let delta = (e0 / self.h).clamp(d.sway.least, d.sway.most);
        let i = self.b * self.h * self.h * self.h / 12.0;
        let stiff =
            d.sway.kb / (phi * (d.sway.add + delta)) * e[0] * i + d.sway.ks * e[1] * self.steel_i;
        let l0 = d.height.share * height;
        let most = core::f64::consts::PI * core::f64::consts::PI * stiff / (l0 * l0);
        (n < most).then(|| {
            let eta = 1.0 / (1.0 - n / most);
            (n * e0 * eta, eta)
        })
    }
}

/// A place of a column with what it bears there, to see what more it can.
#[derive(Clone, Debug)]
pub struct Stem {
    section: Section,
    /// By the combinations, in the order they have at every place of a column.
    pub bears: Vec<Bears>,
}

/// What a place of a column bears under a combination.
#[derive(Clone, Copy, Debug)]
pub struct Bears {
    /// The least and the most thrust.
    n: Range,
    /// The most of it as a part of the most there is.
    pub part: f64,
    /// The moments along X and along Y, and the largest ones it holds with that thrust.
    pub m: [f64; 2],
    holds: [f64; 2],
}

impl Stem {
    fn new(section: Section, acts: &[Act]) -> Stem {
        let most = acts.iter().map(|a| a.n[1]).fold(1.0, f64::max);
        let of = |a: &Act| Bears {
            n: a.n,
            part: (a.n[1] / most).max(0.0),
            m: [largest(a.side), largest(a.m)],
            holds: [0, 1].map(|k| Self::most(&section, k, a.n)),
        };
        Stem {
            bears: acts.iter().map(of).collect(),
            section,
        }
    }

    /// The largest moment along the axis `k` a section holds, whatever the thrust of `n` is.
    fn most(section: &Section, k: usize, n: Range) -> f64 {
        let to = [[1.0, 0.0], [0.0, 1.0]][k];
        let of = |n: f64| section.most(n, to).map_or(0.0, |m| m.m);
        of(n[0]).min(of(n[1]))
    }

    /// The largest moment along the axis `k` it holds with `times` the thrust of the combination
    /// `i`.
    pub fn takes(&self, k: usize, times: f64, i: usize) -> f64 {
        let b = &self.bears[i];
        match times == 1.0 {
            true => b.holds[k],
            false => Self::most(&self.section, k, b.n.map(|n| n * times)),
        }
    }

    /// How much of its strength is used by what it bears.
    pub fn used(&self) -> f64 {
        let ends = self.bears.iter().map(|b| (b.n, b.m));
        let all = ends.reduce(|(n, m), (p, q)| {
            let n = [n[0].min(p[0]), n[1].max(p[1])];
            (n, [m[0].max(q[0]), m[1].max(q[1])])
        });
        let (n, [my, mx]) = all.unwrap_or_default();
        let of = |n: f64| self.section.used(&Forces { n, mx, my });
        of(n[0]).max(of(n[1]))
    }
}

/// The largest of `steps` no larger than `most`; the least of them when all are.
pub fn step_under(steps: &[i64], most: f64) -> i64 {
    let fits = steps.iter().filter(|s| **s as f64 <= most);
    fits.max().or(steps.iter().min()).copied().unwrap_or(100)
}

impl Judge<'_> {
    /// From the face of the concrete to the middle of a bar in a corner of the stirrups.
    pub fn edge(&self, d: i64) -> f64 {
        let thick = practice().spacer_mm.ribs * d as f64;
        self.over + self.tie.d + thick / 2.0 + self.tie.sits(self.norms.details(), d)
    }

    /// The concrete over the upper ends of the bars.
    pub fn top(&self, d: i64) -> f64 {
        self.over.max(d as f64)
    }

    /// The radius of the bends of a bar.
    pub fn radius(&self, d: i64) -> f64 {
        radius(d as f64, self.norms.details().mandrel(d as f64, true))
    }

    /// How far the end of a bar in a corner may go along a side of the column: to the bar in the
    /// next corner, and past it.
    fn sideways(&self, p: &Post, c: Cage) -> [f64; 2] {
        let thick = practice().spacer_mm.ribs * c.d as f64;
        let side = p.sides[0].min(p.sides[1]);
        let near = (side - 2.0 * self.edge(c.d)) / f64::from(c.side - 1);
        [near - thick - 5.0, side - self.edge(c.d) - self.over]
    }

    /// How the bars stand in the foundation; none when it is too thin for them. They go into it
    /// as far as their strength is used at the foot; where there is no room for that, as far as
    /// the code asks: for the share of them the section needs there (10.3.25).
    pub fn foot(&self, p: &Post, c: Cage) -> Option<Foot> {
        let Some(base) = &p.base else {
            return Some(Foot::Straight);
        };
        let stands = |used: f64| self.footed(p, c, base, used);
        stands(self.used_at(p, c, false)).or_else(|| stands(self.needed_at(p, c, false)))
    }

    /// The same for bars pulled and pressed to the share `used` of their strength.
    fn footed(&self, p: &Post, c: Cage, base: &Base, used: f64) -> Option<Foot> {
        let (own, rules) = (&practice().bars, self.norms.details());
        let (d, r) = (c.d as f64, self.radius(c.d));
        let thick = practice().spacer_mm.ribs * d;
        let whole = self.whole_length(d, base.concrete);
        let (needs, pressed) = (
            rules.anchored(d, whole, used),
            rules.pressed(d, whole, used),
        );
        let holds = base.deep - thick / 2.0 >= needs.max(pressed);
        // Those between the corners are straight.
        if c.side > 2 && !holds {
            return None;
        }
        let least = (own.leg_bars * d).max(own.leg_mm);
        let [near, far] = self.sideways(p, c);
        // A leg passes over the bend of the bar in the next corner when that is round enough.
        let over = r >= 4.0 * thick;
        for (most, past) in [(near, false), (far, true)] {
            let has = base.deep - thick / 2.0 - if past { thick } else { 0.0 };
            // A bend is shorter than the corner it cuts off.
            let leg = (needs - has + (2.0 - core::f64::consts::FRAC_PI_2) * r).max(least);
            if (over || !past) && leg <= most && has - r >= pressed {
                let leg = [leg, most];
                return Some(Foot::Turned { leg, past });
            }
        }
        holds.then_some(Foot::Straight)
    }

    /// How much shorter the bars may end than under the roof; none when its beams are too low
    /// for them, reckoned as those of [`Judge::foot`]. They are straight there: the bars of the
    /// beams turn down between them.
    pub fn head(&self, p: &Post, c: Cage) -> Option<f64> {
        /// A bar that is long enough may be shorter by this, mm.
        const ROOM: f64 = 60.0;
        let (d, r) = (c.d as f64, self.norms.details());
        let has = self.under_roof(p, c.d);
        // Nothing bends the end of a column that no beam meets.
        if has <= 0.0 {
            return Some(0.0);
        }
        let whole = self.whole_length(d, p.concrete);
        let room = |used: f64| {
            let needs = r.anchored(d, whole, used);
            (has >= needs).then(|| (has - needs).min(ROOM))
        };
        room(self.used_at(p, c, true)).or_else(|| room(self.needed_at(p, c, true)))
    }

    /// From under the beams of the roof up to the concrete over the bars.
    fn under_roof(&self, p: &Post, d: i64) -> f64 {
        let soffit = p.run.free.last().map_or(0.0, |f| f[1]);
        p.length - self.top(d) - soffit
    }

    fn bars(&self, p: &Post, c: Cage) -> Vec<Bar> {
        let e = self.edge(c.d);
        let [x, y] = p.sides.map(|s| s / 2.0 - e);
        let k = c.side - 1;
        let mut out = Vec::new();
        for i in 0..c.side {
            for j in 0..c.side {
                if i % k == 0 || j % k == 0 {
                    let at = |v: f64, i: u32| -v + 2.0 * v * f64::from(i) / f64::from(k);
                    out.push(Bar {
                        x: at(x, i),
                        y: at(y, j),
                        area: area(c.d as f64),
                    });
                }
            }
        }
        out
    }

    /// The cages of a diameter that fit into the column by the rules for their place and their
    /// least and most, the lighter first.
    pub fn cages(&self, p: &Post, d: i64) -> Vec<Cage> {
        let r = self.norms.details();
        let whole = p.sides[0] * p.sides[1];
        let slender = self.slender(p);
        let own = &practice().column;
        let least = (r.least.all_round * r.least.at(slender)).max(own.least_pct);
        let thin = (d as f64) < r.frame.column_mm;
        (2..=6)
            .map(|side| Cage { side, d })
            .filter(|c| {
                let between = p
                    .sides
                    .map(|s| (s - 2.0 * self.edge(d)) / f64::from(c.side - 1));
                let near = between.iter().fold(f64::INFINITY, |a, v| a.min(*v));
                // As a bar is drawn that touches the two sides of the stirrup.
                let edge = self.over + self.tie.d + d as f64 / 2.0;
                let wide = p.sides[0].max(p.sides[1]);
                let far = (wide - 2.0 * edge) / f64::from(c.side - 1);
                let pct = 100.0 * c.steel() / whole;
                !thin
                    && near - d as f64 >= r.gap.upright.max(own.gap_mm).max(d as f64)
                    && far <= r.far.across_mm
                    && (least..=own.most_pct).contains(&pct)
            })
            .collect()
    }

    /// The slenderness `l0/i` of its highest storey about its thinner side.
    pub fn slender(&self, p: &Post) -> f64 {
        let r = self.norms.details();
        let high = p.storeys.iter().fold(0.0f64, |a, h| a.max(*h));
        let i = p.sides[0].min(p.sides[1]) / 12f64.sqrt();
        r.height.share * high / i
    }

    /// The least the stirrups must stand to hold the bars, and along a lap.
    fn steps(&self, p: &Post, c: Cage) -> [i64; 2] {
        let r = self.norms.details();
        let d = c.d as f64;
        let face = f64::from(c.side) * area(d) / (p.sides[0] * p.sides[1]);
        let most = match 100.0 * face > r.held.heavy_pct {
            true => (r.held.heavy_bars * d).min(r.held.heavy_mm),
            false => (r.held.bars * d).min(r.held.mm),
        };
        let steps = &practice().steps_mm;
        let step = step_under(steps, most.min(p.sides[0]).min(p.sides[1]));
        [step, step_under(steps, r.frame.lap_bars * d).min(step)]
    }

    /// How the column stands with a cage; none when it does not hold, and when the foundation or
    /// the beams of the roof do not hold its bars.
    pub fn held(&self, p: &Post, c: Cage) -> Option<Held> {
        self.stands(p, c)
            .filter(|h| h.strength.used <= 1.0 && h.shear.used <= 1.0)
            .filter(|_| self.foot(p, c).is_some() && self.head(p, c).is_some())
    }

    /// How its first or its last section takes the forces there with a share of its bars.
    fn at_end(&self, p: &Post, c: Cage, last: bool, share: f64) -> Option<f64> {
        let n = if last {
            p.run.places.len().max(1) - 1
        } else {
            0
        };
        let sections = self.sections(p, c, share)?;
        let held = self.under(p, c, &sections, |q| &q.strength, |i| i == n)?;
        Some(held.strength.used)
    }

    /// How much of the strength of its first or of its last section is used.
    fn used_at(&self, p: &Post, c: Cage, last: bool) -> f64 {
        self.at_end(p, c, last, 1.0).map_or(1.0, |u| u.min(1.0))
    }

    /// The least share of its bars with which its first or its last section holds; no less than
    /// concrete is to hold of any bar.
    fn needed_at(&self, p: &Post, c: Cage, last: bool) -> f64 {
        const NEAR: f64 = 0.02;
        let holds = |share: f64| self.at_end(p, c, last, share).is_some_and(|u| u <= 1.0);
        let (mut low, mut high) = (self.norms.details().anchor.share, 1.0);
        if holds(low) {
            return low;
        }
        while high - low > NEAR {
            let middle = (low + high) / 2.0;
            (low, high) = match holds(middle) {
                true => (low, middle),
                false => (middle, high),
            };
        }
        high
    }

    /// The section under all the loads and under what acts long, with a share of its bars.
    fn sections(&self, p: &Post, c: Cage, share: f64) -> Option<[Section; 2]> {
        let mut bars = self.bars(p, c);
        for b in &mut bars {
            b.area *= share;
        }
        let section = |lasts: Duration| {
            let (c, s) = materials(self.norms, p.concrete, self.rebar, lasts, true)?;
            let shape = Shape::rect(p.sides[0], p.sides[1], bars.clone())?;
            Some(Section::new(shape, c, s))
        };
        Some([section(Duration::Full)?, section(Duration::Long)?])
    }

    /// The same whether it holds or not; none for materials the package has not, and when the
    /// column bends without an end.
    pub fn stands(&self, p: &Post, c: Cage) -> Option<Held> {
        let sections = self.sections(p, c, 1.0)?;
        let mut out = self.under(p, c, &sections, |place| &place.strength, |_| true)?;
        [out.step, out.dense] = self.steps(p, c);
        for place in &p.run.places {
            for a in &place.strength {
                let used = self.sheared(p, c, a, out.step);
                if used > out.shear.used {
                    out.shear = Worst {
                        used,
                        at: place.at,
                        combination: a.combination,
                        forces: Forces {
                            n: a.n[0],
                            mx: largest(a.v),
                            my: largest(a.v_side),
                        },
                    };
                }
            }
        }
        Some(out)
    }

    /// How the sections, one for all the loads and one for what acts long, take the forces of
    /// the places `at`.
    fn under<'a>(
        &self,
        p: &Post<'a>,
        c: Cage,
        sections: &[Section; 2],
        acts: impl Fn(&'a Place) -> &'a Vec<Act>,
        at: impl Fn(usize) -> bool,
    ) -> Option<Held> {
        let bars = self.bars(p, c);
        let (concrete, steel) = (
            self.norms.concrete(p.concrete)?,
            self.norms.rebar(self.rebar)?,
        );
        let e = [concrete.eb_mpa, steel.es_mpa];
        // `m` acts in the plane of Y, `side` in that of X.
        let sum = |of: &dyn Fn(&Bar) -> f64| -> f64 { bars.iter().map(|b| b.area * of(b)).sum() };
        let way = |b: f64, h: f64, steel_i: f64| Way {
            b,
            h,
            steel_i,
            arm: h - 2.0 * self.edge(c.d),
        };
        let ways = [
            way(p.sides[0], p.sides[1], sum(&|b| b.y * b.y)),
            way(p.sides[1], p.sides[0], sum(&|b| b.x * b.x)),
        ];
        let d = self.norms.details();
        let mut out = Held {
            cage: c,
            step: 0,
            dense: 0,
            strength: Worst::default(),
            shear: Worst::default(),
            grown: 1.0,
            slender: self.slender(p),
        };
        for (_, place) in p.run.places.iter().enumerate().filter(|(i, _)| at(*i)) {
            let storey = p.run.free.iter().position(|f| place.at <= f[1]);
            let height = p.storeys[storey.unwrap_or(p.storeys.len() - 1)];
            for a in acts(place) {
                for (n, n_long) in a.n.into_iter().zip(a.n_long) {
                    let grown = |way: &Way, m: Range, long: Range| {
                        way.grown(d, e, height, n, largest(m), [n_long, largest(long)])
                    };
                    let m = grown(&ways[0], a.m, a.m_long);
                    let side = grown(&ways[1], a.side, a.side_long);
                    let ((mx, k0), (my, k1)) = (m?, side?);
                    out.grown = out.grown.max(k0).max(k1);
                    let f = Forces { n, mx, my };
                    let section = &sections[usize::from(a.lasts)];
                    if let Some(used) = worse(section, &f, out.strength.used) {
                        out.strength = Worst {
                            used,
                            at: place.at,
                            combination: a.combination,
                            forces: f,
                        };
                    }
                }
            }
        }
        Some(out)
    }

    /// What each mistake of those who build leaves of a column: how many times the loads of use
    /// it still carries, by the strengths concrete and steel really have.
    pub fn mistakes(&self, p: &Post, c: Cage) -> Vec<(Mistake, f64)> {
        let bars = self.bars(p, c);
        let carries = |bars: Vec<Bar>, left: f64| -> f64 {
            let section = || {
                let (mut c, s) = as_made(self.norms, p.concrete, self.rebar)?;
                // What is cast upright is weaker at its top whatever it is reckoned for.
                c.rb *= left * self.norms.sections().upright;
                Some(Section::new(
                    Shape::rect(p.sides[0], p.sides[1], bars.clone())?,
                    c,
                    s,
                ))
            };
            let all = |s: Section| self.under(p, c, &[s.clone(), s], |q| &q.full, |_| true);
            let held = section().and_then(all);
            held.map_or(0.0, |h| 1.0 / h.strength.used.max(1e-9))
        };
        // The bar in the corner that is pressed the most, and the one that is pulled.
        let without = |sign: f64| -> f64 {
            let corner = |b: &Bar| sign * (b.x + b.y);
            let most = bars.iter().map(corner).fold(f64::NEG_INFINITY, f64::max);
            let left = bars.iter().filter(|b| corner(b) < most).copied().collect();
            carries(left, 1.0)
        };
        vec![
            (Mistake::Bar, without(1.0).min(without(-1.0))),
            (
                Mistake::Concrete,
                carries(bars.clone(), practice().mistake.concrete),
            ),
        ]
    }

    /// The column at a place, at its foot or right over `from`: by the strengths concrete and
    /// steel really have under the loads of use when it is `made`, else by those of the design.
    pub fn stem(&self, p: &Post, c: Cage, from: Option<f64>, made: bool) -> Option<Stem> {
        let place = p
            .run
            .places
            .iter()
            .find(|q| from.is_none_or(|v| q.at >= v - 1.0))?;
        let (mut concrete, steel) = match made {
            true => as_made(self.norms, p.concrete, self.rebar)?,
            false => materials(self.norms, p.concrete, self.rebar, Duration::Long, true)?,
        };
        if made {
            concrete.rb *= self.norms.sections().upright;
        }
        let shape = Shape::rect(p.sides[0], p.sides[1], self.bars(p, c))?;
        let acts = if made { &place.full } else { &place.strength };
        Some(Stem::new(Section::new(shape, concrete, steel), acts))
    }

    /// The share of its strength the shear forces of the two planes take together.
    fn sheared(&self, p: &Post, c: Cage, a: &Act, step: i64) -> f64 {
        let Some(concrete) = self.norms.concrete(p.concrete) else {
            return f64::INFINITY;
        };
        let s = self.norms.sections();
        let long = if a.lasts { s.long } else { 1.0 };
        let by: &Shear = &s.shear;
        let ties = Stirrups {
            area: 2.0 * area(self.tie.d),
            step: step as f64,
            rsw: self.tie.rsw,
        };
        let one = |q: f64, b: f64, h: f64| -> f64 {
            let takes = a.n.map(|n| {
                let web = Web {
                    b,
                    h0: h - self.edge(c.d),
                    rb: concrete.rb_mpa * long * s.upright,
                    rbt: concrete.rbt_mpa * long,
                    along: n / (b * h),
                };
                web.takes(by, Some(&ties))
            });
            q / takes[0].min(takes[1]).max(1e-9)
        };
        one(largest(a.v), p.sides[0], p.sides[1]) + one(largest(a.v_side), p.sides[1], p.sides[0])
    }

    pub fn whole_length(&self, d: f64, concrete: &str) -> f64 {
        let r = self.norms.details();
        let rbt = self.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
        let rs = self.norms.rebar(self.rebar).map_or(400.0, |s| s.rs_mpa);
        r.whole_length(d, true, rs, rbt)
    }

    /// How long a bar of a column is with its ends, before it is cut into pieces.
    pub fn whole(&self, p: &Post, c: Cage) -> f64 {
        let leg = match self.foot(p, c) {
            Some(Foot::Turned { leg, .. }) => leg[0],
            _ => 0.0,
        };
        p.length + p.base.map_or(0.0, |b| b.deep) + leg - self.top(c.d)
    }

    /// The metres of the bars and of the stirrups of a column.
    pub fn metres(&self, p: &Post, h: &Held) -> [f64; 2] {
        let (r, own) = (self.norms.details(), &practice().bars);
        let d = h.cage.d as f64;
        let lap = r.lapped(d, self.whole_length(d, p.concrete), false);
        let whole = self.whole(p, h.cage);
        let laps = (p.length / own.column_mm - 1e-9).floor();
        let bars = f64::from(h.cage.count()) * (whole + laps * lap);
        let ends = p.run.free.len() as f64 * 2.0 * p.sides[0].max(p.sides[1]);
        // Where bars are lapped the stirrups stand close all along the storey.
        let high = p.length / p.run.free.len().max(1) as f64;
        let dense = (ends + laps * high).min(p.length);
        let count = dense / h.dense as f64 + (p.length - dense) / h.step as f64;
        let hook = (own.hook_least_bars * self.tie.d).max(own.hook_least_mm);
        let ring = 2.0 * (p.sides[0] + p.sides[1]) - 8.0 * self.over + 2.0 * hook;
        [bars / 1000.0, count.ceil() * ring / 1000.0]
    }

    /// What a column costs with its bars, in kilograms of steel.
    pub fn price(&self, shop: &Shop, p: &Post, h: &Held) -> f64 {
        let [bars, ties] = self.metres(p, h);
        // More bars than those in the corners are harder to place, and beams have less room.
        let more = f64::from(h.cage.count() - 4) * shop.kinds.bar;
        shop.bars(h.cage.d as f64, bars) + shop.ties(self.tie.d, ties) + more
    }
}
