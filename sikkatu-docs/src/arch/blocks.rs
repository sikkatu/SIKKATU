// SPDX-License-Identifier: AGPL-3.0-or-later
//! The house as bodies whose sides go along the axes of its plan. A wall is an outline along its
//! line and up, pushed across it; a floor is an outline from above between two heights.
//!
//! Where two of them touch there is no face to see: a wall, the beam over it and the next wall are
//! one smooth wall, for a house is plastered or faced over its frame. [`faces`] gives what is left
//! of all faces of one plane, and [`Form::at`] what a plane goes through.

use std::collections::BTreeMap;

use sikkatu_geom::{joined, Poly, Pt, Region, Shape};
use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::extent::{free_floor, slab_parts, wall_left, Piece, Ring};
use sikkatu_model::facade::{corner, flank_rect, skins, type_of};
use sikkatu_model::solid::{Solid, P3};
use sikkatu_model::terrace::{drop_mm, parapet_of};
use sikkatu_model::units::poly;
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{
    landing, BeamKind, Footing, FootingKind, GrdId, Level, Node, Project, SecId, Stair, StairHand,
    StairKind, StairStart, Wall,
};

use super::layers::of_terrace;
use super::makes::on_floor;
use super::storey::{column_box, fill_of, Along, Box4};
use super::storeys;
use crate::paper::{Fill, P2};
use crate::quantities::rules;

/// What a body is where one sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Wall,
    Frame,
    Stair,
    Window,
    Door,
    Roof,
    /// The lines of what covers a roof.
    Cover,
}

/// What a body is where a plane goes through it: bodies of one kind that touch are one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    /// The columns, the beams, the slabs, the stairs, the parapets: they are poured to be one.
    Frame,
    Foundation,
    /// The floor on the ground.
    Ground,
    Pile,
    Core,
    /// A layer before a wall by its number from the core outwards.
    Layer(usize),
    /// A layer on a floor by its number from below.
    Floor(usize),
}

/// A body for a picture: what it is, which element of the model it shows, what hides others and
/// the lines of it.
pub(super) struct Body {
    pub kind: Kind,
    pub id: String,
    pub solid: Solid,
}

/// One looks at the house from `out`, with this on one's right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Look {
    pub out: P2,
    pub right: P2,
}

impl Look {
    pub fn new(out: P2) -> Look {
        Look {
            out,
            right: [-out[1], out[0]],
        }
    }

    /// How far to the right a point of the plan is, and how near.
    pub fn see(&self, p: P2) -> P2 {
        let of = |w: P2| p[0] * w[0] + p[1] * w[1];
        [of(self.right), of(self.out)]
    }

    /// The point so far to the right, so high and so near.
    pub fn at(&self, u: f64, z: f64, near: f64) -> P3 {
        let of = |c: usize| self.right[c] * u + self.out[c] * near;
        [of(0), of(1), z]
    }
}

pub(super) fn whole(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

pub(super) fn pt([x, y]: P2) -> Pt {
    Pt::new(whole(x), whole(y))
}

/// A rectangle between two places one way and two the other.
pub(super) fn rect(u: P2, v: P2) -> Shape {
    let (u, v) = (
        [u[0].min(u[1]), u[0].max(u[1])],
        [v[0].min(v[1]), v[0].max(v[1])],
    );
    Poly::new(
        [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]]
            .map(pt)
            .to_vec(),
    )
    .into()
}

pub(super) fn boxed(b: &Box4) -> Shape {
    rect([b[0], b[2]], [b[1], b[3]])
}

fn of_rings((outer, holes): (Ring, Vec<Ring>)) -> Shape {
    let of = |r: Ring| Poly::new(r.into_iter().map(|(x, y)| Pt::new(x, y)).collect());
    Shape {
        outer: of(outer),
        holes: holes.into_iter().map(of).collect(),
    }
}

/// The form of a body.
#[derive(Clone, Debug)]
pub(super) enum Form {
    /// An outline along a line of the plan and up, from `q[0]` to `q[1]` out of that line.
    Upright { line: Along, q: P2, of: Shape },
    /// An outline from above, from `z[0]` up to `z[1]`.
    Level { of: Shape, z: P2 },
}

/// Where a line goes through a shape: along `k` it is at `at`.
pub(super) fn through(of: &Shape, k: usize, at: f64) -> Vec<P2> {
    let c = |q: Pt| [q.x as f64, q.y as f64];
    let mut out: Vec<f64> = Vec::new();
    for (a, b) in of.rings().flat_map(Poly::sides) {
        let (a, b) = (c(a), c(b));
        if (a[k] > at) != (b[k] > at) {
            let t = (at - a[k]) / (b[k] - a[k]);
            out.push(a[1 - k] + (b[1 - k] - a[1 - k]) * t);
        }
    }
    out.sort_by(f64::total_cmp);
    out.as_chunks::<2>().0.to_vec()
}

/// The sides of a shape with what it is made of on their left.
fn sides(of: &Shape) -> Vec<[Pt; 2]> {
    let round = |(i, r): (usize, &Poly)| -> Vec<[Pt; 2]> {
        let r = r.to_ccw();
        let one = |(a, b)| if i == 0 { [a, b] } else { [b, a] };
        r.sides().map(one).collect()
    };
    of.rings().enumerate().flat_map(round).collect()
}

impl Form {
    pub fn boxed(b: &Box4, z: P2) -> Form {
        Form::Level { of: boxed(b), z }
    }

    /// Its faces that look to the eye: how near each of them is, and its outline to the right
    /// and up.
    fn faces(&self, from: &Look) -> Vec<(f64, Shape)> {
        match self {
            Form::Upright { line, q, of } => {
                let looks = line.out[0] * from.out[0] + line.out[1] * from.out[1];
                if looks.abs() > 0.5 {
                    let near = from.see(line.at(0.0, if looks > 0.0 { q[1] } else { q[0] }))[1];
                    return vec![(near, turned(line, from, of))];
                }
                let along = line.way[0] * from.out[0] + line.way[1] * from.out[1];
                let own = sides(of).into_iter().filter(|[a, b]| {
                    // Going up it has the outside before it along the wall.
                    a.x == b.x && (b.y - a.y) as f64 * along > 0.0
                });
                own.map(|[a, b]| {
                    let t = a.x as f64;
                    let u = q.map(|q| from.see(line.at(t, q))[0]);
                    let z = [a.y as f64, b.y as f64];
                    (from.see(line.at(t, 0.0))[1], rect(u, z))
                })
                .collect()
            }
            Form::Level { of, z } => {
                let one = |[a, b]: [Pt; 2]| {
                    let d = [(b.x - a.x) as f64, (b.y - a.y) as f64];
                    let looks = d[1] * from.out[0] - d[0] * from.out[1];
                    let askew = d[0] * from.out[0] + d[1] * from.out[1];
                    let [p, q] = [a, b].map(|v| from.see([v.x as f64, v.y as f64]));
                    (askew == 0.0 && looks > 0.0).then(|| (p[1], rect([p[0], q[0]], *z)))
                };
                sides(of).into_iter().filter_map(one).collect()
            }
        }
    }

    /// What an upright plane that stands so near shows of it.
    pub fn at(&self, from: &Look, near: f64) -> Vec<Shape> {
        match self {
            Form::Upright { line, q, of } => {
                let looks = line.out[0] * from.out[0] + line.out[1] * from.out[1];
                if looks.abs() > 0.5 {
                    let [a, b] = q.map(|q| from.see(line.at(0.0, q))[1]);
                    let inside = a.min(b) < near && near < a.max(b);
                    return Vec::from_iter(inside.then(|| turned(line, from, of)));
                }
                let along = line.way[0] * from.out[0] + line.way[1] * from.out[1];
                let t = (near - from.see(line.from)[1]) * along;
                let u = q.map(|q| from.see(line.at(t, q))[0]);
                through(of, 0, t).into_iter().map(|z| rect(u, z)).collect()
            }
            Form::Level { of, z } => {
                // The line of the plan so near runs along the other axis.
                let k = usize::from(from.out[0] == 0.0);
                let ends = through(of, k, near * from.out[k]);
                let on = |v: f64| {
                    let mut p = [0.0; 2];
                    (p[k], p[1 - k]) = (near * from.out[k], v);
                    from.see(p)[0]
                };
                ends.into_iter().map(|u| rect(u.map(on), *z)).collect()
            }
        }
    }

    /// Its faces that look up: how high each of them is, and its outline from above.
    pub fn tops(&self) -> Vec<(f64, Shape)> {
        match self {
            Form::Upright { line, q, of } => {
                let own = sides(of)
                    .into_iter()
                    .filter(|[a, b]| a.y == b.y && b.x < a.x);
                let strip = |[a, b]: [Pt; 2]| line.strip([b.x as f64, a.x as f64], *q);
                own.map(|s| (s[0].y as f64, boxed(&strip(s)))).collect()
            }
            Form::Level { of, z } => vec![(z[1], of.clone())],
        }
    }

    /// What a level plane so high shows of it.
    fn level(&self, high: f64) -> Vec<Shape> {
        match self {
            Form::Upright { line, q, of } => {
                let ends = through(of, 1, high).into_iter();
                ends.map(|u| boxed(&line.strip(u, *q))).collect()
            }
            Form::Level { of, z } => {
                Vec::from_iter((z[0] < high && high < z[1]).then(|| of.clone()))
            }
        }
    }
}

/// An outline along a line as one sees it from there.
fn turned(line: &Along, from: &Look, of: &Shape) -> Shape {
    let ring = |r: &Poly| {
        let on = |q: &Pt| pt([from.see(line.at(q.x as f64, 0.0))[0], q.y as f64]);
        Poly::new(r.points().iter().map(on).collect())
    };
    Shape {
        outer: ring(&of.outer),
        holes: of.holes.iter().map(ring).collect(),
    }
}

/// A body of the house.
pub(super) struct Block {
    pub kind: Kind,
    pub part: Part,
    /// How it is hatched where a plane goes through it; the air has none.
    pub fill: Option<Fill>,
    pub id: String,
    pub form: Form,
}

/// The height of the ground against the floor of the first storey, as it is said or as usual.
pub(super) fn ground(p: &Project) -> f64 {
    let said = p.site.ground_z_mm.as_ref().map(|z| z.value.0);
    let floor = storeys(p).first().map_or(0, |l| l.elevation_mm.0);
    said.unwrap_or_else(|| floor + rules::ground_z_mm()) as f64
}

fn node(p: &Project, n: &Node) -> Option<P2> {
    let at = |id: &GrdId| {
        p.grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    Some([at(&n.x)?, at(&n.y)?])
}

fn section(p: &Project, id: &SecId) -> Option<P2> {
    let s = p.lib.sections.iter().find(|s| &s.id == id)?;
    Some([s.b_mm.0 as f64, s.h_mm.0 as f64])
}

/// The strip a beam between two nodes takes of the plan.
fn strip(a: P2, b: P2, wide: f64) -> Box4 {
    let half = wide / 2.0;
    let level = (a[1] - b[1]).abs() < (a[0] - b[0]).abs();
    let [x, y] = if level { [0.0, half] } else { [half, 0.0] };
    [
        a[0].min(b[0]) - x,
        a[1].min(b[1]) - y,
        a[0].max(b[0]) + x,
        a[1].max(b[1]) + y,
    ]
}

/// The bodies of a house.
struct Maker<'p> {
    p: &'p Project,
    out: Vec<Block>,
}

/// The bodies of a house as one sees them: the walls go from floor to floor over the frame in
/// them. `all`: those in the house as well.
pub(super) fn seen(p: &Project, all: bool) -> Vec<Block> {
    let mut m = Maker { p, out: Vec::new() };
    m.whole_walls(all);
    m.layers();
    m.frame(false);
    m.foundation();
    if all {
        m.stairs();
    } else {
        m.terraces();
    }
    m.out
}

/// What of a house one sees of its foundation where the ground is taken away, down to `low`.
pub(super) fn under_ground(p: &Project, low: f64) -> Vec<Block> {
    let mut m = Maker { p, out: Vec::new() };
    m.piles();
    for b in &mut m.out {
        if let Form::Level { z, .. } = &mut b.form {
            z[0] = z[0].max(low);
        }
    }
    m.out
}

/// The bodies of a house as they are built, each beside the others, for a plane to go through.
pub(super) fn built(p: &Project) -> Vec<Block> {
    let mut m = Maker { p, out: Vec::new() };
    m.walls();
    m.layers();
    m.frame(true);
    m.foundation();
    m.piles();
    m.stairs();
    m.ground_floor();
    m.floors();
    m.out
}

impl<'p> Maker<'p> {
    fn put(&mut self, kind: Kind, part: Part, fill: Option<Fill>, id: &str, form: Form) {
        self.out.push(Block {
            kind,
            part,
            fill,
            id: id.to_string(),
            form,
        });
    }

    fn level(&self, id: &sikkatu_model::LvlId) -> Option<&'p Level> {
        self.p.levels.iter().find(|l| &l.id == id)
    }

    /// The openings of a wall in its outline.
    fn holes(&self, w: &Wall, z0: f64) -> Vec<Shape> {
        let own = self.p.arch.openings.iter().filter(|o| o.host == w.id);
        own.map(|o| {
            let u = [o.offset_mm.0, o.offset_mm.0 + o.width_mm.0].map(|v| v as f64);
            rect(u, [o.sill_mm.0, o.head_mm.0].map(|v| z0 + v as f64))
        })
        .collect()
    }

    fn upright(&mut self, w: &Wall, line: Along, q: P2, of: &[Shape], cut: &[Shape], fill: Fill) {
        let poured = parapet_of(self.p, w).is_some();
        let part = if poured { Part::Frame } else { Part::Core };
        let left: Region = joined(of, cut).unwrap_or_default();
        for of in left.shapes {
            let form = Form::Upright { line, q, of };
            self.put(Kind::Wall, part, Some(fill), w.id.as_str(), form);
        }
    }

    /// The walls from floor to floor, round the corners of the house.
    fn whole_walls(&mut self, all: bool) {
        let p = self.p;
        let ground = ground(p);
        let lowest = storeys(p).first().map(|l| &l.id);
        for w in p.arch.walls.iter().filter(|w| all || w.external) {
            let (Some(line), Some(ty), Some(l)) =
                (Along::of(w), type_of(p, w), self.level(&w.level))
            else {
                continue;
            };
            let [inside, core] = ty.faces();
            // At a corner it goes on to the face of the other wall.
            let end = |last: bool| match corner(&p.arch.walls, w, last).filter(|_| w.external) {
                Some(true) => core,
                Some(false) => inside,
                None => 0.0,
            };
            let z0 = l.elevation_mm.0 as f64;
            let left = wall_left(p, w);
            let foot = left.iter().map(|q| q.base_mm).min().unwrap_or(0) as f64;
            // From outside it goes down to the ground.
            let down = !all && Some(&w.level) == lowest;
            let foot = if down { (ground - z0).min(foot) } else { foot };
            let (a, b) = (-end(false), line.long + end(true));
            let mut ring = vec![pt([a, z0 + foot]), pt([b, z0 + foot])];
            let mut top: Vec<P2> = w.top().iter().map(|(t, h)| [*t, *h]).collect();
            // Its top goes on past the ends as it goes there.
            if let Some(first) = top.first_mut() {
                *first = [a, w.top_at(a)];
            }
            if let Some(last) = top.last_mut() {
                *last = [b, w.top_at(b)];
            }
            ring.extend(top.iter().rev().map(|[t, h]| pt([*t, z0 + h])));
            let fill = fill_of(p, &ty.material);
            let holes = self.holes(w, z0);
            self.upright(
                w,
                line,
                [-inside, core],
                &[Poly::new(ring).into()],
                &holes,
                fill,
            );
        }
    }

    /// What is laid of the walls between the parts of the frame.
    fn walls(&mut self) {
        let p = self.p;
        for w in &p.arch.walls {
            let (Some(line), Some(ty), Some(l)) =
                (Along::of(w), type_of(p, w), self.level(&w.level))
            else {
                continue;
            };
            let [inside, core] = ty.faces();
            let z0 = l.elevation_mm.0 as f64;
            let one = |q: &Piece| {
                let up = |v: i64| z0 + v as f64;
                let ring = [
                    [q.from_mm, up(q.base_mm)],
                    [q.to_mm, up(q.base_mm)],
                    [q.to_mm, up(q.height_to_mm)],
                    [q.from_mm, up(q.height_mm)],
                ];
                Shape::from(Poly::new(ring.map(pt).to_vec()))
            };
            let laid: Vec<Shape> = wall_left(p, w).iter().map(one).collect();
            let holes = self.holes(w, z0);
            self.upright(
                w,
                line,
                [-inside, core],
                &laid,
                &holes,
                fill_of(p, &ty.material),
            );
        }
    }

    /// The layers before the outside walls.
    fn layers(&mut self) {
        let p = self.p;
        for s in skins(p) {
            let (Some(line), Some(l)) = (Along::of(s.wall), self.level(&s.wall.level)) else {
                continue;
            };
            let z0 = l.elevation_mm.0;
            let fill = match (s.layer.of, &s.layer.material) {
                (LayerOf::Air, _) | (_, None) => None,
                (LayerOf::Facing, _) if !s.layer.stands => Some(Fill::Solid),
                (_, Some(id)) => Some(fill_of(p, id)),
            };
            for slab in s.slabs(p) {
                for (outer, holes) in &slab.parts {
                    let up = |r: &Ring| r.iter().map(|(u, z)| (*u, z + z0)).collect::<Ring>();
                    let of = of_rings((up(outer), holes.iter().map(up).collect()));
                    let form = Form::Upright {
                        line,
                        q: slab.out,
                        of,
                    };
                    self.put(
                        Kind::Wall,
                        Part::Layer(s.at),
                        fill,
                        s.wall.id.as_str(),
                        form,
                    );
                }
            }
        }
    }

    /// The columns, the beams and the slabs; with `all` those over the openings as well.
    fn frame(&mut self, all: bool) {
        let p = self.p;
        let s = &p.structure;
        let concrete = Some(Fill::Concrete);
        for c in &s.columns {
            if let Some(b) = column_box(p, c) {
                let form = Form::boxed(&b, [c.bottom_z_mm.0, c.top_z_mm.0].map(|v| v as f64));
                self.put(Kind::Frame, Part::Frame, concrete, c.id.as_str(), form);
            }
        }
        for b in s.beams.iter().filter(|b| all || b.kind != BeamKind::Lintel) {
            let ends = node(p, &b.a).zip(node(p, &b.b));
            let (Some((a, c)), Some([wide, high]), Some(l)) =
                (ends, section(p, &b.section), self.level(&b.level))
            else {
                continue;
            };
            let top = b.top(l).0 as f64;
            let form = Form::boxed(&strip(a, c, wide), [top - high, top]);
            self.put(Kind::Frame, Part::Frame, concrete, b.id.as_str(), form);
        }
        for q in &s.slabs {
            let Some(l) = self.level(&q.level) else {
                continue;
            };
            let top = q.top(l).0 as f64;
            let own = p.arch.stairs.iter().filter(|t| q.holes.contains(&t.id));
            let wells: Vec<_> = own.map(|t| t.rect.clone()).collect();
            for one in slab_parts(&q.contour, &wells) {
                let z = [top - q.thickness_mm.0 as f64, top];
                let form = Form::Level {
                    of: of_rings(one),
                    z,
                };
                self.put(Kind::Frame, Part::Frame, concrete, q.id.as_str(), form);
            }
        }
    }

    fn foundation(&mut self) {
        let p = self.p;
        for f in &p.structure.footings {
            let mut put = |of: Shape, z: P2| {
                let form = Form::Level { of, z };
                self.put(
                    Kind::Frame,
                    Part::Foundation,
                    Some(Fill::Concrete),
                    f.id.as_str(),
                    form,
                );
            };
            let top = f.top_z_mm.0 as f64;
            if let (Some(contour), Some(high)) = (&f.contour, f.thickness_mm) {
                put(poly(contour).into(), [top - high.0 as f64, top]);
            }
            if let Some((r, high)) = grade_beam(p, f) {
                put(boxed(&r), [top - high, top]);
                if let Some(r) = flank_rect(p, f) {
                    put(
                        boxed(&[r.x0, r.y0, r.x1, r.y1].map(|v| v as f64)),
                        [top - high, top],
                    );
                }
            }
        }
    }

    fn piles(&mut self) {
        for q in &self.p.structure.piles {
            if let Some([b, h]) = section(self.p, &q.section) {
                let (x, y) = (q.x_mm.0 as f64, q.y_mm.0 as f64);
                let on = [x - b / 2.0, y - h / 2.0, x + b / 2.0, y + h / 2.0];
                let head = q.head_z_mm.0 as f64;
                let form = Form::boxed(&on, [head - q.length_mm.0 as f64, head]);
                let id = q.id.as_str();
                self.put(Kind::Frame, Part::Pile, Some(Fill::Concrete), id, form);
            }
        }
    }

    /// The floor on the ground in the rooms of the lowest storey, where no slab of the frame and no
    /// raft is that floor, and what it lies on.
    fn ground_floor(&mut self) {
        let p = self.p;
        let Some(low) = storeys(p).first().copied() else {
            return;
        };
        let s = &p.structure;
        let raft = s.footings.iter().any(|f| f.kind == FootingKind::Raft);
        let deck = s
            .slabs
            .iter()
            .any(|q| q.level == low.id && q.top(low) == low.elevation_mm);
        if raft || deck || s.footings.is_empty() {
            return;
        }
        let top = low.elevation_mm.0 as f64;
        let thick = rules::ground_mm();
        let rooms = p.arch.spaces.iter().filter(|s| s.level == low.id);
        // It goes on to the faces of the walls that stand on the foundation; doors lead over it.
        let under: Vec<Shape> = rooms.map(|s| poly(&s.contour).into()).collect();
        let walls: Vec<Shape> = p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == low.id && w.external)
            .filter_map(|w| Some((Along::of(w)?, type_of(p, w)?)))
            .map(|(line, ty)| boxed(&line.strip([0.0, line.long], [-ty.faces()[0], ty.faces()[1]])))
            .collect();
        for of in joined(&under, &walls).unwrap_or_default().shapes {
            let bed = Form::Level {
                of: of.clone(),
                z: [top - thick - rules::bedding_mm(), top - thick],
            };
            self.put(
                Kind::Frame,
                Part::Floor(0),
                Some(Fill::Mortar),
                low.id.as_str(),
                bed,
            );
            let form = Form::Level {
                of,
                z: [top - thick, top],
            };
            self.put(
                Kind::Frame,
                Part::Ground,
                Some(Fill::Concrete),
                low.id.as_str(),
                form,
            );
        }
    }

    /// What lies on the floors of the rooms and of the terraces.
    fn floors(&mut self) {
        let p = self.p;
        for s in p.arch.spaces.iter().filter(|s| s.open_sky.is_none()) {
            let (laid, mut z) = on_floor(p, s);
            let wells: Vec<Shape> = p
                .arch
                .stairs
                .iter()
                .filter(|t| t.to == s.level)
                .map(|t| boxed(&well(t)))
                .collect();
            let free: Vec<Shape> = free_floor(p, s).into_iter().map(of_rings).collect();
            let left = joined(&free, &wells).unwrap_or_default();
            for (n, one) in laid.iter().rev().enumerate() {
                for of in left.shapes.iter().filter(|_| one.mm > 0.0) {
                    let form = Form::Level {
                        of: of.clone(),
                        z: [z, z + one.mm],
                    };
                    self.put(Kind::Frame, Part::Floor(n), one.fill, s.id.as_str(), form);
                }
                z += one.mm;
            }
        }
        self.under_doors();
        self.terraces();
    }

    /// The floor goes on through the doors: that of the first room beside each of them.
    fn under_doors(&mut self) {
        let p = self.p;
        for o in p.arch.openings.iter().filter(|o| o.sill_mm.0 == 0) {
            let host = p.arch.walls.iter().find(|w| w.id == o.host);
            let Some((w, line)) = host.and_then(|w| Some((w, Along::of(w)?))) else {
                continue;
            };
            let Some(ty) = type_of(p, w) else {
                continue;
            };
            let [inside, core] = ty.faces();
            let u = [o.offset_mm.0, o.offset_mm.0 + o.width_mm.0].map(|v| v as f64);
            let near = [-inside - 50.0, core + 50.0].map(|q| pt(line.at((u[0] + u[1]) / 2.0, q)));
            let rooms = p
                .arch
                .spaces
                .iter()
                .filter(|s| s.level == w.level && s.open_sky.is_none());
            let mut rooms = rooms.filter(|s| near.iter().any(|q| poly(&s.contour).contains(*q)));
            let Some(room) = rooms.next() else {
                continue;
            };
            let on = line.strip(u, [-inside, core]);
            let (laid, mut z) = on_floor(p, room);
            for (n, one) in laid.iter().rev().enumerate().filter(|(_, l)| l.mm > 0.0) {
                let form = Form::boxed(&on, [z, z + one.mm]);
                self.put(Kind::Frame, Part::Floor(n), one.fill, o.id.as_str(), form);
                z += one.mm;
            }
        }
    }

    /// What lies on the slabs of the terraces, over the rooms of the storey below.
    fn terraces(&mut self) {
        let p = self.p;
        for s in &p.arch.spaces {
            let (Some(sky), Some(l)) = (&s.open_sky, self.level(&s.level)) else {
                continue;
            };
            let mut z = (l.elevation_mm.0 - drop_mm(s, sky)) as f64;
            let free: Vec<Shape> = free_floor(p, s).into_iter().map(of_rings).collect();
            for (n, one) in of_terrace(s, sky).iter().rev().enumerate() {
                for of in &free {
                    let form = Form::Level {
                        of: of.clone(),
                        z: [z, z + one.mm],
                    };
                    self.put(Kind::Frame, Part::Floor(n), one.fill, s.id.as_str(), form);
                }
                z += one.mm;
            }
        }
    }

    fn stairs(&mut self) {
        let p = self.p;
        for s in &p.arch.stairs {
            let of = steps(p, s);
            let ends = [&s.from, &s.to].map(|id| self.level(id).map(|l| l.elevation_mm.0 as f64));
            let [Some(low), Some(high)] = ends else {
                continue;
            };
            let id = s.id.as_str();
            for form in of.forms([low, high]) {
                self.put(Kind::Stair, Part::Frame, Some(Fill::Concrete), id, form);
            }
            for q in landing::posts(p, s).into_iter().flatten() {
                let on = [q.rect.x0, q.rect.y0, q.rect.x1, q.rect.y1].map(|v| v as f64);
                let form = Form::boxed(&on, q.z);
                self.put(Kind::Frame, Part::Frame, Some(Fill::Concrete), id, form);
            }
        }
    }
}

/// The strip of a grade beam and how high it is.
fn grade_beam(p: &Project, f: &Footing) -> Option<(Box4, f64)> {
    let (a, b) = (node(p, f.a.as_ref()?)?, node(p, f.b.as_ref()?)?);
    let [wide, high] = section(p, f.section.as_ref()?)?;
    Some((strip(a, b, wide), high))
}

/// Where the opening of a stair is.
pub(super) fn well(s: &Stair) -> Box4 {
    let (a, b) = (&s.rect.min, &s.rect.max);
    [a.0 .0, a.1 .0, b.0 .0, b.1 .0].map(|v| v as f64)
}

/// A stair as it is poured: which way it goes, and how thick the floors are at its two ends.
pub(super) struct Steps<'s> {
    s: &'s Stair,
    line: Along,
    /// The two sides of the first flight and of the second, out of the line; and of all of it.
    flights: [P2; 2],
    wide: P2,
    long: f64,
    /// How far the landing goes into the wall behind it.
    bearing: f64,
    foot: f64,
    above: f64,
}

/// How thick a slab of the house is under a place at a height; none where there is no slab.
fn slab_under(p: &Project, at: P2, top: i64) -> Option<f64> {
    let own = p.structure.slabs.iter().filter(|q| {
        let level = p.levels.iter().find(|l| l.id == q.level);
        level.is_some_and(|l| q.top(l).0 == top) && poly(&q.contour).contains(pt(at))
    });
    own.map(|q| q.thickness_mm.0 as f64).reduce(f64::min)
}

/// A stair with where it begins and which way it goes.
pub(super) fn steps<'s>(p: &Project, s: &'s Stair) -> Steps<'s> {
    let [x0, y0, x1, y1] = well(s);
    // One goes up along `way`; `out` is on the left of that.
    let (from, way, out, long, side) = match s.start_or_default() {
        StairStart::XMin => ([x0, y0], [1.0, 0.0], [0.0, 1.0], x1 - x0, y1 - y0),
        StairStart::XMax => ([x1, y1], [-1.0, 0.0], [0.0, -1.0], x1 - x0, y1 - y0),
        StairStart::YMin => ([x1, y0], [0.0, 1.0], [-1.0, 0.0], y1 - y0, x1 - x0),
        StairStart::YMax => ([x0, y1], [0.0, -1.0], [1.0, 0.0], y1 - y0, x1 - x0),
    };
    let wide = s.width_mm.0 as f64;
    let mut flights = [[0.0, wide], [side - wide, side]];
    if s.hand_or_default() != StairHand::Right {
        flights.swap(0, 1);
    }
    let line = Along {
        from,
        way,
        out,
        long,
    };
    let z = |id| {
        p.levels
            .iter()
            .find(|l| &l.id == id)
            .map(|l| l.elevation_mm.0)
    };
    let waist = STAIR_WAIST_MM as f64;
    let first = line.at(1.0, (flights[0][0] + flights[0][1]) / 2.0);
    let raft = p
        .structure
        .footings
        .iter()
        .find(|f| f.kind == FootingKind::Raft);
    let lowest = storeys(p).first().is_some_and(|l| l.id == s.from);
    let foot = match z(&s.from) {
        Some(low) if slab_under(p, first, low).is_none() || in_another_well(p, s, first) => {
            match raft.filter(|_| lowest) {
                Some(f) => ((low - f.top_z_mm.0) as f64).clamp(0.0, waist),
                None if lowest => 0.0,
                None => waist,
            }
        }
        _ => 0.0,
    };
    let thick = |q: &&sikkatu_model::Slab| {
        let level = p.levels.iter().find(|l| l.id == q.level);
        level.is_some_and(|l| Some(q.top(l).0) == z(&s.to))
    };
    let over = p.structure.slabs.iter().filter(thick);
    let above = over.map(|q| q.thickness_mm.0 as f64).fold(waist, f64::min);
    let bearing = landing::edge(p, s).map_or(0.0, |e| e.bearing_mm() as f64);
    Steps {
        s,
        line,
        flights,
        wide: [0.0, side],
        long,
        bearing,
        foot,
        above,
    }
}

/// Whether a place is in the opening of another stair, where the slab under it is cut out.
fn in_another_well(p: &Project, s: &Stair, at: P2) -> bool {
    p.arch.stairs.iter().any(|t| {
        let [x0, y0, x1, y1] = well(t);
        t.id != s.id && t.to == s.from && x0 < at[0] && at[0] < x1 && y0 < at[1] && at[1] < y1
    })
}

impl Steps<'_> {
    /// The line it goes up along, and the two sides of its flights out of that line, the first
    /// flight first.
    pub fn way(&self) -> (Along, [P2; 2]) {
        (self.line, self.flights)
    }

    fn forms(&self, [low, high]: P2) -> Vec<Form> {
        let s = self.s;
        let waist = STAIR_WAIST_MM as f64;
        let count = flights(s.kind, s.risers, whole(high - low));
        let tread = s.tread_mm.0 as f64;
        let rise = (high - low) / f64::from(s.risers.max(1));
        let run = |n: u32| f64::from(n.saturating_sub(1)) * tread;
        let mut out = Vec::new();
        let flat = |u: P2, q: P2, z: P2| {
            let on = self.line.strip(u, q);
            (u[1] - u[0] > 0.5).then(|| Form::boxed(&on, z))
        };
        let [first, second] = self.flights;
        match (s.kind, &count[..]) {
            (StairKind::Straight, all) => {
                let (mut u, mut z) = (0.0, low);
                let wide = first[1] - first[0];
                for (k, n) in all.iter().enumerate() {
                    if k > 0 {
                        out.extend(flat([u, u + wide], first, [z - waist, z]));
                        u += wide;
                    }
                    let last = k + 1 == all.len();
                    let ends = [
                        if k == 0 { self.foot } else { waist },
                        if last { self.above } else { waist },
                    ];
                    let of = self.flight(u, 1.0, z, *n, [rise, tread], ends);
                    out.push(Form::Upright {
                        line: self.line,
                        q: first,
                        of,
                    });
                    u += run(*n);
                    z += f64::from(*n) * rise;
                }
                out.extend(flat([u, self.long], first, [high - self.above, high]));
            }
            (StairKind::UShape, &[n, m]) => {
                let z = low + f64::from(n) * rise;
                let size = [rise, tread];
                let of = self.flight(0.0, 1.0, low, n, size, [self.foot, waist]);
                out.push(Form::Upright {
                    line: self.line,
                    q: first,
                    of,
                });
                let far = self.long + self.bearing;
                out.extend(flat([run(n), far], self.wide, [z - waist, z]));
                let of = self.flight(run(n), -1.0, z, m, size, [waist, self.above]);
                out.push(Form::Upright {
                    line: self.line,
                    q: second,
                    of,
                });
                let end = run(n) - run(m);
                out.extend(flat([0.0, end], second, [high - self.above, high]));
            }
            _ => {}
        }
        out
    }

    /// The outline of a flight that begins at `from` and goes `way` along the line: its steps over
    /// its even underside, which begins under the floor it stands on and ends under that it
    /// leads to.
    fn flight(&self, from: f64, way: f64, z: f64, n: u32, [rise, tread]: P2, ends: P2) -> Shape {
        let waist = STAIR_WAIST_MM as f64;
        let slope = rise / tread;
        let [foot, head] = ends;
        let last = f64::from(n.saturating_sub(1)) * tread;
        let top = z + f64::from(n) * rise;
        let end = f64::from(n) * tread + (waist - head) / slope;
        let mut ring = vec![[0.0, z - foot]];
        // Where its underside leaves the floor it begins on.
        let bend = (waist - foot) / slope;
        if bend > 0.5 {
            ring.push([bend, z - foot]);
        }
        ring.push([end, top - head]);
        ring.push([last, top - head]);
        for k in (0..n.saturating_sub(1)).rev() {
            let up = z + f64::from(k + 1) * rise;
            ring.push([f64::from(k + 1) * tread, up]);
            ring.push([f64::from(k) * tread, up]);
        }
        Poly::new(
            ring.into_iter()
                .map(|[u, z]| pt([from + way * u, z]))
                .collect(),
        )
        .into()
    }
}

/// A landing between two flights: on the plan, how high its top is, and the niche for it in the wall
/// behind it where it lies on that.
pub(super) struct Landing {
    pub at: Box4,
    pub top: f64,
    pub niche: Option<Niche>,
}

/// A niche in a wall for the edge of a landing: on the plan, how long, how deep and how high it is.
pub(super) struct Niche {
    pub at: Box4,
    pub size: [i64; 3],
    pub foot: f64,
    /// The way out of the room, through the wall.
    pub out: P2,
}

/// The landings of a stair, from the lowest one.
pub(super) fn landings(p: &Project, s: &Stair) -> Vec<Landing> {
    let z = |id| {
        let l = p.levels.iter().find(|l| &l.id == id);
        l.map(|l| l.elevation_mm.0 as f64)
    };
    let Some((low, high)) = z(&s.from).zip(z(&s.to)) else {
        return Vec::new();
    };
    let of = steps(p, s);
    let tread = s.tread_mm.0 as f64;
    let rise = (high - low) / f64::from(s.risers.max(1));
    let run = |n: u32| f64::from(n.saturating_sub(1)) * tread;
    let first = of.flights[0];
    let mut out = Vec::new();
    match (s.kind, &flights(s.kind, s.risers, whole(high - low))[..]) {
        (StairKind::Straight, all) => {
            let (mut u, mut z) = (0.0, low);
            let wide = first[1] - first[0];
            for n in &all[..all.len().saturating_sub(1)] {
                u += run(*n);
                z += f64::from(*n) * rise;
                out.push(Landing {
                    at: of.line.strip([u, u + wide], first),
                    top: z,
                    niche: None,
                });
                u += wide;
            }
        }
        (StairKind::UShape, &[n, _]) => {
            let top = low + f64::from(n) * rise;
            let niche = (of.bearing > 0.0).then(|| Niche {
                at: of.line.strip([of.long, of.long + of.bearing], of.wide),
                size: [of.wide[1] - of.wide[0], of.bearing, STAIR_WAIST_MM as f64].map(whole),
                foot: top - STAIR_WAIST_MM as f64,
                out: of.line.way,
            });
            out.push(Landing {
                at: of.line.strip([run(n), of.long], of.wide),
                top,
                niche,
            });
        }
        _ => {}
    }
    out
}

/// How far a point is from a line.
fn apart(p: P2, [a, b]: [P2; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let long = d[0] * d[0] + d[1] * d[1];
    let t = if long > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    crate::paper::far(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

/// An outline with its holes, cut into upright strips of four corners. They are a little larger than
/// what they cover, for what stands behind the line between two of them is hidden too.
pub(super) fn strips(of: &Shape) -> Vec<[P2; 4]> {
    const OVER_MM: f64 = 0.6;
    let mut at: Vec<i64> = of.rings().flat_map(Poly::points).map(|q| q.x).collect();
    at.sort_unstable();
    at.dedup();
    let mut out = Vec::new();
    for w in at.windows(2) {
        let (x0, x1) = (w[0] as f64, w[1] as f64);
        // The sides over this strip, by their heights at its two edges.
        let mut over: Vec<P2> = Vec::new();
        for (a, b) in of.rings().flat_map(Poly::sides) {
            let (a, b) = if a.x < b.x { (a, b) } else { (b, a) };
            if a.x <= w[0] && w[1] <= b.x && a.x < b.x {
                let z = |x: f64| {
                    a.y as f64 + (b.y - a.y) as f64 * (x - a.x as f64) / (b.x - a.x) as f64
                };
                over.push([z(x0), z(x1)]);
            }
        }
        over.sort_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])));
        for [low, high] in over.as_chunks::<2>().0 {
            let (a, b) = (x0 - OVER_MM, x1 + OVER_MM);
            let (under, up) = (low.map(|z| z - OVER_MM), high.map(|z| z + OVER_MM));
            out.push([[a, under[0]], [b, under[1]], [b, up[1]], [a, up[0]]]);
        }
    }
    out
}

/// The faces of one plane as bodies: one that hides what is behind it, and the outlines, each of the
/// element it is the edge of. `cover`: what touches them there.
fn plane(
    blocks: &[Block],
    faces: &[(usize, Shape)],
    cover: &[Shape],
    on: &dyn Fn(P2) -> P3,
    out: &mut Vec<Body>,
) {
    let all: Vec<Shape> = faces.iter().map(|f| f.1.clone()).collect();
    let Ok(left) = joined(&all, cover) else {
        return;
    };
    let mut hides: Vec<Vec<P3>> = Vec::new();
    let mut edges: BTreeMap<usize, Vec<[P3; 2]>> = BTreeMap::new();
    for s in &left.shapes {
        hides.extend(strips(s).into_iter().map(|q| q.map(on).to_vec()));
        for (a, b) in s.rings().flat_map(Poly::sides) {
            let [a, b] = [a, b].map(|q| [q.x as f64, q.y as f64]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let far = |f: &(usize, Shape)| {
                let sides = f.1.rings().flat_map(Poly::sides);
                let one = |(p, q): (Pt, Pt)| apart(mid, [p, q].map(|v| [v.x as f64, v.y as f64]));
                sides.map(one).fold(f64::MAX, f64::min)
            };
            let whose = faces.iter().min_by(|f, g| far(f).total_cmp(&far(g)));
            edges
                .entry(whose.map_or(0, |f| f.0))
                .or_default()
                .push([on(a), on(b)]);
        }
    }
    if hides.is_empty() {
        return;
    }
    let body = |i: usize, solid: Solid| {
        let b = &blocks[i];
        Body {
            kind: b.kind,
            id: b.id.clone(),
            solid,
        }
    };
    out.push(body(
        faces[0].0,
        Solid {
            faces: hides,
            edges: Vec::new(),
        },
    ));
    let lines = |(i, edges)| {
        body(
            i,
            Solid {
                faces: Vec::new(),
                edges,
            },
        )
    };
    out.extend(edges.into_iter().map(lines));
}

/// Things so near to each other, millimetres, are in one plane.
const ONE_MM: f64 = 1.0;
/// So far before a plane one asks what touches it.
const BEFORE_MM: f64 = 0.6;

/// The faces that are left, plane by plane, the nearest or the highest first.
fn by_planes(
    blocks: &[Block],
    of: &dyn Fn(&Form) -> Vec<(f64, Shape)>,
    cover: &dyn Fn(f64) -> Vec<Shape>,
    on: &dyn Fn(P2, f64) -> P3,
    out: &mut Vec<Body>,
) {
    let mut all: Vec<(f64, usize, Shape)> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        all.extend(of(&b.form).into_iter().map(|(at, s)| (at, i, s)));
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut rest = &all[..];
    while let Some(first) = rest.first() {
        let at = first.0;
        let n = rest.iter().take_while(|f| at - f.0 < ONE_MM).count();
        let own: Vec<(usize, Shape)> = rest[..n].iter().map(|f| (f.1, f.2.clone())).collect();
        plane(blocks, &own, &cover(at + BEFORE_MM), &|q| on(q, at), out);
        rest = &rest[n..];
    }
}

/// The ground as an upright plane shows it, up to its height; none where it is taken away.
fn earth(z: f64) -> Option<Shape> {
    const FAR: f64 = 1e6;
    (z > -FAR).then(|| rect([-FAR, FAR], [z - FAR, z]))
}

/// The upright faces of the bodies that look one way, over the ground and no nearer than `cut`.
pub(super) fn faces(blocks: &[Block], from: &Look, ground: f64, cut: f64, out: &mut Vec<Body>) {
    let of = |f: &Form| {
        let mut own = f.faces(from);
        own.retain(|(near, _)| *near < cut - ONE_MM);
        own
    };
    let cover = |near: f64| {
        let mut all: Vec<Shape> = blocks.iter().flat_map(|b| b.form.at(from, near)).collect();
        all.extend(earth(ground));
        all
    };
    by_planes(
        blocks,
        &of,
        &cover,
        &|q, near| from.at(q[0], q[1], near),
        out,
    );
}

/// The faces of the bodies that look up, over the ground.
pub(super) fn tops(blocks: &[Block], ground: f64, out: &mut Vec<Body>) {
    let of = |f: &Form| {
        let mut own = f.tops();
        own.retain(|(z, _)| *z > ground + ONE_MM);
        own
    };
    let cover = |z: f64| blocks.iter().flat_map(|b| b.form.level(z)).collect();
    by_planes(blocks, &of, &cover, &|q, z| [q[0], q[1], z], out);
}
