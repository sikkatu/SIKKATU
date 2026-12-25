// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shear forces of a raft (PR 5.2). A slab has no stirrups: its concrete alone carries the
//! shear across it, more of it near what presses on the slab, where an inclined crack has no
//! room, and least of all three depths away and further.
//!
//! The analysis gives moments, and a shear force is how fast they change: along the bars the
//! bending one, and across them the twisting one.

use sikkatu_model::results::SlabForces;
use sikkatu_model::Real;
use sikkatu_norms::ends::Ends;

use crate::punch::Press;

/// The shear force across a line of a slab as wide as the bars that help one another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// The largest under the loads for strength, N by the millimetre.
    pub force: f64,
    /// How far the face of what presses on the slab is, mm.
    pub far: f64,
}

/// The shear forces of a slab between its rectangles, each the mean over `wide`: of all lines
/// equally far from what presses on it the largest one.
pub fn cuts(s: &SlabForces, ends: &Ends, wide: f64, presses: &[Press]) -> Vec<Cut> {
    let middle = |lines: &[Real], i: u32| (lines[i as usize].0 + lines[i as usize + 1].0) / 2.0;
    let of = |cell: [u32; 2]| s.cells.binary_search(&cell).ok();
    let sorted = s.cells.windows(2).all(|w| w[0] < w[1]);
    let find = |cell: [u32; 2]| -> Option<usize> {
        match sorted {
            true => of(cell),
            false => s.cells.iter().position(|c| *c == cell),
        }
    };
    let free = |k: usize| s.over.binary_search(&(k as u32)).is_err();
    let mut out: Vec<Cut> = Vec::new();
    for way in [0usize, 1] {
        let across = 1 - way;
        let lines = [&s.x_mm, &s.y_mm];
        let bending = [&s.x, &s.y][way];
        let on = |c: [u32; 2], k: usize| -> [u32; 2] {
            let mut c = c;
            c[k] += 1;
            c
        };
        // How the twisting moment changes across the bars at a rectangle, by the rows.
        let twist = |k: usize| -> Vec<f64> {
            let c = s.cells[k];
            let before = c[across].checked_sub(1).and_then(|v| {
                let mut b = c;
                b[across] = v;
                find(b)
            });
            let (a, b) = (before.unwrap_or(k), find(on(c, across)).unwrap_or(k));
            let at = |k: usize| middle(lines[across], s.cells[k][across]);
            let long = at(b) - at(a);
            s.xy.iter()
                .map(|r| {
                    if long > 0.0 {
                        (r[b].0 - r[a].0) / long
                    } else {
                        0.0
                    }
                })
                .collect()
        };
        // Of every two neighbours along the bars: the line between them, the middle of the two
        // across the bars, their width and the force by the rows.
        struct Line {
            number: u32,
            at: f64,
            across: f64,
            width: f64,
            force: Vec<f64>,
        }
        let mut all: Vec<Line> = Vec::new();
        for (k, c) in s.cells.iter().enumerate() {
            let Some(next) = find(on(*c, way)).filter(|n| free(k) && free(*n)) else {
                continue;
            };
            let long = middle(lines[way], c[way] + 1) - middle(lines[way], c[way]);
            let (a, b) = (twist(k), twist(next));
            let force = bending
                .iter()
                .enumerate()
                .map(|(r, m)| ((m[next].0 - m[k].0) / long + (a[r] + b[r]) / 2.0) * 1e3);
            all.push(Line {
                number: c[way] + 1,
                at: lines[way][c[way] as usize + 1].0,
                across: middle(lines[across], c[across]),
                width: lines[across][c[across] as usize + 1].0
                    - lines[across][c[across] as usize].0,
                force: force.collect(),
            });
        }
        for l in &all {
            let near = all.iter().filter(|o| {
                o.number == l.number && (o.across - l.across).abs() <= wide / 2.0 + 1.0
            });
            let near: Vec<&Line> = near.collect();
            let width: f64 = near.iter().map(|o| o.width).sum();
            let force: Vec<f64> = (0..l.force.len())
                .map(|r| near.iter().map(|o| o.force[r] * o.width).sum::<f64>() / width)
                .collect();
            let (most, least) = ends.under(&ends.strength, &force);
            let reach = [l.across - width / 2.0, l.across + width / 2.0];
            let far = presses.iter().filter_map(|p| {
                let half = p.size.map(|v| v / 2.0);
                let beside = p.at[across] + half[across] < reach[0]
                    || p.at[across] - half[across] > reach[1];
                (!beside).then(|| ((p.at[way] - l.at).abs() - half[way]).max(0.0))
            });
            let one = Cut {
                force: most.max(-least),
                far: far.fold(f64::INFINITY, f64::min),
            };
            match out.iter_mut().find(|o| o.far == one.far) {
                Some(o) => o.force = o.force.max(one.force),
                None => out.push(one),
            }
        }
    }
    out
}
