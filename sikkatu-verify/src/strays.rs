// SPDX-License-Identifier: AGPL-3.0-or-later
//! How far from their places the piles of a cap may stand (PR 5.2), a part of the check
//! `design` ([`crate::design`]). It shares no code with the choice of the bars, which says how
//! far (`off_mm`).
//!
//! When all the piles of a cap stand aside its load turns it. Cut the column off right over the
//! cap: what the piles do not take back, those of one side pressing more and those of the other
//! less, goes up through the foot of the column. Cut the joint out over it: the same goes into
//! the grade beams, pulled at the top on one side of the column and at the bottom on the other,
//! and into the column over them. Of all these no more is counted than the bars at their faces
//! hold, and of the thrust no more than the least there is.

use sikkatu_model::results::Forces;
use sikkatu_model::{Footing, FootingKind, GrdId};
use sikkatu_norms::ends::Ends;

use crate::caps::Cap;
use crate::design::{area, places, Face, Judge, Made, Places};

type P2 = [f64; 2];

/// The moment a rectangle holds by the bars of the face that is pulled, so much steel and its
/// middle so far from the face, and by those of the other face: they are pressed, or pulled as
/// well where only a little of the concrete is pressed.
fn by_face([steel, a]: P2, [more, deep]: P2, [b, h]: P2, made: &Made) -> f64 {
    let other = |x: f64| {
        let strain = made.edge * (0.8 * deep / x.max(1.0) - 1.0);
        more * (made.es * strain).clamp(-made.rsc, made.rs)
    };
    let (mut low, mut high) = (0.0, h);
    for _ in 0..40 {
        let x = (low + high) / 2.0;
        match made.rb * b * x < steel * made.rs + other(x) {
            true => low = x,
            false => high = x,
        }
    }
    let x = (low + high) / 2.0;
    (steel * made.rs * (h - a - x / 2.0) + other(x) * (deep - x / 2.0)).max(0.0)
}

/// What the grade beams beside a column hold along the axis `k`, on its lower and on its higher
/// side: pulled at the top, and at the bottom while they carry their loads; each holds `more`
/// times what is reckoned.
fn beams(
    j: &Judge,
    cap: &Cap,
    (k, more): (usize, f64),
    of: &dyn Fn(&str) -> Option<Places>,
) -> [[f64; 2]; 2] {
    let mut out = [[0.0f64; 2]; 2];
    let s = &j.model.structure;
    let axis = |id: &GrdId| {
        let g = j.model.grid.iter().find(|g| &g.id == id);
        g.map_or(0, |g| g.pos_mm.0)
    };
    let grade = |f: &&Footing| f.kind == FootingKind::GradeBeam;
    for f in s.footings.iter().filter(grade) {
        let (Some(a), Some(b), Some(section)) = (&f.a, &f.b, &f.section) else {
            continue;
        };
        let here = &cap.column.node;
        let there = match (a == here, b == here) {
            (true, _) => b,
            (_, true) => a,
            _ => continue,
        };
        let way = |n: &sikkatu_model::Node| [axis(&n.x), axis(&n.y)][k];
        let to = way(there) - way(here);
        let line = j.design.lines.iter().find_map(|l| {
            let i = l.spans.iter().position(|q| q.id == f.id.as_str())?;
            Some((l, i))
        });
        let (Some((l, i)), Some(size), Some(made)) = (
            line.filter(|_| to != 0),
            j.size(section),
            j.concrete(&f.material).and_then(|c| j.made(c, true, false)),
        ) else {
            continue;
        };
        // A beam that begins at the column lies on its higher side.
        let (side, end) = if to > 0 { (1, 0) } else { (0, 1) };
        let top = Face {
            corner: l.top_d_mm,
            more: l.supports[i + end].more,
            over: l.over_mm as f64,
            row: l.row_mm as f64,
        };
        let Ok(top) = top.rows(size[0], l.beside_mm as f64, j.tie(), 0.0) else {
            continue;
        };
        let d = l.bottom_d_mm as f64;
        let a = l.under_mm as f64 + j.tie() + d / 2.0;
        let corners = 2.0 * area(l.bottom_d_mm);
        let between = l.spans[i]
            .more
            .map_or(0.0, |m| f64::from(m.n) * area(m.d_mm));
        // At the last support the bottom bars have the width of the column to hold in.
        let last = i + end == 0 || i + end == l.spans.len();
        let concrete = j.concrete(&f.material).and_then(|c| j.norms.concrete(c));
        let whole = concrete.map_or(f64::INFINITY, |c| {
            made.rs * d / (4.0 * j.details().bond.ribbed * c.rbt_mpa)
        });
        let held = match last {
            true => ((cap.sides[k] - l.beside_mm as f64 - j.tie()) / whole).clamp(0.0, 1.0),
            false => 1.0,
        };
        let (over, under) = ([top.steel, top.a], [corners * held, a]);
        out[side][0] += more * by_face(over, under, size, &made);
        let near = more * by_face(under, over, size, &made);
        // What the loads of the span leave of its bottom: a moment that pulls the bottom at
        // this end adds a half of itself in the middle.
        let (mut sag, mut hog) = (0.0f64, 0.0f64);
        if let Some(p) = of(f.id.as_str()) {
            let middle = (p.at[0] + p.at[p.at.len() - 1]) / 2.0;
            for (x, acts) in p.at.iter().zip(&p.strength) {
                for a in acts {
                    sag = sag.max(a.m[1]);
                    if (*x < middle) == (end == 0) {
                        hog = hog.max(-a.m[0]);
                    }
                }
            }
        }
        let over = [2.0 * area(l.top_d_mm), top.a];
        let middle = by_face([corners + between, a], over, size, &made);
        let left = 2.0 * (more * middle - sag) - hog;
        out[side][1] += near.min(left).max(0.0);
    }
    out
}

/// What the piles of a cap turn back along the axis `k` to its lower and to its higher side:
/// they press by how far each is from the middle, none more than a tenth over what it may and
/// none less than nothing.
fn couple(j: &Judge, cap: &Cap, k: usize, (up, full): (&[f64], f64)) -> [f64; 2] {
    let all: f64 = up.iter().sum();
    let middle = cap.piles.iter().map(|q| q.at[k]).sum::<f64>() / cap.piles.len() as f64;
    let times = all / full.max(1.0);
    let far: f64 = cap
        .piles
        .iter()
        .map(|q| (q.at[k] - middle) * (q.at[k] - middle))
        .sum();
    [-1.0, 1.0].map(|sign| {
        let left = cap.piles.iter().zip(up).filter_map(|(q, up)| {
            let x = sign * (q.at[k] - middle);
            let allow = j
                .model
                .structure
                .piles
                .iter()
                .find(|p| p.id == q.id)
                .and_then(|p| p.allow_kn);
            let most = allow.map_or(*up, |a| 1.1 * a.0 * 1e3 * times);
            match x {
                x if x > 1.0 => Some((most - up) / x),
                x if x < -1.0 => Some(up / -x),
                _ => None,
            }
        });
        let least = left.fold(f64::INFINITY, f64::min);
        if least.is_finite() {
            (least * far).max(0.0)
        } else {
            0.0
        }
    })
}

/// The moment a column holds about its middle: `bars` of steel at each of two faces, `edge` from
/// them, and `inner` between these, which is pulled as far as the pressed concrete lets it.
fn by_bars([bars, inner]: [f64; 2], edge: f64, [b, h]: [f64; 2], thrust: f64, made: &Made) -> f64 {
    // How deep the pressed concrete is that balances the thrust and what is pulled in the middle.
    let pull = |x: f64| {
        let strain = made.edge * (0.4 * h / x.max(1.0) - 1.0);
        inner * (made.es * strain).clamp(-made.rsc, made.rs)
    };
    let (mut low, mut high) = (0.0, h);
    for _ in 0..40 {
        let x = (low + high) / 2.0;
        match made.rb * b * x < thrust + pull(x) {
            true => low = x,
            false => high = x,
        }
    }
    let x = (low + high) / 2.0;
    bars * made.rs * (h - 2.0 * edge) + (made.rb * b * x * (h - x) / 2.0).max(0.0)
}

/// How far from their places all the piles of a cap may stand to one side, mm, when the parts
/// hold `more` times what is reckoned here.
pub(crate) fn strays(j: &Judge, cap: &Cap, (f, ends): (&Forces, &Ends), more: f64) -> Option<f64> {
    let of = |id: &str| -> Option<Places> {
        let bar = f.bars.iter().find(|b| b.id == id)?;
        Some(places(bar, ends)).filter(|p| !p.at.is_empty())
    };
    let bars = j.design.columns.iter().find(|b| b.id == cap.column.id)?;
    let made = j.made(j.concrete(&cap.column.material)?, true, true)?;
    let edge = bars.cover_mm as f64 + j.tie() + bars.bars.d_mm as f64 / 2.0;
    let at_face = bars.bars.n / 4 + 1;
    let inner = bars.bars.n.saturating_sub(2 * at_face);
    let steel = [at_face, inner].map(|n| f64::from(n) * area(bars.bars.d_mm));
    let p = of(cap.column.id.as_str())?;
    // Of the combinations for strength the one with the most on the piles, and all the loads
    // without factors.
    let under = |c: &[Vec<f64>]| -> Vec<f64> {
        let up = |q: &crate::caps::Foot| ends.under(c, &q.up).0;
        cap.piles.iter().map(up).collect()
    };
    let sum = |v: &Vec<f64>| v.iter().sum::<f64>();
    let most = ends
        .strength
        .iter()
        .map(|c| under(std::slice::from_ref(c)))
        .max_by(|a, b| sum(a).total_cmp(&sum(b)))?;
    let (n, full) = (sum(&most), sum(&under(&ends.full)));
    let foot = cap.column.bottom_z_mm.0;
    let grade = j.model.structure.footings.iter().filter(|f| {
        let here = Some(&cap.column.node);
        f.kind == FootingKind::GradeBeam && (f.a.as_ref() == here || f.b.as_ref() == here)
    });
    let top = grade.map(|f| f.top_z_mm.0 - foot).max().unwrap_or(0) as f64;
    // The column at a place along the axis `k`: the moment it has, and how much more it holds
    // under the combination that leaves it the least.
    let column = |i: usize, k: usize| -> [f64; 2] {
        let size = [cap.sides[1 - k], cap.sides[k]];
        let mut out = [0.0, f64::INFINITY];
        for a in &p.strength[i] {
            let holds = more * by_bars(steel, edge, size, a.n[0].max(0.0), &made);
            let m = if k == 0 { a.side } else { a.m };
            let has = m[0].abs().max(m[1].abs());
            out = [out[0].max(has), out[1].min(holds - has)];
        }
        out
    };
    let over = p.at.iter().position(|x| *x >= top - 1.0)?;
    let mut least = f64::INFINITY;
    for k in [0usize, 1] {
        let beams = beams(j, cap, (k, more), &of);
        let piles = couple(j, cap, k, (&most, full));
        let [brings, foot] = column(0, k);
        let above = column(over, k)[1].max(0.0);
        for side in [0usize, 1] {
            let joint = beams[side][0] + beams[1 - side][1] + above - brings;
            let holds = foot.min(joint) + piles[0].min(piles[1]);
            least = least.min(holds.max(0.0) / n.max(1.0));
        }
    }
    Some(least)
}
