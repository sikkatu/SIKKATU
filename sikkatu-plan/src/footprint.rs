// SPDX-License-Identifier: AGPL-3.0-or-later
//! Step 2 of the candidates: the outline of the house, a rectangle in v1. Sizes go in
//! steps of `footprint_step_mm` around the area the storeys need, with the sides in a
//! ratio up to `footprint_aspect_max`, in both turns; where no house of such proportions
//! holds, longer ones up to `footprint_aspect_narrow` ([`Shape::Long`], PR 3.19). Each size
//! is tried against the side of the entrance and in the middle of the plot inside its
//! setbacks, its outside walls included; on a plot of any shape where neither fits, at the
//! places on a metre's step nearest the entrance and nearest the middle of the land (PR
//! 3.15). The plot keeps its free share and the wish of the brief about the footprint
//! holds. The best few by a first guess (area, proportion, orientation, closeness to the
//! entrance) go on to the cuts.

use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{difference, Region};
use sikkatu_model::program::plan_rules;
use sikkatu_model::units::poly;
use sikkatu_model::{Project, Side};

use crate::corner;
use crate::weights::Weights;

/// A rectangle by wall axes and its first guess (smaller is better).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    pub r: Rect,
    /// What is cut out of an L-shaped house at a corner, or out of a U-shaped one in the middle of a
    /// side: the yard between its wings.
    pub notch: Option<Rect>,
    pub guess: f64,
}

/// How long an outline may be for its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Up to `footprint_aspect_max` widths.
    Usual,
    /// Longer than that, up to `footprint_aspect_narrow` widths: the house of a narrow
    /// plot, tried when no house of the usual proportions holds (PR 3.19).
    Long,
    /// Two wings round a yard: an L.
    Corner,
    /// Two storeys with a wing one storey high at each end, a yard between them: a U.
    Wings,
}

impl Shape {
    fn allows(self, ratio: f64, w: &Weights) -> bool {
        let s = &w.search;
        match self {
            Shape::Usual => ratio <= s.footprint_aspect_max,
            Shape::Long => ratio > s.footprint_aspect_max && ratio <= s.footprint_aspect_narrow,
            Shape::Corner | Shape::Wings => false,
        }
    }
}

/// The direction of the entrance: from the brief, else from the side of the road.
pub fn entry_side(p: &Project) -> Side {
    if let Some(s) = &p.brief.entry_side {
        return s.value;
    }
    if let (Some(b), Some(e)) = (&p.site.boundary, &p.site.road_edge) {
        let pts = &b.value;
        let n = pts.len();
        let i = e.value as usize;
        if n >= 3 && i < n {
            let (a, c) = (pts[i], pts[(i + 1) % n]);
            let area2: i128 = (0..n)
                .map(|k| {
                    let (u, v) = (pts[k], pts[(k + 1) % n]);
                    i128::from(u.0 .0) * i128::from(v.1 .0)
                        - i128::from(v.0 .0) * i128::from(u.1 .0)
                })
                .sum();
            let (dx, dy) = (c.0 .0 - a.0 .0, c.1 .0 - a.1 .0);
            // The outward normal: right of the side for a counter-clockwise contour.
            let (nx, ny) = if area2 > 0 { (dy, -dx) } else { (-dy, dx) };
            return if nx.abs() >= ny.abs() {
                if nx > 0 {
                    Side::E
                } else {
                    Side::W
                }
            } else if ny > 0 {
                Side::N
            } else {
                Side::S
            };
        }
    }
    Side::S
}

/// The plot inside its setbacks.
pub fn buildable(p: &Project) -> Option<Region> {
    let b = p.site.boundary.as_ref()?;
    let plot = poly(&b.value);
    let offs: Vec<i64> = match &p.site.setbacks {
        Some(s) => s.value.iter().map(|m| m.0).collect(),
        None => vec![0; plot.len()],
    };
    plot.buildable(&offs).ok()
}

/// The rectangle lies in one piece of the region.
pub(crate) fn inside(region: &Region, r: &Rect) -> bool {
    let rp = r.poly();
    region
        .shapes
        .iter()
        .any(|s| s.holes.is_empty() && difference(&rp, &s.outer).is_ok_and(|d| d.area() == 0))
}

/// The places of an outline `wd` by `d` (its outside walls `h` round it) inside `region`
/// with its bounds `b`, on the lattice at a metre's step: the one nearest the side of the
/// entrance (0) and the one nearest the middle of the land (1), when they fit.
fn scan(
    region: &Region,
    b: (i64, i64, i64, i64),
    wd: i64,
    d: i64,
    h: i64,
    lat: i64,
    side: Side,
) -> Vec<(usize, (i64, i64))> {
    let (bx0, by0, bx1, by1) = b;
    let step = (1000 / lat).max(1) * lat;
    let up = |v: i64| v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 };
    // The corners first, strictly inside a piece of the land 1 mm in: cheap, and the
    // whole outline after.
    let corners_in = |r: &Rect| {
        let g = r.grow(h - 1);
        region.shapes.iter().any(|sh| {
            [(g.x0, g.y0), (g.x1, g.y0), (g.x1, g.y1), (g.x0, g.y1)]
                .iter()
                .all(|&(x, y)| {
                    let q = sikkatu_geom::Pt::new(x, y);
                    sh.outer.contains(q) && !sh.holes.iter().any(|hole| hole.contains(q))
                })
        })
    };
    let mut cands: Vec<(i64, i64)> = Vec::new();
    let mut y = up(by0 + h);
    while y + d + h <= by1 {
        let mut x = up(bx0 + h);
        while x + wd + h <= bx1 {
            if corners_in(&Rect::new(x, y, x + wd, y + d)) {
                cands.push((x, y));
            }
            x += step;
        }
        y += step;
    }
    // The middle of the land: the centroid of its pieces by area.
    let (mut ax, mut ay, mut a) = (0.0f64, 0.0f64, 0.0f64);
    for sh in &region.shapes {
        let pts = sh.outer.points();
        let n = pts.len();
        for i in 0..n {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let cross = (p.x as f64) * (q.y as f64) - (q.x as f64) * (p.y as f64);
            a += cross;
            ax += (p.x + q.x) as f64 * cross;
            ay += (p.y + q.y) as f64 * cross;
        }
    }
    let (mx, my) = if a.abs() > 0.0 {
        (ax / (3.0 * a), ay / (3.0 * a))
    } else {
        ((bx0 + bx1) as f64 / 2.0, (by0 + by1) as f64 / 2.0)
    };
    let off_middle = |&(x, y): &(i64, i64)| {
        let (dx, dy) = (
            x as f64 + wd as f64 / 2.0 - mx,
            y as f64 + d as f64 / 2.0 - my,
        );
        dx * dx + dy * dy
    };
    let off_entry = |&(x, y): &(i64, i64)| match side {
        Side::S => y - by0,
        Side::N => by1 - (y + d),
        Side::W => x - bx0,
        Side::E => bx1 - (x + wd),
    };
    let fits = |&(x, y): &(i64, i64)| inside(region, &Rect::new(x, y, x + wd, y + d).grow(h));
    let mut by_entry = cands.clone();
    by_entry.sort_by(|a, b| {
        off_entry(a)
            .cmp(&off_entry(b))
            .then(off_middle(a).total_cmp(&off_middle(b)))
            .then(a.cmp(b))
    });
    let mut by_middle = cands;
    by_middle.sort_by(|a, b| off_middle(a).total_cmp(&off_middle(b)).then(a.cmp(b)));
    let mut out: Vec<(usize, (i64, i64))> = Vec::new();
    for (k, list) in [by_entry, by_middle].into_iter().enumerate() {
        if let Some(&at) = list.iter().find(|c| fits(c)) {
            if !out.iter().any(|(_, o)| *o == at) {
                out.push((k, at));
            }
        }
    }
    out
}

fn round_to(v: i64, step: i64) -> i64 {
    let q = v.div_euclid(step);
    let r = v.rem_euclid(step);
    if 2 * r >= step {
        (q + 1) * step
    } else {
        q * step
    }
}

/// The square of the cosine between the long side and east–west.
pub fn east_west(r: &Rect, north_deg: f64) -> f64 {
    let t = north_deg / 180.0 * core::f64::consts::PI;
    // East is true north turned a quarter clockwise; north is +Y turned by `t`
    // counter-clockwise, so east is (cos t, sin t).
    let (ex, ey) = (libm::cos(t), libm::sin(t));
    let (ux, uy) = if r.width() >= r.height() {
        (1.0, 0.0)
    } else {
        (0.0, 1.0)
    };
    let c = ux * ex + uy * ey;
    c * c
}

/// Up to `count` outlines of the proportions `shape` for a floor of `area_m2` by wall
/// axes, best first; empty when nothing fits. `min_side` is the least side an outline may
/// have, `upper_m2` the floor of the upper storey: that of the bar of a U.
pub fn footprints(
    p: &Project,
    area_m2: f64,
    upper_m2: f64,
    min_side: i64,
    w: &Weights,
    shape: Shape,
) -> Vec<Footprint> {
    let rules = plan_rules();
    let s = &w.search;
    let Some(region) = buildable(p) else {
        return Vec::new();
    };
    let Some(boundary) = &p.site.boundary else {
        return Vec::new();
    };
    let plot_m2 = poly(&boundary.value).area() as f64 / 1e6;
    let h = sikkatu_model::facade::outside_mm(p);
    let step = s.footprint_step_mm;
    let lat = rules.lattice_mm;
    let side = entry_side(p);
    let north = p.site.north_angle_deg.as_ref().map_or(0.0, |a| a.value.0);
    let wish = p.brief.footprint.as_ref().map(|f| f.value.clone());
    // The bounds of the buildable land.
    let (mut bx0, mut by0, mut bx1, mut by1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for sh in &region.shapes {
        for q in sh.outer.points() {
            bx0 = bx0.min(q.x);
            by0 = by0.min(q.y);
            bx1 = bx1.max(q.x);
            by1 = by1.max(q.y);
        }
    }
    if bx0 >= bx1 || by0 >= by1 {
        return Vec::new();
    }
    let target = area_m2 * 1e6;
    if matches!(shape, Shape::Corner | Shape::Wings) {
        let land = corner::Land {
            region: &region,
            bounds: (bx0, by0, bx1, by1),
            plot_m2,
            wall: h,
            side,
            north,
        };
        if shape == Shape::Wings {
            let bar = upper_m2 * 1e6;
            return crate::wings::outlines(p, bar, target - bar, w, &land);
        }
        return corner::corners(p, target, w, &land);
    }
    let band = s.footprint_area_band;
    let lo_side = round_to(min_side.max(step), step).max(step);
    let hi_side = (bx1 - bx0).max(by1 - by0);
    let mut sizes: Vec<(i64, i64)> = Vec::new();
    let mut wd = lo_side;
    while wd <= hi_side {
        let d0 = round_to((target / wd as f64) as i64, step);
        for d in [d0 - step, d0, d0 + step] {
            if d < lo_side {
                continue;
            }
            let a = (wd * d) as f64;
            let ratio = wd.max(d) as f64 / wd.min(d) as f64;
            if (a - target).abs() <= band * target && shape.allows(ratio, w) {
                sizes.push((wd, d));
            }
        }
        wd += step;
    }
    sizes.sort_unstable();
    sizes.dedup();
    let mut out: Vec<Footprint> = Vec::new();
    for (wd, d) in sizes {
        let outer_m2 = ((wd + 2 * h) * (d + 2 * h)) as f64 / 1e6;
        if plot_m2 - outer_m2 < rules.open_space_share * outer_m2 {
            continue;
        }
        if let Some(f) = &wish {
            if f.max_area_m2.is_some_and(|m| outer_m2 > m.0)
                || f.max_side_mm.is_some_and(|m| wd.max(d) > m.0)
            {
                continue;
            }
        }
        // Lower-left corners: against the side of the entrance, centred along it, and
        // in the middle of the land; on the lattice.
        let cx = round_to((bx0 + bx1 - wd) / 2, lat);
        let cy = round_to((by0 + by1 - d) / 2, lat);
        let up = |v: i64| -> i64 {
            v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 }
        };
        let down = |v: i64| -> i64 { v.div_euclid(lat) * lat };
        let at_entry = match side {
            Side::S => (cx, up(by0 + h)),
            Side::N => (cx, down(by1 - h - d)),
            Side::W => (up(bx0 + h), cy),
            Side::E => (down(bx1 - h - wd), cy),
        };
        let mut spots: Vec<(usize, (i64, i64))> = [at_entry, (cx, cy)]
            .into_iter()
            .enumerate()
            .filter(|&(_, (x0, y0))| inside(&region, &Rect::new(x0, y0, x0 + wd, y0 + d).grow(h)))
            .collect();
        if spots.is_empty() {
            // A plot of any shape (an L, a wedge): the places the outline fits, on a
            // metre's step over the land: the nearest to the entrance, and the nearest to
            // the middle of the land (PR 3.15).
            spots = scan(&region, (bx0, by0, bx1, by1), wd, d, h, lat, side);
        }
        for (k, (x0, y0)) in spots {
            let r = Rect::new(x0, y0, x0 + wd, y0 + d);
            let ratio = wd.max(d) as f64 / wd.min(d) as f64;
            let guess = (wd * d) as f64 / target - 1.0;
            let guess = guess.abs() * 2.0
                + (ratio - 1.0) / (s.footprint_aspect_max - 1.0) * 0.3
                + (1.0 - east_west(&r, north)) * 0.3
                + if k == 0 { 0.0 } else { 0.1 };
            out.push(Footprint {
                r,
                notch: None,
                guess,
            });
        }
    }
    out.sort_by(|a, b| a.guess.total_cmp(&b.guess).then(a.r.cmp(&b.r)));
    out.dedup_by(|a, b| a.r == b.r);
    out.truncate(s.footprints);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_and_orientation() {
        assert_eq!(round_to(1449, 100), 1400);
        assert_eq!(round_to(1450, 100), 1500);
        assert_eq!(round_to(-150, 100), -100);
        let wide = Rect::new(0, 0, 12000, 8000);
        assert!((east_west(&wide, 0.0) - 1.0).abs() < 1e-12);
        assert!(east_west(&wide, 90.0) < 1e-12);
        let tall = Rect::new(0, 0, 8000, 12000);
        assert!((east_west(&tall, 90.0) - 1.0).abs() < 1e-12);
    }
}
