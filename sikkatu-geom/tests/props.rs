// SPDX-License-Identifier: AGPL-3.0-or-later
//! Properties on random contours: the area of a union is the sum of the two areas minus
//! the area of their intersection, and no operation panics.

use proptest::prelude::*;
use sikkatu_geom::{difference, intersection, union, Poly, Pt};

const SPAN: i64 = 1_000_000;

fn rect(x: i64, y: i64, w: i64, h: i64) -> Poly {
    Poly::new(vec![
        Pt::new(x, y),
        Pt::new(x + w, y),
        Pt::new(x + w, y + h),
        Pt::new(x, y + h),
    ])
}

fn cross(o: Pt, a: Pt, b: Pt) -> i128 {
    (a.x - o.x) as i128 * (b.y - o.y) as i128 - (a.y - o.y) as i128 * (b.x - o.x) as i128
}

/// Convex hull (monotone chain), counter-clockwise, without collinear points.
fn hull(mut p: Vec<Pt>) -> Poly {
    p.sort();
    p.dedup();
    if p.len() < 3 {
        return Poly::new(p);
    }
    let mut h: Vec<Pt> = Vec::new();
    for pass in 0..2 {
        let start = h.len();
        let iter: Box<dyn Iterator<Item = &Pt>> = if pass == 0 {
            Box::new(p.iter())
        } else {
            Box::new(p.iter().rev())
        };
        for &q in iter {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    Poly::new(h)
}

/// Perimeter in whole millimetres (rounded down side by side).
fn perimeter(p: &Poly) -> i128 {
    p.sides()
        .map(|(a, b)| {
            let (dx, dy) = ((b.x - a.x) as i128, (b.y - a.y) as i128);
            (dx * dx + dy * dy).isqrt()
        })
        .sum()
}

fn point() -> impl Strategy<Value = Pt> {
    (-SPAN..SPAN, -SPAN..SPAN).prop_map(|(x, y)| Pt::new(x, y))
}

proptest! {
    /// Axis-parallel rectangles keep every vertex on the grid: the identity holds exactly.
    #[test]
    fn rectangles_union_area_exact(
        x1 in -SPAN..SPAN, y1 in -SPAN..SPAN, w1 in 1..SPAN, h1 in 1..SPAN,
        x2 in -SPAN..SPAN, y2 in -SPAN..SPAN, w2 in 1..SPAN, h2 in 1..SPAN,
    ) {
        let (a, b) = (rect(x1, y1, w1, h1), rect(x2, y2, w2, h2));
        let u = union(&a, &b).unwrap().area();
        let i = intersection(&a, &b).unwrap().area();
        prop_assert_eq!(u, a.area() + b.area() - i);
        let d = difference(&a, &b).unwrap().area();
        prop_assert_eq!(d, a.area() - i);
    }

    /// Slanted sides meet between grid points; the engine rounds such crossings to whole
    /// millimetres, so the identity holds within about a millimetre along every side.
    #[test]
    fn convex_union_area_within_rounding(
        pa in prop::collection::vec(point(), 3..12),
        pb in prop::collection::vec(point(), 3..12),
    ) {
        let (a, b) = (hull(pa), hull(pb));
        prop_assume!(a.len() >= 3 && b.len() >= 3);
        let u = union(&a, &b).unwrap().area();
        let i = intersection(&a, &b).unwrap().area();
        let tol = 2 * (perimeter(&a) + perimeter(&b));
        let gap = (u - (a.area() + b.area() - i)).abs();
        prop_assert!(gap <= tol, "gap {} > tolerance {}", gap, tol);
    }

    /// Inset and buildable on random convex plots: no panic, never more than the plot.
    #[test]
    fn inset_and_buildable_do_not_panic(
        pa in prop::collection::vec(point(), 3..12),
        d in 0i64..50_000,
        setbacks in prop::collection::vec(0i64..20_000, 12),
    ) {
        let a = hull(pa);
        prop_assume!(a.len() >= 3);
        let inset = a.inset(d).unwrap();
        prop_assert!(inset.area() <= a.area());
        let offs = &setbacks[..a.len()];
        let b = a.buildable(offs).unwrap();
        prop_assert!(b.area() <= a.area());
        // A self-intersecting point list must not panic either.
        let _ = Poly::new(a.points().iter().rev().step_by(2).copied().collect()).self_intersects();
    }
}
