// SPDX-License-Identifier: AGPL-3.0-or-later
//! The frame of a model as bodies: its slabs, raft and caps, its beams and grade beams, its
//! columns, each with its place, sizes and the weight of its concrete. The loads
//! (`crate::cases`) and their way down (`crate::down`) are laid on it.

use sikkatu_geom::{intersection, without, Poly, Pt};
use sikkatu_model::extent::Ring;
use sikkatu_model::facade::flank_rect;
use sikkatu_model::units::poly;
use sikkatu_model::{
    BeamKind, FootingKind, Level, MatId, Node, Project, SecId, SlabKind, Stair, Xy,
};

use crate::map::{Seg, G};

/// The weight of a cubic millimetre, kN, by the density in kg/m³.
pub fn kn_mm3(density: f64) -> f64 {
    density * G * 1e-12
}

pub fn level<'p>(p: &'p Project, id: &sikkatu_model::LvlId) -> Option<&'p Level> {
    p.levels.iter().find(|l| &l.id == id)
}

/// A slab, a raft or a cap.
pub struct Plate {
    pub id: String,
    pub contour: Poly,
    pub wells: Vec<Poly>,
    pub top: i64,
    pub t: i64,
    pub kn_mm3: f64,
    pub kind: PlateKind,
    /// Its storey, for a slab.
    pub level: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlateKind {
    Floor,
    Roof,
    Raft,
    Cap,
}

/// A beam or a grade beam along x or y.
pub struct Bar {
    pub id: String,
    pub seg: Seg,
    pub top: i64,
    pub b: i64,
    pub h: i64,
    pub kn_mm3: f64,
    pub grade: bool,
    /// Lower than its floor, under the slab of a terrace on a roof (PR 5.7).
    pub low: bool,
    pub flank: Option<Beside>,
}

impl Bar {
    /// Whether a beam at a floor, `o`, is there at the height of this one.
    pub fn meets(&self, o: &Bar) -> bool {
        !o.grade && o.top > self.top && o.top - o.h < self.top
    }
}

/// The flank of a grade beam a facing stands on, as deep as the beam (PR 4.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beside {
    /// Where it begins and ends along the line of the beam, by the coordinate of the house.
    pub ends: [i64; 2],
    /// How far from the axis of the beam its two sides are, towards the larger coordinate.
    pub aside: [i64; 2],
}

pub struct Post {
    pub id: String,
    pub at: (i64, i64),
    /// Along x and along y.
    pub sides: (i64, i64),
    pub bottom: i64,
    pub top: i64,
    pub kn_mm3: f64,
}

pub struct Frame<'a> {
    pub p: &'a Project,
    /// From the lowest up.
    pub levels: Vec<&'a Level>,
    pub plates: Vec<Plate>,
    pub bars: Vec<Bar>,
    pub posts: Vec<Post>,
}

pub fn ring_poly(r: &Ring) -> Poly {
    Poly::new(r.iter().map(|&(x, y)| Pt::new(x, y)).collect())
}

pub fn rect(x0: i64, y0: i64, x1: i64, y1: i64) -> Poly {
    sikkatu_geom::ortho::Rect::new(x0, y0, x1, y1).poly()
}

pub fn stair_rect(s: &Stair) -> Poly {
    let (a, b) = (s.rect.min, s.rect.max);
    rect(a.0 .0, a.1 .0, b.0 .0, b.1 .0)
}

pub fn xy(p: &Poly) -> Vec<Xy> {
    p.points().iter().map(|q| Xy::new(q.x, q.y)).collect()
}

impl<'a> Frame<'a> {
    pub fn new(p: &'a Project) -> Frame<'a> {
        let mut levels: Vec<&Level> = p.levels.iter().collect();
        levels.sort_by(|a, b| {
            (a.elevation_mm.0, a.id.as_str()).cmp(&(b.elevation_mm.0, b.id.as_str()))
        });
        let node = |n: &Node| {
            let pos =
                |id: &sikkatu_model::GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
            Some((pos(&n.x)?, pos(&n.y)?))
        };
        let section = |id: &SecId| {
            let s = p.lib.sections.iter().find(|s| &s.id == id)?;
            Some((s.b_mm.0, s.h_mm.0))
        };
        let weight = |id: &MatId| {
            let m = p.lib.materials.iter().find(|m| &m.id == id);
            kn_mm3(m.map_or(0.0, |m| m.density_kg_m3.0))
        };
        let st = &p.structure;
        let mut plates: Vec<Plate> = Vec::new();
        for s in &st.slabs {
            let Some(l) = levels.iter().position(|l| l.id == s.level) else {
                continue;
            };
            let wells = s.holes.iter().filter_map(|h| {
                let stair = p.arch.stairs.iter().find(|r| &r.id == h)?;
                Some(stair_rect(stair))
            });
            plates.push(Plate {
                id: s.id.to_string(),
                contour: poly(&s.contour).to_ccw(),
                wells: wells.collect(),
                top: s.top(levels[l]).0,
                t: s.thickness_mm.0,
                kn_mm3: weight(&s.material),
                kind: match s.kind {
                    SlabKind::Floor => PlateKind::Floor,
                    SlabKind::Roof => PlateKind::Roof,
                },
                level: l,
            });
        }
        let mut bars: Vec<Bar> = Vec::new();
        for b in &st.beams {
            let (Some(l), Some(a), Some(z), Some((w, h))) = (
                level(p, &b.level),
                node(&b.a),
                node(&b.b),
                section(&b.section),
            ) else {
                continue;
            };
            bars.push(Bar {
                id: b.id.to_string(),
                seg: Seg::between(a, z),
                top: b.top(l).0,
                b: w,
                h,
                kn_mm3: weight(&b.material),
                grade: false,
                low: b.kind == BeamKind::Floor && b.top_z_mm.is_some(),
                flank: None,
            });
        }
        for f in &st.footings {
            let top = f.top_z_mm.0;
            match (f.kind, &f.contour, f.thickness_mm, &f.a, &f.b, &f.section) {
                (FootingKind::GradeBeam, _, _, Some(a), Some(b), Some(s)) => {
                    let (Some(a), Some(b), Some((w, h))) = (node(a), node(b), section(s)) else {
                        continue;
                    };
                    let along_x = a.1 == b.1;
                    let flank = flank_rect(p, f).map(|r| Beside {
                        ends: if along_x { [r.x0, r.x1] } else { [r.y0, r.y1] },
                        aside: match along_x {
                            true => [r.y0 - a.1, r.y1 - a.1],
                            false => [r.x0 - a.0, r.x1 - a.0],
                        },
                    });
                    bars.push(Bar {
                        id: f.id.to_string(),
                        seg: Seg::between(a, b),
                        top,
                        b: w,
                        h,
                        kn_mm3: weight(&f.material),
                        grade: true,
                        low: false,
                        flank,
                    });
                }
                (kind, Some(c), Some(t), ..) => plates.push(Plate {
                    id: f.id.to_string(),
                    contour: poly(c).to_ccw(),
                    wells: Vec::new(),
                    top,
                    t: t.0,
                    kn_mm3: weight(&f.material),
                    kind: if kind == FootingKind::Raft {
                        PlateKind::Raft
                    } else {
                        PlateKind::Cap
                    },
                    level: 0,
                }),
                _ => {}
            }
        }
        let posts = st.columns.iter().filter_map(|c| {
            let (b, h) = section(&c.section)?;
            let turned = c.rotation_deg % 180 != 0;
            Some(Post {
                id: c.id.to_string(),
                at: node(&c.node)?,
                sides: if turned { (h, b) } else { (b, h) },
                bottom: c.bottom_z_mm.0,
                top: c.top_z_mm.0,
                kn_mm3: weight(&c.material),
            })
        });
        Frame {
            p,
            levels,
            plates,
            bars,
            posts: posts.collect(),
        }
    }

    /// The rooms of a storey.
    pub fn rooms(&self, l: usize) -> impl Iterator<Item = &'a sikkatu_model::Space> + '_ {
        let id = &self.levels[l].id;
        self.p.arch.spaces.iter().filter(move |s| &s.level == id)
    }

    /// The slabs and the raft something may stand on at the height `z`.
    pub fn floors_at(&self, z: i64) -> impl Iterator<Item = &Plate> {
        self.plates
            .iter()
            .filter(move |s| s.kind != PlateKind::Cap && s.top == z)
    }

    /// From face to face of what holds the ends of bar `i`.
    pub fn clear(&self, i: usize) -> (i64, i64) {
        let b = &self.bars[i];
        let end = |q: (i64, i64)| {
            let post = self
                .posts
                .iter()
                .find(|c| c.at == q && c.bottom < b.top && b.top - b.h < c.top);
            if let Some(c) = post {
                return if b.seg.along_x { c.sides.0 } else { c.sides.1 } / 2;
            }
            // Another beam it lies on: of its height, or a higher one whose side it ends in.
            let on = self.bars.iter().enumerate().find(|(j, o)| {
                *j != i
                    && o.seg.along_x != b.seg.along_x
                    && (o.top == b.top || b.low && b.meets(o))
                    && o.seg.hit(q).is_some()
            });
            on.map_or(0, |(_, o)| o.b / 2)
        };
        let [a, z] = b.seg.ends();
        (b.seg.lo + end(a), b.seg.hi - end(z))
    }

    /// The area of `body` under the slabs that cross the heights from `bottom` to `top`,
    /// each times how much of its thickness lies there, mm³.
    pub fn in_slabs(&self, body: &Poly, bottom: i64, top: i64) -> f64 {
        self.plates
            .iter()
            .filter(|s| matches!(s.kind, PlateKind::Floor | PlateKind::Roof))
            .map(|s| {
                let deep = top.min(s.top) - bottom.max(s.top - s.t);
                if deep <= 0 {
                    return 0.0;
                }
                let area: i128 = clip(body, s).iter().map(|(c, h)| net(c, h)).sum();
                area as f64 * deep as f64
            })
            .sum()
    }
}

pub fn net(contour: &Poly, holes: &[Poly]) -> i128 {
    contour.area() - holes.iter().map(Poly::area).sum::<i128>()
}

/// The part of `body` over the plate `s`: contours with their holes.
pub fn clip(body: &Poly, s: &Plate) -> Vec<(Poly, Vec<Poly>)> {
    let mut out = Vec::new();
    for part in intersection(body, &s.contour).map_or(Vec::new(), |r| r.shapes) {
        if s.wells.is_empty() {
            out.push((part.outer, part.holes));
            continue;
        }
        for x in without(&part.outer, &s.wells).map_or(Vec::new(), |r| r.shapes) {
            out.push((x.outer, x.holes));
        }
    }
    out
}

/// The stretches of the line across a contour in plan: along x at `y = s` or along y at
/// `x = s`, where the line passes through its inside.
pub fn chords(c: &Poly, along_x: bool, s: f64) -> Vec<(f64, f64)> {
    let mut at: Vec<f64> = Vec::new();
    for (p, q) in c.sides() {
        let (ps, pt, qs, qt) = if along_x {
            (p.y as f64, p.x as f64, q.y as f64, q.x as f64)
        } else {
            (p.x as f64, p.y as f64, q.x as f64, q.y as f64)
        };
        if (ps < s) != (qs < s) {
            at.push(pt + (qt - pt) * (s - ps) / (qs - ps));
        }
    }
    at.sort_by(f64::total_cmp);
    at.chunks(2)
        .filter(|w| w.len() == 2 && w[1] > w[0])
        .map(|w| (w[0], w[1]))
        .collect()
}
