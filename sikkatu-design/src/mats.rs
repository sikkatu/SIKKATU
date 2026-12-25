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

use crate::courses::Frame;
use crate::laps::{Pieces, TooLong, NEVER};
use crate::net::{Judge, More, Netted, Plate};
use crate::plan::{Axis, Edge, SAME};
use crate::plate::{BOTTOM, TOP};
use crate::practice::practice;
use crate::rod::{length, plus, radius, times, P3};
use crate::space::Body;
use crate::yard::{moved, Lay, Yard};

/// What is poured at once with its bars.
pub struct Mat<'m, 'a> {
    /// The part of the model its bars are said to be in.
    pub part: String,
    pub plate: &'m Plate<'a>,
    pub net: &'m Netted,
    /// The beams at its height, with half of the width of each.
    pub beams: Vec<(Axis, f64)>,
    /// How far into a beam bars go that lie in its line beyond its end, to be held there.
    pub into: f64,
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

/// Which bars of a net: of which face, and which way they go.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layer {
    top: bool,
    along_x: bool,
}

/// How an end of a bar was moved to pass other bars, mm.
type Shift = [f64; 2];

/// How much farther than it is needed a bar that ends within the concrete may go, mm.
const MORE: f64 = 75.0;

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
            let on = self.beams.iter().filter(|(a, _)| a.crosses(along_x, at));
            let beams = on.map(|(a, half)| (a.at + half).min(t.u[1]) - (a.at - half).max(t.u[0]));
            let beams: f64 = beams.map(|v| v.max(0.0)).sum();
            t.u[1] - t.u[0] - beams > 2.0 * practice().bars.over_mm
        };
        let (pairs, _) = edges.as_chunks::<2>();
        pairs.iter().map(of).filter(slab).collect()
    }

    /// A bar as it is to be laid.
    fn wanted(&self, along_x: bool, t: Thread<'m>) -> Vec<Thread<'m>> {
        let parts = self.cut(along_x, t).into_iter();
        parts.flat_map(|t| self.beside(along_x, t)).collect()
    }

    /// In parts where the concrete ends right beside it, or an edge there has bars of its own.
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
            if l.along_x != along_x || (l.at - t.at).abs() >= near {
                continue;
            }
            let cut = |t: Thread<'m>| -> Vec<Thread<'m>> {
                if !l.meets(t.u) {
                    return vec![t];
                }
                let before = Thread {
                    u: [t.u[0], l.from],
                    edges: [t.edges[0], None],
                    ..t
                };
                let after = Thread {
                    u: [l.to, t.u[1]],
                    edges: [None, t.edges[1]],
                    ..t
                };
                let long = |t: &Thread| t.u[1] - t.u[0] > 10.0 * own.over_mm;
                [before, after].into_iter().filter(long).collect()
            };
            parts = parts.into_iter().flat_map(cut).collect();
        }
        parts
    }

    /// None within a beam that goes the same way under all of it: the beam has bars of its own.
    /// Another one lies beside the stirrups of a beam: well inside of them, or outside, in as
    /// many parts as there is concrete.
    fn beside(&self, along_x: bool, mut t: Thread<'m>) -> Vec<Thread<'m>> {
        let beside = practice().bars.over_mm;
        let along = self.beams.iter().filter(|(a, half)| {
            a.along_x == along_x && (a.at - t.at).abs() < half + beside && a.meets(t.u)
        });
        let along: Vec<&(Axis, f64)> = along.collect();
        let covered = along
            .iter()
            .map(|(a, _)| a.to.min(t.u[1]) - a.from.max(t.u[0]));
        let half = along.iter().map(|b| b.1).fold(0.0, f64::max);
        let all = covered.sum::<f64>() >= t.u[1] - t.u[0] - 2.0 * half - SAME;
        let within = |b: &&(Axis, f64)| (t.at - b.0.at).abs() < b.1;
        if all && along.iter().all(within) {
            return Vec::new();
        }
        let Some((a, half)) = along.first() else {
            return vec![t];
        };
        let by = t.at - a.at;
        if by.abs() <= half - 1.5 * beside {
            return self.beyond(along_x, t, &along);
        }
        t.at = a.at + by.signum() * (half + beside);
        // Where the concrete ends beside a part of the beam it ends as well.
        let part = |n: Thread<'m>| {
            let mut out = n;
            if n.u[0] < t.u[0] - SAME {
                (out.u[0], out.edges[0]) = (t.u[0], t.edges[0]);
            }
            if n.u[1] > t.u[1] + SAME {
                (out.u[1], out.edges[1]) = (t.u[1], t.edges[1]);
            }
            (out.u[1] - out.u[0] > 10.0 * beside).then_some(out)
        };
        let parts = self.inside(along_x, t.at).into_iter().filter_map(part);
        parts.flat_map(|t| self.cut(along_x, t)).collect()
    }

    /// The parts of a bar that lies in the line of the beams `on`: up to them, and into them as
    /// far as it takes to hold it there; along them they have bars of their own.
    fn beyond(&self, along_x: bool, t: Thread<'m>, on: &[&(Axis, f64)]) -> Vec<Thread<'m>> {
        // A support is as wide as the beam that crosses there.
        let half = |at: f64| {
            let here = |(a, _): &&(Axis, f64)| {
                a.along_x != along_x && (a.at - at).abs() <= SAME && a.crosses(along_x, t.at)
            };
            self.beams.iter().find(here).map_or(on[0].1, |b| b.1)
        };
        let mut lines: Vec<[f64; 2]> = on.iter().map(|(a, _)| [a.from, a.to]).collect();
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
    /// that goes the same way come later: it keeps to the side of their legs it was on. Where the
    /// concrete ends there is enough of it over the bar.
    fn clear(&self, l: Layer, t: &Thread, by: f64, tie: f64) -> bool {
        let own = practice();
        let thick = own.spacer_mm.ribs * self.d() as f64;
        let along = self.beams.iter();
        let mut along = along.filter(|(a, _)| a.along_x == l.along_x && a.meets(t.u));
        let legs = along.all(|(a, half)| {
            let leg = half - own.spacer_mm.frame - tie / 2.0;
            let gap = (thick + tie) / 2.0;
            let far = (t.at + by - a.at).abs();
            match (t.at - a.at).abs() < leg {
                true => far <= leg - gap,
                false => far >= leg + gap,
            }
        });
        let bare =
            |e: &&Edge| e.line.along_x == l.along_x && e.line.meets(t.u) && (e.well || !e.held);
        let mut bare = self.plate.plan.edges.iter().filter(bare);
        legs && bare.all(|e| {
            let far = |by: f64| (t.at + by - e.line.at).abs();
            far(by) >= (own.bars.over_mm + thick / 2.0).min(far(0.0))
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
        if self.plate.raft {
            // Along the edges of a raft there is no beam: where the nearest of its bars is far
            // from its side there is one more.
            let near = 2.0 * practice().bars.over_mm;
            at.retain(|v| *v >= low + near && *v <= high - near);
            let far = 0.75 * step;
            if at.first().is_none_or(|v| v - low > far) {
                at.insert(0, low + near);
            }
            if at.last().is_none_or(|v| high - v > far) {
                at.push(high - near);
            }
        }
        let all = at.iter().flat_map(|v| self.inside(l.along_x, *v));
        all.flat_map(|t| self.wanted(l.along_x, t)).collect()
    }

    /// The bars of a rectangle with more of them, between those of the net; the two along the
    /// edge of an opening, `edged`, are there in place of one beside them.
    fn between(&self, m: &More, edged: &[Axis]) -> Vec<Thread<'m>> {
        let step = self.net.net.step as f64;
        let mut at = (m.across[0] / step).floor() * step + step / 2.0;
        let mut out = Vec::new();
        while at < m.across[1] {
            if at > m.across[0] {
                for mut t in self.inside(m.along_x, at) {
                    for end in [0, 1] {
                        let edge = t.edges[end].map(|e| {
                            let sign = if end == 0 { -1.0 } else { 1.0 };
                            e.line.at + sign * e.past
                        });
                        let own = m.along[end];
                        // One that ends near an edge goes on to it.
                        let short = match (end, edge) {
                            (0, Some(e)) => own > e + 2.0 * MORE,
                            (_, Some(e)) => own < e - 2.0 * MORE,
                            _ => false,
                        };
                        if short {
                            (t.u[end], t.edges[end]) = (own, None);
                        }
                    }
                    let there = edged.iter().any(|e| {
                        let common = e.to.min(t.u[1]) - e.from.max(t.u[0]);
                        let near = 5.0 * practice().bars.over_mm;
                        e.along_x == m.along_x
                            && (e.at - at).abs() < near
                            && common > 0.5 * (t.u[1] - t.u[0])
                    });
                    if t.u[1] - t.u[0] > step && !there {
                        out.extend(self.wanted(m.along_x, t));
                    }
                }
            }
            at += step;
        }
        out
    }
}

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

/// Lays the bars of a slab or of a raft.
pub fn lay(yard: &mut Yard, judge: &Judge, mat: &Mat) {
    // Those along the edges of openings have their places, the others go past them.
    let rims = mat.rims();
    let edged: Vec<Axis> = rims.iter().map(|r| r.along(yard, judge, mat)).collect();
    for (top, along_x) in [(false, true), (false, false), (true, true), (true, false)] {
        let l = Layer { top, along_x };
        let role = if top { Role::NetTop } else { Role::NetBottom };
        mat.net(yard, judge, l, role, mat.threads(l));
        let role = if top { Role::MoreTop } else { Role::MoreBottom };
        let same = |m: &&More| (m.top, m.along_x) == (top, along_x);
        for m in mat.net.more.iter().filter(same) {
            mat.net(yard, judge, l, role, mat.between(m, &edged));
        }
    }
    rims.iter().for_each(|r| r.round(yard, judge, mat));
}

impl<'m> Mat<'m, '_> {
    fn radius(&self, judge: &Judge) -> f64 {
        let d = self.d() as f64;
        radius(d, judge.norms.details().mandrel(d, true))
    }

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
            true => Stop {
                u: to - out * half,
                leg: (own.bars.leg_bars * d).max(0.0),
                room: 5.0 * d,
            },
            false => Stop {
                u: to,
                leg: 0.0,
                room: if e.held { 40.0 } else { 0.0 },
            },
        }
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
    fn net(&self, yard: &mut Yard, judge: &Judge, l: Layer, role: Role, threads: Vec<Thread>) {
        let own = &practice().bars;
        let r = self.radius(judge);
        let beside = Frame {
            along_x: l.along_x,
            across: 0.0,
        }
        .beside();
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
                for end in [0usize, 1] {
                    if self.stop(l, &first, end, 0.0).leg <= 0.0 {
                        continue;
                    }
                    let free = |t: &Thread, by: f64| {
                        let stops = [0, 1].map(|k| match k == end {
                            true => self.stop(l, &first, k, by),
                            // Only this end is looked at.
                            false => Stop {
                                u: (first.u[0] + first.u[1]) / 2.0,
                                leg: 0.0,
                                room: 0.0,
                            },
                        });
                        let line = self.line(l, t.at, stops, true);
                        let body = yard.body(self.d(), false, &line, r);
                        let clear = |by: f64| self.clear(l, t, by, yard.tie.d);
                        let most = own.aside_mm;
                        yard.finds_where(&[body], beside, [-most, most], &clear)
                            .is_some()
                    };
                    let mut best = (Vec::new(), 0.0);
                    for by in (0..14).map(|i| 5.0 * f64::from(i)) {
                        let fit = now.iter().filter(|i| free(&waiting[**i], by));
                        let fit: Vec<usize> = fit.copied().collect();
                        if fit.len() > best.0.len() {
                            best = (fit, by);
                        }
                        if best.0.len() == now.len() {
                            break;
                        }
                    }
                    if !best.0.is_empty() {
                        (now, shift[end]) = best;
                    }
                }
                let stops = [0, 1].map(|k| self.stop(l, &first, k, shift[k]));
                let these: Vec<Thread> = now.iter().map(|i| waiting[*i]).collect();
                self.rows(yard, judge, l, role, &these, stops);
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
        l: Layer,
        role: Role,
        alike: &[Thread],
        stops: [Stop; 2],
    ) {
        let (d, r) = (self.d(), self.radius(judge));
        let f = Frame {
            along_x: l.along_x,
            across: 0.0,
        };
        let stock = judge.shop.stock[judge.shop.stock.len() - 1] as f64;
        let long = length(&self.line(l, 0.0, stops, false), r);
        let cut = (long > stock).then(|| self.pieces(judge, l, stops));
        // The pieces of a bar, turned end for end or not, each with the room its ends have: as
        // short as they may be, and as long.
        let pieces = |turned: bool, longest: bool| -> Vec<(Vec<P3>, [f64; 2])> {
            let room = stops.map(|s| s.room);
            let Some(cut) = &cut else {
                return vec![(self.line(l, 0.0, stops, longest), room)];
            };
            let of = |i: usize| {
                let ends = [self.line(l, 0.0, stops, false)];
                let along = if l.along_x { 0 } else { 1 };
                let u = [
                    ends[0][usize::from(stops[0].leg > 0.0)][along],
                    ends[0][ends[0].len() - 1 - usize::from(stops[1].leg > 0.0)][along],
                ];
                let (u, tips) = cut.piece(i, u, turned);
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
            let clear = |by: f64| self.clear(l, t, by, yard.tie.d);
            let roomy = |by: f64| yard.roomy(&bodies, times(f.beside(), by), l.top, &[]);
            let near = |most: f64, room: bool| {
                let may = |by: f64| clear(by) && (!room || roomy(by));
                yard.finds_where(&bodies, f.beside(), [-most, most], &may)
            };
            // As little aside as it may be, with room beside it, or else where it is free.
            let tried = [
                (1.0, true),
                (3.0, true),
                (6.0, true),
                (1.0, false),
                (3.0, false),
            ];
            let mut found = tried.iter().filter_map(|(k, room)| near(k * aside, *room));
            let by = found.next().unwrap_or(0.0);
            for b in &bodies {
                yard.space.put(moved(b, times(f.beside(), by)));
            }
            let place = t.at + by;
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
        }
        yard.lays.extend(rows);
    }

    /// Where the bars of a layer are lapped.
    fn pieces(&self, judge: &Judge, l: Layer, stops: [Stop; 2]) -> Pieces {
        let own = &practice().bars;
        let rules = judge.norms.details();
        let d = self.d() as f64;
        let body = &self.plate.slabs[0].body;
        let whole = judge.whole_length(d, body.concrete);
        let lap = rules.lapped(d, whole, false) / own.round_mm;
        let lap = lap.ceil() * own.round_mm;
        let r = self.radius(judge);
        let line = self.line(l, 0.0, stops, false);
        let along = if l.along_x { 0 } else { 1 };
        let legs = stops.map(|s| s.leg > 0.0);
        let from = line[usize::from(legs[0])][along];
        let to = line[line.len() - 1 - usize::from(legs[1])][along];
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
            let on = self
                .beams
                .iter()
                .any(|(x, half)| x.along_x != l.along_x && a < x.at + half && x.at - half < b);
            let over = if needs > own.needed {
                NEVER / 2.0 * needs
            } else {
                0.0
            };
            needs + over + if on { NEVER / 5.0 } else { 0.0 }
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

    /// Two bars at the bottom and two at the top along the edge, past its corners as far as
    /// concrete needs to hold them: the first in the bends of those that go round it. Where
    /// they are.
    fn along(&self, yard: &mut Yard, judge: &Judge, mat: &Mat) -> Axis {
        let own = practice();
        let e = &self.edge.line;
        let (d, r) = (mat.d(), mat.radius(judge));
        let thick = own.spacer_mm.ribs * d as f64;
        let on = self.on(judge, mat);
        let f = Frame {
            along_x: e.along_x,
            across: 0.0,
        };
        for top in [false, true] {
            let z = mat.height(Layer {
                top,
                along_x: e.along_x,
            });
            for n in [0.0, 1.0] {
                let near = thick / 2.0 + r + n * 2.0 * own.bars.over_mm - self.edge.past;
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
        let (d, r) = (mat.d(), mat.radius(judge));
        let thick = own.spacer_mm.ribs * d as f64;
        let on = self.on(judge, mat);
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
        let (line, long) = (round(on), round(on + LEG));
        let mut places: Vec<f64> = Vec::new();
        let mut first = 0.0;
        for at in round_edge(e, mat.net.net.step as f64) {
            let to = times(across.beside(), at + thick);
            let drawn: Vec<P3> = long.iter().map(|p| plus(*p, to)).collect();
            let solid = yard.body(d, false, &drawn, r);
            let by = yard.aside(&solid, across.beside(), 2.0 * own.bars.aside_mm);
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
            room: 2.0 * LEG,
            start: 0.5,
            along: across.beside(),
            places,
        });
    }
}
