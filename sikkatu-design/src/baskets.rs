// SPDX-License-Identifier: AGPL-3.0-or-later
//! The baskets of the pile caps where they lie (PR 5.3): bars both ways on the heads of the
//! piles, turned up at the sides, and rings tied to them from within.

use sikkatu_model::rebar::Role;

use crate::caps::{Basket, Cap};
use crate::net::Judge;
use crate::practice::practice;
use crate::rod::{length, plus, radius, times, P3};
use crate::yard::{Lay, Stirrups, Yard};

/// A cap where it is.
pub struct Pit<'c, 'a> {
    pub cap: &'c Cap<'a>,
    pub basket: Basket,
    /// The middle of its column on the plan, and the height of its top.
    pub at: [f64; 2],
    pub top: f64,
    /// How thick the bars of the column are: in a cap over one pile they stand between the ends
    /// of its rings.
    pub bars: i64,
}

impl Pit<'_, '_> {
    /// From the middle of the column to the outer faces of the bars along an axis, from the
    /// lower side to the higher.
    fn sides(&self, k: usize, cover: f64) -> [f64; 2] {
        let [low, high] = self.cap.edges[k];
        [cover - low, high - cover]
    }

    /// The heights of the middles of the two layers, and of the ends of the bars.
    fn heights(&self, cover: f64) -> [f64; 3] {
        let thick = practice().spacer_mm.ribs * self.basket.d as f64;
        let low = self.top - self.cap.h + self.cap.inside + thick / 2.0;
        [low, low + thick, self.top - cover]
    }
}

/// Lays the bars of a basket.
pub fn lay(yard: &mut Yard, judge: &Judge, p: &Pit) {
    let own = practice();
    let details = judge.norms.details();
    let cover = details.cover.ground;
    let d = p.basket.d;
    let thick = own.spacer_mm.ribs * d as f64;
    let r = radius(d as f64, details.mandrel(d as f64, true));
    let z = p.heights(cover);
    // Those of both layers go up as far, so that in a square cap all of them are alike.
    let up = z[2] - z[1];
    let part = p.cap.id.to_string();
    for w in [0usize, 1] {
        let k = if w == 0 {
            p.cap.along()
        } else {
            1 - p.cap.along()
        };
        let [a, b] = p.sides(k, cover);
        let aside = if w == 0 {
            0.0
        } else {
            judge.basket_aside(p.cap, d)
        };
        let [c, e] = p.sides(1 - k, cover);
        let (c, e) = (c + thick / 2.0 + aside, e - thick / 2.0 - aside);
        let at = |u: f64, v: f64, z: f64| -> P3 {
            match k {
                0 => [p.at[0] + u, p.at[1] + v, z],
                _ => [p.at[0] + v, p.at[1] + u, z],
            }
        };
        let (from, to) = (a + thick / 2.0, b - thick / 2.0);
        let line = |up: f64| {
            vec![
                at(from, c, z[w] + up),
                at(from, c, z[w]),
                at(to, c, z[w]),
                at(to, c, z[w] + up),
            ]
        };
        let n = p.basket.n[w];
        let places: Vec<f64> = (0..n)
            .map(|i| (e - c) * f64::from(i) / f64::from((n - 1).max(1)))
            .collect();
        let beside = if k == 0 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        for v in &places {
            let body = line(up)
                .iter()
                .map(|q| plus(*q, times(beside, *v)))
                .collect::<Vec<P3>>();
            let body = yard.body(d, false, &body, r);
            yard.space.put(body);
        }
        // They may end a little lower.
        let less = 2.0 * own.bars.over_mm;
        let short = line(up - less);
        let room = length(&line(up), r) - length(&short, r);
        yard.lays.push(Lay {
            part: part.clone(),
            role: Role::Basket,
            d,
            ties: false,
            line: short,
            r,
            room,
            start: 0.5,
            along: beside,
            places,
        });
    }
}

/// Puts the rings into a basket.
pub fn tie(yard: &mut Yard, judge: &Judge, p: &Pit) {
    let own = &practice().bars;
    let cover = judge.norms.details().cover.ground;
    let d = p.basket.d;
    let thick = practice().spacer_mm.ribs * d as f64;
    let z = p.heights(cover);
    let tie = yard.tie.d;
    let sides = [0usize, 1].map(|k| p.sides(k, cover));
    let half = sides.map(|[a, b]| (b - a) / 2.0 - thick - tie / 2.0);
    let middle = [0usize, 1].map(|k| p.at[k] + (sides[k][0] + sides[k][1]) / 2.0);
    let (low, high) = (z[1] + 2.0 * own.over_mm, z[2] - 3.0 * own.over_mm);
    let n = p.basket.rings;
    let at: Vec<f64> = (0..n)
        .map(|i| low + (high - low) * f64::from(i) / f64::from((n - 1).max(1)))
        .collect();
    let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let back = |v: P3| times(v, -1.0);
    let part = p.cap.id.to_string();
    let r = yard.corner(d.max(p.bars));
    let ways = vec![[x, y], [back(x), back(y)], [y, back(x)], [back(y), x]];
    let ways = if half[0] == half[1] {
        ways
    } else {
        ways[..2].to_vec()
    };
    let stirrups = Stirrups {
        part: &part,
        role: Role::BasketRing,
        along: [0.0, 0.0, 1.0],
        far: 2.0 * own.aside_mm,
        gap: practice().cap.step_mm,
        r,
        turns: 2,
        back: false,
        ways,
    };
    yard.stirrups(&stirrups, &at, |yard, z, ways, end| {
        yard.ring([middle[0], middle[1], z], half, ways, r, end)
    });
}
