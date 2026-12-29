// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the body of a wall is. A wall of the model is an infill of the frame: its axis
//! runs along the lines of the grid and its height is that of the storey, so taken
//! literally it would run through the columns on its line and through the beam and the
//! slab above it. The body is what is left between them: from column to column, from what
//! it stands on up to the underside of the beam (or, where no beam runs along it, of the
//! slab) above. A wall raised under a pitched roof has a part under the beams at the top
//! of its storey and a part over them. The model keeps its parameters; only the solid is
//! cut.
//!
//! Where walls meet without a column, their axes meet in a point and their bodies would
//! cover each other inside the corner and leave a notch outside it (PR 3.16). One line
//! of walls runs through the corner, the others stop at its face ([`joint`]): the line
//! of a wall that does not end there, else the higher one, the thicker one, an outside
//! one, the one that goes on behind the corner, the one along X. The bodies then fill
//! the corner once: the volume of the walls is the volume of the house.
//!
//! What cuts a wall, each between its own underside and top (PR 4.2): a column on its
//! line; a beam along its line; a beam across it; a slab where its contour holds the line
//! (on its edge is enough), but for the openings of stairs. A column or a beam beside the line
//! cuts it as well where it takes half of the thickness of the wall or more (PR 4.9): the walls
//! of an upper storey may stand a little aside of those below. A wall of the lowest storey
//! goes down to the grade beam along it or to the raft under it. Decisions are taken on
//! whole millimetres; only the cut at a column of a wall off the axes of the grid is a
//! fraction.
//!
//! The slab under a terrace on a roof lies lower than its storey (PR 5.7), and what lies on it
//! fills the rest: the walls below end under that slab, and the parapet of the terrace, which is
//! poured with it, begins there ([`crate::terrace`]).
//!
//! A wall with a height of its own at the end `b` (a wall raised under a shed roof) has a
//! sloping top, the straight line between its two heights; that of a gable bends under the
//! ridge (PR 5.7), and a piece ends there. The top of each piece is the lower of that line
//! and of what lies over it, in whole millimetres.

use crate::model::on_line;
use crate::{FootingKind, Level, LvlId, Node, Project, SecId, Space, Wall, Xy};
use sikkatu_geom::ortho::{minus, or, Mask, Raster, Rect};
use sikkatu_geom::{Location, Poly, Pt};

/// One piece of the body of a wall: from `from_mm` to `to_mm` along the axis, counted
/// from the end `a`; from `base_mm` above the floor of its storey up to `height_mm` at
/// `from_mm` and `height_to_mm` at `to_mm` (the same but under a sloping top). Under a
/// sloping top one end may have no height at all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub from_mm: f64,
    pub to_mm: f64,
    pub base_mm: i64,
    pub height_mm: i64,
    pub height_to_mm: i64,
}

impl Piece {
    fn flat(from_mm: f64, to_mm: f64, base_mm: i64, height_mm: i64) -> Piece {
        Piece {
            from_mm,
            to_mm,
            base_mm,
            height_mm,
            height_to_mm: height_mm,
        }
    }

    fn is_flat(&self) -> bool {
        self.height_mm == self.height_to_mm
    }
}

/// A part of the frame in the plane of the axis of the wall: from `from` to `to` along
/// it, from `bottom` to `top` above the floor of its storey.
struct Solid {
    from: f64,
    to: f64,
    bottom: i64,
    top: i64,
}

fn level<'p>(p: &'p Project, id: &crate::LvlId) -> Option<&'p Level> {
    p.levels.iter().find(|l| &l.id == id)
}

fn node(p: &Project, n: &Node) -> Option<(i64, i64)> {
    let pos = |id: &crate::GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    Some((pos(&n.x)?, pos(&n.y)?))
}

fn section(p: &Project, id: &SecId) -> Option<(i64, i64)> {
    p.lib
        .sections
        .iter()
        .find(|s| &s.id == id)
        .map(|s| (s.b_mm.0, s.h_mm.0))
}

/// Twice the signed area of `a b c`: zero when the three points are on one line.
fn cross(a: (i64, i64), b: (i64, i64), c: (i64, i64)) -> i128 {
    (b.0 - a.0) as i128 * (c.1 - a.1) as i128 - (b.1 - a.1) as i128 * (c.0 - a.0) as i128
}

/// A wall that reaches a point along X or along Y: the side of the point it lies on,
/// half its thickness, its height there, whether it goes on past the point and whether it
/// is an outside wall.
struct Arm {
    along_x: bool,
    /// On the side of the larger coordinate.
    high: bool,
    half: f64,
    /// How far its two faces are from its axis: the one on the side of the smaller coordinate
    /// across it and the one on the side of the larger.
    faces: [f64; 2],
    top: f64,
    passes: bool,
    external: bool,
}

/// The walls of the storey of `w` that reach the point `at`, along the axes; a wall that
/// goes on past it is two of them.
fn arms(p: &Project, w: &Wall, at: (i64, i64)) -> Vec<Arm> {
    let mut out = Vec::new();
    for v in p.arch.walls.iter().filter(|v| v.level == w.level) {
        let (a, b) = ((v.a.0 .0, v.a.1 .0), (v.b.0 .0, v.b.1 .0));
        let along_x = a.1 == b.1;
        if along_x == (a.0 == b.0) {
            continue;
        }
        let (pos, from, to, line, x) = if along_x {
            (a.1, a.0, b.0, at.1, at.0)
        } else {
            (a.0, a.1, b.1, at.0, at.1)
        };
        let (lo, hi) = (from.min(to), from.max(to));
        if line != pos || x < lo || hi < x {
            continue;
        }
        let Some(ty) = p.lib.wall_types.iter().find(|t| t.id == v.wall_type) else {
            continue;
        };
        let top = v.top_at((x - from).abs() as f64);
        let [inside, outside] = ty.faces();
        // An outside wall has the outside on its right, going from `a` to `b`: below it when
        // it goes along X, on the side of the larger coordinate when along Y.
        let faces = match (from < to) == along_x {
            true => [outside, inside],
            false => [inside, outside],
        };
        for (high, reaches) in [(false, lo < x), (true, x < hi)] {
            if reaches {
                out.push(Arm {
                    along_x,
                    high,
                    half: ty.thickness_mm.0 as f64 / 2.0,
                    faces,
                    top,
                    passes: lo < x && x < hi,
                    external: v.external,
                });
            }
        }
    }
    out
}

/// How far the body of `w` goes past its end `at` (the other end is `from`): positive
/// when it fills the corner with the walls across it, negative when it stops at the face
/// of the wall that does, zero when it meets the wall that goes on along its line, or
/// nothing.
fn joint(p: &Project, w: &Wall, at: (i64, i64), from: (i64, i64)) -> f64 {
    let along_x = at.1 == from.1;
    if along_x == (at.0 == from.0) {
        return 0.0;
    }
    let all = arms(p, w, at);
    let (mine, across): (Vec<&Arm>, Vec<&Arm>) = all.iter().partition(|m| m.along_x == along_x);
    let half = |v: &[&Arm]| v.iter().map(|m| m.half).fold(0.0, f64::max);
    if across.is_empty() {
        return 0.0;
    }
    // Which of the two lines runs through.
    let rank = |v: &[&Arm]| {
        let top = v.iter().map(|m| m.top).fold(0.0, f64::max);
        (
            v.iter().any(|m| m.passes),
            top,
            half(v),
            v.iter().any(|m| m.external),
            v.len(),
        )
    };
    // Along my line: alone I fill the corner; with a wall behind it the thicker one does.
    let up = if along_x {
        from.0 > at.0
    } else {
        from.1 > at.1
    };
    // The faces of the walls across it: the one on my side and the one beyond.
    let face = |i: usize| across.iter().map(|m| m.faces[i]).fold(0.0, f64::max);
    let (near, far) = (face(usize::from(up)), face(usize::from(!up)));
    let (a, b) = (rank(&mine), rank(&across));
    let order =
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
            .then(a.3.cmp(&b.3))
            .then(a.4.cmp(&b.4))
            .then(along_x.cmp(&!along_x));
    if order.is_lt() {
        return -near;
    }
    let own = mine
        .iter()
        .filter(|m| m.high == up)
        .map(|m| m.half)
        .fold(0.0, f64::max);
    match mine
        .iter()
        .filter(|m| m.high != up)
        .map(|m| m.half)
        .reduce(f64::max)
    {
        None => far,
        Some(other) if own > other => far,
        Some(other) if own < other => -near,
        Some(_) => 0.0,
    }
}

/// The axis of a wall: its end `a`, its direction and its length.
struct Axis {
    a: (i64, i64),
    b: (i64, i64),
    dx: i64,
    dy: i64,
    len: f64,
}

impl Axis {
    fn of(w: &Wall) -> Axis {
        Axis::between((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0))
    }

    fn between(a: (i64, i64), b: (i64, i64)) -> Axis {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        Axis {
            a,
            b,
            dx,
            dy,
            len: ((dx * dx + dy * dy) as f64).sqrt(),
        }
    }

    /// How far along the axis `q` lies, from the end `a`.
    fn at(&self, q: (i64, i64)) -> f64 {
        ((q.0 - self.a.0) * self.dx + (q.1 - self.a.1) * self.dy) as f64 / self.len
    }

    /// `q` lies on the line of the wall.
    fn on(&self, q: (i64, i64)) -> bool {
        cross(self.a, self.b, q) == 0
    }

    /// How far to the left of the line of the wall `q` lies, going from `a` to `b`.
    fn aside(&self, q: (i64, i64)) -> f64 {
        cross(self.a, self.b, q) as f64 / self.len
    }

    /// Where the line of the wall lies in a contour or on its edge, but for `holes`.
    fn inside(&self, contour: &[Xy], holes: &[Poly]) -> Vec<(f64, f64)> {
        let ring = Poly::new(contour.iter().map(|q| Pt::new(q.0 .0, q.1 .0)).collect());
        self.within(&ring, holes)
    }

    /// The same for a contour as a polygon.
    fn within(&self, ring: &Poly, holes: &[Poly]) -> Vec<(f64, f64)> {
        let mut cuts = vec![0.0, self.len];
        for (p, q) in std::iter::once(ring).chain(holes).flat_map(Poly::sides) {
            let (p, q) = ((p.x, p.y), (q.x, q.y));
            let (u, v) = (cross(self.a, self.b, p), cross(self.a, self.b, q));
            if u == 0 {
                cuts.push(self.at(p));
            } else if (u < 0) != (v < 0) && v != 0 {
                let t = u as f64 / (u - v) as f64;
                cuts.push(self.at(p) + (self.at(q) - self.at(p)) * t);
            }
        }
        cuts.retain(|t| (0.0..=self.len).contains(t));
        cuts.sort_by(f64::total_cmp);
        cuts.dedup();
        let mut out: Vec<(f64, f64)> = Vec::new();
        for c in cuts.windows(2) {
            let t = (c[0] + c[1]) / 2.0 / self.len;
            let whole = |a: i64, d: i64| (a as f64 + d as f64 * t).round() as i64;
            let mid = Pt::new(whole(self.a.0, self.dx), whole(self.a.1, self.dy));
            if ring.locate(mid) == Location::Outside || holes.iter().any(|h| h.contains(mid)) {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.1 == c[0] => last.1 = c[1],
                _ => out.push((c[0], c[1])),
            }
        }
        out
    }
}

/// Where the line from `a` to `b` lies over a slab: in its contour or on its edge, but not
/// in its openings; on the edge of an opening the slab still holds it. Distances from `a`,
/// mm (PR 4.3).
pub fn line_inside(
    a: (i64, i64),
    b: (i64, i64),
    contour: &Poly,
    holes: &[Poly],
) -> Vec<(f64, f64)> {
    if a == b {
        return Vec::new();
    }
    Axis::between(a, b).within(contour, holes)
}

/// The parts of the frame that cut the body of a wall between `s0` and `s1`; `faces`: how far the
/// two of the wall are from its axis, that in the rooms, on the left, and that outside.
fn solids(
    p: &Project,
    x: &Axis,
    own: &Level,
    [s0, s1]: [f64; 2],
    faces: Option<[f64; 2]>,
) -> Vec<Solid> {
    let z0 = own.elevation_mm.0;
    let mut out: Vec<Solid> = Vec::new();
    // A part so wide with its middle so far aside of the line takes half of the wall.
    let takes = |aside: f64, wide: f64| {
        aside == 0.0
            || faces.is_some_and(|[inside, outside]| {
                let half = wide / 2.0;
                let over = (aside + half).min(inside) - (aside - half).max(-outside);
                over > 0.0 && 2.0 * over >= inside + outside
            })
    };
    // What reaches the end of the wall reaches what fills the corner there too.
    let end = |t: f64| {
        if t <= 0.0 {
            t.min(s0)
        } else if t >= x.len {
            t.max(s1)
        } else {
            t
        }
    };
    let mut push = |from: f64, to: f64, bottom: i64, top: i64| {
        out.push(Solid {
            from,
            to,
            bottom: bottom - z0,
            top: top - z0,
        });
    };
    for c in &p.structure.columns {
        let (Some(q), Some((sb, sh))) = (node(p, &c.node), section(p, &c.section)) else {
            continue;
        };
        let t = x.at(q);
        let (sx, sy) = if c.rotation_deg % 180 == 0 {
            (sb, sh)
        } else {
            (sh, sb)
        };
        let half = (sx * x.dx.abs() + sy * x.dy.abs()) as f64 / (2.0 * x.len);
        let wide = (sx * x.dy.abs() + sy * x.dx.abs()) as f64 / x.len;
        if t + half <= 0.0 || t - half >= x.len || !takes(x.aside(q), wide) {
            continue;
        }
        // Nothing of the wall stands behind the column at its end.
        let from = if t <= 0.0 { s0.min(t - half) } else { t - half };
        let to = if t >= x.len {
            s1.max(t + half)
        } else {
            t + half
        };
        push(from, to, c.bottom_z_mm.0, c.top_z_mm.0);
    }
    for bm in &p.structure.beams {
        let (Some(bl), Some(na), Some(nb), Some((width, depth))) = (
            level(p, &bm.level),
            node(p, &bm.a),
            node(p, &bm.b),
            section(p, &bm.section),
        ) else {
            continue;
        };
        let top = bm.top(bl).0;
        let [aside, other] = [na, nb].map(|q| x.aside(q));
        if aside == other && takes(aside, width as f64) {
            let (u, v) = (x.at(na), x.at(nb));
            push(end(u.min(v)), end(u.max(v)), top - depth, top);
        } else if (na.0 == nb.0 && x.dy == 0) || (na.1 == nb.1 && x.dx == 0) {
            // Across the wall.
            let (lo, hi, line) = if x.dy == 0 {
                (na.1.min(nb.1), na.1.max(nb.1), x.a.1)
            } else {
                (na.0.min(nb.0), na.0.max(nb.0), x.a.0)
            };
            let (t, half) = (x.at(na), width as f64 / 2.0);
            if lo <= line && line <= hi && t + half > 0.0 && t - half < x.len {
                push(t - half, t + half, top - depth, top);
            }
        }
    }
    for s in &p.structure.slabs {
        let Some(sl) = level(p, &s.level) else {
            continue;
        };
        let holes: Vec<Poly> = s
            .holes
            .iter()
            .filter_map(|h| p.arch.stairs.iter().find(|r| &r.id == h))
            .map(|r| well(&r.rect))
            .collect();
        let top = s.top(sl).0;
        // What lies on a slab that is lower than its storey is over the walls below it too.
        let laid = if s.level == own.id { 0 } else { s.drop_mm.0 };
        for (u, v) in x.inside(&s.contour, &holes) {
            push(end(u), end(v), top - s.thickness_mm.0, top + laid);
        }
    }
    out
}

/// What a wall of the lowest storey stands on, no more than this under its floor.
const DOWN_MM: i64 = 500;

/// The tops of the grade beams along a wall and of the rafts under it, with where along
/// it, above the floor `z0`.
fn feet(p: &Project, x: &Axis, z0: i64) -> Vec<(f64, f64, i64)> {
    let mut out = Vec::new();
    for f in &p.structure.footings {
        let top = f.top_z_mm.0 - z0;
        if !(-DOWN_MM..0).contains(&top) {
            continue;
        }
        match (f.kind, &f.a, &f.b, &f.contour) {
            (FootingKind::GradeBeam, Some(a), Some(b), _) => {
                if let (Some(a), Some(b)) = (node(p, a), node(p, b)) {
                    if x.on(a) && x.on(b) {
                        let (u, v) = (x.at(a), x.at(b));
                        out.push((u.min(v), u.max(v), top));
                    }
                }
            }
            (FootingKind::Raft, _, _, Some(c)) => {
                out.extend(x.inside(c, &[]).into_iter().map(|(u, v)| (u, v, top)));
            }
            _ => {}
        }
    }
    out
}

/// The pieces of the body of `w`, in order along its axis, one over another from the
/// lowest. A wall the model does not resolve (no level), a wall of zero length and one
/// with nothing left of it give its full size, a piece from bend to bend of its top, so the
/// writer reports the fault where it always did.
pub fn wall_pieces(p: &Project, w: &Wall) -> Vec<Piece> {
    let left = wall_left(p, w);
    if !left.is_empty() {
        return left;
    }
    let whole = |q: &[(f64, f64)]| Piece {
        from_mm: q[0].0,
        to_mm: q[1].0,
        base_mm: 0,
        height_mm: q[0].1 as i64,
        height_to_mm: q[1].1 as i64,
    };
    w.top().windows(2).map(whole).collect()
}

/// What is laid of `w`, as [`wall_pieces`], and nothing where all of it is within the frame: a
/// short wall between a column and the next wall.
pub fn wall_left(p: &Project, w: &Wall) -> Vec<Piece> {
    let x = Axis::of(w);
    let len = x.len;
    let Some(lvl) = level(p, &w.level).filter(|_| len > 0.0) else {
        return Vec::new();
    };
    let z0 = lvl.elevation_mm.0;
    // The walls that meet at an end share its corner.
    let (s0, s1) = (-joint(p, w, x.a, x.b), len + joint(p, w, x.b, x.a));
    let high = w.most_height().0;
    let ty = p.lib.wall_types.iter().find(|t| t.id == w.wall_type);
    let mut cut: Vec<Solid> = solids(p, &x, lvl, [s0, s1], ty.map(|t| t.faces()));
    // A parapet begins on its slab, under the floor of the storey.
    let terrace = crate::terrace::parapet_of(p, w);
    let sky = terrace.and_then(|s| Some((s, s.open_sky.as_ref()?)));
    let foot = sky.map_or(0, |(s, sky)| -crate::terrace::drop_mm(s, sky));
    cut.retain(|c| c.top > foot && c.bottom < high && c.to > c.from);
    cut.sort_by_key(|c| (c.bottom, c.top));
    let feet = feet(p, &x, z0);

    // Cut the axis where a part of the frame starts or ends.
    let ends = |t: f64| t > s0 && t < s1;
    let mut at: Vec<f64> = vec![s0, s1];
    at.extend(cut.iter().flat_map(|c| [c.from, c.to]).filter(|t| ends(*t)));
    at.extend(feet.iter().flat_map(|f| [f.0, f.1]).filter(|t| ends(*t)));
    let bends: Vec<f64> = w.bends.iter().map(|q| q.at_mm.0 as f64).collect();
    at.extend(bends.iter().copied().filter(|t| ends(*t)));
    at.sort_by(f64::total_cmp);
    at.dedup();
    let top_line = w.top();
    let line = |t: f64| on_line(&top_line, t);
    let mut pieces: Vec<Piece> = Vec::new();
    for pair in at.windows(2) {
        let (u, v) = (pair[0], pair[1]);
        let mid = (u + v) / 2.0;
        // The gaps between the parts of the frame, from the lowest.
        let mut from = feet
            .iter()
            .filter(|f| f.0 <= mid && mid <= f.1)
            .map(|f| f.2)
            .max()
            .unwrap_or(foot);
        let mut free: Vec<(i64, Option<i64>)> = Vec::new();
        for c in cut.iter().filter(|c| c.from <= u && v <= c.to) {
            if c.bottom > from {
                free.push((from, Some(c.bottom)));
            }
            from = from.max(c.top);
        }
        free.push((from, None));
        for (base, top) in free {
            for (u, v, top) in under(&line, u, v, base, top) {
                let whole_mm = |t: f64| (line(t) + 0.5).floor() as i64;
                let piece = match top {
                    Some(h) => Piece::flat(u, v, base, h),
                    None if line(u) == line(v) => Piece::flat(u, v, base, whole_mm(u)),
                    None => Piece {
                        from_mm: u,
                        to_mm: v,
                        base_mm: base,
                        height_mm: whole_mm(u).max(base),
                        height_to_mm: whole_mm(v).max(base),
                    },
                };
                if piece.height_mm.max(piece.height_to_mm) <= base {
                    continue;
                }
                // It goes on from the piece before it, or begins, as it does where the top
                // bends.
                let bent = !piece.is_flat() && bends.contains(&piece.from_mm);
                let before = pieces.iter_mut().find(|q| {
                    q.to_mm == piece.from_mm
                        && q.base_mm == piece.base_mm
                        && q.is_flat() == piece.is_flat()
                        && q.height_to_mm == piece.height_mm
                        && !bent
                });
                match before {
                    Some(q) => {
                        q.to_mm = piece.to_mm;
                        q.height_to_mm = piece.height_to_mm;
                    }
                    None => pieces.push(piece),
                }
            }
        }
    }
    pieces.sort_by(|a, b| (a.from_mm.total_cmp(&b.from_mm)).then(a.base_mm.cmp(&b.base_mm)));
    pieces
}

/// The part of the gap from `base` up to `top` between `u` and `v` that lies under the
/// top of the wall, `line`: where the line cuts one of the two the part is cut there.
/// Each comes with its flat top, `None` where the line is the top.
fn under(
    line: &dyn Fn(f64) -> f64,
    u: f64,
    v: f64,
    base: i64,
    top: Option<i64>,
) -> Vec<(f64, f64, Option<i64>)> {
    let (lu, lv) = (line(u), line(v));
    let mut at = vec![u, v];
    for h in [Some(base), top].into_iter().flatten().map(|h| h as f64) {
        if (h - lu) * (h - lv) < 0.0 {
            at.push(u + (v - u) * (h - lu) / (lv - lu));
        }
    }
    at.sort_by(f64::total_cmp);
    at.dedup();
    at.windows(2)
        .filter_map(|q| {
            let mid = line((q[0] + q[1]) / 2.0);
            if mid <= base as f64 {
                return None;
            }
            Some((q[0], q[1], top.filter(|&h| h as f64 <= mid)))
        })
        .collect()
}

/// A ring of points in whole millimetres.
pub type Ring = Vec<(i64, i64)>;

fn ring(c: &Poly) -> Ring {
    c.points().iter().map(|q| (q.x, q.y)).collect()
}

/// The parts of a slab beside the openings of stairs in it: the outer contour of each and
/// its holes. An opening at the edge of the slab takes a bite out of it (PR 4.2).
pub fn slab_parts(contour: &[Xy], wells: &[crate::Rect]) -> Vec<(Ring, Vec<Ring>)> {
    let slab = Poly::new(contour.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect());
    let wells: Vec<Poly> = wells.iter().map(well).collect();
    match sikkatu_geom::without(&slab, &wells) {
        Ok(r) if !wells.is_empty() && !r.is_empty() => r
            .shapes
            .iter()
            .map(|s| (ring(&s.outer), s.holes.iter().map(ring).collect()))
            .collect(),
        _ => vec![(ring(&slab), Vec::new())],
    }
}

fn well(r: &crate::Rect) -> Poly {
    let (a, b) = (r.min, r.max);
    sikkatu_geom::ortho::Rect::new(a.0 .0, a.1 .0, b.0 .0, b.1 .0).poly()
}

/// The floor of a room free of walls, in parts: the outer contour of each and its holes
/// (a pier in the middle of the room). The contour of the room runs along the axes of its
/// walls; here it runs along their faces (PR 3.16). Its own contour when the walls leave
/// nothing of it.
pub fn free_floor(p: &Project, s: &Space) -> Vec<(Ring, Vec<Ring>)> {
    let room = Poly::new(s.contour.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect());
    let mut bodies: Vec<Poly> = Vec::new();
    for w in p.arch.walls.iter().filter(|w| w.level == s.level) {
        let Some(ty) = p.lib.wall_types.iter().find(|t| t.id == w.wall_type) else {
            continue;
        };
        let (ax, ay) = (w.a.0 .0 as f64, w.a.1 .0 as f64);
        let (dx, dy) = (w.b.0 .0 as f64 - ax, w.b.1 .0 as f64 - ay);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            continue;
        }
        let (ux, uy) = (dx / len, dy / len);
        // The rooms are on the left of an outside wall; a terrace on its right begins where all
        // that covers it ends.
        let [inside, core] = ty.faces();
        let outside = core + ty.outside_mm() as f64;
        let whole = |v: f64| (v + 0.5).floor() as i64;
        let at = |t: f64, q: f64| Pt::new(whole(ax + ux * t - uy * q), whole(ay + uy * t + ux * q));
        // A column at the end of a wall is no wall: the floor stays the room's by the
        // faces of the walls, so the body here runs to the corner.
        let ends = |e: (i64, i64), o: (i64, i64)| joint(p, w, e, o).max(0.0);
        let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
        let (t0, t1) = (-ends(a, b), len + ends(b, a));
        bodies.push(Poly::new(vec![
            at(t0, -outside),
            at(t1, -outside),
            at(t1, inside),
            at(t0, inside),
        ]));
    }
    match sikkatu_geom::without(&room, &bodies) {
        Ok(r) if !r.is_empty() => r
            .shapes
            .iter()
            .map(|s| (ring(&s.outer), s.holes.iter().map(ring).collect()))
            .collect(),
        _ => vec![(ring(&room), Vec::new())],
    }
}

/// The floor of the lowest storey where it lies on the ground (PR 5.6): between the grade beams and
/// over those no wall stands on, round the columns.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundFloor {
    pub level: LvlId,
    /// The height of its top.
    pub top_mm: i64,
    /// Its parts: the outer contour of each, its holes, and how thick it is there.
    pub parts: Vec<(Ring, Vec<Ring>, i64)>,
}

/// The floor on the ground, `thick_mm` thick. There is none over a raft, nor where the frame has a
/// slab for it, nor before there is a foundation.
pub fn ground_floor(p: &Project, thick_mm: i64) -> Option<GroundFloor> {
    let low = p.levels.iter().min_by_key(|l| l.elevation_mm.0)?;
    let top = low.elevation_mm.0;
    let footings = &p.structure.footings;
    let raft = footings.iter().any(|f| f.kind == FootingKind::Raft);
    let deck = p.structure.slabs.iter().any(|s| s.level == low.id);
    if raft || deck || footings.is_empty() {
        return None;
    }
    let rooms = p.arch.spaces.iter().filter(|s| s.level == low.id);
    let points = |c: &[Xy]| Poly::new(c.iter().map(|q| Pt::new(q.0 .0, q.1 .0)).collect());
    let rooms: Vec<Poly> = rooms.map(|s| points(&s.contour)).collect();
    let around = |[x, y]: [i64; 2], [w, h]: [i64; 2]| {
        Rect::new(x - w / 2, y - h / 2, x + (w + 1) / 2, y + (h + 1) / 2)
    };
    // The grade beams with how thick the floor is over each.
    let mut beams: Vec<(Rect, i64)> = Vec::new();
    for f in footings.iter().filter(|f| f.kind == FootingKind::GradeBeam) {
        let (Some(a), Some(b), Some(sec)) = (&f.a, &f.b, &f.section) else {
            continue;
        };
        let over = top - f.top_z_mm.0;
        let ends = node(p, a).zip(node(p, b)).zip(section(p, sec));
        if let Some(((a, b), (wide, _))) = ends.filter(|_| over < thick_mm) {
            let half = |along: bool| if along { 0 } else { wide / 2 };
            let (x, y) = (half(a.1 == b.1), half(a.0 == b.0));
            let [x0, x1] = [a.0.min(b.0) - x, a.0.max(b.0) + x];
            let [y0, y1] = [a.1.min(b.1) - y, a.1.max(b.1) + y];
            beams.push((Rect::new(x0, y0, x1, y1), over));
        }
    }
    // What stands there in its stead: the columns, and the walls on the beams.
    let mut stands: Vec<Rect> = Vec::new();
    for c in &p.structure.columns {
        let here = c.bottom_z_mm.0 < top && c.top_z_mm.0 > top - thick_mm;
        let at = node(p, &c.node).zip(section(p, &c.section));
        if let Some(((x, y), (w, h))) = at.filter(|_| here) {
            let sides = if c.rotation_deg % 180 == 0 {
                [w, h]
            } else {
                [h, w]
            };
            stands.push(around([x, y], sides));
        }
    }
    for w in p.arch.walls.iter().filter(|w| w.level == low.id) {
        let ty = p.lib.wall_types.iter().find(|t| t.id == w.wall_type);
        let (x, Some(ty)) = (Axis::of(w), ty) else {
            continue;
        };
        let [inside, outside] = ty.faces();
        for q in wall_left(p, w).iter().filter(|q| q.base_mm < 0) {
            // Along the axis and to the left of it, where the rooms are.
            let at = |t: f64, v: f64| {
                let (dx, dy) = (x.dx as f64 / x.len, x.dy as f64 / x.len);
                let whole = |v: f64| (v + 0.5).floor() as i64;
                let (ax, ay) = (x.a.0 as f64, x.a.1 as f64);
                [whole(ax + dx * t - dy * v), whole(ay + dy * t + dx * v)]
            };
            let (a, b) = (at(q.from_mm, -outside), at(q.to_mm, inside));
            let low = [a[0].min(b[0]), a[1].min(b[1])];
            stands.push(Rect::new(low[0], low[1], a[0].max(b[0]), a[1].max(b[1])));
        }
    }
    let of = |all: &[Rect]| all.iter().map(Rect::poly).collect::<Vec<Poly>>();
    let taken = of(&beams.iter().map(|b| b.0).collect::<Vec<Rect>>());
    let stands = of(&stands);
    let all: Vec<&Poly> = rooms.iter().chain(&taken).chain(&stands).collect();
    let raster = Raster::new(&all, &[]);
    let whole = |of: &[Poly]| {
        let masks = of.iter().map(|q| raster.mask(q));
        masks.fold(raster.empty(), |a, b| or(&a, &b))
    };
    let free = minus(&whole(&rooms), &whole(&stands));
    let mut parts = Vec::new();
    let mut put = |m: &Mask, thick: i64| {
        parts.extend(
            contours(&raster, m)
                .into_iter()
                .map(|(outer, holes)| (outer, holes, thick)),
        );
    };
    put(&minus(&free, &whole(&taken)), thick_mm);
    // Over a beam the floor goes on, thinner; where two cross, over the higher one.
    let mut overs: Vec<i64> = beams.iter().map(|b| b.1).filter(|v| *v > 0).collect();
    overs.sort_unstable();
    overs.dedup();
    let mut before = whole(&of(&beams
        .iter()
        .filter(|b| b.1 <= 0)
        .map(|b| b.0)
        .collect::<Vec<_>>()));
    for over in overs {
        let own = beams.iter().filter(|b| b.1 == over).map(|b| b.0);
        let own = whole(&of(&own.collect::<Vec<Rect>>()));
        let new = minus(&own, &before);
        let here: Mask = free.iter().zip(&new).map(|(a, b)| *a && *b).collect();
        put(&here, over);
        before = or(&before, &own);
    }
    (!parts.is_empty()).then(|| GroundFloor {
        level: low.id.clone(),
        top_mm: top,
        parts,
    })
}

/// The pieces of a set of cells: the outer contour of each and its holes; one that touches itself
/// at a corner cell by cell.
fn contours(raster: &Raster, m: &Mask) -> Vec<(Ring, Vec<Ring>)> {
    let mut left = m.clone();
    let mut out = Vec::new();
    while let Some(k) = left.iter().position(|on| *on) {
        let piece = raster.piece_of(&left, k);
        left = minus(&left, &piece);
        let mut open = raster.holes(&piece);
        let outer = raster.outline(&raster.filled(&piece));
        let mut holes = Some(Vec::new());
        while let Some(k) = open.iter().position(|on| *on) {
            let hole = raster.piece_of(&open, k);
            open = minus(&open, &hole);
            holes = holes.and_then(|mut all: Vec<Ring>| {
                all.push(ring(&raster.outline(&hole)?));
                Some(all)
            });
        }
        match outer.zip(holes) {
            Some((outer, holes)) => out.push((ring(&outer), holes)),
            None => {
                let cells = piece.iter().enumerate().filter(|(_, on)| **on);
                out.extend(cells.map(|(k, _)| (ring(&raster.cell(k).poly()), Vec::new())));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BeamKind;

    fn house_a() -> Project {
        let text = include_str!("../../tests/fixtures/house-a/project.json");
        crate::from_json_str(text).expect("house-a parses")
    }

    fn wall<'p>(p: &'p Project, id: &str) -> &'p Wall {
        p.arch.walls.iter().find(|w| w.id.as_str() == id).unwrap()
    }

    /// The floor on the ground of `house-a` (PR 5.6) by hand, as in its `expected/quantities.md`: the
    /// rooms to the axes less the columns, 69.12 - 0.54 m2; its upper 100 mm lie between the walls
    /// on the grade beams, 63.93 m2, its lower 20 mm between these beams, 59.28 m2: 7.5786 m3. It is
    /// 120 mm thick, and 100 mm over a beam no wall stands on.
    #[test]
    fn the_floor_on_the_ground() {
        let p = house_a();
        let f = ground_floor(&p, 120).unwrap();
        assert_eq!((f.level.as_str(), f.top_mm), ("lvl-1", 0));
        let area = |r: &Ring| {
            let points = r.iter().map(|q| Pt::new(q.0, q.1)).collect();
            Poly::new(points).area()
        };
        let mm3: i128 = f
            .parts
            .iter()
            .map(|(outer, holes, thick)| {
                (area(outer) - holes.iter().map(area).sum::<i128>()) * *thick as i128
            })
            .sum();
        assert_eq!(mm3, 7_578_600_000);
        let mut thick: Vec<i64> = f.parts.iter().map(|q| q.2).collect();
        thick.sort_unstable();
        thick.dedup();
        assert_eq!(thick, [100, 120]);
        // None over a raft.
        let mut raft = p.clone();
        raft.structure.footings[0].kind = FootingKind::Raft;
        assert_eq!(ground_floor(&raft, 120), None);
        raft.structure.footings.clear();
        assert_eq!(ground_floor(&raft, 120), None);
    }

    #[test]
    fn walls_stop_at_the_columns_and_under_the_beams() {
        let p = house_a();
        // wal-1: 3000 mm on the axis between two columns 300 x 300, from the grade beam
        // 100 mm under the floor to a floor beam 200 x 300 at the top of the storey (3100).
        let w = wall(&p, "wal-1");
        assert_eq!(wall_pieces(&p, w), [Piece::flat(150.0, 2850.0, -100, 2800)]);
        // Every wall of house-a is under a beam and between two columns; those upstairs
        // stand on the floor.
        for w in &p.arch.walls {
            let pieces = wall_pieces(&p, w);
            assert_eq!(pieces.len(), 1, "{}", w.id.as_str());
            assert_eq!(pieces[0].height_mm, 2800, "{}", w.id.as_str());
            let base = if w.level.as_str() == "lvl-1" { -100 } else { 0 };
            assert_eq!(pieces[0].base_mm, base, "{}", w.id.as_str());
        }
    }

    /// Takes away the floor beams on the line y = 4000 except the one from x0 to x1.
    fn beams_on_line_4000(p: &mut Project, keep: Option<(i64, i64)>) {
        let q = p.clone();
        p.structure.beams.retain(|bm| {
            let (na, nb) = (node(&q, &bm.a).unwrap(), node(&q, &bm.b).unwrap());
            let on_line = na.1 == 4000 && nb.1 == 4000 && bm.kind == BeamKind::Floor;
            !on_line || keep == Some((na.0.min(nb.0), na.0.max(nb.0)))
        });
    }

    #[test]
    fn without_a_beam_the_slab_cuts_and_a_column_parts_the_wall() {
        let mut p = house_a();
        let w = wall(&p, "wal-1").clone();
        // Without the beam over wal-1 the slab slb-1 (lvl-2, 120 mm) still holds it.
        beams_on_line_4000(&mut p, None);
        assert_eq!(
            wall_pieces(&p, &w),
            [Piece::flat(150.0, 2850.0, -100, 2980)]
        );
        // Without the slabs too, the wall keeps the height of the storey.
        p.structure.slabs.clear();
        assert_eq!(wall_pieces(&p, &w)[0].height_mm, 3100);

        // A wall longer than its beam is cut only under the beam, and the column in the
        // middle of it parts it; without a column at its far end it runs to its node.
        let mut q = house_a();
        q.structure.slabs.clear();
        beams_on_line_4000(&mut q, Some((3000, 6000)));
        let mut long = w.clone();
        long.b = Xy::new(7000, 4000);
        assert_eq!(
            wall_pieces(&q, &long),
            [
                Piece::flat(150.0, 2850.0, -100, 2800),
                Piece::flat(3150.0, 4000.0, -100, 3100)
            ]
        );
    }

    /// A partition off the lines of the frame goes up to the slab, stops under the beam
    /// it crosses and keeps its height where the stair goes up through the slab.
    #[test]
    fn a_partition_goes_up_to_the_slab_and_under_a_beam_across() {
        let p = house_a();
        // Along x at y = 9000 through the beams at x = 6000 and 9600 (200 wide), the slab
        // between them open over the stair from 6850 to 8750.
        let mut w = wall(&p, "wal-1").clone();
        (w.a, w.b) = (Xy::new(5000, 9000), Xy::new(10000, 9000));
        w.external = false;
        assert_eq!(
            wall_pieces(&p, &w),
            [
                Piece::flat(0.0, 900.0, 0, 2980),
                Piece::flat(900.0, 1100.0, 0, 2800),
                Piece::flat(1100.0, 1850.0, 0, 2980),
                Piece::flat(1850.0, 3750.0, 0, 3100),
                Piece::flat(3750.0, 4500.0, 0, 2980),
                Piece::flat(4500.0, 4700.0, 0, 2800),
                Piece::flat(4700.0, 5000.0, 0, 2980),
            ]
        );
    }

    /// A wall a little aside of the line of its frame ends at the columns and under the beam that
    /// take half of it or more, and one that begins beside a column begins at its face.
    #[test]
    fn a_wall_beside_the_line_of_its_frame() {
        let p = house_a();
        // wal-1, 200 mm thick, between columns of 300 mm at x = 3000 and 6000, under a beam 200 mm
        // wide; over it the slab of 120 mm.
        let moved = |aside: i64, from: i64| {
            let mut w = wall(&p, "wal-1").clone();
            (w.a, w.b) = (
                Xy::new(3000 + from, 4000 + aside),
                Xy::new(6000, 4000 + aside),
            );
            wall_pieces(&p, &w)
        };
        assert_eq!(moved(100, 0), [Piece::flat(150.0, 2850.0, 0, 2800)]);
        assert_eq!(moved(101, 0), [Piece::flat(150.0, 2850.0, 0, 2980)]);
        assert_eq!(moved(150, 0), [Piece::flat(150.0, 2850.0, 0, 2980)]);
        // At the face of the wall across it, past the column.
        assert_eq!(moved(151, 0)[0].from_mm, 100.0);
        assert_eq!(moved(0, 100), [Piece::flat(50.0, 2750.0, -100, 2800)]);
    }

    #[test]
    fn a_wall_off_the_model_keeps_its_size() {
        let p = house_a();
        let mut w = wall(&p, "wal-1").clone();
        w.level = crate::LvlId::new(9);
        assert_eq!(wall_pieces(&p, &w), [Piece::flat(0.0, 3000.0, 0, 3100)]);
    }

    fn sloping(from_mm: f64, to_mm: f64, base_mm: i64, h: (i64, i64)) -> Piece {
        Piece {
            from_mm,
            to_mm,
            base_mm,
            height_mm: h.0,
            height_to_mm: h.1,
        }
    }

    #[test]
    fn a_wall_under_a_shed_roof_slopes_and_goes_on_over_a_beam() {
        let p = house_a();
        let mut w = wall(&p, "wal-1").clone();
        // Without anything over it: 3100 at a, 3700 at b over 3000, the line rises
        // 0.2 mm per mm from the face of the column at 150.
        let mut bare = p.clone();
        bare.structure.slabs.clear();
        beams_on_line_4000(&mut bare, None);
        w.height_b_mm = Some(crate::Mm(3700));
        assert_eq!(
            wall_pieces(&bare, &w),
            [sloping(150.0, 2850.0, -100, (3130, 3670))]
        );
        // The floor beam (2800 to 3100) parts it: under the beam, and over it.
        assert_eq!(
            wall_pieces(&p, &w),
            [
                Piece::flat(150.0, 2850.0, -100, 2800),
                sloping(150.0, 2850.0, 3100, (3130, 3670))
            ]
        );
        // From 2500 to 3100 the line meets the underside at 1500: sloping up to it,
        // flat under the beam after it.
        w.height_mm = crate::Mm(2500);
        w.height_b_mm = Some(crate::Mm(3100));
        assert_eq!(
            wall_pieces(&p, &w),
            [
                sloping(150.0, 1500.0, -100, (2530, 2800)),
                Piece::flat(1500.0, 2850.0, -100, 2800)
            ]
        );
        // From 2950 to 3550 it comes out of the top of the beam at 750: a wedge.
        w.height_mm = crate::Mm(2950);
        w.height_b_mm = Some(crate::Mm(3550));
        assert_eq!(
            wall_pieces(&p, &w)[1],
            sloping(750.0, 2850.0, 3100, (3100, 3520))
        );
    }

    /// A gable (PR 5.7): the wall rises to the ridge and falls again, in two pieces that meet
    /// there; the beam of the storey parts it as it does a wall under a shed roof.
    #[test]
    fn a_gable_bends_under_the_ridge() {
        let p = house_a();
        let mut w = wall(&p, "wal-1").clone();
        let bend = |at: i64, height: i64| crate::Bend {
            at_mm: crate::Mm(at),
            height_mm: crate::Mm(height),
        };
        w.bends = vec![bend(1500, 3700)];
        assert_eq!(
            wall_pieces(&p, &w),
            [
                Piece::flat(150.0, 2850.0, -100, 2800),
                sloping(150.0, 1500.0, 3100, (3160, 3700)),
                sloping(1500.0, 2850.0, 3100, (3700, 3160)),
            ]
        );
        // Between two bends of one height the top is level: a wall under a hip set back
        // from its corners.
        w.bends = vec![bend(1000, 3700), bend(2000, 3700)];
        assert_eq!(
            wall_pieces(&p, &w)[1..],
            [
                sloping(150.0, 1000.0, 3100, (3190, 3700)),
                Piece::flat(1000.0, 2000.0, 3100, 3700),
                sloping(2000.0, 2850.0, 3100, (3700, 3190)),
            ]
        );
        // Off the model it keeps its size, bends and all.
        w.level = crate::LvlId::new(9);
        assert_eq!(
            wall_pieces(&p, &w),
            [
                sloping(0.0, 1000.0, 0, (3100, 3700)),
                Piece::flat(1000.0, 2000.0, 0, 3700),
                sloping(2000.0, 3000.0, 0, (3700, 3100)),
            ]
        );
        assert_eq!((w.least_height().0, w.most_height().0), (3100, 3700));
        assert_eq!(w.lowest_over(900.0, 2500.0), 3400.0);
        assert_eq!((w.top_at(500.0), w.top_at(1700.0)), (3400.0, 3700.0));
    }

    /// Over the columns that stop at the top of the storey a raised wall fills its corner
    /// again.
    #[test]
    fn a_raised_wall_goes_on_over_its_columns() {
        let mut p = house_a();
        for c in &mut p.structure.columns {
            c.top_z_mm = crate::Mm(3100);
        }
        let mut w = wall(&p, "wal-1").clone();
        w.height_mm = crate::Mm(3600);
        let v = wall_pieces(&p, &w);
        assert_eq!(v[1], Piece::flat(150.0, 2850.0, -100, 2800));
        // The corner at x = 3000 belongs to this wall now, the higher of the two.
        assert_eq!(v[0], Piece::flat(-100.0, 3000.0, 3100, 3600));
        assert_eq!(v.len(), 2);
    }

    /// Whatever the frame: a point of the face of a wall is in one of its pieces or in a
    /// part of the frame, never in both, and never in two pieces.
    #[test]
    fn the_pieces_and_the_frame_fill_the_wall_once() {
        let text = include_str!("../../tests/fixtures/house-b/project.json");
        let mut p = crate::from_json_str(text).expect("house-b parses");
        let roof = |w: &Wall| w.level.as_str() == "lvl-2" && w.external;
        for (i, w) in p.arch.walls.iter_mut().filter(|w| roof(w)).enumerate() {
            w.height_mm = crate::Mm(3000 + 300 * (i as i64 % 5));
            w.height_b_mm = Some(crate::Mm(3000 + 370 * (i as i64 * 3 % 5)));
            // Some of them bend, up or down, once or twice.
            let far = w.length() as i64;
            for k in 1..=i as i64 % 3 {
                w.bends.push(crate::Bend {
                    at_mm: crate::Mm(far * k / 3),
                    height_mm: crate::Mm(2900 + 410 * ((i as i64 + k) * 2 % 5)),
                });
            }
        }
        let mut seen = 0;
        for w in &p.arch.walls {
            let x = Axis::of(w);
            let own = level(&p, &w.level).unwrap();
            let (s0, s1) = (-joint(&p, w, x.a, x.b), x.len + joint(&p, w, x.b, x.a));
            let cut = solids(&p, &x, own, [s0, s1], None);
            let pieces = wall_pieces(&p, w);
            let steps = ((s1 - s0) / 97.0) as i64;
            for i in 0..steps {
                let t = s0 + 48.7 + 97.0 * i as f64;
                for z in (7..5000).step_by(61).map(f64::from) {
                    let part = |f: f64| f.clamp(0.0, 1.0);
                    let line = w.top_at(t.clamp(0.0, x.len));
                    let frame = cut.iter().any(|c| {
                        c.from < t && t < c.to && (c.bottom as f64) < z && z < c.top as f64
                    });
                    let inside = pieces
                        .iter()
                        .filter(|q| {
                            let u = part((t - q.from_mm) / (q.to_mm - q.from_mm));
                            let top =
                                q.height_mm as f64 + (q.height_to_mm - q.height_mm) as f64 * u;
                            q.from_mm < t && t < q.to_mm && q.base_mm as f64 <= z && z < top
                        })
                        .count();
                    // Rounding to whole millimetres at the sloping top.
                    if (z - line).abs() > 2.0 {
                        let want = usize::from(z < line && !frame);
                        assert_eq!(inside, want, "{} at {t}, {z}", w.id);
                        seen += want;
                    }
                }
            }
        }
        assert!(seen > 10_000, "{seen}");
    }

    /// A slab with an opening at its edge is what is left of it; one inside is a hole.
    #[test]
    fn a_slab_without_its_openings() {
        let ring = |x0: i64, y0: i64, x1: i64, y1: i64| {
            vec![
                Xy::new(x0, y0),
                Xy::new(x1, y0),
                Xy::new(x1, y1),
                Xy::new(x0, y1),
            ]
        };
        let hole = |x0: i64, y0: i64, x1: i64, y1: i64| crate::Rect {
            min: Xy::new(x0, y0),
            max: Xy::new(x1, y1),
        };
        let area = |v: &[(Ring, Vec<Ring>)]| -> i128 {
            let of = |r: &Ring| Poly::new(r.iter().map(|&(x, y)| Pt::new(x, y)).collect()).area();
            v.iter()
                .map(|(o, h)| of(o) - h.iter().map(of).sum::<i128>())
                .sum()
        };
        let slab = ring(0, 0, 4000, 5000);
        let inner = slab_parts(&slab, &[hole(1000, 1000, 2000, 3000)]);
        assert_eq!((inner.len(), inner[0].1.len()), (1, 1));
        assert_eq!(area(&inner), 20_000_000 - 2_000_000);
        // At the edge and beyond it: a bite, no hole.
        let edge = slab_parts(&slab, &[hole(-500, 1000, 1000, 3000)]);
        assert_eq!((edge.len(), edge[0].1.len()), (1, 0));
        assert_eq!(area(&edge), 20_000_000 - 2_000_000);
        // Across the whole slab: two parts.
        let across = slab_parts(&slab, &[hole(0, 1000, 4000, 3000)]);
        assert_eq!(across.len(), 2);
        assert_eq!(area(&across), 12_000_000);
        assert_eq!(
            slab_parts(&slab, &[]),
            [(vec![(0, 0), (4000, 0), (4000, 5000), (0, 5000)], Vec::new())]
        );
    }

    /// Walls of house-a without its frame: only their axes and thicknesses.
    fn bare(names: &[(&str, [i64; 4], bool)]) -> Project {
        let mut p = house_a();
        p.structure = Default::default();
        let of = |p: &Project, external: bool| {
            let w = p.arch.walls.iter().find(|w| w.external == external);
            w.unwrap().clone()
        };
        let (thick, thin) = (of(&p, true), of(&p, false));
        p.arch.walls = names
            .iter()
            .enumerate()
            .map(|(k, (_, r, external))| {
                let mut w = if *external { &thick } else { &thin }.clone();
                w.id = crate::WalId::new(k as u64 + 1);
                w.a = crate::Xy::new(r[0], r[1]);
                w.b = crate::Xy::new(r[2], r[3]);
                w
            })
            .collect();
        p
    }

    fn runs(p: &Project) -> Vec<(f64, f64)> {
        p.arch
            .walls
            .iter()
            .map(|w| {
                let v = wall_pieces(p, w);
                (v[0].from_mm, v[v.len() - 1].to_mm)
            })
            .collect()
    }

    /// Outside walls 200 mm thick and partitions of 100 mm meet at a corner, a T, a cross
    /// and in one line: the corner is filled once.
    #[test]
    fn walls_share_their_corners() {
        // A corner: the wall along X fills it, the one along Y stops at its face.
        let l = bare(&[
            ("south", [0, 0, 5000, 0], true),
            ("west", [0, 0, 0, 4000], true),
        ]);
        assert_eq!(runs(&l), [(-100.0, 5000.0), (100.0, 4000.0)]);
        // A partition stops at the face of an outside wall, whether that wall goes on in
        // one piece or in two.
        let t = bare(&[
            ("south", [0, 0, 5000, 0], true),
            ("partition", [2000, 0, 2000, 4000], false),
        ]);
        assert_eq!(runs(&t), [(0.0, 5000.0), (100.0, 4000.0)]);
        let two = bare(&[
            ("south a", [0, 0, 2000, 0], true),
            ("south b", [5000, 0, 2000, 0], true),
            ("partition", [2000, 4000, 2000, 0], false),
        ]);
        assert_eq!(runs(&two), [(0.0, 2000.0), (0.0, 3000.0), (0.0, 3900.0)]);
        // Four partitions: the two along X meet, the two along Y stop at their faces.
        let x = bare(&[
            ("w", [0, 0, 2000, 0], false),
            ("e", [2000, 0, 4000, 0], false),
            ("s", [2000, -2000, 2000, 0], false),
            ("n", [2000, 0, 2000, 2000], false),
        ]);
        assert_eq!(
            runs(&x),
            [(0.0, 2000.0), (0.0, 2000.0), (0.0, 1950.0), (50.0, 2000.0)]
        );
        // An outside wall that goes on as a partition behind the wall across it (100 mm):
        // the thicker one takes the corner, the thinner one starts behind it.
        let mixed = bare(&[
            ("w", [0, 0, 2000, 0], true),
            ("e", [2000, 0, 4000, 0], false),
            ("n", [2000, 0, 2000, 2000], false),
        ]);
        assert_eq!(
            runs(&mixed),
            [(0.0, 2050.0), (50.0, 2000.0), (100.0, 2000.0)]
        );
        // The guard of a gallery, a metre high, stops at the wall of the storey.
        let mut g = bare(&[
            ("guard", [0, 0, 2000, 0], false),
            ("wall", [0, 0, 0, 2000], false),
        ]);
        g.arch.walls[0].height_mm = crate::Mm(1000);
        assert_eq!(runs(&g), [(50.0, 2000.0), (-50.0, 2000.0)]);
    }

    #[test]
    fn the_free_floor_of_a_room_runs_along_the_faces() {
        let mut p = bare(&[
            ("south", [0, 0, 5000, 0], true),
            ("east", [5000, 0, 5000, 4000], true),
            ("north", [5000, 4000, 0, 4000], true),
            ("west", [0, 4000, 0, 0], true),
            // A pier in the room and a stub off the north wall.
            ("pier", [2000, 1500, 2400, 1500], false),
            ("stub", [4000, 4000, 4000, 3000], false),
        ]);
        let mut room = p.arch.spaces[0].clone();
        room.contour = [(0, 0), (5000, 0), (5000, 4000), (0, 4000)]
            .iter()
            .map(|&(x, y)| crate::Xy::new(x, y))
            .collect();
        let area = |v: &[(Ring, Vec<Ring>)]| -> i128 {
            let of = |r: &Ring| Poly::new(r.iter().map(|&(x, y)| Pt::new(x, y)).collect()).area();
            v.iter()
                .map(|(o, h)| of(o) - h.iter().map(of).sum::<i128>())
                .sum()
        };
        let f = free_floor(&p, &room);
        assert_eq!((f.len(), f[0].1.len()), (1, 1));
        assert_eq!(area(&f), 4800 * 3800 - 400 * 100 - 900 * 100);
        // No walls: the contour itself.
        p.arch.walls.clear();
        assert_eq!(area(&free_floor(&p, &room)), 5000 * 4000);
    }
}
