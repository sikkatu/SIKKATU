// SPDX-License-Identifier: AGPL-3.0-or-later
//! Linear statics of a [`Scheme`]: how its joints move under each case, and from that the
//! forces in its bars, plates, springs and supports.

use crate::bar::{Along, Placed, Section};
use crate::factor::{below_zero, Element, Factor, Loose};
use crate::plate::Sheet;
use crate::scheme::{cross, minus, Put, Scheme, Spring, FREE, V3};

/// How a joint has moved: its shifts, mm, and its turns, radians.
pub type Shift = [f64; FREE];

/// A scheme ready to be solved for any of its cases.
pub struct Structure<'a> {
    pub scheme: &'a Scheme,
    bars: Vec<Placed>,
    sheets: Vec<Sheet>,
    elements: Vec<Element>,
    held: Vec<[bool; FREE]>,
    factor: Factor,
}

/// One case, solved.
#[derive(Clone, Debug)]
pub struct Solved {
    /// By joints.
    pub shifts: Vec<Shift>,
    /// The forces and moments of the loads at the joints, N and N·mm.
    pub loads: Vec<Shift>,
    /// The largest force left unbalanced at a joint, over the largest load at one.
    pub unrest: f64,
    /// By bars, their loads in their own axes.
    along: Vec<Vec<Along>>,
}

impl<'a> Structure<'a> {
    /// The error names a joint nothing holds.
    pub fn new(scheme: &'a Scheme) -> Result<Structure<'a>, Loose> {
        let at = &scheme.joints;
        let bars: Vec<Placed> = scheme
            .bars
            .iter()
            .map(|b| Placed::new(b, at[b.joints[0]], at[b.joints[1]]))
            .collect();
        let sheets: Vec<Sheet> = scheme
            .plates
            .iter()
            .map(|p| {
                let d = minus(at[p.joints[2]], at[p.joints[0]]);
                Sheet::new(d[0], d[1], p.t, p.e, p.nu)
            })
            .collect();
        let numbers = |joints: &[usize]| -> Vec<usize> {
            joints
                .iter()
                .flat_map(|j| (0..FREE).map(move |c| FREE * j + c))
                .collect()
        };
        let mut elements = Vec::new();
        for (b, placed) in scheme.bars.iter().zip(&bars) {
            elements.push(Element {
                at: numbers(&b.joints),
                k: placed.stiffness().iter().flatten().copied().collect(),
            });
        }
        for (p, sheet) in scheme.plates.iter().zip(&sheets) {
            elements.push(Element {
                at: numbers(&p.joints),
                k: sheet.stiffness().iter().flatten().copied().collect(),
            });
        }
        for s in &scheme.springs {
            elements.push(Element {
                at: numbers(&[s.joint]),
                k: spring_stiffness(s),
            });
        }
        let mut held = vec![[false; FREE]; at.len()];
        for h in &scheme.held {
            for (to, v) in held[h.joint].iter_mut().zip(h.free) {
                *to |= v;
            }
        }
        let factor = Factor::new(at, &held, &elements)?;
        Ok(Structure {
            scheme,
            bars,
            sheets,
            elements,
            held,
            factor,
        })
    }

    /// The unknowns of its equations.
    pub fn unknowns(&self) -> usize {
        self.factor.unknowns
    }

    /// The number of a freedom among them; none of one a support holds.
    pub(crate) fn number(&self, joint: usize, freedom: usize) -> Option<usize> {
        self.factor.number[joint][freedom]
    }

    /// What of `v` belongs to the unknowns, in their order.
    fn numbered(&self, v: &[Shift]) -> Vec<f64> {
        let mut x = vec![0.0; self.factor.unknowns];
        for (number, v) in self.factor.number.iter().zip(v) {
            for (u, v) in number.iter().zip(v) {
                if let Some(u) = u {
                    x[*u] = *v;
                }
            }
        }
        x
    }

    /// And back, by joints: nothing where a support holds.
    fn by_joints(&self, x: &[f64]) -> Vec<Shift> {
        let of = |number: &[Option<usize>; FREE]| number.map(|u| u.map_or(0.0, |u| x[u]));
        self.factor.number.iter().map(of).collect()
    }

    /// How the joints move under forces and moments at them.
    pub(crate) fn answer(&self, loads: &[Shift]) -> Vec<Shift> {
        let mut x = self.numbered(loads);
        self.factor.solve(&mut x);
        self.by_joints(&x)
    }

    /// How many of its own values the stiffness has below zero once `less` is taken from the
    /// shifts of each joint, N/mm.
    pub(crate) fn below_zero(&self, less: &[f64]) -> Result<usize, Loose> {
        below_zero(&self.scheme.joints, &self.held, &self.elements, less)
    }

    /// Solves for a list of loads.
    pub fn solve(&self, puts: &[Put]) -> Solved {
        let n = self.scheme.joints.len();
        let mut loads = vec![[0.0; FREE]; n];
        let mut along: Vec<Vec<Along>> = vec![Vec::new(); self.bars.len()];
        let mut add = |joints: &[usize], f: &[f64]| {
            for (j, f) in joints.iter().zip(f.as_chunks::<FREE>().0) {
                for (to, v) in loads[*j].iter_mut().zip(f) {
                    *to += v;
                }
            }
        };
        for put in puts {
            match put {
                Put::Joint { joint, f, m } => {
                    add(&[*joint], &[f[0], f[1], f[2], m[0], m[1], m[2]]);
                }
                Put::Bar { bar, from, to, q } => {
                    let load = Along {
                        from: *from,
                        to: *to,
                        q: q.map(|q| self.bars[*bar].own(q)),
                    };
                    add(
                        &self.scheme.bars[*bar].joints,
                        &self.bars[*bar].to_joints(&load),
                    );
                    along[*bar].push(load);
                }
                Put::BarPoint { bar, at, f } => {
                    let f = self.bars[*bar].own(*f);
                    let load = Along {
                        from: *at,
                        to: *at,
                        q: [f, f],
                    };
                    add(
                        &self.scheme.bars[*bar].joints,
                        &self.bars[*bar].to_joints(&load),
                    );
                    along[*bar].push(load);
                }
                Put::Plate { plate, x, y, p } => {
                    let mut f = [0.0; 24];
                    self.sheets[*plate].put_pressure(*x, *y, *p, &mut f);
                    add(&self.scheme.plates[*plate].joints, &f);
                }
                Put::PlatePoint { plate, x, y, f } => {
                    let mut to = [0.0; 24];
                    self.sheets[*plate].put_point(*x, *y, *f, &mut to);
                    add(&self.scheme.plates[*plate].joints, &to);
                }
            }
        }
        let right = self.numbered(&loads);
        let mut x = right.clone();
        self.factor.solve(&mut x);
        let mut shifts = vec![[0.0; FREE]; n];
        let mut unrest = 0.0;
        // Once more for what the first answer leaves.
        for round in 0..2 {
            shifts = self.by_joints(&x);
            let taken = self.numbered(&self.taken(&shifts));
            let mut left: Vec<f64> = right.iter().zip(&taken).map(|(a, b)| a - b).collect();
            let most = |v: &[f64]| v.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            unrest = most(&left) / most(&right).max(f64::MIN_POSITIVE);
            if round == 0 {
                self.factor.solve(&mut left);
                for (x, d) in x.iter_mut().zip(&left) {
                    *x += d;
                }
            }
        }
        Solved {
            shifts,
            loads,
            unrest,
            along,
        }
    }

    /// The forces that hold the joints where they have moved.
    pub fn taken(&self, shifts: &[Shift]) -> Vec<Shift> {
        let mut out = vec![[0.0; FREE]; shifts.len()];
        for e in &self.elements {
            let n = e.at.len();
            let mut f = vec![0.0; n];
            for (column, q) in e.k.chunks_exact(n).zip(&e.at) {
                let d = shifts[q / FREE][q % FREE];
                for (f, k) in f.iter_mut().zip(column) {
                    *f += k * d;
                }
            }
            for (q, f) in e.at.iter().zip(&f) {
                out[q / FREE][q % FREE] += f;
            }
        }
        out
    }

    /// What the supports give at each joint, N and N·mm: zero where nothing is held.
    pub fn reactions(&self, s: &Solved) -> Vec<Shift> {
        let mut out = self.taken(&s.shifts);
        for (out, load) in out.iter_mut().zip(&s.loads) {
            for (out, load) in out.iter_mut().zip(load) {
                *out -= load;
            }
        }
        for (out, number) in out.iter_mut().zip(&self.factor.number) {
            for (out, number) in out.iter_mut().zip(number) {
                if number.is_some() {
                    *out = 0.0;
                }
            }
        }
        out
    }

    /// The length of a bar, mm.
    pub fn length(&self, bar: usize) -> f64 {
        self.bars[bar].length
    }

    /// The forces in a bar `x` from its first joint.
    pub fn section(&self, s: &Solved, bar: usize, x: f64) -> Section {
        let [a, b] = self.scheme.bars[bar].joints;
        let mut d = [0.0; 12];
        d[..6].copy_from_slice(&s.shifts[a]);
        d[6..].copy_from_slice(&s.shifts[b]);
        self.bars[bar].section(&d, &s.along[bar], x)
    }

    /// The bending moments of a plate at the distances `xi`, `eta` from its middle, in halves
    /// of its sides ([`Sheet::moments`]).
    pub fn moments(&self, s: &Solved, plate: usize, xi: f64, eta: f64) -> V3 {
        let mut d = [0.0; 24];
        let joints = self.scheme.plates[plate].joints;
        for (d, j) in d.as_chunks_mut::<FREE>().0.iter_mut().zip(joints) {
            *d = s.shifts[j];
        }
        self.sheets[plate].moments(&d, xi, eta)
    }

    /// What a spring presses with, N along X, Y and Z: up where its point goes down.
    pub fn press(&self, s: &Solved, spring: usize) -> V3 {
        let spring = &self.scheme.springs[spring];
        let moved = shift_of(&s.shifts[spring.joint], spring.arm);
        [0, 1, 2].map(|k| -spring.k[k] * moved[k])
    }
}

/// How a point tied to a joint has moved with it.
pub fn shift_of(joint: &Shift, arm: V3) -> V3 {
    let turn = cross([joint[3], joint[4], joint[5]], arm);
    [0, 1, 2].map(|k| joint[k] + turn[k])
}

fn spring_stiffness(s: &Spring) -> Vec<f64> {
    // The shifts of the point by the six freedoms of the joint.
    let mut by = [[0.0; FREE]; 3];
    for c in 0..FREE {
        let mut one = [0.0; FREE];
        one[c] = 1.0;
        for (row, v) in by.iter_mut().zip(shift_of(&one, s.arm)) {
            row[c] = v;
        }
    }
    let mut k = vec![0.0; FREE * FREE];
    for (row, stiff) in by.iter().zip(s.k) {
        for a in 0..FREE {
            for b in 0..FREE {
                k[a * FREE + b] += row[a] * stiff * row[b];
            }
        }
    }
    k
}
