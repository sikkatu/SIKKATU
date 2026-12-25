// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether a column goes through the plate under it, or a pile through the plate over it
//! (PR 5.2). A plate gives way along a contour half of its depth from the faces of what presses
//! on it. Concrete holds it there by its strength in tension over the length of the contour and
//! the depth of the plate; a moment presses one side of the contour more than the others. Near
//! an edge the contour does not close: where its two sides are shorter to the edge than the side
//! between them is long, the contour without that side is looked at too, and in a corner the one
//! without both.
//!
//! Lengths are in mm, forces in N, strengths in MPa.

/// What presses on a plate: a rectangle and the forces it brings.
#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    pub id: String,
    /// Its middle on the plan, and its sides along X and Y.
    pub at: [f64; 2],
    pub size: [f64; 2],
    /// A pile, from below; else a column.
    pub from_below: bool,
    /// How deep in the plate its end is.
    pub inside: f64,
    /// The force across the plate, and the moments that turn it along X and along Y.
    pub force: f64,
    pub turns: [f64; 2],
    /// From its middle to the edges of the plate: to the lower and the larger x, then y.
    pub edges: [[f64; 2]; 2],
}

/// The contour as straight lines.
struct Contour(Vec<[[f64; 2]; 2]>);

impl Contour {
    fn length(&self) -> f64 {
        let of = |l: &[[f64; 2]; 2]| (l[1][0] - l[0][0]).abs() + (l[1][1] - l[0][1]).abs();
        self.0.iter().map(of).sum()
    }

    /// Its middle along one axis of the plan.
    fn middle(&self, k: usize) -> f64 {
        let of = |l: &[[f64; 2]; 2]| {
            let long = (l[1][0] - l[0][0]).abs() + (l[1][1] - l[0][1]).abs();
            long * (l[0][k] + l[1][k]) / 2.0
        };
        self.0.iter().map(of).sum::<f64>() / self.length()
    }

    /// Its section modulus against a moment that turns it along the axis `k`, for lines one
    /// millimetre wide.
    fn modulus(&self, k: usize) -> f64 {
        let c = self.middle(k);
        let (mut i, mut far) = (0.0, 0.0f64);
        for l in &self.0 {
            let long = (l[1][0] - l[0][0]).abs() + (l[1][1] - l[0][1]).abs();
            let (a, b) = (l[0][k] - c, l[1][k] - c);
            // A line across the axis is all at one place, one along it from `a` to `b`.
            i += long * (a * a + a * b + b * b) / 3.0;
            far = far.max(a.abs()).max(b.abs());
        }
        i / far
    }
}

impl Press {
    /// The contours round it `off` from its faces: whole, and open to the edges near it.
    fn contours(&self, off: f64) -> Vec<Contour> {
        let half = [self.size[0] / 2.0 + off, self.size[1] / 2.0 + off];
        // An edge so near that the way to it is shorter than the side it takes off.
        let near = |k: usize, s: usize| self.edges[k][s] - half[k] <= half[1 - k];
        let mut out = Vec::new();
        // Which sides are left out: none, one, or one along X and one along Y.
        let left_out = [None, Some(0usize), Some(1)];
        for x in left_out
            .into_iter()
            .filter(|x| x.is_none_or(|s| near(0, s)))
        {
            for y in left_out
                .into_iter()
                .filter(|y| y.is_none_or(|s| near(1, s)))
            {
                // The ends of the contour along each axis.
                let ends = |k: usize, without: Option<usize>| -> [f64; 2] {
                    let side = |s: usize| {
                        let sign = if s == 0 { -1.0 } else { 1.0 };
                        match without == Some(s) {
                            true => sign * self.edges[k][s],
                            false => sign * half[k],
                        }
                    };
                    [side(0), side(1)]
                };
                let (ex, ey) = (ends(0, x), ends(1, y));
                let inside = |k: usize, e: [f64; 2]| {
                    -e[0] <= self.edges[k][0] + 1e-9 && e[1] <= self.edges[k][1] + 1e-9
                };
                if !(inside(0, ex) && inside(1, ey)) {
                    continue;
                }
                let mut lines = Vec::new();
                for (s, at) in ex.iter().enumerate() {
                    if x != Some(s) {
                        lines.push([[*at, ey[0]], [*at, ey[1]]]);
                    }
                }
                for (s, at) in ey.iter().enumerate() {
                    if y != Some(s) {
                        lines.push([[ex[0], *at], [ex[1], *at]]);
                    }
                }
                out.push(Contour(lines));
            }
        }
        out
    }

    /// How much of what a plate `h0` deep takes is used, its concrete `rbt` strong in tension;
    /// the contour runs `off` depths from the faces.
    pub fn used(&self, h0: f64, rbt: f64, off: f64) -> f64 {
        let of = |c: &Contour| {
            let by = |k: usize| {
                // The force stands aside of the middle of an open contour.
                let m = self.turns[k].abs() + self.force * c.middle(k).abs();
                m / (rbt * c.modulus(k) * h0)
            };
            self.force / (rbt * c.length() * h0) + by(0) + by(1)
        };
        let all = self.contours(off * h0);
        let most = all.iter().map(of).fold(0.0, f64::max);
        if all.is_empty() {
            f64::INFINITY
        } else {
            most
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(force: f64, turns: [f64; 2], edges: [[f64; 2]; 2]) -> Press {
        Press {
            id: "col-1".into(),
            at: [0.0; 2],
            size: [400.0, 400.0],
            from_below: false,
            inside: 0.0,
            force,
            turns,
            edges,
        }
    }

    const FAR: [[f64; 2]; 2] = [[5000.0; 2]; 2];

    /// A column 400 by 400 on a plate 340 deep of B25 far from its edges: the contour is
    /// 4 · 740 = 2960 mm, and 900 kN are 0.852 of `1.05 · 2960 · 340`.
    #[test]
    fn a_column_in_the_middle_by_hand() {
        let used = press(900e3, [0.0; 2], FAR).used(340.0, 1.05, 0.5);
        assert!(
            (used - 900e3 / (1.05 * 2960.0 * 340.0)).abs() < 1e-12,
            "{used}"
        );
        // A moment of 60 kN·m: a square of lines 740 long has I = 2·740³/12 + 2·740·370², and
        // W = I/370 = 4/3 · 740².
        let w = 4.0 / 3.0 * 740.0 * 740.0;
        let more = press(900e3, [60e6, 0.0], FAR).used(340.0, 1.05, 0.5);
        assert!((more - used - 60e6 / (1.05 * w * 340.0)).abs() < 1e-12);
    }

    /// Near an edge three sides are left, and the force stands aside of their middle: worse
    /// than in the middle of the plate, and in a corner worse still.
    #[test]
    fn near_an_edge_and_in_a_corner() {
        let of = |edges| press(400e3, [0.0; 2], edges).used(340.0, 1.05, 0.5);
        let edge = of([[300.0, 5000.0], [5000.0; 2]]);
        let corner = of([[300.0, 5000.0], [300.0, 5000.0]]);
        let middle = of(FAR);
        assert!(middle < edge && edge < corner, "{middle} {edge} {corner}");
        // Three lines: 740 across and two of 300 + 370 to the edge; their middle and modulus.
        let (a, b) = (740.0f64, 670.0f64);
        let u = a + 2.0 * b;
        let c = (a * 370.0 + 2.0 * b * (370.0 - b / 2.0)) / u;
        let i = a * (370.0 - c) * (370.0 - c)
            + 2.0 * (b * b * b / 12.0 + b * (370.0 - b / 2.0 - c) * (370.0 - b / 2.0 - c));
        let w = i / (370.0f64 - c).max(300.0 + c);
        let hand = 400e3 / (1.05 * 340.0) * (1.0 / u + c.abs() / w);
        assert!((edge - hand).abs() < 1e-12, "{edge} {hand}");
        // From an edge farther than half of the side the plate does not feel it.
        assert_eq!(of([[370.0 + 371.0, 5000.0], [5000.0; 2]]), middle);
        assert!(of([[370.0 + 369.0, 5000.0], [5000.0; 2]]) > middle);
    }
}
