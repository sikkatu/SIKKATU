// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan as the frame sees it: the storeys cut into the cells between the lines of
//! their rooms, axes and stairs, what lies over each cell (a room, the air of a room two
//! storeys high below, nothing), and the walls along the lines.

use std::collections::BTreeSet;

use sikkatu_geom::ortho::{Mask, Raster, Rect};
use sikkatu_geom::{Poly, Pt};
use sikkatu_model::facade::past;
use sikkatu_model::frame::{frame_rules, light_frame, Frame};
use sikkatu_model::units::poly;
use sikkatu_model::{GridDir, Level, Project, RoofKind, Wall, WallType};

/// The acceleration that turns a mass into a weight, m/s².
pub(crate) use sikkatu_norms::weights::G;

/// A stretch of a line along x or y.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seg {
    pub along_x: bool,
    pub pos: i64,
    pub lo: i64,
    pub hi: i64,
}

impl Seg {
    pub fn between(a: (i64, i64), b: (i64, i64)) -> Seg {
        if a.1 == b.1 {
            Seg {
                along_x: true,
                pos: a.1,
                lo: a.0.min(b.0),
                hi: a.0.max(b.0),
            }
        } else {
            Seg {
                along_x: false,
                pos: a.0,
                lo: a.1.min(b.1),
                hi: a.1.max(b.1),
            }
        }
    }

    pub fn span(&self) -> i64 {
        self.hi - self.lo
    }

    /// The point of the line at `t` along it.
    pub fn at(&self, t: i64) -> (i64, i64) {
        if self.along_x {
            (t, self.pos)
        } else {
            (self.pos, t)
        }
    }

    pub fn ends(&self) -> [(i64, i64); 2] {
        [self.at(self.lo), self.at(self.hi)]
    }

    /// Where `q` lies along the line, when it lies on the stretch, its ends included.
    pub fn hit(&self, q: (i64, i64)) -> Option<i64> {
        let (t, pos) = if self.along_x { q } else { (q.1, q.0) };
        (pos == self.pos && self.lo <= t && t <= self.hi).then_some(t)
    }

    /// Whether the stretch goes on through `q`: a beam lies on another where that one
    /// passes, not where both of them end.
    pub fn passes(&self, q: (i64, i64)) -> bool {
        self.hit(q).is_some_and(|t| self.lo < t && t < self.hi)
    }

    /// The part of the stretch `other` covers.
    pub fn shared(&self, other: &Seg) -> Option<(i64, i64)> {
        let (lo, hi) = (self.lo.max(other.lo), self.hi.min(other.hi));
        (self.along_x == other.along_x && self.pos == other.pos && lo < hi).then_some((lo, hi))
    }
}

/// A wall along a line of the plan.
#[derive(Clone, Debug)]
pub(crate) struct WallRun {
    pub seg: Seg,
    pub external: bool,
    pub thickness_mm: i64,
    /// It stands up to the floor above, not a guard of a gallery.
    pub full: bool,
    /// Its weight with its doors and windows, spread along it, kN per mm.
    pub kn_per_mm: f64,
    /// Openings in it: from, to and the head above the floor.
    pub heads: Vec<(i64, i64, i64)>,
}

/// One step of a line between two neighbouring lines across it, and the cells on its
/// lower and its upper side.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Step {
    pub lo: i64,
    pub hi: i64,
    pub low: usize,
    pub high: usize,
}

pub(crate) struct Map<'a> {
    pub p: &'a Project,
    /// From the lowest up.
    pub levels: Vec<&'a Level>,
    pub ras: Raster,
    /// The room over each cell of each storey, by its index in the model.
    pub rooms: Vec<Vec<Option<usize>>>,
    /// The air of a room two storeys high, by the storey its floor would be of.
    pub air: Vec<Mask>,
    pub walls: Vec<Vec<WallRun>>,
    /// The facings that stand by themselves, kN per mm, by the floor they come down to: the
    /// first is the foundation, the last the roof over the highest storey (PR 4.9).
    pub facings: Vec<Vec<(Seg, f64)>>,
    /// How much lower than its storey the slab over each cell of it lies: under a terrace on the
    /// roof of the storey below, with nothing over it (PR 5.7).
    pub sky: Vec<Vec<Option<i64>>>,
    /// The openings of the stairs that come up to each storey.
    pub wells: Vec<Vec<Rect>>,
    pub frame: Frame,
    pub nodes: BTreeSet<(i64, i64)>,
}

/// What hangs on the core of a wall outside, kg by the square metre of its face between its ends:
/// insulation, render, boards and solar panels with their frame. At the corners of the house they
/// go past the ends, the more the farther out they are, and that lies on the wall too.
pub(crate) fn hung_kg_m2(p: &Project, w: &Wall, t: &WallType) -> f64 {
    let hung = t.outside_at().into_iter().filter(|(l, _)| !l.stands);
    hung.filter_map(|(l, out)| {
        let id = l.material.as_ref()?;
        let m = p.lib.materials.iter().find(|m| &m.id == id)?;
        let past = |last: bool| past(&p.arch.walls, w, last, out);
        let whole = 1.0 + (past(false) + past(true)) / w.length().max(1.0);
        Some(m.density_kg_m3.0 * l.thickness_mm.0 as f64 / 1000.0 * whole)
    })
    .sum()
}

impl<'a> Map<'a> {
    /// `None` for a project without rooms.
    pub fn new(p: &'a Project) -> Option<Map<'a>> {
        let mut levels: Vec<&Level> = p.levels.iter().collect();
        levels.sort_by(|a, b| {
            (a.elevation_mm.0, a.id.as_str()).cmp(&(b.elevation_mm.0, b.id.as_str()))
        });
        let at = |id: &str| levels.iter().position(|l| l.id.as_str() == id);
        let polys: Vec<Poly> = p.arch.spaces.iter().map(|s| poly(&s.contour)).collect();
        if polys.is_empty() || levels.is_empty() {
            return None;
        }
        // Every axis and every edge of a stair cuts the plan too; the axes only where they
        // pass the house.
        let mut cuts: Vec<Pt> = Vec::new();
        let first = polys[0].points()[0];
        for g in &p.grid {
            cuts.push(match g.dir {
                GridDir::X => Pt::new(g.pos_mm.0, first.y),
                GridDir::Y => Pt::new(first.x, g.pos_mm.0),
            });
        }
        let well = |s: &sikkatu_model::Stair| {
            let (a, b) = (s.rect.min, s.rect.max);
            Rect::new(a.0 .0, a.1 .0, b.0 .0, b.1 .0)
        };
        for s in &p.arch.stairs {
            let r = well(s);
            cuts.push(Pt::new(r.x0, r.y0));
            cuts.push(Pt::new(r.x1, r.y1));
        }
        // The edges of a flat roof: its slab goes out to them.
        for r in p.arch.roofs.iter().filter(|r| r.kind == RoofKind::Flat) {
            for q in r.planes.iter().flat_map(|q| &q.points) {
                cuts.push(Pt::new(q.0 .0, q.1 .0));
            }
        }
        let refs: Vec<&Poly> = polys.iter().collect();
        let ras = Raster::new(&refs, &cuts);
        let n = levels.len();
        let mut rooms = vec![vec![None; ras.empty().len()]; n];
        for (i, s) in p.arch.spaces.iter().enumerate() {
            let Some(l) = at(s.level.as_str()) else {
                continue;
            };
            for (cell, on) in ras.mask(&polys[i]).iter().enumerate() {
                if *on && rooms[l][cell].is_none() {
                    rooms[l][cell] = Some(i);
                }
            }
        }
        // The storey above a room two storeys high has no room over part of it.
        let high: Vec<bool> = p
            .arch
            .spaces
            .iter()
            .map(|s| {
                p.brief
                    .program
                    .iter()
                    .any(|r| r.id == s.id && r.double_height.as_ref().is_some_and(|d| d.value))
            })
            .collect();
        let air = (0..n)
            .map(|l| {
                (0..rooms[l].len())
                    .map(|c| {
                        l > 0
                            && rooms[l][c].is_none()
                            && rooms[l - 1][c].is_some_and(|i: usize| high[i])
                    })
                    .collect()
            })
            .collect();
        let mut walls: Vec<Vec<WallRun>> = vec![Vec::new(); n];
        for w in &p.arch.walls {
            let Some(l) = at(w.level.as_str()) else {
                continue;
            };
            let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
            if (a.0 == b.0) == (a.1 == b.1) {
                continue;
            }
            let seg = Seg::between(a, b);
            let kind = p.lib.wall_types.iter().find(|t| t.id == w.wall_type);
            let thickness_mm = kind.map_or(0, |t| t.thickness_mm.0);
            let density = kind
                .and_then(|t| p.lib.materials.iter().find(|m| m.id == t.material))
                .map_or(0.0, |m| m.density_kg_m3.0);
            // Under its top, straight from bend to bend.
            let top = w.top();
            let under = |q: &[(f64, f64)]| (q[0].1 + q[1].1) / 2.0 * (q[1].0 - q[0].0);
            let mut face: f64 = top.windows(2).map(under).sum();
            let mut open = 0.0;
            let mut heads = Vec::new();
            for o in p.arch.openings.iter().filter(|o| o.host == w.id) {
                let hole = (o.width_mm.0 * (o.head_mm.0 - o.sill_mm.0)) as f64;
                face -= hole;
                open += hole;
                let from = if a <= b {
                    seg.lo + o.offset_mm.0
                } else {
                    seg.hi - o.offset_mm.0 - o.width_mm.0
                };
                heads.push((from, from + o.width_mm.0, o.head_mm.0));
            }
            let hung = kind.map_or(0.0, |t| hung_kg_m2(p, w, t));
            let kg_mm2 = thickness_mm as f64 * 1e-9 * density + hung * 1e-6;
            let kn = face.max(0.0) * kg_mm2 * G / 1000.0
                + open * 1e-6 * sikkatu_norms::weights::weights().opening.kpa();
            walls[l].push(WallRun {
                seg,
                external: w.external,
                thickness_mm,
                full: w.least_height() >= levels[l].height_mm,
                kn_per_mm: kn / seg.span() as f64,
                heads,
            });
        }
        let mut facings: Vec<Vec<(Seg, f64)>> = vec![Vec::new(); n + 1];
        let owned: Vec<Level> = levels.iter().map(|l| (*l).clone()).collect();
        for r in crate::facings::rests(p, &owned) {
            let w = p.arch.walls.iter().find(|w| w.id.as_str() == r.wall);
            let Some(w) = w else { continue };
            // Even along the whole wall: this is the first estimate.
            let seg = Seg::between((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
            let kn: f64 = r.runs.iter().map(|run| run.kn()).sum();
            facings[r.floor].push((seg, kn / seg.span() as f64));
        }
        let wells = (0..n)
            .map(|l| {
                p.arch
                    .stairs
                    .iter()
                    .filter(|s| at(s.to.as_str()) == Some(l))
                    .map(well)
                    .collect()
            })
            .collect();
        let drops: Vec<Option<i64>> = p
            .arch
            .spaces
            .iter()
            .map(|s| Some(sikkatu_model::terrace::drop_mm(s, s.open_sky.as_ref()?)))
            .collect();
        let sky = rooms.iter().map(|on| {
            let of = |c: &Option<usize>| c.and_then(|i| drops[i]);
            on.iter().map(of).collect()
        });
        let sky = sky.collect();
        let frame = light_frame(&p.levels, &p.grid, &p.arch, &frame_rules());
        let nodes = frame.columns.iter().copied().collect();
        Some(Map {
            p,
            levels,
            ras,
            rooms,
            air,
            walls,
            facings,
            sky,
            wells,
            frame,
            nodes,
        })
    }

    /// The top of storey `l`.
    pub fn top(&self, l: usize) -> i64 {
        self.levels[l].elevation_mm.0 + self.levels[l].height_mm.0
    }

    /// Whether storey `l` lies over cell `c`: a room of it or the air of one below.
    pub fn covers(&self, l: usize, c: usize) -> bool {
        self.rooms[l][c].is_some() || self.air[l][c]
    }

    /// Whether storey `l` over cell `c` has a roof or a storey over it: all that lies over the cell
    /// but the terraces on the roof of the storey below.
    pub fn covered(&self, l: usize, c: usize) -> bool {
        self.covers(l, c) && self.sky[l][c].is_none()
    }

    /// How much lower than the floor of storey `l` what lies on all of `cells` is: nothing where one
    /// of them is a room, or nothing of the storey lies there.
    pub fn low(&self, l: usize, cells: &[usize]) -> i64 {
        let Some(sky) = self.sky.get(l) else { return 0 };
        let on = cells.iter().filter(|&&c| self.covers(l, c));
        let all: Option<Vec<i64>> = on.map(|&c| sky[c]).collect();
        all.and_then(|v| v.into_iter().min()).unwrap_or(0)
    }

    /// Whether stair `i` comes up to storey `l` through cell `c`.
    pub fn up_through(&self, l: usize, i: usize, c: usize) -> bool {
        let s = &self.p.arch.stairs[i];
        let (a, b) = (s.rect.min, s.rect.max);
        self.levels.get(l).is_some_and(|x| x.id == s.to)
            && Rect::new(a.0 .0, a.1 .0, b.0 .0, b.1 .0).contains_rect(&self.ras.cell(c))
    }

    /// The steps of a stretch between the lines across it.
    pub fn steps(&self, s: &Seg) -> Vec<Step> {
        let (nx, _) = self.ras.dims();
        let (along, across) = if s.along_x {
            (self.ras.xs(), self.ras.ys())
        } else {
            (self.ras.ys(), self.ras.xs())
        };
        let Ok(q) = across.binary_search(&s.pos) else {
            return Vec::new();
        };
        let cell = |t: usize, q: usize| if s.along_x { q * nx + t } else { t * nx + q };
        let a = along.partition_point(|&v| v < s.lo);
        let b = along.partition_point(|&v| v < s.hi);
        if q == 0 || q + 1 >= across.len() {
            return Vec::new();
        }
        (a..b)
            .map(|t| Step {
                lo: along[t],
                hi: along[t + 1],
                low: cell(t, q - 1),
                high: cell(t, q),
            })
            .collect()
    }

    /// The step of the line of `s` next to `t` on its upper or lower side.
    pub fn next_step(&self, s: &Seg, t: i64, up: bool) -> Option<Step> {
        let along = if s.along_x {
            self.ras.xs()
        } else {
            self.ras.ys()
        };
        let i = along.binary_search(&t).ok()?;
        let (lo, hi) = if up {
            (t, *along.get(i + 1)?)
        } else {
            (along[i.checked_sub(1)?], t)
        };
        self.steps(&Seg { lo, hi, ..*s }).first().copied()
    }

    /// The walls of storey `l` along any part of `s`.
    pub fn walls_on<'b>(&'b self, l: usize, s: &'b Seg) -> impl Iterator<Item = &'b WallRun> + 'b {
        self.walls[l]
            .iter()
            .filter(move |w| w.seg.shared(s).is_some())
    }
}
