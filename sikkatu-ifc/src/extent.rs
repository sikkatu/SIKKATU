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

use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::{BeamKind, Level, Node, Project, SecId, Wall};

/// One piece of the body of a wall: from `from_mm` to `to_mm` along the axis, counted
/// from the end `a`, and `height_mm` up from the floor of its storey.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub from_mm: f64,
    pub to_mm: f64,
    pub height_mm: i64,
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
    let whole = vec![Piece {
        from_mm: 0.0,
        to_mm: len,
        height_mm: w.height_mm.0,
    }];
    let Some(lvl) = level(p, &w.level) else {
        return whole;
    };
    if len == 0.0 {
        return whole;
    }
    let z0 = lvl.elevation_mm.0;
    let z1 = z0 + w.height_mm.0;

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
        if !(bottom > z0 && bottom < z1 && top >= z1) {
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
        if !(bottom > z0 && bottom < z1 && top >= z1) {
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
    let mut pieces: Vec<Piece> = Vec::new();
    for pair in cuts.windows(2) {
        let (u, v) = (pair[0], pair[1]);
        let top = covers
            .iter()
            .filter(|c| c.from <= u && c.to >= v)
            .map(|c| c.bottom)
            .fold(z1, i64::min);
        let height_mm = top - z0;
        match pieces.last_mut() {
            Some(last) if last.height_mm == height_mm => last.to_mm = v,
            _ => pieces.push(Piece {
                from_mm: u,
                to_mm: v,
                height_mm,
            }),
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
        assert_eq!(
            wall_pieces(&p, w),
            [Piece {
                from_mm: 150.0,
                to_mm: 2850.0,
                height_mm: 2700
            }]
        );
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
        assert_eq!(
            wall_pieces(&p, &w),
            [Piece {
                from_mm: 150.0,
                to_mm: 2850.0,
                height_mm: 2970
            }]
        );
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
                Piece {
                    from_mm: 150.0,
                    to_mm: 3000.0,
                    height_mm: 2700
                },
                Piece {
                    from_mm: 3000.0,
                    to_mm: 4000.0,
                    height_mm: 3100
                }
            ]
        );
    }

    #[test]
    fn a_wall_off_the_model_keeps_its_size() {
        let p = house_a();
        let mut w = wall(&p, "wal-1").clone();
        w.level = sikkatu_model::LvlId::new(9);
        assert_eq!(
            wall_pieces(&p, &w),
            [Piece {
                from_mm: 0.0,
                to_mm: 3000.0,
                height_mm: 3100
            }]
        );
    }
}
