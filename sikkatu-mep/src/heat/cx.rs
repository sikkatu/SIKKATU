// SPDX-License-Identifier: AGPL-3.0-or-later
//! Complex numbers, as much of them as a day that comes again and again needs: a temperature
//! that swings is one, its size and how late it comes.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cx {
    pub re: f64,
    pub im: f64,
}

impl Cx {
    pub const ZERO: Cx = Cx { re: 0.0, im: 0.0 };
    pub const ONE: Cx = Cx { re: 1.0, im: 0.0 };

    pub const fn real(re: f64) -> Cx {
        Cx { re, im: 0.0 }
    }

    pub fn times(self, k: f64) -> Cx {
        Cx {
            re: self.re * k,
            im: self.im * k,
        }
    }

    /// The square of its size.
    pub fn size2(self) -> f64 {
        self.re * self.re + self.im * self.im
    }

    /// e to this power.
    fn exp(self) -> Cx {
        let size = libm::exp(self.re);
        Cx {
            re: size * libm::cos(self.im),
            im: size * libm::sin(self.im),
        }
    }

    /// The hyperbolic cosine and sine of it.
    pub fn cosh_sinh(self) -> (Cx, Cx) {
        let (up, down) = (self.exp(), (-self).exp());
        ((up + down).times(0.5), (up - down).times(0.5))
    }
}

impl Add for Cx {
    type Output = Cx;
    fn add(self, o: Cx) -> Cx {
        Cx {
            re: self.re + o.re,
            im: self.im + o.im,
        }
    }
}

impl Sub for Cx {
    type Output = Cx;
    fn sub(self, o: Cx) -> Cx {
        Cx {
            re: self.re - o.re,
            im: self.im - o.im,
        }
    }
}

impl Mul for Cx {
    type Output = Cx;
    fn mul(self, o: Cx) -> Cx {
        Cx {
            re: self.re * o.re - self.im * o.im,
            im: self.re * o.im + self.im * o.re,
        }
    }
}

impl Div for Cx {
    type Output = Cx;
    fn div(self, o: Cx) -> Cx {
        let n = o.size2();
        Cx {
            re: (self.re * o.re + self.im * o.im) / n,
            im: (self.im * o.re - self.re * o.im) / n,
        }
    }
}

impl Neg for Cx {
    type Output = Cx;
    fn neg(self) -> Cx {
        Cx {
            re: -self.re,
            im: -self.im,
        }
    }
}

impl AddAssign for Cx {
    fn add_assign(&mut self, o: Cx) {
        *self = *self + o;
    }
}

impl SubAssign for Cx {
    fn sub_assign(&mut self, o: Cx) {
        *self = *self - o;
    }
}

/// Solves `a x = b` for several right sides at once, all in place: `a` is square, row by row,
/// and every row of `b` has one number for each right side. False when `a` has no answer.
pub fn solve(a: &mut [Vec<Cx>], b: &mut [Vec<Cx>]) -> bool {
    let n = a.len();
    for i in 0..n {
        let largest = (i..n).max_by(|p, q| a[*p][i].size2().total_cmp(&a[*q][i].size2()));
        let Some(p) = largest.filter(|p| a[*p][i].size2() > 0.0) else {
            return false;
        };
        a.swap(i, p);
        b.swap(i, p);
        let (above, below) = a.split_at_mut(i + 1);
        let (b_above, b_below) = b.split_at_mut(i + 1);
        let (row, right) = (&above[i], &b_above[i]);
        for (r, br) in below.iter_mut().zip(b_below) {
            if r[i] == Cx::ZERO {
                continue;
            }
            let k = r[i] / row[i];
            for (x, y) in r[i..].iter_mut().zip(&row[i..]) {
                *x -= k * *y;
            }
            for (x, y) in br.iter_mut().zip(right) {
                *x -= k * *y;
            }
        }
    }
    for i in (0..n).rev() {
        let (b_above, b_below) = b.split_at_mut(i + 1);
        let right = &mut b_above[i];
        for (k, solved) in a[i][i + 1..].iter().zip(b_below.iter()) {
            for (x, y) in right.iter_mut().zip(solved) {
                *x -= *k * *y;
            }
        }
        for x in right.iter_mut() {
            *x = *x / a[i][i];
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Cx, b: Cx) -> bool {
        (a - b).size2() < 1e-24
    }

    #[test]
    fn complex_numbers_reckon() {
        let (a, b) = (Cx { re: 3.0, im: 4.0 }, Cx { re: 1.0, im: -2.0 });
        assert_eq!(a.size2(), 25.0);
        assert_eq!(a * b, Cx { re: 11.0, im: -2.0 });
        assert!(near(a / b * b, a));
        // cosh² - sinh² is one everywhere.
        let (c, s) = Cx { re: 0.7, im: 1.3 }.cosh_sinh();
        assert!(near(c * c - s * s, Cx::ONE));
    }

    #[test]
    fn equations_have_their_answers() {
        let of = |re: f64, im: f64| Cx { re, im };
        // The first row begins with nothing, so the rows change places.
        let a = [
            vec![of(0.0, 0.0), of(2.0, 1.0), of(1.0, 0.0)],
            vec![of(1.0, -1.0), of(3.0, 0.0), of(0.0, 2.0)],
            vec![of(4.0, 0.0), of(0.0, 1.0), of(5.0, 0.0)],
        ];
        let x = [
            vec![of(1.0, 2.0), of(0.5, 0.0)],
            vec![of(-1.0, 0.0), of(0.0, 3.0)],
            vec![of(0.0, 1.0), of(2.0, -2.0)],
        ];
        let mut b: Vec<Vec<Cx>> = a
            .iter()
            .map(|row| {
                let one = |k: usize| {
                    let terms = row.iter().zip(&x).map(|(c, v)| *c * v[k]);
                    terms.fold(Cx::ZERO, |s, t| s + t)
                };
                vec![one(0), one(1)]
            })
            .collect();
        assert!(solve(&mut a.clone(), &mut b));
        for (got, want) in b.iter().flatten().zip(x.iter().flatten()) {
            assert!(near(*got, *want), "{got:?} {want:?}");
        }
        let mut same = [vec![Cx::ONE, Cx::ONE], vec![Cx::ONE, Cx::ONE]];
        assert!(!solve(&mut same, &mut [vec![Cx::ONE], vec![Cx::ZERO]]));
    }
}
