// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the roof of a house does to the frame under it (PR 5.4): the forces of every foot of its
//! rafters and hips, case by case, go into the scheme of the whole house, and the ends of what
//! comes of them under the combinations of the roof are told for every column and beam.
//!
//! A foot stands on the top of a beam, and the forces of a beam are those of its axis: so what
//! pushes at the top bends it sideways and twists it as well. The pushes of two walls are there
//! together, as the roof has them: only what the wind adds is not in balance, and that goes
//! through the columns down.
//!
//! What a roof weighs is in the loads of the house already. Its own forces up and down count only
//! where the wind lifts it: then they are all there is of it.

use sikkatu_model::brought::{Brought, BroughtBar, Ranges, BROUGHT_FORMAT, BROUGHT_VERSION};
use sikkatu_model::rafters::{Brings, RoofFrame, Together};
use sikkatu_model::results::Forces;
use sikkatu_model::{content_hash, Project, Real};
use sikkatu_norms::NormPackage;

use crate::house::{House, Run, RunKind, Unfit};
use crate::scheme::{cross, Put, V3};
use crate::statics::{Solved, Structure};

/// How far over the top of its beam a foot may be: on a shoe or on a plate, mm.
const OVER_MM: f64 = 600.0;
/// How far beyond the end of a beam or beside it a foot may stand, mm.
const BESIDE_MM: f64 = 60.0;
const BEYOND_MM: f64 = 300.0;
/// Less than this, kN or kN·m, is nothing.
const NOTHING: f64 = 0.02;

/// Where a foot stands on the frame: the beam under it and how far along it.
struct Stands<'h> {
    run: &'h Run,
    /// The bar of the run, by its place in it, and how far from the first joint of that.
    bar: usize,
    at: f64,
    /// From the axis of the beam there to the foot.
    arm: V3,
}

/// The beam under a foot: the one with its top nearest below it, the nearest beside it.
fn under<'h>(house: &'h House, foot: V3) -> Option<Stands<'h>> {
    let mut best: Option<(f64, f64, Stands)> = None;
    for run in &house.runs {
        let RunKind::Beam {
            along_x,
            grade: false,
        } = run.kind
        else {
            continue;
        };
        let start = house.scheme.joints[*run.joints.first()?];
        let (k, across) = if along_x { (0, 1) } else { (1, 0) };
        let (t, off) = (foot[k] - run.start, foot[across] - start[across]);
        let over = foot[2] - start[2];
        let long = run.length();
        let here = off.abs() <= run.size[0] / 2.0 + BESIDE_MM
            && (-BEYOND_MM..=long + BEYOND_MM).contains(&t)
            && (-1.0..=OVER_MM).contains(&over);
        if !here
            || best
                .as_ref()
                .is_some_and(|b| (b.0, b.1) <= (over, off.abs()))
        {
            continue;
        }
        let on = t.clamp(0.0, long);
        let last = run.at.len() - 1;
        let bar = run.at.partition_point(|a| *a <= on).clamp(1, last) - 1;
        let mut arm = [0.0, 0.0, over + run.size[1] / 2.0];
        (arm[k], arm[across]) = (t - on, off);
        let stands = Stands {
            run,
            bar,
            at: on - run.at[bar],
            arm,
        };
        best = Some((over, off.abs(), stands));
    }
    best.map(|b| b.2)
}

impl Stands<'_> {
    /// The force `f`, N, of the foot as loads of the frame: at its place on the beam, with what it
    /// turns there, at the two joints next to it by how near they are.
    fn put(&self, f: V3, out: &mut Vec<Put>) {
        if f == [0.0; 3] {
            return;
        }
        out.push(Put::BarPoint {
            bar: self.run.first + self.bar,
            at: self.at,
            f,
        });
        let turn = cross(self.arm, f);
        let long = self.run.at[self.bar + 1] - self.run.at[self.bar];
        let far = self.at / long;
        for (joint, part) in [(self.bar, 1.0 - far), (self.bar + 1, far)] {
            out.push(Put::Joint {
                joint: self.run.joints[joint],
                f: [0.0; 3],
                m: turn.map(|m| m * part),
            });
        }
    }
}

/// A place of a bar in its forces: in which bar of its run and how far along that. A place where
/// the two sides of a joint do not differ in the analysis may have two sides here: the middle of
/// them is told.
fn sides(run: &Run, at: &[Real], k: usize) -> Vec<(usize, f64)> {
    const SAME: f64 = 0.06;
    let x = at[k].0;
    let last = run.at.len() - 1;
    let joint = run.at.iter().position(|a| (a - x).abs() <= SAME);
    let Some(j) = joint else {
        let bar = run.at.partition_point(|a| *a <= x).clamp(1, last) - 1;
        return vec![(bar, x - run.at[bar])];
    };
    let before = j.checked_sub(1).map(|i| (i, run.at[j] - run.at[i]));
    let after = (j < last).then_some((j, 0.0));
    // The first of the two numbers of a place is the side before it.
    if at.get(k + 1) == Some(&at[k]) {
        return before.or(after).into_iter().collect();
    }
    if k > 0 && at[k - 1] == at[k] {
        return after.or(before).into_iter().collect();
    }
    before.into_iter().chain(after).collect()
}

/// The six forces of a place, by cases, N and N·mm.
type ByCase = Vec<[f64; 6]>;

/// The forces of each place of a run under each solved case.
fn along(structure: &Structure, solved: &[Solved], run: &Run, at: &[Real]) -> Vec<ByCase> {
    let of = |k: usize| -> ByCase {
        let sides = sides(run, at, k);
        let one = |s: &Solved| {
            let mut out = [0.0; 6];
            for (bar, x) in &sides {
                let here = structure.section(s, run.first + bar, *x).parts();
                for (to, v) in out.iter_mut().zip(here) {
                    *to += v / sides.len() as f64;
                }
            }
            out
        };
        solved.iter().map(one).collect()
    };
    (0..at.len()).map(of).collect()
}

/// The ends of what `sums` make of the cases of each place; nought among them when `or_none`.
fn ends(places: &[ByCase], sums: &[Vec<(usize, f64)>], or_none: bool) -> Ranges {
    const UNITS: [f64; 6] = [1e3, 1e3, 1e3, 1e6, 1e6, 1e6];
    let round = |v: f64| Real((v * 100.0).round() / 100.0 + 0.0);
    let of = |k: usize| -> Vec<[Real; 2]> {
        let one = |cases: &ByCase| {
            let of = |sum: &Vec<(usize, f64)>| -> f64 {
                sum.iter().map(|(c, f)| cases[*c][k] * f).sum::<f64>() / UNITS[k]
            };
            let first = match or_none {
                true => [0.0; 2],
                false => [f64::INFINITY, f64::NEG_INFINITY],
            };
            let ends = sums.iter().map(of);
            let [a, b] = ends.fold(first, |[a, b], v| [a.min(v), b.max(v)]);
            [a, b].map(|v| round(if v.is_finite() { v } else { 0.0 }))
        };
        places.iter().map(one).collect()
    };
    Ranges {
        n: of(0),
        vy: of(1),
        vz: of(2),
        t: of(3),
        my: of(4),
        mz: of(5),
    }
}

fn reaches(r: &Ranges) -> bool {
    let all = [&r.n, &r.vy, &r.vz, &r.t, &r.my, &r.mz];
    let mut all = all.into_iter().flatten().flatten();
    all.any(|v| v.0.abs() > NOTHING)
}

/// What `roof` does to the house `p`, at the places its bars have in `forces`. None when it does
/// not say what it brings: it was worked out before it did.
pub fn brought(
    p: &Project,
    norms: &dyn NormPackage,
    roof: &RoofFrame,
    forces: &Forces,
) -> Result<Option<Brought>, Unfit> {
    let Brings { cases, sums } = &roof.brings;
    if sums.is_empty() {
        return Ok(None);
    }
    let house = House::new(p, norms, &norms.analysis().forces, 1)?;
    let mut lost = Vec::new();
    let mut stands = Vec::new();
    for foot in &roof.feet {
        let at = foot.at.map(|v| v as f64);
        match under(&house, at) {
            Some(s) => stands.push(s),
            None => lost.push(format!("{} {:?}", roof.roof, foot.at)),
        }
    }
    if !lost.is_empty() {
        return Err(Unfit::Lost(lost));
    }
    let structure =
        Structure::new(&house.scheme).map_err(|e| Unfit::Loose(house.part_at(e.joint)))?;
    let lifted = |case: usize| {
        let of = |s: &Together| s.lifts && s.parts.iter().any(|p| p.0 == case);
        sums.iter().any(of)
    };
    // What each case does sideways, and for those that come when the wind lifts the roof all of it.
    let solve = |only_level: bool| -> Vec<Solved> {
        let of = |(case, feet): (usize, &Vec<[f64; 3]>)| {
            let mut puts = Vec::new();
            for (s, f) in stands.iter().zip(feet) {
                let [x, y, z] = f.map(|v| v * 1e3);
                let up = if only_level { 0.0 } else { z };
                if only_level || lifted(case) {
                    s.put([x, y, up], &mut puts);
                }
            }
            structure.solve(&puts)
        };
        cases.iter().enumerate().map(of).collect()
    };
    let (level, whole) = (solve(true), solve(false));
    let of = |which: &dyn Fn(&Together) -> bool, plain: bool| -> Vec<Vec<(usize, f64)>> {
        let factor = |f: f64| if plain { f.min(1.0) } else { f };
        let parts = |s: &Together| s.parts.iter().map(|(c, f)| (*c, factor(*f))).collect();
        sums.iter().filter(|s| which(s)).map(parts).collect()
    };
    let (rests, lasts) = (|s: &Together| !s.lifts, |s: &Together| s.lasts);
    // What the roof itself weighs is taken by it, and so is the rest.
    let light = sums.iter().filter(|s| s.lifts).flat_map(|s| &s.parts);
    let least = light.fold(1.0f64, |a, p| a.min(p.1));
    let mut bars = Vec::new();
    for f in &forces.bars {
        let Some(run) = house.runs.iter().find(|r| r.id == f.id) else {
            continue;
        };
        let sideways = along(&structure, &level, run, &f.at_mm);
        let all = along(&structure, &whole, run, &f.at_mm);
        let bar = BroughtBar {
            id: f.id.clone(),
            all: ends(&sideways, &of(&rests, false), true),
            lasts: ends(&sideways, &of(&lasts, false), true),
            full: ends(&sideways, &of(&rests, true), true),
            long: ends(&sideways, &of(&lasts, true), true),
            lifts: ends(&all, &of(&|s| s.lifts, false), false),
        };
        if reaches(&bar.all) || reaches(&bar.lifts) {
            bars.push(bar);
        }
    }
    Ok(Some(Brought {
        format: BROUGHT_FORMAT.to_string(),
        version: BROUGHT_VERSION,
        roof: content_hash(roof).map_err(|e| Unfit::Broken(e.to_string()))?,
        least: Real(least),
        bars,
    }))
}
