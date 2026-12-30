// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the slabs and of the rafts where they lie (PR 5.3): the two nets of what is
//! poured at once, the bars between theirs, and those along and round the edges of openings.
//!
//! The bars lie at whole steps from the zero of the plan, in every floor the same, and each a
//! little aside where a stirrup or a bar of a column is in its way. Over a beam that goes the
//! same way there is none: the beam has bars of its own. A bar goes from one edge to the other;
//! at the edges those of the top go down into the beams, in a raft those of the bottom go up as
//! well. Where the shops have no bar long enough every second one is turned end for end, so
//! that no two laps are side by side.

use sikkatu_model::rebar::Role;

use crate::beam::Line;
use crate::courses::Frame;
use crate::laps::{Pieces, TooLong, NEVER};
use crate::net::{Judge, More, Netted, Plate};
use crate::plan::{Axis, Edge, SAME};
use crate::plate::{BOTTOM, TOP};
use crate::practice::practice;
use crate::rod::{length, plus, times, P3};
use crate::space::Body;
use crate::yard::{moved, Lay, Yard};

/// What is poured at once with its bars.
pub struct Mat<'m, 'a> {
    /// The part of the model its bars are said to be in.
    pub part: String,
    pub plate: &'m Plate<'a>,
    pub net: &'m Netted,
    /// The beams at its height.
    pub beams: Vec<Rib>,
    /// How far into a beam bars go that lie in its line beyond its end, to be held there.
    pub into: f64,
    /// The radius of the middle of its bars where they turn.
    pub bend: f64,
}

/// A beam among the bars that lie beside it.
#[derive(Clone, Copy, Debug)]
pub struct Rib {
    pub axis: Axis,
    /// Half of its width.
    pub half: f64,
    /// From its axis to the middle of the sides of its stirrups, and how thick these are.
    pub leg: f64,
    pub tie: f64,
    /// How high the tops of its stirrups are, the radius of their corners, and how far past the
    /// bends their two ends go.
    pub ties: f64,
    pub corner: f64,
    pub hook: f64,
    /// Its bottom and its top.
    pub z: [f64; 2],
}

impl Rib {
    /// A beam `b` wide and `h` high with its top at `top`: its stirrups are `d` thick, with
    /// corners of the radius `corner` and ends that go `hook` past their bends.
    pub fn new(
        axis: Axis,
        ([b, h], top): ([f64; 2], f64),
        line: &Line,
        [d, corner, hook]: [f64; 3],
    ) -> Rib {
        Rib {
            axis,
            half: b / 2.0,
            leg: b / 2.0 - line.beside - d / 2.0,
            tie: d,
            ties: top - line.over - d / 2.0,
            corner,
            hook,
            z: [top - h, top],
        }
    }

    /// How far from its axis the middle of a bar with ribs `thick` may be inside of its
    /// stirrups at the height `z`: in their upper corners as far as these are round.
    fn inside(&self, thick: f64, z: f64) -> f64 {
        let room = (thick + self.tie) / 2.0;
        let high = z - (self.ties - self.corner);
        if high <= 0.0 || z >= self.ties + room {
            return self.leg - room;
        }
        let r = self.corner - room;
        self.leg - self.corner + (r * r - high * high).max(0.0).sqrt()
    }

    /// Whether a bar inside of its stirrups, `v` from its axis and at the height `z`, goes past
    /// their ends whichever corner these come from: down at half of a right angle, on both sides
    /// of the bar in it.
    pub fn passes(&self, v: f64, z: f64, thick: f64) -> bool {
        let half = core::f64::consts::FRAC_1_SQRT_2;
        let (deep, out) = (self.ties - z, 2.0 * half * self.corner);
        let room = (thick + self.tie) / 2.0;
        let long = (1.0 + half) * self.corner + half * self.hook;
        let past = |v: f64| {
            let mut ends = [out, -out].into_iter().map(|o| self.leg + o - deep);
            ends.all(|u| (v - u).abs() * half >= room)
        };
        !(-room..=long + room).contains(&deep) || (past(v) && past(-v))
    }
}

/// A bar of a net before it is laid: from one edge to another.
#[derive(Clone, Copy, Debug)]
struct Thread<'m> {
    /// Where across the bars it lies.
    at: f64,
    /// From where to where along them.
    u: [f64; 2],
    /// The edges it ends at; none where it is cut short.
    edges: [Option<&'m Edge>; 2],
}

impl Thread<'_> {
    /// Whether the edge at its end is so near to `own`, where the bar is to end, that it goes on
    /// to the edge; or that is past it.
    fn near(&self, end: usize, own: f64) -> bool {
        let sign = if end == 0 { -1.0 } else { 1.0 };
        let far = |e: &Edge| sign * (e.line.at - own) + e.past;
        self.edges[end].is_some_and(|e| far(e) <= 2.0 * MORE)
    }
}

/// Which bars of a net: of which face, and which way they go.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layer {
    top: bool,
    along_x: bool,
}

/// How an end of a bar was moved to pass other bars, mm.
type Shift = [f64; 2];

/// Where the bars of a layer lie.
#[derive(Default)]
struct Places {
    /// Where each was meant to be and where it is, and from where to where it goes.
    had: Vec<([f64; 2], [f64; 2])>,
    /// From where to where all of them go, those too that have no place yet.
    all: Vec<[f64; 2]>,
    /// The middles of their laps, and how many of them have one there.
    laps: Vec<(f64, usize)>,
}

impl Places {
    /// Those beside a bar, no farther than two of a net with this `step` may be as they were meant
    /// to be: how far the nearest is to its lower side and to its higher one. Those at `beams`,
    /// the axes of the beams that go the same way there, are the bars of these.
    fn beside(&self, t: &Thread, step: f64, beams: &[f64]) -> [Option<f64>; 2] {
        let mut out = [None; 2];
        for ([meant, at], u) in &self.had {
            let common = u[1].min(t.u[1]) - u[0].max(t.u[0]);
            let by = meant - t.at;
            let across = |b: &f64| (b - t.at) * (b - meant) < 0.0;
            if common < step || by.abs() > WIDEST * step || by.abs() < 1.0 {
                continue;
            }
            if beams.iter().any(across) {
                continue;
            }
            let far = (at - t.at).abs();
            let had: &mut Option<f64> = &mut out[usize::from(by > 0.0)];
            *had = Some(had.map_or(far, |v| v.min(far)));
        }
        out
    }

    /// One more bar is lapped from one place to another.
    fn lapped(&mut self, [a, b]: [f64; 2]) {
        let middle = (a + b) / 2.0;
        match self
            .laps
            .iter_mut()
            .find(|l| (l.0 - middle).abs() < WRITTEN)
        {
            Some(l) => l.1 += 1,
            None => self.laps.push((middle, 1)),
        }
    }

    /// Whether more bars than the `share` of them would be lapped side by side with laps of `own`
    /// more bars from one place to another: those are side by side whose middles are nearer than
    /// `zone` laps. They are counted round the new laps and round each of those beside them, that
    /// may have others on their other side.
    fn crowded(&self, [a, b]: [f64; 2], own: usize, zone: f64, share: f64) -> bool {
        let half = (b - a) / 2.0;
        let near = |at: f64| {
            let all = self.laps.iter();
            all.filter(move |l| (l.0 - at).abs() < 2.0 * zone * half)
        };
        let over = |at: f64| {
            let same = own + near(at).map(|l| l.1).sum::<usize>();
            let there = self.all.iter();
            let there = there.filter(|u| u[0] < at - half && at + half < u[1]);
            // Of an odd number of bars one more may be in the one place than in the other.
            same as f64 > (share * there.count() as f64).ceil().max(1.0)
        };
        let middle = (a + b) / 2.0;
        over(middle) || near(middle).any(|l| over(l.0))
    }
}

/// How much farther than it is needed a bar that ends within the concrete may go, mm.
const MORE: f64 = 75.0;
/// Places are the same to this, mm.
const WRITTEN: f64 = 1e-6;
/// Two bars of a net are no farther apart than so many steps of it, and never than so many.
const WIDEST: f64 = 1.45;
const NEVER_WIDER: f64 = 1.5;
/// The last one is no farther than so many steps from an edge that no beam holds.
const LAST: f64 = 0.75;

/// The height of the middle of the bars `d` thick that lie near the top of a plate, or near its
/// bottom, along X or along Y.
pub fn height(p: &Plate, d: i64, top: bool, along_x: bool) -> f64 {
    let thick = practice().spacer_mm.ribs * d as f64;
    let body = &p.slabs[0].body;
    match top {
        true => {
            let deeper = if along_x { thick } else { 0.0 };
            p.top - body.over(d) - deeper - thick / 2.0
        }
        false => {
            let higher = if along_x { 0.0 } else { thick };
            p.top - body.h + body.under + higher + thick / 2.0
        }
    }
}

impl<'m> Mat<'m, '_> {
    fn d(&self) -> i64 {
        self.net.net.d
    }

    fn height(&self, l: Layer) -> f64 {
        height(self.plate, self.d(), l.top, l.along_x)
    }

    /// The parts of a line across the edges that are in the concrete, but not those where all of
    /// it is that of a beam.
    fn inside(&self, along_x: bool, at: f64) -> Vec<Thread<'m>> {
        let crosses = |e: &&'m Edge| {
            let l = &e.line;
            l.along_x != along_x && l.from <= at && at < l.to
        };
        let mut edges: Vec<&Edge> = self.plate.plan.edges.iter().filter(crosses).collect();
        edges.sort_by(|a, b| a.line.at.total_cmp(&b.line.at));
        let of = |w: &[&'m Edge; 2]| Thread {
            at,
            u: [w[0].line.at, w[1].line.at],
            edges: [Some(w[0]), Some(w[1])],
        };
        let slab = |t: &Thread| {
            let on = self.beams.iter().filter(|b| b.axis.crosses(along_x, at));
            let beams = on.map(|b| {
                let (from, to) = (b.axis.at - b.half, b.axis.at + b.half);
                to.min(t.u[1]) - from.max(t.u[0])
            });
            let beams: f64 = beams.map(|v| v.max(0.0)).sum();
            t.u[1] - t.u[0] - beams > 2.0 * practice().bars.over_mm
        };
        let (pairs, _) = edges.as_chunks::<2>();
        pairs.iter().map(of).filter(slab).collect()
    }

    /// A bar as it is to be laid; `more` of one that lies between those of the net.
    fn wanted(&self, l: Layer, t: Thread<'m>, more: bool) -> Vec<Thread<'m>> {
        let parts = self.cut(l.along_x, t).into_iter();
        parts.flat_map(|t| self.beside(l, t, more)).collect()
    }

    /// In parts where the concrete ends right beside it, or an edge there has bars of its own: in a
    /// strip between a beam and an opening there are no others. One that lies on the edge ends
    /// before the corner this begins at, as those beside it do.
    fn cut(&self, along_x: bool, t: Thread<'m>) -> Vec<Thread<'m>> {
        let own = &practice().bars;
        let half = practice().spacer_mm.ribs * self.d() as f64 / 2.0;
        let mut parts = vec![t];
        for e in &self.plate.plan.edges {
            let l = &e.line;
            let near = match (e.held, e.well) {
                (false, _) => 2.0 * own.over_mm,
                (true, true) => own.over_mm + half,
                (true, false) => 0.0,
            };
            let in_strip = || {
                let far = e.out * (l.at - t.at);
                let strip = self
                    .strip(e)
                    .filter(|s| *s < self.first(e) + 4.0 * own.over_mm);
                strip.is_some_and(|s| (0.0..s + own.over_mm).contains(&far))
            };
            if l.along_x != along_x || ((l.at - t.at).abs() >= near && !in_strip()) {
                continue;
            }
            // The other edge of a corner of this one, for a bar that would come out there.
            let corner = |u: f64| -> Option<&'m Edge> {
                let on = (l.at - t.at).abs() < half - e.past.min(0.0);
                self.plate.plan.edges.iter().filter(|_| on).find(|o| {
                    let c = &o.line;
                    let here = [c.from, c.to].iter().any(|v| (v - l.at).abs() <= SAME);
                    c.along_x != along_x && (c.at - u).abs() <= SAME && here
                })
            };
            let ends = [corner(l.from), corner(l.to)];
            let cut = |t: Thread<'m>| -> Vec<Thread<'m>> {
                if !l.meets(t.u) {
                    return vec![t];
                }
                // Beside the edge are its own bars: this one goes no farther than its corner.
                let short = ends.map(|e| if e.is_none() { MORE } else { 0.0 });
                let before = Thread {
                    u: [t.u[0], l.from - short[0]],
                    edges: [t.edges[0], ends[0]],
                    ..t
                };
                let after = Thread {
                    u: [l.to + short[1], t.u[1]],
                    edges: [ends[1], t.edges[1]],
                    ..t
                };
                let long = |t: &Thread| t.u[1] - t.u[0] > 10.0 * own.over_mm;
                [before, after].into_iter().filter(long).collect()
            };
            parts = parts.into_iter().flat_map(cut).collect();
        }
        parts
    }

    /// How far from an edge of an opening that no beam holds the first of the two bars along it is.
    fn first(&self, e: &Edge) -> f64 {
        let thick = practice().spacer_mm.ribs * self.d() as f64;
        thick / 2.0 + self.bend - e.past
    }

    /// How far from an edge of an opening that no beam holds the face of a beam is that goes beside
    /// all of it.
    fn strip(&self, e: &Edge) -> Option<f64> {
        let l = &e.line;
        let far = |b: &Rib| e.out * (l.at - b.axis.at) - b.half;
        let beside = self.beams.iter().filter(|b| {
            let along = b.axis.along_x == l.along_x && b.axis.meets([l.from, l.to]);
            !e.held && e.well && along && far(b) > 0.0
        });
        let beside: Vec<&Rib> = beside.collect();
        let face = beside.iter().map(|b| far(b)).reduce(f64::min)?;
        let on = beside.iter().filter(|b| far(b) <= face + SAME);
        let on = on.map(|b| b.axis.to.min(l.to) - b.axis.from.max(l.from));
        (on.sum::<f64>() >= l.to - l.from - SAME).then_some(face)
    }

    /// None within a beam that goes the same way under all of it: the beam has bars of its own,
    /// but none to spare for what one `more` of a slab is for, and that lies among them. Another
    /// one lies beside the stirrups of a beam: well inside of them, or outside, in as many parts
    /// as there is concrete.
    fn beside(&self, l: Layer, mut t: Thread<'m>, more: bool) -> Vec<Thread<'m>> {
        let along_x = l.along_x;
        let beside = practice().bars.over_mm;
        let along = self.beams.iter().filter(|b| {
            let a = &b.axis;
            a.along_x == along_x && (a.at - t.at).abs() < b.half + beside && a.meets(t.u)
        });
        let along: Vec<&Rib> = along.collect();
        let covered = along
            .iter()
            .map(|b| b.axis.to.min(t.u[1]) - b.axis.from.max(t.u[0]));
        let half = along.iter().map(|b| b.half).fold(0.0, f64::max);
        let all = covered.sum::<f64>() >= t.u[1] - t.u[0] - 2.0 * half - SAME;
        let within = |b: &&Rib| (t.at - b.axis.at).abs() < b.half;
        let among = all && along.iter().all(within);
        if among && !more {
            return Vec::new();
        }
        let Some(rib) = along.first() else {
            return vec![t];
        };
        // To the nearer of the two: well inside of the sides of its stirrups, or outside.
        let by = t.at - rib.axis.at;
        let thick = practice().spacer_mm.ribs * self.d() as f64;
        let inside = rib.inside(thick, self.height(l));
        let outside = rib.half + beside;
        if among && by.abs() - inside <= outside - by.abs() {
            t.at = rib.axis.at + by.clamp(-inside, inside);
            return vec![t];
        }
        if by.abs() - inside <= outside - by.abs() {
            t.at = rib.axis.at + by.clamp(-inside, inside);
            return self.beyond(along_x, t, &along);
        }
        t.at = rib.axis.at + by.signum() * outside;
        // Where the concrete ends beside a part of the beam it ends as well; one that is to end in
        // the concrete goes on to an edge near its end.
        let part = |mut n: Thread<'m>| {
            for (end, sign) in [(0, -1.0), (1, 1.0)] {
                let past = sign * (n.u[end] - t.u[end]) > SAME;
                if past && !(t.edges[end].is_none() && n.near(end, t.u[end])) {
                    (n.u[end], n.edges[end]) = (t.u[end], t.edges[end]);
                }
            }
            (n.u[1] - n.u[0] > 10.0 * beside).then_some(n)
        };
        let parts = self.inside(along_x, t.at).into_iter().filter_map(part);
        parts.flat_map(|t| self.cut(along_x, t)).collect()
    }

    /// The parts of a bar that lies in the line of the beams `on`: up to them, and into them as
    /// far as it takes to hold it there; along them they have bars of their own.
    fn beyond(&self, along_x: bool, t: Thread<'m>, on: &[&Rib]) -> Vec<Thread<'m>> {
        // A support is as wide as the beam that crosses there.
        let half = |at: f64| {
            let here = |b: &&Rib| {
                let a = &b.axis;
                a.along_x != along_x && (a.at - at).abs() <= SAME && a.crosses(along_x, t.at)
            };
            self.beams.iter().find(here).map_or(on[0].half, |b| b.half)
        };
        let mut lines: Vec<[f64; 2]> = on.iter().map(|b| [b.axis.from, b.axis.to]).collect();
        lines.sort_by(|a, b| a[0].total_cmp(&b[0]));
        // Beams that follow one another are one.
        lines.dedup_by(|next, had| {
            let one = next[0] <= had[1] + SAME;
            if one {
                had[1] = had[1].max(next[1]);
            }
            one
        });
        let mut out = Vec::new();
        let mut from = (t.u[0], t.edges[0]);
        let mut last = t.u[1];
        for [p, q] in lines {
            let (into, on) = (p + half(p) + self.into, q - half(q) - self.into);
            // On through a short one.
            if on - into < 10.0 * practice().bars.over_mm {
                continue;
            }
            if p > from.0 + SAME {
                out.push(Thread {
                    u: [from.0, into],
                    edges: [from.1, None],
                    ..t
                });
            }
            (from, last) = ((on, None), if q < t.u[1] - SAME { t.u[1] } else { on });
        }
        if last > from.0 + SAME {
            out.push(Thread {
                u: [from.0, last],
                edges: [from.1, t.edges[1]],
                ..t
            });
        }
        out
    }

    /// Whether a bar moved aside by so much stays where it is meant to be. The stirrups of a beam
    /// that goes the same way come later: it keeps to the side of their legs it was on, or to
    /// `either` of them, and out of the way of their `ends`. Where the concrete ends there is
    /// enough of it over the bar, and room for the bends of radius `r` of the bars round the edge
    /// or of those that go down into the beam there.
    fn clear(&self, l: Layer, t: &Thread, by: f64, r: f64, [either, ends]: [bool; 2]) -> bool {
        let own = practice();
        let thick = own.spacer_mm.ribs * self.d() as f64;
        let along = self.beams.iter();
        let mut along = along.filter(|b| b.axis.along_x == l.along_x && b.axis.meets(t.u));
        let legs = along.all(|b| {
            let far = (t.at + by - b.axis.at).abs();
            let was = (t.at - b.axis.at).abs() < b.leg;
            let z = self.height(l);
            let inside = far <= b.inside(thick, z) + WRITTEN && (!ends || b.passes(far, z, thick));
            let beside = far >= b.leg + (thick + b.tie) / 2.0;
            (inside && (was || either)) || (beside && (!was || either))
        });
        // Where nothing ends it the bar goes a little farther, and past the corner of an edge.
        let goes = [(0, -MORE), (1, MORE)].map(|(end, on)| match t.edges[end] {
            Some(_) => t.u[end],
            None => t.u[end] + on,
        });
        let bare =
            |e: &&Edge| e.line.along_x == l.along_x && e.line.meets(goes) && (e.well || !e.held);
        let mut bare = self.plate.plan.edges.iter().filter(bare);
        legs && bare.all(|e| {
            // From the edge into its concrete; one on the other side of an opening stays there.
            let was = e.out * (e.line.at - t.at);
            let far = was - e.out * by;
            let (inside, beyond) = match e.held {
                true => (thick / 2.0 + r - e.past, e.past + thick),
                false => {
                    let room = thick / 2.0 + own.bars.over_mm.max(r - e.past);
                    (room, room)
                }
            };
            match was >= 0.0 {
                true => far >= inside,
                false => far <= -beyond,
            }
        })
    }

    /// The bars of a layer of the net, at whole steps.
    fn threads(&self, l: Layer) -> Vec<Thread<'m>> {
        let step = self.net.net.step as f64;
        let edges = self.plate.plan.edges.iter();
        let sides = edges.filter(|e| e.line.along_x == l.along_x);
        let (low, high) = sides.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), e| {
            (a.min(e.line.at), b.max(e.line.at))
        });
        let mut at: Vec<f64> = Vec::new();
        let mut k = (low / step).ceil();
        while k * step <= high {
            at.push(k * step);
            k += 1.0;
        }
        let near = 2.0 * practice().bars.over_mm;
        if self.plate.raft {
            at.retain(|v| *v >= low + near && *v <= high - near);
        }
        let mut all: Vec<Thread> = at.iter().flat_map(|v| self.inside(l.along_x, *v)).collect();
        // Along an edge no beam holds, that of a raft or of an overhang, there is one more where
        // the nearest of these is far from it (PR 5.8).
        for e in &self.plate.plan.edges {
            let line = &e.line;
            if line.along_x != l.along_x || e.held || e.well {
                continue;
            }
            let ways = at.iter().map(|v| (line.at - v) * e.out);
            let last = ways.filter(|v| *v >= near - SAME);
            if last.fold(f64::INFINITY, f64::min) > LAST * step {
                let more = self.inside(l.along_x, line.at - e.out * near).into_iter();
                all.extend(more.filter(|t| line.meets(t.u)));
            }
        }
        all.sort_by(|a, b| a.at.total_cmp(&b.at));
        all.into_iter()
            .flat_map(|t| self.wanted(l, t, false))
            .collect()
    }

    /// The bars of a rectangle with more of them, between those of the net; the two along the
    /// edge of an opening, `edged` with the way the concrete is from it, are there in place of one
    /// beside them.
    fn between(&self, m: &More, edged: &[(Axis, f64)]) -> Vec<Thread<'m>> {
        let step = self.net.net.step as f64;
        let mut out = Vec::new();
        for at in halves(m.across, step) {
            for mut t in self.inside(m.along_x, at) {
                for end in [0, 1] {
                    let own = m.along[end];
                    if t.edges[end].is_some() && !t.near(end, own) {
                        (t.u[end], t.edges[end]) = (own, None);
                    }
                }
                let there = edged.iter().any(|(e, inward)| {
                    let common = e.to.min(t.u[1]) - e.from.max(t.u[0]);
                    let near = 5.0 * practice().bars.over_mm;
                    e.along_x == m.along_x
                        && (0.0..near).contains(&((at - e.at) * inward))
                        && common > 0.5 * (t.u[1] - t.u[0])
                });
                if t.u[1] - t.u[0] > step && !there {
                    out.push(t);
                }
            }
        }
        out
    }
}

/// The middles between the bars of a net at whole steps that lie within a strip, or its own
/// middle where it is too narrow for any.
fn halves([a, b]: [f64; 2], step: f64) -> Vec<f64> {
    let first = (a / step).floor();
    let all = (0..=((b - a) / step) as u32 + 1).map(|k| (first + f64::from(k) + 0.5) * step);
    let out: Vec<f64> = all.filter(|v| a < *v && *v < b).collect();
    match out.is_empty() {
        true => vec![(a + b) / 2.0],
        false => out,
    }
}

/// How much earlier than it could a straight bar may end in the beam at an edge, mm.
pub const SHORT: f64 = 20.0;

/// How the bars of a layer end at an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stop {
    /// Where the middle of what turns is, or the end of a straight bar.
    u: f64,
    /// How far it goes up or down from there; nought where it is straight.
    leg: f64,
    /// How much earlier a straight one may end, or how much longer the leg may be.
    room: f64,
}

impl Stop {
    /// The same, no longer than it has to be when it is held so `tight`.
    fn held(self, tight: bool) -> Stop {
        Stop {
            room: if tight { 0.0 } else { self.room },
            ..self
        }
    }
}

/// Bars of two rectangles with more of them that lie in one line and end beside each other in the
/// concrete, or side by side, are one: it goes with those of the first rectangle.
fn meet(all: &mut [Vec<Thread>]) {
    let near = 10.0 * practice().bars.over_mm;
    let one = |a: &Thread, b: &Thread| -> bool {
        let (low, high) = if a.u[0] <= b.u[0] { (a, b) } else { (b, a) };
        let within = high.u[1] <= low.u[1];
        let free = low.edges[1].is_none() && high.edges[0].is_none();
        (a.at - b.at).abs() <= SAME && (within || (free && high.u[0] <= low.u[1] + near))
    };
    for i in 0..all.len() {
        let (had, rest) = all.split_at_mut(i + 1);
        for t in &mut had[i] {
            // One that has grown may meet the next.
            while let Some((o, n)) = rest.iter().enumerate().find_map(|(k, group)| {
                let n = group.iter().position(|o| one(t, o))?;
                Some((k, n))
            }) {
                let o = rest[o].remove(n);
                if o.u[0] < t.u[0] {
                    (t.u[0], t.edges[0]) = (o.u[0], o.edges[0]);
                }
                if o.u[1] > t.u[1] {
                    (t.u[1], t.edges[1]) = (o.u[1], o.edges[1]);
                }
            }
        }
    }
}

/// Lays the bars of a slab or of a raft.
pub fn lay(yard: &mut Yard, judge: &Judge, mat: &Mat) {
    // Those along the edges of openings have their places, the others go past them.
    let rims = mat.rims();
    let edged = rims.iter().map(|r| (r.along(yard, judge, mat), r.inward));
    let edged: Vec<(Axis, f64)> = edged.collect();
    for (top, along_x) in [(false, true), (false, false), (true, true), (true, false)] {
        let l = Layer { top, along_x };
        let role = if top { Role::NetTop } else { Role::NetBottom };
        let mut places = Places::default();
        mat.net(yard, judge, (l, role), mat.threads(l), &mut places);
        let role = if top { Role::MoreTop } else { Role::MoreBottom };
        let same = |m: &&More| (m.top, m.along_x) == (top, along_x);
        let more = mat.net.more.iter().filter(same);
        let mut more: Vec<Vec<Thread>> = more.map(|m| mat.between(m, &edged)).collect();
        meet(&mut more);
        for threads in more {
            let threads = threads.into_iter().flat_map(|t| mat.wanted(l, t, true));
            let threads = threads.collect();
            mat.net(yard, judge, (l, role), threads, &mut Places::default());
        }
    }
    rims.iter().for_each(|r| r.round(yard, judge, mat));
}

impl<'m> Mat<'m, '_> {
    /// How a bar of a layer ends, `by` farther in than it could.
    fn stop(&self, l: Layer, t: &Thread, end: usize, by: f64) -> Stop {
        let own = practice();
        let d = self.d() as f64;
        let half = own.spacer_mm.ribs * d / 2.0;
        let out = if end == 0 { -1.0 } else { 1.0 };
        let Some(e) = t.edges[end] else {
            return Stop {
                u: t.u[end] + out * MORE,
                leg: 0.0,
                room: MORE,
            };
        };
        // Those of the bottom end before those of the top come down.
        let less = if l.top || !e.held { 0.0 } else { 2.5 * half };
        let to = e.line.at + out * (e.past - by - less);
        // At its last beam a bar of the top goes down; at the edges of a raft both go round.
        let turns = if self.plate.raft {
            !e.well
        } else {
            l.top && e.held
        };
        match turns {
            // As long from the end of the concrete over it as the chooser counts on
            // (`Judge::holds_at`): what is lost in the bend and beside it, it goes farther down.
            true => {
                let lost = half + by + (2.0 - core::f64::consts::FRAC_PI_2) * self.bend;
                let deep = self.deep(l, t.at, e);
                let leg = (own.bars.leg_bars * d + lost).min(deep);
                let more = (5.0 * d - lost).max(own.cut.round_mm as f64 / 2.0);
                Stop {
                    u: to - out * half,
                    leg,
                    room: more.min(deep - leg),
                }
            }
            false => Stop {
                u: to,
                leg: 0.0,
                room: if e.held { SHORT } else { 0.0 },
            },
        }
    }

    /// How far down a bar at `at` may go in the beam at an edge, that may lie no deeper than the
    /// slab where it is the side of a higher one.
    fn deep(&self, l: Layer, at: f64, e: &Edge) -> f64 {
        let here = self.beams.iter().filter(|b| {
            let a = &b.axis;
            a.crosses(l.along_x, at) && (a.at - e.line.at).abs() <= b.half + SAME
        });
        let bottom = here.map(|b| b.z[0]).fold(f64::NEG_INFINITY, f64::max);
        (self.height(l) - bottom - practice().spacer_mm.frame).max(0.0)
    }

    /// A bar of a layer as long as it may be, or as short.
    fn line(&self, l: Layer, at: f64, stops: [Stop; 2], long: bool) -> Vec<P3> {
        let f = Frame {
            along_x: l.along_x,
            across: 0.0,
        };
        let z = self.height(l);
        let way = if l.top { -1.0 } else { 1.0 };
        let more = |s: &Stop| if long { s.room } else { 0.0 };
        let u = [0usize, 1].map(|k| {
            let s = &stops[k];
            let inward = if k == 0 { 1.0 } else { -1.0 };
            match s.leg > 0.0 {
                true => s.u,
                false => s.u + inward * (s.room - more(s)),
            }
        });
        let mut out = vec![f.at(u[0], at, z), f.at(u[1], at, z)];
        for (k, s) in stops.iter().enumerate().filter(|(_, s)| s.leg > 0.0) {
            let tip = f.at(u[k], at, z + way * (s.leg + more(s)));
            if k == 0 {
                out.insert(0, tip);
            } else {
                out.push(tip);
            }
        }
        out
    }

    /// Lays bars of a layer: those with the same ends are cut alike.
    fn net(
        &self,
        yard: &mut Yard,
        judge: &Judge,
        (l, role): (Layer, Role),
        threads: Vec<Thread>,
        places: &mut Places,
    ) {
        let own = &practice().bars;
        let r = self.bend;
        let beside = Frame {
            along_x: l.along_x,
            across: 0.0,
        }
        .beside();
        places.all.extend(threads.iter().map(|t| t.u));
        let mut left = threads;
        while let Some(first) = left.first().copied() {
            let ends = |t: &Thread| {
                [0, 1].map(|k| t.edges[k].map_or((t.u[k], 0.0), |e| (e.line.at, e.past)))
            };
            let key = ends(&first);
            let (alike, rest): (Vec<Thread>, _) = left.into_iter().partition(|t| ends(t) == key);
            left = rest;
            // How far in their ends come so that every one of them finds a place, or the most of
            // them; the others come in otherwise.
            let mut waiting = alike;
            while !waiting.is_empty() {
                let mut now: Vec<usize> = (0..waiting.len()).collect();
                let mut shift: Shift = [0.0; 2];
                let mut tight = [false; 2];
                for end in [0usize, 1] {
                    if self.stop(l, &first, end, 0.0).leg <= 0.0 {
                        continue;
                    }
                    let free = |t: &Thread, by: f64, (most, tight): (f64, bool)| {
                        let stops = [0, 1].map(|k| match k == end {
                            true => self.stop(l, &first, k, by).held(tight),
                            // Only this end is looked at.
                            false => Stop {
                                u: (first.u[0] + first.u[1]) / 2.0,
                                leg: 0.0,
                                room: 0.0,
                            },
                        });
                        let line = self.line(l, t.at, stops, true);
                        let body = yard.body(self.d(), false, &line, r);
                        let clear = |by: f64| self.clear(l, t, by, r, [false; 2]);
                        yard.finds_where(&[body], beside, [-most, most], &clear)
                            .is_some()
                    };
                    let mut best = (Vec::new(), 0.0, false);
                    // One that finds no place near its own goes down no farther than it has to, or
                    // goes farther aside.
                    let ways = [(1.0, false), (1.0, true), (6.0, false), (6.0, true)];
                    let all = ways
                        .iter()
                        .flat_map(|w| (0..14).map(move |i| (5.0 * f64::from(i), *w)));
                    for (by, way) in all {
                        if by <= 0.0 && !best.0.is_empty() {
                            break;
                        }
                        let of = (way.0 * own.aside_mm, way.1);
                        let fit = now.iter().filter(|i| free(&waiting[**i], by, of));
                        let fit: Vec<usize> = fit.copied().collect();
                        if fit.len() > best.0.len() {
                            best = (fit, by, way.1);
                        }
                        if best.0.len() == now.len() {
                            break;
                        }
                    }
                    if !best.0.is_empty() {
                        (now, shift[end], tight[end]) = best;
                    }
                }
                let stops = [0, 1].map(|k| self.stop(l, &first, k, shift[k]).held(tight[k]));
                let these: Vec<Thread> = now.iter().map(|i| waiting[*i]).collect();
                self.rows(yard, judge, (l, role), (&these, stops), places);
                let mut i = 0..;
                waiting.retain(|_| !i.next().is_some_and(|i| now.contains(&i)));
            }
        }
    }

    /// Lays bars with the same ends: whole ones, or of pieces where they are too long.
    fn rows(
        &self,
        yard: &mut Yard,
        judge: &Judge,
        (l, role): (Layer, Role),
        (alike, stops): (&[Thread], [Stop; 2]),
        places: &mut Places,
    ) {
        let (d, r) = (self.d(), self.bend);
        let f = Frame {
            along_x: l.along_x,
            across: 0.0,
        };
        let stock = judge.shop.stock[judge.shop.stock.len() - 1] as f64;
        let long = length(&self.line(l, 0.0, stops, false), r);
        let cut = (long > stock).then(|| self.pieces(judge, l, stops, (alike.len(), places)));
        // The pieces of a bar, turned end for end or not, each with the room its ends have: as
        // short as they may be, and as long.
        let pieces = |turned: bool, longest: bool| -> Vec<(Vec<P3>, [f64; 2])> {
            let room = stops.map(|s| s.room);
            let Some(cut) = &cut else {
                return vec![(self.line(l, 0.0, stops, longest), room)];
            };
            let of = |i: usize| {
                let (u, tips) = cut.piece(i, self.reach(l, stops), turned);
                let of = [0usize, 1].map(|k| match tips[k] {
                    true => stops[k],
                    false => Stop {
                        u: u[k],
                        leg: 0.0,
                        room: 0.0,
                    },
                });
                let ribs = practice().spacer_mm.ribs;
                let by = if i % 2 == 1 { ribs * d as f64 } else { 0.0 };
                (self.line(l, by, of, longest), of.map(|s| s.room))
            };
            (0..cut.count()).map(of).collect()
        };
        let mut rows: Vec<Lay> = Vec::new();
        let mut firsts: Vec<f64> = Vec::new();
        for (n, t) in alike.iter().enumerate() {
            let turned = cut.is_some() && n % 2 == 1;
            let at = |line: &[P3], by: f64| -> Vec<P3> {
                let by = times(f.beside(), t.at + by);
                line.iter().map(|p| plus(*p, by)).collect()
            };
            let bodies: Vec<Body> = pieces(turned, true)
                .iter()
                .map(|p| yard.body(d, false, &at(&p.0, 0.0), r))
                .collect();
            let aside = practice().bars.aside_mm;
            let roomy = |by: f64| yard.roomy(&bodies, times(f.beside(), by), l.top, &[]);
            // First to the side where the way to the next bar is the wider, and no farther from
            // it than there may be between two of them.
            let step = self.net.net.step as f64;
            let beams = self.beams.iter().map(|b| &b.axis);
            let beams = beams.filter(|a| a.along_x == l.along_x && a.meets(t.u));
            let next = places.beside(t, step, &beams.map(|a| a.at).collect::<Vec<f64>>());
            let sign = match next.map(|far| far.unwrap_or(step)) {
                [low, high] if low > high + WRITTEN => -1.0,
                _ => 1.0,
            };
            let even = |by: f64, most: f64| {
                let low = next[0].is_none_or(|far| far + by <= most * step);
                low && next[1].is_none_or(|far| far - by <= most * step)
            };
            let near = |most: f64, [wide, room, either, ends]: [bool; 4]| {
                let may = |by: f64| {
                    let by = sign * by;
                    let clear = self.clear(l, t, by, r, [either, ends]);
                    clear && (wide || even(by, WIDEST)) && (!room || roomy(by))
                };
                let way = times(f.beside(), sign);
                yard.finds_where(&bodies, way, [-most, most], &may)
            };
            // As little aside as it may be, with room beside it and past the ends of the
            // stirrups, or else where it is free. A bar between those of the net may lie on the
            // other side of the stirrups of a beam.
            let more = matches!(role, Role::MoreTop | Role::MoreBottom);
            let far = if more { step / aside } else { 6.0 };
            let tried = [
                (1.0, [false, true, false, true]),
                (3.0, [false, true, false, true]),
                (3.0, [false, true, false, false]),
                (6.0, [false, true, false, true]),
                (6.0, [false, true, false, false]),
                (6.0, [true, true, false, false]),
                (far, [true, true, more, false]),
                (1.0, [false, false, false, false]),
                (3.0, [false, false, false, false]),
                (3.0, [true, false, false, false]),
                (6.0, [true, false, false, false]),
            ];
            let mut found = tried
                .iter()
                .filter_map(|(k, how)| Some((near(k * aside, *how)?, how[1])));
            let (by, room) = found.next().unwrap_or((0.0, false));
            let by = sign * by;
            // Between two bars more there is one of the net, wherever they are.
            yard.tight += usize::from(!room || !(more || even(by, NEVER_WIDER)));
            for b in &bodies {
                yard.space.put(moved(b, times(f.beside(), by)));
            }
            let place = t.at + by;
            places.had.push(([t.at, place], t.u));
            let row = pieces(turned, false);
            let first = if turned { row.len() } else { 0 };
            for (i, (line, room)) in row.into_iter().enumerate() {
                if let Some(had) = rows.get_mut(first + i) {
                    had.places.push(place - firsts[first + i]);
                    continue;
                }
                let sum: f64 = room[0] + room[1];
                let long = length(&line, r);
                firsts.push(place);
                rows.push(Lay {
                    part: self.part.clone(),
                    role,
                    d,
                    ties: false,
                    line: at(&line, by),
                    r,
                    room: (stock - long).clamp(0.0, sum),
                    start: if sum > 0.0 { room[0] / sum } else { 0.5 },
                    along: f.beside(),
                    places: vec![0.0],
                });
            }
            yard.laps += cut.as_ref().map_or(0, |c| c.ends.len() as u64);
            if let Some(c) = &cut {
                let [from, to] = self.reach(l, stops);
                for e in &c.ends {
                    places.lapped(match turned {
                        false => [e - c.lap, *e],
                        true => [from + to - e, from + to - e + c.lap],
                    });
                }
            }
        }
        yard.lays.extend(rows);
    }

    /// From where to where the bars of a layer go that end so, without what is bent.
    fn reach(&self, l: Layer, stops: [Stop; 2]) -> [f64; 2] {
        let line = self.line(l, 0.0, stops, false);
        let along = if l.along_x { 0 } else { 1 };
        let legs = stops.map(|s| s.leg > 0.0);
        let last = line.len() - 1 - usize::from(legs[1]);
        [line[usize::from(legs[0])][along], line[last][along]]
    }

    /// Where `bars` bars of a layer are lapped, some of which have their places.
    fn pieces(
        &self,
        judge: &Judge,
        l: Layer,
        stops: [Stop; 2],
        (bars, places): (usize, &Places),
    ) -> Pieces {
        let own = &practice().bars;
        let rules = judge.norms.details();
        let d = self.d() as f64;
        let body = &self.plate.slabs[0].body;
        let whole = judge.whole_length(d, body.concrete);
        let lap = rules.lapped(d, whole, false) / own.round_mm;
        let lap = lap.ceil() * own.round_mm;
        let r = self.bend;
        let [from, to] = self.reach(l, stops);
        let bent = (2.0 - core::f64::consts::FRAC_PI_2) * r;
        let extra = stops.map(|s| if s.leg > 0.0 { s.leg - bent } else { 0.0 });
        // How much of the bars is needed at the places of the strips.
        let (face, way) = (if l.top { TOP } else { BOTTOM }, usize::from(!l.along_x));
        let able = judge.able(body, self.net.net, face, l.along_x);
        let mut needs: Vec<[f64; 3]> = Vec::new();
        for strip in self.plate.slabs.iter().flat_map(|s| &s.ways[way].strips) {
            for p in &strip.places {
                let used = able.as_ref().map_or(1.0, |a| a.used(&p.take[face])[0]);
                needs.push([p.from, p.to, used]);
            }
        }
        let wrong = |a: f64, b: f64| -> f64 {
            let near = needs.iter().filter(|n| n[0] < b && a < n[1]);
            let needs = near.fold(0.0f64, |m, n| m.max(n[2]));
            let on = self.beams.iter().any(|x| {
                let at = x.axis.at;
                x.axis.along_x != l.along_x && a < at + x.half && at - x.half < b
            });
            let over = if needs > own.needed {
                NEVER / 2.0 * needs
            } else {
                0.0
            };
            // No more of the bars are lapped side by side than may be; every other one of these is
            // turned end for end.
            let own = bars.div_ceil(2);
            let crowded = places.crowded([a, b], own, rules.lap.zone, rules.lap.share);
            let beside = if crowded { NEVER } else { 0.0 };
            needs + over + beside + if on { NEVER / 5.0 } else { 0.0 }
        };
        TooLong {
            d: self.d(),
            from,
            to,
            extra,
            lap,
            place: rules.lap.zone * lap,
            stock: &judge.shop.stock,
        }
        .pieces(wrong)
    }
}

/// Where along an edge of an opening the bars round it are: beside those of the nets, `step`
/// apart, and not at its corners.
pub fn round_edge(line: &Axis, step: f64) -> Vec<f64> {
    let near = 2.0 * practice().bars.over_mm;
    let first = ((line.from + near) / step).ceil() as i64;
    let last = ((line.to - near) / step).floor() as i64;
    (first..=last).map(|i| i as f64 * step).collect()
}

/// An edge of an opening that no beam holds, with the bars of its own.
struct Rim<'m> {
    edge: &'m Edge,
    /// Which way the concrete is from it.
    inward: f64,
}

impl<'m> Mat<'m, '_> {
    fn rims(&self) -> Vec<Rim<'m>> {
        let all = self.plate.plan.edges.iter().filter(|e| e.well && !e.held);
        all.map(|e| {
            let middle = (e.line.from + e.line.to) / 2.0;
            let across = self.inside(!e.line.along_x, middle);
            let up = across.iter().any(|t| (t.u[0] - e.line.at).abs() <= SAME);
            Rim {
                edge: e,
                inward: if up { 1.0 } else { -1.0 },
            }
        })
        .collect()
    }
}

impl Rim<'_> {
    /// How far concrete needs to hold its bars past the corners of the opening.
    fn on(&self, judge: &Judge, mat: &Mat) -> f64 {
        let d = mat.d() as f64;
        let whole = judge.whole_length(d, mat.plate.slabs[0].body.concrete);
        let on = judge.norms.details().anchored(d, whole, 1.0);
        (on / 10.0).ceil() * 10.0
    }

    /// How far from the edge the concrete goes on as far as the bars in it do, and as far as the
    /// face of the first beam that goes beside the edge.
    fn behind(&self, mat: &Mat) -> [f64; 2] {
        let e = &self.edge.line;
        let middle = (e.from + e.to) / 2.0;
        let mut inside = mat.inside(!e.along_x, middle).into_iter();
        let here = inside.find(|t| t.u.iter().any(|v| (v - e.at).abs() <= SAME));
        let far = here.map_or(f64::INFINITY, |t| {
            let k = usize::from(self.inward > 0.0);
            (t.u[k] - e.at).abs() + t.edges[k].map_or(0.0, |o| o.past)
        });
        let beside = |b: &&Rib| b.axis.along_x == e.along_x && b.axis.meets([e.from, e.to]);
        let beside = mat.beams.iter().filter(beside);
        let faces = beside.map(|b| (b.axis.at - e.at) * self.inward - b.half);
        [
            far,
            faces.filter(|v| *v > 0.0).fold(f64::INFINITY, f64::min),
        ]
    }

    /// Two bars at the bottom and two at the top along the edge, past its corners as far as
    /// concrete needs to hold them: the first in the bends of those that go round it. In a strip
    /// that is only a little wider than the first the bars of the beam behind it are the second.
    /// Where they are.
    fn along(&self, yard: &mut Yard, judge: &Judge, mat: &Mat) -> Axis {
        let own = practice();
        let e = &self.edge.line;
        let (d, r) = (mat.d(), mat.bend);
        let on = self.on(judge, mat);
        let f = Frame {
            along_x: e.along_x,
            across: 0.0,
        };
        let step = 2.0 * own.bars.over_mm;
        let first = mat.first(self.edge);
        let [_, face] = self.behind(mat);
        let two = face >= first + 2.0 * step;
        for top in [false, true] {
            let z = mat.height(Layer {
                top,
                along_x: e.along_x,
            });
            for n in [0.0, 1.0].into_iter().filter(|n| two || *n == 0.0) {
                let near = first + n * step;
                let v = e.at + self.inward * near;
                let middle = (e.from + e.to) / 2.0;
                let mut inside = mat.inside(e.along_x, v).into_iter();
                let part = inside.find(|t| t.u[0] < middle && middle < t.u[1]);
                let ends = part.map_or([e.from, e.to], |t| {
                    [0usize, 1].map(|k| {
                        let past = t.edges[k].map_or(0.0, |e| e.past);
                        t.u[k] + if k == 0 { -past } else { past }
                    })
                });
                let (a, b) = ((e.from - on).max(ends[0]), (e.to + on).min(ends[1]));
                let room = [(a - ends[0]).min(MORE), (ends[1] - b).min(MORE)];
                let long = vec![f.at(a - room[0], v, z), f.at(b + room[1], v, z)];
                let solid = yard.body(d, false, &long, 0.0);
                // Away from the opening, if at all.
                let all = std::slice::from_ref(&solid);
                let way = times(f.beside(), self.inward);
                let most = 2.0 * own.bars.aside_mm;
                let roomy = |by: f64| yard.roomy(all, times(way, by), top, &[]);
                let found = yard.finds_where(all, way, [0.0, most], &roomy);
                yard.tight += usize::from(found.is_none());
                let found = found.or_else(|| yard.finds_all(all, way, [0.0, most]));
                let by = times(way, found.unwrap_or(0.0));
                yard.space.put(moved(&solid, by));
                yard.lays.push(Lay {
                    part: mat.part.clone(),
                    role: Role::Edge,
                    d,
                    ties: false,
                    line: vec![plus(f.at(a, v, z), by), plus(f.at(b, v, z), by)],
                    r,
                    room: room[0] + room[1],
                    start: match room[0] + room[1] > 0.0 {
                        true => room[0] / (room[0] + room[1]),
                        false => 0.5,
                    },
                    along: f.beside(),
                    places: vec![0.0],
                });
            }
        }
        Axis {
            from: e.from - on,
            to: e.to + on,
            ..*e
        }
    }

    /// Bars bent like the letter U round the edge, one beside each of those of the nets that end
    /// there; where a slab is too thin for the two bends the bar leans.
    fn round(&self, yard: &mut Yard, judge: &Judge, mat: &Mat) {
        // Its two parts may be a little longer.
        const LEG: f64 = 25.0;
        let own = practice();
        let e = &self.edge.line;
        let (d, r) = (mat.d(), mat.bend);
        let thick = own.spacer_mm.ribs * d as f64;
        // Its parts end in the concrete there is: a strip beside a beam may be narrow.
        let [far, _] = self.behind(mat);
        let most = (far + self.edge.past - thick / 2.0).max(0.0);
        let on = self.on(judge, mat).min(most);
        let leg = LEG.min(most - on);
        let across = Frame {
            along_x: !e.along_x,
            across: 0.0,
        };
        let layer = |top: bool| Layer {
            top,
            along_x: !e.along_x,
        };
        let (low, high) = (mat.height(layer(false)), mat.height(layer(true)));
        let tall = (high - low).max(2.0 * r + 2.0);
        let leans = (tall * tall - (high - low) * (high - low)).max(0.0).sqrt();
        let u = e.at + self.inward * (thick / 2.0 - self.edge.past);
        let round = |on: f64| {
            let far = u + self.inward * on;
            vec![
                across.at(far, 0.0, low),
                across.at(u, 0.0, low),
                across.at(u, leans, high),
                across.at(far, leans, high),
            ]
        };
        let (line, long) = (round(on), round(on + leg));
        let mut places: Vec<f64> = Vec::new();
        let mut first = 0.0;
        for at in round_edge(e, mat.net.net.step as f64) {
            let to = times(across.beside(), at + thick);
            let drawn: Vec<P3> = long.iter().map(|p| plus(*p, to)).collect();
            let solid = yard.body(d, false, &drawn, r);
            let mut far = [2.0, 4.0].iter().map(|k| k * own.bars.aside_mm);
            let by = far.find_map(|most| yard.finds(&solid, across.beside(), most));
            let by = by.unwrap_or(0.0);
            yard.space.put(moved(&solid, times(across.beside(), by)));
            if places.is_empty() {
                first = at + thick + by;
            }
            places.push(at + thick + by - first);
        }
        if places.is_empty() {
            return;
        }
        let line = line.iter().map(|p| plus(*p, times(across.beside(), first)));
        yard.lays.push(Lay {
            part: mat.part.clone(),
            role: Role::RoundEdge,
            d,
            ties: false,
            line: line.collect(),
            r,
            room: 2.0 * leg,
            start: 0.5,
            along: across.beside(),
            places,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A beam 200 mm wide with stirrups of 8 mm, 25 mm of concrete over them: the middle of their
    /// sides is 71 mm from its axis, their corners are bent round 20 mm and their ends go 60 mm
    /// on.
    fn beam() -> Rib {
        Rib {
            axis: Axis {
                along_x: true,
                at: 0.0,
                from: 0.0,
                to: 4000.0,
            },
            half: 100.0,
            leg: 71.0,
            tie: 8.0,
            ties: 500.0,
            corner: 20.0,
            hook: 60.0,
            z: [100.0, 529.0],
        }
    }

    /// A bar of a net of 150 mm that was moved into the stirrups of a beam is 187 mm from the
    /// next one: that is its neighbour all the same, but for one on the other side of the beam.
    #[test]
    fn the_neighbours_of_a_bar_that_was_moved() {
        let bar = |at: f64| Thread {
            at,
            u: [0.0, 2000.0],
            edges: [None, None],
        };
        let places = Places {
            had: vec![([1350.0, 1355.0], [0.0, 2000.0])],
            ..Places::default()
        };
        let of = |at: f64, beams: &[f64]| places.beside(&bar(at), 150.0, beams);
        assert_eq!(of(1500.0, &[]), [Some(145.0), None]);
        assert_eq!(of(1537.0, &[1600.0]), [Some(182.0), None]);
        assert_eq!(of(1537.0, &[1450.0]), [None, None]);
        // No two bars of a net are to be as far apart as that.
        assert_eq!(of(1600.0, &[]), [None, None]);
        assert_eq!(of(1200.0, &[]), [None, Some(155.0)]);
    }

    /// Bars that begin at a stair and go 14.4 m to the edge, between others of 17.5 m that are
    /// lapped already near the same two places: at 26.7 m more than half of all would be (PR 5.7).
    #[test]
    fn no_more_than_half_are_lapped_side_by_side() {
        let long = [12_455.0, 29_945.0];
        let short = [15_500.0, 29_945.0];
        let lap = |middle: f64| [middle - 250.0, middle + 250.0];
        let middles = [26_382.0, 27_218.0, 15_182.0, 16_018.0];
        let places = Places {
            all: [vec![long; 40], vec![short; 10]].concat(),
            laps: middles.iter().map(|m| (*m, 20)).collect(),
            ..Places::default()
        };
        let crowded = |middle: f64| places.crowded(lap(middle), 5, 1.3, 0.5);
        assert!(crowded(26_975.0));
        assert!(!crowded(18_500.0) && !crowded(23_000.0));
        // The first ones lie as they will: one half beside the other half.
        let first = Places {
            all: vec![long; 40],
            ..Places::default()
        };
        assert!(!first.crowded(lap(26_382.0), 20, 1.3, 0.5));
        assert!(first.crowded(lap(26_382.0), 21, 1.3, 0.5));
        // 28 bars, 14 of them lapped there: not one more.
        let full = Places {
            all: vec![long; 28],
            laps: vec![(26_382.0, 14)],
            ..Places::default()
        };
        assert!(full.crowded(lap(26_732.0), 1, 1.3, 0.5));
        assert!(!full.crowded(lap(27_082.0), 1, 1.3, 0.5));
        // One more beside five that have nine others on their other side: round those it is 15.
        let mut row = Places {
            all: vec![long; 28],
            ..Places::default()
        };
        [vec![26_382.0; 9], vec![26_832.0; 5]]
            .concat()
            .into_iter()
            .for_each(|m| row.lapped(lap(m)));
        assert_eq!(row.laps, [(26_382.0, 9), (26_832.0, 5)]);
        assert!(row.crowded(lap(27_282.0), 1, 1.3, 0.5));
        assert!(!row.crowded(lap(27_532.0), 1, 1.3, 0.5));
    }

    /// A stair 17.5 m along the bars: one that is to end 70 mm before it, in the concrete, goes on
    /// to it, as it would come out there; one that ends 200 mm before it does not (PR 5.6).
    #[test]
    fn a_bar_that_ends_near_an_edge_goes_on_to_it() {
        let edge = Edge {
            line: Axis {
                along_x: false,
                at: 17_500.0,
                from: 11_600.0,
                to: 14_500.0,
            },
            out: 1.0,
            past: -20.0,
            held: true,
            well: true,
        };
        let bar = Thread {
            at: 14_470.0,
            u: [16_900.0, 17_500.0],
            edges: [None, Some(&edge)],
        };
        assert!(bar.near(1, 17_430.0) && bar.near(1, 17_600.0));
        assert!(!bar.near(1, 17_300.0) && !bar.near(0, 16_900.0));
    }

    /// More bars lie in the middles between those of a net of 200 mm: two in a strip from 24.41
    /// to 24.8 m, and one in the middle of a strip of 190 mm that has none of them, as at the
    /// edge of a slab beside an opening (PR 5.4).
    #[test]
    fn a_narrow_strip_has_its_bar_too() {
        assert_eq!(halves([24_410.0, 24_800.0], 200.0), [24_500.0, 24_700.0]);
        assert_eq!(halves([24_510.0, 24_700.0], 200.0), [24_605.0]);
        assert_eq!(halves([12_700.0, 12_890.0], 200.0), [12_795.0]);
        assert_eq!(halves([0.0, 200.0], 200.0), [100.0]);
    }

    /// By hand: a bar 10 mm thick keeps 5 + 4 = 9 mm off the middle of the side of a stirrup, so
    /// 71 - 9 = 62 mm from the axis is the farthest. In the round corner, whose middle is 51 mm
    /// from the axis and 480 mm high, it is no farther than 20 - 9 = 11 mm from that: at 490 mm
    /// 51 + sqrt(11 x 11 - 10 x 10) = 55.58 mm from the axis, under the upper side itself, at 500
    /// mm, 51 mm; and over the stirrup it may be as far as its sides again.
    #[test]
    fn a_bar_in_the_corner_of_a_stirrup() {
        let b = beam();
        for (z, far) in [
            (300.0, 62.0),
            (480.0, 62.0),
            (490.0, 55.583),
            (500.0, 51.0),
            (509.0, 62.0),
        ] {
            assert!((b.inside(10.0, z) - far).abs() < 1e-3, "{z}");
        }
    }

    /// By hand: 40 mm under the top of the stirrup its two ends, on their way down at half of a
    /// right angle on both sides of the bar in the corner, are 71 - 40 + 20 x 1.4142 = 59.28 mm
    /// and 71 - 40 - 28.28 = 2.72 mm from the axis. A bar passes when it is 9 mm off both of them,
    /// 12.73 mm along the level, whichever corner they come from. They end (1 + 0.7071) x 20 +
    /// 0.7071 x 60 = 76.6 mm under the top.
    #[test]
    fn a_bar_past_the_ends_of_a_stirrup() {
        let b = beam();
        for (v, passes) in [
            (0.0, false),
            (15.0, false),
            (16.0, true),
            (46.0, true),
            (47.0, false),
            (-16.0, true),
            (-15.0, false),
        ] {
            assert_eq!(b.passes(v, 460.0, 10.0), passes, "{v}");
        }
        // Over the stirrup and under its ends nothing is in the way: 75 mm under its top they still
        // are, 86 mm under it a bar 9 mm wide of them is past them.
        assert!(b.passes(0.0, 510.0, 10.0));
        assert!(!b.passes(15.0, 425.0, 10.0) && b.passes(15.0, 414.0, 10.0));
    }
}
