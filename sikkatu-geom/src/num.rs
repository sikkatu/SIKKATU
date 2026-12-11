// SPDX-License-Identifier: AGPL-3.0-or-later
//! Exact integer helpers: rounding division and rounded lengths, all in `i128`.

/// `a / b` rounded to the nearest integer, halves away from zero. `b` must not be zero.
pub(crate) fn div_round(a: i128, b: i128) -> i128 {
    assert!(b != 0, "division by zero");
    let (a, b) = if b < 0 { (-a, -b) } else { (a, b) };
    let q = a.abs() / b;
    let r = a.abs() % b;
    let q = if 2 * r >= b { q + 1 } else { q };
    if a < 0 {
        -q
    } else {
        q
    }
}

/// `round(d * |c| / sqrt(len2))` for `d >= 0`, `len2 > 0`: one component of a vector of
/// length `d` along a direction whose component is `c` and squared length `len2`.
/// Exact: `round(v) = floor((floor(2v) + 1) / 2)` and `floor(2v) = isqrt(floor(4 d² c² / len2))`.
pub(crate) fn scaled_component(d: i128, c: i128, len2: i128) -> i128 {
    assert!(d >= 0 && len2 > 0, "bad arguments");
    let n = 4 * d * d * c * c;
    let m = (n / len2).isqrt();
    let k = (m + 1) / 2;
    if c < 0 {
        -k
    } else {
        k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_division() {
        assert_eq!(div_round(7, 2), 4);
        assert_eq!(div_round(-7, 2), -4);
        assert_eq!(div_round(5, 3), 2);
        assert_eq!(div_round(4, 3), 1);
        assert_eq!(div_round(-4, 3), -1);
        assert_eq!(div_round(7, -2), -4);
        assert_eq!(div_round(0, 5), 0);
    }

    #[test]
    fn scaled_components() {
        // A 3-4-5 direction scaled to 100: (60, 80).
        assert_eq!(scaled_component(100, 3, 25), 60);
        assert_eq!(scaled_component(100, -4, 25), -80);
        // 100 / sqrt(2) = 70.71...
        assert_eq!(scaled_component(100, 1, 2), 71);
        // Exactly half: 1 * 1 / sqrt(4) = 0.5 rounds up.
        assert_eq!(scaled_component(1, 1, 4), 1);
        assert_eq!(scaled_component(0, 7, 3), 0);
    }
}
