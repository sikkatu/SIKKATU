// SPDX-License-Identifier: AGPL-3.0-or-later
//! The middle of a bar as it is bent (PR 5.3): straight parts and round corners between them.
//!
//! A line of points says where the bar goes with sharp corners. A bent bar cuts them off: it is
//! shorter than its sides, by 0.43 of the radius at a right angle, and passes inside of them.

/// A place or a way, mm.
pub type P3 = [f64; 3];

pub fn plus(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn minus(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn times(a: P3, k: f64) -> P3 {
    a.map(|v| v * k)
}

pub fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn size(a: P3) -> f64 {
    dot(a, a).sqrt()
}

/// The way from `a` to `b`, one long.
pub fn way(a: P3, b: P3) -> P3 {
    let d = minus(b, a);
    let l = size(d);
    if l > 0.0 {
        times(d, 1.0 / l)
    } else {
        d
    }
}

/// How a line turns at a corner: the angle, and how far from the corner a bar with the radius
/// `r` begins to turn.
fn corner(before: P3, after: P3, r: f64) -> (f64, f64) {
    let c = dot(before, after).clamp(-1.0, 1.0);
    let angle = libm::acos(c);
    (angle, r * ((1.0 - c) / (1.0 + c).max(1e-12)).sqrt())
}

/// The radius of the middle of a bar `d` thick bent round a mandrel.
pub fn radius(d: f64, mandrel: f64) -> f64 {
    (mandrel + d) / 2.0
}

/// How long a bar is along its middle: what to cut.
pub fn length(line: &[P3], r: f64) -> f64 {
    let sides: f64 = line.windows(2).map(|w| size(minus(w[1], w[0]))).sum();
    let saved = line.windows(3).map(|w| {
        let (angle, from) = corner(way(w[0], w[1]), way(w[1], w[2]), r);
        2.0 * from - r * angle
    });
    sides - saved.sum::<f64>()
}

/// Whether its straight parts are long enough for its round corners.
pub fn bends(line: &[P3], r: f64) -> bool {
    let mut left: Vec<f64> = line.windows(2).map(|w| size(minus(w[1], w[0]))).collect();
    for (i, w) in line.windows(3).enumerate() {
        let (_, from) = corner(way(w[0], w[1]), way(w[1], w[2]), r);
        left[i] -= from;
        left[i + 1] -= from;
    }
    left.iter().all(|l| *l > -1e-6)
}

/// The same line with its corners rounded, in short straight parts.
pub fn rounded(line: &[P3], r: f64) -> Vec<P3> {
    /// An arc in so many parts is nowhere farther than a hundredth of its radius from them.
    const PARTS: u32 = 6;
    let Some((first, last)) = line.first().zip(line.last()) else {
        return Vec::new();
    };
    let mut out = vec![*first];
    for w in line.windows(3) {
        let (u, v) = (way(w[0], w[1]), way(w[1], w[2]));
        let (angle, from) = corner(u, v, r);
        if angle < 0.02 || r <= 0.0 {
            out.push(w[1]);
            continue;
        }
        let a = minus(w[1], times(u, from));
        let b = plus(w[1], times(v, from));
        // The middle of the arc lies on the line that halves the corner.
        let inward = way([0.0; 3], minus(v, u));
        let middle = plus(w[1], times(inward, (r * r + from * from).sqrt()));
        let (p, q) = (minus(a, middle), minus(b, middle));
        let whole = libm::sin(angle);
        for i in 0..=PARTS {
            let t = f64::from(i) / f64::from(PARTS);
            let at = |part: f64, of: P3| times(of, libm::sin(part * angle) / whole);
            out.push(plus(middle, plus(at(1.0 - t, p), at(t, q))));
        }
    }
    out.push(*last);
    out
}

/// The line longer by `more` than it is: `start` of that at its start, the rest at its end.
pub fn longer(line: &[P3], more: f64, start: f64) -> Vec<P3> {
    let mut out = line.to_vec();
    let n = out.len();
    if n < 2 {
        return out;
    }
    let (first, last) = (way(line[1], line[0]), way(line[n - 2], line[n - 1]));
    out[0] = plus(out[0], times(first, more * start));
    out[n - 1] = plus(out[n - 1], times(last, more * (1.0 - start)));
    out
}

/// How near two straight parts come to each other.
pub fn apart(a: [P3; 2], b: [P3; 2]) -> f64 {
    let (u, v, w) = (minus(a[1], a[0]), minus(b[1], b[0]), minus(a[0], b[0]));
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let (uw, vw) = (dot(u, w), dot(v, w));
    let whole = uu * vv - uv * uv;
    // Along `a` the place nearest to the place `t` of `b`.
    let nearest = |t: f64| match uu > 0.0 {
        true => ((uv * t - uw) / uu).clamp(0.0, 1.0),
        false => 0.0,
    };
    // The nearest places of the two lines, then within their ends.
    let mut s = match whole > 1e-9 * uu * vv {
        true => ((uv * vw - vv * uw) / whole).clamp(0.0, 1.0),
        false => 0.0,
    };
    let mut t = if vv > 0.0 { (uv * s + vw) / vv } else { 0.0 };
    if vv <= 0.0 || !(0.0..=1.0).contains(&t) {
        t = t.clamp(0.0, 1.0);
        s = nearest(t);
    }
    size(plus(w, minus(times(u, s), times(v, t))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A right bend of a bar 20 thick round 160: 4000 and 400 over the outer faces are 4390 and
    /// 390 along the middle less a corner of 0.43 of the radius of 90.
    #[test]
    fn a_right_bend_is_shorter_than_its_sides() {
        let line = [[0.0, 0.0, 0.0], [3990.0, 0.0, 0.0], [3990.0, 390.0, 0.0]];
        let l = length(&line, radius(20.0, 160.0));
        assert!((l - 4341.4).abs() < 0.1, "{l}");
        assert!(bends(&line, 90.0) && !bends(&line, 400.0));
        assert_eq!(length(&line, 0.0), 4380.0);
        // The parts of the rounded line are as long, and none of them goes over the corner.
        let round = rounded(&line, 90.0);
        let sum: f64 = round.windows(2).map(|w| size(minus(w[1], w[0]))).sum();
        assert!((sum - l).abs() < 0.5, "{sum}");
        let near = round.iter().map(|p| size(minus(*p, line[1])));
        let near = near.fold(f64::INFINITY, f64::min);
        assert!((near - 90.0 * (2f64.sqrt() - 1.0)).abs() < 0.1, "{near}");
    }

    #[test]
    fn a_line_grows_at_its_ends() {
        let line = [[0.0; 3], [100.0, 0.0, 0.0], [100.0, 0.0, -50.0]];
        let more = longer(&line, 40.0, 0.25);
        assert_eq!(more[0], [-10.0, 0.0, 0.0]);
        assert_eq!(more[2], [100.0, 0.0, -80.0]);
        assert_eq!(length(&more, 10.0), length(&line, 10.0) + 40.0);
    }

    #[test]
    fn how_near_two_parts_come() {
        let x = [[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]];
        let over = [[50.0, -50.0, 12.0], [50.0, 50.0, 12.0]];
        assert_eq!(apart(x, over), 12.0);
        let beside = [[150.0, 30.0, 0.0], [250.0, 30.0, 0.0]];
        assert!((apart(x, beside) - (2500f64 + 900.0).sqrt()).abs() < 1e-9);
        let along = [[20.0, 0.0, 13.0], [300.0, 0.0, 13.0]];
        assert_eq!(apart(x, along), 13.0);
        assert_eq!(apart(x, [[60.0, 0.0, 5.0]; 2]), 5.0);
    }
}
