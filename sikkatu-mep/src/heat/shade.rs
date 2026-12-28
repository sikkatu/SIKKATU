// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the house itself keeps the sun from: the eaves, the floors of balconies and terraces,
//! the walls of a wing, the reveals of a window.
//!
//! Everything that can stand in the way is a flat piece with corners. Its shadow on a face is
//! those corners moved along the sun onto the face. The face is cut into upright strips, and in
//! the middle of each the shaded stretches are found as they are, so that a level edge of the
//! eaves is exact and a slanting one nearly so.

/// A flat piece in space, its corners in order, metres: east or the X of the plan, north or Y, up.
pub type Piece = Vec<[f64; 3]>;

/// A face the sun may fall on.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// A corner of it, and three directions square to each other: along it, up it, out of it.
    at: [f64; 3],
    along: [f64; 3],
    up: [f64; 3],
    pub out: [f64; 3],
    /// Its corners by the first two.
    ring: Vec<[f64; 2]>,
    /// How far behind the face of the wall it stands, m.
    depth: f64,
}

/// Into how many strips a face is cut.
const STRIPS: usize = 24;

/// Nearer than this before a face, m, nothing shades it: it is the wall itself.
const NEAR: f64 = 0.02;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let size = dot(a, a).sqrt();
    (size > 1e-9).then(|| a.map(|v| v / size))
}

/// Twice the area of a flat piece, along its normal.
fn swept(p: &[[f64; 3]]) -> [f64; 3] {
    let mut n = [0.0; 3];
    for i in 1..p.len().saturating_sub(1) {
        let c = cross(minus(p[i], p[0]), minus(p[i + 1], p[0]));
        for (sum, v) in n.iter_mut().zip(c) {
            *sum += v;
        }
    }
    n
}

impl Face {
    /// An upright rectangle on the ground line `a`-`b` between two heights, with its front to the
    /// side `out` of that line, `depth` behind the face of the wall.
    pub fn upright(
        a: [f64; 2],
        b: [f64; 2],
        z: [f64; 2],
        out: [f64; 2],
        depth: f64,
    ) -> Option<Face> {
        let line = unit([b[0] - a[0], b[1] - a[1], 0.0])?;
        // The normal is square to the line, on the side that was asked for.
        let n = [line[1], -line[0], 0.0];
        let side = match n[0] * out[0] + n[1] * out[1] < 0.0 {
            true => [-n[0], -n[1], 0.0],
            false => n,
        };
        let long = ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
        let high = z[1] - z[0];
        (high > 0.0).then(|| Face {
            at: [a[0], a[1], z[0]],
            along: line,
            up: [0.0, 0.0, 1.0],
            out: side,
            ring: vec![[0.0, 0.0], [long, 0.0], [long, high], [0.0, high]],
            depth,
        })
    }

    /// A flat piece that looks up, a slope of a roof or a terrace.
    pub fn sky(p: &[[f64; 3]]) -> Option<Face> {
        let n = unit(swept(p))?;
        let out = if n[2] < 0.0 { n.map(|v| -v) } else { n };
        // Along it on the level; of a level one along X.
        let along = unit([-out[1], out[0], 0.0]).unwrap_or([1.0, 0.0, 0.0]);
        let up = cross(out, along);
        let at = *p.first()?;
        let ring = p.iter().map(|q| {
            let d = minus(*q, at);
            [dot(d, along), dot(d, up)]
        });
        Some(Face {
            at,
            along,
            up,
            out,
            ring: ring.collect(),
            depth: 0.0,
        })
    }

    /// Its corners in space.
    pub fn corners(&self) -> Piece {
        let of =
            |q: &[f64; 2]| [0, 1, 2].map(|i| self.at[i] + self.along[i] * q[0] + self.up[i] * q[1]);
        self.ring.iter().map(of).collect()
    }

    /// How far behind the face of the wall it stands, m.
    pub fn depth(&self) -> f64 {
        self.depth
    }

    /// Its area, m².
    pub fn area(&self) -> f64 {
        let k = self.ring.len();
        let twice: f64 = (0..k)
            .map(|i| {
                let (a, b) = (self.ring[i], self.ring[(i + 1) % k]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        twice.abs() / 2.0
    }

    /// Where a point is by the three directions of the face.
    fn seen(&self, p: [f64; 3]) -> [f64; 3] {
        let d = minus(p, self.at);
        [dot(d, self.along), dot(d, self.up), dot(d, self.out)]
    }

    /// The share of it that the sun in the direction `to` falls on past `ways`.
    pub fn lit(&self, to: [f64; 3], ways: &[Seen]) -> f64 {
        let d = [dot(to, self.along), dot(to, self.up), dot(to, self.out)];
        if d[2] <= 1e-6 {
            return 0.0;
        }
        let shift = [d[0] / d[2], d[1] / d[2]];
        let (mut from, mut end) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in &self.ring {
            (from, end) = (from.min(p[0]), end.max(p[0]));
            (low, high) = (low.min(p[1]), high.max(p[1]));
        }
        // Through the hole in the wall: its edges move over the glass.
        let moved = [shift[0] * self.depth, shift[1] * self.depth];
        let (whole, whole_up) = ([from, end], [low, high]);
        let mut gate = [f64::NEG_INFINITY, f64::INFINITY];
        if self.depth > 0.0 {
            (from, end) = (from.max(whole[0] - moved[0]), end.min(whole[1] - moved[0]));
            gate = [whole_up[0] - moved[1], whole_up[1] - moved[1]];
        }
        if end <= from {
            return 0.0;
        }
        let shadows: Vec<Vec<[f64; 2]>> = ways
            .iter()
            .map(|w| {
                let onto = |p: &[f64; 3]| [p[0] - p[2] * shift[0], p[1] - p[2] * shift[1]];
                w.0.iter().map(onto).collect()
            })
            .filter(|s: &Vec<[f64; 2]>| {
                let within = |k: usize, lo: f64, hi: f64| {
                    s.iter().any(|p| p[k] > lo) && s.iter().any(|p| p[k] < hi)
                };
                within(0, from, end) && within(1, low, high)
            })
            .collect();
        let step = (end - from) / STRIPS as f64;
        let mut lit = 0.0;
        for i in 0..STRIPS {
            let x = from + (i as f64 + 0.5) * step;
            let mut dark: Vec<[f64; 2]> = shadows.iter().flat_map(|s| crossed(s, x)).collect();
            dark.sort_by(|a, b| a[0].total_cmp(&b[0]));
            for [a, b] in crossed(&self.ring, x) {
                let (a, b) = (a.max(gate[0]), b.min(gate[1]));
                let mut at = a;
                for [lo, hi] in &dark {
                    if *lo >= b {
                        break;
                    }
                    lit += (lo.min(b) - at).max(0.0) * step;
                    at = at.max(*hi);
                }
                lit += (b - at).max(0.0) * step;
            }
        }
        (lit / self.area()).clamp(0.0, 1.0)
    }

    /// What of `pieces` stands before the face, seen from it; the rest never shades it.
    pub fn ways(&self, pieces: &[Piece]) -> Vec<Seen> {
        let from = self.depth + NEAR;
        let one = |p: &Piece| {
            let seen: Vec<[f64; 3]> = p.iter().map(|q| self.seen(*q)).collect();
            let k = seen.len();
            let mut out = Vec::with_capacity(k + 2);
            for i in 0..k {
                let (a, b) = (seen[i], seen[(i + 1) % k]);
                if a[2] >= from {
                    out.push(a);
                }
                if (a[2] >= from) != (b[2] >= from) {
                    let t = (from - a[2]) / (b[2] - a[2]);
                    out.push([0, 1, 2].map(|j| a[j] + (b[j] - a[j]) * t));
                }
            }
            (out.len() > 2).then_some(Seen(out))
        };
        pieces.iter().filter_map(one).collect()
    }

    /// How much of the light of the sky, and of its horizon, gets past `ways`: 144 points of the
    /// sky and 24 of the horizon, as EnergyPlus asks.
    pub fn sees(&self, ways: &[Seen]) -> [f64; 2] {
        const ROUND: usize = 24;
        const RINGS: usize = 6;
        let turn = core::f64::consts::PI / 12.0;
        let of = |heights: &[f64]| {
            let (mut whole, mut past) = (0.0, 0.0);
            for h in heights {
                for i in 0..ROUND {
                    let a = i as f64 * turn;
                    let level = libm::cos(*h);
                    let to = [level * libm::sin(a), level * libm::cos(a), libm::sin(*h)];
                    let gives = dot(to, self.out).max(0.0) * level;
                    if gives > 1e-9 {
                        whole += gives;
                        past += gives * self.lit(to, ways);
                    }
                }
            }
            if whole > 0.0 {
                past / whole
            } else {
                1.0
            }
        };
        let rings: Vec<f64> = (0..RINGS)
            .map(|j| (j as f64 + 0.5) * core::f64::consts::FRAC_PI_2 / RINGS as f64)
            .collect();
        [of(&rings), of(&[0.0])]
    }
}

/// A piece in the way as a face sees it: along, up and out from its corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen(Vec<[f64; 3]>);

/// The stretches of the upright line at `x` that lie within a ring.
fn crossed(ring: &[[f64; 2]], x: f64) -> Vec<[f64; 2]> {
    let k = ring.len();
    let mut at: Vec<f64> = (0..k)
        .filter_map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % k]);
            ((a[0] > x) != (b[0] > x)).then(|| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]))
        })
        .collect();
    at.sort_by(f64::total_cmp);
    at.as_chunks::<2>().0.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEG: f64 = core::f64::consts::PI / 180.0;

    /// From the south, `aside` degrees to the east and so high.
    fn from(aside: f64, height: f64) -> [f64; 3] {
        let (a, h) = (aside * DEG, height * DEG);
        [
            libm::sin(a) * libm::cos(h),
            -libm::cos(a) * libm::cos(h),
            libm::sin(h),
        ]
    }

    /// A window 2 m wide and 1.5 m high in a wall that looks south.
    fn window(depth: f64) -> Face {
        Face::upright([0.0, depth], [2.0, depth], [1.0, 2.5], [0.0, -1.0], depth).unwrap()
    }

    fn eaves(out: f64, z: f64) -> Piece {
        vec![
            [-10.0, -out, z],
            [10.0, -out, z],
            [10.0, 5.0, z],
            [-10.0, 5.0, z],
        ]
    }

    #[test]
    fn eaves_shade_as_much_as_they_do() {
        let w = window(0.0);
        assert!((w.area() - 3.0).abs() < 1e-12);
        let roof = [eaves(1.0, 2.8)];
        let ways = w.ways(&roof);
        // At 45 degrees the shadow comes 1 m down from 2.8: 0.7 m of the window is dark.
        let lit = w.lit(from(0.0, 45.0), &ways);
        assert!((lit - 0.8 / 1.5).abs() < 1e-9, "{lit}");
        // A low sun gets under them, one overhead does not get in.
        assert_eq!(w.lit(from(0.0, 10.0), &ways), 1.0);
        assert_eq!(w.lit(from(0.0, 75.0), &ways), 0.0);
        // From behind and from under the ground nothing comes.
        assert_eq!(w.lit(from(180.0, 30.0), &ways), 0.0);
        // Half of the sky is hidden, about, and nothing of the horizon.
        let [dome, horizon] = w.sees(&ways);
        assert!(horizon == 1.0 && (0.5..0.85).contains(&dome), "{dome}");
        assert_eq!(w.sees(&[]), [1.0, 1.0]);
    }

    #[test]
    fn a_reveal_shades_a_slanting_sun() {
        let w = window(0.2);
        // Square on nothing is lost.
        assert!((w.lit(from(0.0, 0.0), &[]) - 1.0).abs() < 1e-12);
        // At 45 degrees aside 0.2 m of the 2 m is dark, at 45 up 0.2 of the 1.5.
        assert!((w.lit(from(45.0, 0.0), &[]) - 0.9).abs() < 1e-9);
        assert!((w.lit(from(0.0, 45.0), &[]) - 1.3 / 1.5).abs() < 1e-9);
        // Along the wall nothing gets in.
        assert_eq!(w.lit(from(85.0, 0.0), &[]), 0.0);
    }

    #[test]
    fn a_wing_shades_by_its_side() {
        let w = window(0.0);
        // A wall 3 m high goes out by 6 m, a metre beside the window.
        let wing = vec![
            [3.0, 0.0, 0.0],
            [3.0, -6.0, 0.0],
            [3.0, -6.0, 3.0],
            [3.0, 0.0, 3.0],
        ];
        let ways = w.ways(&[wing]);
        assert_eq!(w.lit(from(-45.0, 20.0), &ways), 1.0);
        // From the other side at 45 degrees: all of it lies behind the wing.
        assert_eq!(w.lit(from(45.0, 5.0), &ways), 0.0);
        // Two shadows that lie over each other are one.
        let twice = [eaves(1.0, 2.8), eaves(0.6, 2.8)];
        let one = w.lit(from(0.0, 45.0), &w.ways(&twice[..1]));
        assert!((w.lit(from(0.0, 45.0), &w.ways(&twice)) - one).abs() < 1e-12);
    }

    #[test]
    fn a_slope_of_a_roof_looks_up() {
        let slope = Face::sky(&[
            [0.0, 0.0, 3.0],
            [8.0, 0.0, 3.0],
            [8.0, 4.0, 5.0],
            [0.0, 4.0, 5.0],
        ]);
        let slope = slope.unwrap();
        assert!((slope.area() - 8.0 * 20f64.sqrt()).abs() < 1e-9);
        assert!(slope.out[2] > 0.0 && slope.out[1] < 0.0);
        assert!((slope.lit(from(0.0, 60.0), &[]) - 1.0).abs() < 1e-9);
        // A taller wall north of it shades nothing at noon; one south of it does.
        let wall = |y: f64| {
            vec![
                [-5.0, y, 0.0],
                [15.0, y, 0.0],
                [15.0, y, 9.0],
                [-5.0, y, 9.0],
            ]
        };
        assert!(slope.lit(from(0.0, 60.0), &slope.ways(&[wall(4.5)])) > 1.0 - 1e-9);
        assert!(slope.lit(from(0.0, 60.0), &slope.ways(&[wall(-1.0)])) < 0.9);
        // Whichever way its corners go round.
        let back = Face::sky(&[
            [0.0, 4.0, 5.0],
            [8.0, 4.0, 5.0],
            [8.0, 0.0, 3.0],
            [0.0, 0.0, 3.0],
        ]);
        assert!((back.unwrap().out[2] - slope.out[2]).abs() < 1e-12);
    }
}
