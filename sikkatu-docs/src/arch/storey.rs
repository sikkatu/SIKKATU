// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a level plane over the floor of a storey goes through: the walls as they are laid between
//! the columns, with the layers in front of them, the columns, the doors and windows. All of it is
//! told by rectangles, as the walls of a house stand along its axes.
//!
//! A low wall, the parapet of a terrace or the guard of a gallery, is seen from above. A window over the plane is an opening all the same: who lays the wall has to
//! leave it (GOST 21.501-2018, 5.3.1).

use sikkatu_model::extent::{wall_left, Ring};
use sikkatu_model::facade::{skins, type_of, ways};
use sikkatu_model::walls::LayerOf;
use sikkatu_model::{
    cmp_ids, Column, Level, MaterialKind, Opening, OpeningType, Project, SecId, Wall,
};

use crate::paper::{Fill, P2};

/// So high over the floor of a storey the plane of its plan goes.
pub(super) const CUT_MM: f64 = 1200.0;
/// One looks over a wall that is lower than this: the parapet of a terrace, the guard of a gallery.
const LOW_MM: i64 = 1500;

/// A rectangle by its lower left and its upper right corner.
pub(super) type Box4 = [f64; 4];

/// The line a wall goes along: from its end `a` along its axis, and out of the house.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Along {
    pub from: P2,
    pub way: P2,
    pub out: P2,
    pub long: f64,
}

impl Along {
    /// None of a wall that does not go along X or along Y.
    pub fn of(w: &Wall) -> Option<Along> {
        let (way, out) = ways(w).filter(|_| w.a.0 == w.b.0 || w.a.1 == w.b.1)?;
        Some(Along {
            from: [w.a.0 .0 as f64, w.a.1 .0 as f64],
            way,
            out,
            long: w.length(),
        })
    }

    /// The point `u` along the axis and `q` out of the house from it.
    pub fn at(&self, u: f64, q: f64) -> P2 {
        [0, 1].map(|c| self.from[c] + self.way[c] * u + self.out[c] * q)
    }

    /// The rectangle between two places along the axis and two across it.
    pub fn strip(&self, u: [f64; 2], q: [f64; 2]) -> Box4 {
        let (a, b) = (self.at(u[0], q[0]), self.at(u[1], q[1]));
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ]
    }
}

/// What a part of a wall is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Of {
    /// What stands between the columns.
    Core(Fill),
    /// What covers it, from the core outwards; the air behind a facing has none.
    Layer(Option<Fill>),
    /// Seen from above, over its top.
    Below,
}

/// A part of a wall where the plane goes through it.
#[derive(Clone, Debug)]
pub(super) struct Part<'p> {
    pub wall: &'p Wall,
    pub of: Of,
    pub boxes: Vec<Box4>,
}

/// A door or a window in its wall.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hole<'p> {
    pub own: &'p Opening,
    pub ty: Option<&'p OpeningType>,
    pub wall: &'p Wall,
    pub line: Along,
    /// From jamb to jamb along the wall.
    pub at: [f64; 2],
    /// The two faces of the core, from the axis outwards, and the face of all that covers it.
    pub core: [f64; 2],
    pub face: f64,
}

impl Hole<'_> {
    pub fn wide(&self) -> f64 {
        self.at[1] - self.at[0]
    }

    pub fn middle(&self) -> f64 {
        (self.at[0] + self.at[1]) / 2.0
    }
}

/// A storey as the plane shows it.
pub(super) struct Storey<'p> {
    pub level: &'p Level,
    pub parts: Vec<Part<'p>>,
    pub columns: Vec<(&'p Column, Box4)>,
    pub holes: Vec<Hole<'p>>,
}

/// `of` without `cut`: stretches of one line.
fn less(of: Vec<[f64; 2]>, cut: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut left = of;
    for [a, b] in cut {
        let parts = |[u, v]: [f64; 2]| [[u, v.min(*a)], [u.max(*b), v]];
        left = left.into_iter().flat_map(parts).collect();
        left.retain(|[u, v]| v - u > 0.5);
    }
    left
}

/// Where a level line `z` goes through an outline with its holes.
fn through((outer, holes): &(Ring, Vec<Ring>), z: f64) -> Vec<[f64; 2]> {
    let mut at: Vec<f64> = Vec::new();
    for ring in std::iter::once(outer).chain(holes) {
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let (y0, y1) = (a.1 as f64, b.1 as f64);
            if (y0 > z) != (y1 > z) {
                at.push(a.0 as f64 + (b.0 - a.0) as f64 * (z - y0) / (y1 - y0));
            }
        }
    }
    at.sort_by(f64::total_cmp);
    at.as_chunks::<2>().0.to_vec()
}

/// How a material is hatched.
pub(super) fn fill_of(p: &Project, id: &sikkatu_model::MatId) -> Fill {
    let kind = p.lib.materials.iter().find(|m| &m.id == id).map(|m| m.kind);
    match kind {
        Some(MaterialKind::Concrete | MaterialKind::Panel) => Fill::Concrete,
        Some(MaterialKind::Insulation) => Fill::Foam,
        _ => Fill::Brick,
    }
}

/// The sides of a section along X and along Y, of a column turned by 90 degrees the other way round.
fn sides(p: &Project, id: &SecId, turned: bool) -> Option<P2> {
    let s = p.lib.sections.iter().find(|s| &s.id == id)?;
    let (b, h) = (s.b_mm.0 as f64, s.h_mm.0 as f64);
    Some(if turned { [h, b] } else { [b, h] })
}

/// A column from above.
pub(super) fn column_box(p: &Project, c: &Column) -> Option<Box4> {
    let at = |id: &sikkatu_model::GrdId| {
        let axis = p.grid.iter().find(|g| &g.id == id)?;
        Some(axis.pos_mm.0 as f64)
    };
    let (x, y) = (at(&c.node.x)?, at(&c.node.y)?);
    let [w, h] = sides(p, &c.section, c.rotation_deg == 90)?;
    Some([x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0])
}

/// The stretches of a wall the plane `z` over its floor goes through between the parts of the frame,
/// and those that end under it.
fn laid(p: &Project, w: &Wall, z: f64) -> [Vec<[f64; 2]>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    let low = w.most_height().0 < LOW_MM;
    for q in wall_left(p, w) {
        let (a, b) = (q.height_mm as f64, q.height_to_mm as f64);
        if q.base_mm as f64 > z {
            continue;
        }
        if low {
            out[1].push([q.from_mm, q.to_mm]);
            continue;
        }
        // Where a slanted top goes through the plane.
        let mid = match (a > z, b > z) {
            (true, true) => vec![([q.from_mm, q.to_mm], 0)],
            (false, false) => vec![([q.from_mm, q.to_mm], 1)],
            (high, _) => {
                let t = q.from_mm + (q.to_mm - q.from_mm) * (z - a) / (b - a);
                let (one, two) = if high { (0, 1) } else { (1, 0) };
                vec![([q.from_mm, t], one), ([t, q.to_mm], two)]
            }
        };
        for (stretch, n) in mid {
            out[n].push(stretch);
        }
    }
    // What stands over a stretch the plane goes through hides nothing.
    let cut = out[0].clone();
    out[1] = less(std::mem::take(&mut out[1]), &cut);
    out
}

impl<'p> Storey<'p> {
    pub fn new(p: &'p Project, level: &'p Level) -> Storey<'p> {
        let mut walls: Vec<&Wall> = p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == level.id)
            .collect();
        walls.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
        let mut holes: Vec<Hole> = Vec::new();
        let mut parts: Vec<Part> = Vec::new();
        for w in &walls {
            let (Some(line), Some(ty)) = (Along::of(w), type_of(p, w)) else {
                continue;
            };
            let [inside, core] = ty.faces();
            let own = p.arch.openings.iter().filter(|o| o.host == w.id);
            let first = holes.len();
            holes.extend(own.map(|o| Hole {
                own: o,
                ty: p.lib.opening_types.iter().find(|t| t.id == o.opening_type),
                wall: w,
                line,
                at: [o.offset_mm.0, o.offset_mm.0 + o.width_mm.0].map(|v| v as f64),
                core: [-inside, core],
                face: core + ty.outside_mm() as f64,
            }));
            let open: Vec<[f64; 2]> = holes[first..].iter().map(|h| h.at).collect();
            let [cut, below] = laid(p, w, CUT_MM);
            let fill = fill_of(p, &ty.material);
            for (of, all) in [(Of::Core(fill), cut), (Of::Below, below)] {
                let strips = less(all, &open);
                let strips = strips.into_iter().map(|u| line.strip(u, [-inside, core]));
                let boxes: Vec<Box4> = strips.collect();
                if !boxes.is_empty() {
                    parts.push(Part { wall: w, of, boxes });
                }
            }
        }
        holes.sort_by(|a, b| cmp_ids(a.own.id.as_str(), b.own.id.as_str()));
        for s in skins(p).iter().filter(|s| s.wall.level == level.id) {
            let Some(line) = Along::of(s.wall) else {
                continue;
            };
            let open: Vec<[f64; 2]> = s.holes.iter().map(|h| [h[0], h[1]]).collect();
            let mut boxes = Vec::new();
            for slab in s.slabs(p) {
                let at = slab.parts.iter().flat_map(|q| through(q, CUT_MM)).collect();
                let at = less(at, &open).into_iter();
                boxes.extend(at.map(|u| line.strip(u, slab.out)));
            }
            let low = s.wall.most_height().0 < LOW_MM;
            let fill = match (s.layer.of, &s.layer.material) {
                _ if low => None,
                (LayerOf::Air, _) | (_, None) => None,
                (LayerOf::Facing, _) if !s.layer.stands => Some(Fill::Solid),
                (_, Some(id)) => Some(fill_of(p, id)),
            };
            if !boxes.is_empty() {
                let of = Of::Layer(fill);
                parts.push(Part {
                    wall: s.wall,
                    of,
                    boxes,
                });
            }
        }
        let z = level.elevation_mm.0 as f64 + CUT_MM;
        let cut = |c: &&Column| (c.bottom_z_mm.0 as f64) < z && z < c.top_z_mm.0 as f64;
        let columns = p.structure.columns.iter().filter(cut);
        let mut columns: Vec<(&Column, Box4)> = columns
            .filter_map(|c| Some((c, column_box(p, c)?)))
            .collect();
        columns.sort_by(|a, b| cmp_ids(a.0.id.as_str(), b.0.id.as_str()));
        Storey {
            level,
            parts,
            columns,
            holes,
        }
    }

    /// The box around all that the plane goes through.
    pub fn reach(&self) -> Option<Box4> {
        let parts = self.parts.iter().flat_map(|q| &q.boxes);
        around_boxes(parts.chain(self.columns.iter().map(|c| &c.1)))
    }
}

/// The box around boxes; none around none of them.
pub(super) fn around_boxes<'a>(all: impl Iterator<Item = &'a Box4>) -> Option<Box4> {
    all.copied().reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house_a() -> Project {
        let text = include_str!("../../../tests/fixtures/house-a/project.json");
        sikkatu_model::from_json_str(text).unwrap()
    }

    #[test]
    fn a_stretch_without_others() {
        let all = less(vec![[0.0, 10.0], [20.0, 30.0]], &[[2.0, 4.0], [8.0, 22.0]]);
        assert_eq!(all, [[0.0, 2.0], [4.0, 8.0], [22.0, 30.0]]);
        // Nothing is left of one that is covered.
        assert!(less(vec![[1.0, 2.0]], &[[0.0, 5.0]]).is_empty());
    }

    /// Between two columns 300 wide on axes 3000 apart a wall 200 thick is laid, less its windows.
    #[test]
    fn a_wall_is_cut_between_its_columns() {
        let p = house_a();
        let s = Storey::new(&p, &p.levels[0]);
        let own = |id: &str| s.parts.iter().find(|q| q.wall.id.as_str() == id).unwrap();
        let w = own("wal-1");
        let holes: f64 = s
            .holes
            .iter()
            .filter(|h| h.wall.id.as_str() == "wal-1")
            .map(Hole::wide)
            .sum();
        let long: f64 = w.boxes.iter().map(|b| (b[2] - b[0]).max(b[3] - b[1])).sum();
        assert!((long + holes - 2700.0).abs() < 1.0, "{long} {holes}");
        assert!(w
            .boxes
            .iter()
            .all(|b| ((b[3] - b[1]).min(b[2] - b[0]) - 200.0).abs() < 1.0));
        assert_eq!(s.columns.len(), 12);
        // Every opening of the storey is there, those over the plane too.
        assert!(s.holes.iter().any(|h| h.own.sill_mm.0 as f64 > CUT_MM));
    }
}
