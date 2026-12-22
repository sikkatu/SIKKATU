// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the body of a wall is. A wall of the model is an infill of the frame: its axis
//! runs from grid node to grid node and its height is that of the storey, so taken
//! literally it would run through the columns at its ends and through the beam and the
//! slab above it. The body is what is left: from the face of the column at one end to
//! the face of the column at the other, and from the floor up to the underside of the
//! beam (or, where no beam runs along it, of the slab) above. The model keeps its
//! parameters; only the solid is cut.
//!
//! Where walls meet without a column, their axes meet in a point and their bodies would
//! cover each other inside the corner and leave a notch outside it (PR 3.16). One line
//! of walls runs through the corner, the others stop at its face ([`joint`]): the line
//! of a wall that does not end there, else the higher one, the thicker one, an outside
//! one, the one that goes on behind the corner, the one along X. The bodies then fill
//! the corner once: the volume of the walls is the volume of the house.
//!
//! A beam counts when it runs along the axis of the wall (both its nodes on the line of
//! the wall) and the top of the wall lies within its depth; a slab counts when its
//! contour holds both ends and the middle of the wall (on its edge is enough) and the
//! top of the wall lies within its thickness. Where several of them are over one part
//! of the wall, the lowest underside wins. Decisions are taken on whole millimetres;
//! only the trim at a column of a wall off the axes of the grid is a fraction.
//!
//! A wall with a height of its own at the end `b` (a wall raised under a shed roof) has a
//! sloping top, the straight line between its two heights; something over it counts
//! where its underside is under the higher end and its top over the lower one, and the
//! top of each piece is the lower of that underside and the line, in whole millimetres.

use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::{BeamKind, Level, Node, Project, SecId, Space, Wall};

/// One piece of the body of a wall: from `from_mm` to `to_mm` along the axis, counted
/// from the end `a`, `height_mm` up from the floor of its storey at `from_mm` and
/// `height_to_mm` at `to_mm` (the same but under a sloping top).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub from_mm: f64,
    pub to_mm: f64,
    pub height_mm: i64,
    pub height_to_mm: i64,
}

impl Piece {
    fn flat(from_mm: f64, to_mm: f64, height_mm: i64) -> Piece {
        Piece {
            from_mm,
            to_mm,
            height_mm,
            height_to_mm: height_mm,
        }
    }
}

/// Something over part of the wall: from `from` to `to` along the axis, its underside
/// at `bottom` (absolute millimetres).
struct Cover {
    from: f64,
    to: f64,
    bottom: i64,
}

fn level<'p>(p: &'p Project, id: &sikkatu_model::LvlId) -> Option<&'p Level> {
    p.levels.iter().find(|l| &l.id == id)
}

fn node(p: &Project, n: &Node) -> Option<(i64, i64)> {
    let pos = |id: &sikkatu_model::GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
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
        let (ha, hb) = (v.height_mm.0 as f64, v.height_b().0 as f64);
        let top = ha + (hb - ha) * (x - from) as f64 / (to - from) as f64;
        for (high, reaches) in [(false, lo < x), (true, x < hi)] {
            if reaches {
                out.push(Arm {
                    along_x,
                    high,
                    half: ty.thickness_mm.0 as f64 / 2.0,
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
    let (a, b) = (rank(&mine), rank(&across));
    let order =
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
            .then(a.3.cmp(&b.3))
            .then(a.4.cmp(&b.4))
            .then(along_x.cmp(&!along_x));
    if order.is_lt() {
        return -half(&across);
    }
    // Along my line: alone I fill the corner; with a wall behind it the thicker one does.
    let up = if along_x {
        from.0 > at.0
    } else {
        from.1 > at.1
    };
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
        None => half(&across),
        Some(other) if own > other => half(&across),
        Some(other) if own < other => -half(&across),
        Some(_) => 0.0,
    }
}

/// The pieces of the body of `w`, in order along its axis. A wall the model does not
/// resolve (no level) and a wall of zero length give one piece of its full size, so the
/// writer reports the fault where it always did.
pub fn wall_pieces(p: &Project, w: &Wall) -> Vec<Piece> {
    let a = (w.a.0 .0, w.a.1 .0);
    let b = (w.b.0 .0, w.b.1 .0);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = ((dx * dx + dy * dy) as f64).sqrt();
    let (ha, hb) = (w.height_mm.0, w.height_b().0);
    let whole = vec![Piece {
        from_mm: 0.0,
        to_mm: len,
        height_mm: ha,
        height_to_mm: hb,
    }];
    let Some(lvl) = level(p, &w.level) else {
        return whole;
    };
    if len == 0.0 {
        return whole;
    }
    let z0 = lvl.elevation_mm.0;
    // The top of the wall: its highest and its lowest point.
    let z1 = z0 + ha.max(hb);
    let z1_low = z0 + ha.min(hb);

    // The faces of the columns at the two ends; without a column the walls that meet
    // there share the corner.
    let trim = |end: (i64, i64), other: (i64, i64)| -> f64 {
        let mut half: f64 = 0.0;
        for c in &p.structure.columns {
            if node(p, &c.node) != Some(end) || c.bottom_z_mm.0 >= z1 || c.top_z_mm.0 <= z0 {
                continue;
            }
            let Some((sb, sh)) = section(p, &c.section) else {
                continue;
            };
            let (sx, sy) = if c.rotation_deg % 180 == 0 {
                (sb, sh)
            } else {
                (sh, sb)
            };
            let along = (sx * dx.abs() + sy * dy.abs()) as f64 / (2.0 * len);
            half = half.max(along);
        }
        let past = joint(p, w, end, other);
        if half > 0.0 {
            half.max(-past)
        } else {
            -past
        }
    };
    let (s0, s1) = (trim(a, b), len - trim(b, a));
    if s1 <= s0 {
        return whole;
    }

    // What is over the wall: beams along its axis, slabs over all of it.
    let at = |q: (i64, i64)| ((q.0 - a.0) * dx + (q.1 - a.1) * dy) as f64 / len;
    let mut covers: Vec<Cover> = Vec::new();
    for bm in &p.structure.beams {
        let (Some(bl), Some(na), Some(nb), Some((_, depth))) = (
            level(p, &bm.level),
            node(p, &bm.a),
            node(p, &bm.b),
            section(p, &bm.section),
        ) else {
            continue;
        };
        let top = match bm.kind {
            BeamKind::Floor => bl.elevation_mm.0,
            BeamKind::Roof | BeamKind::Lintel => bl.elevation_mm.0 + bl.height_mm.0,
        };
        let bottom = top - depth;
        if !(bottom > z0 && bottom < z1 && top >= z1_low) {
            continue;
        }
        if cross(a, b, na) != 0 || cross(a, b, nb) != 0 {
            continue;
        }
        // A beam that reaches the end of the wall covers what fills the corner too.
        let end = |x: f64| {
            if x <= 0.0 {
                x.min(s0)
            } else if x >= len {
                x.max(s1)
            } else {
                x
            }
        };
        let (u, v) = (end(at(na)), end(at(nb)));
        let (from, to) = (u.min(v).max(s0), u.max(v).min(s1));
        if to > from {
            covers.push(Cover { from, to, bottom });
        }
    }
    let mid = ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
    for s in &p.structure.slabs {
        let Some(sl) = level(p, &s.level) else {
            continue;
        };
        let top = sl.elevation_mm.0;
        let bottom = top - s.thickness_mm.0;
        if !(bottom > z0 && bottom < z1 && top >= z1_low) {
            continue;
        }
        let contour = Poly::new(s.contour.iter().map(|q| Pt::new(q.0 .0, q.1 .0)).collect());
        let over = [a, b, mid]
            .iter()
            .all(|&(x, y)| contour.locate(Pt::new(x, y)) != Location::Outside);
        if over {
            covers.push(Cover {
                from: s0,
                to: s1,
                bottom,
            });
        }
    }

    // Cut the axis where a cover starts or ends; each part takes the lowest underside.
    let mut cuts: Vec<f64> = vec![s0, s1];
    for c in &covers {
        cuts.push(c.from);
        cuts.push(c.to);
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let under = |u: f64, v: f64| -> Option<i64> {
        covers
            .iter()
            .filter(|c| c.from <= u && c.to >= v)
            .map(|c| c.bottom - z0)
            .min()
    };
    let mut pieces: Vec<Piece> = Vec::new();
    if ha == hb {
        for pair in cuts.windows(2) {
            let (u, v) = (pair[0], pair[1]);
            let height_mm = under(u, v).map_or(ha, |h| h.min(ha));
            match pieces.last_mut() {
                Some(last) if last.height_mm == height_mm => last.to_mm = v,
                _ => pieces.push(Piece::flat(u, v, height_mm)),
            }
        }
        return pieces;
    }
    // A sloping top: the line between the two heights, under the covers.
    let line = |x: f64| ha as f64 + (hb - ha) as f64 * x / len;
    let whole_mm = |x: f64| (x + 0.5).floor() as i64;
    for pair in cuts.windows(2) {
        let (u, v) = (pair[0], pair[1]);
        let mut parts: Vec<(f64, f64, Option<i64>)> = Vec::new();
        match under(u, v) {
            None => parts.push((u, v, None)),
            Some(h) => {
                let (lu, lv) = (line(u), line(v));
                let hf = h as f64;
                if (hf - lu) * (hf - lv) < 0.0 {
                    // The underside crosses the line inside the part.
                    let x = u + (v - u) * (hf - lu) / (lv - lu);
                    let (first, second) = if lu < hf {
                        (None, Some(h))
                    } else {
                        (Some(h), None)
                    };
                    parts.push((u, x, first));
                    parts.push((x, v, second));
                } else if hf <= lu.min(lv) {
                    parts.push((u, v, Some(h)));
                } else {
                    parts.push((u, v, None));
                }
            }
        }
        for (u, v, flat) in parts {
            let piece = match flat {
                Some(h) => Piece::flat(u, v, h),
                None => Piece {
                    from_mm: u,
                    to_mm: v,
                    height_mm: whole_mm(line(u)),
                    height_to_mm: whole_mm(line(v)),
                },
            };
            match pieces.last_mut() {
                Some(last)
                    if last.height_mm == last.height_to_mm
                        && piece.height_mm == piece.height_to_mm
                        && last.height_mm == piece.height_mm =>
                {
                    last.to_mm = v
                }
                Some(last)
                    if last.height_mm != last.height_to_mm
                        && piece.height_mm != piece.height_to_mm
                        && last.height_to_mm == piece.height_mm =>
                {
                    last.to_mm = v;
                    last.height_to_mm = piece.height_to_mm;
                }
                _ => pieces.push(piece),
            }
        }
    }
    pieces
}

/// A ring of points in whole millimetres.
pub type Ring = Vec<(i64, i64)>;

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
        let half = ty.thickness_mm.0 as f64 / 2.0;
        let whole = |v: f64| (v + 0.5).floor() as i64;
        let at = |t: f64, q: f64| Pt::new(whole(ax + ux * t - uy * q), whole(ay + uy * t + ux * q));
        // A column at the end of a wall is no wall: the floor stays the room's by the
        // faces of the walls, so the body here runs to the corner.
        let ends = |e: (i64, i64), o: (i64, i64)| joint(p, w, e, o).max(0.0);
        let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
        let (t0, t1) = (-ends(a, b), len + ends(b, a));
        bodies.push(Poly::new(vec![
            at(t0, -half),
            at(t1, -half),
            at(t1, half),
            at(t0, half),
        ]));
    }
    let ring = |c: &Poly| -> Ring { c.points().iter().map(|q| (q.x, q.y)).collect() };
    match sikkatu_geom::without(&room, &bodies) {
        Ok(r) if !r.is_empty() => r
            .shapes
            .iter()
            .map(|s| (ring(&s.outer), s.holes.iter().map(&ring).collect()))
            .collect(),
        _ => vec![(ring(&room), Vec::new())],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house_a() -> Project {
        let text = include_str!("../../tests/fixtures/house-a/project.json");
        sikkatu_model::from_json_str(text).expect("house-a parses")
    }

    fn wall<'p>(p: &'p Project, id: &str) -> &'p Wall {
        p.arch.walls.iter().find(|w| w.id.as_str() == id).unwrap()
    }

    #[test]
    fn walls_stop_at_the_columns_and_under_the_beams() {
        let p = house_a();
        // wal-1: 3000 mm on the axis between two 300 x 300 columns, under a floor
        // beam 200 x 400 at the top of the first storey (3100).
        let w = wall(&p, "wal-1");
        assert_eq!(wall_pieces(&p, w), [Piece::flat(150.0, 2850.0, 2700)]);
        // Every wall of house-a is under a beam and between two columns.
        for w in &p.arch.walls {
            let pieces = wall_pieces(&p, w);
            assert_eq!(pieces.len(), 1, "{}", w.id.as_str());
            assert_eq!(pieces[0].height_mm, 2700, "{}", w.id.as_str());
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
    fn without_a_beam_the_slab_cuts_and_a_short_beam_cuts_its_part() {
        let mut p = house_a();
        let w = wall(&p, "wal-1").clone();
        // Without the beam over wal-1 the slab slb-1 (lvl-2, 130 mm) still holds it.
        beams_on_line_4000(&mut p, None);
        assert_eq!(wall_pieces(&p, &w), [Piece::flat(150.0, 2850.0, 2970)]);
        // Without the slabs too, the wall keeps the height of the storey.
        p.structure.slabs.clear();
        assert_eq!(wall_pieces(&p, &w)[0].height_mm, 3100);

        // A wall longer than its beam is cut only under the beam; without a column at
        // its far end it runs to its node.
        let mut q = house_a();
        q.structure.slabs.clear();
        beams_on_line_4000(&mut q, Some((3000, 6000)));
        let mut long = w.clone();
        long.b = sikkatu_model::Xy::new(7000, 4000);
        assert_eq!(
            wall_pieces(&q, &long),
            [
                Piece::flat(150.0, 3000.0, 2700),
                Piece::flat(3000.0, 4000.0, 3100)
            ]
        );
    }

    #[test]
    fn a_wall_off_the_model_keeps_its_size() {
        let p = house_a();
        let mut w = wall(&p, "wal-1").clone();
        w.level = sikkatu_model::LvlId::new(9);
        assert_eq!(wall_pieces(&p, &w), [Piece::flat(0.0, 3000.0, 3100)]);
    }

    #[test]
    fn a_wall_under_a_shed_roof_slopes_and_stops_under_a_beam() {
        let p = house_a();
        let mut w = wall(&p, "wal-1").clone();
        // Without anything over it: 3100 at a, 3700 at b over 3000, the line rises
        // 0.2 mm per mm from the face of the column at 150.
        let mut bare = p.clone();
        bare.structure.slabs.clear();
        beams_on_line_4000(&mut bare, None);
        w.height_b_mm = Some(sikkatu_model::Mm(3700));
        assert_eq!(
            wall_pieces(&bare, &w),
            [Piece {
                from_mm: 150.0,
                to_mm: 2850.0,
                height_mm: 3130,
                height_to_mm: 3670
            }]
        );
        // Under the floor beam (underside 2700) the whole top is the beam.
        assert_eq!(wall_pieces(&p, &w), [Piece::flat(150.0, 2850.0, 2700)]);
        // From 2500 to 3100 the line meets the underside at 1000: sloping up to it,
        // flat under the beam after it.
        w.height_mm = sikkatu_model::Mm(2500);
        w.height_b_mm = Some(sikkatu_model::Mm(3100));
        assert_eq!(
            wall_pieces(&p, &w),
            [
                Piece {
                    from_mm: 150.0,
                    to_mm: 1000.0,
                    height_mm: 2530,
                    height_to_mm: 2700
                },
                Piece::flat(1000.0, 2850.0, 2700)
            ]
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
                w.id = sikkatu_model::WalId::new(k as u64 + 1);
                w.a = sikkatu_model::Xy::new(r[0], r[1]);
                w.b = sikkatu_model::Xy::new(r[2], r[3]);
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
        g.arch.walls[0].height_mm = sikkatu_model::Mm(1000);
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
            .map(|&(x, y)| sikkatu_model::Xy::new(x, y))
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
