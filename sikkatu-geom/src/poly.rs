// SPDX-License-Identifier: AGPL-3.0-or-later
//! Points and contours in whole millimetres, and what is computed on them directly:
//! signed area, orientation, point location, self-intersection and closure.

/// Largest coordinate magnitude a model may use: 10 km in millimetres. Coordinates are
/// counted from the project origin, so absolute UTM values never reach this crate.
pub const MAX_COORD_MM: i64 = 10_000_000;

/// A point in whole millimetres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pt {
    pub x: i64,
    pub y: i64,
}

impl Pt {
    pub const fn new(x: i64, y: i64) -> Self {
        Self { x, y }
    }

    /// Both coordinates within [`MAX_COORD_MM`].
    pub fn in_range(self) -> bool {
        self.x.abs() <= MAX_COORD_MM && self.y.abs() <= MAX_COORD_MM
    }
}

/// Twice the signed area of the triangle `a b c` (positive for a left turn), in `i128`.
pub(crate) fn cross(a: Pt, b: Pt, c: Pt) -> i128 {
    (b.x - a.x) as i128 * (c.y - a.y) as i128 - (b.y - a.y) as i128 * (c.x - a.x) as i128
}

/// Orientation of a contour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    /// Counter-clockwise: positive signed area.
    Ccw,
    /// Clockwise: negative signed area.
    Cw,
    /// Zero area.
    Degenerate,
}

/// Where a point lies relative to a contour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Inside,
    Boundary,
    Outside,
}

/// A contour: vertices in order, the first one not repeated at the end.
/// It may be in either orientation; operations that need one normalize it first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Poly {
    pts: Vec<Pt>,
}

impl Poly {
    /// The contour through `pts` exactly as given.
    pub fn new(pts: Vec<Pt>) -> Self {
        Self { pts }
    }

    /// The contour through `pts`; an explicitly repeated first vertex at the end is dropped.
    pub fn from_ring(mut pts: Vec<Pt>) -> Self {
        if is_closed(&pts) {
            pts.pop();
        }
        Self { pts }
    }

    pub fn points(&self) -> &[Pt] {
        &self.pts
    }

    pub fn len(&self) -> usize {
        self.pts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// Every vertex within [`MAX_COORD_MM`].
    pub fn in_range(&self) -> bool {
        self.pts.iter().all(|p| p.in_range())
    }

    /// Sides as pairs of consecutive vertices, the last one closing the contour.
    pub fn sides(&self) -> impl Iterator<Item = (Pt, Pt)> + '_ {
        let n = self.pts.len();
        (0..n).map(move |i| (self.pts[i], self.pts[(i + 1) % n]))
    }

    /// Twice the signed area in mm², exact (shoelace in `i128`).
    pub fn signed_area_x2(&self) -> i128 {
        self.sides()
            .map(|(a, b)| a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128)
            .sum()
    }

    /// Signed area in mm², positive for a counter-clockwise contour; a half mm² is
    /// rounded away from zero.
    pub fn signed_area(&self) -> i128 {
        crate::num::div_round(self.signed_area_x2(), 2)
    }

    /// Area in mm² regardless of orientation.
    pub fn area(&self) -> i128 {
        self.signed_area().abs()
    }

    pub fn orientation(&self) -> Orientation {
        match self.signed_area_x2().signum() {
            1 => Orientation::Ccw,
            -1 => Orientation::Cw,
            _ => Orientation::Degenerate,
        }
    }

    pub fn is_ccw(&self) -> bool {
        self.orientation() == Orientation::Ccw
    }

    /// The same contour counter-clockwise (vertex order reversed when it is clockwise).
    pub fn to_ccw(&self) -> Poly {
        let mut pts = self.pts.clone();
        if self.orientation() == Orientation::Cw {
            pts.reverse();
        }
        Poly { pts }
    }

    /// Where `p` lies: on a side, inside (non-zero winding number) or outside.
    /// Exact integer test, defined for points on the boundary too.
    pub fn locate(&self, p: Pt) -> Location {
        let mut winding = 0i32;
        for (a, b) in self.sides() {
            if cross(a, b, p) == 0 && within_box(a, b, p) {
                return Location::Boundary;
            }
            if a.y <= p.y {
                if b.y > p.y && cross(a, b, p) > 0 {
                    winding += 1;
                }
            } else if b.y <= p.y && cross(a, b, p) < 0 {
                winding -= 1;
            }
        }
        if winding != 0 {
            Location::Inside
        } else {
            Location::Outside
        }
    }

    /// `p` lies strictly inside.
    pub fn contains(&self, p: Pt) -> bool {
        self.locate(p) == Location::Inside
    }

    /// The contour crosses or touches itself: two sides intersect, a vertex lies on a
    /// side, or collinear sides overlap. Neighbouring sides share their vertex and count
    /// only when they run back over each other along one line.
    pub fn self_intersects(&self) -> bool {
        let n = self.pts.len();
        if n < 3 {
            return false;
        }
        for i in 0..n {
            let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
            for j in (i + 1)..n {
                let (c, d) = (self.pts[j], self.pts[(j + 1) % n]);
                let next = j == i + 1;
                let wrap = i == 0 && j == n - 1;
                if next || wrap {
                    // Shared vertex: `b == c` for neighbours, `a == d` for the closing pair.
                    let (s, p, q) = if next { (b, a, d) } else { (a, b, c) };
                    let v1 = (p.x - s.x, p.y - s.y);
                    let v2 = (q.x - s.x, q.y - s.y);
                    let cr = v1.0 as i128 * v2.1 as i128 - v1.1 as i128 * v2.0 as i128;
                    let dot = v1.0 as i128 * v2.0 as i128 + v1.1 as i128 * v2.1 as i128;
                    if cr == 0 && dot > 0 {
                        return true;
                    }
                } else if segments_touch(a, b, c, d) {
                    return true;
                }
            }
        }
        false
    }
}

/// The point list is explicitly closed: at least two points and the last equals the first.
pub fn is_closed(pts: &[Pt]) -> bool {
    pts.len() >= 2 && pts[0] == pts[pts.len() - 1]
}

/// `p`, already known to lie on the line `ab`, is within the segment's bounding box.
fn within_box(a: Pt, b: Pt, p: Pt) -> bool {
    p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
}

/// Segments `ab` and `cd` share at least one point (touching and overlap count).
fn segments_touch(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let (o1, o2, o3, o4) = (
        cross(a, b, c).signum(),
        cross(a, b, d).signum(),
        cross(c, d, a).signum(),
        cross(c, d, b).signum(),
    );
    // The general case also covers an endpoint lying on the other segment: a point on
    // line `ab` beyond the segment leaves `a` and `b` on one side of any other line.
    if o1 != o2 && o3 != o4 {
        return true;
    }
    (o1 == 0 && within_box(a, b, c))
        || (o2 == 0 && within_box(a, b, d))
        || (o3 == 0 && within_box(c, d, a))
        || (o4 == 0 && within_box(c, d, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poly(v: &[(i64, i64)]) -> Poly {
        Poly::new(v.iter().map(|&(x, y)| Pt::new(x, y)).collect())
    }

    #[test]
    fn area_and_orientation() {
        let r = poly(&[(0, 0), (6000, 0), (6000, 4000), (0, 4000)]);
        assert_eq!(r.signed_area(), 24_000_000);
        assert!(r.is_ccw());
        let cw = poly(&[(0, 0), (0, 4000), (6000, 4000), (6000, 0)]);
        assert_eq!(cw.signed_area(), -24_000_000);
        assert_eq!(cw.to_ccw().signed_area(), 24_000_000);
        // A half mm² rounds away from zero.
        assert_eq!(poly(&[(0, 0), (1, 0), (0, 1)]).signed_area(), 1);
        assert_eq!(poly(&[(0, 0), (0, 1), (1, 0)]).signed_area(), -1);
        assert_eq!(
            poly(&[(0, 0), (5, 5), (10, 10)]).orientation(),
            Orientation::Degenerate
        );
    }

    #[test]
    fn extreme_coordinates_do_not_overflow() {
        let m = MAX_COORD_MM;
        let r = poly(&[(-m, -m), (m, -m), (m, m), (-m, m)]);
        assert_eq!(r.signed_area(), 4 * m as i128 * m as i128);
        assert_eq!(r.locate(Pt::new(m, 0)), Location::Boundary);
    }

    #[test]
    fn point_location() {
        let r = poly(&[(0, 0), (6000, 0), (6000, 4000), (0, 4000)]);
        assert_eq!(r.locate(Pt::new(3000, 2000)), Location::Inside);
        assert_eq!(r.locate(Pt::new(6000, 2000)), Location::Boundary);
        assert_eq!(r.locate(Pt::new(0, 0)), Location::Boundary);
        assert_eq!(r.locate(Pt::new(6100, 2000)), Location::Outside);
        // The same answers for the clockwise contour.
        let cw = r
            .to_ccw()
            .points()
            .iter()
            .rev()
            .copied()
            .collect::<Vec<_>>();
        let cw = Poly::new(cw);
        assert_eq!(cw.locate(Pt::new(3000, 2000)), Location::Inside);
        assert_eq!(cw.locate(Pt::new(6100, 2000)), Location::Outside);
    }

    #[test]
    fn ring_closure() {
        let pts = vec![
            Pt::new(0, 0),
            Pt::new(10, 0),
            Pt::new(10, 10),
            Pt::new(0, 0),
        ];
        assert!(is_closed(&pts));
        assert_eq!(Poly::from_ring(pts).len(), 3);
        assert!(!is_closed(&[Pt::new(0, 0)]));
    }
}
