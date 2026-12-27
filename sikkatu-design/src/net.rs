// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of slabs and rafts (PR 5.2).
//!
//! A floor is poured at once and is reinforced as one: a net near its bottom and a net near its
//! top, over all of it, of one diameter and one step both ways. Bars over the beams alone would
//! save a tenth of the top net and give a dozen lengths and as many ways to lay them wrong.
//! Where the nets are not enough one more bar goes between every two, in a rectangle of the
//! plan: there it cannot be mixed up, and there is no second diameter to mix up either.
//!
//! The bars along X are the lower ones at the bottom. At the top those along Y are the upper
//! ones: they lie on the top bars of the beams along X, in the plane of their stirrups, and
//! those along X go under them. So each way has one net far from the face and one near it.

use std::collections::BTreeMap;

use sikkatu_model::design::Mistake;
use sikkatu_norms::{Duration, NormPackage};

use crate::crack::{as_made, Opens, Pulled};
use crate::mats::SHORT;
use crate::plan::{Axis, Edge, End, Plan, SAME};
use crate::plate::{Able, Place, Strip, Take, Way, Within, ANY, BOTTOM, TOP};
use crate::practice::{area, practice, Shop};
use crate::punch::Press;
use crate::section::{materials, Section};
use crate::shape::{Bar, Shape};
use crate::through::Cut;

/// Bars of one diameter at one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Net {
    pub d: i64,
    pub step: i64,
}

impl Net {
    /// Its steel along one way, mm² by the metre of width.
    pub fn steel(&self) -> f64 {
        area(self.d as f64) * 1000.0 / self.step as f64
    }

    /// The same net with one more bar between every two.
    pub fn doubled(&self) -> Net {
        Net {
            step: self.step / 2,
            ..*self
        }
    }
}

/// Where the highest bars of a slab lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Over {
    /// Under so much concrete, mm: on chairs.
    Concrete(f64),
    /// On the bars of the beams, so far from the top, mm.
    Beams(f64),
}

/// Concrete with its nets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body<'a> {
    pub h: f64,
    pub concrete: &'a str,
    /// The concrete under the lowest bars.
    pub under: f64,
    pub over: Over,
    /// The least of a net, % of `b·h0`, more than what the code has.
    pub least_pct: f64,
}

impl Body<'_> {
    /// The concrete over the highest bars when they are `d` thick.
    pub fn over(&self, d: i64) -> f64 {
        match self.over {
            Over::Concrete(mm) => mm,
            Over::Beams(mm) => mm - practice().spacer_mm.ribs * d as f64,
        }
    }
}

/// A slab of a floor or of a roof between its beams, or a raft.
#[derive(Clone, Debug)]
pub struct Slab<'a> {
    pub id: &'a str,
    pub body: Body<'a>,
    /// Its strips along X and along Y.
    pub ways: [Way; 2],
    /// The shear forces in it.
    pub cuts: Vec<Cut>,
}

/// What is poured at once: the slabs of a floor or a roof, or a raft.
#[derive(Clone, Debug)]
pub struct Plate<'a> {
    pub raft: bool,
    /// The height of its top, mm.
    pub top: f64,
    pub slabs: Vec<Slab<'a>>,
    pub plan: Plan,
    /// Of a raft: the columns and the piles that press on it.
    pub presses: Vec<Press>,
}

/// A rectangle of the plan with one more bar between every two; an opening cuts these like all
/// the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct More {
    pub top: bool,
    /// The way of its bars.
    pub along_x: bool,
    /// Along the bars, and across them.
    pub along: [f64; 2],
    pub across: [f64; 2],
    /// Whether the bars go down into a beam at the edge of the plate with each of their ends.
    pub bent: [bool; 2],
}

/// A rectangle with more bars, and what it is there for: the places that ask for them, along
/// the bars and across them.
#[derive(Clone, Copy, Debug)]
struct Asked {
    more: More,
    for_: [[f64; 2]; 2],
}

fn both(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0].min(b[0]), a[1].max(b[1])]
}

impl Asked {
    fn with(&self, o: &Asked) -> Asked {
        let (a, b) = (&self.more, &o.more);
        let along = both(a.along, b.along);
        let bent = [0usize, 1].map(|k| {
            let mine = a.along[k] == along[k] && a.bent[k];
            mine || (b.along[k] == along[k] && b.bent[k])
        });
        Asked {
            more: More {
                along,
                across: both(a.across, b.across),
                bent,
                ..*a
            },
            for_: [both(self.for_[0], o.for_[0]), both(self.for_[1], o.for_[1])],
        }
    }

    /// Ends the bars at the edges of the plate: those that none of its places are beyond.
    fn cut(&mut self, edges: &[Edge]) {
        let m = &mut self.more;
        let [along, across] = self.for_;
        for Edge { line: e, .. } in edges.iter().filter(|e| e.line.along_x == m.along_x) {
            if !e.meets(m.along) {
                continue;
            }
            if e.at >= across[1] - SAME {
                m.across[1] = m.across[1].min(e.at);
            } else if e.at <= across[0] + SAME {
                m.across[0] = m.across[0].max(e.at);
            }
        }
        for Edge { line: e, past, .. } in edges.iter().filter(|e| e.line.along_x != m.along_x) {
            if !e.meets(m.across) {
                continue;
            }
            if e.at >= along[1] - SAME && m.along[1] >= e.at + past {
                (m.along[1], m.bent[1]) = (e.at + past, *past > 0.0);
            } else if e.at <= along[0] + SAME && m.along[0] <= e.at - past {
                (m.along[0], m.bent[0]) = (e.at - past, *past > 0.0);
            }
        }
    }
}

impl More {
    /// Whether all of the bars a place counts on have more bars between them.
    fn covers(&self, p: &Place) -> bool {
        let within = |v: f64, s: [f64; 2]| s[0] - SAME <= v && v <= s[1] + SAME;
        within(p.at, self.along) && p.over.iter().all(|v| within(*v, self.across))
    }

    /// The number of its bars.
    pub fn bars(&self, step: i64) -> u32 {
        ((self.across[1] - self.across[0]) / step as f64)
            .ceil()
            .max(1.0) as u32
    }

    /// Their metres without the ends that go down.
    fn metres(&self, step: i64) -> f64 {
        f64::from(self.bars(step)) * (self.along[1] - self.along[0]) / 1000.0
    }
}

/// How the bars of a slab are used, for the bars along X and along Y, at the bottom and at the
/// top.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceUsed {
    /// Of the strength, and of the moment that opens a crack as wide as the code allows; what
    /// opens it there, and whether one more bar is between every two.
    pub strength: f64,
    pub crack: f64,
    pub service: [f64; 2],
    pub double: bool,
    /// Where on the plan the strength is used the most.
    pub at: [f64; 2],
    pub take: f64,
    pub combination: usize,
}

/// What a plate is reinforced with.
#[derive(Clone, Debug, PartialEq)]
pub struct Netted {
    pub net: Net,
    pub more: Vec<More>,
    /// By slabs: `[bottom, top][along X, along Y]`.
    pub used: Vec<[[FaceUsed; 2]; 2]>,
    pub price: f64,
}

/// The concrete that goes on so little past the face of a beam has no bars and needs none, mm.
const LIP: f64 = 60.0;

/// A place of a net: the face, whether its bars go along X, where across them and where along
/// them it is.
type Spot = (usize, bool, f64, f64);

/// What nets are judged with.
pub struct Judge<'a> {
    pub norms: &'a dyn NormPackage,
    pub rebar: &'a str,
    pub shop: &'a Shop,
}

/// What the faces of a slab take with a net and with twice as many bars: `[bottom, top]
/// [along X, along Y][the net, doubled]`.
type Ables = [[[Able; 2]; 2]; 2];

/// How many times more is asked of the bars of the strips of a plate: by its slabs, the ways of
/// the bars and the strips, at the bottom and at the top.
pub type Times = Vec<[Vec<[f64; 2]>; 2]>;

impl Plate<'_> {
    /// As much as the analysis asks.
    pub fn once(&self) -> Times {
        let of = |s: &Slab| [0, 1].map(|w| vec![[1.0; 2]; s.ways[w].strips.len()]);
        self.slabs.iter().map(of).collect()
    }

    /// The mistakes it is tried with: only a raft stands on piles.
    fn mistakes(&self) -> impl Iterator<Item = Mistake> {
        let piles = self.raft.then_some(Mistake::Pile);
        MISTAKES.into_iter().chain(piles)
    }

    /// What a pile near a place turns the raft by there when it is not where it was drawn,
    /// along X (`w` is 0) or along Y, N·mm by the millimetre: half of it to each side of the
    /// pile, over as wide as the raft falls.
    fn turned(&self, w: usize, strip: &Strip, q: &Place) -> f64 {
        let wide = practice().net.falls_mm;
        let near = |x: &&Press| {
            let far = [q.at - x.at[w], strip.across - x.at[1 - w]];
            x.from_below && far.iter().all(|v| v.abs() <= wide / 2.0)
        };
        let most = self.presses.iter().filter(near).map(|x| x.force);
        most.fold(0.0, f64::max) * practice().mistake.pile_mm / 2.0 / wide
    }
}

impl Judge<'_> {
    /// From a face to the middle of its bars of one way.
    pub fn deep(&self, body: &Body, d: i64, face: usize, along_x: bool) -> f64 {
        let ribs = practice().spacer_mm.ribs;
        let edge = if face == TOP {
            body.over(d)
        } else {
            body.under
        };
        let second = (face == TOP) == along_x;
        edge + d as f64 * (0.5 + if second { ribs } else { 0.0 })
    }

    /// A metre of a slab with `steel` mm² at one face, `a` from it.
    fn metre(body: &Body, steel: f64, a: f64, face: usize) -> Option<Shape> {
        let y = body.h / 2.0 - a;
        Shape::rect(
            1000.0,
            body.h,
            vec![Bar {
                x: 0.0,
                y: if face == TOP { y } else { -y },
                area: steel,
            }],
        )
    }

    /// The largest moment that pulls a face, N·mm by the millimetre.
    fn bends(section: &Section, face: usize) -> f64 {
        let side = [0.0, if face == TOP { -1.0 } else { 1.0 }];
        section.most(0.0, side).map_or(0.0, |m| m.m / 1000.0)
    }

    /// What a face takes with a net.
    pub fn able(&self, body: &Body, net: Net, face: usize, along_x: bool) -> Option<Able> {
        let a = self.deep(body, net.d, face, along_x);
        let shape = Self::metre(body, net.steel(), a, face)?;
        let of = |lasts: Duration| -> Option<f64> {
            let (c, r) = materials(self.norms, body.concrete, self.rebar, lasts, false)?;
            Some(Self::bends(&Section::new(shape.clone(), c, r), face))
        };
        let strength = [of(Duration::Full)?, of(Duration::Long)?];
        let rule = &self.norms.details().crack;
        let crack = self.cracks(body, net, face, along_x, |width, most| {
            let limit = |allowed: f64| -> f64 {
                if width(most) <= allowed {
                    return f64::INFINITY;
                }
                let (mut a, mut b) = (0.0, most);
                for _ in 0..50 {
                    let m = (a + b) / 2.0;
                    if width(m) > allowed {
                        b = m;
                    } else {
                        a = m;
                    }
                }
                a
            };
            [limit(rule.long_mm), limit(rule.short_mm)]
        })?;
        Some(Able { strength, crack })
    }

    /// How wide the cracks of a face open under what acts long and under all the loads, of what
    /// the code allows.
    pub fn opens(
        &self,
        body: &Body,
        net: Net,
        face: usize,
        along_x: bool,
        service: [f64; 2],
    ) -> Option<f64> {
        let rule = &self.norms.details().crack;
        self.cracks(body, net, face, along_x, |width, _| {
            let [long, all] = service.map(|m| if m > 0.0 { width(m) } else { 0.0 });
            (long / rule.long_mm).max(all / rule.short_mm)
        })
    }

    /// `of` of how wide a crack opens at a face with a net under a moment, N·mm by the
    /// millimetre, and of the largest moment the steel takes.
    ///
    /// A crack at once and one after long differ `long` times; taking all of the loads as if
    /// they came at once on a slab that has stood long is on the safe side.
    fn cracks<T>(
        &self,
        body: &Body,
        net: Net,
        face: usize,
        along_x: bool,
        of: impl FnOnce(&dyn Fn(f64) -> f64, f64) -> T,
    ) -> Option<T> {
        let a = self.deep(body, net.d, face, along_x);
        let shape = Self::metre(body, net.steel(), a, face)?;
        let made = as_made(self.norms, body.concrete, self.rebar)?;
        let section = Pulled::section(1000.0, body.h, shape.bars(), made)?;
        let rule = &self.norms.details().crack;
        let p = Pulled {
            by: rule,
            b: 1000.0,
            h: body.h,
            bars: shape.bars(),
            steel: net.steel(),
            d: net.d as f64,
            a,
            ribbed: true,
            section: &section,
            es: self.norms.rebar(self.rebar)?.es_mpa,
            concrete: self.norms.concrete(body.concrete)?,
            top: face == TOP,
        };
        let width = |m: f64| {
            p.width(
                Opens {
                    n: 0.0,
                    m: m * 1000.0,
                },
                false,
            ) * rule.long
        };
        Some(of(&width, Self::bends(&section, face)))
    }

    /// The largest moment a face with `steel` mm² by the metre carries in the end, N·mm by the
    /// millimetre: with the strengths concrete and steel really have, the bars `down` deeper
    /// than they should be and the concrete `weak` times as strong.
    #[allow(clippy::too_many_arguments)]
    pub fn made(
        &self,
        body: &Body,
        d: i64,
        steel: f64,
        face: usize,
        along_x: bool,
        down: f64,
        weak: f64,
    ) -> f64 {
        let a = self.deep(body, d, face, along_x) + down;
        if steel <= 0.0 || a >= body.h {
            return 0.0;
        }
        let of = || -> Option<f64> {
            let (mut c, r) = as_made(self.norms, body.concrete, self.rebar)?;
            c.rb *= weak;
            let shape = Self::metre(body, steel, a, face)?;
            Some(Self::bends(&Section::new(shape, c, r), face))
        };
        of().unwrap_or(0.0)
    }

    /// Whether the code lets a slab have such a net: its bars not too far apart and not too
    /// few, and room between them when there are twice as many.
    pub fn allowed(&self, body: &Body, net: Net) -> bool {
        let r = self.norms.details();
        let far = match body.h <= r.far.thin_h_mm {
            true => r.far.thin_mm,
            false => (r.far.depths * body.h).min(r.far.level_mm),
        };
        let least = |face: usize, along_x: bool| {
            let h0 = body.h - self.deep(body, net.d, face, along_x);
            net.steel() >= r.least.stocky_pct.max(body.least_pct) / 100.0 * 1000.0 * h0
        };
        let gap = net.step as f64 / 2.0 - net.d as f64;
        // Two layers of each net, and concrete between the nets: a bar of one of them has a
        // parallel one in the other, a layer further.
        let bar = practice().spacer_mm.ribs * net.d as f64;
        let between = body.h - body.under - body.over(net.d) - 4.0 * bar;
        net.step as f64 <= far
            && gap >= r.gap.top.max(net.d as f64)
            && between >= net.d as f64
            && between + bar >= r.gap.top
            && [BOTTOM, TOP]
                .iter()
                .all(|f| least(*f, true) && least(*f, false))
            && body.over(net.d) >= r.cover.over(r.cover.dry, net.d as f64, false)
    }

    pub fn whole_length(&self, d: f64, concrete: &str) -> f64 {
        let r = self.norms.details();
        let rbt = self.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
        let rs = self.norms.rebar(self.rebar).map_or(400.0, |s| s.rs_mpa);
        r.whole_length(d, true, rs, rbt)
    }

    /// How much of its strength a bar has at a place near the beam at an edge where it ends: as
    /// much as the concrete past the place holds. At an edge nothing holds others go round it.
    fn holds_at(&self, p: &Plate, body: &Body, d: i64, (face, along_x, across, at): Spot) -> f64 {
        let own = practice();
        let whole = self.whole_length(d as f64, body.concrete);
        let anchor = &self.norms.details().anchor;
        let d = d as f64;
        let edges = p
            .plan
            .edges
            .iter()
            .filter(|e| e.line.crosses(along_x, across));
        let next = |up: bool| {
            let far = |e: &&Edge| if up { e.line.at - at } else { at - e.line.at };
            let beyond = edges.clone().filter(|e| far(e) >= -SAME);
            let next = beyond.min_by(|a, b| far(a).total_cmp(&far(b)))?;
            (next.held && far(&next) > LIP).then(|| far(&next) + next.past)
        };
        let share = |far: f64| match face {
            // Those of the top turn down there.
            TOP => (far + own.bars.leg_bars * d) / (anchor.helped * whole),
            _ => (far - 1.5 * own.spacer_mm.ribs * d - SHORT) / whole,
        };
        let ends = [next(false), next(true)].into_iter().flatten();
        ends.map(share).fold(1.0, f64::min).max(0.05)
    }

    /// How far more bars go on past the place that asks for them.
    fn on(&self, body: &Body, d: i64) -> f64 {
        let d = d as f64;
        let r = self.norms.details();
        let holds = r.anchored(d, self.whole_length(d, body.concrete), 1.0);
        // An inclined crack shifts the pull by the depth of the slab.
        holds.max(body.h + 5.0 * d)
    }

    /// How much of what the concrete of a slab carries across it is used: a slab has no
    /// stirrups.
    pub fn sheared(&self, s: &Slab, net: Net) -> f64 {
        let n = self.norms.sections();
        let rbt = self
            .norms
            .concrete(s.body.concrete)
            .map_or(0.0, |c| c.rbt_mpa);
        let h0 = s.body.h - self.deep(&s.body, net.d, BOTTOM, false);
        let of = |c: &Cut| {
            let bears = (n.shear.concrete * h0 / c.far).clamp(n.shear.least, n.shear.most);
            c.force / (bears * rbt * n.long * h0)
        };
        s.cuts.iter().map(of).fold(0.0, f64::max)
    }

    /// How much of what a raft takes from each column and each pile that presses on it is used.
    pub fn punched(&self, p: &Plate, net: Net) -> Vec<f64> {
        let n = self.norms.sections();
        let of = |x: &Press| {
            let body = &p.slabs[0].body;
            let rbt = self
                .norms
                .concrete(body.concrete)
                .map_or(0.0, |c| c.rbt_mpa);
            // It breaks out to the net of the other face.
            let face = if x.from_below { TOP } else { BOTTOM };
            let mean = [true, false].map(|w| self.deep(body, net.d, face, w) / 2.0);
            let h0 = body.h - x.inside - mean[0] - mean[1];
            x.used(h0, rbt * n.long, n.punch)
        };
        p.presses.iter().map(of).collect()
    }

    /// The nets of a plate with bars of one kind, and the rectangles where one more bar goes
    /// between every two; none where that is not enough either.
    pub fn netted(&self, p: &Plate, net: Net, times: &Times) -> Option<Netted> {
        if self.punched(p, net).iter().any(|u| *u > 1.0) {
            return None;
        }
        let mut asked: Vec<Asked> = Vec::new();
        let mut ables: Vec<Ables> = Vec::new();
        for (s, times) in p.slabs.iter().zip(times) {
            if !self.allowed(&s.body, net) || self.sheared(s, net) > 1.0 {
                return None;
            }
            let mut of = Ables::default();
            for face in [BOTTOM, TOP] {
                for (w, along_x) in [(0, true), (1, false)] {
                    of[face][w] = [
                        self.able(&s.body, net, face, along_x)?,
                        self.able(&s.body, net.doubled(), face, along_x)?,
                    ];
                }
            }
            for (face, w, i, place) in places(s) {
                let t = &place.take[face];
                let at = (face, w == 0, s.ways[w].strips[i].across, place.at);
                let holds = self.holds_at(p, &s.body, net.d, at);
                let enough = |a: &Able| {
                    let [strength, crack] = a.used(t);
                    strength * times[w][i][face] <= holds && crack <= 1.0
                };
                if enough(&of[face][w][0]) {
                    continue;
                }
                if !enough(&of[face][w][1]) {
                    return None;
                }
                let on = self.on(&s.body, net.d);
                let mut one = Asked {
                    more: More {
                        top: face == TOP,
                        along_x: w == 0,
                        along: [place.from - on, place.to + on],
                        across: place.over,
                        bent: [false; 2],
                    },
                    for_: [[place.from, place.to], place.over],
                };
                one.cut(&p.plan.edges);
                asked.push(one);
            }
            ables.push(of);
        }
        let more = self.gathered(p, net, asked);
        let mut used = Vec::new();
        for (s, of) in p.slabs.iter().zip(&ables) {
            let mut out = [[FaceUsed::default(); 2]; 2];
            for (face, w, i, place) in places(s) {
                let strip = &s.ways[w].strips[i];
                let has = |m: &&More| m.top == (face == TOP) && m.along_x == (w == 0);
                let double = more.iter().filter(has).any(|m| m.covers(place));
                let t = &place.take[face];
                let [strength, crack] = of[face][w][usize::from(double)].used(t);
                let at = (face, w == 0, strip.across, place.at);
                let strength = strength / self.holds_at(p, &s.body, net.d, at);
                let u: &mut FaceUsed = &mut out[face][w];
                if crack > u.crack {
                    (u.crack, u.service, u.double) = (crack, t.service, double);
                }
                if strength > u.strength {
                    let k = usize::from(t.strength[1] > 0.95 * t.strength[0]);
                    *u = FaceUsed {
                        strength,
                        at: match w {
                            0 => [place.at, strip.across],
                            _ => [strip.across, place.at],
                        },
                        take: t.strength[k],
                        combination: t.by[k],
                        ..*u
                    };
                }
            }
            used.push(out);
        }
        let price = self.price(p, net, &more);
        Some(Netted {
            net,
            more,
            used,
            price,
        })
    }

    /// The same, and after any one mistake of a site every slab still carries all its loads
    /// ([`Judge::mistakes`]): where one does not, more is asked of its bars. Where nothing helps
    /// the nets are those that are enough while nobody makes a mistake.
    pub fn forgiving(&self, p: &Plate, net: Net) -> Option<Netted> {
        let mut times = p.once();
        let mut out = self.netted(p, net, &times)?;
        for _ in 0..20 {
            let mut all = true;
            for m in p.mistakes() {
                let faces: &[usize] = match m {
                    Mistake::Bottom => &[BOTTOM],
                    Mistake::Top | Mistake::Trodden => &[TOP],
                    _ => &[BOTTOM, TOP],
                };
                let after = self.after(p, &out, m);
                for (k, w, i) in strips(p) {
                    if !after.stands((k, w, i)) {
                        faces.iter().for_each(|f| times[k][w][i][*f] *= 1.1);
                        all = false;
                    }
                }
            }
            if all {
                break;
            }
            let Some(next) = self.netted(p, net, &times) else {
                break;
            };
            out = next;
        }
        Some(out)
    }

    /// What each of the mistakes of a site leaves of every slab of a plate: how many times all
    /// its loads it still carries, by the strengths concrete and steel really have.
    pub fn mistakes(&self, p: &Plate, n: &Netted) -> Vec<BTreeMap<Mistake, f64>> {
        let mut out = vec![BTreeMap::new(); p.slabs.len()];
        for m in p.mistakes() {
            let after = self.after(p, n, m);
            for at in strips(p) {
                let least: &mut f64 = out[at.0].entry(m).or_insert(f64::INFINITY);
                *least = least.min(after.carries(at));
            }
        }
        out
    }

    /// The rectangles that are asked for: in whole steps, the same way to both sides of a beam
    /// they go over, and so few of them as is cheaper than a place more.
    fn gathered(&self, p: &Plate, net: Net, asked: Vec<Asked>) -> Vec<More> {
        let round = practice().round_mm;
        let step = net.step as f64;
        let costs = |a: &Asked| {
            self.shop.bars(net.d as f64, a.more.metres(net.step)) + self.shop.kinds.place
        };
        // Those side by side first: they are many, and any two of them are dearer apart.
        let mut all: Vec<Asked> = Vec::new();
        for a in asked {
            let mut one = a;
            loop {
                let near = |a: [f64; 2], b: [f64; 2]| a[0] <= b[1] + SAME && b[0] <= a[1] + SAME;
                let joins = |o: &Asked| {
                    let (m, o) = (&one.more, &o.more);
                    let alike = (m.top, m.along_x) == (o.top, o.along_x);
                    alike && near(m.along, o.along) && near(m.across, o.across)
                };
                let Some(at) = all.iter().position(joins) else {
                    break;
                };
                one = one.with(&all.swap_remove(at));
            }
            all.push(one);
        }
        for a in &mut all {
            let m = &mut a.more;
            m.across = [
                (m.across[0] / step).floor() * step,
                (m.across[1] / step).ceil() * step,
            ];
            let over = |a: &&Axis| {
                a.along_x != m.along_x
                    && m.along[0] < a.at
                    && a.at < m.along[1]
                    && a.meets(m.across)
            };
            let mut under: Vec<f64> = p.plan.on.iter().filter(over).map(|a| a.at).collect();
            under.sort_by(f64::total_cmp);
            under.dedup();
            if let ([at], true) = (under.as_slice(), m.top) {
                let half = (at - m.along[0]).max(m.along[1] - at);
                let half = (half / round).ceil() * round;
                m.along = [at - half, at + half];
            } else {
                m.along = [
                    (m.along[0] / round).floor() * round,
                    (m.along[1] / round).ceil() * round,
                ];
            }
            a.cut(&p.plan.edges);
        }
        loop {
            let mut best: Option<(f64, usize, usize)> = None;
            for i in 0..all.len() {
                for j in i + 1..all.len() {
                    let (a, b) = (&all[i], &all[j]);
                    if (a.more.top, a.more.along_x) != (b.more.top, b.more.along_x) {
                        continue;
                    }
                    let less = costs(a) + costs(b) - costs(&a.with(b));
                    if less > best.map_or(0.0, |b| b.0) {
                        best = Some((less, i, j));
                    }
                }
            }
            let Some((_, i, j)) = best else { break };
            let one = all[i].with(&all[j]);
            all.remove(j);
            all[i] = one;
        }
        let mut all: Vec<More> = all.into_iter().map(|a| a.more).collect();
        all.sort_by(|a, b| {
            let key = |m: &More| (m.top, !m.along_x, m.across[0], m.along[0]);
            let (a, b) = (key(a), key(b));
            (a.0, a.1)
                .cmp(&(b.0, b.1))
                .then(a.2.total_cmp(&b.2))
                .then(a.3.total_cmp(&b.3))
        });
        all
    }

    /// The metres of bars of a plate: the nets with their laps and the ends that go down into
    /// the beams at its edges, and the bars more.
    pub fn metres(&self, p: &Plate, net: Net, more: &[More]) -> f64 {
        let step = net.step as f64;
        let d = net.d as f64;
        let concrete = p.slabs[0].body.concrete;
        let stock = self.shop.stock[self.shop.stock.len() - 1] as f64;
        let lap = self
            .norms
            .details()
            .lapped(d, self.whole_length(d, concrete), false);
        let leg = practice().bars.leg_bars * d;
        let one_way = |long: f64| {
            let bars = p.plan.area / long / step;
            let laps = ((long - stock) / (stock - lap)).ceil().max(0.0);
            // Both nets, the top one bent down at its two ends, and at the edges of a raft the
            // lower one up.
            let bent = if p.raft { 4.0 } else { 2.0 };
            bars * (2.0 * (long + laps * lap) + bent * leg)
        };
        let nets = one_way(p.plan.long[0]) + one_way(p.plan.long[1]);
        let more = more.iter().map(|m| {
            let down = m.bent.iter().filter(|b| **b).count() as f64 * leg;
            m.metres(net.step) + f64::from(m.bars(net.step)) * down / 1000.0
        });
        nets / 1000.0 + more.sum::<f64>()
    }

    /// The chairs the top net of a plate stands on: so near that a man on a bar does not bend
    /// it.
    pub fn chairs(p: &Plate, d: i64) -> f64 {
        let apart = practice().net.chairs_mm(d);
        p.plan.area / (apart * apart)
    }

    /// What the nets of a plate cost, in kilograms of steel.
    pub fn price(&self, p: &Plate, net: Net, more: &[More]) -> f64 {
        let own = &practice().net;
        self.shop.bars(net.d as f64, self.metres(p, net, more))
            + own.chair_kg * Self::chairs(p, net.d)
            + self.shop.kinds.place * more.len() as f64
    }

    /// A plate after a mistake.
    pub fn after<'p>(&self, p: &'p Plate, n: &Netted, m: Mistake) -> After<'p> {
        let own = practice();
        let (down, weak) = match m {
            Mistake::Trodden => (own.mistake.down_mm, 1.0),
            Mistake::Concrete => (0.0, own.mistake.concrete),
            _ => (0.0, 1.0),
        };
        // Every second bar of a way is forgotten, or all those between the others; those of the
        // other way are not in its strips.
        let part = |face: usize| match (m, face) {
            (Mistake::Bottom, BOTTOM) | (Mistake::Top, TOP) => 0.5,
            _ => 1.0,
        };
        let of = |s: &Slab| {
            [0usize, 1].map(|w| {
                // Of a net and of twice as many bars.
                let made = [BOTTOM, TOP].map(|face| {
                    let down = if face == TOP { down } else { 0.0 };
                    [n.net, n.net.doubled()].map(|net| {
                        let steel = net.steel() * part(face);
                        self.made(&s.body, net.d, steel, face, w == 0, down, weak)
                    })
                });
                let has = |q: &Place, face: usize| {
                    let mine = |m: &&More| m.top == (face == TOP) && m.along_x == (w == 0);
                    n.more.iter().filter(mine).any(|m| m.covers(q))
                };
                let one = |strip: &Strip| -> Vec<[f64; 2]> {
                    let here = |q: &Place| {
                        let turns = if m == Mistake::Pile {
                            p.turned(w, strip, q)
                        } else {
                            0.0
                        };
                        let able = |f: usize| made[f][usize::from(has(q, f))];
                        [BOTTOM, TOP].map(|f| (able(f) - turns).max(0.0))
                    };
                    strip.places.iter().map(here).collect()
                };
                s.ways[w].strips.iter().map(one).collect()
            })
        };
        let mut out = After {
            p,
            able: p.slabs.iter().map(of).collect(),
            lets: BTreeMap::new(),
        };
        out.meet();
        out
    }
}

/// A strip of a plate: the number of its slab, the way of its bars and its number there.
pub type At = (usize, usize, usize);

/// All the strips of a plate.
fn strips(p: &Plate) -> impl Iterator<Item = At> {
    let of = |(k, s): (usize, &Slab)| {
        [0usize, 1].map(|w| (0..s.ways[w].strips.len()).map(move |i| (k, w, i)))
    };
    let all: Vec<At> = p.slabs.iter().enumerate().flat_map(of).flatten().collect();
    all.into_iter()
}

/// A plate after a mistake: what its strips take, and how high the line added to their moments
/// may be over the beams between them.
pub struct After<'p> {
    p: &'p Plate<'p>,
    /// By the strips, what each of their places takes at the bottom and at the top.
    able: Vec<[Vec<Vec<[f64; 2]>>; 2]>,
    /// By the strips and their ends, what the spans beyond let the line be there.
    lets: BTreeMap<(At, usize), Within>,
}

impl After<'_> {
    fn strip(&self, (k, w, i): At) -> &Strip {
        &self.p.slabs[k].ways[w].strips[i]
    }

    fn able(&self, (k, w, i): At) -> &[[f64; 2]] {
        &self.able[k][w][i]
    }

    /// The strip that goes on over the beam at an end of this one.
    fn next(&self, at: At, end: usize) -> Option<At> {
        let mine = self.strip(at);
        if mine.ends[end] != End::Goes {
            return None;
        }
        let edges = |s: &Strip| {
            s.places
                .first()
                .zip(s.places.last())
                .map(|(a, b)| [a.from, b.to])
        };
        let here = edges(mine)?[end];
        strips(self.p).filter(|o| o.1 == at.1).find(|o| {
            let s = self.strip(*o);
            let there = edges(s).is_some_and(|e| (e[1 - end] - here).abs() <= SAME);
            there && (s.across - mine.across).abs() <= s.width / 2.0
        })
    }

    /// Finds what the spans let each other do, from the edges of the plate inwards. A span that
    /// falls itself lets anything: it is asked for more of its own.
    fn meet(&mut self) {
        let turns = practice().net.turns;
        for end in [0usize, 1] {
            let mut all: Vec<At> = strips(self.p).collect();
            // Those nearer to the edge of the plate on this side first.
            all.sort_by(|a, b| {
                let from = |at: &At| self.strip(*at).places.first().map_or(0.0, |p| p.from);
                match end {
                    0 => from(a).total_cmp(&from(b)),
                    _ => from(b).total_cmp(&from(a)),
                }
            });
            for at in all {
                let Some(next) = self.next(at, end) else {
                    continue;
                };
                let mut beyond = [ANY; 2];
                beyond[end] = self.beyond(next)[end];
                let (strip, able) = (self.strip(next), self.able(next));
                let lets = strip.reaches(able, beyond, turns, 1 - end);
                self.lets.insert((at, end), lets.unwrap_or(ANY));
            }
        }
    }

    fn beyond(&self, at: At) -> [Within; 2] {
        [0usize, 1].map(|end| self.lets.get(&(at, end)).copied().unwrap_or(ANY))
    }

    /// Whether a strip carries all its loads.
    pub fn stands(&self, at: At) -> bool {
        let turns = practice().net.turns;
        self.strip(at)
            .stands(self.able(at), self.beyond(at), turns, 1.0)
    }

    /// How many times all its loads a strip carries.
    pub fn carries(&self, at: At) -> f64 {
        let turns = practice().net.turns;
        self.strip(at)
            .carries(self.able(at), self.beyond(at), turns)
    }
}

/// The mistakes a slab is tried with.
const MISTAKES: [Mistake; 4] = [
    Mistake::Bottom,
    Mistake::Top,
    Mistake::Trodden,
    Mistake::Concrete,
];

/// The places of a slab: the face, the way of the bars, the number of the strip and the place in
/// it.
fn places<'s>(s: &'s Slab) -> impl Iterator<Item = (usize, usize, usize, &'s Place)> {
    let strips = s.ways.iter().enumerate().flat_map(|(w, way)| {
        let all = way.strips.iter().enumerate();
        all.map(move |(i, s)| (w, i, s))
    });
    let all = strips.flat_map(|(w, i, s)| s.places.iter().map(move |p| (w, i, p)));
    all.flat_map(|(w, i, p)| [BOTTOM, TOP].map(|face| (face, w, i, p)))
}

/// The largest that is asked of a slab, by faces and ways, N·mm by the millimetre.
pub fn largest(s: &Slab) -> [[Take; 2]; 2] {
    let mut out = [[Take::default(); 2]; 2];
    for (face, w, _, p) in places(s) {
        let (t, o) = (&p.take[face], &mut out[face][w]);
        if t.strength[0].max(t.strength[1]) > o.strength[0].max(o.strength[1]) {
            *o = *t;
        }
    }
    out
}
