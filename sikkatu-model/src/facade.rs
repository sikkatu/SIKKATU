// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the layers in front of the outside walls are (PR 4.9): the weights, the model of the
//! building and the drawings ask this one place.
//!
//! A layer passes in front of the columns and of the beams, so it goes on from storey to storey
//! and round the corners of the house; the core of the wall behind it stops at both
//! ([`crate::extent`]). At a corner that sticks out the layer of the wall along X covers the end
//! of that of the wall along Y; at one that goes in it stops at its face. The layers of the
//! lowest walls go down to the foundation, which the facing stands on. Under a slope of the roof
//! a layer ends as much lower as the slope falls on its way out, and under a floor or a flat roof
//! that goes out past the wall it ends there.
//!
//! The frame is not flush with the core everywhere. Where a column or a beam comes farther out,
//! the insulation is cut round it; where a beam is narrower, the insulation fills the recess
//! before it ([`Skin::slabs`]).

use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{Poly, Pt};

use crate::extent::Ring;
use crate::mep::{Hole, HostId};
use crate::roof::{slopes_of, Slope};
use crate::walls::{LayerOf, WallLayer};
use crate::{
    Flank, FlankSide, Footing, FootingKind, FtgId, Level, Mm, Node, Project, SecId, Wall, WallType,
};

/// A layer in front of one outside wall.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin<'a> {
    pub wall: &'a Wall,
    pub layer: &'a WallLayer,
    /// Its place among the layers of the wall, from the core outwards.
    pub at: usize,
    /// How far from the axis of the wall its two faces are, outwards.
    pub out: [f64; 2],
    /// Along the axis from the end `a`: before 0 and beyond the length at a corner.
    pub from_mm: f64,
    pub to_mm: f64,
    /// Its foot over the floor of the storey, below it on the lowest one.
    pub foot_mm: f64,
    /// Its top from `from_mm` to `to_mm`: how far along and how high.
    pub top: Vec<[f64; 2]>,
    /// The doors and windows: along from and to, and from the sill to the head.
    pub holes: Vec<[f64; 4]>,
    /// The openings for pipes and ducts, the same way. They are cut in its body, and weigh
    /// nothing worth reckoning.
    pub pipes: Vec<[f64; 4]>,
    /// Where a floor or a flat roof goes out over it past the wall: along from and to, and the
    /// underside of that, where it ends.
    pub over: Vec<[f64; 3]>,
}

/// A part of the frame seen from outside: along the wall from and to, from its foot to its top
/// over the floor of the storey, and how far from the axis its outside face is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    at: [f64; 4],
    out: f64,
}

/// A plate of a layer: its two faces from the axis outwards, and what it covers along the wall
/// and up, in parts with their holes.
#[derive(Clone, Debug, PartialEq)]
pub struct Slab {
    pub out: [f64; 2],
    pub parts: Vec<(Ring, Vec<Ring>)>,
}

impl Skin<'_> {
    /// The area it covers, mm².
    pub fn area(&self) -> f64 {
        let at = self.breaks();
        let under = at.windows(2).map(|w| {
            let middle = (w[0] + w[1]) / 2.0;
            let mean = (self.top_near(w[0], middle) + self.top_near(w[1], middle)) / 2.0;
            (w[1] - w[0]) * (mean - self.foot_mm).max(0.0)
        });
        let holes = self.holes.iter().map(|h| (h[1] - h[0]) * (h[3] - h[2]));
        under.sum::<f64>() - holes.sum::<f64>()
    }

    /// The height of its top at `t`.
    pub fn top_at(&self, t: f64) -> f64 {
        self.top_near(t, t)
    }

    /// The same at an end of a stretch without a break, whose middle is `middle`.
    pub fn top_near(&self, t: f64, middle: f64) -> f64 {
        let line: Vec<(f64, f64)> = self.top.iter().map(|q| (q[0], q[1])).collect();
        let over = self.over.iter().filter(|o| o[0] < middle && middle < o[1]);
        over.map(|o| o[2])
            .fold(crate::model::on_line(&line, t), f64::min)
    }

    /// Where its top bends or steps, with its two ends.
    pub fn breaks(&self) -> Vec<f64> {
        let mut at: Vec<f64> = self.top.iter().map(|q| q[0]).collect();
        at.extend(self.over.iter().flat_map(|o| [o[0], o[1]]));
        at.retain(|t| (self.from_mm..=self.to_mm).contains(t));
        at.sort_by(f64::total_cmp);
        at.dedup_by(|b, a| *b - *a < 1e-6);
        at
    }

    /// What it covers from outside, with its doors and windows cut out.
    fn outline(&self) -> Vec<Pt> {
        let foot = self.foot_mm;
        let mut ring = vec![pt(self.from_mm, foot), pt(self.to_mm, foot)];
        ring.extend(self.top.iter().rev().map(|q| pt(q[0], q[1])));
        ring.dedup();
        if ring.first() == ring.last() {
            ring.pop();
        }
        ring
    }

    /// Its body as plates one behind another. Of the insulation the parts of the frame that come
    /// farther out than the core are cut out, and it fills the recess where a beam does not come
    /// so far.
    pub fn slabs(&self, p: &Project) -> Vec<Slab> {
        let holes = self.holes.iter().chain(&self.pipes);
        let mut holes: Vec<Poly> = holes.map(|h| rect(*h)).collect();
        let highest = self.top.iter().map(|q| q[1]).fold(0.0, f64::max);
        let over = self.over.iter().filter(|o| o[2] < highest);
        holes.extend(over.map(|o| rect([o[0], o[1], o[2], highest + 1000.0])));
        let whole = Poly::new(self.outline());
        let plate =
            |out: [f64; 2], parts: Parts| (!parts.is_empty()).then_some(Slab { out, parts });
        holes.extend(through(p, self));
        // Only what lies on the core meets the frame: the air behind a facing clears it.
        if self.at > 0 || self.layer.of != LayerOf::Insulation {
            return plate(self.out, less(&whole, &holes)).into_iter().collect();
        }
        let faces = frame_faces(p, self.wall, [self.from_mm, self.to_mm]);
        let mut at: Vec<f64> = faces.iter().map(|f| f.out).collect();
        at.extend(self.out);
        at.retain(|v| *v <= self.out[1]);
        at.sort_by(f64::total_cmp);
        at.dedup();
        let mut all = Vec::new();
        for w in at.windows(2) {
            // What stands in the way of this plate.
            let before = faces.iter().filter(|f| f.out >= w[1]);
            let mut cut: Vec<Poly> = holes.to_vec();
            cut.extend(before.map(|f| rect(f.at)));
            let parts = if w[0] >= self.out[0] {
                less(&whole, &cut)
            } else {
                // In a recess: before the beams that end here, up to the outline of the layer. At a
                // corner it meets the recess of the other wall, one of the two runs through.
                let ends = [false, true].map(|b| past(&p.arch.walls, self.wall, b, [w[0], w[1]]));
                let (first, last) = (-ends[0], self.wall.length() + ends[1]);
                let mut parts = Vec::new();
                for f in faces.iter().filter(|f| f.out <= w[0]) {
                    let [from, to, foot, top] = f.at;
                    let (from, to) = (from.max(first), to.min(last));
                    let up = top.min(self.top_at((from + to) / 2.0));
                    if up > foot && to > from {
                        let face = rect([from, to, foot, up]);
                        parts.extend(less(&face, &cut));
                        cut.push(face);
                    }
                }
                parts
            };
            all.extend(plate([w[0], w[1]], parts));
        }
        all
    }
}

/// The beams that go out of the house through a layer, as one sees them from outside.
fn through(p: &Project, s: &Skin) -> Vec<Poly> {
    let w = s.wall;
    let (Some((along, outwards)), Some(l)) = (ways(w), p.levels.iter().find(|l| l.id == w.level))
    else {
        return Vec::new();
    };
    // Along the wall from its end `a`, and how far out of it.
    let place = |q: [f64; 2]| {
        let (x, y) = (q[0] - w.a.0 .0 as f64, q[1] - w.a.1 .0 as f64);
        [
            x * along[0] + y * along[1],
            x * outwards[0] + y * outwards[1],
        ]
    };
    let of = |b: &crate::Beam| -> Option<Poly> {
        let (c, d) = (place(node(p, &b.a)?), place(node(p, &b.b)?));
        let across = (c[0] - d[0]).abs() < 0.5;
        let out = c[1].max(d[1]) >= s.out[1] && c[1].min(d[1]) <= s.out[0];
        let [wide, h] = section(p, &b.section)?;
        let on = p.levels.iter().find(|x| x.id == b.level)?;
        let top = (b.top(on).0 - l.elevation_mm.0) as f64;
        let (from, to) = (c[0] - wide / 2.0, c[0] + wide / 2.0);
        let here = from < s.to_mm && s.from_mm < to && top > s.foot_mm;
        (across && out && here).then(|| rect([from, to, top - h, top]))
    };
    p.structure.beams.iter().filter_map(of).collect()
}

type Parts = Vec<(Ring, Vec<Ring>)>;

/// `of` without `cut`.
fn less(of: &Poly, cut: &[Poly]) -> Parts {
    let ring = |c: &Poly| -> Ring { c.points().iter().map(|q| (q.x, q.y)).collect() };
    let Ok(r) = sikkatu_geom::without(of, cut) else {
        return Vec::new();
    };
    let shapes = r.shapes.iter();
    let one = shapes.map(|s| (ring(&s.outer), s.holes.iter().map(ring).collect()));
    one.collect()
}

fn pt(x: f64, y: f64) -> Pt {
    let whole = |v: f64| (v + 0.5).floor() as i64;
    Pt::new(whole(x), whole(y))
}

fn rect([from, to, foot, top]: [f64; 4]) -> Poly {
    Poly::new(vec![
        pt(from, foot),
        pt(to, foot),
        pt(to, top),
        pt(from, top),
    ])
}

/// The unit vectors of a wall from above: along its axis and out of the house. The axis of an
/// outside wall goes counterclockwise round the house, so the outside is on its right.
pub fn ways(w: &Wall) -> Option<([f64; 2], [f64; 2])> {
    let (dx, dy) = (w.b.0 .0 - w.a.0 .0, w.b.1 .0 - w.a.1 .0);
    let len = w.length();
    if len == 0.0 {
        return None;
    }
    let along = [dx as f64 / len, dy as f64 / len];
    Some((along, [along[1], -along[0]]))
}

/// The type of a wall.
pub fn type_of<'a>(p: &'a Project, w: &Wall) -> Option<&'a WallType> {
    p.lib.wall_types.iter().find(|t| t.id == w.wall_type)
}

/// How far from its axis the face of a wall in the rooms is, whole mm: half its thickness, but
/// of an outside wall that is covered, which stands farther out.
pub fn inside_mm(p: &Project, w: &Wall) -> Option<i64> {
    type_of(p, w).map(|t| t.faces()[0] as i64)
}

/// The strip a wall takes of the plan with all that covers it; none of a slanted one.
pub fn body(p: &Project, w: &Wall) -> Option<Rect> {
    let ((ax, ay), (bx, by)) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
    let along_x = ay == by;
    if along_x == (ax == bx) {
        return None;
    }
    let usual = crate::program::plan_rules().wall_internal_mm / 2;
    let ty = type_of(p, w);
    let inside = ty.map_or(usual, |t| t.faces()[0] as i64);
    let outside = ty.map_or(usual, |t| t.faces()[1] as i64 + t.outside_mm());
    // The outside is on the right of the way from `a` to `b`.
    let (low, high) = match (if along_x { ax < bx } else { ay < by }) == along_x {
        true => (outside, inside),
        false => (inside, outside),
    };
    Some(if along_x {
        Rect::new(ax.min(bx), ay - low, ax.max(bx), ay + high)
    } else {
        Rect::new(ax - low, ay.min(by), ax + high, ay.max(by))
    })
}

/// How far from the axes of its outside walls the house ends, whole mm: as the walls of its plan
/// have it, and before there is a plan as what the user has said of them makes it.
pub fn outside_mm(p: &Project) -> i64 {
    let outer = p.arch.walls.iter().filter(|w| w.external);
    let made = outer
        .filter_map(|w| type_of(p, w))
        .map(WallType::out_mm)
        .max();
    made.unwrap_or_else(|| crate::walls::made(p).out_mm())
}

fn node(p: &Project, n: &Node) -> Option<[f64; 2]> {
    let at = |id: &crate::GrdId| {
        p.grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    Some([at(&n.x)?, at(&n.y)?])
}

fn section(p: &Project, id: &SecId) -> Option<[f64; 2]> {
    let s = p.lib.sections.iter().find(|s| &s.id == id)?;
    Some([s.b_mm.0 as f64, s.h_mm.0 as f64])
}

/// The columns and the beams a wall stands between and under, as one sees them from
/// outside; `ends`: how far its layers go. The columns of the corners go with both walls.
fn frame_faces(p: &Project, w: &Wall, ends: [f64; 2]) -> Vec<Face> {
    let mut out = column_faces(p, w);
    out.extend(beam_faces(p, w, ends));
    out
}

/// The columns and the beams in the plane of a wall: along it from and to, and from their foot to
/// their top over the floor of the storey. They may lie over each other.
pub fn frame_in(p: &Project, w: &Wall) -> Vec<[f64; 4]> {
    let faces = frame_faces(p, w, [0.0, w.length()]);
    faces.into_iter().map(|f| f.at).collect()
}

/// How far along the wall `w` from its end `a` the point `q` is, and how far aside of its line.
fn place(w: &Wall, along: [f64; 2], q: [f64; 2]) -> (f64, f64) {
    let (x, y) = (q[0] - w.a.0 .0 as f64, q[1] - w.a.1 .0 as f64);
    (x * along[0] + y * along[1], x * along[1] - y * along[0])
}

fn column_faces(p: &Project, w: &Wall) -> Vec<Face> {
    let (Some((along, _)), Some(l)) = (ways(w), p.levels.iter().find(|l| l.id == w.level)) else {
        return Vec::new();
    };
    let (len, z0) = (w.length(), l.elevation_mm.0 as f64);
    let high = l.height_mm.0 as f64;
    let mut out = Vec::new();
    for c in &p.structure.columns {
        let (Some(q), Some([b, h])) = (node(p, &c.node), section(p, &c.section)) else {
            continue;
        };
        let (t, aside) = place(w, along, q);
        let (low, up) = (c.bottom_z_mm.0 as f64 - z0, c.top_z_mm.0 as f64 - z0);
        if aside.abs() > 0.5 || up <= 0.5 || low >= high - 0.5 {
            continue;
        }
        let (sx, sy) = if c.rotation_deg % 180 == 0 {
            (b, h)
        } else {
            (h, b)
        };
        let half = (sx * along[0].abs() + sy * along[1].abs()) / 2.0;
        let deep = (sx * along[1].abs() + sy * along[0].abs()) / 2.0;
        // One beyond the end of the wall comes into it with its side.
        if t + half < 0.5 || t - half > len - 0.5 {
            continue;
        }
        out.push(Face {
            at: [t - half, t + half, low, up],
            out: deep,
        });
    }
    out
}

fn beam_faces(p: &Project, w: &Wall, ends: [f64; 2]) -> Vec<Face> {
    let (Some((along, _)), Some(l)) = (ways(w), p.levels.iter().find(|l| l.id == w.level)) else {
        return Vec::new();
    };
    // A wall goes up past its storey under a pitched roof, and there are beams there.
    let (z0, high) = (l.elevation_mm.0 as f64, w.most_height().0 as f64);
    let mut out = Vec::new();
    for bm in &p.structure.beams {
        let ends_of = (node(p, &bm.a), node(p, &bm.b));
        let ((Some(a), Some(b)), Some([wide, h])) = (ends_of, section(p, &bm.section)) else {
            continue;
        };
        let Some(on) = p.levels.iter().find(|x| x.id == bm.level) else {
            continue;
        };
        let top = bm.top(on).0 as f64 - z0;
        let ((ta, qa), (tb, qb)) = (place(w, along, a), place(w, along, b));
        if qa.abs() > 0.5 || qb.abs() > 0.5 || top <= 0.5 || top - h >= high - 0.5 {
            continue;
        }
        let (lo, hi) = (ta.min(tb).max(ends[0]), ta.max(tb).min(ends[1]));
        if hi - lo > 0.5 {
            out.push(Face {
                at: [lo, hi, top - h, top],
                out: wide / 2.0,
            });
        }
    }
    out
}

/// How far out of the axes of the outside walls the frame comes, whole mm: half the largest
/// column there and half the widest beam; before there is a frame, half the smallest column.
pub fn frame_out(p: &Project) -> i64 {
    let outer = p.arch.walls.iter().filter(|w| w.external);
    let faces = outer.flat_map(|w| frame_faces(p, w, [0.0, w.length()]));
    let most = faces.map(|f| f.out).fold(0.0, f64::max).ceil() as i64;
    most.max(crate::catalog::wall_data().frame_half_mm.column)
}

/// How far out of the axes of the outside walls the narrowest beam over them comes, whole mm;
/// before there is a frame, half the narrowest there is.
pub fn beams_out(p: &Project) -> i64 {
    let outer = p.arch.walls.iter().filter(|w| w.external);
    let faces = outer.flat_map(|w| beam_faces(p, w, [0.0, w.length()]));
    let least = faces.map(|f| f.out).min_by(f64::total_cmp);
    least.map_or(crate::catalog::wall_data().frame_half_mm.beam, |o| o as i64)
}

/// Whether the house has a corner at an end of the outside wall `w`, its end `b` when `last`, and
/// whether it sticks out there; `walls` are those of the house.
pub fn corner(walls: &[Wall], w: &Wall, last: bool) -> Option<bool> {
    let (along, _) = ways(w).filter(|_| w.a.0 == w.b.0 || w.a.1 == w.b.1)?;
    let here = if last { &w.b } else { &w.a };
    walls.iter().find_map(|v| {
        let joins = if last { &v.a } else { &v.b } == here;
        let near = v.external && v.level == w.level && v.id != w.id && joins;
        let (v, _) = near.then(|| ways(v)).flatten()?;
        // To the left where the corner sticks out, going round the house.
        let turn = match last {
            true => along[0] * v[1] - along[1] * v[0],
            false => v[0] * along[1] - v[1] * along[0],
        };
        (turn.abs() > 0.5).then_some(turn > 0.0)
    })
}

/// How far a layer whose faces are at `out` goes past the end of `w`, its end `b` when `last`:
/// below zero it stops before it.
pub fn past(walls: &[Wall], w: &Wall, last: bool, out: [f64; 2]) -> f64 {
    // The wall along X runs through.
    let through = w.a.1 == w.b.1;
    match (corner(walls, w, last), through) {
        (None, _) => 0.0,
        (Some(true), true) => out[1],
        (Some(true), false) => out[0],
        (Some(false), true) => -out[0],
        (Some(false), false) => -out[1],
    }
}

/// How far below its top over the axis a wall of the storey ends `out` mm farther out, where a
/// slope of the roof falls over it.
fn falls(slopes: &[Slope], w: &Wall, l: &Level, [ox, oy]: [f64; 2], out: f64) -> f64 {
    let half = w.length() / 2.0;
    let Some((along, _)) = ways(w) else {
        return 0.0;
    };
    let (x, y) = (
        w.a.0 .0 as f64 + along[0] * half,
        w.a.1 .0 as f64 + along[1] * half,
    );
    let top = l.elevation_mm.0 as f64 + w.top_at(half);
    // The slope that lies on this wall: some 0.4 m of rafters and boards are between them.
    let over = slopes.iter().filter(|s| (s.z(x, y) - top).abs() < 600.0);
    let rise = over.map(|s| s.rise[0] * ox + s.rise[1] * oy);
    rise.fold(0.0f64, |least, r| least.min(r)) * -out
}

/// How much a slope of the roof over the end of a wall falls by the millimetre past that end.
fn falls_past(slopes: &[Slope], w: &Wall, l: &Level, last: bool) -> f64 {
    let Some((along, _)) = ways(w) else {
        return 0.0;
    };
    let (q, t, way) = match last {
        true => (&w.b, w.length(), 1.0),
        false => (&w.a, 0.0, -1.0),
    };
    let (x, y) = (q.0 .0 as f64, q.1 .0 as f64);
    let top = l.elevation_mm.0 as f64 + w.top_at(t);
    let over = slopes.iter().filter(|s| (s.z(x, y) - top).abs() < 600.0);
    let rise = over.map(|s| way * (s.rise[0] * along[0] + s.rise[1] * along[1]));
    -rise.fold(0.0f64, f64::min)
}

/// Where the floors and flat roofs of the house go out over a layer of the wall `w` past the wall:
/// a layer from `from` to `to` along it with its faces at `out`, between the heights `foot` and
/// `top` over the floor of its storey.
fn roofed(
    p: &Project,
    (w, l): (&Wall, &Level),
    [from, to]: [f64; 2],
    out: [f64; 2],
    [foot, top]: [f64; 2],
) -> Vec<[f64; 3]> {
    let Some((along, outwards)) = ways(w).filter(|_| w.a.0 == w.b.0 || w.a.1 == w.b.1) else {
        return Vec::new();
    };
    let at = |t: f64, out: f64| {
        let of = |a: i64, k: usize| a as f64 + along[k] * t + outwards[k] * out;
        pt(of(w.a.0 .0, 0), of(w.a.1 .0, 1))
    };
    let corners = [
        at(from, out[0]),
        at(to, out[0]),
        at(to, out[1]),
        at(from, out[1]),
    ];
    let strip = Poly::new(corners.to_vec());
    let mut all: Vec<[f64; 3]> = Vec::new();
    for q in &p.structure.slabs {
        let Some(on) = p.levels.iter().find(|x| x.id == q.level) else {
            continue;
        };
        let high = (q.top(on).0 - l.elevation_mm.0) as f64;
        let under = high - q.thickness_mm.0 as f64;
        if high <= foot + 1.0 || under >= top {
            continue;
        }
        let contour = Poly::new(q.contour.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect());
        let Ok(r) = sikkatu_geom::intersection(&strip, &contour) else {
            continue;
        };
        for s in &r.shapes {
            let t = s.outer.points().iter().map(|v| {
                let (x, y) = (v.x - w.a.0 .0, v.y - w.a.1 .0);
                x as f64 * along[0] + y as f64 * along[1]
            });
            let (a, b) = (
                t.clone().fold(f64::INFINITY, f64::min),
                t.fold(f64::NEG_INFINITY, f64::max),
            );
            if b - a > 1.0 {
                all.push([a, b, under]);
            }
        }
    }
    all.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut out: Vec<[f64; 3]> = Vec::new();
    for o in all {
        match out.last_mut() {
            Some(last) if o[0] <= last[1] + 1.0 && o[2] == last[2] => last[1] = last[1].max(o[1]),
            _ => out.push(o),
        }
    }
    out
}

/// The top of what the outside walls stand on: of the grade beams or of the raft; none before
/// there is a foundation.
pub fn foundation_top(p: &Project) -> Option<i64> {
    let all = p.structure.footings.iter();
    let carry = all.filter(|f| f.kind != FootingKind::PileCap);
    carry.map(|f| f.top_z_mm.0).min()
}

/// The flanks of the grade beams the facings stand on: each goes from the side of its beam to the
/// outside face of the facing, and round the corners of the house without a gap.
pub fn flanks(p: &Project) -> Vec<(FtgId, Flank)> {
    let lowest = p.levels.iter().map(|l| l.elevation_mm.0).min();
    let on_lowest = |w: &Wall| {
        let l = p.levels.iter().find(|l| l.id == w.level);
        l.map(|l| l.elevation_mm.0) == lowest
    };
    let mut out: Vec<(FtgId, Flank)> = Vec::new();
    for f in p.structure.footings.iter() {
        let ends = (f.kind == FootingKind::GradeBeam).then(|| {
            let (a, b) = (node(p, f.a.as_ref()?)?, node(p, f.b.as_ref()?)?);
            Some((a, b, section(p, f.section.as_ref()?)?[0]))
        });
        let Some((a, b, wide)) = ends.flatten() else {
            continue;
        };
        let along_x = a[1] == b[1];
        let k = usize::from(!along_x);
        let long = (b[k] - a[k]).abs();
        let ahead = if b[k] >= a[k] { 1.0 } else { -1.0 };
        // Along the beam from its end `a`.
        let place = |q: f64| (q - a[k]) * ahead;
        let mut span: Option<(FlankSide, f64, [f64; 2])> = None;
        for s in skins(p) {
            let w = s.wall;
            let Some((way, outwards)) = ways(w).filter(|_| s.layer.stands && on_lowest(w)) else {
                continue;
            };
            let from = [w.a.0 .0 as f64, w.a.1 .0 as f64];
            if (way[k].abs() < 0.5) || (from[1 - k] - a[1 - k]).abs() > 0.5 {
                continue;
            }
            // Whether the wall stands on this beam, and which of its ends are at those of the beam.
            let ends = [0.0, w.length()].map(|t| place(from[k] + way[k] * t));
            let back = ends[0] > ends[1];
            let on = [ends[0].min(ends[1]), ends[0].max(ends[1])];
            if on[1].min(long) - on[0].max(0.0) < 1.0 {
                continue;
            }
            // It goes round a corner as a layer of the wall does. Where the wall ends between two
            // columns the flank goes on to the next one: it hangs on them.
            let edge = s.out[1].ceil();
            let past = |last: bool| past(&p.arch.walls, w, last, [wide / 2.0, edge]);
            let lo = if on[0].abs() < 1.0 { -past(back) } else { 0.0 };
            let hi = if (on[1] - long).abs() < 1.0 {
                long + past(!back)
            } else {
                long
            };
            // On the right of the way from `a` to `b` when the outside is.
            let right = [b[1] - a[1], a[0] - b[0]];
            let same = right[0] * outwards[0] + right[1] * outwards[1] > 0.0;
            let side = if same {
                FlankSide::Right
            } else {
                FlankSide::Left
            };
            span = Some(match span {
                Some((_, far, [x, y])) => (side, far.max(edge), [x.min(lo), y.max(hi)]),
                None => (side, edge, [lo, hi]),
            });
        }
        if let Some((side, edge, [lo, hi])) = span.filter(|s| s.1 > wide / 2.0) {
            let flank = Flank {
                side,
                out_mm: Mm(edge as i64),
                from_mm: Mm(lo.round() as i64),
                to_mm: Mm(hi.round() as i64),
            };
            out.push((f.id.clone(), flank));
        }
    }
    out
}

/// The flank of a grade beam from above, from the side of the beam to its own; none of a footing
/// without one.
pub fn flank_rect(p: &Project, f: &Footing) -> Option<Rect> {
    let l = f.flank.as_ref()?;
    let whole = |q: [f64; 2]| q.map(|v| v as i64);
    let (a, b) = (
        whole(node(p, f.a.as_ref()?)?),
        whole(node(p, f.b.as_ref()?)?),
    );
    let wide = section(p, f.section.as_ref()?)?[0] as i64;
    let along_x = a[1] == b[1];
    let k = usize::from(!along_x);
    let ahead = if b[k] >= a[k] { 1 } else { -1 };
    // Its sides are named going from `a` to `b`.
    let sign = ahead * l.side.sign(along_x);
    let along = [l.from_mm, l.to_mm].map(|t| a[k] + ahead * t.0);
    let across = [wide / 2, l.out_mm.0].map(|v| a[1 - k] + sign * v);
    let (lo, hi) = (along[0].min(along[1]), along[0].max(along[1]));
    let (low, high) = (across[0].min(across[1]), across[0].max(across[1]));
    Some(match along_x {
        true => Rect::new(lo, low, hi, high),
        false => Rect::new(low, lo, high, hi),
    })
}

/// The layers in front of the outside walls, wall by wall in their order and from the core
/// outwards; none where the walls have none.
pub fn skins(p: &Project) -> Vec<Skin<'_>> {
    let covered = |w: &&Wall| w.external && type_of(p, w).is_some_and(|t| !t.outside.is_empty());
    let mut walls: Vec<&Wall> = p.arch.walls.iter().filter(covered).collect();
    walls.sort_by(|a, b| crate::cmp_ids(a.id.as_str(), b.id.as_str()));
    let lowest = p.levels.iter().map(|l| l.elevation_mm.0).min();
    let foot = foundation_top(p);
    let slopes: Vec<Slope> = p.arch.roofs.iter().flat_map(slopes_of).collect();
    let mut all = Vec::new();
    for w in walls {
        let l = p.levels.iter().find(|l| l.id == w.level);
        let (Some(l), Some(ty), Some((_, outwards))) = (l, type_of(p, w), ways(w)) else {
            continue;
        };
        let len = w.length();
        // No roof lies on a parapet.
        let slopes = match w.least_height() < l.height_mm {
            true => &[][..],
            false => &slopes,
        };
        let foot_mm = match foot {
            Some(z) if Some(l.elevation_mm.0) == lowest => (z - l.elevation_mm.0) as f64,
            _ => 0.0,
        };
        let openings = p.arch.openings.iter().filter(|o| o.host == w.id);
        let holes: Vec<[f64; 4]> = openings
            .map(|o| {
                let from = o.offset_mm.0;
                [from, from + o.width_mm.0, o.sill_mm.0, o.head_mm.0].map(|v| v as f64)
            })
            .collect();
        let pipes = p.mep.openings.iter().filter(|o| match &o.host {
            HostId::Wall(id) => id == &w.id,
            _ => false,
        });
        let pipes: Vec<[f64; 4]> = pipes
            .filter_map(|o| {
                let (u, z) = (o.offset_mm?.0 as f64, o.axis_z_mm?.0 as f64);
                let [wide, high] = match o.shape {
                    Hole::Round(h) => [h.d_mm.0; 2],
                    Hole::Rect(h) => [h.w_mm.0, h.h_mm.0],
                };
                let [x, y] = [wide, high].map(|v| v as f64 / 2.0);
                Some([u - x, u + x, z - y, z + y])
            })
            .collect();
        for (at, (layer, out)) in ty.outside_at().into_iter().enumerate() {
            let from_mm = -past(&p.arch.walls, w, false, out);
            let to_mm = len + past(&p.arch.walls, w, true, out);
            let lower = falls(slopes, w, l, outwards, out[1]);
            let bends = w.top().into_iter();
            let bends = bends.filter(|q| from_mm.max(0.0) < q.0 && q.0 < to_mm.min(len));
            // Past a corner a level top stays level, a falling one falls on; no higher than the
            // slope that falls there.
            let end = |last: bool| -> Vec<[f64; 2]> {
                let (t, at) = if last { (to_mm, len) } else { (from_mm, 0.0) };
                let there = w.top_at(t) - lower;
                let falls = falls_past(slopes, w, l, last) * (t - at).abs();
                match (t < 0.0 || t > len) && w.top_at(at) - falls < there - 0.5 {
                    true => vec![[at, w.top_at(at) - lower], [t, w.top_at(at) - falls]],
                    false => vec![[t, there]],
                }
            };
            let mut top: Vec<[f64; 2]> = end(false).into_iter().rev().collect();
            top.extend(bends.map(|q| [q.0, q.1 - lower]));
            top.extend(end(true));
            top.iter_mut().for_each(|q| q[1] = q[1].max(foot_mm));
            top.dedup_by(|b, a| b[0] - a[0] < 1e-6);
            let highest = top.iter().map(|q| q[1]).fold(foot_mm, f64::max);
            let over = roofed(p, (w, l), [from_mm, to_mm], out, [foot_mm, highest]);
            if let [[a, b, under]] = over[..] {
                if a <= from_mm + 1.0 && to_mm - 1.0 <= b {
                    top.iter_mut().for_each(|q| q[1] = q[1].min(under));
                }
            }
            all.push(Skin {
                wall: w,
                layer,
                at,
                out,
                from_mm,
                to_mm,
                foot_mm,
                top,
                holes: holes.clone(),
                pipes: pipes.clone(),
                over,
            });
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walls::{core_out, LayerOf};
    use crate::{MatId, Mm, SlabKind, SlbId, SpanType, Xy};

    /// `house-a` with walls of panels 100 mm thick, `wool` of insulation, 40 of air and 120 of
    /// bricks in front of them.
    fn covered(wool: i64) -> Project {
        let text = include_str!("../../tests/fixtures/house-a/project.json");
        let mut p = crate::from_json_str(text).expect("house-a parses");
        let outer = p.arch.walls.iter().find(|w| w.external).unwrap();
        let id = outer.wall_type.clone();
        let ty = p.lib.wall_types.iter_mut().find(|t| t.id == id).unwrap();
        ty.thickness_mm = Mm(100);
        ty.core_out_mm = Some(Mm(core_out(100)));
        for (of, mm) in [
            (LayerOf::Insulation, wool),
            (LayerOf::Air, 40),
            (LayerOf::Facing, 120),
        ] {
            ty.outside.push(WallLayer {
                of,
                material: None,
                thickness_mm: Mm(mm),
                stands: of == LayerOf::Facing,
            });
        }
        p
    }

    fn area(r: &Ring) -> f64 {
        let n = r.len();
        let two: i64 = (0..n)
            .map(|i| {
                let (a, b) = (r[i], r[(i + 1) % n]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum();
        two.abs() as f64 / 2.0
    }

    fn volume(s: &Slab) -> f64 {
        let parts = s.parts.iter();
        let of = parts.map(|(r, holes)| area(r) - holes.iter().map(area).sum::<f64>());
        of.sum::<f64>() * (s.out[1] - s.out[0])
    }

    /// A flat roof 140 mm thick that goes 860 mm past the walls: the layers of the upper storey end
    /// under it. A floor that goes out over a part of a wall: the layers of the wall under it end
    /// there and go on beside it.
    #[test]
    fn layers_end_under_what_goes_out_over_them() {
        let mut p = covered(100);
        p.arch.roofs.clear();
        let (low, high) = (p.levels[0].clone(), p.levels[1].clone());
        let whole: f64 = skins(&p)
            .iter()
            .filter(|s| s.wall.level == high.id)
            .map(Skin::area)
            .sum();
        let round: f64 = {
            let all = skins(&p);
            let of = all.iter().filter(|s| s.wall.level == high.id);
            of.map(|s| s.to_mm - s.from_mm).sum()
        };
        let at = |k: usize| {
            let of = p.arch.walls.iter().flat_map(|w| [w.a, w.b]);
            let of = of.map(|q| [q.0 .0, q.1 .0][k]);
            (of.clone().min().unwrap(), of.max().unwrap())
        };
        let ((x0, x1), (y0, y1)) = (at(0), at(1));
        let slab = |id: u64, level: &Level, kind: SlabKind, c: [i64; 4]| crate::Slab {
            id: SlbId::new(id),
            level: level.id.clone(),
            kind,
            contour: [(c[0], c[1]), (c[2], c[1]), (c[2], c[3]), (c[0], c[3])]
                .map(|q| Xy::new(q.0, q.1))
                .to_vec(),
            thickness_mm: Mm(140),
            drop_mm: Mm(0),
            span_type: SpanType::TwoWay,
            holes: Vec::new(),
            material: MatId::new(1),
            origin: None,
        };
        let far = 860;
        p.structure.slabs = vec![
            slab(
                1,
                &high,
                SlabKind::Roof,
                [x0 - far, y0 - far, x1 + far, y1 + far],
            ),
            // Over a metre and a half of the southern wall, 1.2 m out.
            slab(
                2,
                &high,
                SlabKind::Floor,
                [x0 + 1000, y0 - 1200, x0 + 2500, y0],
            ),
        ];
        let all = skins(&p);
        let upper: Vec<&Skin> = all.iter().filter(|s| s.wall.level == high.id).collect();
        for s in &upper {
            assert_eq!(s.over.len(), 1, "{}", s.wall.id);
            assert_eq!(
                s.top_at(1000.0),
                high.height_mm.0 as f64 - 140.0,
                "{}",
                s.wall.id
            );
        }
        let less: f64 = whole - upper.iter().map(|s| s.area()).sum::<f64>();
        assert!((less - 140.0 * round).abs() < 1.0, "{less} {round}");
        let under = all
            .iter()
            .filter(|s| s.wall.level == low.id && !s.over.is_empty());
        let under: Vec<&Skin> = under.collect();
        // Every layer of that wall.
        assert_eq!(under.len(), 3);
        for s in under {
            let [[a, b, z]] = s.over[..] else {
                panic!("{:?}", s.over)
            };
            assert_eq!((b - a, z), (1500.0, low.height_mm.0 as f64 - 140.0));
            assert_eq!(s.top_at(a + 1.0), z);
            assert_eq!(s.top_at(b + 1.0), low.height_mm.0 as f64);
            let body: f64 = s.slabs(&p).iter().map(volume).sum();
            if s.layer.of == LayerOf::Facing {
                assert!((body - s.area() * 120.0).abs() < 1e3, "{body}");
            }
        }
    }

    /// A core is moved out to the faces of the columns where its beam still carries it and no
    /// room goes beyond its axis.
    #[test]
    fn a_core_stands_at_the_faces_of_the_columns() {
        for (mm, out) in [
            (75, 75),
            (100, 100),
            (150, 150),
            (200, 150),
            (250, 150),
            (380, 190),
        ] {
            assert_eq!(core_out(mm), out, "{mm}");
        }
        let p = covered(100);
        let w = p.arch.walls.iter().find(|w| w.external).unwrap();
        let ty = type_of(&p, w).unwrap();
        assert_eq!(ty.faces(), [0.0, 100.0]);
        assert_eq!(
            (ty.out_mm(), outside_mm(&p), inside_mm(&p, w)),
            (360, 360, Some(0))
        );
        assert_eq!(frame_out(&p), 150);
    }

    /// Round the house the layers of a storey close without a gap and without lying in each
    /// other: their areas from above are those of the rings between the outlines.
    #[test]
    fn layers_close_round_the_corners() {
        let p = covered(100);
        let all = skins(&p);
        assert!(!all.is_empty());
        for l in &p.levels {
            for at in 0..3 {
                let on = |s: &&Skin| s.at == at && s.wall.level == l.id;
                let of: Vec<&Skin> = all.iter().filter(on).collect();
                if of.is_empty() {
                    continue;
                }
                let thick = of[0].out[1] - of[0].out[0];
                let got: f64 = of.iter().map(|s| (s.to_mm - s.from_mm) * thick).sum();
                // Of a ring round an outline of right angles: its length at the middle of the
                // layer, four corners more out than in.
                let round: f64 = of.iter().map(|s| s.wall.length()).sum();
                let middle = (of[0].out[0] + of[0].out[1]) / 2.0;
                let want = (round + 8.0 * middle) * thick;
                assert!((got - want).abs() < 1.0, "{} {at}: {got} for {want}", l.id);
            }
        }
    }

    /// The insulation of 100 mm in front of a core 100 mm out is cut round the columns, which
    /// come 150 mm out, and goes on before them; the facing is whole.
    #[test]
    fn the_insulation_is_cut_round_the_columns() {
        let p = covered(100);
        for s in skins(&p) {
            let slabs = s.slabs(&p);
            let whole = s.area() * (s.out[1] - s.out[0]);
            let got: f64 = slabs.iter().map(volume).sum();
            if s.layer.of != LayerOf::Insulation {
                assert_eq!(slabs.len(), 1, "{}", s.wall.id);
                // A top under a slope is rounded to whole millimetres.
                let play = (s.to_mm - s.from_mm) * (s.out[1] - s.out[0]) * 0.5;
                assert!((got - whole).abs() <= play, "{}: {got} {whole}", s.wall.id);
                continue;
            }
            assert_eq!(
                slabs.iter().map(|x| x.out).collect::<Vec<_>>(),
                [[100.0, 150.0], [150.0, 200.0]]
            );
            // The columns that meet this wall, as far as its layer goes, 50 mm deep.
            let ends = [s.from_mm, s.to_mm];
            let faces = frame_faces(&p, s.wall, ends);
            let columns = faces.iter().filter(|f| f.out > 100.0);
            let cut: f64 = columns
                .map(|f| {
                    let wide = f.at[1].min(s.to_mm) - f.at[0].max(s.from_mm);
                    let top = s.top_at((f.at[0] + f.at[1]) / 2.0);
                    wide * (f.at[3].min(top) - f.at[2].max(s.foot_mm)) * 50.0
                })
                .sum();
            assert!(cut > 0.0, "{}", s.wall.id);
            // A falling top is rounded to whole millimetres.
            let play = (s.to_mm - s.from_mm) * 100.0;
            assert!(
                (got + cut - whole).abs() < play,
                "{}: {got} + {cut} for {whole}",
                s.wall.id
            );
        }
    }

    /// A core of 200 mm is 150 mm out, its beam 100: the insulation fills the recess before the
    /// beam, and nothing else goes behind its inner face.
    #[test]
    fn the_insulation_fills_the_recess_before_a_beam() {
        let mut p = covered(100);
        for t in p
            .lib
            .wall_types
            .iter_mut()
            .filter(|t| !t.outside.is_empty())
        {
            t.thickness_mm = Mm(200);
            t.core_out_mm = Some(Mm(core_out(200)));
        }
        let mut filled = 0;
        for s in skins(&p).iter().filter(|s| s.at == 0) {
            let slabs = s.slabs(&p);
            for x in slabs.iter().filter(|x| x.out[1] <= 150.0) {
                assert_eq!(x.out, [100.0, 150.0], "{}", s.wall.id);
                // As long as the beam between the faces of the columns.
                for (r, _) in &x.parts {
                    let z: Vec<i64> = r.iter().map(|q| q.1).collect();
                    let high = z.iter().max().unwrap() - z.iter().min().unwrap();
                    assert!((250..=600).contains(&high), "{}: {high}", s.wall.id);
                }
                filled += 1;
            }
            assert_eq!(slabs.iter().filter(|x| x.out == [150.0, 250.0]).count(), 1);
        }
        assert!(filled > 0);
    }
}
