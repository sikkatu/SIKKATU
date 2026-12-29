// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plan of what is poured at once (PR 5.2): its edges, its openings and the beams under it,
//! all along X or along Y.

use sikkatu_geom::{Location, Poly, Pt};

/// A line of the plan: the middle of a beam or an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub along_x: bool,
    pub at: f64,
    pub from: f64,
    pub to: f64,
}

/// An edge of what is poured at once, or of an opening in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub line: Axis,
    /// Which way from the concrete it is: 1 where that lies on its lower side, or else -1.
    pub out: f64,
    /// How far bars across it go on past it: into the beam under it, or below zero as much as
    /// the concrete over their ends takes, mm. Where a beam is a little within it they end in the
    /// beam.
    pub past: f64,
    /// Whether a beam holds it: a slab that goes on farther past the face of one hangs.
    pub held: bool,
    /// Whether it is the edge of an opening.
    pub well: bool,
}

/// How a strip of a slab ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Over a beam, and beyond it there is one more span.
    Goes,
    /// Over a beam at an edge: it bends the beam no more than it has to.
    Stops,
    /// Over a beam with an overhang beyond it, which nothing helps.
    Hangs,
    /// At an opening without a beam; its edge has bars of its own.
    Well,
    /// At an edge with nothing under it.
    Bare,
}

/// The plan of what is poured at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// The beams under it.
    pub on: Vec<Axis>,
    pub edges: Vec<Edge>,
    /// Without its openings, mm².
    pub area: f64,
    /// The longest it is along X and along Y without a break, mm.
    pub long: [f64; 2],
}

/// Lengths of less than so much are nothing, mm.
pub const SAME: f64 = 1.0;

/// How near an edge a beam is that holds it, mm, and how far past the face of the beam an edge
/// may be for that.
const NEAR: f64 = 300.0;
const LIP: f64 = 60.0;

impl Axis {
    pub fn of(a: Pt, b: Pt) -> Axis {
        let along_x = a.y == b.y;
        let (at, u, v) = match along_x {
            true => (a.y, a.x, b.x),
            false => (a.x, a.y, b.y),
        };
        Axis {
            along_x,
            at: at as f64,
            from: u.min(v) as f64,
            to: u.max(v) as f64,
        }
    }

    /// Whether it goes across bars along X, or along Y, that lie at `across`.
    pub fn crosses(&self, along_x: bool, across: f64) -> bool {
        self.along_x != along_x && self.from - SAME <= across && across <= self.to + SAME
    }

    /// Whether a part of it is within `of`.
    pub fn meets(&self, of: [f64; 2]) -> bool {
        self.from + SAME < of[1] && of[0] < self.to - SAME
    }
}

/// Beams that go on in one line as one, as wide as the narrowest of them: an edge may lie on two of
/// them, where a beam meets it from the other side only (PR 5.7).
fn joined(on: &[(Axis, f64)]) -> Vec<(Axis, f64)> {
    let mut all = on.to_vec();
    let key = |b: &(Axis, f64)| (b.0.along_x, b.0.at, b.0.from);
    all.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
    });
    let mut out: Vec<(Axis, f64)> = Vec::new();
    for (b, half) in all {
        match out.last_mut() {
            Some((l, h)) if (l.along_x, l.at) == (b.along_x, b.at) && b.from <= l.to + SAME => {
                l.to = l.to.max(b.to);
                *h = h.min(half);
            }
            _ => out.push((b, half)),
        }
    }
    out
}

impl Plan {
    /// Of slabs with these contours and openings, on beams with half of the width of each, with
    /// so much concrete over the ends of the bars and stirrups `tie` thick in the beams.
    pub fn new(
        contours: &[Poly],
        wells: &[Poly],
        on: &[(Axis, f64)],
        cover: f64,
        tie: f64,
    ) -> Plan {
        let mut out = Plan {
            on: on.iter().map(|b| b.0).collect(),
            ..Plan::default()
        };
        // The rectangles all of it is made of.
        let lines = |of: fn(&Pt) -> i64| -> Vec<i64> {
            let points = contours.iter().chain(wells).flat_map(|c| c.points());
            let mut all: Vec<i64> = points.map(of).collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        let (xs, ys) = (lines(|q| q.x), lines(|q| q.y));
        // Twice as large, so that the middle of each is at a whole number.
        let twice = |all: &[Poly]| -> Vec<Poly> {
            let double = |q: &Pt| Pt::new(2 * q.x, 2 * q.y);
            let of = |c: &Poly| Poly::new(c.points().iter().map(double).collect());
            all.iter().map(of).collect()
        };
        let (whole, open) = (twice(contours), twice(wells));
        let cells: Vec<Vec<bool>> = xs
            .windows(2)
            .map(|x| {
                let of = |y: &[i64]| {
                    let middle = Pt::new(x[0] + x[1], y[0] + y[1]);
                    let inside = |c: &Poly| c.locate(middle) == Location::Inside;
                    whole.iter().any(inside) && !open.iter().any(inside)
                };
                ys.windows(2).map(of).collect()
            })
            .collect();
        let there = |i: Option<usize>, j: Option<usize>| -> bool {
            let at = i.zip(j).and_then(|(i, j)| cells.get(i)?.get(j));
            at.is_some_and(|c| *c)
        };
        let size = |all: &[i64], i: usize| (all[i + 1] - all[i]) as f64;
        // The longest of the lengths that follow one another.
        let run = |of: &mut dyn Iterator<Item = (bool, f64)>| -> f64 {
            let (mut most, mut now) = (0.0f64, 0.0);
            for (there, size) in of {
                now = if there { now + size } else { 0.0 };
                most = most.max(now);
            }
            most
        };
        for (j, high) in (1..ys.len()).map(|j| (j - 1, size(&ys, j - 1))) {
            let row = (1..xs.len()).map(|i| (there(Some(i - 1), Some(j)), size(&xs, i - 1)));
            out.area += row.clone().filter(|c| c.0).map(|c| c.1 * high).sum::<f64>();
            out.long[0] = out.long[0].max(run(&mut row.into_iter()));
        }
        for i in 1..xs.len() {
            let column = (1..ys.len()).map(|j| (there(Some(i - 1), Some(j - 1)), size(&ys, j - 1)));
            out.long[1] = out.long[1].max(run(&mut column.into_iter()));
        }
        let sides = wells.iter().flat_map(|w| w.sides());
        let sides: Vec<Axis> = sides.map(|(a, b)| Axis::of(a, b)).collect();
        let on = joined(on);
        let mut put = |line: Axis, up: bool| {
            let way = if up { 1.0 } else { -1.0 };
            let under = on.iter().filter(|(b, _)| {
                b.along_x == line.along_x
                    && (b.at - line.at).abs() <= NEAR
                    && b.from <= line.from
                    && line.to <= b.to
            });
            let faces = under.map(|(b, half)| (b.at - line.at) * way + half);
            let face = faces.reduce(f64::max).filter(|f| *f >= -LIP);
            let ends = |f: f64| ((f - cover - tie) / 10.0).floor() * 10.0;
            let edge = Edge {
                line,
                out: way,
                past: face.map_or(-cover, ends),
                held: face.is_some(),
                well: sides.iter().any(|s| {
                    let same = (s.along_x, s.at) == (line.along_x, line.at);
                    same && s.from <= line.from && line.to <= s.to
                }),
            };
            // On from the one before it.
            let last = out.edges.iter_mut().find(|e| {
                let from = Axis {
                    from: line.from,
                    to: line.to,
                    ..e.line
                };
                e.line.to == line.from && Edge { line: from, ..**e } == edge
            });
            match last {
                Some(e) => e.line.to = line.to,
                None => out.edges.push(edge),
            }
        };
        for (i, x) in xs.iter().enumerate() {
            for j in 1..ys.len() {
                let (before, after) = (
                    there(i.checked_sub(1), Some(j - 1)),
                    there(Some(i), Some(j - 1)),
                );
                if before != after {
                    put(Axis::of(Pt::new(*x, ys[j - 1]), Pt::new(*x, ys[j])), before);
                }
            }
        }
        for (j, y) in ys.iter().enumerate() {
            for i in 1..xs.len() {
                let (before, after) = (
                    there(Some(i - 1), j.checked_sub(1)),
                    there(Some(i - 1), Some(j)),
                );
                if before != after {
                    put(Axis::of(Pt::new(xs[i - 1], *y), Pt::new(xs[i], *y)), before);
                }
            }
        }
        out
    }

    /// The places between `from` and `to` where beams go across bars along X, or along Y, that
    /// lie at `across`.
    pub fn beams(&self, along_x: bool, across: f64, from: f64, to: f64) -> Vec<f64> {
        let of = self.on.iter().filter(|b| b.crosses(along_x, across));
        let mut all: Vec<f64> = of
            .map(|b| b.at)
            .filter(|at| from + SAME < *at && *at < to - SAME)
            .collect();
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() <= SAME);
        all
    }

    /// How a strip along X, or along Y, that lies at `across` ends at `at`; `up` where it is the
    /// further one of its two ends.
    pub fn end(&self, along_x: bool, across: f64, at: f64, up: bool) -> End {
        let far = |of: f64| if up { of - at } else { at - of };
        let edges = self
            .edges
            .iter()
            .filter(|e| e.line.crosses(along_x, across));
        let next = edges
            .filter(|e| far(e.line.at) >= -SAME)
            .min_by(|a, b| far(a.line.at).total_cmp(&far(b.line.at)));
        let over = self.on.iter().filter(|b| b.crosses(along_x, across));
        let mut over: Vec<f64> = over.map(|b| far(b.at)).filter(|v| *v >= -SAME).collect();
        over.sort_by(f64::total_cmp);
        let here = over.first().is_some_and(|v| *v <= SAME);
        let edge = next.map_or(f64::INFINITY, |e| far(e.line.at));
        match (here, next) {
            (false, Some(e)) if e.held && edge <= SAME => End::Stops,
            (false, Some(e)) if e.well => End::Well,
            (false, _) => End::Bare,
            (true, _) if edge <= NEAR => End::Stops,
            (true, _) if over.iter().any(|v| *v > SAME && *v <= edge + SAME) => End::Goes,
            (true, _) => End::Hangs,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(a: [i64; 2], b: [i64; 2]) -> Poly {
        let at = |x, y| Pt::new(x, y);
        Poly::new(vec![
            at(a[0], a[1]),
            at(b[0], a[1]),
            at(b[0], b[1]),
            at(a[0], b[1]),
        ])
    }

    /// An edge over two beams that follow one another is held as one over a single beam is.
    #[test]
    fn an_edge_over_two_beams() {
        let beam = |from: f64, to: f64, half: f64| {
            let axis = Axis {
                along_x: false,
                at: 0.0,
                from,
                to,
            };
            (axis, half)
        };
        let slab = [rect([0, 0], [5000, 4000])];
        let left = |on: &[(Axis, f64)]| {
            let p = Plan::new(&slab, &[], on, 25.0, 9.0);
            let e = p.edges.iter().find(|e| !e.line.along_x && e.line.at == 0.0);
            e.map(|e| (e.past, e.held))
        };
        let two = [beam(0.0, 1800.0, 100.0), beam(1800.0, 4000.0, 100.0)];
        assert_eq!(left(&two), left(&[beam(0.0, 4000.0, 100.0)]));
        assert_eq!(left(&two), Some((60.0, true)));
        // A gap between them, and the slab hangs there.
        let apart = [beam(0.0, 1800.0, 100.0), beam(2200.0, 4000.0, 100.0)];
        assert_eq!(left(&apart), Some((-25.0, false)));
    }

    /// Two slabs side by side with an overhang on the right, an opening in the first.
    #[test]
    fn edges_and_ends() {
        let beam = |along_x: bool, at: f64, from: f64, to: f64| Axis {
            along_x,
            at,
            from,
            to,
        };
        let on = [
            beam(false, 0.0, 0.0, 4000.0),
            beam(false, 5000.0, 0.0, 4000.0),
            beam(false, 9000.0, 0.0, 4000.0),
            beam(true, 0.0, 0.0, 9000.0),
            beam(true, 4000.0, 0.0, 9000.0),
        ];
        let on: Vec<(Axis, f64)> = on.into_iter().map(|b| (b, 100.0)).collect();
        let slabs = [rect([0, 0], [5000, 4000]), rect([5000, 0], [9600, 4000])];
        let wells = [rect([3000, 1000], [4000, 3000])];
        let p = Plan::new(&slabs, &wells, &on, 25.0, 9.0);
        assert_eq!(p.area, 9600.0 * 4000.0 - 2.0e6);
        assert_eq!(p.long, [9600.0, 4000.0]);
        // The left edge lies on a beam, the right one on nothing, and the top one on a beam as
        // far as the beam goes.
        let edge = |along_x: bool, at: f64, past: f64, held: bool| {
            let mut all = p.edges.iter();
            all.any(|e| {
                (e.line.along_x, e.line.at, e.past, e.held, e.well)
                    == (along_x, at, past, held, false)
            })
        };
        assert!(edge(false, 0.0, 60.0, true) && edge(false, 9600.0, -25.0, false));
        assert!(edge(true, 4000.0, 60.0, true));
        let wells: Vec<&Edge> = p.edges.iter().filter(|e| e.well && !e.held).collect();
        let sides = |out: f64| -> Vec<f64> {
            let of = wells.iter().filter(|e| e.out == out);
            of.map(|e| e.line.at).collect()
        };
        assert_eq!(
            (sides(1.0), sides(-1.0)),
            (vec![3000.0, 1000.0], vec![4000.0, 3000.0])
        );
        let end = |across: f64, at: f64, up: bool| p.end(true, across, at, up);
        assert_eq!(end(2000.0, 0.0, false), End::Stops);
        assert_eq!(end(500.0, 5000.0, true), End::Goes);
        assert_eq!(end(2000.0, 5000.0, false), End::Hangs);
        assert_eq!(end(500.0, 5000.0, false), End::Goes);
        assert_eq!(end(2000.0, 3000.0, true), End::Well);
        assert_eq!(end(500.0, 9000.0, true), End::Hangs);
        assert_eq!(end(500.0, 9600.0, true), End::Bare);
        assert_eq!(p.beams(true, 500.0, 0.0, 9600.0), [5000.0, 9000.0]);
    }
}
