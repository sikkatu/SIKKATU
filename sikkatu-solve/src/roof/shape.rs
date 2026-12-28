// SPDX-License-Identifier: AGPL-3.0-or-later
//! The slopes of a pitched roof as its rafters see them: each with the wall it starts from, how it
//! goes up and where it ends; the hips, valleys and ridges they meet in; and the concrete under
//! them that can carry something. Those over a house that is no rectangle are in [`super::wings`].

use sikkatu_model::roof::Slope;
use sikkatu_model::{
    Beam, BeamKind, Column, GridDir, Level, Node, Project, Roof, RoofKind, Wall, Xy, Xyz,
};

use crate::scheme::V3;

/// What a slope ends at beside its eaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Gable,
    /// Over a corner of the house, or over one that looks into it.
    Hip,
    Valley,
}

/// A straight part of the edge a slope ends at above, or of the valley it begins at: between two
/// places along its eaves, level or as much farther in as it goes aside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim {
    pub lo: f64,
    pub hi: f64,
    /// How far in it is at one place, and the way it goes farther from there: 1, -1, or 0 of a
    /// level one.
    pub s: f64,
    pub t: f64,
    pub way: f64,
}

impl Rim {
    pub fn at(&self, s: f64) -> f64 {
        self.t + self.way * (s - self.s)
    }
}

/// One slope. A place on it is `s` along its eaves (the coordinate of the plan) and `t` in from
/// the axis of its wall; the overhang has `t` below zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Its eaves run along x.
    pub along_x: bool,
    /// The axis of its wall and the way inwards, 1 or -1.
    pub foot: f64,
    pub inwards: f64,
    /// The axes of the walls at the ends of its eaves.
    pub from: f64,
    pub to: f64,
    /// How far in the ridge is, or the high wall of a shed; the highest of its ridges.
    pub deep: f64,
    pub ends: [Side; 2],
    /// Where it ends above, one part beside the other; and the valleys it begins at beyond its
    /// own wall.
    pub over: Vec<Rim>,
    pub under: Vec<Rim>,
    pub eaves: f64,
    pub rake: f64,
    /// The top of the walls.
    pub z: f64,
    pub tan: f64,
    /// The band along the eaves: its tangent and how far in it goes.
    pub band: Option<(f64, f64)>,
    pub deg: f64,
    pub band_deg: f64,
    /// The planes of the roof it is made of, by their places in the model: that of the band
    /// along the eaves, and the one above it; the same where it has no band.
    pub planes: [usize; 2],
    pub keep: Keep,
}

/// The posts whose heads the tops of rafters keep clear of: those under the ridge by their places
/// along the eaves, those under the hips by how far in they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keep {
    pub ridge: Vec<f64>,
    pub hips: Vec<f64>,
    /// Whether steel plates go along the ridge from the hips that meet at its end: those along
    /// the hips are shorter for half of a right angle, so that the nearest rafter on the ridge
    /// stands farther from its end than the nearest short one.
    pub plates: bool,
}

/// From the middle of a rafter to that of a post at the least: half of the plates on its head,
/// of the rafter, and room for a wrench. Where a rafter ends at the side of a hip that is so far
/// along the eaves if it is above the post, and so far if it is below.
pub const CLEAR_MM: f64 = 175.0;
const ABOVE_MM: f64 = 175.0;
const BELOW_MM: f64 = 75.0;
/// How far above the bend of its slope the top of a short rafter is at the least.
const JOINED_MM: f64 = 480.0;
/// The same of one that begins on a valley: its upright end leaves less of it for the bolts.
const HUNG_JOINED_MM: f64 = 540.0;
/// A bay is at the most so much of a step where there is no other way.
const WIDEST: f64 = 1.2;
/// Rafters are laid out to so much.
const BY_MM: f64 = 5.0;

/// How much of the room it needs a rafter has that ends on a hip or a valley `t` in from the
/// walls, with the head of a post under that at `post`.
pub fn beside(t: f64, post: f64) -> f64 {
    if t < post {
        (post - t) / BELOW_MM
    } else {
        (t - post) / ABOVE_MM
    }
}

/// How much of it a short one has beyond the line where its slope bends: right above that the
/// two pieces of one that ends on a hip cannot be joined, right under it those of one that begins
/// on a `valley`.
pub fn joined(band: Option<(f64, f64)>, t: f64, valley: bool) -> f64 {
    match band {
        Some((_, to)) if valley && t < to => (to - t) / HUNG_JOINED_MM,
        Some((_, to)) if !valley && t > to => (t - to) / JOINED_MM,
        _ => 1.0,
    }
}

/// The first of the ways to lay rafters out that keeps clear of all posts, or the one that comes
/// nearest to it; `clear` tells the part of the room there has to be.
pub fn clearest(ways: impl Iterator<Item = Vec<f64>>, clear: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut best: Option<(f64, Vec<f64>)> = None;
    for v in ways {
        let part = v.iter().map(|s| clear(*s)).fold(1.0, f64::min);
        if part >= 1.0 {
            return v;
        }
        if best.as_ref().is_none_or(|b| part > b.0 + 1e-9) {
            best = Some((part, v));
        }
    }
    best.map(|b| b.1).unwrap_or_default()
}

impl Face {
    /// How far the underside is above the tops of the walls.
    pub fn rise(&self, t: f64) -> f64 {
        match self.band {
            Some((tan, to)) if t > to => to * tan + (t - to) * self.tan,
            Some((tan, _)) => t * tan,
            None => t * self.tan,
        }
    }

    pub fn tan_at(&self, t: f64) -> f64 {
        match self.band {
            Some((tan, to)) if t < to => tan,
            _ => self.tan,
        }
    }

    pub fn deg_at(&self, t: f64) -> f64 {
        match self.band {
            Some((_, to)) if t < to => self.band_deg,
            _ => self.deg,
        }
    }

    /// The plane `t` in from the wall.
    pub fn plane_at(&self, t: f64) -> usize {
        let band = self.band.is_some_and(|b| t < b.1);
        self.planes[usize::from(!band)]
    }

    pub fn at(&self, s: f64, t: f64) -> V3 {
        let p = self.foot + self.inwards * t;
        let z = self.z + self.rise(t);
        if self.along_x {
            [s, p, z]
        } else {
            [p, s, z]
        }
    }

    /// Whether hips or valleys are at both its ends.
    pub fn hips(&self) -> bool {
        !self.ends.contains(&Side::Gable)
    }

    /// How far in the slope goes at `s`: to the ridge, or to the hip.
    pub fn top(&self, s: f64) -> f64 {
        let here = self.over.iter().filter(|r| r.lo <= s && s <= r.hi);
        let here = here.map(|r| r.at(s)).reduce(f64::min);
        // Beyond its ends as its last part goes on.
        let last = || match self.over.first() {
            Some(r) if s < r.lo => Some(r.at(s)),
            _ => self.over.last().map(|r| r.at(s)),
        };
        here.or_else(last).unwrap_or(self.deep)
    }

    /// How far in it begins at `s`: at the edge of the roof, beyond the wall, or at a valley.
    pub fn low(&self, s: f64) -> f64 {
        let valley = |k: usize| match k {
            0 => self.from - s,
            _ => s - self.to,
        };
        let own = (0..2).filter(|k| self.ends[*k] == Side::Valley).map(valley);
        own.fold(-self.eaves, f64::max)
    }

    /// How much of it there is between two places along its eaves, by the plan: beyond the wall
    /// and over the house.
    pub fn between(&self, a: f64, b: f64) -> [f64; 2] {
        let mut at = vec![a, b, self.from, self.to];
        at.extend([self.from + self.eaves, self.to - self.eaves]);
        at.extend(self.over.iter().flat_map(|r| [r.lo, r.hi]));
        at.retain(|s| (a..=b).contains(s));
        at.sort_by(f64::total_cmp);
        let high = |s: f64| {
            let (low, top) = (self.low(s), self.top(s));
            [top.min(0.0) - low, top - low.max(0.0)].map(|v| v.max(0.0))
        };
        let mut out = [0.0; 2];
        for w in at.windows(2) {
            let (u, v) = (high(w[0]), high(w[1]));
            for k in 0..2 {
                out[k] += (u[k] + v[k]) / 2.0 * (w[1] - w[0]);
            }
        }
        out
    }

    /// Whether a rafter at `s` goes up to a ridge.
    pub fn is_level(&self, s: f64) -> bool {
        let on = |r: &&Rim| r.way == 0.0 && s >= r.lo - 1.0 && s <= r.hi + 1.0;
        self.over.iter().any(|r| on(&r))
    }

    /// The part of its eaves under it, from the first place a rafter of it could be at to the
    /// last one.
    pub fn reach(&self) -> (f64, f64) {
        let lo = self.over.iter().map(|r| r.lo).fold(self.from, f64::min);
        let hi = self.over.iter().map(|r| r.hi).fold(self.to, f64::max);
        (lo, hi)
    }

    /// Where the slope is so far in: the parts along its eaves.
    pub fn across(&self, t: f64) -> Vec<(f64, f64)> {
        let (lo, hi) = self.reach();
        let mut at = vec![lo, hi];
        for r in self.over.iter().chain(&self.under) {
            at.extend([r.lo, r.hi]);
            if r.way != 0.0 {
                at.push(r.s + (t - r.t) * r.way);
            }
        }
        at.retain(|s| (lo..=hi).contains(s));
        at.sort_by(f64::total_cmp);
        at.dedup();
        let mut out: Vec<(f64, f64)> = Vec::new();
        for w in at.windows(2) {
            let mid = (w[0] + w[1]) / 2.0;
            if self.top(mid) < t || self.low(mid) > t {
                continue;
            }
            match out.last_mut() {
                Some(o) if o.1 == w[0] => o.1 = w[1],
                _ => out.push((w[0], w[1])),
            }
        }
        out
    }

    /// Where the rafters of a slope over one side of a rectangle lie: from end to end of a gable
    /// no farther than `step` from each other. Beside a hip none comes to the end of the ridge,
    /// where the hips meet: the nearest ones are half a step from it on both sides, and on from
    /// there step by step, so that those of two slopes meet on the hip, down to the shortest one
    /// worth its while. They stand closer where one would end on the head of a post ([`Keep`]),
    /// or a little farther apart.
    fn places(&self, step: f64, least: f64) -> Vec<f64> {
        /// How many bays more.
        const MORE: usize = 6;
        let on_ridge = |s: f64| {
            let far = self.keep.ridge.iter().map(|p| (p - s).abs() / CLEAR_MM);
            far.fold(1.0, f64::min)
        };
        if !self.hips() {
            let (a, b) = (self.from, self.to);
            let n = ((b - a) / step - 1e-6).ceil().max(1.0) as usize;
            let of = |n: usize| {
                let at = move |i: usize| a + (b - a) * i as f64 / n as f64;
                (0..=n).map(at).collect()
            };
            return clearest((n..=n + MORE).map(of), on_ridge);
        }
        let (a, b) = (self.from + self.deep, self.to - self.deep);
        let (a, b) = (a.min(b), a.max(b));
        // Over a ridge shorter than this the hips leave no room for one, and none beside the
        // plates at its ends.
        const RIDGE_MM: f64 = 300.0;
        const PLATED_RIDGE_MM: f64 = 400.0;
        let shortest = if self.keep.plates {
            PLATED_RIDGE_MM
        } else {
            RIDGE_MM
        };
        // How far in the short ones end on the hips: evenly, or, where some would come to the
        // head of a post however close they are, one after another.
        let top = self.deep.min(a - self.from);
        let on_hip = |t: f64| {
            let posts = self.keep.hips.iter().map(|p| beside(t, *p));
            // Nor does it end so little above the line where the slope bends that its two pieces
            // cannot be joined.
            posts.fold(1.0, f64::min).min(joined(self.band, t, false))
        };
        // Of the way between the two at the end of the ridge the part below it.
        const PLATED: f64 = 0.4;
        const WIDE_MM: f64 = 500.0;
        let part = if self.keep.plates && step >= WIDE_MM {
            PLATED
        } else {
            0.5
        };
        let bare = b - a < shortest;
        // The first of them may stand lower, or, where there is none beside it on the ridge and
        // no plates where the hips meet, higher.
        let own = part * step;
        let first = match (bare, self.keep.plates) {
            (false, _) => [own, own.max(0.8 * step)],
            (true, true) => [own, own],
            (true, false) => [0.1 * step, WIDEST / 2.0 * step],
        };
        let short = on_a_hip(top, step, least, part, first, &on_hip);
        // Those on the ridge: the last ones a step from the first of the short ones, or one in
        // the middle of a short ridge.
        let left = step - short.first().map_or(part * step, |t| top - t);
        let mut out: Vec<f64> = if bare {
            Vec::new()
        } else {
            let of = |(end, more): (f64, usize)| -> Vec<f64> {
                // Two that would stand side by side are one, or stand apart.
                let near = 0.4 * step;
                if (b - a) / 2.0 <= left && b - a - 2.0 * end < near {
                    return vec![(a + b) / 2.0];
                }
                let end = end.min((b - a - near) / 2.0);
                let inside = b - a - 2.0 * end;
                let n = (inside / step - 1e-6).ceil() as usize + more;
                let on = |i: usize| a + end + inside * i as f64 / n as f64;
                (0..=n).map(on).collect()
            };
            const LEAST_END: f64 = 0.3;
            // Beyond the plates there, with a bolt or two through each of them.
            const PLATE_MM: f64 = 240.0;
            let nearest = (LEAST_END * step).max(if self.keep.plates { PLATE_MM } else { 0.0 });
            let left = left.max(nearest);
            let ends = (0..MORE).map(|k| left - 0.05 * step * k as f64);
            let ends = ends.filter(|e| *e >= nearest);
            let even = clearest(
                ends.flat_map(|e| (0..MORE).map(move |m| (e, m))).map(of),
                on_ridge,
            );
            if even.iter().all(|s| on_ridge(*s) >= 1.0) {
                even
            } else {
                // Not one as far from the next as any other, but clear of the posts.
                let (lo, hi) = (a + nearest, b - nearest);
                let cells = ((hi - lo) / BY_MM).floor().max(0.0) as usize;
                let all: Vec<f64> = (0..=cells).map(|i| lo + BY_MM * i as f64).collect();
                let far = |by: f64| (by / BY_MM + 1e-6) as usize;
                let gaps = far(0.4 * step).max(1)..=far(step);
                let end = far(left - nearest);
                // Where there is no other way one more than a step from the first short one.
                let wide = end + far((WIDEST - 1.0) * step);
                let ways = [(end, end), (wide, end), (end, wide), (wide, wide)];
                let ways = ways.into_iter().map(|(from, to)| {
                    let begins =
                        (0..=from).map(|i| (i, 0.05 * end.abs_diff(i) as f64 * BY_MM / step));
                    clear_of_all(&all, on_ridge, begins, far(step), gaps.clone(), to + 1)
                });
                clearest(ways.chain([even]).filter(|v| !v.is_empty()), on_ridge)
            }
        };
        for t in short {
            out.insert(0, self.from + t);
            out.push(self.to - t);
        }
        out
    }
}

/// Where the short rafters end on a hip whose top is `top` in, from there down to the shortest one
/// of `least`: a `part` of a step from its top the first one, and so step by step, or evenly closer
/// where the head of a post is not `free`; or, where some would come to one however close they
/// are, one after another, the first of them within `first` from the top.
pub fn on_a_hip(
    top: f64,
    step: f64,
    least: f64,
    part: f64,
    first: [f64; 2],
    free: &dyn Fn(f64) -> f64,
) -> Vec<f64> {
    /// How much of the step they stand from each other at the least.
    const LEAST: f64 = 0.75;
    let even = |step: f64| -> Vec<f64> {
        let at = |k: usize| top - (k as f64 + part) * step;
        (0..).map(at).take_while(|t| *t >= least).collect()
    };
    let steps = ((1.0 - LEAST) * step / BY_MM) as usize;
    let mut ways = (0..=steps).map(|i| even(step - BY_MM * i as f64));
    let short = ways.find(|v| v.iter().all(|t| free(*t) >= 1.0));
    short.unwrap_or_else(|| {
        let own = part * step - first[0];
        let high = top - first[0];
        let all: Vec<f64> = (0..)
            .map(|i| high - BY_MM * f64::from(i))
            .take_while(|t| *t >= least)
            .collect();
        let far = |by: f64| (by / BY_MM + 1e-6) as usize;
        let begins = 0..=far(first[1] - first[0]);
        let begins = begins.map(|i| (i, 10.0 * (BY_MM * i as f64 - own).abs() / step));
        let gaps = far(0.4 * step).max(1)..=far(WIDEST * step);
        clear_of_all(&all, free, begins, far(step), gaps, far(step))
    })
}

/// Rafters over what is `wide`, one not as far from the next as any other, but clear of what is
/// not `free`; at both ends no farther from there than so much of a `step`, and with a rafter
/// right there where that is nothing; no nearer to them than the `least`, and no two of them
/// nearer to each other than `apart`.
pub fn clear_between(
    wide: f64,
    ends: [f64; 2],
    least: [f64; 2],
    [apart, step, most]: [f64; 3],
    free: &dyn Fn(f64) -> f64,
) -> Vec<f64> {
    const NEAREST: f64 = 0.4;
    let [lo, hi] = [0, 1].map(|k| (ends[k].min(NEAREST) * step).max(least[k]));
    let cells = ((wide - lo - hi) / BY_MM).floor();
    if cells < 0.0 {
        return Vec::new();
    }
    let by = (wide - lo - hi) / cells.max(1.0);
    let all: Vec<f64> = (0..=cells as usize).map(|i| lo + by * i as f64).collect();
    let far = |v: f64| (v / BY_MM + 1e-6) as usize;
    let own = [0, 1].map(|k| far((ends[k] * step - [lo, hi][k]).max(0.0)));
    let gaps = far(apart.max(NEAREST * step)).max(1)..=far(most);
    let begins = (0..=own[0]).map(|i| (i, 0.05 * own[0].abs_diff(i) as f64 * BY_MM / step));
    clear_of_all(&all, free, begins, far(step), gaps, own[1] + 1)
}

/// Those of `all`, places at equal distances from each other, where the fewest rafters stand, each
/// where it is as `free` as can be: the first is one of `begins`, each with what is against it, and
/// the next `gaps` of them farther, rather no more than `step`; the last one is among the last
/// `ends` of them.
fn clear_of_all(
    all: &[f64],
    free: impl Fn(f64) -> f64,
    begins: impl Iterator<Item = (usize, f64)>,
    step: usize,
    gaps: std::ops::RangeInclusive<usize>,
    ends: usize,
) -> Vec<f64> {
    /// Against a place that is not free, and against a bay wider than a step: so many rafters.
    const TAKEN: f64 = 1000.0;
    const WIDE: f64 = 3.0;
    let mut best: Vec<(f64, Option<usize>)> = vec![(0.0, None); all.len()];
    for i in (0..all.len()).rev() {
        let mut least = if all.len() - i <= ends {
            (0.0, None)
        } else {
            (f64::MAX, None)
        };
        for gap in gaps.clone().filter(|gap| i + gap < all.len()) {
            let part = gap as f64 / step as f64;
            let against = if gap > step {
                WIDE + part
            } else {
                0.05 * (1.0 - part)
            };
            let sum = against + best[i + gap].0;
            if sum < least.0 {
                least = (sum, Some(i + gap));
            }
        }
        best[i] = (
            1.0 + TAKEN * (1.0 - free(all[i])).max(0.0) + least.0,
            least.1,
        );
    }
    let begins = begins.filter(|(i, _)| all.len() > *i && best[*i].0 < f64::MAX);
    let begins = begins.map(|(i, more)| (i, best[i].0 + more));
    let mut next = begins.min_by(|a, b| a.1.total_cmp(&b.1)).map(|b| b.0);
    let mut out = Vec::new();
    while let Some(i) = next {
        out.push(all[i]);
        next = best[i].1;
    }
    out
}

/// A concrete beam near the roof, by its axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Under {
    pub along_x: bool,
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
    pub top: f64,
    pub wide: f64,
    pub high: f64,
    /// Between which distances from its axis the bars in its corners are ([`bars_of`]).
    pub bars: [f64; 2],
}

/// Between which distances from the axis of a concrete beam so `wide` the bars in its corners are,
/// thick ones and thin ones, and those that are lapped with them, one beside each: near its sides,
/// or, where it is nearly as wide as the columns it lies on, inside of the bars in the corners of
/// these. `on` is how wide the narrowest of them is across it.
pub fn bars_of(wide: f64, on: Option<f64>) -> [f64; 2] {
    /// From the side of a beam to the middle of a usual bar in its corner, and from that of a
    /// column.
    const CORNER_MM: f64 = 42.5;
    const IN_COLUMN_MM: f64 = 67.0;
    /// From that inwards, and outwards: in a column thick bars are moved in the more.
    const LAPPED_MM: f64 = 19.5;
    const THICK_MM: f64 = 26.0;
    const HALF_MM: f64 = 9.0;
    let own = wide / 2.0 - CORNER_MM;
    let on = on.map_or(f64::INFINITY, |c| c / 2.0 - IN_COLUMN_MM);
    [
        (own - LAPPED_MM).min(on - THICK_MM).max(0.0),
        own.min(on) + HALF_MM,
    ]
}

/// Where two slopes meet along a sloping line: a hip, or a valley. In plan it goes in from the
/// place where the walls of both cross, as far along the one as along the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crease {
    pub valley: bool,
    /// The slope whose eaves run along x, and the other one.
    pub faces: [usize; 2],
    pub corner: [f64; 2],
    /// The way in along x and along y: 1 or -1.
    pub way: [f64; 2],
    /// How far in from the walls it begins, below zero at the edge of the roof, and ends.
    pub from: f64,
    pub to: f64,
}

/// A ridge: the line it runs along and its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Top {
    pub along_x: bool,
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
    pub z: f64,
    /// How far in from its walls it is, and the slopes that meet in it.
    pub deep: f64,
    pub faces: [usize; 2],
}

/// The posts the tops of rafters keep clear of over a house that is no rectangle, as [`Keep`]
/// has them of one slope: by their places along each ridge, and how far in on each hip or valley.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Posts {
    pub ridges: Vec<Vec<f64>>,
    pub creases: Vec<Vec<f64>>,
    pub plates: bool,
    pub rooms: Rooms,
}

/// How far the nearest rafters stay from where hips, valleys and ridges meet, along the walls,
/// for the bolts there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rooms {
    /// From the top of a valley.
    pub star_mm: f64,
    /// From the top of two hips.
    pub hips_mm: f64,
}

impl Rooms {
    /// The least there has to be, and what there may be for more bolts.
    pub const ALL: [Rooms; 3] = [
        Rooms::of(330.0, 235.0),
        Rooms::of(430.0, 330.0),
        Rooms::of(560.0, 330.0),
    ];

    const fn of(star_mm: f64, hips_mm: f64) -> Rooms {
        Rooms { star_mm, hips_mm }
    }
}

/// The slopes of a roof and the concrete under them.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub faces: Vec<Face>,
    /// Where they meet; those over a corner of the house first.
    pub creases: Vec<Crease>,
    pub ridges: Vec<Top>,
    /// The house is a rectangle.
    pub whole: bool,
    pub posts: Posts,
    pub kind: RoofKind,
    /// The axes of the outside walls and of the open edges of a terrace: x0, y0, x1, y1.
    pub around: [f64; 4],
    pub under: Vec<Under>,
    pub columns: Vec<Stood>,
    /// The ground under the house is taken half a metre below its floor.
    pub floor: f64,
    /// The concrete at the ridge of a gable, as its frame uses it.
    pub at_ridge: UnderRidge,
}

/// A concrete column, as the studs over it meet its bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stood {
    pub at: [f64; 2],
    /// Half of its sides along X and along Y.
    pub half: [f64; 2],
    pub top: f64,
}

impl Stood {
    /// Whether what goes down `d` thick at a place of the plan passes its bars, those in its
    /// corners and, when it may have them, those in the `middle` of its sides: how many there are
    /// and how thick is not known yet.
    pub fn passed(&self, at: [f64; 2], d: f64, middle: bool) -> bool {
        /// From a side of a column to the middle of a bar there; half of a thick one, and how far
        /// it may be from there.
        const IN_MM: f64 = 50.0;
        const HALF_MM: f64 = 14.0;
        const PLAY_MM: f64 = 5.0;
        let far = [0, 1].map(|k| (at[k] - self.at[k]).abs());
        if far[0] > self.half[0] || far[1] > self.half[1] {
            return true;
        }
        let [x, y] = self.half.map(|h| h - IN_MM);
        let bars = [[x, y], [x, 0.0], [0.0, y]];
        let of = if middle { &bars[..] } else { &bars[..1] };
        let near = d / 2.0 + HALF_MM + PLAY_MM;
        of.iter().all(|b| {
            let by = [far[0] - b[0], far[1] - b[1]];
            by[0] * by[0] + by[1] * by[1] >= near * near
        })
    }
}

/// What of the concrete is at the ridge of a gable; the first two of one of timber.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UnderRidge {
    /// The top of the beam right under it from wall to wall, that the rafters of both slopes
    /// lie on by one plate.
    pub on: Option<f64>,
    /// How far from it the plate on the nearest beam beside it is that carries one slope.
    pub by: Option<f64>,
    /// How far over a ridge of steel the top of the beam right under it is, that it stands on by
    /// posts: below zero where that is lower.
    pub posts: Option<f64>,
}

impl Shape {
    /// The concrete that goes on by so much at the least on both sides of a place in the plan.
    pub fn through(&self, p: [f64; 2], far: f64) -> Option<&Under> {
        self.under.iter().find(|u| {
            let (across, along) = if u.along_x {
                (p[1], p[0])
            } else {
                (p[0], p[1])
            };
            (across - u.pos).abs() < 1.0 && along - u.lo >= far && u.hi - along >= far
        })
    }

    /// Whether a place of the plan is on an outer wall under the eaves.
    pub fn on_wall(&self, p: [f64; 2]) -> bool {
        const NEAR_MM: f64 = 100.0;
        self.faces.iter().any(|f| {
            let (across, along) = if f.along_x {
                (p[1], p[0])
            } else {
                (p[0], p[1])
            };
            (across - f.foot).abs() < NEAR_MM && along > f.from - 1.0 && along < f.to + 1.0
        })
    }

    /// Whether hips hold the ridges at their ends: then these lie between the rafters. Over a
    /// gable they lean on each other there.
    pub fn hipped(&self) -> bool {
        !self.creases.is_empty()
    }

    /// Whether the rafters of two slopes lean on each other at a ridge from gable to gable.
    pub fn leans(&self) -> bool {
        !self.hipped() && !self.ridges.is_empty()
    }

    /// Where the rafters of every slope lie, no farther than `step` from each other, none
    /// shorter than `least` ([`Face::places`]).
    pub fn places(&self, step: f64, least: f64) -> Vec<Vec<f64>> {
        if !self.whole {
            return self.in_strips(step, least);
        }
        self.faces.iter().map(|f| f.places(step, least)).collect()
    }

    /// The widest bay between them. Over wings a batten may reach farther beside the last of them,
    /// to the valley or to the hip there; how far it is from the first of them to the hip over a
    /// corner of the house is told apart.
    pub fn widest(&self, step: f64, least: f64) -> f64 {
        let all = self.places(step, least);
        let bays = all.iter().flat_map(|v| v.windows(2));
        let mut out = bays.map(|w| w[1] - w[0]).fold(0.0, f64::max);
        if self.whole {
            return out;
        }
        for (f, v) in self.faces.iter().zip(&all) {
            // Right above the top of each of them, right under its foot, and at the ends of what
            // the slope goes up to.
            const NEAR_MM: f64 = 1.0;
            let own = v
                .iter()
                .flat_map(|s| [f.top(*s) + NEAR_MM, f.low(*s) - NEAR_MM]);
            let ends = f.over.iter().flat_map(|r| [r.at(r.lo), r.at(r.hi)]);
            for t in own.chain(ends.map(|t| t - NEAR_MM)).filter(|t| *t > 0.0) {
                let under = |s: &&f64| f.low(**s) <= t && t <= f.top(**s);
                for (a, b) in f.across(t) {
                    let corner = [
                        f.ends[0] == Side::Hip && (a - f.from - t).abs() < NEAR_MM,
                        f.ends[1] == Side::Hip && (f.to - b - t).abs() < NEAR_MM,
                    ];
                    let on = v.iter().filter(|s| a < **s && **s < b).filter(under);
                    let on: Vec<f64> = on.copied().collect();
                    let first = on.first().filter(|s| corner[0] && Some(*s) == v.first());
                    let last = on.last().filter(|s| corner[1] && Some(*s) == v.last());
                    let from = first.copied().unwrap_or(a);
                    let to = last.copied().unwrap_or(b);
                    let mut at = vec![from];
                    at.extend(on.iter().filter(|s| from < **s && **s < to));
                    at.push(to);
                    out = at.windows(2).map(|w| w[1] - w[0]).fold(out, f64::max);
                }
            }
        }
        out
    }

    /// The sine of the angle between the two ways a rafter goes, or a hip.
    pub fn turn(&self, hip: bool) -> f64 {
        let f = &self.faces[0];
        let Some((low, _)) = f.band else {
            return 0.0;
        };
        let way = |tan: f64| {
            let tan = if hip { tan / 2f64.sqrt() } else { tan };
            let long = (1.0 + tan * tan).sqrt();
            [1.0 / long, tan / long]
        };
        let (u, v) = (way(low), way(f.tan));
        (u[0] * v[1] - u[1] * v[0]).abs()
    }
}

fn place(p: &Project, n: &Node) -> Option<(f64, f64)> {
    let at = |id| p.grid.iter().find(|g| &g.id == id);
    let (x, y) = (at(&n.x)?, at(&n.y)?);
    let ok = x.dir == GridDir::X && y.dir == GridDir::Y;
    ok.then_some((x.pos_mm.0 as f64, y.pos_mm.0 as f64))
}

/// The concrete beams that end the storey `top`, or stand higher.
fn beams(p: &Project, top: &Level) -> Vec<Under> {
    let ceiling = top.elevation_mm.0 + top.height_mm.0;
    let of = |b: &Beam| {
        let z = b.top(top).0;
        if b.kind != BeamKind::Roof || b.level != top.id || z < ceiling {
            return None;
        }
        let (a, c) = (place(p, &b.a)?, place(p, &b.b)?);
        let section = p.lib.sections.iter().find(|s| s.id == b.section);
        let wide = section.map_or(200.0, |s| s.b_mm.0 as f64);
        let high = section.map_or(400.0, |s| s.h_mm.0 as f64);
        let along_x = a.1 == c.1;
        let (pos, u, v) = if along_x {
            (a.1, a.0, c.0)
        } else {
            (a.0, a.1, c.1)
        };
        // How wide the columns at its ends are across it.
        let columns = p.structure.columns.iter();
        let columns = columns.filter(|c| c.node == b.a || c.node == b.b);
        let across = columns.filter_map(|c| {
            let s = p.lib.sections.iter().find(|s| s.id == c.section)?;
            let turned = c.rotation_deg == 90;
            Some(if along_x == turned { s.b_mm } else { s.h_mm }.0 as f64)
        });
        let on = across.min_by(f64::total_cmp);
        Some(Under {
            along_x,
            pos,
            lo: u.min(v),
            hi: u.max(v),
            top: z as f64,
            wide,
            high,
            bars: bars_of(wide, on),
        })
    };
    let mut all: Vec<Under> = p.structure.beams.iter().filter_map(of).collect();
    all.sort_by(|a, b| {
        let key = |u: &Under| [u.pos, u.top, u.lo];
        let (x, y) = (key(a), key(b));
        a.along_x
            .cmp(&b.along_x)
            .then(x[0].total_cmp(&y[0]))
            .then(x[1].total_cmp(&y[1]))
            .then(x[2].total_cmp(&y[2]))
    });
    // Beams of one line and height that touch are one.
    let mut out: Vec<Under> = Vec::new();
    for b in all {
        match out.last_mut() {
            Some(o)
                if (o.along_x, o.pos, o.top) == (b.along_x, b.pos, b.top) && b.lo <= o.hi + 1.0 =>
            {
                o.hi = o.hi.max(b.hi);
                o.bars = [o.bars[0].min(b.bars[0]), o.bars[1].max(b.bars[1])];
            }
            _ => out.push(b),
        }
    }
    out
}

/// The concrete columns of a house.
fn columns(p: &Project) -> Vec<Stood> {
    let of = |c: &Column| {
        let (x, y) = place(p, &c.node)?;
        let s = p.lib.sections.iter().find(|s| s.id == c.section)?;
        let (b, h) = (s.b_mm.0 as f64 / 2.0, s.h_mm.0 as f64 / 2.0);
        Some(Stood {
            at: [x, y],
            half: if c.rotation_deg == 90 { [h, b] } else { [b, h] },
            top: c.top_z_mm.0 as f64,
        })
    };
    p.structure.columns.iter().filter_map(of).collect()
}

/// A roof over less than this needs no frame worked out.
const LEAST_MM: f64 = 1_500.0;

fn tangent(deg: f64) -> f64 {
    libm::tan(deg / 180.0 * core::f64::consts::PI)
}

/// The slopes of the roof `r` of `p` and the concrete under them; `None` where it has none, or
/// not one like the other.
pub fn shape_of(p: &Project, r: &Roof) -> Option<Shape> {
    let top = p
        .levels
        .iter()
        .max_by_key(|l| (l.elevation_mm.0, l.id.number()))?;
    let first = p.levels.iter().map(|l| l.elevation_mm.0).min()?;
    if r.kind == RoofKind::Flat || r.slope_deg.0 <= 0.0 {
        return None;
    }
    let tan = tangent(r.slope_deg.0);
    let band = r
        .edge
        .map(|e| (tangent(e.slope_deg.0), e.depth_mm.0 as f64));
    let made = match over_a_rectangle(p, r, top, tan, band) {
        Some(s) => s,
        None => super::wings::slopes(p, r, top, tan, band)?,
    };
    Some(Shape {
        under: beams(p, top),
        columns: columns(p),
        floor: first as f64,
        ..made
    })
}

/// The slopes of a roof over a house that is a rectangle, or over a part of it that is one.
fn over_a_rectangle(
    p: &Project,
    r: &Roof,
    top: &Level,
    tan: f64,
    band: Option<(f64, f64)>,
) -> Option<Shape> {
    // The planes say which way the roof looks and how far it goes.
    let points = || r.planes.iter().flat_map(|f| &f.points);
    let far = |of: fn(&Xyz) -> i64| Some((points().map(of).min()?, points().map(of).max()?));
    let ((px0, px1), (py0, py1)) = (far(|q| q.0 .0)?, far(|q| q.1 .0)?);
    // The walls it stands on, and the edges of a terrace, whose columns carry it: another part
    // of the house may have a roof of its own.
    let under = |q: &Xy| (px0..=px1).contains(&q.0 .0) && (py0..=py1).contains(&q.1 .0);
    let out = |w: &&Wall| w.external && w.level == top.id && under(&w.a) && under(&w.b);
    let walls = p.arch.walls.iter().filter(out).flat_map(|w| [w.a, w.b]);
    let rooms = p.arch.spaces.iter().filter(|s| s.level == top.id);
    let rooms = rooms.filter(|s| s.contour.iter().all(under));
    let ends = walls.chain(rooms.flat_map(|s| s.contour.iter().copied()));
    let xs = || ends.clone().map(|q| q.0 .0);
    let ys = || ends.clone().map(|q| q.1 .0);
    let around = [xs().min()?, ys().min()?, xs().max()?, ys().max()?];
    // It goes as far beyond them on opposite sides, and by its overhang where it has eaves.
    let beyond = [
        around[0] - px0,
        around[1] - py0,
        px1 - around[2],
        py1 - around[3],
    ];
    let same = |a: i64, b: i64| (a - b).abs() <= 2;
    let [x0, y0, x1, y1] = around.map(|v| v as f64);
    let (w, d) = (x1 - x0, y1 - y0);
    if !same(beyond[0], beyond[2]) || !same(beyond[1], beyond[3]) || w.min(d) < LEAST_MM {
        return None;
    }
    let (px0, py0) = (px0 as f64, py0 as f64);
    // Over an L, a T or a U it leaves a part of the box round it bare.
    let whole = (px1 as f64 - px0) * (py1 as f64 - py0);
    let covered: f64 = r
        .planes
        .iter()
        .filter_map(Slope::of)
        .map(|s| s.plan_mm2())
        .sum();
    if (whole - covered).abs() > whole / 1_000.0 {
        return None;
    }
    let turned = r.planes.iter().find_map(Slope::of)?.rise;
    let rises_along_y = turned[1].abs() > turned[0].abs();
    let eaves = r.overhang_mm.0 as f64;
    let own = |along_x: bool| same(beyond[usize::from(along_x)], r.overhang_mm.0);
    if r.kind == RoofKind::Hip && !(own(true) && own(false)) || !own(rises_along_y) {
        return None;
    }
    let over = |along_x: bool| if along_x { y0 - py0 } else { x0 - px0 };
    let z = (top.elevation_mm.0 + top.height_mm.0) as f64;
    // The plane that goes up as steep as `tan` on the side a slope is on.
    let steep = |along_x: bool, high: bool, tan: f64| -> Option<usize> {
        let of = |i: usize| {
            let [x, y] = Slope::of(&r.planes[i])?.rise;
            let (up, aside) = if along_x { (y, x) } else { (x, y) };
            let up = if high { -up } else { up };
            (up > 0.0 && aside.abs() < up).then_some((i, (up - tan).abs()))
        };
        let all = (0..r.planes.len()).filter_map(of);
        all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    };
    let face = |along_x: bool, high: bool, deep: f64, hips: bool| -> Option<Face> {
        let (lo, hi) = if along_x { (y0, y1) } else { (x0, x1) };
        let (from, to) = if along_x { (x0, x1) } else { (y0, y1) };
        let low = steep(along_x, high, band.map_or(tan, |b| b.0))?;
        Some(Face {
            along_x,
            foot: if high { hi } else { lo },
            inwards: if high { -1.0 } else { 1.0 },
            from,
            to,
            deep,
            ends: [if hips { Side::Hip } else { Side::Gable }; 2],
            over: over_eaves(from, to, deep, hips),
            under: Vec::new(),
            eaves,
            rake: if hips { 0.0 } else { over(!along_x) },
            z,
            tan,
            band,
            deg: r.slope_deg.0,
            band_deg: r.edge.map_or(r.slope_deg.0, |e| e.slope_deg.0),
            planes: [low, steep(along_x, high, tan)?],
            keep: Keep::default(),
        })
    };
    let faces: Option<Vec<Face>> = match r.kind {
        RoofKind::Hip => {
            let deep = w.min(d) / 2.0;
            let sides = [(true, false), (true, true), (false, false), (false, true)];
            let all = sides.into_iter();
            all.map(|(x, high)| face(x, high, deep, true)).collect()
        }
        RoofKind::Gable => {
            let deep = if rises_along_y { d } else { w } / 2.0;
            let sides = [false, true].into_iter();
            sides
                .map(|high| face(rises_along_y, high, deep, false))
                .collect()
        }
        RoofKind::Shed => {
            let up = if rises_along_y { turned[1] } else { turned[0] } > 0.0;
            let deep = if rises_along_y { d } else { w };
            [face(rises_along_y, !up, deep, false)]
                .into_iter()
                .collect()
        }
        RoofKind::Flat => return None,
    };
    let faces = faces?;
    let hips = match r.kind {
        // The corners at the low or the high end along x and along y.
        RoofKind::Hip => vec![(false, false), (true, false), (true, true), (false, true)],
        _ => Vec::new(),
    };
    let creases = hips.into_iter().map(|(cx, cy)| Crease {
        valley: false,
        faces: [usize::from(cy), 2 + usize::from(cx)],
        corner: [if cx { x1 } else { x0 }, if cy { y1 } else { y0 }],
        way: [cx, cy].map(|high| if high { -1.0 } else { 1.0 }),
        from: -eaves,
        to: w.min(d) / 2.0,
    });
    Some(Shape {
        creases: creases.collect(),
        ridges: ridge(&faces, r.kind).into_iter().collect(),
        faces,
        whole: true,
        posts: Posts::default(),
        kind: r.kind,
        around: [x0, y0, x1, y1],
        under: Vec::new(),
        columns: Vec::new(),
        floor: 0.0,
        at_ridge: UnderRidge::default(),
    })
}

/// Where a slope over one side of a rectangle ends above: at the ridge, and at its hips.
fn over_eaves(from: f64, to: f64, deep: f64, hips: bool) -> Vec<Rim> {
    let level = |lo: f64, hi: f64| Rim {
        lo,
        hi,
        s: lo,
        t: deep,
        way: 0.0,
    };
    if !hips {
        return vec![level(from, to)];
    }
    let hip = |lo: f64, hi: f64, s: f64, way: f64| Rim {
        lo,
        hi,
        s,
        t: 0.0,
        way,
    };
    let (a, b) = (from + deep, to - deep);
    let mut out = vec![hip(from, a, from, 1.0), hip(b, to, to, -1.0)];
    if b > a {
        out.insert(1, level(a, b));
    }
    out
}

/// The ridge over a rectangle; one of no length over a square.
fn ridge(faces: &[Face], kind: RoofKind) -> Option<Top> {
    if kind == RoofKind::Shed {
        return None;
    }
    // The slopes along the longer side meet in it.
    let long = |f: &Face| f.to - f.from;
    let f = faces.iter().max_by(|a, b| long(a).total_cmp(&long(b)))?;
    let (lo, hi) = if f.hips() {
        (f.from + f.deep, f.to - f.deep)
    } else {
        (f.from, f.to)
    };
    let mut two = (0..faces.len()).filter(|i| faces[*i].along_x == f.along_x);
    Some(Top {
        along_x: f.along_x,
        pos: f.foot + f.inwards * f.deep,
        lo: lo.min(hi),
        hi: hi.max(lo),
        z: f.z + f.rise(f.deep),
        deep: f.deep,
        faces: [two.next()?, two.next()?],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(hips: bool, band: Option<(f64, f64)>) -> Face {
        Face {
            along_x: true,
            foot: 0.0,
            inwards: 1.0,
            from: 0.0,
            to: 11_000.0,
            deep: 5_000.0,
            ends: [if hips { Side::Hip } else { Side::Gable }; 2],
            over: over_eaves(0.0, 11_000.0, 5_000.0, hips),
            under: Vec::new(),
            eaves: 500.0,
            rake: 0.0,
            z: 3_000.0,
            tan: 1.0,
            band,
            deg: 45.0,
            band_deg: 26.565,
            planes: [0, 1],
            keep: Keep::default(),
        }
    }

    /// The bars in the corners of a beam are near its sides, 57.5 mm from the axis of one of 200;
    /// of one as wide as the columns it lies on inside of theirs, 67 mm from the side of a column
    /// (PR 5.4). Lapped ones are farther in, and thick ones farther out.
    #[test]
    fn where_the_bars_in_the_corners_are() {
        assert_eq!(bars_of(200.0, None), [38.0, 66.5]);
        assert_eq!(bars_of(200.0, Some(300.0)), [38.0, 66.5]);
        assert_eq!(bars_of(300.0, None), [88.0, 116.5]);
        assert_eq!(bars_of(300.0, Some(300.0)), [57.0, 92.0]);
        assert_eq!(bars_of(250.0, Some(300.0)), [57.0, 91.5]);
    }

    /// The bars of a column 300 mm square are about 100 mm from its axes, in its corners and
    /// maybe in the middle of its sides: a stud of 12 mm goes down no nearer than 25 mm to one.
    #[test]
    fn studs_go_down_beside_the_bars_of_a_column() {
        let c = Stood {
            at: [1000.0, 2000.0],
            half: [150.0; 2],
            top: 3000.0,
        };
        let of = |x: f64, y: f64, middle: bool| c.passed([1000.0 + x, 2000.0 + y], 12.0, middle);
        assert!(!of(100.0, 100.0, false) && !of(-85.0, 110.0, false));
        assert!(of(100.0, 75.0, false) && of(75.0, -100.0, true));
        assert!(of(100.0, 0.0, false) && !of(100.0, 0.0, true) && !of(-5.0, 90.0, true));
        assert!(of(60.0, 32.0, true) && of(151.0, 100.0, true));
    }

    #[test]
    fn rafters_keep_clear_of_the_heads_of_posts() {
        // Under the middle of a ridge of 11 m, where one would be: a bay more.
        let mut f = face(false, None);
        f.to = 12_000.0;
        f.over = over_eaves(f.from, f.to, f.deep, false);
        assert!(f.places(600.0, 300.0).contains(&6_000.0));
        f.keep.ridge = vec![6_000.0];
        let s = f.places(600.0, 300.0);
        assert_eq!(s.len(), 22);
        assert!(s.iter().all(|s| (s - 6_000.0).abs() > 175.0));
        // Under a hip 2 m in, where the fifth short one would come 100 mm above it: they stand
        // so much closer that it comes 175 mm above.
        let mut f = face(true, None);
        f.keep.hips = vec![2_200.0];
        let s = f.places(600.0, 300.0);
        let near = s.iter().filter(|s| **s < 5_000.0).map(|s| s - 2_200.0);
        assert!(
            near.clone().all(|d| d <= -75.0 || d >= 175.0),
            "{:?}",
            near.collect::<Vec<_>>()
        );
    }

    #[test]
    fn rafters_meet_on_the_hips() {
        // 5 m in at both ends of a ridge of 1 m, two on it, then 600 mm apart from 0.3 m beside
        // its ends down to 0.5 m.
        let s = face(true, None).places(600.0, 300.0);
        assert_eq!((s[0], s[7], s.len()), (500.0, 4_700.0, 8 + 2 + 8));
        assert_eq!((s[8], s[9], s[10]), (5_300.0, 5_700.0, 6_300.0));
        // With plates along the ridge: 0.36 m from its ends, and 0.24 m below them.
        let mut f = face(true, None);
        f.keep.plates = true;
        let s = f.places(600.0, 300.0);
        assert_eq!(
            (s[7], s[8], s[9], s[10]),
            (4_760.0, 5_360.0, 5_640.0, 6_240.0)
        );
        // A ridge of 200 mm bears none of its own.
        let mut f = face(true, None);
        f.to = 10_200.0;
        f.over = over_eaves(f.from, f.to, f.deep, true);
        let s = f.places(600.0, 300.0);
        assert_eq!((s.len(), s[7], s[8]), (16, 4_700.0, 5_500.0));
        let g = face(false, None).places(600.0, 300.0);
        assert_eq!((g.len(), g[0], g[19]), (20, 0.0, 11_000.0));
    }

    #[test]
    fn a_band_rises_less() {
        let f = face(true, Some((0.5, 1_000.0)));
        assert_eq!((f.rise(-500.0), f.rise(1_000.0)), (-250.0, 500.0));
        assert_eq!(f.rise(3_000.0), 2_500.0);
        assert_eq!(f.at(2_000.0, 3_000.0), [2_000.0, 3_000.0, 5_500.0]);
        assert_eq!((f.top(700.0), f.top(5_200.0)), (700.0, 5_000.0));
    }
}
