// SPDX-License-Identifier: AGPL-3.0-or-later
//! What piles that stand aside of their places bring to the frame (PR 5.2).
//!
//! No pile goes down quite where it was drawn. The weight on its cap then turns the cap; what
//! the piles of a group do not take back, some of them pressing more and some less, goes into
//! the grade beams that meet there and into the column between them, to each by how stiff it
//! is. The frame is reinforced for that from the beginning, for one cap after another: its piles
//! stray as far as its basket still covers them, each its own way, so that the middle of a group
//! strays less than one of them. A builder who has driven them no worse than that has nothing to
//! change and nobody to ask. Should all of them stray to one side, the parts hand over to each
//! other what one of them does not hold ([`crate::caps::CapHeld::off`]); where that is not
//! enough, the frame is reinforced for that as well (`one_way`).

use sikkatu_model::{FootingKind, GrdId, Project};
use sikkatu_norms::NormPackage;

use crate::acts::{Acts, Place, Range, Run};
use crate::caps::Cap;

/// A part of the frame that a cap turns: its run, the place there where the moment comes in and
/// how far from it the part goes on, with a sign.
struct Turned<'a> {
    id: &'a str,
    from: f64,
    long: f64,
    /// How stiff it is against being turned, N·mm.
    stiff: f64,
}

/// The forces of `acts` with what each of `caps` brings when all its piles stand `share` of the
/// way its basket lets them, along X or along Y: each its own way, or those of `one_way` all to
/// the same side.
pub fn aside(
    p: &Project,
    acts: &Acts,
    caps: &[Cap],
    norms: &dyn NormPackage,
    share: f64,
    one_way: &[bool],
) -> Acts {
    let mut runs = acts.runs.clone();
    for (cap, together) in caps.iter().zip(one_way) {
        // Each its own way, the middle of `n` of them strays so many roots of `n` less.
        let many = if *together { 1 } else { cap.piles.len() };
        let e = share * cap.room(norms.details().cover.ground) / (many as f64).sqrt();
        for k in [0usize, 1] {
            turn(p, acts, cap, norms, (k, e), &mut runs);
        }
    }
    Acts {
        runs,
        ends: acts.ends.clone(),
    }
}

/// The third power without the rounding of the platform.
fn cube(v: f64) -> f64 {
    v * v * v
}

fn wider(r: &mut Range, was: Range, by: f64) {
    *r = [r[0].min(was[0] - by), r[1].max(was[1] + by)];
}

/// One cap whose load stands `e` aside along the axis `k`.
fn turn(
    p: &Project,
    acts: &Acts,
    cap: &Cap,
    norms: &dyn NormPackage,
    (k, e): (usize, f64),
    runs: &mut [Run],
) {
    let s = &p.structure;
    let column = &s.columns[cap.post];
    let axis = |id: &GrdId| {
        let g = p.grid.iter().find(|g| &g.id == id);
        g.map_or(0.0, |g| g.pos_mm.0 as f64)
    };
    let stiffness = &norms.analysis().forces;
    let modulus = |id: &sikkatu_model::MatId| {
        let m = p.lib.materials.iter().find(|m| &m.id == id);
        m.and_then(|m| norms.concrete(&m.norm_class))
            .map_or(0.0, |c| c.eb_mpa)
    };
    let foot = column.bottom_z_mm.0 as f64;
    let mut parts: Vec<Turned> = Vec::new();
    let mut top = 0.0f64;
    for f in s
        .footings
        .iter()
        .filter(|f| f.kind == FootingKind::GradeBeam)
    {
        let (Some(a), Some(b), Some(section)) = (&f.a, &f.b, &f.section) else {
            continue;
        };
        let (here, there) = match (&column.node == a, &column.node == b) {
            (true, _) => (a, b),
            (_, true) => (b, a),
            _ => continue,
        };
        // Along X the nodes have one place along Y.
        let along = if a.y == b.y { 0 } else { 1 };
        let section = p.lib.sections.iter().find(|s| &s.id == section);
        let Some(q) = section.filter(|_| along == k) else {
            continue;
        };
        let at = |n: &sikkatu_model::Node| axis(if k == 0 { &n.x } else { &n.y });
        let long = (at(there) - at(here)).abs();
        let i = q.b_mm.0 as f64 * cube(q.h_mm.0 as f64) / 12.0;
        top = top.max(f.top_z_mm.0 as f64 - foot);
        parts.push(Turned {
            id: f.id.as_str(),
            from: if at(here) < at(there) { 0.0 } else { long },
            long,
            stiff: 4.0 * stiffness.level * modulus(&f.material) * i / long.max(1.0),
        });
    }
    // The column over the beams, up to those of the next storey.
    let run = acts.of(column.id.as_str());
    let over = run.and_then(|r| r.free.iter().find(|f| f[0] >= top - 1.0));
    if let Some(free) = over {
        let [across, along] = [cap.column[1 - k], cap.column[k]];
        let long = free[1] - top;
        let i = across * cube(along) / 12.0;
        parts.push(Turned {
            id: column.id.as_str(),
            from: top,
            long,
            stiff: 4.0 * stiffness.upright * modulus(&column.material) * i / long.max(1.0),
        });
    }
    let of_pile = |q: &crate::caps::Foot| {
        let k_v = s.piles.iter().find(|x| &x.id == q.id);
        k_v.map_or(0.0, |x| x.k_v_kn_per_mm.value.0) * 1e3 * q.at[k] * q.at[k]
    };
    let piles: f64 = cap.piles.iter().map(of_pile).sum();
    let all = piles + parts.iter().map(|t| t.stiff).sum::<f64>();
    if all <= 0.0 || e <= 0.0 {
        return;
    }
    let up = |c: usize| {
        let of = cap.piles.iter().filter_map(|q| q.up.get(c));
        of.sum::<f64>().max(0.0)
    };
    for t in &parts {
        let (Some(was), Some(run)) = (acts.of(t.id), runs.iter_mut().find(|r| r.id == t.id)) else {
            continue;
        };
        let upright = t.id == column.id.as_str();
        for (q, was) in run.places.iter_mut().zip(&was.places) {
            let far = if t.from > 0.0 && !upright {
                t.from - was.at
            } else {
                was.at - t.from
            };
            // A half of the moment at the near end comes out at the far one, the other way.
            let (part, beam) = match (upright, far < 0.0) {
                (true, true) => ((all - piles) / all, 0.0),
                _ => {
                    let own = t.stiff / all;
                    let bends = (1.0 - 1.5 * far / t.long).abs().min(1.0);
                    (
                        own * if far <= t.long { bends } else { 0.0 },
                        if far <= t.long {
                            own * 1.5 / t.long
                        } else {
                            0.0
                        },
                    )
                }
            };
            widen(q, was, |c| up(c) * e, (part, beam), upright && k == 0);
        }
    }
}

/// Widens the moments of a place by `part` of what the cap brings and its shear forces by
/// `sheared`, under each combination for strength. When the wind lifts the roof the piles have
/// less to bear than under any of them, and what they bring then is not asked for.
fn widen(
    q: &mut Place,
    was: &Place,
    brings: impl Fn(usize) -> f64,
    (part, sheared): (f64, f64),
    side: bool,
) {
    for (c, (a, was)) in q.strength.iter_mut().zip(&was.strength).enumerate() {
        let all = brings(c);
        if side {
            wider(&mut a.side, was.side, all * part);
            wider(&mut a.v_side, was.v_side, all * sheared);
        } else {
            wider(&mut a.m, was.m, all * part);
            wider(&mut a.v, was.v, all * sheared);
        }
    }
}
