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
//!
//! A beam under the feet of rafters is pushed aside as well (PR 5.4): between its columns it bends
//! in its level plane, where its stirrups have only their upper and lower legs, and it is twisted,
//! for the feet push at its top. The bars at a face and the stirrups hold it together where a crack
//! winds round it ([`sikkatu_norms::sections::Winds`]), and they do that beside what they do
//! against the moment and the shear.

use std::collections::BTreeMap;

use sikkatu_model::design::Mistake;
use sikkatu_norms::sections::Shear;
use sikkatu_norms::{Duration, NormPackage};

use crate::acts::{largest, Act, Range, Run};
use crate::crack::{as_made, Opens, Pulled};
use crate::practice::{area, practice, Shop, TieBar};
use crate::rod::radius;
use crate::section::{materials, Forces, Section};
use crate::shape::{Bar, Shape};
use crate::shear::{Stirrups, Web};
use crate::yard::{stations, TOUCH};

/// The bars of a column as those of a beam meet them: so many side by side across the beam, in
/// tenths of a millimetre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Posts {
    pub n: u32,
    /// From the middle of the column to the two outer ones.
    pub far: i64,
    /// Half of the thickness of one, with its ribs.
    pub half: i64,
    /// How far beside the axis of the beam the middle of the column is.
    pub off: i64,
}

impl Posts {
    pub fn new(n: u32, [far, half, off]: [f64; 3]) -> Posts {
        let [far, half, off] = [far, half, off].map(|v| (v * 10.0).round() as i64);
        Posts { n, far, half, off }
    }

    /// Where across the beam each is, and half of its thickness.
    fn at(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        let mm = |v: i64| v as f64 / 10.0;
        let step = 2.0 * mm(self.far) / f64::from(self.n.max(2) - 1);
        let first = mm(self.off - self.far);
        (0..self.n).map(move |i| [first + step * f64::from(i), mm(self.half)])
    }

    /// What stands in a beam, by where across it each is and half of its thickness: two of a kind
    /// on both sides of its axis together, those there are the most of.
    pub fn of(all: impl Iterator<Item = [f64; 2]>) -> Studs {
        // How many there are on the one side and on the other.
        let mut lanes: BTreeMap<(i64, i64), [u32; 2]> = BTreeMap::new();
        for [v, half] in all {
            let lane = (v.abs().round() as i64, (half * 10.0).round() as i64);
            lanes.entry(lane).or_default()[usize::from(v > 0.5)] += 1;
        }
        let mut lanes: Vec<_> = lanes.into_iter().collect();
        lanes.sort_by_key(|(lane, n)| (std::cmp::Reverse(n[0] + n[1]), *lane));
        let post = |((v, half), n): ((i64, i64), [u32; 2])| match n {
            [0, _] => Posts::new(1, [0.0, half as f64 / 10.0, v as f64]),
            [_, 0] => Posts::new(1, [0.0, half as f64 / 10.0, -v as f64]),
            _ => Posts::new(2, [v as f64, half as f64 / 10.0, 0.0]),
        };
        let mut out = Studs::default();
        out.iter_mut()
            .zip(lanes)
            .for_each(|(o, l)| *o = Some(post(l)));
        out
    }
}

/// The studs of the roof about a support, by the lanes across the beam they stand in.
pub type Studs = [Option<Posts>; 3];

/// Bars of one diameter at one face of a beam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub n: u32,
    pub d: i64,
    /// The bars of the columns they pass, the studs of the roof and the bars of a flight.
    pub posts: [Option<Posts>; 5],
}

impl Row {
    pub fn steel(&self) -> f64 {
        f64::from(self.n) * area(self.d as f64)
    }
}

/// How far beside the middle of bars that go up through a beam askew, `half` of one thick with its
/// ribs and going `on` aside for each millimetre up, the side of a bar of the beam has to be that
/// is `own` thick to its side.
fn askew(half: f64, on: f64, own: f64) -> f64 {
    (half + own) * (1.0 + on * on).sqrt() - own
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
    /// Where the bars of a flight that ends in it come up through its underside, from its axis,
    /// and how far aside they go for each millimetre up.
    pub flight: Option<[f64; 2]>,
}

/// What a line of beams lies on: a column or another beam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Support {
    /// Along the line.
    pub width: f64,
    /// Where the bars of a beam of the other direction go under those of the line: how far from
    /// the middle of the support the outer faces of the two in its corners are, and how much
    /// deeper they lie.
    pub crossed: Option<[f64; 2]>,
    /// How thick those two are with their ribs, as far as it is known.
    pub thick: f64,
    /// Between those two there are more bars of that beam: there is no way down inside of them.
    pub busy: bool,
    /// The top bars of a line that ends over it can turn down only between those in its corners:
    /// there are to be no others there.
    pub bare: bool,
    /// Those of a higher beam turn down there about the bars in its corners: others lie under these.
    pub under: bool,
    /// How much higher than those of a lower beam behind it the top bars that turn down there lie:
    /// they end over these. Endless where nothing is in their way.
    pub deep: f64,
    /// The bars of the column that stands there.
    pub posts: Option<Posts>,
    /// The studs of the roof that stand in the beams about it.
    pub studs: Studs,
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
    /// How thick the bars along its top may be with their ribs, where the floor steps down.
    pub thickest: f64,
    /// How much deeper than the first row of a face the second one lies.
    pub row: f64,
    /// How much room there is under the first of its top bars where it is longer than a bar of the
    /// shops and has studs of the roof in it: a piece of a bar may have to lie under another.
    pub lap: Option<f64>,
}

impl Line<'_> {
    /// Whether studs of the roof stand in it.
    pub fn has_studs(&self) -> bool {
        self.supports.iter().any(|s| s.studs != Studs::default())
    }

    /// As if there were none: no bars go past them all, and it is they that have to move.
    pub fn forget_studs(&mut self) {
        self.supports
            .iter_mut()
            .for_each(|s| s.studs = Studs::default());
    }
}

/// Bars side by side between two others and among those that stand upright.
#[derive(Clone, Copy)]
struct Spread<'p> {
    /// The least from the middle of the last of them to that of the bar beside it, and between
    /// two of them.
    ends: f64,
    between: f64,
    /// Half of the thickness of one, with its ribs.
    half: f64,
    /// Where the upright ones are, and half of the thickness of each.
    posts: &'p [[f64; 2]],
}

impl Spread<'_> {
    fn free(&self, x: f64) -> bool {
        let beside = |p: &[f64; 2]| (x - p[0]).abs() >= p[1] + self.half - TOUCH;
        self.posts.iter().all(beside)
    }

    /// The places between two bars, one at each of `far`, that are free and nearest to the
    /// `even` ones; none when there are not so many.
    fn spread(&self, even: Vec<f64>, far: [f64; 2]) -> Option<Vec<f64>> {
        if even.iter().all(|x| self.free(*x)) {
            return Some(even);
        }
        // Along places no more than a millimetre apart: the least all of them are moved when the
        // last of the first ones is at this place or before it, and where it is then.
        let (first, last) = (far[0] + self.ends, far[1] - self.ends);
        if last < first {
            return None;
        }
        let parts = (last - first).ceil().max(1.0);
        let one = (last - first) / parts;
        let place = |i: u32| first + one * f64::from(i);
        let grid: Vec<f64> = (0..=parts as u32).map(place).collect();
        let step = (self.between / one.max(1e-3)).ceil() as usize;
        let mut before = vec![0.0; grid.len()];
        let mut from: Vec<Vec<usize>> = Vec::new();
        for (n, want) in even.iter().enumerate() {
            let mut best = (f64::INFINITY, 0);
            let mut here = Vec::with_capacity(grid.len());
            let mut at = Vec::with_capacity(grid.len());
            for (i, x) in grid.iter().enumerate() {
                let had = match (n, i.checked_sub(step)) {
                    (0, _) => 0.0,
                    (_, Some(k)) => before[k],
                    _ => f64::INFINITY,
                };
                let moved = had + (x - want).abs();
                if self.free(*x) && moved < best.0 - 1e-9 {
                    best = (moved, i);
                }
                here.push(best.0);
                at.push(best.1);
            }
            before = here;
            from.push(at);
        }
        let end = grid.len().checked_sub(1)?;
        if !before[end].is_finite() {
            return None;
        }
        let mut out = Vec::new();
        let mut to = end;
        for at in from.iter().rev() {
            let i = at[to];
            out.push(grid[i]);
            to = i.saturating_sub(step);
        }
        out.reverse();
        Some(out)
    }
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
    v_side: f64,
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
            t.v_side = t.v_side.max(largest(a.v_side));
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
    /// All the steel of that face.
    steel: f64,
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

impl Ties {
    /// The step so far from the left face of a span that is `free` between its faces.
    fn at(&self, x: f64, free: f64) -> i64 {
        match x.min(free - x) < self.zone {
            true => self.dense,
            false => self.step,
        }
    }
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
    /// The bars in the corners, at the top and at the bottom, and how far their middles are from
    /// the sides of the beam.
    pub corners: [i64; 2],
    pub beside: f64,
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

    /// The supports of a span where they are the last of the line.
    fn ends(&self, i: usize) -> [Option<Support>; 2] {
        let last = self.spans.len();
        [
            (i == 0).then(|| self.supports[0]),
            (i + 1 == last).then(|| self.supports[last]),
        ]
    }

    pub fn length(&self) -> f64 {
        let ends = self.supports[0].width + self.supports[self.supports.len() - 1].width;
        self.spans.iter().map(|s| s.length).sum::<f64>() + ends / 2.0
    }
}

impl Judge<'_> {
    /// The first row of the bars between those in the corners of a face of a beam `b` wide, `m` of
    /// them, when what is in the corners lies so much farther in on the two sides: as even as
    /// they may be beside the bars of the columns. None when they do not fit.
    pub fn first_row(
        &self,
        line: &Line,
        (b, f, top): (f64, Face, bool),
        m: u32,
        lanes: [f64; 2],
    ) -> Option<Vec<f64>> {
        let g = &self.norms.details().gap;
        let ribs = practice().spacer_mm.ribs;
        let (c, d) = (f.corner as f64, f.more.d as f64);
        let gap = if top { g.top } else { g.bottom };
        let inner = b - 2.0 * (line.beside + self.tie.d);
        let posts = f.more.posts.iter().flatten().flat_map(Posts::at);
        let posts: Vec<[f64; 2]> = posts.collect();
        let row = Spread {
            ends: (c + d) / 2.0 + gap.max(c).max(d),
            between: d + gap.max(d),
            half: ribs * d / 2.0,
            posts: &posts,
        };
        // Those in the corners sit in the bends of the stirrups.
        let side = (inner - ribs * c) / 2.0 - self.tie.sits(self.norms.details(), f.corner);
        let far = [lanes[0] - side, side - lanes[1]];
        let step = (far[1] - far[0]) / f64::from(m + 1);
        if step < row.ends || (m > 1 && step < row.between) {
            return None;
        }
        let even: Vec<f64> = (1..=m).map(|i| far[0] + step * f64::from(i)).collect();
        // The ends of the stirrups may turn back beside a corner, half way round a circle: the
        // bars keep off it on one side, where there is room for that.
        let r = self.tie.corner(self.norms.details(), f.corner);
        let sits = self.tie.sits(self.norms.details(), f.corner);
        let (near, high) = (
            self.tie.d / 2.0 + row.half,
            r - self.tie.d / 2.0 - sits - row.half,
        );
        let wide = ((r + near) * (r + near) - high * high).max(0.0).sqrt() - row.half;
        let hook = (inner + self.tie.d) / 2.0 - r;
        let hook = if lanes[1] > lanes[0] { -hook } else { hook };
        let hooked: Vec<[f64; 2]> = [posts.as_slice(), &[[hook, wide]]].concat();
        let beside = Spread {
            posts: &hooked,
            ..row
        };
        let aside = beside.spread(even.clone(), far);
        aside.or_else(|| row.spread(even, far))
    }

    /// Where across a beam `b` wide the bars between those in the corners lie, in the first row
    /// and in a second one: as even as they may be beside the bars of the columns. None when
    /// they do not fit.
    pub fn places(&self, line: &Line, b: f64, f: Face, top: bool) -> Option<[Vec<f64>; 2]> {
        let g = &self.norms.details().gap;
        let ribs = practice().spacer_mm.ribs;
        let (c, d) = (f.corner as f64, f.more.d as f64);
        let gap = if top { g.top } else { g.bottom };
        let inner = b - 2.0 * (line.beside + self.tie.d);
        if inner - 2.0 * c < gap.max(c) {
            return None;
        }
        let n = f.more.n;
        let posts = f.more.posts.iter().flatten().flat_map(Posts::at);
        let posts: Vec<[f64; 2]> = posts.collect();
        let half = (inner - ribs * d) / 2.0;
        let between = d + gap.max(d);
        let first = |m: u32| self.first_row(line, (b, f, top), m, [0.0; 2]);
        // Those of a second row begin at the sides of the stirrups. Under the nets of a thick slab
        // it would lie in the middle of a beam, where it holds little.
        let over = if top { line.over } else { line.under };
        let deep = over + self.tie.d + line.row + d / 2.0;
        let second = |m: u32| -> Option<Vec<f64>> {
            const DEEPEST: f64 = 0.4;
            if deep > DEEPEST * line.spans[0].h {
                return None;
            }
            let row = Spread {
                ends: between,
                between,
                half: ribs * d / 2.0,
                posts: &posts,
            };
            let step = 2.0 * half / f64::from(m - 1);
            let ends = [-half, half];
            if (inner - d) / f64::from(m - 1) < between || !ends.iter().all(|x| row.free(*x)) {
                return None;
            }
            let even = (1..m - 1).map(|i| step * f64::from(i) - half).collect();
            let inside = row.spread(even, ends)?;
            Some([&ends[..1], &inside, &ends[1..]].concat())
        };
        (0..=n).rev().find_map(|m| {
            let above = if m > 0 { first(m)? } else { Vec::new() };
            let rest = match n - m {
                0 => Vec::new(),
                1 => return None,
                rest => second(rest)?,
            };
            Some([above, rest])
        })
    }

    /// The places of the bars `v` of a second row, all of them nearer to the middle of the beam,
    /// so that those at its sides are where `passes` lets them be: beside the bars of the columns
    /// and no nearer to each other than they may be. None when there is no room for that.
    pub fn nearer(
        &self,
        f: Face,
        top: bool,
        v: &[f64],
        passes: impl Fn(f64) -> bool,
    ) -> Option<Vec<f64>> {
        const STEP: f64 = 2.0;
        let g = &self.norms.details().gap;
        let d = f.more.d as f64;
        let between = d + if top { g.top } else { g.bottom }.max(d);
        let last = v.len().checked_sub(1).filter(|n| *n > 0)?;
        let half = practice().spacer_mm.ribs * d / 2.0;
        let posts = f.more.posts.iter().flatten().flat_map(Posts::at);
        let posts: Vec<[f64; 2]> = posts.collect();
        let row = Spread {
            ends: between,
            between,
            half,
            posts: &posts,
        };
        let sides = (0..).map(|i| v[last] - STEP * f64::from(i));
        let mut sides = sides.take_while(|x| 2.0 * x >= between * last as f64);
        sides.find_map(|side| {
            let place = |i: usize| side * (2.0 * i as f64 / last as f64 - 1.0);
            let all: Vec<f64> = (0..=last).map(place).collect();
            (passes(side) && all.iter().all(|x| row.free(*x))).then_some(all)
        })
    }

    /// How many of them lie in the first row and how many in the second.
    pub fn rows(&self, line: &Line, b: f64, f: Face, top: bool) -> Option<[u32; 2]> {
        let places = self.places(line, b, f, top)?;
        Some(places.map(|row| row.len() as u32))
    }

    /// Whether the two bars in the corners of a face, `d` thick, pass the bars of the columns, and
    /// those of the top the studs of the roof.
    fn passes(&self, line: &Line, b: f64, d: i64, top: bool) -> bool {
        let thick = practice().spacer_mm.ribs * d as f64;
        let sits = self.tie.sits(self.norms.details(), d);
        let far = b / 2.0 - line.beside - self.tie.d - sits - thick / 2.0;
        let studs = |s: &Support| s.studs.into_iter().flatten().filter(move |_| top);
        let mut posts = line
            .supports
            .iter()
            .flat_map(|s| s.posts.into_iter().chain(studs(s)));
        posts.all(|p| {
            p.at().all(|[x, half]| {
                let near = (x.abs() - far).abs();
                near >= half + thick / 2.0 - TOUCH
            })
        })
    }

    /// Whether the pieces of the two top bars in the corners, `d` thick, pass the studs of the roof
    /// where they are lapped: one beside the other, or one under the other.
    fn laps_past(&self, line: &Line, b: f64, d: i64) -> bool {
        let thick = practice().spacer_mm.ribs * d as f64;
        let sits = self.tie.sits(self.norms.details(), d);
        let beside = b / 2.0 - line.beside - self.tie.d - sits - 1.5 * thick;
        let clear = |[x, half]: [f64; 2]| {
            let near = (x.abs() - beside).abs();
            near >= half + thick / 2.0 - TOUCH
        };
        let mut studs = line.supports.iter().flat_map(|s| s.studs).flatten();
        let under = |room: f64| 2.0 * thick <= room + TOUCH;
        line.lap.is_none_or(under) || studs.all(|p| p.at().all(clear))
    }

    /// Whether the bars between those in the corners of a face leave room for a piece of one of
    /// these. Where a line is longer than any bar of the shops its corner bars are of pieces, one
    /// beside another where they are lapped, and one of them goes on so to the end of the line:
    /// aslant of the corner, half beside it and half under it, where no bars cross under it there.
    fn beside_a_piece(&self, line: &Line, b: f64, f: Face, (top, crossed): (bool, bool)) -> bool {
        let down = if top {
            2.0 * Self::leg(f.corner as f64)
        } else {
            0.0
        };
        let stock = self.shop.stock[self.shop.stock.len() - 1] as f64;
        if line.lap.is_some() || line.length() + down <= stock {
            return true;
        }
        let first = self.rows(line, b, f, top).map_or(0, |r| r[0]);
        let thick = practice().spacer_mm.ribs * f.corner as f64;
        let aslant = core::f64::consts::FRAC_1_SQRT_2;
        let by = if crossed { thick } else { thick * aslant };
        let fits = |lanes: [f64; 2]| self.first_row(line, (b, f, top), first, lanes).is_some();
        first == 0 || fits([by, 0.0]) || fits([0.0, by])
    }

    /// The bars of a face about the middle of the beam, where they lie with their ribs in the
    /// round corners of the stirrups, and from the face to their middle. `shares` are how much
    /// of their strength the corner bars and the others have.
    fn bars(&self, line: &Line, s: &Span, f: Face, top: bool, shares: [f64; 2]) -> (Vec<Bar>, f64) {
        let ribs = practice().spacer_mm.ribs;
        let (c, d) = (ribs * f.corner as f64, ribs * f.more.d as f64);
        let sits = self.tie.sits(self.norms.details(), f.corner);
        let edge = if top { line.over } else { line.under } + self.tie.d;
        let half = |d: f64| s.b / 2.0 - line.beside - self.tie.d - d / 2.0;
        let corner = half(c) - sits;
        let places = self.places(line, s.b, f, top).unwrap_or_default();
        let mut out = Vec::new();
        let mut add = |x: f64, deep: f64, a: f64| {
            let y = s.h / 2.0 - deep;
            out.push(Bar {
                x,
                y: if top { y } else { -y },
                area: a,
            });
        };
        let of = |d: i64| area(d as f64);
        for x in [-corner, corner] {
            add(x, edge + c / 2.0 + sits, of(f.corner) * shares[0]);
        }
        // Level with those in the corners: all of a row lie on the bars that cross them.
        let edge = edge + sits + d / 2.0;
        for (row, deep) in places.iter().zip([edge, edge + line.row]) {
            for x in row {
                add(*x, deep, of(f.more.d) * shares[1]);
            }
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
        let corners = 2.0 * area(face.corner as f64) * shares[0];
        Some(Cut {
            strength: [of(Duration::Full)?, of(Duration::Long)?],
            made: Pulled::section(s.b, s.h, &bars, made)?,
            bars,
            face,
            a,
            steel: corners + face.more.steel() * shares[1],
        })
    }

    /// How far from the side of a beam the middles of the bars in its corners are, those of a
    /// diameter.
    pub fn beside(&self, line: &Line, d: i64) -> f64 {
        let thick = practice().spacer_mm.ribs * d as f64;
        line.beside + self.tie.d + self.tie.sits(self.norms.details(), d) + thick / 2.0
    }

    /// The part of the moment that would twist the beam until it parts at a face that `t` takes:
    /// at the upper or the lower one, or at a side, with so much steel at it.
    fn winds(&self, s: &Span, t: &Take, side: bool, steel: f64, step: i64) -> f64 {
        if t.twist <= 0.0 {
            return 0.0;
        }
        let Some(rebar) = self.norms.rebar(self.rebar) else {
            return f64::INFINITY;
        };
        let leg = self.tie.rsw * area(self.tie.d) / step as f64;
        let z = if side { [s.h, s.b] } else { [s.b, s.h] };
        let winds = &self.norms.sections().winds;
        t.twist / winds.takes(z, leg, rebar.rs_mpa * steel).max(1e-9)
    }

    /// How much larger the moments of a place count where the same bars hold what twists it: on a
    /// circle, so that all of the one leaves nothing for the other.
    fn beside_twist(&self, cut: &Cut, s: &Span, t: &Take, step: i64) -> f64 {
        let part = self.winds(s, t, false, cut.steel, step);
        if part < 1.0 {
            1.0 / (1.0 - part * part).sqrt()
        } else {
            f64::INFINITY
        }
    }

    /// Whether a section takes what a place needs, with stirrups so far apart there.
    fn holds(&self, cut: &Cut, s: &Span, spot: &Spot, top: bool, step: i64) -> bool {
        spot.strength.iter().zip(&cut.strength).all(|(t, section)| {
            let m = t.moment(top);
            let k = self.beside_twist(cut, s, t, step);
            m <= 0.0
                || k.is_finite()
                    && t.n.iter().all(|n| {
                        section.holds(&Forces {
                            n: k * n,
                            mx: k * if top { -m } else { m },
                            my: k * t.side,
                        })
                    })
        })
    }

    /// The width of the cracks at the places where the moments are the largest, against what
    /// the code allows. A push aside pulls at the bars of a corner as well: it counts as so much
    /// more of the moment as pulls at them alike.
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
        // The two bars at a side of the beam, and how far they are from the other one.
        let edge = cut.bars.iter().map(|b| b.x).fold(0.0, f64::max);
        let beside = cut.bars.iter().filter(|b| b.x > edge - 3.0);
        let beside = (s.b / 2.0 + edge) * beside.map(|b| b.area).sum::<f64>();
        let aside = (s.h - cut.a) * p.steel / beside.max(1.0);
        let pulls = |t: &Take| match t.moment(top) {
            m if m > 0.0 => m + aside * t.side,
            _ => 0.0,
        };
        let mut out = 0.0f64;
        for k in 0..2 {
            let by = |s: &Spot| pulls(&s.service[k]);
            let Some(at) = spots.iter().max_by(|a, b| by(a).total_cmp(&by(b))) else {
                return 0.0;
            };
            let [long, all] = [&at.service[0], &at.service[1]].map(|t| Opens {
                n: t.n[0],
                m: pulls(t),
            });
            out = out.max(p.used(long, all));
        }
        out
    }

    pub fn whole_length(&self, d: f64, concrete: &str) -> f64 {
        let r = self.norms.details();
        let rbt = self.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
        let rs = self.norms.rebar(self.rebar).map_or(400.0, |s| s.rs_mpa);
        r.whole_length(d, true, rs, rbt)
    }

    /// How much of the two bars in the corners of a face is needed at the places of a span, were
    /// they alone there: from the left face of its support.
    pub fn needed(&self, line: &Line, r: &Ready, corner: i64, top: bool) -> Vec<[f64; 2]> {
        let two = Face {
            corner,
            more: Row::default(),
        };
        let Some(cut) = self.cut(line, &r.span, two, top, [1.0; 2], Some(self.other())) else {
            return Vec::new();
        };
        let of = |spot: &Spot| {
            let mut used = 0.0f64;
            for (t, section) in spot.strength.iter().zip(&cut.strength) {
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
                    used = worse(section, &f, used).unwrap_or(used);
                }
            }
            [spot.x, used]
        };
        r.spots.iter().map(of).collect()
    }

    /// How much of its strength a top bar has at the face of the last support: it goes to the
    /// far side of it and down into it as deep as the beam.
    fn at_end(&self, line: &Line, s: &Span, end: &Support, (d, row): (f64, f64)) -> f64 {
        let down = self.down_at(line, end, s.h, d) - row;
        let has = self.ahead(line, end, d).unwrap_or(0.0) + down - self.bent(d);
        (has / self.whole_length(d, s.concrete)).clamp(0.0, 1.0)
    }

    /// The same for the bars of a face, those in the corners and those between them: these are as
    /// strong as those of a second row, when there are such, and those in the corners as a piece
    /// that lies under another one, where it may have to.
    fn shares(&self, line: &Line, s: &Span, end: &Support, f: Face) -> [f64; 2] {
        let row = self.second_row(line, s.b, f);
        let one = |d: i64, row: f64| self.at_end(line, s, end, (d.max(1) as f64, row));
        let under = line
            .lap
            .map_or(0.0, |_| practice().spacer_mm.ribs * f.corner as f64);
        [one(f.corner, under), one(f.more.d, row)]
    }

    /// How much deeper than those in the corners the last bars of a top lie.
    fn second_row(&self, line: &Line, b: f64, f: Face) -> f64 {
        let second = f.more.n > 0 && self.rows(line, b, f, true).is_some_and(|r| r[1] > 0);
        if second {
            line.row
        } else {
            0.0
        }
    }

    /// The radius of the middle of a bent bar.
    pub fn radius(&self, d: f64) -> f64 {
        radius(d, self.norms.details().mandrel(d, true))
    }

    /// By how much a right bend makes a bar shorter than its sides.
    pub fn bent(&self, d: f64) -> f64 {
        (2.0 - core::f64::consts::FRAC_PI_2) * self.radius(d)
    }

    /// How far past the face of the last support a top bar goes before it turns down, to the
    /// middle of what goes down: beyond the bars of the beam that crosses under it, or else
    /// inside of them. None where a bar is too thick to turn there: its bend is so wide that it
    /// would go through them.
    pub fn ahead(&self, line: &Line, end: &Support, d: f64) -> Option<f64> {
        let ribs = practice().spacer_mm.ribs;
        let half = ribs * d / 2.0;
        let far = (end.width - line.beside - self.tie.d - half).max(0.0);
        let Some([outer, deeper]) = end.crossed else {
            return Some(far);
        };
        // From the middle of the support: how far the bend has gone down at a place.
        let (middle, r) = (end.width / 2.0, self.radius(d));
        let sinks = |leg: f64, at: f64| match at - (leg - r) {
            v if v <= 0.0 => 0.0,
            v if v < r => r - (r * r - v * v).sqrt(),
            _ => f64::INFINITY,
        };
        let room = deeper - ribs * d + 0.5;
        let beyond = far - middle;
        if beyond - half >= outer && sinks(beyond, outer) <= room {
            return Some(far);
        }
        let bar = end.thick;
        let inside = beyond.min(outer - bar - half - 1.0);
        let fits = !end.busy && sinks(inside, bar - outer) <= room;
        fits.then_some(middle + inside)
    }

    /// How far down from its middle a top bar may go there: to a little over the lower bars,
    /// which lie in the same upright plane.
    pub fn down_room(&self, line: &Line, h: f64, d: f64) -> f64 {
        let own = practice();
        let edge = line.over + line.under + 2.0 * self.tie.d + own.spacer_mm.ribs * d / 2.0;
        h - edge - own.bars.over_mm
    }

    /// The same at a support, where the bars of a lower beam may be in the way.
    pub fn down_at(&self, line: &Line, end: &Support, h: f64, d: f64) -> f64 {
        /// Between the end of one and those under it, mm.
        const OVER: f64 = 5.0;
        let half = practice().spacer_mm.ribs * d / 2.0;
        self.down_room(line, h, d).min(end.deep - half - OVER)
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
        let second = self.rows(line, b, f, top).is_some_and(|r| r[1] > 0);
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
        let ends = [&line.supports[0], &line.supports[last]];
        // Whether it can turn down at the two ends, and has room to go down there.
        let turns = |d: i64| {
            let deep = [0, all.len() - 1];
            let deep =
                [0usize, 1].map(|k| self.down_at(line, ends[k], line.spans[deep[k]].h, d as f64));
            [0usize, 1].map(|k| {
                let down = deep[k] >= Self::leg(d as f64) || ends[k].width <= 0.0;
                down && self.ahead(line, ends[k], d as f64).is_some()
            })
        };
        let b = line.spans[0].b;
        let studs = self.passes(line, b, corner, true) && self.laps_past(line, b, corner);
        if turns(corner).contains(&false) || !studs {
            return None;
        }
        for (r, t) in all.iter().zip(ties) {
            self.rows(line, r.span.b, two, true)?;
            let cut = self.cut(line, &r.span, two, true, [1.0; 2], Some(other))?;
            enough.push(
                r.spots
                    .iter()
                    .map(|s| self.holds(&cut, &r.span, s, true, t.at(s.x, r.free)))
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
            let at_end = j == 0 || j == last;
            let holds = |face: Face| {
                sides.iter().all(|side| {
                    let span = &all[side.0].span;
                    let shares = match at_end {
                        true => self.shares(line, span, support, face),
                        false => [1.0; 2],
                    };
                    // Those of a second row need room to turn down as well.
                    let d = face.more.d as f64;
                    let row = self.second_row(line, span.b, face);
                    let turns = !at_end
                        || row <= 0.0
                        || self.down_at(line, support, span.h, d) - row >= Self::leg(d);
                    let rows = self.rows(line, span.b, face, true);
                    let under = !support.under || matches!(rows, Some([0, 0 | 2]));
                    let crossed = support.crossed.is_some();
                    let laps = !at_end || self.beside_a_piece(line, span.b, face, (true, crossed));
                    let fits = turns && under && laps && rows.is_some();
                    let cut = fits
                        .then(|| self.cut(line, span, face, true, shares, Some(other)))
                        .flatten();
                    let (spots, free) = (near(side), all[side.0].free);
                    let step = |s: &Spot| ties[side.0].at(s.x, free);
                    cut.is_some_and(|cut| {
                        let holds = |s: &&Spot| self.holds(&cut, span, s, true, step(s));
                        self.between(span, face, cut.a)
                            && spots.iter().all(holds)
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
            if support.bare {
                return None;
            }
            let there = |d: i64| {
                let [low, high] = turns(d);
                (j > 0 || low) && (j < last || high)
            };
            let [p, q, r] = support.studs;
            let row = |n: u32, d: i64| Row {
                n,
                d,
                posts: [support.posts, None, p, q, r],
            };
            for d in set.iter().filter(|d| **d >= corner && there(**d)) {
                let face = |n: u32| Face {
                    corner,
                    more: row(n, *d),
                };
                let Some(n) = Self::TRIED.into_iter().find(|n| holds(face(*n))) else {
                    continue;
                };
                let reach = sides.iter().map(|(i, left)| {
                    self.reach(&all[*i], *left, &enough[*i], *d as f64, &ties[*i])
                });
                let reach = reach.fold(0.0f64, f64::max);
                let one = self.over_support(line, j, reach, *d);
                let b = all[sides[0].0].span.b;
                let price = self.shop.bars(*d as f64, f64::from(n) * one / 1000.0)
                    + self.piece(line, b, face(n), true);
                by.insert(
                    *d,
                    Extra {
                        row: row(n, *d),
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
        Some(Options {
            corner,
            price: self.corners(line, corner, true),
            more,
        })
    }

    /// The least a bar goes on past a right bend.
    pub fn leg(d: f64) -> f64 {
        let own = &practice().bars;
        (own.leg_bars * d).max(own.leg_mm)
    }

    /// How long a bar over the support `j` is that reaches so far past its faces.
    fn over_support(&self, line: &Line, j: usize, reach: f64, d: i64) -> f64 {
        let width = line.supports[j].width;
        match j > 0 && j < line.spans.len() {
            true => width + 2.0 * reach,
            false => width + Self::leg(d as f64) + reach,
        }
    }

    /// The stirrups that hang up what a beam brings that lies on another: half to each side.
    pub fn hung(&self, h: &Hung) -> u32 {
        let one = 2.0 * area(self.tie.d) * self.tie.rsw;
        2 * ((h.force / one / 2.0).ceil() as u32).max(1)
    }

    /// What the two bars in the corners of a face of a line cost, `d` thick.
    pub fn corners(&self, line: &Line, d: i64, top: bool) -> f64 {
        let down = if top { 2.0 * Self::leg(d as f64) } else { 0.0 };
        self.through(line, line.length() + down, d)
    }

    /// What two bars cost that go the whole length `one` of a line.
    fn through(&self, line: &Line, one: f64, d: i64) -> f64 {
        let laps = self.laps(one, d as f64, line.spans[0].concrete);
        self.shop.bars(d as f64, 2.0 * (one + laps) / 1000.0) + self.shop.kinds.piece
    }

    /// How long all the laps of a bar are that is as long as a line.
    fn laps(&self, length: f64, d: f64, concrete: &str) -> f64 {
        let stock = self.shop.stock[self.shop.stock.len() - 1] as f64;
        let r = self.norms.details();
        let lap = r.lapped(d, self.whole_length(d, concrete), false);
        let more = ((length - stock) / (stock - lap)).ceil().max(0.0);
        more * lap
    }

    /// How long a bar between the corners of a bottom is: past the faces of both supports.
    fn from_support(free: f64, d: i64) -> f64 {
        free + 2.0 * (15.0 * d as f64).max(200.0)
    }

    /// The bottom bars of a line, as [`Judge::top`].
    pub fn bottom(
        &self,
        line: &Line,
        all: &[Ready],
        ties: &[Ties],
        corner: i64,
        set: &[i64],
    ) -> Option<Options> {
        if !self.passes(line, line.spans[0].b, corner, false) {
            return None;
        }
        let mut more = Vec::new();
        for (i, r) in all.iter().enumerate() {
            let [p, q] = [0, 1].map(|k| line.supports[i + k].posts);
            // Those of a flight, where they go through each of its rows.
            let flown = |d: i64| {
                let ribs = practice().spacer_mm.ribs;
                let [thin, own] = [self.shop.main[0], d].map(|d| ribs * d as f64 / 2.0);
                let sits = self.tie.sits(self.norms.details(), corner);
                let first = line.under + self.tie.d + sits + own;
                [first, first + line.row].map(|up| {
                    let [at, on] = r.span.flight?;
                    Some(Posts::new(1, [0.0, askew(thin, on, own), at + on * up]))
                })
            };
            let spots: Vec<&Spot> = r.spots.iter().collect();
            let holds = |face: Face| {
                let at_end = i == 0 || i + 1 == all.len();
                let laps = !at_end || self.beside_a_piece(line, r.span.b, face, (false, false));
                let fits = laps && self.rows(line, r.span.b, face, false).is_some();
                let cut = fits
                    .then(|| self.cut(line, &r.span, face, false, [1.0; 2], Some(self.other())))
                    .flatten();
                let step = |s: &Spot| ties[i].at(s.x, r.free);
                cut.is_some_and(|cut| {
                    let holds = |s: &&Spot| self.holds(&cut, &r.span, s, false, step(s));
                    self.between(&r.span, face, cut.a)
                        && spots.iter().all(holds)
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
            let row = |n: u32, d: i64| {
                let [f, g] = flown(d);
                let posts = [p, q, f, g, None];
                Row { n, d, posts }
            };
            for d in set.iter().filter(|d| **d >= corner) {
                let face = |n: u32| Face {
                    corner,
                    more: row(n, *d),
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
                        row: row(n, *d),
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
            price: self.corners(line, corner, false),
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
        let of = |legs: f64| Stirrups {
            area: legs * area(self.tie.d),
            step: step as f64,
            rsw: self.tie.rsw,
        };
        // Up and down they have their legs at the sides, across it those at the top and the bottom.
        let (upright, level) = (of(self.legs(s.b)), of(2.0));
        let [top, bottom] = ask.corners.map(|d| area(d as f64));
        let thin = 2.0 * top.min(bottom);
        let mut out = 0.0f64;
        for (t, lasts) in spot.strength.iter().zip([false, true]) {
            let [v, w] = [t.v, t.v_side].map(|q| q * ask.times);
            // A crack that winds round it opens at a side, where the shear counts as well, or at
            // the upper or the lower face, where that across it does.
            let winds = self.winds(s, t, true, top + bottom, step);
            let over = self.winds(s, t, false, thin, step);
            for n in t.n {
                let Some(web) = self.web(s, ask.a, n, lasts) else {
                    return f64::INFINITY;
                };
                // The same beam as if it lay on its side.
                let flat = Web {
                    b: s.h,
                    h0: s.b - ask.beside,
                    ..web
                };
                let needed = |web: &Web, q: f64| {
                    let depths = rule.needed_depths * web.h0;
                    depths.min(rule.needed_mm).min(web.widest_step(q))
                };
                let mut most = match v <= web.weakest(by, None).force() {
                    true => (rule.plain_depths * web.h0).min(rule.plain_mm),
                    false => needed(&web, v),
                };
                if w > flat.weakest(by, None).force() {
                    most = most.min(needed(&flat, w));
                }
                if step as f64 > most.min(ask.hold) {
                    return f64::INFINITY;
                }
                let twist = sections.torsion * web.rb * s.b * s.b * s.h;
                let strip = |web: &Web, q: f64| q / web.strip(by).max(1e-9);
                let crack = |web: &Web, q: f64, ties: &Stirrups| {
                    q / web.weakest(by, Some(ties)).force().max(1e-9)
                };
                let (up, aside) = (crack(&web, v, &upright), crack(&flat, w, &level));
                out = out
                    .max((up * up + aside * aside).sqrt() + winds)
                    .max(aside + over)
                    .max(strip(&web, v) + strip(&flat, w) + t.twist / twist);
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
    /// `near` and `wide` are how its places are used with each ([`Judge::by_steps`]), and `said`
    /// the same with the shear forces no larger than they are.
    pub fn ties(
        &self,
        line: &Line,
        r: &Ready,
        (dense, near): (i64, &[f64]),
        (step, wide): (i64, &[f64]),
        said: [&[f64]; 2],
    ) -> Option<(Ties, f64)> {
        let half = r.free / 2.0;
        let way = |s: &Spot| s.x.min(r.free - s.x);
        let mut zone = 0.0f64;
        for ((s, near), wide) in r.spots.iter().zip(near).zip(wide) {
            if *wide <= 1.0 {
                continue;
            }
            if *near > 1.0 {
                return None;
            }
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
        let used = |(i, s): (usize, &Spot)| said[usize::from(way(s) >= zone)][i];
        let t = Ties {
            dense,
            step,
            zone,
            used: r.spots.iter().enumerate().map(used).fold(0.0, f64::max),
        };
        let metres = f64::from(Self::count(r, &t)) * self.ring(line, &r.span) / 1000.0;
        Some((t, self.shop.ties(self.tie.d, metres)))
    }

    /// How many stirrups a span has.
    pub fn count(r: &Ready, t: &Ties) -> u32 {
        let first = practice().bars.first_mm;
        let steps = [t.dense as f64, t.zone, t.step as f64];
        stations(0.0, r.free, first, steps).len() as u32
    }

    /// The length of the bar a stirrup is bent of, mm.
    fn ring(&self, line: &Line, s: &Span) -> f64 {
        let own = &practice().bars;
        let hook = (own.hook_least_bars * self.tie.d).max(own.hook_least_mm);
        let high = 2.0 * (s.h - line.under - line.over);
        let rings = self.legs(s.b) / 2.0;
        2.0 * (s.b - 2.0 * line.beside) + rings * (high + 2.0 * hook)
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
        (top, ties): (bool, &Ties),
        end: Option<Support>,
        near: &dyn Fn(f64) -> bool,
    ) -> Option<Used> {
        let shares = match end {
            Some(end) => self.shares(line, &r.span, &end, face),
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
                let k = self.beside_twist(&cut, &r.span, t, ties.at(s.x, r.free));
                for n in t.n {
                    let f = Forces {
                        n: k * n,
                        mx: k * if top { -m } else { m },
                        my: k * t.side,
                    };
                    let used = match k.is_finite() {
                        true => worse(section, &f, out.strength),
                        false => Some(f64::INFINITY),
                    };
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
        let ties = &t.ties[i];
        let top = |k: usize| {
            let near = |x: f64| (x <= half) == (k == 0);
            self.used(line, r, [over[k], under], (true, ties), ends[k], &near)
        };
        let bottom = self.used(line, r, [under, over[0]], (false, ties), None, &|_| true);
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
        let share = |f: Face, end: Option<Support>| match end {
            Some(end) => self.shares(line, &r.span, &end, f),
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
        let ends = line.ends(i);
        let share = |j: usize| match ends[j] {
            Some(end) => self.shares(line, s, &end, over[j]),
            None => [1.0; 2],
        };
        let straight = |j: usize| match ends[j] {
            Some(end) => {
                let d = under.corner as f64;
                let has = (end.width - line.beside) / self.whole_length(d, s.concrete);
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
