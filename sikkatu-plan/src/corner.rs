// SPDX-License-Identifier: AGPL-3.0-or-later
//! The outlines of an L-shaped house (PR 5.7): a rectangle without one of its corners, two
//! wings round a yard, and the terrace that lies in it.
//!
//! The sizes are tried by their guesses: near the area asked for, few walls for it, wings as
//! wide as a row of rooms with a corridor or as two rows, a yard neither a niche nor half of
//! the house. Each is then put on the plot turned all four ways, at the entrance, in the
//! middle or in a corner of what the setbacks leave; a plot that is an L itself takes the
//! house into its corner. The yard looks where the user wants it, else to the sun, or into
//! the shade where the climate is hot, and not to the road.

use sikkatu_geom::ortho::Rect;
use sikkatu_geom::{difference, Poly, Pt, Region};
use sikkatu_model::program::plan_rules;
use sikkatu_model::{Project, RoomKind, Side, YardWish};

use crate::footprint::Footprint;
use crate::weights::{Corner, Weights};
use crate::zoning::Program;

/// The outline of an L or of a U, counterclockwise: the rectangle `r` without `notch` at one of
/// its corners or in the middle of a side.
pub fn ring_of(r: &Rect, notch: &Rect) -> Vec<(i64, i64)> {
    let (sw, se, ne, nw) = ((r.x0, r.y0), (r.x1, r.y0), (r.x1, r.y1), (r.x0, r.y1));
    let n = notch;
    if let Some(open) = crate::wings::open_to(r, n) {
        let (a, b) = match open {
            Side::S => ([(n.x0, n.y0), (n.x0, n.y1)], [(n.x1, n.y1), (n.x1, n.y0)]),
            Side::E => ([(n.x1, n.y0), (n.x0, n.y0)], [(n.x0, n.y1), (n.x1, n.y1)]),
            Side::N => ([(n.x1, n.y1), (n.x1, n.y0)], [(n.x0, n.y0), (n.x0, n.y1)]),
            Side::W => ([(n.x0, n.y1), (n.x1, n.y1)], [(n.x1, n.y0), (n.x0, n.y0)]),
        };
        let cut = [a, b].concat();
        // The yard stands between the two ends of the side it is cut out of.
        let after = match open {
            Side::S => 0,
            Side::E => 1,
            Side::N => 2,
            Side::W => 3,
        };
        let mut out = vec![sw, se, ne, nw];
        out.splice(after + 1..after + 1, cut);
        return out;
    }
    match (n.x0 == r.x0, n.y0 == r.y0) {
        (true, true) => vec![(n.x1, r.y0), se, ne, nw, (r.x0, n.y1), (n.x1, n.y1)],
        (false, true) => vec![sw, (n.x0, r.y0), (n.x0, n.y1), (r.x1, n.y1), ne, nw],
        (false, false) => vec![sw, se, (r.x1, n.y0), (n.x0, n.y0), (n.x0, r.y1), nw],
        (true, false) => vec![sw, se, ne, (n.x1, r.y1), (n.x1, n.y0), (r.x0, n.y0)],
    }
}

/// The outline `ring` (counterclockwise, every side along x or y) with each side moved out
/// by what `of` says of it.
pub fn moved_out(ring: &[(i64, i64)], of: &dyn Fn(usize) -> i64) -> Vec<(i64, i64)> {
    let n = ring.len();
    let line = |i: usize| -> (bool, i64) {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let o = of(i);
        if a.1 == b.1 {
            (true, if b.0 > a.0 { a.1 - o } else { a.1 + o })
        } else {
            (false, if b.1 > a.1 { a.0 + o } else { a.0 - o })
        }
    };
    (0..n)
        .map(|i| {
            let (p, q) = (line((i + n - 1) % n), line(i));
            if p.0 {
                (q.1, p.1)
            } else {
                (p.1, q.1)
            }
        })
        .collect()
}

/// Whether the outline `ring` lies in the region whole.
pub fn within(region: &Region, ring: &[(i64, i64)]) -> bool {
    let q = Poly::new(ring.iter().map(|p| Pt::new(p.0, p.1)).collect());
    let empty = |r: Region| r.area() == 0;
    region
        .shapes
        .iter()
        .any(|s| s.holes.is_empty() && difference(&q, &s.outer).is_ok_and(empty))
}

/// What an L is looked for in.
pub struct Land<'a> {
    pub region: &'a Region,
    /// The box round it: x0, y0, x1, y1.
    pub bounds: (i64, i64, i64, i64),
    pub plot_m2: f64,
    /// From the axis of an outside wall to its outside face, mm.
    pub wall: i64,
    /// The side of the entrance, where the road is.
    pub side: Side,
    /// The angle from +y to the north, degrees.
    pub north: f64,
}

/// The latitude of the plot, degrees, when the project has a place on the map.
pub fn latitude(p: &Project) -> Option<f64> {
    let o = &p.site.utm_origin.as_ref()?.value;
    let (e, n) = (o.east_mm as f64 / 1000.0, o.north_mm as f64 / 1000.0);
    let south = o.hemisphere == sikkatu_model::Hemisphere::S;
    Some(sikkatu_geom::utm::inverse(o.zone, south, e, n).0)
}

/// Where the yard should look: what the user said, else to the sun, and into the shade in a
/// hot climate: between the tropics, or in the country of the project when it lies there.
fn wish(p: &Project, lat: Option<f64>) -> YardWish {
    let said = p.brief.footprint.as_ref().and_then(|f| f.value.yard);
    let hot = lat.map_or_else(
        || sikkatu_struct::place_of(p).code.as_deref() == Some("th"),
        |v| (-23.5..=23.5).contains(&v),
    );
    said.unwrap_or(if hot { YardWish::Shade } else { YardWish::Sun })
}

/// What it costs that the yard is cut out of the corner to the west (else to the east) and
/// to the south (else to the north) of the outline.
fn looks(c: &Corner, p: &Project, land: &Land, west: bool, low: bool) -> f64 {
    let half = core::f64::consts::FRAC_1_SQRT_2;
    let v = (
        if west { -half } else { half },
        if low { -half } else { half },
    );
    let road = match land.side {
        Side::S => low,
        Side::N => !low,
        Side::W => west,
        Side::E => !west,
    };
    looks_at(c, p, land, v, road)
}

/// What it costs that the yard of a U is open to the side `open` of the outline.
pub fn looks_to(p: &Project, w: &Weights, land: &Land, open: Side) -> f64 {
    let v = match open {
        Side::S => (0.0, -1.0),
        Side::N => (0.0, 1.0),
        Side::W => (-1.0, 0.0),
        Side::E => (1.0, 0.0),
    };
    looks_at(&w.corner, p, land, v, open == land.side)
}

/// What it costs that the yard looks along `v`, at the road or not.
fn looks_at(c: &Corner, p: &Project, land: &Land, v: (f64, f64), road: bool) -> f64 {
    let t = land.north / 180.0 * core::f64::consts::PI;
    let (sin, cos) = (libm::sin(t), libm::cos(t));
    // The sun is in the south north of the equator, in the north south of it.
    let lat = latitude(p);
    let turned = if lat.is_some_and(|l| l < 0.0) {
        -1.0
    } else {
        1.0
    };
    let sun = (v.0 * sin - v.1 * cos) * turned;
    let at_road = if road { c.road } else { 0.0 };
    match wish(p, lat) {
        YardWish::Sun => (1.0 - sun) / 2.0 * c.look + at_road,
        YardWish::Shade => (1.0 + sun) / 2.0 * c.look + at_road,
        YardWish::Away => {
            if road {
                4.0 * c.look
            } else {
                (1.0 - sun) / 2.0 * c.road
            }
        }
    }
}

/// The way from the middle of the house `fp` to its yard `notch`.
pub fn way_out(fp: &Rect, notch: &Rect) -> (f64, f64) {
    match crate::wings::open_to(fp, notch) {
        Some(Side::S) => return (0.0, -1.0),
        Some(Side::N) => return (0.0, 1.0),
        Some(Side::W) => return (-1.0, 0.0),
        Some(Side::E) => return (1.0, 0.0),
        None => {}
    }
    let to = |low: bool| if low { -1.0 } else { 1.0 };
    (to(notch.x0 == fp.x0), to(notch.y0 == fp.y0))
}

/// The width and the depth of the house and of its yard, mm, with their guess.
type Size = (f64, [i64; 4]);

/// The sizes near `target` mm², the most promising first.
fn sizes(c: &Corner, w: &Weights, target: f64, land: &Land) -> Vec<Size> {
    let h = land.wall;
    let step = w.search.footprint_step_mm;
    let (bx0, by0, bx1, by1) = land.bounds;
    let least = c.wing_mm + c.yard_mm;
    let wide = |mm: i64| {
        let v = mm as f64 / 1000.0;
        let off = |r: [f64; 2]| (r[0] - v).max(v - r[1]).max(0.0);
        off(c.one_row_m).min(off(c.two_rows_m))
    };
    let mut out: Vec<Size> = Vec::new();
    let mut wd = least;
    while wd <= bx1 - bx0 - 2 * h {
        let mut d = least;
        while d <= by1 - by0 - 2 * h {
            let mut a = c.yard_mm;
            while a <= wd - c.wing_mm {
                // As deep a yard as leaves the area asked for.
                let deep = ((wd * d) as f64 - target) / a as f64;
                let b = (deep / step as f64).round() as i64 * step;
                let area = (wd * d - a * b) as f64;
                let off = (area / target - 1.0).abs();
                if b >= c.yard_mm && b <= d - c.wing_mm && off <= w.search.footprint_area_band {
                    let walls = 2.0 * (wd + d) as f64 / (4.0 * area.sqrt()) - 1.0;
                    let small = (c.yard_good_m - a.min(b) as f64 / 1000.0).max(0.0);
                    let share = (a * b) as f64 / (wd * d) as f64;
                    let [lo, hi] = c.yard_share;
                    let share = (lo - share).max(0.0) + (share - hi).max(0.0);
                    let guess = off * c.area_off
                        + walls * c.walls
                        + (wide(wd - a) + wide(d - b)) * c.wide
                        + share * c.yard_off
                        + small * c.yard_near;
                    out.push((guess, [wd, d, a, b]));
                }
                a += c.step_mm;
            }
            d += c.step_mm;
        }
        wd += c.step_mm;
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    out.truncate(c.looked);
    out
}

/// The outlines of an L-shaped house of `target` mm² on the land: up to `footprints` of
/// them, the best first, of different sizes and turned different ways.
pub fn corners(p: &Project, target: f64, w: &Weights, land: &Land) -> Vec<Footprint> {
    let rules = plan_rules();
    let c = &w.corner;
    let (bx0, by0, bx1, by1) = land.bounds;
    let h = land.wall;
    let lat = rules.lattice_mm;
    let up = |v: i64| v.div_euclid(lat) * lat + if v.rem_euclid(lat) > 0 { lat } else { 0 };
    let down = |v: i64| v.div_euclid(lat) * lat;
    let near = |v: i64| (v + lat / 2).div_euclid(lat) * lat;
    let most = p.brief.footprint.as_ref().map(|f| f.value.clone());
    let mut found: Vec<Footprint> = Vec::new();
    for (g, [wd, d, a, b]) in sizes(c, w, target, land) {
        let outer = Rect::new(0, 0, wd, d).grow(h);
        let outer_m2 = (outer.area() - i128::from(a * b)) as f64 / 1e6;
        let too_large = most.as_ref().is_some_and(|f| {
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
        let spots = [at_entry, (cx, cy), (x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        for (west, low) in [(false, false), (true, false), (false, true), (true, true)] {
            let place = |(x, y): (i64, i64)| {
                let r = Rect::new(x, y, x + wd, y + d);
                let nx = if west { r.x0 } else { r.x1 - a };
                let ny = if low { r.y0 } else { r.y1 - b };
                (r, Rect::new(nx, ny, nx + a, ny + b))
            };
            let stands =
                |(r, n): &(Rect, Rect)| within(land.region, &moved_out(&ring_of(r, n), &|_| h));
            let spot = spots
                .iter()
                .enumerate()
                .map(|(k, &s)| (k, place(s)))
                .find(|(_, s)| stands(s));
            if let Some((k, (r, n))) = spot {
                let aside = if k == 0 { 0.0 } else { c.aside };
                found.push(Footprint {
                    r,
                    notch: Some(n),
                    guess: g + looks(c, p, land, west, low) + aside,
                });
            }
        }
    }
    found.sort_by(|a, b| {
        a.guess
            .total_cmp(&b.guess)
            .then((a.r, a.notch).cmp(&(b.r, b.notch)))
    });
    apart(found, c, w.search.footprints)
}

/// The best `most` outlines, each weighed again by how like it is to those taken before.
pub(crate) fn apart(mut found: Vec<Footprint>, c: &Corner, most: usize) -> Vec<Footprint> {
    /// The sizes of an outline and which corner of it, or which side, is cut out.
    fn of(f: &Footprint) -> Option<([i64; 4], [bool; 2], Option<Side>)> {
        let n = f.notch?;
        Some((
            [f.r.width(), f.r.height(), n.width(), n.height()],
            [n.x0 == f.r.x0, n.y0 == f.r.y0],
            crate::wings::open_to(&f.r, &n),
        ))
    }
    let mut out: Vec<Footprint> = Vec::new();
    while out.len() < most && !found.is_empty() {
        let worth = |f: &Footprint| {
            let mut g = f.guess;
            for (a, b) in out.iter().filter_map(|o| Some((of(o)?, of(f)?))) {
                if (a.1, a.2) == (b.1, b.2) {
                    g += c.same_turn;
                }
                if a.0.iter().zip(b.0).all(|(x, y)| (x - y).abs() < 1500) {
                    g += c.same_size;
                }
            }
            g
        };
        let best = (0..found.len()).min_by(|&a, &b| {
            worth(&found[a])
                .total_cmp(&worth(&found[b]))
                .then(a.cmp(&b))
        });
        let Some(k) = best else { break };
        out.push(found.remove(k));
    }
    out
}

/// The terrace of a one-storey L lies in its yard under the roof of the house: a strip along
/// the wall the common rooms look out of, or the whole yard when little is left of it. The
/// room, its rectangle and what is left of the yard.
pub fn terrace(
    prog: &Program,
    w: &Weights,
    fp: &Rect,
    n: &Rect,
    rooms: &[(usize, Rect)],
) -> Option<(usize, Rect, Option<Rect>)> {
    let t = prog.yard_terrace?;
    let room = &prog.rooms[t];
    let c = &w.corner;
    let lat = plan_rules().lattice_mm;
    let (west, low) = (n.x0 == fp.x0, n.y0 == fp.y0);
    let worth = |k: RoomKind| match k {
        RoomKind::Living => 100,
        RoomKind::Dining => 10,
        RoomKind::Kitchen => 1,
        _ => 0,
    };
    // What looks out of the wall of the yard along x, and out of the one along y.
    let (mut along_x, mut along_y) = (0i64, 0i64);
    for (i, r) in rooms {
        let v = worth(prog.rooms[*i].kind);
        let (below, beside) = (
            if low { r.y0 == n.y1 } else { r.y1 == n.y0 },
            if west { r.x0 == n.x1 } else { r.x1 == n.x0 },
        );
        if below {
            along_x += v * (r.x1.min(n.x1) - r.x0.max(n.x0)).max(0);
        }
        if beside {
            along_y += v * (r.y1.min(n.y1) - r.y0.max(n.y0)).max(0);
        }
    }
    let flat = along_x >= along_y;
    let (long, deep) = if flat {
        (n.width(), n.height())
    } else {
        (n.height(), n.width())
    };
    let by = |m2: f64| (m2 * 1e6 / long as f64) as i64;
    let want = by(room.target)
        .max(c.terrace_mm[0])
        .min(by(room.max))
        .min(c.terrace_mm[1]);
    let d = (want + lat / 2).div_euclid(lat) * lat;
    let d = if deep - d < c.yard_left_mm { deep } else { d };
    let m2 = (d * long) as f64 / 1e6;
    if d < room.min_w || m2 > room.max || m2 < room.min {
        return None;
    }
    let (strip, left) = match (flat, low, west) {
        (true, true, _) => (
            Rect::new(n.x0, n.y1 - d, n.x1, n.y1),
            Rect::new(n.x0, n.y0, n.x1, n.y1 - d),
        ),
        (true, false, _) => (
            Rect::new(n.x0, n.y0, n.x1, n.y0 + d),
            Rect::new(n.x0, n.y0 + d, n.x1, n.y1),
        ),
        (false, _, true) => (
            Rect::new(n.x1 - d, n.y0, n.x1, n.y1),
            Rect::new(n.x0, n.y0, n.x1 - d, n.y1),
        ),
        (false, _, false) => (
            Rect::new(n.x0, n.y0, n.x0 + d, n.y1),
            Rect::new(n.x0 + d, n.y0, n.x1, n.y1),
        ),
    };
    Some((t, strip, (d < deep).then_some(left)))
}
