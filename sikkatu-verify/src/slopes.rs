// SPDX-License-Identifier: AGPL-3.0-or-later
//! The slopes of a pitched roof, worked out by another way than they were made (PR 5.7). The
//! generator cuts the plan of a house into the parts that lie nearest to each of its walls and
//! lifts every part along its wall; here any point of a roof is asked how deep in its outline it
//! is, that is how wide a square round it still has nothing outside, and the height over it
//! follows from the eaves and the angle the roof says. The planes are taken as they are in the
//! model, and nothing of `sikkatu_model::roof` and `sikkatu_plan` is used.
//!
//! Found are slopes that lie one over another, a hole between them, a step where two of them
//! meet, a slope with another angle than the roof says, a point that is too high or too low, and
//! a place no water runs off from.

use sikkatu_geom::{without, Poly, Pt};
use sikkatu_model::{Deg, Roof, RoofKind, RoofPlane};

/// The corners of the slopes are whole millimetres: what is within so much of its height is right.
const STEP_MM: f64 = 10.0;

/// Less than so much of an area is a seam, not an overlap or a hole.
const SEAM_MM2: i128 = 10_000;

/// Two corners nearer to each other from above are one.
const NEAR_MM: f64 = 3.0;

/// The bottom of a valley falls at least so much by the metre, or water stands in it.
const FALL: f64 = 0.01;

/// What is wrong with the slopes of a roof; points from above and heights, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wrong {
    /// So much of the roof has two slopes one over the other.
    Twice { mm2: i128 },
    /// So much of it has none, with slopes round it.
    Hole { mm2: i128 },
    /// Two slopes meet there at two heights.
    Step { at: [i64; 2], z: [i64; 2] },
    /// The slope of this number, the first is 1, has another angle than the roof.
    Angle { n: usize, have: f64, want: f64 },
    /// The roof is so high there and has to be so high.
    High { at: [i64; 2], z: i64, want: i64 },
    /// No water runs off from there.
    Water { at: [i64; 2] },
}

type P2 = [f64; 2];
type P3 = [f64; 3];

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn length(a: P2) -> f64 {
    dot(a, a).sqrt()
}

fn flat(q: P3) -> P2 {
    [q[0], q[1]]
}

fn near(a: P2, b: P2) -> bool {
    length(sub(a, b)) <= NEAR_MM
}

fn whole(q: P2) -> [i64; 2] {
    q.map(|v| v.round() as i64)
}

/// A slope: its outline, counterclockwise from above, and how far it rises along x and along y.
struct Face {
    outline: Poly,
    ring: Vec<P3>,
    rise: P2,
}

impl Face {
    /// Through the three corners that make the largest triangle.
    fn of(plane: &RoofPlane) -> Option<Face> {
        let all = plane.points.iter();
        let mut ring: Vec<P3> = all
            .map(|q| [q.0 .0, q.1 .0, q.2 .0].map(|v| v as f64))
            .collect();
        let points = plane.points.iter().map(|q| Pt::new(q.0 .0, q.1 .0));
        let mut outline = Poly::new(points.collect());
        if !outline.is_ccw() {
            ring.reverse();
            outline = Poly::new(outline.points().iter().rev().copied().collect());
        }
        let (mut most, mut rise) = (1.0, None);
        for (i, a) in ring.iter().enumerate() {
            for (j, b) in ring.iter().enumerate().skip(i + 1) {
                for c in &ring[j + 1..] {
                    let (u, v) = (sub(flat(*b), flat(*a)), sub(flat(*c), flat(*a)));
                    let (up, vp) = (b[2] - a[2], c[2] - a[2]);
                    let twice = cross(u, v);
                    if twice.abs() > most {
                        most = twice.abs();
                        let along_x = (up * v[1] - vp * u[1]) / twice;
                        rise = Some([along_x, (vp * u[0] - up * v[0]) / twice]);
                    }
                }
            }
        }
        rise.map(|rise| Face {
            outline,
            ring,
            rise,
        })
    }

    fn z(&self, q: P2) -> f64 {
        let o = self.ring[0];
        o[2] + dot(self.rise, sub(q, flat(o)))
    }

    /// Whether it lies over a point.
    fn over(&self, q: P2) -> bool {
        let [x, y] = whole(q);
        self.outline.contains(Pt::new(x, y))
    }

    fn sides(&self) -> impl Iterator<Item = [P3; 2]> + '_ {
        let n = self.ring.len();
        (0..n).map(move |i| [self.ring[i], self.ring[(i + 1) % n]])
    }

    /// How much steeper or gentler than `want` it is, by the height that makes over all of it.
    fn off(&self, want: f64) -> f64 {
        let steep = length(self.rise);
        let up = |q: &P3| dot(self.rise, flat(*q)) / steep.max(1e-9);
        let all = || self.ring.iter().map(up);
        let run = all().fold(f64::MIN, f64::max) - all().fold(f64::MAX, f64::min);
        (steep - want).abs() * run
    }

    /// Whether water goes down over it from a point on its outline.
    fn lets_down(&self, q: P2) -> bool {
        let down = self.rise.map(|v| -v);
        if length(down) < FALL {
            return false;
        }
        let n = self.ring.len();
        let falls = |to: P3| {
            let way = sub(flat(to), q);
            dot(self.rise, way) < -FALL * length(way)
        };
        let corner = (0..n).find(|i| near(flat(self.ring[*i]), q));
        let (next, last) = match corner {
            Some(i) => (self.ring[(i + 1) % n], self.ring[(i + n - 1) % n]),
            None => {
                let on = |s: &[P3; 2]| near(nearest(q, [flat(s[0]), flat(s[1])]), q);
                let Some([a, b]) = self.sides().find(on) else {
                    return false;
                };
                (b, a)
            }
        };
        let (a, b) = (sub(flat(next), q), sub(flat(last), q));
        // Between the two sides there, counterclockwise from the next one to the last one.
        let inside = if cross(a, b) >= 0.0 && (corner.is_some() || dot(a, b) > 0.0) {
            cross(a, down) > 0.0 && cross(down, b) > 0.0
        } else {
            cross(a, down) > 0.0 || cross(down, b) > 0.0
        };
        inside || falls(next) || falls(last)
    }
}

/// The point of a line nearest to another.
fn nearest(q: P2, [a, b]: [P2; 2]) -> P2 {
    let way = sub(b, a);
    let long = dot(way, way);
    let t = if long > 0.0 {
        (dot(sub(q, a), way) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    [a[0] + t * way[0], a[1] + t * way[1]]
}

/// A part of a side of a slope: where it goes, the slope it belongs to, its left, and the one on
/// the other side of it.
struct Part {
    ends: [P2; 2],
    of: usize,
    across: Option<usize>,
}

impl Part {
    fn mid(&self) -> P2 {
        let [a, b] = self.ends;
        [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
    }

    fn long(&self) -> f64 {
        length(sub(self.ends[1], self.ends[0]))
    }

    /// Off to its right, off the slope it belongs to.
    fn out(&self) -> P2 {
        let [dx, dy] = sub(self.ends[1], self.ends[0]);
        let long = self.long();
        [dy / long, -dx / long]
    }
}

/// Every side of every slope in the parts the corners of the others cut it into.
fn parts(all: &[Face]) -> Vec<Part> {
    let mut out = Vec::new();
    for (of, f) in all.iter().enumerate() {
        for [a, b] in f.sides() {
            let (a, b) = (flat(a), flat(b));
            let long = length(sub(b, a));
            if long <= 2.0 * NEAR_MM {
                continue;
            }
            let way = sub(b, a).map(|v| v / long);
            let corners = all.iter().flat_map(|o| o.ring.iter().map(|q| flat(*q)));
            let on = corners.filter(|q| near(nearest(*q, [a, b]), *q));
            let mut at: Vec<f64> = on.map(|q| dot(sub(q, a), way)).collect();
            at.extend([0.0, long]);
            at.sort_by(f64::total_cmp);
            at.dedup_by(|x, y| (*x - *y).abs() <= 2.0 * NEAR_MM);
            for w in at.windows(2) {
                let to = |t: f64| [a[0] + t * way[0], a[1] + t * way[1]];
                let mut part = Part {
                    ends: [to(w[0]), to(w[1])],
                    of,
                    across: None,
                };
                let (mid, off) = (part.mid(), part.out());
                let off = [mid[0] + NEAR_MM * off[0], mid[1] + NEAR_MM * off[1]];
                part.across = (0..all.len()).find(|j| *j != of && all[*j].over(off));
                out.push(part);
            }
        }
    }
    out
}

fn tangent(d: Deg) -> f64 {
    libm::tan(d.0.to_radians())
}

/// How much a roof rises up to `deep` inside its outline.
fn rise(r: &Roof, deep: f64) -> f64 {
    let low = r.edge.map_or((0.0, 0.0), |e| {
        let to = deep.min((r.overhang_mm.0 + e.depth_mm.0) as f64);
        (to, to * tangent(e.slope_deg))
    });
    low.1 + (deep - low.0) * tangent(r.slope_deg)
}

/// A gable: where it goes from and to, and which way the roof lies behind it.
struct End {
    ends: [P2; 2],
    inwards: P2,
}

impl End {
    /// All of the sides in one line with `part`, one after another.
    fn of(part: &Part, all: &[&Part]) -> End {
        let on = |g: &&&Part, q: P2| g.ends.iter().any(|e| near(*e, q));
        let other = |g: &Part, q: P2| g.ends[usize::from(near(g.ends[0], q))];
        let far = |from: P2, to: P2| {
            let (mut end, way) = (to, sub(to, from));
            for _ in 0..all.len() {
                let next = all.iter().filter(|g| on(g, end)).find(|g| {
                    let on = sub(other(g, end), end);
                    dot(on, way) > 0.0 && cross(on, way).abs() <= NEAR_MM * length(way)
                });
                let Some(next) = next else {
                    break;
                };
                end = other(next, end);
            }
            end
        };
        let [a, b] = part.ends;
        End {
            ends: [far(b, a), far(a, b)],
            inwards: part.out().map(|v| -v),
        }
    }

    /// How deep a point is under the two slopes that meet over it, where it is nearer to the gable
    /// than to the eaves of these: a hip would begin there, and nothing else says how high it is.
    fn deep(&self, q: P2) -> Option<f64> {
        let [a, b] = self.ends;
        let way = sub(b, a);
        let along = way.map(|v| v / length(way));
        let (u, behind) = (dot(sub(q, a), along), dot(sub(q, a), self.inwards));
        let deep = u.min(length(way) - u);
        (-NEAR_MM <= behind && behind < deep).then_some(deep)
    }

    /// What of some eaves is on the side of the gable the roof lies on: what is in front of it are
    /// the eaves of another wing.
    fn behind(&self, [a, b]: [P2; 2]) -> Option<[P2; 2]> {
        let far = |q: P2| dot(sub(q, self.ends[0]), self.inwards);
        let back = |q: P2| {
            let front = (-far(q)).max(0.0);
            [0, 1].map(|k| q[k] + front * self.inwards[k])
        };
        (far(a).max(far(b)) >= -NEAR_MM).then(|| [back(a), back(b)])
    }
}

/// Where a gable or a hip is not as high as its eaves and its angle make it, the worst of its
/// corners and of the points of a lattice. Asked of a roof whose eaves run along x and along y.
fn heights(r: &Roof, all: &[Face], parts: &[Part]) -> Option<Wrong> {
    const LATTICE: i64 = 13;
    let outer: Vec<(&Part, [f64; 2])> = parts
        .iter()
        .filter(|p| p.across.is_none())
        .map(|p| (p, p.ends.map(|q| all[p.of].z(q))))
        .collect();
    let level = |(p, z): &&(&Part, [f64; 2])| (z[0] - z[1]).abs() <= 2.0 + FALL * p.long();
    // A gable stands on the sides that rise.
    let hip = r.kind == RoofKind::Hip;
    let gables: Vec<&Part> = outer
        .iter()
        .filter(|p| !hip && !level(p))
        .map(|p| p.0)
        .collect();
    let gables: Vec<End> = gables.iter().map(|g| End::of(g, &gables)).collect();
    let mut eaves: Vec<[P2; 2]> = Vec::new();
    let mut low = f64::MAX;
    for (p, z) in outer.iter().filter(|p| hip || level(p)) {
        let way = sub(p.ends[1], p.ends[0]);
        if way[0].abs().min(way[1].abs()) > NEAR_MM {
            return None;
        }
        low = low.min(z[0]).min(z[1]);
        eaves.push(p.ends);
    }
    if eaves.is_empty() {
        return None;
    }
    // Half the side of the largest square round a point that reaches no eaves. Beside a gable the
    // slopes go on past it, and the square is held by them and by the eaves behind it.
    let deep = |q: P2| {
        let beside = || gables.iter().filter(|g| g.deep(q).is_some());
        let to = |e: &[P2; 2]| {
            let [a, b] = beside().try_fold(*e, |e, g| g.behind(e))?;
            let off = |k: usize| (a[k].min(b[k]) - q[k]).max(q[k] - a[k].max(b[k])).max(0.0);
            Some(off(0).max(off(1)))
        };
        let ends = gables.iter().filter_map(|g| g.deep(q));
        eaves
            .iter()
            .filter_map(to)
            .chain(ends)
            .fold(f64::MAX, f64::min)
    };
    let mut points: Vec<P2> = Vec::new();
    let corners = || all.iter().flat_map(|f| f.ring.iter().map(|q| flat(*q)));
    let span = |k: usize| {
        let v = || corners().map(|q| q[k]);
        [v().fold(f64::MAX, f64::min), v().fold(f64::MIN, f64::max)]
    };
    let (x, y) = (span(0), span(1));
    for i in 0..LATTICE * LATTICE {
        let at = |s: [f64; 2], k: i64| s[0] + (s[1] - s[0]) * (k as f64 + 0.5) / LATTICE as f64;
        points.push([at(x, i % LATTICE), at(y, i / LATTICE)].map(f64::round));
    }
    points.extend(corners());
    let one = |q: &P2| {
        let f = all.iter().find(|f| f.over(*q))?;
        let (z, want) = (f.z(*q), low + rise(r, deep(*q)));
        Some((*q, z, want))
    };
    let worst = points.iter().filter_map(one);
    let (q, z, want) = worst.max_by(|a, b| (a.1 - a.2).abs().total_cmp(&(b.1 - b.2).abs()))?;
    let [z, want] = [z, want].map(|v| v.round() as i64);
    ((z - want).abs() as f64 > STEP_MM).then_some(Wrong::High {
        at: whole(q),
        z,
        want,
    })
}

/// A place water does not run off from: the level bottom of a valley, or a corner inside the
/// outline with no way down from it.
fn water(all: &[Face], parts: &[Part]) -> Option<Wrong> {
    for p in parts {
        let Some(j) = p.across else { continue };
        let out = p.out();
        // Both slopes come down to it.
        let valley = dot(all[p.of].rise, out) < -FALL && dot(all[j].rise, out) > FALL;
        let [a, b] = p.ends.map(|q| all[p.of].z(q));
        if valley && (a - b).abs() < FALL * p.long() {
            return Some(Wrong::Water { at: whole(p.mid()) });
        }
    }
    let corners = all.iter().flat_map(|f| f.ring.iter().map(|q| flat(*q)));
    for q in corners {
        let on = |p: &&Part| p.across.is_none() && near(nearest(q, p.ends), q);
        if parts.iter().any(|p| on(&p)) || all.iter().any(|f| f.lets_down(q)) {
            continue;
        }
        return Some(Wrong::Water { at: whole(q) });
    }
    None
}

/// What is wrong with the slopes of a roof, one of a kind; nothing is asked of a flat one.
pub fn wrong(r: &Roof) -> Vec<Wrong> {
    let mut out = Vec::new();
    if r.kind == RoofKind::Flat {
        return out;
    }
    let all: Vec<Face> = r.planes.iter().filter_map(Face::of).collect();
    if all.is_empty() {
        return out;
    }
    // Each over the ones before it, and what they leave of a field round them all.
    let outlines: Vec<Poly> = all.iter().map(|f| f.outline.clone()).collect();
    let alone = |i: usize| without(&outlines[i], &outlines[..i]).map_or(0, |r| r.area());
    let sum: i128 = outlines.iter().map(Poly::area).sum();
    let once: i128 = (0..outlines.len()).map(alone).sum();
    if sum - once > SEAM_MM2 {
        out.push(Wrong::Twice { mm2: sum - once });
    }
    let points = || outlines.iter().flat_map(|p| p.points().iter());
    let span = |of: fn(&Pt) -> i64| {
        let v = || points().map(of);
        (v().min().unwrap_or(0) - 1000, v().max().unwrap_or(0) + 1000)
    };
    let ((x0, x1), (y0, y1)) = (span(|q| q.x), span(|q| q.y));
    let field = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| Pt::new(x, y));
    let left = without(&Poly::new(field.to_vec()), &outlines);
    let shapes = left.map_or(Vec::new(), |r| r.shapes);
    // The land round the roof touches the edge of the field, a hole does not.
    let inside = |s: &&sikkatu_geom::Shape| s.outer.points().iter().all(|q| q.x > x0);
    let holes: i128 = shapes.iter().filter(inside).map(|s| s.area()).sum();
    if holes > SEAM_MM2 {
        out.push(Wrong::Hole { mm2: holes });
    }
    let parts = parts(&all);
    let steps = parts.iter().filter_map(|p| {
        let q = p.mid();
        let z = [all[p.of].z(q), all[p.across?].z(q)];
        ((z[0] - z[1]).abs() > STEP_MM).then_some((q, z))
    });
    let far = |x: &(P2, [f64; 2])| (x.1[0] - x.1[1]).abs();
    if let Some((q, z)) = steps.max_by(|a, b| far(a).total_cmp(&far(b))) {
        out.push(Wrong::Step {
            at: whole(q),
            z: whole(z),
        });
    }
    let angles: Vec<f64> = std::iter::once(r.slope_deg)
        .chain(r.edge.map(|e| e.slope_deg))
        .map(|d| d.0)
        .collect();
    let off = |f: &Face, d: f64| f.off(tangent(Deg(d)));
    let other = all.iter().enumerate().filter_map(|(i, f)| {
        let own = angles.iter().copied();
        let want = own.min_by(|a, b| off(f, *a).total_cmp(&off(f, *b)))?;
        (off(f, want) > STEP_MM).then_some((i, want))
    });
    if let Some((i, want)) =
        other.max_by(|a, b| off(&all[a.0], a.1).total_cmp(&off(&all[b.0], b.1)))
    {
        let have = libm::atan(length(all[i].rise)).to_degrees();
        out.push(Wrong::Angle {
            n: i + 1,
            have: (have * 10.0).round() / 10.0,
            want,
        });
    }
    // A height is asked only of a roof that is whole and has its angles.
    if out.is_empty() && matches!(r.kind, RoofKind::Gable | RoofKind::Hip) {
        out.extend(heights(r, &all, &parts));
    }
    out.extend(water(&all, &parts));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{Mm, RofId, RoofEdge, Xyz};

    /// A roof of these planes at an angle whose tangent is one half, its eaves at 3000 mm.
    fn roof(kind: RoofKind, planes: &[&[[i64; 3]]]) -> Roof {
        let plane = |ring: &&[[i64; 3]]| RoofPlane {
            points: ring.iter().map(|q| Xyz::new(q[0], q[1], q[2])).collect(),
        };
        Roof {
            id: RofId::new(1),
            kind,
            slope_deg: Deg(26.565),
            edge: None,
            overhang_mm: Mm(0),
            thickness_mm: None,
            planes: planes.iter().map(plane).collect(),
            drains: Vec::new(),
            origin: None,
        }
    }

    /// A hip over 10 by 8 m: the ridge is 2 m long, 2 m over the eaves.
    fn hip() -> Roof {
        let (a, b, c, d) = (
            [0, 0, 3000],
            [10_000, 0, 3000],
            [10_000, 8000, 3000],
            [0, 8000, 3000],
        );
        let (e, f) = ([4000, 4000, 5000], [6000, 4000, 5000]);
        roof(
            RoofKind::Hip,
            &[&[a, b, f, e], &[b, c, f], &[c, d, e, f], &[d, a, e]],
        )
    }

    /// A gable over the same.
    fn gable() -> Roof {
        let (e, f) = ([0, 4000, 5000], [10_000, 4000, 5000]);
        roof(
            RoofKind::Gable,
            &[
                &[[0, 0, 3000], [10_000, 0, 3000], f, e],
                &[[10_000, 8000, 3000], [0, 8000, 3000], e, f],
            ],
        )
    }

    #[test]
    fn roofs_that_are_right() {
        assert_eq!(wrong(&hip()), vec![]);
        assert_eq!(wrong(&gable()), vec![]);
        // The outlines may go round either way, and a flat roof is not asked.
        let mut r = hip();
        r.planes[1].points.reverse();
        assert_eq!(wrong(&r), vec![]);
        let mut r = gable();
        r.kind = RoofKind::Flat;
        r.planes.truncate(1);
        r.slope_deg = Deg(0.0);
        assert_eq!(wrong(&r), vec![]);
        // One slope is a shed.
        let shed = [
            [0, 0, 3000],
            [10_000, 0, 3000],
            [10_000, 8000, 7000],
            [0, 8000, 7000],
        ];
        assert_eq!(wrong(&roof(RoofKind::Shed, &[&shed])), vec![]);
    }

    #[test]
    fn slopes_one_over_another_and_a_hole_between_them() {
        // The east slope of the hip goes 1 m over the south and the north one: two triangles.
        let mut r = hip();
        let (b, c) = (r.planes[1].points[0], r.planes[1].points[1]);
        r.planes[1].points = vec![b, c, Xyz::new(5000, 4000, 5500)];
        let twice = Wrong::Twice { mm2: 4_000_000 };
        assert!(wrong(&r).contains(&twice), "{:?}", wrong(&r));
        // A window of 1 by 2 m in the south one, with a slit to the eaves as wide as nothing.
        let mut r = hip();
        let q = |x: i64, y: i64| Xyz::new(x, y, 3000 + y / 2);
        let p = &mut r.planes[0].points;
        let slit = [q(5000, 0), q(5000, 1000), q(4500, 1000), q(4500, 3000)];
        let back = [q(5500, 3000), q(5500, 1000), q(5000, 1000), q(5000, 0)];
        p.splice(1..1, slit.into_iter().chain(back));
        assert_eq!(wrong(&r)[0], Wrong::Hole { mm2: 2_000_000 });
    }

    #[test]
    fn slopes_that_do_not_meet() {
        // One half of a gable stands 300 mm higher.
        let mut r = gable();
        for q in &mut r.planes[1].points {
            q.2 = Mm(q.2 .0 + 300);
        }
        let step = Wrong::Step {
            at: [5000, 4000],
            z: [5300, 5000],
        };
        assert!(wrong(&r).contains(&step), "{:?}", wrong(&r));
    }

    #[test]
    fn a_slope_with_another_angle() {
        // The ridge 200 mm higher than the angle makes it.
        let mut r = gable();
        for q in r.planes.iter_mut().flat_map(|f| &mut f.points) {
            if q.1 .0 == 4000 {
                q.2 = Mm(5200);
            }
        }
        let angle = Wrong::Angle {
            n: 2,
            have: 28.8,
            want: 26.565,
        };
        assert!(wrong(&r).contains(&angle), "{:?}", wrong(&r));
    }

    /// Slopes that meet, each at the angle of the roof, but the ridge is nearer to one eaves.
    #[test]
    fn a_point_at_another_height() {
        let mut r = gable();
        for q in r.planes.iter_mut().flat_map(|f| &mut f.points) {
            if q.1 .0 == 4000 {
                (q.1, q.2) = (Mm(5000), Mm(5500));
            }
            if q.1 .0 == 8000 {
                q.2 = Mm(4000);
            }
        }
        let all = wrong(&r);
        assert_eq!(all.len(), 1, "{all:?}");
        let Wrong::High { at, z, want } = all[0] else {
            panic!("{all:?}")
        };
        // Beyond the ridge it is lower than its angle makes it from the nearest eaves: 1 m over
        // the lower ones and as much more as it is away from the north ones.
        for (z, y) in [(z, 10_000 - at[1]), (want, 8000 - at[1])] {
            let of = 3000.0 + at[1].min(y) as f64 / 2.0;
            assert!((z as f64 - of).abs() <= 1.0, "{all:?}");
        }
        assert!((z - want).abs() >= 900, "{all:?}");
    }

    /// The lower plane along the eaves goes as deep inside as the roof says.
    #[test]
    fn a_roof_with_two_slopes() {
        let ring = |y: [i64; 2], z: [i64; 2]| -> [[i64; 3]; 4] {
            [
                [0, y[0], z[0]],
                [10_000, y[0], z[0]],
                [10_000, y[1], z[1]],
                [0, y[1], z[1]],
            ]
        };
        // 0.5 m of eaves and 1 m inside at one to four, then one to two up to the middle.
        let mut r = roof(
            RoofKind::Gable,
            &[
                &ring([0, 1500], [3000, 3375]),
                &ring([1500, 4500], [3375, 4875]),
                &ring([4500, 7500], [4875, 3375]),
                &ring([7500, 9000], [3375, 3000]),
            ],
        );
        r.overhang_mm = Mm(500);
        let edge = |depth: i64| RoofEdge {
            slope_deg: Deg(14.036),
            depth_mm: Mm(depth),
        };
        r.edge = Some(edge(1000));
        assert_eq!(wrong(&r), vec![]);
        r.edge = Some(edge(1200));
        let all = wrong(&r);
        assert!(matches!(all[..], [Wrong::High { .. }]), "{all:?}");
    }

    #[test]
    fn water_stays_in_a_trough() {
        // Upside down a gable is a trough with a level bottom.
        let mut r = gable();
        for q in r.planes.iter_mut().flat_map(|f| &mut f.points) {
            q.2 = Mm(8000 - q.2 .0);
        }
        let there = Wrong::Water { at: [5000, 4000] };
        assert!(wrong(&r).contains(&there), "{:?}", wrong(&r));
        // A bottom that falls to one end lets it out.
        for q in r.planes.iter_mut().flat_map(|f| &mut f.points) {
            q.2 = Mm(q.2 .0 + q.0 .0 / 50);
        }
        assert!(!wrong(&r).iter().any(|w| matches!(w, Wrong::Water { .. })));
        // Upside down a hip is a funnel: its corners inside hold it.
        let mut r = hip();
        for q in r.planes.iter_mut().flat_map(|f| &mut f.points) {
            q.2 = Mm(8000 - q.2 .0);
        }
        assert!(wrong(&r).iter().any(|w| matches!(w, Wrong::Water { .. })));
    }
}
