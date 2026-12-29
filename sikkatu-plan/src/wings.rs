// SPDX-License-Identifier: AGPL-3.0-or-later
//! The outlines of a U-shaped house of two storeys (PR 5.7): the bar, two storeys high under its
//! own roof, and two wings one storey high on one long side of it with a yard between them. The
//! roofs of the wings are terraces of the upper storey ([`crate::terrace`]).
//!
//! The bar holds the whole upper storey, the bar and the wings the lower one; so the two storeys
//! have floors of different areas here. The sizes are tried by their guesses like those of an L
//! ([`crate::corner`]): near the areas asked for, a bar of one or two rows of rooms that is not
//! too long, wings as wide as a row of rooms, a yard wide enough for its depth to have the sun.
//! Each is put on the plot turned all four ways.

use sikkatu_geom::ortho::Rect;
use sikkatu_model::program::plan_rules;
use sikkatu_model::{Project, Side};

use crate::corner::{moved_out, ring_of, within, Land};
use crate::footprint::Footprint;
use crate::weights::Weights;

/// The side of the outline `fp` in the middle of which the yard `n` is cut out: a U is open to it.
/// None for the yard of an L, at a corner.
pub fn open_to(fp: &Rect, n: &Rect) -> Option<Side> {
    let (w, e) = (n.x0 == fp.x0, n.x1 == fp.x1);
    let (s, t) = (n.y0 == fp.y0, n.y1 == fp.y1);
    match (w, e, s, t) {
        (false, false, true, false) => Some(Side::S),
        (false, false, false, true) => Some(Side::N),
        (true, false, false, false) => Some(Side::W),
        (false, true, false, false) => Some(Side::E),
        _ => None,
    }
}

/// The bar of the U `fp` with the yard `n`, and its wings, the one with the lesser coordinates
/// first.
pub fn parts_of(fp: &Rect, n: &Rect) -> Option<(Rect, [Rect; 2])> {
    let r = fp;
    Some(match open_to(fp, n)? {
        Side::S => (
            Rect::new(r.x0, n.y1, r.x1, r.y1),
            [
                Rect::new(r.x0, r.y0, n.x0, n.y1),
                Rect::new(n.x1, r.y0, r.x1, n.y1),
            ],
        ),
        Side::N => (
            Rect::new(r.x0, r.y0, r.x1, n.y0),
            [
                Rect::new(r.x0, n.y0, n.x0, r.y1),
                Rect::new(n.x1, n.y0, r.x1, r.y1),
            ],
        ),
        Side::W => (
            Rect::new(n.x1, r.y0, r.x1, r.y1),
            [
                Rect::new(r.x0, r.y0, n.x1, n.y0),
                Rect::new(r.x0, n.y1, n.x1, r.y1),
            ],
        ),
        Side::E => (
            Rect::new(r.x0, r.y0, n.x0, r.y1),
            [
                Rect::new(n.x0, r.y0, r.x1, n.y0),
                Rect::new(n.x0, n.y1, r.x1, r.y1),
            ],
        ),
    })
}

/// The least areas of the bar and of both wings, m² by the axes of their walls.
pub fn least_m2(w: &Weights) -> [f64; 2] {
    let c = &w.wings;
    let long = 2 * c.wing_mm[0] + c.yard_mm;
    let m2 = |a: i64, b: i64| (a * b) as f64 / 1e6;
    [m2(long, c.bar_mm[0]), 2.0 * m2(c.wing_mm[0], c.deep_mm[0])]
}

/// The sizes of a U in its own axes, mm: the length and the depth of the bar, the widths of the
/// wings, how far they go out.
type Size = (f64, [i64; 5]);

/// The sizes near `bar` and `wings` mm², the most promising first.
fn sizes(w: &Weights, bar: f64, wings: f64, land: &Land) -> Vec<Size> {
    let c = &w.wings;
    let (bx0, by0, bx1, by1) = land.bounds;
    let most = (bx1 - bx0).max(by1 - by0) - 2 * land.wall;
    let band = w.search.footprint_area_band;
    let step = w.search.footprint_step_mm;
    let near = |v: f64| (v / step as f64).round() as i64 * step;
    let off = |r: [f64; 2], mm: i64| {
        let v = mm as f64 / 1000.0;
        (r[0] - v).max(v - r[1]).max(0.0)
    };
    let widths = || (c.wing_mm[0]..=c.wing_mm[1]).step_by(c.step_mm as usize);
    let mut out: Vec<Size> = Vec::new();
    for deep in (c.bar_mm[0]..=c.bar_mm[1]).step_by(step as usize) {
        let long = near(bar / deep as f64);
        if long > most || long as f64 > c.aspect * deep as f64 {
            continue;
        }
        let bar_off = ((long * deep) as f64 / bar - 1.0).abs();
        if bar_off > band {
            continue;
        }
        for a in widths() {
            for b in widths() {
                let yard = long - a - b;
                let far = near(wings / (a + b) as f64);
                if yard < c.yard_mm || far < c.deep_mm[0] || far > c.deep_mm[1] || far + deep > most
                {
                    continue;
                }
                let wing_off = (((a + b) * far) as f64 / wings - 1.0).abs();
                if wing_off > band {
                    continue;
                }
                let rows = off(c.one_row_m, deep).min(off(c.two_rows_m, deep));
                let shade = (c.yard_wide * far as f64 - yard as f64).max(0.0) / 1000.0;
                let aspect = (long as f64 / deep as f64 - c.aspect_good).max(0.0);
                // How long a wing is for its width, either way.
                let of = |v: i64| v.max(far) as f64 / v.min(far) as f64 - 1.0;
                let guess = (bar_off + wing_off) * c.area_off
                    + rows * c.wide
                    + shade * c.shade
                    + aspect * c.long
                    + (of(a) + of(b)) * c.slender
                    + ((a - b).abs() as f64 / 1000.0) * c.uneven;
                out.push((guess, [long, deep, a, b, far]));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    out.truncate(c.looked);
    out
}

/// The outlines of a U whose bar is of `bar` mm² and whose wings are of `wings` mm² together: up to
/// `footprints` of them, the best first, of different sizes and turned different ways.
pub fn outlines(p: &Project, bar: f64, wings: f64, w: &Weights, land: &Land) -> Vec<Footprint> {
    let rules = plan_rules();
    let (bx0, by0, bx1, by1) = land.bounds;
    let h = land.wall;
    let lat = rules.lattice_mm;
    let up = |v: i64| v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 };
    let down = |v: i64| v.div_euclid(lat) * lat;
    let near = |v: i64| (v + lat / 2).div_euclid(lat) * lat;
    let said = p.brief.footprint.as_ref().map(|f| f.value.clone());
    let mut found: Vec<Footprint> = Vec::new();
    for (g, [long, deep, a, b, far]) in sizes(w, bar, wings, land) {
        for open in [Side::S, Side::N, Side::W, Side::E] {
            let along_x = matches!(open, Side::S | Side::N);
            let (wd, d) = if along_x {
                (long, deep + far)
            } else {
                (deep + far, long)
            };
            let yard = (long - a - b) * far;
            let outer_m2 = (Rect::new(0, 0, wd, d).grow(h).area() - i128::from(yard)) as f64 / 1e6;
            let too_large = said.as_ref().is_some_and(|f| {
                f.max_area_m2.is_some_and(|m| outer_m2 > m.0)
                    || f.max_side_mm.is_some_and(|m| wd.max(d) > m.0)
            });
            if too_large || land.plot_m2 - outer_m2 < rules.open_space_share * outer_m2 {
                continue;
            }
            let (cx, cy) = (near((bx0 + bx1 - wd) / 2), near((by0 + by1 - d) / 2));
            let (x0, y0) = (up(bx0 + h), up(by0 + h));
            let (x1, y1) = (down(bx1 - h - wd), down(by1 - h - d));
            let at_entry = match land.side {
                Side::S => (cx, y0),
                Side::N => (cx, y1),
                Side::W => (x0, cy),
                Side::E => (x1, cy),
            };
            let place = |(x, y): (i64, i64)| {
                let r = Rect::new(x, y, x + wd, y + d);
                let n = match open {
                    Side::S => Rect::new(x + a, y, r.x1 - b, y + far),
                    Side::N => Rect::new(x + a, r.y1 - far, r.x1 - b, r.y1),
                    Side::W => Rect::new(x, y + a, x + far, r.y1 - b),
                    Side::E => Rect::new(r.x1 - far, y + a, r.x1, r.y1 - b),
                };
                (r, n)
            };
            let stands =
                |(r, n): &(Rect, Rect)| within(land.region, &moved_out(&ring_of(r, n), &|_| h));
            let spots = [at_entry, (cx, cy), (x0, y0), (x1, y0), (x1, y1), (x0, y1)];
            let spots = spots.iter().enumerate().map(|(k, &s)| (k, place(s)));
            let mut spots = spots.filter(|(_, (r, _))| r.x0 >= x0 && r.y0 >= y0);
            if let Some((k, (r, n))) = spots.find(|(_, s)| stands(s)) {
                let aside = if k == 0 { 0.0 } else { w.corner.aside };
                found.push(Footprint {
                    r,
                    notch: Some(n),
                    guess: g + crate::corner::looks_to(p, w, land, open) + aside,
                });
            }
        }
    }
    found.sort_by(|a, b| {
        a.guess
            .total_cmp(&b.guess)
            .then((a.r, a.notch).cmp(&(b.r, b.notch)))
    });
    crate::corner::apart(found, &w.corner, w.search.footprints)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_yard_of_a_u_lies_in_the_middle_of_a_side() {
        let fp = Rect::new(0, 0, 15000, 12000);
        let south = Rect::new(5000, 0, 10000, 5000);
        assert_eq!(open_to(&fp, &south), Some(Side::S));
        let (bar, [west, east]) = parts_of(&fp, &south).unwrap();
        assert_eq!(bar, Rect::new(0, 5000, 15000, 12000));
        assert_eq!(west, Rect::new(0, 0, 5000, 5000));
        assert_eq!(east, Rect::new(10000, 0, 15000, 5000));
        // The three parts and the yard make up the whole.
        let sum = bar.area() + west.area() + east.area() + south.area();
        assert_eq!(sum, fp.area());
        // An L has its yard at a corner.
        assert_eq!(open_to(&fp, &Rect::new(0, 0, 5000, 5000)), None);
        // The outline of the U goes round the yard, counterclockwise.
        let ring = ring_of(&fp, &south);
        assert_eq!(ring.len(), 8);
        let area: i64 = (0..8)
            .map(|i| (ring[i], ring[(i + 1) % 8]))
            .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
            .sum();
        assert_eq!(i128::from(area), 2 * (fp.area() - south.area()));
        for (open, n) in [
            (Side::N, Rect::new(4000, 8000, 9000, 12000)),
            (Side::W, Rect::new(0, 4000, 4000, 8000)),
            (Side::E, Rect::new(11000, 4000, 15000, 8000)),
        ] {
            assert_eq!(open_to(&fp, &n), Some(open));
            let (bar, wings) = parts_of(&fp, &n).unwrap();
            let sum = bar.area() + wings[0].area() + wings[1].area() + n.area();
            assert_eq!(sum, fp.area());
            assert_eq!(ring_of(&fp, &n).len(), 8);
        }
    }
}
