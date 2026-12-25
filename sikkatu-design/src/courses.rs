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
use crate::practice::practice;
use crate::rod::{length, plus, times, P3};
use crate::space::Body;
use crate::yard::{stations, Lay, Stirrups, Yard};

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
    fn rows(&self, judge: &Judge, f: Face, top: bool) -> Vec<(f64, Vec<f64>)> {
        let places = judge.places(self.line, self.line.spans[0].b, f, top);
        let at = |second: bool| self.height(judge, top, second, f.more.d);
        let rows = [at(false), at(true)].into_iter();
        let rows = rows.zip(places.unwrap_or_default());
        rows.filter(|r| !r.1.is_empty()).collect()
    }

    /// Where a top bar turns down in the last support, and how far down it goes there.
    fn down(&self, judge: &Judge, end: usize, d: i64) -> Tip {
        let own = &practice().bars;
        let l = self.line;
        let (j, i) = match end {
            0 => (0, 0),
            _ => (l.supports.len() - 1, l.spans.len() - 1),
        };
        let (support, s) = (&l.supports[j], &l.spans[i]);
        let d = d as f64;
        // From the face of the support; a line with nothing under its end turns its bars down
        // before that.
        let ahead = match support.width > 0.0 {
            true => judge.ahead(l, support, d).unwrap_or(support.width / 2.0),
            false => -(l.beside + judge.tie.d + practice().spacer_mm.ribs * d / 2.0),
        };
        let least = (own.leg_bars * d).max(own.leg_mm);
        let needs = judge.whole_length(d, s.concrete) - ahead + judge.bent(d);
        let most = judge.down_room(l, s.h, d).max(least);
        let sign = if end == 0 { 1.0 } else { -1.0 };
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
        let gap = practice().bars.over_mm / 2.0;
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
            };
        // Along the bottom, straight to the far sides of the last supports.
        let bottom = [0usize, 1].map(|end| {
            let sign = if end == 0 { 1.0 } else { -1.0 };
            let has = l.supports[end * last].width - l.beside;
            let room = (has - held(t.bottom)).clamp(0.0, ROOM);
            Tip::straight(self.far(end) + sign * l.beside, room)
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
                [0, 1].map(|end| self.down(judge, end, t.top)),
            ),
        ];
        // Over the supports, the same way past both faces.
        let far = |j: usize| l.supports[j].width / 2.0 + t.over[j].reach;
        for (j, e) in t.over.iter().enumerate().filter(|(_, e)| e.row.n > 0) {
            let tips = [0usize, 1].map(|end| {
                let sign = if end == 0 { -1.0 } else { 1.0 };
                if j == end * last {
                    return self.down(judge, end, e.row.d);
                }
                // A little farther, when those over the next support leave room.
                let next = if end == 0 { j - 1 } else { j + 1 };
                let other = if t.over[next].row.n > 0 {
                    far(next)
                } else {
                    0.0
                };
                let between = (self.axes[next] - self.axes[j]).abs() - far(j) - other;
                let room = ((between - gap) / 2.0).clamp(0.0, ROOM);
                Tip::straight(self.axes[j] + sign * (far(j) + room), room)
            });
            for r in self.rows(judge, t.top_at(j), true) {
                out.push(strand(Role::OverSupport, j.min(last - 1), e.row.d, r, tips));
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
                if meets && wide / 2.0 < past + gap {
                    return Tip::straight(self.axes[j] - sign * gap, 0.0);
                }
                let has = (past + ROOM).min(wide - l.beside).max(0.0);
                Tip::straight(free[end] + sign * has, (has - past).max(0.0))
            });
            for r in self.rows(judge, t.bottom_of(i), false) {
                out.push(strand(Role::InSpan, i, e.row.d, r, tips));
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
                let free = |by: f64, down: f64| {
                    alike.iter().all(|i| {
                        let strand = &all[*i][n];
                        let r = judge.radius(strand.d as f64);
                        strand.v.iter().all(|v| {
                            let half = strand.half(&courses[*i].frame, *v, end, by, down);
                            yard.free(&yard.body(strand.d, false, &half, r), &strand.bodies)
                        })
                    })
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
                // Not farther down than there is room, and no less than a bend needs.
                let d = all[alike[0]][n].d as f64;
                let least = (own.leg_bars * d).max(own.leg_mm).min(down[1]);
                let mut tried = steps(down[1] - least, 10.0)
                    .flat_map(|less| steps(most, 5.0).map(move |by| (by, down[1] - less)));
                tried
                    .find(|(by, down)| free(*by, *down))
                    .unwrap_or((0.0, down[1]))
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
                let r = judge.radius(strand.d as f64);
                let bodies = strand.v.iter().map(|v| {
                    let line = strand.longest(&f, *v);
                    let body = yard.body(strand.d, false, &line, r);
                    yard.space.put(body)
                });
                strand.bodies = bodies.collect();
            }
        }
    }
    for (c, strands) in courses.iter().zip(&mut all) {
        for n in 0..strands.len() {
            let beside: Vec<Between> = strands.iter().map(Between::of).collect();
            c.settle(yard, judge, &mut strands[n], &beside);
        }
    }
}

/// Puts the stirrups round the bars of the lines.
pub fn tie(yard: &mut Yard, judge: &Judge, courses: &[Course]) {
    for c in courses {
        for i in 0..c.ids.len() {
            c.stirrups(yard, judge, i);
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
        let corner = matches!(s.role, Role::Top | Role::Bottom);
        Between {
            z: s.z,
            v: if corner { Vec::new() } else { s.v.clone() },
            u: s.tips.map(|t| t.u),
            d: s.d as f64,
        }
    }
}

impl Course<'_, '_> {
    /// The bars of a strand as they are cut: whole, or of pieces when no bar of the shops is long
    /// enough.
    fn settle(&self, yard: &mut Yard, judge: &Judge, s: &mut Strand, beside: &[Between]) {
        let (f, r) = (self.frame, judge.radius(s.d as f64));
        let stock = judge.shop.stock[judge.shop.stock.len() - 1] as f64;
        // Both ends alike, so that it cannot be laid the wrong way round.
        if let [Some(a), Some(b)] = s.tips.map(|t| t.down) {
            let (least, most) = (a[0].max(b[0]), a[1].min(b[1]));
            if least <= most {
                s.tips.iter_mut().for_each(|t| t.down = Some([least, most]));
            }
        }
        // As short as it may be.
        let least = s.tips.map(|t| t.down.map_or(0.0, |d| d[0]));
        let room = s.tips.map(|t| t.room());
        let straight = |k: usize| {
            if s.tips[k].down.is_none() {
                room[k]
            } else {
                0.0
            }
        };
        let [from, to] = [s.tips[0].u + straight(0), s.tips[1].u - straight(1)];
        let lay = |line: Vec<P3>, room: [f64; 2], places: Vec<f64>| {
            let sum: f64 = room[0] + room[1];
            Lay {
                part: s.part.clone(),
                role: s.role,
                d: s.d,
                ties: false,
                line,
                r,
                room: sum,
                start: if sum > 0.0 { room[0] / sum } else { 0.5 },
                along: f.beside(),
                places,
            }
        };
        let whole = s.between(&f, s.v[0], [from, to], least);
        let long = length(&whole, r);
        if long <= stock {
            // No longer than the longest bar there is.
            let part = ((stock - long) / (room[0] + room[1]).max(1.0)).min(1.0);
            let places = s.v.iter().map(|v| v - s.v[0]).collect();
            yard.lays.push(lay(whole, room.map(|k| k * part), places));
            return;
        }
        // How much longer an end is than the way along the line to it.
        let extra = [0usize, 1].map(|k| match s.tips[k].down {
            Some(_) => least[k] - judge.bent(s.d as f64),
            None => 0.0,
        });
        let cut = self.pieces(judge, s, beside, [from, to], extra);
        s.bodies.iter().for_each(|b| yard.space.take(*b));
        // The pieces of the bar `v` with the places between the bars where they lie beside each
        // other: every second of them, or every first, nearer to the middle or deeper.
        let up = if s.role == Role::Top { -1.0 } else { 1.0 };
        let thick = practice().spacer_mm.ribs * s.d as f64;
        let pieces = |n: usize, (which, deep): (usize, bool)| -> Vec<(Vec<P3>, [f64; 2])> {
            let v = s.v[n];
            let of = |i: usize| {
                let (u, tips) = cut.piece(i, [from, to], n % 2 == 1);
                let ends = |all: [f64; 2]| [0, 1].map(|k| if tips[k] { all[k] } else { 0.0 });
                let by = if i % 2 == which { thick } else { 0.0 };
                let (side, z) = match deep {
                    false => (-v.signum() * by, 0.0),
                    true => (0.0, up * by),
                };
                let line = s.between(&f, v + side, u, ends(least));
                let line = line.iter().map(|p| plus(*p, [0.0, 0.0, z])).collect();
                (line, ends(room))
            };
            (0..cut.count()).map(of).collect()
        };
        let mut bodies = Vec::new();
        for n in 0..s.v.len() {
            // The less of the bar leaves the corner of the stirrups the better.
            let aside = |which: usize| -> f64 {
                let all = pieces(n, (which, false));
                let of = all.iter().enumerate().filter(|(i, _)| i % 2 == which);
                of.map(|(_, p)| length(&p.0, r)).sum()
            };
            let less = usize::from(aside(1) <= aside(0));
            let ways = [
                (less, false),
                (1 - less, false),
                (less, true),
                (1 - less, true),
            ];
            let drawn = |way: &(usize, bool)| -> Vec<Body> {
                let all = pieces(n, *way).into_iter();
                all.map(|(line, _)| yard.body(s.d, false, &line, r))
                    .collect()
            };
            let free = |way: &&(usize, bool)| {
                let all = drawn(way);
                all.iter().all(|b| yard.free(b, &bodies))
            };
            let roomy = |way: &&(usize, bool)| {
                yard.roomy(&drawn(way), [0.0; 3], s.role == Role::Top, &bodies)
            };
            let best = ways.iter().find(|w| free(w) && roomy(w));
            let way = *best.or_else(|| ways.iter().find(free)).unwrap_or(&ways[0]);
            for (line, room) in pieces(n, way) {
                let body = yard.body(s.d, false, &line, r);
                bodies.push(yard.space.put(body));
                yard.lays.push(lay(line, room, vec![0.0]));
            }
            yard.laps += cut.ends.len() as u64;
        }
        s.bodies = bodies;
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
