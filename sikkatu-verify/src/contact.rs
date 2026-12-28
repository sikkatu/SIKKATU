// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the parts of a house lie on each other and beside each other (PR 5.4): by their bodies, as
//! the concrete is poured and the walls are laid, where `load-path` follows the lines of the frame.
//!
//! * `floating`: from every part that bears one can go down to the foundation from one part to
//!   another it touches; one that touches none of them hangs in the air (`element-floating`).
//! * `bearing`: a column stands on its cap or raft with the whole of its foot, a beam is no wider
//!   than the column it lies on, an edge of a slab comes over the beam beside it, a flight of a stair
//!   comes to a floor at both of its ends. What does not is `bearing-missing`; what lies on less than
//!   bars need to be held there, 5 diameters and the concrete over their ends, is
//!   `bearing-length-low`. A part `load-path` finds without a support is not told of twice.
//! * `overlap`: no two parts are in one place by more than a millimetre (`element-overlap`). Parts
//!   poured as one go into each other where they are joined: a beam into a column, a slab into a
//!   beam, two beams that cross. It is an error between parts that bear, a warning where one of them
//!   is a wall. Parts far from each other are left out by their boxes first ([`near`]).
//! * `relations`: what the model says of which part belongs to which is what their places say: the
//!   piles of a cap are under it, the stairs of a slab go through it, an opening is in its wall
//!   (`relation-mismatch`, a warning).
//!
//! Places are in halves of a millimetre, so that a beam of an odd width is told as it is.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::json;
use sikkatu_geom::{intersection, without, Location, Poly, Pt};
use sikkatu_model::catalog::STAIR_WAIST_MM;
use sikkatu_model::extent::wall_left;
use sikkatu_model::facade::flank_rect;
use sikkatu_model::landing::{self, Edge};
use sikkatu_model::lang::{object, ByLang, TextFile};
use sikkatu_model::{
    Code, FootingKind, GrdId, Issue, Node, Project, Rect, SecId, Severity, Slab, Stair, StairKind,
    StairStart, Xy,
};
use sikkatu_norms::NormPackage;

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::concrete::{corners, stair, Block};
use crate::structure::{unheld, NO_FRAME};

pub const FLOATING: &str = "floating";
pub const BEARING: &str = "bearing";
pub const OVERLAP: &str = "overlap";
pub const RELATIONS: &str = "relations";

/// Two parts may differ from what they should be by this, mm.
const TOL_MM: f64 = 1.0;
/// An edge of a slab so near to a beam was to lie on it, mm.
const NEAR_MM: f64 = 500.0;
/// The bars of a beam or a slab that end over its support are no thinner than this, mm.
const BAR_MM: f64 = 12.0;
/// Where the package says nothing of the bars, mm.
const REST_MM: f64 = 80.0;

/// The texts of the checks (`data/texts_<lang>.json`, object `contact_check`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    /// `{has}` of `{needs}` mm.
    length: String,
    /// A pile of `{cap}` is not under it; the cap `{cap}` does not name it; the column it is of is
    /// not over `{cap}`.
    pile_place: String,
    pile_list: String,
    pile_column: String,
    /// The stair `{stair}` goes through a slab that does not name it, or does not go through one
    /// that does.
    stair_through: String,
    stair_beside: String,
    /// It goes out of the wall `{wall}`.
    opening: String,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "contact_check", &T)
}

/// What a body is of. Beams say whether they go along X.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Column,
    Beam(bool),
    Slab,
    Grade(bool),
    /// A cap or a raft.
    Base,
    Pile,
    Stair,
    Wall,
}

/// A part of the house as it is built.
struct Body<'p> {
    id: &'p str,
    kind: Kind,
    /// On the plan, with the openings in it.
    plan: Poly,
    holes: Vec<Poly>,
    z: [f64; 2],
    slope: Option<Slope>,
}

/// A flight: where it begins on the plan, the way it goes, and its contour along that and in
/// height.
struct Slope {
    from: [f64; 2],
    way: [f64; 2],
    contour: Vec<[f64; 2]>,
}

impl Slope {
    /// From where to where along it a part of the plan is.
    fn along(&self, part: &Poly) -> [f64; 2] {
        let reach = part.points().iter().map(|p| {
            let x = p.x as f64 / 2.0 - self.from[0];
            let y = p.y as f64 / 2.0 - self.from[1];
            x * self.way[0] + y * self.way[1]
        });
        reach.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], u| {
            [a.min(u), b.max(u)]
        })
    }

    /// Where over a part of the plan it is between two heights, and how high it is there, mm.
    fn shares(&self, z: [f64; 2], part: Poly) -> (Poly, f64) {
        /// Wider than any flight.
        const WIDE: f64 = 1e5;
        let [low, high] = self.along(&part);
        let cut = clipped(&self.contour, [[low, z[0]], [high, z[1]]]);
        if cut.len() < 3 {
            return (part, 0.0);
        }
        let u = cut.iter().map(|p| p[0]);
        let ends = [
            u.clone().fold(f64::INFINITY, f64::min),
            u.fold(f64::NEG_INFINITY, f64::max),
        ];
        let at = |u: f64, v: f64| {
            [
                self.from[0] + self.way[0] * u - self.way[1] * v,
                self.from[1] + self.way[1] * u + self.way[0] * v,
            ]
        };
        let [a, b] = ends;
        let strip = poly(&[at(a, -WIDE), at(b, -WIDE), at(b, WIDE), at(a, WIDE)]);
        let here = intersection(&part, &strip).unwrap_or_default();
        let here = here.shapes.into_iter().next();
        let high = wide(&poly(&cut));
        here.map_or((part, 0.0), |s| (s.outer, high))
    }
}

/// Halves of a millimetre.
fn halves(v: f64) -> i64 {
    (v * 2.0).round() as i64
}

fn poly(points: &[[f64; 2]]) -> Poly {
    let points = points.iter().map(|p| Pt::new(halves(p[0]), halves(p[1])));
    Poly::new(points.collect()).to_ccw()
}

fn points(c: &[Xy]) -> Vec<[f64; 2]> {
    c.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]).collect()
}

fn boxed(at: [f64; 2], half: [f64; 2]) -> Vec<[f64; 2]> {
    let c = |x: f64, y: f64| [at[0] + x * half[0], at[1] + y * half[1]];
    vec![c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)]
}

fn of_rect(r: &Rect) -> Vec<[f64; 2]> {
    let [a, b] = [&r.min, &r.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    vec![a, [b[0], a[1]], b, [a[0], b[1]]]
}

/// The least and the largest of the coordinates of a contour.
fn around(p: &Poly) -> [[i64; 2]; 2] {
    let of = |f: fn(&Pt) -> i64| {
        let all = p.points().iter().map(f);
        (all.clone().min().unwrap_or(0), all.max().unwrap_or(0))
    };
    let (x, y) = (of(|q| q.x), of(|q| q.y));
    [[x.0, y.0], [x.1, y.1]]
}

/// How wide a contour is, by its area over half of its length, mm: a strip is as wide as it is.
fn wide(p: &Poly) -> f64 {
    let long: f64 = p
        .sides()
        .map(|(a, b)| {
            let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
            (dx * dx + dy * dy).sqrt()
        })
        .sum();
    p.area() as f64 / (long / 2.0).max(1.0) / 2.0
}

/// The part of a contour with corners outwards that is between two values of each coordinate.
fn clipped(contour: &[[f64; 2]], [low, high]: [[f64; 2]; 2]) -> Vec<[f64; 2]> {
    let mut out = contour.to_vec();
    for k in 0..2 {
        for (edge, sign) in [(low[k], 1.0), (high[k], -1.0)] {
            let inside = |p: &[f64; 2]| (p[k] - edge) * sign >= 0.0;
            let mut next = Vec::new();
            for (i, a) in out.iter().enumerate() {
                let b = &out[(i + 1) % out.len()];
                if inside(a) {
                    next.push(*a);
                }
                if inside(a) != inside(b) {
                    let t = (edge - a[k]) / (b[k] - a[k]);
                    next.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                }
            }
            out = next;
        }
    }
    out
}

impl Body<'_> {
    /// The box it is in, mm.
    fn bounds(&self) -> [[f64; 3]; 2] {
        let [a, b] = around(&self.plan).map(|p| p.map(|v| v as f64 / 2.0));
        [[a[0], a[1], self.z[0]], [b[0], b[1], self.z[1]]]
    }

    fn bears(&self) -> bool {
        self.kind != Kind::Wall
    }

    /// Its contour a little wider all round, when it is a rectangle.
    fn grown(&self) -> Poly {
        match self.plan.len() == 4 {
            true => {
                let [a, b] = around(&self.plan);
                let by = halves(TOL_MM);
                let c = [
                    [a[0] - by, a[1] - by],
                    [b[0] + by, a[1] - by],
                    [b[0] + by, b[1] + by],
                    [a[0] - by, b[1] + by],
                ];
                Poly::new(c.iter().map(|p| Pt::new(p[0], p[1])).collect())
            }
            false => self.plan.clone(),
        }
    }

    /// Between which heights it is over a part of the plan, by a flight as it goes there.
    fn over(&self, part: &Poly) -> [f64; 2] {
        const FAR: f64 = 1e6;
        let Some(s) = &self.slope else {
            return self.z;
        };
        let [low, high] = s.along(part);
        let here = clipped(&s.contour, [[low, -FAR], [high, FAR]]);
        let z = here.iter().map(|p| p[1]);
        [z.clone().fold(FAR, f64::min), z.fold(-FAR, f64::max)]
    }

    /// What two bodies have in common: each part of the plan, and how deep they are in each other
    /// there, mm.
    fn common(&self, other: &Body) -> Vec<(Poly, f64)> {
        let both = intersection(&self.plan, &other.plan).unwrap_or_default();
        let holes: Vec<Poly> = self.holes.iter().chain(&other.holes).cloned().collect();
        let mut out = Vec::new();
        for shape in both.shapes {
            let left = without(&shape.outer, &holes).unwrap_or_default();
            for part in left.shapes.into_iter().map(|s| s.outer) {
                let (part, high) = match (&self.slope, &other.slope) {
                    (Some(s), None) => s.shares(other.z, part),
                    (None, Some(s)) => s.shares(self.z, part),
                    _ => {
                        let (a, b) = (self.over(&part), other.over(&part));
                        (part, a[1].min(b[1]) - a[0].max(b[0]))
                    }
                };
                let deep = wide(&part).min(high);
                if deep > TOL_MM {
                    out.push((part, deep));
                }
            }
        }
        out
    }

    /// Whether two bodies touch.
    fn touches(&self, other: &Body) -> bool {
        let meets = |a: &Poly, b: &Poly| {
            let both = intersection(a, b).unwrap_or_default();
            both.shapes.iter().any(|s| {
                let (p, q) = (self.over(&s.outer), other.over(&s.outer));
                p[0].max(q[0]) - p[1].min(q[1]) <= TOL_MM
            })
        };
        meets(&self.grown(), &other.plan) || meets(&self.plan, &other.grown())
    }
}

/// The parts of the frame, the stairs and the walls as they are built.
fn bodies(p: &Project) -> Vec<Body<'_>> {
    let s = &p.structure;
    let axis = |id: &GrdId| {
        let g = p.grid.iter().find(|g| &g.id == id)?;
        Some(g.pos_mm.0 as f64)
    };
    let node = |n: &Node| Some([axis(&n.x)?, axis(&n.y)?]);
    let size = |id: &SecId| {
        let s = p.lib.sections.iter().find(|s| &s.id == id)?;
        Some([s.b_mm.0 as f64, s.h_mm.0 as f64])
    };
    let level = |id| p.levels.iter().find(|l| &l.id == id);
    let mut out: Vec<Body> = Vec::new();
    let mut put = |id, kind, plan: &[[f64; 2]], holes: &[Vec<[f64; 2]>], z: [f64; 2]| {
        out.push(Body {
            id,
            kind,
            plan: poly(plan),
            holes: holes.iter().map(|h| poly(h)).collect(),
            z,
            slope: None,
        });
    };
    for c in &s.columns {
        if let (Some(at), Some([b, h])) = (node(&c.node), size(&c.section)) {
            let half = if c.rotation_deg == 90 { [h, b] } else { [b, h] };
            let z = [c.bottom_z_mm.0 as f64, c.top_z_mm.0 as f64];
            put(
                c.id.as_str(),
                Kind::Column,
                &boxed(at, half.map(|v| v / 2.0)),
                &[],
                z,
            );
        }
    }
    // From the middle of one support to the middle of the other.
    let beam = |a: &Node, b: &Node, section: &SecId, top: f64| {
        let (a, b, [w, h]) = (node(a)?, node(b)?, size(section)?);
        let along_x = a[1] == b[1];
        let k = usize::from(!along_x);
        let mut half = [w / 2.0; 2];
        half[k] = (a[k] - b[k]).abs() / 2.0;
        let middle = [0, 1].map(|k| (a[k] + b[k]) / 2.0);
        Some((along_x, boxed(middle, half), [top - h, top]))
    };
    for b in &s.beams {
        let of = level(&b.level).and_then(|l| beam(&b.a, &b.b, &b.section, b.top(l).0 as f64));
        if let Some((along_x, plan, z)) = of {
            put(b.id.as_str(), Kind::Beam(along_x), &plan, &[], z);
        }
    }
    let ledges = landing::ledges(p);
    for f in &s.footings {
        let top = f.top_z_mm.0 as f64;
        let of = || beam(f.a.as_ref()?, f.b.as_ref()?, f.section.as_ref()?, top);
        match (f.kind, of()) {
            (FootingKind::GradeBeam, Some((along_x, plan, z))) => {
                put(f.id.as_str(), Kind::Grade(along_x), &plan, &[], z);
                // What it is wider by under a facing, and under the posts of a landing.
                let own = ledges.iter().filter(|l| l.0 == f.id).map(|l| l.1);
                for r in flank_rect(p, f).into_iter().chain(own) {
                    put(f.id.as_str(), Kind::Grade(along_x), &corners(&r), &[], z);
                }
            }
            (FootingKind::GradeBeam, None) => {}
            _ => {
                if let (Some(c), Some(h)) = (&f.contour, f.thickness_mm) {
                    let z = [top - h.0 as f64, top];
                    put(f.id.as_str(), Kind::Base, &points(c), &[], z);
                }
            }
        }
    }
    for q in &s.piles {
        if let Some([b, h]) = size(&q.section) {
            let head = q.head_z_mm.0 as f64;
            let z = [head - q.length_mm.0 as f64, head];
            let at = [q.x_mm.0 as f64, q.y_mm.0 as f64];
            put(
                q.id.as_str(),
                Kind::Pile,
                &boxed(at, [b / 2.0, h / 2.0]),
                &[],
                z,
            );
        }
    }
    for q in &s.slabs {
        let Some(l) = level(&q.level) else { continue };
        let top = q.top(l).0 as f64;
        let holes = p.arch.stairs.iter().filter(|t| q.holes.contains(&t.id));
        let holes: Vec<Vec<[f64; 2]>> = holes.map(|t| of_rect(&t.rect)).collect();
        let z = [top - q.thickness_mm.0 as f64, top];
        put(q.id.as_str(), Kind::Slab, &points(&q.contour), &holes, z);
    }
    for t in &p.arch.stairs {
        for b in stair(p, t) {
            let (plan, z, slope) = match b {
                Block::Plan { contour, z, .. } => (contour, z, None),
                Block::Slope {
                    from,
                    along,
                    wide,
                    contour,
                } => {
                    let at = |u: f64, v: f64| {
                        [
                            from[0] + along[0] * u - along[1] * v,
                            from[1] + along[1] * u + along[0] * v,
                        ]
                    };
                    let long = contour.iter().map(|q| q[0]).fold(0.0, f64::max);
                    let z = contour.iter().map(|q| q[1]);
                    let z = [
                        z.clone().fold(f64::INFINITY, f64::min),
                        z.fold(f64::NEG_INFINITY, f64::max),
                    ];
                    let plan = vec![at(0.0, 0.0), at(long, 0.0), at(long, wide), at(0.0, wide)];
                    let way = along;
                    (plan, z, Some(Slope { from, way, contour }))
                }
            };
            out.push(Body {
                id: t.id.as_str(),
                kind: Kind::Stair,
                plan: poly(&plan),
                holes: Vec::new(),
                z,
                slope,
            });
        }
    }
    for w in &p.arch.walls {
        let (Some(l), Some(ty)) = (
            level(&w.level),
            p.lib.wall_types.iter().find(|t| t.id == w.wall_type),
        ) else {
            continue;
        };
        let (a, b) = (
            [w.a.0 .0 as f64, w.a.1 .0 as f64],
            [w.b.0 .0 as f64, w.b.1 .0 as f64],
        );
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = (dx * dx + dy * dy).sqrt();
        if long < 1.0 {
            continue;
        }
        let (ux, uy) = (dx / long, dy / long);
        // The rooms are on the left of the way from `a` to `b`.
        let [inside, outside] = ty.faces();
        let at = |u: f64, v: f64| [a[0] + ux * u - uy * v, a[1] + uy * u + ux * v];
        for q in wall_left(p, w) {
            // Under a sloping top the lower of its two ends counts.
            let high = q.height_mm.min(q.height_to_mm).max(q.base_mm);
            let z0 = l.elevation_mm.0;
            out.push(Body {
                id: w.id.as_str(),
                kind: Kind::Wall,
                plan: poly(&[
                    at(q.from_mm, -outside),
                    at(q.to_mm, -outside),
                    at(q.to_mm, inside),
                    at(q.from_mm, inside),
                ]),
                holes: Vec::new(),
                z: [(z0 + q.base_mm) as f64, (z0 + high) as f64],
                slope: None,
            });
        }
    }
    out
}

/// The pairs of boxes that are nearer to each other than `by` along every axis, each once and in
/// the order of their numbers: along the first axis they are gone through from the least of them on.
pub fn near(boxes: &[[[f64; 3]; 2]], by: f64) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by(|a, b| boxes[*a][0][0].total_cmp(&boxes[*b][0][0]));
    let mut open: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for i in order {
        let own = &boxes[i];
        open.retain(|j| boxes[*j][1][0] + by >= own[0][0]);
        for j in &open {
            let other = &boxes[*j];
            if (1..3).all(|k| own[0][k] - by <= other[1][k] && other[0][k] - by <= own[1][k]) {
                out.push((i.min(*j), i.max(*j)));
            }
        }
        open.push(i);
    }
    out.sort_unstable();
    out
}

fn near_bodies(all: &[Body]) -> Vec<(usize, usize)> {
    let boxes: Vec<[[f64; 3]; 2]> = all.iter().map(Body::bounds).collect();
    near(&boxes, TOL_MM)
}

/// The parts that bear and hang in the air.
pub(crate) fn floating(p: &Project) -> BTreeSet<String> {
    let mut all = bodies(p);
    all.retain(Body::bears);
    let mut beside: Vec<Vec<usize>> = vec![Vec::new(); all.len()];
    for (i, j) in near_bodies(&all) {
        // The flights of a stair and its landing are one.
        if all[i].id == all[j].id || all[i].touches(&all[j]) {
            beside[i].push(j);
            beside[j].push(i);
        }
    }
    // From the piles up; before there are any from what is the lowest.
    let of = |kind: Kind| all.iter().any(|b| b.kind == kind);
    let lowest = all.iter().filter(|b| b.kind == Kind::Column);
    let lowest = lowest.map(|b| b.z[0]).fold(f64::INFINITY, f64::min);
    let root = |b: &Body| match (of(Kind::Pile), of(Kind::Base)) {
        (true, _) => b.kind == Kind::Pile,
        (_, true) => b.kind == Kind::Base,
        _ => b.kind == Kind::Column && b.z[0] <= lowest + TOL_MM,
    };
    let mut held: Vec<bool> = all.iter().map(root).collect();
    let mut next: Vec<usize> = (0..all.len()).filter(|i| held[*i]).collect();
    while let Some(i) = next.pop() {
        for j in &beside[i] {
            if !held[*j] {
                held[*j] = true;
                next.push(*j);
            }
        }
    }
    let left = all.iter().zip(held).filter(|(_, held)| !held);
    left.map(|(b, _)| b.id.to_string()).collect()
}

fn floating_issues(p: &Project) -> Vec<Issue> {
    let of = |id: String| Issue::new(Code::ElementFloating, vec![id], &[]);
    floating(p).into_iter().map(of).collect()
}

/// How far a beam, a slab or a landing has to come over what bears it, mm: its bars go on past the
/// face of that by some of their diameters, and there is concrete over their ends.
fn rest(norms: Option<&dyn NormPackage>) -> f64 {
    norms.map_or(REST_MM, |n| {
        let d = n.details();
        d.anchor.end_bars * BAR_MM + d.cover.over(d.cover.dry, BAR_MM, false)
    })
}

/// A part that does not lie on `on` as it has to: on nothing of it when `has` is not over nought,
/// else on so many millimetres of the `needs`.
fn lies(id: &str, on: &str, has: f64, needs: f64) -> Issue {
    let round = |v: f64| (v * 2.0).round() / 2.0;
    let ids = vec![id.to_string()];
    let (has, needs) = (round(has.max(0.0)), round(needs));
    let issue = match has > 0.0 {
        false => Issue::new(Code::BearingMissing, ids, &[]),
        true => {
            let detail = texts().length.replace("{has}", &format!("{has}"));
            let detail = detail.replace("{needs}", &format!("{needs}"));
            Issue::new(Code::BearingLengthLow, ids, &[("detail", detail)])
        }
    };
    issue
        .with_data("on", json!(on))
        .with_data("has_mm", json!(has))
        .with_data("needs_mm", json!(needs))
}

/// The columns that do not stand on their foundation with the whole of their foot, and the beams
/// that are wider than the columns they end on.
fn on_columns(all: &[Body], out: &mut Vec<Issue>) {
    let columns = || all.iter().filter(|b| b.kind == Kind::Column);
    for c in columns() {
        let base = all.iter().find(|b| {
            let under = (b.z[1] - c.z[0]).abs() <= TOL_MM && b.kind == Kind::Base;
            under
                && !intersection(&b.plan, &c.plan)
                    .unwrap_or_default()
                    .is_empty()
        });
        let Some(base) = base else { continue };
        let beyond = without(&c.plan, std::slice::from_ref(&base.plan)).unwrap_or_default();
        let beyond = beyond.shapes.iter().map(|s| wide(&s.outer));
        let beyond = beyond.fold(0.0, f64::max);
        if beyond > TOL_MM {
            let [a, b] = around(&c.plan);
            let side = (b[0] - a[0]).min(b[1] - a[1]) as f64 / 2.0;
            out.push(lies(c.id, base.id, side - beyond, side));
        }
    }
    for b in all {
        let Kind::Beam(along_x) = b.kind else {
            continue;
        };
        let k = usize::from(along_x);
        let [low, high] = around(&b.plan);
        for c in columns() {
            let [from, to] = around(&c.plan);
            // Its end is over the middle of the column.
            let middle = [0, 1].map(|k| (from[k] + to[k]) / 2);
            let ends = [low[1 - k], high[1 - k]].contains(&middle[1 - k]);
            let here = ends && low[k] <= middle[k] && middle[k] <= high[k];
            let holds = c.z[0] < b.z[1] && b.z[1] <= c.z[1] + TOL_MM;
            let beyond = (from[k] - low[k]).max(high[k] - to[k]) as f64 / 2.0;
            if here && holds && beyond > TOL_MM {
                let side = (high[k] - low[k]) as f64 / 2.0;
                out.push(lies(b.id, c.id, side - beyond, side));
            }
        }
    }
}

/// The edges of a slab that do not come over the beam beside them.
fn edges(s: &Body, all: &[Body], needs: f64, out: &mut Vec<Issue>) {
    let mm = |v: i64| v as f64 / 2.0;
    let slabs = || {
        let level = |b: &&Body| b.kind == Kind::Slab && (b.z[1] - s.z[1]).abs() <= TOL_MM;
        all.iter().filter(level).filter(|b| b.id != s.id)
    };
    for (a, b) in s.plan.sides() {
        let along_x = a.y == b.y;
        if along_x == (a.x == b.x) {
            continue;
        }
        // The slab is on the left of the way round it: which way is out of it.
        let (pos, from, to, out_is_up) = match along_x {
            true => (a.y, a.x.min(b.x), a.x.max(b.x), a.x > b.x),
            false => (a.x, a.y.min(b.y), a.y.max(b.y), a.y < b.y),
        };
        let k = usize::from(along_x);
        let mut best: Option<(f64, &str)> = None;
        for q in all {
            let runs = matches!(q.kind, Kind::Beam(x) | Kind::Grade(x) if x == along_x);
            if !runs || (q.z[1] - s.z[1]).abs() > TOL_MM {
                continue;
            }
            let [low, high] = around(&q.plan);
            let shared = high[1 - k].min(to) - low[1 - k].max(from);
            if 2 * shared < (to - from).min(high[1 - k] - low[1 - k]) {
                continue;
            }
            let width = mm(high[k] - low[k]);
            let axis = mm(low[k] + high[k]) / 2.0;
            // How far beyond the edge the axis of the beam is.
            let off = if out_is_up {
                axis - mm(pos)
            } else {
                mm(pos) - axis
            };
            if off.abs() > NEAR_MM {
                continue;
            }
            // What comes to the axis goes on over the whole beam.
            let has = if off <= TOL_MM {
                width
            } else {
                width / 2.0 - off
            };
            if best.is_none_or(|b| has > b.0) {
                best = Some((has, q.id));
            }
        }
        let Some((has, on)) = best.filter(|b| b.0 < needs - TOL_MM) else {
            continue;
        };
        // Beside another slab at this height that goes on there it is no edge.
        let beside = |d: i64| {
            let across = if out_is_up { pos + d } else { pos - d };
            let middle = (from + to) / 2;
            match along_x {
                true => Pt::new(middle, across),
                false => Pt::new(across, middle),
            }
        };
        let goes_on = slabs().any(|q| q.plan.locate(beside(2)) == Location::Inside);
        if !goes_on {
            out.push(lies(s.id, on, has, needs));
        }
    }
}

/// Whether a floor or a beam is at the height `z` near a place, but for the openings.
fn floor_at(all: &[Body], [x, y]: [f64; 2], z: f64) -> bool {
    let q = Pt::new(halves(x), halves(y));
    all.iter().any(|b| {
        matches!(b.kind, Kind::Slab | Kind::Beam(_) | Kind::Base)
            && (b.z[1] - z).abs() <= TOL_MM
            && b.plan.locate(q) != Location::Outside
            && !b.holes.iter().any(|h| h.locate(q) == Location::Inside)
    })
}

/// The ends of a stair with no floor beside them. The lowest storey stands on the ground.
fn ends(p: &Project, s: &Stair, all: &[Body], out: &mut Vec<Issue>) {
    /// So far beyond the end of a flight its floor has to be, or so far under it.
    const BESIDE_MM: [f64; 2] = [50.0, -100.0];
    let height = |id| {
        let l = p.levels.iter().find(|l| &l.id == id);
        l.map(|l| l.elevation_mm.0 as f64)
    };
    let (Some(low), Some(high)) = (height(&s.from), height(&s.to)) else {
        return;
    };
    let [min, max] = [&s.rect.min, &s.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    // Which way it goes, and where it starts on that.
    let (k, first, last, up) = match s.start_or_default() {
        StairStart::XMin => (0, min[0], max[0], 1.0),
        StairStart::XMax => (0, max[0], min[0], -1.0),
        StairStart::YMin => (1, min[1], max[1], 1.0),
        StairStart::YMax => (1, max[1], min[1], -1.0),
    };
    let sides = [0.25, 0.5, 0.75].map(|t| min[1 - k] + (max[1 - k] - min[1 - k]) * t);
    let floor = |at: f64, out: f64, z: f64| {
        let beside = |by: &f64| {
            sides.iter().any(|v| {
                let mut q = [*v; 2];
                q[k] = at + out * by;
                floor_at(all, q, z)
            })
        };
        BESIDE_MM.iter().any(beside)
    };
    let lowest = p.levels.iter().map(|l| l.elevation_mm.0).min();
    let ground = lowest.is_some_and(|l| l as f64 >= low - TOL_MM);
    let top = match s.kind {
        StairKind::Straight => floor(last, up, high),
        StairKind::UShape => floor(first, -up, high),
    };
    let foot = ground || floor(first, -up, low);
    for (held, on) in [(foot, &s.from), (top, &s.to)] {
        if !held {
            out.push(lies(s.id.as_str(), on.as_str(), 0.0, rest(None)));
        }
    }
}

fn bearing_issues(ctx: &CheckCtx) -> Vec<Issue> {
    let p = ctx.model;
    let all = bodies(p);
    let mut out = Vec::new();
    let needs = rest(ctx.norms);
    on_columns(&all, &mut out);
    for s in all.iter().filter(|b| b.kind == Kind::Slab) {
        edges(s, &all, needs, &mut out);
    }
    for s in &p.arch.stairs {
        ends(p, s, &all, &mut out);
        let far = landing::edge(p, s);
        if let Some(Edge::In(mm)) = far.filter(|e| (e.bearing_mm() as f64) < needs) {
            if mm > 0 {
                out.push(lies(s.id.as_str(), s.id.as_str(), mm as f64, needs));
            }
        }
    }
    // What has no support at all is told by `load-path`.
    let broken = unheld(p);
    out.retain(|i| !i.ids.iter().any(|id| broken.contains(id)));
    out
}

/// Whether a stair may be where another part is as well: its flights end in the floors, beside the
/// beams there, and columns stand a little inside of its rectangle.
fn beside_stair(s: &Stair, other: &Body, part: &Poly, deep: f64) -> bool {
    /// How far from its ends, and from its sides.
    const ENDS_MM: f64 = 300.0;
    const SIDES_MM: f64 = 175.0;
    /// `data/struct_rules.json`, `sizes.into_stair_mm`.
    const COLUMN_MM: f64 = 100.0;
    let [a, b] = around(part).map(|q| q.map(|v| v as f64 / 2.0));
    let [min, max] = [&s.rect.min, &s.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    let k = match s.start_or_default() {
        StairStart::XMin | StairStart::XMax => 0,
        StairStart::YMin | StairStart::YMax => 1,
    };
    let near = |k: usize, by: f64| b[k] <= min[k] + by || a[k] >= max[k] - by;
    match other.kind {
        Kind::Column => deep <= COLUMN_MM,
        Kind::Beam(_) | Kind::Slab | Kind::Grade(_) | Kind::Base => {
            near(k, ENDS_MM) || near(1 - k, SIDES_MM)
        }
        _ => false,
    }
}

/// Whether two parts that are in one place are built as one there.
fn joined(p: &Project, a: &Body, b: &Body, part: &Poly, deep: f64) -> bool {
    use Kind::{Base, Beam, Column, Grade, Pile, Slab, Stair, Wall};
    let stair = |id: &str| p.arch.stairs.iter().find(|s| s.id.as_str() == id);
    match (a.kind, b.kind) {
        (Column, Beam(_) | Slab | Grade(_) | Base) | (Beam(_) | Slab | Grade(_) | Base, Column) => {
            true
        }
        (Beam(x) | Grade(x), Beam(y) | Grade(y)) => x != y,
        (Beam(_) | Grade(_), Slab | Base) | (Slab | Base, Beam(_) | Grade(_)) => true,
        (Pile, Base | Grade(_)) | (Base | Grade(_), Pile) => true,
        // Its landing goes into the wall that bears it.
        (Stair, Wall) => stair(a.id).is_some_and(|s| lands_on(p, s, part)),
        (Wall, Stair) => stair(b.id).is_some_and(|s| lands_on(p, s, part)),
        (Stair, _) => stair(a.id).is_some_and(|s| beside_stair(s, b, part, deep)),
        (_, Stair) => stair(b.id).is_some_and(|s| beside_stair(s, a, part, deep)),
        // What stands less than half in a wall is built round.
        (Wall, Wall) | (Slab, Slab) => false,
        (Wall, o) | (o, Wall) => matches!(o, Column | Beam(_) | Grade(_)) && deep < thin(a, b),
        _ => false,
    }
}

/// Half of the thickness of the wall of two parts.
fn thin(a: &Body, b: &Body) -> f64 {
    let wall = if a.kind == Kind::Wall { a } else { b };
    let [low, high] = around(&wall.plan);
    (high[0] - low[0]).min(high[1] - low[1]) as f64 / 4.0
}

/// Whether the landing of a stair is at its place in the wall that bears it.
fn lands_on(p: &Project, s: &Stair, part: &Poly) -> bool {
    let Some(Edge::In(mm)) = landing::edge(p, s) else {
        return false;
    };
    let [a, b] = around(part).map(|q| q.map(|v| v as f64 / 2.0));
    let [min, max] = [&s.rect.min, &s.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    let far = mm as f64 + TOL_MM;
    match s.start_or_default() {
        StairStart::XMin => a[0] >= max[0] - TOL_MM && b[0] <= max[0] + far,
        StairStart::XMax => b[0] <= min[0] + TOL_MM && a[0] >= min[0] - far,
        StairStart::YMin => a[1] >= max[1] - TOL_MM && b[1] <= max[1] + far,
        StairStart::YMax => b[1] <= min[1] + TOL_MM && a[1] >= min[1] - far,
    }
}

/// The pairs of parts that are in one place, each once, with how deep they are in each other.
fn overlaps(p: &Project) -> BTreeMap<(String, String), (f64, bool)> {
    let all = bodies(p);
    let mut out: BTreeMap<(String, String), (f64, bool)> = BTreeMap::new();
    for (i, j) in near_bodies(&all) {
        let (a, b) = (&all[i], &all[j]);
        if a.id == b.id {
            continue;
        }
        for (part, deep) in a.common(b) {
            if joined(p, a, b, &part, deep) {
                continue;
            }
            let key = match a.id < b.id {
                true => (a.id.to_string(), b.id.to_string()),
                false => (b.id.to_string(), a.id.to_string()),
            };
            let had = out.entry(key).or_insert((0.0, a.bears() && b.bears()));
            had.0 = had.0.max(deep);
        }
    }
    out
}

fn overlap_issues(p: &Project) -> Vec<Issue> {
    let of = |((a, b), (deep, bear)): ((String, String), (f64, bool))| {
        let mut issue = Issue::new(Code::ElementOverlap, vec![a, b], &[]);
        if !bear {
            issue.severity = Severity::Warning;
        }
        issue.with_data("deep_mm", json!((deep * 2.0).round() / 2.0))
    };
    overlaps(p).into_iter().map(of).collect()
}

/// What the model says of a part and its place does not.
fn relation_issues(p: &Project) -> Vec<Issue> {
    let t = texts();
    let s = &p.structure;
    let mut out = Vec::new();
    let mut say = |ids: Vec<&str>, detail: String| {
        let ids = ids.into_iter().map(str::to_string).collect();
        out.push(Issue::new(
            Code::RelationMismatch,
            ids,
            &[("detail", detail)],
        ));
    };
    let axis = |id: &GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    let holds = |c: &[Xy], q: (i64, i64)| {
        let ring = c.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect();
        Poly::new(ring).locate(Pt::new(q.0, q.1)) != Location::Outside
    };
    for q in &s.piles {
        let Some(f) = s.footings.iter().find(|f| f.id == q.cap) else {
            continue;
        };
        let cap = |text: &str| text.replace("{cap}", f.id.as_str());
        let ids = vec![q.id.as_str(), f.id.as_str()];
        let Some(contour) = &f.contour else { continue };
        if !holds(contour, (q.x_mm.0, q.y_mm.0)) {
            say(ids.clone(), cap(&t.pile_place));
        }
        if !f.piles.contains(&q.id) {
            say(ids.clone(), cap(&t.pile_list));
        }
        let column = q.column.as_ref();
        let column = column.and_then(|id| s.columns.iter().find(|c| &c.id == id));
        let over = column.and_then(|c| Some((axis(&c.node.x)?, axis(&c.node.y)?)));
        if over.is_some_and(|at| !holds(contour, at)) {
            say(ids, cap(&t.pile_column));
        }
    }
    for f in &s.footings {
        for id in &f.piles {
            let pile = s.piles.iter().find(|q| &q.id == id);
            if pile.is_some_and(|q| q.cap != f.id) {
                let detail = t.pile_list.replace("{cap}", f.id.as_str());
                say(vec![id.as_str(), f.id.as_str()], detail);
            }
        }
    }
    for q in &s.slabs {
        for stair in &p.arch.stairs {
            let through = goes_through(p, q, stair);
            let said = q.holes.contains(&stair.id);
            if through != said {
                let text = if through {
                    &t.stair_through
                } else {
                    &t.stair_beside
                };
                let detail = text.replace("{stair}", stair.id.as_str());
                say(vec![q.id.as_str(), stair.id.as_str()], detail);
            }
        }
    }
    for o in &p.arch.openings {
        let Some(w) = p.arch.walls.iter().find(|w| w.id == o.host) else {
            continue;
        };
        let (dx, dy) = ((w.b.0 .0 - w.a.0 .0) as f64, (w.b.1 .0 - w.a.1 .0) as f64);
        let long = (dx * dx + dy * dy).sqrt();
        let (from, to) = (o.offset_mm.0, o.offset_mm.0 + o.width_mm.0);
        if from < 0 || to as f64 > long + TOL_MM {
            let detail = t.opening.replace("{wall}", w.id.as_str());
            say(vec![o.id.as_str(), w.id.as_str()], detail);
        }
    }
    out
}

/// Whether a stair comes up through a slab: it leads to the height of that, and a part of it more
/// than its waist is wide is in the contour.
fn goes_through(p: &Project, q: &Slab, s: &Stair) -> bool {
    let level = |id| p.levels.iter().find(|l| &l.id == id);
    let (Some(own), Some(to)) = (level(&q.level), level(&s.to)) else {
        return false;
    };
    if q.top(own) != to.elevation_mm {
        return false;
    }
    let both = intersection(&poly(&points(&q.contour)), &poly(&of_rect(&s.rect)));
    let parts = both.unwrap_or_default();
    parts
        .shapes
        .iter()
        .any(|x| wide(&x.outer) > STAIR_WAIST_MM as f64)
}

macro_rules! contact_check {
    ($name:ident, $id:expr, $codes:expr, $run:expr) => {
        pub struct $name;

        impl Check for $name {
            fn id(&self) -> &'static str {
                $id
            }

            fn scope(&self) -> Scope {
                Scope::Struct
            }

            fn codes(&self) -> Vec<Code> {
                $codes.to_vec()
            }

            fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
                let s = &ctx.model.structure;
                (s.columns.is_empty() && s.beams.is_empty() && s.slabs.is_empty())
                    .then_some(NO_FRAME)
            }

            fn run(&self, ctx: &CheckCtx) -> CheckReport {
                let run: fn(&CheckCtx) -> (Vec<Issue>, BTreeMap<String, f64>) = $run;
                let (issues, stats) = run(ctx);
                CheckReport {
                    check: $id,
                    scope: Scope::Struct,
                    model_hash: ctx.model.model_hash().ok(),
                    issues,
                    stats,
                }
            }
        }
    };
}

contact_check!(FloatingCheck, FLOATING, [Code::ElementFloating], |ctx| {
    (floating_issues(ctx.model), BTreeMap::new())
});
contact_check!(
    BearingCheck,
    BEARING,
    [Code::BearingMissing, Code::BearingLengthLow],
    |ctx| (bearing_issues(ctx), BTreeMap::new())
);
contact_check!(OverlapCheck, OVERLAP, [Code::ElementOverlap], |ctx| {
    let issues = overlap_issues(ctx.model);
    let pairs = issues.len() as f64;
    (
        issues,
        BTreeMap::from([("overlap_pairs".to_string(), pairs)]),
    )
});
contact_check!(RelationsCheck, RELATIONS, [Code::RelationMismatch], |ctx| {
    (relation_issues(ctx.model), BTreeMap::new())
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{verify_in, Beside};
    use serde_json::Value;
    use sikkatu_model::patch::apply_patch;
    use sikkatu_model::{from_json_str, Mm};

    const HOUSE_A: &str = include_str!("../../tests/fixtures/house-a/project.json");
    const HOUSE_B: &str = include_str!("../../tests/fixtures/house-b/project.json");

    fn house(text: &str) -> Project {
        from_json_str(text).unwrap()
    }

    /// The house with a patch to it.
    fn patched(patch: &str) -> Project {
        let mut doc: Value = serde_json::from_str(HOUSE_A).unwrap();
        apply_patch(&mut doc, &serde_json::from_str(patch).unwrap()).unwrap();
        house(&doc.to_string())
    }

    /// The codes of a check with the parts they are of.
    fn found(p: &Project, check: &dyn Check) -> Vec<(Code, Severity, Vec<String>)> {
        let r = verify_in(p, Some(Scope::Struct), Beside::default()).unwrap();
        let codes = check.codes();
        let mine = r.issues.into_iter().filter(|i| codes.contains(&i.code));
        mine.map(|i| (i.code, i.severity, i.ids)).collect()
    }

    fn ids(p: &Project, check: &dyn Check) -> Vec<String> {
        found(p, check).into_iter().flat_map(|f| f.2).collect()
    }

    #[test]
    fn the_samples_lie_well() {
        for text in [HOUSE_A, HOUSE_B] {
            let p = house(text);
            let r = verify_in(&p, Some(Scope::Struct), Beside::default()).unwrap();
            let codes: Vec<Code> = r.issues.iter().map(|i| i.code).collect();
            for check in [
                &FloatingCheck as &dyn Check,
                &BearingCheck,
                &OverlapCheck,
                &RelationsCheck,
            ] {
                assert!(r.checks_run.iter().any(|c| c == check.id()));
                assert!(
                    !codes.iter().any(|c| check.codes().contains(c)),
                    "{codes:?}"
                );
            }
            assert_eq!(r.stats["overlap_pairs"], 0.0);
        }
    }

    /// The boxes that are near by going along the first axis are those that are when each is
    /// compared with every other one.
    #[test]
    fn overlap_broadphase() {
        let all_with_all = |boxes: &[[[f64; 3]; 2]], by: f64| {
            let mut out = Vec::new();
            for (i, a) in boxes.iter().enumerate() {
                for (j, b) in boxes.iter().enumerate().skip(i + 1) {
                    if (0..3).all(|k| a[0][k] - by <= b[1][k] && b[0][k] - by <= a[1][k]) {
                        out.push((i, j));
                    }
                }
            }
            out
        };
        let p = house(HOUSE_B);
        let boxes: Vec<[[f64; 3]; 2]> = bodies(&p).iter().map(Body::bounds).collect();
        assert!(boxes.len() > 100);
        let pairs = near(&boxes, TOL_MM);
        assert_eq!(pairs, all_with_all(&boxes, TOL_MM));
        assert!(pairs.len() > boxes.len());
        // Random ones, some of them in a row, some of them alike.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut roll = |most: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % most) as f64
        };
        let mut met = 0;
        for _ in 0..200 {
            let count = 2 + roll(60) as usize;
            let boxes: Vec<[[f64; 3]; 2]> = (0..count)
                .map(|_| {
                    let low = [0; 3].map(|_| roll(40) * 100.0);
                    let size = [0; 3].map(|_| roll(12) * 100.0);
                    [low, [0, 1, 2].map(|k| low[k] + size[k])]
                })
                .collect();
            let pairs = near(&boxes, 1.0);
            assert_eq!(pairs, all_with_all(&boxes, 1.0));
            met += pairs.len();
        }
        assert!(met > 200);
    }

    /// Two partitions in one place are a warning, two slabs an error.
    #[test]
    fn overlap_nonbearing_is_warning() {
        let mut p = house(HOUSE_A);
        // The first partition once more, a little aside.
        let mut w = p.arch.walls.iter().find(|w| !w.external).unwrap().clone();
        let first = w.id.to_string();
        w.id = sikkatu_model::WalId::new(99);
        let aside = if w.a.0 == w.b.0 { [60, 0] } else { [0, 60] };
        for q in [&mut w.a, &mut w.b] {
            q.0 .0 += aside[0];
            q.1 .0 += aside[1];
        }
        p.arch.walls.push(w);
        p.meta.next_id.insert("wal".into(), 100);
        let all = found(&p, &OverlapCheck);
        assert!(!all.is_empty());
        let pair = [first, "wal-99".to_string()];
        assert!(all.iter().any(|f| pair.iter().all(|id| f.2.contains(id))));
        assert!(all.iter().all(|f| f.1 == Severity::Warning), "{all:?}");
        // A piece of a partition 100 mm long that is wholly within a column is not laid.
        let mut p = house(HOUSE_A);
        let node = &p.structure.columns[0].node;
        let axis = |id: &GrdId| p.grid.iter().find(|g| g.id == *id).unwrap().pos_mm;
        let at = Xy(axis(&node.x), axis(&node.y));
        let mut w = p.arch.walls.iter().find(|w| !w.external).unwrap().clone();
        (w.id, w.a, w.b) = (sikkatu_model::WalId::new(99), at, at);
        w.b.0 .0 += 100;
        p.arch.walls.push(w);
        assert_eq!(found(&p, &OverlapCheck), []);
        let slabs = patched(
            r#"[{"op": "replace", "path": "/struct/slabs/0/contour",
                 "value": [[3000, 4000], [6100, 4000], [6100, 7600], [3000, 7600]]}]"#,
        );
        let all = found(&slabs, &OverlapCheck);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].1, Severity::Error);
        assert_eq!(all[0].2, ["slb-1", "slb-2"]);
    }

    /// What the model says of its parts is what their places say; an opening moved past the end
    /// of its wall is not.
    #[test]
    fn relations_house_a() {
        let p = house(HOUSE_A);
        assert!(relation_issues(&p).is_empty());
        let of = |p: &Project| -> Vec<Vec<String>> {
            let all = relation_issues(p);
            assert!(all.iter().all(|i| i.severity == Severity::Warning));
            assert!(all.iter().all(|i| !i.message.contains('{')));
            all.into_iter().map(|i| i.ids).collect()
        };
        let mut moved = p.clone();
        let o = &mut moved.arch.openings[0];
        o.offset_mm = Mm(-200);
        let want = vec![vec![o.id.to_string(), o.host.to_string()]];
        assert_eq!(of(&moved), want);
        // A pile driven beside its cap, and one two caps name.
        let mut beside = p.clone();
        beside.structure.piles[0].x_mm.0 -= 600;
        assert_eq!(of(&beside), [["pil-1", "ftg-1"]]);
        let mut both = p.clone();
        let pile = both.structure.piles[0].id.clone();
        both.structure.footings[1].piles.push(pile);
        assert_eq!(of(&both), [["pil-1", "ftg-2"]]);
        // A stair in a slab that does not know of it.
        let mut closed = p.clone();
        for s in &mut closed.structure.slabs {
            s.holes.clear();
        }
        assert_eq!(of(&closed), [["slb-5", "str-1"]]);
    }

    /// A slab between the beams that comes to none of them.
    #[test]
    fn what_touches_nothing_hangs_in_the_air() {
        let p = house(HOUSE_A);
        let mut q = p.clone();
        let mut s = q.structure.slabs[0].clone();
        s.id = sikkatu_model::SlbId::new(7);
        s.contour = [(3500, 4500), (5500, 4500), (5500, 7100), (3500, 7100)]
            .iter()
            .map(|c| Xy::new(c.0, c.1))
            .collect();
        q.structure.slabs[0] = s;
        q.meta.next_id.insert("slb".into(), 8);
        assert_eq!(ids(&q, &FloatingCheck), ["slb-7"]);
        // It is told of once.
        let r = verify_in(&q, Some(Scope::Struct), Beside::default()).unwrap();
        assert!(r.issues.iter().all(|i| i.code != Code::LoadPathBroken));
        // Held by a beam at one side it does not hang: whether that is enough `load-path` says.
        for c in &mut q.structure.slabs[0].contour {
            c.0 .0 -= 450;
        }
        assert!(ids(&q, &FloatingCheck).is_empty());
        // Without piles, and without any foundation, the house stands on what there is.
        for f in &mut q.structure.footings {
            f.piles.clear();
        }
        q.structure.piles.clear();
        assert!(floating(&q).is_empty());
        q.structure.footings.clear();
        assert!(floating(&q).is_empty());
    }

    #[test]
    fn what_lies_too_near_to_an_edge() {
        let at = |x: i64| {
            let text = format!(
                r#"[{{"op": "replace", "path": "/struct/slabs/0/contour",
                     "value": [[{x}, 4000], [6000, 4000], [6000, 7600], [{x}, 7600]]}}]"#
            );
            let all = found(&patched(&text), &BearingCheck);
            all.into_iter().map(|f| f.0).collect::<Vec<Code>>()
        };
        // The beam goes from 2900 to 3100: five diameters of 12 mm and 20 mm of concrete.
        assert_eq!(at(3000), []);
        // A millimetre less is let pass.
        assert_eq!(at(3021), []);
        assert_eq!(at(3022), [Code::BearingLengthLow]);
        assert_eq!(at(3099), [Code::BearingLengthLow]);
        assert_eq!(at(3100), [Code::BearingMissing]);
        assert_eq!(at(3400), [Code::BearingMissing]);
        // A column half off its cap, and one thinner than its beams.
        let p = house(HOUSE_A);
        let mut off = p.clone();
        for v in off.structure.footings[0].contour.iter_mut().flatten() {
            v.0 .0 = v.0 .0.max(3000);
        }
        let all = found(&off, &BearingCheck);
        assert_eq!(
            all,
            [(
                Code::BearingLengthLow,
                Severity::Error,
                vec!["col-1".to_string()]
            )]
        );
        let mut thin = p.clone();
        let section = thin.structure.columns[0].section.clone();
        let of = |p: &mut Project, id: &SecId, b: i64| {
            let s = p.lib.sections.iter_mut().find(|s| &s.id == id).unwrap();
            (s.b_mm, s.h_mm) = (Mm(b), Mm(b));
        };
        of(&mut thin, &section, 180);
        let all = found(&thin, &BearingCheck);
        assert!(!all.is_empty());
        assert!(all
            .iter()
            .all(|f| f.0 == Code::BearingLengthLow && f.2[0].starts_with("bem")));
    }

    /// A beam through the middle of a stair, two columns side by side.
    #[test]
    fn what_is_in_one_place() {
        let mut p = house(HOUSE_A);
        // The stair goes from 6850 to 8750 along X and from 8200 to 11100 along Y: a new line
        // of the grid through its middle.
        let mut axis = p
            .grid
            .iter()
            .find(|g| g.pos_mm == Mm(7600))
            .unwrap()
            .clone();
        axis.id = GrdId::new(90);
        axis.pos_mm = Mm(9700);
        p.grid.push(axis);
        let mut b = p.structure.beams[4].clone();
        b.id = sikkatu_model::BemId::new(90);
        (b.a.y, b.b.y) = (GrdId::new(90), GrdId::new(90));
        // Where its second flight is.
        (b.kind, b.top_z_mm) = (sikkatu_model::BeamKind::Roof, Some(Mm(2000)));
        p.structure.beams.push(b);
        let pairs: Vec<(String, String)> = overlaps(&p).into_keys().collect();
        assert_eq!(pairs, [("bem-90".to_string(), "str-1".to_string())]);
        // The same column 100 mm aside.
        let mut p = house(HOUSE_A);
        let mut axis = p
            .grid
            .iter()
            .find(|g| g.pos_mm == Mm(3000))
            .unwrap()
            .clone();
        axis.id = GrdId::new(90);
        axis.pos_mm = Mm(3100);
        p.grid.push(axis);
        let mut c = p.structure.columns[0].clone();
        c.id = sikkatu_model::ColId::new(90);
        c.node.x = GrdId::new(90);
        p.structure.columns.push(c);
        let pairs: Vec<(String, String)> = overlaps(&p).into_keys().collect();
        assert!(
            pairs.contains(&("col-1".to_string(), "col-90".to_string())),
            "{pairs:?}"
        );
    }
}
