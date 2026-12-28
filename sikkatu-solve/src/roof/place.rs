// SPDX-License-Identifier: AGPL-3.0-or-later
//! The members of a roof in their places: where each begins and ends, how its ends are cut, the
//! level cuts it rests by. The scheme ([`super::net`]) has lines without thickness; here a
//! rafter ends at the side of the board at the ridge or at that of a hip, and a post under what
//! it bears.

use core::f64::consts::{FRAC_1_SQRT_2, SQRT_2};

use sikkatu_model::rafters::{
    bodies, End, Fix, Joint, JointKind, Made, Member, PartKind, Seat, Way,
};
use sikkatu_model::solid::{dot, sub, unit};

use super::data::{rules, Profile};
use super::joints::{beyond_post, under_angle, Splice, LEG_END_MM, RIDGE_COVER_MM};
use super::lay::{along_hip, Lay, GIRDER_ON_MM, HIP_SEAT_MM, SCREWS_MM};
use super::net::{along_crease, Net, Stick, Stop, LINK_MM};
use super::shape::{Crease, Face, Shape, Side, Top};
use super::size::{own_kind, Sizing, Stands};
use super::star;
use super::{pieces, Piece};

/// How far a beam goes on beyond the last thing on it, or under it.
const ON_MM: f64 = 100.0;
/// The plate on the head of a steel post.
pub const HEAD_MM: f64 = 8.0;
/// To a ridge shorter than this no rafter comes.
const SHORT_MM: f64 = 300.0;

/// One piece as it is cut, without its mark.
pub struct Cut {
    pub kind: PartKind,
    pub made: Made,
    pub long: i64,
    pub splices: Vec<i64>,
    pub member: Member,
    pub stick: Option<usize>,
    pub piece: Option<Piece>,
}

impl Cut {
    /// Of a post: whether it stands askew to the beam under it.
    pub fn askew(&self) -> bool {
        self.member.turn_deg.is_some_and(|t| t % 90 != 0)
    }

    /// Whether another one of the same section and length is cut like it: up as steeply, with
    /// its ends at the same angles and its level cuts at the same places. One for the left and
    /// one for the right are alike here: how many there are of each is told beside the mark.
    pub fn alike(&self, other: &Cut) -> bool {
        /// Corners are at whole millimetres.
        const NEAR_MM: f64 = 3.0;
        let of = |c: &Cut| {
            let m = &c.member;
            let w = Way::of(m);
            let square = m.ends.map(|e| e == End::Square);
            let point = m.ends.map(|e| e == End::Point);
            let mut at: Vec<f64> = Vec::new();
            for s in &m.seats {
                let up = s.z_mm as f64 - w.a[2] - s.at_mm as f64 * w.tan;
                at.extend([s.at_mm as f64, s.long_mm as f64, up]);
            }
            at.push(m.tip_mm.unwrap_or(0) as f64);
            for cut in [m.lean_mm, m.tail_mm] {
                at.extend(cut.unwrap_or_default().map(|v| v as f64));
            }
            at.extend(
                m.over_mm
                    .unwrap_or_default()
                    .as_flattened()
                    .iter()
                    .map(|v| *v as f64),
            );
            ((square, point, c.askew(), at), w)
        };
        let ((a, v), (b, w)) = (of(self), of(other));
        let near = |x: f64, y: f64| (x - y).abs() <= NEAR_MM;
        let same = (a.0, a.1, a.2, a.3.len()) == (b.0, b.1, b.2, b.3.len());
        same && near((v.tan - w.tan) * v.long.min(w.long), 0.0)
            && a.3.iter().zip(&b.3).all(|(x, y)| near(*x, *y))
    }
}

/// What the places are found by.
pub struct Place<'a> {
    pub s: &'a Shape,
    pub net: &'a Net,
    pub z: &'a Sizing<'a>,
    pub stands: &'a Stands,
    pub lay: &'a Lay,
    pub joints: &'a [Joint],
    pub splices: &'a [Splice],
}

/// How far, along a wall, the hip goes that begins at the top of a valley, at `p` of the plan.
pub fn short_hip(s: &Shape, p: [f64; 2]) -> Option<f64> {
    let here = |c: &&Crease| {
        let q = along_crease(c, c.from);
        !c.valley && c.from >= 0.0 && (q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1.0
    };
    s.creases.iter().find(here).map(|c| c.to - c.from)
}

/// A flat bar on its edge, so high.
fn flat(high: f64) -> Made {
    const THICK_MM: f64 = 16.0;
    Made {
        n: 1,
        b_mm: THICK_MM,
        h_mm: high,
        t_mm: Some(THICK_MM),
        flange_mm: None,
        tube: false,
        name: Some("flat".into()),
    }
}

/// The joints of a valley are told as those of a hip, with its own name.
pub fn valley(k: PartKind) -> Option<PartKind> {
    (k == PartKind::Valley).then_some(k)
}

fn mm(v: [f64; 3]) -> [i64; 3] {
    v.map(|x| x.round() as i64)
}

fn member(a: [f64; 3], b: [f64; 3]) -> Member {
    Member {
        mark: String::new(),
        a: mm(a),
        b: mm(b),
        ends: [End::Square; 2],
        tip_mm: None,
        lean_mm: None,
        seats: Vec::new(),
        tail_mm: None,
        over_mm: None,
        turn_deg: None,
        back_left: false,
    }
}

/// Where the stud of a plate `long` stands that has one rafter alone on it, `at` from its end and
/// so wide to each side, with angles of so long a leg; and whether that leaves it room for one of
/// those alone: beyond it on the longer part, or in its place on one of the two.
pub fn beside_one(long: f64, at: f64, [half, leg]: [f64; 2]) -> (f64, bool) {
    // Clear of all else with its washer.
    let clear = rules().steel.studs.washer_mm / 2.0 + 5.0;
    let (short, far, way) = if at * 2.0 > long {
        (long - at, at, -1.0)
    } else {
        (at, long - at, 1.0)
    };
    let middle = |from: f64, to: f64| (from + clear + to - clear) / 2.0;
    let fits = |from: f64, to: f64| to - from >= 2.0 * clear;
    if fits(half + leg, far) {
        (at + way * middle(half + leg, far), false)
    } else if fits(half, short) || !fits(half, far) {
        (at - way * middle(half, short), true)
    } else {
        (at + way * middle(half, far), true)
    }
}

/// How long a board has to be to cut a member from it.
fn board(m: &Member, made: &Made) -> i64 {
    let [a, b] = [m.a, m.b].map(|p| p.map(|v| v as f64));
    let way = unit(sub(b, a));
    let mut ends = [f64::MAX, f64::MIN];
    for p in bodies(m, made)
        .iter()
        .flat_map(|s| s.faces.iter().flatten())
    {
        let at = dot(sub(*p, a), way);
        ends = [ends[0].min(at), ends[1].max(at)];
    }
    ((ends[1] - ends[0]) / 10.0 - 1e-6).ceil() as i64 * 10
}

/// Two lines, each by its height at nought and its slope, and how much higher the upper side
/// of each member is: where the lower ones cross, and how much farther out the upper ones do.
fn bend(low: [f64; 2], up: [f64; 2], high: [f64; 2]) -> [f64; 2] {
    let cross = |a: f64, b: f64| (a - b) / (up[1] - low[1]);
    let under = cross(low[0], up[0]);
    [under, under - cross(low[0] + high[0], up[0] + high[1])]
}

/// How much longer what goes up a slope is than seen from above.
pub fn steep(tan: f64) -> f64 {
    (1.0 + tan * tan).sqrt()
}

/// The ends of a level beam: in the middle of a post where two pieces meet there, else as told.
fn met(x: &Stick, ends: [f64; 2]) -> [f64; 2] {
    let own = [x.at[0], x.at[x.at.len() - 1]];
    [0, 1].map(|k| if x.butts[k] { own[k] } else { ends[k] })
}

impl Place<'_> {
    fn of(&self, k: PartKind) -> Option<&Profile> {
        self.stands.sections.get(&own_kind(k))
    }

    fn side(&self, k: PartKind) -> f64 {
        self.of(k).map_or(0.0, |p| p.side)
    }

    fn high(&self, k: PartKind) -> f64 {
        self.of(k).map_or(0.0, |p| p.high)
    }

    pub fn timber(&self) -> bool {
        self.lay.plate > 0.0
    }

    /// The underside of the rafters of a slope, `t` in from the wall.
    pub fn under(&self, f: &Face, t: f64) -> f64 {
        f.z + f.rise(t) + self.lay.lift
    }

    /// The top of what is `wide` and bears the rafters of a slope at `t`: a plate, or a purlin.
    pub fn top_at(&self, f: &Face, t: f64, wide: f64, purlin: bool) -> f64 {
        self.under(f, t) + self.lay.over(wide, f.tan_at(t - 1.0), purlin)
    }

    /// Whether the rafters come to the sides of a board, or of a beam, at the ridge; over a
    /// gable one on posts lies under them.
    pub fn ridge_between(&self) -> bool {
        let under = self.timber() && self.net.ridge_stands() && !self.s.hipped();
        self.of(PartKind::Ridge).is_some() && !under
    }

    /// The underside of a hip or a valley as a line along it in plan from the corner of the
    /// walls: its height at the corner and its slope, on the band along the eaves or above it.
    pub fn leg_line(&self, k: PartKind, on_band: bool) -> [f64; 2] {
        let f = &self.s.faces[0];
        let (tan, z) = match f.band {
            Some((tan, _)) if on_band => (tan, 0.0),
            Some((tan, to)) => (f.tan, to * (tan - f.tan)),
            None => (f.tan, 0.0),
        };
        [
            f.z + self.lay.lift + z - self.lay.below(k, tan),
            along_hip(tan),
        ]
    }

    /// Where the two pieces of a hip or a valley meet, along it in plan from the corner of the
    /// walls, and how much farther out their upper edges do.
    pub fn leg_turn(&self, k: PartKind) -> Option<[f64; 2]> {
        self.s.faces[0].band?;
        let (low, up) = (self.leg_line(k, true), self.leg_line(k, false));
        let high = self.high(k);
        Some(bend(low, up, [low[1], up[1]].map(|t| high * steep(t))))
    }

    /// How much farther out the upper edges of the two pieces of a rafter `high` mm high meet than
    /// their lower ones do, seen from above.
    pub fn rafter_turn(&self, high: f64) -> Option<f64> {
        let f = &self.s.faces[0];
        let (tan, at) = f.band?;
        let highs = [high * steep(tan), high * steep(f.tan)];
        Some(bend([0.0, tan], [at * (tan - f.tan), f.tan], highs)[1])
    }

    /// The middle of the covers over the bend of a hip or a valley, along it in plan from the
    /// corner of the walls, and how steep they are: between the two ways of that.
    pub fn bent_covers(&self, k: PartKind) -> Option<[f64; 2]> {
        let [r, out] = self.leg_turn(k)?;
        let low = self.leg_line(k, true)[1];
        let tan = out / (self.high(k) * steep(low) - out * low);
        Some([r - out / 2.0, tan])
    }

    fn leg_at(&self, k: PartKind, r: f64) -> f64 {
        let band = self.s.faces[0].band.is_some_and(|b| r < b.1 * SQRT_2);
        let [z, tan] = self.leg_line(k, band);
        z + r * tan
    }

    /// How far in the middle of the shoe of a hip or a valley is ([`Lay::leg_shift`]).
    pub fn leg_shift(&self, k: PartKind) -> f64 {
        let foot = self.own(JointKind::HipFoot, valley(k)).iter();
        let mut size = foot.filter_map(|f| match f {
            Fix::Shoe {
                long_mm, wide_mm, ..
            }
            | Fix::Embedded {
                long_mm, wide_mm, ..
            } => Some((*long_mm, *wide_mm)),
            _ => None,
        });
        size.next()
            .map_or(0.0, |(long, wide)| self.lay.leg_shift(k, long, wide))
    }

    /// Whether a ridge ends at a place of the plan, and by its far end.
    fn ends_at(&self, r: &Top, p: [f64; 2]) -> Option<bool> {
        let (s, across) = if r.along_x {
            (p[0], p[1])
        } else {
            (p[1], p[0])
        };
        let near = |v: f64| (across - r.pos).abs() + (s - v).abs() < 1.0;
        match (near(r.lo), near(r.hi)) {
            (true, _) => Some(false),
            (_, true) => Some(true),
            _ => None,
        }
    }

    /// How far the ridge at the top of a valley goes on past that, where a hip comes down to it:
    /// to the plates on the sides of the hip.
    pub fn star_out(&self) -> f64 {
        let half = self.side(PartKind::Hip).max(self.side(PartKind::Valley)) / 2.0;
        half * SQRT_2 - self.side(PartKind::Ridge) / 2.0
    }

    /// How far from the place where a valley ends at its top, seen from above and along it, the
    /// cut reaches that a member of the kind begins with there.
    pub fn cut_at_star(&self, k: PartKind) -> f64 {
        let ridge = self.side(PartKind::Ridge) / 2.0;
        let own = self.side(k) / 2.0;
        match k {
            PartKind::Valley => ridge * SQRT_2 + own,
            PartKind::Hip => {
                let valley = self.s.creases.iter().find(|c| c.valley);
                let out = valley.and_then(|c| {
                    let p = along_crease(c, c.to);
                    let (r, _) = self.star_ridge_at(p)?;
                    Some(self.at_star(r, p))
                });
                out.unwrap_or(0.0) * SQRT_2 + own
            }
            _ => ridge,
        }
    }

    pub fn held(&self, kind: JointKind, of: Option<PartKind>) -> &[Fix] {
        let same = |j: &&Joint| j.kind == kind && (of.is_none() || j.of == of);
        self.joints.iter().find(same).map_or(&[], |j| &j.held)
    }

    /// The same of just that member.
    pub fn own(&self, kind: JointKind, of: Option<PartKind>) -> &[Fix] {
        let own = |j: &&Joint| j.kind == kind && j.of == of;
        self.joints.iter().find(own).map_or(&[], |j| &j.held)
    }

    /// What holds the foot of a post: of one that stands askew, under a hip, its own.
    pub fn foot(&self, askew: bool) -> &[Fix] {
        self.own(JointKind::PostFoot, askew.then_some(PartKind::Hip))
    }

    /// How far beyond the last rafter of a gable the wood goes on that the angle on its outer
    /// side is nailed to.
    fn past_last(&self, kind: JointKind) -> f64 {
        let own = self.held(kind, Some(PartKind::Edge));
        let held = if own.is_empty() {
            self.held(kind, None)
        } else {
            own
        };
        let wide = self.side(PartKind::Edge).max(self.side(PartKind::Rafter));
        let covered =
            kind == JointKind::Ridge && held.iter().any(|f| matches!(f, Fix::Covers { .. }));
        let covers = if covered { RIDGE_COVER_MM } else { 0.0 };
        under_angle(held, wide, covers)
            .unwrap_or(0.0)
            .max(wide / 2.0)
    }

    /// The same of what bears it.
    fn beyond(&self, kind: JointKind) -> f64 {
        if self.timber() {
            self.past_last(kind).max(ON_MM)
        } else {
            ON_MM
        }
    }

    /// Whether nothing but plates goes from the top of a valley to the place beside it where the
    /// hips meet: there is no room for wood between them.
    fn steel_alone(&self) -> bool {
        let held = self.own(JointKind::HipTop, Some(PartKind::Valley)).iter();
        held.copied()
            .any(|f| matches!(f, Fix::Bent { short: Some(h), .. } if h.shelf.long_mm == 0.0))
    }

    /// The members of the scheme as they are cut.
    pub fn cuts(&self) -> Vec<Cut> {
        let mut out = Vec::new();
        for (n, x) in self.net.sticks.iter().enumerate() {
            if x.kind == PartKind::Ridge && self.s.at_ridge.on.is_some() {
                // One of the plates.
                continue;
            }
            if x.kind == PartKind::Hip && star::short(self.s, x.on) && self.steel_alone() {
                continue;
            }
            let mut made = self.z.of(self.stands, n).made;
            if let Some(b) = self.narrow_ridge(x) {
                made.b_mm = b;
            }
            if self.too_short(x) {
                made = flat(made.h_mm);
            }
            for q in pieces(self.net, n) {
                let m = match x.kind {
                    PartKind::Hip | PartKind::Valley => self.leg(x, &q),
                    PartKind::Girder => self.girder(x),
                    PartKind::Purlin => self.purlin(x),
                    PartKind::Ridge => self.ridge(x),
                    PartKind::Post => self.post(n),
                    _ => self.rafter(x, &q),
                };
                let Some(m) = m else { continue };
                let long = board(&m, &made);
                // A beam goes on beyond the axis of its first post.
                let on = match x.kind {
                    PartKind::Purlin | PartKind::Ridge | PartKind::Girder => {
                        self.before(&m, x.nodes[q.from])
                    }
                    _ => 0.0,
                };
                let on = (on / 10.0).round() as i64 * 10;
                out.push(Cut {
                    kind: x.kind,
                    made: made.clone(),
                    long,
                    splices: self.spliced(n, &q).into_iter().map(|at| at + on).collect(),
                    member: m,
                    stick: Some(n),
                    piece: Some(q),
                });
            }
        }
        out
    }

    /// How much of its sharp corner a leg of steel in the valley `c` has in the way of the ridge
    /// that is all but beside the one it comes to.
    fn tip(&self, c: &Crease) -> Option<i64> {
        /// Between them there.
        const APART_MM: f64 = 2.0;
        let apart = short_hip(self.s, along_crease(c, c.to)).filter(|_| !self.timber())?;
        let [ridge, leg] = [PartKind::Ridge, PartKind::Valley].map(|k| self.side(k) / 2.0);
        // Its side beside the end of that ridge, from the middle of this.
        let side = (ridge - apart).max(0.0) + 2.0 * apart - leg * SQRT_2;
        (side < ridge).then(|| (leg * SQRT_2 - apart + APART_MM).ceil() as i64)
    }

    /// Whether a hip of steel from the top of a valley to the place beside it where two others meet
    /// is shorter than it is wide: between two wings all but alike there is room for a flat alone.
    fn too_short(&self, x: &Stick) -> bool {
        const LEAST_MM: f64 = 10.0;
        if self.timber() || x.kind != PartKind::Hip {
            return false;
        }
        let c = &self.s.creases[x.on];
        let long = (c.to - c.from - self.star_out()) * SQRT_2;
        c.from >= 0.0 && long < self.side(PartKind::Hip) + LEAST_MM
    }

    /// Where the piece `q` of the member number `n` is spliced, along it from its lower end.
    fn spliced(&self, n: usize, q: &Piece) -> Vec<i64> {
        let mine = self.splices.iter();
        let mine = mine.filter(|s| s.stick == n && s.at >= q.start && s.at <= q.start + q.long);
        mine.map(|s| ((s.at - q.start) / 10.0).round() as i64 * 10)
            .collect()
    }

    /// How far along the member `m` the joint `j` of the net is, seen from above.
    fn before(&self, m: &Member, j: usize) -> f64 {
        let at = self.net.joints[j];
        let way = [0, 1].map(|i| (m.b[i] - m.a[i]) as f64);
        let far = [0, 1].map(|i| at[i] - m.a[i] as f64);
        let long = (way[0] * way[0] + way[1] * way[1]).sqrt().max(1.0);
        (far[0] * way[0] + far[1] * way[1]) / long
    }

    fn rafter(&self, x: &Stick, q: &Piece) -> Option<Member> {
        let f = &self.s.faces[x.face?];
        let high = self.high(PartKind::Rafter);
        let last = q.to + 1 == x.nodes.len();
        let from = x.at[q.from];
        let mut ends = [End::Square; 2];
        let mut to = x.at[q.to];
        // To its left the coordinate along the eaves grows, or falls.
        let grows = f.along_x == (f.inwards < 0.0);
        let mut start = from;
        if let Some((c, at)) = self.begins_at(x).filter(|_| q.from == 0) {
            // Along the side of the valley, farther down where that is lower.
            let deep = if x.stops[0] == Stop::Hung {
                self.before_side(x, false)
            } else {
                0.0
            };
            let at = at + (self.side(PartKind::Valley) / 2.0 + deep) * SQRT_2;
            let half = self.side(PartKind::Rafter) / 2.0;
            let low = c.way[usize::from(!f.along_x)] < 0.0;
            if at >= half - f.eaves {
                start = at;
                ends[0] = if low == grows { End::Left } else { End::Right };
            } else if at > -half - f.eaves {
                // Beside the very end of it.
                start = at + half;
            }
        }
        if last && x.links[1].is_some() {
            if let Some(c) = self.leans_at(x) {
                to -= (self.side(PartKind::Hip) / 2.0 + self.before_side(x, true)) * SQRT_2;
                // The slope is wider on the side of the middle of the house: there it goes on
                // farther along the hip.
                let low = c.way[usize::from(!f.along_x)] > 0.0;
                ends[1] = if low == grows { End::Left } else { End::Right };
            } else {
                to = f.top(x.s);
                if self.ridge_between() {
                    to -= self.side(PartKind::Ridge) / 2.0;
                }
            }
        }
        let up = |v: [f64; 3]| [v[0], v[1], v[2] + self.lay.lift];
        let mut m = member(up(f.at(x.s, start)), up(f.at(x.s, to)));
        let from = start;
        m.ends = ends;
        let mut lean = [0.0; 2];
        if let Some(out) = self.rafter_turn(high) {
            // The two pieces meet in a cut between their two ways.
            if q.from > 0 {
                lean[0] = out;
            }
            if !last {
                lean[1] = -out;
            }
        }
        if lean != [0.0; 2] {
            m.lean_mm = Some(lean.map(|v| v.round() as i64));
        }
        if !self.timber() {
            // Beside the end of the walls its shoe stands on the side of the house: beyond that
            // there is no concrete for the studs. So it does beside the leg of a valley, and away
            // from the shoe of a beam of the roof.
            const END_MM: f64 = 200.0;
            const VALLEY_MM: f64 = 330.0;
            const BEAM_MM: f64 = 300.0;
            let (right, end) = if grows {
                (x.s - f.from, f.ends[0])
            } else {
                (f.to - x.s, f.ends[1])
            };
            let clear = if end == Side::Valley {
                VALLEY_MM
            } else {
                END_MM
            };
            let right_of = |v: f64| if grows { x.s - v } else { v - x.s };
            let beam = self.beam_ends(x).map(right_of);
            let near = |a: &f64, b: &f64| a.abs().total_cmp(&b.abs());
            m.back_left = match beam.filter(|v| v.abs() < BEAM_MM).min_by(near) {
                Some(v) => v > 0.0,
                None => right < clear,
            };
            return Some(m);
        }
        let mut put = |at: f64, wide: f64, z: f64| {
            // No farther than its own end.
            let wide = wide.min(to - at);
            m.seats.push(Seat {
                at_mm: (at - from).round().max(0.0) as i64,
                long_mm: wide.round() as i64,
                z_mm: z.round() as i64,
            });
        };
        let plate = rules().timber.plate_wide_mm;
        for k in q.from..=q.to {
            let t = x.at[k];
            let wide = match x.stops[k] {
                Stop::Plate | Stop::Beam => plate,
                Stop::Purlin => self.side(PartKind::Purlin),
                Stop::Top if self.leans_at(x).is_none() && !self.ridge_between() => {
                    let wide = self.side(PartKind::Ridge);
                    if wide > 0.0 {
                        put(f.deep - wide / 2.0, wide / 2.0, self.under(f, f.deep));
                    }
                    continue;
                }
                _ => continue,
            };
            // On the bend it belongs to both pieces.
            let start = t - wide / 2.0;
            let rest = if start < from { from - start } else { 0.0 };
            let purlin = x.stops[k] == Stop::Purlin;
            put(
                start.max(from),
                wide - rest,
                self.top_at(f, t, wide, purlin),
            );
        }
        Some(m)
    }

    /// The hip a rafter ends on.
    pub fn leans_at(&self, x: &Stick) -> Option<&Crease> {
        let f = &self.s.faces[x.face?];
        let hip = !f.is_level(x.s) && x.stops.last() == Some(&Stop::Top);
        self.crease(x, f.top(x.s), false).filter(|_| hip)
    }

    /// The same of the valley, with how far in the middle of that is there.
    pub fn begins_at(&self, x: &Stick) -> Option<(&Crease, f64)> {
        let i = x.face?;
        let f = &self.s.faces[i];
        let k = usize::from(!f.along_x);
        let own = self.s.creases.iter();
        let own = own.filter(|c| c.valley && c.faces.contains(&i));
        let own = own.map(|c| (c, (x.s - c.corner[k]) * c.way[k]));
        // At the eaves two valleys are far from each other.
        own.filter(|(c, t)| *t <= c.to)
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn crease(&self, x: &Stick, t: f64, valley: bool) -> Option<&Crease> {
        let i = x.face?;
        let p = self.s.faces[i].at(x.s, t);
        self.s.creases.iter().find(|c| {
            let q = along_crease(c, t);
            let near = (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < 4.0;
            c.valley == valley && c.faces.contains(&i) && near
        })
    }

    /// How far before the side of its hip or of its valley a jack rafter ends, or begins: at a
    /// cover on that, or in a hanger.
    fn before_side(&self, x: &Stick, upper: bool) -> f64 {
        let leg = (!upper).then_some(PartKind::Valley);
        let mut held = self.held(JointKind::Jack, leg).iter();
        let hanger = held.find_map(|f| match f {
            Fix::Hanger { t_mm, .. } => Some(t_mm + SCREWS_MM),
            _ => None,
        });
        self.beside_covers(x, upper).max(hanger.unwrap_or(0.0))
    }

    /// Where beams of the roof end on the concrete a rafter rests on, along its eaves.
    fn beam_ends<'b>(&'b self, x: &'b Stick) -> impl Iterator<Item = f64> + 'b {
        const ON_MM: f64 = 100.0;
        let beams = self.net.sticks.iter();
        let beams = beams.filter(|x| x.kind == PartKind::Girder);
        let ends = beams.flat_map(|x| x.nodes.first().into_iter().chain(x.nodes.last()));
        let rests = x.stops.iter().zip(&x.at);
        let rests = rests.filter(|(stop, _)| matches!(stop, Stop::Plate | Stop::Beam));
        let rests: Vec<f64> = rests.map(|x| *x.1).collect();
        let face = x.face.map(|i| &self.s.faces[i]);
        ends.filter_map(move |j| {
            let (f, p) = (face?, self.net.joints[*j]);
            let (s, across) = if f.along_x {
                (p[0], p[1])
            } else {
                (p[1], p[0])
            };
            let t = (across - f.foot) * f.inwards;
            rests.iter().any(|at| (at - t).abs() < ON_MM).then_some(s)
        })
    }

    /// How thick the cover is a jack rafter ends at, or begins: that on the side of its hip or
    /// valley where this bends or is spliced, else nothing.
    pub fn beside_covers(&self, x: &Stick, upper: bool) -> f64 {
        let Some(link) = x.links[usize::from(upper)] else {
            return 0.0;
        };
        let node = self.net.bars[link].0[usize::from(upper)];
        let of = if upper {
            PartKind::Hip
        } else {
            PartKind::Valley
        };
        let hips = self.net.sticks.iter().enumerate();
        let mut hips = hips.filter(|(_, h)| h.kind == of);
        let Some((n, k, h)) = hips.find_map(|(n, h)| {
            let k = h.nodes.iter().position(|j| *j == node)?;
            Some((n, k, h))
        }) else {
            return 0.0;
        };
        // How far along the hip each of its joints is, seen from above.
        let flat: Vec<f64> = h.at.iter().map(|t| (t - h.at[0]) * SQRT_2).collect();
        // It comes to the side of the hip before it would come to its axis, and to the cover
        // before that; the rest is half of its own width there, with a little to spare.
        let half = self.side(of) / 2.0;
        let own = self.side(PartKind::Rafter) * FRAC_1_SQRT_2 + 15.0;
        let tan = along_hip(self.s.faces[0].tan);
        let on = |kind: JointKind, tan: f64, places: Vec<f64>| {
            let covers = self.held(kind, Some(of)).iter().find_map(|f| match f {
                Fix::Covers {
                    long_mm,
                    t_mm,
                    high_mm,
                    ..
                }
                | Fix::WeldPlates {
                    long_mm,
                    t_mm,
                    high_mm,
                    ..
                } => {
                    // Its upper corner is the farthest from the middle, seen from above.
                    Some(((long_mm + high_mm * tan) / 2.0 / steep(tan), *t_mm))
                }
                _ => None,
            });
            covers.filter(|(far, t)| {
                // With a hip it meets before its axis, with a valley beyond that.
                let here = if upper {
                    [flat[k] - half - t - own, flat[k] - half + own]
                } else {
                    [flat[k] + half - own, flat[k] + half + t + own]
                };
                places
                    .iter()
                    .any(|p| here[0] < p + far && here[1] > p - far)
            })
        };
        // The covers at the bend are about the middle of the cut there, that leans.
        let bent = self.bent_covers(of).filter(|_| !h.bends.is_empty());
        // The covers of a splice are about the middle of the cut across the hip, that begins there.
        let back = self.high(of) / 2.0 * tan / steep(tan);
        let cuts = pieces(self.net, n)
            .into_iter()
            .filter_map(|q| Some((self.leg(h, &q)?, q)));
        let cuts = cuts.flat_map(|(m, q)| {
            let from = self.before(&m, h.nodes[0]) + back;
            let of = self.spliced(n, &q).into_iter();
            of.map(move |at| at as f64 / Way::of(&m).steep() - from)
        });
        let both = [
            on(
                JointKind::Break,
                bent.map_or(tan, |b| b[1]),
                bent.iter().map(|b| b[0] - h.at[0] * SQRT_2).collect(),
            ),
            on(JointKind::Splice, tan, cuts.collect()),
        ];
        both.into_iter().flatten().map(|c| c.1).fold(0.0, f64::max)
    }

    /// A hip or a valley.
    fn leg(&self, x: &Stick, q: &Piece) -> Option<Member> {
        let me = self.of(x.kind)?;
        // Where the walls cross it goes in from, and the way in.
        let c = &self.s.creases[x.on];
        let (corner, way) = (c.corner, c.way.map(|v| v / SQRT_2));
        let last = q.to + 1 == x.nodes.len();
        let f = &self.s.faces[0];
        let banded = f.band.is_some_and(|b| x.at[q.from] < b.1 - 1.0);
        let [z, tan] = self.leg_line(x.kind, banded);
        let at = |r: f64| [corner[0] + way[0] * r, corner[1] + way[1] * r, z + r * tan];
        let mut lean = [0.0; 2];
        let turn = self.leg_turn(x.kind);
        let mut from = x.at[q.from] * SQRT_2;
        let mut to = x.at[q.to] * SQRT_2;
        if let (Some([r, out]), true) = (turn, q.from > 0) {
            (from, lean[0]) = (r, out);
        }
        if let (Some([r, out]), false) = (turn, last) {
            (to, lean[1]) = (r, -out);
        }
        // Two cuts at half of a right angle: each hip has a quarter of the place where they meet.
        let mut ends = [End::Square; 2];
        if q.from == 0 && c.from < 0.0 && !c.valley {
            ends[0] = End::Point;
        }
        if q.from == 0 && c.from >= 0.0 {
            // At the end of the ridge at the top of a valley, along that.
            let (r, high) = self.star_ridge_at(along_crease(c, c.from))?;
            let away = if high { -1.0 } else { 1.0 };
            let k = usize::from(!r.along_x);
            from = (c.from + self.star_out()) * SQRT_2;
            // To the left of the way up: the side that goes on farther to the ridge.
            let left = [-way[1], way[0]];
            ends[0] = if left[k] * away < 0.0 {
                End::Left
            } else {
                End::Right
            };
        }
        if last {
            to = c.to * SQRT_2;
            ends[1] = End::Point;
            if let Some((r, back)) = self.star_top(c) {
                to -= back * SQRT_2;
                if let Some(side) = r {
                    let left = [-way[1], way[0]];
                    ends[1] = if left[0] * side[0] + left[1] * side[1] > 0.0 {
                        End::Left
                    } else {
                        End::Right
                    };
                }
            }
        }
        let mut m = member(at(from), at(to));
        m.ends = ends;
        if last && c.valley {
            m.tip_mm = self.tip(c);
        }
        if lean != [0.0; 2] {
            m.lean_mm = Some(lean.map(|v| v.round() as i64));
        }
        if !self.timber() {
            return Some(m);
        }
        for k in q.from..=q.to {
            let mut put = |at: f64, long: f64, z: f64| {
                m.seats.push(Seat {
                    at_mm: (at - from).round().max(0.0) as i64,
                    long_mm: long.round() as i64,
                    z_mm: z.round() as i64,
                });
            };
            if x.stops[k] == Stop::Plate {
                let shift = self.leg_shift(x.kind);
                let tan = f.tan_at(0.0);
                let heel = shift - HIP_SEAT_MM / 2.0;
                // The cut goes on level until it comes out of the hip.
                put(
                    heel,
                    2.0 * me.high,
                    f.z + self.lay.leg_seat(x.kind, tan, shift),
                );
                let up = self.lay.below(x.kind, tan);
                if up > 1.0 && q.from == 0 {
                    m.tail_mm = Some([(heel - from).round() as i64, up.round() as i64]);
                }
            }
        }
        m.seats.sort_by_key(|s| s.at_mm);
        Some(m)
    }

    /// The ridge that ends at a place of the plan where a valley ends too: of two the one that
    /// goes on past there; and whether that is its far end.
    pub fn star_ridge_at(&self, p: [f64; 2]) -> Option<(&Top, bool)> {
        self.s
            .ridges
            .iter()
            .find_map(|r| self.ends_at(r, p).map(|high| (r, high)))
    }

    /// How far before the end of a hip or a valley `c` it is cut where other than two hips meet
    /// there, seen from above along a wall, and the way out of the side of the ridge it is cut
    /// along; into the corner between two ridges with a point. Nothing at the end of a ridge
    /// that two hips hold.
    fn star_top(&self, c: &Crease) -> Option<(Option<[f64; 2]>, f64)> {
        let p = along_crease(c, c.to);
        let here = |o: &Crease| {
            let q = along_crease(o, o.to);
            (q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1.0
        };
        if !self.s.creases.iter().any(|o| o.valley && here(o)) {
            return None;
        }
        let half = self.side(PartKind::Ridge) / 2.0;
        let ends = self
            .s
            .ridges
            .iter()
            .filter_map(|r| Some((r, self.ends_at(r, p)?)));
        let ends: Vec<(&Top, bool)> = ends.collect();
        let (first, high) = ends.first()?;
        if c.valley {
            if ends.len() > 1 {
                return Some((None, half));
            }
            // At the side of the ridge it comes to.
            let k = usize::from(first.along_x);
            let mut out = [0.0; 2];
            out[k] = -c.way[k];
            return Some((Some(out), half));
        }
        // At the end of the ridge that goes on past there.
        let k = usize::from(!first.along_x);
        let mut out = [0.0; 2];
        out[k] = if *high { 1.0 } else { -1.0 };
        Some((Some(out), half))
    }

    /// A beam under a post: on the shoes on the concrete at both its ends.
    fn girder(&self, x: &Stick) -> Option<Member> {
        let [a, b] = [0, x.nodes.len() - 1].map(|k| self.net.joints[x.nodes[k]]);
        let along = usize::from((b[1] - a[1]).abs() > (b[0] - a[0]).abs());
        let base = rules().steel.foot.thick_mm;
        let end = |p: [f64; 3], out: f64| {
            let mut q = [p[0], p[1], p[2] + base];
            q[along] += out;
            q
        };
        let mut m = member(end(a, -GIRDER_ON_MM), end(b, GIRDER_ON_MM));
        // Over a wall it comes right under the battens.
        let tan = self.s.faces[0].tan_at(-1.0);
        let (cut, _) = self.lay.over_beam(tan, self.of(PartKind::Girder)?);
        let on = [a, b].map(|p| self.s.on_wall([p[0], p[1]]));
        if cut[1] > 0.0 && on.contains(&true) {
            m.over_mm = Some(on.map(|here| if here { cut.map(|v| v as i64) } else { [0, 0] }));
        }
        Some(m)
    }

    fn purlin(&self, x: &Stick) -> Option<Member> {
        let f = &self.s.faces[x.face?];
        let me = self.of(PartKind::Purlin)?;
        let on = self.beyond(JointKind::Middle);
        let (mut lo, mut hi) = (x.at[0] - on, x.at[x.at.len() - 1] + on);
        // Far enough beyond its last posts for the bolts on their heads.
        let post = beyond_post(
            self.held(JointKind::PostTop, Some(PartKind::Purlin)),
            self.high(PartKind::Post),
        );
        let posts = x.at.iter().zip(&x.stops).filter(|(_, s)| **s == Stop::Post);
        for (at, _) in posts {
            lo = lo.min(at - post.unwrap_or(0.0));
            hi = hi.max(at + post.unwrap_or(0.0));
        }
        // Clear of the sides of the hips and of the valleys.
        let k = usize::from(!f.along_x);
        let mine = self.s.creases.iter();
        let mine = mine.filter(|c| c.faces.contains(&x.face.unwrap_or(0)));
        for c in mine.filter(|c| x.s >= c.from && x.s <= c.to) {
            let leg = if c.valley {
                PartKind::Valley
            } else {
                PartKind::Hip
            };
            let clear = me.side / 2.0 + self.side(leg) / SQRT_2 + 10.0;
            let own = along_crease(c, x.s)[k];
            if own < (x.at[0] + x.at[x.at.len() - 1]) / 2.0 {
                lo = lo.max(own + clear);
            } else {
                hi = hi.min(own - clear);
            }
        }
        let [lo, hi] = met(x, [lo, hi]);
        let z = self.top_at(f, x.s, me.side, true) - me.high;
        let at = |s: f64| {
            let p = f.at(s, x.s);
            [p[0], p[1], z]
        };
        Some(member(at(lo), at(hi)))
    }

    /// How wide a ridge is that is hardly there: no wider than the plates that go from hip to hip
    /// past it leave room for.
    fn narrow_ridge(&self, x: &Stick) -> Option<f64> {
        if x.kind != PartKind::Ridge || !self.timber() || !self.s.whole || !self.s.hipped() {
            return None;
        }
        let long = x.at[x.at.len() - 1] - x.at[0];
        let room = 2.0 * (self.side(PartKind::Hip) * FRAC_1_SQRT_2 - long / 2.0 - 2.0);
        let room = (room / 5.0).floor() * 5.0;
        (long < SHORT_MM && room > 0.0 && room < self.side(PartKind::Ridge)).then_some(room)
    }

    fn ridge(&self, x: &Stick) -> Option<Member> {
        let r = &self.s.ridges[x.on];
        let me = self.of(PartKind::Ridge)?;
        let f = &self.s.faces[r.faces[0]];
        let top = self.under(f, r.deep);
        // From hip to hip; over a gable a board between the rafters ends with the last of them, a
        // beam under them goes on.
        let post = beyond_post(
            self.held(JointKind::PostTop, Some(PartKind::Ridge)),
            self.high(PartKind::Post),
        );
        let over_gable = if self.ridge_between() {
            // A post near by has an angle on its outer side too.
            let last = [r.lo, r.hi].map(|s| {
                let posts = x.at.iter().zip(&x.stops).filter(|(_, k)| **k == Stop::Post);
                let far = posts.map(|(at, _)| post.unwrap_or(0.0) - (at - s).abs());
                far.fold(0.0, f64::max)
            });
            self.past_last(JointKind::Ridge).max(last[0].max(last[1]))
        } else {
            self.beyond(JointKind::Ridge).max(post.unwrap_or(0.0))
        };
        let on = [r.lo, r.hi].map(|s| {
            let p = if r.along_x { [s, r.pos] } else { [r.pos, s] };
            let gable = f.ends.iter().zip([f.from, f.to]);
            let mut gable = gable.filter(|(e, _)| **e == Side::Gable);
            if gable.any(|(_, v)| (v - s).abs() < 1.0) {
                return over_gable;
            }
            self.at_star(r, p)
        });
        let z = if self.ridge_between() {
            // Its upper edges lie in the tops of the rafters.
            let up = self.high(PartKind::Rafter) * steep(f.tan) - me.side / 2.0 * f.tan;
            top + up - me.high
        } else {
            top - me.high
        };
        let at = |s: f64| {
            if r.along_x {
                [s, r.pos, z]
            } else {
                [r.pos, s, z]
            }
        };
        let [lo, hi] = met(x, [r.lo - on[0], r.hi + on[1]]);
        Some(member(at(lo), at(hi)))
    }

    /// How far a ridge goes on past the place `p` it ends at where a valley ends there too; less
    /// than nothing where it ends at the side of another one.
    fn at_star(&self, r: &Top, p: [f64; 2]) -> f64 {
        let valley = |c: &Crease| {
            let q = along_crease(c, c.to);
            c.valley && (q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1.0
        };
        if !self.s.creases.iter().any(valley) {
            return 0.0;
        }
        let half = self.side(PartKind::Ridge) / 2.0;
        let others = self
            .s
            .ridges
            .iter()
            .filter(|o| self.ends_at(o, p).is_some());
        let all: Vec<&Top> = others.collect();
        match (all.len(), all.first().is_some_and(|o| *o == r)) {
            (1, _) => self.star_out(),
            (_, true) => half,
            _ => -half,
        }
    }

    pub fn post(&self, n: usize) -> Option<Member> {
        let x = &self.net.sticks[n];
        let foot = self.net.joints[x.nodes[0]];
        let (kind, on, k) = self.net.borne(n)?;
        let borne = &self.net.sticks[on];
        // On the plate of its shoe, over the concrete or over a beam.
        let mut base = rules().steel.foot.thick_mm;
        if self.net.on_girders.contains_key(&n) {
            let foot = self.own(JointKind::PostFoot, Some(PartKind::Girder)).iter();
            let plate = foot.filter_map(|f| match f {
                Fix::Cap { t_mm, .. } => Some(*t_mm),
                Fix::Weld { .. } => Some(HEAD_MM),
                _ => None,
            });
            base += self.high(PartKind::Girder) + plate.fold(0.0, f64::max) - LINK_MM;
        }
        let (under, turn) = match kind {
            PartKind::Hip | PartKind::Valley => {
                // Along the hip, its head cut as steep as that is.
                let end = self.net.joints[borne.nodes[borne.nodes.len() - 1]];
                let turn = match (end[0] > foot[0], end[1] > foot[1]) {
                    (true, true) => 45,
                    (false, true) => 135,
                    (false, false) => 225,
                    _ => 315,
                };
                (self.leg_at(kind, borne.at[k] * SQRT_2), turn)
            }
            PartKind::Purlin => {
                let f = &self.s.faces[borne.face?];
                let me = self.of(PartKind::Purlin)?;
                let turn = if f.along_x { 0 } else { 90 };
                (self.top_at(f, borne.s, me.side, true) - me.high, turn)
            }
            _ => {
                let r = &self.s.ridges[borne.on];
                let turn = if r.along_x { 0 } else { 90 };
                (self.ridge(borne)?.a[2] as f64, turn)
            }
        };
        let joint = if self.net.joins(n) {
            JointKind::Splice
        } else {
            JointKind::PostTop
        };
        let cap = self.held(joint, Some(kind)).iter();
        let cap = cap.filter_map(|f| match f {
            Fix::Cap { t_mm, .. } => Some(*t_mm),
            Fix::Weld { .. } => Some(HEAD_MM),
            _ => None,
        });
        let tan = match kind {
            PartKind::Hip | PartKind::Valley => along_hip(self.s.faces[0].tan_at(borne.at[k])),
            _ => 0.0,
        };
        let head = under - cap.fold(0.0, f64::max) * steep(tan);
        let mut m = member([foot[0], foot[1], foot[2] + base], [foot[0], foot[1], head]);
        m.turn_deg = Some(turn);
        if tan > 0.0 {
            m.lean_mm = Some([0, (self.high(PartKind::Post) * tan).round() as i64]);
        }
        Some(m)
    }

    /// A plate on a beam inside the house, `t` in on the slope `i`, without what of it would be in
    /// the way of a hip or of a valley that comes down over that.
    fn beside_legs(&self, i: usize, t: f64, (mut lo, mut hi): (f64, f64)) -> (f64, f64) {
        const CLEAR_MM: f64 = 10.0;
        let k = usize::from(!self.s.faces[i].along_x);
        let mine = self.s.creases.iter().filter(|c| c.faces.contains(&i));
        for c in mine.filter(|c| c.from <= t && t <= c.to) {
            let leg = if c.valley {
                PartKind::Valley
            } else {
                PartKind::Hip
            };
            let half = self.side(leg) / SQRT_2 + rules().timber.plate_wide_mm / 2.0;
            let at = c.corner[k] + c.way[k] * t;
            // The slope lies beside a hip where that comes from, beside a valley where it goes.
            if (c.way[k] > 0.0) != c.valley {
                lo = lo.max(at + half + CLEAR_MM);
            } else {
                hi = hi.min(at - half - CLEAR_MM);
            }
        }
        (lo, hi)
    }

    /// Whether a beam under a post is in the way of a hip or of a valley that comes down over it.
    pub fn under_legs(&self) -> bool {
        const CLEAR_MM: f64 = 5.0;
        let half = self.side(PartKind::Girder) / SQRT_2;
        let beams = self
            .net
            .sticks
            .iter()
            .filter(|x| x.kind == PartKind::Girder);
        beams.filter_map(|x| self.girder(x)).any(|m| {
            let k = usize::from(m.a[1] == m.b[1]);
            let [pos, lo, hi] = [m.a[k], m.a[1 - k], m.b[1 - k]].map(|v| v as f64);
            let top = m.a[2] as f64 + self.high(PartKind::Girder);
            self.s.creases.iter().any(|c| {
                let leg = if c.valley {
                    PartKind::Valley
                } else {
                    PartKind::Hip
                };
                let t = (pos - c.corner[k]) * c.way[k];
                let there = c.corner[1 - k] + c.way[1 - k] * t;
                // Where the lowest of it is over the beam.
                let less = half + self.side(leg) / 2.0;
                let on = t >= c.from && t <= c.to && there > lo - less && there < hi + less;
                on && self.leg_at(leg, t * SQRT_2 - less) < top + CLEAR_MM
            })
        })
    }

    /// A plate on the wall without what of it would be on the shoe of a valley at an end of that.
    fn beside_valley(&self, f: &Face, t: f64, (mut lo, mut hi): (f64, f64)) -> (f64, f64) {
        const CLEAR_MM: f64 = 10.0;
        let shoe = self.own(JointKind::HipFoot, Some(PartKind::Valley)).iter();
        let mut size = shoe.filter_map(|x| match x {
            Fix::Shoe {
                long_mm, wide_mm, ..
            } => Some((*long_mm, *wide_mm)),
            _ => None,
        });
        let Some((long, wide)) = size.next().filter(|_| t.abs() < 1.0) else {
            return (lo, hi);
        };
        // Along the concrete that goes on there it lies as long as it is; else it is turned with
        // the valley, and a corner of it goes farther.
        let far = if self.lay.at_end {
            (long / 2.0 - self.leg_shift(PartKind::Valley) + wide / 2.0) / SQRT_2
        } else {
            long.max(wide) / 2.0
        } + CLEAR_MM;
        let k = usize::from(!f.along_x);
        for c in self.s.creases.iter().filter(|c| c.valley) {
            let on = (f.foot - c.corner[1 - k]).abs() < 1.0;
            let at = c.corner[k];
            if !on || at < lo - far || at > hi + far {
                continue;
            }
            // The wall goes on from there away from the valley.
            if c.way[k] < 0.0 {
                lo = lo.max(at + far);
            } else {
                hi = hi.min(at - far);
            }
        }
        (lo, hi)
    }

    /// What is left of a plate under the rafters of a slope at `t` between two places along it
    /// where beams that carry posts end on the same concrete.
    fn beside_girders(&self, f: &Face, t: f64, whole: (f64, f64)) -> Vec<(f64, f64)> {
        const CLEAR_MM: f64 = 10.0;
        let shoe = self.own(JointKind::Beam, Some(PartKind::Girder)).iter();
        let mut long = shoe.filter_map(|x| match x {
            Fix::Shoe { long_mm, .. } => Some(*long_mm),
            _ => None,
        });
        let half = long.next().unwrap_or(0.0) / 2.0 + CLEAR_MM;
        let line = f.at(0.0, t);
        let (s, across) = if f.along_x { (0, 1) } else { (1, 0) };
        let girders = self
            .net
            .sticks
            .iter()
            .filter(|x| x.kind == PartKind::Girder);
        let ends = girders.flat_map(|x| [x.nodes[0], x.nodes[x.nodes.len() - 1]]);
        let mut taken: Vec<f64> = ends
            .map(|j| self.net.joints[j])
            .filter(|p| (p[across] - line[across]).abs() < rules().timber.plate_wide_mm)
            .map(|p| p[s])
            .filter(|v| *v > whole.0 && *v < whole.1)
            .collect();
        taken.sort_by(f64::total_cmp);
        let mut out = vec![whole];
        for v in taken {
            if let Some(last) = out.pop() {
                out.extend([(last.0, v - half), (v + half, last.1)]);
            }
        }
        out.retain(|(lo, hi)| hi - lo > rules().timber.plate_wide_mm);
        out
    }

    /// The plates under the rafters, on the walls and on the beams right under the slopes;
    /// nothing under steel.
    pub fn plates(&self) -> Vec<Cut> {
        if !self.timber() {
            return Vec::new();
        }
        let wide = rules().timber.plate_wide_mm;
        let mut out = Vec::new();
        if let (Some(z), Some(r)) = (self.s.at_ridge.on, self.s.ridges.first()) {
            // Under the ridge, on beyond the last rafters too.
            let made = rules().plate(self.high(PartKind::Ridge)).made;
            let at = |s: f64| {
                if r.along_x {
                    [s, r.pos, z]
                } else {
                    [r.pos, s, z]
                }
            };
            let on = self.beyond(JointKind::Ridge);
            let m = member(at(r.lo - on), at(r.hi + on));
            out.push(Cut {
                kind: PartKind::Plate,
                long: board(&m, &made),
                made,
                splices: Vec::new(),
                member: m,
                stick: None,
                piece: None,
            });
        }
        for (i, t, lo, hi) in self.plate_lines() {
            let f = &self.s.faces[i];
            let mid = f.at((lo + hi) / 2.0, t);
            let concrete = self.concrete_at(mid).unwrap_or(f.z);
            let top = self.top_at(f, t, wide, false);
            let made = Made {
                n: 1,
                b_mm: wide,
                h_mm: (top - concrete).round(),
                t_mm: None,
                flange_mm: None,
                tube: false,
                name: None,
            };
            let at = |s: f64| {
                let p = f.at(s, t);
                [p[0], p[1], concrete]
            };
            let m = member(at(lo), at(hi));
            out.push(Cut {
                kind: PartKind::Plate,
                long: board(&m, &made),
                made,
                splices: Vec::new(),
                member: m,
                stick: None,
                piece: None,
            });
        }
        out
    }

    /// The lines the plates under the rafters lie along: on which slope, how far in from its wall,
    /// and from where to where along the eaves.
    fn plate_lines(&self) -> Vec<(usize, f64, f64, f64)> {
        let mut out = Vec::new();
        for (i, f) in self.s.faces.iter().enumerate() {
            // The lines its rafters rest on by plates, and how far along the eaves each goes: as
            // far as the next one rests there too.
            let mut rests: Vec<(f64, f64, usize)> = Vec::new();
            let own = self.net.sticks.iter().filter(|x| x.face == Some(i));
            let mut order: Vec<&Stick> = own.filter(|x| x.kind != PartKind::Purlin).collect();
            order.sort_by(|a, b| a.s.total_cmp(&b.s));
            for (n, x) in order.iter().enumerate() {
                for (t, stop) in x.at.iter().zip(&x.stops) {
                    if matches!(stop, Stop::Plate | Stop::Beam) {
                        rests.push((*t, x.s, n));
                    }
                }
            }
            rests.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let mut lines: Vec<(f64, f64, f64)> = Vec::new();
            let mut last: Option<(f64, usize)> = None;
            for (t, s, n) in rests {
                let next = last.is_some_and(|(u, m)| (u - t).abs() < 2.0 && n == m + 1);
                match lines.last_mut() {
                    Some(l) if next => l.2 = s,
                    _ => lines.push((t, s, s)),
                }
                last = Some((t, n));
            }
            for (t, lo, hi) in lines {
                // To the shoes of the hips, or beyond the last rafter.
                let wall = t.abs() < 1.0;
                let on = self.beyond(if wall {
                    JointKind::Eaves
                } else {
                    JointKind::Beam
                });
                let (lo, hi) = if wall {
                    self.beside_valley(f, t, (lo - on, hi + on))
                } else {
                    self.beside_legs(i, t, (lo - on, hi + on))
                };
                // Not through the shoes of the beams under posts that lie on the same concrete.
                let left = self.beside_girders(f, t, (lo, hi)).into_iter();
                out.extend(left.map(|(lo, hi)| (i, t, lo, hi)));
            }
        }
        out
    }

    /// The rafters, and which of their stops, that lie so near to the end of a plate that there is
    /// no room on it for the angle on that side of them: beside the shoe of a valley, or of a beam
    /// that bears a post.
    pub fn narrow(&self) -> Vec<(usize, usize)> {
        if self.s.whole {
            return Vec::new();
        }
        let kinds = [JointKind::Eaves, JointKind::Beam];
        let legs = kinds.map(|k| {
            self.own(k, None).iter().find_map(|f| match f {
                Fix::Angles { n, leg_mm, .. } if *n > 1 => Some(*leg_mm),
                _ => None,
            })
        });
        let lines = self.plate_lines();
        let mut out = Vec::new();
        for (n, x) in self.net.sticks.iter().enumerate() {
            let Some(i) = x.face.filter(|_| x.kind != PartKind::Purlin) else {
                continue;
            };
            for (k, (t, stop)) in x.at.iter().zip(&x.stops).enumerate() {
                let leg = match stop {
                    Stop::Plate => legs[0],
                    Stop::Beam => legs[1],
                    _ => None,
                };
                let Some(leg) = leg else { continue };
                let need = self.z.of(self.stands, n).side / 2.0 + leg + LEG_END_MM;
                let on = |l: &&(usize, f64, f64, f64)| {
                    l.0 == i && (l.1 - t).abs() < 2.0 && l.2 <= x.s && x.s <= l.3
                };
                let Some(l) = lines.iter().find(on) else {
                    continue;
                };
                // One alone on its plate has the stud of that beside it too.
                let next = |(m, o): (usize, &Stick)| {
                    let there = o.face == Some(i) && o.kind != PartKind::Purlin;
                    m != n && there && o.s > l.2 && o.s < l.3
                };
                let alone = !self.net.sticks.iter().enumerate().any(next);
                let half = need - leg - LEG_END_MM;
                let one = || beside_one(l.3 - l.2, x.s - l.2, [half, leg]).1;
                if (x.s - l.2).min(l.3 - x.s) < need || alone && one() {
                    out.push((n, k));
                }
            }
        }
        out
    }

    /// The top of the highest concrete beam under a place, no higher than that.
    /// The top of the highest concrete beam under a place, no higher than that.
    pub fn concrete_at(&self, p: [f64; 3]) -> Option<f64> {
        let on = self.s.under.iter().filter(|u| {
            let (across, along) = if u.along_x {
                (p[1], p[0])
            } else {
                (p[0], p[1])
            };
            // A plate may lie a little aside of its middle.
            (across - u.pos).abs() < 45.0 && along >= u.lo - 1.0 && along <= u.hi + 1.0
        });
        let tops = on.map(|u| u.top).filter(|z| *z <= p[2] + 61.0);
        tops.fold(None, |a, z| Some(a.map_or(z, |b: f64| b.max(z))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_pieces_meet_between_their_ways() {
        // 3 in 10 below, 7.5 in 10 above, both 200 mm deep: the lower edges cross at 1 m.
        let high = [0.3, 0.75].map(|t| 200.0 * steep(t));
        let [at, out] = bend([0.0, 0.3], [1_000.0 * (0.3 - 0.75), 0.75], high);
        assert!((at - 1_000.0).abs() < 1e-9);
        // The upper edges cross as far out as makes the cut the line between the two ways.
        assert!((out - (high[1] - high[0]) / 0.45).abs() < 1e-9, "{out}");
        let up = high[0] - out * 0.3;
        let way = [0.3f64, 0.75].map(|t| [1.0 / steep(t), t / steep(t)]);
        let mean = [way[0][0] + way[1][0], way[0][1] + way[1][1]];
        assert!((-out * mean[0] + up * mean[1]).abs() < 1e-6);
    }
}
