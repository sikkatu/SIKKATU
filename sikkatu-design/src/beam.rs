// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of beams (PR 5.2).
//!
//! Beams that go on in one line are reinforced together, as they are built. Two bars at the
//! top and two at the bottom, in the corners of the stirrups, go from the first support of the
//! line to the last: such a line holds together even without one of its columns. Where two
//! are not enough more stand between them, never thinner: at the bottom from support to
//! support, at the top over a support and past its faces, the same way to both sides, so that
//! they cannot be laid the wrong way round. Stirrups stand closer near the supports when that
//! is needed.
//!
//! What a place must take is looked at together for all its combinations of one duration: the
//! least and the most thrust, the largest moments, the largest shear.

use std::collections::BTreeMap;

use sikkatu_model::design::Mistake;
use sikkatu_norms::sections::Shear;
use sikkatu_norms::{Duration, NormPackage};

use crate::acts::{largest, Act, Range, Run};
use crate::crack::{as_made, Opens, Pulled};
use crate::practice::{area, practice, Shop, TieBar};
use crate::section::{materials, Forces, Section};
use crate::shape::{Bar, Shape};
use crate::shear::{Stirrups, Web};

/// Bars of one diameter at one face of a beam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub n: u32,
    pub d: i64,
}

impl Row {
    pub fn steel(&self) -> f64 {
        f64::from(self.n) * area(self.d as f64)
    }
}

/// The bars of a face of a beam: the two in the corners, and those between them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Face {
    /// How thick the two in the corners are.
    pub corner: i64,
    pub more: Row,
}

impl Face {
    pub fn steel(&self) -> f64 {
        2.0 * area(self.corner as f64) + self.more.steel()
    }

    /// The thickness of equal bars that concrete holds as well as these.
    fn mean(&self) -> f64 {
        let (n, d, c) = (
            f64::from(self.more.n),
            self.more.d as f64,
            self.corner as f64,
        );
        (2.0 * c * c + n * d * d) / (2.0 * c + n * d)
    }
}

/// A beam whose end lies on another one.
#[derive(Clone, Debug, PartialEq)]
pub struct Hung {
    pub id: String,
    /// Where, from the start of the beam that bears it, and how wide it is, mm.
    pub at: f64,
    pub width: f64,
    /// What it brings, N.
    pub force: f64,
}

/// A beam between two supports.
#[derive(Clone, Debug)]
pub struct Span<'a> {
    pub run: &'a Run,
    pub b: f64,
    pub h: f64,
    /// Between the middles of its supports.
    pub length: f64,
    pub concrete: &'a str,
    pub hung: Vec<Hung>,
}

/// What a line of beams lies on: a column or another beam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Support {
    /// Along the line.
    pub width: f64,
    /// A bar of the column stands in the middle of its side: no bar of the beam can.
    pub middle: bool,
}

/// Beams that go on in one line, with their supports: one more than there are beams.
#[derive(Clone, Debug)]
pub struct Line<'a> {
    pub spans: Vec<Span<'a>>,
    pub supports: Vec<Support>,
    /// The concrete under the stirrups, over them and beside them.
    pub under: f64,
    pub over: f64,
    pub beside: f64,
    /// How much deeper than the first row of a face the second one lies.
    pub row: f64,
}

/// What the beams are judged with.
pub struct Judge<'a> {
    pub norms: &'a dyn NormPackage,
    pub rebar: &'a str,
    pub tie: &'a TieBar,
    pub shop: &'a Shop,
}

/// What a place must take under its combinations of one duration.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Take {
    n: Range,
    /// The moments that pull the top and the bottom, not below zero.
    hog: f64,
    sag: f64,
    side: f64,
    v: f64,
    twist: f64,
    /// The combinations that make the two moments and the shear so large.
    by: [usize; 3],
}

impl Take {
    fn of<'a>(acts: impl Iterator<Item = &'a Act>) -> Take {
        let mut t = Take {
            n: [f64::INFINITY, f64::NEG_INFINITY],
            ..Take::default()
        };
        for a in acts {
            t.n = [t.n[0].min(a.n[0]), t.n[1].max(a.n[1])];
            let larger = [
                (&mut t.hog, -a.m[0]),
                (&mut t.sag, a.m[1]),
                (&mut t.v, largest(a.v)),
            ];
            for (i, (had, now)) in larger.into_iter().enumerate() {
                if now > *had {
                    (*had, t.by[i]) = (now, a.combination);
                }
            }
            t.side = t.side.max(largest(a.side));
            t.twist = t.twist.max(largest(a.twist));
        }
        t
    }

    fn moment(&self, top: bool) -> f64 {
        if top {
            self.hog
        } else {
            self.sag
        }
    }
}

/// A place of a span.
#[derive(Clone, Debug)]
struct Spot {
    /// From the left face of its support.
    x: f64,
    /// For strength: under all the loads, and under what acts long.
    strength: [Take; 2],
    /// Without factors: what acts long, and all.
    service: [Take; 2],
}

/// A span with what its places must take.
pub struct Ready<'a> {
    pub span: Span<'a>,
    spots: Vec<Spot>,
    /// Between the faces of its supports.
    pub free: f64,
    start: f64,
}

impl<'a> Ready<'a> {
    fn new(span: Span<'a>) -> Ready<'a> {
        let (from, to) = match (span.run.free.first(), span.run.free.last()) {
            (Some(a), Some(b)) => (a[0], b[1]),
            _ => (0.0, span.length),
        };
        let spots = span.run.places.iter().map(|p| {
            let of = |lasts: bool| Take::of(p.strength.iter().filter(move |a| a.lasts == lasts));
            Spot {
                x: p.at - from,
                strength: [of(false), of(true)],
                service: [Take::of(p.long.iter()), Take::of(p.full.iter())],
            }
        });
        Ready {
            spots: spots.collect(),
            free: to - from,
            start: from,
            span,
        }
    }

    /// The same span asked for moments `k` times larger.
    pub fn times(&self, k: f64) -> Ready<'a> {
        let mut spots = self.spots.clone();
        for t in spots
            .iter_mut()
            .flat_map(|s| s.strength.iter_mut().chain(&mut s.service))
        {
            t.hog *= k;
            t.sag *= k;
        }
        Ready {
            spots,
            span: self.span.clone(),
            ..*self
        }
    }
}

/// A section ready to be asked.
struct Cut {
    /// For strength, under all the loads and under what acts long, and as it is made.
    strength: [Section; 2],
    made: Section,
    bars: Vec<Bar>,
    face: Face,
    /// The bars that are pulled: from the face to their middle.
    a: f64,
}

/// Where and why the bars of a face are used the most.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Used {
    /// Of the strength, and of the width of a crack.
    pub strength: f64,
    pub crack: f64,
    /// From the start of the beam, mm.
    pub at: f64,
    pub combination: usize,
    /// The moment there, N·mm.
    pub m: f64,
}

/// Bars between those in the corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extra {
    pub row: Row,
    /// Over a support: how far they reach past its faces, mm.
    pub reach: f64,
    pub price: f64,
}

/// What the bars of a face of a line may be with corners of one diameter: the price of those,
/// and for every support (at the top) or span (at the bottom) the bars between them by their
/// diameter; `0` where none are needed.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub corner: i64,
    pub price: f64,
    pub more: Vec<BTreeMap<i64, Extra>>,
}

impl Options {
    /// The cheapest of the diameters of a set, and what all of it costs; none when they are not
    /// enough.
    pub fn of(&self, set: &[i64]) -> Option<(Vec<Extra>, f64)> {
        let (mut out, mut price) = (Vec::new(), self.price);
        for by in &self.more {
            let fits = by.iter().filter(|(d, _)| **d == 0 || set.contains(d));
            let e = fits
                .map(|(_, e)| *e)
                .min_by(|a, b| a.price.total_cmp(&b.price))?;
            price += e.price;
            out.push(e);
        }
        Some((out, price))
    }
}

/// The stirrups of a span: the step near its supports, how far from their faces, and between.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ties {
    pub dense: i64,
    pub step: i64,
    pub zone: f64,
    pub used: f64,
}

/// What a line is reinforced with.
#[derive(Clone, Debug, PartialEq)]
pub struct Tied {
    /// The thickness of the two bars that go all along its top, and all along its bottom.
    pub top: i64,
    pub bottom: i64,
    /// What stands between them: over every support, and in every span.
    pub over: Vec<Extra>,
    pub under: Vec<Extra>,
    pub ties: Vec<Ties>,
}

impl Tied {
    /// The top bars over a support, and the bottom bars of a span.
    pub fn top_at(&self, j: usize) -> Face {
        Face {
            corner: self.top,
            more: self.over[j].row,
        }
    }

    pub fn bottom_of(&self, i: usize) -> Face {
        Face {
            corner: self.bottom,
            more: self.under[i].row,
        }
    }
}

/// What the stirrups of a span are chosen for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Asked {
    /// From the face to the middle of the bars pulled.
    pub a: f64,
    /// The farthest they may stand to hold the bars.
    pub hold: f64,
    /// How many times larger a shear force they are to carry.
    pub times: f64,
}

impl<'a> Line<'a> {
    /// The spans with what their places must take.
    pub fn ready(&self) -> Vec<Ready<'a>> {
        self.spans.iter().cloned().map(Ready::new).collect()
    }

    /// The widths of the supports of a span where they are the last of the line.
    fn ends(&self, i: usize) -> [Option<f64>; 2] {
        let last = self.spans.len();
        [
            (i == 0).then(|| self.supports[0].width),
            (i + 1 == last).then(|| self.supports[last].width),
        ]
    }

    pub fn length(&self) -> f64 {
        let ends = self.supports[0].width + self.supports[self.supports.len() - 1].width;
        self.spans.iter().map(|s| s.length).sum::<f64>() + ends / 2.0
    }
}

impl Judge<'_> {
    /// How the bars between the corners stand: so many in the first row and the rest in a
    /// second; none when they do not fit. `middle`: none can stand in the middle.
    pub fn rows(&self, line: &Line, b: f64, f: Face, top: bool, middle: bool) -> Option<[u32; 2]> {
        let g = &self.norms.details().gap;
        let (c, d) = (f.corner as f64, f.more.d as f64);
        let gap = if top { g.top } else { g.bottom };
        let across = b - 2.0 * (line.beside + self.tie.d) - c;
        if across - c < gap.max(c) {
            return None;
        }
        let fits = |m: u32| {
            let step = across / f64::from(m + 1);
            (!middle || m.is_multiple_of(2))
                && step - (c + d) / 2.0 >= gap.max(c).max(d)
                && (m < 2 || step - d >= gap.max(d))
        };
        let n = f.more.n;
        if n == 0 {
            return Some([0, 0]);
        }
        let first = (1..=n).rev().find(|m| fits(*m)).unwrap_or(0);
        let rest = n - first;
        if rest == 0 {
            return Some([first, 0]);
        }
        let step = (b - 2.0 * (line.beside + self.tie.d) - d) / f64::from(rest.max(2) - 1);
        let second = rest >= 2 && step - d >= gap.max(d) && (!middle || rest.is_multiple_of(2));
        second.then_some([first, rest])
    }

    /// The bars of a face about the middle of the beam, and from the face to their middle.
    /// `shares` are how much of their strength the corner bars and the others have.
    fn bars(&self, line: &Line, s: &Span, f: Face, top: bool, shares: [f64; 2]) -> (Vec<Bar>, f64) {
        let (c, d) = (f.corner as f64, f.more.d as f64);
        let edge = if top { line.over } else { line.under } + self.tie.d;
        let half = |d: f64| s.b / 2.0 - line.beside - self.tie.d - d / 2.0;
        let [first, second] = self.rows(line, s.b, f, top, false).unwrap_or([f.more.n, 0]);
        let mut out = Vec::new();
        let mut add = |x: f64, deep: f64, a: f64| {
            let y = s.h / 2.0 - deep;
            out.push(Bar {
                x,
                y: if top { y } else { -y },
                area: a,
            });
        };
        for x in [-half(c), half(c)] {
            add(x, edge + c / 2.0, area(c) * shares[0]);
        }
        for i in 1..=first {
            let x = -half(c) + 2.0 * half(c) * f64::from(i) / f64::from(first + 1);
            add(x, edge + d / 2.0, area(d) * shares[1]);
        }
        let deep = edge + line.row + d / 2.0;
        for i in 0..second {
            let x = -half(d) + 2.0 * half(d) * f64::from(i) / f64::from(second - 1);
            add(x, deep, area(d) * shares[1]);
        }
        let steel: f64 = out.iter().map(|b| b.area).sum();
        let a = out
            .iter()
            .map(|b| b.area * (s.h / 2.0 - b.y.abs()))
            .sum::<f64>()
            / steel;
        (out, a)
    }

    /// Whether so many bars may stand at a face: no fewer than the code has there, no more than
    /// concrete is let to be filled with.
    fn between(&self, s: &Span, f: Face, a: f64) -> bool {
        let pct = 100.0 * f.steel() / (s.b * (s.h - a));
        let least = self.norms.details().least.stocky_pct;
        (least..=practice().beam.most_pct).contains(&pct)
    }

    /// The legs of a stirrup: a wide beam has two rings side by side.
    fn legs(&self, b: f64) -> f64 {
        match b < self.norms.details().frame.four_legs_mm {
            true => 2.0,
            false => 4.0,
        }
    }

    /// The section of a beam with the bars that are pulled, and those of the other face.
    fn cut(
        &self,
        line: &Line,
        s: &Span,
        face: Face,
        top: bool,
        shares: [f64; 2],
        other: Option<Face>,
    ) -> Option<Cut> {
        let (mut bars, a) = self.bars(line, s, face, top, shares);
        if let Some(o) = other {
            bars.extend(self.bars(line, s, o, !top, [1.0; 2]).0);
        }
        let of = |lasts: Duration| -> Option<Section> {
            let (c, r) = materials(self.norms, s.concrete, self.rebar, lasts, false)?;
            Some(Section::new(Shape::rect(s.b, s.h, bars.clone())?, c, r))
        };
        let made = as_made(self.norms, s.concrete, self.rebar)?;
        Some(Cut {
            strength: [of(Duration::Full)?, of(Duration::Long)?],
            made: Pulled::section(s.b, s.h, &bars, made)?,
            bars,
            face,
            a,
        })
    }

    /// Whether a section takes what a place needs.
    fn holds(&self, cut: &Cut, spot: &Spot, top: bool) -> bool {
        spot.strength.iter().zip(&cut.strength).all(|(t, section)| {
            let m = t.moment(top);
            m <= 0.0
                || t.n.iter().all(|n| {
                    section.holds(&Forces {
                        n: *n,
                        mx: if top { -m } else { m },
                        my: t.side,
                    })
                })
        })
    }

    /// The width of the cracks at the places where the moments are the largest, against what
    /// the code allows.
    fn cracks(&self, s: &Span, cut: &Cut, spots: &[&Spot], top: bool) -> f64 {
        let (Some(concrete), Some(steel)) = (
            self.norms.concrete(s.concrete),
            self.norms.rebar(self.rebar),
        ) else {
            return f64::INFINITY;
        };
        let p = Pulled {
            by: &self.norms.details().crack,
            b: s.b,
            h: s.h,
            bars: &cut.bars,
            steel: cut.face.steel(),
            d: cut.face.mean(),
            a: cut.a,
            ribbed: true,
            section: &cut.made,
            es: steel.es_mpa,
            concrete,
            top,
        };
        let mut out = 0.0f64;
        for k in 0..2 {
            let by = |s: &Spot| s.service[k].moment(top);
            let Some(at) = spots.iter().max_by(|a, b| by(a).total_cmp(&by(b))) else {
                return 0.0;
            };
            let [long, all] = at.service.map(|t| Opens {
                n: t.n[0],
                m: t.moment(top),
            });
            out = out.max(p.used(long, all));
        }
        out
    }

    fn whole_length(&self, d: f64, concrete: &str) -> f64 {
        let r = self.norms.details();
        let rbt = self.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
        let rs = self.norms.rebar(self.rebar).map_or(400.0, |s| s.rs_mpa);
        r.whole_length(d, true, rs, rbt)
    }

    /// How much of its strength a top bar has at the face of the last support: it goes to the
    /// far side of it and down into it as deep as the beam.
    fn at_end(&self, line: &Line, s: &Span, width: f64, d: f64) -> f64 {
        let r = &self.norms.details().bend;
        let mandrel = if d < r.thick_from_mm {
            r.ribbed
        } else {
            r.ribbed_thick
        };
        let radius = (mandrel + 1.0) / 2.0 * d;
        let ahead = width - line.beside - self.tie.d - d;
        let down = s.h - line.over - line.under - 2.0 * self.tie.d - d;
        // The arc is shorter than its two sides.
        let bent = (2.0 - core::f64::consts::FRAC_PI_2) * radius;
        let has = (ahead + down - bent).max(ahead);
        (has / self.whole_length(d, s.concrete)).clamp(0.0, 1.0)
    }

    /// How far past a face bars go that end between the supports: to where the others are
    /// enough, further by what an inclined crack shifts the pull, and no less than concrete
    /// needs to hold them.
    fn reach(&self, r: &Ready, from_left: bool, enough: &[bool], d: f64, ties: &Ties) -> f64 {
        let half = r.free / 2.0;
        let way = |s: &Spot| if from_left { s.x } else { r.free - s.x };
        let mut far = 0.0f64;
        for (s, ok) in r.spots.iter().zip(enough) {
            if way(s) <= half && !ok {
                // To the next place, where the others were found to be enough.
                let next = r.spots.iter().map(way).filter(|x| *x > way(s) + 1.0);
                far = far.max(next.fold(f64::INFINITY, f64::min).min(half));
            }
        }
        if far >= half {
            return half;
        }
        let near = r.spots.iter().filter(|s| way(s) <= far + 1.0);
        let v = near
            .flat_map(|s| &s.strength)
            .fold(0.0f64, |a, t| a.max(t.v));
        let shift = shifted(v, self.by_mm(r.span.b, ties.dense), d);
        let whole = self.whole_length(d, r.span.concrete);
        let step = practice().round_mm;
        (((far + shift).max(whole) / step).ceil() * step).min(half)
    }

    /// What the stirrups of a beam `b` wide carry by the millimetre with a step.
    fn by_mm(&self, b: f64, step: i64) -> f64 {
        self.tie.rsw * self.legs(b) * area(self.tie.d) / step as f64
    }

    /// The least the other face of a beam has: a pull goes through both.
    fn other(&self) -> Face {
        Face {
            corner: self.shop.main[0],
            more: Row::default(),
        }
    }

    /// The numbers of bars tried between the corners.
    const TRIED: core::ops::RangeInclusive<u32> = 1..=8;

    /// What bars cost a second row more.
    fn piece(&self, line: &Line, b: f64, f: Face, top: bool) -> f64 {
        let k = &self.shop.kinds;
        let second = self.rows(line, b, f, top, false).is_some_and(|r| r[1] > 0);
        k.piece + if second { k.row } else { 0.0 }
    }

    /// The top bars of a line with corners `corner` thick; none when there are no bars between
    /// them that are enough.
    pub fn top(
        &self,
        line: &Line,
        all: &[Ready],
        ties: &[Ties],
        corner: i64,
        set: &[i64],
    ) -> Option<Options> {
        let two = Face {
            corner,
            more: Row::default(),
        };
        let last = line.supports.len() - 1;
        let other = self.other();
        // Where the two in the corners are enough.
        let mut enough = Vec::new();
        for r in all {
            self.rows(line, r.span.b, two, true, false)?;
            let cut = self.cut(line, &r.span, two, true, [1.0; 2], Some(other))?;
            enough.push(
                r.spots
                    .iter()
                    .map(|s| self.holds(&cut, s, true))
                    .collect::<Vec<_>>(),
            );
        }
        let mut more = Vec::new();
        for (j, support) in line.supports.iter().enumerate() {
            // The spans to its two sides, and the places in the half of each next to it.
            let mut sides: Vec<(usize, bool)> = Vec::new();
            if j > 0 {
                sides.push((j - 1, false));
            }
            if j < last {
                sides.push((j, true));
            }
            let near = |&(i, left): &(usize, bool)| -> Vec<&Spot> {
                let r = &all[i];
                let is = |s: &&Spot| (s.x <= r.free / 2.0) == left;
                r.spots.iter().filter(is).collect()
            };
            let share = |d: i64| match j == 0 || j == last {
                true => self.at_end(line, &all[sides[0].0].span, support.width, d as f64),
                false => 1.0,
            };
            let holds = |face: Face| {
                sides.iter().all(|side| {
                    let span = &all[side.0].span;
                    let shares = [share(corner), share(face.more.d.max(1))];
                    let fits = self
                        .rows(line, span.b, face, true, support.middle)
                        .is_some();
                    let cut = fits
                        .then(|| self.cut(line, span, face, true, shares, Some(other)))
                        .flatten();
                    let spots = near(side);
                    cut.is_some_and(|cut| {
                        self.between(span, face, cut.a)
                            && spots.iter().all(|s| self.holds(&cut, s, true))
                            && self.cracks(span, &cut, &spots, true) <= 1.0
                    })
                })
            };
            let mut by = BTreeMap::new();
            if holds(two) {
                by.insert(0, Extra::default());
                more.push(by);
                continue;
            }
            for d in set.iter().filter(|d| **d >= corner) {
                let face = |n: u32| Face {
                    corner,
                    more: Row { n, d: *d },
                };
                let Some(n) = Self::TRIED.into_iter().find(|n| holds(face(*n))) else {
                    continue;
                };
                let reach = sides.iter().map(|(i, left)| {
                    self.reach(&all[*i], *left, &enough[*i], *d as f64, &ties[*i])
                });
                let reach = reach.fold(0.0f64, f64::max);
                let one = self.over_support(line, j, reach);
                let b = all[sides[0].0].span.b;
                let price = self.shop.bars(*d as f64, f64::from(n) * one / 1000.0)
                    + self.piece(line, b, face(n), true);
                by.insert(
                    *d,
                    Extra {
                        row: Row { n, d: *d },
                        reach,
                        price,
                    },
                );
            }
            if by.is_empty() {
                return None;
            }
            more.push(by);
        }
        let one = line.length() + self.bend(line, 0) + self.bend(line, last - 1);
        Some(Options {
            corner,
            price: self.through(line, one, corner),
            more,
        })
    }

    /// How far a top bar goes down into the last support of a line, as deep as the span `i`.
    pub fn bend(&self, line: &Line, i: usize) -> f64 {
        line.spans[i].h - line.over - line.under - 2.0 * self.tie.d
    }

    /// How long a bar over the support `j` is that reaches so far past its faces.
    pub fn over_support(&self, line: &Line, j: usize, reach: f64) -> f64 {
        let width = line.supports[j].width;
        let last = line.spans.len();
        match j {
            0 => width + self.bend(line, 0) + reach,
            _ if j == last => width + self.bend(line, last - 1) + reach,
            _ => width + 2.0 * reach,
        }
    }

    /// The stirrups that hang up what a beam brings that lies on another: half to each side.
    pub fn hung(&self, h: &Hung) -> u32 {
        let one = 2.0 * area(self.tie.d) * self.tie.rsw;
        2 * ((h.force / one / 2.0).ceil() as u32).max(1)
    }

    /// What two bars cost that go the whole length `one` of a line.
    fn through(&self, line: &Line, one: f64, d: i64) -> f64 {
        let laps = self.laps(one, d as f64, line.spans[0].concrete);
        self.shop.bars(d as f64, 2.0 * (one + laps) / 1000.0) + self.shop.kinds.piece
    }

    /// How long all the laps of a bar are that is as long as a line.
    pub fn laps(&self, length: f64, d: f64, concrete: &str) -> f64 {
        let stock = self.shop.stock[self.shop.stock.len() - 1] as f64;
        let r = self.norms.details();
        let lap = r.lapped(d, self.whole_length(d, concrete), true);
        let more = ((length - stock) / (stock - lap)).ceil().max(0.0);
        more * lap
    }

    /// How long a bar between the corners of a bottom is: past the faces of both supports.
    pub fn from_support(free: f64, d: i64) -> f64 {
        free + 2.0 * (15.0 * d as f64).max(200.0)
    }

    /// The bottom bars of a line, as [`Judge::top`].
    pub fn bottom(&self, line: &Line, all: &[Ready], corner: i64, set: &[i64]) -> Option<Options> {
        let mut more = Vec::new();
        for (i, r) in all.iter().enumerate() {
            let middle = line.supports[i].middle || line.supports[i + 1].middle;
            let spots: Vec<&Spot> = r.spots.iter().collect();
            let holds = |face: Face| {
                let fits = self.rows(line, r.span.b, face, false, middle).is_some();
                let cut = fits
                    .then(|| self.cut(line, &r.span, face, false, [1.0; 2], Some(self.other())))
                    .flatten();
                cut.is_some_and(|cut| {
                    self.between(&r.span, face, cut.a)
                        && spots.iter().all(|s| self.holds(&cut, s, false))
                        && self.cracks(&r.span, &cut, &spots, false) <= 1.0
                })
            };
            let mut by = BTreeMap::new();
            let two = Face {
                corner,
                more: Row::default(),
            };
            if holds(two) {
                by.insert(0, Extra::default());
                more.push(by);
                continue;
            }
            for d in set.iter().filter(|d| **d >= corner) {
                let face = |n: u32| Face {
                    corner,
                    more: Row { n, d: *d },
                };
                let Some(n) = Self::TRIED.into_iter().find(|n| holds(face(*n))) else {
                    continue;
                };
                let one = Self::from_support(r.free, *d);
                let price = self.shop.bars(*d as f64, f64::from(n) * one / 1000.0)
                    + self.piece(line, r.span.b, face(n), false);
                by.insert(
                    *d,
                    Extra {
                        row: Row { n, d: *d },
                        reach: 0.0,
                        price,
                    },
                );
            }
            if by.is_empty() {
                return None;
            }
            more.push(by);
        }
        Some(Options {
            corner,
            price: self.through(line, line.length(), corner),
            more,
        })
    }

    /// The web of a span: `a` is from the face to the middle of the bars pulled.
    fn web(&self, s: &Span, a: f64, n: f64, lasts: bool) -> Option<Web> {
        let c = self.norms.concrete(s.concrete)?;
        let k = if lasts {
            self.norms.sections().long
        } else {
            1.0
        };
        Some(Web {
            b: s.b,
            h0: s.h - a,
            rb: c.rb_mpa * k,
            rbt: c.rbt_mpa * k,
            along: n / (s.b * s.h),
        })
    }

    /// The share of its strength a place takes of stirrups with a step, with the torsion on
    /// the concrete between the cracks; without an end where the step is wider than the code
    /// has it.
    fn sheared(&self, s: &Span, ask: &Asked, spot: &Spot, step: i64) -> f64 {
        let sections = self.norms.sections();
        let by: &Shear = &sections.shear;
        let rule = &self.norms.details().step;
        let ties = Stirrups {
            area: self.legs(s.b) * area(self.tie.d),
            step: step as f64,
            rsw: self.tie.rsw,
        };
        let mut out = 0.0f64;
        for (t, lasts) in spot.strength.iter().zip([false, true]) {
            let v = t.v * ask.times;
            for n in t.n {
                let Some(web) = self.web(s, ask.a, n, lasts) else {
                    return f64::INFINITY;
                };
                let alone = web.weakest(by, None).force();
                let most = match v <= alone {
                    true => (rule.plain_depths * web.h0).min(rule.plain_mm),
                    false => (rule.needed_depths * web.h0)
                        .min(rule.needed_mm)
                        .min(web.widest_step(v)),
                };
                if step as f64 > most.min(ask.hold) {
                    return f64::INFINITY;
                }
                let twist = sections.torsion * web.rb * s.b * s.b * s.h;
                let strip = v / web.strip(by).max(1e-9) + t.twist / twist;
                out = out
                    .max(v / web.weakest(by, Some(&ties)).force().max(1e-9))
                    .max(strip);
            }
        }
        out
    }

    /// How the places of a span are used with stirrups of each of the steps.
    pub fn by_steps(&self, r: &Ready, ask: &Asked, steps: &[i64]) -> Vec<Vec<f64>> {
        let of = |step: &i64| {
            r.spots
                .iter()
                .map(|s| self.sheared(&r.span, ask, s, *step))
                .collect()
        };
        steps.iter().map(of).collect()
    }

    /// The stirrups of a span with two steps, and what they cost; none when they are too few,
    /// or when nothing is left between the zones of the closer one.
    /// `near` and `wide` are how its places are used with each ([`Judge::by_steps`]).
    pub fn ties(
        &self,
        line: &Line,
        r: &Ready,
        times: f64,
        (dense, near): (i64, &[f64]),
        (step, wide): (i64, &[f64]),
    ) -> Option<(Ties, f64)> {
        let half = r.free / 2.0;
        let way = |s: &Spot| s.x.min(r.free - s.x);
        let (mut zone, mut used) = (0.0f64, 0.0f64);
        for ((s, near), wide) in r.spots.iter().zip(near).zip(wide) {
            if *wide <= 1.0 {
                used = used.max(*wide);
                continue;
            }
            if *near > 1.0 {
                return None;
            }
            used = used.max(*near);
            // To the next place, where the wider step is enough.
            let next = r.spots.iter().map(way).filter(|x| *x > way(s) + 1.0);
            zone = zone.max(next.fold(f64::INFINITY, f64::min).min(half));
        }
        if dense < step {
            let by = practice().round_mm;
            zone = ((zone.max(r.free / 4.0) / by).ceil() * by).min(half);
        }
        if step == dense {
            zone = 0.0;
        } else if zone >= half {
            // The zones of the two supports meet: one step all along, a choice of its own.
            return None;
        }
        let t = Ties {
            dense,
            step,
            zone,
            used: used / times,
        };
        let metres = f64::from(Self::count(r, &t)) * self.ring(line, &r.span) / 1000.0;
        Some((t, self.shop.ties(self.tie.d, metres)))
    }

    /// How many stirrups a span has.
    pub fn count(r: &Ready, t: &Ties) -> u32 {
        let dense = 2.0 * (t.zone / t.dense as f64).ceil();
        (dense + ((r.free - 2.0 * t.zone) / t.step as f64).ceil() + 1.0) as u32
    }

    /// The length of the bar a stirrup is bent of, mm.
    pub fn ring(&self, line: &Line, s: &Span) -> f64 {
        let high = 2.0 * (s.h - line.under - line.over);
        let rings = self.legs(s.b) / 2.0;
        2.0 * (s.b - 2.0 * line.beside) + rings * (high + 20.0 * self.tie.d)
    }

    /// How many times larger a load has to be to bend a span until it falls: what its bars at
    /// both supports and between them take, against what they are asked for.
    pub fn warns(&self, line: &Line, r: &Ready, over: [Face; 2], under: Face) -> f64 {
        let half = r.free / 2.0;
        let most = |face: Face, top: bool| -> f64 {
            let cut = self.cut(line, &r.span, face, top, [1.0; 2], None);
            // The other face is the one pressed.
            let to = if top { [0.0, -1.0] } else { [0.0, 1.0] };
            cut.and_then(|c| c.strength[0].most(0.0, to))
                .map_or(0.0, |m| m.m)
        };
        let asked = |top: bool, near: &dyn Fn(f64) -> bool| -> f64 {
            let spots = r.spots.iter().filter(|s| near(s.x));
            spots
                .flat_map(|s| &s.strength)
                .fold(0.0f64, |a, t| a.max(t.moment(top)))
        };
        let has = (most(over[0], true) + most(over[1], true)) / 2.0 + most(under, false);
        let needs = (asked(true, &|x| x <= half) + asked(true, &|x| x > half)) / 2.0
            + asked(false, &|_| true);
        if needs > 0.0 {
            has / needs
        } else {
            f64::INFINITY
        }
    }

    /// From the face of a beam to the middle of its bars, the larger of its two faces.
    pub fn deep(&self, line: &Line, s: &Span, top: Face, bottom: Face) -> f64 {
        let of = |f: Face, top: bool| self.bars(line, s, f, top, [1.0; 2]).1;
        of(top, true).max(of(bottom, false))
    }

    /// How the bars of a face of a span are used in its places `near`, those of the other face
    /// with them; at the end of a line they have a part of their strength.
    pub fn used(
        &self,
        line: &Line,
        r: &Ready,
        [face, other]: [Face; 2],
        top: bool,
        end: Option<f64>,
        near: &dyn Fn(f64) -> bool,
    ) -> Option<Used> {
        let shares = match end {
            Some(width) => {
                let of = |d: i64| self.at_end(line, &r.span, width, d.max(1) as f64);
                [of(face.corner), of(face.more.d)]
            }
            None => [1.0; 2],
        };
        let cut = self.cut(line, &r.span, face, top, shares, Some(other))?;
        let spots: Vec<&Spot> = r.spots.iter().filter(|s| near(s.x)).collect();
        let mut out = Used {
            crack: self.cracks(&r.span, &cut, &spots, top),
            ..Used::default()
        };
        for s in &spots {
            for (t, section) in s.strength.iter().zip(&cut.strength) {
                let m = t.moment(top);
                if m <= 0.0 {
                    continue;
                }
                for n in t.n {
                    let f = Forces {
                        n,
                        mx: if top { -m } else { m },
                        my: t.side,
                    };
                    let used = worse(section, &f, out.strength);
                    if let Some(used) = used {
                        out.strength = used;
                        out.at = s.x + r.start;
                        out.combination = t.by[usize::from(!top)];
                        out.m = m;
                    }
                }
            }
        }
        Some(out)
    }
}

impl Judge<'_> {
    /// How a span of a line is used: its bottom, and its top at the two ends.
    pub fn faces(&self, line: &Line, r: &Ready, i: usize, t: &Tied) -> [Option<Used>; 3] {
        let half = r.free / 2.0;
        let (over, under) = ([t.top_at(i), t.top_at(i + 1)], t.bottom_of(i));
        let ends = line.ends(i);
        let top = |k: usize| {
            let near = |x: f64| (x <= half) == (k == 0);
            self.used(line, r, [over[k], under], true, ends[k], &near)
        };
        let bottom = self.used(line, r, [under, over[0]], false, None, &|_| true);
        [bottom, top(0), top(1)]
    }

    /// Whether a span holds with all its bars where they are; whether with any one of the
    /// mistakes a site makes with them; and with its stirrups.
    pub fn stands(&self, line: &Line, r: &Ready, i: usize, t: &Tied) -> [bool; 3] {
        let used = self.faces(line, r, i, t).into_iter();
        let holds = used.flatten().all(|u| u.strength <= 1.0 && u.crack <= 1.0);
        let left = self.mistakes(line, r, i, t);
        let of = |ties: bool| {
            let mut kinds = left.iter().filter(|m| (m.0 == Mistake::Ties) == ties);
            kinds.all(|m| m.1 >= 1.0)
        };
        [holds, of(false), of(true)]
    }
}

/// A span as it was built, right or wrong.
struct Built {
    over: [Face; 2],
    under: Face,
    /// What is there of the corner bars and of the others, over the two supports and below.
    shares: [[f64; 2]; 3],
    /// By how much the top bars lie lower than they should.
    down: f64,
    /// The share of the strength concrete was ordered with.
    concrete: f64,
}

impl Judge<'_> {
    /// How many times the loads of use a span carries as it is built, by the strengths concrete
    /// and steel really have: the moments its bars take over the two supports and between them
    /// against those the loads make, together. Before it falls a beam bends, and hands over what
    /// one place cannot take to the others.
    fn carries(&self, line: &Line, r: &Ready, b: &Built) -> f64 {
        let s = &r.span;
        let Some((mut c, steel)) = as_made(self.norms, s.concrete, self.rebar) else {
            return 0.0;
        };
        c.rb *= b.concrete;
        let most = |face: Face, shares: [f64; 2], top: bool, other: Face| -> f64 {
            let mut bars = self.bars(line, s, face, top, shares).0;
            if top {
                bars.iter_mut().for_each(|q| q.y -= b.down);
            }
            bars.extend(self.bars(line, s, other, !top, [1.0; 2]).0);
            bars.retain(|q| q.area > 0.0);
            let to = if top { [0.0, -1.0] } else { [0.0, 1.0] };
            let section = Shape::rect(s.b, s.h, bars).map(|q| Section::new(q, c, steel));
            section.and_then(|q| q.most(0.0, to)).map_or(0.0, |m| m.m)
        };
        let has = (most(b.over[0], b.shares[0], true, b.under)
            + most(b.over[1], b.shares[1], true, b.under))
            / 2.0
            + most(b.under, b.shares[2], false, b.over[0]);
        let asked = |top: bool, near: &dyn Fn(f64) -> bool| -> f64 {
            let spots = r.spots.iter().filter(|q| near(q.x));
            spots.fold(0.0f64, |a, q| a.max(q.service[1].moment(top)))
        };
        let half = r.free / 2.0;
        let needs = (asked(true, &|x| x <= half) + asked(true, &|x| x > half)) / 2.0
            + asked(false, &|_| true);
        has / needs.max(1.0)
    }

    /// The same of the shear forces, with stirrups `times` as far apart.
    fn carries_shear(&self, r: &Ready, a: f64, ties: &Ties, times: f64) -> f64 {
        let s = &r.span;
        let (Some(c), Some(steel)) = (
            self.norms.concrete(s.concrete),
            self.norms.rebar(&self.tie.class),
        ) else {
            return 0.0;
        };
        let by = &self.norms.sections().shear;
        let mut out = f64::INFINITY;
        for q in &r.spots {
            let near = q.x.min(r.free - q.x) < ties.zone;
            let step = if near { ties.dense } else { ties.step };
            let ties = Stirrups {
                area: self.legs(s.b) * area(self.tie.d),
                step: step as f64 * times,
                rsw: self.tie.rsw * steel.rs_n_mpa / steel.rs_mpa,
            };
            let web = Web {
                b: s.b,
                h0: s.h - a,
                rb: c.rb_n_mpa,
                rbt: c.rbt_n_mpa,
                along: 0.0,
            };
            out = out.min(web.weakest(by, Some(&ties)).force() / q.service[1].v.max(1.0));
        }
        out
    }

    /// What each mistake of those who build leaves of the span `i` of a line: how many times the
    /// loads of use it still carries.
    pub fn mistakes(&self, line: &Line, r: &Ready, i: usize, t: &Tied) -> Vec<(Mistake, f64)> {
        let m = &practice().mistake;
        let (over, under) = ([t.top_at(i), t.top_at(i + 1)], t.bottom_of(i));
        let (ends, ties) = (line.ends(i), &t.ties[i]);
        let share = |f: Face, end: Option<f64>| match end {
            Some(width) => {
                [f.corner, f.more.d].map(|d| self.at_end(line, &r.span, width, d.max(1) as f64))
            }
            None => [1.0; 2],
        };
        let right = || Built {
            over,
            under,
            shares: [share(over[0], ends[0]), share(over[1], ends[1]), [1.0; 2]],
            down: 0.0,
            concrete: 1.0,
        };
        // One bar less: of those between the corners, which are never thinner, or else of the
        // two in them.
        let less = |f: Face, shares: [f64; 2]| -> (Face, [f64; 2]) {
            let mut f = f;
            if f.more.n > 0 {
                f.more.n -= 1;
                (f, shares)
            } else {
                (f, [shares[0] / 2.0, shares[1]])
            }
        };
        let mut bottom = right();
        (bottom.under, bottom.shares[2]) = less(under, [1.0; 2]);
        let top = |k: usize| {
            let mut b = right();
            (b.over[k], b.shares[k]) = less(over[k], b.shares[k]);
            self.carries(line, r, &b)
        };
        let trodden = Built {
            down: m.down_mm,
            ..right()
        };
        let weak = Built {
            concrete: m.concrete,
            ..right()
        };
        let a = self.deep(line, &r.span, over[0], under);
        vec![
            (Mistake::Bottom, self.carries(line, r, &bottom)),
            (Mistake::Top, top(0).min(top(1))),
            (Mistake::Trodden, self.carries(line, r, &trodden)),
            (Mistake::Ties, self.carries_shear(r, a, ties, 2.0)),
            (Mistake::Concrete, self.carries(line, r, &weak)),
        ]
    }
}

/// What a span can do for the joint at one of its ends while it carries its loads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndHolds {
    /// The moment there that pulls its top.
    pub hog: f64,
    /// The one that pulls its bottom, whatever the span carries.
    under: f64,
    /// What its bottom between the supports and its top at the other end have for both, and
    /// what the loads take of that.
    has: f64,
    needs: f64,
}

impl EndHolds {
    /// The moment at the end that pulls the bottom, with `times` the loads: a span that carries
    /// more helps less, and in the end not at all.
    pub fn sag(&self, times: f64) -> f64 {
        self.under.min(self.has - times * self.needs)
    }
}

impl Judge<'_> {
    /// What the span `i` of a line can do for the joint at its end `end`: by the strengths
    /// concrete and steel really have against the loads of use when it is `made`, else by those
    /// of the design against its loads.
    pub fn end_holds(
        &self,
        line: &Line,
        r: &Ready,
        i: usize,
        t: &Tied,
        (end, made): (usize, bool),
    ) -> Option<EndHolds> {
        let s = &r.span;
        let (c, steel) = match made {
            true => as_made(self.norms, s.concrete, self.rebar)?,
            false => materials(self.norms, s.concrete, self.rebar, Duration::Long, false)?,
        };
        let (over, under) = ([t.top_at(i), t.top_at(i + 1)], t.bottom_of(i));
        let most = |face: Face, shares: [f64; 2], top: bool, other: Face| -> f64 {
            let mut bars = self.bars(line, s, face, top, shares).0;
            bars.extend(self.bars(line, s, other, !top, [1.0; 2]).0);
            bars.retain(|q| q.area > 0.0);
            let to = if top { [0.0, -1.0] } else { [0.0, 1.0] };
            let section = Shape::rect(s.b, s.h, bars).map(|q| Section::new(q, c, steel));
            section.and_then(|q| q.most(0.0, to)).map_or(0.0, |m| m.m)
        };
        // At the last support the top bars are bent down, the bottom ones end straight.
        let width = line.ends(i);
        let share = |j: usize| match width[j] {
            Some(w) => {
                [over[j].corner, over[j].more.d].map(|d| self.at_end(line, s, w, d.max(1) as f64))
            }
            None => [1.0; 2],
        };
        let straight = |j: usize| match width[j] {
            Some(w) => {
                let d = under.corner as f64;
                let has = (w - line.beside - self.tie.d) / self.whole_length(d, s.concrete);
                [has.clamp(0.0, 1.0), 0.0]
            }
            None => [1.0, 0.0],
        };
        let asked = |top: bool, near: &dyn Fn(f64) -> bool| -> f64 {
            let spots = r.spots.iter().filter(|q| near(q.x));
            let of = |q: &Spot| match made {
                true => q.service[1].moment(top),
                false => q.strength[0].moment(top).max(q.strength[1].moment(top)),
            };
            spots.fold(0.0f64, |a, q| a.max(of(q)))
        };
        let half = r.free / 2.0;
        let hogs = [asked(true, &|x| x <= half), asked(true, &|x| x > half)];
        let far = 1 - end;
        Some(EndHolds {
            hog: most(over[end], share(end), true, under),
            under: most(under, straight(end), false, over[end]),
            has: 2.0 * most(under, [1.0; 2], false, over[0])
                + most(over[far], share(far), true, under).min(hogs[far]),
            needs: hogs[0] + hogs[1] + 2.0 * asked(false, &|_| true),
        })
    }
}

/// How far past the place where a bar is no longer needed it goes on: a crack that leans takes
/// the pull further than the moment says. `v` is the shear force there, N, and `by_mm` what the
/// stirrups carry by the millimetre.
pub fn shifted(v: f64, by_mm: f64, d: f64) -> f64 {
    v / (2.0 * by_mm) + 5.0 * d
}

/// How much of the strength of a section some forces take, when it is more than `than`. The
/// whole way to the limit is looked at only then.
pub fn worse(section: &Section, f: &Forces, than: f64) -> Option<f64> {
    if than > 0.0 {
        let less = Forces {
            n: f.n / than,
            mx: f.mx / than,
            my: f.my / than,
        };
        if section.holds(&less) {
            return None;
        }
    }
    Some(section.used(f)).filter(|u| *u > than)
}
