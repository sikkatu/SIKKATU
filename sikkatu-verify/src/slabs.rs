// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check of the nets in slabs, rafts and flights (PR 5.2), a part of the check `design`
//! ([`crate::design`]). It shares no code with the choice of the nets and reckons another way:
//!
//! * in the middle of a rectangle of a slab the condition of the code for a plate with bars both
//!   ways, `(Mx,ult − Mx)·(My,ult − My) ≥ Mxy²`; at the faces of what holds the slab, where the
//!   bars of one way are asked, the bending moment with the twisting one added to it;
//! * what a net takes by the block of pressed concrete, and not by strains;
//! * the shear force from how fast the moments change, for floors as well as for rafts;
//! * the contour of punching in short pieces added up one by one;
//! * a flight and its landing with the weight each of them has.

use std::collections::BTreeMap;

use sikkatu_model::catalog::{flights, STAIR_WAIST_MM};
use sikkatu_model::design::{FlightBars, MoreNet, NetUsed, PlateBars};
use sikkatu_model::results::{Forces, SlabForces};
use sikkatu_model::{Issue, LoadNature, LoadWhat, Real, RoomKind, StairKind, StairStart, Xy};
use sikkatu_norms::ends::Ends;
use sikkatu_norms::weights::{weights, G};

use crate::cages::Laid;
use crate::design::{
    area, broken, over, places, said, said_crack, texts, Judge, Loads, APART, SAID, SAID_MORE,
};

/// A slab or a raft of the project.
struct Slab<'a> {
    h: f64,
    concrete: &'a str,
    contour: &'a [Xy],
}

/// A place of a slab along the bars of one way, with the bending moment they take and the
/// twisting one by the rows of the analysis, N·mm by the millimetre.
struct Spot {
    at: f64,
    m: Vec<f64>,
    t: Vec<f64>,
    /// The rectangle whose middle it is.
    cell: Option<usize>,
}

/// Rectangles that follow one another along the bars.
struct Run {
    across: [f64; 2],
    along: [f64; 2],
    spots: Vec<Spot>,
}

impl Run {
    /// The moments at `at`, between two places in proportion.
    fn read(&self, at: f64) -> Option<(Vec<f64>, Vec<f64>)> {
        if self.spots.is_empty() || at < self.along[0] - 1.0 || at > self.along[1] + 1.0 {
            return None;
        }
        let after = self.spots.iter().position(|s| s.at >= at);
        let (a, b) = match after {
            Some(0) => (0, 0),
            Some(i) => (i - 1, i),
            None => (self.spots.len() - 1, self.spots.len() - 1),
        };
        let (a, b) = (&self.spots[a], &self.spots[b]);
        let part = if b.at > a.at {
            (at - a.at) / (b.at - a.at)
        } else {
            0.0
        };
        let mix = |a: &[f64], b: &[f64]| -> Vec<f64> {
            a.iter().zip(b).map(|(a, b)| a + (b - a) * part).collect()
        };
        Some((mix(&a.m, &b.m), mix(&a.t, &b.t)))
    }

    fn middle(&self) -> f64 {
        (self.across[0] + self.across[1]) / 2.0
    }
}

/// The runs of a slab along X (`way` 0) or along Y.
fn runs(s: &SlabForces, way: usize) -> Vec<Run> {
    let lines = [&s.x_mm, &s.y_mm];
    let at = |k: usize, i: u32| lines[k][i as usize].0;
    let column =
        |rows: &[Vec<Real>], k: usize| -> Vec<f64> { rows.iter().map(|r| r[k].0 * 1e3).collect() };
    let mut rows: BTreeMap<u32, Vec<(u32, usize)>> = BTreeMap::new();
    for (k, c) in s.cells.iter().enumerate() {
        rows.entry(c[1 - way]).or_default().push((c[way], k));
    }
    let mut out: Vec<Run> = Vec::new();
    for (row, mut cells) in rows {
        cells.sort_unstable();
        let across = [at(1 - way, row), at(1 - way, row + 1)];
        let mut last: Option<u32> = None;
        for (i, k) in cells {
            if last.is_none_or(|l| l + 1 != i) {
                out.push(Run {
                    across,
                    along: [at(way, i), at(way, i)],
                    spots: Vec::new(),
                });
            }
            last = Some(i);
            let Some(run) = out.last_mut() else { continue };
            run.along[1] = at(way, i + 1);
            if !s.over.contains(&(k as u32)) {
                run.spots.push(Spot {
                    at: (at(way, i) + at(way, i + 1)) / 2.0,
                    m: column([&s.x, &s.y][way], k),
                    t: column(&s.xy, k),
                    cell: Some(k),
                });
            }
        }
    }
    for (k, q) in s.faces.at.iter().enumerate() {
        let (u, v) = (q[way].0, q[1 - way].0);
        let within = |r: &&mut Run| {
            r.across[0] <= v && v <= r.across[1] && r.along[0] <= u && u <= r.along[1]
        };
        if let Some(r) = out.iter_mut().find(within) {
            r.spots.push(Spot {
                at: u,
                m: column([&s.faces.x, &s.faces.y][way], k),
                t: column(&s.faces.xy, k),
                cell: None,
            });
        }
    }
    for r in &mut out {
        r.spots.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
    out
}

/// Runs with the parts of them that go on beside each other, and the edges they come to.
type Beside = (Vec<(usize, [f64; 2])>, [Option<f64>; 2]);

/// The parts of the run `i` and of those beside it that go on at `at` with it: as far to one side
/// of its middle as to the other and `wide` together, or up to an edge and farther to the other
/// side; and the edges it comes to.
fn beside(all: &[Run], i: usize, at: f64, wide: f64) -> Beside {
    let touches = |a: f64, side: usize| {
        all.iter().position(|r| {
            let there = r.along[0] - 1.0 <= at && at <= r.along[1] + 1.0;
            there && !r.spots.is_empty() && (r.across[1 - side] - a).abs() < 1.0
        })
    };
    let mut near = vec![i];
    let (mut ends, mut edges) = (all[i].across, [None; 2]);
    for side in [0, 1] {
        // As far as the part may come when it is moved away from an edge.
        while (ends[side] - all[i].middle()).abs() < wide {
            let Some(n) = touches(ends[side], side) else {
                edges[side] = Some(ends[side]);
                break;
            };
            near.push(n);
            ends[side] = all[n].across[side];
        }
    }
    let half = wide.min(ends[1] - ends[0]) / 2.0;
    let middle = all[i].middle().clamp(ends[0] + half, ends[1] - half);
    let part = |n: usize| {
        let [a, b] = all[n].across;
        (n, [a.max(middle - half), b.min(middle + half)])
    };
    let parts = near.into_iter().map(part);
    let parts = parts.filter(|(_, [a, b])| b - a > 1.0);
    (parts.collect(), edges)
}

/// The nets of a plate as they lie in one of its slabs: as the design says, or as they are laid.
struct Nets<'a, 'b> {
    j: &'a Judge<'b>,
    p: &'a PlateBars,
    slab: &'a Slab<'a>,
    laid: Option<&'a Laid>,
}

impl Nets<'_, '_> {
    /// From the face to the middle of the bars.
    fn deep(&self, top: bool, way: usize) -> f64 {
        if let Some(laid) = self.laid {
            return laid.deep(top, way);
        }
        let d = self.p.d_mm as f64;
        let edge = if top {
            self.p.over_mm.0
        } else {
            self.p.under_mm.0
        };
        // At the bottom the bars along X are the outer ones, at the top those along Y.
        let outer = (way == 0) != top;
        edge + if outer { d / 2.0 } else { d * (0.5 + RIBS) }
    }

    /// The steel of a face by the metre where the bars lie across `at` and `across`, up to the
    /// openings that begin at `shut`.
    fn steel(
        &self,
        top: bool,
        way: usize,
        at: f64,
        across: &[[f64; 2]],
        shut: [Option<f64>; 2],
    ) -> f64 {
        if let Some(laid) = self.laid {
            return laid.steel(top, way, at, across, shut);
        }
        let net = area(self.p.d_mm) * 1000.0 / self.p.step_mm as f64;
        let within = |m: &MoreNet, v: f64| {
            let (min, max) = ([m.min.0 .0, m.min.1 .0], [m.max.0 .0, m.max.1 .0]);
            let of = |k: usize, v: f64| min[k] as f64 - 1.0 <= v && v <= max[k] as f64 + 1.0;
            m.top == top && m.along_x == (way == 0) && of(way, at) && of(1 - way, v)
        };
        let (mut sum, mut wide) = (0.0, 0.0);
        for a in across {
            let double = self.p.more.iter().any(|m| within(m, (a[0] + a[1]) / 2.0));
            sum += (a[1] - a[0]) * if double { 2.0 * net } else { net };
            wide += a[1] - a[0];
        }
        sum / wide
    }

    /// The moment a face takes with so much steel, N·mm by the millimetre: 8.1.9 of the code.
    fn takes(&self, steel: f64, deep: f64, lasts: bool) -> f64 {
        let made = self.j.made(self.slab.concrete, lasts, false);
        let Some(m) = made else { return 0.0 };
        let pull = m.rs * steel / 1000.0;
        let pressed = pull / m.rb;
        let bars = pull * (self.slab.h - deep - pressed / 2.0).max(0.0);
        // Next to an edge, where no bar begins to hold, concrete does (7.1.9).
        let plain = self.laid.and(self.j.norms.concrete(self.slab.concrete));
        let plain = plain.map_or(0.0, |c| PLAIN * c.rbt_mpa * self.slab.h * self.slab.h / 6.0);
        bars.max(plain)
    }
}

/// How much thicker a bar is over its ribs.
const RIBS: f64 = 1.08;
/// Concrete without bars is let to take so much of its strength.
const PLAIN: f64 = 0.85;
/// So little of a slab past the face of a beam only hangs on it: no bars go there, mm.
const LIP: f64 = 60.0;

/// Of the moments along both ways and the twisting one, how much of what both nets take is
/// used: the times after which `(Mx,ult − Mx)·(My,ult − My) = Mxy²`.
fn both_ways([ax, ay]: [f64; 2], [mx, my]: [f64; 2], t: f64) -> f64 {
    let (mx, my) = (mx.max(-ax * 1e6), my.max(-ay * 1e6));
    let (a, b, c) = (mx * my - t * t, -(ax * my + ay * mx), ax * ay);
    // The least root above zero.
    let root = if a.abs() < 1e-9 * ax * ay / (ax + ay) {
        if b < 0.0 {
            -c / b
        } else {
            f64::INFINITY
        }
    } else {
        let d = (b * b - 4.0 * a * c).max(0.0).sqrt();
        let all = [(-b - d) / (2.0 * a), (-b + d) / (2.0 * a)];
        all.into_iter()
            .filter(|v| *v > 0.0)
            .fold(f64::INFINITY, f64::min)
    };
    1.0 / root
}

/// What the design says of a net of a slab may be so much less than what is counted here, `has`:
/// the two add the twist of a slab to its bending in different ways, which makes up to a fifth. A
/// number that is half of what it has to be is more than that.
fn net_more(has: f64) -> [f64; 2] {
    [(0.2 * has + 0.02).min(0.12), f64::INFINITY]
}

/// The largest shares found in a slab, and where on the plan its bars are used the most.
#[derive(Default)]
struct Worst {
    strength: f64,
    /// The same of the bars along the bottom and along the top, those along X and those along Y.
    by: [[f64; 2]; 2],
    at: [f64; 2],
    crack: f64,
    shear: f64,
}

impl Worst {
    fn asked(&mut self, used: f64, at: [f64; 2]) {
        if used > self.strength {
            (self.strength, self.at) = (used, at);
        }
    }
}

/// What presses on a raft: its middle, its sides along X and Y, the force and the moments, N and
/// N·mm, how deep in the raft its end is and whether it presses from below.
struct Pushes {
    id: String,
    at: [f64; 2],
    size: [f64; 2],
    force: f64,
    turns: [f64; 2],
    inside: f64,
    below: bool,
}

/// What a slab is asked for round a place, a mean across the bars of one way.
struct Mean {
    at: f64,
    /// The parts across the bars it is the mean of.
    across: Vec<[f64; 2]>,
    /// The steel of the bottom and of the top there, mm² by the metre.
    steel: [f64; 2],
    /// The bending moment and the twisting one by the rows, and how fast the twisting one
    /// changes across the bars.
    m: Vec<f64>,
    t: Vec<f64>,
    change: Vec<f64>,
}

impl Mean {
    /// Round the place `at` of the run `i`, over `wide`.
    fn new(n: &Nets, all: &[Run], way: usize, i: usize, at: f64, wide: f64) -> Option<Mean> {
        let (near, edges) = beside(all, i, at, wide);
        // An edge before the slab ends is that of an opening.
        let middle = all[i].middle();
        let point = if way == 0 { [at, middle] } else { [middle, at] };
        let ends = to_edges(n.slab.contour, point)[1 - way];
        let shut = [0, 1].map(|s| edges[s].filter(|e| (e - middle).abs() < ends[s] - 1.0));
        let mut read = Vec::new();
        for (r, part) in &near {
            let (m, t) = all[*r].read(at)?;
            read.push((part[1] - part[0], m, t));
        }
        let whole: f64 = read.iter().map(|r| r.0).sum();
        let rows = read[0].1.len();
        let sum = |of: &dyn Fn(usize) -> f64| (0..rows).map(of).collect::<Vec<f64>>();
        let m = sum(&|k| read.iter().map(|r| r.0 * r.1[k]).sum::<f64>() / whole);
        let t = sum(&|k| read.iter().map(|r| r.0 * r.2[k]).sum::<f64>() / whole);
        let place = |n: usize| all[near[n].0].middle();
        let first = (0..near.len()).min_by(|a, b| place(*a).total_cmp(&place(*b)))?;
        let last = (0..near.len()).max_by(|a, b| place(*a).total_cmp(&place(*b)))?;
        let long = place(last) - place(first);
        let change = sum(&|k| match long > 0.0 {
            true => (read[last].2[k] - read[first].2[k]) / long,
            false => 0.0,
        });
        let across: Vec<[f64; 2]> = near.iter().map(|r| r.1).collect();
        Some(Mean {
            at,
            steel: [false, true].map(|top| n.steel(top, way, at, &across, shut)),
            across,
            m,
            t,
            change,
        })
    }
}

fn largest((most, least): (f64, f64)) -> f64 {
    most.abs().max(least.abs())
}

/// How much of a net is used at a place under the factors `f`: the bending moment with the
/// twisting one added to it, at the bottom and at the top, of what `able` gives.
fn alone(q: &Mean, ends: &Ends, f: &Vec<f64>, share: impl Fn(bool, f64) -> f64) -> f64 {
    let f = std::slice::from_ref(f);
    let (most, least) = ends.under(f, &q.m);
    let twist = largest(ends.under(f, &q.t));
    share(false, most + twist).max(share(true, twist - least))
}

/// How much of what concrete carries across a slab is used between two places along the bars.
fn sheared(
    n: &Nets,
    way: usize,
    [a, b]: [&Mean; 2],
    ends: &Ends,
    rbt: f64,
    presses: &[Pushes],
) -> f64 {
    let by = n.j.norms.sections();
    let apart = b.at - a.at;
    let q: Vec<f64> = (0..a.m.len())
        .map(|k| (b.m[k] - a.m[k]) / apart + (a.change[k] + b.change[k]) / 2.0)
        .collect();
    let force = largest(ends.under(&ends.strength, &q));
    let here = (a.at + b.at) / 2.0;
    let low = b.across.iter().fold(f64::INFINITY, |e, a| e.min(a[0]));
    let high = b.across.iter().fold(f64::NEG_INFINITY, |e, a| e.max(a[1]));
    let far = presses.iter().filter(|p| {
        let half = p.size[1 - way] / 2.0;
        p.at[1 - way] + half > low && p.at[1 - way] - half < high
    });
    let far = far.map(|p| (p.at[way] - here).abs() - p.size[way] / 2.0);
    let far = far.fold(f64::INFINITY, f64::min).max(1.0);
    let deep = n.slab.h - n.deep(false, way).max(n.deep(true, way));
    let share = (by.shear.concrete * deep / far).max(by.shear.least);
    force / (share.min(by.shear.most) * rbt * deep)
}

fn bending(n: &Nets, s: &SlabForces, ends: &Ends, presses: &[Pushes]) -> Worst {
    let mut out = Worst::default();
    let wide = (4.0 * n.slab.h).min(1000.0);
    let strong = n.j.norms.concrete(n.slab.concrete);
    let rbt = strong.map_or(1.0, |c| c.rbt_mpa) * n.j.norms.sections().long;
    let combinations = || ends.strength.iter().zip(&ends.strength_long);
    // The means at the middles of the rectangles, for both ways.
    let mut cells: Vec<[Option<Mean>; 2]> = s.cells.iter().map(|_| [None, None]).collect();
    for way in [0, 1] {
        let all = runs(s, way);
        for (i, run) in all.iter().enumerate() {
            // The middle before this one, when no beam and no column is between them.
            let mut before: Option<usize> = None;
            for spot in &run.spots {
                let edge = (spot.at - run.along[0]).min(run.along[1] - spot.at);
                if n.laid.is_some() && edge < LIP {
                    before = None;
                    continue;
                }
                let Some(q) = Mean::new(n, &all, way, i, spot.at, wide) else {
                    continue;
                };
                for f in &ends.long {
                    let size = [1000.0, n.slab.h];
                    out.crack = out.crack.max(alone(&q, ends, f, |top, m| {
                        let steel = q.steel[usize::from(top)];
                        let bars = [steel, n.deep(top, way), n.p.d_mm as f64];
                        n.j.cracks(n.slab.concrete, size, bars, m * 1000.0)
                    }));
                }
                let Some(cell) = spot.cell else {
                    // A face, where the bars of this way are asked the most.
                    for (f, long) in combinations() {
                        let by = std::cell::Cell::new(out.by);
                        let used = alone(&q, ends, f, |top, m| {
                            let of = usize::from(top);
                            let used = m / n.takes(q.steel[of], n.deep(top, way), *long);
                            let mut now = by.get();
                            now[of][way] = now[of][way].max(used);
                            by.set(now);
                            used
                        });
                        out.by = by.get();
                        let across = (run.across[0] + run.across[1]) / 2.0;
                        let at = if way == 0 {
                            [spot.at, across]
                        } else {
                            [across, spot.at]
                        };
                        out.asked(used, at);
                    }
                    before = None;
                    continue;
                };
                if let Some(a) = before.and_then(|k: usize| cells[k][way].as_ref()) {
                    out.shear = out.shear.max(sheared(n, way, [a, &q], ends, rbt, presses));
                }
                cells[cell][way] = Some(q);
                before = Some(cell);
            }
        }
    }
    for c in cells {
        let [Some(x), Some(y)] = c else { continue };
        for (f, long) in combinations() {
            let f = std::slice::from_ref(f);
            let (mx, my) = (ends.under(f, &x.m), ends.under(f, &y.m));
            let twist = largest(ends.under(f, &x.t)).max(largest(ends.under(f, &y.t)));
            for (top, pull) in [(false, [mx.0, my.0]), (true, [-mx.1, -my.1])] {
                let able = [(0, &x.steel), (1, &y.steel)]
                    .map(|(w, s)| n.takes(s[usize::from(top)], n.deep(top, w), *long));
                out.asked(both_ways(able, pull, twist), [x.at, y.at]);
                for w in [0, 1] {
                    let own = &mut out.by[usize::from(top)][w];
                    *own = own.max(pull[w] / able[w]);
                }
            }
        }
    }
    out
}

/// How much of what a raft takes from what presses on it is used: round it, half of the depth
/// from its faces, in pieces of a centimetre. Where the way to an edge of the raft is no longer
/// than the side of the contour that lies along it, the contour open to that edge is tried too.
fn punched(p: &Pushes, h0: f64, rbt: f64, edges: [[f64; 2]; 2]) -> f64 {
    let half = [0usize, 1].map(|k| p.size[k] / 2.0 + h0 / 2.0);
    let mut worst = 0.0f64;
    for open in 0..16u32 {
        let left_out = |k: usize, s: usize| open >> (2 * k + s) & 1 == 1;
        let near = |k: usize, s: usize| edges[k][s] - half[k] <= half[1 - k];
        let sides = [(0, 0), (0, 1), (1, 0), (1, 1)];
        if sides.iter().any(|(k, s)| left_out(*k, *s) && !near(*k, *s))
            || (0..2).any(|k| left_out(k, 0) && left_out(k, 1))
        {
            continue;
        }
        // Its ends, from the middle of what presses.
        let end = |k: usize, s: usize| if left_out(k, s) { edges[k][s] } else { half[k] };
        if sides
            .iter()
            .any(|(k, s)| end(*k, *s) > edges[*k][*s] + 1e-6)
        {
            continue;
        }
        let mut pieces: Vec<([f64; 2], f64)> = Vec::new();
        for (k, s) in sides.into_iter().filter(|(k, s)| !left_out(*k, *s)) {
            let sign = if s == 0 { -1.0 } else { 1.0 };
            let (from, to) = (-end(1 - k, 0), end(1 - k, 1));
            let n = ((to - from) / 10.0).ceil().max(1.0) as u32;
            for i in 0..n {
                let v = from + (to - from) * (f64::from(i) + 0.5) / f64::from(n);
                let mut at = [0.0; 2];
                (at[k], at[1 - k]) = (sign * half[k], v);
                pieces.push((at, (to - from) / f64::from(n)));
            }
        }
        let long: f64 = pieces.iter().map(|q| q.1).sum();
        let mut asked = p.force / (long * h0);
        for k in 0..2 {
            let middle = pieces.iter().map(|q| q.0[k] * q.1).sum::<f64>() / long;
            let turns = pieces
                .iter()
                .map(|q| (q.0[k] - middle) * (q.0[k] - middle) * q.1);
            let far = pieces.iter().map(|q| (q.0[k] - middle).abs());
            let far = far.fold(0.0, f64::max);
            let whole: f64 = turns.sum::<f64>() * h0;
            // The force stands off the middle of an open contour.
            asked += (p.turns[k] + p.force * middle.abs()) * far / whole;
        }
        worst = worst.max(asked / rbt);
    }
    worst
}

fn pushes(j: &Judge, (forces, ends, roof): Loads, raft: &str) -> Vec<Pushes> {
    let mut out = Vec::new();
    let frame = &j.model.structure;
    let Some(r) = frame.footings.iter().find(|f| f.id.as_str() == raft) else {
        return out;
    };
    let axis = |id| {
        j.model
            .grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    let low = r.top_z_mm.0 - r.thickness_mm.map_or(0, |t| t.0);
    for c in &frame.columns {
        let (Some(x), Some(y), Some([b, h])) =
            (axis(&c.node.x), axis(&c.node.y), j.size(&c.section))
        else {
            continue;
        };
        let bar = forces.bars.iter().find(|q| q.id == c.id.as_str());
        let Some(bar) = bar.filter(|_| c.bottom_z_mm.0 <= r.top_z_mm.0) else {
            continue;
        };
        let foot = places(bar, ends, roof);
        let Some(acts) = foot.strength.first() else {
            continue;
        };
        let most = |of: &dyn Fn([f64; 2]) -> f64, n: bool, side: bool| {
            let all = acts.iter().map(|a| match (n, side) {
                (true, _) => of(a.n),
                (_, true) => of(a.side),
                _ => of(a.m),
            });
            all.fold(0.0f64, f64::max)
        };
        let either = |r: [f64; 2]| r[0].abs().max(r[1].abs());
        out.push(Pushes {
            id: c.id.to_string(),
            at: [x, y],
            size: if c.rotation_deg == 90 { [h, b] } else { [b, h] },
            force: most(&|r| r[1], true, false),
            turns: [most(&either, false, true), most(&either, false, false)],
            inside: 0.0,
            below: false,
        });
    }
    for id in &r.piles {
        let pile = frame.piles.iter().find(|q| &q.id == id);
        let of = forces.piles.iter().find(|q| &q.id == id);
        let (Some(q), Some(f)) = (pile, of) else {
            continue;
        };
        let Some(size) = j.size(&q.section) else {
            continue;
        };
        let up: Vec<f64> = f.up.iter().map(|v| v.0 * 1e3).collect();
        out.push(Pushes {
            id: id.to_string(),
            at: [q.x_mm.0 as f64, q.y_mm.0 as f64],
            size,
            force: ends.under(&ends.strength, &up).0,
            turns: [0.0; 2],
            inside: (q.head_z_mm.0 - low).max(0) as f64,
            below: true,
        });
    }
    out
}

/// From a point to the edges of a contour along X and along Y.
fn to_edges(contour: &[Xy], at: [f64; 2]) -> [[f64; 2]; 2] {
    let point = |q: &Xy| [q.0 .0 as f64, q.1 .0 as f64];
    [0usize, 1].map(|k| {
        let mut out = [f64::INFINITY; 2];
        for (i, a) in contour.iter().enumerate() {
            let (a, b) = (point(a), point(&contour[(i + 1) % contour.len()]));
            let (low, high) = (a[1 - k].min(b[1 - k]), a[1 - k].max(b[1 - k]));
            if low <= at[1 - k] && at[1 - k] < high {
                let part = (at[1 - k] - a[1 - k]) / (b[1 - k] - a[1 - k]);
                let way = a[k] + (b[k] - a[k]) * part - at[k];
                let s = usize::from(way >= 0.0);
                out[s] = out[s].min(way.abs());
            }
        }
        out
    })
}

/// The beams whose bars the upper net of a floor does not pass over: its bars along Y lie on
/// those of the beams along X, and its bars along X, under them, on those of the beams along Y.
fn on_beams(j: &Judge, p: &PlateBars, slab: &sikkatu_model::Slab) -> Vec<Issue> {
    let frame = &j.model.structure;
    let level = |id| j.model.levels.iter().find(|l| &l.id == id);
    let Some(top) = level(&slab.level).map(|l| slab.top(l).0) else {
        return Vec::new();
    };
    let deep = |layers: f64| p.over_mm.0 + layers * RIBS * p.d_mm as f64;
    let mut out = Vec::new();
    for l in &j.design.lines {
        let id = l.spans.first().map(|s| s.id.as_str());
        let beam = frame.beams.iter().find(|b| Some(b.id.as_str()) == id);
        let Some(beam) = beam.filter(|b| level(&b.level).is_some_and(|l| b.top(l).0 == top)) else {
            continue;
        };
        let bars = l.over_mm as f64 + j.design.steel.ties.d_mm as f64;
        let short = deep(if l.along_x { 1.0 } else { 2.0 }) - bars;
        if short > 1.0 {
            let id = slab.id.as_str();
            let text = texts().joint.replace("{other}", beam.id.as_str());
            let mut issue = broken(id, "joint", &text, 0.0, short);
            issue.ids.push(beam.id.to_string());
            out.push(issue);
        }
    }
    out
}

/// A slab of the project or a raft by its id.
fn slab_of<'a>(j: &'a Judge, id: &str) -> Option<Slab<'a>> {
    let frame = &j.model.structure;
    let slab = frame.slabs.iter().find(|s| s.id.as_str() == id);
    let raft = frame.footings.iter().find(|f| f.id.as_str() == id);
    let (h, material, contour) = match (slab, raft) {
        (Some(s), _) => (s.thickness_mm.0, &s.material, s.contour.as_slice()),
        (_, Some(f)) => (f.thickness_mm?.0, &f.material, f.contour.as_deref()?),
        _ => return None,
    };
    Some(Slab {
        h: h as f64,
        concrete: j.concrete(material)?,
        contour,
    })
}

/// How much of the strength of each slab of a plate is used with its nets as they are laid.
pub(crate) fn laid(
    j: &Judge,
    p: &PlateBars,
    laid: &Laid,
    forces: Option<(&Forces, &Ends)>,
) -> Vec<(String, f64, [f64; 2])> {
    let Some((f, ends)) = forces else {
        return Vec::new();
    };
    let of = |q: &sikkatu_model::design::SlabUsed| {
        let slab = slab_of(j, &q.id)?;
        let s = f.slabs.iter().find(|s| s.id == q.id)?;
        let nets = Nets {
            j,
            p,
            slab: &slab,
            laid: Some(laid),
        };
        let worst = bending(&nets, s, ends, &[]);
        Some((q.id.clone(), worst.strength, worst.at))
    };
    p.slabs.iter().filter_map(of).collect()
}

/// The nets of a floor, a flat roof or a raft against the rules for bars and the forces.
fn plate(j: &Judge, p: &PlateBars, loads: Option<Loads>) -> Vec<Issue> {
    let t = texts();
    let mut out = Vec::new();
    let frame = &j.model.structure;
    let r = j.details();
    let d = p.d_mm as f64;
    let first = p.slabs.first().map(|s| s.id.as_str());
    let first = frame.slabs.iter().find(|s| Some(s.id.as_str()) == first);
    out.extend(first.into_iter().flat_map(|s| on_beams(j, p, s)));
    for used in &p.slabs {
        let id = used.id.as_str();
        let Some(slab) = slab_of(j, id) else {
            continue;
        };
        let far = match slab.h <= r.far.thin_h_mm {
            true => r.far.thin_mm,
            false => (r.far.depths * slab.h).min(r.far.level_mm),
        };
        if p.step_mm as f64 > far {
            out.push(broken(id, "far", &t.far, p.step_mm as f64, far));
        }
        let half = if p.more.is_empty() { 1.0 } else { 2.0 };
        // Beside each other, between the two nets, each of two layers, and between bars of the two
        // that lie one way.
        let between = slab.h - p.under_mm.0 - p.over_mm.0 - 4.0 * RIBS * d;
        for (gap, least) in [
            (p.step_mm as f64 / half - d, r.gap.top.max(d)),
            (between, d),
            (between + RIBS * d, r.gap.top),
        ] {
            if gap < least {
                out.push(broken(id, "gap", &t.gap, gap, least));
            }
        }
        let nets = Nets {
            j,
            p,
            slab: &slab,
            laid: None,
        };
        let one = area(p.d_mm) * 1000.0 / p.step_mm as f64;
        let deepest = [false, true].map(|top| nets.deep(top, 0).min(nets.deep(top, 1)));
        let pct = one / (1000.0 * (slab.h - deepest[0].min(deepest[1]))) * 100.0;
        if pct < r.least.stocky_pct {
            out.push(broken(id, "least", &t.least, pct, r.least.stocky_pct));
        }
        let ground = if p.raft { r.cover.ground } else { r.cover.dry };
        for (has, needs) in [
            (p.under_mm.0, r.cover.over(ground, d, false)),
            (p.over_mm.0, r.cover.over(r.cover.dry, d, false)),
        ] {
            if has < needs {
                out.push(broken(id, "cover", &t.cover, has, needs));
            }
        }
        let Some((f, ends, roof)) = loads else {
            continue;
        };
        let Some(s) = f.slabs.iter().find(|s| s.id == id) else {
            continue;
        };
        let presses = match p.raft {
            true => pushes(j, (f, ends, roof), id),
            false => Vec::new(),
        };
        let worst = bending(&nets, s, ends, &presses);
        if worst.strength > 1.0 + APART {
            out.push(over(id, "strength", &t.strength, worst.strength));
        }
        if worst.crack > 1.0 + 2.0 * APART {
            out.push(over(id, "crack", &t.crack, worst.crack));
        }
        if worst.shear > 1.0 + APART {
            out.push(over(id, "shear", &t.shear, worst.shear));
        }
        let most = |of: fn(&NetUsed) -> f64| {
            let all = used.bottom.iter().chain(&used.top).map(of);
            all.fold(0.0, f64::max)
        };
        for (check, says, has, apart) in [
            (
                "strength",
                most(|u| u.used.0),
                worst.strength,
                net_more(worst.strength),
            ),
            (
                "crack",
                most(|u| u.crack.0),
                worst.crack,
                said_crack(most(|u| u.crack.0)),
            ),
            ("shear", used.shear.0, worst.shear, net_more(worst.shear)),
        ] {
            if has <= 1.0 + APART {
                out.extend(said(id, check, says, has, apart));
            }
        }
        // Of the four nets each: without what twists the slab, so that the design says no less.
        if worst.strength <= 1.0 + APART {
            let faces = [(&used.bottom, worst.by[0]), (&used.top, worst.by[1])];
            let ways = faces.into_iter().flat_map(|(says, has)| {
                let says = says.iter().map(|u| u.used.0);
                says.zip(has).collect::<Vec<_>>()
            });
            let ways: Vec<(f64, f64)> = ways.collect();
            let off = ways
                .iter()
                .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)));
            let more = off.filter(|_| !out.iter().any(|i: &Issue| i.ids == [id]));
            let more =
                more.and_then(|(says, has)| said(id, "strength", *says, *has, net_more(*has)));
            out.extend(more);
        }
        let rbt = j.norms.concrete(slab.concrete).map_or(1.0, |c| c.rbt_mpa);
        let rbt = rbt * j.norms.sections().long;
        let mut punch = 0.0f64;
        for x in &presses {
            let deep = (nets.deep(x.below, 0) + nets.deep(x.below, 1)) / 2.0;
            let h0 = slab.h - deep - x.inside;
            let used = punched(x, h0, rbt, to_edges(slab.contour, x.at));
            punch = punch.max(used);
            if used > 1.0 + APART {
                let mut one = over(id, "punch", &t.punch.replace("{other}", &x.id), used);
                one.ids.push(x.id.clone());
                out.push(one);
            }
        }
        if punch <= 1.0 + APART {
            let says = used.punched.iter().map(|p| p.used.0).fold(0.0, f64::max);
            out.extend(said(id, "punch", says, punch, SAID_MORE));
        }
    }
    out
}

/// The largest moment between two supports `long` apart of `q[0]` on the first `part` of the
/// way and `q[1]` on the rest.
fn between(q: [f64; 2], part: f64, long: f64) -> f64 {
    let rest = long - part;
    let first = (q[0] * part * (long - part / 2.0) + q[1] * rest * rest / 2.0) / long;
    let at = first / q[0];
    if at <= part {
        return first * at / 2.0;
    }
    let more = (first - q[0] * part) / q[1];
    first * (part + more) - q[0] * part * (part / 2.0 + more) - q[1] * more * more / 2.0
}

/// A flight with the landing it goes on in against its weight and those who walk there, a metre
/// of its width.
fn flight(j: &Judge, f: &FlightBars, ends: &Ends) -> Vec<Issue> {
    let model = j.model;
    let level = |id| {
        model
            .levels
            .iter()
            .find(|l| &l.id == id)
            .map(|l| l.elevation_mm.0)
    };
    let stair = model.arch.stairs.iter().find(|s| s.id == f.id);
    let Some((s, low, high)) = stair.and_then(|s| Some((s, level(&s.from)?, level(&s.to)?))) else {
        return Vec::new();
    };
    let Some(slab) = model.structure.slabs.first() else {
        return Vec::new();
    };
    let material = model.lib.materials.iter().find(|m| m.id == slab.material);
    let (Some(material), Some(concrete)) = (material, j.concrete(&slab.material)) else {
        return Vec::new();
    };
    let (rise, tread) = ((high - low) as f64, s.tread_mm.0 as f64);
    let step = rise / f64::from(s.risers.max(1));
    let size = |k: usize| match k {
        0 => (s.rect.max.0 .0 - s.rect.min.0 .0) as f64,
        _ => (s.rect.max.1 .0 - s.rect.min.1 .0) as f64,
    };
    let along_x = matches!(s.start_or_default(), StairStart::XMin | StairStart::XMax);
    // Between the middles of its supports, each as wide as a beam.
    let long = size(usize::from(!along_x)) + 200.0;
    let first = flights(s.kind, s.risers, high - low)
        .first()
        .copied()
        .unwrap_or(s.risers);
    let part = match s.kind {
        StairKind::UShape => f64::from(first.saturating_sub(1)) * tread + 100.0,
        StairKind::Straight => long,
    };
    let waist = STAIR_WAIST_MM as f64;
    let weighs = |mm: f64| material.density_kg_m3.0 * G * 1e-6 * mm + weights().stair.kpa();
    let own = [waist + step / 2.0, waist].map(weighs);
    let people = j.norms.floor_load(RoomKind::Stair).map_or(0.0, |q| q.q_kpa);
    let cases = &model.loads.cases;
    let factor = |factors: &Vec<f64>, nature: LoadNature, what: LoadWhat| -> f64 {
        let mine = cases
            .iter()
            .zip(factors)
            .filter(|(c, _)| c.nature == nature && c.loads.iter().any(|l| l.what() == what));
        mine.map(|(_, f)| *f).fold(0.0, f64::max)
    };
    let bends = |factors: &Vec<f64>| -> f64 {
        let fixed = factor(factors, LoadNature::Permanent, LoadWhat::Stair);
        let moving = factor(factors, LoadNature::Short, LoadWhat::People);
        between(
            own.map(|q| (q * fixed + people * moving) * 1e-3),
            part.min(long),
            long,
        )
    };
    let h = waist * tread / (step * step + tread * tread).sqrt();
    let deep = f.cover_mm as f64 + f.d_mm as f64 / 2.0;
    let steel = area(f.d_mm) * 1000.0 / f.step_mm as f64;
    let mut used = 0.0f64;
    let mut crack = 0.0f64;
    for (factors, long) in ends.strength.iter().zip(&ends.strength_long) {
        let Some(m) = j.made(concrete, *long, false) else {
            continue;
        };
        let pull = m.rs * steel / 1000.0;
        used = used.max(bends(factors) / (pull * (h - deep - pull / m.rb / 2.0)));
    }
    for factors in &ends.long {
        let bars = [steel, deep, f.d_mm as f64];
        crack = crack.max(j.cracks(concrete, [1000.0, h], bars, bends(factors) * 1000.0));
    }
    let t = texts();
    let mut out = Vec::new();
    if used > 1.0 + APART {
        out.push(over(f.id.as_str(), "strength", &t.strength, used));
    }
    if crack > 1.0 + 2.0 * APART {
        out.push(over(f.id.as_str(), "crack", &t.crack, crack));
    }
    if used.max(crack) <= 1.0 + APART {
        let id = f.id.as_str();
        out.extend(said(id, "strength", f.used.0, used, SAID));
        out.extend(said(id, "crack", f.crack.0, crack, said_crack(f.crack.0)));
    }
    out
}

/// All the slabs, the raft and the flights of a house.
pub(crate) fn slabs(j: &Judge, loads: Option<Loads>) -> Vec<Issue> {
    let mut out = Vec::new();
    for p in &j.design.plates {
        out.extend(plate(j, p, loads));
    }
    if let Some((_, ends, _)) = loads {
        for f in &j.design.flights {
            out.extend(flight(j, f, ends));
        }
    }
    out
}
