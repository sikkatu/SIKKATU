// SPDX-License-Identifier: AGPL-3.0-or-later
//! The concrete of a house, every cubic millimetre of it once (PR 5.5).
//!
//! The parts of the frame overlap in the model: a column goes on through the floors, a beam goes
//! from the middle of one column to that of the next, a slab lies over both. Here the plan is cut
//! along every edge there is, and along every line where the underside of a flight passes a
//! height that something else begins or ends at. Within a cell of it nothing begins and nothing
//! ends, so its heights are given out one by one, each to the part that comes first
//! (`overlap_priority` of `data/quantity_rules.json`). A height is level or, of a flight, rises
//! evenly across the cell: what it is in the middle of the cell gives the volume to the last
//! digit.
//!
//! The same cells tell what has to be shuttered: a face of the concrete with nothing beyond it at
//! the hour it is poured. What was poured before holds it by itself, what comes later does not
//! hold it yet, and of the foundation and of the floor on the ground the ground holds the
//! underside. So a house is parted into what is poured in one go ([`Pour`]): the columns of a
//! storey up to the underside of the lowest beam that comes to them, then the beams and the slabs
//! over them with the joints, the stair that leads there and the parapets of the terraces on them.

use std::collections::BTreeMap;

use serde::Serialize;
use sikkatu_geom::ortho::{is_orthogonal, Raster, Rect};
use sikkatu_geom::{Poly, Pt};
use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::extent::wall_left;
use sikkatu_model::facade::{flank_rect, type_of};
use sikkatu_model::terrace::parapet_of;
use sikkatu_model::units::poly;
use sikkatu_model::{
    landing, BeamKind, FootingKind, GrdId, MatId, Material, Node, Project, SecId, SlabKind, Stair,
    StairHand, StairKind, StairStart, Wall, WallType,
};

use super::rules::rules;

/// What a part of a house is for its concrete.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    /// Made elsewhere: its head is in the cap.
    Pile,
    /// What stands on a grade beam where the floor on the ground would be.
    Wall,
    Column,
    Cap,
    Raft,
    GradeBeam,
    Beam,
    Slab,
    /// Of a terrace on the roof of the storey below, of one piece with the slab.
    Parapet,
    /// Its flights, landings and posts.
    Stair,
    /// The floor on the ground.
    Ground,
}

impl Sort {
    /// Whether it is poured on the site.
    pub fn poured(self) -> bool {
        !matches!(self, Sort::Pile | Sort::Wall)
    }

    /// Whether it lies on the ground.
    fn on_ground(self) -> bool {
        matches!(
            self,
            Sort::Cap | Sort::Raft | Sort::GradeBeam | Sort::Ground
        )
    }
}

/// What is poured in one go, in the order it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pour {
    /// There before: a pile.
    Before,
    /// The caps, or the raft.
    Foundation,
    /// The grade beams with the feet of the columns between them.
    GradeBeams,
    /// The floor on the ground.
    Ground,
    /// The floor of a storey, or the roof over the last one, and what stands in a storey: by the
    /// number of that, from none.
    Storey(usize, Lift),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lift {
    Deck,
    Columns,
}

/// A part of the concrete that is poured in one go, and what there is of it.
#[derive(Clone, Debug)]
pub struct Body {
    /// The element of the model; of the floor on the ground its storey.
    pub part: String,
    pub sort: Sort,
    pub pour: Pour,
    pub material: Option<MatId>,
    pub mm3: f64,
    /// What has to be shuttered under it and beside it, mm2.
    pub under_mm2: f64,
    pub beside_mm2: f64,
    /// What of it lies on the ground.
    pub ground_mm2: f64,
}

/// A height over the plan: level or rising evenly.
#[derive(Clone, Copy, Debug)]
struct Plane {
    z: f64,
    rise: [f64; 2],
}

impl Plane {
    fn level(z: f64) -> Plane {
        Plane { z, rise: [0.0; 2] }
    }

    fn at(&self, x: f64, y: f64) -> f64 {
        self.z + self.rise[0] * x + self.rise[1] * y
    }

    /// How much more of it there is than of its plan.
    fn long(&self) -> f64 {
        let [x, y] = self.rise;
        (1.0 + x * x + y * y).sqrt()
    }
}

/// A piece of a body over a rectangle of the plan.
struct Piece {
    body: usize,
    x: [f64; 2],
    y: [f64; 2],
    low: Plane,
    high: f64,
}

/// What of a cell belongs to one body.
#[derive(Clone, Copy, Debug)]
struct Layer {
    body: usize,
    low: Plane,
    high: Plane,
}

/// The concrete of a house.
pub struct Cast {
    pub bodies: Vec<Body>,
    /// The lines the plan is cut along.
    x: Vec<f64>,
    y: Vec<f64>,
    /// By cells, the lowest first.
    layers: Vec<Vec<Layer>>,
}

/// Lines and heights nearer to each other than this are one, mm.
const SAME: f64 = 1e-5;
/// A side of a contour that goes askew is cut into steps so long, mm.
const STEP: i64 = 20;

struct Reader<'p> {
    p: &'p Project,
    /// The storeys from the lowest.
    levels: Vec<&'p sikkatu_model::Level>,
    bodies: Vec<Body>,
    pieces: Vec<Piece>,
}

impl Cast {
    /// The concrete of `p`; the floor on the ground is `ground` thick.
    pub fn new(p: &Project, ground: f64) -> Cast {
        let mut levels: Vec<_> = p.levels.iter().collect();
        levels.sort_by_key(|l| l.elevation_mm.0);
        let mut r = Reader {
            p,
            levels,
            bodies: Vec::new(),
            pieces: Vec::new(),
        };
        r.foundation();
        r.floors();
        r.columns();
        r.parapets();
        r.stairs();
        r.ground(ground);
        let [x, y] = lines(&r.pieces);
        let mut c = Cast {
            bodies: r.bodies,
            layers: Vec::new(),
            x,
            y,
        };
        c.layers = c.given(&r.pieces);
        c.measure();
        c
    }

    fn size(&self) -> (usize, usize) {
        (
            self.x.len().saturating_sub(1),
            self.y.len().saturating_sub(1),
        )
    }

    /// The layers of every cell.
    fn given(&self, pieces: &[Piece]) -> Vec<Vec<Layer>> {
        let (nx, ny) = self.size();
        let mut over: Vec<Vec<u32>> = vec![Vec::new(); nx * ny];
        for (k, q) in pieces.iter().enumerate() {
            let at = |v: &[f64], z: f64| v.partition_point(|l| *l < z - SAME);
            for j in at(&self.y, q.y[0])..at(&self.y, q.y[1]) {
                for i in at(&self.x, q.x[0])..at(&self.x, q.x[1]) {
                    over[j * nx + i].push(k as u32);
                }
            }
        }
        let rank = |b: usize| {
            let first = rules().overlap_priority.iter();
            let at = first.clone().position(|s| *s == self.bodies[b].sort);
            at.unwrap_or(rules().overlap_priority.len())
        };
        let ranks: Vec<usize> = (0..self.bodies.len()).map(rank).collect();
        let one = |(k, of): (usize, &Vec<u32>)| {
            let of: Vec<&Piece> = of.iter().map(|q| &pieces[*q as usize]).collect();
            let [x, y] = self.middle(k % nx, k / nx);
            share(&of, &ranks, [x, y])
        };
        over.iter().enumerate().map(one).collect()
    }

    fn middle(&self, i: usize, j: usize) -> [f64; 2] {
        [
            (self.x[i] + self.x[i + 1]) / 2.0,
            (self.y[j] + self.y[j + 1]) / 2.0,
        ]
    }

    /// Volumes and faces, from cell to cell.
    fn measure(&mut self) {
        let (nx, ny) = self.size();
        for j in 0..ny {
            for i in 0..nx {
                let [x, y] = self.middle(i, j);
                let (wide, deep) = (self.x[i + 1] - self.x[i], self.y[j + 1] - self.y[j]);
                let here = std::mem::take(&mut self.layers[j * nx + i]);
                for (k, l) in here.iter().enumerate() {
                    let area = wide * deep;
                    self.bodies[l.body].mm3 += area * (l.high.at(x, y) - l.low.at(x, y));
                    let under = k.checked_sub(1).map(|k| here[k]);
                    let under = under.filter(|u| u.high.at(x, y) > l.low.at(x, y) - SAME);
                    if self.bare(l.body, under.map(|u| u.body)) {
                        let area = area * l.low.long();
                        let b = &mut self.bodies[l.body];
                        match b.sort.on_ground() {
                            true => b.ground_mm2 += area,
                            false => b.under_mm2 += area,
                        }
                    }
                }
                self.layers[j * nx + i] = here;
                // The faces between this cell and the next ones.
                if i + 1 < nx {
                    let at = [self.x[i + 1], y];
                    self.faces([j * nx + i, j * nx + i + 1], at, deep);
                }
                if j + 1 < ny {
                    let at = [x, self.y[j + 1]];
                    self.faces([j * nx + i, (j + 1) * nx + i], at, wide);
                }
            }
        }
    }

    /// Whether a face of a body has to be shuttered with `other` beyond it.
    fn bare(&self, body: usize, other: Option<usize>) -> bool {
        let own = &self.bodies[body];
        own.sort.poured()
            && other.is_none_or(|o| {
                let o = &self.bodies[o];
                match o.sort {
                    // It is built when the frame stands.
                    Sort::Wall => own.sort != Sort::Ground,
                    _ => o.pour > own.pour,
                }
            })
    }

    /// The upright faces between two cells `long` wide, whose middle is over `at`.
    fn faces(&mut self, cells: [usize; 2], [x, y]: [f64; 2], long: f64) {
        let of = |k: usize| -> Vec<(f64, f64, usize)> {
            let layers = self.layers[k].iter();
            layers
                .map(|l| (l.low.at(x, y), l.high.at(x, y), l.body))
                .collect()
        };
        let [a, b] = cells.map(of);
        if a == b {
            return;
        }
        let mut cuts: Vec<f64> = a.iter().chain(&b).flat_map(|l| [l.0, l.1]).collect();
        cuts.sort_by(f64::total_cmp);
        let mut found: Vec<(usize, f64)> = Vec::new();
        for w in cuts.windows(2).filter(|w| w[1] - w[0] > SAME) {
            let z = (w[0] + w[1]) / 2.0;
            let there = |v: &[(f64, f64, usize)]| {
                let one = v.iter().find(|l| l.0 < z && z < l.1);
                one.map(|l| l.2)
            };
            let (p, q) = (there(&a), there(&b));
            for (own, other) in [(p, q), (q, p)] {
                if let Some(own) = own.filter(|own| self.bare(*own, other)) {
                    found.push((own, (w[1] - w[0]) * long));
                }
            }
        }
        for (body, area) in found {
            self.bodies[body].beside_mm2 += area;
        }
    }

    /// When the concrete round a place of the part `part` is poured.
    pub fn pour_at(&self, part: &str, at: [f64; 3]) -> Option<Pour> {
        let (nx, ny) = self.size();
        let find = |v: &[f64], z: f64| v.partition_point(|l| *l <= z).checked_sub(1);
        let cell = find(&self.x, at[0]).zip(find(&self.y, at[1]));
        let cell = cell.filter(|(i, j)| *i < nx && *j < ny);
        let layers = cell.map_or(&[][..], |(i, j)| &self.layers[j * nx + i]);
        let here = layers.iter().find(|l| {
            let (low, high) = (l.low.at(at[0], at[1]), l.high.at(at[0], at[1]));
            low <= at[2] && at[2] <= high && self.bodies[l.body].sort.poured()
        });
        let own = || {
            let own = self.bodies.iter().filter(|b| b.part == part);
            own.map(|b| b.pour).min()
        };
        here.map(|l| self.bodies[l.body].pour).or_else(own)
    }

    /// How much of the concrete of some sorts there is under a height, mm3.
    pub fn mm3_under(&self, z: f64, of: impl Fn(Sort) -> bool) -> f64 {
        let (nx, ny) = self.size();
        let mut out = 0.0;
        for (k, layers) in self.layers.iter().enumerate().take(nx * ny) {
            let (i, j) = (k % nx, k / nx);
            let [x, y] = self.middle(i, j);
            let area = (self.x[i + 1] - self.x[i]) * (self.y[j + 1] - self.y[j]);
            for l in layers.iter().filter(|l| of(self.bodies[l.body].sort)) {
                out += area * (l.high.at(x, y).min(z) - l.low.at(x, y)).max(0.0);
            }
        }
        out
    }

    /// All of the concrete, mm3.
    pub fn mm3(&self) -> f64 {
        let poured = self.bodies.iter().filter(|b| b.sort.poured());
        poured.map(|b| b.mm3).sum()
    }
}

/// The lines along which the plan is cut across X and across Y.
fn lines(pieces: &[Piece]) -> [Vec<f64>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for q in pieces {
        out[0].extend(q.x);
        out[1].extend(q.y);
    }
    // Where the underside of a flight passes the height of something beside it.
    for q in pieces.iter().filter(|q| q.low.rise != [0.0; 2]) {
        let k = usize::from(q.low.rise[0] == 0.0);
        let (along, across) = if k == 0 { (q.x, q.y) } else { (q.y, q.x) };
        let near = |o: &&Piece| {
            let (u, v) = if k == 0 { (o.x, o.y) } else { (o.y, o.x) };
            let meets = |a: [f64; 2], b: [f64; 2]| a[0] <= b[1] + SAME && b[0] <= a[1] + SAME;
            meets(u, along) && meets(v, across)
        };
        for o in pieces.iter().filter(near) {
            for (z, rise) in [(o.high, 0.0), (o.low.z, o.low.rise[k])] {
                let turn = q.low.rise[k] - rise;
                if turn != 0.0 {
                    let at = (z - q.low.z) / turn;
                    if along[0] + SAME < at && at < along[1] - SAME {
                        out[k].push(at);
                    }
                }
            }
        }
    }
    out.map(|mut v| {
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| *a - *b < SAME);
        // An empty cell all round.
        if let (Some(a), Some(b)) = (v.first().copied(), v.last().copied()) {
            v.insert(0, a - 1.0);
            v.push(b + 1.0);
        }
        v
    })
}

/// The heights of a cell with the middle `at`, each given to the piece that comes first.
fn share(of: &[&Piece], ranks: &[usize], [x, y]: [f64; 2]) -> Vec<Layer> {
    let mut cuts: Vec<Plane> = of
        .iter()
        .flat_map(|q| [q.low, Plane::level(q.high)])
        .collect();
    cuts.sort_by(|a, b| a.at(x, y).total_cmp(&b.at(x, y)));
    let mut out: Vec<Layer> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0].at(x, y), w[1].at(x, y));
        if b - a < SAME {
            continue;
        }
        let z = (a + b) / 2.0;
        let there = of.iter().filter(|q| q.low.at(x, y) < z && z < q.high);
        let Some(q) = there.min_by_key(|q| (ranks[q.body], q.body)) else {
            continue;
        };
        match out.last_mut() {
            Some(l) if l.body == q.body && a - l.high.at(x, y) < SAME => l.high = w[1],
            _ => out.push(Layer {
                body: q.body,
                low: w[0],
                high: w[1],
            }),
        }
    }
    out
}

/// A contour in rectangles; one with sides askew in steps along these, as large as it is.
pub fn parts(outer: &Poly, holes: &[Poly]) -> Vec<Rect> {
    let straight = |p: &Poly| -> Poly {
        if is_orthogonal(p) {
            return p.clone();
        }
        let mut out: Vec<Pt> = Vec::new();
        for (a, b) in p.sides() {
            out.push(a);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            if dx == 0 || dy == 0 {
                continue;
            }
            // Half of a step along, then one up, and so on: as much is added as is taken off.
            let n = (dx.abs().min(dy.abs()) / STEP).max(1);
            let at = |d: i64, i: i64| d * i / (2 * n);
            for i in 0..n {
                let x = a.x + at(dx, 2 * i + 1);
                out.push(Pt::new(x, a.y + at(dy, 2 * i)));
                out.push(Pt::new(x, a.y + at(dy, 2 * i + 2)));
            }
        }
        out.dedup();
        Poly::new(out)
    };
    let outer = straight(outer);
    let holes: Vec<Poly> = holes.iter().map(straight).collect();
    let all: Vec<&Poly> = std::iter::once(&outer).chain(&holes).collect();
    let raster = Raster::new(&all, &[]);
    let open: Vec<_> = holes.iter().map(|h| raster.mask(h)).collect();
    let inside = raster.mask(&outer);
    let taken = |k: &usize| inside[*k] && !open.iter().any(|h| h[*k]);
    (0..inside.len())
        .filter(taken)
        .map(|k| raster.cell(k))
        .collect()
}

/// A member of the frame that comes to a column: where it is on the plan, its heights and when
/// it is poured.
struct Member {
    rect: Rect,
    z: [i64; 2],
    pour: Pour,
}

impl<'p> Reader<'p> {
    fn axis(&self, id: &GrdId) -> Option<i64> {
        let g = self.p.grid.iter().find(|g| &g.id == id)?;
        Some(g.pos_mm.0)
    }

    fn node(&self, n: &Node) -> Option<[i64; 2]> {
        Some([self.axis(&n.x)?, self.axis(&n.y)?])
    }

    fn section(&self, id: &SecId) -> Option<[i64; 2]> {
        let s = self.p.lib.sections.iter().find(|s| &s.id == id)?;
        Some([s.b_mm.0, s.h_mm.0])
    }

    /// The number of a storey, from the lowest.
    fn storey(&self, id: &sikkatu_model::LvlId) -> Option<usize> {
        self.levels.iter().position(|l| &l.id == id)
    }

    fn body(&mut self, part: &str, sort: Sort, pour: Pour, material: Option<&MatId>) -> usize {
        self.bodies.push(Body {
            part: part.to_string(),
            sort,
            pour,
            material: material.cloned(),
            mm3: 0.0,
            under_mm2: 0.0,
            beside_mm2: 0.0,
            ground_mm2: 0.0,
        });
        self.bodies.len() - 1
    }

    fn upright(&mut self, body: usize, r: &Rect, z: [f64; 2]) {
        if r.is_proper() && z[1] > z[0] {
            self.pieces.push(Piece {
                body,
                x: [r.x0 as f64, r.x1 as f64],
                y: [r.y0 as f64, r.y1 as f64],
                low: Plane::level(z[0]),
                high: z[1],
            });
        }
    }

    /// A beam between two nodes: its rectangle, whether it goes along X, and how deep it is.
    fn beam(&self, a: &Node, b: &Node, section: &SecId) -> Option<(Rect, bool, i64)> {
        let ([ax, ay], [bx, by]) = (self.node(a)?, self.node(b)?);
        let [wide, deep] = self.section(section)?;
        let along_x = ay == by;
        if along_x == (ax == bx) {
            return None;
        }
        let half = wide / 2;
        let r = match along_x {
            true => Rect::new(ax.min(bx), ay - half, ax.max(bx), ay - half + wide),
            false => Rect::new(ax - half, ay.min(by), ax - half + wide, ay.max(by)),
        };
        Some((r, along_x, deep))
    }

    /// The same beams as they meet. Of those that come to one node the deepest have the place, of
    /// those as deep the line that goes on through it, else the one along X: that goes on to the
    /// far face of the others where it ends, and these end at its near face.
    fn joined(all: &[(Rect, bool, i64)]) -> Vec<Rect> {
        let middle = |r: &Rect, along_x: bool| match along_x {
            true => (r.y0 + r.y1) / 2,
            false => (r.x0 + r.x1) / 2,
        };
        let ends = |r: &Rect, along_x: bool| match along_x {
            true => [r.x0, r.x1],
            false => [r.y0, r.y1],
        };
        // The two lines of beams at a node: how deep, whether it goes on, and half of its width.
        let line = |along_x: bool, [u, v]: [i64; 2]| {
            let here = all.iter().filter(|(q, way, _)| {
                let [a, b] = ends(q, *way);
                *way == along_x && middle(q, *way) == v && a <= u && u <= b
            });
            let mut out = (0, 0, 0);
            for (q, way, deep) in here {
                let [a, b] = ends(q, *way);
                let on = if a < u && u < b { 2 } else { 1 };
                let half = match way {
                    true => (q.y1 - q.y0) / 2,
                    false => (q.x1 - q.x0) / 2,
                };
                out = (out.0.max(*deep), out.1 + on, out.2.max(half));
            }
            out
        };
        let one = |(r, along_x, _): &(Rect, bool, i64)| {
            let v = middle(r, *along_x);
            let by = |u: i64| {
                let (own, across) = (line(*along_x, [u, v]), line(!along_x, [v, u]));
                let first = (own.0, own.1 > 1, *along_x) > (across.0, across.1 > 1, !along_x);
                match (first, own.1 > 1) {
                    _ if across.1 == 0 => 0,
                    (true, true) => 0,
                    (true, false) => across.2,
                    (false, _) => -across.2,
                }
            };
            let [a, b] = ends(r, *along_x);
            let (a, b) = (a - by(a), b + by(b));
            match along_x {
                true => Rect::new(a, r.y0, b, r.y1),
                false => Rect::new(r.x0, a, r.x1, b),
            }
        };
        all.iter().map(one).collect()
    }

    fn foundation(&mut self) {
        let p = self.p;
        let ledges = landing::ledges(p);
        let beams: Vec<_> = p
            .structure
            .footings
            .iter()
            .filter_map(|f| {
                let of = self.beam(f.a.as_ref()?, f.b.as_ref()?, f.section.as_ref()?)?;
                Some((f, of))
            })
            .collect();
        let rects = Self::joined(&beams.iter().map(|b| b.1).collect::<Vec<_>>());
        for ((f, _), r) in beams.iter().zip(rects) {
            let Some([_, h]) = f.section.as_ref().and_then(|s| self.section(s)) else {
                continue;
            };
            let id = f.id.as_str();
            let body = self.body(id, Sort::GradeBeam, Pour::GradeBeams, Some(&f.material));
            let top = f.top_z_mm.0 as f64;
            let own = ledges.iter().filter(|l| l.0 == f.id).map(|l| l.1);
            for r in std::iter::once(r).chain(flank_rect(p, f)).chain(own) {
                self.upright(body, &r, [top - h as f64, top]);
            }
        }
        for f in &p.structure.footings {
            let (Some(contour), Some(h)) = (&f.contour, f.thickness_mm) else {
                continue;
            };
            let sort = match f.kind {
                FootingKind::Raft => Sort::Raft,
                _ => Sort::Cap,
            };
            let body = self.body(f.id.as_str(), sort, Pour::Foundation, Some(&f.material));
            let top = f.top_z_mm.0 as f64;
            for r in parts(&poly(contour), &[]) {
                self.upright(body, &r, [top - h.0 as f64, top]);
            }
        }
        for q in &p.structure.piles {
            let Some([b, h]) = self.section(&q.section) else {
                continue;
            };
            let body = self.body(q.id.as_str(), Sort::Pile, Pour::Before, Some(&q.material));
            let (x, y) = (q.x_mm.0 - b / 2, q.y_mm.0 - h / 2);
            let head = q.head_z_mm.0 as f64;
            let r = Rect::new(x, y, x + b, y + h);
            self.upright(body, &r, [head - q.length_mm.0 as f64, head]);
        }
    }

    fn floors(&mut self) {
        let p = self.p;
        let of = |k: usize, roof: bool| Pour::Storey(k + usize::from(roof), Lift::Deck);
        let beams: Vec<_> = p
            .structure
            .beams
            .iter()
            .filter_map(|b| {
                let k = self.storey(&b.level)?;
                let pour = match b.kind {
                    BeamKind::Lintel => Pour::Storey(k, Lift::Columns),
                    _ => of(k, b.kind == BeamKind::Roof),
                };
                let rect = self.beam(&b.a, &b.b, &b.section)?;
                let [_, h] = self.section(&b.section)?;
                let top = b.top(self.levels[k]).0;
                Some((b, pour, rect, [top - h, top]))
            })
            .collect();
        // Those that are poured at once meet at the corners.
        for pour in beams
            .iter()
            .map(|b| b.1)
            .collect::<std::collections::BTreeSet<_>>()
        {
            let own: Vec<_> = beams.iter().filter(|b| b.1 == pour).collect();
            let rects = Self::joined(&own.iter().map(|b| b.2).collect::<Vec<_>>());
            for ((b, _, _, z), r) in own.into_iter().zip(rects) {
                let body = self.body(b.id.as_str(), Sort::Beam, pour, Some(&b.material));
                self.upright(body, &r, z.map(|v| v as f64));
            }
        }
        for s in &p.structure.slabs {
            let Some(k) = self.storey(&s.level) else {
                continue;
            };
            let top = s.top(self.levels[k]).0 as f64;
            let wells = p.arch.stairs.iter().filter(|t| s.holes.contains(&t.id));
            let wells: Vec<Poly> = wells.map(|t| well(t).poly()).collect();
            let pour = of(k, s.kind == SlabKind::Roof);
            let body = self.body(s.id.as_str(), Sort::Slab, pour, Some(&s.material));
            for r in parts(&poly(&s.contour), &wells) {
                self.upright(body, &r, [top - s.thickness_mm.0 as f64, top]);
            }
        }
    }

    /// The members the columns stand between, as they are drawn so far.
    fn members(&self) -> Vec<Member> {
        let of = |q: &Piece| {
            let b = &self.bodies[q.body];
            matches!(b.sort, Sort::GradeBeam | Sort::Beam | Sort::Slab).then(|| Member {
                rect: Rect::new(q.x[0] as i64, q.y[0] as i64, q.x[1] as i64, q.y[1] as i64),
                z: [q.low.z as i64, q.high as i64],
                pour: b.pour,
            })
        };
        self.pieces.iter().filter_map(of).collect()
    }

    fn columns(&mut self) {
        let p = self.p;
        let members = self.members();
        for c in &p.structure.columns {
            let (Some([x, y]), Some([b, h])) = (self.node(&c.node), self.section(&c.section))
            else {
                continue;
            };
            let [b, h] = match c.rotation_deg % 180 {
                0 => [b, h],
                _ => [h, b],
            };
            let r = Rect::new(x - b / 2, y - h / 2, x - b / 2 + b, y - h / 2 + h);
            let z = [c.bottom_z_mm.0, c.top_z_mm.0];
            for (pour, [low, high]) in self.lifts(&r, z, &members) {
                let body = self.body(c.id.as_str(), Sort::Column, pour, Some(&c.material));
                self.upright(body, &r, [low as f64, high as f64]);
            }
        }
    }

    /// The parts of a column by when they are poured: with every floor that comes to it from the
    /// underside of the lowest member there to the top of that floor, and between the floors by
    /// themselves.
    fn lifts(&self, r: &Rect, z: [i64; 2], members: &[Member]) -> Vec<(Pour, [i64; 2])> {
        let near = r.grow(1);
        let meets = |m: &&Member| m.rect.overlap(&near) > 0 && m.z[0] < z[1] && z[0] < m.z[1];
        let mut zones: BTreeMap<Pour, [i64; 2]> = BTreeMap::new();
        for m in members.iter().filter(meets) {
            let of = zones.entry(m.pour).or_insert(m.z);
            *of = [of[0].min(m.z[0]), of[1].max(m.z[1])];
        }
        // From storey `a` up to the floor `b`, parted at the floors that do not come to it. Over the
        // last floor there may be posts under a roof.
        let between =
            |out: &mut Vec<(Pour, [i64; 2])>, mut from: i64, to: i64, a: usize, b: usize| {
                for k in a..b.max(a + 1) {
                    let end = match self.levels.get(k + 1) {
                        Some(l) if k + 1 < b => l.elevation_mm.0.clamp(from, to),
                        _ => to,
                    };
                    if end > from {
                        let pour = match b {
                            // Under the lowest floor.
                            0 => Pour::GradeBeams,
                            _ => Pour::Storey(k, Lift::Columns),
                        };
                        out.push((pour, [from, end]));
                        from = end;
                    }
                }
            };
        let mut out = Vec::new();
        let (mut at, mut storey) = (z[0], 0);
        for (pour, [low, high]) in zones {
            let (low, high) = (low.max(at), high.min(z[1]));
            if high <= at {
                continue;
            }
            match pour {
                Pour::Storey(k, Lift::Deck) => {
                    between(&mut out, at, low, storey, k);
                    out.push((pour, [low, high]));
                    storey = k;
                }
                // The feet of the columns are poured with the grade beams between them.
                Pour::GradeBeams => out.push((pour, [at, high])),
                _ => continue,
            }
            at = high;
        }
        if at < z[1] {
            between(&mut out, at, z[1], storey, self.levels.len());
        }
        out
    }

    /// The parapets of the terraces that have their slabs, from these up.
    fn parapets(&mut self) {
        let p = self.p;
        for w in &p.arch.walls {
            let slab = p.structure.slabs.iter().any(|s| s.level == w.level);
            let own = type_of(p, w).filter(|_| slab && parapet_of(p, w).is_some());
            let (Some(ty), Some(k)) = (own, self.storey(&w.level)) else {
                continue;
            };
            let pour = Pour::Storey(k, Lift::Deck);
            let body = self.body(w.id.as_str(), Sort::Parapet, pour, Some(&ty.material));
            let floor = self.levels[k].elevation_mm.0;
            for q in wall_left(p, w) {
                if let Some(r) = seen(w, ty, &q) {
                    let z = [q.base_mm, q.height_mm.min(q.height_to_mm)];
                    self.upright(body, &r, z.map(|v| (floor + v) as f64));
                }
            }
        }
    }

    fn stairs(&mut self) {
        let p = self.p;
        for s in &p.arch.stairs {
            let (Some(from), Some(to)) = (self.storey(&s.from), self.storey(&s.to)) else {
                continue;
            };
            let of = landing::concrete(p, s).map(|m| &m.id);
            let pour = Pour::Storey(to, Lift::Deck);
            let body = self.body(s.id.as_str(), Sort::Stair, pour, of);
            Steps {
                body,
                s,
                z: [from, to].map(|k| self.levels[k].elevation_mm.0 as f64),
                foot: self.foot(s, from),
                above: self.above(to),
            }
            .put(p, &mut self.pieces);
            for q in landing::posts(p, s).into_iter().flatten() {
                self.upright(body, &q.rect, q.z);
            }
        }
    }

    /// How far the concrete of a stair goes down under the floor it begins on: to what that lies
    /// on, or as deep as a flight is thick where there is nothing under it.
    fn foot(&self, s: &Stair, from: usize) -> f64 {
        let level = self.levels[from];
        let r = well(s);
        let (x, y) = ((r.x0 + r.x1) / 2, (r.y0 + r.y1) / 2);
        // Under the middle of its first riser.
        let at = match s.start_or_default() {
            StairStart::XMin => Pt::new(r.x0 + 1, y),
            StairStart::XMax => Pt::new(r.x1 - 1, y),
            StairStart::YMin => Pt::new(x, r.y0 + 1),
            StairStart::YMax => Pt::new(x, r.y1 - 1),
        };
        let waist = STAIR_WAIST_MM as f64;
        let st = &self.p.structure;
        let on = st.slabs.iter().any(|q| {
            let open = self
                .p
                .arch
                .stairs
                .iter()
                .filter(|t| q.holes.contains(&t.id));
            let mut open = open.map(|t| well(t).poly());
            q.level == level.id
                && q.top(level) == level.elevation_mm
                && poly(&q.contour).contains(at)
                && !open.any(|h| h.contains(at))
        });
        let raft = st.footings.iter().find(|f| f.kind == FootingKind::Raft);
        match (on, raft) {
            (true, _) => 0.0,
            (_, Some(f)) if from == 0 => {
                ((level.elevation_mm.0 - f.top_z_mm.0) as f64).clamp(0.0, waist)
            }
            _ if from == 0 => 0.0,
            _ => waist,
        }
    }

    /// How thick the floor `k` is where a stair comes to it.
    fn above(&self, k: usize) -> f64 {
        let to = self.levels[k];
        let slabs = self.p.structure.slabs.iter().filter(|q| {
            let level = self.storey(&q.level).map(|k| self.levels[k]);
            level.is_some_and(|l| q.top(l) == to.elevation_mm)
        });
        let waist = STAIR_WAIST_MM as f64;
        slabs.map(|q| q.thickness_mm.0 as f64).fold(waist, f64::min)
    }

    /// The floor on the ground: the rooms of the lowest storey, but for the walls that stand on
    /// the grade beams. There is none over a raft, nor where a slab of the frame is that floor.
    fn ground(&mut self, thick: f64) {
        let p = self.p;
        let Some(low) = self.levels.first().copied() else {
            return;
        };
        let deck = Pour::Storey(0, Lift::Deck);
        let raft = self
            .bodies
            .iter()
            .any(|b| b.sort == Sort::Raft || b.pour == deck);
        let rooms = p.arch.spaces.iter().filter(|s| s.level == low.id);
        let rooms: Vec<Rect> = rooms.flat_map(|s| parts(&poly(&s.contour), &[])).collect();
        if raft || rooms.is_empty() || p.structure.footings.is_empty() {
            return;
        }
        let of = ground_concrete(p).map(|m| &m.id);
        let top = low.elevation_mm.0 as f64;
        let body = self.body(low.id.as_str(), Sort::Ground, Pour::Ground, of);
        for r in rooms {
            self.upright(body, &r, [top - thick, top]);
        }
        for w in p.arch.walls.iter().filter(|w| w.level == low.id) {
            let feet = wall_feet(p, w);
            if !feet.is_empty() {
                let body = self.body(w.id.as_str(), Sort::Wall, Pour::Before, None);
                for (r, base) in feet {
                    self.upright(body, &r, [top + base, top]);
                }
            }
        }
    }
}

/// What the floor on the ground is poured of: of the concrete of the foundation.
pub fn ground_concrete(p: &Project) -> Option<&Material> {
    let id = &p.structure.footings.first()?.material;
    p.lib.materials.iter().find(|m| &m.id == id)
}

/// Where the opening of a stair is.
fn well(s: &Stair) -> Rect {
    let (a, b) = (&s.rect.min, &s.rect.max);
    Rect::new(a.0 .0, a.1 .0, b.0 .0, b.1 .0)
}

/// How high a parapet of a terrace is, from its slab up; none for a wall that is no parapet.
pub fn parapet_mm(p: &Project, w: &Wall) -> Option<i64> {
    parapet_of(p, w)?;
    let left = wall_left(p, w);
    let low = left.iter().map(|q| q.base_mm).min()?;
    let high = left.iter().map(|q| q.height_mm).max()?;
    Some(high - low)
}

/// Where a piece of a wall is, seen from above.
fn seen(w: &Wall, ty: &WallType, q: &sikkatu_model::extent::Piece) -> Option<Rect> {
    let ([ax, ay], [bx, by]) = ([w.a.0 .0, w.a.1 .0], [w.b.0 .0, w.b.1 .0]);
    let along_x = ay == by;
    if along_x == (ax == bx) {
        return None;
    }
    let [inside, outside] = ty.faces().map(|v| v.round() as i64);
    let up = if along_x { ax < bx } else { ay < by };
    // The rooms are on the left of the way from `a` to `b`.
    let (low, high) = match up == along_x {
        true => (outside, inside),
        false => (inside, outside),
    };
    let [from, to] = [q.from_mm, q.to_mm].map(|v| v.round() as i64);
    let along = |a: i64| match up {
        true => [a + from, a + to],
        false => [a - to, a - from],
    };
    Some(if along_x {
        let [x0, x1] = along(ax);
        Rect::new(x0, ay - low, x1, ay + high)
    } else {
        let [y0, y1] = along(ay);
        Rect::new(ax - low, y0, ax + high, y1)
    })
}

/// Where a wall goes on under the floor it stands in, and how deep.
fn wall_feet(p: &Project, w: &Wall) -> Vec<(Rect, f64)> {
    let Some(ty) = type_of(p, w) else {
        return Vec::new();
    };
    let down = wall_left(p, w).into_iter().filter(|q| q.base_mm < 0);
    down.filter_map(|q| Some((seen(w, ty, &q)?, q.base_mm as f64)))
        .collect()
}

/// A stair with its landings: the flights go on under what they lead to until their underside
/// meets the underside of that, and what is left of the floor beside the opening is there.
struct Steps<'s> {
    body: usize,
    s: &'s Stair,
    /// The heights of the two floors.
    z: [f64; 2],
    foot: f64,
    above: f64,
}

/// A way along a flight: where it begins, which way it goes, which way is left of it.
#[derive(Clone, Copy)]
struct Way {
    from: [f64; 2],
    run: [f64; 2],
    left: [f64; 2],
}

impl Way {
    /// The rectangle between two places along and two to the left.
    fn rect(&self, u: [f64; 2], v: [f64; 2]) -> [[f64; 2]; 2] {
        [0, 1].map(|k| {
            let at = |u: f64, v: f64| self.from[k] + self.run[k] * u + self.left[k] * v;
            let (a, b) = (at(u[0], v[0]), at(u[1], v[1]));
            [a.min(b), a.max(b)]
        })
    }

    /// The same way back, from `u` along.
    fn back(&self, u: f64) -> Way {
        Way {
            from: [0, 1].map(|k| self.from[k] + self.run[k] * u),
            run: self.run.map(|v| -v),
            left: self.left,
        }
    }
}

impl Steps<'_> {
    fn put(&self, p: &Project, out: &mut Vec<Piece>) {
        let s = self.s;
        let waist = STAIR_WAIST_MM as f64;
        let [low, high] = self.z;
        let count = flights(s.kind, s.risers, (high - low) as i64);
        let (tread, wide) = (s.tread_mm.0 as f64, s.width_mm.0 as f64);
        let rise = (high - low) / f64::from(s.risers.max(1));
        let r = well(s);
        let [x0, y0, x1, y1] = [r.x0, r.y0, r.x1, r.y1].map(|v| v as f64);
        let (from, run, left, long, side) = match s.start_or_default() {
            StairStart::XMin => ([x0, y0], [1.0, 0.0], [0.0, 1.0], x1 - x0, y1 - y0),
            StairStart::XMax => ([x1, y1], [-1.0, 0.0], [0.0, -1.0], x1 - x0, y1 - y0),
            StairStart::YMin => ([x1, y0], [0.0, 1.0], [-1.0, 0.0], y1 - y0, x1 - x0),
            StairStart::YMax => ([x0, y1], [0.0, -1.0], [1.0, 0.0], y1 - y0, x1 - x0),
        };
        let way = Way { from, run, left };
        let right = s.hand_or_default() == StairHand::Right;
        let first = if right {
            [0.0, wide]
        } else {
            [side - wide, side]
        };
        let mut flat = |u: [f64; 2], v: [f64; 2], z: [f64; 2]| {
            let [x, y] = way.rect(u, v);
            if u[1] - u[0] > 0.5 {
                out.push(Piece {
                    body: self.body,
                    x,
                    y,
                    low: Plane::level(z[0]),
                    high: z[1],
                });
            }
        };
        let mut rising: Vec<Flight> = Vec::new();
        match (s.kind, &count[..]) {
            (StairKind::Straight, all) => {
                let (mut u, mut z) = (0.0, low);
                for (k, n) in all.iter().enumerate() {
                    if k > 0 {
                        flat([u, u + wide], first, [z - waist, z]);
                        u += wide;
                    }
                    let ends = [
                        if k == 0 { self.foot } else { waist },
                        if k + 1 == all.len() {
                            self.above
                        } else {
                            waist
                        },
                    ];
                    rising.push((way, u, first, z, *n, ends));
                    u += f64::from(n.saturating_sub(1)) * tread;
                    z += f64::from(*n) * rise;
                }
                flat([u, long], first, [high - self.above, high]);
            }
            (StairKind::UShape, &[n, m]) => {
                let second = if right {
                    [side - wide, side]
                } else {
                    [0.0, wide]
                };
                let run = f64::from(n.saturating_sub(1)) * tread;
                let z = low + f64::from(n) * rise;
                rising.push((way, 0.0, first, low, n, [self.foot, waist]));
                let far = landing::edge(p, s).map_or(0, |e| e.bearing_mm());
                flat([run, long + far as f64], [0.0, side], [z - waist, z]);
                rising.push((way.back(run), 0.0, second, z, m, [waist, self.above]));
                let end = run - f64::from(m.saturating_sub(1)) * tread;
                flat([0.0, end], second, [high - self.above, high]);
            }
            _ => {}
        }
        for f in rising {
            self.flight(f, [rise, tread], out);
        }
    }

    /// The steps of a flight over its even underside.
    fn flight(&self, f: Flight, [rise, tread]: [f64; 2], out: &mut Vec<Piece>) {
        let (way, from, v, z, n, [foot, head]) = f;
        let waist = STAIR_WAIST_MM as f64;
        let slope = rise / tread;
        // Where its underside leaves the floor it begins on.
        let bend = (waist - foot) / slope;
        let mut one = |u: [f64; 2], top: f64| {
            for (a, b, level) in [(u[0], u[1].min(bend), true), (u[0].max(bend), u[1], false)] {
                if b - a < SAME {
                    continue;
                }
                let [x, y] = way.rect([from + a, from + b], v);
                let low = if level {
                    Plane::level(z - foot)
                } else {
                    let rise = way.run.map(|r| r * slope);
                    let at = z - waist - slope * from;
                    Plane {
                        z: at - rise[0] * way.from[0] - rise[1] * way.from[1],
                        rise,
                    }
                };
                out.push(Piece {
                    body: self.body,
                    x,
                    y,
                    low,
                    high: top,
                });
            }
        };
        let last = n.saturating_sub(1);
        for k in 0..last {
            let u = f64::from(k) * tread;
            one([u, u + tread], z + f64::from(k + 1) * rise);
        }
        let end = f64::from(n) * tread + (waist - head) / slope;
        one(
            [f64::from(last) * tread, end],
            z + f64::from(n) * rise - head,
        );
    }
}

/// A flight: the way it goes, where along that it begins, its two sides to the left, its foot,
/// how many risers it has, and how deep the concrete is at its two ends.
type Flight = (Way, f64, [f64; 2], f64, u32, [f64; 2]);
