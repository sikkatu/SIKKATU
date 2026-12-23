// SPDX-License-Identifier: AGPL-3.0-or-later
//! Orthogonal plans: rectangles and contours whose sides run along X or Y, as the plans
//! of v1 are. A [`Raster`] cuts the plane by every X and every Y of the contours it is
//! given into cells; every contour then covers whole cells, and overlaps, gaps, holes and
//! the area of a union are exact sums of cell areas in `i128`. Nothing rounds.

use crate::poly::{Location, Poly, Pt};

/// An axis-aligned rectangle, `x0 < x1` and `y0 < y1` for a proper one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rect {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

impl Rect {
    pub const fn new(x0: i64, y0: i64, x1: i64, y1: i64) -> Rect {
        Rect { x0, y0, x1, y1 }
    }

    pub fn width(&self) -> i64 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> i64 {
        self.y1 - self.y0
    }

    /// Area in mm².
    pub fn area(&self) -> i128 {
        i128::from(self.width().max(0)) * i128::from(self.height().max(0))
    }

    /// Both sides positive.
    pub fn is_proper(&self) -> bool {
        self.x1 > self.x0 && self.y1 > self.y0
    }

    /// The counter-clockwise contour from the lower-left corner.
    pub fn poly(&self) -> Poly {
        Poly::new(vec![
            Pt::new(self.x0, self.y0),
            Pt::new(self.x1, self.y0),
            Pt::new(self.x1, self.y1),
            Pt::new(self.x0, self.y1),
        ])
    }

    /// The same rectangle grown by `d` on every side (shrunk for a negative `d`).
    pub fn grow(&self, d: i64) -> Rect {
        Rect::new(self.x0 - d, self.y0 - d, self.x1 + d, self.y1 + d)
    }

    /// `other` lies inside this rectangle, boundaries included.
    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.x0 >= self.x0 && other.x1 <= self.x1 && other.y0 >= self.y0 && other.y1 <= self.y1
    }

    /// The area both rectangles cover.
    pub fn overlap(&self, other: &Rect) -> i128 {
        let w = self.x1.min(other.x1) - self.x0.max(other.x0);
        let h = self.y1.min(other.y1) - self.y0.max(other.y0);
        if w <= 0 || h <= 0 {
            0
        } else {
            i128::from(w) * i128::from(h)
        }
    }

    /// The rectangle of a contour that is one: four corners, sides along X and Y.
    pub fn of_poly(p: &Poly) -> Option<Rect> {
        let pts = p.points();
        if pts.len() != 4 || !is_orthogonal(p) {
            return None;
        }
        let x0 = pts.iter().map(|q| q.x).min()?;
        let x1 = pts.iter().map(|q| q.x).max()?;
        let y0 = pts.iter().map(|q| q.y).min()?;
        let y1 = pts.iter().map(|q| q.y).max()?;
        let r = Rect::new(x0, y0, x1, y1);
        r.is_proper().then_some(r)
    }
}

/// Every side runs along X or along Y, and no side has zero length.
pub fn is_orthogonal(p: &Poly) -> bool {
    p.len() >= 4 && p.sides().all(|(a, b)| (a.x == b.x) != (a.y == b.y))
}

/// The cells of the plane cut by the coordinates of some contours, with a margin cell
/// on every side, so the outside of every contour is connected around them.
#[derive(Clone, Debug)]
pub struct Raster {
    xs: Vec<i64>,
    ys: Vec<i64>,
}

/// A set of cells of a raster.
pub type Mask = Vec<bool>;

impl Raster {
    /// The raster of the vertices of `polys` (orthogonal contours) and of `extra` points.
    pub fn new(polys: &[&Poly], extra: &[Pt]) -> Raster {
        let mut xs: Vec<i64> = Vec::new();
        let mut ys: Vec<i64> = Vec::new();
        for p in polys {
            for q in p.points() {
                xs.push(q.x);
                ys.push(q.y);
            }
        }
        for q in extra {
            xs.push(q.x);
            ys.push(q.y);
        }
        xs.sort_unstable();
        xs.dedup();
        ys.sort_unstable();
        ys.dedup();
        if let (Some(&x0), Some(&x1)) = (xs.first(), xs.last()) {
            xs.insert(0, x0 - 1);
            xs.push(x1 + 1);
        }
        if let (Some(&y0), Some(&y1)) = (ys.first(), ys.last()) {
            ys.insert(0, y0 - 1);
            ys.push(y1 + 1);
        }
        Raster { xs, ys }
    }

    /// The lines across X the cells lie between, the margin included.
    pub fn xs(&self) -> &[i64] {
        &self.xs
    }

    /// The lines across Y the cells lie between, the margin included.
    pub fn ys(&self) -> &[i64] {
        &self.ys
    }

    /// Columns and rows of cells.
    pub fn dims(&self) -> (usize, usize) {
        (
            self.xs.len().saturating_sub(1),
            self.ys.len().saturating_sub(1),
        )
    }

    fn len(&self) -> usize {
        let (nx, ny) = self.dims();
        nx * ny
    }

    /// An empty set of cells.
    pub fn empty(&self) -> Mask {
        vec![false; self.len()]
    }

    /// The rectangle of cell `k`.
    pub fn cell(&self, k: usize) -> Rect {
        let (nx, _) = self.dims();
        let (i, j) = (k % nx, k / nx);
        Rect::new(self.xs[i], self.ys[j], self.xs[i + 1], self.ys[j + 1])
    }

    /// The area of the cells of `m`, mm².
    pub fn area(&self, m: &Mask) -> i128 {
        m.iter()
            .enumerate()
            .filter(|(_, &on)| on)
            .map(|(k, _)| self.cell(k).area())
            .sum()
    }

    /// The cells inside `p`. The contour must be orthogonal with its vertices on the
    /// raster; then no cell is cut by it and the centre of a cell tells where it lies.
    pub fn mask(&self, p: &Poly) -> Mask {
        let (nx, ny) = self.dims();
        let mut m = self.empty();
        if let Some(r) = Rect::of_poly(p) {
            let i0 = self.xs.partition_point(|&x| x < r.x0);
            let i1 = self.xs.partition_point(|&x| x < r.x1);
            let j0 = self.ys.partition_point(|&y| y < r.y0);
            let j1 = self.ys.partition_point(|&y| y < r.y1);
            for j in j0..j1.min(ny) {
                for i in i0..i1.min(nx) {
                    m[j * nx + i] = true;
                }
            }
            return m;
        }
        // Doubled coordinates put the centre of a cell on whole numbers.
        let doubled = Poly::new(
            p.points()
                .iter()
                .map(|q| Pt::new(2 * q.x, 2 * q.y))
                .collect(),
        );
        for j in 0..ny {
            for i in 0..nx {
                let c = Pt::new(self.xs[i] + self.xs[i + 1], self.ys[j] + self.ys[j + 1]);
                if doubled.locate(c) == Location::Inside {
                    m[j * nx + i] = true;
                }
            }
        }
        m
    }

    fn neighbours(&self, k: usize) -> impl Iterator<Item = usize> {
        let (nx, ny) = self.dims();
        let (i, j) = (k % nx, k / nx);
        let mut out = Vec::with_capacity(4);
        if i > 0 {
            out.push(k - 1);
        }
        if i + 1 < nx {
            out.push(k + 1);
        }
        if j > 0 {
            out.push(k - nx);
        }
        if j + 1 < ny {
            out.push(k + nx);
        }
        out.into_iter()
    }

    /// The cells reachable from `start` through cells where `inside` holds, sharing sides.
    fn flood(&self, inside: &Mask, start: &[usize]) -> Mask {
        let mut seen = self.empty();
        let mut stack: Vec<usize> = start.iter().copied().filter(|&k| inside[k]).collect();
        for &k in &stack {
            seen[k] = true;
        }
        while let Some(k) = stack.pop() {
            for n in self.neighbours(k) {
                if inside[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            }
        }
        seen
    }

    /// The cells outside `m` that the outside of the raster cannot reach: its holes.
    pub fn holes(&self, m: &Mask) -> Mask {
        let (nx, ny) = self.dims();
        let free: Mask = m.iter().map(|&on| !on).collect();
        let border: Vec<usize> = (0..self.len())
            .filter(|&k| {
                let (i, j) = (k % nx, k / nx);
                i == 0 || j == 0 || i + 1 == nx || j + 1 == ny
            })
            .collect();
        let outside = self.flood(&free, &border);
        free.iter().zip(&outside).map(|(&f, &o)| f && !o).collect()
    }

    /// `m` with its holes filled: everything its outer contours enclose.
    pub fn filled(&self, m: &Mask) -> Mask {
        let h = self.holes(m);
        m.iter().zip(&h).map(|(&a, &b)| a || b).collect()
    }

    /// The contour of `m`, counterclockwise from its lowest left corner, no corner on a
    /// straight side; `None` when it is empty, not one piece, has a hole or touches itself
    /// at a corner.
    pub fn outline(&self, m: &Mask) -> Option<Poly> {
        let (nx, ny) = self.dims();
        let on = |i: usize, j: usize| i < nx && j < ny && m[j * nx + i];
        // The sides of the cells with the set on their left, by the corner they leave.
        let mut from: std::collections::BTreeMap<(usize, usize), (usize, usize)> =
            std::collections::BTreeMap::new();
        for j in 0..ny {
            for i in 0..nx {
                if !on(i, j) {
                    continue;
                }
                let (n, below) = ((i, j), j > 0 && on(i, j - 1));
                let left = i > 0 && on(i - 1, j);
                for (free, a, b) in [
                    (!below, n, (i + 1, j)),
                    (!on(i + 1, j), (i + 1, j), (i + 1, j + 1)),
                    (!on(i, j + 1), (i + 1, j + 1), (i, j + 1)),
                    (!left, (i, j + 1), n),
                ] {
                    if free && from.insert(a, b).is_some() {
                        return None;
                    }
                }
            }
        }
        let start = *from.keys().min_by_key(|(i, j)| (*j, *i))?;
        let (mut ring, mut at) = (Vec::new(), start);
        loop {
            ring.push(at);
            at = from.remove(&at)?;
            if at == start {
                break;
            }
        }
        if !from.is_empty() {
            return None;
        }
        let n = ring.len();
        let pts = (0..n)
            .filter(|&k| {
                let (a, b, c) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
                !(a.0 == b.0 && b.0 == c.0 || a.1 == b.1 && b.1 == c.1)
            })
            .map(|k| Pt::new(self.xs[ring[k].0], self.ys[ring[k].1]))
            .collect();
        Some(Poly::new(pts))
    }

    /// The cells of one piece of `m` with cell `k`.
    pub fn piece_of(&self, m: &Mask, k: usize) -> Mask {
        self.flood(m, &[k])
    }

    /// The number of pieces of `m` (cells joined by a side).
    pub fn pieces(&self, m: &Mask) -> usize {
        let mut left = m.clone();
        let mut n = 0;
        while let Some(k) = left.iter().position(|&on| on) {
            let piece = self.flood(m, &[k]);
            for (l, p) in left.iter_mut().zip(&piece) {
                if *p {
                    *l = false;
                }
            }
            n += 1;
        }
        n
    }
}

/// `a` and not `b`, cell by cell.
pub fn minus(a: &Mask, b: &Mask) -> Mask {
    a.iter().zip(b).map(|(&x, &y)| x && !y).collect()
}

/// `a` or `b`, cell by cell.
pub fn or(a: &Mask, b: &Mask) -> Mask {
    a.iter().zip(b).map(|(&x, &y)| x || y).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x0: i64, y0: i64, x1: i64, y1: i64) -> Poly {
        Rect::new(x0, y0, x1, y1).poly()
    }

    #[test]
    fn rectangles() {
        let a = Rect::new(0, 0, 4000, 3000);
        assert_eq!(a.area(), 12_000_000);
        assert_eq!(a.overlap(&Rect::new(3000, 1000, 6000, 5000)), 2_000_000);
        assert_eq!(a.overlap(&Rect::new(4000, 0, 6000, 3000)), 0);
        assert_eq!(Rect::of_poly(&a.poly()), Some(a));
        assert!(is_orthogonal(&a.poly()));
        let tri = Poly::new(vec![Pt::new(0, 0), Pt::new(10, 0), Pt::new(0, 10)]);
        assert_eq!(Rect::of_poly(&tri), None);
        assert!(a.grow(100).contains_rect(&a));
    }

    #[test]
    fn union_hole_and_pieces() {
        // A ring of four rooms around an empty middle 1000 x 1000.
        let rooms = [
            r(0, 0, 3000, 1000),
            r(0, 2000, 3000, 3000),
            r(0, 1000, 1000, 2000),
            r(2000, 1000, 3000, 2000),
        ];
        let refs: Vec<&Poly> = rooms.iter().collect();
        let ras = Raster::new(&refs, &[]);
        let mut all = ras.empty();
        for p in &rooms {
            all = or(&all, &ras.mask(p));
        }
        assert_eq!(ras.area(&all), 8_000_000);
        assert_eq!(ras.area(&ras.holes(&all)), 1_000_000);
        assert_eq!(ras.area(&ras.filled(&all)), 9_000_000);
        assert_eq!(ras.pieces(&all), 1);
        // Two rooms apart are two pieces, without a hole.
        let apart = [r(0, 0, 1000, 1000), r(2000, 0, 3000, 1000)];
        let refs: Vec<&Poly> = apart.iter().collect();
        let ras = Raster::new(&refs, &[]);
        let m = or(&ras.mask(&apart[0]), &ras.mask(&apart[1]));
        assert_eq!(ras.pieces(&m), 2);
        assert_eq!(ras.area(&ras.holes(&m)), 0);
    }

    #[test]
    fn the_outline_of_cells() {
        let parts = [
            r(0, 0, 2000, 1000),
            r(0, 1000, 1000, 3000),
            r(2000, 0, 3000, 1000),
        ];
        let refs: Vec<&Poly> = parts.iter().collect();
        let ras = Raster::new(&refs, &[Pt::new(500, 500)]);
        let mut all = ras.empty();
        for p in &parts {
            all = or(&all, &ras.mask(p));
        }
        let l = ras.outline(&all).unwrap();
        let pt = |x, y| Pt::new(x, y);
        assert_eq!(
            l.points(),
            [
                pt(0, 0),
                pt(3000, 0),
                pt(3000, 1000),
                pt(1000, 1000),
                pt(1000, 3000),
                pt(0, 3000)
            ]
        );
        assert_eq!(l.area(), ras.area(&all));
        // Two pieces, a hole, two cells that meet at a corner: no one contour.
        let two = or(
            &ras.mask(&r(0, 0, 500, 500)),
            &ras.mask(&r(1000, 0, 2000, 1000)),
        );
        assert!(ras.outline(&two).is_none() && ras.outline(&ras.empty()).is_none());
        let corner = or(
            &ras.mask(&r(0, 0, 500, 500)),
            &ras.mask(&r(500, 500, 1000, 1000)),
        );
        assert!(ras.outline(&corner).is_none());
        let ring = minus(
            &ras.mask(&r(0, 0, 3000, 3000)),
            &ras.mask(&r(1000, 500, 2000, 1000)),
        );
        assert!(ras.outline(&ring).is_none());
    }

    #[test]
    fn an_l_shaped_contour_covers_its_cells() {
        let l = Poly::new(vec![
            Pt::new(0, 0),
            Pt::new(4000, 0),
            Pt::new(4000, 2000),
            Pt::new(2000, 2000),
            Pt::new(2000, 4000),
            Pt::new(0, 4000),
        ]);
        let ras = Raster::new(&[&l], &[]);
        assert_eq!(ras.area(&ras.mask(&l)), 12_000_000);
        assert_eq!(
            ras.area(&minus(&ras.mask(&l), &ras.mask(&r(0, 0, 2000, 2000)))),
            8_000_000
        );
    }
}
