// SPDX-License-Identifier: AGPL-3.0-or-later
//! From rooms in rectangles (the generator) or in orthogonal contours (the plan from a
//! sketch) to the blocks of the model: storeys, the grid, the walls with their types and
//! the rooms with their net areas.
//!
//! Walls go along the sides of the rooms, one wall where the rooms on its two sides
//! stay the same: a partition between two closed rooms, an outside wall between a closed
//! room and the outside or an open room (a terrace, a carport), no wall between an open
//! room and the outside or another open room (the open sides of a terrace or a carport),
//! and none between the room of a stair and a room one passes through (a hall, a
//! corridor, a living or dining room): the stair opens into it. An outside wall runs
//! counterclockwise seen from above, so its first layer, on the right of its axis, is
//! the outer one (`offset_mm` of openings counts from its `a`). The open sides of a terrace on the
//! roof of the storey below have a parapet, an outside wall of concrete (PR 5.7). The net area of a room
//! is its rectangle less the strips of the walls around it, counted in cells: the rooms
//! of a storey and its walls add up to its outline to the mm². The grid is every line
//! of a wall, of an open room and of the outline.

use std::collections::BTreeMap;

use sikkatu_geom::ortho::{minus, or, Raster, Rect};
use sikkatu_geom::Poly;
use sikkatu_model::program::plan_rules;
use sikkatu_model::units::{Mm, Real, Xy};
use sikkatu_model::{
    Arch, GrdId, GridAxis, GridDir, Level, LvlId, Material, Project, Space, WalId, Wall, WallType,
    WtpId,
};
use sikkatu_verify::plan::{fill, plan_texts};

use crate::zoning::Program;

/// Rooms of every storey in their rectangles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub fp: Rect,
    /// The corner cut out of an L-shaped house.
    pub notch: Option<Rect>,
    /// Per storey, lowest first: (room, rectangle).
    pub levels: Vec<Vec<(usize, Rect)>>,
    /// The openings in the floors over rooms two storeys high: (opening of the program,
    /// its storey, contour). Walls go round them, no room (PR 3.15).
    pub voids: Vec<(usize, usize, Vec<Xy>)>,
    /// The contours of the rooms that go on past their rectangles: a hall with a gallery
    /// in the opening beside it (PR 3.16, [`mod@crate::light`]).
    pub grown: BTreeMap<usize, Vec<Xy>>,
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
/// the inside lies on the high side of its line. The edits draw the walls of a storey
/// the same way (PR 3.14).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Seg {
    pub(crate) level: usize,
    pub(crate) along_x: bool,
    pub(crate) pos: i64,
    pub(crate) lo: i64,
    pub(crate) hi: i64,
    pub(crate) external: bool,
    pub(crate) inside_high: bool,
    /// The rooms on the low and the high side of the line (indices of the rooms drawn).
    pub(crate) sides: Sides,
}

impl Seg {
    /// The strip the wall takes of the plan. `half`: how far an outside wall and a partition come
    /// into the rooms from their axes; `out`: how far an outside wall goes on the other side,
    /// where a terrace may be.
    pub(crate) fn strip(&self, half: [i64; 2], out: i64) -> Poly {
        let h = half[usize::from(!self.external)];
        let (low, high) = match (self.external, self.inside_high) {
            (true, true) => (out, h),
            (true, false) => (h, out),
            (false, _) => (h, h),
        };
        if self.along_x {
            Rect::new(self.lo, self.pos - low, self.hi, self.pos + high).poly()
        } else {
            Rect::new(self.pos - low, self.lo, self.pos + high, self.hi).poly()
        }
    }
}

/// What lies on each side of a stretch of a line: a room or the outside.
type Sides = (Option<usize>, Option<usize>);

/// A side of a room on a line: along x or y, the line, its extent, and whether the
/// room lies on the high side of the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub along_x: bool,
    pub pos: i64,
    pub lo: i64,
    pub hi: i64,
    pub inside_high: bool,
}

/// The sides of an orthogonal contour run counterclockwise, in its order (a side that
/// is neither along x nor along y is left out).
pub fn edges_of(contour: &[Xy]) -> Vec<Edge> {
    let pts: Vec<sikkatu_geom::Pt> = contour
        .iter()
        .map(|v| sikkatu_geom::Pt::new(v.0 .0, v.1 .0))
        .collect();
    let ccw = Poly::new(pts.clone()).is_ccw();
    let n = pts.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        // Counterclockwise the room lies on the left of a side: above one run toward +x,
        // left of one run toward +y.
        if a.y == b.y && a.x != b.x {
            let up = b.x > a.x;
            out.push(Edge {
                along_x: true,
                pos: a.y,
                lo: a.x.min(b.x),
                hi: a.x.max(b.x),
                inside_high: up == ccw,
            });
        } else if a.x == b.x && a.y != b.y {
            let up = b.y > a.y;
            out.push(Edge {
                along_x: false,
                pos: a.x,
                lo: a.y.min(b.y),
                hi: a.y.max(b.y),
                inside_high: up != ccw,
            });
        }
    }
    out
}

/// The sides of a rectangle as a counterclockwise contour gives them.
fn rect_edges(r: &Rect) -> Vec<Edge> {
    edges_of(&rect_contour(r))
}

/// The opening in the floor of storey `level` over the rooms two storeys high below it
/// where no room of that storey lies, in rectangles between the lines of their contours
/// (PR 3.15), as few as rows and columns of them make: what the edits draw the walls
/// round, and the roof covers.
pub fn void_cells(p: &Project, level: &LvlId) -> Vec<Rect> {
    let high: Vec<&Space> = sikkatu_verify::plan::double_height(p)
        .into_iter()
        .filter(|(above, _)| above == level)
        .map(|(_, s)| s)
        .collect();
    if high.is_empty() {
        return Vec::new();
    }
    let rooms: Vec<&Space> = p.arch.spaces.iter().filter(|s| &s.level == level).collect();
    let mut xs: Vec<i64> = Vec::new();
    let mut ys: Vec<i64> = Vec::new();
    for s in high.iter().chain(rooms.iter()) {
        for v in &s.contour {
            xs.push(v.0 .0);
            ys.push(v.1 .0);
        }
    }
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    let holds = sikkatu_verify::layout::holds_point;
    let mut out: Vec<Rect> = Vec::new();
    for wy in ys.windows(2) {
        let cy = (wy[0] + wy[1]) / 2;
        for wx in xs.windows(2) {
            let cx = (wx[0] + wx[1]) / 2;
            let open = high.iter().any(|s| holds(&s.contour, cx, cy))
                && !rooms.iter().any(|s| holds(&s.contour, cx, cy));
            if !open {
                continue;
            }
            // Cells side by side in a row make one rectangle.
            match out.last_mut() {
                Some(r) if r.y0 == wy[0] && r.y1 == wy[1] && r.x1 == wx[0] => r.x1 = wx[1],
                _ => out.push(Rect::new(wx[0], wy[0], wx[1], wy[1])),
            }
        }
    }
    // Rows of one width over each other make one too: the line of a wall that ends at the
    // opening would else part the outside wall along it, and a window across that line
    // would refuse every edit of the storey (PR 3.16).
    let mut whole: Vec<Rect> = Vec::new();
    for r in out {
        match whole
            .iter_mut()
            .find(|w| w.x0 == r.x0 && w.x1 == r.x1 && w.y1 == r.y0)
        {
            Some(w) => w.y1 = r.y1,
            None => whole.push(r),
        }
    }
    whole
}

/// The openings of [`void_cells`] as contours: parts that touch make one, an L where a
/// balcony stands in the corner (PR 3.16), so no wall ends where two parts of one opening
/// meet.
pub fn void_contours(p: &Project, level: &LvlId) -> Vec<Vec<Xy>> {
    let mut groups: Vec<Vec<Rect>> = Vec::new();
    let touch = |a: &Rect, b: &Rect| {
        let (x, y) = (
            a.x1.min(b.x1) - a.x0.max(b.x0),
            a.y1.min(b.y1) - a.y0.max(b.y0),
        );
        (x == 0 && y > 0) || (y == 0 && x > 0)
    };
    for r in void_cells(p, level) {
        let (mut on, rest): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|g| g.iter().any(|q| touch(q, &r)));
        let mut one: Vec<Rect> = on.drain(..).flatten().collect();
        one.push(r);
        groups = rest;
        groups.push(one);
    }
    let mut out: Vec<Vec<Xy>> = Vec::new();
    for g in groups {
        let parts: Vec<Vec<Xy>> = g.iter().map(rect_contour).collect();
        let refs: Vec<&[Xy]> = parts.iter().map(Vec::as_slice).collect();
        match crate::sketch::outline_of(&refs) {
            Some(c) => out.push(c),
            // A ring round a room: its parts as they are.
            None => out.extend(parts),
        }
    }
    out
}

/// Between two neighbouring lines of `v` (sorted) farther apart than `hard`, lines at
/// even steps no longer than `soft`, on the lattice `lat` (PR 3.15).
pub(crate) fn span_lines(v: &[i64], soft: i64, hard: i64, lat: i64) -> Vec<i64> {
    let mut more = Vec::new();
    for w in v.windows(2) {
        let gap = w[1] - w[0];
        if gap > hard {
            let parts = (gap + soft - 1) / soft;
            for k in 1..parts {
                let at = w[0] + gap * k / parts;
                more.push((at + lat / 2).div_euclid(lat) * lat);
            }
        }
    }
    more
}

/// A rectangle as a contour: counterclockwise from its lowest left corner.
pub fn rect_contour(r: &Rect) -> Vec<Xy> {
    vec![
        Xy::new(r.x0, r.y0),
        Xy::new(r.x1, r.y0),
        Xy::new(r.x1, r.y1),
        Xy::new(r.x0, r.y1),
    ]
}

/// What stands between two rooms, or a room and the outside.
pub struct Between<'a> {
    /// A terrace or a carport: no outside walls.
    pub open: &'a dyn Fn(usize) -> bool,
    /// A terrace on a roof: a parapet where nothing is beside it.
    pub sky: &'a dyn Fn(usize) -> bool,
    /// Two rooms with no wall between them (a stair and a room one passes through).
    pub merged: &'a dyn Fn(usize, usize) -> bool,
}

fn segments(level: usize, rooms: &[(usize, Rect)], by: &Between) -> Vec<Seg> {
    let edges: Vec<(usize, Vec<Edge>)> = rooms.iter().map(|(i, r)| (*i, rect_edges(r))).collect();
    segments_of(level, &edges, by)
}

/// The walls of one storey from the sides of its rooms.
pub(crate) fn segments_of(level: usize, rooms: &[(usize, Vec<Edge>)], by: &Between) -> Vec<Seg> {
    let open = by.open;
    let mut out = Vec::new();
    for along_x in [true, false] {
        // Line position -> (lo, hi, room, room lies on the high side of the line).
        let mut lines: BTreeMap<i64, Vec<(i64, i64, usize, bool)>> = BTreeMap::new();
        for (i, edges) in rooms {
            for e in edges.iter().filter(|e| e.along_x == along_x) {
                lines
                    .entry(e.pos)
                    .or_default()
                    .push((e.lo, e.hi, *i, e.inside_high));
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
                        (Some(a), None) => (!open(a) || (by.sky)(a)).then_some((true, false)),
                        (None, Some(a)) => (!open(a) || (by.sky)(a)).then_some((true, true)),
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
                            sides: (low, high),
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
    let open = |i: usize| prog.rooms[i].open;
    let merged = |a: usize, b: usize| prog.merged(a, b);
    let segs = segments(
        level,
        rooms,
        &Between {
            open: &open,
            sky: &|_| false,
            merged: &merged,
        },
    );
    let strip = |s: &Seg| s.strip(prog.half, prog.out);
    let strips: Vec<Poly> = segs.iter().map(strip).collect();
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
            .map(|s| prog.half[usize::from(!s.external)])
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

/// A room as the blocks are built from it: its id, kind and name, whether it is open
/// (a terrace, a carport), its storey and its contour by the axes of its walls.
#[derive(Clone, Debug)]
pub struct RoomIn {
    pub id: sikkatu_model::SpcId,
    pub kind: sikkatu_model::RoomKind,
    pub name: String,
    pub open: bool,
    pub level: usize,
    pub contour: Vec<Xy>,
    /// The opening in the floor over a room two storeys high: walls go round it as round
    /// a room, the model gets no room for it (PR 3.15).
    pub void: bool,
    /// A terrace on the roof of the storey below, with nothing over it (PR 5.7).
    pub sky: bool,
}

/// The blocks of `lay` for the project `p` and its rooms `prog`.
pub fn build(p: &Project, prog: &Program, lay: &Layout) -> Built {
    let mut rooms: Vec<RoomIn> = Vec::new();
    let mut index: Vec<usize> = Vec::new();
    for (l, level) in lay.levels.iter().enumerate() {
        for &(i, r) in level {
            let room = &prog.rooms[i];
            rooms.push(RoomIn {
                id: room.id.clone(),
                kind: room.kind,
                name: room.name.clone(),
                open: room.open,
                level: l,
                contour: match lay.grown.get(&i) {
                    Some(c) => c.clone(),
                    None => rect_contour(&r),
                },
                void: false,
                sky: room.sky,
            });
            index.push(i);
        }
    }
    for &(i, l, ref contour) in &lay.voids {
        let room = &prog.rooms[i];
        rooms.push(RoomIn {
            id: room.id.clone(),
            kind: room.kind,
            name: String::new(),
            open: false,
            level: l,
            contour: contour.clone(),
            void: true,
            sky: false,
        });
        index.push(i);
    }
    let merged = |a: usize, b: usize| prog.merged(index[a], index[b]);
    build_rooms(p, prog.levels, &rooms, &lay.fp, &merged)
}

/// Two rooms with no wall between them: a stair and a room one passes through
/// ([`sikkatu_model::program::PlanRules::merged`]).
pub fn merged_kinds(a: sikkatu_model::RoomKind, b: sikkatu_model::RoomKind) -> bool {
    plan_rules().merged(a, b)
}

/// The blocks of `rooms` on `levels` storeys inside the box `fp` of the outline; `merged`
/// says which two rooms (indices into `rooms`) have no wall between them.
pub fn build_rooms(
    p: &Project,
    levels_n: usize,
    rooms: &[RoomIn],
    fp: &Rect,
    merged: &dyn Fn(usize, usize) -> bool,
) -> Built {
    let rules = plan_rules();
    let t = plan_texts();
    let n = levels_n;
    // Storeys: the model's own when it has as many, else new ones.
    let mut own: Vec<&Level> = p.levels.iter().collect();
    own.sort_by(|a, b| a.elevation_mm.cmp(&b.elevation_mm).then(a.id.cmp(&b.id)));
    let levels: Vec<Level> = if own.len() == n {
        own.into_iter().cloned().collect()
    } else {
        let first = next(p, "lvl");
        let h = crate::zoning::storey_height_mm(p);
        (0..n)
            .map(|i| Level {
                id: LvlId::new(first + i as u64),
                name: fill(&t.level_name, &[("n", (i + 1).to_string())]),
                elevation_mm: Mm(i as i64 * h),
                height_mm: Mm(h),
                origin: None,
            })
            .collect()
    };
    // What the walls are made of, as the user has said it or by habit (PR 4.3, PR 4.9).
    let made = sikkatu_model::walls::made(p);
    let half = made.inside_mm();
    let (wtp0, mat0) = (next(p, "wtp"), next(p, "mat"));
    let (ext_id, int_id) = (WtpId::new(wtp0), WtpId::new(wtp0 + 1));
    let (mut materials, mut wall_types) = sikkatu_model::walls::types(p, &made, mat0, wtp0);
    let open = |i: usize| rooms[i].open;
    let sky = |i: usize| rooms[i].sky;
    let by = Between {
        open: &open,
        sky: &sky,
        merged,
    };
    // The parapets of terraces on roofs are of the concrete of the frame (PR 5.7).
    let guard_id = WtpId::new(wtp0 + 2);
    if rooms.iter().any(|r| r.sky) {
        let id = sikkatu_model::MatId::new(mat0 + materials.len() as u64);
        let concrete = sikkatu_struct::frame_concrete(p, id);
        if let Some(outer) = wall_types.first().cloned() {
            let of = concrete.id.clone();
            let ty = sikkatu_model::walls::parapet(&outer, guard_id.clone(), of, None);
            wall_types.push(ty);
        }
        materials.push(concrete);
    }
    // Of an outside wall round a terrace on a roof, and how far such a parapet comes in.
    let parapet = |s: &Seg| {
        let alone = match s.sides {
            (Some(a), None) | (None, Some(a)) => Some(a),
            _ => None,
        };
        s.external && alone.is_some_and(sky)
    };
    let guard_in = wall_types.get(2).map_or(0.0, |t| t.faces()[0]).ceil() as i64;
    let mut segs: Vec<Seg> = Vec::new();
    for l in 0..n {
        let on: Vec<(usize, Vec<Edge>)> = (0..rooms.len())
            .filter(|&i| rooms[i].level == l)
            .map(|i| (i, edges_of(&rooms[i].contour)))
            .collect();
        segs.extend(segments_of(l, &on, &by));
    }
    segs.sort();
    // Where a room one passes through meets the opening over a room two storeys high,
    // the wall is the guard of the gallery (PR 3.15).
    let guard = |s: &Seg| match s.sides {
        (Some(a), Some(b)) => {
            let hub = |i: usize| !rooms[i].void && rules.is_hub(rooms[i].kind);
            (rooms[a].void && hub(b)) || (rooms[b].void && hub(a))
        }
        _ => false,
    };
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
                wall_type: if parapet(s) {
                    guard_id.clone()
                } else if s.external {
                    ext_id.clone()
                } else {
                    int_id.clone()
                },
                height_mm: if parapet(s) {
                    Mm(sikkatu_model::terrace::parapet_top_mm())
                } else if guard(s) {
                    Mm(rules.gallery_guard_mm)
                } else {
                    levels[s.level].height_mm
                },
                height_b_mm: None,
                bends: Vec::new(),
                external: s.external,
                load_bearing: false,
                origin: None,
            }
        })
        .collect();
    // The grid: every line of a wall, of an open room and of the outline.
    let fp = *fp;
    let mut xs: Vec<i64> = vec![fp.x0, fp.x1];
    let mut ys: Vec<i64> = vec![fp.y0, fp.y1];
    for s in &segs {
        if s.along_x {
            ys.push(s.pos);
        } else {
            xs.push(s.pos);
        }
    }
    for (i, r) in rooms.iter().enumerate() {
        if open(i) {
            for e in edges_of(&r.contour) {
                if e.along_x {
                    ys.push(e.pos);
                } else {
                    xs.push(e.pos);
                }
            }
        }
    }
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    // Lines within the spans of the frame: it may set columns there (a large house).
    let fr = sikkatu_model::frame::frame_rules();
    for v in [&mut xs, &mut ys] {
        let more = span_lines(v, fr.span_soft_mm, fr.span_hard_mm, rules.lattice_mm);
        v.extend(more);
        v.sort_unstable();
        v.dedup();
    }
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
    for (l, level) in levels.iter().enumerate().take(n) {
        let strips: Vec<Poly> = segs
            .iter()
            .filter(|s| s.level == l)
            .map(|s| match parapet(s) {
                true => s.strip([guard_in; 2], made.out_mm()),
                false => s.strip(half, made.out_mm()),
            })
            .collect();
        let on: Vec<usize> = (0..rooms.len())
            .filter(|&i| rooms[i].level == l && !rooms[i].void)
            .collect();
        let room_polys: Vec<Poly> = on
            .iter()
            .map(|&i| sikkatu_model::units::poly(&rooms[i].contour))
            .collect();
        let refs: Vec<&Poly> = strips.iter().chain(room_polys.iter()).collect();
        let ras = Raster::new(&refs, &[]);
        let mut walled = ras.empty();
        for s in &strips {
            walled = or(&walled, &ras.mask(s));
        }
        for (&i, rp) in on.iter().zip(&room_polys) {
            let room = &rooms[i];
            let net = ras.area(&minus(&ras.mask(rp), &walled));
            // A side of the contour is open when no wall of the storey runs along any
            // part of it (of a rectangle: south, east, north, west).
            let walled_side = |along_x: bool, pos: i64, lo: i64, hi: i64| {
                segs.iter().any(|s| {
                    s.level == l && s.along_x == along_x && s.pos == pos && s.lo < hi && lo < s.hi
                })
            };
            let mut open_sides = Vec::new();
            let c = &room.contour;
            for k in 0..c.len() {
                let (a, b) = (c[k], c[(k + 1) % c.len()]);
                let (along_x, pos, lo, hi) = if a.1 == b.1 {
                    (true, a.1 .0, a.0 .0.min(b.0 .0), a.0 .0.max(b.0 .0))
                } else {
                    (false, a.0 .0, a.1 .0.min(b.1 .0), a.1 .0.max(b.1 .0))
                };
                if !walled_side(along_x, pos, lo, hi) {
                    open_sides.push(k as u32);
                }
            }
            spaces.push(Space {
                id: room.id.clone(),
                level: level.id.clone(),
                kind: room.kind,
                name: room.name.clone(),
                contour: room.contour.clone(),
                net_area_m2: Real(net as f64 / 1e6),
                open_sides,
                open_sky: room.sky.then(|| crate::terrace::sky(p)),
                origin: None,
            });
        }
    }
    let mut arch = Arch {
        derived_from: sikkatu_model::plan_inputs_hash(p).ok(),
        rooms_from: sikkatu_model::rooms_inputs_hash(p).ok(),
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
                sky: &|_| false,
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

    /// Lines farther apart than the hard limit of a span (7500 mm) get lines between
    /// them, no farther apart than the soft limit (6000 mm), on the lattice.
    #[test]
    fn the_grid_keeps_within_the_spans() {
        assert_eq!(span_lines(&[0, 7500], 6000, 7500, 100), Vec::<i64>::new());
        assert_eq!(span_lines(&[0, 9000], 6000, 7500, 100), vec![4500]);
        assert_eq!(
            span_lines(&[0, 3000, 16000], 6000, 7500, 100),
            vec![7300, 11700]
        );
    }
}
