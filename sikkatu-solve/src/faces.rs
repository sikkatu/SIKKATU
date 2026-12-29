// SPDX-License-Identifier: AGPL-3.0-or-later
//! The faces where the parts of a house hold each other (PR 4.6).
//!
//! In the scheme a column is a line, a beam is a line and a pile is a point, and near them the
//! forces grow without an end: the finer the slabs are cut, the larger the shear of a beam at
//! the axis of its column and the moment of a raft over its pile. In the house a beam ends at
//! the face of the column, and what is inside the column is not bent like a beam. There, and
//! from there on, the numbers do not depend on how fine the slabs are cut, and there the
//! reinforcement is chosen. So the largest forces of a part are looked for between the faces
//! of what holds it.

use std::collections::BTreeSet;

use crate::house::{Field, House, Run, RunKind};

/// What stands in each joint.
pub struct Met {
    /// The runs of bars that go through it or end there, by their numbers.
    runs: Vec<Vec<usize>>,
    /// Whether a pile stands under it.
    pile: Vec<bool>,
}

/// A rectangle of the plan: from its least x and y to its largest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    x: [f64; 2],
    y: [f64; 2],
}

impl Body {
    fn around([x, y]: [f64; 2], [half_x, half_y]: [f64; 2]) -> Body {
        Body {
            x: [x - half_x, x + half_x],
            y: [y - half_y, y + half_y],
        }
    }

    /// Whether the point is inside it, and not on its side.
    fn covers(&self, x: f64, y: f64) -> bool {
        self.x[0] < x && x < self.x[1] && self.y[0] < y && y < self.y[1]
    }
}

/// A point of a slab: its plate, the place in it in halves of its sides from its middle, and
/// the place on the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub plate: usize,
    pub own: [f64; 2],
    pub at: [f64; 2],
}

/// Where the moments of a slab are looked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spots {
    /// The rectangles whose middle is over a beam, a column or a pile, by their order.
    pub over: Vec<usize>,
    /// The faces of these.
    pub faces: Vec<Spot>,
}

impl Met {
    pub fn new(house: &House) -> Met {
        let n = house.scheme.joints.len();
        let mut met = Met {
            runs: vec![Vec::new(); n],
            pile: vec![false; n],
        };
        for (i, r) in house.runs.iter().enumerate() {
            r.joints.iter().for_each(|j| met.runs[*j].push(i));
        }
        house
            .scheme
            .springs
            .iter()
            .for_each(|s| met.pile[s.joint] = true);
        met
    }

    /// Whether something else holds or loads a run of bars in this joint of it.
    pub fn other(&self, joint: usize) -> bool {
        self.runs[joint].len() + usize::from(self.pile[joint]) > 1
    }

    /// The parts of a run between the faces of what holds it, from its start on: of a beam all
    /// but what is inside a column or the beam that carries it, of a column all but what is
    /// inside the beams.
    pub fn free(&self, house: &House, run: &Run) -> Vec<[f64; 2]> {
        let length = run.length();
        let mut from = 0.0;
        let mut out = Vec::new();
        for (i, (at, joint)) in run.at.iter().zip(&run.joints).enumerate() {
            let end = i == 0 || i + 1 == run.joints.len();
            let others = self.runs[*joint].iter().map(|o| &house.runs[*o]);
            let others: Vec<&Run> = others.filter(|o| o.id != run.id).collect();
            let [before, after] = match run.kind {
                RunKind::Beam { along_x, .. } => [in_beam(&others, along_x, end); 2],
                RunKind::Column => in_column(&others, run.over),
            };
            if before + after > 0.0 {
                out.push([from, at - before]);
                from = at + after;
            }
        }
        out.push([from, length]);
        out.retain(|[a, b]| b - a > 1.0);
        if out.is_empty() {
            // All of it is inside something: then it is as good as any other place.
            out.push([0.0, length]);
        }
        out
    }

    /// The bodies of the beams, columns and piles that a slab or a raft meets.
    fn bodies(&self, house: &House, f: &Field) -> Vec<Body> {
        let scheme = &house.scheme;
        let joints: BTreeSet<usize> = f
            .plates
            .values()
            .flat_map(|p| scheme.plates[*p].joints)
            .collect();
        let runs: BTreeSet<usize> = joints.iter().flat_map(|j| self.runs[*j].clone()).collect();
        let place = |j: usize| [scheme.joints[j][0], scheme.joints[j][1]];
        let mut out: Vec<Body> = Vec::new();
        for r in runs.into_iter().map(|i| &house.runs[i]) {
            let (a, b) = (place(r.joints[0]), place(r.joints[r.joints.len() - 1]));
            let half = r.size.map(|s| s / 2.0);
            out.push(match r.kind {
                RunKind::Column => Body::around(a, half),
                RunKind::Beam { along_x: true, .. } => Body {
                    x: [a[0], b[0]],
                    y: [a[1] - half[0], a[1] + half[0]],
                },
                RunKind::Beam { .. } => Body {
                    x: [a[0] - half[0], a[0] + half[0]],
                    y: [a[1], b[1]],
                },
            });
        }
        for (s, size) in scheme.springs.iter().zip(&house.pile_sizes) {
            if f.raft && joints.contains(&s.joint) {
                let [x, y] = place(s.joint);
                let at = [x + s.arm[0], y + s.arm[1]];
                out.push(Body::around(at, size.map(|s| s / 2.0)));
            }
        }
        out
    }

    /// Where to look for the moments of a slab besides the middles of its rectangles, and
    /// which of these to leave out.
    pub fn spots(&self, house: &House, f: &Field) -> Spots {
        let bodies = self.bodies(house, f);
        let covered = |x: f64, y: f64| bodies.iter().any(|b| b.covers(x, y));
        let mut out = Spots::default();
        for (n, (&(i, j), &plate)) in f.plates.iter().enumerate() {
            let (x, y) = ([f.xs[i], f.xs[i + 1]], [f.ys[j], f.ys[j + 1]]);
            let middle = |s: [f64; 2]| (s[0] + s[1]) / 2.0;
            if covered(middle(x), middle(y)) {
                out.over.push(n);
            }
            let within = |v: f64, s: [f64; 2]| s[0] < v && v < s[1];
            let mut put = |px: f64, py: f64| {
                if !covered(px, py) {
                    let own = |v: f64, s: [f64; 2]| 2.0 * (v - s[0]) / (s[1] - s[0]) - 1.0;
                    out.faces.push(Spot {
                        plate,
                        own: [own(px, x), own(py, y)],
                        at: [px, py],
                    });
                }
            };
            for b in &bodies {
                let common = |a: [f64; 2], b: [f64; 2]| [a[0].max(b[0]), a[1].min(b[1])];
                let (cx, cy) = (common(b.x, x), common(b.y, y));
                if cx[0] >= cx[1] || cy[0] >= cy[1] {
                    continue;
                }
                // The middles of its sides, as far as they go through this rectangle.
                for side in b.x.into_iter().filter(|v| within(*v, x)) {
                    put(side, middle(cy));
                }
                for side in b.y.into_iter().filter(|v| within(*v, y)) {
                    put(middle(cx), side);
                }
            }
        }
        out
    }
}

/// How far a beam goes into what stands or lies across it at a joint: into the half of a
/// column, and with its end into the half of a beam.
fn in_beam(others: &[&Run], along_x: bool, end: bool) -> f64 {
    let half = |o: &&Run| match o.kind {
        RunKind::Column => o.size[usize::from(!along_x)] / 2.0,
        RunKind::Beam { along_x: other, .. } if other != along_x && end => o.size[0] / 2.0,
        RunKind::Beam { .. } => 0.0,
    };
    others.iter().map(half).fold(0.0, f64::max)
}

/// How far a column goes into the beams of a joint, down and up from it: into the shallower of
/// those that cross there. A floor has its joint at the top, grade beams at their axis. Beams under
/// the slab of a terrace lie lower in the house than here, and so may the top of the column, by
/// `over` (PR 5.7).
fn in_column(others: &[&Run], over: f64) -> [f64; 2] {
    let deep = |way: bool| {
        let of = others.iter().filter_map(|o| match o.kind {
            RunKind::Beam { along_x, grade } if along_x == way => {
                Some((o.size[1] + (o.low - over).max(0.0), grade))
            }
            _ => None,
        });
        of.max_by(|a, b| a.0.total_cmp(&b.0))
    };
    let both = [deep(true), deep(false)].into_iter().flatten();
    match both.min_by(|a, b| a.0.total_cmp(&b.0)) {
        Some((h, true)) => [h / 2.0; 2],
        Some((h, false)) => [h, 0.0],
        None => [0.0; 2],
    }
}
