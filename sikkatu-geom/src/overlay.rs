// SPDX-License-Identifier: AGPL-3.0-or-later
//! Operations that build new contours: intersection, union and difference, the inward
//! offset of a contour (`inset`) and the plot minus its setbacks (`buildable`). They run
//! on the integer engine of `i_overlay` in its integer arithmetic mode, so the result is
//! the same on every machine. Contours go in counter-clockwise; results come out as
//! shapes with a counter-clockwise outer contour and clockwise holes.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::angle::Angle;
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
use i_overlay::mesh::int::style::{IntLineJoin, IntOutlineStyle};

use crate::num::{div_round, scaled_component};
use crate::poly::{cross, Poly, Pt, MAX_COORD_MM};

type IPt = IntPoint<i64>;

/// Corners of an inset sharper than this keep a clipped miter instead of a sharp point:
/// 30 degrees in `i_overlay` angle units (a full turn is 2^32).
const MITER_MIN_ANGLE_BITS: u32 = 357_913_941;

/// How far a corner piece of `buildable` may reach, per coordinate, from where its inner
/// edges start. Two inner edges that are almost parallel meet very far away; such a piece
/// is cut off this far along both edges, at points that lie exactly on the edges. Anything
/// beyond is more than a thousand kilometres from the plot, and every coordinate stays well
/// inside the range of the 64-bit engine.
const FAR_MM: i128 = 1_000_000_000_000_000;

/// Why a geometric operation was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GeomError {
    /// A coordinate, a setback or an inset distance is beyond `MAX_COORD_MM`.
    OutOfRange,
    /// `buildable` got a number of setbacks different from the number of sides.
    SetbackCount { sides: usize, setbacks: usize },
    /// A setback or an inset distance is negative.
    NegativeDistance,
    /// The offset engine refused the contour.
    Offset(String),
}

impl std::fmt::Display for GeomError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GeomError::OutOfRange => write!(f, "coordinate or distance beyond 10 km"),
            GeomError::SetbackCount { sides, setbacks } => {
                write!(f, "{setbacks} setbacks for {sides} sides")
            }
            GeomError::NegativeDistance => write!(f, "negative distance"),
            GeomError::Offset(e) => write!(f, "offset failed: {e}"),
        }
    }
}

impl std::error::Error for GeomError {}

/// One connected piece of a region: its outer contour and its holes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub outer: Poly,
    pub holes: Vec<Poly>,
}

impl From<Poly> for Shape {
    fn from(outer: Poly) -> Shape {
        Shape {
            outer,
            holes: Vec::new(),
        }
    }
}

impl Shape {
    /// Its contours, the outer one first.
    pub fn rings(&self) -> impl Iterator<Item = &Poly> {
        std::iter::once(&self.outer).chain(&self.holes)
    }

    /// Area in mm²: the outer contour minus the holes.
    pub fn area(&self) -> i128 {
        self.outer.area() - self.holes.iter().map(Poly::area).sum::<i128>()
    }
}

/// A result of an operation: zero or more shapes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub shapes: Vec<Shape>,
}

impl Region {
    /// Area in mm².
    pub fn area(&self) -> i128 {
        self.shapes.iter().map(Shape::area).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.shapes.is_empty()
    }

    fn from_engine(shapes: Vec<Vec<Vec<IPt>>>) -> Region {
        let to_poly = |c: &Vec<IPt>| Poly::new(c.iter().map(|p| Pt::new(p.x, p.y)).collect());
        Region {
            shapes: shapes
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| Shape {
                    outer: to_poly(&s[0]),
                    holes: s[1..].iter().map(to_poly).collect(),
                })
                .collect(),
        }
    }
}

fn engine_contour(p: &Poly) -> Vec<IPt> {
    p.to_ccw()
        .points()
        .iter()
        .map(|q| IPt::new(q.x, q.y))
        .collect()
}

fn check_range(polys: &[&Poly]) -> Result<(), GeomError> {
    if polys.iter().all(|p| p.in_range()) {
        Ok(())
    } else {
        Err(GeomError::OutOfRange)
    }
}

fn boolean(a: &Poly, b: &Poly, rule: OverlayRule) -> Result<Region, GeomError> {
    check_range(&[a, b])?;
    let (sa, sb) = (engine_contour(a), engine_contour(b));
    Ok(Region::from_engine(sa.overlay(
        &sb,
        rule,
        FillRule::NonZero,
    )))
}

/// The part common to `a` and `b`.
pub fn intersection(a: &Poly, b: &Poly) -> Result<Region, GeomError> {
    boolean(a, b, OverlayRule::Intersect)
}

/// Everything covered by `a` or `b`.
pub fn union(a: &Poly, b: &Poly) -> Result<Region, GeomError> {
    boolean(a, b, OverlayRule::Union)
}

/// Everything covered by any of `of` and by none of `cut`, pieces with holes among them; nothing
/// for none.
pub fn joined(of: &[Shape], cut: &[Shape]) -> Result<Region, GeomError> {
    let all = of.iter().chain(cut);
    check_range(&all.flat_map(Shape::rings).collect::<Vec<_>>())?;
    // A hole goes round the other way: a place is covered where the turns do not cancel out.
    let contours = |shapes: &[Shape]| -> Vec<Vec<IPt>> {
        let one = |s: &Shape| {
            let holes = s.holes.iter().map(engine_contour).map(|mut h| {
                h.reverse();
                h
            });
            std::iter::once(engine_contour(&s.outer))
                .chain(holes)
                .collect::<Vec<_>>()
        };
        shapes.iter().flat_map(one).collect()
    };
    Ok(Region::from_engine(contours(of).overlay(
        &contours(cut),
        OverlayRule::Difference,
        FillRule::NonZero,
    )))
}

/// The part of `a` outside `b`.
pub fn difference(a: &Poly, b: &Poly) -> Result<Region, GeomError> {
    boolean(a, b, OverlayRule::Difference)
}

/// The part of `a` outside every one of `others`.
pub fn without(a: &Poly, others: &[Poly]) -> Result<Region, GeomError> {
    let all: Vec<&Poly> = std::iter::once(a).chain(others).collect();
    check_range(&all)?;
    let from = vec![engine_contour(a)];
    let cut: Vec<Vec<IPt>> = others.iter().map(engine_contour).collect();
    Ok(Region::from_engine(from.overlay(
        &cut,
        OverlayRule::Difference,
        FillRule::NonZero,
    )))
}

impl Poly {
    /// The region `d_mm` inside the contour: every side moved inwards by `d_mm`, corners
    /// kept sharp (miter), clipped only where they are sharper than 30 degrees. An
    /// L-shaped room inset by half a wall thickness gives its area by the inner faces.
    /// The contour may be in either orientation; a contour that collapses gives an empty
    /// region.
    pub fn inset(&self, d_mm: i64) -> Result<Region, GeomError> {
        check_range(&[self])?;
        if d_mm < 0 {
            return Err(GeomError::NegativeDistance);
        }
        if d_mm > MAX_COORD_MM {
            return Err(GeomError::OutOfRange);
        }
        let style = IntOutlineStyle::new(-d_mm)
            .line_join(IntLineJoin::Miter(Angle::from_bits(MITER_MIN_ANGLE_BITS)));
        let contour = engine_contour(self);
        contour
            .outline(&style)
            .map(Region::from_engine)
            .map_err(|e| GeomError::Offset(format!("{e:?}")))
    }

    /// The plot minus its setbacks: side `i` (from vertex `i` to vertex `i + 1`) keeps a
    /// strip of width `setbacks_mm[i]` free. Each strip is the rectangle along its side;
    /// at a corner whose inner angle is more than 90 degrees (an obtuse corner or an
    /// inward one) the two strips are carried on until their inner edges meet, so the
    /// corner keeps a full setback in both directions, on the safe side: at a right inward
    /// corner a d1 x d2 rectangle is cut. Inner edges are rounded to whole millimetres.
    /// The contour may be in either orientation; setbacks follow its sides as given.
    pub fn buildable(&self, setbacks_mm: &[i64]) -> Result<Region, GeomError> {
        self.buildable_reaching(setbacks_mm, FAR_MM)
    }

    fn buildable_reaching(&self, setbacks_mm: &[i64], far: i128) -> Result<Region, GeomError> {
        check_range(&[self])?;
        let n = self.len();
        if setbacks_mm.len() != n {
            return Err(GeomError::SetbackCount {
                sides: n,
                setbacks: setbacks_mm.len(),
            });
        }
        if setbacks_mm.iter().any(|&d| d < 0) {
            return Err(GeomError::NegativeDistance);
        }
        if setbacks_mm.iter().any(|&d| d > MAX_COORD_MM) {
            return Err(GeomError::OutOfRange);
        }
        // Work on the counter-clockwise contour; side i of the reversed contour is side
        // n - 2 - i of the given one.
        let ccw = self.to_ccw();
        let offs: Vec<i64> = if ccw.points() == self.points() {
            setbacks_mm.to_vec()
        } else {
            (0..n).map(|i| setbacks_mm[(2 * n - 2 - i) % n]).collect()
        };
        let pts = ccw.points();
        // Inward offset of every side: the left normal of a counter-clockwise side.
        let shift: Vec<(i64, i64)> = (0..n)
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % n]);
                let (dx, dy) = ((b.x - a.x) as i128, (b.y - a.y) as i128);
                let len2 = dx * dx + dy * dy;
                if offs[i] == 0 || len2 == 0 {
                    return (0, 0);
                }
                let d = offs[i] as i128;
                (
                    -scaled_component(d, dy, len2) as i64,
                    scaled_component(d, dx, len2) as i64,
                )
            })
            .collect();
        let mut cut: Vec<Vec<IPt>> = Vec::new();
        let mut push = |piece: Vec<Pt>| {
            let p = Poly::new(piece).to_ccw();
            if p.signed_area_x2() != 0 {
                cut.push(engine_contour(&p));
            }
        };
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (ox, oy) = shift[i];
            if (ox, oy) != (0, 0) {
                push(vec![
                    a,
                    b,
                    Pt::new(b.x + ox, b.y + oy),
                    Pt::new(a.x + ox, a.y + oy),
                ]);
            }
        }
        for v_i in 0..n {
            // Corner at vertex v between side i (u -> v) and side j (v -> w).
            let i = (v_i + n - 1) % n;
            let (u, v, w) = (pts[i], pts[v_i], pts[(v_i + 1) % n]);
            let turn = cross(u, v, w);
            let e_i = ((v.x - u.x) as i128, (v.y - u.y) as i128);
            let e_j = ((w.x - v.x) as i128, (w.y - v.y) as i128);
            let dot = e_i.0 * e_j.0 + e_i.1 * e_j.1;
            let obtuse_or_inward = turn < 0 || (turn > 0 && dot > 0);
            if turn == 0 || !obtuse_or_inward || (shift[i] == (0, 0) && shift[v_i] == (0, 0)) {
                continue;
            }
            let a_i = Pt::new(v.x + shift[i].0, v.y + shift[i].1);
            let a_j = Pt::new(v.x + shift[v_i].0, v.y + shift[v_i].1);
            // Inner edges a_i + t e_i and a_j + s e_j meet where
            // t = cross(a_j - a_i, e_j) / cross(e_i, e_j) and
            // s = cross(a_j - a_i, e_i) / cross(e_i, e_j).
            let den = e_i.0 * e_j.1 - e_i.1 * e_j.0;
            let rel = ((a_j.x - a_i.x) as i128, (a_j.y - a_i.y) as i128);
            let num = rel.0 * e_j.1 - rel.1 * e_j.0;
            if num.abs() * reach(e_i) <= 2 * far * den.abs() {
                let p = Pt::new(
                    a_i.x + div_round(num * e_i.0, den) as i64,
                    a_i.y + div_round(num * e_i.1, den) as i64,
                );
                push(vec![v, a_i, p, a_j]);
            } else {
                // The meeting point is more than 2 * far away: stop both inner edges at
                // whole multiples of their direction, between far and far + one side.
                let num_j = rel.0 * e_i.1 - rel.1 * e_i.0;
                let p_i = along(a_i, e_i, num.signum() * den.signum(), far);
                let p_j = along(a_j, e_j, num_j.signum() * den.signum(), far);
                push(vec![v, a_i, p_i, p_j, a_j]);
            }
        }
        let site = engine_contour(&ccw);
        Ok(Region::from_engine(site.overlay(
            &cut,
            OverlayRule::Difference,
            FillRule::NonZero,
        )))
    }
}

/// The larger coordinate of a direction, at least 1 for a side of nonzero length.
fn reach(e: (i128, i128)) -> i128 {
    e.0.abs().max(e.1.abs())
}

/// The point `k * e` from `a` in direction `sign`, with the smallest whole `k` that
/// reaches `far` in one coordinate: it lies exactly on the line through `a` along `e`.
fn along(a: Pt, e: (i128, i128), sign: i128, far: i128) -> Pt {
    let m = reach(e);
    let k = (far + m - 1) / m * sign;
    Pt::new(a.x + (k * e.0) as i64, a.y + (k * e.1) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poly(v: &[(i64, i64)]) -> Poly {
        Poly::new(v.iter().map(|&(x, y)| Pt::new(x, y)).collect())
    }

    #[test]
    fn booleans_of_two_rectangles() {
        let a = poly(&[(0, 0), (6000, 0), (6000, 4000), (0, 4000)]);
        let b = poly(&[(4000, 0), (10000, 0), (10000, 4000), (4000, 4000)]);
        assert_eq!(intersection(&a, &b).unwrap().area(), 8_000_000);
        assert_eq!(union(&a, &b).unwrap().area(), 40_000_000);
        assert_eq!(difference(&a, &b).unwrap().area(), 16_000_000);
    }

    #[test]
    fn pieces_with_holes_are_joined() {
        let square =
            |x: i64, y: i64, a: i64| poly(&[(x, y), (x + a, y), (x + a, y + a), (x, y + a)]);
        let ring = Shape {
            outer: square(0, 0, 100),
            // Whichever way round it is told.
            holes: vec![poly(&[(20, 20), (20, 80), (80, 80), (80, 20)])],
        };
        assert_eq!(
            joined(std::slice::from_ref(&ring), &[]).unwrap().area(),
            6400
        );
        // Another one covers a half of the hole and goes on over the ring.
        let over = Shape::from(square(20, 20, 30));
        let more = Shape::from(square(90, 90, 20));
        let all = joined(&[ring.clone(), over.clone(), more], &[]).unwrap();
        assert_eq!((all.area(), all.shapes.len()), (6400 + 900 + 300, 1));
        // What is cut out may have a hole as well: what is in it stays.
        let left = joined(&[over], &[ring]).unwrap();
        assert_eq!(left.area(), 900);
        assert!(joined(&[], &[]).unwrap().is_empty());
    }

    #[test]
    fn errors() {
        let far = poly(&[(0, 0), (20_000_000, 0), (0, 10)]);
        assert_eq!(far.inset(1), Err(GeomError::OutOfRange));
        let r = poly(&[(0, 0), (10, 0), (10, 10), (0, 10)]);
        assert_eq!(r.inset(-1), Err(GeomError::NegativeDistance));
        assert_eq!(r.inset(MAX_COORD_MM + 1), Err(GeomError::OutOfRange));
        assert_eq!(
            r.buildable(&[1, 1, MAX_COORD_MM + 1, 1]),
            Err(GeomError::OutOfRange)
        );
        assert_eq!(
            r.buildable(&[1, 1]),
            Err(GeomError::SetbackCount {
                sides: 4,
                setbacks: 2
            })
        );
    }

    #[test]
    fn buildable_follows_sides_of_a_clockwise_contour() {
        // The same plot both ways round: 100 along the bottom, 500 along the top.
        let ccw = poly(&[(0, 0), (6000, 0), (6000, 4000), (0, 4000)]);
        let cw = poly(&[(0, 0), (0, 4000), (6000, 4000), (6000, 0)]);
        let a = ccw.buildable(&[100, 0, 500, 0]).unwrap();
        // Clockwise sides: left, top, right, bottom.
        let b = cw.buildable(&[0, 500, 0, 100]).unwrap();
        assert_eq!(a.area(), 6000 * 3400);
        assert_eq!(b.area(), a.area());
    }

    #[test]
    fn nearly_straight_inward_corner_is_cut_off_exactly() {
        // Sides along consecutive Fibonacci vectors: the corner at the origin turns
        // inwards by the smallest possible amount (cross product -1), so the inner edges
        // of setbacks 100 and 5000 meet about 1e17 mm away.
        let plot = poly(&[
            (-5_702_887, -3_524_578),
            (0, 0),
            (3_524_578, 2_178_309),
            (3_524_578, 9_000_000),
            (-5_702_887, 9_000_000),
        ]);
        assert!(plot.is_ccw());
        let setbacks = [100, 5000, 0, 0, 0];
        let cut_off = plot.buildable(&setbacks).unwrap();
        // With a reach of 1e18 the piece is not cut off: its far point fits the engine.
        let whole = plot
            .buildable_reaching(&setbacks, 1_000_000_000_000_000_000)
            .unwrap();
        assert_eq!(cut_off, whole);
        assert!(cut_off.area() > 0 && cut_off.area() < plot.area());
    }
}
