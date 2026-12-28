// SPDX-License-Identifier: AGPL-3.0-or-later
//! The joints of a roof as they are made: where every angle, plate, bolt and nail is, by the
//! distances the code asks for (SP 64.13330.2017, 8.20, 8.25, 9.11). One joint of each kind is
//! told, at its place in the house, with the members that meet there; and all that has to stand
//! in the concrete before it is poured.

use core::f64::consts::{FRAC_1_SQRT_2, SQRT_2};
use std::collections::BTreeMap;

use sikkatu_model::rafters::{
    batten_places, outlines, turned, Bolted, CastBar, Detail, End, Fix, Joint, JointKind, Made,
    Member, PartKind, Pin, PinKind, Seam, Set, SetKind, Thing, Way, What,
};
use sikkatu_model::solid::{add, around, cross, scale, P3};
use sikkatu_model::RoofKind;

use super::batten::Batten;
use super::data::{rules, Profile};
use super::joints::{
    across, along, astride, cap_reach, corners, edge, hip_shelf, hip_side, hip_stud, past_corner,
    post_columns, post_plates, steel_edge, upright, Beam, Row, HIP_ENDS_MM, RIB_FROM_MM,
    RIB_FRONT_MM, RIDGE_COVER_MM, STUD_EDGE_MM, STUD_OUT_MM,
};
use super::lay::{along_hip, HIP_SEAT_MM};
use super::net::{ridge, Stop};
use super::place::{Cut, Place, HEAD_MM};
use super::shape::{Stood, Under};
use super::size::own_kind;

const X: P3 = [1.0, 0.0, 0.0];
const Y: P3 = [0.0, 1.0, 0.0];
const Z: P3 = [0.0, 0.0, 1.0];

/// Not nearer than this to where a joint breaks the concrete off is a stud shown.
const BROKEN_MM: f64 = 40.0;
/// How far a stud goes up over the nut.
const STUD_OVER_MM: f64 = 12.0;

const OTHERS: [PartKind; 8] = [
    PartKind::Rafter,
    PartKind::Jack,
    PartKind::Edge,
    PartKind::Hip,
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
            for of in self.kinds_at(kind) {
                out.extend(self.on_plate(kind, stop, of));
            }
        }
        out.extend(self.hip_foot());
        for askew in [false, true] {
            out.extend(self.post_foot(askew));
        }
        for of in self.kinds_at(JointKind::Middle) {
            out.extend(self.on_purlin(of));
        }
        for k in [PartKind::Hip, PartKind::Ridge] {
            out.extend(self.under(k));
        }
        for of in self.kinds_at(JointKind::Ridge) {
            out.extend(self.at_ridge(of));
        }
        out.extend(self.gable());
        out.extend(self.hip_top());
        out.extend(self.jack());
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
        let mut best: Option<(f64, &Under)> = None;
        for u in &self.place.s.under {
            let (across, along) = if u.along_x {
                (p[1], p[0])
            } else {
                (p[0], p[1])
            };
            let on = (along - u.lo).min(u.hi - along);
            let here = (across - u.pos).abs() < 1.0 && on >= -1.0 && (u.top - p[2]).abs() < 61.0;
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
        if of == PartKind::Hip {
            let one = |p: &P3| {
                let lay = self.place.lay;
                let to = hip_stud([p[0], p[1]], lay.concrete, lay.bars[0], s.d);
                to.map_or(*p, |[x, y]| [x, y, p[2]])
            };
            return all.iter().map(one).collect();
        }
        // Away from the member: a post stands in the middle of its plate, and a rafter too, or all
        // of it lies on one side of that.
        let (k, wide) = match of {
            PartKind::Post => (0, s.long / 2.0),
            _ => (1, s.wide / 2.0),
        };
        let out = |p: &P3| {
            let on = p[k] - at[k];
            if of == PartKind::Post || s.astride.is_some() {
                on.signum()
            } else {
                at[k].signum()
            }
        };
        let one = |p: &P3| {
            let (away, on) = (out(p), p[k] - at[k]);
            let room = wide - away * on - EDGE * s.d;
            // Those on both sides of a rafter may have more of it on the other side.
            let free = s.astride.map_or(0.0, |_| {
                let back = p[k].signum() == at[k].signum();
                let taken = half + STUD_OUT_MM + if back { s.side } else { 0.0 };
                (p[k].abs() - taken).max(0.0)
            });
            let ends = [-(NEARER_MM + free).min(FAR_MM), room.clamp(0.0, FAR_MM)].map(|v| v as i64);
            let mut to = [0.0; 3];
            to[k] = away;
            let line = all.iter().filter(|q| (q[k] - p[k]).abs() < 1.0);
            let line: Vec<P3> = line.map(|q| axes.world(*q)).collect();
            add(*p, scale(to, self.moved(&line, s.d, way(to), ends)))
        };
        all.iter().map(one).collect()
    }

    /// How far studs `d` thick have to be moved along `way` to go down between those bars, from
    /// `ends[0]` to `ends[1]` and the nearest place first; nought where there is no such place.
    fn moved(&self, at: &[P3], d: f64, way: P3, ends: [i64; 2]) -> f64 {
        let far = ends[0].abs().max(ends[1].abs());
        let tried = || {
            let all = (0..=far).flat_map(|v| [v, -v]);
            all.filter(|v| (ends[0]..=ends[1]).contains(v))
        };
        // Past the bars of the columns too, as far as that may be.
        let past = |p: P3, columns: Option<bool>| {
            let column = |middle: bool| {
                let own = |c: &&Stood| (p[2] - c.top).abs() < 61.0;
                let mut all = self.place.s.columns.iter().filter(own);
                all.all(|c| c.passed([p[0], p[1]], d, middle))
            };
            self.past_corners(p, d) && columns.is_none_or(column)
        };
        let found = [Some(true), Some(false), None].iter().find_map(|columns| {
            let to = |v: i64| at.iter().map(move |p| add(*p, scale(way, v as f64)));
            tried().find(|v| to(*v).all(|p| past(p, *columns)))
        });
        found.unwrap_or(0) as f64
    }

    /// Where the studs of the plates stand, and how high each plate is: in the bays between the
    /// rafters.
    fn plate_studs(&self) -> Vec<(P3, f64)> {
        /// A little to one side or to the other, out of the way of the bars of the concrete.
        const ASIDE_MM: i64 = 35;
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
                        let leg = bracket(held).map_or(0.0, |a| a.leg);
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
            let mut put = |s: f64| {
                let p = w.at(s, 0.0, 0.0);
                let by = self.moved(&[p], d_mm, way, [-ASIDE_MM, ASIDE_MM]);
                out.push((add(p, scale(way, by)), high));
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
                put(w.long / 2.0);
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
                        put(middle(*b));
                        continue;
                    }
                    let third = (b[1] - b[0]) / 3.0;
                    let (s, e) = ((b[0] + third).max(b[2]), (b[1] - third).min(b[3]));
                    let (s, e) = if e - s < APART_MM {
                        (b[2], b[3])
                    } else {
                        (s, e)
                    };
                    put(s);
                    put(e);
                }
                continue;
            }
            let every = (step / bay).round().max(1.0) as usize;
            let mut last: Option<usize> = None;
            for i in 0..bays.len() {
                let due = last.is_none_or(|l| i - l >= every);
                if due || i + 1 == bays.len() {
                    put(middle(bays[i]));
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
        let far = ridge(self.place.s).map_or(f64::MAX, |r| {
            let at = if r.along_x { axes.at[1] } else { axes.at[0] };
            (at as f64 - r.pos).abs() - self.side(PartKind::Ridge) / 2.0 - 10.0
        });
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

    /// A hip on the corner of the walls.
    fn hip_foot(&self) -> Option<Detail> {
        let i = *self
            .of(PartKind::Hip)
            .iter()
            .find(|i| self.cuts[**i].piece.is_some_and(|q| q.from == 0))?;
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
        let s = self.shoe(JointKind::HipFoot, None)?;
        let mut j = Joint3::new();
        self.concrete(&mut j, axes, reach);
        let shift = self.place.hip_shift();
        self.base(&mut j, &s, [shift, 0.0, 0.0], 1.0);
        for bar in s.cast(self.place.lay.bars[0]) {
            for w in bar.line.windows(2) {
                j.pin(PinKind::Bar, bar.d_mm, w[0], w[1]);
            }
        }
        let side = self.side(PartKind::Hip);
        let me = c.made.h_mm * w.steep();
        let half = HIP_SEAT_MM / 2.0;
        let (lo, hi) = (shift - half, shift + half);
        let under = |x: f64| axes.under(&w, x);
        let seat = s.high;
        // What fills the room between the plate and the seat: a plate as thick as that, or one
        // on the plates upright on both sides.
        if seat >= 3.0 * s.t {
            let at = [lo, -side / 2.0, seat - s.t];
            j.block(What::Seat, at, [hi, side / 2.0, seat], Some(s.t));
        } else if seat - s.t > 1.0 {
            let t = (seat - s.t).round();
            j.block(
                What::Seat,
                [lo, -side / 2.0, s.t],
                [hi, side / 2.0, seat],
                Some(t),
            );
        }
        // The plates on both sides stand on that of the shoe. Of steel the hip is welded to them,
        // through timber go bolts: along the grain, row over row, and the plates go on along the
        // hip as far as they do.
        let steep = w.steep();
        let mut ring = Vec::new();
        if s.bolts > 0 {
            let d = s.bolt;
            let b = self.place.lay.over_seat(f.tan_at(0.0), s.bolts, d)?;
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
            let face: Vec<P3> = ring.iter().map(|p| [p[0], y0, p[1]]).collect();
            j.thing(What::Side, Some(s.side), &face, [0.0, y * s.side, 0.0]);
            if !self.timber() {
                let leg = rules().steel.weld.leg_mm;
                let over = ring[2][1];
                j.seam(leg, [lo, y0, under(lo)], [lo, y0, over]);
                j.seam(leg, [hi, y0, under(hi)], [hi, y0, over]);
            }
        }
        let kinds = [PartKind::Hip, PartKind::Plate];
        Some(self.detail((JointKind::HipFoot, None), axes, reach, &kinds, j))
    }

    /// A bolt across, along Y, through `half` on both sides of a point.
    fn through(&self, j: &mut Joint3, d: f64, at: P3, half: f64) {
        j.bolt(d, add(at, [0.0, half, 0.0]), add(at, [0.0, -half, 0.0]));
    }

    /// The foot of a post on the concrete.
    fn post_foot(&self, askew: bool) -> Option<Detail> {
        let all = self.of(PartKind::Post);
        let mut all = all.iter().map(|i| &self.cuts[*i]);
        let c = all.find(|c| c.askew() == askew)?;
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
    fn cap(&self, j: &mut Joint3, (kind, on): (JointKind, PartKind), at: P3, way: P3, tan: f64) {
        let held = self.place.held(kind, Some(on));
        let post = &self.place.stands.sections[&PartKind::Post];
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
                PartKind::Hip => (post.side / 2.0 + 5.0).max(half - 10.0),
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
        self.cap(&mut j, (JointKind::PostTop, on), [0.0; 3], X, w.tan);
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
        self.cap(&mut j, (JointKind::Splice, on), [0.0; 3], X, 0.0);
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
        // The one nearest to the middle.
        let r = ridge(s)?;
        let mid = (r.lo + r.hi) / 2.0;
        let all = self.of(of.unwrap_or(PartKind::Rafter));
        let last = |i: &&usize| {
            let c = &self.cuts[**i];
            let (Some(n), Some(q)) = (c.stick, c.piece) else {
                return false;
            };
            q.to + 1 == self.place.net.sticks[n].nodes.len()
        };
        let far = |i: &usize| {
            let n = self.cuts[*i].stick.unwrap_or(0);
            (self.place.net.sticks[n].s - mid).abs()
        };
        let all: Vec<usize> = all.iter().filter(last).copied().collect();
        let i = *all
            .iter()
            .min_by(|a, b| far(a).total_cmp(&far(b)).then(a.cmp(b)))?;
        let c = &self.cuts[i];
        let w = Way::of(&c.member);
        let n = c.stick?;
        let f = &s.faces[self.place.net.sticks[n].face?];
        let top = self.place.under(f, f.deep);
        let p = f.at(self.place.net.sticks[n].s, f.deep);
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
        let c = &self.cuts[*self.of(PartKind::Edge).first()?];
        let w = Way::of(&c.member);
        let x = &self.place.net.sticks[c.stick?];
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
        let arm = e.back as f64 * e.bay;
        let rake = e.long - arm;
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
                let at = -(k as f64) * e.bay;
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
        let hips = self.of(PartKind::Hip);
        let i = *hips.iter().find(|i| {
            let c = &self.cuts[**i];
            let last = |n: usize| self.place.net.sticks[n].nodes.len();
            matches!((c.stick, c.piece), (Some(n), Some(q)) if q.to + 1 == last(n))
        })?;
        let c = &self.cuts[i];
        let w = Way::of(&c.member);
        let r = ridge(s)?;
        let p = c.member.b.map(|v| v as f64);
        let f = &s.faces[0];
        let top = self.place.under(f, f.deep);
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

    /// The top of a jack rafter at the side of a hip.
    fn jack(&self) -> Option<Detail> {
        let all = self.of(PartKind::Jack);
        let last = |i: &&usize| self.cuts[**i].member.ends[1] != End::Square;
        // One that comes to the hip itself, not to the covers on it.
        let covered = |i: &usize| {
            let n = self.cuts[*i].stick;
            n.is_some_and(|n| self.place.beside_covers(&self.place.net.sticks[n]) > 0.0)
        };
        let (on, bare): (Vec<usize>, Vec<usize>) =
            all.iter().filter(last).copied().partition(covered);
        let all = if bare.is_empty() { on } else { bare };
        let i = *all.get(all.len() / 2)?;
        let c = &self.cuts[i];
        let w = Way::of(&c.member);
        let axes = Axes {
            at: c.member.b,
            turn: degrees(w.along),
        };
        let reach = [400, 330, 330, 480];
        let mut j = self.on_hip(c, axes)?;
        // The one that comes to the hip from its other side near by.
        for o in all.iter().map(|k| &self.cuts[*k]) {
            let other = Axes {
                at: o.member.b,
                turn: degrees(Way::of(&o.member).along),
            };
            let p = axes.local(o.member.b.map(|v| v as f64));
            let near = p[0].abs().max(p[1].abs()) < 250.0;
            if near && other.turn != axes.turn {
                let from = j.things.len();
                j.take(self.on_hip(o, other)?, other, axes);
                j.of_next(from, JointKind::Jack);
                break;
            }
        }
        let kinds = [PartKind::Jack, PartKind::Hip];
        Some(self.detail((JointKind::Jack, None), axes, reach, &kinds, j))
    }

    /// What holds a rafter on the side of a hip, in the axes of the rafter from there.
    fn on_hip(&self, c: &Cut, axes: Axes) -> Option<Joint3> {
        let w = Way::of(&c.member);
        let side = c.made.b_mm * f64::from(c.made.n);
        let high = c.made.h_mm * w.steep();
        let mut j = Joint3::new();
        // Where its longer side meets the hip the corner between them is the wider one.
        let y = if c.member.ends[1] == End::Left {
            1.0
        } else {
            -1.0
        };
        let corner = [side / 2.0, y * side / 2.0];
        let k = FRAC_1_SQRT_2;
        // Along the hip away from the jack, and out of its side.
        let along = [k, y * k, 0.0];
        let out = [-k, y * k, 0.0];
        if self.timber() {
            let a = bracket(self.place.held(JointKind::Jack, None))?;
            let on = hip_side(w.tan, self.high(PartKind::Hip), a.leg);
            let [z0, z1] = upright(w.tan, c.made.h_mm, on, a.leg);
            let mid = axes.under(&w, corner[0]) + (z0 + z1) / 2.0;
            for i in 0..a.n {
                let up = (f64::from(i) - f64::from(a.n - 1) / 2.0) * a.wide;
                let at = [corner[0], corner[1], mid + up];
                j.angle(&a, at, Z, [neg(X), along], [scale(Y, y), out]);
            }
        } else {
            let leg = rules().steel.weld.leg_mm;
            for y in [1.0, -1.0] {
                let x = if c.member.ends[1] == End::Left { y } else { -y } * side / 2.0;
                let z = axes.under(&w, x);
                j.seam(leg, [x, y * side / 2.0, z], [x, y * side / 2.0, z + high]);
            }
        }
        Some(j)
    }

    /// Where a member goes on at another slope: one of those of `only`, where it is not of all.
    fn bend(&self, of: &Joint, only: Option<&Vec<usize>>) -> Option<Detail> {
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
        // Rather one that goes on as a whole rafter.
        let all: Vec<&Cut> = self.cuts.iter().filter(ends_there).collect();
        let up_of = |low: &Cut| {
            let on = |c: &&Cut| c.stick == low.stick && c.member.lean_mm.is_some_and(|l| l[0] > 0);
            self.cuts.iter().find(on)
        };
        let long = |c: &&&Cut| up_of(c).map_or(0, |u| u.long);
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
            let half = self.place.s.turn(kind == PartKind::Hip) / 2.0;
            if w.tan > v.tan {
                half
            } else {
                -half
            }
        };
        self.covers(&mut j, &of.held, side, mid, across, low.made.h_mm, turn)?;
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

    /// Two pieces of a member longer than what the yard sells.
    fn splice(&self, held: &Joint) -> Option<Detail> {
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
        let size = self.covers(&mut j, &held.held, side, mid, ahead, high, 0.0)? as f64;
        let far = self.past_rafters(axes, j.far(BEYOND_MM));
        if self.timber() {
            // Each of its boards.
            let out = size + 400.0;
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
                PartKind::Hip if first => {
                    let k = x.stops.iter().position(|s| *s == Stop::Plate).unwrap_or(0);
                    let at = net.joints[x.nodes[k]].map(|v| v.round() as i64);
                    if let Some(s) = self.shoe(JointKind::HipFoot, None) {
                        let middle = [self.place.hip_shift(), 0.0, 0.0];
                        on(Axes { at, turn }, &s, middle, c);
                    }
                }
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
}

/// A steel shoe by its numbers.
struct Shoe {
    /// Its studs are in two rows beside a hip, else at the ends of its plate.
    beside: bool,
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
                    Stands::Post => long_mm - 2.0 * STUD_EDGE_MM,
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
    /// hip: half of them along each of the two beams that meet there, with their own at `bars`. They go down past
    /// the bars in the corners of both, and along the one between those, under the ends of its
    /// stirrups.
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
