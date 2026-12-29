// SPDX-License-Identifier: AGPL-3.0-or-later
//! The joints of a roof as they are made: where every angle, plate, bolt and nail is, by the
//! distances the code asks for (SP 64.13330.2017, 8.20, 8.25, 9.11). One joint of each kind is
//! told, at its place in the house, with the members that meet there; and all that has to stand
//! in the concrete before it is poured.

use core::f64::consts::{FRAC_1_SQRT_2, SQRT_2};
use std::collections::BTreeMap;

use sikkatu_model::rafters::{
    batten_places, outlines, turned, Bolted, CastBar, Detail, End, Fix, Joint, JointKind, Made,
    Member, PartKind, Pin, PinKind, Seam, Set, SetKind, Shelf, ShortHip, Thing, Way, What,
};
use sikkatu_model::solid::{add, around, cross, scale, sub, P3};
use sikkatu_model::RoofKind;

use super::batten::Batten;
use super::data::{rules, Profile};
use super::joints::{
    across, along, astride, cap_reach, corners, edge, hip_shelf, hip_side, hip_stud, in_line,
    past_corner, post_columns, post_plates, steel_edge, upright, upright_on_valley, Beam, Row,
    HIP_ENDS_MM, RIB_FROM_MM, RIB_FRONT_MM, RIDGE_COVER_MM, STUD_EDGE_MM, STUD_OUT_MM,
};
use super::lay::{along_hip, HIP_SEAT_MM, LEGS, SCREWS_MM};
use super::net::{along_crease, Stop};
use super::place::{beside_one, valley, Cut, Place, HEAD_MM};
use super::shape::{Stood, Top, Under};
use super::size::own_kind;

mod hub;

const X: P3 = [1.0, 0.0, 0.0];
const Y: P3 = [0.0, 1.0, 0.0];
const Z: P3 = [0.0, 0.0, 1.0];

/// Not nearer than this to where a joint breaks the concrete off is a stud shown.
const BROKEN_MM: f64 = 40.0;
/// How far a stud goes up over the nut.
const STUD_OVER_MM: f64 = 12.0;

const OTHERS: [PartKind; 10] = [
    PartKind::Rafter,
    PartKind::Jack,
    PartKind::Edge,
    PartKind::Hip,
    PartKind::Valley,
    PartKind::Girder,
    PartKind::Ridge,
    PartKind::Purlin,
    PartKind::Post,
    PartKind::Plate,
];

fn neg(a: P3) -> P3 {
    scale(a, -1.0)
}

/// A tenth of a millimetre is the least that is told.
fn tenth(p: P3) -> P3 {
    p.map(|v| {
        let v = (v * 10.0).round() / 10.0;
        if v == 0.0 {
            0.0
        } else {
            v
        }
    })
}

/// How high a nut on a bolt is.
fn nut(d: f64) -> f64 {
    (0.85 * d).round()
}

/// What is told of one joint, in its own axes.
struct Joint3 {
    things: Vec<Thing>,
    pins: Vec<Pin>,
    seams: Vec<Seam>,
}

impl Joint3 {
    fn new() -> Joint3 {
        Joint3 {
            things: Vec::new(),
            pins: Vec::new(),
            seams: Vec::new(),
        }
    }

    /// The same upside down.
    fn over_turned(mut self) -> Joint3 {
        let down = |p: &mut P3| p[2] = -p[2];
        for t in &mut self.things {
            t.face.iter_mut().for_each(down);
            down(&mut t.by);
        }
        for p in &mut self.pins {
            down(&mut p.a);
            down(&mut p.b);
        }
        for s in &mut self.seams {
            down(&mut s.a);
            down(&mut s.b);
        }
        self
    }

    /// The same so much higher.
    fn lifted(mut self, up: f64) -> Joint3 {
        let more = |p: &mut P3| p[2] = ((p[2] + up) * 10.0).round() / 10.0;
        self.things
            .iter_mut()
            .flat_map(|t| &mut t.face)
            .for_each(more);
        self.pins
            .iter_mut()
            .flat_map(|p| [&mut p.a, &mut p.b])
            .for_each(more);
        self.seams
            .iter_mut()
            .flat_map(|s| [&mut s.a, &mut s.b])
            .for_each(more);
        self
    }

    /// Takes what is told in other axes, `from`, into those it is told in, `to`.
    fn take(&mut self, other: Joint3, from: Axes, to: Axes) {
        let point = |p: P3| tenth(to.local(from.world(p)));
        let [zero, _] = [[0.0; 3], X].map(point);
        self.things.extend(other.things.into_iter().map(|t| Thing {
            face: t.face.iter().map(|p| point(*p)).collect(),
            by: {
                let end = point(t.by);
                tenth([0, 1, 2].map(|k| end[k] - zero[k]))
            },
            ..t
        }));
        self.pins.extend(other.pins.into_iter().map(|p| Pin {
            a: point(p.a),
            b: point(p.b),
            ..p
        }));
        self.seams.extend(other.seams.into_iter().map(|s| Seam {
            a: point(s.a),
            b: point(s.b),
            ..s
        }));
    }

    /// How far along X it goes on both sides, and so much farther.
    fn far(&self, more: i64) -> [i64; 2] {
        let points = self.things.iter().flat_map(|t| &t.face);
        let [lo, hi] = points.fold([0.0f64; 2], |[a, b], p| [a.min(p[0]), b.max(p[0])]);
        [-lo, hi].map(|v| v.ceil() as i64 + more)
    }

    /// All that is told of it from the thing `from` on belongs to the joint beside it.
    fn of_next(&mut self, from: usize, kind: JointKind) {
        for t in &mut self.things[from..] {
            t.next = Some(kind);
        }
    }

    fn thing(&mut self, what: What, t: Option<f64>, face: &[P3], by: P3) {
        self.things.push(Thing {
            next: None,
            what,
            t_mm: t,
            face: face.iter().map(|p| tenth(*p)).collect(),
            by: tenth(by),
        });
    }

    /// A plate: from its corner along two ways, so thick.
    fn plate(&mut self, what: What, corner: P3, [u, v]: [P3; 2], by: P3, t: f64) {
        let face = [
            corner,
            add(corner, u),
            add(add(corner, u), v),
            add(corner, v),
        ];
        self.thing(what, Some(t), &face, by);
    }

    /// A box along the axes.
    fn block(&mut self, what: What, lo: P3, hi: P3, t: Option<f64>) {
        let face = [
            lo,
            [hi[0], lo[1], lo[2]],
            [hi[0], hi[1], lo[2]],
            [lo[0], hi[1], lo[2]],
        ];
        self.thing(what, t, &face, [0.0, 0.0, hi[2] - lo[2]]);
    }

    fn pin(&mut self, what: PinKind, d: f64, a: P3, b: P3) {
        self.pins.push(Pin {
            what,
            d_mm: d,
            a: tenth(a),
            b: tenth(b),
        });
    }

    /// A bolt through what is between two points, with what stands out of it at both ends.
    fn bolt(&mut self, d: f64, a: P3, b: P3) {
        self.pin(PinKind::Bolt, d, a, b);
    }

    fn seam(&mut self, leg: f64, a: P3, b: P3) {
        self.seams.push(Seam {
            leg_mm: leg,
            a: tenth(a),
            b: tenth(b),
        });
    }

    /// A steel angle: its bend goes through `corner` along `bend`; each leg lies on a face of
    /// timber, along `legs`, whose way out of the wood is `out`.
    fn angle(&mut self, a: &Bracket, corner: P3, bend: P3, legs: [P3; 2], out: [P3; 2]) {
        let start = add(corner, scale(bend, -a.wide / 2.0));
        for k in 0..2 {
            let ways = [scale(bend, a.wide), scale(legs[k], a.leg)];
            self.plate(What::Angle, start, ways, scale(out[k], a.t), a.t);
            for [u, v] in holes(a.nails[k], a.wide, a.leg) {
                let at = add(add(corner, scale(bend, u)), scale(legs[k], v));
                let head = add(at, scale(out[k], a.t));
                self.pin(PinKind::Nail, a.d, head, add(head, scale(out[k], -a.l)));
            }
        }
    }
}

/// The nails of one leg of an angle: how far along its bend from the middle, and from the bend.
/// Two columns first, from the end of the leg down to where the rib is, then the middle.
fn holes(n: u32, wide: f64, leg: f64) -> Vec<[f64; 2]> {
    const STEP_MM: f64 = 16.0;
    let side = wide / 2.0 - 12.0;
    let rows = ((leg - 12.0 - 25.0) / STEP_MM + 1e-6).floor() as usize + 1;
    let row = |i: usize| leg - 12.0 - STEP_MM * i as f64;
    let sides = (0..rows).flat_map(|i| [[-side, row(i)], [side, row(i)]]);
    let middle = (0..rows - 1).map(|i| [0.0, row(i) - STEP_MM / 2.0]);
    sides.chain(middle).take(n as usize).collect()
}

/// A steel angle by its numbers.
struct Bracket {
    n: u32,
    leg: f64,
    wide: f64,
    t: f64,
    nails: [u32; 2],
    d: f64,
    l: f64,
}

fn bracket(held: &[Fix]) -> Option<Bracket> {
    held.iter().find_map(|f| match *f {
        Fix::Angles {
            n,
            leg_mm,
            wide_mm,
            t_mm,
            nails,
            d_mm,
            l_mm,
            ..
        } => Some(Bracket {
            n,
            leg: leg_mm,
            wide: wide_mm,
            t: t_mm,
            nails,
            d: d_mm,
            l: l_mm,
        }),
        _ => None,
    })
}

/// Bolts in rows and columns about the middle: `apart` along, `across` from row to row.
fn grid(rows: u32, columns: u32, apart: f64, across: f64) -> Vec<[f64; 2]> {
    let of =
        |n: u32, step: f64| (0..n).map(move |i| (f64::from(i) - f64::from(n - 1) / 2.0) * step);
    of(columns, apart)
        .flat_map(|x| of(rows, across).map(move |y| [x, y]))
        .collect()
}

/// Where bolts are along a member from the joint, and across it from its axis.
fn places(b: &Bolted) -> Vec<[f64; 2]> {
    if b.n == 0 {
        return Vec::new();
    }
    let columns = b.n / b.rows.max(1);
    let mid = b.first_mm + b.apart_mm * f64::from(columns - 1) / 2.0;
    let rise = b.rows_mm / f64::from(b.rows.max(2) - 1);
    let all = grid(b.rows, columns, b.apart_mm, rise);
    all.into_iter().map(|[x, z]| [mid + x, z]).collect()
}

/// What the joints are told from.
pub struct Details<'a> {
    pub place: &'a Place<'a>,
    pub batten: &'a Batten,
    pub cuts: &'a [Cut],
    /// The place of each cut among the members of the frame.
    pub order: Vec<usize>,
    /// The joints with the marks they are of, and the members of those that are not of all of
    /// their kind.
    pub joints: &'a [Joint],
    pub only: &'a BTreeMap<usize, Vec<usize>>,
}

/// The axes of one joint: X along `turn_deg` in plan from the point `at`.
#[derive(Clone, Copy)]
struct Axes {
    at: [i64; 3],
    turn: i64,
}

impl Axes {
    fn x(&self) -> [f64; 2] {
        turned(self.turn)
    }

    fn local(&self, p: P3) -> P3 {
        let [u, v] = self.x();
        let d = [0, 1, 2].map(|k| p[k] - self.at[k] as f64);
        [d[0] * u + d[1] * v, d[1] * u - d[0] * v, d[2]]
    }

    fn world(&self, p: P3) -> P3 {
        let [u, v] = self.x();
        [
            self.at[0] as f64 + p[0] * u - p[1] * v,
            self.at[1] as f64 + p[0] * v + p[1] * u,
            self.at[2] as f64 + p[2],
        ]
    }

    /// A member in these axes: the point of its underside over `x`, for one that goes along X.
    fn under(&self, w: &Way, x: f64) -> f64 {
        let a = self.local(w.a);
        a[2] + (x - a[0]) * w.tan
    }
}

/// Which way of Y the back of a channel looks.
fn back_of(m: &Member) -> f64 {
    if m.back_left {
        1.0
    } else {
        -1.0
    }
}

/// The part of a board over the joint of a leg that is near the end of a short rafter at `at`,
/// in the axes of that joint: as much of it as of the leg is shown there.
fn by_end(t: &Thing, at: P3) -> Option<Thing> {
    const FAR_MM: f64 = 330.0;
    let [a, b, c, d] = t.face[..] else {
        return None;
    };
    let out = at[0].signum();
    let [from, to] = [-FAR_MM, FAR_MM].map(|v| at[0] + out * v);
    let on = |begin: P3, end: P3, x: f64| {
        let part = (x - begin[0]) / (end[0] - begin[0]);
        add(begin, scale(sub(end, begin), part.clamp(0.0, 1.0)))
    };
    let face = if out > 0.0 {
        vec![on(a, b, from), on(a, b, to), on(d, c, to), on(d, c, from)]
    } else {
        vec![on(b, a, to), on(b, a, from), on(c, d, from), on(c, d, to)]
    };
    Some(Thing { face, ..t.clone() })
}

fn degrees(way: [f64; 2]) -> i64 {
    let of = |deg: i64| {
        let [x, y] = turned(deg);
        x * way[0] + y * way[1]
    };
    let all = (0..8).map(|k| k * 45);
    all.max_by(|a, b| of(*a).total_cmp(&of(*b))).unwrap_or(0)
}

impl Details<'_> {
    fn timber(&self) -> bool {
        self.place.timber()
    }

    fn high(&self, k: PartKind) -> f64 {
        self.place.stands.sections.get(&k).map_or(0.0, |p| p.high)
    }

    fn side(&self, k: PartKind) -> f64 {
        self.place.stands.sections.get(&k).map_or(0.0, |p| p.side)
    }

    /// The cuts of a kind, the longest first.
    fn of(&self, k: PartKind) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.cuts.len())
            .filter(|i| self.cuts[*i].kind == k)
            .collect();
        all.sort_by_key(|i| (-self.cuts[*i].long, *i));
        all
    }

    /// How far from the member `n`, a rafter at the end of a slope, the next ones on that are.
    fn inwards(&self, n: usize) -> Vec<f64> {
        let all = &self.place.net.sticks;
        let own = |x: &&super::net::Stick| x.face == all[n].face && x.kind != PartKind::Purlin;
        let mut out: Vec<f64> = all
            .iter()
            .filter(own)
            .map(|x| (x.s - all[n].s).abs())
            .filter(|v| *v > 1.0)
            .collect();
        out.sort_by(f64::total_cmp);
        out
    }

    /// The members that come so near to the point that they are drawn: those of these kinds
    /// whose way in plan passes through the room of the joint.
    fn near(&self, axes: Axes, reach: [i64; 4], kinds: &[PartKind]) -> Vec<usize> {
        let [back, ahead, side, _] = reach.map(|v| v as f64);
        let inside = |p: P3| p[0] >= -back && p[0] <= ahead && p[1].abs() <= side;
        let mut out = Vec::new();
        for (i, c) in self.cuts.iter().enumerate() {
            if !kinds.contains(&c.kind) {
                continue;
            }
            let [a, b] = [c.member.a, c.member.b].map(|p| axes.local(p.map(|v| v as f64)));
            // A post is drawn at its own joint alone.
            if c.kind == PartKind::Post && a[0].abs() + a[1].abs() > 1.0 {
                continue;
            }
            // Every tenth of a metre along it is enough.
            let steps = (c.long / 100 + 2) as usize;
            let on = |k: usize| {
                let t = k as f64 / steps as f64;
                [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
            };
            if (0..=steps).any(|k| inside(on(k))) {
                out.push(self.order[i]);
            }
        }
        out.sort_unstable();
        out
    }

    /// How far a beam along X is drawn on both sides: not broken off where a rafter comes to it,
    /// or crosses it, nor right beside that.
    fn past_rafters(&self, axes: Axes, mut far: [i64; 2]) -> [i64; 2] {
        const ASIDE_MM: f64 = 300.0;
        let rafters = [PartKind::Rafter, PartKind::Jack, PartKind::Edge];
        for o in self.cuts.iter().filter(|o| rafters.contains(&o.kind)) {
            let [a, b] = [o.member.a, o.member.b].map(|p| axes.local(p.map(|v| v as f64)));
            let crosses = (a[0] - b[0]).abs() < 1.0
                && a[1].min(b[1]) < ASIDE_MM
                && a[1].max(b[1]) > -ASIDE_MM;
            let half = o.made.b_mm * f64::from(o.made.n) / 2.0;
            let own = &mut far[usize::from(a[0] > 0.0)];
            if crosses && (a[0].abs() - *own as f64).abs() < half + 30.0 {
                *own = (a[0].abs() + half) as i64 + 50;
            }
        }
        far
    }

    fn detail(
        &self,
        (kind, of): (JointKind, Option<PartKind>),
        axes: Axes,
        reach: [i64; 4],
        kinds: &[PartKind],
        j: Joint3,
    ) -> Detail {
        Detail {
            kind,
            of,
            made: None,
            marks: Vec::new(),
            at: axes.at,
            turn_deg: axes.turn,
            reach_mm: reach,
            members: self.near(axes, reach, kinds),
            things: j.things,
            pins: j.pins,
            seams: j.seams,
        }
    }

    /// The concrete beams near a point, as far as the joint is drawn: those that meet are one
    /// body, broken off no lower than the least of them goes.
    fn concrete(&self, j: &mut Joint3, axes: Axes, reach: [i64; 4]) {
        // A little farther than that: a stud right at the end has its concrete all around it.
        let far = reach.iter().copied().max().unwrap_or(0) as f64 + 100.0;
        let at = axes.at.map(|v| v as f64);
        // Their corners in plan, and how high they are.
        let mut all: Vec<[f64; 4]> = Vec::new();
        let mut least = f64::MAX;
        for u in &self.place.s.under {
            let (across, along) = if u.along_x {
                (at[1], at[0])
            } else {
                (at[0], at[1])
            };
            // Over a corner the beams go on to their outer faces.
            let (lo, hi) = (u.lo - u.wide / 2.0, u.hi + u.wide / 2.0);
            let near = (u.pos - across).abs() < far && lo - far < along && along < hi + far;
            if !near || (u.top - at[2]).abs() > 1.0 {
                continue;
            }
            let (lo, hi) = (lo.max(along - far), hi.min(along + far));
            let (a, b) = (u.pos - u.wide / 2.0, u.pos + u.wide / 2.0);
            let plan = if u.along_x {
                [lo, a, hi, b]
            } else {
                [a, lo, b, hi]
            };
            all.push(plan);
            least = least.min(u.high);
        }
        for ring in around(&all) {
            let face: Vec<P3> = ring
                .iter()
                .map(|p| axes.local([p[0], p[1], at[2]]))
                .collect();
            let deep = least.min(reach[3] as f64).floor();
            j.thing(What::Concrete, None, &face, [0.0, 0.0, -deep]);
        }
    }

    /// The joints of the frame, one of each kind there is, in the order they are built.
    pub fn all(&self) -> Vec<Detail> {
        let mut out = Vec::new();
        for (kind, stop) in [
            (JointKind::Eaves, Stop::Plate),
            (JointKind::Beam, Stop::Beam),
        ] {
            let own = self.kinds_at(kind).into_iter();
            for of in own.filter(|k| *k != Some(PartKind::Girder)) {
                out.extend(self.on_plate(kind, stop, of));
            }
        }
        for k in LEGS {
            out.extend(self.hip_foot(k));
        }
        out.extend(self.girder_end());
        out.extend(self.on_girder());
        for askew in [false, true] {
            out.extend(self.post_foot(askew));
        }
        for of in self.kinds_at(JointKind::Middle) {
            out.extend(self.on_purlin(of));
        }
        for k in [PartKind::Hip, PartKind::Valley, PartKind::Ridge] {
            out.extend(self.under(k));
        }
        for of in self.kinds_at(JointKind::Ridge) {
            out.extend(self.at_ridge(of));
        }
        out.extend(self.gable());
        out.extend(self.hip_top());
        out.extend(self.star());
        for k in LEGS {
            out.extend(self.jack(k));
        }
        for (i, j) in self.joints.iter().enumerate() {
            out.extend(match j.kind {
                JointKind::Break => self.bend(j, self.only.get(&i)),
                JointKind::Splice if j.made.is_none() => self.met(j),
                JointKind::Splice => self.splice(j),
                _ => None,
            });
        }
        out
    }

    /// Of what members a joint is told: of any rafter, and of one at the end of a gable where
    /// that has its own.
    fn kinds_at(&self, kind: JointKind) -> Vec<Option<PartKind>> {
        let own = self.place.joints.iter().filter(|j| j.kind == kind);
        own.map(|j| j.of).collect()
    }

    /// The rafter a joint is shown at: one that goes up to the ridge where there is one, from
    /// the middle of its slope, that has such a stop; or that at the end of a gable.
    fn typical(&self, stop: Stop, of: Option<PartKind>) -> Option<(usize, f64)> {
        let net = self.place.net;
        let studs = self.plate_studs();
        // Not one that has an angle on one side alone.
        let narrow = self.place.narrow();
        let mut best: Option<(i64, usize, f64)> = None;
        for (i, c) in self.cuts.iter().enumerate() {
            let own = match of {
                Some(k) => c.kind == k,
                None => matches!(c.kind, PartKind::Rafter | PartKind::Jack),
            };
            let (Some(n), Some(q), true) = (c.stick, c.piece, own) else {
                continue;
            };
            let x = &net.sticks[n];
            let f = &self.place.s.faces[x.face?];
            for k in q.from..=q.to {
                if x.stops[k] != stop {
                    continue;
                }
                let middle = (x.s - (f.from + f.to) / 2.0).abs() as i64;
                let posts = stop != Stop::Purlin || self.post_at(n, k).is_some();
                let score = middle
                    + if c.kind == PartKind::Rafter {
                        0
                    } else {
                        1_000_000
                    };
                let score = score + if posts { 0 } else { 500_000 };
                let alone = narrow.contains(&(n, k));
                let score = score + if alone { 200_000 } else { 0 };
                // With a stud on the side it is seen from.
                let axes = Axes {
                    at: f.at(x.s, x.at[k]).map(|v| v.round() as i64),
                    turn: degrees(Way::of(&c.member).along),
                };
                let beside = |p: &(P3, f64)| {
                    let q = axes.local(p.0);
                    q[0].abs() < 1.0 && (-450.0..0.0).contains(&q[1])
                };
                let bare = stop != Stop::Purlin && !studs.iter().any(beside);
                let score = score + if bare { 5_000 } else { 0 };
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, i, x.at[k]));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// The post under a purlin right where a rafter crosses it.
    fn post_at(&self, n: usize, k: usize) -> Option<usize> {
        let net = self.place.net;
        let p = net.joints[net.sticks[n].nodes[k]];
        let here = |x: &&super::net::Stick| {
            let q = net.joints[x.nodes[0]];
            x.kind == PartKind::Post && (q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1.0
        };
        net.sticks.iter().position(|x| here(&x))
    }

    /// The concrete beam under a post: of two that meet there the one that goes on on both its
    /// sides.
    fn beam_at(&self, p: P3) -> Option<&Under> {
        // A steel post may stand a little beside the middle of it.
        let aside = if self.timber() { 1.0 } else { 56.0 };
        self.beam_near(p, 1.0).or_else(|| self.beam_near(p, aside))
    }

    fn beam_near(&self, p: P3, aside: f64) -> Option<&Under> {
        let mut best: Option<(f64, &Under)> = None;
        for u in &self.place.s.under {
            let (across, along) = if u.along_x {
                (p[1], p[0])
            } else {
                (p[0], p[1])
            };
            let on = (along - u.lo).min(u.hi - along);
            let here = (across - u.pos).abs() < aside && on >= -1.0 && (u.top - p[2]).abs() < 61.0;
            if here && best.is_none_or(|b| on > b.0 + 1.0) {
                best = Some((on, u));
            }
        }
        best.map(|b| b.1)
    }

    /// A rafter on the plate over a wall, or over a beam inside the house; of steel on its shoe.
    fn on_plate(&self, kind: JointKind, stop: Stop, of: Option<PartKind>) -> Option<Detail> {
        let (i, t) = self.typical(stop, of)?;
        let c = &self.cuts[i];
        let x = &self.place.net.sticks[c.stick?];
        let f = &self.place.s.faces[x.face?];
        let p = f.at(x.s, t);
        let z = self.place.concrete_at(p).unwrap_or(f.z);
        let axes = Axes {
            at: [p[0], p[1], z].map(|v| v.round() as i64),
            turn: degrees(Way::of(&c.member).along),
        };
        let w = Way::of(&c.member);
        let (back, down) = if stop == Stop::Plate {
            (f.eaves as i64 + 30, as_low(axes.under(&w, -f.eaves)))
        } else {
            (400, DOWN_MM)
        };
        let mut reach = [back, 400, 380, down];
        if self.timber() {
            // As far aside as the next stud of the plate.
            let studs = self.plate_studs().into_iter().filter_map(|(at, _)| {
                let q = axes.local(at);
                let own = q[0] > -(back as f64) && q[0] < 400.0 && q[2].abs() <= 1.0;
                own.then_some(q[1].abs())
            });
            let next = (studs.fold(f64::MAX, f64::min) + BROKEN_MM).floor() + 1.0;
            const FAR_MM: f64 = 700.0;
            if next < FAR_MM {
                reach[2] = reach[2].max(next as i64);
            }
        }
        let mut j = Joint3::new();
        self.concrete(&mut j, axes, reach);
        if self.timber() {
            let a = bracket(self.place.held(kind, of))?;
            let wide = rules().timber.plate_wide_mm;
            let top = self.place.top_at(f, t, wide, false) - z;
            let cut = self.place.lay.cut(wide, f.tan_at(t - 1.0), false);
            // In the middle of the level cut, no farther out than the plate.
            let mid = -wide / 2.0 + (cut / 2.0).max(a.wide / 2.0 + 5.0);
            let side = c.made.b_mm * f64::from(c.made.n);
            self.pair(&mut j, &a, [mid, 0.0, top], side, self.inner(axes, f, x.s));
            self.studs(&mut j, axes, reach);
        } else {
            self.on_shoe(&mut j, kind, axes, &w, c)?;
        }
        let kinds = [
            PartKind::Rafter,
            PartKind::Jack,
            PartKind::Edge,
            PartKind::Plate,
        ];
        Some(self.detail((kind, of), axes, reach, &kinds, j))
    }

    /// On which side of a rafter an angle stands where there is one alone: at the end of a gable
    /// on that of the house.
    fn inner(&self, axes: Axes, f: &super::shape::Face, s: f64) -> f64 {
        let [u, v] = axes.x();
        // Along the eaves the coordinate grows to the left of the rafter, or to its right.
        let grows = if f.along_x { -v } else { u };
        let inwards = if s < (f.from + f.to) / 2.0 { 1.0 } else { -1.0 };
        (grows * inwards).signum()
    }

    /// Two angles on both sides of a member along X that is `side` thick, on what it lies on, or
    /// one of them on its `inner` side.
    fn pair(&self, j: &mut Joint3, a: &Bracket, at: P3, side: f64, inner: f64) {
        for y in [inner, -inner].into_iter().take(a.n as usize) {
            let corner = add(at, [0.0, y * side / 2.0, 0.0]);
            let out = scale(Y, y);
            j.angle(a, corner, X, [Z, out], [out, Z]);
        }
    }

    /// The studs that stand in the concrete near a joint.
    fn studs(&self, j: &mut Joint3, axes: Axes, reach: [i64; 4]) {
        let (d, deep, washer) = self
            .place
            .held(JointKind::Anchor, None)
            .iter()
            .find_map(|f| match *f {
                Fix::Studs {
                    d_mm,
                    deep_mm,
                    washer_mm,
                    ..
                } => Some((d_mm, deep_mm, washer_mm)),
                _ => None,
            })
            .unwrap_or((12.0, 200.0, 60.0));
        for (at, high) in self.plate_studs() {
            let p = axes.local(at);
            let [back, ahead, side, _] = reach.map(|v| v as f64);
            let beside = p[1].abs() < side - BROKEN_MM;
            let inside = p[0] > -back && p[0] < ahead && beside;
            if !inside || p[2].abs() > 1.0 {
                continue;
            }
            const WASHER_MM: f64 = 6.0;
            let w = washer / 2.0;
            let top = high + WASHER_MM;
            j.block(
                What::Washer,
                [p[0] - w, p[1] - w, high],
                [p[0] + w, p[1] + w, top],
                Some(WASHER_MM),
            );
            let head = top + nut(d) + STUD_OVER_MM;
            j.pin(PinKind::Stud, d, [p[0], p[1], head], [p[0], p[1], -deep]);
        }
    }

    /// Whether a stud `d` thick goes down between the bars in the corners of the concrete beams
    /// there: at a crossing those of both beams are in its way.
    fn past_corners(&self, p: P3, d: f64) -> bool {
        /// How far past its axes a beam goes at its ends.
        const BEYOND_MM: f64 = 100.0;
        self.place.s.under.iter().all(|u| {
            let (across, along) = if u.along_x {
                (p[1] - u.pos, p[0])
            } else {
                (p[0] - u.pos, p[1])
            };
            let here = across.abs() < u.wide / 2.0
                && (u.lo - BEYOND_MM..=u.hi + BEYOND_MM).contains(&along)
                && (u.top - p[2]).abs() < 61.0;
            !here || past_corner(across, u.bars, d)
        })
    }

    /// Where the studs of a shoe stand, in its axes, the middle of its plate at `at`: where one
    /// would come upon a bar in the corner of a beam, those side by side with it are a little
    /// farther from what the shoe bears, as far as the plate goes, or a little nearer.
    fn studs_of(&self, s: &Shoe, axes: Axes, at: P3, of: PartKind, half: f64) -> Vec<P3> {
        /// A post may stand a little beside the middle of its beam: its studs are nearer to that.
        const ASIDE_MM: i64 = 25;
        /// The nut keeps clear of the seam of the plate upright beside it.
        const NEARER_MM: f64 = 8.0;
        /// No stud goes farther than this.
        const FAR_MM: f64 = 35.0;
        /// From the middle of a stud to the edge of the plate, in its thicknesses.
        const EDGE: f64 = 1.8;
        let from = axes.at.map(|v| v as f64);
        let way = |v: P3| {
            let to = axes.world(v);
            [to[0] - from[0], to[1] - from[1], 0.0]
        };
        let all = s.stud_places().into_iter();
        let all: Vec<P3> = all.map(|[x, y]| add(at, [x, y, 0.0])).collect();
        if s.beside {
            let one = |p: &P3| {
                let lay = self.place.lay;
                let to = hip_stud([p[0], p[1]], lay.concrete, lay.bars[0], s.d);
                to.map_or(*p, |[x, y]| [x, y, p[2]])
            };
            return all.iter().map(one).collect();
        }
        // Away from the member: a post stands in the middle of its plate, and a rafter too, or all
        // of it lies on one side of that. So does what lies on a line of them.
        let post = s.line || of == PartKind::Post;
        let (k, wide) = match post {
            true => (0, s.long / 2.0),
            false => (1, s.wide / 2.0),
        };
        let out = |p: &P3| {
            let on = p[k] - at[k];
            if post || s.astride.is_some() {
                on.signum()
            } else {
                at[k].signum()
            }
        };
        let one = |p: &P3| {
            let away = out(p);
            // Those at one end of a plate go together.
            let with = |q: &&P3| match post {
                true => out(q) == away,
                false => (q[k] - p[k]).abs() < 1.0,
            };
            let line: Vec<P3> = all.iter().filter(with).copied().collect();
            let on = line.iter().map(|q| away * (q[k] - at[k]));
            let room = wide - on.fold(f64::MIN, f64::max) - EDGE * s.d;
            // Those on both sides of a rafter may have more of it on the other side.
            let free = s.astride.map_or(0.0, |_| {
                let back = p[k].signum() == at[k].signum();
                let taken = half + STUD_OUT_MM + if back { s.side } else { 0.0 };
                (p[k].abs() - taken).max(0.0)
            });
            let ends = [-(NEARER_MM + free).min(FAR_MM), room.clamp(0.0, FAR_MM)].map(|v| v as i64);
            let mut to = [0.0; 3];
            to[k] = away;
            let by = |aside: i64| {
                let aside = scale(Y, aside as f64);
                let line: Vec<P3> = line.iter().map(|q| axes.world(add(*q, aside))).collect();
                let by = self.moves(&line, s.d, way(to), ends)?;
                Some(add(add(*p, aside), scale(to, by)))
            };
            let aside = if post { ASIDE_MM } else { 0 };
            let mut tried = (0..=aside).flat_map(|v| [v, -v]);
            tried.find_map(by).unwrap_or(*p)
        };
        all.iter().map(one).collect()
    }

    /// How far studs `d` thick have to be moved along `way` to go down between those bars; nought
    /// where there is no such place ([`Details::moves`]).
    fn moved(&self, at: &[P3], d: f64, way: P3, ends: [i64; 2]) -> f64 {
        self.moves(at, d, way, ends).unwrap_or(0.0)
    }

    /// The same, from `ends[0]` to `ends[1]` and the nearest place first; the bars of columns as far
    /// as that may be.
    fn moves(&self, at: &[P3], d: f64, way: P3, ends: [i64; 2]) -> Option<f64> {
        self.moves_past(at, d, way, ends, &[Some(true), Some(false), None])
    }

    /// The same past those of the `columns`, the first of these that may be: all that a column may
    /// have, those in its corners, or none.
    fn moves_past(
        &self,
        at: &[P3],
        d: f64,
        way: P3,
        ends: [i64; 2],
        columns: &[Option<bool>],
    ) -> Option<f64> {
        let far = ends[0].abs().max(ends[1].abs());
        let tried = || {
            let all = (0..=far).flat_map(|v| [v, -v]);
            all.filter(|v| (ends[0]..=ends[1]).contains(v))
        };
        let past = |p: P3, columns: Option<bool>| {
            let column = |middle: bool| {
                let own = |c: &&Stood| (p[2] - c.top).abs() < 61.0;
                let mut all = self.place.s.columns.iter().filter(own);
                all.all(|c| c.passed([p[0], p[1]], d, middle))
            };
            self.past_corners(p, d) && columns.is_none_or(column)
        };
        let found = columns.iter().find_map(|columns| {
            let to = |v: i64| at.iter().map(move |p| add(*p, scale(way, v as f64)));
            tried().find(|v| to(*v).all(|p| past(p, *columns)))
        });
        found.map(|v| v as f64)
    }

    /// Where the studs of the plates stand, and how high each plate is: in the bays between the
    /// rafters.
    fn plate_studs(&self) -> Vec<(P3, f64)> {
        /// A little to one side or to the other, out of the way of the bars of the concrete; and
        /// as far as that at the most.
        const ASIDE_MM: i64 = 35;
        const FAR_MM: f64 = 200.0;
        let studs = self.place.held(JointKind::Anchor, None).iter();
        let studs = studs.filter_map(|f| match f {
            Fix::Studs {
                d_mm,
                step_mm,
                washer_mm,
                ..
            } => Some((*d_mm, *step_mm as f64, *washer_mm)),
            _ => None,
        });
        let first = studs.fold(None, |a, s| Some(a.unwrap_or(s)));
        let Some((d_mm, step, washer)) = first else {
            return Vec::new();
        };
        let net = self.place.net;
        let mut out = Vec::new();
        for c in self.cuts.iter().filter(|c| c.kind == PartKind::Plate) {
            let w = Way::of(&c.member);
            // How far along the plate its rafters are, and how much room each takes there with
            // the angle beside it.
            let mut on: Vec<(f64, f64)> = Vec::new();
            let mut leg = 0.0;
            for (n, x) in net.sticks.iter().enumerate() {
                if x.face.is_none() && x.kind != PartKind::Ridge || x.kind == PartKind::Purlin {
                    continue;
                }
                for (j, stop) in x.nodes.iter().zip(&x.stops) {
                    let kind = match stop {
                        // Two rafters between covers lie on the plate under the ridge.
                        Stop::Beam if x.kind == PartKind::Ridge => JointKind::Ridge,
                        Stop::Plate => JointKind::Eaves,
                        Stop::Beam => JointKind::Beam,
                        _ => continue,
                    };
                    let p = net.joints[*j];
                    let d = [p[0] - w.a[0], p[1] - w.a[1]];
                    let along = d[0] * w.along[0] + d[1] * w.along[1];
                    let off = d[1] * w.along[0] - d[0] * w.along[1];
                    if off.abs() < 1.0 && along > -1.0 && along < w.long + 1.0 {
                        let own = self.place.held(kind, Some(x.kind));
                        let held = if own.is_empty() {
                            self.place.held(kind, None)
                        } else {
                            own
                        };
                        leg = bracket(held).map_or(0.0, |a| a.leg);
                        let side = match kind {
                            JointKind::Ridge => {
                                let ends = along < 1.0 || along > w.long - 1.0;
                                let of = if ends {
                                    PartKind::Edge
                                } else {
                                    PartKind::Rafter
                                };
                                self.side(of) + 2.0 * RIDGE_COVER_MM
                            }
                            _ => self.place.z.of(self.place.stands, n).side,
                        };
                        on.push((along, side / 2.0 + leg));
                    }
                }
            }
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            on.dedup_by(|a, b| (a.0 - b.0).abs() < 1.0);
            let high = c.made.h_mm;
            let way = [w.along[0], w.along[1], 0.0];
            // At a place of the plate, or beside it: from where to where its washer has room.
            let mut put = |s: f64, [lo, hi]: [f64; 2]| -> f64 {
                let p = w.at(s, 0.0, 0.0);
                let near = [-ASIDE_MM, ASIDE_MM];
                let room = [(lo - s).ceil(), (hi - s).floor()].map(|v| v.clamp(-FAR_MM, FAR_MM));
                let room = room.map(|v| v as i64);
                let ends = [near[0].max(room[0]), near[1].min(room[1])];
                let bars = [Some(true), Some(false)];
                let past = |ends: [i64; 2]| self.moves_past(&[p], d_mm, way, ends, &bars);
                // Farther aside only where a column leaves no place nearer.
                let by = past(ends).or_else(|| past(room));
                let by = by.or_else(|| self.moves(&[p], d_mm, way, ends));
                let by = by.unwrap_or_else(|| self.moved(&[p], d_mm, way, near));
                out.push((add(p, scale(way, by)), high));
                s + by
            };
            // The bays, and where in each a stud stands clear of the angles with its washer.
            let clear = washer / 2.0 + 5.0;
            let bays: Vec<[f64; 4]> = on
                .windows(2)
                .map(|w| {
                    [
                        w[0].0,
                        w[1].0,
                        w[0].0 + w[0].1 + clear,
                        w[1].0 - w[1].1 - clear,
                    ]
                })
                .collect();
            let Some(bay) = bays.first().map(|b| b[1] - b[0]) else {
                let one = on.first();
                let one = one.map(|(at, room)| beside_one(w.long, *at, [room - leg, leg]).0);
                put(one.unwrap_or(w.long / 2.0), [f64::MIN, f64::MAX]);
                continue;
            };
            let middle = |[a, b, lo, hi]: [f64; 4]| {
                let mid = (a + b) / 2.0;
                if lo <= hi {
                    mid.clamp(lo, hi)
                } else {
                    mid
                }
            };
            if step < bay * 0.75 {
                // Two in each where there is room for them.
                const APART_MM: f64 = 80.0;
                for b in &bays {
                    if b[3] - b[2] < APART_MM {
                        put(middle(*b), [b[2], b[3]]);
                        continue;
                    }
                    let third = (b[1] - b[0]) / 3.0;
                    let (s, e) = ((b[0] + third).max(b[2]), (b[1] - third).min(b[3]));
                    let (s, e) = if e - s < APART_MM {
                        (b[2], b[3])
                    } else {
                        (s, e)
                    };
                    let s = put(s, [b[2], e - APART_MM]);
                    put(e, [s + APART_MM, b[3]]);
                }
                continue;
            }
            let every = (step / bay).round().max(1.0) as usize;
            // A bay so narrow that the angles in it leave a stud no room does without.
            let room = |i: usize| bays[i][2] <= bays[i][3];
            let wide: Vec<usize> = (0..bays.len()).filter(|i| room(*i)).collect();
            let all: Vec<usize> = if wide.is_empty() {
                (0..bays.len()).collect()
            } else {
                wide
            };
            let mut last: Option<usize> = None;
            for (k, i) in all.iter().copied().enumerate() {
                let due = last.is_none_or(|l| i - l >= every);
                if due || k + 1 == all.len() {
                    put(middle(bays[i]), [bays[i][2], bays[i][3]]);
                    last = Some(i);
                }
            }
        }
        out
    }

    /// A shoe of a steel rafter: a plate on studs, and one upright on it the web is welded to.
    fn on_shoe(&self, j: &mut Joint3, kind: JointKind, axes: Axes, w: &Way, c: &Cut) -> Option<()> {
        let s = self.shoe(kind, None)?;
        // Behind the back of a channel there is room for the nuts.
        let k = back_of(&c.member);
        let half = c.made.b_mm * f64::from(c.made.n) / 2.0;
        let back = k * half;
        self.base(j, &s, [0.0, k * s.aside(half), 0.0], -k);
        let wide = half;
        let half: f64 = 50.0;
        // Beside the ridge it ends before the side of that.
        let s0 = self.place.s;
        let face = c.stick.and_then(|n| self.place.net.sticks[n].face);
        let own = |r: &&Top| s0.whole || face.is_some_and(|i| r.faces.contains(&i));
        let far = s0.ridges.iter().filter(own).map(|r| {
            let at = if r.along_x { axes.at[1] } else { axes.at[0] };
            (at as f64 - r.pos).abs() - self.side(PartKind::Ridge) / 2.0 - 10.0
        });
        let far = far.fold(f64::MAX, f64::min);
        let ahead = half.min(far);
        let up = |x: f64| axes.under(w, x);
        let high = c.made.h_mm * w.steep();
        let face = [
            [-half, back, s.t],
            [ahead, back, s.t],
            [ahead, back, up(ahead) + 0.8 * high],
            [-half, back, up(-half) + 0.8 * high],
        ];
        j.thing(What::Gusset, Some(s.side), &face, [0.0, k * s.side, 0.0]);
        let leg = rules().steel.weld.leg_mm;
        for x in [-half, ahead] {
            j.seam(leg, [x, back, up(x)], [x, back, up(x) + 0.8 * high]);
        }
        j.seam(leg, [-half, back, s.t], [ahead, back, s.t]);
        if s.front > 0.0 {
            // Under the middle of the rafter, as wide as that at the most.
            const RIB_MM: f64 = 60.0;
            let (x, front) = (s.side / 2.0, back - k * RIB_MM.min(2.0 * wide));
            let top = up(-x);
            let face = [
                [-x, front, s.t],
                [-x, back, s.t],
                [-x, back, top],
                [-x, front, top],
            ];
            j.thing(What::Rib, Some(s.side), &face, [s.side, 0.0, 0.0]);
            j.seam(leg, [-x, front, s.t], [-x, back, s.t]);
            j.seam(leg, [-x, back, s.t], [-x, back, top]);
        }
        Some(())
    }

    fn shoe(&self, kind: JointKind, of: Option<PartKind>) -> Option<Shoe> {
        let lay = self.place.lay;
        let on = |i: usize| Stands::Rafter((lay.narrow[i], lay.bars[i]), (lay.thick, lay.across));
        let what = match kind {
            JointKind::Eaves => on(0),
            JointKind::Beam => on(1),
            JointKind::HipFoot => Stands::Hip,
            _ => Stands::Post,
        };
        Shoe::of(self.place.held(kind, of), what)
    }

    /// The shoe of a hip, or of a valley: that is askew to a beam that goes on on both its sides.
    fn leg_shoe(&self, leg: PartKind) -> Option<Shoe> {
        let askew = leg == PartKind::Valley && !self.place.lay.at_end;
        let what = if askew { Stands::Line } else { Stands::Hip };
        Shoe::of(self.place.own(JointKind::HipFoot, valley(leg)), what)
    }

    /// The plate of a shoe on the concrete, its middle at `at`, with its studs on both sides:
    /// `long` lies along X, or, of one that stands on a line of two studs, across the member. The
    /// part of it under a rafter lies where `front` of Y points.
    fn base(&self, j: &mut Joint3, s: &Shoe, at: P3, front: f64) {
        let (l, w) = (s.long / 2.0, s.wide / 2.0);
        let [below, above] = if front < 0.0 {
            [s.front, 0.0]
        } else {
            [0.0, s.front]
        };
        let lo = [at[0] - l, at[1] - w - below, at[2]];
        let hi = [at[0] + l, at[1] + w + above, at[2] + s.t];
        j.block(What::Base, lo, hi, Some(s.t));
        for [x, y] in s.stud_places() {
            let foot = [at[0] + x, at[1] + y, at[2]];
            let head = add(foot, [0.0, 0.0, s.t + nut(s.d) + 3.0 + STUD_OVER_MM]);
            let deep = rules().steel.studs.deep_mm;
            j.pin(PinKind::Stud, s.d, head, add(foot, [0.0, 0.0, -deep]));
        }
    }

    /// A hip on the corner of the walls, or a valley.
    fn hip_foot(&self, leg: PartKind) -> Option<Detail> {
        let i = *self.of(leg).iter().find(|i| {
            let c = &self.cuts[**i];
            let on = |n: usize| self.place.net.sticks[n].stops.contains(&Stop::Plate);
            c.piece.is_some_and(|q| q.from == 0) && c.stick.is_some_and(on)
        })?;
        let c = &self.cuts[i];
        let w = Way::of(&c.member);
        let x = &self.place.net.sticks[c.stick?];
        let k = x.stops.iter().position(|s| *s == Stop::Plate)?;
        let p = self.place.net.joints[x.nodes[k]];
        let axes = Axes {
            at: p.map(|v| v.round() as i64),
            turn: degrees(w.along),
        };
        let f = &self.place.s.faces[0];
        let out = f.eaves * SQRT_2;
        let up = c.member.tail_mm.map_or(0.0, |t| t[1] as f64);
        let down = as_low(axes.under(&w, -out) + up);
        let reach = [out as i64 + 100, 520, 420, down];
        let s = self.leg_shoe(leg)?;
        let mut j = Joint3::new();
        self.concrete(&mut j, axes, reach);
        let shift = self.place.leg_shift(leg);
        if leg == PartKind::Valley && !self.place.lay.at_end {
            // Along the concrete that goes on on both its sides.
            let on = self.under_valley(p, s.long / 2.0, axes.at);
            let mut own = Joint3::new();
            self.base(&mut own, &s, [0.0; 3], 1.0);
            j.take(own, on, axes);
        } else {
            self.base(&mut j, &s, [shift, 0.0, 0.0], 1.0);
        }
        for bar in s.cast(self.place.lay.bars[0]) {
            for w in bar.line.windows(2) {
                j.pin(PinKind::Bar, bar.d_mm, w[0], w[1]);
            }
        }
        let side = self.side(leg);
        let me = c.made.h_mm * w.steep();
        let half = HIP_SEAT_MM / 2.0;
        let (lo, hi) = (shift - half, shift + half);
        let under = |x: f64| axes.under(&w, x);
        let seat = s.high;
        // Over the plate of a valley that lies askew under it what stands on that goes as far as
        // it does.
        let on_plate = |y: f64| -> [f64; 2] {
            if leg != PartKind::Valley || self.place.lay.at_end {
                return [lo, hi];
            }
            const EDGE_MM: f64 = 5.0;
            let on = self.under_valley(p, s.long / 2.0, axes.at);
            let across = axes.local(on.world(Y));
            let out = y * (side / 2.0 + s.side);
            let far = |k: f64| (k * (s.wide / 2.0 - EDGE_MM) - out * across[1]) / across[0];
            let (a, b) = (far(1.0), far(-1.0));
            [lo.max(a.min(b)), hi.min(a.max(b))]
        };
        // What fills the room between the plate and the seat: a plate as thick as that, or one
        // on the plates upright on both sides.
        let low = if seat >= 3.0 * s.t { seat - s.t } else { s.t };
        if seat - low > 1.0 {
            let of = |y: f64| on_plate(y).map(|x| [x, y * side / 2.0, low]);
            let ([a, b], [d, c]) = (of(-1.0), of(1.0));
            let t = (seat - low).round();
            j.thing(What::Seat, Some(t), &[a, b, c, d], [0.0, 0.0, seat - low]);
        }
        // The plates on both sides stand on that of the shoe. Of steel the hip is welded to them,
        // through timber go bolts: along the grain, row over row, and the plates go on along the
        // hip as far as they do.
        let steep = w.steep();
        let mut ring = Vec::new();
        if s.bolts > 0 {
            let d = s.bolt;
            let b = self.place.lay.over_seat(leg, f.tan_at(0.0), s.bolts, d)?;
            let mut far = hi;
            let mut high = 0.0f64;
            for i in 0..b.columns {
                let x = shift + b.first + along(d) * f64::from(i) / steep;
                far = far.max(x + steel_edge(d));
                for k in 0..b.rows {
                    let z =
                        b.over + (f64::from(k) - f64::from(b.rows - 1) / 2.0) * across(d) * steep;
                    high = high.max(z + steel_edge(d) * steep);
                    self.through(&mut j, d, [x, 0.0, under(x) + z], side / 2.0 + s.side);
                }
            }
            ring.extend([[lo, s.t], [hi, s.t]]);
            if far > hi + 1.0 {
                ring.extend([[hi, under(hi).max(s.t)], [far, under(far)]]);
            }
            ring.extend([[far, under(far) + high], [lo, under(lo) + high]]);
        } else {
            let over = ((seat + (0.55 * me).max(110.0)) / 5.0).ceil() * 5.0;
            ring.extend([[lo, s.t], [hi, s.t], [hi, over], [lo, over]]);
        }
        for y in [1.0, -1.0] {
            let y0 = y * side / 2.0;
            let [a, b] = on_plate(y);
            let at = |x: f64| match x {
                x if x == lo => a,
                x if x == hi => b,
                x => x,
            };
            let mut face: Vec<P3> = ring.iter().map(|p| [at(p[0]), y0, p[1]]).collect();
            if self.timber() && b - a < hi - lo {
                // Over that plate they go on to the bolts, with their lower corners cut.
                face = ring.iter().map(|p| [p[0], y0, p[1]]).collect();
                let cut = [[a, y0, s.t], [b, y0, s.t], [hi, y0, s.t + hi - b]];
                face.splice(0..2, cut);
                face.push([lo, y0, s.t + a - lo]);
                let bare = |p: &P3, q: &P3| (p[0] - q[0]).abs() + (p[2] - q[2]).abs() < 1.0;
                face.dedup_by(|p, q| bare(p, q));
                if bare(&face[0], &face[face.len() - 1]) {
                    face.pop();
                }
            }
            let [lo, hi] = [a, b];
            j.thing(What::Side, Some(s.side), &face, [0.0, y * s.side, 0.0]);
            if !self.timber() {
                let leg = rules().steel.weld.leg_mm;
                let over = ring[2][1];
                j.seam(leg, [lo, y0, under(lo)], [lo, y0, over]);
                j.seam(leg, [hi, y0, under(hi)], [hi, y0, over]);
            }
        }
        let kinds = [leg, PartKind::Plate];
        Some(self.detail((JointKind::HipFoot, valley(leg)), axes, reach, &kinds, j))
    }

    /// The axes of the shoe of a valley over a corner of the walls: along the beam that goes on
    /// there on both sides.
    fn under_valley(&self, p: P3, far: f64, at: [i64; 3]) -> Axes {
        let on = self.place.s.through([p[0], p[1]], far);
        let along_x = on.is_none_or(|u| u.along_x);
        Axes {
            at,
            turn: if along_x { 0 } else { 90 },
        }
    }

    /// The end of a beam under a post on the concrete it goes across: X along that.
    fn girder_end(&self) -> Option<Detail> {
        let c = &self.cuts[*self.of(PartKind::Girder).first()?];
        let x = &self.place.net.sticks[c.stick?];
        let held = self.place.own(JointKind::Beam, Some(PartKind::Girder));
        let s = Shoe::of(held, Stands::Line)?;
        // The end over the outer wall, where there is one: it comes out under the slope there.
        let ends = [0, x.nodes.len() - 1].map(|k| self.place.net.joints[x.nodes[k]]);
        let way = Way::of(&c.member).along;
        let on_wall = |p: &P3| {
            let faces = self.place.s.faces.iter();
            faces.into_iter().any(|f| {
                let across = if f.along_x { p[1] } else { p[0] };
                f.along_x == (way[0].abs() < 0.5) && (across - f.foot).abs() < 1.0
            })
        };
        let p = *ends.iter().find(|p| on_wall(p)).unwrap_or(&ends[0]);
        let axes = Axes {
            at: p.map(|v| v.round() as i64),
            turn: if way[0].abs() < 0.5 { 0 } else { 90 },
        };
        let reach = [330, 330, 420, DOWN_MM];
        let mut j = Joint3::new();
        self.concrete(&mut j, axes, reach);
        self.base(&mut j, &s, [0.0; 3], 1.0);
        let (side, high) = (self.side(PartKind::Girder), self.high(PartKind::Girder));
        let half = s.wide / 2.0;
        // As far over the seat as its bolts need, or half of the beam.
        let d = s.bolt;
        let up = if s.bolts > 0 {
            let rows = f64::from(s.bolts - 1) * across(d);
            edge(d).max(steel_edge(d)) + rows + steel_edge(d)
        } else {
            (0.5 * high).max(60.0)
        };
        for k in [1.0, -1.0] {
            let at = [k * side / 2.0, -half, s.t];
            let ways = [scale(Y, s.wide), scale(Z, up)];
            j.plate(What::Side, at, ways, scale(X, k * s.side), s.side);
            if s.bolts == 0 {
                let leg = rules().steel.weld.leg_mm;
                j.seam(leg, [at[0], -half, s.t], [at[0], -half, s.t + up]);
                j.seam(leg, [at[0], half, s.t], [at[0], half, s.t + up]);
            }
        }
        // Seven diameters from the end of the beam, one over another.
        let q = axes.local(c.member.a.map(|v| v as f64));
        let o = axes.local(c.member.b.map(|v| v as f64));
        let end = if q[1].abs() < o[1].abs() { q[1] } else { o[1] };
        let y = end - end.signum() * along(d);
        for i in 0..s.bolts {
            let z = s.t + edge(d) + f64::from(i) * across(d);
            let far = side / 2.0 + s.side;
            j.bolt(d, [far, y, z], [-far, y, z]);
        }
        let of = Some(PartKind::Girder);
        let kinds = [PartKind::Girder, PartKind::Plate];
        Some(self.detail((JointKind::Beam, of), axes, reach, &kinds, j))
    }

    /// The foot of a post on a beam: what is at the head of one, upside down.
    fn on_girder(&self) -> Option<Detail> {
        let net = self.place.net;
        let all = self.of(PartKind::Post);
        let on = |i: &&usize| {
            let n = self.cuts[**i].stick;
            n.is_some_and(|n| net.on_girders.contains_key(&n))
        };
        let c = &self.cuts[*all.iter().find(on)?];
        let beam = net.on_girders.get(&c.stick?)?;
        let beam = self.cuts.iter().find(|o| o.stick == Some(*beam))?;
        let turn = degrees(Way::of(&beam.member).along);
        let top = beam.member.a[2] as f64 + beam.made.h_mm;
        let axes = Axes {
            at: [c.member.a[0], c.member.a[1], top.round() as i64],
            turn,
        };
        let mut j = Joint3::new();
        let of = (JointKind::PostFoot, PartKind::Girder);
        // The post is turned with the ridge it bears.
        let turned = (c.member.turn_deg? - turn).rem_euclid(180) == 90;
        self.cap(&mut j, of, [0.0; 3], X, 0.0, turned);
        let high = beam.made.h_mm as i64;
        let reach = [330, 330, 300, high + 60];
        let kinds = [PartKind::Post, PartKind::Girder];
        let of = (JointKind::PostFoot, Some(PartKind::Girder));
        Some(self.detail(of, axes, reach, &kinds, j.over_turned()))
    }

    /// A bolt across, along Y, through `half` on both sides of a point.
    fn through(&self, j: &mut Joint3, d: f64, at: P3, half: f64) {
        j.bolt(d, add(at, [0.0, half, 0.0]), add(at, [0.0, -half, 0.0]));
    }

    /// The foot of a post on the concrete.
    fn post_foot(&self, askew: bool) -> Option<Detail> {
        let all = self.of(PartKind::Post);
        let on_wood = |c: &&Cut| {
            let of = &self.place.net.on_girders;
            c.stick.is_some_and(|n| of.contains_key(&n))
        };
        let mut all = all.iter().map(|i| &self.cuts[*i]);
        let c = all.find(|c| c.askew() == askew && !on_wood(c))?;
        let p = c.member.a.map(|v| v as f64);
        let z = p[2] - rules().steel.foot.thick_mm;
        let u = self.beam_at([p[0], p[1], z])?;
        let axes = Axes {
            at: [p[0], p[1], z].map(|v| v.round() as i64),
            turn: if u.along_x { 0 } else { 90 },
        };
        let s = Shoe::of(self.place.foot(askew), Stands::Post)?;
        let reach = [330, 330, 260, DOWN_MM];
        let mut j = Joint3::new();
        self.concrete(&mut j, axes, reach);
        self.base(&mut j, &s, [0.0; 3], 1.0);
        let post = self.place.stands.sections.get(&PartKind::Post)?;
        // What stands on the plate is turned with the post.
        let way = turned(c.member.turn_deg? - axes.turn);
        let ahead = [way[0], way[1], 0.0];
        let aside = cross(Z, ahead);
        let half = post.high / 2.0;
        if self.timber() {
            let wide = post_plates(post, s.wide, askew);
            let columns = post_columns(s.bolts, s.bolt, wide);
            let up = s.t + along(s.bolt) * f64::from(s.bolts / columns) + steel_edge(s.bolt);
            for k in [1.0, -1.0] {
                let at = add(scale(ahead, k * half), scale(aside, -wide / 2.0));
                let ways = [scale(aside, wide), scale(Z, up - s.t)];
                j.plate(
                    What::Side,
                    add(at, scale(Z, s.t)),
                    ways,
                    scale(ahead, k * s.side),
                    s.side,
                );
            }
            let d = s.bolt;
            for k in 0..s.bolts {
                let z = s.t + along(d) * f64::from(1 + k / columns);
                let y = (f64::from(k % columns) - f64::from(columns - 1) / 2.0) * across(d);
                let at = add(scale(aside, y), scale(Z, z));
                let half = half + s.side;
                j.bolt(d, add(at, scale(ahead, half)), add(at, scale(ahead, -half)));
            }
        } else {
            // All around it.
            let leg = rules().steel.weld.leg_mm;
            let at = |x: f64, y: f64| {
                let flat = add(scale(ahead, x * half), scale(aside, y * post.side / 2.0));
                add(flat, scale(Z, s.t))
            };
            for k in [1.0, -1.0] {
                j.seam(leg, at(-1.0, k), at(1.0, k));
                j.seam(leg, at(k, -1.0), at(k, 1.0));
            }
        }
        let of = askew.then_some(PartKind::Hip);
        let kinds = [PartKind::Post];
        Some(self.detail((JointKind::PostFoot, of), axes, reach, &kinds, j))
    }

    /// A rafter over a purlin, right where a post bears that.
    fn on_purlin(&self, of: Option<PartKind>) -> Option<Detail> {
        let (i, t) = self.typical(Stop::Purlin, of)?;
        let c = &self.cuts[i];
        let x = &self.place.net.sticks[c.stick?];
        let f = &self.place.s.faces[x.face?];
        let p = f.at(x.s, t);
        let purlin = self.place.stands.sections.get(&PartKind::Purlin)?;
        let top = self.place.top_at(f, t, purlin.side, true);
        let axes = Axes {
            at: [p[0], p[1], top].map(|v| v.round() as i64),
            turn: degrees(Way::of(&c.member).along),
        };
        let down = purlin.high as i64 + 280;
        let reach = [330, 330, 300, down];
        let mut j = Joint3::new();
        let side = c.made.b_mm * f64::from(c.made.n);
        if self.timber() {
            let a = bracket(self.place.held(JointKind::Middle, of))?;
            let cut = self.place.lay.cut(purlin.side, f.tan_at(t - 1.0), true);
            let mid = -purlin.side / 2.0 + (cut / 2.0).max(a.wide / 2.0 + 5.0);
            self.pair(&mut j, &a, [mid, 0.0, 0.0], side, self.inner(axes, f, x.s));
        } else {
            self.cleat(&mut j, axes, &Way::of(&c.member), c, purlin.side);
        }
        let n = c.stick?;
        let k = x.at.iter().position(|v| (v - t).abs() < 1.0)?;
        if let Some(post) = self.post_at(n, k) {
            let joint = self.place.net.joins(post);
            let kind = if joint {
                JointKind::Splice
            } else {
                JointKind::PostTop
            };
            let from = j.things.len();
            self.cap(
                &mut j,
                (kind, PartKind::Purlin),
                [0.0, 0.0, -purlin.high],
                Y,
                0.0,
                false,
            );
            j.of_next(from, kind);
        }
        let kinds = [
            PartKind::Rafter,
            PartKind::Jack,
            PartKind::Edge,
            PartKind::Purlin,
            PartKind::Post,
        ];
        Some(self.detail((JointKind::Middle, of), axes, reach, &kinds, j))
    }

    /// A short steel angle on a steel purlin with the web of the rafter welded to it: at the edge
    /// of the purlin the rafter lies on, for it is the nearest to it there.
    fn cleat(&self, j: &mut Joint3, axes: Axes, w: &Way, c: &Cut, under: f64) {
        const LONG_MM: f64 = 60.0;
        // So much of the web at least stands before its leg at the other end too.
        const OVER_MM: f64 = 12.0;
        let k = back_of(&c.member);
        let back = k * c.made.b_mm * f64::from(c.made.n) / 2.0;
        let (lo, hi) = (-under / 2.0, -under / 2.0 + LONG_MM.min(under));
        let sizes = &rules().steel.cleat;
        let far = axes.under(w, hi) + OVER_MM;
        let Some([wide, thick]) = sizes.iter().find(|s| s[0] >= far).or(sizes.last()) else {
            return;
        };
        // One leg upright at the web, the other one on the purlin, from that on.
        for (top, near, far) in [(*wide, 0.0, *thick), (*thick, *thick, *wide)] {
            let (a, b) = (back + k * near, back + k * far);
            let (from, to) = ([lo, a.min(b), 0.0], [hi, a.max(b), top]);
            j.block(What::Cleat, from, to, Some(*thick));
        }
        let leg = rules().steel.weld.leg_mm;
        for x in [lo, hi] {
            let low = axes.under(w, x).max(0.0);
            if low < *wide {
                j.seam(leg, [x, back, low], [x, back, *wide]);
            }
            j.seam(leg, [x, back, 0.0], [x, back + k * wide, 0.0]);
        }
    }

    /// The head of a post under a member that goes along `way`, `tan` steep, its underside over
    /// the middle of the post at `at`; or under two pieces of it that meet there.
    /// The deeper side of the post goes along the member, or across it where it is `turned`.
    fn cap(
        &self,
        j: &mut Joint3,
        (kind, on): (JointKind, PartKind),
        at: P3,
        way: P3,
        tan: f64,
        turned: bool,
    ) {
        let held = self.place.held(kind, Some(on));
        let post = &self.place.stands.sections[&PartKind::Post];
        let mut post = post.clone();
        if turned {
            (post.high, post.side) = (post.side, post.high);
        }
        let side_way = cross(Z, way);
        let steep = (1.0 + tan * tan).sqrt();
        let point = |x: f64, y: f64, z: f64| {
            add(
                add(at, scale(way, x)),
                add(scale(side_way, y), scale(Z, x * tan + z)),
            )
        };
        if let Some(a) = bracket(held) {
            // Under the member, on both sides of the post.
            for k in [1.0, -1.0] {
                let out = scale(way, k);
                let corner = add(at, scale(way, k * post.high / 2.0));
                j.angle(&a, corner, side_way, [neg(Z), out], [out, neg(Z)]);
            }
            return;
        }
        let weld = held.iter().any(|f| matches!(f, Fix::Weld { .. }));
        if weld {
            let half = self.side(on) / 2.0;
            // Under a hip no wider than that: rafters may end right beside it.
            let y = match on {
                PartKind::Hip | PartKind::Valley => (post.side / 2.0 + 5.0).max(half - 10.0),
                _ => half.max(post.side / 2.0) + 10.0,
            };
            let x = post.high / 2.0 + 10.0;
            let down = HEAD_MM * steep;
            let face = [
                point(-x, -y, 0.0),
                point(x, -y, 0.0),
                point(x, y, 0.0),
                point(-x, y, 0.0),
            ];
            j.thing(What::Cap, Some(HEAD_MM), &face, [0.0, 0.0, -down]);
            let leg = rules().steel.weld.leg_mm;
            let half = half.min(y);
            for k in [1.0, -1.0] {
                j.seam(leg, point(-x, k * half, 0.0), point(x, k * half, 0.0));
                let (h, s) = (post.high / 2.0, post.side / 2.0);
                j.seam(leg, point(-h, k * s, -down), point(h, k * s, -down));
                j.seam(leg, point(k * h, -s, -down), point(k * h, s, -down));
            }
            return;
        }
        let Some(Fix::Cap {
            n,
            d_mm,
            long_mm,
            wide_mm,
            t_mm,
            side_mm,
        }) = held.iter().find(|f| matches!(f, Fix::Cap { .. })).copied()
        else {
            return;
        };
        let down = t_mm * steep;
        // As long along the member, seen from above.
        let half = long_mm / 2.0 / steep;
        let w = wide_mm / 2.0;
        let face = [
            point(-half, -w, 0.0),
            point(half, -w, 0.0),
            point(half, w, 0.0),
            point(-half, w, 0.0),
        ];
        j.thing(What::Cap, Some(t_mm), &face, [0.0, 0.0, -down]);
        // Over it two bolts one beside another along the grain of the member, or one in each of
        // the two pieces that far from its end; under it one over another along that of the
        // post; four and more in two rows.
        let d = d_mm;
        let apart = if kind == JointKind::Splice {
            2.0 * along(d)
        } else {
            along(d)
        };
        let rows = n.div_ceil(2).max(1);
        let reach = cap_reach(d, kind == JointKind::Splice);
        // Across the member, seen upright.
        let up = |z: f64| z * steep;
        let high = up(edge(d) + steel_edge(d) + across(d) * f64::from(rows - 1));
        let borne = self.side(on) / 2.0;
        // In the post one over another along it, in two columns where it is wide enough.
        let columns = post_columns(n, d, post.high);
        // Its head slants under a hip: over one of the two columns there is less of it.
        let less = across(d) / 2.0 * f64::from(columns - 1) * tan;
        let deep = along(d) * f64::from(n / columns) + less;
        for k in [1.0, -1.0] {
            let y = k * borne;
            let face = [
                point(-reach, y, 0.0),
                point(reach, y, 0.0),
                point(reach, y, high),
                point(-reach, y, high),
            ];
            j.thing(
                What::Side,
                Some(side_mm),
                &face,
                scale(side_way, k * side_mm),
            );
            let y = k * post.side / 2.0;
            let x = (post.high / 2.0 - 10.0).min(35.0 + across(d) / 2.0 * f64::from(columns - 1));
            let low = down + deep + steel_edge(d);
            let face = [
                point(-x, y, -down),
                point(x, y, -down),
                add(
                    add(at, scale(way, x)),
                    add(scale(side_way, y), scale(Z, -low)),
                ),
                add(
                    add(at, scale(way, -x)),
                    add(scale(side_way, y), scale(Z, -low)),
                ),
            ];
            j.thing(
                What::Side,
                Some(side_mm),
                &face,
                scale(side_way, k * side_mm),
            );
        }
        for i in 0..n {
            let column = f64::from(i % columns) - f64::from(columns - 1) / 2.0;
            let k = f64::from(i % 2) - 0.5;
            let half = borne + side_mm;
            let z = up(edge(d) + (f64::from(i / 2)) * across(d));
            j.bolt(d, point(k * apart, half, z), point(k * apart, -half, z));
            let half = post.side / 2.0 + side_mm;
            let z = -down - less - along(d) * f64::from(1 + i / columns);
            let at = add(at, add(scale(way, column * across(d)), scale(Z, z)));
            j.bolt(
                d,
                add(at, scale(side_way, half)),
                add(at, scale(side_way, -half)),
            );
        }
    }

    /// The head of a post under a hip, or under the ridge.
    fn under(&self, on: PartKind) -> Option<Detail> {
        let net = self.place.net;
        let i = *self.of(PartKind::Post).iter().find(|i| {
            let n = self.cuts[**i].stick;
            n.is_some_and(|n| net.borne(n).is_some_and(|b| b.0 == on) && !net.joins(n))
        })?;
        let c = &self.cuts[i];
        let (_, stick, k) = net.borne(c.stick?)?;
        let p = c.member.b.map(|v| v as f64);
        // The piece of the borne member that is over it.
        let over = self.cuts.iter().find(|o| {
            o.stick == Some(stick) && o.piece.is_some_and(|q| q.from <= k && k <= q.to)
        })?;
        let w = Way::of(&over.member);
        let probe = Axes {
            at: c.member.b,
            turn: degrees(w.along),
        };
        let z = p[2] + probe.under(&w, 0.0);
        let axes = Axes {
            at: [p[0], p[1], z].map(|v| v.round() as i64),
            turn: probe.turn,
        };
        let [back, ahead] = self.past_rafters(axes, [330, 330]);
        let reach = [back, ahead, 300, 320];
        let mut j = Joint3::new();
        self.cap(&mut j, (JointKind::PostTop, on), [0.0; 3], X, w.tan, false);
        let kinds = [
            PartKind::Post,
            on,
            PartKind::Rafter,
            PartKind::Jack,
            PartKind::Edge,
        ];
        Some(self.detail((JointKind::PostTop, Some(on)), axes, reach, &kinds, j))
    }

    /// The head of a post two pieces of a level beam meet on.
    fn met(&self, held: &Joint) -> Option<Detail> {
        let net = self.place.net;
        let on = held.of?;
        let i = *self.of(PartKind::Post).iter().find(|i| {
            let n = self.cuts[**i].stick;
            n.is_some_and(|n| net.borne(n).is_some_and(|b| b.0 == on) && net.joins(n))
        })?;
        let c = &self.cuts[i];
        let (_, stick, _) = net.borne(c.stick?)?;
        let over = self.cuts.iter().find(|o| o.stick == Some(stick))?;
        let axes = Axes {
            at: over.member.b,
            turn: degrees(Way::of(&over.member).along),
        };
        let down = self.high(on) as i64;
        let [back, ahead] = self.past_rafters(axes, [430, 430]);
        let reach = [back, ahead, 300, 320.max(down)];
        let mut j = Joint3::new();
        self.cap(&mut j, (JointKind::Splice, on), [0.0; 3], X, 0.0, false);
        let kinds = [
            PartKind::Post,
            on,
            PartKind::Rafter,
            PartKind::Jack,
            PartKind::Edge,
        ];
        Some(self.detail((JointKind::Splice, held.of), axes, reach, &kinds, j))
    }

    /// Two rafters at the ridge.
    fn at_ridge(&self, of: Option<PartKind>) -> Option<Detail> {
        let s = self.place.s;
        if s.kind == RoofKind::Shed {
            return None;
        }
        // The one nearest to the middle of the longest ridge.
        let long = |r: &&Top| r.hi - r.lo;
        let r = s.ridges.iter().min_by(|a, b| long(b).total_cmp(&long(a)))?;
        let mid = (r.lo + r.hi) / 2.0;
        let all = self.of(of.unwrap_or(PartKind::Rafter));
        let last = |i: &&usize| {
            let c = &self.cuts[**i];
            let (Some(n), Some(q)) = (c.stick, c.piece) else {
                return false;
            };
            let x = &self.place.net.sticks[n];
            let on = s.whole || x.face.is_some_and(|i| r.faces.contains(&i));
            q.to + 1 == x.nodes.len() && on
        };
        let far = |i: &usize| {
            let n = self.cuts[*i].stick.unwrap_or(0);
            (self.place.net.sticks[n].s - mid).abs()
        };
        // The one it meets there on the other side of the ridge: over wings a short one from a valley
        // may, and right by the end of a ridge there may be none.
        let other = |i: &usize| {
            let on = |c: &Cut| c.stick.map(|n| &self.place.net.sticks[n]);
            let x = on(&self.cuts[*i])?;
            let there = |c: &&Cut| {
                let of = matches!(c.kind, PartKind::Rafter | PartKind::Edge | PartKind::Jack);
                let same = |y: &super::net::Stick| {
                    let on = y.face.is_some_and(|i| r.faces.contains(&i));
                    let level = y.face.is_some_and(|i| s.faces[i].is_level(y.s));
                    y.face != x.face && on && level && (y.s - x.s).abs() < 1.0
                };
                of && on(c).is_some_and(same)
            };
            self.cuts.iter().find(there).map(|c| c.kind)
        };
        let all: Vec<usize> = all.iter().filter(last).copied().collect();
        let i = *all.iter().min_by(|a, b| {
            let alone = [a, b].map(|i| other(i).is_none());
            let near = far(a).total_cmp(&far(b)).then(a.cmp(b));
            alone[0].cmp(&alone[1]).then(near)
        })?;
        let other = other(&i);
        let c = &self.cuts[i];
        let w = Way::of(&c.member);
        let n = c.stick?;
        let f = &s.faces[self.place.net.sticks[n].face?];
        let top = self.place.under(f, r.deep);
        let p = f.at(self.place.net.sticks[n].s, r.deep);
        let axes = Axes {
            at: [p[0], p[1], top].map(|v| v.round() as i64),
            turn: degrees(w.along),
        };
        let side = c.made.b_mm * f64::from(c.made.n);
        let board = self.side(PartKind::Ridge);
        let held = self.place.held(JointKind::Ridge, of);
        let covers = held.iter().find_map(|f| match f {
            Fix::Covers { long_mm, .. } => Some(*long_mm / 2.0),
            _ => None,
        });
        let far = covers.map_or(330, |l| (l + board / 2.0) as i64 + 130);
        let reach = [far, far, 280, 500];
        let mut j = Joint3::new();
        let high = c.made.h_mm * w.steep();
        if !self.timber() {
            let leg = rules().steel.weld.leg_mm;
            for k in [1.0, -1.0] {
                let x = k * board / 2.0;
                let z = axes.under(&w, -board / 2.0);
                // As far down as the side of the ridge goes.
                let low = z.max(z + high - self.high(PartKind::Ridge));
                for y in [side / 2.0, -side / 2.0] {
                    j.seam(leg, [x, y, low], [x, y, z + high]);
                }
            }
        } else if covers.is_none() {
            let a = bracket(held)?;
            // In the middle of what the end of the rafter and the side of the ridge share.
            let low = axes.under(&w, -board / 2.0);
            let [z0, z1] = upright(w.tan, c.made.h_mm, self.high(PartKind::Ridge), a.leg);
            let inner = self.inner(axes, f, self.place.net.sticks[n].s);
            self.on_side(
                &mut j,
                &a,
                [-board / 2.0, side, low + (z0 + z1) / 2.0],
                inner,
            );
            let from = j.things.len();
            let pins = j.pins.len();
            // The same on the other side of the ridge.
            let turn = |p: P3| [-p[0], p[1], p[2]];
            let (from, pins) = other.map_or((0, 0), |_| (from, pins));
            for t in 0..from {
                let o = j.things[t].clone();
                j.things.push(Thing {
                    face: o.face.iter().map(|p| turn(*p)).collect(),
                    by: turn(o.by),
                    ..o
                });
            }
            for t in 0..pins {
                let o = j.pins[t];
                j.pins.push(Pin {
                    a: turn(o.a),
                    b: turn(o.b),
                    ..o
                });
            }
        } else {
            let inner = self.inner(axes, f, self.place.net.sticks[n].s);
            self.ridge_covers(&mut j, held, w.tan, [side, high], inner)?;
        }
        let mut axes = axes;
        if let Some(z) = s.at_ridge.on {
            // From the top of the concrete under it, as the others over that are told.
            let up = axes.at[2] as f64 - z;
            axes.at[2] = z.round() as i64;
            j = j.lifted(up);
            self.concrete(&mut j, axes, reach);
            self.studs(&mut j, axes, reach);
        }
        let kinds = [
            PartKind::Rafter,
            PartKind::Edge,
            PartKind::Ridge,
            PartKind::Plate,
            other.unwrap_or(PartKind::Rafter),
        ];
        Some(self.detail((JointKind::Ridge, of), axes, reach, &kinds, j))
    }

    /// Angles that hold the end of a member along X at an upright face at `x`: on both sides of
    /// it, `side` thick, one over another about the middle `z`; one alone on its `inner` side.
    fn on_side(&self, j: &mut Joint3, a: &Bracket, [x, side, z]: P3, inner: f64) {
        let each = a.n.div_ceil(2);
        for y in [inner, -inner].into_iter().take(a.n as usize) {
            for i in 0..each {
                let up = (f64::from(i) - f64::from(each - 1) / 2.0) * a.wide;
                let corner = [x, y * side / 2.0, z + up];
                let out = scale(Y, y);
                j.angle(a, corner, Z, [neg(X), out], [out, neg(X)]);
            }
        }
    }

    /// The boards on both sides of two rafters under the ridge board, or over the beam both lie
    /// on, cut along the slopes.
    fn ridge_covers(
        &self,
        j: &mut Joint3,
        held: &[Fix],
        tan: f64,
        [side, high]: [f64; 2],
        inner: f64,
    ) -> Option<()> {
        let Some(Fix::Covers {
            bolts,
            t_mm: t,
            high_mm: wide,
            long_mm,
            ..
        }) = held
            .iter()
            .find(|f| matches!(f, Fix::Covers { .. }))
            .copied()
        else {
            return None;
        };
        let between = self.place.ridge_between();
        let ridge = self.place.stands.sections.get(&PartKind::Ridge);
        let gap = if between {
            ridge.map_or(0.0, |r| r.side / 2.0)
        } else {
            0.0
        };
        // Under the board, or over the beam.
        let low = self
            .place
            .lay
            .at_ridge(tan, ridge, !between)
            .low(&bolts, wide)?;
        let half = long_mm / 2.0 + gap;
        // No higher than ten millimetres under the battens.
        let roof = |x: f64| high - 10.0 - x * tan;
        let top = low + wide;
        let cut = ((high - 10.0 - top) / tan.max(0.01)).clamp(0.0, half);
        let end = roof(half).min(top);
        let right = [[half, low], [half, end], [cut, top]];
        let mut ring: Vec<[f64; 2]> = right.to_vec();
        ring.extend(right.iter().rev().map(|p| [-p[0], p[1]]));
        ring.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.5);
        for y in [1.0, -1.0] {
            let y0 = y * side / 2.0;
            let face: Vec<P3> = ring.iter().map(|p| [p[0], y0, p[1]]).collect();
            j.thing(What::Board, Some(t), &face, [0.0, y * t, 0.0]);
        }
        for k in [1.0, -1.0] {
            for [x, z] in places(&bolts) {
                let at = [k * (gap + x), 0.0, low + wide / 2.0 + z];
                self.through(j, bolts.d_mm, at, side / 2.0 + t);
            }
        }
        if let (false, Some(a)) = (between, bracket(held)) {
            // The boards are over the beam: an angle on the outer side of each.
            self.pair(j, &a, [0.0, 0.0, 0.0], side + 2.0 * t, inner);
        }
        Some(())
    }

    /// What carries the eaves of a gable over its last rafters: X goes out of the house.
    fn gable(&self) -> Option<Detail> {
        let b = self.batten;
        let e = b.ends.as_ref()?;
        // Where the bays are as wide as those they are worked out for.
        let edges = self.of(PartKind::Edge);
        let far = |i: &&usize| {
            let own = self.cuts[**i].stick.map(|n| self.inwards(n));
            let last = own.and_then(|v| v.get(e.back.max(1) - 1).copied());
            last.is_some_and(|v| (v - e.back as f64 * e.bay).abs() < 1.0)
        };
        let c = &self.cuts[*edges.iter().find(far).or(edges.first())?];
        let w = Way::of(&c.member);
        let x = &self.place.net.sticks[c.stick?];
        let bays = self.inwards(c.stick?);
        let f = &self.place.s.faces[x.face?];
        let out = if x.s < (f.from + f.to) / 2.0 {
            -1.0
        } else {
            1.0
        };
        let way = if f.along_x { [out, 0.0] } else { [0.0, out] };
        // Along the underside of the rafter from its lower end, and out of it: its battens lie
        // on its upper side, that begins farther up.
        let (steep, high) = (w.steep(), c.made.h_mm);
        let start = high * w.tan;
        let rows = batten_places(w.long * steep, b.step, b.of.side);
        let row = *rows.get(rows.len() / 2)?;
        let flat = |u: f64, n: f64| (u - n * w.tan) / steep;
        let zero = flat(start + row + e.of.side / 2.0, high + e.of.high / 2.0);
        let axes = Axes {
            at: w.at(zero, 0.0, zero * w.tan).map(|v| v.round() as i64),
            turn: degrees(way),
        };
        let up_y = way[0] * w.along[1] - way[1] * w.along[0];
        let on = |x: f64, u: f64, n: f64| {
            let y = flat(u, n) - zero;
            [x, up_y * y, (u * w.tan + n) / steep - zero * w.tan]
        };
        let side = ((b.step + e.of.side / 2.0 + 20.0) / steep).min(450.0);
        // Over a house that is no rectangle the bays there are not all alike.
        let back = |k: usize| match k.checked_sub(1).and_then(|i| bays.get(i)) {
            Some(v) if !self.place.s.whole => *v,
            _ => k as f64 * e.bay,
        };
        let arm = back(e.back);
        let rake = e.long - e.back as f64 * e.bay;
        const BACK_MM: f64 = 330.0;
        let reach = [arm + BACK_MM, rake + 60.0, side, side * w.tan + 80.0].map(|v| v as i64);
        let mut j = Joint3::new();
        let held = self.place.held(JointKind::Batten, Some(PartKind::Lookout));
        let own = b.wider();
        let near = |r: &&f64| ((**r - row) / steep).abs() < side;
        let inside = &self.place.stands.sections.get(&PartKind::Rafter)?.made;
        for r in rows.iter().filter(near) {
            // From `x0` as far as `x1`, its underside on the rafters.
            let mid = start + r + b.of.side / 2.0;
            let stick = |j: &mut Joint3, what: What, p: &Profile, x: [f64; 2]| {
                for ring in outlines(&p.made) {
                    let face: Vec<P3> = ring
                        .iter()
                        .map(|[y, z]| on(x[0], mid + y, high + z))
                        .collect();
                    j.thing(what, None, &face, [x[1] - x[0], 0.0, 0.0]);
                }
            };
            if own {
                stick(&mut j, What::Batten, &b.of, [-arm - BACK_MM - 50.0, -arm]);
                stick(&mut j, What::Lookout, &e.of, [-arm, rake]);
            } else {
                stick(&mut j, What::Batten, &b.of, [-arm - BACK_MM - 50.0, rake]);
            }
            for k in 0..=e.back {
                let at = -back(k);
                let of = if k == 0 { &c.made } else { inside };
                self.held_down(
                    &mut j,
                    held,
                    at,
                    of,
                    &|x, y, n| on(x, mid + y, high + n),
                    &e.of,
                );
            }
        }
        // The board along their ends: its upper edge is that of the battens.
        let barge = e.barge.as_ref()?;
        let (thick, deep) = (barge.side, barge.high);
        let (lo, hi) = (
            row + start - 1.5 * side * steep,
            row + start + 1.5 * side * steep,
        );
        for ring in outlines(&barge.made) {
            let at = |u: f64| -> Vec<P3> {
                let over = high + e.of.high - deep;
                ring.iter()
                    .map(|[y, z]| on(rake + thick / 2.0 + y, u, over + z))
                    .collect()
            };
            let (a, b) = (at(lo), at(hi));
            let by = [0, 1, 2].map(|k| b[0][k] - a[0][k]);
            j.thing(What::Barge, None, &a, by);
        }
        let of = Some(PartKind::Lookout);
        let kinds = [PartKind::Edge, PartKind::Rafter];
        Some(self.detail((JointKind::Batten, of), axes, reach, &kinds, j))
    }

    /// What holds a board of the eaves of a gable on a rafter whose middle is at `x`: `on` tells
    /// the point so far out, so far from the middle of the board and so high over the rafter.
    fn held_down(
        &self,
        j: &mut Joint3,
        held: &[Fix],
        x: f64,
        rafter: &Made,
        on: &dyn Fn(f64, f64, f64) -> P3,
        of: &Profile,
    ) {
        for f in held {
            match *f {
                Fix::Nails { n, d_mm, l_mm } | Fix::Screws { n, d_mm, l_mm } => {
                    let what = match f {
                        Fix::Nails { .. } => PinKind::Nail,
                        _ => PinKind::Screw,
                    };
                    // In two rows across the board, or three, no nearer to an edge than four of
                    // them; into the middles of the outer boards of the rafter, never between two
                    // of them.
                    let out = (of.side / 2.0 - 4.0 * d_mm).min(50.0);
                    let rows: &[f64] = if n > 4 {
                        &[1.0, 0.0, -1.0]
                    } else {
                        &[1.0, -1.0]
                    };
                    let far = match rafter.n {
                        1 if n == 1 => 0.0,
                        1 => 2.25 * d_mm,
                        boards => rafter.b_mm * f64::from(boards - 1) / 2.0,
                    };
                    for i in 0..n {
                        let row = i as usize % rows.len();
                        let y = if n == 1 { 0.0 } else { rows[row] * out };
                        // The second time in a row on its other side.
                        let other = (row + i as usize / rows.len()) % 2 == 1;
                        let at = x + if other { -far } else { far };
                        let head = on(at, y, of.high);
                        j.pin(what, d_mm, head, on(at, y, of.high - l_mm));
                    }
                }
                Fix::Weld { leg_mm, .. } => {
                    let half = rafter.b_mm * f64::from(rafter.n) / 2.0;
                    for y in [-of.side / 2.0, of.side / 2.0] {
                        j.seam(leg_mm, on(x - half, y, 0.0), on(x + half, y, 0.0));
                    }
                }
                _ => {}
            }
        }
    }

    /// The tops of two hips at the end of the ridge.
    fn hip_top(&self) -> Option<Detail> {
        let s = self.place.s;
        if self.timber() && !s.whole {
            return self.plates_at(false);
        }
        let hips = self.of(PartKind::Hip);
        let i = *hips.iter().find(|i| {
            let c = &self.cuts[**i];
            let last = |n: usize| self.place.net.sticks[n].nodes.len();
            let top = matches!((c.stick, c.piece), (Some(n), Some(q)) if q.to + 1 == last(n));
            // One of the section of its kind.
            let own = c.made.b_mm * f64::from(c.made.n) == self.side(PartKind::Hip);
            top && own && c.member.ends[1] == End::Point
        })?;
        let c = &self.cuts[i];
        let w = Way::of(&c.member);
        let p = c.member.b.map(|v| v as f64);
        // The ridge it holds.
        let of = &s.creases[self.place.net.sticks[c.stick?].on];
        let q = along_crease(of, of.to);
        let r = s.ridges.iter().find(|r| {
            let (along, aside) = if r.along_x {
                (q[0], q[1])
            } else {
                (q[1], q[0])
            };
            let end = (along - r.lo).abs().min((along - r.hi).abs());
            (aside - r.pos).abs() + end < 1.0
        })?;
        let f = &s.faces[0];
        let top = self.place.under(f, r.deep);
        // Along the ridge, away from the hips; over a square along one of its sides.
        let mid = (r.lo + r.hi) / 2.0;
        let turn = match (
            r.along_x,
            r.along_x && p[0] <= mid || !r.along_x && p[1] <= mid,
        ) {
            (true, true) => 0,
            (true, false) => 180,
            (false, true) => 90,
            (false, false) => 270,
        };
        let axes = Axes {
            at: [p[0], p[1], top].map(|v| v.round() as i64),
            turn,
        };
        let mut reach = [400, 330, 400, 600];
        let mut j = Joint3::new();
        let has_ridge = r.hi - r.lo > 1.0;
        let hip = self.side(PartKind::Hip);
        let board = if has_ridge {
            self.side(PartKind::Ridge)
        } else {
            0.0
        };
        let under = |x: f64| {
            let r = -x * SQRT_2;
            c.member.b[2] as f64 - axes.at[2] as f64 - r * along_hip(f.tan)
        };
        let high = c.made.h_mm * w.steep();
        if !self.timber() {
            let leg = rules().steel.weld.leg_mm;
            for y in [1.0, -1.0] {
                // Up the edges where a hip meets the other one and the ridge.
                let x = -hip * FRAC_1_SQRT_2;
                j.seam(leg, [x, 0.0, under(x)], [x, 0.0, under(x) + high]);
                let at = [0.0, y * hip * FRAC_1_SQRT_2];
                j.seam(
                    leg,
                    [at[0], at[1], under(0.0)],
                    [at[0], at[1], under(0.0) + high],
                );
            }
            let kinds = [PartKind::Hip, PartKind::Ridge];
            return Some(self.detail((JointKind::HipTop, None), axes, reach, &kinds, j));
        }
        let Some(Fix::Bent {
            hip: bolts,
            t_mm: t,
            high_mm,
            long_mm,
            shelf,
            ridge: on_ridge,
            ..
        }) = self
            .place
            .held(JointKind::HipTop, None)
            .iter()
            .find(|f| matches!(f, Fix::Bent { .. }))
            .copied()
        else {
            return None;
        };
        let k = FRAC_1_SQRT_2;
        let tan = along_hip(f.tan);
        let steep = w.steep();
        let (cos, sin) = (1.0 / steep, tan / steep);
        // The axis of a hip at the top.
        let axis = under(0.0) + high / 2.0;
        // A point of a hip that goes down along `u` in plan: so far down along its axis, so far
        // over that, so far to a side of it.
        let on_hip = |u: P3, down: f64, over: f64, aside: P3| {
            let flat = down * cos + over * sin;
            let up = [0.0, 0.0, axis - down * sin + over * cos];
            add(add(scale(u, flat), up), aside)
        };
        // A plate on the side `out` of it, from the upright seam so far down in plan: about its
        // axis, or up from the shelf under it, or down from the one over it.
        let low = match shelf {
            Some(s) if s.on_hips => c.made.h_mm / 2.0 + s.t_mm - high_mm,
            Some(s) => -c.made.h_mm / 2.0 - s.t_mm,
            None => -high_mm / 2.0,
        };
        let strip = |j: &mut Joint3, u: P3, out: P3, seam: f64| {
            let side = scale(out, hip / 2.0);
            let start = |over: f64| on_hip(u, (seam - over * sin) / cos, over, side);
            // Both its ends are upright.
            let end = |over: f64| on_hip(u, long_mm - over * tan, over, side);
            let up = low + high_mm;
            let face = [start(low), end(low), end(up), start(up)];
            j.thing(What::Bent, Some(t), &face, scale(out, t));
            [start(low), start(up)]
        };
        // The ways of the hips down from the top: two of them, or four over a square.
        let ways: Vec<P3> = if has_ridge {
            vec![[-k, k, 0.0], [-k, -k, 0.0]]
        } else {
            vec![[-k, k, 0.0], [-k, -k, 0.0], [k, -k, 0.0], [k, k, 0.0]]
        };
        let far = (long_mm * cos * k) as i64 + 90;
        reach[..3].fill(far);
        let count = ways.len();
        // Between two hips at a right angle: along the side of one, and back along the other.
        let pairs: Vec<(P3, P3)> = if has_ridge {
            vec![(ways[0], ways[1])]
        } else {
            (0..4).map(|i| (ways[i], ways[(i + 1) % count])).collect()
        };
        let leg = rules().steel.foot.leg_mm;
        for (u, v) in pairs {
            let [a, b] = strip(&mut j, u, v, hip / 2.0);
            // Up to the other one.
            strip(&mut j, v, u, hip / 2.0 + t);
            j.seam(leg, a, b);
        }
        if let Some(r_on) = on_ridge {
            let on = board / 2.0;
            // The outer side of a hip goes on straight until it comes to that of the ridge; the
            // plates meet by their inner edges.
            let mitre = 0.42 * t;
            let (bend, seam) = (hip * k - on + mitre, on / k - hip / 2.0 + mitre);
            let length = r.hi - r.lo;
            let through = r_on.long_mm >= length - 1.0;
            // On a short ridge the plates go on to the hips at its other end; over one that is
            // hardly there those of the hips meet each other.
            let end = if through { length - bend } else { r_on.long_mm };
            let alone = end - bend < 20.0;
            let seam = if alone {
                hip / 2.0 - length * k + mitre
            } else {
                seam
            };
            reach[1] = if through {
                (length / 2.0) as i64 + 40
            } else {
                (end as i64 + 90).min((length / 2.0) as i64)
            };
            let [_, mid] = self
                .place
                .lay
                .tops(f.tan, self.place.stands.sections.get(&PartKind::Ridge));
            let rows = r_on.bolts.rows_mm / 2.0 + steel_edge(r_on.bolts.d_mm);
            let half = self.high(PartKind::Ridge) / 2.0;
            if let Some(s) = r_on.shelf {
                // Over the ridge and the plates on its sides, or under them.
                let z = if s.on_hips { mid - half } else { mid + half };
                let low = if s.on_hips { z - s.t_mm } else { z };
                let from = bend.max(2.0);
                let far = from + s.long_mm;
                let (a, b) = ([from, -on - t, low], [far, on + t, low + s.t_mm]);
                j.block(What::Shelf, a, b, Some(s.t_mm));
                for y in [on + t, -on - t] {
                    j.seam(leg, [from, y, z], [far, y, z]);
                }
            }
            for y in [1.0, -1.0] {
                let [a, b] = strip(&mut j, [-k, y * k, 0.0], [k, y * k, 0.0], seam);
                j.seam(leg, a, b);
                if alone {
                    continue;
                }
                let (mut lo, mut hi) = (a[2].min(mid - rows), b[2].max(mid + rows));
                match r_on.shelf {
                    Some(s) if s.on_hips => lo = mid - half,
                    Some(_) => hi = mid + half,
                    None => {}
                }
                let face = [
                    [bend, y * on, lo],
                    [end, y * on, lo],
                    [end, y * on, hi],
                    [bend, y * on, hi],
                ];
                j.thing(What::Bent, Some(t), &face, [0.0, y * t, 0.0]);
            }
            for [x, z] in places(&r_on.bolts) {
                self.through(&mut j, r_on.bolts.d_mm, [x, 0.0, mid + z], on + t);
            }
        }
        for u in ways {
            let aside = cross(Z, u);
            if let Some(s) = shelf {
                // Between the plates, under the hip or over it.
                let from = hip_shelf(hip, c.made.h_mm, tan, s.on_hips);
                let half = scale(aside, hip / 2.0);
                let way = if s.on_hips { 1.0 } else { -1.0 };
                let on = way * c.made.h_mm / 2.0;
                let at = |x: f64, side: P3| on_hip(u, x, on, side);
                let far = from + s.long_mm;
                let face = [
                    at(from, half),
                    at(far, half),
                    at(far, neg(half)),
                    at(from, neg(half)),
                ];
                let by = scale([u[0] * sin, u[1] * sin, cos], way * s.t_mm);
                j.thing(What::Shelf, Some(s.t_mm), &face, by);
                for side in [half, neg(half)] {
                    j.seam(leg, at(from, side), at(far, side));
                }
            }
            for [x, z] in places(&bolts) {
                // One right over another.
                let (x, half) = (x - z * tan, scale(aside, hip / 2.0 + t));
                j.bolt(
                    bolts.d_mm,
                    on_hip(u, x, z, half),
                    on_hip(u, x, z, neg(half)),
                );
            }
        }
        let kinds = [PartKind::Hip, PartKind::Ridge];
        Some(self.detail((JointKind::HipTop, None), axes, reach, &kinds, j))
    }

    /// Where a valley ends at its top: all that ends there is welded together, or held between
    /// plates that are.
    fn star(&self) -> Option<Detail> {
        let s = self.place.s;
        if self.timber() {
            return self.plates_at(true);
        }
        let c = s.creases.iter().find(|c| c.valley)?;
        let p = along_crease(c, c.to);
        let (r, high) = self.place.star_ridge_at(p)?;
        let f = &s.faces[0];
        let top = self.place.under(f, c.to);
        // Along the ridge, away from its end.
        let turn = match (r.along_x, high) {
            (true, false) => 0,
            (true, true) => 180,
            (false, false) => 90,
            (false, true) => 270,
        };
        let axes = Axes {
            at: [p[0], p[1], top].map(|v| v.round() as i64),
            turn,
        };
        let reach = [420, 420, 420, 480];
        let mut j = Joint3::new();
        let leg = rules().steel.weld.leg_mm;
        // Each of the others at the side or at the end of the ridge: up both edges of its cut.
        for c in self.cuts {
            let Some(q) = c.piece.filter(|_| LEGS.contains(&c.kind)) else {
                continue;
            };
            let w = Way::of(&c.member);
            let last = c.stick.map_or(0, |n| self.place.net.sticks[n].nodes.len());
            let ends = [q.from == 0, q.to + 1 == last];
            for (k, there) in ends.into_iter().enumerate() {
                let at = if k == 0 { c.member.a } else { c.member.b };
                let at = axes.local(at.map(|v| v as f64));
                if !there || at[0].abs().max(at[1].abs()) > 250.0 {
                    continue;
                }
                let half = c.made.b_mm * f64::from(c.made.n) / 2.0;
                let long = if k == 0 { 0.0 } else { w.long };
                let turns = match (c.member.ends[k], k) {
                    (End::Left, 0) | (End::Right, 1) => -1.0,
                    (End::Right, 0) | (End::Left, 1) => 1.0,
                    _ => 0.0,
                };
                let up = c.made.h_mm * w.steep();
                for y in [half, -half] {
                    let x = long + turns * y;
                    let foot = axes.local(w.at(x, y, x * w.tan));
                    j.seam(leg, foot, add(foot, [0.0, 0.0, up]));
                }
            }
        }
        let kinds = [PartKind::Hip, PartKind::Valley, PartKind::Ridge];
        let of = Some(PartKind::Valley);
        Some(self.detail((JointKind::HipTop, of), axes, reach, &kinds, j))
    }

    /// The end of a jack rafter at the side of a hip, or of a valley.
    fn jack(&self, leg: PartKind) -> Option<Detail> {
        let all = self.of(PartKind::Jack);
        let all_jacks = all.clone();
        // By its upper end, or by the lower one.
        let k = usize::from(leg == PartKind::Hip);
        let net = self.place.net;
        let last = |i: &&usize| {
            let c = &self.cuts[**i];
            let hung = |n: usize| net.sticks[n].links[k].is_some();
            c.member.ends[k] != End::Square && c.stick.is_some_and(hung)
        };
        // One that comes to the hip itself, not to the covers on it.
        let covered = |i: &usize| {
            let n = self.cuts[*i].stick;
            n.is_some_and(|n| self.place.beside_covers(&net.sticks[n], k == 1) > 0.0)
        };
        let (on, bare): (Vec<usize>, Vec<usize>) =
            all.iter().filter(last).copied().partition(covered);
        let end = |c: &Cut| if k == 0 { c.member.a } else { c.member.b };
        // Where all of them come to those there is one beside them, and they are drawn with it.
        let hidden = bare.is_empty();
        let all = if hidden { on } else { bare };
        let own = self.joints.iter().filter(|j| hidden && j.of == Some(leg));
        let covers = own.filter_map(|j| match j.kind {
            JointKind::Break => self.bent(j, None).map(|b| (j.kind, b)),
            JointKind::Splice => {
                let (c, axes, covers, _) = self.spliced(j)?;
                Some((j.kind, (c, c, axes, covers)))
            }
            _ => None,
        });
        // The nearest of them to some covers, and those.
        let near = |there: &Axes| {
            let far = |i: &usize| {
                let at = end(&self.cuts[*i]);
                (at[0] - there.at[0]).abs() + (at[1] - there.at[1]).abs()
            };
            all.iter().map(|i| (far(i), *i)).min_by_key(|v| v.0)
        };
        let covers = covers.filter_map(|(kind, c)| Some((near(&c.2)?, kind, c)));
        let covers = covers.min_by_key(|c| c.0 .0);
        let i = match &covers {
            Some(((_, i), ..)) => *i,
            None => *all.get(all.len() / 2)?,
        };
        let c = &self.cuts[i];
        let w = Way::of(&c.member);
        let axes = Axes {
            at: end(c),
            turn: degrees(w.along),
        };
        let mut j = self.on_hip(c, axes, leg)?;
        if let Some((_, kind, (below, above, there, covers))) = covers {
            let at = there.local(end(c).map(|v| v as f64));
            let leg = if at[0] > 0.0 { above } else { below };
            let mut offcuts = Joint3::new();
            offcuts.things = self.offcuts(&covers, there, leg, at);
            // What of the covers is near by; their bolts are told with them.
            let mut near = Joint3::new();
            near.things = covers.things.iter().filter_map(|t| by_end(t, at)).collect();
            let from = j.things.len();
            j.take(near, there, axes);
            j.of_next(from, kind);
            j.take(offcuts, there, axes);
        }
        let hanger = j.things.iter().any(|t| t.what == What::Back);
        let reach = match (k, hanger) {
            (0, false) => [330, 400, 330, 480],
            (_, false) => [400, 330, 330, 480],
            (0, true) => [230, 270, 210, 480],
            (_, true) => [270, 230, 210, 480],
        };
        // The one that comes to the hip from its other side near by.
        for o in all.iter().map(|k| &self.cuts[*k]) {
            let other = Axes {
                at: end(o),
                turn: degrees(Way::of(&o.member).along),
            };
            let p = axes.local(end(o).map(|v| v as f64));
            let near = p[0].abs().max(p[1].abs()) < 250.0;
            if near && other.turn != axes.turn && !hanger {
                let from = j.things.len();
                j.take(self.on_hip(o, other, leg)?, other, axes);
                j.of_next(from, JointKind::Jack);
                break;
            }
        }
        let kinds = [PartKind::Jack, leg];
        let mut d = self.detail((JointKind::Jack, valley(leg)), axes, reach, &kinds, j);
        if hanger {
            // One alone, for it is drawn larger.
            let others = (0..self.cuts.len()).filter(|k| *k != i && all_jacks.contains(k));
            let others: Vec<usize> = others.map(|k| self.order[k]).collect();
            d.members.retain(|n| !others.contains(n));
        }
        Some(d)
    }

    /// The offcuts nailed to the leg `c` where its `covers` end behind a short rafter, whose end
    /// is at `at` in their axes `there`, or behind its angles, and where they lie lower than the
    /// leg: as thick as they are, up to its upper edge.
    fn offcuts(&self, covers: &Joint3, there: Axes, c: &Cut, at: P3) -> Vec<Thing> {
        const ROOM_MM: f64 = 60.0;
        const LEAST_MM: f64 = 5.0;
        let open = rules().timber.angles.open.iter().map(|m| m.leg_mm);
        let half = self.side(PartKind::Rafter) * FRAC_1_SQRT_2;
        let far = half + open.fold(0.0, f64::max) + ROOM_MM;
        // The side of the bend it is on, and from where to where the rafter and its angles go.
        let out = at[0].signum();
        let [from, to] = [-far, far].map(|v| (at[0].abs() + v).max(0.0));
        let w = Way::of(&c.member);
        let high = c.made.h_mm * w.steep();
        let boards = covers.things.iter().filter(|t| t.what == What::Board);
        let of = |t: &Thing| -> Vec<Thing> {
            let [a, b, c, d] = t.face[..] else {
                return Vec::new();
            };
            let (low, end, begin) = if out > 0.0 { (b, c, d) } else { (a, d, c) };
            let on = |x: f64, z: f64| [out * x, low[1], z];
            let under = |x: f64| on(x, there.under(&w, out * x));
            let over = |x: f64| on(x, there.under(&w, out * x) + high);
            let edge = |x: f64| {
                let part = (out * x - begin[0]) / (end[0] - begin[0]);
                on(x, begin[2] + (end[2] - begin[2]) * part)
            };
            let last = end[0].abs();
            let mut all = Vec::new();
            let upto = to.min(last);
            if over(upto)[2] - edge(upto)[2] > LEAST_MM && upto - from > LEAST_MM {
                all.push(vec![edge(from), edge(upto), over(upto), over(from)]);
            }
            if to > low[0].abs().max(last) {
                all.push(vec![low, under(to), over(to), over(last), end]);
            }
            let of = |face| Thing { face, ..t.clone() };
            all.into_iter().map(of).collect()
        };
        boards.flat_map(of).collect()
    }

    /// What holds a rafter on the side of a hip or of a valley, in the axes of the rafter from
    /// there.
    fn on_hip(&self, c: &Cut, axes: Axes, leg: PartKind) -> Option<Joint3> {
        let w = Way::of(&c.member);
        let side = c.made.b_mm * f64::from(c.made.n);
        let high = c.made.h_mm * w.steep();
        let mut j = Joint3::new();
        // At its upper end, or at the lower one: the way out of the rafter there.
        let upper = leg == PartKind::Hip;
        let (end, out_x) = if upper {
            (c.member.ends[1], 1.0)
        } else {
            (c.member.ends[0], -1.0)
        };
        // Where its longer side meets the hip the corner between them is the wider one.
        let y = if end == End::Left { 1.0 } else { -1.0 };
        let corner = [out_x * side / 2.0, y * side / 2.0];
        let k = FRAC_1_SQRT_2;
        // Along the hip away from the jack, and out of its side.
        let along = [out_x * k, y * k, 0.0];
        let out = [-out_x * k, y * k, 0.0];
        let own = self.place.own(JointKind::Jack, valley(leg));
        if let Some(f @ Fix::Hanger { .. }) = own.first() {
            self.hanger(&mut j, f, &w, axes, [out_x, y], side)?;
        } else if self.timber() {
            let a = bracket(own)?;
            let on = hip_side(w.tan, self.high(leg), a.leg);
            let [z0, z1] = if upper {
                upright(w.tan, c.made.h_mm, on, a.leg)
            } else {
                upright_on_valley(w.tan, [side, c.made.h_mm], self.side(leg), a.leg)
            };
            let mid = axes.under(&w, corner[0]) + (z0 + z1) / 2.0;
            for i in 0..a.n {
                let up = (f64::from(i) - f64::from(a.n - 1) / 2.0) * a.wide;
                let at = [corner[0], corner[1], mid + up];
                j.angle(&a, at, Z, [scale(X, -out_x), along], [scale(Y, y), out]);
            }
        } else {
            let leg = rules().steel.weld.leg_mm;
            for y in [1.0, -1.0] {
                let x = if end == End::Left { y } else { -y } * out_x * side / 2.0;
                let z = axes.under(&w, x);
                j.seam(leg, [x, y * side / 2.0, z], [x, y * side / 2.0, z + high]);
            }
        }
        Some(j)
    }

    /// The hanger of a rafter `side` thick at the side of a hip or of a valley: out of its end is
    /// the way `out_x`, its longer side is the one to `y`.
    fn hanger(
        &self,
        j: &mut Joint3,
        f: &Fix,
        w: &Way,
        axes: Axes,
        [out_x, y]: [f64; 2],
        side: f64,
    ) -> Option<()> {
        let Fix::Hanger {
            t_mm: t,
            wide_mm: wide,
            high_mm: high,
            n,
            rows,
            d_mm: d,
            l_mm: l,
            low_mm: low,
            apart_mm: [apart, rise],
            shelf_mm: shelf,
            cheek_mm: [cheek, up],
            bolt_mm: bolt,
            first_mm: first,
            up_mm: over,
        } = *f
        else {
            return None;
        };
        /// How far it goes down behind the shelf.
        const WELD_MM: f64 = 8.0;
        let k = FRAC_1_SQRT_2;
        let along = [out_x * k, y * k, 0.0];
        let out = [-out_x * k, y * k, 0.0];
        let (at, tan) = (axes.under(w, 0.0), w.tan);
        // So high over the underside of the rafter, or over where that would go on.
        let on = |p: P3, z: f64| [p[0], p[1], at + p[0] * tan + z];
        // The plate lies on the leg; its middle is where the axis of the rafter meets it.
        let gap = t + SCREWS_MM;
        let mid = add(scale(out, t - gap), scale(along, gap - t));
        let steep = (1.0 + (along[0] * tan) * (along[0] * tan)).sqrt();
        let behind = |u: f64| add(add(mid, scale(out, -t)), scale(along, u / steep));
        let begin = on(behind(-wide / 2.0), -t - WELD_MM);
        let end = on(behind(wide / 2.0), -t - WELD_MM);
        let ways = [sub(end, begin), scale(Z, high + t + WELD_MM)];
        j.plate(What::Back, begin, ways, scale(out, t), t);
        let columns = n / rows.max(1);
        for c in 0..columns {
            let u = (f64::from(c) - f64::from(columns - 1) / 2.0) * apart;
            for r in 0..rows {
                let head = on(add(behind(u), scale(out, t)), low + f64::from(r) * rise);
                j.pin(PinKind::Screw, d, head, add(head, scale(out, -l)));
            }
        }
        // Along the rafter, where its side meets the front of the plate.
        let front = |s: f64| out_x * (y * s + (gap - t) * 2.0 * k);
        let half = side / 2.0;
        let floor = |x: f64, s: f64, z: f64| on([x, s, 0.0], z);
        let far = -out_x * shelf;
        let face = [
            floor(front(-half), -half, 0.0),
            floor(front(half), half, 0.0),
            floor(far, half, 0.0),
            floor(far, -half, 0.0),
        ];
        j.thing(What::Shelf, Some(t), &face, [0.0, 0.0, -t]);
        for s in [1.0, -1.0] {
            // Its end is cut aslant, clear of the plate over its whole thickness.
            let near = [front(s * half), front(s * (half + t))];
            let near = if out_x > 0.0 {
                near[0].min(near[1])
            } else {
                near[0].max(near[1])
            };
            // The other end is square to its long edges, its farther corner so far out.
            let leans = (up + t) * tan / (1.0 + tan * tan);
            let [lower, upper] = if out_x > 0.0 {
                [leans - cheek, -cheek]
            } else {
                [cheek, cheek - leans]
            };
            let face = [
                floor(near, s * half, -t),
                floor(lower, s * half, -t),
                floor(upper, s * half, up),
                floor(near, s * half, up),
            ];
            j.thing(What::Side, Some(t), &face, [0.0, s * t, 0.0]);
            let edge = s * (half + t);
            j.seam(4.0, floor(near, edge, -t), floor(near, edge, up));
            j.seam(
                4.0,
                floor(near, s * half, -t),
                floor(-out_x * shelf, s * half, -t),
            );
        }
        j.seam(
            4.0,
            floor(front(-half), -half, -t),
            floor(front(half), half, -t),
        );
        let x = -out_x * first;
        self.through(j, bolt, floor(x, 0.0, over), half + t);
        Some(())
    }

    /// Where a member goes on at another slope: one of those of `only`, where it is not of all;
    /// its two pieces, and what joins them, in the axes of the lower one.
    fn bent(&self, of: &Joint, only: Option<&Vec<usize>>) -> Option<(&Cut, &Cut, Axes, Joint3)> {
        let kind = of.of?;
        let made = of.made.as_ref()?;
        let ends_there = |c: &&Cut| {
            let down = c.member.lean_mm.is_some_and(|l| l[1] < 0);
            let own = match (kind, c.kind) {
                (PartKind::Jack, k) | (k, PartKind::Jack) => k == PartKind::Jack,
                (_, k) => own_kind(k) == kind,
            };
            let one = only.is_none_or(|o| c.stick.is_some_and(|n| o.contains(&n)));
            down && own && one && c.made == *made
        };
        // Rather one that goes on as a whole rafter, and whose lower piece does not end at the side
        // of a valley right there.
        let all: Vec<&Cut> = self.cuts.iter().filter(ends_there).collect();
        let up_of = |low: &Cut| {
            let on = |c: &&Cut| c.stick == low.stick && c.member.lean_mm.is_some_and(|l| l[0] > 0);
            self.cuts.iter().find(on)
        };
        let long = |c: &&&Cut| up_of(c).map(|u| (u.long.min(c.long), u.long));
        let low = *all.iter().max_by_key(long)?;
        let up = up_of(low)?;
        let (v, w) = (Way::of(&low.member), Way::of(&up.member));
        let lean = low.member.lean_mm?[1] as f64;
        let axes = Axes {
            at: low.member.b,
            turn: degrees(v.along),
        };
        let side = low.made.b_mm * f64::from(low.made.n);
        // From the lower end of the cut between the two pieces to its upper one, and across it.
        let cut = [lean, low.made.h_mm * v.steep() + lean * v.tan];
        let long = (cut[0] * cut[0] + cut[1] * cut[1]).sqrt();
        let across = [cut[1] / long, -cut[0] / long];
        let mid = [cut[0] / 2.0, cut[1] / 2.0];
        let mut j = Joint3::new();
        // How much each of its two ways leaves the cover, upwards where the roof bends up.
        let turn = {
            let leg = matches!(kind, PartKind::Hip | PartKind::Valley);
            let half = self.place.s.turn(leg) / 2.0;
            if w.tan > v.tan {
                half
            } else {
                -half
            }
        };
        self.covers(&mut j, &of.held, side, mid, across, low.made.h_mm, turn)?;
        Some((low, up, axes, j))
    }

    /// The same with all that is around it.
    fn bend(&self, of: &Joint, only: Option<&Vec<usize>>) -> Option<Detail> {
        let made = of.made.as_ref()?;
        let (low, up, axes, j) = self.bent(of, only)?;
        let [back, ahead] = j.far(BEYOND_MM);
        let reach = [back, ahead, 330, 900];
        let mut d = self.detail((JointKind::Break, of.of), axes, reach, &OTHERS, j);
        d.made = Some(made.clone());
        d.marks = of.marks.clone();
        let ours = [low, up].map(|c| {
            let same = |o: &&Cut| std::ptr::eq(*o, c);
            self.cuts
                .iter()
                .position(|o| same(&o))
                .map(|i| self.order[i])
        });
        d.members.extend(ours.into_iter().flatten());
        d.members.sort_unstable();
        d.members.dedup();
        Some(d)
    }

    /// Covers on both sides of a joint whose middle is `mid` in the plane of X and Z, along
    /// `along` there, with their bolts; how far they reach. Where the member bends each of its
    /// two ways leaves them by `turn` of what one goes.
    #[allow(clippy::too_many_arguments)]
    fn covers(
        &self,
        j: &mut Joint3,
        held: &[Fix],
        side: f64,
        mid: [f64; 2],
        along: [f64; 2],
        across: f64,
        turn: f64,
    ) -> Option<i64> {
        let up = [-along[1], along[0]];
        let at = |x: f64, z: f64, y: f64| {
            [
                mid[0] + along[0] * x + up[0] * z,
                y,
                mid[1] + along[1] * x + up[1] * z,
            ]
        };
        for f in held {
            match *f {
                Fix::Covers {
                    steel,
                    bolts,
                    t_mm: t,
                    high_mm,
                    long_mm,
                    ..
                } => {
                    // Lower than the member they are by its lower edge.
                    let less = across - high_mm;
                    let (h, l) = (high_mm / 2.0, long_mm / 2.0);
                    for y in [1.0, -1.0] {
                        let y0 = y * side / 2.0;
                        let (lo, hi) = (less / 2.0 - h, less / 2.0 + h);
                        let face = [at(-l, lo, y0), at(l, lo, y0), at(l, hi, y0), at(-l, hi, y0)];
                        let what = if steel { What::Cover } else { What::Board };
                        j.thing(what, Some(t), &face, [0.0, y * t, 0.0]);
                    }
                    let all = places(&bolts);
                    // In the middle of what the cover and the member share at the last of them.
                    let last = all.iter().map(|p| p[0]).fold(0.0, f64::max);
                    let leaves = (last * turn.abs() - less).max(0.0) * turn.signum();
                    let shift = less / 2.0 + (leaves / 2.0).round();
                    for k in [1.0, -1.0] {
                        for [x, z] in &all {
                            let p = at(k * x, z + shift, 0.0);
                            self.through(j, bolts.d_mm, p, side / 2.0 + t);
                        }
                    }
                    return Some(l.ceil() as i64);
                }
                Fix::WeldPlates {
                    leg_mm,
                    t_mm: t,
                    high_mm,
                    long_mm,
                    ..
                } => {
                    let (h, l) = (high_mm / 2.0, long_mm / 2.0);
                    // Steel is cut to the bend.
                    let rise = l * turn;
                    let mut ring =
                        vec![[-l, rise - h], [l, rise - h], [l, rise + h], [-l, rise + h]];
                    if turn != 0.0 {
                        ring.insert(1, [0.0, -h]);
                        ring.insert(4, [0.0, h]);
                    }
                    for y in [1.0, -1.0] {
                        let y0 = y * side / 2.0;
                        let face: Vec<P3> = ring.iter().map(|p| at(p[0], p[1], y0)).collect();
                        j.thing(What::Cover, Some(t), &face, [0.0, y * t, 0.0]);
                        // Along its two long edges: at its ends there may be nothing under it.
                        let next = |k: usize| (k + 1) % ring.len();
                        for k in (0..ring.len()).filter(|k| ring[*k][0] != ring[next(*k)][0]) {
                            j.seam(leg_mm, face[k], face[next(k)]);
                        }
                    }
                    return Some(l.ceil() as i64);
                }
                _ => {}
            }
        }
        None
    }

    /// Where a member is longer than what the yard sells: one that is, and the covers over the cut
    /// between its two pieces, in the axes from the foot of that; how far they reach.
    fn spliced(&self, held: &Joint) -> Option<(&Cut, Axes, Joint3, i64)> {
        let kind = held.of?;
        let made = held.made.as_ref()?;
        let same = |c: &&Cut| !c.splices.is_empty() && own_kind(c.kind) == kind && c.made == *made;
        // Rather a whole rafter than one that ends on a hip.
        let whole = self.cuts.iter().find(|c| same(c) && c.kind == kind);
        let c = whole.or_else(|| self.cuts.iter().find(same))?;
        let w = Way::of(&c.member);
        let steep = w.steep();
        let from = c.splices[0] as f64 / steep;
        let p = w.at(from, 0.0, from * w.tan);
        let axes = Axes {
            at: p.map(|v| v.round() as i64),
            turn: degrees(w.along),
        };
        let high = c.made.h_mm;
        let side = c.made.b_mm * f64::from(c.made.n);
        // Along the member and across it, in the plane of its side.
        let ahead = [1.0 / steep, w.tan / steep];
        let up = [-ahead[1], ahead[0]];
        let mid = [up[0] * high / 2.0, up[1] * high / 2.0];
        let mut j = Joint3::new();
        let size = self.covers(&mut j, &held.held, side, mid, ahead, high, 0.0)?;
        Some((c, axes, j, size))
    }

    /// The same with the two pieces, and all that is around it.
    fn splice(&self, held: &Joint) -> Option<Detail> {
        let made = held.made.as_ref()?;
        let (c, axes, mut j, size) = self.spliced(held)?;
        let w = Way::of(&c.member);
        let steep = w.steep();
        let high = c.made.h_mm;
        let side = c.made.b_mm * f64::from(c.made.n);
        let ahead = [1.0 / steep, w.tan / steep];
        let up = [-ahead[1], ahead[0]];
        let mid = [up[0] * high / 2.0, up[1] * high / 2.0];
        let at = |x: f64, z: f64, y: f64| {
            [
                mid[0] + ahead[0] * x + up[0] * z,
                y,
                mid[1] + ahead[1] * x + up[1] * z,
            ]
        };
        let piece = |j: &mut Joint3, x: [f64; 2], y: [f64; 2]| {
            let h = high / 2.0;
            let face = [
                at(x[0], -h, y[0]),
                at(x[1], -h, y[0]),
                at(x[1], h, y[0]),
                at(x[0], h, y[0]),
            ];
            j.thing(What::Board, None, &face, [0.0, y[1] - y[0], 0.0]);
        };
        let far = self.past_rafters(axes, j.far(BEYOND_MM));
        if self.timber() {
            // Each of its boards.
            let out = size as f64 + 400.0;
            for i in 0..c.made.n {
                let y = -side / 2.0 + f64::from(i) * c.made.b_mm;
                piece(&mut j, [-out, 0.0], [y, y + c.made.b_mm]);
                piece(&mut j, [0.0, out], [y, y + c.made.b_mm]);
            }
        }
        let reach = [far[0], far[1], 330, 900];
        let mut d = self.detail((JointKind::Splice, held.of), axes, reach, &OTHERS, j);
        d.made = Some(made.clone());
        let same = |i: &usize| {
            self.cuts
                .iter()
                .position(|o| std::ptr::eq(o, c))
                .map(|k| self.order[k])
                == Some(*i)
        };
        d.members.retain(|i| !same(i));
        if !self.timber() {
            d.members.extend(
                self.cuts
                    .iter()
                    .position(|o| std::ptr::eq(o, c))
                    .map(|k| self.order[k]),
            );
            d.members.sort_unstable();
        }
        Some(d)
    }

    /// All that stands in the concrete before it is poured.
    pub fn sets(&self) -> Vec<Set> {
        let mut out: Vec<Set> = Vec::new();
        let studs = self.place.held(JointKind::Anchor, None).iter();
        let d = studs.filter_map(|f| match f {
            Fix::Studs { d_mm, deep_mm, .. } => Some((*d_mm, *deep_mm)),
            _ => None,
        });
        let (d, deep) = d.fold((12.0, 200.0), |_, d| d);
        let whole = |at: P3| at.map(|v| v.round() as i64);
        let stud = |at: P3, d: f64, deep: f64| Set {
            at: whole(at),
            kind: SetKind::Stud,
            size_mm: d,
            deep_mm: Some(deep),
            bars: Vec::new(),
        };
        out.extend(self.plate_studs().iter().map(|q| stud(q.0, d, deep)));
        let net = self.place.net;
        let mut on = |axes: Axes, s: &Shoe, middle: P3, c: &Cut| {
            let bars = s.cast(self.place.lay.bars[0]);
            if !bars.is_empty() {
                let world = |b: CastBar| CastBar {
                    line: b.line.iter().map(|p| tenth(axes.world(*p))).collect(),
                    ..b
                };
                out.push(Set {
                    at: whole(axes.world(middle)),
                    kind: SetKind::Plate,
                    size_mm: s.long.max(s.wide),
                    deep_mm: None,
                    bars: bars.into_iter().map(world).collect(),
                });
            }
            let deep = rules().steel.studs.deep_mm;
            let half = c.made.b_mm * f64::from(c.made.n) / 2.0;
            let studs = self.studs_of(s, axes, middle, c.kind, half).into_iter();
            out.extend(studs.map(|p| stud(axes.world(p), s.d, deep)));
        };
        for c in self.cuts {
            let Some(n) = c.stick else { continue };
            let x = &net.sticks[n];
            let first = c.piece.is_some_and(|q| q.from == 0);
            let turn = degrees(Way::of(&c.member).along);
            match c.kind {
                PartKind::Hip | PartKind::Valley if first => {
                    let Some(k) = x.stops.iter().position(|s| *s == Stop::Plate) else {
                        continue;
                    };
                    let at = net.joints[x.nodes[k]].map(|v| v.round() as i64);
                    if let Some(s) = self.leg_shoe(c.kind) {
                        let middle = [self.place.leg_shift(c.kind), 0.0, 0.0];
                        let axes = if s.beside {
                            Axes { at, turn }
                        } else {
                            self.under_valley(net.joints[x.nodes[k]], s.long / 2.0, at)
                        };
                        on(axes, &s, middle, c);
                    }
                }
                PartKind::Girder => {
                    let held = self.place.own(JointKind::Beam, Some(PartKind::Girder));
                    let Some(s) = Shoe::of(held, Stands::Line) else {
                        continue;
                    };
                    for k in [0, x.nodes.len() - 1] {
                        let at = net.joints[x.nodes[k]].map(|v| v.round() as i64);
                        let turn = if turn % 180 == 0 { 90 } else { 0 };
                        on(Axes { at, turn }, &s, [0.0; 3], c);
                    }
                }
                PartKind::Post if net.on_girders.contains_key(&n) => {}
                PartKind::Post => {
                    let at = net.joints[x.nodes[0]];
                    let along = self.beam_at(at).is_none_or(|u| u.along_x);
                    if let Some(s) = Shoe::of(self.place.foot(c.askew()), Stands::Post) {
                        let axes = Axes {
                            at: at.map(|v| v.round() as i64),
                            turn: if along { 0 } else { 90 },
                        };
                        on(axes, &s, [0.0; 3], c);
                    }
                }
                PartKind::Rafter | PartKind::Jack | PartKind::Edge if !self.timber() => {
                    let q = c.piece.map_or(0..=0, |q| q.from..=q.to);
                    for k in q {
                        let kind = match x.stops[k] {
                            Stop::Plate => JointKind::Eaves,
                            Stop::Beam => JointKind::Beam,
                            _ => continue,
                        };
                        let Some(s) = self.shoe(kind, None) else {
                            continue;
                        };
                        let out = s.aside(c.made.b_mm * f64::from(c.made.n) / 2.0);
                        let at = net.joints[x.nodes[k]].map(|v| v.round() as i64);
                        let middle = [0.0, back_of(&c.member) * out, 0.0];
                        on(Axes { at, turn }, &s, middle, c);
                    }
                }
                _ => {}
            }
        }
        out.sort_by_key(|s| (s.at, s.kind));
        out.dedup();
        out
    }
}

/// How far beyond its covers a member is drawn.
const BEYOND_MM: i64 = 70;

/// How far down a joint on the concrete is drawn as a rule.
const DOWN_MM: i64 = 280;

/// The same, and a little below the end of the eaves that is at the height `z`, so that all of
/// it is seen; the eaves of a wide and steep roof are broken off.
fn as_low(z: f64) -> i64 {
    const MOST_MM: i64 = 800;
    (30 - z.floor() as i64).clamp(DOWN_MM, MOST_MM)
}

/// What stands on a shoe.
#[derive(Clone, Copy)]
enum Stands {
    /// A rafter of steel on such a beam; how thick the thickest of them is, and where the bars in
    /// the corners of the beams are that go their way.
    Rafter(Beam, (f64, [f64; 2])),
    Post,
    Hip,
    /// A valley askew to its beam, or the end of a beam across it: all studs are in one line along
    /// the concrete.
    Line,
}

/// A steel shoe by its numbers.
struct Shoe {
    /// Its studs are in two rows beside a hip, else at the ends of its plate.
    beside: bool,
    /// Four of them are in one line, two at each end.
    line: bool,
    /// Those of a rafter are on both sides of it, not all behind it, and these so much farther
    /// from it than they have to be.
    astride: Option<f64>,
    n: u32,
    d: f64,
    long: f64,
    wide: f64,
    /// So much wider under a steel rafter with a rib.
    front: f64,
    t: f64,
    side: f64,
    bolts: u32,
    bolt: f64,
    high: f64,
    /// Between its studs along the plate: at its ends, one behind another, or, under a rafter, as
    /// far apart as the bars of the beam leave them room.
    apart: f64,
    bars: Option<(u32, f64, f64)>,
}

impl Shoe {
    /// As it is told, under `what`.
    fn of(held: &[Fix], what: Stands) -> Option<Shoe> {
        let beside = matches!(what, Stands::Hip);
        let line = matches!(what, Stands::Line);
        let row = |n: u32, d: f64| match what {
            Stands::Rafter(beam, _) => Row::of(n, d, beam),
            _ => None,
        };
        let both = |n: u32, d: f64, wide: f64| match what {
            Stands::Rafter(_, (thick, across)) if row(n, d).is_some_and(|r| r.astride) => {
                Some(wide - astride(thick, d, across))
            }
            _ => None,
        };
        let front = |n: u32, d: f64, high: f64| match row(n, d) {
            Some(r) if high > RIB_FROM_MM && !r.astride => RIB_FRONT_MM,
            _ => 0.0,
        };
        held.iter().find_map(|f| match *f {
            Fix::Shoe {
                n,
                d_mm,
                long_mm,
                wide_mm,
                t_mm,
                side_mm,
                bolts,
                bolt_mm,
                high_mm,
            } => Some(Shoe {
                beside,
                line,
                astride: both(n, d_mm, wide_mm),
                n,
                d: d_mm,
                long: long_mm,
                wide: wide_mm - front(n, d_mm, high_mm),
                front: front(n, d_mm, high_mm),
                t: t_mm,
                side: side_mm,
                bolts,
                bolt: bolt_mm,
                high: high_mm,
                apart: match what {
                    Stands::Rafter(..) => 2.0 * row(n, d_mm).map_or(0.0, |r| r.off),
                    Stands::Post | Stands::Line => long_mm - 2.0 * STUD_EDGE_MM,
                    Stands::Hip => (long_mm - HIP_ENDS_MM) / f64::from((n / 2).max(2) - 1),
                },
                bars: None,
            }),
            Fix::Embedded {
                n,
                d_mm,
                bar_mm,
                long_mm,
                wide_mm,
                t_mm,
                side_mm,
                bolts,
                bolt_mm,
                high_mm,
            } => Some(Shoe {
                beside,
                line,
                astride: None,
                n: 0,
                d: 0.0,
                long: long_mm,
                wide: wide_mm,
                front: 0.0,
                t: t_mm,
                side: side_mm,
                bolts,
                bolt: bolt_mm,
                high: high_mm,
                apart: 0.0,
                bars: Some((n, d_mm, bar_mm)),
            }),
            _ => None,
        })
    }

    /// How far from the axis of a steel rafter the middle of its plate is, on the side of its back:
    /// the studs behind it have room for their nuts beside the plate the rafter is welded to, and
    /// those on both sides of it are as far from that as from the rafter, half of which is `half`.
    fn aside(&self, half: f64) -> f64 {
        match self.astride {
            Some(wider) => (self.side + wider) / 2.0,
            None => half + self.side + STUD_OUT_MM,
        }
    }

    /// The bars welded to its plate from below, from the corner of the walls and with X along the
    /// hip: half of them along each of the two beams that meet there, with their own at `bars`.
    /// They go down past the bars in the corners of both, and along the one between those, under
    /// the ends of its stirrups.
    fn cast(&self, bars: [f64; 2]) -> Vec<CastBar> {
        const UNDER_HOOKS_MM: f64 = 100.0;
        const APART: f64 = 1.4;
        /// Where thick stirrups hold the bars in the corners farther in, those lapped with them
        /// are so much nearer.
        const CLEAR_MM: f64 = 5.0;
        let Some((n, d_mm, long)) = self.bars else {
            return Vec::new();
        };
        let [near, far] = corners(bars, d_mm);
        let bar = |i: u32| {
            let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
            // How far along its beam it goes down, and beside the axis of that.
            let beside = (near - CLEAR_MM).min(APART * d_mm).floor();
            let along = far.ceil() + 1.0;
            let beside = if i / 2 == 0 { beside } else { -beside };
            let [x, y] = [along + beside, along - beside].map(|v| v * FRAC_1_SQRT_2);
            let from = [x, side * y, -self.t];
            let bend = add(from, [0.0, 0.0, -UNDER_HOOKS_MM]);
            let way = [FRAC_1_SQRT_2, side * FRAC_1_SQRT_2, 0.0];
            let line = vec![from, bend, add(bend, scale(way, long))];
            CastBar { d_mm, line }
        };
        (0..n).map(bar).collect()
    }

    /// Where its studs stand from the middle of its plate: at both of its ends, or on both of
    /// its sides one behind another.
    fn stud_places(&self) -> Vec<[f64; 2]> {
        let (side, rows) = (self.wide / 2.0 - STUD_EDGE_MM, self.n / 2);
        let along = |rows: u32, i: u32| {
            (f64::from(i) - f64::from(rows.saturating_sub(1)) / 2.0) * self.apart
        };
        if self.beside {
            let two = |i: u32| [[along(rows, i), -side], [along(rows, i), side]];
            return (0..rows).flat_map(two).collect();
        }
        match self.n {
            0 => Vec::new(),
            2 if self.astride.is_some() => vec![[0.0, -side], [0.0, side]],
            2 => vec![[along(2, 0), 0.0], [along(2, 1), 0.0]],
            _ if self.line => {
                let out = along(2, 1);
                let next = out - in_line(self.d);
                [-out, -next, next, out].map(|x| [x, 0.0]).into()
            }
            _ => {
                let [x, y] = [along(2, 1), side];
                vec![[-x, -y], [x, y], [-x, y], [x, -y]]
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The studs of a shoe with a plate of 260 x 140 mm: two or four of a post at its ends, and
    /// all of a hip in two rows beside it, six as well (PR 5.4).
    #[test]
    fn every_stud_of_a_shoe_has_its_place() {
        let of = |n: u32, what: Stands| {
            let held = [Fix::Shoe {
                n,
                d_mm: 12.0,
                long_mm: 260.0,
                wide_mm: 140.0,
                t_mm: 8.0,
                side_mm: 6.0,
                bolts: 2,
                bolt_mm: 12.0,
                high_mm: 100.0,
            }];
            let mut all = Shoe::of(&held, what).unwrap().stud_places();
            all.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
            all
        };
        assert_eq!(of(2, Stands::Post), [[-100.0, 0.0], [100.0, 0.0]]);
        let four = [
            [-100.0, -40.0],
            [-100.0, 40.0],
            [100.0, -40.0],
            [100.0, 40.0],
        ];
        assert_eq!(of(4, Stands::Post), four);
        // In one line one is 80 mm behind the other.
        let line = [[-100.0, 0.0], [-20.0, 0.0], [20.0, 0.0], [100.0, 0.0]];
        assert_eq!(of(4, Stands::Line), line);
        // Between the bars of its beam, 40 mm from the axis.
        let own = (50.0, [38.0, 66.5]);
        let rafter = of(2, Stands::Rafter((300.0, [57.0, 92.0]), own));
        assert_eq!(rafter, [[-40.0, 0.0], [40.0, 0.0]]);
        // 260 mm are 80 for its ends and 180 for the rows.
        for (n, rows) in [(4u32, vec![-90.0, 90.0]), (6, vec![-90.0, 0.0, 90.0])] {
            let want: Vec<[f64; 2]> = rows
                .iter()
                .flat_map(|x| [[*x, -40.0], [*x, 40.0]])
                .collect();
            assert_eq!(of(n, Stands::Hip), want);
        }
    }

    #[test]
    fn the_nails_of_an_angle_keep_their_distances() {
        for (n, wide, leg) in [
            (6, 55.0, 70.0),
            (8, 55.0, 70.0),
            (10, 65.0, 90.0),
            (14, 90.0, 105.0),
        ] {
            let at = holes(n, wide, leg);
            assert_eq!(at.len(), n as usize, "{n} in {leg}");
            for (i, p) in at.iter().enumerate() {
                assert!(p[0].abs() <= wide / 2.0 - 10.0 && p[1] >= 24.0 && p[1] <= leg - 10.0);
                for q in &at[i + 1..] {
                    let d = [p[0] - q[0], p[1] - q[1]];
                    // Four diameters of a nail of 4 mm.
                    assert!((d[0] * d[0] + d[1] * d[1]).sqrt() >= 15.9, "{p:?} {q:?}");
                }
            }
        }
    }

    #[test]
    fn a_grid_lies_about_its_middle() {
        assert_eq!(grid(2, 1, 0.0, 60.0), [[0.0, -30.0], [0.0, 30.0]]);
        assert_eq!(grid(1, 3, 100.0, 0.0).len(), 3);
    }

    #[test]
    fn axes_turn_both_ways() {
        let a = Axes {
            at: [100, 200, 300],
            turn: 135,
        };
        let p = [10.0, -20.0, 5.0];
        let q = a.local(a.world(p));
        assert!((0..3).all(|k| (p[k] - q[k]).abs() < 1e-9));
        assert_eq!(degrees([0.0, -1.0]), 270);
    }
}
