// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the body of a wall is. A wall of the model is an infill of the frame: its axis
//! runs from grid node to grid node and its height is that of the storey, so taken
//! literally it would run through the columns at its ends and through the beam and the
//! slab above it. The body is what is left: from the face of the column at one end to
//! the face of the column at the other, and from the floor up to the underside of the
//! beam (or, where no beam runs along it, of the slab) above. The model keeps its
//! parameters; only the solid is cut.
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
use sikkatu_model::{BeamKind, Level, Node, Project, SecId, Wall};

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

    // The faces of the columns at the two ends.
    let trim = |end: (i64, i64)| -> f64 {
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
        half
    };
    let (s0, s1) = (trim(a), len - trim(b));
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
        let (u, v) = (at(na), at(nb));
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
}
