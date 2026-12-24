// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a section is made of: the contour of its concrete and the bars in it, in
//! millimetres from a point the forces are given about.
//!
//! The concrete is a polygon of any form, and what its stresses add up to is worked out
//! from its corners, exactly: no layers and no mesh. A line cuts off the part where the
//! strain is over a value, and [`Moments`] of that part follow from its corners by the
//! theorem of Green. A contour that turns inwards (a tee, an L) needs nothing more: the
//! edges a cut leaves twice along its line take each other away.

/// A bar: its centre and the area of its steel, mm².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub x: f64,
    pub y: f64,
    pub area: f64,
}

/// The concrete of a section and its bars.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Counter-clockwise.
    contour: Vec<[f64; 2]>,
    bars: Vec<Bar>,
}

/// The area of a part of a section and its moments: the sums of `y`, `x`, `y²`, `xy` and
/// `x²` over it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moments {
    pub a: f64,
    pub y: f64,
    pub x: f64,
    pub yy: f64,
    pub xy: f64,
    pub xx: f64,
}

impl Moments {
    /// Adds the triangle of the origin and the edge from `p` to `q`.
    fn edge(&mut self, p: [f64; 2], q: [f64; 2]) {
        let c = p[0] * q[1] - q[0] * p[1];
        self.a += c / 2.0;
        self.y += c * (p[1] + q[1]) / 6.0;
        self.x += c * (p[0] + q[0]) / 6.0;
        self.yy += c * (p[1] * p[1] + p[1] * q[1] + q[1] * q[1]) / 12.0;
        self.xx += c * (p[0] * p[0] + p[0] * q[0] + q[0] * q[0]) / 12.0;
        self.xy += c * (p[0] * q[1] + 2.0 * (p[0] * p[1] + q[0] * q[1]) + q[0] * p[1]) / 24.0;
    }

    /// Of the whole contour.
    pub fn of(contour: &[[f64; 2]]) -> Moments {
        Moments::where_over(contour, |_| 1.0)
    }

    /// Of the part of the contour where `f`, a plane over the section, is above zero.
    pub fn where_over(contour: &[[f64; 2]], f: impl Fn([f64; 2]) -> f64) -> Moments {
        let mut m = Moments::default();
        let Some(&last) = contour.last() else {
            return m;
        };
        let (mut p, mut fp) = (last, f(last));
        // The first corner of the part, to close it, and the one before.
        let mut first: Option<[f64; 2]> = None;
        let mut before = [0.0; 2];
        let mut corner = |q: [f64; 2]| {
            match first {
                Some(_) => m.edge(before, q),
                None => first = Some(q),
            }
            before = q;
        };
        for &q in contour {
            let fq = f(q);
            if (fp > 0.0) != (fq > 0.0) {
                let t = fp / (fp - fq);
                corner([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
            }
            if fq > 0.0 {
                corner(q);
            }
            (p, fp) = (q, fq);
        }
        if let Some(q) = first {
            m.edge(before, q);
        }
        m
    }
}

impl Shape {
    /// A section of the contour and the bars given. None for a contour without an area, a
    /// bar without one, or a number that is not finite.
    pub fn new(mut contour: Vec<[f64; 2]>, bars: Vec<Bar>) -> Option<Shape> {
        let finite = contour.iter().flatten().all(|v| v.is_finite())
            && bars
                .iter()
                .all(|b| b.x.is_finite() && b.y.is_finite() && b.area.is_finite() && b.area > 0.0);
        if !finite || contour.len() < 3 {
            return None;
        }
        let a = Moments::of(&contour).a;
        if a < 0.0 {
            contour.reverse();
        }
        (a != 0.0).then_some(Shape { contour, bars })
    }

    /// A rectangle `b` wide and `h` high about its middle.
    pub fn rect(b: f64, h: f64, bars: Vec<Bar>) -> Option<Shape> {
        let (x, y) = (b / 2.0, h / 2.0);
        Shape::new(vec![[-x, -y], [x, -y], [x, y], [-x, y]], bars)
    }

    /// A tee about the middle of its height: a web `b` wide, a flange `bf` wide and `hf`
    /// thick on top, `h` high with it.
    pub fn tee(b: f64, h: f64, bf: f64, hf: f64, bars: Vec<Bar>) -> Option<Shape> {
        let (x, y, f) = (b / 2.0, h / 2.0, bf / 2.0);
        let low = y - hf;
        let contour = vec![
            [-x, -y],
            [x, -y],
            [x, low],
            [f, low],
            [f, y],
            [-f, y],
            [-f, low],
            [-x, low],
        ];
        (bf >= b && hf > 0.0 && hf < h)
            .then(|| Shape::new(contour, bars))
            .flatten()
    }

    pub fn contour(&self) -> &[[f64; 2]] {
        &self.contour
    }

    pub fn bars(&self) -> &[Bar] {
        &self.bars
    }

    /// The area of the concrete, mm²; what the bars take of it is not taken away, as the
    /// formulas of the codes do not either.
    pub fn area(&self) -> f64 {
        Moments::of(&self.contour).a
    }

    /// The area of all the bars, mm².
    pub fn steel(&self) -> f64 {
        self.bars.iter().map(|b| b.area).sum()
    }

    /// The same with bars of `k` times the area.
    pub fn with_steel(&self, k: f64) -> Shape {
        let mut s = self.clone();
        for b in &mut s.bars {
            b.area *= k;
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()))
    }

    /// The moments of a rectangle away from the origin by the formulas of a school book.
    #[test]
    fn the_moments_of_a_rectangle() {
        let (b, h, x, y) = (300.0, 500.0, 40.0, -70.0);
        let c = [
            [x - b / 2.0, y - h / 2.0],
            [x + b / 2.0, y - h / 2.0],
            [x + b / 2.0, y + h / 2.0],
            [x - b / 2.0, y + h / 2.0],
        ];
        let m = Moments::of(&c);
        assert!(close(m.a, b * h));
        assert!(close(m.x, b * h * x) && close(m.y, b * h * y));
        assert!(close(m.xx, b * h * (b * b / 12.0 + x * x)));
        assert!(close(m.yy, b * h * (h * h / 12.0 + y * y)));
        assert!(close(m.xy, b * h * x * y));
    }

    /// A line cuts an L into a part and the rest: together they are the whole, though the
    /// part above it is two pieces.
    #[test]
    fn a_part_and_the_rest_are_the_whole() {
        let s = Shape::new(
            vec![
                [-300.0, 300.0],
                [-300.0, -300.0],
                [-100.0, -300.0],
                [-100.0, 100.0],
                [100.0, 100.0],
                [100.0, -300.0],
                [300.0, -300.0],
                [300.0, 300.0],
            ],
            Vec::new(),
        )
        .unwrap();
        let f = |p: [f64; 2]| -0.3 * p[0] - p[1] - 50.0;
        let (over, under) = (
            Moments::where_over(s.contour(), f),
            Moments::where_over(s.contour(), |p| -f(p)),
        );
        let all = Moments::of(s.contour());
        assert!(over.a > 0.0 && under.a > 0.0);
        for (p, q, r) in [
            (over.a, under.a, all.a),
            (over.x, under.x, all.x),
            (over.y, under.y, all.y),
            (over.xx, under.xx, all.xx),
            (over.xy, under.xy, all.xy),
            (over.yy, under.yy, all.yy),
        ] {
            assert!((p + q - r).abs() <= 1e-12 * 1e13, "{p} + {q} is not {r}");
        }
        // The legs below the line: two pieces, each a trapezium 200 mm wide.
        let leg = |x: f64| -50.0 - 0.3 * x + 300.0;
        assert!(close(over.a, 200.0 * (leg(-200.0) + leg(200.0))));
    }

    /// A contour is taken either way round; one without an area is refused.
    #[test]
    fn what_is_no_section() {
        let a = Shape::rect(300.0, 500.0, Vec::new()).unwrap();
        let mut back = a.contour().to_vec();
        back.reverse();
        let b = Shape::new(back, Vec::new()).unwrap();
        assert!(close(a.area(), b.area()) && b.area() > 0.0);
        assert!(Shape::rect(0.0, 500.0, Vec::new()).is_none());
        assert!(Shape::rect(f64::NAN, 500.0, Vec::new()).is_none());
        assert!(Shape::tee(300.0, 500.0, 200.0, 100.0, Vec::new()).is_none());
        let none = Bar {
            x: 0.0,
            y: 0.0,
            area: 0.0,
        };
        assert!(Shape::rect(300.0, 500.0, vec![none]).is_none());
    }
}
