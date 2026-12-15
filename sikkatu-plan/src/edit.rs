// SPDX-License-Identifier: AGPL-3.0-or-later
//! Local edits of a plan in the model: move a wall, resize a room, swap two rooms. Each
//! changes the model in place and leaves the judging to the transaction of the
//! operation: the checks run after it, and an error the model did not have before rolls
//! it back (`rolled-back`).
//!
//! The one geometric step is [`shift_line`]: a stretch of a line of one storey moves
//! across to another line of the lattice. The rooms whose sides lie on the stretch
//! follow it (a room longer than the stretch gets a jog in its side); the walls on the
//! stretch move with it (a wall that runs past an end of the stretch is split there);
//! the walls that end on the stretch follow it, lengthened or shortened; where the line
//! goes on past an end of the stretch, a short wall joins the old line and the new one;
//! openings keep their place in the world; the grid gets the new line. Then the net
//! areas and the open sides of the rooms of the storey are worked out again from the
//! walls ([`refresh`]).

use std::collections::{BTreeMap, BTreeSet};

use sikkatu_geom::ortho::{minus, or, Raster, Rect};
use sikkatu_geom::Poly;
use sikkatu_model::program::plan_rules;
use sikkatu_model::units::poly;
use sikkatu_model::{
    GrdId, GridAxis, GridDir, LvlId, Mm, Project, Real, RoomKind, SpcId, WalId, Wall, Xy,
};
use sikkatu_verify::layout::{room_sides, signed_area2, wall_line};
use sikkatu_verify::plan::wall_thickness;

/// Why an edit is not made; the operation answers `bad-args` with the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditError {
    /// The field of the arguments.
    pub path: &'static str,
    pub reason: &'static str,
}

fn err(path: &'static str, reason: &'static str) -> EditError {
    EditError { path, reason }
}

/// The next number of `prefix`, taken.
fn take(p: &mut Project, prefix: &str) -> u64 {
    let n = p.meta.next_id.entry(prefix.to_string()).or_insert(1);
    let v = (*n).max(1);
    *n = v + 1;
    v
}

/// The net area and the open sides of every room of storey `level`, from its walls:
/// the contour less the strips of the walls, counted in cells; a side is open where no
/// wall of the storey runs along any part of it.
pub fn refresh(p: &mut Project, level: &LvlId) {
    let walls: Vec<Wall> = p
        .arch
        .walls
        .iter()
        .filter(|w| &w.level == level)
        .cloned()
        .collect();
    let strips: Vec<Poly> = walls
        .iter()
        .filter_map(|w| {
            let l = wall_line(w)?;
            let h = wall_thickness(p, w) / 2;
            Some(if l.along_x {
                Rect::new(l.lo, l.pos - h, l.hi, l.pos + h).poly()
            } else {
                Rect::new(l.pos - h, l.lo, l.pos + h, l.hi).poly()
            })
        })
        .collect();
    let rooms: Vec<(usize, Poly)> = p
        .arch
        .spaces
        .iter()
        .enumerate()
        .filter(|(_, s)| &s.level == level)
        .map(|(i, s)| (i, poly(&s.contour)))
        .collect();
    let refs: Vec<&Poly> = strips.iter().chain(rooms.iter().map(|(_, q)| q)).collect();
    if refs.is_empty() {
        return;
    }
    let ras = Raster::new(&refs, &[]);
    let mut walled = ras.empty();
    for s in &strips {
        walled = or(&walled, &ras.mask(s));
    }
    for (i, q) in &rooms {
        let net = ras.area(&minus(&ras.mask(q), &walled));
        let s = &mut p.arch.spaces[*i];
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
/// to `across = to`.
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
    simplify(out)
        .into_iter()
        .map(|(u, v)| xy(u, v, along_x))
        .collect()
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

/// Moves the stretch `[lo, hi]` of the line `across = pos` (`along_x`: y = pos) of storey
/// `level` to `across = to`, as the module says. `ids_of_new` names the walls it adds.
pub fn shift_line(
    p: &mut Project,
    level: &LvlId,
    along_x: bool,
    pos: i64,
    lo: i64,
    hi: i64,
    to: i64,
) -> Result<Vec<WalId>, EditError> {
    if to == pos || lo >= hi {
        return Ok(Vec::new());
    }
    let mut added = Vec::new();
    // Walls of the storey on the line, split at the ends of the stretch.
    let mut k = 0;
    while k < p.arch.walls.len() {
        let w = p.arch.walls[k].clone();
        k += 1;
        if &w.level != level {
            continue;
        }
        let Some(l) = wall_line(&w) else { continue };
        if l.along_x != along_x || l.pos != pos || l.hi <= lo || hi <= l.lo {
            continue;
        }
        for t in [lo, hi] {
            if l.lo < t && t < l.hi {
                split_wall(p, &w.id, t, &mut added)?;
            }
        }
    }
    // Walls that cross the stretch are not followed: a wall must end on a line it meets.
    for w in p.arch.walls.iter().filter(|w| &w.level == level) {
        let Some(l) = wall_line(w) else { continue };
        if l.along_x != along_x && l.lo < pos && pos < l.hi && lo < l.pos && l.pos < hi {
            return Err(err("/id", "wall-crossed"));
        }
    }
    // Whether the line goes on past an end of the stretch (a wall or a side of a room on
    // it beyond the end).
    let goes_on = |p: &Project, t: i64, outward: i64| -> bool {
        let wall = p.arch.walls.iter().filter(|w| &w.level == level).any(|w| {
            wall_line(w).is_some_and(|l| {
                l.along_x == along_x
                    && l.pos == pos
                    && if outward < 0 {
                        l.lo < t && l.hi >= t
                    } else {
                        l.hi > t && l.lo <= t
                    }
            })
        });
        let room = p.arch.spaces.iter().filter(|s| &s.level == level).any(|s| {
            room_sides(&s.contour).iter().any(|sd| {
                sd.along_x == along_x
                    && sd.pos == pos
                    && if outward < 0 {
                        sd.lo < t && sd.hi >= t
                    } else {
                        sd.hi > t && sd.lo <= t
                    }
            })
        });
        wall || room
    };
    let on_lo = goes_on(p, lo, -1);
    let on_hi = goes_on(p, hi, 1);
    // Rooms.
    for s in p.arch.spaces.iter_mut().filter(|s| &s.level == level) {
        let touches = room_sides(&s.contour)
            .iter()
            .any(|sd| sd.along_x == along_x && sd.pos == pos && sd.lo < hi && lo < sd.hi);
        if touches {
            let c = shift_contour(&s.contour, along_x, pos, lo, hi, to);
            if c.len() < 4 || signed_area2(&c) == 0 {
                return Err(err("/offset_mm", "room-collapse"));
            }
            s.contour = c;
        }
    }
    // Walls: those on the stretch move; those ending on it follow, except at an end where
    // the line goes on.
    let mut drop: Vec<WalId> = Vec::new();
    let mut moved_a: Vec<(WalId, i64)> = Vec::new();
    for w in p.arch.walls.iter_mut().filter(|w| &w.level == level) {
        let Some(l) = wall_line(w) else { continue };
        if l.along_x == along_x {
            if l.pos == pos && lo <= l.lo && l.hi <= hi {
                let (mut a, mut b) = (uv(w.a, along_x), uv(w.b, along_x));
                a.1 = to;
                b.1 = to;
                w.a = xy(a.0, a.1, along_x);
                w.b = xy(b.0, b.1, along_x);
            }
            continue;
        }
        // A wall across the line, ending on it at `t` within the stretch.
        let t = l.pos;
        if t < lo || t > hi {
            continue;
        }
        let stays = (t == lo && on_lo) || (t == hi && on_hi);
        if stays {
            continue;
        }
        let a = uv(w.a, along_x);
        let b = uv(w.b, along_x);
        if a.1 == pos {
            moved_a.push((w.id.clone(), to - pos));
            w.a = xy(a.0, to, along_x);
        } else if b.1 == pos {
            w.b = xy(b.0, to, along_x);
        } else {
            continue;
        }
        if w.a == w.b {
            drop.push(w.id.clone());
        }
    }
    // Openings of a wall whose end `a` moved keep their place in the world.
    for (id, d) in &moved_a {
        let Some(w) = p.arch.walls.iter().find(|w| &w.id == id) else {
            continue;
        };
        // `a` moved by `d` across the old line, that is along this wall.
        let (a, b) = (uv(w.a, along_x), uv(w.b, along_x));
        let toward_b = if b.1 > a.1 { 1 } else { -1 };
        for o in p.arch.openings.iter_mut().filter(|o| &o.host == id) {
            o.offset_mm = Mm(o.offset_mm.0 + d * toward_b);
        }
    }
    if !drop.is_empty() {
        if p.arch.openings.iter().any(|o| drop.contains(&o.host)) {
            return Err(err("/offset_mm", "opening-in-the-way"));
        }
        p.arch.walls.retain(|w| !drop.contains(&w.id));
    }
    // Short walls joining the old line and the new one where it goes on.
    let template = p
        .arch
        .walls
        .iter()
        .find(|w| {
            &w.level == level
                && wall_line(w).is_some_and(|l| {
                    l.along_x == along_x && l.pos == to && lo <= l.lo && l.hi <= hi
                })
        })
        .cloned();
    for (t, goes) in [(lo, on_lo), (hi, on_hi)] {
        if !goes {
            continue;
        }
        let (v0, v1) = (pos.min(to), pos.max(to));
        let covered = p.arch.walls.iter().filter(|w| &w.level == level).any(|w| {
            wall_line(w)
                .is_some_and(|l| l.along_x != along_x && l.pos == t && l.lo <= v0 && v1 <= l.hi)
        });
        if covered {
            continue;
        }
        let Some(tpl) = &template else { continue };
        let id = WalId::new(take(p, "wal"));
        let mut a = xy(t, pos, along_x);
        let mut b = xy(t, to, along_x);
        if tpl.external {
            // Counterclockwise: the inside on the left. The inside is the side of the jog
            // a room of the storey covers.
            let mid = (pos + to) / 2;
            let probe = xy(t + 1, mid, along_x);
            let inside_plus =
                p.arch.spaces.iter().filter(|s| &s.level == level).any(|s| {
                    sikkatu_verify::layout::holds_point(&s.contour, probe.0 .0, probe.1 .0)
                });
            // Along x the jog runs along y, whose left (going +y) is -x; along y the jog
            // runs along x, whose left (going +x) is +y.
            let plus_run = to > pos;
            let left_is_plus = if along_x { !plus_run } else { plus_run };
            if left_is_plus != inside_plus {
                std::mem::swap(&mut a, &mut b);
            }
        }
        p.arch.walls.push(Wall {
            id: id.clone(),
            level: level.clone(),
            a,
            b,
            wall_type: tpl.wall_type.clone(),
            height_mm: tpl.height_mm,
            height_b_mm: None,
            external: tpl.external,
            load_bearing: false,
            origin: None,
        });
        added.push(id);
    }
    ensure_axis(p, along_x, to, lo, hi, pos);
    drop_axis_if_unused(p, along_x, pos);
    p.normalize();
    refresh(p, level);
    Ok(added)
}

/// Splits wall `id` at `t` on its line: the part with its end `a` keeps the id, the
/// other gets a new one; openings go with the part they stand in.
fn split_wall(
    p: &mut Project,
    id: &WalId,
    t: i64,
    added: &mut Vec<WalId>,
) -> Result<(), EditError> {
    let Some(i) = p.arch.walls.iter().position(|w| &w.id == id) else {
        return Ok(());
    };
    let w = p.arch.walls[i].clone();
    let Some(l) = wall_line(&w) else {
        return Ok(());
    };
    let cut = l.from_a(t);
    let len = l.len();
    for o in p.arch.openings.iter().filter(|o| &o.host == id) {
        let (a, b) = (o.offset_mm.0, o.offset_mm.0 + o.width_mm.0);
        if a < cut && cut < b {
            return Err(err("/id", "opening-in-the-way"));
        }
    }
    let mid = if l.along_x {
        Xy::new(t, l.pos)
    } else {
        Xy::new(l.pos, t)
    };
    let new_id = WalId::new(take(p, "wal"));
    let mut second = w.clone();
    second.id = new_id.clone();
    second.a = mid;
    second.origin = None;
    p.arch.walls[i].b = mid;
    if let (Some(hb), true) = (w.height_b_mm, len > 0) {
        // A slanted top: the height at the cut by the straight line between the ends.
        let ha = w.height_mm.0;
        let h = ha + (hb.0 - ha) * cut / len;
        p.arch.walls[i].height_b_mm = Some(Mm(h));
        second.height_mm = Mm(h);
    }
    p.arch.walls.push(second);
    for o in p.arch.openings.iter_mut().filter(|o| &o.host == id) {
        if o.offset_mm.0 >= cut {
            o.host = new_id.clone();
            o.offset_mm = Mm(o.offset_mm.0 - cut);
        }
    }
    added.push(new_id);
    Ok(())
}

/// `arch.move_wall`: wall `id` moves across its axis by `offset_mm` (toward larger x for
/// a wall along y, larger y for a wall along x), a multiple of the lattice.
pub fn move_wall(p: &mut Project, id: &WalId, offset_mm: i64) -> Result<(), EditError> {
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
    shift_line(p, &w.level, l.along_x, l.pos, l.lo, l.hi, l.pos + offset_mm)?;
    Ok(())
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
) -> Result<(), EditError> {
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
        shift_line(p, &cur.level, !along_x, side_pos, c0, c1, to)?;
    }
    Ok(())
}

/// `arch.swap_rooms`: rooms `a` and `b`, both closed and neither the stair, change
/// places: each takes the other's contour, storey and area. The doors and windows of the
/// storeys they stand on are placed anew by the rules of the generator (step 6).
pub fn swap_rooms(p: &mut Project, a: &SpcId, b: &SpcId, russian: bool) -> Result<(), EditError> {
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
    // The openings of the storeys of the two rooms, placed anew.
    let levels: BTreeSet<LvlId> = [sa.level.clone(), sb.level.clone()].into_iter().collect();
    let on: BTreeSet<WalId> = p
        .arch
        .walls
        .iter()
        .filter(|w| levels.contains(&w.level))
        .map(|w| w.id.clone())
        .collect();
    p.arch.openings.retain(|o| !on.contains(&o.host));
    let placed = crate::openings::place(p, russian);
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
    p.normalize();
    Ok(())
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
        // Part of the bottom side moves down: an L.
        let c = shift_contour(&rect(0, 0, 4000, 3000), true, 0, 2000, 4000, -600);
        assert_eq!(
            c,
            vec![
                Xy::new(0, 0),
                Xy::new(2000, 0),
                Xy::new(2000, -600),
                Xy::new(4000, -600),
                Xy::new(4000, 3000),
                Xy::new(0, 3000),
            ]
        );
        // A side along y moves in.
        assert_eq!(
            shift_contour(&rect(0, 0, 4000, 3000), false, 4000, 0, 3000, 3500),
            rect(0, 0, 3500, 3000)
        );
    }
}
