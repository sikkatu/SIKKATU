// SPDX-License-Identifier: AGPL-3.0-or-later
//! The concrete of a house (PR 5.3): where there is some, and how much of it there is round a
//! place. The parts of the model overlap where they meet, and what counts is all of them
//! together: a bar that goes from a beam into a column never comes out of the concrete.

use std::collections::HashMap;

use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::facade::flank_rect;
use sikkatu_model::landing;
use sikkatu_model::terrace::parapet_of;
use sikkatu_model::{
    FootingKind, GrdId, Node, Project, SecId, Stair, StairHand, StairKind, StairStart, Wall, Xy,
};

pub type P3 = [f64; 3];
type P2 = [f64; 2];

/// A floor on the ground is so thick, mm. Over a raft there is none: what lies on it is no
/// concrete for bars.
const GROUND: f64 = 120.0;

/// One part of the concrete.
pub(crate) enum Block {
    /// Between two heights, by its contour on the plan with the openings in it.
    Plan {
        contour: Vec<P2>,
        holes: Vec<Vec<P2>>,
        z: P2,
    },
    /// Across a stair: by its contour along the way up and in height, `wide` to the left.
    Slope {
        from: P2,
        along: P2,
        wide: f64,
        contour: Vec<P2>,
    },
}

/// The two ends of the axis of a wall, mm.
pub(crate) fn points_of(w: &Wall) -> [P2; 2] {
    [&w.a, &w.b].map(|q| [q.0 .0 as f64, q.1 .0 as f64])
}

/// All of it.
pub struct Concrete {
    blocks: Vec<Block>,
    /// Which of them are the floor on the ground.
    ground: std::ops::Range<usize>,
    cells: HashMap<[i32; 2], Vec<u32>>,
}

const CELL: f64 = 1000.0;
/// Two parts that touch are one, mm.
const SAME: f64 = 0.5;

/// Whether a point is within a contour or on it.
fn within(contour: &[P2], [x, y]: P2) -> bool {
    let mut odd = false;
    for (i, a) in contour.iter().enumerate() {
        let b = contour[(i + 1) % contour.len()];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = (dx * dx + dy * dy).sqrt().max(1e-9);
        let t = ((x - a[0]) * dx + (y - a[1]) * dy) / long;
        let off = ((x - a[0]) * dy - (y - a[1]) * dx).abs() / long;
        if off <= SAME && (-SAME..=long + SAME).contains(&t) {
            return true;
        }
        if (a[1] > y) != (b[1] > y) && x < a[0] + dx * (y - a[1]) / dy {
            odd = !odd;
        }
    }
    odd
}

/// How far a point is from the nearest edge of a contour, on either side of it.
fn aside(contour: &[P2], [x, y]: P2) -> f64 {
    let far = |(i, a): (usize, &P2)| {
        let b = contour[(i + 1) % contour.len()];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let t = ((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9);
        let t = t.clamp(0.0, 1.0);
        let (u, v) = (a[0] + dx * t - x, a[1] + dy * t - y);
        (u * u + v * v).sqrt()
    };
    contour
        .iter()
        .enumerate()
        .map(far)
        .fold(f64::INFINITY, f64::min)
}

impl Block {
    /// Whether all that is no farther than `far` from a place is in this part alone.
    fn deep(&self, p: P3, far: f64) -> bool {
        let Block::Plan { contour, holes, z } = self else {
            return false;
        };
        let at = [p[0], p[1]];
        let clear = |c: &[P2]| aside(c, at) >= far;
        z[0] <= p[2] - far
            && p[2] + far <= z[1]
            && clear(contour)
            && within(contour, at)
            && holes.iter().all(|h| clear(h) && !within(h, at))
    }

    fn has(&self, p: P3) -> bool {
        match self {
            Block::Plan { contour, holes, z } => {
                z[0] - SAME <= p[2]
                    && p[2] <= z[1] + SAME
                    && within(contour, [p[0], p[1]])
                    && !holes.iter().any(|h| inner(h, [p[0], p[1]]))
            }
            Block::Slope {
                from,
                along,
                wide,
                contour,
            } => {
                let v = [p[0] - from[0], p[1] - from[1]];
                let u = v[0] * along[0] + v[1] * along[1];
                let left = v[1] * along[0] - v[0] * along[1];
                (-SAME..=wide + SAME).contains(&left) && within(contour, [u, p[2]])
            }
        }
    }

    /// From what height to what an upright line over a place of the plan goes through it.
    fn heights(&self, at: P2) -> Vec<P2> {
        // Where the line enters a contour and where it leaves it.
        let across = |contour: &[P2], u: f64| -> Vec<f64> {
            let mut out = Vec::new();
            for (i, a) in contour.iter().enumerate() {
                let b = contour[(i + 1) % contour.len()];
                if (a[0] > u) != (b[0] > u) {
                    out.push(a[1] + (b[1] - a[1]) * (u - a[0]) / (b[0] - a[0]));
                }
            }
            out.sort_by(f64::total_cmp);
            out
        };
        let odd = |c: &[P2]| across(c, at[0]).iter().filter(|v| **v < at[1]).count() % 2 == 1;
        match self {
            Block::Plan { contour, holes, z } => {
                let here = odd(contour) && !holes.iter().any(|h| odd(h));
                here.then_some(*z).into_iter().collect()
            }
            Block::Slope {
                from,
                along,
                wide,
                contour,
            } => {
                let v = [at[0] - from[0], at[1] - from[1]];
                let u = v[0] * along[0] + v[1] * along[1];
                let left = v[1] * along[0] - v[0] * along[1];
                if left <= 0.0 || *wide <= left {
                    return Vec::new();
                }
                across(contour, u).as_chunks::<2>().0.to_vec()
            }
        }
    }

    /// From where to where it is on the plan.
    fn size(&self) -> [P2; 2] {
        let of = |points: &mut dyn Iterator<Item = P2>| {
            let mut out = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
            for p in points {
                for k in 0..2 {
                    out[0][k] = out[0][k].min(p[k]);
                    out[1][k] = out[1][k].max(p[k]);
                }
            }
            out
        };
        match self {
            Block::Plan { contour, .. } => of(&mut contour.iter().copied()),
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
                of(&mut contour
                    .iter()
                    .flat_map(|q| [at(q[0], 0.0), at(q[0], *wide)]))
            }
        }
    }
}

/// Whether a point is within an opening, farther from its edge than parts that touch.
fn inner(hole: &[P2], p: P2) -> bool {
    let around = [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0]];
    around
        .iter()
        .all(|d| within(hole, [p[0] + d[0], p[1] + d[1]]))
}

fn rect(at: P2, half: P2) -> Vec<P2> {
    let c = |x: f64, y: f64| [at[0] + x * half[0], at[1] + y * half[1]];
    vec![c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)]
}

fn points(c: &[Xy]) -> Vec<P2> {
    c.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]).collect()
}

/// The parts of a stair: its flights go on under what they lead to until their underside meets
/// the underside of that, its landings go into the wall that bears them.
pub(crate) fn stair(p: &Project, s: &Stair) -> Vec<Block> {
    let height = |id| {
        let l = p.levels.iter().find(|l| &l.id == id);
        l.map_or(0.0, |l| l.elevation_mm.0 as f64)
    };
    let (low, high) = (height(&s.from), height(&s.to));
    let count = flights(s.kind, s.risers, (high - low) as i64);
    let rise = (high - low) / f64::from(s.risers.max(1));
    let (tread, wide) = (s.tread_mm.0 as f64, s.width_mm.0 as f64);
    let waist = STAIR_WAIST_MM as f64;
    let [min, max] = [&s.rect.min, &s.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    let (along, right) = match s.start_or_default() {
        StairStart::XMin => ([1.0, 0.0], min),
        StairStart::XMax => ([-1.0, 0.0], max),
        StairStart::YMin => ([0.0, 1.0], [max[0], min[1]]),
        StairStart::YMax => ([0.0, -1.0], [min[0], max[1]]),
    };
    let k = usize::from(along[1] != 0.0);
    let (long, side) = (max[k] - min[k], max[1 - k] - min[1 - k]);
    // `u` along the first flight, `v` to the left of it.
    let at = |u: f64, v: f64| {
        [
            right[0] + along[0] * u - along[1] * v,
            right[1] + along[1] * u + along[0] * v,
        ]
    };
    let by_left = s.hand_or_default() == StairHand::Left;
    let mut out = Vec::new();
    // How thick the floor above is.
    let above = p.structure.slabs.iter().filter(|q| {
        let level = p.levels.iter().find(|l| l.id == q.level);
        level.is_some_and(|l| q.top(l).0 as f64 == high)
    });
    let above = above.map(|q| q.thickness_mm.0 as f64).fold(waist, f64::min);
    // A flight of `n` risers from `u` and `v` at the height `z`, along the first or back.
    let mut flight = |u: f64, v: f64, z: f64, n: u32, back: bool| {
        let run = f64::from(n) * tread;
        let up = f64::from(n) * rise;
        let floor = z + up > high - 1.0;
        let on = if floor {
            (waist - above) * tread / rise
        } else {
            0.0
        };
        out.push(Block::Slope {
            from: at(u, if back { v + wide } else { v }),
            along: if back { along.map(|a| -a) } else { along },
            wide,
            contour: vec![
                [0.0, z],
                [run, z + up],
                [run + on, z + up],
                [run + on, z + up - waist + on * rise / tread],
                [0.0, z - waist],
            ],
        });
    };
    // From where to where along the way and across it, and from what height to what: the
    // landings, and what is left of the floor above before its edge.
    let mut flat: Vec<([f64; 2], [f64; 2], [f64; 2])> = Vec::new();
    let floor = [high - above, high];
    match s.kind {
        StairKind::Straight => {
            let v = if by_left { side - wide } else { 0.0 };
            let (mut u, mut z) = (0.0, low);
            for (i, n) in count.iter().enumerate() {
                if i > 0 {
                    flat.push(([u, v], [u + wide, v + wide], [z - waist, z]));
                    u += wide;
                }
                flight(u, v, z, *n, false);
                u += f64::from(n - 1) * tread;
                z += f64::from(*n) * rise;
            }
            flat.push(([u, v], [long.max(u), v + wide], floor));
        }
        StairKind::UShape => {
            if let [n, m] = count[..] {
                let first = if by_left { side - wide } else { 0.0 };
                let second = side - wide - first;
                flight(0.0, first, low, n, false);
                let run = f64::from(n - 1) * tread;
                let z = low + f64::from(n) * rise;
                let far = landing::edge(p, s).map_or(0, |e| e.bearing_mm());
                let far = long + far as f64;
                flat.push(([run, 0.0], [far, side], [z - waist, z]));
                flight(run, second, z, m, true);
                let end = run - f64::from(m - 1) * tread;
                flat.push((
                    [0.0_f64.min(end), second],
                    [end.max(0.0), second + wide],
                    floor,
                ));
            }
        }
    }
    for ([u0, v0], [u1, v1], z) in flat {
        out.push(Block::Plan {
            contour: vec![at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)],
            holes: Vec::new(),
            z,
        });
    }
    // The posts under its far edge (PR 5.4).
    for q in landing::posts(p, s).into_iter().flatten() {
        out.push(Block::Plan {
            contour: corners(&q.rect),
            holes: Vec::new(),
            z: q.z,
        });
    }
    out
}

/// The corners of a rectangle of the model.
pub(crate) fn corners(r: &Rect) -> Vec<P2> {
    let [x0, y0, x1, y1] = [r.x0, r.y0, r.x1, r.y1].map(|v| v as f64);
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

impl Concrete {
    pub fn new(p: &Project) -> Concrete {
        let s = &p.structure;
        let axis = |id: &GrdId| {
            let g = p.grid.iter().find(|g| &g.id == id);
            g.map_or(0.0, |g| g.pos_mm.0 as f64)
        };
        let node = |n: &Node| [axis(&n.x), axis(&n.y)];
        let size = |id: &SecId| {
            let s = p.lib.sections.iter().find(|s| &s.id == id);
            s.map_or([0.0; 2], |s| [s.b_mm.0 as f64, s.h_mm.0 as f64])
        };
        let mut blocks = Vec::new();
        let mut plan = |contour: Vec<P2>, holes: Vec<Vec<P2>>, z: P2| {
            blocks.push(Block::Plan { contour, holes, z });
        };
        for c in &s.columns {
            let [b, h] = size(&c.section);
            let half = if c.rotation_deg == 90 { [h, b] } else { [b, h] };
            let z = [c.bottom_z_mm.0 as f64, c.top_z_mm.0 as f64];
            plan(rect(node(&c.node), half.map(|v| v / 2.0)), Vec::new(), z);
        }
        // Two beams that meet at a corner fill all of it: each goes on for half of the width of
        // the widest.
        let widest = p.lib.sections.iter().map(|s| s.b_mm.0 as f64 / 2.0);
        let past = widest.fold(0.0, f64::max).min(150.0);
        let mut beam = |a: &Node, b: &Node, section: &SecId, top: f64| {
            let (a, b, [w, h]) = (node(a), node(b), size(section));
            let along = usize::from(a[0] == b[0]);
            let middle = [0, 1].map(|k| (a[k] + b[k]) / 2.0);
            let mut half = [w / 2.0; 2];
            half[along] = (a[along] - b[along]).abs() / 2.0 + past;
            plan(rect(middle, half), Vec::new(), [top - h, top]);
        };
        let level = |id| p.levels.iter().find(|l| &l.id == id);
        for b in &s.beams {
            if let Some(l) = level(&b.level) {
                beam(&b.a, &b.b, &b.section, b.top(l).0 as f64);
            }
        }
        for f in &s.footings {
            let top = f.top_z_mm.0 as f64;
            if let (Some(a), Some(b), Some(section)) = (&f.a, &f.b, &f.section) {
                beam(a, b, section, top);
            }
        }
        // The flanks the facings stand on, as deep as their beams (PR 4.9).
        // With them the ledges under the posts of landings.
        let ledges = landing::ledges(p);
        for f in &s.footings {
            let of = |id: &SecId| p.lib.sections.iter().find(|s| &s.id == id);
            let Some(s) = f.section.as_ref().and_then(of) else {
                continue;
            };
            let own = ledges.iter().filter(|l| l.0 == f.id).map(|l| l.1);
            for r in flank_rect(p, f).into_iter().chain(own) {
                let top = f.top_z_mm.0 as f64;
                plan(corners(&r), Vec::new(), [top - s.h_mm.0 as f64, top]);
            }
        }
        for f in s
            .footings
            .iter()
            .filter(|f| f.kind != FootingKind::GradeBeam)
        {
            if let (Some(c), Some(h)) = (&f.contour, f.thickness_mm) {
                let top = f.top_z_mm.0 as f64;
                plan(points(c), Vec::new(), [top - h.0 as f64, top]);
            }
        }
        for q in &s.slabs {
            let Some(l) = level(&q.level) else { continue };
            let top = q.top(l).0 as f64;
            let holes = p.arch.stairs.iter().filter(|t| q.holes.contains(&t.id));
            let holes = holes.map(|t| {
                let [a, b] = [&t.rect.min, &t.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
                vec![a, [b[0], a[1]], b, [a[0], b[1]]]
            });
            let z = [top - q.thickness_mm.0 as f64, top];
            plan(points(&q.contour), holes.collect(), z);
        }
        // The parapets of terraces on roofs go from their slab up; at a corner each goes on to the
        // outer face of the other (PR 5.7).
        let guards = p.arch.walls.iter().filter(|w| parapet_of(p, w).is_some());
        let guards: Vec<&Wall> = guards.collect();
        for w in &guards {
            let ty = p.lib.wall_types.iter().find(|t| t.id == w.wall_type);
            let (Some(ty), Some(l)) = (ty, level(&w.level)) else {
                continue;
            };
            let [a, b] = points_of(w);
            let on = [0, 1].map(|k| (a[k] + b[k]) / 2.0);
            let mut slabs = s.slabs.iter().filter(|q| q.level == w.level);
            let slab = slabs.find(|q| within(&points(&q.contour), on));
            let Some(slab) = slab else { continue };
            let k = usize::from(a[0] == b[0]);
            let way = (b[k] - a[k]).signum();
            let [inside, outside] = ty.faces();
            // The terrace is on the left of the way from `a` to `b`.
            let left = if k == 0 { way } else { -way };
            let past = |q: P2| {
                let other = |o: &&&Wall| o.id != w.id && points_of(o).contains(&q);
                f64::from(u8::from(guards.iter().any(|o| other(&o)))) * outside
            };
            let along = [a[k] - way * past(a), b[k] + way * past(b)];
            let across = [a[1 - k] + left * inside, a[1 - k] - left * outside];
            let at = |u: f64, v: f64| if k == 0 { [u, v] } else { [v, u] };
            let (low, high) = (at(along[0], across[0]), at(along[1], across[1]));
            let r = [
                [low[0].min(high[0]), low[1].min(high[1])],
                [low[0].max(high[0]), low[1].max(high[1])],
            ];
            let contour = vec![r[0], [r[1][0], r[0][1]], r[1], [r[0][0], r[1][1]]];
            let top = (l.elevation_mm.0 + w.least_height().0) as f64;
            plan(contour, Vec::new(), [slab.top(l).0 as f64, top]);
        }
        // None over a raft, nor before there is a foundation.
        let raft = s.footings.iter().any(|f| f.kind == FootingKind::Raft);
        let bare = raft || s.footings.is_empty();
        let low = p.levels.iter().min_by_key(|l| l.elevation_mm.0);
        let first = blocks.len();
        let mut plan = |contour: Vec<P2>, holes: Vec<Vec<P2>>, z: P2| {
            blocks.push(Block::Plan { contour, holes, z });
        };
        for r in p
            .arch
            .spaces
            .iter()
            .filter(|r| !bare && Some(&r.level) == low.map(|l| &l.id))
        {
            let top = low.map_or(0.0, |l| l.elevation_mm.0 as f64);
            plan(points(&r.contour), Vec::new(), [top - GROUND, top]);
        }
        let ground = first..blocks.len();
        blocks.extend(p.arch.stairs.iter().flat_map(|s| stair(p, s)));
        let mut cells: HashMap<[i32; 2], Vec<u32>> = HashMap::new();
        for (i, b) in blocks.iter().enumerate() {
            let [low, high] = b.size().map(|p| p.map(|v| (v / CELL).floor() as i32));
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    cells.entry([x, y]).or_default().push(i as u32);
                }
            }
        }
        Concrete {
            blocks,
            ground,
            cells,
        }
    }

    /// Whether there is concrete at a place.
    pub fn has(&self, p: P3) -> bool {
        self.near(p).any(|b| b.has(p))
    }

    /// The parts over the cell of the plan a place is in.
    fn near(&self, p: P3) -> impl Iterator<Item = &Block> {
        let cell = [p[0], p[1]].map(|v| (v / CELL).floor() as i32);
        let here = self.cells.get(&cell).into_iter().flatten();
        here.map(|i| &self.blocks[*i as usize])
    }

    /// Whether there is so much of it round a place, whatever way one goes.
    pub fn round(&self, p: P3, far: f64) -> bool {
        // Most bars lie deep in one part, and there is no need to look around.
        if self.near(p).any(|b| b.deep(p, far)) {
            return true;
        }
        let steps = [-1.0f64, 0.0, 1.0];
        steps.iter().all(|x| {
            steps.iter().all(|y| {
                steps.iter().all(|z| {
                    let long = (x * x + y * y + z * z).sqrt().max(1.0);
                    let by = far / long;
                    self.has([p[0] + x * by, p[1] + y * by, p[2] + z * by])
                })
            })
        })
    }

    /// How much of it there is round a place, no more than `most`; less than nought where there
    /// is none.
    pub fn over(&self, p: P3, most: f64) -> f64 {
        if self.round(p, most) {
            return most;
        }
        if !self.has(p) {
            return -1.0;
        }
        let (mut low, mut high) = (0.0, most);
        for _ in 0..10 {
            let middle = (low + high) / 2.0;
            (low, high) = match self.round(p, middle) {
                true => (middle, high),
                false => (low, middle),
            };
        }
        low
    }

    /// Where the frame is on an upright line, the floor on the ground left out: from the lowest
    /// piece, those that touch as one.
    pub(crate) fn upright(&self, at: P2) -> Vec<P2> {
        let cell = at.map(|v| (v / CELL).floor() as i32);
        let here = self.cells.get(&cell).into_iter().flatten();
        let mine = here.filter(|i| !self.ground.contains(&(**i as usize)));
        let mut all: Vec<P2> = mine
            .flat_map(|i| self.blocks[*i as usize].heights(at))
            .collect();
        all.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut out: Vec<P2> = Vec::new();
        for [a, b] in all {
            match out.last_mut() {
                Some(l) if a <= l[1] => l[1] = l[1].max(b),
                _ => out.push([a, b]),
            }
        }
        out
    }

    /// Only the frame of it: without the floor on the ground and without the stairs.
    pub(crate) fn frame(p: &Project) -> Concrete {
        let mut out = Concrete::new(p);
        out.blocks.truncate(out.ground.start);
        out.ground = 0..0;
        out.cells.clear();
        out
    }

    /// The concrete of each flight and landing of a stair, and of what stands under these, less what
    /// of it is in the frame or in the floor on the ground, mm3: in the order they come on the
    /// way up, the flights first.
    pub(crate) fn of_stair(&self, p: &Project, s: &Stair) -> Vec<(bool, f64)> {
        let high = p.levels.iter().find(|l| l.id == s.to);
        let high = high.map_or(0.0, |l| l.elevation_mm.0 as f64);
        let house = &self.blocks[..self.ground.end];
        let mut out = Vec::new();
        for b in stair(p, s) {
            let flight = matches!(b, Block::Slope { .. });
            if matches!(&b, Block::Plan { z, .. } if z[1] > high - 1.0) {
                continue;
            }
            let one = Concrete {
                blocks: vec![b],
                ground: 0..0,
                cells: HashMap::new(),
            };
            out.push((flight, one.poured(house, &[])));
        }
        out.sort_by_key(|o| !o.0);
        out
    }

    /// How much of it is poured, mm3: upright lines through the middles of the pieces the plan is
    /// cut into by the edges of its parts, none longer than 20 mm along a flight. What of `made`
    /// is in it was there before, and what of `over` lies where the floor on the ground would.
    pub(crate) fn poured(&self, made: &[Block], over: &[Block]) -> f64 {
        let mut lines = [Vec::new(), Vec::new()];
        for b in self.blocks.iter().chain(made).chain(over) {
            match b {
                Block::Plan { contour, holes, .. } => {
                    for q in contour.iter().chain(holes.iter().flatten()) {
                        (0..2).for_each(|k| lines[k].push(q[k]));
                    }
                }
                Block::Slope { along, .. } => {
                    let [low, high] = b.size();
                    let k = usize::from(along[1] != 0.0);
                    let n = ((high[k] - low[k]) / 20.0).ceil().max(1.0) as usize;
                    let step = (high[k] - low[k]) / n as f64;
                    lines[k].extend((0..=n).map(|i| low[k] + step * i as f64));
                    lines[1 - k].extend([low[1 - k], high[1 - k]]);
                }
            }
        }
        for v in &mut lines {
            v.sort_by(f64::total_cmp);
            v.dedup();
        }
        let (before, rest) = self.blocks.split_at(self.ground.start);
        let (floor, after) = rest.split_at(self.ground.len());
        let frame: Vec<&Block> = before.iter().chain(after).collect();
        let sets = [
            frame,
            floor.iter().collect(),
            made.iter().collect(),
            over.iter().collect(),
        ];
        let sets = sets.map(|s| s.into_iter().map(|b| (b, b.size())).collect::<Vec<_>>());
        let mut out = 0.0;
        for x in lines[0].windows(2) {
            let u = (x[0] + x[1]) / 2.0;
            let here = |s: &[P2; 2], k: usize, v: f64| s[0][k] < v && v < s[1][k];
            let near = sets.each_ref().map(|s| {
                let near = s.iter().filter(|(_, size)| here(size, 0, u));
                near.collect::<Vec<_>>()
            });
            for y in lines[1].windows(2) {
                let v = (y[0] + y[1]) / 2.0;
                let [frame, floor, made, over] = near.each_ref().map(|s| {
                    let of = s.iter().filter(|(_, size)| here(size, 1, v));
                    of.flat_map(|(b, _)| b.heights([u, v])).collect::<Vec<P2>>()
                });
                let tall = |parts: &[&[P2]]| together(parts.concat());
                // The frame without what was made elsewhere, and the floor beside all of that.
                let own = tall(&[&frame, &made]) - tall(&[&made]);
                let rest = [&frame[..], &made[..], &over[..]];
                let below = tall(&[&frame, &made, &over, &floor]) - tall(&rest);
                out += (own + below) * (x[1] - x[0]) * (y[1] - y[0]);
            }
        }
        out
    }
}

/// How long pieces of an upright line are together, each place of it once.
fn together(mut all: Vec<P2>) -> f64 {
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (mut top, mut tall) = (f64::NEG_INFINITY, 0.0);
    for [low, high] in all {
        tall += (high - low.max(top)).max(0.0);
        top = top.max(high);
    }
    tall
}
