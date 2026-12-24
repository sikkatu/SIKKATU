// SPDX-License-Identifier: AGPL-3.0-or-later
//! A house for a second calculation by another program: which of its places are asked about, and
//! what this analysis says of them under all the loads at once, without factors (PR 4.5).

use std::collections::BTreeSet;

use crate::deck::{axial, bend, down, pile, slab, Deck};
use crate::house::House;
use crate::scheme::FREE;
use crate::statics::{Shift, Solved, Structure};

/// The parts a house is solved in, added up.
struct Whole<'a> {
    structure: &'a Structure<'a>,
    solved: &'a [Solved],
    shifts: Vec<Shift>,
}

impl<'a> Whole<'a> {
    fn new(structure: &'a Structure<'a>, solved: &'a [Solved]) -> Whole<'a> {
        let mut shifts = vec![[0.0; FREE]; structure.scheme.joints.len()];
        for s in solved {
            let all = shifts.iter_mut().flatten();
            for (to, v) in all.zip(s.shifts.iter().flatten()) {
                *to += v;
            }
        }
        Whole {
            structure,
            solved,
            shifts,
        }
    }

    /// The force along a bar in its middle, kN: loads that come to its ends in halves leave
    /// just that in it.
    fn axial(&self, bar: usize) -> f64 {
        (self.section(bar, false)[0] + self.section(bar, true)[0]) / 2.0
    }

    /// `n`, `my` and `mz` at an end of a bar, kN and kN·m.
    fn section(&self, bar: usize, second: bool) -> [f64; 3] {
        let x = if second {
            self.structure.length(bar)
        } else {
            0.0
        };
        let mut out = [0.0; 3];
        for s in self.solved {
            let q = self.structure.section(s, bar, x);
            for (to, v) in out.iter_mut().zip([q.n / 1e3, q.my / 1e6, q.mz / 1e6]) {
                *to += v;
            }
        }
        out
    }

    /// The moments in the middle of a plate, kN·m per metre.
    fn moments(&self, plate: usize) -> [f64; 2] {
        let of = |s| self.structure.moments(s, plate, 0.0, 0.0);
        let add = |a: [f64; 2], m: [f64; 3]| [a[0] + m[0] / 1e3, a[1] + m[1] / 1e3];
        self.solved.iter().map(of).fold([0.0; 2], add)
    }

    /// What a pile carries, kN.
    fn pile(&self, spring: usize) -> f64 {
        let up = |s| self.structure.press(s, spring)[2] / 1e3;
        self.solved.iter().map(up).sum()
    }

    fn down(&self, joint: usize) -> f64 {
        -self.shifts[joint][2]
    }

    /// The joint that has gone down the most.
    fn lowest(&self, joints: impl Iterator<Item = usize>) -> Option<usize> {
        joints.max_by(|a, b| self.down(*a).total_cmp(&self.down(*b)))
    }
}

/// The scheme of `house` for another program, with what this one has found.
pub fn deck(house: &House, structure: &Structure, solved: &[Solved]) -> Deck {
    let scheme = &house.scheme;
    let whole = Whole::new(structure, solved);
    let mut asked = Vec::new();
    for (i, id) in house.piles.iter().enumerate() {
        asked.push(pile(scheme, i, id.as_str(), whole.pile(i)));
    }
    for r in &house.runs {
        // Its two ends, and where it bends the most in each of its planes.
        let bars = r.first..r.first + r.joints.len() - 1;
        let all: Vec<(usize, bool, [f64; 3])> = bars
            .flat_map(|b| [(b, false), (b, true)])
            .map(|(b, second)| (b, second, whole.section(b, second)))
            .collect();
        let most = |part: usize| {
            let of = |i: &usize| all[*i].2[part].abs();
            (0..all.len()).max_by(|a, b| of(a).total_cmp(&of(b)))
        };
        let places = [Some(0), most(1), most(2), all.len().checked_sub(1)];
        for i in places.into_iter().flatten().collect::<BTreeSet<usize>>() {
            let (b, second, [_, my, mz]) = all[i];
            asked.push(axial(b, &r.id, whole.axial(b)));
            asked.extend(bend(scheme, b, &r.id, second, [my, mz]));
        }
        if let Some(j) = whole.lowest(r.joints.iter().copied()) {
            asked.push(down(&r.id, j, whole.down(j)));
        }
    }
    for f in &house.fields {
        let all: Vec<(usize, [f64; 2])> =
            f.plates.values().map(|p| (*p, whole.moments(*p))).collect();
        // Where it is stretched the most below and above, along X and along Y.
        let mut plates = BTreeSet::new();
        for way in 0..2 {
            let by = |a: &&(usize, [f64; 2]), b: &&(usize, [f64; 2])| a.1[way].total_cmp(&b.1[way]);
            for p in [all.iter().max_by(by), all.iter().min_by(by)] {
                plates.extend(p.map(|p| p.0));
            }
        }
        for p in plates {
            asked.extend(slab(scheme, p, &f.id, whole.moments(p)));
        }
        let joints = f.plates.values().flat_map(|p| scheme.plates[*p].joints);
        if let Some(j) = whole.lowest(joints) {
            asked.push(down(&f.id, j, whole.down(j)));
        }
    }
    Deck::new(scheme, asked)
}
