// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of the lines of beams where they lie (PR 5.3).
//!
//! The bars in the corners go from wall to wall. They are whole wherever the shops have a bar
//! long enough; a longer line has one lap in each of them, and the two bars of a face are cut
//! into the same two pieces turned end for end: so their laps are never side by side, and there
//! is nothing to mix up. A lap comes where the bar is needed the least: were it made too short,
//! the other bar still holds.
//!
//! At the last supports the top bars go down past the bars of the beams and the columns that
//! are there: the farthest free place is looked for.

use sikkatu_model::rebar::Role;

use crate::beam::{Face, Judge, Line, Ready, Tied};
use crate::laps::{Pieces, TooLong, NEVER};
use crate::mats::Rib;
use crate::plan::Axis;
use crate::practice::practice;
use crate::rod::{length, longer, plus, times, P3};
use crate::space::Body;
use crate::yard::{stations, Lay, Stirrups, Yard, TOUCH};

/// A line of the plan with the ways along it and across it.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub along_x: bool,
    pub across: f64,
}

impl Frame {
    /// The place `u` along it, `v` beside it and `z` high.
    pub fn at(&self, u: f64, v: f64, z: f64) -> P3 {
        match self.along_x {
            true => [u, self.across + v, z],
            false => [self.across + v, u, z],
        }
    }

    pub fn along(&self) -> P3 {
        match self.along_x {
            true => [1.0, 0.0, 0.0],
            false => [0.0, 1.0, 0.0],
        }
    }

    pub fn beside(&self) -> P3 {
        match self.along_x {
            true => [0.0, 1.0, 0.0],
            false => [1.0, 0.0, 0.0],
        }
    }
}

/// A line of beams of a house.
pub struct Course<'c, 'a> {
    pub ids: Vec<&'a str>,
    /// Lines that are built alike have the same.
    pub mark: (bool, u32),
    pub frame: Frame,
    /// The height of its top, mm.
    pub top: f64,
    /// The middles of its supports along it.
    pub axes: Vec<f64>,
    pub line: &'c Line<'a>,
    pub tied: &'c Tied,
    pub ready: Vec<Ready<'a>>,
    /// How far under its top the bars of the lower nets of the slabs begin that cross it.
    pub net: f64,
    /// Beyond its first and its last support a higher beam goes on in its line, so far down under
    /// the top of these, deeper than their top bars: under a terrace on a roof, where the floor
    /// steps down (PR 5.7).
    pub behind: [Option<f64>; 2],
}

/// An end of a bar.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tip {
    /// Where along the line it ends, or turns down.
    u: f64,
    /// How far down it goes from there at the least and at the most.
    down: Option<[f64; 2]>,
    /// How much earlier a straight one may end.
    room: f64,
}

impl Tip {
    fn straight(u: f64, room: f64) -> Tip {
        Tip {
            u,
            down: None,
            room,
        }
    }

    fn room(&self) -> f64 {
        self.down.map_or(self.room, |d| d[1] - d[0])
    }
}

/// The bars of a line that are alike.
#[derive(Clone)]
struct Strand {
    role: Role,
    part: String,
    d: i64,
    z: f64,
    /// How far beside the axis each of them lies.
    v: Vec<f64>,
    tips: [Tip; 2],
    /// The bodies that keep their place.
    bodies: Vec<u32>,
    /// Of bars in one row with those in the corners: whether of the top, and of what face; and how
    /// far beside the corners the bars lie there on the two sides.
    face: Option<(bool, Face)>,
    lanes: [f64; 2],
}

impl Strand {
    /// The middle of one of its bars from one place to another, going down so far at its ends.
    fn between(&self, f: &Frame, v: f64, u: [f64; 2], down: [f64; 2]) -> Vec<P3> {
        let mut out = vec![f.at(u[0], v, self.z), f.at(u[1], v, self.z)];
        if down[0] > 0.0 {
            out.insert(0, f.at(u[0], v, self.z - down[0]));
        }
        if down[1] > 0.0 {
            out.push(f.at(u[1], v, self.z - down[1]));
        }
        out
    }

    /// Whether these are the bars in the corners of the stirrups.
    fn corner(&self) -> bool {
        matches!(self.role, Role::Top | Role::Bottom)
    }

    /// From where to where one of them goes when it is as short as it may be.
    fn shortest(&self) -> [f64; 2] {
        let of = |t: &Tip| t.down.map_or(t.room, |_| 0.0);
        let [a, b] = &self.tips;
        [a.u + of(a), b.u - of(b)]
    }

    /// How far it goes down at its ends, as short as it may be.
    fn least(&self) -> [f64; 2] {
        self.tips.map(|t| t.down.map_or(0.0, |d| d[0]))
    }

    /// One of its bars as a body, as long as it may be.
    fn body(&self, yard: &Yard, judge: &Judge, f: &Frame, v: f64) -> Body {
        let r = judge.radius(self.d as f64);
        yard.body(self.d, false, &self.longest(f, v), r)
    }

    /// Bars of it: the first one as short as it may be, how much longer its ends may be, and
    /// where the others are along the way `beside`.
    fn lay(
        &self,
        judge: &Judge,
        line: Vec<P3>,
        room: [f64; 2],
        beside: P3,
        places: Vec<f64>,
    ) -> Lay {
        let sum = room[0] + room[1];
        Lay {
            part: self.part.clone(),
            role: self.role,
            d: self.d,
            ties: false,
            line,
            r: judge.radius(self.d as f64),
            room: sum,
            start: if sum > 0.0 { room[0] / sum } else { 0.5 },
            along: beside,
            places,
        }
    }

    /// As long as it may be.
    fn longest(&self, f: &Frame, v: f64) -> Vec<P3> {
        let down = self.tips.map(|t| t.down.map_or(0.0, |d| d[1]));
        self.between(f, v, self.tips.map(|t| t.u), down)
    }

    /// The half of it at an end, which is `by` farther in than it was drawn and goes `down` there.
    fn half(&self, f: &Frame, v: f64, end: usize, by: f64, down: f64) -> Vec<P3> {
        let middle = (self.tips[0].u + self.tips[1].u) / 2.0;
        let u = self.tips[end].u;
        match end {
            0 => self.between(f, v, [u + by, middle], [down, 0.0]),
            _ => self.between(f, v, [middle, u - by], [0.0, down]),
        }
    }
}

impl<'a> Course<'_, 'a> {
    /// The free part of the span `i`.
    pub fn free(&self, i: usize) -> [f64; 2] {
        let half = |j: usize| self.line.supports[j].width / 2.0;
        [self.axes[i] + half(i), self.axes[i + 1] - half(i + 1)]
    }

    /// The far face of the first or of the last support.
    fn far(&self, end: usize) -> f64 {
        let last = self.axes.len() - 1;
        let half = |j: usize| self.line.supports[j].width / 2.0;
        match end {
            0 => self.axes[0] - half(0),
            _ => self.axes[last] + half(last),
        }
    }

    /// How far from the axis the middle of a bar beside the stirrups lies.
    fn side(&self, judge: &Judge, d: i64) -> f64 {
        let ribs = practice().spacer_mm.ribs;
        self.line.spans[0].b / 2.0 - self.line.beside - judge.tie.d - ribs * d as f64 / 2.0
    }

    /// The height of the middle of the bars of a row of a face, level with those in its corners.
    fn height(&self, judge: &Judge, top: bool, second: bool, d: i64) -> f64 {
        let l = self.line;
        let half = practice().spacer_mm.ribs * d as f64 / 2.0;
        let corner = if top { self.tied.top } else { self.tied.bottom };
        let sits = judge.tie.sits(judge.norms.details(), corner);
        let row = if second { l.row } else { 0.0 };
        let deep = judge.tie.d + sits + row + half;
        match top {
            true => self.top - l.over - deep,
            false => self.top - l.spans[0].h + l.under + deep,
        }
    }

    /// The rows of bars between those in the corners: how high each is, and their places.
    fn rows(&self, yard: &Yard, judge: &Judge, f: Face, top: bool) -> Vec<(f64, Vec<f64>)> {
        let places = judge.places(self.line, self.line.spans[0].b, f, top);
        let at = |second: bool| self.height(judge, top, second, f.more.d);
        let [first, mut second] = places.unwrap_or_default();
        if yard.order > 0 {
            // In a low beam of thick stirrups their ends have no way past a second row beside
            // their legs.
            let passes = |v: f64| self.passes(yard, (v, at(true)), f.more.d, top);
            second = judge.nearer(f, top, &second, passes).unwrap_or(second);
        }
        let rows = [(at(false), first), (at(true), second)].into_iter();
        rows.filter(|r| !r.1.is_empty()).collect()
    }

    /// Whether the ends of the stirrups that come from the corners of a face pass a bar at `v`,
    /// `z` high.
    fn passes(&self, yard: &Yard, (v, z): (f64, f64), d: i64, top: bool) -> bool {
        let (l, tie) = (self.line, yard.tie.d);
        let s = &l.spans[0];
        let corner = yard.corner(self.tied.top.max(self.tied.bottom));
        let axis = Axis {
            along_x: self.frame.along_x,
            at: self.frame.across,
            from: self.axes[0],
            to: self.axes[self.axes.len() - 1],
        };
        let of = [tie, corner, yard.hook()[1]];
        let rib = Rib::new(axis, ([s.b, s.h], self.top), l, of);
        // Those of the bottom come up as those of the top come down.
        let low = self.top - s.h + l.under + tie / 2.0;
        let z = if top { z } else { rib.ties - (z - low) };
        rib.passes(v, z, practice().spacer_mm.ribs * d as f64)
    }

    /// Where a top bar `z` high turns down in the last support, and how far down it goes there.
    /// Where a higher beam goes on behind that support it goes straight into the body of it, as far
    /// past the face of the support as it is held by: down, it would meet the lower bars of that
    /// beam. One of a second row may lie under all of that beam, and then it turns down.
    fn down(&self, judge: &Judge, end: usize, (d, z): (i64, f64)) -> Tip {
        let own = &practice().bars;
        let l = self.line;
        let (j, i) = match end {
            0 => (0, 0),
            _ => (l.supports.len() - 1, l.spans.len() - 1),
        };
        let (support, s) = (&l.supports[j], &l.spans[i]);
        let d = d as f64;
        let sign = if end == 0 { 1.0 } else { -1.0 };
        let under = self.top - z + d + l.under;
        if self.behind[end].is_some_and(|deep| under <= deep) {
            let long = (judge.whole_length(d, s.concrete) / 10.0).ceil() * 10.0;
            return Tip::straight(self.far(end) + sign * (support.width - long), 0.0);
        }
        // From the face of the support; a line with nothing under its end turns its bars down
        // before that.
        let ahead = match support.width > 0.0 {
            true => judge.ahead(l, support, d).unwrap_or(support.width / 2.0),
            false => -(l.beside + judge.tie.d + practice().spacer_mm.ribs * d / 2.0),
        };
        let least = (own.leg_bars * d).max(own.leg_mm);
        let needs = judge.whole_length(d, s.concrete) - ahead + judge.bent(d);
        let most = judge.down_at(l, support, s.h, d).max(least);
        Tip {
            u: self.far(end) + sign * (support.width - ahead),
            down: Some([needs.clamp(least, most), most]),
            room: 0.0,
        }
    }

    /// All the bars along the line.
    fn strands(&self, yard: &Yard, judge: &Judge) -> Vec<Strand> {
        /// A bar in a support may be shorter by this, mm, while enough of it is in there.
        const ROOM: f64 = 60.0;
        // Between the ends of two bars that meet: no less than they are thick.
        let gap =
            |d: i64| (practice().bars.over_mm / 2.0).max(practice().spacer_mm.ribs * d as f64);
        let (l, t) = (self.line, self.tied);
        let last = l.supports.len() - 1;
        let held = |d: i64| (15.0 * d as f64).max(200.0);
        let strand =
            |role: Role, i: usize, d: i64, (z, v): (f64, Vec<f64>), tips: [Tip; 2]| Strand {
                role,
                part: self.ids[i].to_string(),
                d,
                z,
                v,
                tips,
                bodies: Vec::new(),
                face: None,
                lanes: [0.0; 2],
            };
        // Along the bottom, straight to the far sides of the last supports: in the ground with more
        // concrete over their ends than over the stirrups.
        let over = match self.mark.0 {
            true => l.beside.max(judge.norms.details().cover.ground),
            false => l.beside,
        };
        // No less over the end of a bar than it is thick.
        let end_over = |d: i64| l.beside.max(d as f64);
        let bottom = [0usize, 1].map(|end| {
            let sign = if end == 0 { 1.0 } else { -1.0 };
            let over = over.max(end_over(t.bottom));
            let has = l.supports[end * last].width - over;
            let room = (has - held(t.bottom)).clamp(0.0, ROOM);
            Tip::straight(self.far(end) + sign * over, room)
        });
        let row = |top: bool, d: i64| {
            let v = self.side(judge, d) - yard.sits(d);
            (self.height(judge, top, false, d), vec![-v, v])
        };
        let mut out = vec![
            strand(Role::Bottom, 0, t.bottom, row(false, t.bottom), bottom),
            strand(
                Role::Top,
                0,
                t.top,
                row(true, t.top),
                [0, 1].map(|end| {
                    self.down(judge, end, (t.top, self.height(judge, true, false, t.top)))
                }),
            ),
        ];
        // Over the supports, the same way past both faces; but not past the middle of a short span,
        // where those over its other support begin.
        let beside = |j: usize, end: usize| match end {
            0 => j.checked_sub(1),
            _ => Some(j + 1).filter(|n| *n <= last),
        };
        let far = |j: usize, end: usize| {
            let next = beside(j, end).filter(|n| t.over[*n].row.n > 0);
            let half = next.map_or(f64::INFINITY, |n| {
                let [a, b] = self.free(n.min(j));
                (b - a) / 2.0
            });
            l.supports[j].width / 2.0 + t.over[j].reach.min(half)
        };
        for (j, e) in t.over.iter().enumerate().filter(|(_, e)| e.row.n > 0) {
            let first = self.height(judge, true, false, e.row.d);
            let tips = [0usize, 1].map(|end| {
                let sign = if end == 0 { -1.0 } else { 1.0 };
                if j == end * last {
                    return self.down(judge, end, (e.row.d, first));
                }
                // A little farther, when those over the next support leave room; a little less far,
                // where they meet these.
                let next = if end == 0 { j - 1 } else { j + 1 };
                let other = if t.over[next].row.n > 0 {
                    far(next, 1 - end)
                } else {
                    0.0
                };
                let between = (self.axes[next] - self.axes[j]).abs() - far(j, end) - other;
                let gap = gap(e.row.d.max(t.over[next].row.d));
                let room = ((between - gap) / 2.0).clamp(-gap / 2.0, ROOM);
                let u = self.axes[j] + sign * (far(j, end) + room);
                Tip::straight(u, room.max(0.0))
            });
            for r in self.rows(yard, judge, t.top_at(j), true) {
                // Those of a second row turn down before those over them in the corners.
                let before = practice().spacer_mm.ribs * (t.top + e.row.d) as f64 / 2.0 + 2.0;
                let deeper = first - r.0;
                let mut tips = tips;
                for (end, inward) in [(0, 1.0), (1, -1.0)] {
                    let tip = &mut tips[end];
                    if j == end * last && deeper > 1.0 {
                        *tip = self.down(judge, end, (e.row.d, r.0));
                    }
                    if let Some([least, most]) = tip.down.filter(|_| deeper > 1.0) {
                        let most = most - deeper;
                        tip.u += inward * before;
                        tip.down = Some([least.min(most), most]);
                    }
                }
                let mut s = strand(Role::OverSupport, j.min(last - 1), e.row.d, r, tips);
                s.face = (deeper <= 1.0).then(|| (true, t.top_at(j)));
                out.push(s);
            }
        }
        // Along the spans and into the supports; where those of two spans meet, end to end.
        for (i, e) in t.under.iter().enumerate().filter(|(_, e)| e.row.n > 0) {
            let free = self.free(i);
            let tips = [0usize, 1].map(|end| {
                let sign = if end == 0 { -1.0 } else { 1.0 };
                let j = i + end;
                let next = if end == 0 {
                    i.checked_sub(1)
                } else {
                    Some(i + 1)
                };
                let meets = next.and_then(|n| t.under.get(n));
                let meets = meets.is_some_and(|o| o.row.n > 0);
                let (wide, past) = (l.supports[j].width, held(e.row.d));
                let gap = gap(e.row.d);
                if meets && wide / 2.0 < past + gap {
                    return Tip::straight(self.axes[j] - sign * gap, 0.0);
                }
                let far = match meets {
                    true => (self.axes[j] - free[end]).abs() - gap,
                    false => wide - end_over(e.row.d),
                };
                let has = (past + ROOM).min(far).max(0.0);
                Tip::straight(free[end] + sign * has, (has - past).max(0.0))
            });
            let first = self.height(judge, false, false, e.row.d);
            for r in self.rows(yard, judge, t.bottom_of(i), false) {
                let first = (r.0 - first).abs() <= 1.0;
                let mut s = strand(Role::InSpan, i, e.row.d, r, tips);
                s.face = first.then(|| (false, t.bottom_of(i)));
                out.push(s);
            }
        }
        out
    }
}

/// Lays the bars of all the lines, those along X first.
pub fn lay(yard: &mut Yard, judge: &Judge, courses: &[Course]) {
    let mut all: Vec<Vec<Strand>> = courses.iter().map(|c| c.strands(yard, judge)).collect();
    // First the straight parts of all of them: they lie where they were reckoned with.
    for (c, strands) in courses.iter().zip(&mut all) {
        for s in strands {
            for v in &s.v {
                let line = s.between(&c.frame, *v, s.tips.map(|t| t.u), [0.0; 2]);
                let body = yard.body(s.d, false, &line, 0.0);
                s.bodies.push(yard.space.put(body));
            }
        }
    }
    // The pieces of a long bar will lie beside each other: the ends of the others keep off both
    // places.
    let mut kept: Vec<u32> = Vec::new();
    for (c, strands) in courses.iter().zip(&all) {
        for s in strands.iter().filter(|s| s.corner() && c.lapped(judge, s)) {
            for v in &s.v {
                let aside = v - v.signum() * practice().spacer_mm.ribs * s.d as f64;
                let line = s.between(&c.frame, aside, s.tips.map(|t| t.u), [0.0; 2]);
                let body = yard.body(s.d, false, &line, 0.0);
                kept.push(yard.space.put(body));
            }
        }
    }
    // Then their ends, in lines built alike the same way.
    let own = &practice().bars;
    let mut done: Vec<(bool, u32)> = Vec::new();
    for c in courses {
        if done.contains(&c.mark) {
            continue;
        }
        done.push(c.mark);
        let alike: Vec<usize> = (0..courses.len())
            .filter(|i| courses[*i].mark == c.mark)
            .collect();
        for n in 0..all[alike[0]].len() {
            // For each end how far in it comes and how far down it goes there.
            let shifts = [0usize, 1].map(|end| {
                let tip = all[alike[0]][n].tips[end];
                // How much room it has there beside all but some.
                let clear = |by: f64, down: f64, but: &[u32]| {
                    let of = |i: &usize| {
                        let strand = &all[*i][n];
                        let r = judge.radius(strand.d as f64);
                        let but = [&strand.bodies, but].concat();
                        let of = |v: &f64| {
                            let half = strand.half(&courses[*i].frame, *v, end, by, down);
                            yard.space
                                .clear(&yard.body(strand.d, false, &half, r), &but)
                        };
                        strand.v.iter().map(of).fold(f64::INFINITY, f64::min)
                    };
                    alike.iter().map(of).fold(f64::INFINITY, f64::min)
                };
                let (most, down) = match tip.down {
                    Some(d) => (80.0, d),
                    None => (tip.room, [0.0; 2]),
                };
                let steps = |to: f64, by: f64| {
                    (0..)
                        .map(move |i| by * f64::from(i))
                        .take_while(move |v| *v <= to)
                };
                // Not farther down than there is room, and no less than a bend needs; where there
                // is no such place, a thickness less than that.
                let d = all[alike[0]][n].d as f64;
                let least = (own.leg_bars * d).max(own.leg_mm);
                let down_to = |least: f64| {
                    let shorter = steps((down[1] - least).max(0.0), 10.0);
                    shorter.flat_map(|less| steps(most, 5.0).map(move |by| (by, down[1] - less)))
                };
                // Where the studs of the roof leave it none, it is they that have to move; and
                // where there is none at all, the place with the least in the way.
                let look = |but: &[u32]| {
                    let mut best = ((0.0, down[1]), f64::NEG_INFINITY);
                    for (by, down) in down_to(least).chain(down_to(least - d)) {
                        let room = clear(by, down, but).min(-TOUCH);
                        if room > best.1 + 1e-9 {
                            best = ((by, down), room);
                        }
                        if room == -TOUCH {
                            break;
                        }
                    }
                    best
                };
                match look(&[]) {
                    (at, room) if room == -TOUCH => at,
                    _ => look(&yard.cast).0,
                }
            });
            for i in &alike {
                let f = courses[*i].frame;
                let strand = &mut all[*i][n];
                for (end, (by, most)) in shifts.iter().enumerate() {
                    let tip = &mut strand.tips[end];
                    tip.u += if end == 0 { *by } else { -by };
                    tip.room = (tip.room - by).max(0.0);
                    tip.down = tip.down.map(|d| [d[0].min(*most), *most]);
                }
                strand.bodies.iter().for_each(|b| yard.space.take(*b));
                let bodies = strand.v.iter().map(|v| {
                    let body = strand.body(yard, judge, &f, *v);
                    yard.space.put(body)
                });
                strand.bodies = bodies.collect();
            }
        }
    }
    kept.into_iter().for_each(|b| yard.space.take(b));
    for (c, strands) in courses.iter().zip(&mut all) {
        // Those of the top first: the ends of the stirrups had better come there.
        let mut order: Vec<usize> = (0..strands.len()).collect();
        order.sort_by_key(|n| strands[*n].role != Role::Top);
        let mut alone = Vec::new();
        for n in order {
            c.settle(yard, judge, strands, n, &mut alone);
        }
    }
}

/// How much of a line is in none of these parts of it.
fn bare(line: [f64; 2], parts: &[[f64; 2]]) -> f64 {
    let mut parts = parts.to_vec();
    parts.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (mut at, mut out) = (line[0], 0.0);
    for [a, b] in parts {
        out += (a.min(line[1]) - at).max(0.0);
        at = at.max(b);
    }
    out + (line[1] - at).max(0.0)
}

/// Puts the stirrups round the bars of the lines.
pub fn tie(yard: &mut Yard, judge: &Judge, courses: &[Course]) {
    for c in courses {
        for i in 0..c.ids.len() {
            c.stirrups(yard, judge, i);
        }
    }
}

/// Where a piece of a long bar lies that is not in its corner: beside the one there, under it, or
/// on the way from the corner to the middle of the beam, where the ends of a stirrup go round both.
#[derive(Clone, Copy, PartialEq)]
enum Off {
    Beside,
    Across,
    Under,
}

/// A row of bars that makes way for those ends: which one, how far from each side it keeps, and
/// where across the beam its bars lie then.
type Moved = (usize, [f64; 2], Vec<f64>);

/// How the pieces of a long bar lie beside each other: every second of them, or every first, out
/// of the corner, and each of its ends so much shorter.
#[derive(Clone, Copy)]
struct Lane {
    which: usize,
    off: Off,
    short: [f64; 2],
}

impl Lane {
    fn of(which: usize, off: Off) -> Lane {
        Lane {
            which,
            off,
            short: [0.0; 2],
        }
    }

    /// How much nearer to the middle of the beam a piece `i` lies than its corner, and how much
    /// deeper, when a bar takes so much.
    fn aside(&self, i: usize, thick: f64) -> [f64; 2] {
        let half = thick / core::f64::consts::SQRT_2;
        match self.off {
            _ if i % 2 != self.which => [0.0; 2],
            Off::Beside => [thick, 0.0],
            Off::Across => [half, half],
            Off::Under => [0.0, thick],
        }
    }
}

/// Bars beside which a lap may come: how high they are, where, and how thick.
struct Between {
    z: f64,
    v: Vec<f64>,
    u: [f64; 2],
    d: f64,
}

impl Between {
    fn of(s: &Strand) -> Between {
        let corner = s.corner();
        Between {
            z: s.z,
            v: if corner { Vec::new() } else { s.v.clone() },
            u: s.tips.map(|t| t.u),
            d: s.d as f64,
        }
    }
}

impl Course<'_, '_> {
    /// Whether no bar of the shops is long enough for one of a strand.
    fn lapped(&self, judge: &Judge, s: &Strand) -> bool {
        let whole = s.between(&self.frame, s.v[0], s.shortest(), s.least());
        let stock = judge.shop.stock[judge.shop.stock.len() - 1] as f64;
        length(&whole, judge.radius(s.d as f64)) > stock
    }

    /// The bars of the strand `n` as they are cut: whole, or of pieces when no bar of the shops is
    /// long enough. `alone` are the parts of the line where a corner of its stirrups has one bar
    /// that sits in it: there their ends may go round it.
    fn settle(
        &self,
        yard: &mut Yard,
        judge: &Judge,
        strands: &mut [Strand],
        n: usize,
        alone: &mut Vec<[f64; 2]>,
    ) {
        let s = &mut strands[n];
        // Both ends alike, so that it cannot be laid the wrong way round.
        if let [Some(a), Some(b)] = s.tips.map(|t| t.down) {
            let (least, most) = (a[0].max(b[0]), a[1].min(b[1]));
            if least <= most {
                s.tips.iter_mut().for_each(|t| t.down = Some([least, most]));
            }
        }
        // As short as it may be.
        let whole = s.between(&self.frame, s.v[0], s.shortest(), s.least());
        let long = length(&whole, judge.radius(s.d as f64));
        let stock = judge.shop.stock[judge.shop.stock.len() - 1] as f64;
        if long > stock {
            self.lap(yard, judge, strands, n, alone);
            return;
        }
        // No longer than the longest bar there is.
        let room = s.tips.map(|t| t.room());
        let part = ((stock - long) / (room[0] + room[1]).max(1.0)).min(1.0);
        let places = s.v.iter().map(|v| v - s.v[0]).collect();
        let room = room.map(|k| k * part);
        let bar = s.lay(judge, whole, room, self.frame.beside(), places);
        yard.lays.push(bar);
        if s.corner() {
            alone.push(s.shortest());
        }
    }

    /// The bars of a strand that no bar of the shops is long enough for, of pieces.
    fn lap(
        &self,
        yard: &mut Yard,
        judge: &Judge,
        strands: &mut [Strand],
        at: usize,
        alone: &mut Vec<[f64; 2]>,
    ) {
        let s = strands[at].clone();
        let (f, r) = (self.frame, judge.radius(s.d as f64));
        let (top, least, [from, to]) = (s.role == Role::Top, s.least(), s.shortest());
        // How much longer an end is than the way along the line to it.
        let extra = [0usize, 1].map(|k| match s.tips[k].down {
            Some(_) => least[k] - judge.bent(s.d as f64),
            None => 0.0,
        });
        let beside: Vec<Between> = strands.iter().map(Between::of).collect();
        let cut = self.pieces(judge, &s, &beside, [from, to], extra);
        s.bodies.iter().for_each(|b| yard.space.take(*b));
        // The pieces of the bar `n` as short as they may be, and how much longer their ends may be.
        let thick = practice().spacer_mm.ribs * s.d as f64;
        let pieces = |n: usize, w: Lane| -> Vec<(Vec<P3>, [f64; 2])> {
            let v = s.v[n];
            let of = |i: usize| {
                let (mut u, tips) = cut.piece(i, [from, to], n % 2 == 1);
                let [by, down] = w.aside(i, thick);
                let side = -v.signum() * by;
                let z = if top { -down } else { down };
                let own = |all: [f64; 2]| [0, 1].map(|k| if tips[k] { all[k] } else { 0.0 });
                let (mut down, mut room) = (own(least), own(s.tips.map(|t| t.room())));
                for k in (0..2).filter(|k| tips[*k]) {
                    match s.tips[k].down {
                        Some(_) => {
                            u[k] += [w.short[k], -w.short[k]][k];
                            // The bars of the beam were chosen for an end that goes less far down
                            // where a piece may have to lie under another.
                            let deeper = -z.min(0.0);
                            if self.line.lap.is_some() {
                                down[k] -= (deeper - room[k]).max(0.0);
                            }
                            room[k] = (room[k] - deeper).max(0.0);
                        }
                        None => room[k] = (room[k] - w.short[k]).max(0.0),
                    }
                }
                let line = s.between(&f, v + side, u, down);
                let line = line.iter().map(|p| plus(*p, [0.0, 0.0, z])).collect();
                (line, room)
            };
            (0..cut.count()).map(of).collect()
        };
        // From where to where its pieces go, and how far those out of the corner lie from it.
        let parts = |n: usize| -> Vec<[f64; 2]> {
            let of = |i: usize| cut.piece(i, [from, to], n % 2 == 1).0;
            (0..cut.count()).map(of).collect()
        };
        let leaves = |n: usize, w: &Lane| -> Vec<([f64; 2], f64)> {
            let all = parts(n).into_iter().enumerate();
            let all = all.map(|(i, part)| (part, w.aside(i, thick)[0]));
            all.filter(|(_, by)| *by > 0.0).collect()
        };
        // Where the ends of a stirrup may go round this corner: round the pieces in it without
        // what they share with the others, there they are alone, or everywhere.
        let sits = |n: usize, w: &Lane| -> Vec<[f64; 2]> {
            if w.off == Off::Across {
                return vec![[from, to]];
            }
            let all = parts(n);
            let of = |i: usize| {
                let others = all.iter().enumerate().filter(|(j, _)| *j != i);
                others.fold(all[i], |[a, b], (_, [c, d])| {
                    let a = if *c <= a { a.max(*d) } else { a };
                    let b = if *d >= b { b.min(*c) } else { b };
                    [a, b]
                })
            };
            (0..all.len())
                .filter(|i| i % 2 != w.which)
                .map(of)
                .collect()
        };
        // The bars between those in the corners make room for a piece beside its corner.
        let rows: Vec<usize> = (0..strands.len())
            .filter(|k| strands[*k].face.is_some_and(|q| q.0 == top))
            .collect();
        let mut aside: [Vec<([f64; 2], f64)>; 2] = Default::default();
        let mut bodies = Vec::new();
        for n in 0..s.v.len() {
            // There is to be a corner with a bar in it alone all along the line, and the less of
            // the bar leaves the corner the better.
            let without = |w: &Lane| -> f64 {
                bare([from, to], &[alone.as_slice(), &sits(n, w)].concat()).round()
            };
            let price = |which: usize| -> [f64; 2] {
                let w = Lane::of(which, Off::Beside);
                let all = pieces(n, w);
                let of = all.iter().enumerate().filter(|(i, _)| i % 2 == which);
                [without(&w), of.map(|(_, p)| length(&p.0, r)).sum()]
            };
            let less = usize::from(price(1) <= price(0));
            let ways = [Off::Beside, Off::Across, Off::Under];
            let ways = ways.map(|off| [less, 1 - less].map(|which| Lane::of(which, off)));
            let mut ways = ways.concat();
            if n + 1 == s.v.len() {
                // The last corner has to give what the others do not.
                ways.sort_by_key(|w| without(w) > 0.0);
            }
            // As long as they may get.
            let drawn = |w: &Lane| -> Vec<Body> {
                let of = |(line, room): (Vec<P3>, [f64; 2])| {
                    let sum = room[0] + room[1];
                    let line = longer(&line, sum, room[0] / sum.max(1e-9));
                    yard.body(s.d, false, &line, r)
                };
                pieces(n, *w).into_iter().map(of).collect()
            };
            // The places of the bars of the rows beside it, when they have to move.
            let moved = |w: &Lane| -> Option<Vec<Moved>> {
                let mut aside = aside.clone();
                aside[n].extend(leaves(n, w));
                let mut out = Vec::new();
                for k in &rows {
                    let o = &strands[*k];
                    let here = |p: &[f64; 2]| p[0] < o.tips[1].u && o.tips[0].u < p[1];
                    let lanes = [0, 1].map(|n| {
                        let of = aside[n].iter().filter(|(part, _)| here(part));
                        of.fold(0.0, |a: f64, (_, by)| a.max(*by))
                    });
                    if lanes == o.lanes {
                        continue;
                    }
                    let (_, face) = o.face?;
                    let of = (self.line.spans[0].b, face, top);
                    let v = judge.first_row(self.line, of, o.v.len() as u32, lanes)?;
                    let but = [o.bodies.as_slice(), &bodies].concat();
                    let all: Vec<Body> = v.iter().map(|v| o.body(yard, judge, &f, *v)).collect();
                    let good = all.iter().all(|b| yard.free(b, &but));
                    if !good || !yard.roomy(&all, [0.0; 3], top, &but) {
                        return None;
                    }
                    out.push((*k, lanes, v));
                }
                Some(out)
            };
            let free = |w: &Lane, but: &[u32]| drawn(w).iter().all(|b| yard.free(b, but));
            // The lower net of a thin slab goes over the bars of the beam: they come no lower.
            let high = |w: &Lane| {
                let low = s.z - w.aside(w.which, thick)[1] - thick / 2.0;
                !top || low + TOUCH >= self.top - self.net
            };
            // As they are, or with an end that is a little shorter.
            let all = ways.iter().copied().flat_map(|w| {
                let by = (0..9).map(|i| 10.0 * f64::from(i));
                let short = by.flat_map(|by| [[by, 0.0], [0.0, by], [by, by]]);
                short.map(move |short| Lane { short, ..w })
            });
            let all: Vec<Lane> = all.collect();
            let mut but = bodies.clone();
            but.extend(rows.iter().flat_map(|k| &strands[*k].bodies));
            let best = all.iter().find_map(|w| {
                let good = high(w) && free(w, &but);
                let good = good && yard.roomy(&drawn(w), [0.0; 3], top, &but);
                good.then(|| Some((*w, moved(w)?))).flatten()
            });
            let tight = best.is_none();
            let (way, moved) = best.unwrap_or_else(|| {
                let free = all.iter().find(|w| free(w, &bodies));
                (*free.unwrap_or(&ways[0]), Vec::new())
            });
            let laid: Vec<Body> = drawn(&way);
            bodies.extend(laid.into_iter().map(|b| yard.space.put(b)));
            for (line, room) in pieces(n, way) {
                yard.lays
                    .push(s.lay(judge, line, room, f.beside(), vec![0.0]));
            }
            if s.corner() {
                alone.extend(sits(n, &way));
            }
            aside[n].extend(leaves(n, &way));
            for (k, lanes, v) in moved {
                let o = &mut strands[k];
                (o.lanes, o.v) = (lanes, v);
                o.bodies.iter().for_each(|b| yard.space.take(*b));
                let all: Vec<Body> = o.v.iter().map(|v| o.body(yard, judge, &f, *v)).collect();
                o.bodies = all.into_iter().map(|b| yard.space.put(b)).collect();
            }
            yard.laps += cut.ends.len() as u64;
            yard.tight += usize::from(tight);
        }
        strands[at].bodies = bodies;
    }

    /// Where the bars of a pair are lapped: where they are needed the least and there is room
    /// beside them.
    fn pieces(
        &self,
        judge: &Judge,
        s: &Strand,
        beside: &[Between],
        [from, to]: [f64; 2],
        extra: [f64; 2],
    ) -> Pieces {
        let own = &practice().bars;
        let rules = judge.norms.details();
        let (top, d) = (s.role == Role::Top, s.d as f64);
        let whole = judge.whole_length(d, self.line.spans[0].concrete);
        let lap = rules.lapped(d, whole, false) / own.round_mm;
        let lap = lap.ceil() * own.round_mm;
        // How much of the bars is needed along the line.
        let needed: Vec<Vec<[f64; 2]>> = self
            .ready
            .iter()
            .map(|r| judge.needed(self.line, r, s.d, top))
            .collect();
        let ribs = practice().spacer_mm.ribs;
        let clear = (2.0 * d).max(own.over_mm);
        let v = s.v[1] - ribs * d;
        // What is wrong with a lap from `a` to `b`.
        let wrong = |a: f64, b: f64| -> f64 {
            let span = (0..self.ids.len()).find(|i| {
                let f = self.free(*i);
                f[0] + own.first_mm <= a && b <= f[1] - own.first_mm
            });
            let Some(i) = span else {
                return NEVER;
            };
            let start = self.free(i)[0];
            let near = needed[i].iter().filter(|q| {
                let u = start + q[0];
                (a - lap / 2.0..=b + lap / 2.0).contains(&u)
            });
            let needs = near.fold(0.0f64, |m, q| m.max(q[1]));
            let tight = beside.iter().any(|o| {
                let here = (o.z - s.z).abs() < d && o.u[0] < b && a < o.u[1];
                let room = |w: &f64| v - w.abs() - ribs * (d + o.d) / 2.0;
                here && o.v.iter().any(|w| room(w) < clear)
            });
            let over = if needs > own.needed {
                NEVER / 2.0 * needs
            } else {
                0.0
            };
            needs + over + if tight { NEVER / 5.0 } else { 0.0 }
        };
        TooLong {
            d: s.d,
            from,
            to,
            extra,
            lap,
            place: rules.lap.zone * lap,
            stock: &judge.shop.stock,
        }
        .pieces(wrong)
    }

    /// The stirrups of the span `i`, past the bars of the beams that lie on it.
    fn stirrups(&self, yard: &mut Yard, judge: &Judge, i: usize) {
        /// Two stirrups are no nearer to each other, mm.
        const APART: f64 = 35.0;
        let rules = &practice().bars;
        let (l, t, s) = (self.line, &self.tied.ties[i], &self.line.spans[i]);
        let (f, tie) = (self.frame, judge.tie.d);
        let [a, b] = self.free(i);
        let first = rules.first_mm;
        let mut at = stations(a, b, first, [t.dense as f64, t.zone, t.step as f64]);
        for h in &s.hung {
            // Half of them to each side of the beam that lies here, the nearest places first.
            let mut left = judge.hung(h);
            let middle = self.axes[i] + h.at;
            for n in 0..40u32 {
                let far = h.width / 2.0 + first + first / 2.0 * f64::from(n / 2);
                let u = middle + if n % 2 == 0 { -far } else { far };
                let fits = a + first / 2.0 <= u && u <= b - first / 2.0;
                if left > 0 && fits && at.iter().all(|o| (o - u).abs() >= APART) {
                    at.push(u);
                    left -= 1;
                }
            }
        }
        at.sort_by(f64::total_cmp);
        let (low, high) = (
            self.top - s.h + l.under + tie / 2.0,
            self.top - l.over - tie / 2.0,
        );
        let half = [s.b / 2.0 - l.beside - tie / 2.0, (high - low) / 2.0];
        // Of the middles of the stirrups of a place and half of their widths.
        let rings: Vec<[f64; 2]> = match s.b < judge.norms.details().frame.four_legs_mm {
            true => vec![[0.0, half[0]]],
            false => {
                // Each of the two holds the bars of one side and goes past those in the middle.
                let inner = half[0] / 3.0;
                let one = [(half[0] - inner) / 2.0, (half[0] + inner) / 2.0];
                vec![[-one[0], one[1]], [one[0], one[1]]]
            }
        };
        let middle = (low + high) / 2.0;
        let up = [0.0, 0.0, 1.0];
        let (side, back, under) = (f.beside(), times(f.beside(), -1.0), times(up, -1.0));
        for (k, [v, wide]) in rings.iter().enumerate() {
            let at: Vec<f64> = at.iter().map(|u| u + tie * k as f64).collect();
            // Their ends at the top, to one side and to the other in turn; where the bars at the
            // top are lapped, at the bottom.
            let ways = vec![[side, up], [back, up], [side, under], [back, under]];
            let stirrups = Stirrups {
                part: self.ids[i],
                role: Role::Tie,
                along: f.along(),
                far: 3.0 * rules.aside_mm,
                gap: t.dense as f64,
                r: yard.corner(self.tied.top.max(self.tied.bottom)),
                ways,
                turns: 2,
                back: true,
            };
            let r = stirrups.r;
            yard.stirrups(&stirrups, &at, |yard, u, ways, end| {
                yard.ring(f.at(u, *v, middle), [*wide, half[1]], ways, r, end)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::Run;
    use crate::beam::{Extra, Row, Span, Support, Ties};
    use crate::practice::{Shop, TieBar};
    use sikkatu_norms::package;

    /// Supports 300 wide at 0, 1600 and 7600: the bars over the first reach 500 past its face and
    /// those over the second 900 past both. In the short span these end at its middle, for past it
    /// those of the first are, with 60 mm to spare each where there is room; past the other face
    /// they have all of their 900.
    #[test]
    fn bars_over_near_supports_meet_in_the_middle() {
        let norms = package("sp-ru").unwrap();
        let shop = Shop::of(None, norms, "A500", "A500").unwrap();
        let tie = TieBar {
            grade: "A240".into(),
            class: "A240".into(),
            d: 8.0,
            ribbed: false,
            rsw: 170.0,
        };
        let judge = Judge {
            norms,
            rebar: "A500",
            tie: &tie,
            shop: &shop,
        };
        let run = Run {
            id: "bem-1".into(),
            places: Vec::new(),
            free: Vec::new(),
            meets: Vec::new(),
        };
        let span = |length: f64| Span {
            run: &run,
            b: 300.0,
            h: 400.0,
            length,
            concrete: "B25",
            hung: Vec::new(),
            flight: None,
        };
        let support = Support {
            crossed: None,
            thick: 0.0,
            busy: false,
            bare: false,
            under: false,
            deep: f64::INFINITY,
            width: 300.0,
            posts: None,
            studs: Default::default(),
        };
        let line = Line {
            spans: vec![span(1600.0), span(6000.0)],
            supports: vec![support; 3],
            under: 25.0,
            over: 25.0,
            beside: 25.0,
            thickest: f64::INFINITY,
            row: 60.0,
            lap: None,
        };
        let tied = Tied {
            top: 12,
            bottom: 12,
            over: vec![reaching(500.0), reaching(900.0), reaching(900.0)],
            under: vec![Extra::default(); 2],
            ties: vec![
                Ties {
                    dense: 150,
                    step: 150,
                    zone: 0.0,
                    used: 0.5,
                };
                2
            ],
        };
        let course = Course {
            ids: vec!["bem-1", "bem-2"],
            mark: (false, 1),
            frame: Frame {
                along_x: true,
                across: 0.0,
            },
            top: 3200.0,
            axes: vec![0.0, 1600.0, 7600.0],
            line: &line,
            tied: &tied,
            ready: Vec::new(),
            net: 100.0,
            behind: [None; 2],
        };
        let yard = Yard::new(&tie, norms.details(), 0);
        let all = course.strands(&yard, &judge);
        let over = all.iter().filter(|s| s.role == Role::OverSupport);
        let ends: Vec<[f64; 2]> = over.map(|s| s.tips.map(|t| t.u)).collect();
        assert_eq!(ends.len(), 3);
        // The faces of the short span are at 150 and 1450, its middle is at 800. Between two bars
        // of 20 mm there is as much as they are thick with their ribs.
        let gap = practice().spacer_mm.ribs * 20.0;
        assert!((ends[0][1] - (650.0 + 60.0)).abs() < 1.0, "{ends:?}");
        assert!((ends[1][0] - (800.0 - 60.0)).abs() < 1.0, "{ends:?}");
        assert!(ends[1][0] - ends[0][1] >= gap, "{ends:?}");
        // On its other side the same bar has all of its 900.
        assert!(
            (ends[1][1] - (1750.0 + 900.0 + 60.0)).abs() < 1.0,
            "{ends:?}"
        );
        // Where both want more than the half, they leave a gap between them there.
        let tied = Tied {
            over: vec![reaching(1200.0), reaching(1200.0), reaching(900.0)],
            ..tied.clone()
        };
        let course = Course {
            tied: &tied,
            ids: course.ids.clone(),
            axes: course.axes.clone(),
            ready: Vec::new(),
            ..course
        };
        let all = course.strands(&yard, &judge);
        let over = all.iter().filter(|s| s.role == Role::OverSupport);
        let ends: Vec<[f64; 2]> = over.map(|s| s.tips.map(|t| t.u)).collect();
        assert_eq!(
            [ends[0][1], ends[1][0]],
            [800.0 - gap / 2.0, 800.0 + gap / 2.0]
        );
        // The bars along the top turn down in the last supports; where a higher beam goes on behind
        // one they go straight into it, as far past the face of the support as they are held by
        // (PR 5.7).
        let of = |all: &[Strand]| all.iter().find(|s| s.role == Role::Top).unwrap().tips;
        assert!(of(&all).iter().all(|t| t.down.is_some()));
        let course = Course {
            behind: [Some(400.0), None],
            ids: course.ids.clone(),
            axes: course.axes.clone(),
            ready: Vec::new(),
            ..course
        };
        let [on, down] = of(&course.strands(&yard, &judge));
        let held = judge.whole_length(12.0, "B25");
        assert!(on.down.is_none() && down.down.is_some());
        assert!(
            (150.0 - on.u) >= held && 150.0 - on.u < held + 10.0,
            "{on:?} {held}"
        );
        // Bars that lie lower than the underside of that beam have no concrete there: they turn
        // down as if there were none (PR 5.6).
        let course = Course {
            behind: [Some(60.0), None],
            ids: course.ids.clone(),
            axes: course.axes.clone(),
            ready: Vec::new(),
            ..course
        };
        assert!(of(&course.strands(&yard, &judge))[0].down.is_some());
    }

    fn reaching(reach: f64) -> Extra {
        Extra {
            row: Row {
                n: 1,
                d: 20,
                ..Row::default()
            },
            reach,
            price: 0.0,
        }
    }
}
