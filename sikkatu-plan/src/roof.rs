// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 8 of the candidates: the roof over the outline (`data/roof.json`), flat or shed, a
//! gable or a hip (PR 5.7), over a rectangle or over any outline whose sides run along x or
//! along y.
//!
//! The plane of a roof is its underside. A flat roof lies on the top of the walls of the
//! highest storey. A shed roof rises across the short side of the outline from the top of
//! the low wall, the high edge on the side nearest north. The slopes of a gable and of a hip
//! roof start at the tops of their walls and rise to the middle: a gable has two, along the
//! long sides, a hip four, a pyramid over a square. The slope is the one the brief names,
//! else that of the kind. Over an L, a T or a U a slope of one pitch rises from every side of
//! the outline and the wings meet in valleys ([`crate::skeleton`]); a gable stands on the ends
//! of the wings, the outer corners keep their hips.
//!
//! * The ridge runs along the longer side: the rafters are short and the house is low.
//!   Where the sides are nearly equal it runs the way that leaves the eaves the longer, then
//!   the way nearest to east and west, so that one slope looks at the sun.
//! * The eaves go out by the overhang of the kind, but not so near the boundary of the plot
//!   that the rain falls on the neighbour, not so far that the setback would have to be
//!   measured from them, and not over the windows of the highest storey ([`Short`]). Those of
//!   a hip are the same all round, or its edge would not be level; the rakes of a gable may
//!   be shorter than its eaves.
//! * Under the slopes the outside walls of the highest storey rise to the underside: the
//!   high wall of a shed level with it, one along a slope with a slanted top, a gable to the
//!   ridge, where its top bends (`Wall::bends`). No gap is left under the roof.
//!
//! What the user asks of the roof is done (`RoofWish`): another slope along the edges of the
//! house, the gentler one as a rule ([`Pitch`]; each slope is two planes then, and a hip stays
//! at 45 degrees from above); eaves shorter or longer than the usual ones; a roof no higher
//! than so much, for which a slope he has not named goes down. How high above the horizon a
//! man at a window of the top storey sees the sky is told with the numbers of the roof.
//!
//! Heights are whole millimetres; the tangent of the slope comes from `libm`, so every
//! machine gives the same ones. The corners of a plane are rounded each on its own and it
//! stays flat all the same: two of its sides are level.

use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{Poly, Pt, Region};
use sikkatu_model::catalog::{roof_rules, RoofData};
use sikkatu_model::facade::outside_mm;
use sikkatu_model::input::num;
use sikkatu_model::program::plan_rules;
use sikkatu_model::roof::{measure, slopes_of, Slope};
use sikkatu_model::units::poly;
use sikkatu_model::{
    Bend, Deg, EavesWish, Mm, Project, RofId, Roof, RoofEdge, RoofKind, RoofPlane, RoofWish,
    RoofWishKind, WalId, Wall, Xyz,
};
use sikkatu_verify::layout::wall_line;
use sikkatu_verify::plan::{fill, levels_in_order, plan_texts, roof_top};

use crate::corner::{moved_out, within};
use crate::footprint::{buildable, east_west, inside};
use crate::skeleton::{self, PARTS};

/// The roof of a variant and the walls it raises.
#[derive(Clone, Debug)]
pub struct Built {
    pub roof: Roof,
    pub raised: Vec<Raised>,
    /// What the user is told of a gable or hip roof, a sentence or two; empty for another.
    pub said: String,
}

/// The top of a wall under the roof.
#[derive(Clone, Debug, PartialEq)]
pub struct Raised {
    pub id: WalId,
    pub height: Mm,
    pub height_b: Option<Mm>,
    pub bends: Vec<Bend>,
}

impl Built {
    /// Gives the walls it raises their tops.
    pub fn raise(&self, walls: &mut [Wall]) {
        for r in &self.raised {
            if let Some(w) = walls.iter_mut().find(|w| w.id == r.id) {
                w.height_mm = r.height;
                w.height_b_mm = r.height_b;
                w.bends.clone_from(&r.bends);
            }
        }
    }
}

/// The kind of roof for the brief of `p`; over the bar of a U, between the terraces on its wings, a
/// hip where the brief asks for none (PR 5.7).
pub fn kind_for(p: &Project) -> RoofKind {
    match p.brief.roof.as_ref().map(|w| w.value.kind) {
        Some(RoofWishKind::Flat) => RoofKind::Flat,
        Some(RoofWishKind::Shed) => RoofKind::Shed,
        Some(RoofWishKind::Gable) => RoofKind::Gable,
        Some(RoofWishKind::Hip) => RoofKind::Hip,
        Some(RoofWishKind::Any) | None => {
            let r = roof_rules();
            let terraces = sikkatu_model::terrace::terraces(p).next().is_some();
            [r.default_kind, r.outline_kind][usize::from(terraces)]
        }
    }
}

/// The kind of roof over an outline that is no rectangle: as the brief says, else a hip (PR
/// 5.7).
fn kind_over(p: &Project) -> RoofKind {
    let said = p.brief.roof.as_ref().map(|w| w.value.kind);
    match said {
        None | Some(RoofWishKind::Any) => roof_rules().outline_kind,
        Some(_) => kind_for(p),
    }
}

// ---------------------------------------------------------------- the shape

/// A line a slope starts from: the axis of a wall of the outline, along x or not, and the
/// way inwards, 1 or -1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Foot {
    along_x: bool,
    pos: i64,
    inwards: i64,
}

impl Foot {
    /// How far inside the line a point lies.
    fn depth(&self, (x, y): (i64, i64)) -> i64 {
        (if self.along_x { y } else { x } - self.pos) * self.inwards
    }
}

/// How a slope goes up from the wall it starts from: its slope, and that of the band along
/// the eaves with the line where it ends, so far inside the axis of the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pitch {
    tan: f64,
    edge: Option<(f64, i64)>,
}

impl Pitch {
    pub fn of(slope_deg: f64, edge: Option<RoofEdge>) -> Pitch {
        Pitch {
            tan: tangent(slope_deg),
            edge: edge.map(|e| (tangent(e.slope_deg.0), e.depth_mm.0)),
        }
    }

    /// The tangent over the eaves.
    fn eaves(&self) -> f64 {
        self.edge.map_or(self.tan, |e| e.0)
    }

    /// The underside so far inside the axis of the wall, against its top.
    fn rise(&self, depth: i64) -> f64 {
        match self.edge {
            Some((tan, to)) if depth > to => to as f64 * tan + (depth - to) as f64 * self.tan,
            Some((tan, _)) => depth as f64 * tan,
            None => depth as f64 * self.tan,
        }
    }
}

/// A pitched roof over a rectangle: its slopes, each with the line it starts from and its
/// outline from above, the edge at the eaves first. Its underside lies above the tops of the
/// walls by its pitch, as deep inside the nearest of the lines as a point is.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    slopes: Vec<(Foot, Vec<(i64, i64)>)>,
    pitch: Pitch,
    /// Over an outline that is no rectangle a slope lies over its own part of the plan and
    /// says nothing of the rest (PR 5.7).
    own: bool,
}

/// The outline `ring` in the parts of a millimetre slopes are worked out in.
fn fine(ring: &[(i64, i64)]) -> Poly {
    let pts = ring.iter().map(|q| Pt::new(q.0 * PARTS, q.1 * PARTS));
    Poly::new(pts.collect())
}

/// What two outlines have in common.
fn pieces(a: &Poly, b: &Poly) -> Option<Vec<Poly>> {
    let r = sikkatu_geom::intersection(a, b).ok()?;
    Some(r.shapes.into_iter().map(|s| s.outer).collect())
}

/// A gable at the end of a wing, the side `s` of the outline of the house: the hip there goes,
/// and the slopes of the two long sides of the wing go on to the end of the roof and meet in
/// the ridge half way between them (PR 5.7).
fn gable_end(faces: &mut Vec<(Foot, Poly)>, s: &skeleton::Side, o: Overhang) -> Option<()> {
    let (lo, hi) = (s.lo - o.eaves * PARTS, s.hi + o.eaves * PARTS);
    let hip = faces.iter().position(|(f, p)| {
        let on = |q: &Pt| (lo..=hi).contains(if s.along_x { &q.x } else { &q.y });
        (f.along_x, f.pos * PARTS, f.inwards) == (s.along_x, s.pos, s.inwards)
            && p.len() == 3
            && p.points().iter().all(on)
    })?;
    faces.remove(hip);
    let mid = (s.lo + s.hi) / 2;
    let out = s.pos - s.inwards * o.eaves.max(o.rake) * PARTS;
    let top = s.pos + s.inwards * (s.hi - s.lo) / 2;
    for (from, to, line, inwards) in [(lo, mid, s.lo, 1), (mid, hi, s.hi, -1)] {
        let (a, b) = (out.min(top), out.max(top));
        let half = if s.along_x {
            Rect::new(from, a, to, b).poly()
        } else {
            Rect::new(a, from, b, to).poly()
        };
        let beside = |(f, p): &(Foot, Poly)| {
            (f.along_x, f.pos * PARTS, f.inwards) == (!s.along_x, line, inwards)
                && pieces(p, &half).is_some_and(|v| v.iter().any(|q| q.area() > 0))
        };
        let slope = faces.iter_mut().find(|x| beside(x))?;
        let whole = sikkatu_geom::union(&slope.1, &half).ok()?;
        slope.1 = whole.shapes.into_iter().next()?.outer;
    }
    Some(())
}

/// Whether a point lies inside an outline or within 2 mm of it: the corners of the slopes are
/// rounded.
fn over_point(ring: &[(i64, i64)], q: (i64, i64)) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let (dx, dy) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
        let (x, y) = ((q.0 - a.0) as f64, (q.1 - a.1) as f64);
        let long = (dx * dx + dy * dy).max(1.0);
        let t = ((x * dx + y * dy) / long).clamp(0.0, 1.0);
        let (ex, ey) = (x - dx * t, y - dy * t);
        if ex * ex + ey * ey <= 4.0 {
            return true;
        }
        if (a.1 > q.1) != (b.1 > q.1) && x < y / dy * dx {
            inside = !inside;
        }
    }
    inside
}

/// The plan on both sides of the line `to` deep inside `foot`, the band along the eaves first.
fn halves(foot: Foot, to: i64) -> [Poly; 2] {
    let line = (foot.pos + foot.inwards * to) * PARTS;
    let far = 1_000_000 * PARTS;
    let half = |low: bool| {
        let (a, b) = if low {
            (line - far, line)
        } else {
            (line, line + far)
        };
        if foot.along_x {
            Rect::new(-far, a, far, b).poly()
        } else {
            Rect::new(a, -far, b, far).poly()
        }
    };
    [half(foot.inwards > 0), half(foot.inwards < 0)]
}

/// The outline of a slope in whole millimetres, its lower edge first.
fn from_eaves(foot: Foot, p: &Poly) -> Option<Vec<(i64, i64)>> {
    let mm = |v: i64| (2 * v + PARTS).div_euclid(2 * PARTS);
    let mut r: Vec<(i64, i64)> = skeleton::tidy(p)
        .iter()
        .map(|q| (mm(q.x), mm(q.y)))
        .collect();
    r.dedup();
    let n = r.len();
    if n < 3 {
        return None;
    }
    let low = r.iter().map(|&q| foot.depth(q)).min()?;
    let on = |k: usize| foot.depth(r[k % n]) == low;
    if let Some(k) = (0..n).find(|&k| on(k) && on(k + 1)) {
        r.rotate_left(k);
    }
    Some(r)
}

/// The slope over `ring` cut in two at the line `to` deep inside its foot: the band along the
/// eaves and what is above it. The sides of a slope run up it, or at 45 degrees along a hip.
fn banded((foot, ring): (Foot, Vec<(i64, i64)>), to: i64) -> [(Foot, Vec<(i64, i64)>); 2] {
    let n = ring.len();
    let low = ring.iter().map(|&q| foot.depth(q)).min().unwrap_or(0);
    let on = |i: usize| foot.depth(ring[i % n]) == low;
    let first = (0..n).find(|&i| on(i) && on(i + 1)).unwrap_or(0);
    let at = |i: usize| ring[(first + i) % n];
    let cut = |low_end: (i64, i64), high_end: (i64, i64)| {
        let aside = |a: i64, b: i64| a + (b - a).signum() * (to - low);
        let line = foot.pos + foot.inwards * to;
        match foot.along_x {
            true => (aside(low_end.0, high_end.0), line),
            false => (line, aside(low_end.1, high_end.1)),
        }
    };
    let (a, b) = (at(0), at(1));
    let (near_a, near_b) = (cut(a, at(n - 1)), cut(b, at(2)));
    let above = [near_a, near_b].into_iter().chain((2..n).map(at));
    [(foot, vec![a, b, near_b, near_a]), (foot, above.collect())]
}

/// How far a roof goes beyond the axes of the outside walls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Overhang {
    pub eaves: i64,
    /// Beyond a gable.
    pub rake: i64,
}

impl Overhang {
    /// The outline of the roof over `fp`: the eaves run along x or along y, and at a hip
    /// along both.
    fn around(&self, fp: &Rect, kind: RoofKind, along_x: bool) -> Rect {
        let (x, y) = match (kind, along_x) {
            (RoofKind::Gable, true) => (self.rake, self.eaves),
            (RoofKind::Gable, false) => (self.eaves, self.rake),
            _ => (self.eaves, self.eaves),
        };
        Rect::new(fp.x0 - x, fp.y0 - y, fp.x1 + x, fp.y1 + y)
    }
}

/// The tangent of a slope.
fn tangent(slope_deg: f64) -> f64 {
    libm::tan(slope_deg / 180.0 * core::f64::consts::PI)
}

impl Shape {
    /// The slopes with their bands along the eaves, if they have any.
    fn new(slopes: Vec<(Foot, Vec<(i64, i64)>)>, pitch: Pitch) -> Shape {
        let slopes = match pitch.edge {
            Some((_, to)) => slopes.into_iter().flat_map(|s| banded(s, to)).collect(),
            None => slopes,
        };
        Shape {
            slopes,
            pitch,
            own: false,
        }
    }

    /// A hip or a gable roof over the outline `ring` of any shape, counterclockwise with every
    /// side along x or y; `ends` are the sides a gable stands on (PR 5.7).
    pub fn over(ring: &[(i64, i64)], ends: &[bool], o: Overhang, pitch: Pitch) -> Option<Shape> {
        let grown = fine(&moved_out(ring, &|_| o.eaves));
        let edge = fine(&moved_out(ring, &|i| {
            if ends[i] {
                o.rake
            } else {
                o.eaves
            }
        }));
        let mut faces: Vec<(Foot, Poly)> = Vec::new();
        for (side, face) in skeleton::slopes(&grown) {
            let foot = Foot {
                along_x: side.along_x,
                pos: side.pos / PARTS + side.inwards * o.eaves,
                inwards: side.inwards,
            };
            faces.push((foot, face));
        }
        let sides = skeleton::sides(fine(ring).points());
        for s in sides.iter().zip(ends).filter(|x| *x.1).map(|x| x.0) {
            gable_end(&mut faces, s, o)?;
        }
        let mut slopes: Vec<(Foot, Vec<(i64, i64)>)> = Vec::new();
        for (foot, face) in faces {
            let mut parts = pieces(&face, &edge)?;
            if let Some((_, to)) = pitch.edge {
                let mut cut = Vec::new();
                for h in &halves(foot, to) {
                    for q in &parts {
                        cut.extend(pieces(q, h)?);
                    }
                }
                parts = cut;
            }
            slopes.extend(
                parts
                    .iter()
                    .filter_map(|p| Some((foot, from_eaves(foot, p)?))),
            );
        }
        Some(Shape {
            slopes,
            pitch,
            own: true,
        })
    }

    /// A shed over the outline `ring` of any shape: `along_y` when it rises along y, `up` when
    /// toward the larger coordinate (PR 5.7).
    fn shed_over(ring: &[(i64, i64)], o: i64, pitch: Pitch, along_y: bool, up: bool) -> Shape {
        let of = |q: &(i64, i64)| if along_y { q.1 } else { q.0 };
        let (lo, hi) = (ring.iter().map(of).min(), ring.iter().map(of).max());
        let foot = Foot {
            along_x: along_y,
            pos: if up { lo } else { hi }.unwrap_or(0),
            inwards: if up { 1 } else { -1 },
        };
        let whole = moved_out(ring, &|_| o);
        let whole = Poly::new(
            whole
                .iter()
                .map(|q| Pt::new(q.0 * PARTS, q.1 * PARTS))
                .collect(),
        );
        let parts = match pitch.edge {
            None => vec![whole],
            Some((_, to)) => halves(foot, to)
                .iter()
                .filter_map(|h| pieces(&whole, h))
                .flatten()
                .collect(),
        };
        let slopes = parts
            .iter()
            .filter_map(|p| Some((foot, from_eaves(foot, p)?)));
        Shape {
            slopes: slopes.collect(),
            pitch,
            own: true,
        }
    }

    /// A shed over `fp`: `along_y` when it rises along y, `up` when toward the larger
    /// coordinate.
    pub fn shed(fp: &Rect, o: i64, pitch: Pitch, along_y: bool, up: bool) -> Shape {
        let foot = Foot {
            along_x: along_y,
            pos: match (along_y, up) {
                (true, true) => fp.y0,
                (true, false) => fp.y1,
                (false, true) => fp.x0,
                (false, false) => fp.x1,
            },
            inwards: if up { 1 } else { -1 },
        };
        let r = fp.grow(o);
        let ring = vec![(r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1)];
        Shape::new(vec![(foot, ring)], pitch)
    }

    /// A gable over `fp` with its ridge along x or along y.
    pub fn gable(fp: &Rect, o: Overhang, pitch: Pitch, along_x: bool) -> Shape {
        let r = o.around(fp, RoofKind::Gable, along_x);
        let foot = |pos, inwards| Foot {
            along_x,
            pos,
            inwards,
        };
        let slopes = if along_x {
            let mid = (fp.y0 + fp.y1).div_euclid(2);
            vec![
                (
                    foot(fp.y0, 1),
                    vec![(r.x0, r.y0), (r.x1, r.y0), (r.x1, mid), (r.x0, mid)],
                ),
                (
                    foot(fp.y1, -1),
                    vec![(r.x1, r.y1), (r.x0, r.y1), (r.x0, mid), (r.x1, mid)],
                ),
            ]
        } else {
            let mid = (fp.x0 + fp.x1).div_euclid(2);
            vec![
                (
                    foot(fp.x0, 1),
                    vec![(r.x0, r.y1), (r.x0, r.y0), (mid, r.y0), (mid, r.y1)],
                ),
                (
                    foot(fp.x1, -1),
                    vec![(r.x1, r.y0), (r.x1, r.y1), (mid, r.y1), (mid, r.y0)],
                ),
            ]
        };
        Shape::new(slopes, pitch)
    }

    /// A hip over `fp`: two slopes along its longer sides that meet in the ridge and two
    /// against its shorter ones; over a square four that meet in a point.
    pub fn hip(fp: &Rect, o: i64, pitch: Pitch) -> Shape {
        let r = fp.grow(o);
        let along_x = fp.width() >= fp.height();
        // The ends of the ridge, where the slopes of the short sides reach it: one point over
        // a square, whose odd millimetre is no ridge.
        let ends = |(s0, s1): (i64, i64), half: i64| {
            let (a, b) = (s0 + half, s1 - half);
            (a, if b - a > 1 { b } else { a })
        };
        let (a, b) = if along_x {
            let mid = (fp.y0 + fp.y1).div_euclid(2);
            let (a, b) = ends((fp.x0, fp.x1), mid - fp.y0);
            ((a, mid), (b, mid))
        } else {
            let mid = (fp.x0 + fp.x1).div_euclid(2);
            let (a, b) = ends((fp.y0, fp.y1), mid - fp.x0);
            ((mid, a), (mid, b))
        };
        let (sw, se, ne, nw) = ((r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1));
        let rings = if along_x {
            [
                vec![sw, se, b, a],
                vec![se, ne, b],
                vec![ne, nw, a, b],
                vec![nw, sw, a],
            ]
        } else {
            [
                vec![sw, se, a],
                vec![se, ne, b, a],
                vec![ne, nw, b],
                vec![nw, sw, a, b],
            ]
        };
        let feet = [
            (true, fp.y0, 1),
            (false, fp.x1, -1),
            (true, fp.y1, -1),
            (false, fp.x0, 1),
        ];
        let slopes = feet.into_iter().zip(rings).map(|(f, mut ring)| {
            ring.dedup();
            let foot = Foot {
                along_x: f.0,
                pos: f.1,
                inwards: f.2,
            };
            (foot, ring)
        });
        Shape::new(slopes.collect(), pitch)
    }

    /// How deep the slope that goes the least way in from its wall is.
    fn narrowest(&self) -> i64 {
        let deep = |(f, r): &(Foot, Vec<(i64, i64)>)| r.iter().map(|&q| f.depth(q)).max();
        self.slopes.iter().filter_map(deep).min().unwrap_or(0)
    }

    /// How deep a corner of the slope that starts from `foot` lies.
    fn deep(&self, foot: &Foot, q: (i64, i64)) -> i64 {
        if self.own {
            foot.depth(q)
        } else {
            self.depth(q)
        }
    }

    /// How far inside the nearest of its lines a point lies.
    fn depth(&self, q: (i64, i64)) -> i64 {
        let of = |s: &(Foot, Vec<(i64, i64)>)| s.0.depth(q);
        let over = |s: &&(Foot, Vec<(i64, i64)>)| !self.own || over_point(&s.1, q);
        self.slopes.iter().filter(over).map(of).min().unwrap_or(0)
    }

    /// The underside over a point against the tops of the walls, whole mm.
    fn rise(&self, q: (i64, i64)) -> i64 {
        self.pitch.rise(self.depth(q)).round() as i64
    }

    /// Its planes over walls that end at `z_top`.
    fn planes(&self, z_top: i64) -> Vec<RoofPlane> {
        let plane = |(foot, ring): &(Foot, Vec<(i64, i64)>)| {
            let corner = |&q: &(i64, i64)| {
                let up = self.pitch.rise(self.deep(foot, q)).round() as i64;
                Xyz::new(q.0, q.1, z_top + up)
            };
            RoofPlane {
                points: ring.iter().map(corner).collect(),
            }
        };
        self.slopes.iter().map(plane).collect()
    }

    /// Its slopes before their corners are rounded.
    pub fn exact(&self) -> Vec<Slope> {
        let ring = |(foot, ring): &(Foot, Vec<(i64, i64)>)| {
            let corner = |&q: &(i64, i64)| {
                let up = self.pitch.rise(self.deep(foot, q));
                [q.0 as f64, q.1 as f64, up]
            };
            ring.iter().map(corner).collect()
        };
        let slopes = self.slopes.iter().map(ring);
        slopes.filter_map(Slope::new).collect()
    }

    /// Where the underside bends over the line from `a` to `b` along an axis, and how far
    /// from `a`: where the nearest of its lines changes, and where the band along the eaves
    /// ends.
    fn bends(&self, a: (i64, i64), b: (i64, i64)) -> Vec<(i64, (i64, i64))> {
        let len = (b.0 - a.0).abs().max((b.1 - a.1).abs());
        let dir = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        let at = |t: i64| (a.0 + dir.0 * t, a.1 + dir.1 * t);
        // The depth inside each line as it changes along the way: so much at `a`, and one
        // millimetre more, less or the same with each.
        let lines: Vec<(i64, i64)> = self
            .slopes
            .iter()
            .map(|(f, _)| (f.depth(a), f.depth(at(1)) - f.depth(a)))
            .collect();
        let mut out: Vec<i64> = Vec::new();
        for (i, p) in lines.iter().enumerate() {
            for q in &lines[i + 1..] {
                if p.1 == q.1 {
                    continue;
                }
                let t = (q.0 - p.0).div_euclid(p.1 - q.1);
                let lowest = self.depth(at(t));
                if 0 < t && t < len && p.0 + p.1 * t - lowest <= 1 && q.0 + q.1 * t - lowest <= 1 {
                    out.push(t);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        // Three lines may meet in one point, and only a change of the slope is a bend.
        out.retain(|&t| 2 * self.depth(at(t)) > self.depth(at(t - 1)) + self.depth(at(t + 1)));
        if let Some((_, to)) = self.pitch.edge {
            let crossed = lines.iter().filter(|p| p.1 != 0).map(|p| (to - p.0) * p.1);
            out.extend(crossed.filter(|&t| 0 < t && t < len && self.depth(at(t)) == to));
            out.sort_unstable();
            out.dedup();
        }
        out.into_iter().map(|t| (t, at(t))).collect()
    }
}

/// The sides of the outline `ring` a gable stands on: the ends of its wings, where the slope
/// of a hip roof is a triangle between two sides that go on past its top; of two ends side
/// by side the shorter one (PR 5.7).
fn wing_ends(ring: &[(i64, i64)]) -> Vec<bool> {
    let all = skeleton::sides(fine(ring).points());
    let slopes = skeleton::slopes(&fine(ring));
    let (n, long) = (all.len(), |k: usize| all[k].hi - all[k].lo);
    let end = |i: usize| {
        let s = &all[i];
        let whole = slopes.iter().any(|(f, p)| {
            (f.along_x, f.pos, f.inwards) == (s.along_x, s.pos, s.inwards)
                && p.len() == 3
                && p.points().iter().all(|q| {
                    let v = if s.along_x { q.x } else { q.y };
                    s.lo <= v && v <= s.hi
                })
        });
        whole && 2 * long((i + n - 1) % n).min(long((i + 1) % n)) >= long(i)
    };
    let mut out: Vec<bool> = (0..n).map(end).collect();
    for i in 0..n {
        let j = (i + 1) % n;
        if out[i] && out[j] {
            out[if long(i) >= long(j) { i } else { j }] = false;
        }
    }
    out
}

// ---------------------------------------------------------------- the eaves

/// Why the eaves are shorter than the usual ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Short {
    /// The boundary of the plot is near.
    Boundary,
    /// Farther out the setback would be measured from them, and it is not there.
    Setback,
    /// The windows of the highest storey are under them.
    Openings,
    /// Across a narrow court there is another wing with eaves of its own (PR 5.7).
    Court,
}

/// What the eaves keep to: the plot, the land inside its setbacks.
struct Land {
    /// Inside the boundary, by as much as the edge of a roof keeps from it.
    kept: Option<Region>,
    /// How far the eaves may go from the axis of a wall into the setback, and the land
    /// inside the setbacks.
    free: Option<(i64, Region)>,
}

impl Land {
    /// The land of `p` for a roof that keeps `clear` from the boundary.
    fn of(p: &Project, clear: i64) -> Land {
        let plot = p.site.boundary.as_ref().map(|b| poly(&b.value));
        let kept = plot.and_then(|q| q.buildable(&vec![clear; q.len()]).ok());
        let into = &roof_rules().eaves.into_setback_mm;
        let country = sikkatu_struct::place_of(p).code;
        let free = country
            .and_then(|c| into.get(&c))
            .and_then(|mm| Some((mm + outside_mm(p), buildable(p)?)));
        Land { kept, free }
    }

    /// Why a roof of the outline `r` over `fp` may not be there.
    fn against(&self, fp: &Rect, r: &Rect) -> Option<Short> {
        if self.kept.as_ref().is_some_and(|k| !inside(k, r)) {
            return Some(Short::Boundary);
        }
        let (into, free) = self.free.as_ref()?;
        // A side that goes no farther than it may does not count.
        let side = |wall: i64, edge: i64| match (edge - wall).abs() <= *into {
            true => wall,
            false => edge,
        };
        let counted = Rect::new(
            side(fp.x0, r.x0),
            side(fp.y0, r.y0),
            side(fp.x1, r.x1),
            side(fp.y1, r.y1),
        );
        (counted != *fp && !inside(free, &counted)).then_some(Short::Setback)
    }

    /// The same of a roof that goes `of` of a side out from the sides of the outline `ring`
    /// (PR 5.7).
    fn against_ring(&self, ring: &[(i64, i64)], of: &dyn Fn(usize) -> i64) -> Option<Short> {
        let kept = self.kept.as_ref();
        if kept.is_some_and(|k| !within(k, &moved_out(ring, of))) {
            return Some(Short::Boundary);
        }
        let (into, free) = self.free.as_ref()?;
        let counted = |i: usize| if of(i) <= *into { 0 } else { of(i) };
        let any = (0..ring.len()).any(|i| counted(i) > 0);
        (any && !within(free, &moved_out(ring, &counted))).then_some(Short::Setback)
    }
}

/// The longest overhang from `usual` down, a step at a time, that nothing speaks against, and
/// what spoke against the first of the longer ones; at the `least` the roof ends with the face
/// of the wall.
fn longest(usual: i64, least: i64, against: impl Fn(i64) -> Option<Short>) -> (i64, Option<Short>) {
    let step = roof_rules().eaves.step_mm;
    let (mut o, mut why) = (usual, None);
    while o > least {
        let Some(short) = against(o) else {
            return (o, why);
        };
        why.get_or_insert(short);
        o -= step;
    }
    (o.max(least), why)
}

/// The longest overhang over the outline `ring` at which the eaves of two walls that look at
/// each other across a court do not meet, a step short of the middle (PR 5.7).
fn court(ring: &[(i64, i64)], usual: i64) -> i64 {
    let step = roof_rules().eaves.step_mm;
    let pts: Vec<Pt> = ring.iter().map(|q| Pt::new(q.0, q.1)).collect();
    let all = skeleton::sides(&pts);
    let mut out = usual;
    for a in all.iter().filter(|s| s.inwards < 0) {
        for b in all.iter().filter(|s| s.inwards > 0) {
            let beside = a.lo - usual < b.hi + usual && b.lo - usual < a.hi + usual;
            if a.along_x == b.along_x && b.pos > a.pos && beside {
                let half = ((b.pos - a.pos) / 2 - 1).div_euclid(step) * step;
                out = out.min(half);
            }
        }
    }
    out.max(0)
}

/// The overhang of a gable or hip roof over `fp` and why it is shorter than `usual`.
fn overhang(
    p: &Project,
    land: &Land,
    fp: &Rect,
    (kind, along_x): (RoofKind, bool),
    (usual, tan): (i64, f64),
) -> (Overhang, Option<Short>) {
    let against = |o: Overhang| land.against(fp, &o.around(fp, kind, along_x));
    let gable = kind == RoofKind::Gable;
    // The eaves come down over the windows of the walls they run along.
    let free = over_openings(p, tan, gable.then_some(along_x)).min(usual);
    let least = outside_mm(p);
    let (eaves, why) = longest(free, least, |o| {
        against(Overhang {
            eaves: o,
            rake: if gable { least } else { o },
        })
    });
    let why = why.or((free < usual).then_some(Short::Openings));
    if !gable {
        return (Overhang { eaves, rake: eaves }, why);
    }
    let (rake, short) = longest(usual, least, |o| against(Overhang { eaves, rake: o }));
    (Overhang { eaves, rake }, why.or(short))
}

/// The longest eaves whose underside stays over the openings of the outside walls of the
/// highest storey, of those along x or along y alone when `along_x` says so.
fn over_openings(p: &Project, tan: f64, along_x: Option<bool>) -> i64 {
    let order = levels_in_order(p);
    let Some(top) = order.last() else {
        return i64::MAX;
    };
    let under = |id: &WalId| {
        let w = p.arch.walls.iter().find(|w| &w.id == id);
        w.filter(|w| w.external && w.level == top.id)
            .and_then(wall_line)
            .is_some_and(|l| along_x.is_none_or(|x| l.along_x == x))
    };
    let openings = p.arch.openings.iter().filter(|o| under(&o.host));
    let Some(head) = openings.map(|o| o.head_mm.0).max() else {
        return i64::MAX;
    };
    let rules = &roof_rules().eaves;
    let room = top.height_mm.0 - head - rules.over_openings_mm;
    ((room as f64 / tan) as i64).div_euclid(rules.step_mm) * rules.step_mm
}

// ---------------------------------------------------------------- the roof

/// The roof over the outline `fp` of the plan of `p`.
pub fn place(p: &Project, fp: &Rect) -> Option<Built> {
    let want = Want::of(p, kind_for(p));
    let id = RofId::new(p.meta.next_id.get("rof").copied().unwrap_or(1).max(1));
    if want.kind == RoofKind::Flat || want.slope() == 0.0 {
        let of = |o: i64| Some(crate::build::rect_contour(&fp.grow(o)));
        let o = within_plot(p, want.overhang(), of);
        return flat(p, of(o)?, o, want.data, id);
    }
    match want.kind {
        RoofKind::Gable | RoofKind::Hip => pitched(p, fp, &want, id),
        _ => shed(p, fp, &want, id),
    }
}

/// What a roof has to be: as the brief says, else as `data/roof.json` does.
struct Want<'a> {
    kind: RoofKind,
    data: RoofData,
    wish: Option<&'a RoofWish>,
    /// How far from the axes the outside face of the walls is.
    face: i64,
}

impl Want<'_> {
    fn of(p: &Project, kind: RoofKind) -> Want<'_> {
        Want {
            kind,
            data: roof_rules().of(kind),
            wish: p.brief.roof.as_ref().map(|w| &w.value),
            face: outside_mm(p),
        }
    }

    fn slope(&self) -> f64 {
        let said = self.wish.and_then(|w| w.slope_deg);
        said.map_or(self.data.slope_deg, |d| d.0)
    }

    /// The overhang from the axis of the wall, where nothing speaks against it.
    fn overhang(&self) -> i64 {
        let e = &roof_rules().eaves;
        let said = self.wish.and_then(|w| match (w.overhang_mm, w.eaves) {
            (Some(o), _) => Some(o.0 + self.face),
            (None, Some(EavesWish::Short)) => Some(self.past(e.short_mm)),
            (None, Some(EavesWish::Long)) => Some(self.past(e.long_mm)),
            (None, None) => None,
        });
        said.unwrap_or(self.usual())
    }

    /// The overhang where the user has said nothing of it.
    fn usual(&self) -> i64 {
        self.past(self.data.overhang_mm)
    }

    /// An overhang of the data, which is from the axis of a bare wall: as far past the face of
    /// this one.
    fn past(&self, o: i64) -> i64 {
        o + self.face - plan_rules().wall_external_mm / 2
    }

    /// The slope of the band along the eaves, if there is to be one, where that of the middle
    /// is `slope`.
    fn edge_slope(&self, slope: f64) -> Option<f64> {
        let e = &roof_rules().edge;
        let wish = self.wish?.edge.as_ref()?;
        let less = slope - e.less_deg;
        let own = if less >= e.least_deg {
            less
        } else {
            (slope / 2.0).round()
        };
        let of = wish.slope_deg.map_or(own, |d| d.0);
        (of != slope).then_some(of)
    }

    /// That band under eaves of the overhang `o` where the top of the roof is `run` inside
    /// the axis of the wall.
    fn edge(&self, slope: f64, o: i64, run: i64) -> Option<RoofEdge> {
        let rules = roof_rules();
        let step = rules.eaves.step_mm;
        let whole = |mm: f64| (mm / step as f64).floor() as i64 * step;
        let of = self.edge_slope(slope)?;
        let said = self.wish?.edge.as_ref()?.width_mm;
        let width = said.map_or(whole(rules.edge.width_share * (o + run) as f64), |w| w.0);
        let most = whole(rules.edge.most_share * run as f64).max(0);
        let least = rules.edge.from_wall_mm.min(most);
        Some(RoofEdge {
            slope_deg: Deg(of),
            depth_mm: Mm((width - o).clamp(least, most)),
        })
    }

    /// The highest its top may be above the floor of the first storey.
    fn top(&self) -> Option<i64> {
        self.wish?.top_mm.map(|t| t.0)
    }

    /// The slopes to try, the wanted one first: one the user has not named goes down for the
    /// height he has.
    fn slopes(&self) -> Vec<f64> {
        let first = self.slope();
        let mut out = vec![first];
        let said = self.wish.is_some_and(|w| w.slope_deg.is_some());
        if self.top().is_some() && !said {
            let least = roof_rules().least_deg;
            let down = (1..).map(|k| first - f64::from(k));
            out.extend(down.take_while(|s| *s >= least));
        }
        out
    }

    /// The user has asked for more than a kind and a slope.
    fn asks(&self) -> bool {
        self.wish.is_some_and(|w| {
            w.edge.is_some() || w.overhang_mm.is_some() || w.eaves.is_some() || w.top_mm.is_some()
        })
    }
}

/// A pitched roof worked out: its shape and what is told of it.
struct Worked {
    shape: Shape,
    slope: f64,
    edge: Option<RoofEdge>,
    along_x: bool,
    overhang: Overhang,
    short: Option<Short>,
}

impl Worked {
    /// The top of the covering above the floor of the first storey.
    fn top(&self, p: &Project, thickness: i64) -> Option<f64> {
        let slopes = self.shape.exact();
        let long = slopes.iter().map(Slope::long).fold(1.0, f64::max);
        let floor = levels_in_order(p).first()?.elevation_mm.0;
        Some((top_of(p)? - floor) as f64 + measure(&slopes).high_mm + thickness as f64 * long)
    }
}

/// The roof of the first of the slopes wanted whose top is no higher than it may be; the
/// lowest of them where none is.
fn lowest(p: &Project, want: &Want, of: impl Fn(f64) -> Worked) -> Option<Worked> {
    let mut last = None;
    for s in want.slopes() {
        let w = of(s);
        let fits = match (want.top(), w.top(p, want.data.thickness_mm)) {
            (Some(most), Some(top)) => top <= most as f64,
            _ => true,
        };
        last = Some(w);
        if fits {
            break;
        }
    }
    last
}

/// The overhang of a flat or shed roof: `usual`, shorter only where the roof of that
/// overhang, `outline`, would go over the boundary of the plot.
fn within_plot(
    p: &Project,
    usual: i64,
    outline: impl Fn(i64) -> Option<Vec<sikkatu_model::Xy>>,
) -> i64 {
    let Some(plot) = p.site.boundary.as_ref().map(|b| poly(&b.value)) else {
        return usual;
    };
    let over = |o: i64| {
        let beyond = sikkatu_geom::difference(&poly(&outline(o)?), &plot).ok()?;
        (beyond.area() > 0).then_some(Short::Boundary)
    };
    longest(usual, outside_mm(p), over).0
}

/// The roof again over the plan of `p` as an edit left it (PR 3.14), the way the
/// generator roofs a plan: over the outline of the highest storey, the roof the brief
/// asks for when that outline is a rectangle ([`place`]), a flat one otherwise
/// ([`place_outline`]). It keeps the id and the origin of `old`.
pub fn refit(p: &Project, old: &Roof) -> Option<Built> {
    let order = levels_in_order(p);
    let top = order.last()?;
    // With the opening over a room two storeys high below it (PR 3.15).
    let voids: Vec<Vec<sikkatu_model::Xy>> = crate::build::void_contours(p, &top.id);
    // A terrace on the roof of the storey below has no roof (PR 5.7).
    let rooms: Vec<&[sikkatu_model::Xy]> = p
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == top.id && s.open_sky.is_none())
        .map(|s| s.contour.as_slice())
        .chain(voids.iter().map(Vec::as_slice))
        .collect();
    let xs = rooms.iter().flat_map(|c| c.iter().map(|v| v.0 .0));
    let ys = rooms.iter().flat_map(|c| c.iter().map(|v| v.1 .0));
    let fp = Rect::new(xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?);
    let area: i128 = rooms.iter().map(|c| poly(c).area()).sum();
    let mut built = if area == fp.area() {
        place(p, &fp)?
    } else {
        place_outline(p, &crate::sketch::outline_of(&rooms)?)?
    };
    built.roof.id = old.id.clone();
    built.roof.origin = old.origin.clone();
    Some(built)
}

/// The top of the walls of the highest storey.
fn top_of(p: &Project) -> Option<i64> {
    let order = levels_in_order(p);
    let top = order.last()?;
    Some(top.elevation_mm.0 + top.height_mm.0)
}

/// The roof worked out as `w` on the walls of the highest storey, the outside ones raised to
/// its underside.
fn over_walls(p: &Project, want: &Want, w: &Worked, id: RofId) -> Option<Built> {
    let order = levels_in_order(p);
    let top = order.last()?;
    let height = top.height_mm.0;
    let shape = &w.shape;
    let outside = p.arch.walls.iter();
    let outside = outside.filter(|w| w.level == top.id && w.external && wall_line(w).is_some());
    // The parapets of terraces on roofs stand beside this roof, not under it (PR 5.7).
    let outside = outside.filter(|w| sikkatu_model::terrace::parapet_of(p, w).is_none());
    let raised = outside.filter_map(|w| {
        let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
        let (ha, hb) = (height + shape.rise(a), height + shape.rise(b));
        let bend = |(t, q)| Bend {
            at_mm: Mm(t),
            height_mm: Mm(height + shape.rise(q)),
        };
        let bends: Vec<Bend> = shape.bends(a, b).into_iter().map(bend).collect();
        let level = ha == w.height_mm.0 && hb == ha && bends.is_empty();
        (!level).then(|| Raised {
            id: w.id.clone(),
            height: Mm(ha),
            height_b: (hb != ha).then_some(Mm(hb)),
            bends,
        })
    });
    Some(Built {
        roof: Roof {
            id,
            kind: want.kind,
            slope_deg: Deg(w.slope),
            edge: w.edge,
            overhang_mm: Mm(w.overhang.eaves),
            thickness_mm: Some(Mm(want.data.thickness_mm)),
            planes: shape.planes(top_of(p)?),
            drains: Vec::new(),
            origin: None,
        },
        raised: raised.collect(),
        said: String::new(),
    })
}

/// Which way a shed over `fp` rises: across the short side; the high edge on the side whose
/// outward normal points the most to the north (north is +y turned by the angle of the site).
fn rises(p: &Project, fp: &Rect) -> (bool, bool) {
    let t =
        p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0) / 180.0 * core::f64::consts::PI;
    let (nx, ny) = (-libm::sin(t), libm::cos(t));
    let along_y = fp.height() <= fp.width();
    let up = if along_y { ny >= 0.0 } else { nx >= 0.0 };
    (along_y, up)
}

/// A shed roof.
fn shed(p: &Project, fp: &Rect, want: &Want, id: RofId) -> Option<Built> {
    let (along_y, up) = rises(p, fp);
    let of = |o: i64| Some(crate::build::rect_contour(&fp.grow(o)));
    let o = within_plot(p, want.overhang(), of);
    let w = lowest(p, want, |slope| {
        let edge = want.edge(slope, o, fp.width().min(fp.height()));
        Worked {
            shape: Shape::shed(fp, o, Pitch::of(slope, edge), along_y, up),
            slope,
            edge,
            along_x: along_y,
            overhang: Overhang { eaves: o, rake: o },
            short: None,
        }
    })?;
    let mut built = over_walls(p, want, &w, id)?;
    if want.asks() {
        built.said = say(p, want, &w, &built.roof, Some(fp));
    }
    Some(built)
}

/// A gable or a hip roof.
fn pitched(p: &Project, fp: &Rect, want: &Want, id: RofId) -> Option<Built> {
    let rules = roof_rules();
    let kind = want.kind;
    let land = Land::of(p, rules.eaves.to_boundary_mm);
    let usual = want.overhang();
    let (long, short) = (fp.width().max(fp.height()), fp.width().min(fp.height()));
    let w = lowest(p, want, |slope| {
        let over_eaves = tangent(want.edge_slope(slope).unwrap_or(slope));
        let of = |along_x| overhang(p, &land, fp, (kind, along_x), (usual, over_eaves));
        let mut along_x = fp.width() >= fp.height();
        if kind == RoofKind::Gable && (long - short) as f64 <= rules.square_share * long as f64 {
            // Either way will do for the rafters: the longer eaves, the ridge nearer to
            // east and west.
            let north = p.site.north_angle_deg.as_ref().map(|a| a.value.0);
            let sunny = |x: bool| {
                let line = if x {
                    Rect::new(0, 0, 2, 1)
                } else {
                    Rect::new(0, 0, 1, 2)
                };
                north.map_or(0, |n| (east_west(&line, n) * 1e3).round() as i64)
            };
            let good = |x: bool| (of(x).0.eaves, sunny(x));
            if good(!along_x) > good(along_x) {
                along_x = !along_x;
            }
        }
        let (o, why) = of(along_x);
        let across = match (kind, along_x) {
            (RoofKind::Hip, _) => short,
            (_, true) => fp.height(),
            (_, false) => fp.width(),
        };
        let edge = want.edge(slope, o.eaves, across / 2);
        let pitch = Pitch::of(slope, edge);
        Worked {
            shape: match kind {
                RoofKind::Hip => Shape::hip(fp, o.eaves, pitch),
                _ => Shape::gable(fp, o, pitch, along_x),
            },
            slope,
            edge,
            along_x,
            overhang: o,
            short: why,
        }
    })?;
    let mut built = over_walls(p, want, &w, id)?;
    built.said = say(p, want, &w, &built.roof, Some(fp));
    Some(built)
}

/// How high above the horizon a man at a window of a storey `height` high sees the sky past
/// eaves that go `overhang` out from the axis of the wall at the tangent `tan`, whole degrees;
/// `face`: how far out of the axis the wall itself is.
fn sky(height: i64, overhang: i64, tan: f64, face: i64) -> f64 {
    let up = height as f64 - overhang as f64 * tan - roof_rules().eaves.eye_mm as f64;
    let out = (overhang - face) as f64;
    (libm::atan2(up, out) / core::f64::consts::PI * 180.0).round()
}

/// What the user is told of the roof: where its ridge runs and how high, how much there is
/// to cover, what may be laid on it, why its eaves are short, and what came of his wishes.
/// `fp` is the rectangle it stands on, if it does on one.
fn say(p: &Project, want: &Want, w: &Worked, roof: &Roof, fp: Option<&Rect>) -> String {
    let t = &plan_texts().roof;
    let (o, along_x) = (w.overhang, w.along_x);
    let m = measure(&slopes_of(roof));
    let top = roof_top(p, roof);
    let face = want.face;
    let metres = |mm: i64| num(mm as f64 / 1000.0);
    let tenth = |mm: f64| num((mm / 100.0).round() / 10.0);
    let deg = num(roof.slope_deg.0);
    let side = fp.map_or(0, |fp| match (roof.kind, along_x) {
        (RoofKind::Hip, _) => fp.width().max(fp.height()),
        (_, true) => fp.width(),
        (_, false) => fp.height(),
    });
    let first = match roof.kind {
        RoofKind::Shed => &t.shed,
        _ if fp.is_none() => &t.wings,
        _ if m.ridge_mm > 0.0 => &t.ridge,
        _ => &t.peak,
    };
    let mut out = fill(
        first,
        &[
            ("side", metres(side)),
            ("valley", tenth(m.valley_mm)),
            ("top", tenth(top)),
            ("area", num((m.area_mm2 / 1e6).round())),
            ("eaves", metres(o.eaves - face)),
        ],
    );
    let mut more = |text: String| {
        out.push(' ');
        out.push_str(&text);
    };
    if let Some(e) = &w.edge {
        let vars = [
            ("edge", num(e.slope_deg.0)),
            ("width", tenth((o.eaves + e.depth_mm.0) as f64)),
            ("deg", deg.clone()),
        ];
        more(fill(&t.edge, &vars));
        let said = want.wish.and_then(|w| w.edge.as_ref()?.width_mm);
        if let Some(s) = said.filter(|s| s.0 < o.eaves + e.depth_mm.0) {
            let vars = [("asked", metres(s.0)), ("wall", metres(e.depth_mm.0))];
            more(fill(&t.edge_wider, &vars));
        }
    }
    if o.rake != o.eaves {
        more(fill(&t.rake, &[("rake", metres(o.rake - face))]));
    }
    let usual = want.overhang();
    if let Some(why) = w.short {
        let key = match why {
            Short::Boundary => "boundary",
            Short::Setback => "setback",
            Short::Openings => "openings",
            Short::Court => "court",
        };
        let texts = if usual == want.usual() {
            &t.short
        } else {
            &t.short_of
        };
        let text = texts.get(key).map_or("", String::as_str);
        more(fill(text, &[("usual", metres(usual - face))]));
    }
    if let Some(most) = want.top() {
        let first = num(want.slope());
        let vars = [
            ("limit", metres(most)),
            ("top", tenth(top)),
            ("deg", deg.clone()),
            ("usual", first.clone()),
        ];
        if top > most as f64 {
            more(fill(&t.top_over, &vars));
        } else if first != deg {
            more(fill(&t.top_kept, &vars));
        }
    }
    // What the eaves leave of the sky, against those the program would have made.
    let height = levels_in_order(p).last().map_or(0, |l| l.height_mm.0);
    let now = sky(height, o.eaves, w.shape.pitch.eaves(), face);
    let was = sky(height, want.usual(), tangent(w.slope), face);
    if want.asks() && now != was {
        more(fill(&t.sky, &[("sky", num(now)), ("was", num(was))]));
    }
    // The covering has to bear the gentler of the two slopes.
    let gentle = roof.gentlest().0;
    let covers = roof_rules().cover(gentle);
    let text = t.covers.get(covers).map_or("", String::as_str);
    more(fill(text, &[("deg", num(gentle))]));
    out
}

/// The roof over an outline that is not a rectangle: an L the generator made or a house its
/// owner drew (PR 5.7). A slope goes up from every side of it, or a gable stands on the ends
/// of its wings; a shed is one plane over all of it, a flat roof the outline set out by the
/// overhang all round. `outline` runs around the storey by the axes of its outside walls;
/// every side is along x or y.
pub fn place_outline(p: &Project, outline: &[sikkatu_model::Xy]) -> Option<Built> {
    let id = RofId::new(p.meta.next_id.get("rof").copied().unwrap_or(1).max(1));
    let want = Want::of(p, kind_over(p));
    if want.kind != RoofKind::Flat && want.slope() != 0.0 {
        if let Some(b) = pitched_outline(p, outline, &want, id.clone()) {
            return Some(b);
        }
    }
    let want = Want::of(p, RoofKind::Flat);
    let of = |o: i64| over_outline(outline, o);
    let o = within_plot(p, want.overhang(), of);
    flat(p, of(o)?, o, want.data, id)
}

/// A shed, a gable or a hip roof over an outline that is not a rectangle.
fn pitched_outline(
    p: &Project,
    outline: &[sikkatu_model::Xy],
    want: &Want,
    id: RofId,
) -> Option<Built> {
    let pts = outline.iter().map(|v| Pt::new(v.0 .0, v.1 .0));
    // The roof goes over a slit in the outline, and not round it.
    let slit = (roof_rules().slit_mm - 1) / 2;
    let whole = skeleton::without_slits(&Poly::new(pts.collect()), slit);
    let ring = skeleton::tidy(&whole);
    let ring: Vec<(i64, i64)> = ring.iter().map(|q| (q.x, q.y)).collect();
    let w = if want.kind == RoofKind::Shed {
        let (xs, ys) = (ring.iter().map(|q| q.0), ring.iter().map(|q| q.1));
        let whole = Rect::new(xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?);
        let (along_y, up) = rises(p, &whole);
        let of = |o: i64| over_outline(outline, o);
        let o = within_plot(p, court(&ring, want.overhang()), of);
        lowest(p, want, |slope| {
            let edge = want.edge(slope, o, whole.width().min(whole.height()));
            Worked {
                shape: Shape::shed_over(&ring, o, Pitch::of(slope, edge), along_y, up),
                slope,
                edge,
                along_x: along_y,
                overhang: Overhang { eaves: o, rake: o },
                short: None,
            }
        })?
    } else {
        let gable = want.kind == RoofKind::Gable;
        let land = Land::of(p, roof_rules().eaves.to_boundary_mm);
        let (wanted, least) = (want.overhang(), want.face);
        let usual = court(&ring, wanted).max(least);
        let ends = if gable {
            wing_ends(&moved_out(&ring, &|_| usual))
        } else {
            vec![false; ring.len()]
        };
        let narrow = (usual < wanted).then_some(Short::Court);
        let against =
            |o: Overhang| land.against_ring(&ring, &|i| if ends[i] { o.rake } else { o.eaves });
        lowest(p, want, |slope| {
            let tan = tangent(want.edge_slope(slope).unwrap_or(slope));
            let free = over_openings(p, tan, None).min(usual);
            let (eaves, why) = longest(free, least, |o| {
                against(Overhang {
                    eaves: o,
                    rake: if gable { least } else { o },
                })
            });
            let why = why.or((free < usual).then_some(Short::Openings));
            let (rake, short) = if gable {
                longest(usual, least, |o| against(Overhang { eaves, rake: o }))
            } else {
                (eaves, None)
            };
            let o = Overhang { eaves, rake };
            let shape = |edge| Shape::over(&ring, &ends, o, Pitch::of(slope, edge));
            // The band along the eaves goes round the narrowest wing too.
            let run = shape(None).as_ref().map_or(0, Shape::narrowest);
            let edge = want.edge(slope, o.eaves, run);
            Worked {
                shape: shape(edge)
                    .unwrap_or_else(|| Shape::new(Vec::new(), Pitch::of(slope, edge))),
                slope,
                edge,
                along_x: true,
                overhang: o,
                short: why.or(short).or(narrow),
            }
        })?
    };
    if w.shape.slopes.is_empty() {
        return None;
    }
    let mut built = over_walls(p, want, &w, id)?;
    if want.kind != RoofKind::Shed || want.asks() {
        built.said = say(p, want, &w, &built.roof, None);
    }
    Some(built)
}

/// A flat roof of the outline `contour` on the walls of the highest storey.
fn flat(
    p: &Project,
    contour: Vec<sikkatu_model::Xy>,
    o: i64,
    data: RoofData,
    id: RofId,
) -> Option<Built> {
    let z_top = top_of(p)?;
    let corner = |c: &sikkatu_model::Xy| Xyz::new(c.0 .0, c.1 .0, z_top);
    let points = contour.iter().map(corner).collect();
    Some(Built {
        roof: Roof {
            id,
            kind: RoofKind::Flat,
            slope_deg: Deg(0.0),
            edge: None,
            overhang_mm: Mm(o),
            thickness_mm: Some(Mm(data.thickness_mm)),
            planes: vec![RoofPlane { points }],
            drains: Vec::new(),
            origin: None,
        },
        raised: Vec::new(),
        said: String::new(),
    })
}

/// The contour of a roof over `outline` set out by the overhang `o` all round.
fn over_outline(outline: &[sikkatu_model::Xy], o: i64) -> Option<Vec<sikkatu_model::Xy>> {
    let pts: Vec<sikkatu_geom::Pt> = outline
        .iter()
        .map(|v| sikkatu_geom::Pt::new(v.0 .0, v.1 .0))
        .collect();
    let ring = sikkatu_geom::Poly::new(pts).to_ccw();
    let ring = ring.points();
    let n = ring.len();
    if n < 4 {
        return None;
    }
    // Each side moves out by the overhang: counterclockwise the outside is on the right.
    let moved: Vec<(bool, i64)> = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if a.y == b.y {
                (true, if b.x > a.x { a.y - o } else { a.y + o })
            } else {
                (false, if b.y > a.y { a.x + o } else { a.x - o })
            }
        })
        .collect();
    let mut corners = Vec::new();
    for i in 0..n {
        // Corner i lies between side i - 1 and side i.
        let (prev, here) = (moved[(i + n - 1) % n], moved[i]);
        let (x, y) = match (prev.0, here.0) {
            (true, false) => (here.1, prev.1),
            (false, true) => (prev.1, here.1),
            _ => return None,
        };
        corners.push(sikkatu_geom::Pt::new(x, y));
    }
    // A notch narrower than twice the overhang closes up: the sides moved out cross. The
    // outline of the rooms grown by the overhang cell by cell is the roof then (PR 3.14).
    let moved_ring = sikkatu_geom::Poly::new(corners.clone());
    let sound = (0..n).all(|i| corners[i] != corners[(i + 1) % n])
        && moved_ring.is_ccw()
        && !moved_ring.self_intersects();
    if !sound {
        corners = grown(ring, o)?;
    }
    let corners = corners.iter().map(|c| sikkatu_model::Xy::new(c.x, c.y));
    Some(corners.collect())
}

/// The outline `ring` grown by `o` all round: the union of its cells, each grown by `o`.
fn grown(ring: &[sikkatu_geom::Pt], o: i64) -> Option<Vec<sikkatu_geom::Pt>> {
    let poly = sikkatu_geom::Poly::new(ring.to_vec());
    let ras = sikkatu_geom::ortho::Raster::new(&[&poly], &[]);
    let mask = ras.mask(&poly);
    let cells: Vec<Vec<sikkatu_model::Xy>> = mask
        .iter()
        .enumerate()
        .filter(|(_, on)| **on)
        .map(|(k, _)| {
            let c = ras.cell(k);
            let r = Rect::new(c.x0 - o, c.y0 - o, c.x1 + o, c.y1 + o);
            crate::build::rect_contour(&r)
        })
        .collect();
    let refs: Vec<&[sikkatu_model::Xy]> = cells.iter().map(|c| c.as_slice()).collect();
    let out = crate::sketch::outline_of(&refs)?;
    Some(
        out.iter()
            .map(|v| sikkatu_geom::Pt::new(v.0 .0, v.1 .0))
            .collect(),
    )
}
