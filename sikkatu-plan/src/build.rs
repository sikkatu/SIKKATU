// SPDX-License-Identifier: AGPL-3.0-or-later
//! From rooms in rectangles to the blocks of the model: storeys, the grid, the walls
//! with their types and the rooms with their net areas.
//!
//! Walls go along the sides of the rooms, one wall where the rooms on its two sides
//! stay the same: a partition between two closed rooms, an outside wall between a closed
//! room and the outside or an open room (a terrace, a carport), no wall between an open
//! room and the outside or another open room (the open sides of a terrace or a carport),
//! and none between the room of a stair and a room one passes through (a hall, a
//! corridor, a living or dining room): the stair opens into it. An outside wall runs
//! counterclockwise seen from above, so its first layer, on the right of its axis, is
//! the outer one (`offset_mm` of openings counts from its `a`). The net area of a room
//! is its rectangle less the strips of the walls around it, counted in cells: the rooms
//! of a storey and its walls add up to its outline to the mm². The grid is every line
//! of a wall, of an open room and of the outline.

use std::collections::BTreeMap;

use sikkatu_geom::ortho::{minus, or, Raster, Rect};
use sikkatu_geom::Poly;
use sikkatu_model::program::plan_rules;
use sikkatu_model::units::{Mm, Real, Xy};
use sikkatu_model::{
    content_hash, Arch, GrdId, GridAxis, GridDir, Level, LvlId, MatId, Material, MaterialKind,
    Project, Space, WalId, Wall, WallType, WtpId,
};
use sikkatu_verify::plan::{fill, plan_texts};

use crate::zoning::Program;

/// Rooms of every storey in their rectangles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub fp: Rect,
    /// Per storey, lowest first: (room, rectangle).
    pub levels: Vec<Vec<(usize, Rect)>>,
}

/// The blocks a variant brings.
#[derive(Clone, Debug)]
pub struct Built {
    pub levels: Vec<Level>,
    pub grid: Vec<GridAxis>,
    pub materials: Vec<Material>,
    pub wall_types: Vec<WallType>,
    pub arch: Arch,
}

impl Built {
    /// `p` with these blocks in place of its own: what the check `plan` reads.
    pub fn project(&self, p: &Project) -> Project {
        let mut q = p.clone();
        q.levels = self.levels.clone();
        q.grid = self.grid.clone();
        q.lib.materials.extend(self.materials.iter().cloned());
        q.lib.wall_types.extend(self.wall_types.iter().cloned());
        q.arch = self.arch.clone();
        q.normalize();
        q
    }
}

fn next(p: &Project, prefix: &str) -> u64 {
    p.meta.next_id.get(prefix).copied().unwrap_or(1).max(1)
}

/// A wall before its id: level, ends, outside or not, and for an outside wall whether
/// the inside lies on the high side of its line.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Seg {
    level: usize,
    along_x: bool,
    pos: i64,
    lo: i64,
    hi: i64,
    external: bool,
    inside_high: bool,
}

/// What lies on each side of a stretch of a line: a room or the outside.
type Sides = (Option<usize>, Option<usize>);

/// What stands between two rooms, or a room and the outside.
pub struct Between<'a> {
    /// A terrace or a carport: no outside walls.
    pub open: &'a dyn Fn(usize) -> bool,
    /// Two rooms with no wall between them (a stair and a room one passes through).
    pub merged: &'a dyn Fn(usize, usize) -> bool,
}

fn segments(level: usize, rooms: &[(usize, Rect)], by: &Between) -> Vec<Seg> {
    let open = by.open;
    let mut out = Vec::new();
    for along_x in [true, false] {
        // Line position -> (lo, hi, room, room lies on the high side of the line).
        let mut lines: BTreeMap<i64, Vec<(i64, i64, usize, bool)>> = BTreeMap::new();
        for &(i, r) in rooms {
            if along_x {
                lines.entry(r.y0).or_default().push((r.x0, r.x1, i, true));
                lines.entry(r.y1).or_default().push((r.x0, r.x1, i, false));
            } else {
                lines.entry(r.x0).or_default().push((r.y0, r.y1, i, true));
                lines.entry(r.x1).or_default().push((r.y0, r.y1, i, false));
            }
        }
        for (&pos, sides) in &lines {
            let mut cuts: Vec<i64> = sides.iter().flat_map(|s| [s.0, s.1]).collect();
            cuts.sort_unstable();
            cuts.dedup();
            let mut run: Option<(i64, i64, Sides)> = None;
            let flush = |run: &mut Option<(i64, i64, Sides)>, out: &mut Vec<Seg>| {
                if let Some((lo, hi, (low, high))) = run.take() {
                    // (outside or not, the inside on the high side)
                    let kind = match (low, high) {
                        (Some(a), Some(b)) => match (open(a), open(b)) {
                            (false, false) => (!(by.merged)(a, b)).then_some((false, true)),
                            (true, true) => None,
                            (false, true) => Some((true, false)),
                            (true, false) => Some((true, true)),
                        },
                        (Some(a), None) => (!open(a)).then_some((true, false)),
                        (None, Some(a)) => (!open(a)).then_some((true, true)),
                        (None, None) => None,
                    };
                    if let Some((external, inside_high)) = kind {
                        out.push(Seg {
                            level,
                            along_x,
                            pos,
                            lo,
                            hi,
                            external,
                            inside_high,
                        });
                    }
                }
            };
            for w in cuts.windows(2) {
                let (a, b) = (w[0], w[1]);
                let side = |high: bool| {
                    sides
                        .iter()
                        .find(|s| s.3 == high && s.0 <= a && b <= s.1)
                        .map(|s| s.2)
                };
                // The room below a line has its top side on it (`high` false).
                let here: Sides = (side(false), side(true));
                match &mut run {
                    Some((_, hi, s)) if *hi == a && *s == here => *hi = b,
                    _ => {
                        flush(&mut run, &mut out);
                        if here != (None, None) {
                            run = Some((a, b, here));
                        }
                    }
                }
            }
            flush(&mut run, &mut out);
        }
    }
    out
}

/// The net area (mm²) and the net width and depth of each room of one storey, exactly as
/// the walls the storey gets leave them: the area less the strips of the walls, each
/// side less half the thickest wall along it.
pub fn level_nets(prog: &Program, level: usize, rooms: &[(usize, Rect)]) -> Vec<(i128, i64, i64)> {
    let rules = plan_rules();
    let (ext_t, int_t) = (rules.wall_external_mm, rules.wall_internal_mm);
    let open = |i: usize| prog.rooms[i].open;
    let merged = |a: usize, b: usize| prog.merged(a, b);
    let segs = segments(
        level,
        rooms,
        &Between {
            open: &open,
            merged: &merged,
        },
    );
    let strips: Vec<Poly> = segs
        .iter()
        .map(|s| {
            let h = if s.external { ext_t / 2 } else { int_t / 2 };
            if s.along_x {
                Rect::new(s.lo, s.pos - h, s.hi, s.pos + h).poly()
            } else {
                Rect::new(s.pos - h, s.lo, s.pos + h, s.hi).poly()
            }
        })
        .collect();
    let room_polys: Vec<Poly> = rooms.iter().map(|(_, r)| r.poly()).collect();
    let refs: Vec<&Poly> = strips.iter().chain(room_polys.iter()).collect();
    let ras = Raster::new(&refs, &[]);
    let mut walled = ras.empty();
    for s in &strips {
        walled = or(&walled, &ras.mask(s));
    }
    let half = |along_x: bool, pos: i64, lo: i64, hi: i64| -> i64 {
        segs.iter()
            .filter(|s| s.along_x == along_x && s.pos == pos && s.lo < hi && lo < s.hi)
            .map(|s| if s.external { ext_t / 2 } else { int_t / 2 })
            .max()
            .unwrap_or(0)
    };
    rooms
        .iter()
        .zip(&room_polys)
        .map(|(&(_, r), rp)| {
            let net = ras.area(&minus(&ras.mask(rp), &walled));
            let w = r.width() - half(false, r.x0, r.y0, r.y1) - half(false, r.x1, r.y0, r.y1);
            let d = r.height() - half(true, r.y0, r.x0, r.x1) - half(true, r.y1, r.x0, r.x1);
            (net, w, d)
        })
        .collect()
}

/// Whether every room of one storey keeps its area, its width and (the stair) its
/// stair by the exact walls.
pub fn level_holds(
    prog: &Program,
    level: usize,
    rooms: &[(usize, Rect)],
    shapes: &sikkatu_model::program::StairShapes,
) -> bool {
    level_nets(prog, level, rooms)
        .iter()
        .zip(rooms)
        .all(|(&(net, w, d), &(i, _))| {
            let r = &prog.rooms[i];
            let a = net as f64 / 1e6;
            a >= r.min - 1e-9
                && a <= r.max + 1e-9
                && w.min(d) >= r.min_w
                && (r.kind != sikkatu_model::RoomKind::Stair || shapes.fits(w, d))
        })
}

fn axis_label(letters: &[String], i: usize) -> String {
    let n = letters.len().max(1);
    let base = letters.get(i % n).cloned().unwrap_or_default();
    if i < n {
        base
    } else {
        format!("{base}{}", i / n)
    }
}

/// The blocks of `lay` for the project `p` and its rooms `prog`.
pub fn build(p: &Project, prog: &Program, lay: &Layout, russian: bool) -> Built {
    let rules = plan_rules();
    let t = plan_texts();
    let n = prog.levels;
    // Storeys: the model's own when it has as many, else new ones.
    let mut own: Vec<&Level> = p.levels.iter().collect();
    own.sort_by(|a, b| a.elevation_mm.cmp(&b.elevation_mm).then(a.id.cmp(&b.id)));
    let levels: Vec<Level> = if own.len() == n {
        own.into_iter().cloned().collect()
    } else {
        let first = next(p, "lvl");
        let h = rules.storey_height_mm;
        (0..n)
            .map(|i| Level {
                id: LvlId::new(first + i as u64),
                name: if russian {
                    fill(&t.level_name, &[("n", (i + 1).to_string())])
                } else {
                    format!("Level {}", i + 1)
                },
                elevation_mm: Mm(i as i64 * h),
                height_mm: Mm(h),
                origin: None,
            })
            .collect()
    };
    let mat = MatId::new(next(p, "mat"));
    let (ext_t, int_t) = (rules.wall_external_mm, rules.wall_internal_mm);
    let wtp0 = next(p, "wtp");
    let (ext_id, int_id) = (WtpId::new(wtp0), WtpId::new(wtp0 + 1));
    let materials = vec![Material {
        id: mat.clone(),
        kind: MaterialKind::Masonry,
        grade: if russian {
            t.masonry.clone()
        } else {
            "Masonry".into()
        },
        norm_class: "masonry".into(),
        density_kg_m3: Real(1200.0),
        origin: None,
    }];
    let name = |tpl: &str, en: &str, th: i64| {
        if russian {
            fill(tpl, &[("t", th.to_string())])
        } else {
            format!("{en} {th}")
        }
    };
    let wall_types = vec![
        WallType {
            id: ext_id.clone(),
            name: name(&t.wall_external, "External wall", ext_t),
            thickness_mm: Mm(ext_t),
            material: mat.clone(),
            infill_gap: false,
            origin: None,
        },
        WallType {
            id: int_id.clone(),
            name: name(&t.wall_internal, "Partition", int_t),
            thickness_mm: Mm(int_t),
            material: mat,
            infill_gap: false,
            origin: None,
        },
    ];
    let open = |i: usize| prog.rooms[i].open;
    let merged = |a: usize, b: usize| prog.merged(a, b);
    let by = Between {
        open: &open,
        merged: &merged,
    };
    let mut segs: Vec<Seg> = Vec::new();
    for (l, rooms) in lay.levels.iter().enumerate() {
        segs.extend(segments(l, rooms, &by));
    }
    segs.sort();
    let wal0 = next(p, "wal");
    let walls: Vec<Wall> = segs
        .iter()
        .enumerate()
        .map(|(k, s)| {
            // Counterclockwise for an outside wall: the inside on its left. Along x the
            // left of +x is high; along y the left of +y is low.
            let forward = if !s.external {
                true
            } else if s.along_x {
                s.inside_high
            } else {
                !s.inside_high
            };
            let (lo, hi) = if s.along_x {
                (Xy::new(s.lo, s.pos), Xy::new(s.hi, s.pos))
            } else {
                (Xy::new(s.pos, s.lo), Xy::new(s.pos, s.hi))
            };
            let (a, b) = if forward { (lo, hi) } else { (hi, lo) };
            Wall {
                id: WalId::new(wal0 + k as u64),
                level: levels[s.level].id.clone(),
                a,
                b,
                wall_type: if s.external {
                    ext_id.clone()
                } else {
                    int_id.clone()
                },
                height_mm: levels[s.level].height_mm,
                height_b_mm: None,
                external: s.external,
                load_bearing: false,
                origin: None,
            }
        })
        .collect();
    // The grid: every line of a wall, of an open room and of the outline.
    let fp = lay.fp;
    let mut xs: Vec<i64> = vec![fp.x0, fp.x1];
    let mut ys: Vec<i64> = vec![fp.y0, fp.y1];
    for s in &segs {
        if s.along_x {
            ys.push(s.pos);
        } else {
            xs.push(s.pos);
        }
    }
    for rooms in &lay.levels {
        for &(i, r) in rooms {
            if open(i) {
                xs.extend([r.x0, r.x1]);
                ys.extend([r.y0, r.y1]);
            }
        }
    }
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    let grd0 = next(p, "grd");
    let mut grid = Vec::new();
    for (k, &x) in xs.iter().enumerate() {
        grid.push(GridAxis {
            id: GrdId::new(grd0 + grid.len() as u64),
            dir: GridDir::X,
            pos_mm: Mm(x),
            label: (k + 1).to_string(),
            from_mm: Mm(fp.y0),
            to_mm: Mm(fp.y1),
            origin: None,
        });
    }
    for (k, &y) in ys.iter().enumerate() {
        grid.push(GridAxis {
            id: GrdId::new(grd0 + grid.len() as u64),
            dir: GridDir::Y,
            pos_mm: Mm(y),
            label: axis_label(&t.axis_letters, k),
            from_mm: Mm(fp.x0),
            to_mm: Mm(fp.x1),
            origin: None,
        });
    }
    // Rooms with their net areas.
    let mut spaces = Vec::new();
    for (l, rooms) in lay.levels.iter().enumerate() {
        let strips: Vec<Poly> = segs
            .iter()
            .filter(|s| s.level == l)
            .map(|s| {
                let h = if s.external { ext_t / 2 } else { int_t / 2 };
                if s.along_x {
                    Rect::new(s.lo, s.pos - h, s.hi, s.pos + h).poly()
                } else {
                    Rect::new(s.pos - h, s.lo, s.pos + h, s.hi).poly()
                }
            })
            .collect();
        let room_polys: Vec<Poly> = rooms.iter().map(|(_, r)| r.poly()).collect();
        let refs: Vec<&Poly> = strips.iter().chain(room_polys.iter()).collect();
        let ras = Raster::new(&refs, &[]);
        let mut walled = ras.empty();
        for s in &strips {
            walled = or(&walled, &ras.mask(s));
        }
        for (&(i, r), rp) in rooms.iter().zip(&room_polys) {
            let room = &prog.rooms[i];
            let net = ras.area(&minus(&ras.mask(rp), &walled));
            // Sides 0..3 of the contour: south, east, north, west. A side is open when
            // no wall of the storey runs along any part of it.
            let walled_side = |along_x: bool, pos: i64, lo: i64, hi: i64| {
                segs.iter().any(|s| {
                    s.level == l && s.along_x == along_x && s.pos == pos && s.lo < hi && lo < s.hi
                })
            };
            let mut open_sides = Vec::new();
            for (k, (along_x, pos, lo, hi)) in [
                (true, r.y0, r.x0, r.x1),
                (false, r.x1, r.y0, r.y1),
                (true, r.y1, r.x0, r.x1),
                (false, r.x0, r.y0, r.y1),
            ]
            .into_iter()
            .enumerate()
            {
                if !walled_side(along_x, pos, lo, hi) {
                    open_sides.push(k as u32);
                }
            }
            spaces.push(Space {
                id: room.id.clone(),
                level: levels[l].id.clone(),
                kind: room.kind,
                name: room.name.clone(),
                contour: vec![
                    Xy::new(r.x0, r.y0),
                    Xy::new(r.x1, r.y0),
                    Xy::new(r.x1, r.y1),
                    Xy::new(r.x0, r.y1),
                ],
                net_area_m2: Real(net as f64 / 1e6),
                open_sides,
                origin: None,
            });
        }
    }
    let mut arch = Arch {
        derived_from: content_hash(&p.brief).ok(),
        spaces,
        walls,
        ..Arch::default()
    };
    arch.spaces.sort_by(|a, b| a.id.cmp(&b.id));
    Built {
        levels,
        grid,
        materials,
        wall_types,
        arch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walls_between_rooms_and_around_them() {
        // Two closed rooms side by side and a carport at the east.
        let rooms = vec![
            (0, Rect::new(0, 0, 4000, 5000)),
            (1, Rect::new(4000, 0, 8000, 5000)),
            (2, Rect::new(8000, 0, 11000, 5000)),
        ];
        let open = |i: usize| i == 2;
        let merged = |_: usize, _: usize| false;
        let segs = segments(
            0,
            &rooms,
            &Between {
                open: &open,
                merged: &merged,
            },
        );
        let walls: Vec<(bool, i64, i64, i64, bool)> = segs
            .iter()
            .map(|s| (s.along_x, s.pos, s.lo, s.hi, s.external))
            .collect();
        // South and north: outside walls along the two closed rooms, split where the
        // rooms change; none along the carport.
        assert!(walls.contains(&(true, 0, 0, 4000, true)));
        assert!(walls.contains(&(true, 0, 4000, 8000, true)));
        assert!(!walls.iter().any(|w| w.0 && w.2 >= 8000));
        // A partition between the rooms, an outside wall towards the carport.
        assert!(walls.contains(&(false, 4000, 0, 5000, false)));
        assert!(walls.contains(&(false, 8000, 0, 5000, true)));
        assert!(!walls.iter().any(|w| !w.0 && w.1 == 11000));
        assert_eq!(walls.len(), 7);
        assert_eq!(axis_label(&["A".to_string(), "B".to_string()], 3), "B1");
    }
}
