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
use super::shape::{Face, Shape, Under, UnderRidge, CLEAR_MM};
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
/// How far a post under the ridge of a hip roof stands from the end of that, and one at the end of
/// a concrete beam from the axis of the wall there: its studs keep clear of the edge.
const END_MM: f64 = 200.0;
const LAST_MM: f64 = 150.0;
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
const BY_RIDGE_MM: f64 = 80.0;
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

/// The same for the hips alone: the lines that come to them. A post there is worth it where a
/// purlin is not.
pub fn under_hips(s: &Shape, direct: f64, kind: RafterKind) -> Vec<Line> {
    let mut out = crossing(s, direct, kind, true);
    out.retain(|l| ends_on_hip(s, l));
    out
}

fn crossing(s: &Shape, direct: f64, kind: RafterKind, hips: bool) -> Vec<Line> {
    let plates = plated(s, kind);
    // Where beams cross under the ridge posts on those bear it: a purlin beside it has nothing to
    // do there. Else it stays clear of the ridge itself.
    let crossed = ridge(s).is_some_and(|r| beams_under(s, r, false, direct).next().is_some());
    let beside = if crossed { BY_POSTS_MM } else { NEAR_MM / 2.0 };
    let mut out = Vec::new();
    for (i, f) in s.faces.iter().enumerate() {
        for u in s.under.iter().filter(|u| u.along_x == f.along_x) {
            let mut t = (u.pos - f.foot) * f.inwards;
            // What is beside the ridge of a gable keeps clear of the rafters of the other slope.
            if s.kind == RoofKind::Gable
                && kind == RafterKind::Timber
                && t < f.deep - UNDER_RIDGE_MM
            {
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
            if t < NEAR_MM || t > f.deep - room && !high || gap < -60.0 {
                continue;
            }
            if high && gap <= direct {
                continue;
            }
            let (lo, hi) = (u.lo.max(f.from), u.hi.min(f.to));
            // Under the slope itself, not under its neighbours.
            let (lo, hi) = if f.hips {
                (lo.max(f.from + t), hi.min(f.to - t))
            } else {
                (lo, hi)
            };
            let least = if hips { 0.0 } else { 2.0 * TOP_MM };
            if hi - lo < least - 1.0 {
                continue;
            }
            // Two posts under a purlin side by side, clear of those of the hips, bear nothing the
            // hips do not.
            let posts = [
                (u.lo + LAST_MM).max(f.from + t + POST_CLEAR_MM),
                (u.hi - LAST_MM).min(f.to - t - POST_CLEAR_MM),
            ];
            if f.hips && !hips && gap > direct && posts[1] - posts[0] < NEAR_MM {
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

/// The ridge: the line it runs along and its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Top {
    pub along_x: bool,
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
    pub z: f64,
}

pub fn ridge(s: &Shape) -> Option<Top> {
    if s.kind == RoofKind::Shed {
        return None;
    }
    // The slopes along the longer side meet in it.
    let long = |f: &Face| f.to - f.from;
    let f = s.faces.iter().max_by(|a, b| long(a).total_cmp(&long(b)))?;
    let (lo, hi) = if f.hips {
        (f.from + f.deep, f.to - f.deep)
    } else {
        (f.from, f.to)
    };
    Some(Top {
        along_x: f.along_x,
        pos: f.foot + f.inwards * f.deep,
        lo: lo.min(hi),
        hi: hi.max(lo),
        z: f.z + f.rise(f.deep),
    })
}

/// Under the hips that meet at the end of the ridge there is no room for a post, nor for its
/// bolts so near to an end.
fn clear_of_end(s: &Shape) -> f64 {
    if s.kind == RoofKind::Hip {
        END_MM
    } else {
        0.0
    }
}

/// The beams under the ridge that stay so low that a post may stand on them: those that run
/// along it, or cross under it.
fn beams_under(s: &Shape, r: Top, along: bool, direct: f64) -> impl Iterator<Item = &Under> {
    let clear = clear_of_end(s);
    let low = move |u: &&Under| r.z - u.top > direct;
    let here = move |u: &&Under| {
        if along {
            return u.along_x == r.along_x && (u.pos - r.pos).abs() <= UNDER_RIDGE_MM;
        }
        let here = u.lo - 1.0 <= r.pos && r.pos <= u.hi + 1.0;
        let on = r.lo + clear - 1.0 <= u.pos && u.pos <= r.hi - clear + 1.0;
        u.along_x != r.along_x && here && on
    };
    s.under.iter().filter(low).filter(here)
}

/// Whether steel plates are on the sides of the hips and of the ridge where those meet, and on
/// the heads of the posts under them: of a timber hip roof. Over a gable the rafters lie on the
/// beam under the ridge, and steel is welded.
fn plated(s: &Shape, kind: RafterKind) -> bool {
    kind == RafterKind::Timber && s.kind == RoofKind::Hip
}

/// The concrete at the ridge of a gable: right under it all along, or beside it.
fn at_ridge(s: &Shape, kind: RafterKind, direct: f64) -> UnderRidge {
    let mut out = UnderRidge::default();
    let Some(r) = ridge(s) else {
        return out;
    };
    if kind == RafterKind::Steel {
        out.posts = beams_under(s, r, true, ROUND_MM)
            .map(|u| u.top)
            .reduce(f64::max);
        return out;
    }
    if s.kind == RoofKind::Hip {
        return out;
    }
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
/// stand nowhere else, whether they are taken or not; and what of the concrete is at the ridge of
/// a gable.
pub fn keep_clear(s: &mut Shape, kind: RafterKind, direct: f64) {
    s.at_ridge = at_ridge(s, kind, direct);
    if s.kind != RoofKind::Hip {
        return;
    }
    let plates = plated(s, kind);
    let r = ridge(s);
    let on_ridge: Vec<f64> = match r.filter(|_| plates) {
        Some(r) => beams_under(s, r, false, direct).map(|u| u.pos).collect(),
        None => Vec::new(),
    };
    let all = under_hips(s, direct, kind);
    let of = |(cx, cy)| {
        standing(at_corner(s, &all, cx, cy))
            .into_iter()
            .filter(|l| !l.direct)
    };
    let mut on_hips: Vec<f64> = CORNERS.into_iter().flat_map(of).map(|l| l.t).collect();
    on_hips.sort_by(f64::total_cmp);
    on_hips.dedup();
    for f in &mut s.faces {
        if r.is_some_and(|r| r.along_x == f.along_x) {
            f.keep.ridge.clone_from(&on_ridge);
        }
        f.keep.hips.clone_from(&on_hips);
        f.keep.plates = plates;
    }
}

/// Where posts stand under the ridge: how far along it and how high the concrete there is. Beams
/// that cross under it get one each; a beam that runs under it one near both its ends and as many
/// between them as leave no more than `step` from each to the next, clear of the rafters that
/// come to the sides of the ridge.
pub fn under_ridge(s: &Shape, step: f64, plan: &Plan) -> Vec<(f64, f64)> {
    let kind = if plan.whole.is_some() {
        RafterKind::Timber
    } else {
        RafterKind::Steel
    };
    let Some(r) = ridge(s) else {
        return Vec::new();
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
    let clear = clear_of_end(s);
    let mut all: Vec<(f64, f64)> = Vec::new();
    let tight = plated(s, kind);
    // The rafters that end at its sides.
    let own = s.faces.iter().filter(|f| tight && f.along_x == r.along_x);
    let tops: Vec<f64> = own
        .take(1)
        .flat_map(|f| {
            f.places(plan.spacing, f64::MAX)
                .into_iter()
                .filter(|s| f.top(*s) > f.deep - 1.0)
        })
        .collect();
    for u in beams_under(s, r, true, direct) {
        let (lo, hi) = (
            (r.lo + clear).max(u.lo + LAST_MM),
            (r.hi - clear).min(u.hi - LAST_MM),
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
            all.extend(evenly(&can, step).into_iter().map(|i| (can[i], u.top)));
            continue;
        }
        let bays = ((hi - lo) / step - 1e-6).ceil().max(0.0) as usize;
        let at = |i: usize| lo + (hi - lo) * i as f64 / bays.max(1) as f64;
        all.extend((0..=bays).map(|i| (at(i), u.top)));
    }
    let across = beams_under(s, r, false, plan.direct);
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

/// How the feet of the rafters are held along them: they stay where they are; they give as much
/// as what holds them does; or they slide, as those of a beam on two supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feet {
    Held,
    Give,
    Slide,
}

/// What is tried: the lines that get purlins on posts, and posts under the ridge.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub lines: Vec<Line>,
    /// Those the hips rest on.
    pub hips: Vec<Line>,
    pub direct: f64,
    pub ridge_posts: Vec<(f64, f64)>,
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
        let Some((_, to)) = s.faces[0].band.filter(|_| s.kind == RoofKind::Hip) else {
            return false;
        };
        self.hips
            .iter()
            .any(|l| !l.direct && (l.t - to).abs() < far)
    }
}

/// Those of `lines` that come to the hip over the corner of the house at its larger x, y or not.
fn at_corner(s: &Shape, lines: &[Line], cx: bool, cy: bool) -> Vec<Line> {
    let here = |l: &&Line| {
        let f = &s.faces[l.face];
        let (high, low) = if f.along_x { (cy, !cx) } else { (cx, !cy) };
        let end = if low { l.lo - f.from } else { f.to - l.hi };
        (f.inwards < 0.0) == high && (end - l.t).abs() < 2.0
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

/// Whether what lies on a line comes to a hip.
fn ends_on_hip(s: &Shape, l: &Line) -> bool {
    let f = &s.faces[l.face];
    let ends = [l.lo - f.from, f.to - l.hi];
    f.hips && ends.iter().any(|e| (e - l.t).abs() < 2.0)
}

/// A member of the scheme.
#[derive(Clone, Debug)]
pub struct Stick {
    pub kind: PartKind,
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
    /// Whether a support is so close to its top that it would pry up what it leans on there.
    fn pries(&self) -> bool {
        let last = self.stops.iter().rposition(|s| s.holds());
        let slopes = matches!(
            self.kind,
            PartKind::Rafter | PartKind::Edge | PartKind::Jack | PartKind::Hip
        );
        let (Some(k), Some(top), true) = (last, self.at.last(), slopes) else {
            return false;
        };
        k > 0 && top - self.at[k] < rules().layout.lever_mm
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
}

impl Stop {
    pub fn holds(self) -> bool {
        matches!(self, Stop::Plate | Stop::Beam | Stop::Purlin | Stop::Post)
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
    /// The corners of the eaves of a hip roof: the hip that gets each, and of the two slopes that
    /// meet there how far up it that of each goes.
    corners: Vec<(usize, [(usize, f64); 2])>,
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
    fn beam(&mut self, x: Stick) {
        let cuts = match self.plan.whole {
            Some(most) => cut_on_posts(&x.at, &x.stops, most),
            None => Vec::new(),
        };
        let (mut from, mut before) = (0, None);
        for to in cuts.iter().copied().chain([x.nodes.len() - 1]) {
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
            self.string(q, None, before);
            (from, before) = (to, Some(x.nodes[to]));
        }
    }

    fn stick(kind: PartKind) -> Stick {
        Stick {
            kind,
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
    let whole = l.direct && f.top(at) > f.deep - 1.0;
    let room = if f.hips && !whole {
        POST_CLEAR_MM
    } else {
        UNDER_RIDGE_MM
    };
    let short = l.t < f.top(at) - room || s.kind == RoofKind::Shed;
    l.face == i && l.lo - 1.0 <= at && at <= l.hi + 1.0 && short
}

impl Net {
    pub fn new(s: &Shape, plan: &Plan) -> Net {
        let places: Vec<Vec<f64>> = s
            .faces
            .iter()
            .map(|f| f.places(plan.spacing, plan.least_jack))
            .collect();
        // One rafter alone is not worth a purlin: it does without.
        let taken = |l: &Line| {
            let on = places[l.face]
                .iter()
                .filter(|at| crosses(s, l.face, **at, l));
            l.direct || on.count() > 1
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
                corners: Vec::new(),
            },
        };
        let tops = b.ridge(&places);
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
                    _ if self.sticks[*stick].pries() => self.tops.loose_top,
                    PartKind::Rafter | PartKind::Edge | PartKind::Jack => self.tops.rafter_top,
                    PartKind::Hip => self.tops.hip_top,
                    _ => f64::MAX,
                };
                b.iy =
                    b.iy.min(k * 1000.0 * LINK_MM * LINK_MM * LINK_MM / (12.0 * b.e));
                if self.upright(*joints) && own == PartKind::Purlin {
                    b.iz = b.iy;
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
        [PartKind::Hip, PartKind::Purlin, PartKind::Ridge]
            .into_iter()
            .find_map(on)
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

/// The joints of the ridge by their places along it.
type Tops = Vec<(f64, usize)>;
/// The joints of the hips by the corner (0 to 3) and how far in they are.
type Hips = Vec<Vec<(f64, usize)>>;

/// The corners of a hip roof: at the low or the high end along x and along y.
const CORNERS: [(bool, bool); 4] = [(false, false), (true, false), (true, true), (false, true)];

fn near(all: &[(f64, usize)], at: f64) -> Option<usize> {
    let best = all
        .iter()
        .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))?;
    ((best.0 - at).abs() < 3.0).then_some(best.1)
}

impl Builder<'_> {
    /// The ridge board over the tops of the rafters, with its posts.
    fn ridge(&mut self, places: &[Vec<f64>]) -> Tops {
        let Some(r) = ridge(self.s) else {
            return Vec::new();
        };
        let mut at: Vec<(f64, Stop)> = Vec::new();
        for (f, v) in self.s.faces.iter().zip(places) {
            if f.along_x == r.along_x {
                let on = v.iter().filter(|s| f.top(**s) > f.deep - 1.0);
                at.extend(on.map(|s| (*s, Stop::Free)));
            }
        }
        at.extend([(r.lo, Stop::Free), (r.hi, Stop::Free)]);
        at.extend(self.plan.ridge_posts.iter().map(|p| (p.0, Stop::Post)));
        let mut at = apart(at);
        // A plate on the concrete right under it is held up all along.
        let on = self.s.at_ridge.on.is_some();
        if on {
            at.iter_mut().for_each(|a| a.1 = Stop::Beam);
        }
        let mut tops = Vec::new();
        let mut x = Self::stick(PartKind::Ridge);
        for (s, stop) in &at {
            let v = if r.along_x {
                [*s, r.pos, r.z]
            } else {
                [r.pos, *s, r.z]
            };
            let j = self.joint(v);
            // Bracing holds it along itself. Under a hip roof the battens hold it there, across
            // itself and along: nailed to all the rafters they keep those from leaning over, and
            // four hips with a ridge between them alone would go down at one of its ends and up
            // at the other.
            if self.s.kind != RoofKind::Hip {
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
            self.beam(x);
        }
        for (s, top) in self.plan.ridge_posts.clone() {
            if let Some(j) = near(&tops, s) {
                self.post(j, top);
            }
        }
        tops
    }

    /// A post from the concrete at `z` up to the joint `j`.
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

    fn hips(&mut self, places: &[Vec<f64>], tops: &Tops) -> Hips {
        if self.s.kind != RoofKind::Hip {
            return Vec::new();
        }
        let [x0, y0, x1, y1] = self.s.around;
        let r = ridge(self.s);
        let mut out = Vec::new();
        let mut posts: Vec<Vec<(f64, f64)>> = Vec::new();
        for (cx, cy) in CORNERS {
            // The two slopes that meet there.
            let beside = |f: &&Face| {
                let high = if f.along_x { cy } else { cx };
                (f.inwards < 0.0) == high
            };
            let two: Vec<usize> = (0..4).filter(|i| beside(&&self.s.faces[*i])).collect();
            let deep = self.s.faces[two[0]].deep;
            let mut at = vec![
                (-self.s.faces[two[0]].eaves, Stop::Free),
                (0.0, Stop::Plate),
            ];
            let mut lowest = [deep; 2];
            if let Some((_, to)) = self.s.faces[two[0]].band {
                at.push((to, Stop::Break));
            }
            for (corner, &i) in lowest.iter_mut().zip(&two) {
                let f = &self.s.faces[i];
                // The end of the eaves this corner is at.
                let low = if f.along_x { !cx } else { !cy };
                let from = |s: f64| if low { s - f.from } else { f.to - s };
                let jacks = places[i].iter().map(|s| (from(*s), f.top(*s)));
                let mine = jacks.filter(|(u, top)| (u - top).abs() < 1.0 && *top < f.deep - 1.0);
                let mut own: Vec<f64> = mine.map(|x| x.0).collect();
                at.extend(own.iter().map(|u| (*u, Stop::Free)));
                // The corner of the eaves beyond the last short one hangs on the hip: that one
                // carries half of a bay on that side too.
                own.sort_by(f64::total_cmp);
                if let Some(t) = own.first() {
                    let bay = own
                        .windows(2)
                        .next()
                        .map_or(self.plan.spacing, |w| w[1] - w[0]);
                    *corner = (t - bay.min(self.plan.spacing) / 2.0).max(0.0);
                }
            }
            // On a beam that crosses under the hip it has a post.
            let mut under = at_corner(self.s, &self.plan.hips, cx, cy);
            let bend = self.s.faces[two[0]].band.map(|b| b.1);
            let by_bend = |l: &Line| bend.is_some_and(|b| (l.t - b).abs() < self.plan.hip_clear);
            under.retain(|l| l.direct || !by_bend(l));
            let mut stood = standing(under);
            let stop = |l: &Line| if l.direct { Stop::Beam } else { Stop::Post };
            at.extend(stood.iter().map(|l| (l.t, stop(l))));
            stood.retain(|l| !l.direct);
            posts.push(stood.iter().map(|l| (l.t, l.top)).collect());
            at.push((deep, Stop::Top));
            let at = apart(at);
            let place = |t: f64| -> V3 {
                let f = &self.s.faces[two[0]];
                let x = if cx { x1 - t } else { x0 + t };
                let y = if cy { y1 - t } else { y0 + t };
                [x, y, f.z + f.rise(t)]
            };
            let end = place(deep);
            let along = |v: V3| {
                if r.is_some_and(|r| r.along_x) {
                    v[0]
                } else {
                    v[1]
                }
            };
            let to = near(tops, along(end)).or(tops.first().map(|t| t.1));
            let mut x = Self::stick(PartKind::Hip);
            let mut nodes = Vec::new();
            let mut before = end;
            for (t, stop) in at {
                let here = if stop == Stop::Top {
                    short_of(before, end, LINK_MM)
                } else {
                    place(t)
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
            x.bends = bends(self.s.faces[two[0]].band, &x.at);
            let i = self.string(x, to, None);
            self.n
                .corners
                .push((i, [0, 1].map(|k| (two[k], lowest[k]))));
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
                let top = f.top(s);
                let mut at = vec![(-f.eaves, Stop::Free), (0.0, Stop::Plate)];
                if let Some((_, to)) = f.band.filter(|b| b.1 > 1.0 && b.1 < top - 100.0) {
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
                let edge = !f.hips && (k == 0 || k + 1 == v.len());
                let kind = match (top < f.deep - 1.0, edge) {
                    (true, _) => PartKind::Jack,
                    (_, true) => PartKind::Edge,
                    _ => PartKind::Rafter,
                };
                let mut x = Self::stick(kind);
                (x.face, x.s) = (Some(i), s);
                (x.wide, x.hangs, x.eased) = self.strip(f, v, k);
                let mut before = f.at(s, top);
                for (t, stop) in at {
                    let here = if stop == Stop::Top {
                        short_of(before, f.at(s, top), LINK_MM)
                    } else {
                        f.at(s, t)
                    };
                    before = f.at(s, t);
                    let j = self.joint(here);
                    // Aside it cannot go; its top goes where what it leans on goes.
                    let (aside, along) = (usize::from(!f.along_x), usize::from(f.along_x));
                    let mut h = [false; 6];
                    h[aside] = stop != Stop::Top;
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
                            let k = if f.hips { 0.0 } else { self.plan.gives.rafter };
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
                let to = if shed {
                    None
                } else if top < f.deep - 1.0 {
                    let low = s - f.from < f.to - s;
                    let high_side = f.inwards < 0.0;
                    let (cx, cy) = if f.along_x {
                        (!low, high_side)
                    } else {
                        (high_side, !low)
                    };
                    let c = CORNERS.iter().position(|q| *q == (cx, cy)).unwrap_or(0);
                    near(&hips[c], top)
                } else {
                    let end = f.at(s, top);
                    let r = ridge(self.s);
                    let along = if r.is_some_and(|r| r.along_x) {
                        end[0]
                    } else {
                        end[1]
                    };
                    near(tops, along).or(tops.first().map(|t| t.1))
                };
                x.bends = bends(f.band, &x.at);
                self.string(x, to, None);
            }
        }
        crossed
    }

    /// The strip of the roof the rafter `k` of a slope carries: half way to its neighbours, and
    /// at a gable the eaves of the gable, that hang on it and pull up at one farther in; what
    /// part of it those are, and whether it is the one farther in.
    fn strip(&self, f: &Face, v: &[f64], k: usize) -> (f64, f64, bool) {
        let half = |a: usize, b: usize| (v[b] - v[a]) / 2.0;
        let n = v.len();
        let step = self.plan.spacing;
        let before = if k > 0 { half(k - 1, k) } else { 0.0 };
        let after = if k + 1 < n { half(k, k + 1) } else { 0.0 };
        let (mut wide, mut eased) = (before + after, false);
        let mut beyond = 0.0;
        if f.hips {
            // Beyond the last one as much as on its other side, no farther than the corner.
            if k == 0 {
                wide += (step / 2.0).min(after).min(f.top(v[k]));
            }
            if k + 1 == n {
                wide += (step / 2.0).min(before).min(f.top(v[k]));
            }
        } else if f.rake > 0.0 && n > 1 {
            let bay = v[1] - v[0];
            let back = (f.rake / bay).ceil().max(1.0) as usize;
            let arm = v[back.min(n - 1)] - v[0];
            if k == 0 || k + 1 == n {
                beyond = f.rake * (1.0 + f.rake / (2.0 * arm));
                wide += beyond;
            }
            if k == back || k + 1 + back == n {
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
            let clear = |s: f64| {
                let hip =
                    f.hips && (s - f.from - l.t < POST_CLEAR_MM || f.to - s - l.t < POST_CLEAR_MM);
                !hip
            };
            // Nor does one stand at the very end of the concrete: where the last rafter does, the
            // post is beside it, farther in.
            let ends = [l.lo + LAST_MM, l.hi - LAST_MM];
            let may = |s: f64| clear(s) && s >= ends[0] - 1.0 && s <= ends[1] + 1.0;
            for at in ends {
                let out = |s: &f64| {
                    if at == ends[0] {
                        *s < at - 1.0
                    } else {
                        *s > at + 1.0
                    }
                };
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
            let posts = evenly(&x.at[first..=last], step);
            let posts: Vec<usize> = posts.into_iter().map(|i| first + i).collect();
            for &i in &posts {
                x.stops[i] = Stop::Post;
            }
            let stand: Vec<usize> = posts.iter().map(|i| x.nodes[*i]).collect();
            self.beam(x);
            for j in stand {
                self.post(j, l.top);
            }
        }
    }
}

/// The wind: where it blows to.
pub const WINDS: [(bool, bool); 4] = [(false, true), (false, false), (true, true), (true, false)];

/// What lies on the slopes: kilopascals.
#[derive(Clone, Debug, PartialEq)]
pub struct On {
    pub heavy: f64,
    pub light: f64,
    pub repair: f64,
    pub wind: f64,
    /// By the ways the snow lies: on each plane of the roof, by the plan.
    pub snow: Vec<Vec<f64>>,
    /// What the boards that carry the eaves weigh more than the battens in whose place they lie:
    /// on the last rafters of a gable, or on the hips, N/mm.
    pub boards: f64,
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
        let high =
            ridge(s).map_or_else(|| s.faces[0].z + s.faces[0].rise(s.faces[0].deep), |r| r.z);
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
        let beyond = if f.hips { f.eaves } else { f.rake };
        let (low, end) = (t + f.eaves, (at - f.from).min(f.to - at) + beyond);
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
            let far = if self.up { at - f.from } else { f.to - at } + beyond;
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

impl Net {
    /// A load on the strips of all rafters: by the slope or by the plan, downwards, `kpa` at a
    /// place of a slope.
    pub fn down(&self, s: &Shape, by_plan: bool, kpa: &dyn Fn(usize, f64) -> f64) -> Vec<Put> {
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
                let q = kpa(i, mid) * 1e-3 * x.wide * if by_plan { flat } else { 1.0 };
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
        out.extend(self.on_corners(s, by_plan, kpa));
        out
    }

    /// What hangs on the last rafters of a gable, or on the hips, `q` N/mm of each.
    pub fn on_edges(&self, q: f64) -> impl Iterator<Item = Put> + '_ {
        let last = |k: PartKind| matches!(k, PartKind::Edge | PartKind::Hip);
        let own = self.sticks.iter().filter(move |x| last(x.kind) && q > 0.0);
        own.flat_map(|x| &x.bars).map(move |bar| Put::Bar {
            bar: *bar,
            from: 0.0,
            to: self.length(*bar),
            q: [[0.0, 0.0, -q]; 2],
        })
    }

    /// The corners of the eaves, that hang on the hips.
    fn on_corners(&self, s: &Shape, by_plan: bool, kpa: &dyn Fn(usize, f64) -> f64) -> Vec<Put> {
        let mut out = Vec::new();
        for (i, two) in &self.corners {
            let x = &self.sticks[*i];
            let f = &s.faces[two[0].0];
            let to = two[0].1.max(two[1].1);
            let tan = f.tan_at(0.0);
            let slope = if by_plan {
                1.0
            } else {
                (1.0 + tan * tan).sqrt()
            };
            // Of both slopes a triangle with its point at the corner: as wide at each place of
            // the hip as that is far in.
            let of = |(i, to): &(usize, f64)| {
                let side = f.eaves + to;
                side * side * kpa(*i, -f.eaves / 2.0) / 2.0
            };
            let all = two.iter().map(of).sum::<f64>() * 1e-3 * slope;
            let on: Vec<usize> = (0..x.bars.len())
                .filter(|k| (x.at[*k] + x.at[k + 1]) / 2.0 < to)
                .collect();
            let long: f64 = on.iter().map(|k| self.length(x.bars[*k])).sum();
            for k in on {
                let q = [[0.0, 0.0, -all / long]; 2];
                let bar = x.bars[k];
                out.push(Put::Bar {
                    bar,
                    from: 0.0,
                    to: self.length(bar),
                    q,
                });
            }
        }
        out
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
            hips: false,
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
        let mut s = Shape {
            faces: vec![slope(0.0, 1.0), slope(9_000.0, -1.0)],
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
        assert_eq!(under_ridge(&s, 2_400.0, &plan), high);
        // Without the higher one they stand on the lower.
        s.under.pop();
        let low = [4_950.0, 7_200.0, 9_450.0].map(|at| (at, 6_400.0));
        assert_eq!(under_ridge(&s, 2_400.0, &plan), low);
    }
}
