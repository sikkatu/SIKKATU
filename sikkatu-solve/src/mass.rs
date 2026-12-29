// SPDX-License-Identifier: AGPL-3.0-or-later
//! The mass of a house, at the joints of its scheme (PR 6.1).
//!
//! * The norm package says how much of the loads sways with the house
//!   ([`sikkatu_norms::Vibration`]): of what is there always nearly all, of people and of snow a
//!   half. Of cases that stand in place of each other, the same snow lying otherwise, one.
//! * A load gives its mass to the joints next to it by the lever, and it is as heavy along X and
//!   along Y as it is down.
//! * A wall stands on one floor and leans on the next one, so it sways half with each. The loads
//!   have all of it below, where it presses. Left there, the ground storey would hold too little
//!   of the house: in a house of one storey a quarter less, in one of two storeys under the roof
//!   a fifth.
//! * The facing of an upper storey stands on the foundation and is tied to the wall behind it: it
//!   too sways with the floors of its own storey.
//! * What stands above the last beams, a gable or a parapet, sways with what it stands on.

use sikkatu_model::{one_of, LcId, Load, LoadNature, LoadWhat, Project};
use sikkatu_norms::weights::G;
use sikkatu_norms::Vibration;

use crate::deck::by_lever;
use crate::house::{House, STEP_MM};
use crate::scheme::Put;

/// How much of a load case sways with the house.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    pub case: LcId,
    /// In shares of its loads without factors.
    pub share: f64,
}

#[derive(Clone, Debug)]
pub struct Mass {
    /// By the joints of the scheme, t.
    pub at: Vec<f64>,
    pub cases: Vec<Taken>,
}

/// A deck farther than this from the foot of a wall is not the one it stands on, mm.
const FAR_MM: f64 = 1500.0;
/// A deck no farther than this from the top of a wall holds it there, mm.
const HELD_MM: f64 = 700.0;
/// A beam no farther than this from the line of a wall is over it, mm.
const OVER_MM: f64 = 400.0;

/// The cases that sway with the house and how much of each.
pub fn taken(p: &Project, rule: &Vibration) -> Vec<Taken> {
    let cases = &p.loads.cases;
    let first = one_of(cases).into_iter().filter_map(|g| g.first().copied());
    let share = |i: usize| {
        let c = &cases[i];
        let by_time = match c.nature {
            LoadNature::Permanent => rule.permanent,
            // All of it for a short time, or the part that acts long: the more of the two.
            LoadNature::Short => rule.short.max(rule.long * c.long_share.0),
        };
        Taken {
            case: c.id.clone(),
            share: by_time * c.gamma_f.0,
        }
    };
    first.map(share).collect()
}

/// The mass of `p` at the joints of its scheme.
pub fn mass(house: &House, p: &Project, rule: &Vibration) -> Mass {
    let cases = taken(p, rule);
    let decks = house.decks();
    let mut at = vec![0.0; house.scheme.joints.len()];
    for t in &cases {
        let Some(case) = p.loads.cases.iter().find(|c| c.id == t.case) else {
            continue;
        };
        for load in &case.loads {
            let mut puts = Vec::new();
            let half = ends_of(house, p, &decks, load);
            match half {
                Some(ends) => {
                    for (z, share) in ends {
                        hold(house, load, z, share, &mut puts);
                    }
                }
                None => house.lay(load, &mut puts),
            }
            for put in &puts {
                by_lever(&house.scheme, put, &mut |j, f, by| {
                    at[j] -= f[2] * by * t.share / (G * 1000.0);
                });
            }
        }
    }
    Mass { at, cases }
}

/// Where a wall is held, by the heights of the decks with the share of it each holds; `None` of
/// the height where it lies, and of a load that is no wall at all.
fn ends_of(
    house: &House,
    p: &Project,
    decks: &[f64],
    load: &Load,
) -> Option<[(Option<f64>, f64); 2]> {
    if load.what() != LoadWhat::Wall {
        return None;
    }
    let wall = p
        .arch
        .walls
        .iter()
        .find(|w| Some(w.id.as_str()) == load.from())?;
    let level = p.levels.iter().find(|l| l.id == wall.level)?;
    let foot = level.elevation_mm.0 as f64;
    let top = foot + wall.height_mm.0 as f64;
    let lies = house.height_of(load.on())?;
    if lies > foot + FAR_MM {
        return None;
    }
    let nearest = |z: f64| {
        let near = |a: &&f64, b: &&f64| (*a - z).abs().total_cmp(&(*b - z).abs());
        decks.iter().min_by(near).copied()
    };
    let lowest = p.levels.iter().all(|l| l.elevation_mm.0 as f64 >= foot);
    let below = match lies < foot - FAR_MM && !lowest {
        true => nearest(foot),
        false => None,
    };
    let above = nearest(top).filter(|z| (z - top).abs() <= HELD_MM && *z > lies);
    Some([(below, 0.5), (above.or(below), 0.5)])
}

/// A share of a load at a deck: piece by piece on what is there.
fn hold(house: &House, load: &Load, z: Option<f64>, share: f64, out: &mut Vec<Put>) {
    match (z, load) {
        (Some(z), Load::Line { a, b, kn_m, .. }) => {
            let (a, b) = (
                (a.0 .0 as f64, a.1 .0 as f64),
                (b.0 .0 as f64, b.1 .0 as f64),
            );
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = (dx * dx + dy * dy).sqrt();
            let n = (long / STEP_MM).ceil().max(1.0);
            for i in 0..n as usize {
                let s = (i as f64 + 0.5) / n;
                let q = kn_m[0].0 + (kn_m[1].0 - kn_m[0].0) * s;
                let to = (a.0 + dx * s, a.1 + dy * s);
                house.put_at(z, to, q * long / n * share, OVER_MM, out);
            }
        }
        (Some(z), Load::Point { at, kn, .. }) => {
            let to = (at.0 .0 as f64, at.1 .0 as f64);
            house.put_at(z, to, kn.0 * 1000.0 * share, OVER_MM, out);
        }
        // Where it lies.
        _ => {
            let mut puts = Vec::new();
            house.lay(load, &mut puts);
            out.extend(puts.into_iter().map(|q| times(q, share)));
        }
    }
}

/// A share of a load.
fn times(put: Put, share: f64) -> Put {
    let by = |v: [f64; 3]| v.map(|v| v * share);
    match put {
        Put::Joint { joint, f, m } => Put::Joint {
            joint,
            f: by(f),
            m: by(m),
        },
        Put::Bar { bar, from, to, q } => Put::Bar {
            bar,
            from,
            to,
            q: q.map(by),
        },
        Put::BarPoint { bar, at, f } => Put::BarPoint { bar, at, f: by(f) },
        Put::Plate { plate, x, y, p } => Put::Plate {
            plate,
            x,
            y,
            p: p * share,
        },
        Put::PlatePoint { plate, x, y, f } => Put::PlatePoint {
            plate,
            x,
            y,
            f: by(f),
        },
    }
}
