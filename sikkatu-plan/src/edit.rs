// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local edits of a plan in the model: move a wall, resize a room, swap two rooms. Each
//! changes the model in place and leaves the judging to the transaction of the
//! operation: the checks run after it, and an error the model did not have before rolls
//! it back (`rolled-back`). Several edits judged once after all are `arch.edit_batch`.
//!
//! An edit changes rooms, and the walls follow the rooms (PR 3.14). A move takes a
//! stretch of a line of the lattice across to another line ([`move_line`]): the rooms
//! whose sides lie on the stretch follow it, and a room longer than the stretch gets a
//! jog in its side. A swap gives two rooms each other's place. Then the walls of every
//! storey the edit touched are drawn anew from its rooms by the rule of the generator
//! ([`mod@crate::build`]): a wall between two rooms unless one of them is open or a stair
//! meets a room one passes through, an outside wall round the rooms that are not open.
//! A wall that keeps its line keeps its id, type and height; the piece of a partition
//! that comes to face the outside is an outside wall. Doors and windows keep their place
//! in the world (on the stretch that moved they move across with it) in whatever wall
//! now holds them; one that no wall holds whole refuses the edit
//! (`opening-in-the-way`). The grid gets an axis under every wall and loses the lines
//! nothing stands on, and the roof is fitted again over the highest storey
//! ([`crate::roof::refit`]). A move of a stretch of the outline moves the same stretch
//! of the outline of every storey, so the storeys keep one outline. The net areas and
//! the open sides of the rooms come from the walls ([`refresh`]).

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_model::program::plan_rules;
use sikkatu_model::terrace::{parapet_of, parapet_top_mm};
use sikkatu_model::{
    GrdId, GridAxis, GridDir, Jamb, LvlId, Mm, OpeningKind, Project, Real, RoofKind, RoomKind,
    SpcId, Swing, SwingSide, WalId, Wall, WtpId, Xy,
};
use sikkatu_verify::layout::{room_sides, signed_area2, wall_line, WallLine};
use sikkatu_verify::plan::levels_in_order;

use crate::build::{edges_of, merged_kinds, segments_of, span_lines, void_contours, Between, Edge};

/// Why an edit is not made; the operation answers `bad-args` with the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditError {
    /// The field of the arguments.
    pub path: &'static str,
    pub reason: &'static str,
    /// The element in the way, when one is (an opening no wall would hold whole).
    pub id: Option<String>,
}

fn err(path: &'static str, reason: &'static str) -> EditError {
    EditError {
        path,
        reason,
        id: None,
    }
}

fn in_the_way(path: &'static str, id: &impl ToString) -> EditError {
    EditError {
        path,
        reason: "opening-in-the-way",
        id: Some(id.to_string()),
    }
}

/// The next number of `prefix`, taken.
pub(crate) fn take(p: &mut Project, prefix: &str) -> u64 {
    let n = p.meta.next_id.entry(prefix.to_string()).or_insert(1);
    let v = (*n).max(1);
    *n = v + 1;
    v
}

/// The net area and the open sides of every room of storey `level`, from its walls:
/// the contour less the strips of the walls, counted in cells
/// ([`sikkatu_verify::whole::net_areas`], the check `plan` counts the same way); a side
/// is open where no wall of the storey runs along any part of it.
pub fn refresh(p: &mut Project, level: &LvlId) {
    let walls: Vec<Wall> = p
        .arch
        .walls
        .iter()
        .filter(|w| &w.level == level)
        .cloned()
        .collect();
    for (i, net) in sikkatu_verify::whole::net_areas(p, level) {
        let s = &mut p.arch.spaces[i];
        s.net_area_m2 = Real(net as f64 / 1e6);
        let n = s.contour.len();
        let mut open = Vec::new();
        for k in 0..n {
            let (a, b) = (s.contour[k], s.contour[(k + 1) % n]);
            let walled_side = walls.iter().filter_map(wall_line).any(|l| {
                if a.1 == b.1 && a.0 != b.0 {
                    let (lo, hi) = (a.0 .0.min(b.0 .0), a.0 .0.max(b.0 .0));
                    l.along_x && l.pos == a.1 .0 && l.lo < hi && lo < l.hi
                } else if a.0 == b.0 && a.1 != b.1 {
                    let (lo, hi) = (a.1 .0.min(b.1 .0), a.1 .0.max(b.1 .0));
                    !l.along_x && l.pos == a.0 .0 && l.lo < hi && lo < l.hi
                } else {
                    false
                }
            });
            if !walled_side {
                open.push(k as u32);
            }
        }
        s.open_sides = open;
    }
}

/// Points as (along, across) of a line that is `along_x`.
fn uv(p: Xy, along_x: bool) -> (i64, i64) {
    if along_x {
        (p.0 .0, p.1 .0)
    } else {
        (p.1 .0, p.0 .0)
    }
}

fn xy(u: i64, v: i64, along_x: bool) -> Xy {
    if along_x {
        Xy::new(u, v)
    } else {
        Xy::new(v, u)
    }
}

/// Drops repeated points and points in the middle of a straight run, all round.
fn simplify(mut pts: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    loop {
        let n = pts.len();
        if n < 3 {
            return pts;
        }
        let mut changed = false;
        let mut out: Vec<(i64, i64)> = Vec::with_capacity(n);
        for &p in &pts {
            if out.last() == Some(&p) {
                changed = true;
                continue;
            }
            out.push(p);
        }
        while out.len() > 1 && out.first() == out.last() {
            out.pop();
            changed = true;
        }
        let n = out.len();
        let mut keep: Vec<(i64, i64)> = Vec::with_capacity(n);
        for i in 0..n {
            let (a, b, c) = (out[(i + n - 1) % n], out[i], out[(i + 1) % n]);
            let straight = (a.0 == b.0 && b.0 == c.0) || (a.1 == b.1 && b.1 == c.1);
            if straight {
                changed = true;
            } else {
                keep.push(b);
            }
        }
        pts = keep;
        if !changed {
            return pts;
        }
    }
}

/// The contour with its part on the stretch `[lo, hi]` of the line `across = pos` moved
/// to `across = to`, from its lowest corner, the leftmost of those.
pub fn shift_contour(c: &[Xy], along_x: bool, pos: i64, lo: i64, hi: i64, to: i64) -> Vec<Xy> {
    let pts: Vec<(i64, i64)> = c.iter().map(|&p| uv(p, along_x)).collect();
    let n = pts.len();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        if p.1 == pos && q.1 == pos && p.0 != q.0 {
            let mut cuts = vec![p.0, q.0];
            for t in [lo, hi] {
                if p.0.min(q.0) < t && t < p.0.max(q.0) {
                    cuts.push(t);
                }
            }
            cuts.sort_unstable();
            if q.0 < p.0 {
                cuts.reverse();
            }
            for w in cuts.windows(2) {
                let (s, e) = (w[0], w[1]);
                let moving = s.min(e) >= lo && s.max(e) <= hi;
                let v = if moving { to } else { pos };
                out.push((s, v));
                out.push((e, v));
            }
        } else {
            out.push(p);
            out.push(q);
        }
    }
    let mut c: Vec<Xy> = simplify(out)
        .into_iter()
        .map(|(u, v)| xy(u, v, along_x))
        .collect();
    // The contour starts at its lowest corner, the leftmost of those, as the generator
    // draws a room: a move and the move back give the same contour.
    if let Some(k) = (0..c.len()).min_by_key(|&k| (c[k].1 .0, c[k].0 .0)) {
        c.rotate_left(k);
    }
    c
}

/// A label for a new axis next to `near`: its label with `/k`, the first free `k`.
fn new_label(grid: &[GridAxis], dir: GridDir, near: Option<&GridAxis>) -> String {
    let base = near.map_or_else(|| "0".to_string(), |g| g.label.clone());
    let base = base.split('/').next().unwrap_or("0").to_string();
    for k in 1.. {
        let l = format!("{base}/{k}");
        if !grid.iter().any(|g| g.dir == dir && g.label == l) {
            return l;
        }
    }
    unreachable!()
}

/// Gives the line `across = at` of storey walls a grid axis covering `[lo, hi]`.
fn ensure_axis(p: &mut Project, along_x: bool, at: i64, lo: i64, hi: i64, like: i64) {
    // A wall along x lies on a `dir: y` axis (the line y = pos).
    let dir = if along_x { GridDir::Y } else { GridDir::X };
    if let Some(g) = p.grid.iter_mut().find(|g| g.dir == dir && g.pos_mm.0 == at) {
        g.from_mm = Mm(g.from_mm.0.min(lo));
        g.to_mm = Mm(g.to_mm.0.max(hi));
        return;
    }
    let old = p
        .grid
        .iter()
        .find(|g| g.dir == dir && g.pos_mm.0 == like)
        .cloned();
    let near = p
        .grid
        .iter()
        .filter(|g| g.dir == dir && g.pos_mm.0 < at)
        .max_by_key(|g| g.pos_mm.0)
        .cloned();
    let label = new_label(&p.grid, dir, near.as_ref().or(old.as_ref()));
    let (from, to) = old.map_or((lo, hi), |g| (g.from_mm.0.min(lo), g.to_mm.0.max(hi)));
    let id = GrdId::new(take(p, "grd"));
    p.grid.push(GridAxis {
        id,
        dir,
        pos_mm: Mm(at),
        label,
        from_mm: Mm(from),
        to_mm: Mm(to),
        origin: None,
    });
}

/// Drops the axis of the line `across = at` when nothing lies on it and nothing names
/// it any more.
fn drop_axis_if_unused(p: &mut Project, along_x: bool, at: i64) {
    let dir = if along_x { GridDir::Y } else { GridDir::X };
    let on_wall = p
        .arch
        .walls
        .iter()
        .filter_map(wall_line)
        .any(|l| l.along_x == along_x && l.pos == at);
    let on_room = p.arch.spaces.iter().any(|s| {
        room_sides(&s.contour)
            .iter()
            .any(|sd| sd.along_x == along_x && sd.pos == at)
    });
    if on_wall || on_room {
        return;
    }
    let Some(i) = p.grid.iter().position(|g| g.dir == dir && g.pos_mm.0 == at) else {
        return;
    };
    let id = p.grid[i].id.clone();
    let st = &p.structure;
    let named = st.columns.iter().any(|c| c.node.x == id || c.node.y == id)
        || st
            .beams
            .iter()
            .any(|b| [&b.a.x, &b.a.y, &b.b.x, &b.b.y].contains(&&id));
    if !named {
        p.grid.remove(i);
    }
}

/// What an edit did besides its rooms and walls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// The roof was pitched and is flat now: the outline is no longer a rectangle, and a
    /// pitched roof over such an outline waits for the next part of PR 5.7.
    pub roof_flat: bool,
}

/// The stretch `[lo, hi]` of the line `across = pos` (`along_x`: y = pos) of the storeys
/// `levels` going to `across = to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMove {
    pub levels: Vec<LvlId>,
    pub along_x: bool,
    pub pos: i64,
    pub lo: i64,
    pub hi: i64,
    pub to: i64,
}

/// Moves the stretch of `m`, as the module says; `path` names the argument a refusal
/// points at.
pub fn move_line(p: &mut Project, m: &LineMove, path: &'static str) -> Result<Done, EditError> {
    if m.to == m.pos || m.lo >= m.hi {
        return Ok(Done::default());
    }
    // A wall through the line inside the stretch would be cut: a wall ends on a line it
    // meets.
    for w in p.arch.walls.iter().filter(|w| m.levels.contains(&w.level)) {
        let Some(l) = wall_line(w) else { continue };
        if l.along_x != m.along_x && l.lo < m.pos && m.pos < l.hi && m.lo < l.pos && l.pos < m.hi {
            return Err(err("/id", "wall-crossed"));
        }
    }
    for s in p
        .arch
        .spaces
        .iter_mut()
        .filter(|s| m.levels.contains(&s.level))
    {
        let touches = room_sides(&s.contour)
            .iter()
            .any(|sd| sd.along_x == m.along_x && sd.pos == m.pos && sd.lo < m.hi && m.lo < sd.hi);
        if !touches {
            continue;
        }
        let before = signed_area2(&s.contour);
        let c = shift_contour(&s.contour, m.along_x, m.pos, m.lo, m.hi, m.to);
        let after = signed_area2(&c);
        // A side moved onto or past the one across it turns the room inside out.
        if c.len() < 4 || after == 0 || (after > 0) != (before > 0) {
            return Err(err(path, "room-collapse"));
        }
        s.contour = c;
    }
    redraw(p, &m.levels, Some(m), path)
}

/// Whether the stretch `[lo, hi]` of the line lies on the outline of storey `level`: its
/// rooms touch the stretch from one side only.
fn on_outline(p: &Project, level: &LvlId, along_x: bool, pos: i64, lo: i64, hi: i64) -> bool {
    let mut sides = BTreeSet::new();
    for s in p.arch.spaces.iter().filter(|s| &s.level == level) {
        for sd in room_sides(&s.contour) {
            if sd.along_x == along_x && sd.pos == pos && sd.lo < hi && lo < sd.hi {
                sides.insert(sd.inside_high);
            }
        }
    }
    sides.len() == 1
}

/// Where the line of wall `w` stands once the move `m` is made, for finding it again
/// among the walls drawn anew: on the stretch it moves across; ending on the line inside
/// the stretch, that end follows.
fn after_move(w: &Wall, m: Option<&LineMove>) -> Option<WallLine> {
    let mut l = wall_line(w)?;
    let Some(m) = m.filter(|m| m.levels.contains(&w.level)) else {
        return Some(l);
    };
    if l.along_x == m.along_x {
        if l.pos == m.pos && m.lo <= l.lo && l.hi <= m.hi {
            l.pos = m.to;
        }
    } else if m.lo <= l.pos && l.pos <= m.hi {
        if l.lo == m.pos {
            l.lo = m.to;
        } else if l.hi == m.pos {
            l.hi = m.to;
        }
        if l.lo > l.hi {
            std::mem::swap(&mut l.lo, &mut l.hi);
        }
    }
    Some(l)
}

/// The leaf of a door seen from the other end of its wall: the same swing.
fn turned(s: Swing) -> Swing {
    Swing {
        side: match s.side {
            SwingSide::Left => SwingSide::Right,
            SwingSide::Right => SwingSide::Left,
        },
        hinge: match s.hinge {
            Jamb::A => Jamb::B,
            Jamb::B => Jamb::A,
        },
    }
}

/// Where an opening stands: its storey, its line and its stretch on it, and which way its
/// wall ran.
struct Place {
    index: usize,
    level: LvlId,
    along_x: bool,
    pos: i64,
    s0: i64,
    s1: i64,
    a_low: bool,
}

/// The walls of the storeys `levels` drawn anew from their rooms, the openings put back
/// in them, the grid and the roof made to agree, as the module says.
fn redraw(
    p: &mut Project,
    levels: &[LvlId],
    moved: Option<&LineMove>,
    path: &'static str,
) -> Result<Done, EditError> {
    let rules = plan_rules();
    let old_walls: Vec<Wall> = p
        .arch
        .walls
        .iter()
        .filter(|w| levels.contains(&w.level))
        .cloned()
        .collect();
    // Where each opening of these storeys stands in the world.
    let mut places: Vec<Place> = Vec::new();
    for (index, o) in p.arch.openings.iter().enumerate() {
        let Some(w) = old_walls.iter().find(|w| w.id == o.host) else {
            continue;
        };
        let Some(l) = wall_line(w) else { continue };
        let (s0, s1) = l.span_of(o);
        let mut pos = l.pos;
        if let Some(m) = moved.filter(|m| m.levels.contains(&w.level)) {
            if l.along_x == m.along_x && l.pos == m.pos && s0 < m.hi && m.lo < s1 {
                if m.lo <= s0 && s1 <= m.hi {
                    pos = m.to;
                } else {
                    return Err(in_the_way(path, &o.id));
                }
            }
        }
        places.push(Place {
            index,
            level: w.level.clone(),
            along_x: l.along_x,
            pos,
            s0,
            s1,
            a_low: l.a_low,
        });
    }
    // The parapets of terraces on roofs are outside walls of a type of their own (PR 5.7).
    let guards: BTreeSet<WalId> = p
        .arch
        .walls
        .iter()
        .filter(|w| parapet_of(p, w).is_some())
        .map(|w| w.id.clone())
        .collect();
    let guard_type = p.arch.walls.iter().find(|w| guards.contains(&w.id));
    let guard_type = guard_type.map(|w| w.wall_type.clone());
    // The type of an outside wall and of a partition: one the storey uses, else one the
    // plan uses, else one of the library of the thickness of the rules.
    let mut types: BTreeMap<(bool, LvlId), WtpId> = BTreeMap::new();
    for level in levels {
        for external in [false, true] {
            let used = |on_level: bool| {
                p.arch
                    .walls
                    .iter()
                    .filter(|w| w.external == external && (!on_level || &w.level == level))
                    .filter(|w| !guards.contains(&w.id))
                    .map(|w| w.wall_type.clone())
                    .min()
            };
            let want = if external {
                rules.wall_external_mm
            } else {
                rules.wall_internal_mm
            };
            let t = used(true).or_else(|| used(false)).or_else(|| {
                p.lib
                    .wall_types
                    .iter()
                    .find(|t| t.thickness_mm.0 == want)
                    .or(p.lib.wall_types.first())
                    .map(|t| t.id.clone())
            });
            if let Some(t) = t {
                types.insert((external, level.clone()), t);
            }
        }
    }
    let type_of = |external: bool, level: &LvlId| types.get(&(external, level.clone())).cloned();
    let mut walls: Vec<Wall> = p
        .arch
        .walls
        .iter()
        .filter(|w| !levels.contains(&w.level))
        .cloned()
        .collect();
    let mut fresh: Vec<(LvlId, crate::build::Seg, Mm, bool)> = Vec::new();
    for level in levels {
        let storey_height = p
            .levels
            .iter()
            .find(|l| &l.id == level)
            .map(|l| l.height_mm)
            .ok_or_else(|| err("/id", "ref-unknown"))?;
        let rooms: Vec<&sikkatu_model::Space> =
            p.arch.spaces.iter().filter(|s| &s.level == level).collect();
        let kinds: Vec<RoomKind> = rooms.iter().map(|s| s.kind).collect();
        let mut edges: Vec<(usize, Vec<Edge>)> = rooms
            .iter()
            .enumerate()
            .map(|(i, s)| (i, edges_of(&s.contour)))
            .collect();
        // The opening over a room two storeys high: the walls go round it as round a room
        // (PR 3.15); its parts after the rooms, no wall between them.
        let n = rooms.len();
        for (k, c) in void_contours(p, level).iter().enumerate() {
            edges.push((n + k, edges_of(c)));
        }
        let open = |i: usize| i < n && rules.is_open(kinds[i]);
        let merged = |a: usize, b: usize| {
            if a >= n || b >= n {
                a >= n && b >= n
            } else {
                merged_kinds(kinds[a], kinds[b])
            }
        };
        // Where a room one passes through meets the opening, the wall is the guard of
        // the gallery.
        let guard = |sg: &crate::build::Seg| match sg.sides {
            (Some(a), Some(b)) => {
                let hub = |i: usize| i < n && rules.is_hub(kinds[i]);
                (a >= n && hub(b)) || (b >= n && hub(a))
            }
            _ => false,
        };
        let sky = |i: usize| i < n && rooms[i].open_sky.is_some();
        let parapet = |sg: &crate::build::Seg| {
            let alone = match sg.sides {
                (Some(a), None) | (None, Some(a)) => Some(a),
                _ => None,
            };
            sg.external && alone.is_some_and(sky)
        };
        let height_of = |sg: &crate::build::Seg| {
            if parapet(sg) {
                Mm(parapet_top_mm())
            } else if guard(sg) {
                Mm(rules.gallery_guard_mm)
            } else {
                storey_height
            }
        };
        let segs = segments_of(
            0,
            &edges,
            &Between {
                open: &open,
                sky: &sky,
                merged: &merged,
            },
        );
        let old: Vec<(&Wall, WallLine)> = old_walls
            .iter()
            .filter(|w| &w.level == level)
            .filter_map(|w| Some((w, after_move(w, moved)?)))
            .collect();
        // Each wall drawn anew takes the id of the old wall it shares the most of its
        // line with; each old wall gives its id once.
        let mut pairs: Vec<(i64, &WalId, usize, usize)> = Vec::new();
        for (k, sg) in segs.iter().enumerate() {
            for (j, (w, l)) in old.iter().enumerate() {
                if l.along_x == sg.along_x && l.pos == sg.pos {
                    let common = l.hi.min(sg.hi) - l.lo.max(sg.lo);
                    if common > 0 {
                        pairs.push((common, &w.id, j, k));
                    }
                }
            }
        }
        pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)).then(a.3.cmp(&b.3)));
        let mut of_seg: Vec<Option<usize>> = vec![None; segs.len()];
        let mut taken = vec![false; old.len()];
        for (_, _, j, k) in pairs {
            if of_seg[k].is_none() && !taken[j] {
                of_seg[k] = Some(j);
                taken[j] = true;
            }
        }
        for (k, sg) in segs.iter().enumerate() {
            let (lo, hi) = if sg.along_x {
                (Xy::new(sg.lo, sg.pos), Xy::new(sg.hi, sg.pos))
            } else {
                (Xy::new(sg.pos, sg.lo), Xy::new(sg.pos, sg.hi))
            };
            match of_seg[k] {
                Some(j) => {
                    let (w, l) = &old[j];
                    let mut nw = (*w).clone();
                    // An outside wall runs counterclockwise (the inside on its left); a
                    // partition keeps its way.
                    let forward = if sg.external {
                        if sg.along_x {
                            sg.inside_high
                        } else {
                            !sg.inside_high
                        }
                    } else {
                        wall_line(w).is_none_or(|x| x.a_low)
                    };
                    (nw.a, nw.b) = if forward { (lo, hi) } else { (hi, lo) };
                    let was = guards.contains(&w.id);
                    let same = l.lo == sg.lo
                        && l.hi == sg.hi
                        && w.external == sg.external
                        && was == parapet(sg);
                    if w.external != sg.external || was != parapet(sg) {
                        nw.external = sg.external;
                        let t = match &guard_type {
                            Some(t) if parapet(sg) => Some(t.clone()),
                            _ => type_of(sg.external, level),
                        };
                        if let Some(t) = t {
                            nw.wall_type = t;
                        }
                    }
                    let by_void = matches!(sg.sides, (Some(a), _) if a >= n)
                        || matches!(sg.sides, (_, Some(b)) if b >= n);
                    if !same || wall_line(w).is_none_or(|x| x.pos != sg.pos) || by_void {
                        nw.height_mm = height_of(sg);
                        nw.height_b_mm = None;
                        nw.bends.clear();
                    }
                    walls.push(nw);
                }
                None => fresh.push((level.clone(), sg.clone(), height_of(sg), parapet(sg))),
            }
        }
    }
    // The walls no old wall gives an id to: new ones, numbered in the order of the lines.
    for (level, sg, height_mm, parapet) in fresh {
        let own = guard_type.clone().filter(|_| parapet);
        let wall_type = own.or_else(|| type_of(sg.external, &level));
        let wall_type = wall_type.ok_or_else(|| err(path, "ref-unknown"))?;
        let (lo, hi) = if sg.along_x {
            (Xy::new(sg.lo, sg.pos), Xy::new(sg.hi, sg.pos))
        } else {
            (Xy::new(sg.pos, sg.lo), Xy::new(sg.pos, sg.hi))
        };
        let forward = !sg.external
            || if sg.along_x {
                sg.inside_high
            } else {
                !sg.inside_high
            };
        let (a, b) = if forward { (lo, hi) } else { (hi, lo) };
        walls.push(Wall {
            id: WalId::new(take(p, "wal")),
            level,
            a,
            b,
            wall_type,
            height_mm,
            height_b_mm: None,
            bends: Vec::new(),
            external: sg.external,
            load_bearing: false,
            origin: None,
        });
    }
    p.arch.walls = walls;
    // The openings back in the walls that hold them now.
    for pl in &places {
        let host = p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == pl.level)
            .find_map(|w| {
                let l = wall_line(w)?;
                (l.along_x == pl.along_x && l.pos == pl.pos && l.lo <= pl.s0 && pl.s1 <= l.hi)
                    .then(|| (w.id.clone(), l))
            });
        let Some((id, l)) = host else {
            return Err(in_the_way(path, &p.arch.openings[pl.index].id));
        };
        let o = &mut p.arch.openings[pl.index];
        o.host = id;
        o.offset_mm = Mm(if l.a_low { pl.s0 - l.lo } else { l.hi - pl.s1 });
        if l.a_low != pl.a_low && (o.swing.is_some() || o.kind == OpeningKind::Door) {
            o.swing = Some(turned(o.swing_or_default()));
        }
    }
    // An axis under every wall of the storeys; the lines nothing stands on any more go.
    let mut lines: Vec<(bool, i64, i64, i64, i64)> = Vec::new();
    for w in p.arch.walls.iter().filter(|w| levels.contains(&w.level)) {
        if let Some(l) = wall_line(w) {
            let like = match moved {
                Some(m) if l.along_x == m.along_x && l.pos == m.to => m.pos,
                _ => l.pos,
            };
            lines.push((l.along_x, l.pos, l.lo, l.hi, like));
        }
    }
    lines.sort_unstable();
    for (along_x, at, lo, hi, like) in lines {
        ensure_axis(p, along_x, at, lo, hi, like);
    }
    let gone: BTreeSet<(bool, i64)> = old_walls
        .iter()
        .filter_map(wall_line)
        .map(|l| (l.along_x, l.pos))
        .collect();
    for (along_x, at) in gone {
        drop_axis_if_unused(p, along_x, at);
    }
    // The axes within the spans of the frame, as the generator draws them (PR 3.15):
    // between two lines of walls or rooms farther apart than the hard limit of a span;
    // such an axis no span needs any more goes.
    let fr = sikkatu_model::frame::frame_rules();
    for along_x in [false, true] {
        let dir = if along_x { GridDir::Y } else { GridDir::X };
        let on_line = |p: &Project, at: i64| {
            p.arch
                .walls
                .iter()
                .filter_map(wall_line)
                .any(|l| l.along_x == along_x && l.pos == at)
                || p.arch.spaces.iter().any(|s| {
                    room_sides(&s.contour)
                        .iter()
                        .any(|sd| sd.along_x == along_x && sd.pos == at)
                })
        };
        let axes: Vec<(i64, i64, i64)> = p
            .grid
            .iter()
            .filter(|g| g.dir == dir)
            .map(|g| (g.pos_mm.0, g.from_mm.0, g.to_mm.0))
            .collect();
        let mut base: Vec<i64> = axes
            .iter()
            .map(|a| a.0)
            .filter(|&at| on_line(p, at))
            .collect();
        base.sort_unstable();
        base.dedup();
        let need = span_lines(&base, fr.span_soft_mm, fr.span_hard_mm, rules.lattice_mm);
        for &(at, _, _) in &axes {
            if !need.contains(&at) && !on_line(p, at) {
                drop_axis_if_unused(p, along_x, at);
            }
        }
        let lo = axes.iter().map(|a| a.1).min().unwrap_or(0);
        let hi = axes.iter().map(|a| a.2).max().unwrap_or(0);
        for at in need {
            ensure_axis(p, along_x, at, lo, hi, at);
        }
    }
    // Every axis runs across the whole house, as the generator draws them: an outline
    // moved out takes the axes with it, so the frame has its nodes on it (PR 3.15).
    let pts = p.arch.spaces.iter().flat_map(|s| s.contour.iter());
    let xs: Vec<i64> = pts.clone().map(|v| v.0 .0).collect();
    let ys: Vec<i64> = pts.map(|v| v.1 .0).collect();
    if let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) = (
        xs.iter().min(),
        xs.iter().max(),
        ys.iter().min(),
        ys.iter().max(),
    ) {
        for g in p.grid.iter_mut() {
            (g.from_mm, g.to_mm) = match g.dir {
                GridDir::X => (Mm(y0), Mm(y1)),
                GridDir::Y => (Mm(x0), Mm(x1)),
            };
        }
    }
    // The roof over the highest storey again, and the outside walls it raises.
    let mut done = Done::default();
    let top = levels_in_order(p).last().map(|l| l.id.clone());
    if top.is_some_and(|t| levels.contains(&t)) {
        done = roof_over(p).0;
    }
    p.normalize();
    for level in levels {
        refresh(p, level);
    }
    crate::terrace::drain(p);
    Ok(done)
}

/// The roof of `p` over its highest storey as it is now and by the brief as it stands, and
/// the outside walls it raises; what is told of it.
pub(crate) fn roof_over(p: &mut Project) -> (Done, String) {
    let mut done = Done::default();
    let top = levels_in_order(p)
        .last()
        .map(|l| (l.id.clone(), l.height_mm));
    let (Some((top, height)), Some(old)) = (top, p.arch.roofs.first().cloned()) else {
        return (done, String::new());
    };
    let Some(built) = crate::roof::refit(p, &old) else {
        return (done, String::new());
    };
    let guards: BTreeSet<WalId> = p
        .arch
        .walls
        .iter()
        .filter(|w| parapet_of(p, w).is_some())
        .map(|w| w.id.clone())
        .collect();
    for w in p
        .arch
        .walls
        .iter_mut()
        .filter(|w| w.level == top && w.external && !guards.contains(&w.id))
    {
        w.height_mm = height;
        w.height_b_mm = None;
        w.bends.clear();
    }
    built.raise(&mut p.arch.walls);
    done.roof_flat = old.kind != RoofKind::Flat && built.roof.kind == RoofKind::Flat;
    let said = built.said.clone();
    p.arch.roofs[0] = built.roof;
    (done, said)
}

/// `arch.fit_roof`: the roof the brief asks for now over the plan as it is, rooms, windows
/// and all (PR 5.7). While nothing but the roof has changed in what the plan is made from,
/// the plan is as good as one made anew. What is told of the roof comes back with it.
pub fn fit_roof(p: &mut Project) -> (Done, String) {
    let same_rooms = sikkatu_model::rooms_inputs_hash(p).ok();
    let (done, said) = roof_over(p);
    crate::terrace::drain(p);
    if same_rooms.is_some() && p.arch.rooms_from == same_rooms {
        p.arch.derived_from = sikkatu_model::plan_inputs_hash(p).ok();
    }
    p.normalize();
    (done, said)
}

/// `arch.move_wall`: wall `id` moves across its axis by `offset_mm` (toward larger x for
/// a wall along y, larger y for a wall along x), a multiple of the lattice. A wall of the
/// outline moves on every storey whose outline runs along the same stretch.
pub fn move_wall(p: &mut Project, id: &WalId, offset_mm: i64) -> Result<Done, EditError> {
    let lat = plan_rules().lattice_mm;
    if offset_mm == 0 || offset_mm % lat != 0 {
        return Err(err("/offset_mm", "arg-lattice"));
    }
    let w = p
        .arch
        .walls
        .iter()
        .find(|w| &w.id == id)
        .cloned()
        .ok_or_else(|| err("/id", "ref-unknown"))?;
    let l = wall_line(&w).ok_or_else(|| err("/id", "wall-slanted"))?;
    let mut levels = vec![w.level.clone()];
    if on_outline(p, &w.level, l.along_x, l.pos, l.lo, l.hi) {
        for other in &p.levels {
            if other.id != w.level && on_outline(p, &other.id, l.along_x, l.pos, l.lo, l.hi) {
                levels.push(other.id.clone());
            }
        }
    }
    levels.sort();
    move_line(
        p,
        &LineMove {
            levels,
            along_x: l.along_x,
            pos: l.pos,
            lo: l.lo,
            hi: l.hi,
            to: l.pos + offset_mm,
        },
        "/offset_mm",
    )
}

fn bbox(c: &[Xy]) -> (i64, i64, i64, i64) {
    let xs = c.iter().map(|v| v.0 .0);
    let ys = c.iter().map(|v| v.1 .0);
    (
        xs.clone().min().unwrap_or(0),
        ys.clone().min().unwrap_or(0),
        xs.max().unwrap_or(0),
        ys.max().unwrap_or(0),
    )
}

/// `arch.resize_room`: the room `id`, a rectangle, gets the size `width_mm` along x and
/// `depth_mm` along y by its axes, a multiple of the lattice more or less; the side that
/// moves is an inner one whose neighbours can give (or take) the area best.
pub fn resize_room(
    p: &mut Project,
    id: &SpcId,
    width_mm: Option<i64>,
    depth_mm: Option<i64>,
) -> Result<Done, EditError> {
    let mut done = Done::default();
    let lat = plan_rules().lattice_mm;
    let s = p
        .arch
        .spaces
        .iter()
        .find(|s| &s.id == id)
        .cloned()
        .ok_or_else(|| err("/id", "ref-unknown"))?;
    if s.contour.len() != 4 {
        return Err(err("/id", "room-not-rectangle"));
    }
    for (want, along_x, path) in [
        (width_mm, true, "/width_mm"),
        (depth_mm, false, "/depth_mm"),
    ] {
        let Some(want) = want else { continue };
        let cur = p
            .arch
            .spaces
            .iter()
            .find(|x| &x.id == id)
            .cloned()
            .expect("there");
        let (x0, y0, x1, y1) = bbox(&cur.contour);
        let (size, a0, a1, c0, c1) = if along_x {
            (x1 - x0, x0, x1, y0, y1)
        } else {
            (y1 - y0, y0, y1, x0, x1)
        };
        let d = want - size;
        if d == 0 {
            continue;
        }
        if d % lat != 0 || want <= 0 {
            return Err(err(path, "arg-lattice"));
        }
        // The sides across: x = a0 and x = a1 for a width (lines along y).
        let mut best: Option<(i64, i64, i64)> = None; // (score, pos, to)
        for (side_pos, sign) in [(a1, 1), (a0, -1)] {
            let to = side_pos + sign * d;
            // Neighbours across that side.
            let neighbours: Vec<&sikkatu_model::Space> = p
                .arch
                .spaces
                .iter()
                .filter(|o| o.level == cur.level && o.id != cur.id)
                .filter(|o| {
                    room_sides(&o.contour).iter().any(|sd| {
                        sd.along_x != along_x && sd.pos == side_pos && sd.lo < c1 && c0 < sd.hi
                    })
                })
                .collect();
            if neighbours.is_empty() {
                continue;
            }
            // An outside wall on the side keeps it where it is.
            if p.arch.walls.iter().any(|w| {
                w.level == cur.level
                    && w.external
                    && wall_line(w).is_some_and(|l| {
                        l.along_x != along_x && l.pos == side_pos && l.lo < c1 && c0 < l.hi
                    })
            }) {
                continue;
            }
            let program: BTreeMap<&str, (f64, f64)> = p
                .brief
                .program
                .iter()
                .map(|r| {
                    (
                        r.id.as_str(),
                        (r.area_m2.value.min.0, r.area_m2.value.max.0),
                    )
                })
                .collect();
            let change = (d.abs() * (c1 - c0)) as f64 / 1e6;
            let room = |o: &sikkatu_model::Space| -> (f64, f64) {
                program.get(o.id.as_str()).copied().unwrap_or_else(|| {
                    let k = sikkatu_model::program::kind_data(o.kind);
                    (k.area_m2.min, k.area_m2.max)
                })
            };
            let spare: f64 = neighbours
                .iter()
                .map(|o| {
                    let (min, max) = room(o);
                    if d > 0 {
                        o.net_area_m2.0 - min
                    } else {
                        max - o.net_area_m2.0
                    }
                })
                .fold(f64::INFINITY, f64::min);
            let score = ((spare - change) * 1000.0) as i64;
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, side_pos, to));
            }
        }
        let Some((_, side_pos, to)) = best else {
            return Err(err(path, "room-no-neighbour"));
        };
        let d = move_line(
            p,
            &LineMove {
                levels: vec![cur.level.clone()],
                along_x: !along_x,
                pos: side_pos,
                lo: c0,
                hi: c1,
                to,
            },
            path,
        )?;
        done.roof_flat |= d.roof_flat;
    }
    Ok(done)
}

/// `arch.swap_rooms`: rooms `a` and `b`, both closed and neither the stair, change
/// places: each takes the other's contour, storey and area. The walls of their storeys are
/// drawn anew from the rooms (a bedroom that comes to the stair gets the wall a hall did
/// not have, PR 3.14), and the doors and windows of those storeys are placed anew by the
/// rules of the generator (step 6).
pub fn swap_rooms(p: &mut Project, a: &SpcId, b: &SpcId) -> Result<Done, EditError> {
    let _lang = sikkatu_model::lang::Scope::enter(crate::zoning::lang_of(p));
    if a == b {
        return Err(err("/b", "same-room"));
    }
    let ia = p
        .arch
        .spaces
        .iter()
        .position(|s| &s.id == a)
        .ok_or_else(|| err("/a", "ref-unknown"))?;
    let ib = p
        .arch
        .spaces
        .iter()
        .position(|s| &s.id == b)
        .ok_or_else(|| err("/b", "ref-unknown"))?;
    let rules = plan_rules();
    for (i, path) in [(ia, "/a"), (ib, "/b")] {
        let k = p.arch.spaces[i].kind;
        if k == RoomKind::Stair || rules.is_open(k) {
            return Err(err(path, "room-fixed"));
        }
    }
    let (sa, sb) = (p.arch.spaces[ia].clone(), p.arch.spaces[ib].clone());
    for (i, from) in [(ia, &sb), (ib, &sa)] {
        let s = &mut p.arch.spaces[i];
        s.contour = from.contour.clone();
        s.level = from.level.clone();
        s.net_area_m2 = from.net_area_m2;
        s.open_sides = from.open_sides.clone();
    }
    // The openings of the storeys of the two rooms go; the walls are drawn anew; the
    // openings are placed anew in them.
    let levels: Vec<LvlId> = [sa.level.clone(), sb.level.clone()]
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let old: BTreeSet<WalId> = p
        .arch
        .walls
        .iter()
        .filter(|w| levels.contains(&w.level))
        .map(|w| w.id.clone())
        .collect();
    p.arch.openings.retain(|o| !old.contains(&o.host));
    let done = redraw(p, &levels, None, "/a")?;
    let on: BTreeSet<WalId> = p
        .arch
        .walls
        .iter()
        .filter(|w| levels.contains(&w.level))
        .map(|w| w.id.clone())
        .collect();
    let placed = crate::openings::place(p);
    let mut types: BTreeMap<sikkatu_model::OtpId, sikkatu_model::OtpId> = BTreeMap::new();
    for o in placed.openings.into_iter().filter(|o| on.contains(&o.host)) {
        let t = placed
            .types
            .iter()
            .find(|t| t.id == o.opening_type)
            .cloned()
            .expect("a placed opening has its type");
        // The same type the model already has, else the new one.
        let have = p.lib.opening_types.iter().find(|x| {
            x.kind == t.kind
                && x.width_mm == t.width_mm
                && x.height_mm == t.height_mm
                && x.sill_mm == t.sill_mm
                && x.operation == t.operation
                && x.material == t.material
                && x.custom == t.custom
        });
        let tid = match (have, types.get(&t.id)) {
            (Some(x), _) => x.id.clone(),
            (None, Some(n)) => n.clone(),
            (None, None) => {
                let n = sikkatu_model::OtpId::new(take(p, "otp"));
                let mut nt = t.clone();
                nt.id = n.clone();
                p.lib.opening_types.push(nt);
                types.insert(t.id.clone(), n.clone());
                n
            }
        };
        let mut o = o;
        o.id = sikkatu_model::OpnId::new(take(p, "opn"));
        o.opening_type = tid;
        p.arch.openings.push(o);
    }
    // The drains of a terrace on a roof stand away from the windows below (PR 5.7).
    crate::terrace::drain(p);
    p.normalize();
    p.number_openings();
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: i64, y0: i64, x1: i64, y1: i64) -> Vec<Xy> {
        vec![
            Xy::new(x0, y0),
            Xy::new(x1, y0),
            Xy::new(x1, y1),
            Xy::new(x0, y1),
        ]
    }

    #[test]
    fn a_side_moves_and_a_longer_one_gets_a_jog() {
        // The whole top side of a room moves up.
        assert_eq!(
            shift_contour(&rect(0, 0, 4000, 3000), true, 3000, 0, 4000, 3300),
            rect(0, 0, 4000, 3300)
        );
        // Part of the bottom side moves down: an L, from its lowest corner.
        let c = shift_contour(&rect(0, 0, 4000, 3000), true, 0, 2000, 4000, -600);
        assert_eq!(
            c,
            vec![
                Xy::new(2000, -600),
                Xy::new(4000, -600),
                Xy::new(4000, 3000),
                Xy::new(0, 3000),
                Xy::new(0, 0),
                Xy::new(2000, 0),
            ]
        );
        // And back: the rectangle as it was.
        assert_eq!(
            shift_contour(&c, true, -600, 2000, 4000, 0),
            rect(0, 0, 4000, 3000)
        );
        // A side along y moves in.
        assert_eq!(
            shift_contour(&rect(0, 0, 4000, 3000), false, 4000, 0, 3000, 3500),
            rect(0, 0, 3500, 3000)
        );
    }
}
