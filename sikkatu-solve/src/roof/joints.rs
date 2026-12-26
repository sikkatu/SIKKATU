// SPDX-License-Identifier: AGPL-3.0-or-later
//! What holds the members of a roof together: for each kind of joint the forces there under
//! every combination, and the least of nails, bolts, angles, studs or welds that takes them.

use std::collections::BTreeMap;
use std::f64::consts::SQRT_2;

use sikkatu_model::rafters::{Bolted, Fix, Joint, JointKind, OnRidge, PartKind, RafterKind, Shelf};
use sikkatu_model::RoofKind;

use super::batten::Crossing;
use super::data::{rules, Angle, OnGrain, Profile};
use super::lay::{along_hip, Lay, HIP_SEAT_MM};
use super::net::{ridge, Stop};
use super::place::{steep, Place};
use super::size::{own_kind, Sizing, Stands, KINDS, PLACES};
use super::strength::{Force, Lasts};
use crate::statics::Shift;

/// The forces at a joint under one combination, N and N mm: what presses its members together
/// or on what is under them, what pulls them apart, what moves one along the other; `up` is what
/// holds the member up, below zero where it is held down. With the share of the strength of
/// timber that is left then.
#[derive(Clone, Copy, Debug, Default)]
struct Load {
    press: f64,
    pull: f64,
    shear: f64,
    up: f64,
    m: f64,
    share: f64,
}

impl Load {
    /// What nails take: the pull and the shear together.
    fn tears(&self) -> f64 {
        (self.pull * self.pull + self.shear * self.shear).sqrt()
    }
}

/// A joint worked out: what holds it and the part of the strength it needs.
type Done = Option<(Vec<Fix>, f64)>;

/// One fastening alone.
fn one(fix: Fix, used: f64) -> Done {
    Some((vec![fix], used))
}

/// Two that share the work, each with its own.
fn both(a: Done, b: Done) -> Done {
    let ((mut a, u), (b, v)) = (a?, b?);
    a.extend(b);
    Some((a, u.max(v)))
}

/// The first of `options` that takes every one of `loads`, or the one that comes nearest.
fn first<T: Copy>(
    options: &[T],
    loads: &[Load],
    used: impl Fn(T, &Load) -> f64,
) -> Option<(T, f64)> {
    let of = |o: T| loads.iter().map(|l| used(o, l)).fold(0.0, f64::max);
    options.iter().map(|o| (*o, of(*o))).find(|x| x.1 <= 1.0)
}

/// How steep a slope is, in degrees.
fn degrees(tan: f64) -> f64 {
    libm::atan(tan) / core::f64::consts::PI * 180.0
}

/// Rounded up to a step of `by`.
fn up(v: f64, by: f64) -> f64 {
    (v / by - 1e-9).ceil() * by
}

/// How far bolts stand from each other and from an end along the grain, from row to row across
/// it, and from an edge (SP 64, 8.20: seven, three and a half and three diameters), in fives of
/// millimetres.
pub fn along(d: f64) -> f64 {
    up(7.0 * d, 5.0)
}

pub fn across(d: f64) -> f64 {
    up(3.5 * d, 5.0)
}

pub fn edge(d: f64) -> f64 {
    up(3.0 * d, 5.0)
}

/// From the last bolt to the end of a steel plate, or to its edge.
pub fn steel_edge(d: f64) -> f64 {
    up(2.5 * d, 5.0)
}

/// The strength of a nail in one plane, N: through `out` mm into `into` mm of timber (SP 64,
/// table 18, kilonewtons and centimetres there).
fn nail(d: f64, own: [f64; 3], side: f64, out: f64, into: f64, share: f64) -> f64 {
    let (d, a, c) = (d / 10.0, out.min(into) / 10.0, into / 10.0);
    let wood = side * c * d * share;
    let bent = (own[0] * d * d + own[1] * a * a).min(own[2] * d * d) * share.sqrt();
    wood.min(bent) * 1000.0
}

/// How strong the wood is around a bolt: by how long the load lasts, and by its angle to the
/// grain.
#[derive(Clone, Copy, Debug)]
struct Wood {
    share: f64,
    of: OnGrain,
    /// How many degrees more it is to the grain of the other piece.
    more: f64,
}

impl Wood {
    /// Across the grain of one of the pieces.
    fn across(share: f64) -> Wood {
        Wood {
            share,
            of: [1.0, 0.0],
            more: 0.0,
        }
    }

    fn of(share: f64, of: OnGrain) -> Wood {
        Wood {
            share,
            of,
            more: 0.0,
        }
    }

    fn part(&self, d: f64) -> f64 {
        rules().timber.at_angle(d, self.of, self.more) * self.share
    }
}

/// The strength of a bolt in one plane between two boards `c` mm thick, N.
fn bolt(d: f64, c: f64, w: Wood) -> f64 {
    let t = &rules().timber;
    let across = w.part(d);
    let (d, c) = (d / 10.0, c / 10.0);
    let own = t.bolt.own;
    let wood = t.bolt.side * c * d * across;
    let bent = (own[0] * d * d + own[1] * c * c).min(own[2] * d * d) * across.sqrt();
    wood.min(bent) * 1000.0
}

/// The strength of a bolt through a member `c` mm wide between two cover boards `a` mm thick,
/// N: of both its planes.
fn bolt_between(d: f64, a: f64, c: f64, w: Wood) -> f64 {
    let t = &rules().timber;
    let across = w.part(d);
    let (d, a, c) = (d / 10.0, a / 10.0, c / 10.0);
    let own = t.bolt.own;
    let wood = (t.bolt.middle * c).min(t.bolt.outer * a) * d * across;
    let bent = (own[0] * d * d + own[1] * a * a).min(own[2] * d * d) * across.sqrt();
    2.0 * wood.min(bent) * 1000.0
}

/// The strength of a bolt through a timber member `c` mm wide between two steel plates, N: of
/// both its planes. The plates are stronger than any wood between them.
fn bolt_in_steel(d: f64, c: f64, w: Wood) -> f64 {
    let t = &rules().timber;
    let across = w.part(d);
    let (d, c) = (d / 10.0, c / 10.0);
    let bent = t.bolt.own[2] * d * d;
    let wood = t.bolt.middle * c * d * across;
    2.0 * wood.min(bent * across.sqrt()) * 1000.0
}

/// How much of what presses two pieces of timber together holds them from sliding (SP 64, 7.4).
const RUBS: f64 = 0.2;

impl Load {
    /// Two pieces of timber on each other: what is left of the shear beside what rubs.
    fn rubbed(self) -> Load {
        Load {
            shear: (self.shear - RUBS * self.press).max(0.0),
            ..self
        }
    }
}

/// Between two pieces that meet on a post.
const SEAM_MM: f64 = 5.0;
/// The thickness of the steel plates on both sides of a timber joint, and what a kilogram of
/// such steel cut to size costs by one of the timber yard.
const PLATE_MM: f64 = 6.0;
const PLATE_KG: f64 = 3.0;
/// A ridge no longer than this may have its plates from hip to hip.
const THROUGH_MM: f64 = 1_000.0;
/// The boards on both sides of the ridge, under the board between the rafters.
pub const RIDGE_COVER_MM: f64 = 50.0;
const RIDGE_COVER_HIGH_MM: [f64; 4] = [150.0, 175.0, 200.0, 225.0];
/// From the end of the leg of an angle to that of the wood it lies on.
const LEG_END_MM: f64 = 15.0;
/// How far the side plates of a head go on beyond the bolts through what it bears.
const CAP_END_MM: f64 = 30.0;

/// How far from the middle of a post the plates on its head go along what it bears, on both
/// sides of that: beyond the bolts there, seven diameters from each other, or as far from the
/// ends of two pieces that meet on it.
pub fn cap_reach(d: f64, two: bool) -> f64 {
    let apart = if two { along(d) } else { along(d) / 2.0 };
    apart + CAP_END_MM
}
/// Between the side of a shoe and the middle of a stud, and from there to the edge of its plate.
pub const STUD_OUT_MM: f64 = 28.0;
pub const STUD_EDGE_MM: f64 = 30.0;
/// The upright plate of a steel rafter that is higher over the concrete than this has a rib
/// under the rafter, and its shoe is so much wider there.
pub const RIB_FROM_MM: f64 = 100.0;
pub const RIB_FRONT_MM: f64 = 40.0;

/// How far covers may reach from the middle of a joint: beside what the member rests on, if they
/// are clear of the cut it lies on a purlin with, and clear of the purlin itself.
#[derive(Clone, Copy, Debug)]
struct Room {
    long: f64,
    clear: f64,
}

impl Room {
    fn least(all: impl Iterator<Item = Room>) -> Room {
        let none = Room {
            long: f64::MAX,
            clear: f64::MAX,
        };
        all.fold(none, |a, b| Room {
            long: a.long.min(b.long),
            clear: a.clear.min(b.clear),
        })
    }
}

/// Bolts of `d` mm in `rows` along the member, the outer ones `high` mm from each other, and in
/// `columns` with `apart` between them, through covers `t` mm thick on both sides.
#[derive(Clone, Copy, Debug)]
struct Group {
    steel: bool,
    d: f64,
    t: f64,
    rows: u32,
    columns: u32,
    apart: f64,
    high: f64,
    /// How high the covers are.
    wide: f64,
    /// Where the member ends in an upright cut its columns stand upright too: how steep it is.
    tan: f64,
}

impl Group {
    fn n(&self) -> f64 {
        f64::from(self.rows * self.columns)
    }

    /// From the first column to the end of the covers: a steel plate ends right after the last
    /// one.
    fn on(&self) -> f64 {
        let end = if self.steel {
            steel_edge(self.d)
        } else {
            along(self.d)
        };
        self.apart * f64::from(self.columns - 1) + end
    }

    /// As it is told, its first column so far from the joint.
    fn told(&self, first: f64) -> Bolted {
        Bolted {
            n: self.rows * self.columns,
            rows: self.rows,
            d_mm: self.d,
            first_mm: first,
            apart_mm: self.apart,
            rows_mm: if self.rows > 1 { self.high } else { 0.0 },
        }
    }

    /// What it costs through a member `side` thick: the bolts by their weight, the covers by
    /// theirs as steel cut to size or as boards.
    fn price(&self, side: f64) -> f64 {
        const BOLT_KG: f64 = 6.0;
        let long = side + 2.0 * self.t + 4.0 * self.d;
        let bolts = self.n() * self.d * self.d * long * 1e-9 * 7850.0;
        let covers = 2.0 * (along(self.d) + self.on()) * self.t * self.wide * 1e-9;
        let of = if self.steel {
            7850.0 * PLATE_KG
        } else {
            1.5 * rules().price.timber_m3
        };
        bolts * BOLT_KG + covers * of
    }

    /// Where its bolts are from its middle: along the member and across it.
    fn places(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        let half = self.apart * f64::from(self.columns - 1) / 2.0;
        let step = self.high / f64::from(self.rows.max(2) - 1);
        let rows = move |x: f64| {
            (0..self.rows).map(move |r| {
                let z = f64::from(r) * step - self.high / 2.0;
                [x - z * self.tan, if self.rows > 1 { z } else { 0.0 }]
            })
        };
        (0..self.columns).flat_map(move |k| rows(self.apart * f64::from(k) - half))
    }

    /// The largest force on a bolt of the group, N, whose first column is so far from where the
    /// load acts: across the grain and along it.
    fn worst(&self, l: &Load, first: f64) -> OnGrain {
        let half = self.apart * f64::from(self.columns - 1) / 2.0;
        let bends = l.m.abs() + l.shear * (first + half);
        let polar: f64 = self.places().map(|[x, z]| x * x + z * z).sum();
        let turns = if polar > 0.0 {
            bends / polar
        } else {
            f64::INFINITY
        };
        let (across, along) = (l.shear / self.n(), l.press.max(l.pull) / self.n());
        let of = |[x, z]: [f64; 2]| [turns * x.abs() + across, turns * z.abs() + along];
        let less = |a: &OnGrain, b: &OnGrain| whole(*a).total_cmp(&whole(*b));
        self.places()
            .map(of)
            .max_by(less)
            .unwrap_or([f64::INFINITY; 2])
    }
}

/// How large a force is.
fn whole([a, b]: OnGrain) -> f64 {
    (a * a + b * b).sqrt()
}

/// How far from the middle of a rafter `wide` what bears it has to go on for the angle on that
/// side of it, or of the covers `on` mm thick beside it.
pub fn under_angle(held: &[Fix], wide: f64, on: f64) -> Option<f64> {
    held.iter().find_map(|f| match f {
        Fix::Angles { n, leg_mm, .. } if *n > 1 => {
            Some(up(wide / 2.0 + on + leg_mm + LEG_END_MM, 10.0))
        }
        _ => None,
    })
}

/// How far beyond the middle of a post `deep` along it a member that ends there goes on: seven
/// diameters beyond the farther one of two bolts seven diameters from each other, or as far as
/// the leg of an angle.
pub fn beyond_post(held: &[Fix], deep: f64) -> Option<f64> {
    held.iter().find_map(|f| match f {
        Fix::Cap { d_mm, .. } => Some(up(1.5 * along(*d_mm), 5.0)),
        Fix::Angles { leg_mm, .. } => Some(up(deep / 2.0 + leg_mm + LEG_END_MM, 5.0)),
        _ => None,
    })
}

/// How high a member has to be for so many rows of bolts along it.
fn high_of(rows: u32, d: f64) -> f64 {
    2.0 * edge(d) + across(d) * f64::from(rows.max(1) - 1)
}

/// In how many columns bolts stand in a post `wide` across them, one over another along it.
pub fn post_columns(n: u32, d: f64, wide: f64) -> u32 {
    if n >= 4 && high_of(2, d) <= wide {
        2
    } else {
        1
    }
}

/// How wide the plates are that stand on the sides of a post, on the plate `wide` of its shoe:
/// as wide as it is, or, where it stands askew on that, as far as their corners have room there.
pub fn post_plates(p: &Profile, wide: f64, askew: bool) -> f64 {
    if !askew {
        return p.side;
    }
    let room = wide * SQRT_2 - p.high - 2.0 * rules().steel.foot.side_mm;
    p.side.min((room / 10.0).floor() * 10.0)
}

/// Where angles may stand at the upright end of a rafter `deep` across itself, over the lower edge
/// of that end: from here to there. A leg goes `leg` down the slope from it, and what it stands
/// at is `high`, its upper edge that of the rafter.
pub fn upright(tan: f64, deep: f64, high: f64, leg: f64) -> [f64; 2] {
    let whole = deep * (1.0 + tan * tan).sqrt();
    [(whole - high).max(0.0) + 5.0, whole - leg * tan - 5.0]
}

/// How high the side of a hip `deep` across itself is, seen upright, over its whole length under
/// the leg of an angle that goes up along it from a jack rafter.
pub fn hip_side(tan: f64, deep: f64, leg: f64) -> f64 {
    let along = along_hip(tan);
    deep * (1.0 + along * along).sqrt() - leg * along
}

/// The room bolts have in two rafters at the ridge.
pub struct AtRidge {
    pub tan: f64,
    /// How high a rafter is, seen upright.
    pub high: f64,
    /// The board between the rafters: half of its thickness, and how high it is. The covers lie
    /// under it. Else there is a beam under the rafters, and the covers stand on it.
    pub board: Option<[f64; 2]>,
    /// A plate the covers go over: how far from the ridge it begins, and its top over the
    /// underside of the rafters at the ridge.
    pub beside: Option<[f64; 2]>,
}

impl AtRidge {
    /// How high over the underside of the rafters at the ridge the lower edge of covers `wide`
    /// lies: every bolt `b` through them three diameters from the edges of a rafter and of the
    /// cover, that is cut ten millimetres under the battens.
    pub fn low(&self, b: &Bolted, wide: f64) -> Option<f64> {
        let steep = (1.0 + self.tan * self.tan).sqrt();
        let gap = self.board.map_or(0.0, |b| b[0]);
        let columns = b.n / b.rows.max(1);
        let near = gap + b.first_mm;
        let far = near + b.apart_mm * f64::from(columns - 1);
        let (clear, half) = (edge(b.d_mm) * steep, b.rows_mm / 2.0);
        // The middle of the cover is that of its bolts.
        let least = clear + half - near * self.tan - wide / 2.0;
        let mut most = self.high - 10.0 - far * self.tan - clear - half - wide / 2.0;
        if self.tan > 0.95 {
            // So steep a cut is an end of the cover.
            most =
                most.min(self.high - 10.0 - (far + along(b.d_mm)) * self.tan - half - wide / 2.0);
        }
        const CLEAR_MM: f64 = 3.0;
        let over = self
            .beside
            .filter(|[from, _]| far + along(b.d_mm) > from - CLEAR_MM);
        let least = over.map_or(least, |[_, top]| least.max(top + CLEAR_MM));
        match self.board {
            Some([half, high]) => {
                let low = most.min(self.high - half * self.tan - high - wide);
                (low >= least).then_some(low)
            }
            None => {
                let low = least.max(0.0);
                (low <= most).then_some(low)
            }
        }
    }
}

/// How far from its top along a hip `high` the shelf under it begins, or the one over it.
pub fn hip_shelf(side: f64, high: f64, tan: f64, over: bool) -> f64 {
    let half = if over { -high / 2.0 } else { high / 2.0 };
    side / 2.0 * (1.0 + tan * tan).sqrt() + half * tan + 5.0
}

/// Bolts through the end of a member between two steel plates, and how long a shelf across those
/// is that the member presses, or nothing; `on_hips` as [`Shelf`] has it.
#[derive(Clone, Copy, Debug)]
struct Hung {
    g: Group,
    shelf: f64,
    on_hips: bool,
}

/// The end of a member `side` wide between two steel plates that hold it, `from` its end on: a
/// shelf where the hips hang on the ridge, and one where that hangs on them, no longer than there
/// is `room` for.
struct Held {
    side: f64,
    from: [f64; 2],
    room: [f64; 2],
}

impl Held {
    /// Every one of the groups without a shelf and with one of every length there is room for,
    /// the cheap ones first; `end` tells how long the plates are.
    fn ways(&self, all: Vec<Group>, end: impl Fn(&Group) -> f64) -> Vec<Hung> {
        const LONG_MM: [f64; 6] = [0.0, 60.0, 90.0, 120.0, 150.0, 200.0];
        let mut out: Vec<Hung> = Vec::new();
        for g in all {
            for on_hips in [false, true] {
                let k = usize::from(on_hips);
                let fits = |s: &&f64| {
                    let far = self.from[k] + **s;
                    **s == 0.0 && !on_hips || **s > 0.0 && far <= end(&g).min(self.room[k])
                };
                let own = LONG_MM.iter().filter(fits);
                out.extend(own.map(|shelf| Hung {
                    g,
                    shelf: *shelf,
                    on_hips,
                }));
            }
        }
        let cost = |h: &Hung| {
            let kg = h.shelf * (self.side + 2.0 * PLATE_MM) * 10.0 * 1e-9 * 7850.0;
            h.g.price(self.side) + kg * PLATE_KG
        };
        out.sort_by(|a, b| cost(a).total_cmp(&cost(b)));
        out
    }

    /// The part of its strength such a joint needs. What the member lays on the plates presses
    /// the shelf, and the farthest bolts keep it from turning over that; what lifts it, and what
    /// pulls it out, is on the bolts alone.
    fn used(&self, h: &Hung, l: &Load, first: f64) -> f64 {
        let bolts = |f: OnGrain| whole(f) / bolt_in_steel(h.g.d, self.side, Wood::of(l.share, f));
        let up = if h.on_hips { -l.up } else { l.up };
        if h.shelf == 0.0 || up <= 0.0 {
            return bolts(h.g.worst(l, first));
        }
        let mid = self.from[usize::from(h.on_hips)] + h.shelf / 2.0;
        let far = first + h.g.apart * f64::from(h.g.columns - 1);
        // Over its middle there is nothing to hold it by.
        if far < mid + 50.0 {
            return f64::INFINITY;
        }
        let back = l.shear * mid / (far - mid);
        let area = self.side * h.shelf * rules().timber.crush_across_mpa * l.share;
        let [across, along] = h.g.worst(&Load { shear: 0.0, ..*l }, first);
        let high = h.g.high + 2.0 * steel_edge(h.g.d);
        let bends = l.shear * mid / (2.0 * h.g.t * high * high / 6.0) / rules().steel();
        bolts([across + back / f64::from(h.g.rows), along])
            .max((l.shear + back) / area)
            .max(bends)
    }

    /// The shelf: as thick as it has to be to bend between the plates it is welded to.
    fn shelf(&self, h: &Hung, loads: &[Load]) -> Option<Shelf> {
        let share = loads.iter().map(|l| l.share).fold(0.0, f64::max);
        let press = rules().timber.crush_across_mpa * share * self.side * self.side / 10.0;
        (h.shelf > 0.0).then(|| Shelf {
            t_mm: up((6.0 * press / rules().steel()).sqrt().max(PLATE_MM), 2.0),
            long_mm: h.shelf,
            on_hips: h.on_hips,
        })
    }
}

/// The forces of all joints of a frame.
#[derive(Clone, Copy)]
pub struct Joints<'a> {
    pub z: &'a Sizing<'a>,
    pub s: &'a Stands,
    pub lay: &'a Lay,
    pub spacing: f64,
    pub battens: Crossing,
    /// Where members are spliced: the member, how far from its foot, and the place of a bar
    /// nearest to it.
    pub splices: &'a [Splice],
}

/// A splice of a member.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splice {
    pub stick: usize,
    /// From the lower end of the member, along it.
    pub at: f64,
    /// Between which two of the places its forces are read at: the bar, the first of the two and
    /// the part of the way from that to the next.
    pub bar: usize,
    pub place: usize,
    pub part: f64,
}

/// The joints of a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct All {
    pub joints: Vec<Joint>,
    /// The members each of those is of that does not hold all of its kind and section, by its
    /// place among them.
    pub only: BTreeMap<usize, Vec<usize>>,
}

/// Adds a joint with what holds it to `out`, unless there are none of the kind; else the kind of
/// it, and of the member it is inside of.
fn put(
    out: &mut Vec<Joint>,
    kind: JointKind,
    of: Option<(PartKind, Option<&Profile>)>,
    loads: &[Load],
    count: usize,
    done: Done,
) -> Result<(), (JointKind, Option<PartKind>)> {
    if count == 0 {
        return Ok(());
    }
    let (held, used) = done.ok_or((kind, of.map(|x| x.0)))?;
    let most = |f: fn(&Load) -> f64| loads.iter().map(f).fold(0.0, f64::max);
    let kn = |v: f64| (v / 10.0).round() / 100.0;
    let bends = matches!(kind, JointKind::Break | JointKind::Splice);
    out.push(Joint {
        kind,
        of: of.map(|x| x.0),
        made: of.and_then(|x| x.1).map(|p| p.made.clone()),
        marks: Vec::new(),
        count: count as u32,
        press_kn: kn(most(|l| l.press)),
        pull_kn: kn(most(|l| l.pull)),
        shear_kn: kn(most(|l| l.shear)),
        m_knm: bends.then(|| (most(|l| l.m.abs()) / 1e4).round() / 100.0),
        held,
        used: (used * 1000.0).ceil() / 1000.0,
    });
    Ok(())
}

impl Joints<'_> {
    fn timber(&self) -> bool {
        self.z.stuff.kind == RafterKind::Timber
    }

    /// The combinations the joints are made for: with the feet that give.
    fn sums(&self) -> impl Iterator<Item = (usize, &super::size::Sum)> {
        let way = self.s.gives();
        self.z.sums(self.s).filter(move |x| x.0 == way)
    }

    fn side(&self, k: PartKind) -> f64 {
        self.s.sections.get(&k).map_or(0.0, |p| p.side)
    }

    fn high(&self, k: PartKind) -> f64 {
        self.s.sections.get(&k).map_or(0.0, |p| p.high)
    }

    /// The loads `read` gives for each of `n` joints under every combination.
    fn all(&self, n: usize, read: impl Fn(usize, &Of) -> Load) -> Vec<Load> {
        let mut out = Vec::new();
        for (way, sum) in self.sums() {
            let share = self.z.stuff.share(sum.lasts);
            let of = Of { j: self, way, sum };
            for i in 0..n {
                out.push(Load {
                    share,
                    ..read(i, &of)
                });
            }
        }
        out
    }

    /// Steel angles on so many sides of a member, on each of them as many one over another as
    /// there is room for in `high`, by the strength their maker has found for two: the least
    /// steel that will do.
    fn angles(&self, loads: &[Load], sides: u32, room: &dyn Fn(&Angle) -> u32, deg: u32) -> Done {
        let a = &rules().timber.angles;
        let made = if deg == 90 { &a.made } else { &a.open };
        let mut options: Vec<(u32, usize)> = Vec::new();
        for (k, m) in made.iter().enumerate() {
            options.extend((1..=room(m)).map(|n| (sides * n, k)));
        }
        let steel = |o: &(u32, usize)| {
            let m = &made[o.1];
            f64::from(o.0) * m.leg_mm * m.wide_mm * m.t_mm
        };
        options.sort_by(|x, y| steel(x).total_cmp(&steel(y)));
        let used = |(n, k): (u32, usize), l: &Load| {
            let m = &made[k];
            let has = f64::from(n) / 2.0 * a.part * l.share * 1000.0;
            (l.pull / m.lift_kn + l.shear / m.slide_kn) / has
        };
        let ((n, k), used) = first(&options, loads, used)?;
        let m = &made[k];
        let fix = Fix::Angles {
            n,
            deg,
            leg_mm: m.leg_mm,
            wide_mm: m.wide_mm,
            t_mm: m.t_mm,
            nails: m.nails,
            d_mm: a.d_mm,
            l_mm: a.l_mm,
        };
        one(fix, used)
    }

    /// How many angles stand one over another at the upright end of a rafter, on what is `high`
    /// there: a leg reaches down the slope, all of it has wood behind it.
    fn stacked(&self, a: &Angle, high: f64) -> u32 {
        let [low, top] = upright(
            self.z.shape.faces[0].tan,
            self.high(PartKind::Rafter),
            high,
            a.leg_mm,
        );
        (((top - low) / a.wide_mm).floor() as u32).min(3)
    }

    /// One angle on each side of a rafter over what is `wide` under it: along that it has wood
    /// under all its nails, and up the rafter too.
    fn lying(&self, a: &Angle, wide: f64) -> u32 {
        // A notch takes a quarter of the rafter.
        let high = 0.75 * self.high(PartKind::Rafter) - 5.0;
        u32::from(a.wide_mm <= wide - 10.0 && a.leg_mm <= high)
    }

    /// The top of a jack rafter at the side of the hip: angles as wide open as the corner between
    /// them, one over another on the wider side of it.
    fn jack(&self, loads: &[Load]) -> Done {
        let half = core::f64::consts::FRAC_1_SQRT_2;
        let turned: Vec<Load> = loads
            .iter()
            .map(|l| {
                let along = l.pull.max(l.press) * half;
                Load {
                    pull: l.pull * half,
                    shear: (l.shear * l.shear + along * along).sqrt(),
                    ..*l
                }
            })
            .collect();
        let (tan, hip) = (self.z.shape.faces[0].tan, self.high(PartKind::Hip));
        let room = |a: &Angle| self.stacked(a, hip_side(tan, hip, a.leg_mm));
        self.angles(&turned, 1, &room, 135)
    }

    /// The tops of two hips at the end of the ridge: steel plates on both sides of each, along
    /// it, welded to those of the other one and to a pair on the ridge, with bolts through all.
    /// What presses them together they give each other and the end of the ridge themselves.
    /// Else the member that is too thin for its bolts.
    fn tops(&self, loads: &[Load]) -> Result<(Vec<Fix>, f64), PartKind> {
        let r = &rules().timber;
        let hip = &self.s.sections[&PartKind::Hip];
        let on = self.s.sections.get(&PartKind::Ridge);
        let steep_roof = self.z.shape.faces[0].tan;
        let tan = along_hip(steep_roof);
        let steep = (1.0 + tan * tan).sqrt();
        let (cos, sin) = (1.0 / steep, tan / steep);
        let options =
            |high: f64, [most_rows, most]: [u32; 2], least: u32, tan: f64| -> Vec<Group> {
                let mut out = Vec::new();
                for &d in &r.bolts_mm {
                    for rows in 1..=most_rows {
                        for columns in least..=most {
                            for apart in [along(d), 150.0, 200.0, 300.0] {
                                let far = across(d) * f64::from(rows - 1);
                                if apart >= along(d) && high >= 2.0 * edge(d) + far {
                                    out.push(Group {
                                        steel: true,
                                        d,
                                        t: PLATE_MM,
                                        rows,
                                        columns,
                                        apart,
                                        high: far,
                                        wide: far + 2.0 * steel_edge(d),
                                        tan,
                                    });
                                }
                            }
                        }
                    }
                }
                let cost = |g: &Group| g.price(hip.side);
                out.sort_by(|a, b| cost(a).total_cmp(&cost(b)));
                out
            };
        // A thin board at the ridge gets no crowd of bolts: a thicker one rather. So many rows
        // along the member and columns.
        let most = |side: f64| match side {
            s if s <= 60.0 => [2, 2],
            s if s < 100.0 => [3, 4],
            _ => [5, 4],
        };
        // The plates end before the first rafters that come to the hip and to the ridge.
        const BESIDE_MM: f64 = 5.0;
        let own = self.side(PartKind::Rafter) / 2.0 + BESIDE_MM;
        let net = self.z.net;
        let faces = &self.z.shape.faces;
        let jacks = (0..net.sticks.len()).filter(|n| net.sticks[*n].kind == PartKind::Jack);
        let gaps = jacks.filter_map(|n| {
            let f = &faces[net.sticks[n].face?];
            let own = self.z.of(self.s, n).side / 2.0 + BESIDE_MM;
            Some(f.deep - f.top(net.sticks[n].s) - own)
        });
        let gap = gaps.fold(faces[0].deep, f64::min);
        let room = (gap * 2f64.sqrt() + hip.side / 2.0) * steep;
        // Along the hip and across it.
        let mine: Vec<Load> = loads
            .iter()
            .map(|l| {
                let (n, v) = (l.pull * cos + l.up * sin, l.pull * sin - l.up * cos);
                Load {
                    press: (-n).max(0.0),
                    pull: n.max(0.0),
                    shear: v.abs(),
                    ..*l
                }
            })
            .collect();
        // The cut it ends with is upright, and so are the columns of the bolts.
        let first_of = |g: &Group| up(hip.side / 2.0 * steep + along(g.d), 5.0);
        let end = |g: &Group| up(first_of(g) + g.on(), 10.0);
        let held = Held {
            side: hip.side,
            // Beyond the cuts it ends in, on its underside or on its back.
            from: [false, true].map(|over| hip_shelf(hip.side, hip.high, tan, over)),
            room: [f64::MAX; 2],
        };
        let mut all = options(hip.high, most(hip.side), 2, tan);
        all.retain(|g| end(g) <= room);
        let used = |o: Hung, l: &Load| held.used(&o, l, first_of(&o.g));
        let ways = held.ways(all, end);
        let (hung, mut used) = first(&ways, &mine, used).ok_or(PartKind::Hip)?;
        let (g, shelf) = (hung.g, held.shelf(&hung, loads));
        let mut on_ridge = None;
        // The least the plates have to be: so thick and so high.
        let (mut t, mut least) = (g.t, 80.0);
        if let Some(p) = on {
            let long = ridge(self.z.shape).map_or(0.0, |r| r.hi - r.lo);
            // The plate of a hip comes to the side of the ridge a little beyond its end.
            let bend = (hip.side * core::f64::consts::FRAC_1_SQRT_2 - p.side / 2.0).max(0.0);
            let first_of = |g: &Group| up((bend + 40.0).max(along(g.d)), 5.0);
            let end = |g: &Group| first_of(g) + g.on();
            // Both of them come to it, each at half of a right angle, at their middle.
            let [low, mid] = self.lay.tops(steep_roof, on);
            let two: Vec<Load> = loads
                .iter()
                .map(|l| Load {
                    press: 0.0,
                    pull: 2f64.sqrt() * l.pull,
                    shear: 2.0 * l.shear,
                    m: 2f64.sqrt() * l.pull * (mid - low).abs(),
                    ..*l
                })
                .collect();
            let of = self
                .z
                .net
                .sticks
                .iter()
                .position(|x| x.kind == PartKind::Ridge);
            let ends = of
                .into_iter()
                .flat_map(|n| self.beside_ridge(n).map(move |s| (n, s)));
            let near = ends.map(|(n, s)| s - self.z.net.sticks[n].at[0]);
            let room = near.fold(f64::MAX, f64::min) - own;
            // Under it there may be the head of a post.
            let posts = of.into_iter().flat_map(|n| {
                let x = &self.z.net.sticks[n];
                let ends = [x.at[0], x.at[x.at.len() - 1]];
                let on = x.stops.iter().zip(&x.at).filter(|(s, _)| **s == Stop::Post);
                on.flat_map(move |(_, at)| ends.map(|e| (at - e).abs()))
            });
            let under = posts.fold(f64::MAX, f64::min) - rules().cap() / 2.0 - 5.0;
            let held = Held {
                side: p.side,
                from: [bend.max(2.0); 2],
                room: [f64::MAX, under],
            };
            let mut all = options(p.high, most(p.side), 1, 0.0);
            all.retain(|g| 2.0 * end(g) + 10.0 <= long && end(g) <= room);
            let ways = held.ways(all, end);
            let used_there = |o: Hung, l: &Load| held.used(&o, l, first_of(&o.g));
            let bolted = first(&ways, &two, used_there);
            if bolted.is_none() && long <= THROUGH_MM && room >= long {
                // The plates go on over the whole of a short ridge, from hip to hip, and bend
                // under what both hips at one end lay on them; two bolts keep the ridge between
                // them where they lie on its sides at all.
                const FLAT_MM: f64 = 60.0;
                let d = r.bolts_mm[0];
                let flat =
                    long - 2.0 * (hip.side * core::f64::consts::FRAC_1_SQRT_2 - p.side / 2.0);
                let n = if long >= 2.0 * along(d) && flat >= FLAT_MM {
                    2
                } else {
                    0
                };
                let bends = loads
                    .iter()
                    .map(|l| 2.0 * l.shear * long / 2.0)
                    .fold(0.0, f64::max);
                let room = hip.high.min(p.high) - 20.0;
                let sizes = [6.0, 8.0, 10.0].into_iter().flat_map(|t| {
                    let highs = (8..).map(|h| f64::from(h) * 10.0);
                    highs
                        .take_while(|h| *h <= room)
                        .map(move |h| (t, h))
                        .collect::<Vec<_>>()
                });
                let part = |(t, h): &(f64, f64)| bends / (t * h * h / 3.0) / rules().steel();
                let size = sizes
                    .into_iter()
                    .find(|s| part(s) <= 1.0)
                    .ok_or(PartKind::Ridge)?;
                used = used.max(part(&size));
                (t, least) = size;
                on_ridge = Some(OnRidge {
                    bolts: Bolted {
                        n,
                        rows: 2,
                        d_mm: d,
                        first_mm: (long / 2.0).round(),
                        apart_mm: 0.0,
                        rows_mm: across(d),
                    },
                    long_mm: long,
                    shelf: None,
                });
            } else {
                let (h, u) = bolted.ok_or(PartKind::Ridge)?;
                on_ridge = Some(OnRidge {
                    bolts: h.g.told(first_of(&h.g)),
                    long_mm: end(&h.g),
                    shelf: held.shelf(&h, loads),
                });
                used = used.max(u);
            }
            // Pressed at half of a right angle to its grain a hip takes twice what it takes
            // across it (SP 64, table 3).
            let area = p.side * p.high.min(hip.high);
            for l in loads {
                let has = 2.0 * r.crush_across_mpa * l.share * area;
                used = used.max(2f64.sqrt() * l.press / has);
            }
            if used > 1.0 {
                return Err(PartKind::Ridge);
            }
        }
        let first = first_of(&g);
        let mut high = up(g.high + 2.0 * steel_edge(g.d), 10.0).max(least);
        if let Some(s) = shelf {
            // Down to the shelf under the hip.
            high = up(
                g.high / 2.0 + steel_edge(g.d) + hip.high / 2.0 + s.t_mm,
                5.0,
            )
            .max(high);
        }
        // Two upright welds on each hip, as high as its plates.
        let seam = 2.0 * high * rules().steel.foot.leg_mm * rules().steel.weld.beta;
        for l in &mine {
            used = used.max((l.tears() + l.press) / (seam * rules().steel.weld.mpa));
        }
        let fix = Fix::Bent {
            hip: g.told(first),
            t_mm: t,
            high_mm: high,
            long_mm: up(first + g.on(), 10.0),
            shelf,
            ridge: on_ridge,
        };
        Ok((vec![fix], used))
    }

    /// The least of bolts through a timber member `side` wide between two steel plates that has
    /// room there; `on` tells how a load lies to its grain.
    fn bolts(
        &self,
        loads: &[Load],
        side: f64,
        room: &dyn Fn(u32, f64) -> bool,
        on: &dyn Fn(&Load) -> OnGrain,
    ) -> Option<((u32, f64), f64)> {
        let t = &rules().timber;
        let mut options: Vec<(u32, f64)> = [2u32, 4, 6]
            .iter()
            .flat_map(|n| t.bolts_mm.iter().map(move |d| (*n, *d)))
            .filter(|(n, d)| room(*n, *d))
            .collect();
        let steel = |o: &(u32, f64)| f64::from(o.0) * o.1 * o.1;
        options.sort_by(|a, b| steel(a).total_cmp(&steel(b)));
        let used = |(n, d): (u32, f64), l: &Load| {
            l.tears() / (f64::from(n) * bolt_in_steel(d, side, Wood::of(l.share, on(l))))
        };
        first(&options, loads, used)
    }

    /// A weld as long as it takes.
    fn weld(&self, loads: &[Load], leg: f64) -> Done {
        let w = &rules().steel.weld;
        let by_mm = w.beta * leg * w.mpa;
        let most = loads.iter().map(Load::tears).fold(0.0, f64::max);
        let long = up((most / by_mm).max(w.least_mm), 10.0);
        let fix = Fix::Weld {
            leg_mm: leg,
            long_mm: long,
        };
        one(fix, most / by_mm / long)
    }

    /// The battens on their rafters: nails that hold in the wood for ten diameters at the least,
    /// or screws, as many of them as `counts` allows; steel is welded, thin as it is, with a
    /// thinner seam.
    fn crossing(&self, loads: &[Load], into: f64, counts: &[u32]) -> Done {
        /// What a nail or a screw loses between two pieces that do not touch everywhere.
        const GAP_MM: f64 = 2.0;
        if !self.timber() {
            return self.weld(loads, 2.0);
        }
        let t = &rules().timber;
        let high = self.battens.high;
        let part = |f: f64, strong: f64| if f > 0.0 { f / strong } else { 0.0 };
        // The point of the nail does not count.
        let r = &t.nail;
        let deep = r.l_mm - high - GAP_MM - 1.5 * r.d_mm;
        let pulls = |d: f64, long: f64, mpa: f64| core::f64::consts::PI * d * long * mpa;
        if deep >= 10.0 * r.d_mm {
            let used = |n: u32, l: &Load| {
                let n = f64::from(n);
                let held = pulls(r.d_mm, deep, r.pull_mpa) * l.share;
                let cut = nail(r.d_mm, r.own, r.side, high, deep.min(into), l.share);
                part(l.pull, n * held).max(part(l.shear, n * cut))
            };
            if let Some((n, used)) = first(counts, loads, used) {
                let fix = Fix::Nails {
                    n,
                    d_mm: r.d_mm,
                    l_mm: r.l_mm,
                };
                return one(fix, used);
            }
        }
        let s = &t.screw;
        let deep = s.l_mm - high - GAP_MM;
        let used = |n: u32, l: &Load| {
            let n = f64::from(n);
            let held = pulls(s.d_mm, deep.min(s.thread_mm), s.pull_mpa) * l.share;
            // Sideways its core is a nail.
            let cut = nail(r.d_mm, r.own, r.side, high, deep.min(into), l.share);
            part(l.pull, n * held).max(part(l.shear, n * cut))
        };
        let (n, used) = first(counts, loads, used)?;
        let fix = Fix::Screws {
            n,
            d_mm: s.d_mm,
            l_mm: s.l_mm,
        };
        one(fix, used)
    }

    /// A member that lies on another: a pair of angles, or a weld.
    fn tied(&self, loads: &[Load], sides: u32) -> Done {
        if self.timber() {
            let wide = self.side(PartKind::Purlin);
            self.angles(loads, sides, &|a| self.lying(a, wide), 90)
        } else {
            self.weld(loads, rules().steel.weld.leg_mm)
        }
    }

    /// The head of a timber post under a member of the kind `on`: angles, or, where it would
    /// press the wood over it too hard, a steel plate longer than the head with bolts through
    /// plates on both sides.
    fn head(&self, loads: &[Load], on: PartKind) -> Done {
        let r = rules();
        let post = self.s.sections.get(&PartKind::Post)?;
        let borne = self.s.sections.get(&on)?;
        // The head of a post under a hip is cut along it, the plate on it leans with it: the
        // bolts keep the hip from sliding down.
        let tan = match on {
            PartKind::Hip => along_hip(self.z.shape.faces[0].tan),
            _ => 0.0,
        };
        let steep = (1.0 + tan * tan).sqrt();
        let loads: Vec<Load> = loads
            .iter()
            .map(|l| Load {
                press: l.press / steep,
                shear: l.press * tan / steep,
                ..*l
            })
            .collect();
        let loads = &loads[..];
        let crush = |long: f64| {
            let area = long * borne.side * r.timber.crush_across_mpa;
            let of = |l: &Load| l.press / (area * l.share);
            loads.iter().map(of).fold(0.0, f64::max)
        };
        let part = {
            let area = post.high * borne.side.min(post.side) * r.timber.crush_across_mpa;
            let of = |l: &Load| l.press / (area * l.share);
            loads.iter().map(of).fold(0.0, f64::max)
        };
        if part <= 1.0 && on != PartKind::Hip {
            let wide = post.side.min(borne.side) - 5.0;
            let room = |a: &Angle| u32::from(a.wide_mm <= wide);
            if let Some((fix, used)) = self.angles(loads, 2, &room, 90) {
                return Some((fix, used.max(part)));
            }
        }
        let long = r.steel.cap.long_mm.iter().copied();
        let mut long = long.filter(|l| *l >= post.high.min(150.0));
        let long = long.find(|l| crush(*l) <= 1.0)?;
        // In what it bears two of them lie along the grain, more in rows over those.
        let room = |n: u32, d: f64| high_of(n / 2, d) <= borne.high && high_of(1, d) <= post.high;
        // In one of the two they press across the grain.
        let on = |_: &Load| [1.0, 0.0];
        let ((n, d_mm), used) = self.bolts(loads, post.side.min(borne.side), &room, &on)?;
        // What goes out beyond the head bends: `p c^2 / 2` over `t^2 / 6`.
        let most = loads.iter().map(|l| l.press).fold(0.0, f64::max);
        let out = (long - post.high).max(0.0) / 2.0;
        let t = out * (3.0 * most / (long * borne.side) / r.steel()).sqrt();
        let fix = Fix::Cap {
            n,
            d_mm,
            // The plates beside what it bears stand on it all along.
            long_mm: long.max(up(2.0 * cap_reach(d_mm, false) * steep, 10.0)),
            wide_mm: up(borne.side.max(post.side) + 2.0 * PLATE_MM, 10.0),
            t_mm: up(t.max(r.steel.cap.least_mm), 2.0),
            side_mm: PLATE_MM,
        };
        one(fix, used.max(crush(long)))
    }

    /// How wide the narrowest concrete beam under these posts is.
    fn beam_under(&self, posts: &[usize]) -> f64 {
        let net = self.z.net;
        let under = |n: &usize| {
            let p = net.joints[net.sticks[*n].nodes[0]];
            let all = self.z.shape.under.iter().filter(move |u| {
                let (across, along) = if u.along_x {
                    (p[1], p[0])
                } else {
                    (p[0], p[1])
                };
                let on = along >= u.lo - 1.0 && along <= u.hi + 1.0;
                on && (across - u.pos).abs() < 1.0
            });
            all.map(|u| u.wide).fold(f64::MAX, f64::min)
        };
        posts.iter().map(under).fold(f64::MAX, f64::min)
    }

    /// Whether the rafters that end at the sides of a ridge over these posts pass over the plates
    /// of their heads there: a ridge has to be that much higher than what is cut of a rafter.
    fn over_plates(&self, posts: &[usize], done: &Done) -> bool {
        const CLEAR_MM: f64 = 5.0;
        let net = self.z.net;
        let cap = done.iter().flat_map(|d| &d.0).find_map(|f| match f {
            Fix::Cap {
                n, d_mm, side_mm, ..
            } => Some((n.div_ceil(2).max(1), *d_mm, *side_mm)),
            _ => None,
        });
        let (Some((rows, d, thick)), RoofKind::Hip) = (cap, self.z.shape.kind) else {
            return true;
        };
        let tan = self.z.shape.faces[0].tan;
        let plate = edge(d) + steel_edge(d) + across(d) * f64::from(rows - 1);
        let cut = self.high(PartKind::Rafter) * (1.0 + tan * tan).sqrt();
        if self.high(PartKind::Ridge) - cut - thick * tan >= plate + CLEAR_MM {
            return true;
        }
        let far = self.side(PartKind::Rafter) / 2.0 + CLEAR_MM;
        posts
            .iter()
            .filter_map(|n| net.borne(*n).map(|b| (*n, b)))
            .all(|(n, (_, on, k))| {
                let near = cap_reach(d, net.joins(n)) + far;
                let p = net.sticks[on].at[k];
                self.beside_ridge(on).all(|s| (s - p).abs() >= near)
            })
    }

    /// The head of a post two pieces of a beam of the kind `on` meet on: a steel plate that has
    /// room for both, with plates upright on its sides and bolts through each piece seven
    /// diameters from its end. `loads` are those of one piece.
    fn met(&self, loads: &[Load], on: PartKind) -> Done {
        let r = rules();
        let post = self.s.sections.get(&PartKind::Post)?;
        let borne = self.s.sections.get(&on)?;
        let crush = |long: f64| {
            let area = (long / 2.0 - SEAM_MM) * borne.side * r.timber.crush_across_mpa;
            let of = |l: &Load| l.press / (area * l.share);
            loads.iter().map(of).fold(0.0, f64::max)
        };
        let mut long = r
            .steel
            .cap
            .long_mm
            .iter()
            .copied()
            .filter(|l| *l >= post.high);
        let long = long.find(|l| crush(*l) <= 1.0)?;
        // As many through the post as through both pieces: across the grain of those.
        let room = |n: u32, d: f64| high_of(n / 2, d) <= borne.high;
        let both: Vec<Load> = loads
            .iter()
            .map(|l| Load {
                pull: 2.0 * l.pull,
                shear: 0.0,
                ..*l
            })
            .collect();
        let side = post.side.min(borne.side);
        let ((n, d_mm), used) = self.bolts(&both, side, &room, &|_| [1.0, 0.0])?;
        let most = loads.iter().map(|l| l.press).fold(0.0, f64::max);
        let out = (long - post.high).max(0.0) / 2.0;
        let t = out * (3.0 * most / (long / 2.0 * borne.side) / r.steel()).sqrt();
        let fix = Fix::Cap {
            n,
            d_mm,
            long_mm: long.max(up(2.0 * cap_reach(d_mm, true), 10.0)),
            wide_mm: up(borne.side.max(post.side) + 2.0 * PLATE_MM, 10.0),
            t_mm: up(t.max(r.steel.cap.least_mm), 2.0),
            side_mm: PLATE_MM,
        };
        one(fix, used.max(crush(long)))
    }

    /// Studs in the concrete, so many of them under one shoe, and the part of their strength it
    /// needs: what pushes the shoe takes hold of it at its seat and turns it over its edge.
    fn studs(&self, loads: &[Load], counts: &[u32], s: &Stand) -> Option<((u32, f64), f64)> {
        let a = &rules().steel.studs;
        let mut options: Vec<(u32, usize)> = counts
            .iter()
            .flat_map(|n| (0..a.made.len()).map(move |k| (*n, k)))
            .filter(|(n, k)| s.studs_fit(*n, a.made[*k][0]))
            .collect();
        let steel = |o: &(u32, usize)| f64::from(o.0) * a.made[o.1][1] * (a.made[o.1][0] + 40.0);
        options.sort_by(|x, y| steel(x).total_cmp(&steel(y)));
        let used = |(n, k): (u32, usize), l: &Load| {
            let [d, area] = a.made[k];
            let all = f64::from(n) * area;
            let long = s.long(n, d);
            let arm = long / 2.0;
            let turns = (l.shear * s.seat(long) - l.press * arm * 0.8).max(0.0);
            // Half of the studs are on the side that comes up.
            let pull = l.pull + 2.0 * turns / (1.6 * arm);
            pull / (all * a.pull_mpa) + l.shear / (all * a.cut_mpa)
        };
        let ((n, k), used) = first(&options, loads, used)?;
        Some(((n, a.made[k][0]), used))
    }

    /// A steel shoe for what stands on it.
    fn shoe(&self, loads: &[Load], counts: &[u32], s: Stand) -> Done {
        let foot = &rules().steel.foot;
        let ((n, d_mm), used) = self.studs(loads, counts, &s)?;
        let long = s.long(n, d_mm);
        let mut used = used;
        let (mut bolts, mut bolt_mm) = (0, 0.0);
        if self.timber() {
            let base = [long, s.wide(n)];
            let room = |n: u32, d: f64| s.room_for(n, d, base);
            let ((n, d), u) = self.bolts(loads, s.size, &room, &|l| s.grain(l))?;
            (bolts, bolt_mm) = (n, d);
            used = used.max(u);
        }
        let fix = Fix::Shoe {
            n,
            d_mm,
            long_mm: long,
            wide_mm: s.wide(n),
            t_mm: foot.thick_mm,
            side_mm: foot.side_mm,
            bolts,
            bolt_mm,
            high_mm: s.seat(long).round(),
        };
        one(fix, used)
    }

    /// A shoe on a plate cast into the corner of the house: the bars along the two beams that
    /// meet there take what pushes the corner outwards, half of them each way.
    fn embedded(&self, loads: &[Load], s: Stand) -> Done {
        let (e, foot) = (&rules().steel.embedded, &rules().steel.foot);
        let one_way = f64::from(e.bars) / 2.0;
        let long = s.long(4, 16.0);
        let used = |d: f64, l: &Load| {
            let bars = one_way * d * d * core::f64::consts::FRAC_PI_4 * e.mpa;
            let arm = long / 2.0;
            let turns = (l.shear * s.seat(long) - l.press * arm * 0.8).max(0.0);
            (l.shear / 2f64.sqrt() + l.pull + 2.0 * turns / (1.6 * arm)) / bars
        };
        let (d, mut used) = first(&e.bars_mm, loads, used)?;
        let (mut bolts, mut bolt_mm) = (0, 0.0);
        if self.timber() {
            let room = |n: u32, d: f64| s.room_for(n, d, [long, s.wide(4)]);
            let ((n, d), u) = self.bolts(loads, s.size, &room, &|l| s.grain(l))?;
            (bolts, bolt_mm) = (n, d);
            used = used.max(u);
        }
        let fix = Fix::Embedded {
            n: e.bars,
            d_mm: d,
            bar_mm: up(e.long_d * d, 50.0),
            long_mm: long,
            wide_mm: s.wide(4),
            t_mm: foot.thick_mm,
            side_mm: foot.side_mm,
            bolts,
            bolt_mm,
            high_mm: s.seat(long).round(),
        };
        one(fix, used)
    }

    /// The studs through a plate on the concrete, between the rafters: one in every so many
    /// bays, or two in each.
    fn anchors(&self, loads: &[Load], thick: f64) -> Done {
        let t = &rules().timber;
        let a = &rules().steel.studs;
        let most = (t.step_mm / self.spacing + 1e-6).floor().max(1.0) as u32;
        // The step, and the kind of the stud.
        let mut options: Vec<(f64, usize)> = Vec::new();
        for (k, _) in a.made.iter().take(2).enumerate() {
            options.extend((1..=most).map(|n| (self.spacing * f64::from(n), k)));
            options.push((self.spacing / 2.0, k));
        }
        let steel = |o: &(f64, usize)| (a.made[o.1][1] + 60.0) / o.0;
        options.sort_by(|x, y| steel(x).total_cmp(&steel(y)));
        let used = |(step, k): (f64, usize), l: &Load| {
            let [d, area] = a.made[k];
            let n = step / self.spacing;
            let washer = a.washer_mm * a.washer_mm - (d + 2.0) * (d + 2.0) * 0.785;
            let pull = (area * a.pull_mpa).min(washer * t.washer_mpa * l.share);
            let cut = (area * a.cut_mpa).min(bolt(d, thick, Wood::across(l.share)));
            n * (l.pull / pull + l.shear / cut)
        };
        let ((step, k), used) = first(&options, loads, used)?;
        let fix = Fix::Studs {
            d_mm: a.made[k][0],
            step_mm: step.round() as i64,
            deep_mm: a.deep_mm,
            washer_mm: a.washer_mm,
        };
        one(fix, used)
    }

    /// Two pieces of a steel member butted, with plates on both sides that reach no farther than
    /// `room` both ways. Where those alone do not hold, or have no room, the ends are welded to
    /// each other through their whole thickness: that takes 0.85 of what the steel does (SP
    /// 16.13330.2017, table 4), and the plates keep them in line.
    fn plated(&self, loads: &[Load], p: &Profile, room: f64) -> Done {
        /// Thinner walls are not welded so, and shorter plates are no use.
        const WALL_MM: f64 = 4.0;
        const SHORT_MM: f64 = 100.0;
        const BUTT: f64 = 0.85;
        let own = self.by_plates(loads, p, room);
        let wall = p.made.t_mm.unwrap_or(0.0);
        if own.is_some() || wall < WALL_MM || room < SHORT_MM {
            return own;
        }
        let used = |l: &Load| {
            let along = l.press.max(l.pull) / p.area + l.m.abs() / p.wy;
            along / (BUTT * p.strong)
        };
        let part = loads.iter().map(used).fold(0.0, f64::max);
        let round = if p.made.tube { 4.0 * wall } else { 10.0 };
        let fix = Fix::WeldPlates {
            leg_mm: rules().steel.weld.leg_mm,
            t_mm: wall.ceil(),
            high_mm: ((p.high - round) / 10.0).floor() * 10.0,
            long_mm: 2.0 * (room.min(0.75 * p.high) / 10.0).floor() * 10.0,
            butt: true,
        };
        (part <= 1.0).then_some((vec![fix], part))
    }

    /// The same by the plates alone.
    fn by_plates(&self, loads: &[Load], p: &Profile, room: f64) -> Done {
        const PLATES_MM: [f64; 5] = [4.0, 6.0, 8.0, 10.0, 12.0];
        /// So many depths of the member they go each way: what flows out of its flanges needs
        /// that to get into the plates.
        const DEPTHS: [f64; 3] = [1.5, 1.25, 1.0];
        let w = &rules().steel.weld;
        // On the flat of its sides: the corners of a tube are round.
        let round = if p.made.tube {
            4.0 * p.made.t_mm.unwrap_or(0.0)
        } else {
            10.0
        };
        let high = ((p.high - round) / 10.0).floor() * 10.0;
        let used = |t: f64, l: &Load| {
            let (area, bend) = (2.0 * t * high, 2.0 * t * high * high / 6.0);
            let along = (l.press.max(l.pull) / area + l.m.abs() / bend) / p.strong;
            along.max(l.shear / area / (0.58 * p.strong))
        };
        let (t, mut part) = first(&PLATES_MM, loads, used)?;
        // Each half of the two plates is welded along its two long edges.
        let long = DEPTHS.map(|n| up(n * p.high, 10.0).max(2.0 * w.least_mm));
        let long = long.into_iter().find(|l| *l <= room)?;
        let seam =
            |l: &Load| l.m.abs() / high / (2.0 * long) + l.tears().max(l.press) / (4.0 * long);
        let most = loads.iter().map(seam).fold(0.0, f64::max);
        // No larger than the wall it is on is thick.
        let wall = p.made.t_mm.unwrap_or(0.0).floor().max(w.leg_mm);
        let mut leg = w.leg_mm;
        while leg < wall && most > w.beta * leg * w.mpa {
            leg += 1.0;
        }
        part = part.max(most / (w.beta * leg * w.mpa));
        let fix = Fix::WeldPlates {
            leg_mm: leg,
            t_mm: t,
            high_mm: high,
            long_mm: 2.0 * long,
            butt: false,
        };
        (part <= 1.0).then_some((vec![fix], part))
    }

    /// Two boards, or two steel plates on a wide member, over a joint with bolts through all:
    /// the least of `options` that takes the loads; `more` degrees are between the grain of the
    /// covers and that of the member.
    fn covers(&self, loads: &[Load], side: f64, mut options: Vec<Group>, more: f64) -> Done {
        options.sort_by(|a, b| a.price(side).total_cmp(&b.price(side)));
        let strong = |g: Group, w: Wood| match g.steel {
            true => bolt_in_steel(g.d, side, w),
            false => bolt_between(g.d, g.t, side, w),
        };
        let used = |g: Group, l: &Load| {
            let of = g.worst(l, along(g.d));
            let share = l.share;
            whole(of) / strong(g, Wood { share, of, more })
        };
        let (g, used) = first(&options, loads, used)?;
        let fix = Fix::Covers {
            steel: g.steel,
            bolts: g.told(along(g.d)),
            t_mm: g.t,
            high_mm: g.wide,
            long_mm: 2.0 * (along(g.d) + g.on()),
        };
        one(fix, used)
    }

    /// Two pieces of a member end to end between two covers with bolts through all, that reach
    /// no farther than `room` both ways; where the roof bends by `turn` (the sine of it), the
    /// covers lie between the two ways. On a rafter they end over the level cuts it may rest by,
    /// so that nothing under it is in their way; on a hip they are boards as high as that, for
    /// its jack rafters to be nailed to.
    fn covered(&self, loads: &[Load], p: &Profile, turn: f64, room: Room, hip: bool) -> Done {
        if !self.timber() {
            return self.plated(loads, p, room.long);
        }
        let mut options = Vec::new();
        let kinds: Vec<(bool, f64)> = if hip {
            vec![(false, 50.0), (false, 75.0), (false, 100.0)]
        } else if p.side > 100.0 {
            vec![(true, PLATE_MM), (true, 8.0)]
        } else {
            vec![(false, 50.0), (false, 75.0), (true, PLATE_MM)]
        };
        // As high as the member, or, where it may lie on something there, clear of its cut.
        let cut = ((p.high * (1.0 - rules().timber.notch_part) - 5.0) / 5.0).floor() * 5.0;
        let highs = match hip {
            true => vec![(p.high, room.long)],
            false => vec![(cut, room.long), (p.high, room.clear)],
        };
        let kinds = kinds
            .iter()
            .flat_map(|k| highs.iter().map(move |h| (*k, *h)));
        for ((steel, t), (wide, room)) in kinds {
            for &d in &rules().timber.bolts_mm {
                for rows in [2u32, 3] {
                    for columns in [1u32, 2, 3, 4] {
                        for apart in (2..=12).map(|i| 50.0 * f64::from(i)) {
                            // Three diameters from an edge and three and a half between rows,
                            // in what both pieces have in common at the farthest column.
                            let far = along(d) + apart * f64::from(columns - 1);
                            let leaves = (far * turn / 2.0 - (p.high - wide)).max(0.0);
                            let high = wide - leaves - 2.0 * edge(d);
                            let high = (high / 5.0).floor() * 5.0;
                            let g = Group {
                                steel,
                                d,
                                t,
                                rows,
                                columns,
                                apart,
                                high,
                                wide,
                                tan: 0.0,
                            };
                            let apart = if columns == 1 { along(d) } else { apart };
                            let clear = apart >= along(d) && along(d) + g.on() <= room;
                            if clear && high >= across(d) * f64::from(rows - 1) {
                                options.push(g);
                            }
                        }
                    }
                }
            }
        }
        self.covers(loads, p.side, options, degrees(turn / 2.0))
    }

    /// Two rafters at the ridge: covers under the board between them, or over the beam they
    /// lie on.
    fn at_ridge(&self, loads: &[Load], side: f64) -> Done {
        let tan = self.z.shape.faces[0].tan;
        let room = self.lay.at_ridge(
            tan,
            self.s.sections.get(&PartKind::Ridge),
            self.z.net.ridge_stands(),
        );
        let mut options = Vec::new();
        for &d in &rules().timber.bolts_mm {
            for wide in RIDGE_COVER_HIGH_MM {
                for columns in [1u32, 2, 3] {
                    for apart in [100.0, 150.0, 200.0, 250.0] {
                        let high = wide - 2.0 * edge(d);
                        let g = Group {
                            steel: false,
                            d,
                            t: RIDGE_COVER_MM,
                            rows: 2,
                            columns,
                            apart: if columns == 1 { 0.0 } else { apart },
                            high,
                            wide,
                            tan: 0.0,
                        };
                        let own = columns == 1 || apart >= along(d);
                        let fits = || room.low(&g.told(along(d)), wide).is_some();
                        if own && high >= across(d) && fits() {
                            options.push(g);
                        }
                    }
                }
            }
        }
        self.covers(loads, side, options, degrees(tan))
    }

    /// How far from the corner of the walls the shortest of the jack rafters comes to the plate on
    /// the side of a hip, along that and seen from above.
    fn jack_from_corner(&self) -> f64 {
        const CLEAR_MM: f64 = 5.0;
        let net = self.z.net;
        let jacks = (0..net.sticks.len()).filter(|n| net.sticks[*n].kind == PartKind::Jack);
        let near = jacks.filter_map(|n| {
            let f = &self.z.shape.faces[net.sticks[n].face?];
            Some(f.top(net.sticks[n].s) - self.z.of(self.s, n).side / 2.0)
        });
        let beside = self.side(PartKind::Hip) / 2.0 + rules().steel.foot.side_mm;
        near.fold(f64::MAX, f64::min) * SQRT_2 - beside - CLEAR_MM
    }

    /// The places along the ridge number `n` rafters end at.
    fn beside_ridge(&self, n: usize) -> impl Iterator<Item = f64> + '_ {
        let net = self.z.net;
        let x = &net.sticks[n];
        x.nodes.iter().zip(&x.at).filter_map(move |(j, at)| {
            let ends = |y: &super::net::Stick| {
                let on = y.links[1].map(|b| net.bars[b].0[1]);
                matches!(y.kind, PartKind::Rafter | PartKind::Edge) && on == Some(*j)
            };
            net.sticks.iter().any(ends).then_some(*at)
        })
    }

    /// How far covers over the place `at` of a member, along it from its lower end, may reach both
    /// ways: clear of what it rests on and of what holds its ends; `hips` have the covers they
    /// have.
    fn room(&self, n: usize, at: f64, hips: &[Joint]) -> Room {
        let net = self.z.net;
        let x = &net.sticks[n];
        // It ends at the cover on the side of its hip, where there is one.
        let less = || {
            let place = Place {
                s: self.z.shape,
                net,
                z: self.z,
                stands: self.s,
                lay: self.lay,
                joints: hips,
                splices: self.splices,
            };
            SQRT_2 * place.beside_covers(x)
        };
        // How much room takes what holds it there.
        let takes = |stop: Stop| match (x.kind, stop) {
            (PartKind::Hip, Stop::Plate) => HIP_SEAT_MM + 250.0,
            (PartKind::Hip, Stop::Post) => rules().cap() / 2.0,
            (PartKind::Hip, Stop::Top) => 600.0,
            (PartKind::Jack, Stop::Top) => {
                // It ends at the side of its hip: one side of it goes on farther than its axis,
                // but there is the leg of an angle on that; the other one ends before that.
                let half = self.z.of(self.s, n).side / 2.0;
                let side = SQRT_2 * self.side(PartKind::Hip) / 2.0 + less();
                let leg = rules()
                    .timber
                    .angles
                    .open
                    .iter()
                    .map(|m| m.leg_mm)
                    .fold(0.0, f64::max);
                let leg = if self.timber() { leg + 10.0 } else { 0.0 };
                let tan = x.face.map_or(0.0, |f| self.z.shape.faces[f].tan);
                (side + half.max(leg - half)) * steep(tan)
            }
            (_, Stop::Top) => 320.0,
            // What it is cut over there is wider than it: the plate, or its shoe.
            (_, Stop::Plate | Stop::Beam) if self.timber() => {
                rules().timber.plate_wide_mm / 2.0 + 5.0
            }
            (_, Stop::Plate | Stop::Beam) => 60.0,
            _ => f64::MIN,
        };
        let mut far = 0.0;
        let mut least = f64::MAX;
        let mut purlins = f64::MAX;
        if x.kind == PartKind::Ridge {
            // Between the rafters at its sides.
            let own = self.side(PartKind::Rafter) / 2.0 + 5.0;
            least = self
                .beside_ridge(n)
                .map(|s| (s - x.at[0] - at).abs() - own)
                .fold(least, f64::min);
        }
        for (k, stop) in x.stops.iter().enumerate() {
            let end = k + 1 == x.stops.len() || k == 0;
            let own = takes(*stop).max(if end { 0.0 } else { f64::MIN });
            least = least.min((far - at).abs() - own);
            if *stop == Stop::Purlin {
                purlins = purlins.min((far - at).abs() - self.side(PartKind::Purlin) / 2.0 - 10.0);
            }
            if let Some(bar) = x.bars.get(k) {
                far += net.length(*bar);
            }
        }
        Room {
            long: least,
            clear: least.min(purlins),
        }
    }

    /// Every joint of the frame; the kind of the one nothing holds, and of the member it is
    /// inside of.
    pub fn all_of(&self) -> Result<All, (JointKind, Option<PartKind>)> {
        let z = self.z;
        let net = z.net;
        let s = z.shape;
        let shed = s.kind == RoofKind::Shed;
        let mut out = Vec::new();
        let sticks = |ok: &dyn Fn(PartKind) -> bool| -> Vec<usize> {
            (0..net.sticks.len())
                .filter(|n| ok(net.sticks[*n].kind))
                .collect()
        };
        let own = |k: PartKind| matches!(k, PartKind::Rafter | PartKind::Edge | PartKind::Jack);
        let leg = rules().steel.weld.leg_mm;
        // Into a single board nails go no deeper than it is.
        let side = (0..net.sticks.len())
            .filter(|n| own(net.sticks[*n].kind))
            .map(|n| z.of(self.s, n).side)
            .fold(f64::MAX, f64::min);
        // What holds the rafters holds those at the ends of a gable too where it is enough for
        // the eaves they carry; else they have joints of their own.
        let rake = s.faces.iter().map(|f| f.rake).fold(0.0, f64::max);
        let alike = |all: &[(usize, usize)],
                     load: &dyn Fn(&Of, (usize, usize)) -> Load,
                     fix: &dyn Fn(&[Load], f64, u32) -> Done,
                     covers: f64| {
            let of = |own: &[(usize, usize)], sides: u32| {
                let loads = self.all(own.len(), |i, of| load(of, own[i]));
                let wide = own
                    .iter()
                    .map(|x| z.of(self.s, x.0).side)
                    .fold(f64::MAX, f64::min);
                let done = fix(&loads, wide, sides);
                (loads, own.len(), done)
            };
            let at_end = |x: &(usize, usize)| {
                let x = &net.sticks[x.0];
                let ends =
                    |f: &super::shape::Face| !f.hips && (x.s - f.from < 1.0 || f.to - x.s < 1.0);
                x.face.is_some_and(|i| ends(&s.faces[i]))
            };
            let (last, inner): (Vec<_>, Vec<_>) = all.iter().copied().partition(at_end);
            let whole = of(all, 2);
            if last.is_empty() || inner.is_empty() || !self.timber() {
                return vec![(None, whole)];
            }
            // Under the eaves of the gable there is room for the angle on the outer side, or not.
            let held = |d: &Done| d.as_ref().map(|d| d.0.clone());
            let wide = z.of(self.s, last[0].0).side;
            let room = |d: &Done| {
                let held = held(d).unwrap_or_default();
                under_angle(&held, wide, covers).is_none_or(|v| v <= rake)
            };
            let own = of(&inner, 2);
            if held(&whole.2).is_some() && held(&whole.2) == held(&own.2) && room(&whole.2) {
                return vec![(None, whole)];
            }
            let mut edge = of(&last, 2);
            if !room(&edge.2) {
                edge = of(&last, 1);
            }
            vec![(None, own), (Some((PartKind::Edge, None)), edge)]
        };
        let full = sticks(&|k| !shed && matches!(k, PartKind::Rafter | PartKind::Edge));
        // Two rafters make one joint of the ridge: with covers under the board between them, or,
        // where the one bears the other and those are too weak for that, with angles at the sides
        // of a deeper board, as at the ridge of a hip roof; on a beam that carries both their
        // covers are tied to it by an angle on each side.
        let hip = s.kind == RoofKind::Hip;
        let sides = |loads: &[Load], on: u32| {
            let high = self.high(PartKind::Ridge);
            // One over another only where they stand on both sides.
            let most = if on == 1 { 1 } else { u32::MAX };
            self.angles(loads, on, &|a| self.stacked(a, high).min(most), 90)
        };
        let at_top = |loads: &[Load], wide: f64, tied: u32| {
            if !self.timber() {
                self.weld(loads, leg)
            } else if hip {
                sides(loads, 2)
            } else if net.ridge_stands() {
                let level: Vec<Load> = loads
                    .iter()
                    .map(|l| Load {
                        shear: (-l.up).max(0.0),
                        ..*l
                    })
                    .collect();
                let lifted: Vec<Load> = loads
                    .iter()
                    .map(|l| Load {
                        pull: 2.0 * (-l.up).max(0.0),
                        shear: 0.0,
                        ..*l
                    })
                    .collect();
                let on = self.side(PartKind::Ridge);
                let tied = self.angles(&lifted, tied, &|a| u32::from(a.wide_mm <= on - 10.0), 90);
                both(self.at_ridge(&level, wide), tied)
            } else {
                let rubbed: Vec<Load> = loads.iter().map(|l| l.rubbed()).collect();
                self.at_ridge(&rubbed, wide).or_else(|| sides(loads, tied))
            }
        };
        let tops: Vec<(usize, usize)> = full.iter().map(|n| (*n, 0)).collect();
        let covers = if net.ridge_stands() && !hip {
            RIDGE_COVER_MM
        } else {
            0.0
        };
        for (of, (loads, n, done)) in alike(&tops, &|of, x| of.end(x.0), &at_top, covers) {
            if done.is_none() && n > 0 && (hip || !net.ridge_stands()) && self.timber() {
                // The angles have the wood of both behind them: of the lower one there is less.
                let tan = s.faces[0].tan;
                let whole = self.high(PartKind::Rafter) * (1.0 + tan * tan).sqrt();
                let low = self.high(PartKind::Ridge) < whole;
                let own = of.map_or(PartKind::Rafter, |x| x.0);
                let weak = if low { PartKind::Ridge } else { own };
                return Err((JointKind::Ridge, Some(weak)));
            }
            put(&mut out, JointKind::Ridge, of, &loads, n.div_ceil(2), done)?;
        }
        let on = sticks(&|k| k == PartKind::Jack);
        let loads = self.all(on.len(), |i, of| of.end(on[i]));
        let done = if self.timber() {
            self.jack(&loads)
        } else {
            self.weld(&loads, leg)
        };
        put(&mut out, JointKind::Jack, None, &loads, on.len(), done)?;
        let on = sticks(&|k| k == PartKind::Hip);
        let loads = self.all(on.len(), |i, of| of.end(on[i]));
        let (weak, done) = match (on.is_empty(), self.timber()) {
            (true, _) => (None, None),
            (_, false) => (None, self.weld(&loads, leg)),
            _ => match self.tops(&loads) {
                Ok(done) => (None, Some(done)),
                Err(k) => (Some((k, None)), None),
            },
        };
        put(&mut out, JointKind::HipTop, weak, &loads, on.len(), done)?;
        // The feet of the rafters on the walls, and what they cross.
        let crossing = |want: Stop| -> Vec<(usize, usize)> {
            let mut out = Vec::new();
            for n in sticks(&own) {
                let stops = net.sticks[n].stops.iter().enumerate();
                out.extend(stops.filter(|(_, s)| **s == want).map(|(k, _)| (n, k)));
            }
            out
        };
        for (kind, stop) in [
            (JointKind::Eaves, Stop::Plate),
            (JointKind::Beam, Stop::Beam),
        ] {
            let feet = crossing(stop);
            if feet.is_empty() {
                continue;
            }
            let loads = self.all(feet.len(), |i, of| of.foot(feet[i].0, feet[i].1));
            if !self.timber() {
                let rafter = &self.s.sections[&PartKind::Rafter];
                let stand = Stand::rafter(rafter.side, self.lay.lift);
                let done = self.shoe(&loads, &[2, 4], stand);
                put(&mut out, kind, None, &loads, feet.len(), done)?;
                continue;
            }
            let plate = rules().timber.plate_wide_mm;
            let tied = |loads: &[Load], _: f64, sides: u32| {
                self.angles(loads, sides, &|a| self.lying(a, plate), 90)
            };
            for (of, (loads, n, done)) in alike(&feet, &|of, x| of.foot(x.0, x.1), &tied, 0.0) {
                put(&mut out, kind, of, &loads, n, done)?;
            }
            if kind == JointKind::Eaves {
                // The plate on the concrete under the ridge is held down by the same studs.
                let ridge = sticks(&|k| k == PartKind::Ridge).into_iter();
                let on: Vec<(usize, usize)> = ridge
                    .flat_map(|n| (0..net.sticks[n].stops.len()).map(move |k| (n, k)))
                    .filter(|(n, k)| net.sticks[*n].stops[*k] == Stop::Beam)
                    .collect();
                let mut loads = loads;
                loads.extend(self.all(on.len(), |i, of| of.foot(on[i].0, on[i].1)));
                let done = self.anchors(&loads, self.lay.plate);
                let count = match done.as_ref().and_then(|d| d.0.first()) {
                    Some(Fix::Studs { step_mm, .. }) => {
                        (self.walls() / *step_mm as f64).ceil() as usize
                    }
                    _ => feet.len(),
                };
                put(&mut out, JointKind::Anchor, None, &loads, count, done)?;
            }
        }
        let over = crossing(Stop::Purlin);
        if !over.is_empty() {
            let tied = |loads: &[Load], _: f64, sides: u32| self.tied(loads, sides);
            for (of, (loads, n, done)) in alike(&over, &|of, x| of.over(x.0, x.1), &tied, 0.0) {
                put(&mut out, JointKind::Middle, of, &loads, n, done)?;
            }
        }
        // The hips on the corners.
        let hips = sticks(&|k| k == PartKind::Hip);
        let loads = self.all(hips.len(), |i, of| {
            let k = net.sticks[hips[i]]
                .stops
                .iter()
                .position(|s| *s == Stop::Plate);
            of.foot(hips[i], k.unwrap_or(0))
        });
        if !hips.is_empty() {
            let tan = s.faces[0].tan_at(0.0);
            let stand = Stand::hip(
                self.side(PartKind::Hip),
                self.lay,
                tan,
                self.jack_from_corner(),
            );
            let mut done = self
                .shoe(&loads, &[2, 4, 6], stand)
                .or_else(|| self.embedded(&loads, stand));
            if let (Some((_, used)), true) = (&mut done, self.timber()) {
                let area = self.side(PartKind::Hip) * HIP_SEAT_MM;
                for l in &loads {
                    let crush = area * rules().timber.crush_across_mpa * l.share;
                    *used = used.max(l.press / crush);
                }
            }
            let done = done.filter(|d| d.1 <= 1.0);
            // Beyond the wall it is as high as the rafters: under low ones no row more of bolts
            // has room there.
            let two = self.lay.over_seat(s.faces[0].tan_at(0.0), 4, 16.0);
            let low = self.timber() && two.is_none_or(|b| b.rows < 2);
            let weak = if low { PartKind::Rafter } else { PartKind::Hip };
            let done = Some(done.ok_or((JointKind::HipFoot, Some(weak)))?);
            put(&mut out, JointKind::HipFoot, None, &loads, hips.len(), done)?;
        }
        // The posts, by what they bear: those two pieces meet on have a head of their own.
        let posts = sticks(&|k| k == PartKind::Post);
        for on in [PartKind::Purlin, PartKind::Hip, PartKind::Ridge] {
            let mine = posts
                .iter()
                .copied()
                .filter(|n| net.borne(*n).is_some_and(|b| b.0 == on));
            let (joined, mine): (Vec<usize>, Vec<usize>) = mine.partition(|n| net.joins(*n));
            let loads = self.all(mine.len(), |i, of| of.end(mine[i]));
            let done = match (mine.is_empty(), self.timber()) {
                (true, _) => None,
                (_, true) => self.head(&loads, on),
                _ => self.weld(&loads, leg),
            };
            if on == PartKind::Ridge && !self.over_plates(&mine, &done) {
                return Err((JointKind::PostTop, Some(PartKind::Ridge)));
            }
            put(
                &mut out,
                JointKind::PostTop,
                Some((on, None)),
                &loads,
                mine.len(),
                done,
            )?;
            // What each of the two pieces brings.
            let ends: Vec<(usize, usize)> = joined
                .iter()
                .filter_map(|n| net.borne(*n))
                .flat_map(|(_, n, k)| [(n, k), (n + 1, 0)])
                .collect();
            let loads = self.all(ends.len(), |i, of| of.over(ends[i].0, ends[i].1));
            let done = if ends.is_empty() {
                None
            } else {
                self.met(&loads, on)
            };
            if on == PartKind::Ridge && !self.over_plates(&joined, &done) {
                return Err((JointKind::PostTop, Some(PartKind::Ridge)));
            }
            put(
                &mut out,
                JointKind::Splice,
                Some((on, None)),
                &loads,
                joined.len(),
                done,
            )?;
        }
        // Under a hip a post is turned with it, askew to its beam: on a shoe of its own.
        let hip = |n: &usize| net.borne(*n).is_some_and(|b| b.0 == PartKind::Hip);
        let (askew, square): (Vec<usize>, Vec<usize>) = posts.iter().partition(|n| hip(n));
        for (own, askew) in [(square, false), (askew, true)] {
            let loads = self.all(own.len(), |i, of| of.foot(own[i], 0));
            let post = self.s.sections.get(&PartKind::Post);
            let done = post.filter(|_| !own.is_empty()).and_then(|p| {
                let beam = askew.then(|| self.beam_under(&own));
                self.shoe(&loads, &[2, 4], Stand::post(p, beam))
            });
            let of = askew.then_some((PartKind::Hip, None));
            put(&mut out, JointKind::PostFoot, of, &loads, own.len(), done)?;
        }
        // Where members bend, and where they are spliced: those of one section alike. The hips
        // before the others: short rafters end at their covers.
        let mut covers: Vec<Joint> = Vec::new();
        let mut only: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        let hips_first = [PartKind::Hip].into_iter();
        for of in hips_first.chain(KINDS.into_iter().filter(|k| *k != PartKind::Hip)) {
            let mine = sticks(&|k| own_kind(k) == of);
            let mut made: Vec<Profile> = Vec::new();
            for n in &mine {
                let p = z.of(self.s, *n);
                if !made.contains(&p) {
                    made.push(p);
                }
            }
            for p in &made {
                let same = |n: &usize| z.of(self.s, *n) == *p;
                let on: Vec<(usize, usize)> = mine
                    .iter()
                    .copied()
                    .filter(same)
                    .flat_map(|n| net.sticks[n].bends.iter().map(move |k| (n, *k)))
                    .collect();
                let turn = z.shape.turn(of == PartKind::Hip);
                let hip = of == PartKind::Hip;
                // On both sides of the bend: a purlin may be right under it.
                let loads = |on: &[(usize, usize)]| {
                    self.all(2 * on.len(), |i, w| {
                        let (n, k) = on[i / 2];
                        let x = &net.sticks[n];
                        match i % 2 {
                            0 => w.inside(x.bars[k - 1], PLACES - 1),
                            _ => w.inside(x.bars[k], 0),
                        }
                    })
                };
                let jack = |x: &(usize, usize)| net.sticks[x.0].kind == PartKind::Jack;
                let (jacks, whole): (Vec<_>, Vec<_>) = on.into_iter().partition(jack);
                for (of, on) in [(of, whole), (PartKind::Jack, jacks)] {
                    if on.is_empty() {
                        continue;
                    }
                    let far = |&(n, k): &(usize, usize)| {
                        let bars = net.sticks[n].bars[..k].iter();
                        self.room(n, bars.map(|b| net.length(*b)).sum(), &covers)
                    };
                    let mut on: Vec<(Room, (usize, usize))> =
                        on.into_iter().map(|x| (far(&x), x)).collect();
                    on.sort_by(|a, b| a.0.long.total_cmp(&b.0.long).then(a.1.cmp(&b.1)));
                    // Covers over the shortest of them for all; else those that end nearest to
                    // the bend, and bend the least, get shorter ones of their own.
                    let one = |on: &[(Room, (usize, usize))]| {
                        let all: Vec<(usize, usize)> = on.iter().map(|x| x.1).collect();
                        let loads = loads(&all);
                        let room = Room::least(on.iter().map(|x| x.0));
                        let done = self.covered(&loads, p, turn, room, hip);
                        (loads, done)
                    };
                    let mut groups = vec![(on.clone(), one(&on))];
                    for i in 1..on.len() {
                        if groups.iter().all(|g| g.1 .1.is_some()) || of != PartKind::Jack {
                            break;
                        }
                        if on[i].0.long - on[i - 1].0.long < 1.0 {
                            continue;
                        }
                        let (near, far) = on.split_at(i);
                        groups = vec![(far.to_vec(), one(far)), (near.to_vec(), one(near))];
                    }
                    let parted = groups.len() > 1;
                    for (on, (loads, done)) in groups {
                        put(
                            &mut covers,
                            JointKind::Break,
                            Some((of, Some(p))),
                            &loads,
                            on.len(),
                            done,
                        )?;
                        if parted {
                            only.insert(covers.len() - 1, on.iter().map(|x| x.1 .0).collect());
                        }
                    }
                }
                let on: Vec<&Splice> = self
                    .splices
                    .iter()
                    .filter(|x| own_kind(net.sticks[x.stick].kind) == of && same(&x.stick))
                    .collect();
                let loads = self.all(on.len(), |i, w| w.between(on[i]));
                let room = Room::least(on.iter().map(|x| self.room(x.stick, x.at, &covers)));
                let done = self.covered(&loads, p, 0.0, room, hip);
                put(
                    &mut covers,
                    JointKind::Splice,
                    Some((of, Some(p))),
                    &loads,
                    on.len(),
                    done,
                )?;
            }
        }
        let mut covers: Vec<(Joint, Option<Vec<usize>>)> = covers
            .into_iter()
            .enumerate()
            .map(|(i, j)| (j, only.remove(&i)))
            .collect();
        covers.sort_by_key(|(j, _)| KINDS.iter().position(|k| j.of.map(own_kind) == Some(*k)));
        for (j, on) in covers {
            if let Some(on) = on {
                only.insert(out.len(), on);
            }
            out.push(j);
        }
        // The battens: the wind lifts them, or they slide under the snow.
        let share = |l: Lasts| z.stuff.share(l);
        let loads = [
            Load {
                pull: self.battens.pull,
                share: share(Lasts::Wind),
                ..Load::default()
            },
            Load {
                shear: self.battens.slide,
                share: share(Lasts::Snow),
                ..Load::default()
            },
        ];
        let long = |n: usize| -> f64 {
            let bars = net.sticks[n].bars.iter();
            bars.map(|b| net.length(*b)).sum()
        };
        let rows = |n: usize| (long(n) / self.battens.step).ceil() as usize;
        let mut count: usize = sticks(&own).into_iter().map(rows).sum();
        let done = self.crossing(&loads, side, &[1, 2]);
        let Some(over) = self.battens.ends else {
            put(&mut out, JointKind::Batten, None, &loads, count, done)?;
            return Ok(All { joints: out, only });
        };
        count = count.saturating_sub(over.own);
        put(&mut out, JointKind::Batten, None, &loads, count, done)?;
        let [wind, snow, short] = over.pulls;
        let lasts = [
            (wind, Lasts::Wind),
            (snow, Lasts::Snow),
            (short, Lasts::Short),
        ];
        let loads = lasts.map(|(pull, l)| Load {
            pull,
            share: share(l),
            ..Load::default()
        });
        let done = self.crossing(&loads, side, &[2, 3, 4, 6]);
        let of = Some((PartKind::Lookout, None));
        put(&mut out, JointKind::Batten, of, &loads, over.on, done)?;
        Ok(All { joints: out, only })
    }

    /// The length of the walls rafters stand on.
    pub fn walls(&self) -> f64 {
        let long = |f: &super::shape::Face| f.to - f.from;
        let all: f64 = self.z.shape.faces.iter().map(long).sum();
        if self.z.shape.kind == RoofKind::Shed {
            2.0 * all
        } else {
            all
        }
    }

    /// The largest thrust of a rafter on its wall, or of a hip on its corner, N, over the feet of
    /// all of them.
    pub fn thrust(&self) -> f64 {
        let net = self.z.net;
        let mut most = vec![0.0f64; net.sticks.len()];
        for (way, sum) in self.sums() {
            let of = Of { j: self, way, sum };
            for (n, x) in net.sticks.iter().enumerate() {
                if x.kind == PartKind::Purlin {
                    continue;
                }
                if let Some(k) = x.stops.iter().position(|s| *s == Stop::Plate) {
                    most[n] = most[n].max(of.foot(n, k).shear);
                }
            }
        }
        most.iter().sum()
    }
}

/// What stands on a shoe: how thick it is between the plates of the shoe, how much room it takes
/// between the studs, how high over the concrete it is held.
#[derive(Clone, Copy, Debug)]
pub struct Stand<'a> {
    size: f64,
    /// Of a post: how wide the plate under it is.
    wide: f64,
    under: Under,
    room: f64,
    high: f64,
    /// A hip lies the higher the farther in from the corner its shoe is.
    hip: Option<(&'a Lay, f64)>,
    /// So far from the corner along it the plates on its sides may go.
    clear: f64,
}

/// What stands on a shoe.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Under {
    /// The studs on both sides of it.
    Hip,
    /// In one line with it, on both sides along the beam.
    Post,
    /// Behind it, one farther up it than the other.
    Rafter,
}

impl<'a> Stand<'a> {
    fn hip(side: f64, lay: &'a Lay, tan: f64, clear: f64) -> Stand<'a> {
        Stand {
            clear,
            size: side,
            wide: 0.0,
            under: Under::Hip,
            room: side + 2.0 * rules().steel.foot.side_mm,
            high: 0.0,
            hip: Some((lay, tan)),
        }
    }

    /// Of steel: on one upright plate.
    fn rafter(side: f64, high: f64) -> Stand<'a> {
        Stand {
            size: side,
            wide: 0.0,
            under: Under::Rafter,
            room: 0.0,
            high,
            hip: None,
            clear: f64::MAX,
        }
    }

    /// A post square to its beam, or, under a hip, turned by half of a right angle to it: that
    /// beam is so wide.
    fn post(p: &Profile, askew: Option<f64>) -> Stand<'a> {
        let long = p.high + 2.0 * rules().steel.foot.side_mm;
        let slanted = (long + p.side) / SQRT_2;
        let least = p.side.max(150.0);
        Stand {
            size: p.side,
            // All that stands on it has room there both ways, as far as the beam goes.
            wide: askew.map_or(least, |beam| slanted.min(beam).max(least)),
            under: Under::Post,
            room: if askew.is_some() {
                long.max(slanted)
            } else {
                long
            },
            high: rules().steel.foot.thick_mm,
            hip: None,
            clear: f64::MAX,
        }
    }

    /// Whether so many bolts go through what stands on it, on a plate `long` and `wide`: a post
    /// has to be wide enough for one, and has room for the others along it; a hip has it over its
    /// seat and beyond that, before the first rafter that comes to it.
    fn room_for(&self, n: u32, d: f64, [long, wide]: [f64; 2]) -> bool {
        let Some((lay, tan)) = self.hip else {
            return high_of(1, d) <= self.size;
        };
        lay.over_seat(tan, n, d).is_some_and(|b| {
            let on = along(d) * f64::from(b.columns - 1) / steep(along_hip(tan));
            lay.hip_shift(long, wide) + b.first + on + steel_edge(d) <= self.clear
        })
    }

    /// What its bolts take across the grain of what stands on it, and along it: the plates hold a
    /// hip in and down.
    fn grain(&self, l: &Load) -> OnGrain {
        match self.hip {
            Some((_, tan)) => {
                let way = along_hip(tan);
                [l.shear * way + l.pull, l.shear - l.pull * way]
            }
            None => [l.shear, l.pull],
        }
    }

    /// The seat over the concrete, on a plate so long.
    fn seat(&self, long: f64) -> f64 {
        match self.hip {
            Some((lay, tan)) => lay.hip_seat(tan, lay.hip_shift(long, self.wide(2))),
            None => self.high,
        }
    }

    fn across(&self) -> f64 {
        up(self.room + 2.0 * (STUD_OUT_MM + STUD_EDGE_MM), 10.0)
    }

    /// The plate along the line of its studs, or along the hip they are beside of.
    fn long(&self, n: u32, d: f64) -> f64 {
        let step = 5.0 * d + 20.0;
        match self.under {
            Under::Hip => {
                let rows = f64::from(n / 2 - 1) * step;
                up((rows + 2.0 * STUD_EDGE_MM + 20.0).max(160.0), 10.0)
            }
            Under::Post => self.across(),
            Under::Rafter => up((step + 2.0 * STUD_EDGE_MM).max(160.0), 10.0),
        }
    }

    fn wide(&self, n: u32) -> f64 {
        match self.under {
            Under::Hip => self.across(),
            Under::Post => up(self.wide, 10.0),
            Under::Rafter => {
                let front = if self.high > RIB_FROM_MM {
                    RIB_FRONT_MM
                } else {
                    0.0
                };
                // Two lines of studs behind it, or one.
                front + if n > 2 { 190.0 } else { 130.0 }
            }
        }
    }

    /// Whether every one of so many studs is well inside the concrete: those of a hip stand over
    /// two beams that meet at a corner.
    fn studs_fit(&self, n: u32, d: f64) -> bool {
        const COVER_MM: f64 = 45.0;
        let Some((lay, _)) = self.hip else {
            return true;
        };
        let (long, wide) = (self.long(n, d), self.wide(n));
        let shift = lay.hip_shift(long, wide);
        let step = 5.0 * d + 20.0;
        let y = wide / 2.0 - STUD_EDGE_MM;
        (0..n / 2).all(|i| {
            let x = shift + (f64::from(i) - f64::from(n / 2 - 1) / 2.0) * step;
            // From the corner along both beams: on one of them it is beside its axis.
            let k = core::f64::consts::FRAC_1_SQRT_2;
            let off = ((x - y) * k).abs().min(((x + y) * k).abs());
            off <= lay.concrete / 2.0 - COVER_MM
        })
    }
}

/// One combination, one way of holding.
struct Of<'a, 'b> {
    j: &'a Joints<'b>,
    way: usize,
    sum: &'a super::size::Sum,
}

impl Of<'_, '_> {
    /// At the hinge at the upper end of a member: across its upright cut and along it; a post
    /// ends on a level one.
    fn end(&self, n: usize) -> Load {
        let net = self.j.z.net;
        let Some(link) = net.sticks[n].links[1] else {
            return Load::default();
        };
        let f = self.j.z.force_at(self.j.s, self.way, self.sum, link, 0);
        let [flat, rise] = net.way_of(link);
        if flat < 1e-6 {
            return Load {
                press: (-f.n).max(0.0),
                pull: f.n.max(0.0),
                shear: f.v.abs(),
                ..Load::default()
            };
        }
        let (along, up) = (f.n * flat + f.v * rise, f.n * rise - f.v * flat);
        Load {
            press: (-along).max(0.0),
            pull: along.max(0.0),
            shear: up.abs(),
            up,
            ..Load::default()
        }
    }

    /// What the concrete gives a member at its joint `k`.
    fn foot(&self, n: usize, k: usize) -> Load {
        let j = self.j.z.net.sticks[n].nodes[k];
        let r: Shift = self.j.z.foot(self.j.s, self.way, self.sum, j);
        // Of a rafter that along it: aside its battens hold it.
        let aside = match self.j.z.net.sticks[n].face {
            Some(i) if self.j.z.shape.faces[i].along_x => [0.0, r[1]],
            Some(_) => [r[0], 0.0],
            None => [r[0], r[1]],
        };
        Load {
            press: r[2].max(0.0),
            pull: (-r[2]).max(0.0),
            shear: (aside[0] * aside[0] + aside[1] * aside[1]).sqrt(),
            up: r[2],
            ..Load::default()
        }
    }

    /// Where a rafter lies on a purlin: what that gives it, straight up and level.
    fn over(&self, n: usize, k: usize) -> Load {
        let (z, s) = (self.j.z, self.j.s);
        let x = &z.net.sticks[n];
        let at = |bar: usize, place: usize| z.force_at(s, self.way, self.sum, bar, place);
        let zero = Force::default();
        let before = if k > 0 {
            at(x.bars[k - 1], PLACES - 1)
        } else {
            zero
        };
        let after = if k < x.bars.len() {
            at(x.bars[k], 0)
        } else {
            zero
        };
        let (across, along) = (after.v - before.v, before.n - after.n);
        let [flat, rise] = z.net.way_of(x.bars[k.min(x.bars.len() - 1)]);
        let up = across * flat + along * rise;
        Load {
            press: up.max(0.0),
            pull: (-up).max(0.0),
            shear: (along * flat - across * rise).abs(),
            up,
            ..Load::default()
        }
    }

    /// Inside a member.
    fn inside(&self, bar: usize, place: usize) -> Load {
        Self::load(self.j.z.force_at(self.j.s, self.way, self.sum, bar, place))
    }

    /// Where a member is spliced.
    fn between(&self, x: &Splice) -> Load {
        Self::load(self.j.z.force_between(self.j.s, self.way, self.sum, x))
    }

    fn load(f: Force) -> Load {
        Load {
            press: (-f.n).max(0.0),
            pull: f.n.max(0.0),
            shear: f.v.abs(),
            m: f.my,
            ..Load::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SP 64, table 18, by hand: a nail of 4 mm through a board of 25 mm into 50 mm of
    /// another: 0.55 * 5 * 0.4 = 1.1 kN of the wood, 3.1 * 0.16 + 0.012 * 6.25 = 0.571 kN of
    /// the nail, which snow lets have sqrt(0.66) of it.
    #[test]
    fn a_nail_and_a_bolt() {
        let n = nail(4.0, [3.1, 0.012, 5.0], 0.55, 25.0, 50.0, 1.0);
        assert!((n - 571.0).abs() < 0.1, "{n}");
        let s = nail(4.0, [3.1, 0.012, 5.0], 0.55, 25.0, 50.0, 0.66);
        assert!((s - 571.0 * 0.66f64.sqrt()).abs() < 0.1);
        // A bolt of 16 mm across boards of 50 mm: 0.55 * 5 * 1.6 * 0.65 = 2.86 kN of the wood,
        // (2.2 * 2.56 + 0.025 * 25) * sqrt(0.65) = 5.04 kN of the bolt.
        let b = bolt(16.0, 50.0, Wood::across(1.0));
        assert!((b - 2_860.0).abs() < 1.0, "{b}");
        // Along the grain the wood takes 4.4 kN.
        let b = bolt(16.0, 50.0, Wood::of(1.0, [0.0, 1.0]));
        assert!((b - 4_400.0).abs() < 1.0, "{b}");
    }
}
