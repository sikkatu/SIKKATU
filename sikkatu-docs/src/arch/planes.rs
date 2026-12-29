// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the house is cut open for its two sections: along the flight of its stair, or across the
//! house where it has none, and the other way. Of all places the one is taken that shows most: it
//! goes through doors and windows and through many rooms, and along no wall and through no column,
//! which would hide what is behind them (GOST 21.501-2018, 5.4.1).

use sikkatu_model::{cmp_ids, OpeningKind, Project, RoomKind, Stair, StairKind};

use super::blocks::{steps, Look};
use super::storey::{column_box, Along};
use crate::paper::P2;

/// A plane that cuts the house, and which way one looks at it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Plane {
    /// `1–1`.
    pub name: String,
    pub look: Look,
    /// How near to the eye it is.
    pub near: f64,
}

/// What a plane between two places is worth.
struct Worth {
    at: P2,
    counts: f64,
}

/// The places along the way of the eye and what they are worth.
struct Places<'p> {
    p: &'p Project,
    from: Look,
    all: Vec<Worth>,
}

impl Places<'_> {
    fn put(&mut self, a: P2, b: P2, inner: f64, counts: f64) {
        let [a, b] = [a, b].map(|q| self.from.see(q)[1]);
        let (lo, hi) = (a.min(b) + inner, a.max(b) - inner);
        if hi > lo {
            self.all.push(Worth {
                at: [lo, hi],
                counts,
            });
        }
    }

    fn gather(&mut self) {
        let p = self.p;
        for w in &p.arch.walls {
            let (Some(line), Some(ty)) = (Along::of(w), sikkatu_model::facade::type_of(p, w))
            else {
                continue;
            };
            let along = line.out[0] * self.from.out[0] + line.out[1] * self.from.out[1];
            if along.abs() > 0.5 {
                // A plane along a wall shows nothing but that wall.
                let [inside, core] = ty.faces();
                let face = core + ty.outside_mm() as f64;
                self.put(line.at(0.0, -inside), line.at(0.0, face), -100.0, -40.0);
                continue;
            }
            for o in p.arch.openings.iter().filter(|o| o.host == w.id) {
                let u = [o.offset_mm.0, o.offset_mm.0 + o.width_mm.0].map(|v| v as f64);
                let counts = match (w.external, o.kind) {
                    (true, OpeningKind::Window) => 10.0,
                    (true, OpeningKind::Door) => 8.0,
                    _ => 4.0,
                };
                self.put(
                    line.at(u[0], 0.0),
                    line.at(u[1], 0.0),
                    o.width_mm.0 as f64 / 4.0,
                    counts,
                );
            }
        }
        for c in &p.structure.columns {
            if let Some([x0, y0, x1, y1]) = column_box(p, c) {
                self.put([x0, y0], [x1, y1], -50.0, -6.0);
            }
        }
        for s in &p.arch.spaces {
            let of = |c: usize| {
                let all = s.contour.iter().map(|v| [v.0 .0 as f64, v.1 .0 as f64][c]);
                all.fold([f64::MAX, f64::MIN], |[a, b], v| [a.min(v), b.max(v)])
            };
            let ([x0, x1], [y0, y1]) = (of(0), of(1));
            let wet = matches!(s.kind, RoomKind::Bathroom | RoomKind::Toilet);
            self.put([x0, y0], [x1, y1], 200.0, if wet { 4.0 } else { 2.0 });
        }
        for t in &p.arch.stairs {
            let (line, flights) = steps(p, t).way();
            let along = line.out[0] * self.from.out[0] + line.out[1] * self.from.out[1];
            if along.abs() > 0.5 {
                for q in flights {
                    self.put(line.at(0.0, q[0]), line.at(0.0, q[1]), 100.0, 5.0);
                }
            } else {
                self.put(line.at(0.0, 0.0), line.at(line.long, 0.0), 0.0, -4.0);
            }
        }
    }

    /// The best place of all between two others.
    fn best(&self, within: P2) -> Option<f64> {
        let mut ends: Vec<f64> = self.all.iter().flat_map(|w| w.at).chain(within).collect();
        ends.retain(|v| within[0] <= *v && *v <= within[1]);
        ends.sort_by(f64::total_cmp);
        let middle = (within[0] + within[1]) / 2.0;
        let worth = |at: f64| {
            let here = self.all.iter().filter(|w| w.at[0] < at && at < w.at[1]);
            let far = (at - middle).abs() / (within[1] - within[0]).max(1.0);
            here.map(|w| w.counts).sum::<f64>() - far
        };
        let mut best: Option<(f64, f64)> = None;
        for w in ends.windows(2).filter(|w| w[1] - w[0] > 60.0) {
            // Off every whole millimetre, where the bodies of the house end.
            let at = ((w[0] + w[1]) / 2.0).floor() + 0.25;
            let own = worth(at);
            if best.is_none_or(|(b, _)| own > b + 1e-9) {
                best = Some((own, at));
            }
        }
        best.map(|b| b.1)
    }
}

fn places(p: &Project, from: Look) -> Places<'_> {
    let mut all = Places {
        p,
        from,
        all: Vec::new(),
    };
    all.gather();
    all
}

/// The whole house along the way of the eye.
fn reach(p: &Project, from: &Look) -> Option<P2> {
    let ends = p
        .arch
        .walls
        .iter()
        .filter(|w| w.external)
        .filter_map(Along::of);
    let all = ends
        .flat_map(|l| [l.at(0.0, 0.0), l.at(l.long, 0.0)])
        .map(|q| from.see(q)[1]);
    let [lo, hi] = all.fold([f64::MAX, f64::MIN], |[a, b], v| [a.min(v), b.max(v)]);
    (hi > lo).then_some([lo, hi])
}

/// One looks at a section from the right or from below, as the drawing of a plan is read.
fn usual(along_x: bool) -> Look {
    Look::new(if along_x { [0.0, -1.0] } else { [1.0, 0.0] })
}

/// How one looks at the flight of a stair: so that the other one is behind it.
fn along_flight(p: &Project, t: &Stair) -> (Look, P2) {
    let (line, [first, second]) = steps(p, t).way();
    let along_x = line.way[0].abs() > 0.5;
    let look = match t.kind {
        StairKind::Straight => usual(along_x),
        StairKind::UShape => {
            let back = if first[0] < second[0] { -1.0 } else { 1.0 };
            Look::new(line.out.map(|v| v * back))
        }
    };
    let ends = [first[0], first[1]].map(|q| look.see(line.at(0.0, q))[1]);
    let inner = (ends[0] - ends[1]).abs() / 4.0;
    (
        look,
        [ends[0].min(ends[1]) + inner, ends[0].max(ends[1]) - inner],
    )
}

/// The two planes the house is cut by.
pub(super) fn planes(p: &Project) -> Vec<Plane> {
    let mut stairs: Vec<&Stair> = p.arch.stairs.iter().collect();
    stairs.sort_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()));
    let mut out: Vec<(Look, f64)> = Vec::new();
    let first = stairs.first().map(|t| along_flight(p, t)).or_else(|| {
        // Across the longer side of the house.
        let [x, y] = [true, false].map(|x| reach(p, &usual(x)).map_or(0.0, |r| r[1] - r[0]));
        let look = usual(x >= y);
        reach(p, &look).map(|r| (look, r))
    });
    if let Some((look, within)) = first {
        out.extend(places(p, look).best(within).map(|at| (look, at)));
        let other = usual(look.right[0].abs() < 0.5);
        let within = reach(p, &other);
        out.extend(
            within
                .and_then(|r| places(p, other).best(r))
                .map(|at| (other, at)),
        );
    }
    let named = out.into_iter().enumerate();
    let name = |n: usize| format!("{0}\u{2013}{0}", n + 1);
    named
        .map(|(n, (look, near))| Plane {
            name: name(n),
            look,
            near,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house(text: &str) -> Project {
        sikkatu_model::from_json_str(text).unwrap()
    }

    /// The first section goes along the flight that begins on the floor, the other one across it;
    /// neither goes along a wall or through a column.
    #[test]
    fn a_house_is_cut_through_its_stair() {
        for text in [
            include_str!("../../../tests/fixtures/house-a/project.json"),
            include_str!("../../../tests/fixtures/house-b/project.json"),
        ] {
            let p = house(text);
            let all = planes(&p);
            assert_eq!(all.len(), 2);
            assert_eq!([&*all[0].name, &*all[1].name], ["1\u{2013}1", "2\u{2013}2"]);
            let across =
                all[0].look.out[0] * all[1].look.out[0] + all[0].look.out[1] * all[1].look.out[1];
            assert_eq!(across, 0.0);
            let t = p
                .arch
                .stairs
                .iter()
                .min_by(|a, b| cmp_ids(a.id.as_str(), b.id.as_str()))
                .unwrap();
            let (line, [first, _]) = steps(&p, t).way();
            let ends = first.map(|q| all[0].look.see(line.at(0.0, q))[1]);
            assert!(ends[0].min(ends[1]) < all[0].near && all[0].near < ends[0].max(ends[1]));
            for plane in &all {
                for c in &p.structure.columns {
                    let b = column_box(&p, c).unwrap();
                    let ends = [[b[0], b[1]], [b[2], b[3]]].map(|q| plane.look.see(q)[1]);
                    let through =
                        ends[0].min(ends[1]) < plane.near && plane.near < ends[0].max(ends[1]);
                    assert!(!through, "{} goes through {}", plane.name, c.id.as_str());
                }
            }
        }
    }
}
