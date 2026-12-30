// SPDX-License-Identifier: AGPL-3.0-or-later
//! The net of the floor on the ground where it lies (PR 5.3): between the grade beams, a joint
//! away from them and from the columns that are wider than they are.

use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::rebar::Role;

use crate::courses::Frame;
use crate::net::Net;
use crate::plan::Axis;
use crate::practice::practice;
use crate::yard::{Row, Yard};

/// The floor on the ground.
pub struct Floor<'g> {
    pub part: String,
    pub net: Net,
    /// The height of its top, mm.
    pub top: f64,
    /// The beams between which it is poured, with half of the width of each.
    pub beams: Vec<(Axis, f64)>,
    /// The columns that stand in it, and the posts of stairs: from where to where along X and
    /// along Y.
    pub posts: Vec<[[f64; 2]; 2]>,
    /// The rooms on it.
    pub rooms: &'g [Poly],
}

/// The joint between the floor and the frame, how much shorter a bar may be at an end, and the
/// steps by which the place beside a row is tried, mm.
const JOINT: f64 = 20.0;
const ROOM: f64 = 40.0;
const NUDGE: f64 = 5.0;

impl Floor<'_> {
    /// Whether there is a floor somewhere between two places of a line.
    fn inside(&self, along_x: bool, at: f64, u: [f64; 2]) -> bool {
        (1..8).any(|i| {
            let v = u[0] + (u[1] - u[0]) * f64::from(i) / 8.0;
            let [x, y] = if along_x { [v, at] } else { [at, v] };
            let place = Pt::new(x.round() as i64, y.round() as i64);
            let here = |r: &Poly| r.locate(place) != Location::Outside;
            self.rooms.iter().any(here)
        })
    }

    /// The bars that lie across at `at`, from where to where each goes.
    fn threads(&self, along_x: bool, at: f64, cover: f64) -> Vec<[f64; 2]> {
        let across = self.beams.iter().filter(|(a, _)| a.crosses(along_x, at));
        let mut across: Vec<(f64, f64)> = across.map(|(a, half)| (a.at, *half)).collect();
        across.sort_by(|a, b| a.0.total_cmp(&b.0));
        let edge = JOINT + cover;
        let between = across
            .windows(2)
            .map(|w| [w[0].0 + w[0].1 + edge, w[1].0 - w[1].1 - edge]);
        between
            .flat_map(|u| self.beside(along_x, at, u, edge))
            .filter(|u| u[1] - u[0] > 4.0 * edge && self.inside(along_x, at, *u))
            .collect()
    }

    /// What is left of the bar at `at` between two beams `edge` away from the columns at its ends,
    /// and from what stands between these.
    fn beside(&self, along_x: bool, at: f64, u: [f64; 2], edge: f64) -> Vec<[f64; 2]> {
        let (along, across) = if along_x { (0, 1) } else { (1, 0) };
        let mut out = vec![u];
        for post in &self.posts {
            if at <= post[across][0] - edge || post[across][1] + edge <= at {
                continue;
            }
            let [low, high] = [post[along][0] - edge, post[along][1] + edge];
            let around = |[a, b]: [f64; 2]| [[a, b.min(low)], [a.max(high), b]];
            out = out.into_iter().flat_map(around).collect();
            out.retain(|p| p[0] < p[1]);
        }
        out
    }
}

/// Lays the net: the bars along Y over those along X.
pub fn lay(yard: &mut Yard, f: &Floor) {
    let own = practice();
    let cover = own.net.ground_over_mm;
    let (d, step) = (f.net.d, f.net.step as f64);
    let thick = own.spacer_mm.ribs * d as f64;
    let points = || f.rooms.iter().flat_map(|r| r.points());
    for along_x in [true, false] {
        let across = |q: &Pt| if along_x { q.y } else { q.x } as f64;
        let low = points().map(across).fold(f64::INFINITY, f64::min);
        let high = points().map(across).fold(f64::NEG_INFINITY, f64::max);
        let deep = cover + thick / 2.0 + if along_x { thick } else { 0.0 };
        let frame = Frame {
            along_x,
            across: 0.0,
        };
        // Those with the same ends one beside another are a row; over a beam it goes on.
        let mut rows: Vec<([f64; 2], Vec<f64>)> = Vec::new();
        let on = |at: f64, u: [f64; 2]| {
            let mut beams = f
                .beams
                .iter()
                .filter(|(a, _)| a.along_x == along_x && a.meets(u));
            beams.any(|(a, half)| (a.at - at).abs() < half + JOINT + cover)
        };
        let mut at = (low / step).floor() * step;
        while at <= high + step {
            for u in f.threads(along_x, at, cover) {
                if on(at, u) {
                    continue;
                }
                let next = |r: &&mut ([f64; 2], Vec<f64>)| {
                    r.0 == u && r.1.last().is_some_and(|v| at - v < 2.5 * step)
                };
                match rows.iter_mut().find(next) {
                    Some(r) => r.1.push(at),
                    None => rows.push((u, vec![at])),
                }
            }
            at += step;
        }
        for (u, places) in rows {
            // The outer ones may go aside too, as far as a bar has the same ends there.
            let same = |at: f64| !on(at, u) && f.threads(along_x, at, cover).contains(&u);
            let past = |from: f64, way: f64| {
                let steps = (1..).map(|i| f64::from(i) * NUDGE);
                let far = steps.take_while(|v| *v <= own.bars.aside_mm && same(from + way * v));
                far.last().unwrap_or(0.0)
            };
            let bars = Row {
                part: &f.part,
                role: Role::NetTop,
                d,
                r: 0.0,
                along: frame.beside(),
                most: own.bars.aside_mm,
                least: 0.0,
                out: [past(places[0], -1.0), past(places[places.len() - 1], 1.0)],
                room: [ROOM; 2],
            };
            let line = [u[0] + ROOM, u[1] - ROOM].map(|v| frame.at(v, 0.0, f.top - deep));
            bars.lay(yard, &line, &places);
        }
    }
}

#[cfg(test)]
mod tests {
    use sikkatu_norms::package;

    use super::*;
    use crate::practice::TieBar;
    use crate::yard::Lay;

    /// Beams 250 wide at 0 and 4000, and a column of 600 by 500 where the first of them ends: a
    /// bar beside the column begins at the face of the beam, one that comes to the column at the
    /// face of that, both a joint and their concrete away from it.
    #[test]
    fn a_floor_ends_at_a_wide_column() {
        let beam = |at: f64| {
            let axis = Axis {
                along_x: false,
                at,
                from: 0.0,
                to: 6000.0,
            };
            (axis, 125.0)
        };
        let room = [(0, 0), (4000, 0), (4000, 6000), (0, 6000)];
        let rooms = [Poly::new(room.map(|(x, y)| Pt::new(x, y)).to_vec())];
        let floor = Floor {
            part: "lvl-1".into(),
            net: Net { d: 10, step: 300 },
            top: 0.0,
            beams: vec![beam(0.0), beam(4000.0)],
            posts: vec![[[-300.0, 300.0], [-250.0, 250.0]]],
            rooms: &rooms,
        };
        let edge = JOINT + 40.0;
        let far = 4000.0 - 125.0 - edge;
        assert_eq!(floor.threads(true, 200.0, 40.0), [[300.0 + edge, far]]);
        assert_eq!(floor.threads(true, 300.0, 40.0), [[300.0 + edge, far]]);
        assert_eq!(floor.threads(true, 600.0, 40.0), [[125.0 + edge, far]]);
        // Round a post of a stair in the middle of it a bar lies in two parts (PR 5.4); where the
        // second would be too short there is only the first.
        let post = |x: f64| Floor {
            posts: vec![[[x, x + 200.0], [3000.0, 3200.0]]],
            part: "lvl-1".into(),
            beams: floor.beams.clone(),
            ..floor
        };
        let near = 125.0 + edge;
        let two = [[near, 2000.0 - edge], [2200.0 + edge, far]];
        assert_eq!(post(2000.0).threads(true, 3100.0, 40.0), two);
        assert_eq!(
            post(2000.0).threads(true, 3200.0 + edge, 40.0),
            [[near, far]]
        );
        let one = post(3400.0).threads(true, 3100.0, 40.0);
        assert_eq!(one, [[near, 3400.0 - edge]]);
    }

    /// A floor like a U: two wings 3 m wide with a yard of 6 m between them. The bars of the wings
    /// have the same ends, and still those of one are no row with those of the other.
    #[test]
    fn a_row_ends_at_a_yard() {
        let beam = |along_x: bool, at: f64, from: f64, to: f64| {
            let axis = Axis {
                along_x,
                at,
                from,
                to,
            };
            (axis, 100.0)
        };
        let beams = vec![
            beam(false, 0.0, 0.0, 8000.0),
            beam(false, 3000.0, 0.0, 4000.0),
            beam(false, 9000.0, 0.0, 4000.0),
            beam(false, 12000.0, 0.0, 8000.0),
            beam(true, 0.0, 0.0, 3000.0),
            beam(true, 0.0, 9000.0, 12000.0),
            beam(true, 4000.0, 0.0, 12000.0),
            beam(true, 8000.0, 0.0, 12000.0),
        ];
        let outline = [
            (0, 0),
            (3000, 0),
            (3000, 4000),
            (9000, 4000),
            (9000, 0),
            (12000, 0),
            (12000, 8000),
            (0, 8000),
        ];
        let rooms = [Poly::new(outline.map(|(x, y)| Pt::new(x, y)).to_vec())];
        let step = 300;
        let floor = Floor {
            part: "lvl-1".into(),
            net: Net { d: 10, step },
            top: 0.0,
            beams,
            posts: Vec::new(),
            rooms: &rooms,
        };
        let tie = TieBar {
            grade: "SR24".into(),
            class: "A240".into(),
            d: 8.0,
            ribbed: false,
            rsw: 170.0,
        };
        let mut yard = Yard::new(&tie, package("sp-ru").unwrap().details(), 0);
        lay(&mut yard, &floor);
        let far = |places: &[f64]| {
            let gaps = places.windows(2).map(|w| w[1] - w[0]);
            gaps.fold(0.0, f64::max)
        };
        assert!(yard.lays.iter().all(|l| far(&l.places) < 2.5 * step as f64));
        // Along Y: the two wings and the part behind them, and nothing in the yard.
        let along_y = |l: &&Lay| (l.line[0][0] - l.line[1][0]).abs() < 1.0;
        let wings = yard
            .lays
            .iter()
            .filter(along_y)
            .filter(|l| l.line[0][1] < 3000.0);
        let mut wings: Vec<(f64, f64)> = wings
            .map(|l| (l.line[0][0], l.line[0][0] + l.places[l.places.len() - 1]))
            .collect();
        wings.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(wings.len(), 2, "{wings:?}");
        assert!(wings[0].1 < 3000.0 && wings[1].0 > 9000.0, "{wings:?}");
    }
}
