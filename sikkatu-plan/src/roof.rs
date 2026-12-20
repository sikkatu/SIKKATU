// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 8 of the candidates: the roof over the outline, flat or shed (`data/roof.json`);
//! a gable or hip roof the brief asks for is shed until PR 5.7 builds them, and the
//! answer says so. The plane of a roof is its underside: a flat roof lies on the top of
//! the walls of the highest storey; a shed roof rises across the short side of the
//! outline from the top of the low wall, the high edge on the side nearest north, by the
//! slope (the brief's, else the kind's), with the overhang all round. Under a shed roof
//! the outside walls of the highest storey rise to its underside: the high wall level
//! with it, the walls along the slope with a slanted top (`height_b_mm`), so no gap is
//! left under the roof. Heights are whole millimetres; the tangent of the slope comes
//! from `libm`, so every machine gives the same ones.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::catalog::roof_rules;
use sikkatu_model::{Deg, Mm, Project, RofId, Roof, RoofKind, RoofPlane, RoofWishKind, WalId, Xyz};
use sikkatu_verify::layout::wall_line;
use sikkatu_verify::plan::levels_in_order;

/// The roof of a variant and the walls it raises: (wall, height at `a`, height at `b`
/// when it differs).
#[derive(Clone, Debug)]
pub struct Built {
    pub roof: Roof,
    pub raised: Vec<(WalId, Mm, Option<Mm>)>,
    /// The brief asked for a pitched roof the generator does not make yet.
    pub pitched_later: bool,
}

/// The kind of roof for the brief of `p`, and whether a pitched wish waits for PR 5.7.
pub fn kind_for(p: &Project) -> (RoofKind, bool) {
    let r = roof_rules();
    match p.brief.roof.as_ref().map(|w| w.value.kind) {
        Some(RoofWishKind::Flat) => (RoofKind::Flat, false),
        Some(RoofWishKind::Shed) => (RoofKind::Shed, false),
        Some(RoofWishKind::Gable | RoofWishKind::Hip) => (r.pitched_now, true),
        Some(RoofWishKind::Any) | None => (r.default_kind, false),
    }
}

/// The roof over the outline `fp` of the plan of `p`.
pub fn place(p: &Project, fp: &Rect) -> Option<Built> {
    let (kind, pitched_later) = kind_for(p);
    let data = roof_rules().of(kind);
    let wished = p
        .brief
        .roof
        .as_ref()
        .and_then(|w| w.value.slope_deg)
        .map(|d| d.0);
    let slope = match kind {
        RoofKind::Flat => 0.0,
        _ if pitched_later => data.slope_deg,
        _ => wished.unwrap_or(data.slope_deg),
    };
    let id = RofId::new(p.meta.next_id.get("rof").copied().unwrap_or(1).max(1));
    let mut built = over_rect(p, fp, kind, slope, data.overhang_mm, data.thickness_mm, id)?;
    built.pitched_later = pitched_later;
    Some(built)
}

/// The roof again over the plan of `p` as an edit left it (PR 3.14), the way the
/// generator roofs a plan: over the outline of the highest storey, the roof the brief
/// asks for when that outline is a rectangle ([`place`]), a flat one otherwise
/// ([`place_outline`]). It keeps the id and the origin of `old`.
pub fn refit(p: &Project, old: &Roof) -> Option<Built> {
    let order = levels_in_order(p);
    let top = order.last()?;
    // With the opening over a room two storeys high below it (PR 3.15).
    let voids: Vec<Vec<sikkatu_model::Xy>> = crate::build::void_cells(p, &top.id)
        .iter()
        .map(crate::build::rect_contour)
        .collect();
    let rooms: Vec<&[sikkatu_model::Xy]> = p
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == top.id)
        .map(|s| s.contour.as_slice())
        .chain(voids.iter().map(Vec::as_slice))
        .collect();
    let xs = rooms.iter().flat_map(|c| c.iter().map(|v| v.0 .0));
    let ys = rooms.iter().flat_map(|c| c.iter().map(|v| v.1 .0));
    let fp = Rect::new(xs.clone().min()?, ys.clone().min()?, xs.max()?, ys.max()?);
    let area: i128 = rooms
        .iter()
        .map(|c| sikkatu_model::units::poly(c).area())
        .sum();
    let mut built = if area == fp.area() {
        place(p, &fp)?
    } else {
        place_outline(p, &crate::sketch::outline_of(&rooms)?)?
    };
    built.roof.id = old.id.clone();
    built.roof.origin = old.origin.clone();
    Some(built)
}

/// A roof of `kind` and `slope` over the rectangle `fp` with the overhang `o` all round.
fn over_rect(
    p: &Project,
    fp: &Rect,
    kind: RoofKind,
    slope: f64,
    o: i64,
    thickness: i64,
    id: RofId,
) -> Option<Built> {
    let order = levels_in_order(p);
    let top = order.last()?;
    let z_top = top.elevation_mm.0 + top.height_mm.0;
    let (x0, y0, x1, y1) = (fp.x0 - o, fp.y0 - o, fp.x1 + o, fp.y1 + o);
    let mut raised = Vec::new();
    let planes_flat = kind == RoofKind::Flat || slope == 0.0;
    let planes = if planes_flat {
        vec![RoofPlane {
            points: vec![
                Xyz::new(x0, y0, z_top),
                Xyz::new(x1, y0, z_top),
                Xyz::new(x1, y1, z_top),
                Xyz::new(x0, y1, z_top),
            ],
        }]
    } else {
        let tan = libm::tan(slope / 180.0 * core::f64::consts::PI);
        // Across the short side; the high edge on the side whose outward normal points
        // the most to the north (north is +y turned by the angle of the site).
        let t = p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0) / 180.0
            * core::f64::consts::PI;
        let (nx, ny) = (-libm::sin(t), libm::cos(t));
        let along_y = fp.height() <= fp.width();
        // The rise runs along `along_y` (y from y0 to y1, or x); `up` true when it rises
        // toward the larger coordinate.
        let up = if along_y { ny >= 0.0 } else { nx >= 0.0 };
        let (lo, hi) = if along_y {
            (fp.y0, fp.y1)
        } else {
            (fp.x0, fp.x1)
        };
        let base = if up { lo } else { hi };
        let z = |c: i64| -> i64 {
            let d = if up { c - base } else { base - c };
            z_top + (d as f64 * tan).round() as i64
        };
        let pts = if along_y {
            vec![
                Xyz::new(x0, y0, z(y0)),
                Xyz::new(x1, y0, z(y0)),
                Xyz::new(x1, y1, z(y1)),
                Xyz::new(x0, y1, z(y1)),
            ]
        } else {
            vec![
                Xyz::new(x0, y0, z(x0)),
                Xyz::new(x1, y0, z(x1)),
                Xyz::new(x1, y1, z(x1)),
                Xyz::new(x0, y1, z(x0)),
            ]
        };
        // The outside walls of the highest storey up to the underside.
        for w in p
            .arch
            .walls
            .iter()
            .filter(|w| w.level == top.id && w.external)
        {
            let Some(_) = wall_line(w) else { continue };
            let at = |q: &sikkatu_model::Xy| if along_y { q.1 .0 } else { q.0 .0 };
            let (ha, hb) = (
                z(at(&w.a)) - top.elevation_mm.0,
                z(at(&w.b)) - top.elevation_mm.0,
            );
            if ha == w.height_mm.0 && hb == ha {
                continue;
            }
            raised.push((w.id.clone(), Mm(ha), (hb != ha).then_some(Mm(hb))));
        }
        vec![RoofPlane { points: pts }]
    };
    Some(Built {
        roof: Roof {
            id,
            kind: if planes_flat { RoofKind::Flat } else { kind },
            slope_deg: Deg(if planes_flat { 0.0 } else { slope }),
            overhang_mm: Mm(o),
            thickness_mm: Some(Mm(thickness)),
            planes,
            origin: None,
        },
        raised,
        pitched_later: false,
    })
}

/// The roof over an outline that is not a rectangle (an L-shaped house drawn by its
/// owner): flat, over the outline set out by the overhang of a flat roof all round; a
/// shed, gable or hip roof over such an outline waits for PR 5.7, and the answer says so
/// (`pitched_later` unless the brief asked for a flat roof). `outline` runs around the
/// lowest storey by the axes of its outside walls; every side is along x or y.
pub fn place_outline(p: &Project, outline: &[sikkatu_model::Xy]) -> Option<Built> {
    let (wished, _) = kind_for(p);
    let data = roof_rules().of(RoofKind::Flat);
    let id = RofId::new(p.meta.next_id.get("rof").copied().unwrap_or(1).max(1));
    let mut built = over_outline(p, outline, data.overhang_mm, data.thickness_mm, id)?;
    built.pitched_later = wished != RoofKind::Flat;
    Some(built)
}

/// A flat roof over `outline` set out by the overhang `o` all round.
fn over_outline(
    p: &Project,
    outline: &[sikkatu_model::Xy],
    o: i64,
    thickness: i64,
    id: RofId,
) -> Option<Built> {
    let order = levels_in_order(p);
    let top = order.last()?;
    let z_top = top.elevation_mm.0 + top.height_mm.0;
    let pts: Vec<sikkatu_geom::Pt> = outline
        .iter()
        .map(|v| sikkatu_geom::Pt::new(v.0 .0, v.1 .0))
        .collect();
    let ring = sikkatu_geom::Poly::new(pts).to_ccw();
    let ring = ring.points();
    let n = ring.len();
    if n < 4 {
        return None;
    }
    // Each side moves out by the overhang: counterclockwise the outside is on the right.
    let moved: Vec<(bool, i64)> = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if a.y == b.y {
                (true, if b.x > a.x { a.y - o } else { a.y + o })
            } else {
                (false, if b.y > a.y { a.x + o } else { a.x - o })
            }
        })
        .collect();
    let mut corners = Vec::new();
    for i in 0..n {
        // Corner i lies between side i - 1 and side i.
        let (prev, here) = (moved[(i + n - 1) % n], moved[i]);
        let (x, y) = match (prev.0, here.0) {
            (true, false) => (here.1, prev.1),
            (false, true) => (prev.1, here.1),
            _ => return None,
        };
        corners.push(sikkatu_geom::Pt::new(x, y));
    }
    // A notch narrower than twice the overhang closes up: the sides moved out cross. The
    // outline of the rooms grown by the overhang cell by cell is the roof then (PR 3.14).
    let moved_ring = sikkatu_geom::Poly::new(corners.clone());
    let sound = (0..n).all(|i| corners[i] != corners[(i + 1) % n])
        && moved_ring.is_ccw()
        && !moved_ring.self_intersects();
    if !sound {
        corners = grown(ring, o)?;
    }
    let points: Vec<Xyz> = corners.iter().map(|c| Xyz::new(c.x, c.y, z_top)).collect();
    Some(Built {
        roof: Roof {
            id,
            kind: RoofKind::Flat,
            slope_deg: Deg(0.0),
            overhang_mm: Mm(o),
            thickness_mm: Some(Mm(thickness)),
            planes: vec![RoofPlane { points }],
            origin: None,
        },
        raised: Vec::new(),
        pitched_later: false,
    })
}

/// The outline `ring` grown by `o` all round: the union of its cells, each grown by `o`.
fn grown(ring: &[sikkatu_geom::Pt], o: i64) -> Option<Vec<sikkatu_geom::Pt>> {
    let poly = sikkatu_geom::Poly::new(ring.to_vec());
    let ras = sikkatu_geom::ortho::Raster::new(&[&poly], &[]);
    let mask = ras.mask(&poly);
    let cells: Vec<Vec<sikkatu_model::Xy>> = mask
        .iter()
        .enumerate()
        .filter(|(_, on)| **on)
        .map(|(k, _)| {
            let c = ras.cell(k);
            let r = Rect::new(c.x0 - o, c.y0 - o, c.x1 + o, c.y1 + o);
            crate::build::rect_contour(&r)
        })
        .collect();
    let refs: Vec<&[sikkatu_model::Xy]> = cells.iter().map(|c| c.as_slice()).collect();
    let out = crate::sketch::outline_of(&refs)?;
    Some(
        out.iter()
            .map(|v| sikkatu_geom::Pt::new(v.0 .0, v.1 .0))
            .collect(),
    )
}
