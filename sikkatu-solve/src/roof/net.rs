// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rafters of a roof as a scheme of bars in space: which there are, where they rest, what
//! lies on them.
//!
//! * A rafter goes on over its supports and is hinged where it leans on another at the ridge or
//!   on a hip. A hinge is a link of [`LINK_MM`] with next to no stiffness in bending.
//! * What bears it from below: the concrete under the eaves; a concrete beam that comes right up
//!   to the roof; a purlin on posts over a beam that stays lower; a hip. A hip stands on the
//!   corner and on the posts under the corners of the purlins.
//! * Battens and bracing hold a rafter from going aside.
//! * The feet are held along their rafters, or they give: nails go into the wood by a millimetre
//!   under every kilonewton or so ([`super::data::Gives`]). Under a hip roof those of the rafters
//!   then slide, and each member is the beam a carpenter takes it for, with the hips leaning on
//!   each other between the corners of the house: rafters that push at the walls would hold up
//!   the hips they lean on, as long as every nail holds. How much of it there is nobody knows:
//!   the members have to stand either way. The joints are made for feet that give: nails do
//!   before they break, and what they let go of goes into the bending of the members
//!   ([`Net::held`]).

use std::collections::BTreeMap;

use sikkatu_model::rafters::{PartKind, RafterKind};
use sikkatu_model::RoofKind;

use super::data::{rules, Gives, Zone};
use super::shape::{
    beside, Crease, Face, Posts, Rooms, Shape, Side, Top, Under, UnderRidge, CLEAR_MM,
};
use super::star::short;
use crate::scheme::{Bar, Held, Put, Scheme, Spring, V3};

/// The length of a hinge, mm, and what is left of the stiffness of its member there.
pub const LINK_MM: f64 = 20.0;
const LINK_SOFT: f64 = 1e-5;
/// Of the torsion of a member, so little that nothing leans on it; and of the bending of a
/// rafter aside: the battens nailed across it take that.
const TORSION: f64 = 1e-3;
const ASIDE: f64 = 1e-3;
/// A span longer than this gets a joint in its middle, to see how it sags.
const MIDDLE_MM: f64 = 900.0;
/// Beams nearer to the eaves than this hold nothing worth it, and posts nearer to each other;
/// a beam nearer to the ridge than the second is right under it.
const NEAR_MM: f64 = 500.0;
const TOP_MM: f64 = 150.0;
const PLATES_MM: f64 = 600.0;
/// A purlin nearer than that to a ridge that stands on posts takes nothing off it.
const BY_POSTS_MM: f64 = 750.0;
/// So far from there the head of a post under a hip has room beside them.
const HIP_PLATES_MM: f64 = 480.0;
/// It is enough for it to have so much of the room beside them the widest members need.
const ENOUGH: f64 = 0.9;
/// How far a post under the ridge of a hip roof stands from the end of that, and one at the end of
/// a concrete beam from the axis of the wall there: its studs keep clear of the edge.
const END_MM: f64 = 200.0;
const LAST_MM: f64 = 150.0;
/// The same where a valley comes there too, between two ridges: its leg goes by beside the head of
/// the post, and one of the ridges begins only at the side of the other.
const BY_VALLEY_MM: f64 = 330.0;
/// A rafter nearer than this to where a post would stand has it right under itself.
const BESIDE_MM: f64 = 60.0;
/// The planes and the beams are rounded each on its own.
const ROUND_MM: f64 = -30.0;
/// Half of the widest ridge beam, with a little room beside it.
const BESIDE_RIDGE_MM: f64 = 100.0;
/// A concrete beam no farther than this from the ridge of a gable is right under it: a plate on
/// it bears the rafters of both slopes, short posts a ridge of steel. One farther off bears those
/// of one slope: timber by a plate whose middle is no nearer to the ridge than the second.
const UNDER_RIDGE_MM: f64 = 40.0;
const UNDER_STEEL_MM: f64 = 55.0;
const BY_RIDGE_MM: f64 = 80.0;
/// A post on a beam stands no nearer than that to where the beam rests on the concrete.
const BY_SHOE_MM: f64 = 300.0;
/// The room the posts of a purlin leave to that of a hip: a short rafter that comes to its hip
/// nearer than that beyond the purlin does not lie on it.
const POST_CLEAR_MM: f64 = 420.0;

/// A concrete beam under a slope along its eaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub face: usize,
    pub t: f64,
    pub lo: f64,
    pub hi: f64,
    pub top: f64,
    /// The rafters lie on it with no more than a packing between.
    pub direct: bool,
}

/// The lines the slopes of `s` could rest on: right on the concrete where no more than `direct`
/// is between.
pub fn lines(s: &Shape, direct: f64, kind: RafterKind) -> Vec<Line> {
    crossing(s, direct, kind, false)
}

/// The same for the hips and the valleys alone: the lines that come to them. A post there is
/// worth it where a purlin is not.
pub fn under_hips(s: &Shape, direct: f64, kind: RafterKind) -> Vec<Line> {
    let mut out = crossing(s, direct, kind, true);
    out.retain(|l| ends_on_hip(s, l));
    out
}

fn crossing(s: &Shape, direct: f64, kind: RafterKind, hips: bool) -> Vec<Line> {
    let plates = plated(s, kind);
    // Where beams cross under the ridge posts on those bear it: a purlin beside it has nothing to
    // do there. Else it stays clear of the ridge itself.
    let under = |r: &Top| beams_under(s, *r, false, direct).next().is_some();
    let crossed = s.ridges.iter().any(under);
    let beside = if crossed { BY_POSTS_MM } else { NEAR_MM / 2.0 };
    let mut out = Vec::new();
    for (i, f) in s.faces.iter().enumerate() {
        for u in s.under.iter().filter(|u| u.along_x == f.along_x) {
            let mut t = (u.pos - f.foot) * f.inwards;
            // What is beside the ridge of a gable keeps clear of the rafters of the other slope.
            if s.leans() && kind == RafterKind::Timber && t < f.deep - UNDER_RIDGE_MM {
                t = t.min(f.deep - BY_RIDGE_MM);
            }
            let gap = f.z + f.rise(t) - u.top;
            // The high wall of a shed without a beam right under the roof gets a purlin too.
            let shed = s.kind == RoofKind::Shed;
            let high = shed && (t - f.deep).abs() < 1.0;
            let room = match s.kind {
                RoofKind::Shed => 1.0,
                // Where the hips meet there are steel plates on them.
                _ if plates && hips => HIP_PLATES_MM,
                _ if plates => PLATES_MM,
                _ if gap > direct => beside,
                _ => UNDER_RIDGE_MM,
            };
            if t < NEAR_MM || gap < -60.0 || high && gap <= direct {
                continue;
            }
            // Under the slope itself, not under its neighbours, nor right beside its ridge.
            for part in f.across(t) {
                let near = if high {
                    Vec::new()
                } else {
                    by_ridge(f, t + room)
                };
                for (a, b) in without(part, &near) {
                    let (lo, hi) = (u.lo.max(a), u.hi.min(b));
                    let least = if hips { 0.0 } else { 2.0 * TOP_MM };
                    if hi - lo < least - 1.0 {
                        continue;
                    }
                    // Two posts under a purlin side by side, clear of those of the hips, bear
                    // nothing the hips do not.
                    let on_hip = [a, b].map(|v| on_a_crease(s, i, v, t));
                    let clear = on_hip.map(|on| if on { POST_CLEAR_MM } else { 0.0 });
                    let posts = [
                        (u.lo + LAST_MM).max(a + clear[0]),
                        (u.hi - LAST_MM).min(b - clear[1]),
                    ];
                    let bare = posts[1] - posts[0] < NEAR_MM;
                    if on_hip.contains(&true) && !hips && gap > direct && bare {
                        continue;
                    }
                    out.push(Line {
                        face: i,
                        t,
                        lo,
                        hi,
                        top: u.top,
                        direct: gap <= direct,
                    });
                }
            }
        }
    }
    // Nothing under the high wall, or a beam on that line right under the roof: a plate.
    let held = |l: &Line, u: &Under| {
        let f = &s.faces[l.face];
        let here = u.along_x == f.along_x && (u.pos - f.foot - f.inwards * l.t).abs() < 1.0;
        here && u.lo <= l.lo + 1.0 && u.hi >= l.hi - 1.0 && u.top > l.top + 1.0
    };
    out.retain(|l| {
        let last = s.kind == RoofKind::Shed && l.t > s.faces[l.face].deep - 1.0;
        !last || !s.under.iter().any(|u| held(l, u))
    });
    // One beam from column to column to column is one line.
    out.sort_by(|a, b| {
        let key = |l: &Line| (l.face, -l.top as i64, l.t as i64, l.lo as i64);
        key(a).cmp(&key(b))
    });
    let mut whole: Vec<Line> = Vec::new();
    for l in out {
        match whole.last_mut() {
            Some(k)
                if k.face == l.face
                    && k.direct == l.direct
                    && (k.t - l.t).abs() < 1.0
                    && (k.top - l.top).abs() < 1.0
                    && l.lo <= k.hi + 1.0 =>
            {
                k.hi = k.hi.max(l.hi);
            }
            _ => whole.push(l),
        }
    }
    // Of two at one place the higher one; what is left of the lower one beside that, clear of the
    // concrete at its ends.
    const BESIDE_MM: f64 = 150.0;
    let mut kept: Vec<Line> = Vec::new();
    for l in whole {
        let mut left = vec![(l.lo, l.hi)];
        for k in kept
            .iter()
            .filter(|k| k.face == l.face && (k.t - l.t).abs() < NEAR_MM)
        {
            let beside = |(lo, hi): (f64, f64)| {
                [
                    (lo, hi.min(k.lo - BESIDE_MM)),
                    (lo.max(k.hi + BESIDE_MM), hi),
                ]
            };
            left = left.into_iter().flat_map(beside).collect();
            left.retain(|(lo, hi)| hi - lo > NEAR_MM);
        }
        kept.extend(left.into_iter().map(|(lo, hi)| Line { lo, hi, ..l }));
    }
    kept.sort_by(|a, b| {
        a.face
            .cmp(&b.face)
            .then(a.t.total_cmp(&b.t))
            .then(a.lo.total_cmp(&b.lo))
    });
    kept
}

/// The parts along its eaves where a slope goes no farther in than `t`, those with a ridge over
/// them, or the end of one where two hips meet.
fn by_ridge(f: &Face, t: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64, bool)> = Vec::new();
    let mut before = 0.0;
    for r in &f.over {
        let (lo, hi) = match r.way {
            v if v > 0.0 => (r.lo, r.hi.min(r.s + t - r.t)),
            v if v < 0.0 => (r.lo.max(r.s - t + r.t), r.hi),
            _ => (r.lo, if r.t < t { r.hi } else { r.lo }),
        };
        let level = r.way == 0.0;
        let peak = before > 0.0 && r.way < 0.0;
        before = r.way;
        if hi < lo || level && r.t >= t {
            continue;
        }
        match out.last_mut() {
            Some(o) if lo - o.1 < 1.0 => (o.1, o.2) = (hi, o.2 || level || peak),
            _ => out.push((lo, hi, level)),
        }
    }
    out.retain(|o| o.2);
    out.into_iter().map(|o| (o.0, o.1)).collect()
}

/// A part along the eaves without some others.
fn without(part: (f64, f64), of: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut left = vec![part];
    for r in of {
        let beside = |(lo, hi): (f64, f64)| [(lo, hi.min(r.0)), (lo.max(r.1), hi)];
        left = left.into_iter().flat_map(beside).collect();
        left.retain(|(lo, hi)| hi - lo > 1.0);
    }
    left
}

/// Whether the place `at` along the eaves of the slope `i`, `t` in from its wall, is on a hip or
/// on a valley it ends at.
fn on_a_crease(s: &Shape, i: usize, at: f64, t: f64) -> bool {
    let k = usize::from(!s.faces[i].along_x);
    s.creases.iter().filter(|c| c.faces.contains(&i)).any(|c| {
        let here = c.corner[k] + c.way[k] * t;
        t >= c.from && t <= c.to && (here - at).abs() < 2.0
    })
}

/// The place on a hip or a valley `t` in from the walls, seen from above.
pub fn along_crease(c: &Crease, t: f64) -> [f64; 2] {
    [0, 1].map(|k| c.corner[k] + c.way[k] * t)
}

/// Under the hips that meet at an end of a ridge there is no room for a post, nor for its bolts
/// so near to an end.
fn clear_of_end(s: &Shape, r: Top, high: bool) -> f64 {
    let end = if high { r.hi } else { r.lo };
    let p = if r.along_x {
        [end, r.pos]
    } else {
        [r.pos, end]
    };
    let meets = |c: &&Crease| {
        let near = |t: f64| {
            let q = along_crease(c, t);
            (q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1.0
        };
        near(c.to) || near(c.from)
    };
    let of = |c: &Crease| if c.valley { BY_VALLEY_MM } else { END_MM };
    s.creases.iter().filter(meets).map(of).fold(0.0, f64::max)
}

/// The beams under the ridge that stay so low that a post may stand on them: those that run
/// along it, or cross under it.
fn beams_under(s: &Shape, r: Top, along: bool, direct: f64) -> impl Iterator<Item = &Under> {
    // Steel stands on what is right under the ridge by posts, a little beside its middle too.
    let aside = if direct == ROUND_MM && !s.whole {
        UNDER_STEEL_MM
    } else {
        UNDER_RIDGE_MM
    };
    let clear = [false, true].map(|high| clear_of_end(s, r, high));
    let low = move |u: &&Under| r.z - u.top > direct;
    let here = move |u: &&Under| {
        if along {
            return u.along_x == r.along_x && (u.pos - r.pos).abs() <= aside;
        }
        let here = u.lo - 1.0 <= r.pos && r.pos <= u.hi + 1.0;
        let on = r.lo + clear[0] - 1.0 <= u.pos && u.pos <= r.hi - clear[1] + 1.0;
        u.along_x != r.along_x && here && on
    };
    s.under.iter().filter(low).filter(here)
}

/// Whether steel plates are on the sides of the hips and of the ridge where those meet, and on
/// the heads of the posts under them: of a timber hip roof. Over a gable the rafters lie on the
/// beam under the ridge, and steel is welded.
fn plated(s: &Shape, kind: RafterKind) -> bool {
    kind == RafterKind::Timber && s.hipped()
}

/// The concrete at the ridge of a gable: right under it all along, or beside it.
fn at_ridge(s: &Shape, kind: RafterKind, direct: f64) -> UnderRidge {
    let mut out = UnderRidge::default();
    if kind == RafterKind::Steel {
        let over = |r: &Top| {
            let under = beams_under(s, *r, true, ROUND_MM);
            under.map(|u| u.top - r.z).reduce(f64::max)
        };
        out.posts = s.ridges.iter().filter_map(over).reduce(f64::max);
        return out;
    }
    let Some(r) = s.ridges.first().copied().filter(|_| !s.hipped()) else {
        return out;
    };
    let on = s.under.iter().filter(|u| {
        let gap = r.z - u.top;
        let near = (u.pos - r.pos).abs() <= UNDER_RIDGE_MM;
        let whole = u.lo <= r.lo + 1.0 && u.hi >= r.hi - 1.0;
        u.along_x == r.along_x && near && whole && gap > -60.0 && gap <= direct
    });
    out.on = on
        .map(|u| u.top)
        .fold(None, |a, z| Some(a.map_or(z, |b: f64| b.max(z))));
    let far = |l: &Line| s.faces[l.face].deep - l.t;
    let by = lines(s, direct, kind)
        .iter()
        .filter(|l| l.direct)
        .map(far)
        .fold(f64::MAX, f64::min);
    out.by = Some(by).filter(|far| out.on.is_none() && *far < PLATES_MM);
    out
}

/// Tells the slopes what the tops of their rafters keep clear of: the heads of the posts that can
/// stand nowhere else, whether they are taken or not, and, over a house with wings, where legs of
/// timber meet, by as much as `rooms` say; and what of the concrete is at the ridge of a gable.
pub fn keep_clear(s: &mut Shape, kind: RafterKind, direct: f64, rooms: Rooms) {
    s.at_ridge = at_ridge(s, kind, direct);
    if !s.hipped() {
        return;
    }
    let plates = plated(s, kind);
    let on_ridge = |r: &Top| -> Vec<f64> {
        let under = beams_under(s, *r, false, direct).filter(|_| plates);
        under.map(|u| u.pos).collect()
    };
    let on_ridges: Vec<Vec<f64>> = s.ridges.iter().map(on_ridge).collect();
    let all = under_hips(s, direct, kind);
    let of = |c: &Crease| -> Vec<f64> {
        let stood = standing(on_crease(s, &all, c)).into_iter();
        stood.filter(|l| !l.direct).map(|l| l.t).collect()
    };
    let on_creases: Vec<Vec<f64>> = s.creases.iter().map(of).collect();
    if !s.whole {
        s.posts = Posts {
            ridges: on_ridges,
            creases: on_creases,
            plates,
            rooms,
        };
        return;
    }
    let mut on_hips: Vec<f64> = on_creases.into_iter().flatten().collect();
    on_hips.sort_by(f64::total_cmp);
    on_hips.dedup();
    let r = s.ridges.first().map(|r| r.along_x);
    for f in &mut s.faces {
        if r == Some(f.along_x) {
            f.keep.ridge = on_ridges.first().cloned().unwrap_or_default();
        }
        f.keep.hips.clone_from(&on_hips);
        f.keep.plates = plates;
    }
}

/// A post under a ridge: which one, how far along it, and how high the concrete there is; or the
/// beam it stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnderTop {
    pub ridge: usize,
    pub at: f64,
    pub top: f64,
    pub girder: Option<Girder>,
}

/// Where posts stand under the ridges ([`under_one`]).
pub fn under_ridge(s: &Shape, step: f64, plan: &Plan) -> Vec<UnderTop> {
    let of = |(ridge, r): (usize, &Top)| {
        let own = under_one(s, *r, step, plan).into_iter();
        own.map(move |(at, top)| UnderTop {
            ridge,
            at,
            top,
            girder: None,
        })
    };
    s.ridges.iter().enumerate().flat_map(of).collect()
}

/// Where posts stand under a ridge: how far along it and how high the concrete there is. Beams
/// that cross under it get one each; a beam that runs under it one near both its ends and as many
/// between them as leave no more than `step` from each to the next, clear of the rafters that
/// come to the sides of the ridge.
fn under_one(s: &Shape, r: Top, step: f64, plan: &Plan) -> Vec<(f64, f64)> {
    let kind = if plan.whole.is_some() {
        RafterKind::Timber
    } else {
        RafterKind::Steel
    };
    // Concrete right beside it leaves a beam no room: the rafters lie on that.
    const DEEP_MM: f64 = 700.0;
    let beside = |u: &&Under| {
        let (off, over) = ((u.pos - r.pos).abs(), r.z - u.top);
        let near = off < u.wide / 2.0 + BESIDE_RIDGE_MM && u.lo < r.hi && u.hi > r.lo;
        u.along_x == r.along_x && near && over < DEEP_MM
    };
    // On what is right under it steel stands by posts as short as that leaves them.
    let short = kind == RafterKind::Steel;
    let under = beams_under(s, r, true, ROUND_MM).next().is_some();
    if !(short && under) && s.under.iter().any(|u| beside(&u)) {
        return Vec::new();
    }
    let direct = if short { ROUND_MM } else { plan.direct };
    let clear = [false, true].map(|high| clear_of_end(s, r, high));
    let mut all: Vec<(f64, f64)> = Vec::new();
    let tight = plated(s, kind);
    // The rafters that end at its sides.
    let tops: Vec<f64> = if tight {
        let least = if s.whole { f64::MAX } else { plan.least_jack };
        let mut own = s.places(plan.spacing, least).swap_remove(r.faces[0]);
        own.retain(|v| *v >= r.lo - 1.0 && *v <= r.hi + 1.0);
        own
    } else {
        Vec::new()
    };
    for u in beams_under(s, r, true, direct) {
        let (lo, hi) = (
            (r.lo + clear[0]).max(u.lo + LAST_MM),
            (r.hi - clear[1]).min(u.hi - LAST_MM),
        );
        if hi < lo {
            continue;
        }
        if tight {
            let mut can = vec![lo, hi];
            can.extend(tops.windows(2).map(|w| (w[0] + w[1]) / 2.0));
            let free = |p: &f64| tops.iter().all(|s| (s - p).abs() >= CLEAR_MM - 1.0);
            can.retain(|p| *p >= lo && *p <= hi && free(p));
            can.sort_by(f64::total_cmp);
            can.retain(|p| !blocked(s, &r, *p, u.top));
            all.extend(evenly(&can, step).into_iter().map(|i| (can[i], u.top)));
            continue;
        }
        let bays = ((hi - lo) / step - 1e-6).ceil().max(0.0) as usize;
        let at = |i: usize| lo + (hi - lo) * i as f64 / bays.max(1) as f64;
        // Under a part of it there may be higher concrete.
        let own = (0..=bays).map(at).filter(|v| !blocked(s, &r, *v, u.top));
        all.extend(own.map(|v| (v, u.top)));
    }
    let across = beams_under(s, r, false, plan.direct);
    let across = across.filter(|u| !blocked(s, &r, u.pos, u.top));
    all.extend(across.map(|u| (u.pos, u.top)));
    // No post goes up from a beam where a higher one lies along the ridge.
    let under_other = |(at, top): &(f64, f64)| {
        let mut along = beams_under(s, r, true, direct);
        along.any(|a| a.top > top + 1.0 && a.lo <= *at && *at <= a.hi)
    };
    all.retain(|p| !under_other(p));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (at, top) in all {
        match out.iter_mut().find(|o| (o.0 - at).abs() < NEAR_MM) {
            // Where two beams cross the higher one is under it.
            Some(o) if (o.0 - at).abs() < 100.0 => o.1 = o.1.max(top),
            Some(_) => {}
            None => out.push((at, top)),
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// A beam that lies on two beams of concrete and bears a post: its line, the axes of the two and
/// where along it the post stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Girder {
    pub along_x: bool,
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
    pub at: f64,
    pub top: f64,
}

/// The posts at the tops of the valleys, and at that of a long hip that goes on from there, each
/// under the end of the ridge that comes there: what a valley brings up, and a hip that goes on
/// from there down, has nothing else to rest on; and under the other ends of the ridges too, where
/// `all` of them have to have one. On the concrete where that crosses under the ridge near by; else
/// on a beam from the nearest concrete on one side to the nearest on the other, the shortest there
/// is.
pub fn at_valleys(s: &Shape, plan: &Plan, all: bool) -> Vec<UnderTop> {
    let places = s.places(plan.spacing, plan.least_jack);
    let mut out: Vec<UnderTop> = Vec::new();
    let mut seen: Vec<[f64; 2]> = Vec::new();
    // The higher end of the hip that goes on from there too: of timber the two hips that meet in
    // it would else lean on each other, and pull at the valley.
    let on = |k: &usize| {
        let c = &s.creases[*k];
        all || c.valley || plan.whole.is_some() && c.from >= 0.0 && !short(s, *k)
    };
    for c in (0..s.creases.len()).filter(on).map(|k| &s.creases[k]) {
        let p = along_crease(c, c.to);
        let same = |q: &[f64; 2]| (q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1.0;
        if seen.iter().any(same) {
            continue;
        }
        seen.push(p);
        let mut ways: Vec<(f64, UnderTop)> = Vec::new();
        for (i, r) in s.ridges.iter().enumerate() {
            let ends = [(r.lo, 1.0), (r.hi, -1.0)];
            for (end, inwards) in ends {
                let q = if r.along_x {
                    [end, r.pos]
                } else {
                    [r.pos, end]
                };
                if same(&q) {
                    ways.extend(by_end(s, i, [end, inwards], plan, &places));
                }
            }
        }
        // Two such beams do not cross, nor lie side by side.
        let meets = |a: &Girder| {
            out.iter().filter_map(|o| o.girder).any(|b| {
                let over = |v: f64, g: &Girder| v > g.lo - BY_SHOE_MM && v < g.hi + BY_SHOE_MM;
                if a.along_x == b.along_x {
                    let near = (a.pos - b.pos).abs() < BY_SHOE_MM;
                    near && a.lo < b.hi + BY_SHOE_MM && b.lo < a.hi + BY_SHOE_MM
                } else {
                    over(b.pos, a) && over(a.pos, &b)
                }
            })
        };
        // Nor does one come to where another post stands on the concrete.
        let stands = |o: &UnderTop| {
            let r = &s.ridges[o.ridge];
            if r.along_x {
                [o.at, r.pos]
            } else {
                [r.pos, o.at]
            }
        };
        let by_post = |w: &UnderTop| {
            out.iter().any(|o| match (&w.girder, &o.girder) {
                (Some(g), None) => is_beside(g, stands(o)),
                (None, Some(g)) => is_beside(g, stands(w)),
                _ => false,
            })
        };
        ways.retain(|w| !by_post(&w.1) && !w.1.girder.as_ref().is_some_and(meets));
        let best = ways.iter().min_by(|a, b| a.0.total_cmp(&b.0));
        // One near both ends of a short ridge is enough for them.
        let there = |w: &UnderTop| {
            let near = |o: &UnderTop| o.ridge == w.ridge && (o.at - w.at).abs() < NEAR_MM;
            out.iter().any(near)
        };
        let next = best.map(|w| w.1).filter(|w| !there(w));
        out.extend(next);
    }
    out
}

/// Whether a post from the concrete at `from` up to a ridge would go through other concrete, or
/// right beside it.
fn blocked(s: &Shape, r: &Top, at: f64, from: f64) -> bool {
    const CLEAR_MM: f64 = 70.0;
    let p = if r.along_x { [at, r.pos] } else { [r.pos, at] };
    s.under.iter().filter(|u| u.top > from + 1.0).any(|u| {
        let (across, along) = if u.along_x {
            (p[1], p[0])
        } else {
            (p[0], p[1])
        };
        let far = CLEAR_MM + u.wide / 2.0;
        let over = u.top - u.high < r.z;
        over && (across - u.pos).abs() < far && along > u.lo - far && along < u.hi + far
    })
}

/// Whether a place on the concrete is so near to a corner of the walls that the shoe of a timber
/// beam there would be in the way of the hip or of the valley that goes out over that corner.
fn by_foot(s: &Shape, e: [f64; 2]) -> bool {
    const APART_MM: f64 = 290.0;
    let feet = s.creases.iter().filter(|c| c.from < 0.0);
    let mut far = feet.map(|c| [0, 1].map(|k| (e[k] - c.corner[k]).abs()));
    far.any(|d| d[0] < APART_MM && d[1] < APART_MM)
}

/// Whether the concrete at a place bears a post under a ridge near by, or the foot of a valley:
/// two shoes have no room there.
fn crowded(s: &Shape, r: &Top, along_x: bool, e: [f64; 2]) -> bool {
    const APART_MM: f64 = 330.0;
    let near = |p: [f64; 2]| {
        let d = [e[0] - p[0], e[1] - p[1]];
        d[0].abs() < APART_MM && d[1].abs() < APART_MM
    };
    let feet = s.creases.iter().filter(|c| c.from < 0.0);
    let mut feet = feet.map(|c| c.corner);
    // Under the ridge it runs along itself they stand on it.
    let others = s.ridges.iter().filter(|o| *o != r || r.along_x != along_x);
    let mut posts = others.flat_map(|o| {
        let under = s.under.iter().filter(|u| u.along_x != o.along_x);
        let here = under.filter(|u| u.lo <= o.pos && o.pos <= u.hi);
        let here = here.filter(|u| u.top < r.z && o.lo <= u.pos && u.pos <= o.hi);
        here.map(|u| {
            if o.along_x {
                [u.pos, o.pos]
            } else {
                [o.pos, u.pos]
            }
        })
    });
    feet.any(near) || posts.any(near)
}

/// Whether a beam that ends at `pos` on the wall of a slope leaves one rafter alone on the plate
/// between its shoe and that of the next hip or valley, and that no room for an angle and a stud:
/// `own` are the places of the rafters there.
fn pinched(s: &Shape, f: &Face, own: &[f64], pos: f64) -> bool {
    /// So much of the wall the two shoes take from their axes, and half of the widest rafter.
    const SHOE_MM: f64 = 175.0;
    const FOOT_MM: f64 = 210.0;
    const HALF_MM: f64 = 50.0;
    /// An angle beside it, and a stud with its washer, each clear of all else.
    const ANGLE_MM: f64 = 85.0;
    const STUD_MM: f64 = 70.0;
    let k = usize::from(!f.along_x);
    let corners = s.creases.iter().filter(|c| c.from < 0.0);
    let mut corners = corners.filter(|c| (c.corner[1 - k] - f.foot).abs() < 1.0);
    corners.any(|c| {
        let far = |v: f64| (v - pos) * (c.corner[k] - pos).signum();
        let all = (c.corner[k] - pos).abs();
        let mut between = own.iter().map(|v| far(*v)).filter(|d| *d > 0.0 && *d < all);
        let (Some(at), None) = (between.next(), between.next()) else {
            return false;
        };
        let (a, b) = (at - SHOE_MM - HALF_MM, all - at - FOOT_MM - HALF_MM);
        a.max(b) < ANGLE_MM + STUD_MM && (a.min(b) < STUD_MM || a.max(b) < ANGLE_MM)
    })
}

/// Where a post may stand under the end of the ridge number `i`, from the best place on, each
/// with what is against it.
fn by_end(
    s: &Shape,
    i: usize,
    [end, inwards]: [f64; 2],
    plan: &Plan,
    places: &[Vec<f64>],
) -> Vec<(f64, UnderTop)> {
    /// So much of a post is left over the concrete at the least.
    const HIGH_MM: f64 = 400.0;
    /// The head of a steel one keeps clear of the hip and of the valley at the end of the ridge;
    /// that of a timber one of the first rafter, and of the plates between that and the end.
    const STEEL_MM: f64 = 250.0;
    /// Farther from the end than this concrete is no help; steel may stand on one that is a little
    /// nearer than a beam would be.
    const FAR_MM: f64 = 700.0;
    const NEAR_STEEL_MM: f64 = 245.0;
    /// A beam lies clear of the concrete along it, and over the wall of the house it comes out
    /// between two rafters.
    const BESIDE_MM: f64 = 100.0;
    const RAFTER_MM: f64 = 140.0;
    /// One of timber lies between two plates on the wall, and those go on under the angles of the
    /// rafters.
    const ON_WALL_MM: f64 = 230.0;
    let r = s.ridges[i];
    let low = |u: &&Under| u.top < r.z - HIGH_MM;
    let timber = plan.whole.is_some();
    let mut tops: Vec<f64> = places[r.faces[0]]
        .iter()
        .map(|v| (v - end) * inwards)
        .filter(|d| *d > 1.0)
        .collect();
    tops.sort_by(f64::total_cmp);
    let out = match tops.first() {
        Some(d) if timber => d + CLEAR_MM,
        Some(d) if *d < STEEL_MM + RAFTER_MM => d + RAFTER_MM + 10.0,
        _ => STEEL_MM,
    };
    let put = |far: f64, top: f64, girder: Option<Girder>| UnderTop {
        ridge: i,
        at: end + inwards * far,
        top,
        girder,
    };
    let free = |far: f64| !timber || tops.iter().all(|d| (d - far).abs() >= CLEAR_MM - 1.0);
    // A short ridge ends before that.
    let long = r.hi - r.lo - clear_of_end(s, r, inwards > 0.0);
    // Concrete that crosses under it, or goes along right under it.
    let mut all: Vec<(f64, UnderTop)> = Vec::new();
    for u in s.under.iter().filter(low) {
        let here = u.lo - 1.0 <= r.pos && r.pos <= u.hi + 1.0;
        let far = (u.pos - end) * inwards;
        let nearest = if timber { out - 1.0 } else { NEAR_STEEL_MM };
        let near = u.along_x != r.along_x && here && far >= nearest && far <= FAR_MM.min(long);
        if near && free(far) && !blocked(s, &r, u.pos, u.top) {
            all.push((far / 1000.0, put(far, u.top, None)));
        }
    }
    // Steel stands by short posts on what is right under it too.
    let (aside, gap) = if timber {
        (UNDER_RIDGE_MM, plan.direct)
    } else {
        (UNDER_STEEL_MM, ROUND_MM)
    };
    for u in s.under.iter().filter(|u| u.along_x == r.along_x) {
        let at = end + inwards * out;
        let on = at > u.lo + LAST_MM && at < u.hi - LAST_MM;
        let under = (u.pos - r.pos).abs() <= aside && r.z - u.top > gap;
        if on && under && out <= long && !blocked(s, &r, at, u.top) {
            all.push((out / 1000.0, put(out, u.top, None)));
        }
    }
    // A beam of timber lies in the middle between two rafters, the first ones or the next, or as
    // near to one of them as there is room.
    let bays = tops
        .windows(2)
        .filter(|w| timber && (w[0] + w[1]) / 2.0 >= out);
    let mut outs: Vec<(f64, f64)> = Vec::new();
    for (n, w) in bays.take(2).enumerate() {
        const ASIDE: f64 = 0.1;
        let (mid, number) = ((w[0] + w[1]) / 2.0, 0.5 * n as f64);
        outs.push((mid, number));
        let aside = [w[0] + ON_WALL_MM + 5.0, w[1] - ON_WALL_MM - 5.0];
        if aside[0] < aside[1] {
            outs.extend(aside.map(|v| (v, number + ASIDE)));
        }
    }
    if outs.is_empty() {
        outs.push((out, 0.0));
    }
    if !timber {
        // Farther from the end, clear of the rafters on the ridge, only where it has no place there.
        const STEP_MM: f64 = 50.0;
        let farther = (1..).map(|k| (out + STEP_MM * f64::from(k), f64::from(k)));
        let farther = farther.take_while(|(far, _)| *far <= FAR_MM);
        let clear = |far: f64| tops.iter().all(|d| (d - far).abs() > RAFTER_MM);
        outs.extend(farther.filter(|(far, _)| clear(*far)));
    }
    let near = if timber { ON_WALL_MM } else { RAFTER_MM };
    let lowest = s.under.iter().map(|u| u.top).fold(f64::MAX, f64::min);
    let ways = outs.into_iter();
    let ways = ways.flat_map(|(out, more)| [true, false].map(|along_x| (more, out, along_x)));
    let mut nearest = if all.is_empty() { f64::MAX } else { 0.0 };
    for (more, out, along_x) in ways {
        let at = end + inwards * out;
        if !timber && more > nearest {
            break;
        }
        if blocked(s, &r, at, lowest) || out > long {
            continue;
        }
        let p = if r.along_x { [at, r.pos] } else { [r.pos, at] };
        let (pos, along) = if along_x { (p[1], p[0]) } else { (p[0], p[1]) };
        let across = s.under.iter().filter(low).filter(|u| u.along_x != along_x);
        let across = across.filter(|u| pos >= u.lo - 1.0 && pos <= u.hi + 1.0);
        let first = across.clone().filter(|u| u.pos <= along);
        let last = across.filter(|u| u.pos >= along);
        let by = |a: &&Under, b: &&Under| a.pos.total_cmp(&b.pos).then(a.top.total_cmp(&b.top));
        let (Some(a), Some(b)) = (first.max_by(by), last.min_by(by)) else {
            continue;
        };
        // Right over the concrete there is nothing for it to go across.
        const LEAST_MM: f64 = 400.0;
        if b.pos - a.pos < LEAST_MM {
            continue;
        }
        let beside = s.under.iter().filter(low).any(|u| {
            let near = (u.pos - pos).abs() < u.wide / 2.0 + BESIDE_MM;
            u.along_x == along_x && near && u.lo < b.pos && u.hi > a.pos
        });
        let rafter = [a.pos, b.pos].iter().any(|end| {
            let over = s
                .faces
                .iter()
                .zip(places)
                .filter(|(f, _)| f.along_x != along_x);
            let mut over = over.filter(|(f, _)| (f.foot - end).abs() < 1.0);
            // And those that rest on a beam inside the house it ends on.
            const ON_IT_MM: f64 = 60.0;
            let mut inside = plan.lines.iter().filter(|l| {
                let f = &s.faces[l.face];
                let at = f.foot + f.inwards * l.t;
                l.direct && f.along_x != along_x && (at - end).abs() < ON_IT_MM
            });
            over.any(|(_, v)| v.iter().any(|r| (r - pos).abs() < near))
                || inside.any(|l| {
                    let own = places[l.face].iter();
                    let mut own = own.filter(|r| (*r - pos).abs() < near);
                    own.any(|r| crosses(s, l.face, *r, l))
                })
        });
        // Between its shoe and that of a hip or a valley a rafter alone needs a stud beside it.
        let pinched = [a.pos, b.pos].iter().any(|end| {
            let over = s.faces.iter().zip(places);
            let mut over = over.filter(|(f, _)| f.along_x != along_x && (f.foot - end).abs() < 1.0);
            timber && over.any(|(f, v)| pinched(s, f, v, pos))
        });
        // Nor does it go under a hip or a valley where that is low; a deep one would need more.
        const UNDER_LEG_MM: f64 = 450.0;
        const DEEP_MM: f64 = 150.0;
        let under = |least: f64| {
            s.creases.iter().any(|c| {
                let k = usize::from(along_x);
                let t = (pos - c.corner[k]) * c.way[k];
                let there = c.corner[1 - k] + c.way[1 - k] * t;
                let f = &s.faces[c.faces[0]];
                let on = there > a.pos - ON_WALL_MM && there < b.pos + ON_WALL_MM;
                on && t >= c.from && t <= c.to && f.z + f.rise(t) - a.top < least
            })
        };
        let low = under(UNDER_LEG_MM);
        // The bolts of the post in it keep clear of its shoes.
        let by_shoe = timber && (along - a.pos).min(b.pos - along) < BY_SHOE_MM;
        let ends = [a.pos, b.pos].map(|s| if along_x { [s, pos] } else { [pos, s] });
        let by_foot = timber && ends.iter().any(|e| by_foot(s, *e));
        let no = beside || rafter || by_shoe || pinched || low || by_foot;
        if (a.top - b.top).abs() > 1.0 || no {
            continue;
        }
        let g = Girder {
            along_x,
            pos,
            lo: a.pos,
            hi: b.pos,
            at: along,
            top: a.top,
        };
        // Any concrete right there is better than a beam; of two that which bends less, and that
        // whose ends keep clear of the posts under the ridges and of the feet of the valleys.
        let (long, a) = (g.hi - g.lo, g.at - g.lo);
        let bends = (a * (long - a) / long + 0.1 * long) / 1000.0;
        let crowded = ends.iter().any(|e| crowded(s, &r, along_x, *e));
        nearest = nearest.min(more);
        let more = if crowded { 10.0 } else { 0.0 } + more;
        let more = if timber && under(UNDER_LEG_MM + DEEP_MM) {
            more + 3.0
        } else {
            more
        };
        all.push((1.0 + bends + more, put(out, g.top, Some(g))));
    }
    all
}

/// How the feet of the rafters are held along them: they stay where they are; they give as much
/// as what holds them does, those between hips altogether; the same in the wind; or they slide,
/// as those of a beam on two supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feet {
    Held,
    Give,
    Blown,
    Slide,
}

/// What is tried: the lines that get purlins on posts, and posts under the ridge.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub lines: Vec<Line>,
    /// Those the hips and the valleys rest on.
    pub hips: Vec<Line>,
    pub direct: f64,
    pub ridge_posts: Vec<UnderTop>,
    /// No post under a hip is nearer than that to where it bends.
    pub hip_clear: f64,
    /// The longest piece of a timber beam: those that need more end on posts. Steel is welded.
    pub whole: Option<f64>,
    pub spacing: f64,
    pub least_jack: f64,
    /// The farthest between the posts under a purlin.
    pub post_step: f64,
    pub gives: Gives,
}

impl Plan {
    /// Whether a post under a hip would be nearer than `far` to where that bends, as `s` has it.
    pub fn posts_by_bend(&self, s: &Shape, far: f64) -> bool {
        let Some((_, to)) = s.faces[0].band.filter(|_| s.hipped()) else {
            return false;
        };
        self.hips
            .iter()
            .any(|l| !l.direct && (l.t - to).abs() < far)
    }
}

/// How much of the room it needs the head of a post under a hip or a valley has there, `post` in
/// from the walls, beside the rafters that end on that: at the free ones of its stops.
fn room_beside(c: &Crease, stops: &[(f64, Stop)], post: f64) -> f64 {
    let ends = stops.iter().filter(|x| x.0 > 0.0 && x.1 == Stop::Free);
    let of = |t: f64| beside(if c.valley { 2.0 * post - t } else { t }, post);
    ends.map(|x| of(x.0)).fold(1.0, f64::min)
}

/// Those of `lines` that come to a hip or a valley.
fn on_crease(s: &Shape, lines: &[Line], c: &Crease) -> Vec<Line> {
    let here = |l: &&Line| {
        let k = usize::from(!s.faces[l.face].along_x);
        let at = along_crease(c, l.t)[k];
        // Where others meet it there is no room for a post, nor need of one.
        let on = if s.whole {
            l.t >= c.from && l.t <= c.to + 1.0
        } else {
            l.t >= c.from.max(-HIP_PLATES_MM) + HIP_PLATES_MM && l.t <= c.to - HIP_PLATES_MM
        };
        let ends = (l.lo - at).abs() < 2.0 || (l.hi - at).abs() < 2.0;
        c.faces.contains(&l.face) && on && ends
    };
    lines.iter().filter(here).copied().collect()
}

/// Those of the lines under a hip it stands on: the one next to its top first; another right
/// beside that would only pry at it.
fn standing(mut under: Vec<Line>) -> Vec<Line> {
    const APART_MM: f64 = 1200.0;
    under.sort_by(|a, b| b.t.total_cmp(&a.t).then(b.top.total_cmp(&a.top)));
    let mut out: Vec<Line> = Vec::new();
    for l in under {
        if out.last().is_none_or(|o| o.t - l.t >= APART_MM) {
            out.push(l);
        }
    }
    out
}

/// Whether what lies on a line comes to a hip, or to a valley.
fn ends_on_hip(s: &Shape, l: &Line) -> bool {
    on_a_crease(s, l.face, l.lo, l.t) || on_a_crease(s, l.face, l.hi, l.t)
}

/// A member of the scheme.
#[derive(Clone, Debug)]
pub struct Stick {
    pub kind: PartKind,
    /// Which hip or valley it is, or which ridge, or beam under a post, by their places.
    pub on: usize,
    pub face: Option<usize>,
    /// Its place along the eaves, for a rafter.
    pub s: f64,
    pub nodes: Vec<usize>,
    /// How far in each of them is.
    pub at: Vec<f64>,
    /// What each of them is.
    pub stops: Vec<Stop>,
    /// Where it bends: which of them lie on the line where the slope changes.
    pub bends: Vec<usize>,
    pub bars: Vec<usize>,
    /// The hinges at its ends.
    pub links: [Option<usize>; 2],
    /// Whether it ends in the middle of the head of a post, where another one goes on.
    pub butts: [bool; 2],
    /// The strip of the roof it carries, mm, and what part of it hangs beyond a gable.
    pub wide: f64,
    pub hangs: f64,
    /// The eaves of a gable beside it pull up at it: with a part of its load gone it is still
    /// made like the others.
    pub eased: bool,
}

impl Stick {
    /// Whether a support is so close to the end of it these two joints are at that it would pry up
    /// what it leans on there: its top, or its foot on a valley.
    fn pries(&self, joints: &[usize; 2]) -> bool {
        let slopes = matches!(
            self.kind,
            PartKind::Rafter | PartKind::Edge | PartKind::Jack | PartKind::Hip | PartKind::Valley
        );
        let near = |k: Option<usize>, end: Option<&f64>| {
            let (Some(k), Some(end)) = (k, end) else {
                return false;
            };
            slopes && (end - self.at[k]).abs() < rules().layout.lever_mm
        };
        let foot = self.nodes.first().is_some_and(|j| joints.contains(j));
        if foot && self.stops.first() == Some(&Stop::Hung) {
            let next = (1..self.stops.len()).find(|k| self.stops[*k].holds());
            return near(next, self.at.first());
        }
        let last = self.stops.iter().rposition(|s| s.holds());
        near(last.filter(|k| *k > 0), self.at.last())
    }
}

/// What a joint of a member is to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Free,
    /// The plate on the concrete under the eaves, or a high wall.
    Plate,
    /// A concrete beam right under it.
    Beam,
    Purlin,
    /// A post under a hip, a purlin or the ridge.
    Post,
    /// The line where the slope changes, with nothing under it.
    Break,
    /// Its upper end leans on another member.
    Top,
    /// Its lower end hangs at the side of a valley, or in the joint at the top of one.
    Hung,
}

impl Stop {
    pub fn holds(self) -> bool {
        matches!(
            self,
            Stop::Plate | Stop::Beam | Stop::Purlin | Stop::Post | Stop::Hung
        )
    }
}

/// The scheme without sections and the members in it.
pub struct Net {
    pub joints: Vec<V3>,
    /// The bars by their joints, with the member they are of and whether they are a hinge.
    pub bars: Vec<([usize; 2], usize, bool)>,
    pub sticks: Vec<Stick>,
    /// What holds the joints, and how what holds the feet gives way, N/mm along X and Y: with
    /// nothing at all it slides.
    held: BTreeMap<usize, [bool; 6]>,
    gives: BTreeMap<usize, [Option<f64>; 2]>,
    /// How the tops of rafters and hips give way.
    tops: Gives,
    /// What lies beside the last rafters of the slopes of a hip roof: the corners of its eaves,
    /// and the narrow ends of slopes at the top of a valley.
    beside: Vec<Piece>,
    /// The posts that stand on beams of the frame itself, with these.
    pub on_girders: BTreeMap<usize, usize>,
}

/// A piece of a slope no rafter carries, for it is beyond the strip of the last one there: it
/// lies on the hip or the valley the slope ends at.
#[derive(Clone, Copy, Debug)]
struct Piece {
    /// The hip or the valley, and from where to where on it, by how far in that is.
    on: usize,
    from: f64,
    to: f64,
    /// The slope, and from where to where along its eaves.
    face: usize,
    lo: f64,
    hi: f64,
}

impl Piece {
    /// What of it is beyond the walls and what is over the house: so much by the plan, around a
    /// place so far along the eaves and so far in.
    fn parts(&self, f: &Face) -> [([f64; 2], f64); 2] {
        let area = f.between(self.lo, self.hi);
        let mid = (self.lo + self.hi) / 2.0;
        let (low, top) = (f.low(mid), f.top(mid));
        let out = [mid, (low.min(0.0) + top.min(0.0)) / 2.0];
        let house = [mid, (low.max(0.0) + top.max(0.0)) / 2.0];
        [(out, area[0]), (house, area[1])]
    }
}

struct Builder<'a> {
    s: &'a Shape,
    plan: &'a Plan,
    /// Which of the lines of the plan its rafters rest on.
    taken: Vec<bool>,
    n: Net,
}

impl Builder<'_> {
    fn joint(&mut self, v: V3) -> usize {
        self.n.joints.push(v);
        self.n.joints.len() - 1
    }

    fn hold(&mut self, joint: usize, what: [bool; 6]) {
        let h = self.n.held.entry(joint).or_insert([false; 6]);
        for (a, b) in h.iter_mut().zip(what) {
            *a |= b;
        }
    }

    fn give(&mut self, joint: usize, axis: usize, kn_mm: f64) {
        self.n.gives.entry(joint).or_insert([None; 2])[axis] = Some(kn_mm * 1000.0);
    }

    fn bar(&mut self, a: usize, b: usize, stick: usize, link: bool) -> usize {
        self.n.bars.push(([a, b], stick, link));
        let bar = self.n.bars.len() - 1;
        debug_assert!(
            !link || self.n.length(bar) < 2.0 * LINK_MM,
            "a hinge has no length"
        );
        bar
    }

    /// The bars along a member between its joints; `to` is the joint it is hinged to at its end.
    fn string(&mut self, mut x: Stick, to: Option<usize>, from: Option<usize>) -> usize {
        let i = self.n.sticks.len();
        for w in x.nodes.clone().windows(2) {
            let b = self.bar(w[0], w[1], i, false);
            x.bars.push(b);
        }
        if let Some(j) = from {
            x.links[0] = Some(self.bar(j, x.nodes[0], i, true));
        }
        if let Some(j) = to {
            x.links[1] = Some(self.bar(x.nodes[x.nodes.len() - 1], j, i, true));
        }
        self.n.sticks.push(x);
        i
    }

    /// The bars of a level beam that lies on posts: in one piece, or in as many as leave none
    /// longer than there is, each from post to post; the next one hangs on a hinge at the end of
    /// the one before.
    fn beam(&mut self, x: Stick, [first, last]: [Option<usize>; 2]) {
        let cuts = match self.plan.whole {
            Some(most) => cut_on_posts(&x.at, &x.stops, most),
            None => Vec::new(),
        };
        let (mut from, mut before) = (0, None);
        let end = x.nodes.len() - 1;
        for to in cuts.iter().copied().chain([end]) {
            let mut q = Stick {
                nodes: x.nodes[from..=to].to_vec(),
                at: x.at[from..=to].to_vec(),
                stops: x.stops[from..=to].to_vec(),
                butts: [before.is_some(), to + 1 < x.nodes.len()],
                ..x.clone()
            };
            if before.is_some() {
                let [a, b] = [q.nodes[0], q.nodes[1]].map(|j| self.n.joints[j]);
                q.nodes[0] = self.joint(short_of(b, a, LINK_MM));
            }
            let to_last = last.filter(|_| to == end);
            self.string(q, to_last, before.or(first.filter(|_| from == 0)));
            (from, before) = (to, Some(x.nodes[to]));
        }
    }

    fn stick(kind: PartKind) -> Stick {
        Stick {
            kind,
            on: 0,
            face: None,
            s: 0.0,
            nodes: Vec::new(),
            at: Vec::new(),
            stops: Vec::new(),
            bends: Vec::new(),
            bars: Vec::new(),
            links: [None; 2],
            butts: [false; 2],
            wide: 0.0,
            hangs: 0.0,
            eased: false,
        }
    }
}

/// The first and the last of the places `at`, one after another, and as few of those between them
/// as leave no more than `step` from each to the next, as even as they can be.
fn evenly(at: &[f64], step: f64) -> Vec<usize> {
    let Some(last) = at.len().checked_sub(1) else {
        return Vec::new();
    };
    // The way there that leaves the least wide bay, then the least sum of their squares.
    let mut ways: Vec<Option<([f64; 2], Vec<usize>)>> = vec![None; at.len()];
    ways[0] = Some(([0.0; 2], vec![0]));
    // Where places are farther apart than a step that is all the way there is.
    let widest = at.windows(2).map(|w| w[1] - w[0]).fold(step, f64::max);
    loop {
        if let Some((wide, way)) = &ways[last] {
            if wide[0] <= widest + 1e-6 {
                return way.clone();
            }
        }
        let mut next = vec![None; at.len()];
        for i in 1..at.len() {
            let mut best: Option<([f64; 2], usize)> = None;
            for (j, way) in ways.iter().enumerate().take(i) {
                let Some((wide, _)) = way else { continue };
                let bay = at[i] - at[j];
                let here = [wide[0].max(bay), wide[1] + bay * bay];
                let less = |b: &([f64; 2], usize)| {
                    here[0] < b.0[0] - 1e-6 || here[0] < b.0[0] + 1e-6 && here[1] < b.0[1] - 1e-6
                };
                if best.as_ref().is_none_or(less) {
                    best = Some((here, j));
                }
            }
            next[i] = best.map(|(wide, j)| {
                let mut way = ways[j].as_ref().map_or_else(Vec::new, |w| w.1.clone());
                way.push(i);
                (wide, way)
            });
        }
        ways = next;
    }
}

/// At which of its joints a beam is cut so that no piece of it is longer than `most`: at posts,
/// with two of them or more under every piece, as few cuts as will do and the longest piece as
/// short as it gets. Nowhere if its posts are too far apart for that.
fn cut_on_posts(at: &[f64], stops: &[Stop], most: f64) -> Vec<usize> {
    let last = at.len() - 1;
    let posts: Vec<usize> = (0..=last).filter(|i| stops[*i] == Stop::Post).collect();
    if at[last] - at[0] <= most || posts.len() < 3 {
        return Vec::new();
    }
    // For each post but the first and the last one: the pieces before it, the longest of them,
    // and the cut before.
    let mut best: Vec<Option<(u32, f64, usize)>> = vec![None; posts.len()];
    let n = posts.len() - 1;
    for k in 1..=n {
        let end = if k == n { last } else { posts[k] };
        let whole = (at[end] - at[0] <= most).then(|| (1, at[end] - at[0], 0));
        let mut mine = whole;
        for before in 1..k {
            let long = at[end] - at[posts[before]];
            let Some((pieces, longest, _)) = best[before].filter(|_| long <= most) else {
                continue;
            };
            let next = (pieces + 1, longest.max(long), before);
            let less = |b: (u32, f64, usize)| next.0 < b.0 || next.0 == b.0 && next.1 < b.1 - 1.0;
            if mine.is_none_or(less) {
                mine = Some(next);
            }
        }
        best[k] = mine;
    }
    let mut out = Vec::new();
    let mut k = n;
    while let Some((_, _, before)) = best[k].filter(|b| b.2 > 0) {
        out.insert(0, posts[before]);
        k = before;
    }
    out
}

/// The point `by` before `b` on the way from `a`.
fn short_of(a: V3, b: V3, by: f64) -> V3 {
    let d = [0, 1, 2].map(|k| b[k] - a[k]);
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    [0, 1, 2].map(|k| b[k] - d[k] / l * by)
}

/// Which of the joints of a member, so far in, it bends at: those on the line where the band
/// along the eaves ends, whatever else is there.
fn bends(band: Option<(f64, f64)>, at: &[f64]) -> Vec<usize> {
    let on = |t: f64| band.is_some_and(|b| (t - b.1).abs() < 2.0);
    (1..at.len().saturating_sub(1))
        .filter(|k| on(at[*k]))
        .collect()
}

/// Sorted, without those nearer to each other than 2 mm; the first of them stays.
fn apart(mut v: Vec<(f64, Stop)>) -> Vec<(f64, Stop)> {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, Stop)> = Vec::new();
    for x in v {
        match out.last_mut() {
            Some(o) if x.0 - o.0 < 2.0 => {
                if !o.1.holds() && o.1 != Stop::Top {
                    o.1 = x.1;
                }
            }
            _ => out.push(x),
        }
    }
    out
}

/// With a joint in the middle of every long way between two others.
fn with_middles(v: Vec<(f64, Stop)>) -> Vec<(f64, Stop)> {
    let mut out: Vec<(f64, Stop)> = Vec::new();
    for x in v {
        if let Some(o) = out.last().copied() {
            if x.0 - o.0 > MIDDLE_MM {
                out.push(((x.0 + o.0) / 2.0, Stop::Free));
            }
        }
        out.push(x);
    }
    out
}

/// Whether a rafter of the slope number `i` rests on a line at `s` along the eaves.
fn crosses(s: &Shape, i: usize, at: f64, l: &Line) -> bool {
    let f = &s.faces[i];
    // One that comes to the ridge may rest on concrete right beside that.
    let whole = l.direct && f.is_level(at);
    let room = if (f.hips() || !f.is_level(at)) && !whole {
        POST_CLEAR_MM
    } else {
        UNDER_RIDGE_MM
    };
    let short = l.t < f.top(at) - room || s.kind == RoofKind::Shed;
    let valley = f.low(at);
    // A short one between a valley and what is over it does without a support: the valley settles,
    // and would pry up over that what holds the other end; sooner a hip than a ridge on posts.
    const TO_RIDGE_MM: f64 = 3_000.0;
    const TO_HIP_MM: f64 = 4_500.0;
    let most = if f.is_level(at) {
        TO_RIDGE_MM
    } else {
        TO_HIP_MM
    };
    let alone = f.top(at) - valley < most;
    let beyond = valley < 0.0 || l.t > valley + POST_CLEAR_MM && !alone;
    l.face == i && l.lo - 1.0 <= at && at <= l.hi + 1.0 && short && beyond
}

/// Where the hips and the valleys beside a purlin are over its line, along that.
fn beside_line(s: &Shape, l: &Line) -> Vec<f64> {
    let k = usize::from(!s.faces[l.face].along_x);
    let own = s.creases.iter().filter(|c| c.faces.contains(&l.face));
    let own = own.filter(|c| l.t >= c.from && l.t <= c.to);
    own.map(|c| along_crease(c, l.t)[k]).collect()
}

/// No post stands nearer than that to a beam under others, nor to its end.
const BY_GIRDER_MM: f64 = 300.0;

/// Whether a beam under posts lies so near to a place in the plan that no other post has room
/// there.
fn is_beside(g: &Girder, p: [f64; 2]) -> bool {
    let (across, along) = if g.along_x {
        (p[1], p[0])
    } else {
        (p[0], p[1])
    };
    let near = along > g.lo - BY_GIRDER_MM && along < g.hi + BY_GIRDER_MM;
    near && (across - g.pos).abs() < BY_GIRDER_MM
}

/// The same of any of those beams.
fn beside_girder(plan: &Plan, p: [f64; 2]) -> bool {
    let mut all = plan.ridge_posts.iter().filter_map(|u| u.girder);
    all.any(|g| is_beside(&g, p))
}

/// The posts under the ridges on the concrete, `all`, besides those the tops of the valleys stand
/// on: one that would stand where the beam under one of these ends does without, where the ridge
/// has another near by; else it stands on that beam, clear of its shoe and of the rafters.
pub fn beside_valleys(
    s: &Shape,
    plan: &Plan,
    all: &[UnderTop],
    valleys: &[UnderTop],
) -> Vec<UnderTop> {
    const NEAR_MM: f64 = 1_000.0;
    const ALONE_MM: f64 = 500.0;
    let places = s.places(plan.spacing, plan.least_jack);
    let mut out = Vec::new();
    for p in all {
        let r = &s.ridges[p.ridge];
        let of = |o: &&UnderTop| o.ridge == p.ridge && (o.at - p.at).abs() < NEAR_MM;
        let next = valleys.iter().find(of);
        if next.is_some_and(|o| (o.at - p.at).abs() < ALONE_MM) {
            continue;
        }
        let on = valleys.iter().find_map(|v| {
            let g = v
                .girder
                .filter(|g| g.along_x == r.along_x && v.ridge == p.ridge)?;
            let end = [g.lo, g.hi]
                .into_iter()
                .find(|e| (e - p.at).abs() < BY_SHOE_MM)?;
            Some((g, end))
        });
        let Some((g, end)) = on else {
            let q = if r.along_x {
                [p.at, r.pos]
            } else {
                [r.pos, p.at]
            };
            let own = Plan {
                ridge_posts: valleys.to_vec(),
                ..plan.clone()
            };
            if next.is_none() || !beside_girder(&own, q) {
                out.push(*p);
            }
            continue;
        };
        if next.is_some() {
            continue;
        }
        let inwards = if end == g.lo { 1.0 } else { -1.0 };
        let tops = &places[r.faces[0]];
        let free = |at: &f64| {
            plan.whole.is_none() || tops.iter().all(|t| (t - at).abs() >= CLEAR_MM - 1.0)
        };
        let steps = (0..=20).map(|i| end + inwards * (BY_SHOE_MM + 25.0 * f64::from(i)));
        if let Some(at) = steps.into_iter().find(free) {
            out.push(UnderTop {
                at,
                top: g.top,
                girder: Some(Girder { at, ..g }),
                ..*p
            });
        }
    }
    out
}

/// Whether a purlin over a line, that rafters lie on at the places `on`, gets two posts far enough
/// from each other: clear of those of the hips, of the beams under others and of the ends of the
/// concrete.
fn has_two_posts(s: &Shape, plan: &Plan, l: &Line, on: &[f64]) -> bool {
    let f = &s.faces[l.face];
    let free = |v: f64| {
        let [x, y, _] = f.at(v, l.t);
        !beside_girder(plan, [x, y])
    };
    let legs = beside_line(s, l);
    let ends = [l.lo + LAST_MM, l.hi - LAST_MM];
    let (first, last) = on
        .iter()
        .fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
    let ends_on = ends.into_iter().filter(|v| *v > first && *v < last);
    let may = |v: &f64| {
        let clear = legs.iter().all(|c| (v - c).abs() >= POST_CLEAR_MM);
        clear && free(*v) && *v >= ends[0] - 1.0 && *v <= ends[1] + 1.0
    };
    let all: Vec<f64> = on.iter().copied().chain(ends_on).filter(may).collect();
    let far =
        all.iter().copied().fold(f64::MIN, f64::max) - all.iter().copied().fold(f64::MAX, f64::min);
    far >= NEAR_MM
}

impl Net {
    pub fn new(s: &Shape, plan: &Plan) -> Net {
        let places = s.places(plan.spacing, plan.least_jack);
        // One rafter alone is not worth a purlin: it does without.
        let taken = |l: &Line| {
            let on = places[l.face].iter().copied();
            let on: Vec<f64> = on.filter(|at| crosses(s, l.face, *at, l)).collect();
            l.direct || on.len() > 1 && (s.whole || has_two_posts(s, plan, l, &on))
        };
        let mut b = Builder {
            s,
            plan,
            taken: plan.lines.iter().map(taken).collect(),
            n: Net {
                joints: Vec::new(),
                bars: Vec::new(),
                sticks: Vec::new(),
                held: BTreeMap::new(),
                gives: BTreeMap::new(),
                tops: plan.gives,
                beside: Vec::new(),
                on_girders: BTreeMap::new(),
            },
        };
        let tops = b.ridges(&places);
        let hips = b.hips(&places, &tops);
        let crossed = b.rafters(&places, &tops, &hips);
        b.purlins(&crossed);
        b.n
    }

    /// The supports; those of the feet along the walls go to [`Net::springs`] where they give.
    pub fn held(&self, gives: bool) -> Vec<Held> {
        let one = |(j, h): (&usize, &[bool; 6])| {
            let mut free = *h;
            if let Some(k) = self.gives.get(j).filter(|_| gives) {
                for axis in 0..2 {
                    free[axis] &= k[axis].is_none();
                }
            }
            Held { joint: *j, free }
        };
        self.held.iter().map(one).collect()
    }

    /// What holds the feet that give.
    fn springs(&self, part: f64) -> Vec<Spring> {
        let one = |(j, k): (&usize, &[Option<f64>; 2])| Spring {
            joint: *j,
            arm: [0.0; 3],
            k: [k[0].unwrap_or(0.0) * part, k[1].unwrap_or(0.0) * part, 0.0],
        };
        self.gives.iter().map(one).collect()
    }

    /// The same in the wind. What lies on a roof with hips bears on its walls without the push of
    /// a rafter at its own foot, but the wind pushes the whole of it aside: every foot takes its
    /// part of that, or the hips would, bent sideways between the corners of the house and the
    /// ridge. Nothing but the rafters holds the ridge then.
    fn blown(&self) -> Vec<Spring> {
        let mut out = self.springs(1.0);
        for (spring, (j, k)) in out.iter_mut().zip(&self.gives) {
            let foot = self.held.contains_key(j);
            for (own, given) in spring.k.iter_mut().zip(k).take(2) {
                match foot {
                    false => *own = 0.0,
                    true if *given == Some(0.0) => *own = self.tops.rafter * 1000.0,
                    true => {}
                }
            }
        }
        out
    }

    /// The feet that are held by something that gives way.
    pub fn giving(&self) -> impl Iterator<Item = usize> + '_ {
        let foot = |j: &usize| self.held.contains_key(j);
        let holds = |k: &[Option<f64>; 2]| k.iter().flatten().any(|v| *v > 0.0);
        self.gives
            .iter()
            .filter(move |(j, k)| foot(j) && holds(k))
            .map(|(j, _)| *j)
    }

    /// The scheme with a section for each member.
    pub fn scheme(&self, of: &dyn Fn(usize) -> Bar, feet: Feet) -> Scheme {
        // The lower ends of the rafters that begin on a valley.
        let hung = |n: usize, j: usize| {
            let x = &self.sticks[n];
            let own = x.kind == PartKind::Jack && x.stops.first() == Some(&Stop::Hung);
            own && x.nodes.first() == Some(&j)
        };
        let bars = self.bars.iter().map(|(joints, stick, link)| {
            let mut b = of(*stick);
            b.joints = *joints;
            b.it *= TORSION;
            let own = self.sticks[*stick].kind;
            if matches!(own, PartKind::Rafter | PartKind::Edge | PartKind::Jack) {
                b.iz *= ASIDE;
            }
            if *link {
                b.iy *= LINK_SOFT;
                b.iz *= LINK_SOFT;
                // The nails at its top give way across it: a link of this length shifts its
                // ends by the force `12 E I / l^3`.
                let k = match own {
                    PartKind::Purlin if self.upright(*joints) => self.tops.seat,
                    _ if self.sticks[*stick].pries(joints) => self.tops.loose_top,
                    PartKind::Rafter | PartKind::Edge | PartKind::Jack => self.tops.rafter_top,
                    PartKind::Hip | PartKind::Valley => self.tops.hip_top,
                    _ => f64::MAX,
                };
                b.iy =
                    b.iy.min(k * 1000.0 * LINK_MM * LINK_MM * LINK_MM / (12.0 * b.e));
                if self.upright(*joints) && own == PartKind::Purlin {
                    b.iz = b.iy;
                }
                if joints.iter().any(|j| hung(*stick, *j)) {
                    // Along it the bent leg of the angle there gives way: a valley and a ridge
                    // that settle by unlike millimetres would else prop each other up by a short
                    // rafter, and the valley be the tie of an arch.
                    b.area = b.area.min(self.tops.hung * 1000.0 * LINK_MM / b.e);
                }
            }
            b
        });
        Scheme {
            joints: self.joints.clone(),
            held: self.held(feet != Feet::Held),
            bars: bars.collect(),
            springs: match feet {
                Feet::Held => Vec::new(),
                Feet::Give => self.springs(1.0),
                Feet::Blown => self.blown(),
                // Hardly anything, so that the frame still stands somewhere.
                Feet::Slide => self.springs(0.01),
            },
            ..Scheme::default()
        }
    }

    /// The way of a bar: how much of it goes on level, and how much up.
    pub fn way_of(&self, bar: usize) -> [f64; 2] {
        let [a, b] = self.bars[bar].0.map(|j| self.joints[j]);
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let long = (flat * flat + d[2] * d[2]).sqrt();
        [flat / long, d[2] / long]
    }

    /// What a post bears: the kind of the member, which one and at which of its joints.
    pub fn borne(&self, post: usize) -> Option<(PartKind, usize, usize)> {
        let link = self.sticks[post].links[1]?;
        let head = self.bars[link].0[1];
        let on = |k: PartKind| {
            let mut all = self.sticks.iter().enumerate().filter(|(_, x)| x.kind == k);
            all.find_map(|(n, x)| Some((k, n, x.nodes.iter().position(|j| *j == head)?)))
        };
        let of = [
            PartKind::Hip,
            PartKind::Valley,
            PartKind::Purlin,
            PartKind::Ridge,
        ];
        of.into_iter().find_map(on)
    }

    /// Whether two pieces of a beam meet on a post.
    pub fn joins(&self, post: usize) -> bool {
        let on = |(_, n, k): (PartKind, usize, usize)| {
            let x = &self.sticks[n];
            x.butts[1] && k + 1 == x.nodes.len()
        };
        self.borne(post).is_some_and(on)
    }

    /// Whether the ridge is a beam on posts, or a plate on the concrete.
    pub fn ridge_stands(&self) -> bool {
        let borne = |x: &Stick| x.stops.iter().any(|s| matches!(s, Stop::Post | Stop::Beam));
        self.sticks
            .iter()
            .any(|x| x.kind == PartKind::Ridge && borne(x))
    }

    fn upright(&self, joints: [usize; 2]) -> bool {
        let [a, b] = joints.map(|j| self.joints[j]);
        (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.01
    }

    pub fn length(&self, bar: usize) -> f64 {
        let [a, b] = self.bars[bar].0.map(|j| self.joints[j]);
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    }
}

/// The joints of each ridge by their places along it.
type Tops = Vec<Vec<(f64, usize)>>;
/// The joints of each hip and valley by how far in they are.
type Hips = Vec<Vec<(f64, usize)>>;

fn near(all: &[(f64, usize)], at: f64) -> Option<usize> {
    let best = all
        .iter()
        .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))?;
    ((best.0 - at).abs() < 3.0).then_some(best.1)
}

impl Builder<'_> {
    fn ridges(&mut self, places: &[Vec<f64>]) -> Tops {
        let mut out = Vec::new();
        for i in 0..self.s.ridges.len() {
            let own = self.ridge(i, places, &out);
            out.push(own);
        }
        out
    }

    /// The ridge board over the tops of the rafters, with its posts; where it ends at one of
    /// those `there` are already it leans on that by a hinge.
    fn ridge(&mut self, number: usize, places: &[Vec<f64>], there: &Tops) -> Vec<(f64, usize)> {
        let r = self.s.ridges[number];
        let point = |s: f64| if r.along_x { [s, r.pos] } else { [r.pos, s] };
        let meets = [r.lo, r.hi].map(|s| self.on_top(there, point(s)));
        let mut at: Vec<(f64, Stop)> = Vec::new();
        for i in r.faces {
            let (f, v) = (&self.s.faces[i], &places[i]);
            let on = v.iter().filter(|s| f.top(**s) > r.deep - 1.0);
            let on = on.filter(|s| **s >= r.lo - 1.0 && **s <= r.hi + 1.0);
            at.extend(on.map(|s| (*s, Stop::Free)));
        }
        at.extend([(r.lo, Stop::Free), (r.hi, Stop::Free)]);
        let own = self.plan.ridge_posts.iter().filter(|p| p.ridge == number);
        let own: Vec<UnderTop> = own.copied().collect();
        at.extend(own.iter().map(|p| (p.at, Stop::Post)));
        let mut at = apart(at);
        // A plate on the concrete right under it is held up all along.
        let on = self.s.at_ridge.on.is_some();
        if on {
            at.iter_mut().for_each(|a| a.1 = Stop::Beam);
        }
        let mut tops = Vec::new();
        let mut x = Self::stick(PartKind::Ridge);
        x.on = number;
        let last = at.len() - 1;
        for (i, (s, stop)) in at.iter().enumerate() {
            let along = match i {
                0 if meets[0].is_some() => s + LINK_MM,
                i if i == last && meets[1].is_some() => s - LINK_MM,
                _ => *s,
            };
            let [x0, y0] = point(along);
            let j = self.joint([x0, y0, r.z]);
            // Bracing holds it along itself. Under a hip roof the battens hold it there, across
            // itself and along: nailed to all the rafters they keep those from leaning over, and
            // four hips with a ridge between them alone would go down at one of its ends and up
            // at the other.
            if !self.s.hipped() {
                let mut h = [false; 6];
                h[usize::from(!r.along_x)] = true;
                h[2] = on;
                self.hold(j, h);
            } else {
                for axis in 0..2 {
                    self.give(j, axis, self.plan.gives.rafter);
                }
            }
            tops.push((*s, j));
            x.nodes.push(j);
            x.at.push(*s);
            x.stops.push(*stop);
        }
        if x.nodes.len() > 1 {
            self.beam(x, meets);
        }
        // One beam may bear more than one of them.
        let mut beams: Vec<(Girder, Vec<(f64, usize)>)> = Vec::new();
        for p in own {
            let Some(j) = near(&tops, p.at) else { continue };
            let Some(g) = p.girder else {
                self.post(j, p.top);
                continue;
            };
            let same =
                |o: &Girder| (o.along_x, o.pos, o.lo, o.hi) == (g.along_x, g.pos, g.lo, g.hi);
            match beams.iter_mut().find(|b| same(&b.0)) {
                Some(b) => b.1.push((g.at, j)),
                None => beams.push((g, vec![(g.at, j)])),
            }
        }
        for (g, posts) in beams {
            self.on_girder(&posts, &g);
        }
        tops
    }

    /// The joint of a ridge that is at a place of the plan, of the first of them that comes there.
    fn on_top(&self, tops: &Tops, p: [f64; 2]) -> Option<usize> {
        let mut all = self.s.ridges.iter().zip(tops);
        all.find_map(|(r, own)| {
            let (s, across) = if r.along_x {
                (p[0], p[1])
            } else {
                (p[1], p[0])
            };
            let on = (across - r.pos).abs() < 1.0;
            near(own, s).filter(|_| on)
        })
    }

    /// A post under the joint `top` on a beam that lies on the concrete.
    fn on_girder(&mut self, tops: &[(f64, usize)], g: &Girder) {
        let on = self.n.sticks.len();
        let mut x = Self::stick(PartKind::Girder);
        let at = |s: f64| {
            if g.along_x {
                [s, g.pos, g.top]
            } else {
                [g.pos, s, g.top]
            }
        };
        let mut all = vec![(g.lo, Stop::Beam), (g.hi, Stop::Beam)];
        all.extend(tops.iter().map(|t| (t.0, Stop::Free)));
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (s, stop) in all {
            let j = self.joint(at(s));
            if stop == Stop::Beam {
                let mut h = [true, true, true, false, false, true];
                h[3 + usize::from(!g.along_x)] = true;
                self.hold(j, h);
            }
            x.nodes.push(j);
            x.at.push(s);
            x.stops.push(stop);
        }
        let nodes: Vec<(f64, usize)> = x.at.iter().copied().zip(x.nodes.iter().copied()).collect();
        self.string(x, None, None);
        for (at, top) in tops {
            let Some(under) = nodes.iter().find(|n| n.0 == *at).map(|n| n.1) else {
                continue;
            };
            // The post stands on it by a hinge.
            let [v, w] = [*top, under].map(|j| self.n.joints[j]);
            let foot = self.joint([w[0], w[1], w[2] + LINK_MM]);
            let head = self.joint([v[0], v[1], v[2] - LINK_MM]);
            let mut x = Self::stick(PartKind::Post);
            x.nodes = vec![foot, head];
            x.at = vec![0.0, v[2] - w[2] - 2.0 * LINK_MM];
            x.stops = vec![Stop::Hung, Stop::Top];
            let post = self.string(x, Some(*top), Some(under));
            self.n.on_girders.insert(post, on);
        }
    }

    fn post(&mut self, j: usize, z: f64) {
        let v = self.n.joints[j];
        let foot = self.joint([v[0], v[1], z]);
        self.hold(foot, [true, true, true, false, false, true]);
        let head = self.joint([v[0], v[1], v[2] - LINK_MM]);
        let mut x = Self::stick(PartKind::Post);
        x.nodes = vec![foot, head];
        x.at = vec![0.0, v[2] - LINK_MM - z];
        x.stops = vec![Stop::Plate, Stop::Top];
        self.string(x, Some(j), None);
    }

    /// The hips and the valleys, with the posts under them.
    fn hips(&mut self, places: &[Vec<f64>], tops: &Tops) -> Hips {
        let mut out = Vec::new();
        let mut posts: Vec<Vec<(f64, f64)>> = Vec::new();
        for (number, c) in self.s.creases.iter().enumerate() {
            // The two slopes that meet there.
            let two = c.faces;
            let (deep, band) = (c.to, self.s.faces[two[0]].band);
            // One over a corner of the house begins at the edge of the roof and stands on the
            // walls; the others at the top of a valley.
            let mut at = if c.from < 0.0 {
                vec![(c.from, Stop::Free), (0.0, Stop::Plate)]
            } else {
                vec![(c.from, Stop::Hung)]
            };
            if let Some((_, to)) = band.filter(|b| b.1 > c.from.max(0.0) && b.1 < deep) {
                at.push((to, Stop::Break));
            }
            for i in two {
                let f = &self.s.faces[i];
                let k = usize::from(!f.along_x);
                let from = |s: f64| (s - c.corner[k]) * c.way[k];
                let mine = places[i].iter().filter(|s| {
                    let (t, end) = (from(**s), if c.valley { f.low(**s) } else { f.top(**s) });
                    t > c.from.max(0.0) && t < deep - 1.0 && (t - end).abs() < 1.0
                });
                at.extend(mine.map(|s| (from(*s), Stop::Free)));
            }
            // On a beam that crosses under the hip it has a post, where the short rafters leave
            // room for that.
            let mut under = on_crease(self.s, &self.plan.hips, c);
            let bend = band.map(|b| b.1);
            let by_bend = |l: &Line| bend.is_some_and(|b| (l.t - b).abs() < self.plan.hip_clear);
            let by_beam = |l: &Line| beside_girder(self.plan, along_crease(c, l.t));
            let by_rafter = |l: &Line| !self.s.whole && room_beside(c, &at, l.t) < ENOUGH;
            under.retain(|l| l.direct || !by_bend(l) && !by_beam(l) && !by_rafter(l));
            let mut stood = standing(under);
            let stop = |l: &Line| if l.direct { Stop::Beam } else { Stop::Post };
            at.extend(stood.iter().map(|l| (l.t, stop(l))));
            stood.retain(|l| !l.direct);
            posts.push(stood.iter().map(|l| (l.t, l.top)).collect());
            at.push((deep, Stop::Top));
            let at = apart(at);
            let place = |t: f64| -> V3 {
                let f = &self.s.faces[two[0]];
                let [x, y] = along_crease(c, t);
                [x, y, f.z + f.rise(t)]
            };
            let end = place(deep);
            let to = self.on_top(tops, along_crease(c, deep));
            let to = to.or_else(|| tops.first()?.first().map(|t| t.1));
            let foot = (c.from >= 0.0).then(|| self.on_top(tops, along_crease(c, c.from)));
            let mut x = Self::stick(if c.valley {
                PartKind::Valley
            } else {
                PartKind::Hip
            });
            x.on = number;
            let mut nodes = Vec::new();
            let mut before = end;
            for (t, stop) in at {
                let here = match stop {
                    Stop::Top => short_of(before, end, LINK_MM),
                    Stop::Hung => short_of(place(t + 1_000.0), place(t), LINK_MM),
                    _ => place(t),
                };
                before = place(t);
                let j = self.joint(here);
                match stop {
                    Stop::Plate => {
                        self.hold(j, [true, true, true, false, false, true]);
                        for axis in 0..2 {
                            self.give(j, axis, self.plan.gives.hip);
                        }
                    }
                    Stop::Beam => self.hold(j, [false, false, true, false, false, false]),
                    _ => {}
                }
                nodes.push((t, j));
                x.nodes.push(j);
                x.at.push(t);
                x.stops.push(stop);
            }
            x.bends = bends(band, &x.at);
            let on = self.string(x, to, foot.flatten());
            for face in two {
                let own = self.beside(c, &self.s.faces[face], &places[face]);
                let own = own.map(|[lo, hi, from, to]| Piece {
                    on,
                    from,
                    to,
                    face,
                    lo,
                    hi,
                });
                self.n.beside.extend(own);
            }
            out.push(nodes);
        }
        for (hip, under) in out.iter().zip(&posts) {
            for (t, top) in under {
                if let Some(j) = near(hip, *t) {
                    self.post(j, *top);
                }
            }
        }
        out
    }

    /// The rafters of all slopes; the joints where they cross each line.
    fn rafters(&mut self, places: &[Vec<f64>], tops: &Tops, hips: &Hips) -> Vec<Vec<(f64, usize)>> {
        let mut crossed: Vec<Vec<(f64, usize)>> = vec![Vec::new(); self.plan.lines.len()];
        let shed = self.s.kind == RoofKind::Shed;
        for (i, f) in self.s.faces.iter().enumerate() {
            let v = &places[i];
            for (k, &s) in v.iter().enumerate() {
                let (low, top) = (f.low(s), f.top(s));
                // From the edge of the roof over the wall, or from the side of a valley.
                let hung = low > 0.0;
                let mut at = if hung {
                    vec![(low, Stop::Hung)]
                } else {
                    vec![(low, Stop::Free), (0.0, Stop::Plate)]
                };
                let bent = |b: &(f64, f64)| b.1 > low.max(1.0) && b.1 < top - 100.0;
                if let Some((_, to)) = f.band.filter(bent) {
                    at.push((to, Stop::Break));
                }
                for (l, taken) in self.plan.lines.iter().zip(&self.taken) {
                    if *taken && crosses(self.s, i, s, l) {
                        let stop = if l.direct { Stop::Beam } else { Stop::Purlin };
                        at.push((l.t, stop));
                    }
                }
                if shed {
                    if !at.iter().any(|a| a.0 > top - 1.0) {
                        at.push((top, Stop::Plate));
                    }
                    at.push((top + f.eaves, Stop::Free));
                } else {
                    at.push((top, Stop::Top));
                }
                let at = with_middles(apart(at));
                let ends = [k == 0, k + 1 == v.len()].into_iter().zip(f.ends);
                let edge = ends.into_iter().any(|(last, e)| last && e == Side::Gable);
                let kind = match (hung || !(shed || f.is_level(s)), edge) {
                    (true, _) => PartKind::Jack,
                    (_, true) => PartKind::Edge,
                    _ => PartKind::Rafter,
                };
                let mut x = Self::stick(kind);
                (x.face, x.s) = (Some(i), s);
                (x.wide, x.hangs, x.eased) = self.strip(f, v, k);
                let mut before = f.at(s, top);
                for (t, stop) in at {
                    let here = match stop {
                        Stop::Top => short_of(before, f.at(s, top), LINK_MM),
                        Stop::Hung => short_of(f.at(s, top), f.at(s, low), LINK_MM),
                        _ => f.at(s, t),
                    };
                    before = f.at(s, t);
                    let j = self.joint(here);
                    // Aside it cannot go; its ends go where what they lean on goes.
                    let (aside, along) = (usize::from(!f.along_x), usize::from(f.along_x));
                    let mut h = [false; 6];
                    h[aside] = !matches!(stop, Stop::Top | Stop::Hung);
                    if matches!(stop, Stop::Plate | Stop::Beam) {
                        h[2] = true;
                    }
                    if stop == Stop::Plate && t.abs() < 1.0 {
                        // Its foot: held along it, and from turning about itself.
                        h[along] = true;
                        h[3 + along] = true;
                        h[5] = true;
                        // Under a shed nothing pushes it.
                        if !shed {
                            let hipped = self.s.hipped();
                            let k = if hipped { 0.0 } else { self.plan.gives.rafter };
                            self.give(j, along, k);
                        }
                    }
                    self.hold(j, h);
                    if stop == Stop::Purlin || stop == Stop::Beam {
                        let here = |l: &Line| {
                            let on = l.lo - 1.0 <= s && s <= l.hi + 1.0;
                            l.face == i && (l.t - t).abs() < 2.0 && on
                        };
                        if let Some(n) = self.plan.lines.iter().position(here) {
                            crossed[n].push((s, j));
                        }
                    }
                    x.nodes.push(j);
                    x.at.push(t);
                    x.stops.push(stop);
                }
                // The hip or the valley its end is on.
                let on_it = |t: f64, valley: bool| {
                    let p = f.at(s, t);
                    let mut all = self.s.creases.iter().zip(hips);
                    all.find_map(|(c, own)| {
                        let q = along_crease(c, t);
                        let here = (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < 4.0;
                        near(own, t).filter(|_| c.valley == valley && here)
                    })
                };
                let to = if shed {
                    None
                } else if f.is_level(s) {
                    let end = f.at(s, top);
                    self.on_top(tops, [end[0], end[1]])
                } else {
                    on_it(top, false)
                };
                let from = if hung { on_it(low, true) } else { None };
                x.bends = bends(f.band, &x.at);
                self.string(x, to, from);
            }
        }
        crossed
    }

    /// From where to where along the eaves the strip of the rafter `k` of a slope goes: half way
    /// to its neighbours, and beyond the last one as much as on its other side, no farther than
    /// the corner; a gable ends there.
    fn edges(&self, f: &Face, v: &[f64], k: usize) -> [f64; 2] {
        let half = |a: usize, b: usize| (v[b] - v[a]) / 2.0;
        let n = v.len();
        let two = [
            (k > 0).then(|| half(k - 1, k)),
            (k + 1 < n).then(|| half(k, k + 1)),
        ];
        let long = f.top(v[k]) - f.low(v[k]).max(0.0);
        let most = self.plan.spacing / 2.0;
        let far = [0, 1].map(|end| match (two[end], f.ends[end]) {
            (Some(own), _) => own,
            (_, Side::Gable) => 0.0,
            _ => most.min(two[1 - end].unwrap_or(most)).min(long),
        });
        [v[k] - far[0], v[k] + far[1]]
    }

    /// What of the slope `f` is beyond the last of its rafters at the end the hip or the valley
    /// `c` is at: from where to where along the eaves, and from where to where on `c`.
    fn beside(&self, c: &Crease, f: &Face, v: &[f64]) -> Option<[f64; 4]> {
        let k = usize::from(!f.along_x);
        let end = (0..2).find(|end| {
            let (at, side) = ([f.from, f.to][*end], f.ends[*end]);
            let own = if c.valley { Side::Valley } else { Side::Hip };
            c.from < 0.0 && side == own && (c.corner[k] - at).abs() < 1.0
        })?;
        let (lo, hi) = f.reach();
        let (far, out) = if c.valley {
            ([lo, hi][end], 0.0)
        } else {
            ([f.from, f.to][end], f.eaves)
        };
        let last = if end == 0 { 0 } else { v.len().max(1) - 1 };
        let whole = c.corner[k] + c.way[k] * c.to;
        let near = v.get(last).map_or(whole, |_| self.edges(f, v, last)[end]);
        // How far in the strip ends on it.
        let t = (near - c.corner[k]) * c.way[k];
        let [lo, hi] = if end == 0 {
            [far - out, near]
        } else {
            [near, far + out]
        };
        let [from, to] = if c.valley { [t, c.to] } else { [c.from, t] };
        (hi - lo > 1.0).then_some([lo, hi, from, to])
    }

    /// The strip of the roof the rafter `k` of a slope carries: half way to its neighbours, and
    /// at a gable the eaves of the gable, that hang on it and pull up at one farther in; what
    /// part of it those are, and whether it is the one farther in.
    fn strip(&self, f: &Face, v: &[f64], k: usize) -> (f64, f64, bool) {
        let n = v.len();
        let [lo, hi] = self.edges(f, v, k);
        let (mut wide, mut eased) = (hi - lo, false);
        if self.s.hipped() {
            // Under a hip, or over a valley, it is longer on one side than on the other.
            let area: f64 = f.between(lo, hi).iter().sum();
            wide = area / (f.top(v[k]) - f.low(v[k]));
        }
        let mut beyond = 0.0;
        let last = [k == 0, k + 1 == n];
        let gables = f.ends.map(|e| e == Side::Gable);
        if gables.contains(&true) && f.rake > 0.0 && n > 1 {
            // From a gable on.
            let far = |i: usize| {
                let i = i.min(n - 1);
                if gables[0] {
                    v[i] - v[0]
                } else {
                    v[n - 1] - v[n - 1 - i]
                }
            };
            let back = (f.rake / far(1)).ceil().max(1.0) as usize;
            let arm = far(back);
            if last[0] && gables[0] || last[1] && gables[1] {
                beyond = f.rake * (1.0 + f.rake / (2.0 * arm));
                wide += beyond;
            }
            if k == back && gables[0] || k + 1 + back == n && gables[1] {
                wide -= f.rake * f.rake / (2.0 * arm);
                eased = true;
            }
        }
        (wide, if wide > 0.0 { beyond / wide } else { 0.0 }, eased)
    }

    /// The purlins over the lines that need them, on their posts.
    fn purlins(&mut self, crossed: &[Vec<(f64, usize)>]) {
        let step = self.plan.post_step;
        for (l, on) in self.plan.lines.iter().zip(crossed) {
            if l.direct || on.is_empty() {
                continue;
            }
            let f = &self.s.faces[l.face];
            let mut on = on.clone();
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut x = Self::stick(PartKind::Purlin);
            x.face = Some(l.face);
            x.s = l.t;
            // The rafters lie on it: what goes from one to the other comes down upright, and
            // along the rafters the nails between them give.
            let me = self.n.sticks.len();
            for (s, j) in &on {
                let v = self.n.joints[*j];
                let under = self.joint([v[0], v[1], v[2] - LINK_MM]);
                self.bar(under, *j, me, true);
                x.nodes.push(under);
                x.at.push(*s);
                x.stops.push(Stop::Free);
            }
            // A hip has a post of its own where the purlins of two slopes come up to it: theirs
            // keep clear of it.
            let own = beside_line(self.s, l);
            let clear = |s: f64| own.iter().all(|c| (s - c).abs() >= POST_CLEAR_MM);
            // Nor does one stand at the very end of the concrete: where the last rafter does, the
            // post is beside it, farther in.
            let ends = [l.lo + LAST_MM, l.hi - LAST_MM];
            let free = |s: f64| {
                let [x, y, _] = f.at(s, l.t);
                !beside_girder(self.plan, [x, y])
            };
            let may = |s: f64| clear(s) && s >= ends[0] - 1.0 && s <= ends[1] + 1.0 && free(s);
            // Where a beam under other posts comes out there, one is right beside that too, when
            // all rafters farther out have no room for theirs.
            let mut last = [(ends[0], false), (ends[1], true)].to_vec();
            let stand = |s: &&f64| may(**s);
            let first = x.at.iter().find(stand).copied().unwrap_or(f64::MAX);
            let far = x.at.iter().rfind(stand).copied().unwrap_or(f64::MIN);
            let beams = self.plan.ridge_posts.iter().filter_map(|u| u.girder);
            for g in beams.filter(|g| g.along_x != f.along_x) {
                let [lo, hi] = [g.pos + BY_GIRDER_MM, g.pos - BY_GIRDER_MM];
                last.extend((lo < first).then_some((lo, false)));
                last.extend((hi > far).then_some((hi, true)));
            }
            for (at, high) in last {
                let out = |s: &f64| if high { *s > at + 1.0 } else { *s < at - 1.0 };
                let beside = |s: &f64| (s - at).abs() < BESIDE_MM && may(*s);
                if !may(at) || !x.at.iter().any(out) || x.at.iter().any(beside) {
                    continue;
                }
                let i = x.at.partition_point(|s| *s < at);
                let p = f.at(at, l.t);
                let under = self.joint([p[0], p[1], p[2] - LINK_MM]);
                x.nodes.insert(i, under);
                x.at.insert(i, at);
                x.stops.insert(i, Stop::Free);
            }
            let n = x.nodes.len();
            let first = (0..n).find(|i| may(x.at[*i])).unwrap_or(0);
            let last = (0..n).rfind(|i| may(x.at[*i])).unwrap_or(n - 1);
            // Posts under the rafters, none farther from the next than `step`.
            let inner = |i: &usize| *i == first || *i == last || may(x.at[*i]);
            let can: Vec<usize> = (first..=last).filter(inner).collect();
            let at: Vec<f64> = can.iter().map(|i| x.at[*i]).collect();
            let posts: Vec<usize> = evenly(&at, step).into_iter().map(|i| can[i]).collect();
            for &i in &posts {
                x.stops[i] = Stop::Post;
            }
            let stand: Vec<usize> = posts.iter().map(|i| x.nodes[*i]).collect();
            self.beam(x, [None; 2]);
            for j in stand {
                self.post(j, l.top);
            }
        }
    }
}

/// The wind: where it blows to.
pub const WINDS: [(bool, bool); 4] = [(false, true), (false, false), (true, true), (true, false)];

/// The snow on a plane of a roof: kPa of the plan, and so many times more of it at the line of a
/// valley, less and less up the rafters that begin there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fell {
    pub kpa: f64,
    pub more: f64,
}

impl Fell {
    /// Of what gathers in a valley the part on the lower half of such a rafter, and on the upper
    /// one: as much as a load that falls evenly from its foot to its top (SP 20, scheme B.8).
    const HALVES: [f64; 2] = [0.75, 0.25];

    /// The most of it anywhere.
    pub fn most(&self) -> f64 {
        self.kpa * (1.0 + self.more * Fell::HALVES[0])
    }

    /// At a place of the slope `f`.
    pub fn at(&self, f: &Face, s: f64, t: f64) -> f64 {
        let (low, top) = (f.low(s), f.top(s));
        if self.more == 0.0 || low <= -f.eaves {
            return self.kpa;
        }
        let half = usize::from(t - low > (top - low) / 2.0);
        self.kpa * (1.0 + self.more * Fell::HALVES[half])
    }
}

/// What lies on the slopes: kilopascals.
#[derive(Clone, Debug, PartialEq)]
pub struct On {
    pub heavy: f64,
    pub light: f64,
    pub repair: f64,
    pub wind: f64,
    /// By the ways the snow lies: on each plane of the roof.
    pub snow: Vec<Vec<Fell>>,
    /// What the boards that carry the eaves weigh more than the battens in whose place they lie:
    /// on the last rafters of the gables, and on the hips over the corners, N/mm.
    pub boards: [f64; 2],
}

/// How many places of a bar the wind is read at.
const PARTS: usize = 8;

/// The middles of the parts of what lies between `a` and `b`.
fn parts(a: f64, b: f64) -> impl Iterator<Item = f64> {
    (0..PARTS).map(move |i| a + (b - a) * (i as f64 + 0.5) / PARTS as f64)
}

/// One of the [`WINDS`] over a roof.
struct Wind {
    along_x: bool,
    up: bool,
    /// The width of the roof across it or twice its height, the lesser.
    e: f64,
    shed: bool,
}

impl Wind {
    fn of(s: &Shape, w: usize) -> Wind {
        let (along_x, up) = WINDS[w];
        let [x0, y0, x1, y1] = s.around;
        let (dx, dy) = (x1 - x0, y1 - y0);
        let first = &s.faces[0];
        let ridge = s.ridges.iter().map(|r| r.z).reduce(f64::max);
        let high = ridge.unwrap_or(first.z + first.rise(first.deep));
        let h = high - s.floor + 500.0;
        Wind {
            along_x,
            up,
            e: (if along_x { dy } else { dx }).min(2.0 * h),
            shed: s.kind == RoofKind::Shed,
        }
    }

    /// The coefficient of the pressure on the strip of the rafter `x` of the slope `f`, `t` up
    /// it, with that from below: the greatest where `push`, else the least.
    fn blows(&self, f: &Face, x: &Stick, t: f64, push: bool) -> f64 {
        let r = &rules().wind;
        let at = x.s;
        let e = self.e;
        // The way up the slope and the way of the wind along one axis or across.
        let same_axis = f.along_x != self.along_x;
        let on_it = (f.inwards > 0.0) == self.up;
        // How far the roof goes beyond the ends of the eaves.
        let beyond = f
            .ends
            .map(|e| if e == Side::Gable { f.rake } else { f.eaves });
        let (low, end) = (
            t + f.eaves,
            (at - f.from + beyond[0]).min(f.to - at + beyond[1]),
        );
        let zone = if same_axis && on_it {
            match (low < e / 10.0, end < e / 4.0) {
                (true, true) => Zone::F,
                (true, false) => Zone::G,
                _ => Zone::H,
            }
        } else if same_axis && self.shed {
            match f.deep + f.eaves - t < e / 10.0 {
                true => Zone::BackG,
                false => Zone::BackH,
            }
        } else if same_axis {
            match f.deep - t < e / 10.0 {
                true => Zone::J,
                false => Zone::I,
            }
        } else {
            let far = if self.up {
                at - f.from + beyond[0]
            } else {
                f.to - at + beyond[1]
            };
            match (far < e / 10.0, far < e / 2.0, low < e / 4.0) {
                (true, _, true) => Zone::SideF,
                (true, _, false) => Zone::SideG,
                (_, true, _) => Zone::SideH,
                _ => Zone::SideI,
            }
        };
        let two = r.on(zone, f.deg_at(t));
        // How much of the strip hangs beyond the walls: under that the wall it blows on turns it
        // upwards, under the rest is the house.
        let last = if self.up { at - f.from } else { f.to - at };
        let (out, turned) = match t < 0.0 {
            true => (1.0, same_axis && on_it),
            false => (x.hangs, !same_axis && last < 1.0),
        };
        let house = (1.0 - out) * r.inside;
        if push {
            two[1] + house
        } else {
            two[0] - house - if turned { out * r.under_eaves } else { 0.0 }
        }
    }
}

/// What lies on a slope at a place of it, kPa: which one, how far along its eaves and how far in.
pub type Kpa<'a> = dyn Fn(usize, f64, f64) -> f64 + 'a;

impl Net {
    /// A load on the strips of all rafters: by the slope or by the plan, downwards, `kpa` on a
    /// slope so far along its eaves and so far in.
    pub fn down(&self, s: &Shape, by_plan: bool, kpa: &Kpa) -> Vec<Put> {
        let mut out = Vec::new();
        for x in self.sticks.iter() {
            let Some((i, f)) = x.face.map(|i| (i, &s.faces[i])) else {
                continue;
            };
            if x.wide == 0.0 {
                continue;
            }
            for (k, &bar) in x.bars.iter().enumerate() {
                let mid = (x.at[k] + x.at[k + 1]) / 2.0;
                let tan = f.tan_at(mid);
                let flat = 1.0 / (1.0 + tan * tan).sqrt();
                let q = kpa(i, x.s, mid) * 1e-3 * x.wide * if by_plan { flat } else { 1.0 };
                let to = self.length(bar);
                let q = [[0.0, 0.0, -q]; 2];
                out.push(Put::Bar {
                    bar,
                    from: 0.0,
                    to,
                    q,
                });
            }
        }
        for x in &self.beside {
            let f = &s.faces[x.face];
            let mut all = 0.0;
            for ([at, t], area) in x.parts(f) {
                let tan = f.tan_at(t);
                let slope = if by_plan {
                    1.0
                } else {
                    (1.0 + tan * tan).sqrt()
                };
                all += area * kpa(x.face, at, t) * 1e-3 * slope;
            }
            out.extend(self.along(x, [0.0, 0.0, -all]));
        }
        out
    }

    /// A load, N, all along a hip or a valley where that carries a piece of a slope beside it.
    fn along(&self, p: &Piece, all: V3) -> Vec<Put> {
        let x = &self.sticks[p.on];
        let mid = |k: usize| (x.at[k] + x.at[k + 1]) / 2.0;
        let own = |k: &usize| p.from < mid(*k) && mid(*k) < p.to;
        let mut on: Vec<usize> = (0..x.bars.len()).filter(own).collect();
        if on.is_empty() {
            // Less than a bar: that it is on.
            let at = (p.from.max(x.at[0]) + p.to) / 2.0;
            let far = |k: &usize| (mid(*k) - at).abs();
            on.extend((0..x.bars.len()).min_by(|a, b| far(a).total_cmp(&far(b))));
        }
        let long: f64 = on.iter().map(|k| self.length(x.bars[*k])).sum();
        let q = all.map(|v| v / long);
        let put = |k: usize| Put::Bar {
            bar: x.bars[k],
            from: 0.0,
            to: self.length(x.bars[k]),
            q: [q; 2],
        };
        on.into_iter().map(put).collect()
    }

    /// What hangs on the last rafters of a gable, and on the hips over the corners, N/mm of each.
    pub fn on_edges(&self, [edges, hips]: [f64; 2]) -> impl Iterator<Item = Put> + '_ {
        let of = move |x: &Stick| match x.kind {
            PartKind::Hip if x.stops.contains(&Stop::Plate) => hips,
            PartKind::Edge => edges,
            _ => 0.0,
        };
        let own = self.sticks.iter().map(move |x| (x, of(x)));
        let own = own.filter(|(_, q)| *q > 0.0);
        own.flat_map(move |(x, q)| {
            x.bars.iter().map(move |bar| Put::Bar {
                bar: *bar,
                from: 0.0,
                to: self.length(*bar),
                q: [[0.0, 0.0, -q]; 2],
            })
        })
    }

    /// How hard the wind of `kpa` lifts the roof where it lifts it the most, kPa.
    pub fn lifts(&self, s: &Shape, kpa: f64) -> f64 {
        let mut most = 0.0f64;
        for w in 0..WINDS.len() {
            let wind = Wind::of(s, w);
            for x in self.sticks.iter().filter(|x| x.wide > 0.0) {
                let Some(f) = x.face.map(|i| &s.faces[i]) else {
                    continue;
                };
                for two in x.at.windows(2) {
                    for t in parts(two[0], two[1]) {
                        most = most.max(-wind.blows(f, x, t, false));
                    }
                }
            }
        }
        most * kpa
    }

    /// The weight of the members themselves, N/mm of each.
    pub fn own(&self, weight: &dyn Fn(usize) -> f64) -> Vec<Put> {
        let mut out = Vec::new();
        for (bar, (_, stick, _)) in self.bars.iter().enumerate() {
            let q = [[0.0, 0.0, -weight(*stick)]; 2];
            out.push(Put::Bar {
                bar,
                from: 0.0,
                to: self.length(bar),
                q,
            });
        }
        out
    }

    /// The wind of [`WINDS`] number `w` with its least coefficients, or its greatest ones where
    /// `push`.
    pub fn wind(&self, s: &Shape, kpa: f64, w: usize, push: bool) -> Vec<Put> {
        let wind = Wind::of(s, w);
        let mut out = Vec::new();
        for x in self.sticks.iter() {
            let Some(f) = x.face.map(|i| &s.faces[i]) else {
                continue;
            };
            if x.wide == 0.0 {
                continue;
            }
            for (k, &bar) in x.bars.iter().enumerate() {
                let (a, b) = (x.at[k], x.at[k + 1]);
                let mut c = 0.0;
                for t in parts(a, b) {
                    c += wind.blows(f, x, t, push);
                }
                let q = c / PARTS as f64 * kpa * 1e-3 * x.wide;
                let tan = f.tan_at((a + b) / 2.0);
                let long = (1.0 + tan * tan).sqrt();
                // Pressed on across the slope.
                let (side, down) = (tan / long * f.inwards * q, -q / long);
                let v = if f.along_x {
                    [0.0, side, down]
                } else {
                    [side, 0.0, down]
                };
                out.push(Put::Bar {
                    bar,
                    from: 0.0,
                    to: self.length(bar),
                    q: [v; 2],
                });
            }
        }
        for x in &self.beside {
            let f = &s.faces[x.face];
            let mut all = [0.0; 3];
            for ([at, t], area) in x.parts(f) {
                let mut own = Builder::stick(PartKind::Jack);
                own.s = at;
                let tan = f.tan_at(t);
                // By the slope, and across it.
                let q = wind.blows(f, &own, t, push) * kpa * 1e-3 * area;
                all[usize::from(f.along_x)] += tan * f.inwards * q;
                all[2] -= q;
            }
            out.extend(self.along(x, all));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::Keep;
    use super::*;

    #[test]
    fn a_long_beam_is_cut_on_its_posts() {
        // 11 m with a post every 2.2 m: no two pieces are short enough, three are.
        let at: Vec<f64> = (0..11).map(|i| 1_100.0 * f64::from(i)).collect();
        let stops: Vec<Stop> = (0..11)
            .map(|i| if i % 2 == 0 { Stop::Post } else { Stop::Free })
            .collect();
        assert_eq!(cut_on_posts(&at, &stops, 5_600.0), [2, 6]);
        assert!(cut_on_posts(&at, &stops, 11_000.0).is_empty());
        // No piece of 4 m can be made of spans of 5 m.
        let at = [0.0, 5_000.0, 10_000.0];
        assert!(cut_on_posts(&at, &[Stop::Post; 3], 4_000.0).is_empty());
        assert_eq!(cut_on_posts(&at, &[Stop::Post; 3], 5_600.0), [1]);
    }

    /// A gable of steel over a house 9.6 m long, with a concrete beam right under its ridge all
    /// along and a lower one below half of it, between the columns at 4.8 and 9.6 m: posts go up
    /// from the higher one alone, and none through it (PR 5.4).
    #[test]
    fn posts_of_a_ridge_stand_on_the_higher_beam() {
        let slope = |foot: f64, inwards: f64| Face {
            along_x: true,
            foot,
            inwards,
            from: 0.0,
            to: 9_600.0,
            deep: 4_500.0,
            ends: [Side::Gable; 2],
            over: Vec::new(),
            under: Vec::new(),
            eaves: 500.0,
            rake: 500.0,
            z: 6_400.0,
            tan: 0.466,
            band: None,
            deg: 25.0,
            band_deg: 25.0,
            planes: [0, 0],
            keep: Keep::default(),
        };
        let beam = |lo: f64, top: f64| Under {
            along_x: true,
            pos: 4_500.0,
            lo,
            hi: 9_600.0,
            top,
            wide: 200.0,
            high: 400.0,
            bars: [38.0, 66.5],
        };
        let ridge = Top {
            along_x: true,
            pos: 4_500.0,
            lo: 0.0,
            hi: 9_600.0,
            z: 8_497.0,
            deep: 4_500.0,
            faces: [0, 1],
        };
        let mut s = Shape {
            faces: vec![slope(0.0, 1.0), slope(9_000.0, -1.0)],
            creases: Vec::new(),
            ridges: vec![ridge],
            whole: true,
            posts: Posts::default(),
            kind: RoofKind::Gable,
            around: [0.0, 0.0, 9_600.0, 9_000.0],
            under: vec![beam(4_800.0, 6_400.0), beam(0.0, 8_420.0)],
            columns: Vec::new(),
            floor: 0.0,
            at_ridge: UnderRidge::default(),
        };
        let plan = Plan {
            lines: Vec::new(),
            hips: Vec::new(),
            direct: 200.0,
            ridge_posts: Vec::new(),
            hip_clear: 0.0,
            whole: None,
            spacing: 1_000.0,
            least_jack: 0.0,
            post_step: 2_400.0,
            gives: rules().gives(RafterKind::Steel),
        };
        let high: Vec<(f64, f64)> = [150.0, 2_475.0, 4_800.0, 7_125.0, 9_450.0]
            .map(|at| (at, 8_420.0))
            .into();
        let posts = |s: &Shape| -> Vec<(f64, f64)> {
            let all = under_ridge(s, 2_400.0, &plan).into_iter();
            all.map(|p| (p.at, p.top)).collect()
        };
        assert_eq!(posts(&s), high);
        // Without the higher one they stand on the lower.
        s.under.pop();
        let low = [4_950.0, 7_200.0, 9_450.0].map(|at| (at, 6_400.0));
        assert_eq!(posts(&s), low);
    }
}
