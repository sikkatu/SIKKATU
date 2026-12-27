// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shapes of a second light (PR 3.16). The search leaves the whole floor over a room
//! two storeys high open. A house may have less of it open: the hall upstairs goes on into
//! the room as a gallery along one side or two, as a deep one with room for a sofa, or as
//! a balcony in a corner, which leaves an opening shaped like an L. Each layout gives a
//! variant of every shape that fits it, so the variants differ in the form and the area of
//! the opening too.
//!
//! What lies in the volume the search left open covers at most `1 - least_share` of it:
//! more of it is a storey, not a gallery. And the opening stays over the share of the room
//! the wish of the user asks for (`open_share` of the check `brief`).

use std::collections::BTreeMap;

use sikkatu_geom::ortho::Rect;
use sikkatu_model::program::{plan_rules, PlanRules};
use sikkatu_model::Xy;

use crate::build::{rect_contour, Layout};
use crate::sketch::outline_of;
use crate::zoning::Program;

/// The shape of the opening over a room two storeys high.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shape {
    /// The whole room, as the search leaves it.
    Whole,
    /// A gallery along the side the hall lies at.
    Gallery,
    /// The same, as deep as a room to sit in.
    Deep,
    /// Galleries along two sides that meet.
    TwoSides,
    /// A balcony in a corner: the opening is an L.
    Corner,
}

impl Shape {
    /// Every shape but the whole room.
    const CUT: [Shape; 4] = [Shape::Gallery, Shape::Deep, Shape::TwoSides, Shape::Corner];
}

/// The side of the opening a room lies at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    West,
    East,
    South,
    North,
}

impl At {
    fn along_x(self) -> bool {
        matches!(self, At::South | At::North)
    }
}

/// `r` with `depth` of it at the side `at` taken away, and what was taken.
fn take(r: &Rect, at: At, depth: i64) -> (Rect, Rect) {
    match at {
        At::West => (
            Rect::new(r.x0 + depth, r.y0, r.x1, r.y1),
            Rect::new(r.x0, r.y0, r.x0 + depth, r.y1),
        ),
        At::East => (
            Rect::new(r.x0, r.y0, r.x1 - depth, r.y1),
            Rect::new(r.x1 - depth, r.y0, r.x1, r.y1),
        ),
        At::South => (
            Rect::new(r.x0, r.y0 + depth, r.x1, r.y1),
            Rect::new(r.x0, r.y0, r.x1, r.y0 + depth),
        ),
        At::North => (
            Rect::new(r.x0, r.y0, r.x1, r.y1 - depth),
            Rect::new(r.x0, r.y1 - depth, r.x1, r.y1),
        ),
    }
}

/// The side of `v` the room `h` lies at and the stretch they share.
fn beside(v: &Rect, h: &Rect) -> Option<(At, i64, i64)> {
    let (x0, x1) = (v.x0.max(h.x0), v.x1.min(h.x1));
    let (y0, y1) = (v.y0.max(h.y0), v.y1.min(h.y1));
    if y1 > y0 && h.x1 == v.x0 {
        Some((At::West, y0, y1))
    } else if y1 > y0 && h.x0 == v.x1 {
        Some((At::East, y0, y1))
    } else if x1 > x0 && h.y1 == v.y0 {
        Some((At::South, x0, x1))
    } else if x1 > x0 && h.y0 == v.y1 {
        Some((At::North, x0, x1))
    } else {
        None
    }
}

/// The opening `v` over the room `below` cut to `shape` by the room `hub` at one of its
/// sides: the contours of the opening and of the room; none when it does not fit.
fn cut(
    rules: &PlanRules,
    fp: &Rect,
    below: &Rect,
    v: &Rect,
    hub: &Rect,
    shape: Shape,
) -> Option<(Vec<Xy>, Vec<Xy>)> {
    let o = &rules.second_light;
    let lat = rules.lattice_mm;
    let down = |mm: f64| (mm / lat as f64) as i64 * lat;
    let (at, a, b) = beside(v, hub)?;
    if b - a < rules.door_mm {
        return None;
    }
    let (across, along) = if at.along_x() {
        (v.height(), v.width())
    } else {
        (v.width(), v.height())
    };
    // On an outside wall the opening keeps a side, so its windows light the room.
    let outer = |r: &Rect| r.x0 == fp.x0 || r.x1 == fp.x1 || r.y0 == fp.y0 || r.y1 == fp.y1;
    // The least area of the opening, and the share of `v` a balcony may take.
    let least = (o.least_share * v.area() as f64)
        .max(sikkatu_verify::brief::open_share() * below.area() as f64);
    let spare = 1.0 - least / v.area() as f64;
    let fits = |parts: &[Rect]| {
        let open: i128 = parts.iter().map(Rect::area).sum();
        parts
            .iter()
            .all(|r| r.width().min(r.height()) >= o.least_side_mm)
            && parts.iter().any(outer)
            && open as f64 >= least
    };
    let whole = |parts: &[Rect]| -> Option<Vec<Xy>> {
        let c: Vec<Vec<Xy>> = parts.iter().map(rect_contour).collect();
        outline_of(&c.iter().map(Vec::as_slice).collect::<Vec<_>>())
    };
    match shape {
        Shape::Whole => None,
        Shape::Gallery | Shape::Deep => {
            let depth = if shape == Shape::Gallery {
                o.gallery_mm
            } else {
                down(across as f64 * spare)
            };
            if shape == Shape::Deep && depth < o.gallery_mm + o.deeper_mm {
                return None;
            }
            let (open, strip) = take(v, at, depth);
            fits(&[open]).then_some(())?;
            Some((rect_contour(&open), whole(&[*hub, strip])?))
        }
        Shape::TwoSides => {
            // The second gallery along the side that is not an outside wall.
            let turns = if at.along_x() {
                [(At::West, v.x0 == fp.x0), (At::East, v.x1 == fp.x1)]
            } else {
                [(At::South, v.y0 == fp.y0), (At::North, v.y1 == fp.y1)]
            };
            let (turn, _) = turns.into_iter().find(|(_, outside)| !outside)?;
            let (rest, first) = take(v, at, o.gallery_mm);
            let (open, second) = take(&rest, turn, o.gallery_mm);
            fits(&[open]).then_some(())?;
            Some((rect_contour(&open), whole(&[*hub, first, second])?))
        }
        Shape::Corner => {
            let side = o.corner_share.min(spare.max(0.0).sqrt());
            let depth = down(across as f64 * side);
            let length = down(along as f64 * side);
            if depth.min(length) < o.balcony_mm {
                return None;
            }
            let (open, strip) = take(v, at, depth);
            // The end of the side the hall lies at with more of its stretch; of equal ones
            // the one away from the outside wall.
            let (lo, hi) = if at.along_x() {
                (v.x0, v.x1)
            } else {
                (v.y0, v.y1)
            };
            let shares = [
                b.min(lo + length) - a.max(lo),
                b.min(hi) - a.max(hi - length),
            ];
            let low_outside = if at.along_x() {
                lo == fp.x0
            } else {
                lo == fp.y0
            };
            let low = shares[0] > shares[1] || (shares[0] == shares[1] && !low_outside);
            if shares[usize::from(!low)] < rules.door_mm {
                return None;
            }
            let end = match (at.along_x(), low) {
                (true, true) => At::West,
                (true, false) => At::East,
                (false, true) => At::South,
                (false, false) => At::North,
            };
            let (wing, balcony) = take(&strip, end, length);
            fits(&[open, wing]).then_some(())?;
            Some((whole(&[open, wing])?, whole(&[*hub, balcony])?))
        }
    }
}

/// What an opening looks like to a person: its corners, its proportions, its area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Form {
    /// The room under the opening, an index of the program.
    pub over: usize,
    pub corners: usize,
    /// The box around the opening, mm.
    pub w: i64,
    pub d: i64,
    pub area_m2: f64,
    /// The share of the room under it that it leaves open.
    pub share: f64,
}

/// Two openings of one form differ from this ratio of their proportions or areas on.
const DIFFERS: f64 = 1.25;

impl Form {
    fn of(c: &[Xy], over: usize, below: &Rect) -> Self {
        let side = |v: Vec<i64>| -> i64 {
            let (lo, hi) = (v.iter().min(), v.iter().max());
            (hi.unwrap_or(&0) - lo.unwrap_or(&0)).max(1)
        };
        let area = sikkatu_model::units::poly(c).area() as f64;
        Form {
            over,
            corners: c.len(),
            w: side(c.iter().map(|q| q.0 .0).collect()),
            d: side(c.iter().map(|q| q.1 .0).collect()),
            area_m2: area / 1e6,
            share: area / below.area() as f64,
        }
    }

    /// Whether the two do not look the same: a rectangle and an L, and, unless
    /// `only_form`, a longer one or a larger one.
    pub fn differs(&self, o: &Form, only_form: bool) -> bool {
        let far = |a: f64, b: f64| a.max(b) >= DIFFERS * a.min(b);
        let ratio = |f: &Form| f.w.max(f.d) as f64 / f.w.min(f.d) as f64;
        self.corners != o.corners
            || !only_form && (far(ratio(self), ratio(o)) || far(self.area_m2, o.area_m2))
    }
}

/// The room under the opening `i` of the program and its rectangle.
fn below(prog: &Program, lay: &Layout, i: usize) -> Option<(usize, Rect)> {
    let d = prog.rooms[i].void_of?;
    let on = lay.levels.get(prog.rooms[d].level)?;
    on.iter().find(|(j, _)| *j == d).copied()
}

/// The forms of the openings of `lay`, the largest first.
pub fn forms(prog: &Program, lay: &Layout) -> Vec<Form> {
    let mut out: Vec<Form> = lay
        .voids
        .iter()
        .filter_map(|(i, _, c)| below(prog, lay, *i).map(|(d, r)| Form::of(c, d, &r)))
        .collect();
    out.sort_by(|a, b| b.area_m2.total_cmp(&a.area_m2).then(a.over.cmp(&b.over)));
    out
}

/// `lay` with every opening over a room two storeys high cut to a shape: the layout as it
/// is first, then one of each shape that fits at least one opening.
pub fn shapes(prog: &Program, lay: &Layout) -> Vec<(Shape, Layout)> {
    let rules = plan_rules();
    let mut out = vec![(Shape::Whole, lay.clone())];
    for shape in Shape::CUT {
        let mut voids = lay.voids.clone();
        let mut grown: BTreeMap<usize, Vec<Xy>> = BTreeMap::new();
        for (i, l, contour) in voids.iter_mut() {
            let Some(v) = Rect::of_poly(&sikkatu_model::units::poly(contour)) else {
                continue;
            };
            let Some((_, under)) = below(prog, lay, *i) else {
                continue;
            };
            // The room one passes through with the longest side at the opening.
            let hub = lay.levels[*l]
                .iter()
                .filter(|(j, _)| rules.is_hub(prog.rooms[*j].kind) && !grown.contains_key(j))
                .filter_map(|(j, r)| beside(&v, r).map(|(_, a, b)| (b - a, *j, *r)))
                .max_by(|x, y| x.0.cmp(&y.0).then(y.1.cmp(&x.1)));
            let Some((_, j, r)) = hub else { continue };
            if let Some((open, room)) = cut(rules, &lay.fp, &under, &v, &r, shape) {
                *contour = open;
                grown.insert(j, room);
            }
        }
        if !grown.is_empty() {
            out.push((
                shape,
                Layout {
                    notch: lay.notch,
                    voids,
                    grown,
                    ..lay.clone()
                },
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(c: &[Xy]) -> f64 {
        sikkatu_model::units::poly(c).area() as f64 / 1e6
    }

    /// A living room of 7 x 7 m in the south-west corner of the house, the hall upstairs
    /// along its whole east side: every shape, each with its own area, the floor the
    /// opening loses is the hall's.
    #[test]
    fn every_shape_of_an_opening() {
        let rules = plan_rules();
        let fp = Rect::new(0, 0, 14_000, 12_000);
        let v = Rect::new(0, 0, 7000, 7000);
        let hub = Rect::new(7000, 0, 9000, 12_000);
        let mut got = Vec::new();
        for s in Shape::CUT {
            let (open, room) = cut(rules, &fp, &v, &v, &hub, s).unwrap();
            assert!(
                (area(&open) + area(&room) - 49.0 - 24.0).abs() < 1e-9,
                "{s:?}"
            );
            assert!(area(&open) >= rules.second_light.least_share * 49.0);
            got.push((open.len(), area(&open)));
        }
        // Along one side, deep, along two sides (east and north), an L.
        assert_eq!(got[0], (4, 38.5));
        assert_eq!(got[2], (4, 30.25));
        assert_eq!(got[3].0, 6);
        assert!((got[3].1 - 36.75).abs() < 0.8, "{}", got[3].1);
        assert!(got[1].1 < got[0].1 && got[1].0 == 4);
        let mut areas: Vec<i64> = got.iter().map(|g| (g.1 * 100.0) as i64).collect();
        areas.sort_unstable();
        areas.dedup();
        assert_eq!(areas.len(), 4);
    }

    /// A small room keeps its opening whole where a gallery would leave a slit, and an
    /// opening no hall lies at is not cut.
    #[test]
    fn a_small_opening_stays_whole() {
        let rules = plan_rules();
        let fp = Rect::new(0, 0, 9000, 9000);
        let v = Rect::new(0, 0, 3600, 5000);
        let hub = Rect::new(3600, 0, 5600, 9000);
        assert!(cut(rules, &fp, &v, &v, &hub, Shape::Gallery).is_none());
        assert!(cut(rules, &fp, &v, &v, &hub, Shape::TwoSides).is_none());
        let away = Rect::new(5600, 0, 9000, 9000);
        let v = Rect::new(0, 0, 5000, 7000);
        assert!(cut(rules, &fp, &v, &v, &away, Shape::Gallery).is_none());
        // Beside it over less than a door's width.
        let narrow = Rect::new(5000, 6000, 9000, 9000);
        assert!(cut(rules, &fp, &v, &v, &narrow, Shape::Gallery).is_none());
    }
}
