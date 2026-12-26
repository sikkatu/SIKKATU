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
use sikkatu_model::RoofKind;

use super::data::{rules, Profile};
use super::joints::{beyond_post, under_angle, Splice, RIDGE_COVER_MM};
use super::lay::{along_hip, Lay, HIP_SEAT_MM};
use super::net::{ridge, Net, Stick, Stop};
use super::shape::{Face, Shape};
use super::size::{own_kind, Sizing, Stands};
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
            for cut in [m.lean_mm, m.tail_mm] {
                at.extend(cut.unwrap_or_default().map(|v| v as f64));
            }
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

fn mm(v: [f64; 3]) -> [i64; 3] {
    v.map(|x| x.round() as i64)
}

fn member(a: [f64; 3], b: [f64; 3]) -> Member {
    Member {
        mark: String::new(),
        a: mm(a),
        b: mm(b),
        ends: [End::Square; 2],
        lean_mm: None,
        seats: Vec::new(),
        tail_mm: None,
        turn_deg: None,
        back_left: false,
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
        let under = self.timber() && self.net.ridge_stands() && self.s.kind != RoofKind::Hip;
        self.of(PartKind::Ridge).is_some() && !under
    }

    /// The underside of a hip as a line along it in plan from the corner of the walls: its
    /// height at the corner and its slope, on the band along the eaves or above it.
    pub fn hip_line(&self, on_band: bool) -> [f64; 2] {
        let f = &self.s.faces[0];
        let (tan, z) = match f.band {
            Some((tan, _)) if on_band => (tan, 0.0),
            Some((tan, to)) => (f.tan, to * (tan - f.tan)),
            None => (f.tan, 0.0),
        };
        [
            f.z + self.lay.lift + z - self.lay.hip_below(tan),
            along_hip(tan),
        ]
    }

    /// Where the two pieces of a hip meet, along it in plan from the corner of the walls, and how
    /// much farther out their upper edges do.
    fn hip_turn(&self) -> Option<[f64; 2]> {
        self.s.faces[0].band?;
        let (low, up) = (self.hip_line(true), self.hip_line(false));
        let high = self.high(PartKind::Hip);
        Some(bend(low, up, [low[1], up[1]].map(|t| high * steep(t))))
    }

    fn hip_at(&self, r: f64) -> f64 {
        let band = self.s.faces[0].band.is_some_and(|b| r < b.1 * SQRT_2);
        let [z, tan] = self.hip_line(band);
        z + r * tan
    }

    /// How far in the middle of the shoe of a hip is ([`Lay::hip_shift`]).
    pub fn hip_shift(&self) -> f64 {
        let foot = self.held(JointKind::HipFoot, None).iter();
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
            .map_or(0.0, |(long, wide)| self.lay.hip_shift(long, wide))
    }

    pub fn held(&self, kind: JointKind, of: Option<PartKind>) -> &[Fix] {
        let same = |j: &&Joint| j.kind == kind && (of.is_none() || j.of == of);
        self.joints.iter().find(same).map_or(&[], |j| &j.held)
    }

    /// What holds the foot of a post: of one that stands askew, under a hip, its own.
    pub fn foot(&self, askew: bool) -> &[Fix] {
        let of = askew.then_some(PartKind::Hip);
        let own = |j: &&Joint| j.kind == JointKind::PostFoot && j.of == of;
        self.joints.iter().find(own).map_or(&[], |j| &j.held)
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

    /// The members of the scheme as they are cut.
    pub fn cuts(&self) -> Vec<Cut> {
        let mut out = Vec::new();
        for (n, x) in self.net.sticks.iter().enumerate() {
            if x.kind == PartKind::Ridge && self.s.at_ridge.on.is_some() {
                // One of the plates.
                continue;
            }
            let mut made = self.z.of(self.stands, n).made;
            if let Some(b) = self.narrow_ridge(x) {
                made.b_mm = b;
            }
            for q in pieces(self.net, n) {
                let m = match x.kind {
                    PartKind::Hip => self.hip(x, &q),
                    PartKind::Purlin => self.purlin(x),
                    PartKind::Ridge => self.ridge(x),
                    PartKind::Post => self.post(n),
                    _ => self.rafter(x, &q),
                };
                let Some(m) = m else { continue };
                let long = board(&m, &made);
                // A beam goes on beyond the axis of its first post.
                let on = match x.kind {
                    PartKind::Purlin | PartKind::Ridge => self.before(&m, x.nodes[q.from]),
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
        if last && x.links[1].is_some() {
            if x.kind == PartKind::Jack {
                to -= (self.side(PartKind::Hip) / 2.0 + self.beside_covers(x)) * SQRT_2;
                // The slope is wider on the side of the middle of the house: there it goes on
                // farther along the hip.
                let low = x.s - f.from < f.to - x.s;
                // To its left the coordinate along the eaves grows, or falls.
                let grows = f.along_x == (f.inwards < 0.0);
                ends[1] = if low == grows { End::Left } else { End::Right };
            } else {
                to = f.deep;
                if self.ridge_between() {
                    to -= self.side(PartKind::Ridge) / 2.0;
                }
            }
        }
        let up = |v: [f64; 3]| [v[0], v[1], v[2] + self.lay.lift];
        let mut m = member(up(f.at(x.s, from)), up(f.at(x.s, to)));
        m.ends = ends;
        let mut lean = [0.0; 2];
        if let Some((tan, at)) = f.band {
            // The two pieces meet in a cut between their two ways.
            let highs = [high * steep(tan), high * steep(f.tan)];
            let [_, out] = bend([0.0, tan], [at * (tan - f.tan), f.tan], highs);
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
            // there is no concrete for the studs.
            const END_MM: f64 = 200.0;
            let grows = f.along_x == (f.inwards < 0.0);
            let right = if grows { x.s - f.from } else { f.to - x.s };
            m.back_left = right < END_MM;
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
                Stop::Top if x.kind != PartKind::Jack && !self.ridge_between() => {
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

    /// How thick the cover is a jack rafter ends at: that on the side of its hip where the hip
    /// bends or is spliced, else nothing.
    pub fn beside_covers(&self, x: &Stick) -> f64 {
        let Some(link) = x.links[1] else { return 0.0 };
        let node = self.net.bars[link].0[1];
        let hips = self.net.sticks.iter().enumerate();
        let mut hips = hips.filter(|(_, h)| h.kind == PartKind::Hip);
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
        let half = self.side(PartKind::Hip) / 2.0;
        let own = self.side(PartKind::Rafter) * FRAC_1_SQRT_2 + 15.0;
        let tan = along_hip(self.s.faces[0].tan);
        let on = |kind: JointKind, places: Vec<f64>| {
            let covers = self
                .held(kind, Some(PartKind::Hip))
                .iter()
                .find_map(|f| match f {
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
                let here = [flat[k] - half - t - own, flat[k] - half + own];
                places
                    .iter()
                    .any(|p| here[0] < p + far && here[1] > p - far)
            })
        };
        // The covers at the bend are about the middle of the cut there, that leans.
        let bends = self.hip_turn().filter(|_| !h.bends.is_empty());
        let bends = bends.map(|[r, out]| r - out / 2.0 - h.at[0] * SQRT_2);
        // The covers of a splice are about the middle of the cut across the hip, that begins there.
        let back = self.high(PartKind::Hip) / 2.0 * tan / steep(tan);
        let cuts = pieces(self.net, n)
            .into_iter()
            .filter_map(|q| Some((self.hip(h, &q)?, q)));
        let cuts = cuts.flat_map(|(m, q)| {
            let from = self.before(&m, h.nodes[0]) + back;
            let of = self.spliced(n, &q).into_iter();
            of.map(move |at| at as f64 / Way::of(&m).steep() - from)
        });
        let both = [
            on(JointKind::Break, bends.into_iter().collect()),
            on(JointKind::Splice, cuts.collect()),
        ];
        both.into_iter().flatten().map(|c| c.1).fold(0.0, f64::max)
    }

    fn hip(&self, x: &Stick, q: &Piece) -> Option<Member> {
        let me = self.of(PartKind::Hip)?;
        // The corner of the walls it stands on, and the way in.
        let foot = x.stops.iter().position(|s| *s == Stop::Plate)?;
        let [corner, head] = [foot, x.nodes.len() - 1].map(|k| self.net.joints[x.nodes[k]]);
        let way = [0, 1].map(|k| (head[k] - corner[k]).signum() / SQRT_2);
        let last = q.to + 1 == x.nodes.len();
        let f = &self.s.faces[0];
        let banded = q.from == 0 && f.band.is_some();
        let [z, tan] = self.hip_line(banded);
        let at = |r: f64| [corner[0] + way[0] * r, corner[1] + way[1] * r, z + r * tan];
        let mut lean = [0.0; 2];
        let turn = self.hip_turn();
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
        if q.from == 0 {
            ends[0] = End::Point;
        }
        if last {
            to = f.deep * SQRT_2;
            ends[1] = End::Point;
        }
        let mut m = member(at(from), at(to));
        m.ends = ends;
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
                let shift = self.hip_shift();
                let tan = f.tan_at(0.0);
                let heel = shift - HIP_SEAT_MM / 2.0;
                // The cut goes on level until it comes out of the hip.
                put(heel, 2.0 * me.high, f.z + self.lay.hip_seat(tan, shift));
                let up = self.lay.hip_below(tan);
                if up > 1.0 && q.from == 0 {
                    m.tail_mm = Some([(heel - from).round() as i64, up.round() as i64]);
                }
            }
        }
        m.seats.sort_by_key(|s| s.at_mm);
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
        if f.hips {
            // Clear of the sides of the hips.
            let clear = x.s + me.side / 2.0 + self.side(PartKind::Hip) / SQRT_2 + 10.0;
            lo = lo.max(f.from + clear);
            hi = hi.min(f.to - clear);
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
        if x.kind != PartKind::Ridge || !self.timber() || self.s.kind != RoofKind::Hip {
            return None;
        }
        let long = x.at[x.at.len() - 1] - x.at[0];
        let room = 2.0 * (self.side(PartKind::Hip) * FRAC_1_SQRT_2 - long / 2.0 - 2.0);
        let room = (room / 5.0).floor() * 5.0;
        (long < SHORT_MM && room > 0.0 && room < self.side(PartKind::Ridge)).then_some(room)
    }

    fn ridge(&self, x: &Stick) -> Option<Member> {
        let r = ridge(self.s)?;
        let me = self.of(PartKind::Ridge)?;
        let f = self.s.faces.iter().find(|f| f.along_x == r.along_x)?;
        let top = self.under(f, f.deep);
        // From hip to hip; over a gable a board between the rafters ends with the last of them, a
        // beam under them goes on.
        let post = beyond_post(
            self.held(JointKind::PostTop, Some(PartKind::Ridge)),
            self.high(PartKind::Post),
        );
        let on = if self.s.kind == RoofKind::Hip {
            0.0
        } else if self.ridge_between() {
            self.past_last(JointKind::Ridge)
        } else {
            self.beyond(JointKind::Ridge).max(post.unwrap_or(0.0))
        };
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
        let [lo, hi] = met(x, [r.lo - on, r.hi + on]);
        Some(member(at(lo), at(hi)))
    }

    pub fn post(&self, n: usize) -> Option<Member> {
        let x = &self.net.sticks[n];
        let foot = self.net.joints[x.nodes[0]];
        let (kind, on, k) = self.net.borne(n)?;
        let borne = &self.net.sticks[on];
        let base = rules().steel.foot.thick_mm;
        let r = ridge(self.s);
        let (under, turn) = match kind {
            PartKind::Hip => {
                // Along the hip, its head cut as steep as that is.
                let end = self.net.joints[borne.nodes[borne.nodes.len() - 1]];
                let turn = match (end[0] > foot[0], end[1] > foot[1]) {
                    (true, true) => 45,
                    (false, true) => 135,
                    (false, false) => 225,
                    _ => 315,
                };
                (self.hip_at(borne.at[k] * SQRT_2), turn)
            }
            PartKind::Purlin => {
                let f = &self.s.faces[borne.face?];
                let me = self.of(PartKind::Purlin)?;
                let turn = if f.along_x { 0 } else { 90 };
                (self.top_at(f, borne.s, me.side, true) - me.high, turn)
            }
            _ => {
                let turn = if r?.along_x { 0 } else { 90 };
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
            PartKind::Hip => along_hip(self.s.faces[0].tan_at(borne.at[k])),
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

    /// The plates under the rafters, on the walls and on the beams right under the slopes;
    /// nothing under steel.
    pub fn plates(&self) -> Vec<Cut> {
        if !self.timber() {
            return Vec::new();
        }
        let wide = rules().timber.plate_wide_mm;
        let mut out = Vec::new();
        if let (Some(z), Some(r)) = (self.s.at_ridge.on, ridge(self.s)) {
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
                let mid = f.at((lo + hi) / 2.0, t);
                let concrete = self.concrete_at(mid).unwrap_or(f.z);
                let top = self.top_at(f, t, wide, false);
                let high = (top - concrete).round();
                let made = Made {
                    n: 1,
                    b_mm: wide,
                    h_mm: high,
                    t_mm: None,
                    flange_mm: None,
                    tube: false,
                    name: None,
                };
                // To the shoes of the hips, or beyond the last rafter.
                let at = |s: f64| {
                    let p = f.at(s, t);
                    [p[0], p[1], concrete]
                };
                let wall = t.abs() < 1.0;
                let on = self.beyond(if wall {
                    JointKind::Eaves
                } else {
                    JointKind::Beam
                });
                let m = member(at(lo - on), at(hi + on));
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
        }
        out
    }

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
