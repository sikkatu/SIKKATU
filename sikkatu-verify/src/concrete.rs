// SPDX-License-Identifier: AGPL-3.0-or-later
//! The concrete of a house (PR 5.3): where there is some, and how much of it there is round a
//! place. The parts of the model overlap where they meet, and what counts is all of them
//! together: a bar that goes from a beam into a column never comes out of the concrete.

use std::collections::HashMap;

use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::facade::flank_rect;
use sikkatu_model::landing;
use sikkatu_model::{
    FootingKind, GrdId, Node, Project, SecId, Stair, StairHand, StairKind, StairStart, Xy,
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

/// All of it.
pub struct Concrete {
    blocks: Vec<Block>,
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

impl Block {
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
        let raft = s.footings.iter().any(|f| f.kind == FootingKind::Raft);
        let low = p.levels.iter().min_by_key(|l| l.elevation_mm.0);
        for r in p
            .arch
            .spaces
            .iter()
            .filter(|r| !raft && Some(&r.level) == low.map(|l| &l.id))
        {
            let top = low.map_or(0.0, |l| l.elevation_mm.0 as f64);
            plan(points(&r.contour), Vec::new(), [top - GROUND, top]);
        }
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
        Concrete { blocks, cells }
    }

    /// Whether there is concrete at a place.
    pub fn has(&self, p: P3) -> bool {
        let cell = [p[0], p[1]].map(|v| (v / CELL).floor() as i32);
        let here = self.cells.get(&cell).into_iter().flatten();
        here.into_iter().any(|i| self.blocks[*i as usize].has(p))
    }

    /// Whether there is so much of it round a place, whatever way one goes.
    pub fn round(&self, p: P3, far: f64) -> bool {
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
}
