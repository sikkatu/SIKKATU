// SPDX-License-Identifier: AGPL-3.0-or-later
//! The net of the floor on the ground where it lies (PR 5.3): between the grade beams, a joint
//! away from them.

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
    /// The rooms on it.
    pub rooms: &'g [Poly],
}

/// The joint between the floor and the frame, and how much shorter a bar may be at an end, mm.
const JOINT: f64 = 20.0;
const ROOM: f64 = 40.0;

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
            .filter(|u| u[1] - u[0] > 4.0 * edge && self.inside(along_x, at, *u))
            .collect()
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
        // Those with the same ends are a row.
        let mut rows: Vec<([f64; 2], Vec<f64>)> = Vec::new();
        let mut at = (low / step).floor() * step;
        while at <= high + step {
            let on = f
                .beams
                .iter()
                .any(|(a, half)| a.along_x == along_x && (a.at - at).abs() < half + JOINT + cover);
            for u in f.threads(along_x, at, cover) {
                if on {
                    continue;
                }
                match rows.iter_mut().find(|r| r.0 == u) {
                    Some(r) => r.1.push(at),
                    None => rows.push((u, vec![at])),
                }
            }
            at += step;
        }
        for (u, places) in rows {
            let bars = Row {
                part: &f.part,
                role: Role::NetTop,
                d,
                r: 0.0,
                along: frame.beside(),
                most: own.bars.aside_mm,
                room: [ROOM; 2],
            };
            let line = [u[0] + ROOM, u[1] - ROOM].map(|v| frame.at(v, 0.0, f.top - deep));
            bars.lay(yard, &line, &places);
        }
    }
}
