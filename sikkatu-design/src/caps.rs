// SPDX-License-Identifier: AGPL-3.0-or-later
//! The caps of the piles (PR 5.2).
//!
//! A cap is nearly as high as it is wide, so it does not bend as a beam does: its column stands
//! on struts of concrete that lean out to the piles, and the bars along its bottom hold the feet
//! of the struts together. They need all their strength right over the outer piles, so they go
//! from side to side, turn up there, and rings go round their ends: a basket that is tied on the
//! ground, set down on the heads of the piles as it is and cannot be put the wrong way round.
//! Caps on as many piles have one basket in the whole house.
//!
//! A pile never goes down quite where it was drawn. On one pile nothing in the cap holds the
//! weight that then stands aside of it, nor on two across their line: the grade beams and the
//! column between them take it ([`Props`]). Caps on more piles share it out among them as well.

use std::collections::BTreeMap;

use sikkatu_model::design::Mistake;
use sikkatu_model::results::Forces;
use sikkatu_model::units::poly;
use sikkatu_model::{FootingKind, FtgId, GrdId, MatId, PilId, Project};
use sikkatu_norms::ends::Ends;

use crate::beam::EndHolds;
use crate::column::Stem;
use crate::house::Refused;
use crate::net::{Body, Judge, Net, Over};
use crate::plate::BOTTOM;
use crate::practice::{area, practice, TieBar};
use crate::rod::radius;
use crate::space::BESIDE;

/// A pile as its cap feels it.
#[derive(Clone, Debug, PartialEq)]
pub struct Foot<'a> {
    pub id: &'a PilId,
    /// From the middle of the column, along X and along Y, mm.
    pub at: [f64; 2],
    pub side: f64,
    /// The most it presses up with under each combination for strength, N, and without factors:
    /// under what acts long and under all.
    pub up: Vec<f64>,
    pub long: f64,
    pub full: f64,
    /// What it may carry without factors, N.
    pub allow: Option<f64>,
}

/// The cap of the piles of one column.
#[derive(Clone, Debug, PartialEq)]
pub struct Cap<'a> {
    pub id: &'a FtgId,
    pub concrete: &'a str,
    pub h: f64,
    /// From the middle of the column to its edges: along X, along Y.
    pub edges: [[f64; 2]; 2],
    /// The sides of the column.
    pub column: [f64; 2],
    /// Its place among the columns of the model.
    pub post: usize,
    pub piles: Vec<Foot<'a>>,
    /// How far the heads of the piles go into it.
    pub inside: f64,
}

/// Bars of one diameter that lie both ways along the bottom of a cap and turn up at its sides,
/// and the rings round them: as many along its longer side and across it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Basket {
    pub d: i64,
    pub n: [u32; 2],
    pub rings: u32,
}

/// How a cap holds with its basket.
#[derive(Clone, Debug, PartialEq)]
pub struct CapHeld {
    pub basket: Basket,
    pub used: f64,
    pub crack: f64,
    pub shear: f64,
    /// Of the strength of its concrete against the column that goes down through it, and
    /// against the pile that goes up through it the most.
    pub punch: [f64; 2],
    /// How much of its height the bars of the column need to hold in it.
    pub foot: f64,
    /// How far from its place any pile may stand, mm.
    pub off: f64,
    pub left: BTreeMap<Mistake, f64>,
}

/// What keeps the foot of a column upright: the grade beams that meet there, on its lower and on
/// its higher side along X and along Y, the part of the column under them and the one over
/// them.
#[derive(Clone, Debug, Default)]
pub struct Props {
    pub beams: [[Vec<EndHolds>; 2]; 2],
    pub foot: Option<Stem>,
    pub above: Option<Stem>,
}

/// What is asked of the bars of a cap that lie one way.
#[derive(Clone, Copy, Debug)]
struct Ask {
    /// The place across them of those that are asked: near a line of piles; none for all.
    band: Option<[f64; 2]>,
    /// What they hold together over the depth of the cap, N·mm, for strength and without
    /// factors: under what acts long, under all.
    moment: [f64; 3],
    /// What a strut pulls apart where it spreads over a pile narrower than the cap, N.
    splits: [f64; 3],
}

/// What is under one side of what goes through a cap: how far the crack runs out to something
/// that holds its foot, and how far the edge of the cap is.
#[derive(Clone, Copy, Debug)]
struct Beside {
    holds: Option<f64>,
    edge: f64,
}

/// The largest moment about any place under a column `column` wide, of the piles `[place, force]`
/// on one side of it against what the column brings there.
fn pulled(piles: &[[f64; 2]], column: f64) -> f64 {
    let [low, high] = pulled_by_side(piles, column);
    low.max(high)
}

/// The same of the piles on its lower and on its higher side. A column that brings a moment
/// stands on a part of its foot only.
fn pulled_by_side(piles: &[[f64; 2]], column: f64) -> [f64; 2] {
    let all: f64 = piles.iter().map(|p| p[1]).sum();
    if all <= 0.0 {
        return [0.0; 2];
    }
    let aside = piles.iter().map(|p| p[0] * p[1]).sum::<f64>() / all;
    let wide = (column - 2.0 * aside.abs()).max(0.2 * column);
    let far = (column - wide) / 2.0;
    let middle = aside.clamp(-far, far);
    let (a, b) = (middle - wide / 2.0, middle + wide / 2.0);
    // Both ways round: they are the same where the column brings what the piles need.
    let one = |sign: f64, x: f64| -> f64 {
        let up = piles.iter().map(|p| p[1] * (sign * (p[0] - x)).max(0.0));
        let part = if sign > 0.0 { b - x } else { x - a };
        up.sum::<f64>() - all / wide * part * part / 2.0
    };
    const PARTS: u32 = 64;
    [-1.0, 1.0].map(|sign| {
        (0..=PARTS)
            .map(|i| one(sign, a + wide * f64::from(i) / f64::from(PARTS)))
            .fold(0.0, f64::max)
    })
}

/// The part of the piles on its side of a column that the pile `q` of them pulls with alone.
fn pulled_alone(piles: &[[f64; 2]], q: usize, column: f64) -> f64 {
    let sign = piles[q][0].signum();
    let turns = |p: &[f64; 2]| p[1] * (sign * p[0]).max(0.0);
    let side: f64 = piles.iter().map(turns).sum();
    if side <= 0.0 {
        return 0.0;
    }
    pulled_by_side(piles, column)[usize::from(sign > 0.0)] * turns(&piles[q]) / side
}

/// How much of what the concrete takes is used when `force` pushes a body of the sides `size`
/// through it: cracks lean out from its sides to what holds their feet, no steeper than a
/// quarter of the depth and no flatter than all of it. `by` are the two numbers of the strength
/// of a side by how the crack leans.
fn pushed(
    size: [f64; 2],
    force: f64,
    sides: [[Beside; 2]; 2],
    by: [f64; 2],
    h0: f64,
    rbt: f64,
) -> f64 {
    let steep = practice().cap.steep;
    // Of each side what the crack may do there: lean out so far, or run to the edge.
    let ways = sides.map(|k| {
        k.map(|s| -> Vec<(Option<f64>, f64)> {
            let leans = |a: f64| (Some(a.clamp(steep * h0, h0)), a.min(h0) / 2.0);
            match s.holds {
                Some(a) => vec![leans(a)],
                None if s.edge < h0 => vec![(None, s.edge), leans(s.edge)],
                None => vec![leans(h0)],
            }
        })
    });
    let mut least = f64::INFINITY;
    for a in &ways[0][0] {
        for b in &ways[0][1] {
            for c in &ways[1][0] {
                for d in &ways[1][1] {
                    let of =
                        |k: usize, one: &(Option<f64>, f64), beside: [&(Option<f64>, f64); 2]| {
                            one.0.map_or(0.0, |far| {
                                let long = size[1 - k] + beside[0].1 + beside[1].1;
                                by[0] / (far / h0 + by[1]) * long
                            })
                        };
                    let all =
                        of(0, a, [c, d]) + of(0, b, [c, d]) + of(1, c, [a, b]) + of(1, d, [a, b]);
                    if all > 0.0 {
                        least = least.min(all);
                    }
                }
            }
        }
    }
    if least.is_finite() {
        force / (least * h0 * rbt)
    } else {
        0.0
    }
}

/// The caps of a house; none under a raft.
pub fn caps<'a>(
    p: &'a Project,
    forces: &Forces,
    ends: &Ends,
    concrete: impl Fn(&MatId) -> Result<&'a str, Refused>,
) -> Result<Vec<Cap<'a>>, Refused> {
    let s = &p.structure;
    let axis = |id: &GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    let size = |id: &sikkatu_model::SecId| {
        let s = p.lib.sections.iter().find(|s| &s.id == id);
        s.map(|s| [s.b_mm.0 as f64, s.h_mm.0 as f64])
    };
    let mut out = Vec::new();
    for f in s.footings.iter().filter(|f| f.kind == FootingKind::PileCap) {
        let (Some(contour), Some(h)) = (&f.contour, f.thickness_mm) else {
            return Err(Refused::Stale);
        };
        let shape = poly(contour);
        let here = |c: &sikkatu_model::Column| -> Option<[i64; 2]> {
            let at = [axis(&c.node.x)?, axis(&c.node.y)?];
            shape
                .contains(sikkatu_geom::Pt::new(at[0], at[1]))
                .then_some(at)
        };
        let post = s.columns.iter().position(|c| here(c).is_some());
        let Some((post, column)) = post.map(|i| (i, &s.columns[i])) else {
            continue;
        };
        let (Some(at), Some([b, d])) = (here(column), size(&column.section)) else {
            return Err(Refused::Stale);
        };
        let to_edge = |k: usize| {
            let on = contour.iter().map(|q| [q.0 .0, q.1 .0][k] - at[k]);
            let (least, most) = (on.clone().min(), on.max());
            [-least.unwrap_or(0) as f64, most.unwrap_or(0) as f64]
        };
        let bottom = f.top_z_mm.0 - h.0;
        let mut piles = Vec::new();
        let mut inside = 0.0f64;
        for id in &f.piles {
            let q = s.piles.iter().find(|q| &q.id == id);
            let r = forces.piles.iter().find(|r| &r.id == id);
            let (Some(q), Some(r)) = (q, r) else {
                return Err(Refused::Stale);
            };
            let up: Vec<f64> = r.up.iter().map(|v| v.0 * 1e3).collect();
            let most = |of: &[sikkatu_norms::ends::Factors]| ends.under(of, &up).0;
            piles.push(Foot {
                id: &q.id,
                at: [(q.x_mm.0 - at[0]) as f64, (q.y_mm.0 - at[1]) as f64],
                side: size(&q.section).ok_or(Refused::Stale)?[0],
                up: ends
                    .strength
                    .iter()
                    .map(|c| most(std::slice::from_ref(c)))
                    .collect(),
                long: most(&ends.long),
                full: most(&ends.full),
                allow: q.allow_kn.map(|a| a.0 * 1e3),
            });
            inside = inside.max((q.head_z_mm.0 - bottom) as f64);
        }
        out.push(Cap {
            id: &f.id,
            concrete: concrete(&f.material)?,
            h: h.0 as f64,
            edges: [to_edge(0), to_edge(1)],
            column: if column.rotation_deg == 90 {
                [d, b]
            } else {
                [b, d]
            },
            post,
            piles,
            inside,
        });
    }
    Ok(out)
}

impl Cap<'_> {
    /// How long it is along X, or along Y.
    pub fn size(&self, k: usize) -> f64 {
        self.edges[k][0] + self.edges[k][1]
    }

    /// The way of its longer side: along X is 0. The bars that lie so are the lower ones.
    pub fn along(&self) -> usize {
        usize::from(self.size(1) > self.size(0))
    }

    /// What caps with one basket have in common: their sides, the longer first, the height, the
    /// number of piles and the concrete.
    pub fn kind(&self) -> ([i64; 3], usize, &str) {
        let k = self.along();
        let mm = |v: f64| v.round() as i64;
        (
            [mm(self.size(k)), mm(self.size(1 - k)), mm(self.h)],
            self.piles.len(),
            self.concrete,
        )
    }

    /// What all its piles press up with together, the most of the combinations for strength,
    /// and all the loads without factors.
    fn weighs(&self) -> [f64; 2] {
        let count = self.piles.first().map_or(0, |q| q.up.len());
        let under = |c: usize| self.piles.iter().map(|q| q.up[c]).sum::<f64>();
        [
            (0..count).map(under).fold(0.0, f64::max),
            self.piles.iter().map(|q| q.full).sum(),
        ]
    }

    /// `of` the forces of the piles: the most of the combinations for strength, under what acts
    /// long and under all without factors.
    fn worst(&self, of: impl Fn(&dyn Fn(&Foot) -> f64) -> f64) -> [f64; 3] {
        let count = self.piles.first().map_or(0, |q| q.up.len());
        let strength = (0..count).map(|c| of(&|q: &Foot| q.up[c]));
        [
            strength.fold(0.0, f64::max),
            of(&|q: &Foot| q.long),
            of(&|q: &Foot| q.full),
        ]
    }

    /// What is asked of the bars along the axis `k`.
    fn asks(&self, k: usize) -> Vec<Ask> {
        let own = &practice().cap;
        let near = |v: f64, side: f64| Some([v - own.band * side, v + own.band * side]);
        let of = |some: &dyn Fn(&Foot) -> bool| {
            self.worst(|up| {
                let piles: Vec<[f64; 2]> = self
                    .piles
                    .iter()
                    .filter(|q| some(q))
                    .map(|q| [q.at[k], up(q)])
                    .collect();
                pulled(&piles, self.column[k])
            })
        };
        let mut out = vec![Ask {
            band: None,
            moment: of(&|_| true),
            splits: [0.0; 3],
        }];
        for (i, q) in self.piles.iter().enumerate() {
            let v = q.at[1 - k];
            let same = |o: &Foot| (o.at[1 - k] - v).abs() < 1.0;
            let first = !self.piles[..i].iter().any(same);
            let alone = self.piles.iter().filter(|o| same(o)).count() == 1;
            if first {
                // A line of piles is a beam of its own under the column. One that stands alone in
                // its line, as the third of a triangle does, has the others to hold it over the
                // column; the bars that pull it are those near it all the same.
                let moment = match alone {
                    false => of(&same),
                    true => self.worst(|up| {
                        let all = self.piles.iter().map(|q| [q.at[k], up(q)]);
                        pulled_alone(&all.collect::<Vec<_>>(), i, self.column[k])
                    }),
                };
                out.push(Ask {
                    band: near(v, q.side),
                    moment,
                    splits: [0.0; 3],
                });
            }
            let spread = 2.0 * (self.edges[k][0] + q.at[k]).min(self.edges[k][1] - q.at[k]);
            let part = own.splits * (1.0 - q.side / spread).max(0.0);
            let most = q.up.iter().copied().fold(0.0, f64::max);
            out.push(Ask {
                band: near(v, q.side),
                moment: [0.0; 3],
                splits: [most, q.long, q.full].map(|p| part * p),
            });
        }
        out
    }

    /// The concrete beside the column, along the axis `k` on its lower and on its higher side:
    /// how far the nearest pile there is, and the edge.
    fn beside_column(&self, k: usize) -> [Beside; 2] {
        [-1.0, 1.0].map(|sign| {
            let gap = |q: &Foot| sign * q.at[k] - (q.side + self.column[k]) / 2.0;
            let near = self.piles.iter().map(gap).filter(|a| *a > 0.0);
            let near = near.fold(f64::INFINITY, f64::min);
            Beside {
                holds: near.is_finite().then_some(near),
                edge: self.edges[k][usize::from(sign > 0.0)] - self.column[k] / 2.0,
            }
        })
    }

    /// The same beside a pile: the column on one of its sides, where the pile is not under it.
    fn beside_pile(&self, q: &Foot, k: usize) -> [Beside; 2] {
        let gap = q.at[k].abs() - (q.side + self.column[k]) / 2.0;
        [-1.0, 1.0].map(|sign| {
            let to_edge = match sign > 0.0 {
                true => self.edges[k][1] - q.at[k],
                false => self.edges[k][0] + q.at[k],
            };
            Beside {
                holds: (gap > 0.0 && sign * q.at[k] < 0.0).then_some(gap),
                edge: to_edge - q.side / 2.0,
            }
        })
    }

    /// How much of the strength of its concrete, `rbt`, is used when it is sheared off beside
    /// the column by the piles of one side; and when the column goes down through it or a pile
    /// up. The forces of the piles are `up`.
    fn concrete_used(
        &self,
        by: &sikkatu_norms::sections::Shear,
        h0: f64,
        rbt: f64,
        up: &dyn Fn(&Foot) -> f64,
    ) -> [f64; 3] {
        let own = &practice().cap;
        let mut shear = 0.0f64;
        for k in [0usize, 1] {
            for sign in [-1.0, 1.0] {
                let gap = |q: &Foot| sign * q.at[k] - (q.side + self.column[k]) / 2.0;
                let out: Vec<&Foot> = self.piles.iter().filter(|q| gap(q) > 0.0).collect();
                let near = out.iter().map(|q| gap(q)).fold(f64::INFINITY, f64::min);
                let force = out.iter().map(|q| up(q)).fold(0.0, |a, v| a + v);
                let bears = (by.concrete * h0 / near).clamp(by.least, by.most);
                shear = shear.max(force / (bears * rbt * self.size(1 - k) * h0));
            }
        }
        // What presses up right under the column goes into it past the concrete round it.
        let aside = |q: &&Foot| {
            let gap = |k: usize| q.at[k].abs() - (q.side + self.column[k]) / 2.0;
            gap(0) > 0.0 || gap(1) > 0.0
        };
        let out: Vec<&Foot> = self.piles.iter().filter(aside).collect();
        let force = out.iter().map(|q| up(q)).fold(0.0, |a, v| a + v);
        let sides = [self.beside_column(0), self.beside_column(1)];
        let column = pushed(self.column, force, sides, own.column, h0, rbt);
        // Two piles shear their cap off before one of them goes through it.
        let pile = |q: &&Foot| {
            let sides = [self.beside_pile(q, 0), self.beside_pile(q, 1)];
            pushed([q.side; 2], up(q), sides, own.pile, h0, rbt)
        };
        let pile = match self.piles.len() > 2 {
            true => out.iter().map(pile).fold(0.0, f64::max),
            false => 0.0,
        };
        [shear, column, pile]
    }

    /// How far the piles may stand from their places before one of them is not under the basket,
    /// mm: `cover` is the concrete beside its bars.
    pub fn room(&self, cover: f64) -> f64 {
        let room = |q: &Foot| {
            let near = |k: usize| (self.edges[k][0] + q.at[k]).min(self.edges[k][1] - q.at[k]);
            near(0).min(near(1)) - cover - q.side / 2.0
        };
        let own = &practice().cap;
        let least = self.piles.iter().map(room).fold(own.strays_mm, f64::min);
        (least.max(0.0) / own.round_mm).floor() * own.round_mm
    }

    /// The cap with one pile after another `e` farther out than it was drawn, along X and along
    /// Y.
    fn strayed(&self, e: f64) -> impl Iterator<Item = Self> + '_ {
        (0..self.piles.len()).flat_map(move |i| {
            [0usize, 1].map(|k| {
                let mut moved = self.clone();
                let at = &mut moved.piles[i].at[k];
                *at += if *at < 0.0 { -e } else { e };
                moved
            })
        })
    }

    /// The most the piles can turn the load `n` back along the axis `k` when it stands towards
    /// the side `sign`: those of the other side press up with all they may, `over` times what is
    /// allowed; none when all of them together cannot carry it.
    fn couple(&self, k: usize, sign: f64, n: f64, over: f64) -> Option<f64> {
        let mut piles: Vec<[f64; 2]> = self
            .piles
            .iter()
            .map(|q| [-sign * q.at[k], over * q.allow.unwrap_or(q.full)])
            .collect();
        piles.sort_by(|a, b| b[0].total_cmp(&a[0]));
        let (mut left, mut m) = (n, 0.0);
        for [far, most] in piles {
            let takes = left.min(most);
            m += takes * far;
            left -= takes;
        }
        (left <= 1e-6 * n).then_some(m)
    }

    /// Whether the house stands under `times` its loads when they turn this cap by `turn`, N·mm,
    /// towards one side of the axis `k`. `n` is the most the cap carries, of the state `props` are
    /// of and without factors; `over` how many times what is allowed its piles may take. A
    /// combination that brings less of it, as wind that lifts the roof, turns the cap less.
    fn upright(
        &self,
        props: &Props,
        (k, high): (usize, usize),
        times: f64,
        turn: f64,
        n: [f64; 2],
        over: f64,
    ) -> bool {
        let sign = if high == 1 { 1.0 } else { -1.0 };
        let Some(couple) = self.couple(k, sign, times * n[1], over) else {
            return false;
        };
        let turn = times * turn - couple * n[0] / n[1].max(1.0);
        // The beam on the side the pile went to is pulled at its top, the other at its bottom.
        let up: f64 = props.beams[k][high].iter().map(|b| b.hog).sum();
        let down: f64 = props.beams[k][1 - high].iter().map(|b| b.sag(times)).sum();
        let Some(foot) = &props.foot else {
            return turn <= 0.0;
        };
        foot.bears.iter().enumerate().all(|(i, b)| {
            let rest = b.part * turn + times * b.m[k];
            let over = |a: &Stem| (a.takes(k, times, i) - times * a.bears[i].m[k]).max(0.0);
            let above = props.above.as_ref().map_or(0.0, over);
            rest <= 0.0 || (rest <= foot.takes(k, times, i) && rest <= up + down + above)
        })
    }
}

/// The largest value up to `most` that is all right, where the smaller ones are.
fn largest_that(most: f64, right: impl Fn(f64) -> bool) -> f64 {
    if right(most) {
        return most;
    }
    let (mut a, mut b) = (0.0, most);
    for _ in 0..30 {
        let v = (a + b) / 2.0;
        if right(v) {
            a = v;
        } else {
            b = v;
        }
    }
    a
}

impl Judge<'_> {
    /// From the bottom of a cap to the middle of its bars: those along its longer side are the
    /// lower ones and lie on the heads of its piles.
    fn over_piles(cap: &Cap, d: f64, lower: bool) -> f64 {
        let ribs = practice().spacer_mm.ribs;
        cap.inside + d * (0.5 + if lower { 0.0 } else { ribs })
    }

    /// How many of `n` bars along the axis `k` are in a band across them.
    fn in_band(&self, cap: &Cap, k: usize, d: i64, n: u32, band: Option<[f64; 2]>) -> u32 {
        let Some([a, b]) = band else { return n };
        let edge = self.norms.details().cover.ground + self.inside(cap, k, d) + d as f64 / 2.0;
        let [low, high] = cap.edges[1 - k];
        let (from, to) = (edge - low, high - edge);
        let at = |i: u32| from + (to - from) * f64::from(i) / f64::from(n - 1);
        (0..n)
            .filter(|i| (a - 1e-6..=b + 1e-6).contains(&at(*i)))
            .count() as u32
    }

    /// How much of the strength of `n` bars along the axis `k` is used, `rs` strong, by the
    /// loads of the state `state` of an [`Ask`]; `less` of the bars of a band are missing.
    fn ties(
        &self,
        cap: &Cap,
        k: usize,
        d: i64,
        n: u32,
        (state, rs, less): (usize, f64, u32),
    ) -> f64 {
        let own = &practice().cap;
        let h0 = cap.h - Self::over_piles(cap, d as f64, k == cap.along());
        let of = |a: &Ask| {
            let bars = self.in_band(cap, k, d, n, a.band).saturating_sub(less);
            let force = (a.moment[state] / (own.arm * h0)).max(a.splits[state]);
            match (force > 0.0, bars) {
                (false, _) => 0.0,
                (true, 0) => f64::INFINITY,
                (true, _) => force / (f64::from(bars) * area(d as f64) * rs),
            }
        };
        cap.asks(k).iter().map(of).fold(0.0, f64::max)
    }

    /// How wide the cracks along its bottom open, of what the code allows.
    fn cap_opens(&self, cap: &Cap, k: usize, d: i64, n: u32) -> f64 {
        let body = Body {
            h: cap.h,
            concrete: cap.concrete,
            under: cap.inside,
            over: Over::Concrete(self.norms.details().cover.ground),
            least_pct: 0.0,
        };
        let of = |a: &Ask| {
            let [low, high] = cap.edges[1 - k];
            let wide = a
                .band
                .map_or(low + high, |[a, b]| b.min(high) - a.max(-low));
            let bars = self.in_band(cap, k, d, n, a.band).max(1);
            let net = Net {
                d,
                step: (wide / f64::from(bars)).ceil() as i64,
            };
            let service = [a.moment[1] / wide, a.moment[2] / wide];
            let lower = k == cap.along();
            self.opens(&body, net, BOTTOM, lower, service)
                .unwrap_or(f64::INFINITY)
        };
        cap.asks(k).iter().map(of).fold(0.0, f64::max)
    }

    /// The basket of bars `d` thick that is enough for all of these caps, which are alike, with
    /// any of their piles `share` of the room it has farther out; none where so many bars do not
    /// fit in.
    fn basket(&self, caps: &[&Cap], d: i64, share: f64) -> Option<Basket> {
        let own = &practice().cap;
        let r = self.norms.details();
        let rs = self.norms.rebar(self.rebar)?;
        let first = caps.first()?;
        let mut far = Vec::new();
        for c in caps {
            far.extend(c.strayed(share * c.room(r.cover.ground)));
        }
        let mut n = [0u32; 2];
        for (w, count) in n.iter_mut().enumerate() {
            // Along the longer side, and across it.
            let of = |cap: &Cap| if w == 0 { cap.along() } else { 1 - cap.along() };
            let k = of(first);
            let (wide, deep) = (first.size(1 - k), Self::over_piles(first, d as f64, w == 0));
            let room = wide - 2.0 * (r.cover.ground + self.inside(first, k, d)) - d as f64;
            let least = r.least.stocky_pct / 100.0 * wide * (first.h - deep);
            let from = (room / own.step_mm).ceil() as u32 + 1;
            let from = from.max((least / area(d as f64)).ceil() as u32).max(2);
            let gap = |n: u32| room / f64::from(n - 1) - d as f64;
            let enough = |n: u32| {
                caps.iter().all(|c| {
                    let k = of(c);
                    self.ties(c, k, d, n, (0, rs.rs_mpa, 0)) <= 1.0
                        && self.cap_opens(c, k, d, n) <= 1.0
                        && self.ties(c, k, d, n, (2, rs.rs_n_mpa, 1)) <= 1.0
                }) && far
                    .iter()
                    .all(|c| self.ties(c, of(c), d, n, (0, rs.rs_mpa, 0)) <= 1.0)
            };
            *count = (from..)
                .take_while(|n| gap(*n) >= own.gap_mm.max(d as f64))
                .find(|n| enough(*n))?;
        }
        Some(Basket {
            d,
            n,
            rings: (self.legs_up(first) / own.step_mm).ceil() as u32,
        })
    }

    /// How far down into a cap the bars of its column have to go, of what is there over the
    /// basket.
    fn foot(&self, cap: &Cap, b: Basket, props: &Props, d: f64) -> Option<f64> {
        let r = self.norms.details();
        let rbt = self.norms.concrete(cap.concrete)?.rbt_mpa;
        let whole = r.whole_length(d, true, self.norms.rebar(self.rebar)?.rs_mpa, rbt);
        let used = props.foot.as_ref().map_or(1.0, |f| f.used());
        let over = 2.0 * practice().spacer_mm.ribs * b.d as f64;
        Some(r.anchored(d, whole, used.min(1.0)) / (cap.h - cap.inside - over))
    }

    /// How far inside of the outer bars of the lower layer of a basket those of the upper one lie:
    /// where the bends of the lower ones end, and where they stand beside those for long there is
    /// concrete between them.
    pub fn basket_aside(&self, cap: &Cap, d: i64) -> f64 {
        let r = self.norms.details();
        let d = d as f64;
        let bend = radius(d, r.mandrel(d, true));
        match self.legs_up(cap) >= BESIDE {
            true => bend.max(r.gap.upright.max(d) + d),
            false => bend,
        }
    }

    /// The same for the bars along the axis `k`: nought for the lower ones.
    fn inside(&self, cap: &Cap, k: usize, d: i64) -> f64 {
        match k == cap.along() {
            true => 0.0,
            false => self.basket_aside(cap, d),
        }
    }

    /// How far up the bars of a basket go.
    pub fn legs_up(&self, cap: &Cap) -> f64 {
        cap.h - cap.inside - self.norms.details().cover.ground
    }

    /// The metres of the bars of a basket, and of its rings.
    fn basket_metres(&self, cap: &Cap, b: Basket, tie: f64) -> [f64; 2] {
        let cover = self.norms.details().cover.ground;
        let k = cap.along();
        let sides = [cap.size(k), cap.size(1 - k)].map(|s| s - 2.0 * cover);
        let bars = |w: usize| f64::from(b.n[w]) * (sides[w] + 2.0 * self.legs_up(cap));
        let own = &practice().bars;
        let hook = (own.hook_least_bars * tie).max(own.hook_least_mm);
        let ring = 2.0 * (sides[0] + sides[1]) + 2.0 * hook;
        [
            (bars(0) + bars(1)) / 1000.0,
            f64::from(b.rings) * ring / 1000.0,
        ]
    }

    /// The baskets of the caps, by their order: of bars of one of the diameters `of`, that with
    /// which all of them together cost the least; enough for piles `share` of their room aside.
    /// The caps no bars are enough for, when there are any.
    pub fn baskets(
        &self,
        caps: &[Cap],
        of: &[i64],
        tie: &TieBar,
        share: f64,
    ) -> Result<Vec<Basket>, Vec<String>> {
        let mut kinds: BTreeMap<_, Vec<&Cap>> = BTreeMap::new();
        for c in caps {
            kinds.entry(c.kind()).or_default().push(c);
        }
        let mut best: Option<(f64, BTreeMap<_, Basket>)> = None;
        let mut weak: Vec<String> = Vec::new();
        for d in of {
            let mut price = 0.0;
            let mut found = BTreeMap::new();
            let mut none = Vec::new();
            for (kind, alike) in &kinds {
                match self.basket(alike, *d, share) {
                    Some(b) => {
                        let [bars, rings] = self.basket_metres(alike[0], b, tie.d);
                        let one = self.shop.bars(*d as f64, bars) + self.shop.ties(tie.d, rings);
                        price += one * alike.len() as f64;
                        found.insert(*kind, b);
                    }
                    None => none.extend(alike.iter().map(|c| c.id.to_string())),
                }
            }
            if !none.is_empty() {
                if weak.is_empty() || none.len() < weak.len() {
                    weak = none;
                }
            } else if best.as_ref().is_none_or(|b| price < b.0) {
                best = Some((price, found));
            }
        }
        match best {
            Some((_, found)) => Ok(caps.iter().map(|c| found[&c.kind()]).collect()),
            None => Err(weak),
        }
    }

    /// How a cap holds with its basket. `props` keep its column upright: by the strengths and
    /// the loads of the design, and by those there really are; the bars of the column are `bars`
    /// thick. `share` is how much of the room its piles have the frame was reinforced for.
    pub fn cap_held(
        &self,
        cap: &Cap,
        b: Basket,
        (props, bars): ([&Props; 2], i64),
        share: f64,
    ) -> Option<CapHeld> {
        let own = &practice().cap;
        let wrong = &practice().mistake;
        let s = self.norms.sections();
        let c = self.norms.concrete(cap.concrete)?;
        let rs = self.norms.rebar(self.rebar)?;
        let k = cap.along();
        let ways = [(k, b.n[0]), (1 - k, b.n[1])];
        let deep = [true, false].map(|lower| Self::over_piles(cap, b.d as f64, lower) / 2.0);
        let h0 = cap.h - deep[0] - deep[1];
        let ties = |cap: &Cap, of: (usize, f64, u32)| {
            let one = ways.iter().map(|(k, n)| self.ties(cap, *k, b.d, *n, of));
            one.fold(0.0, f64::max)
        };
        let count = cap.piles.first().map_or(0, |q| q.up.len());
        let concrete = |cap: &Cap, rbt: f64| {
            let by = (0..count).map(|c| cap.concrete_used(&s.shear, h0, rbt, &|q: &Foot| q.up[c]));
            by.fold([0.0f64; 3], |a, v| [0, 1, 2].map(|i| a[i].max(v[i])))
        };
        let [shear, column, pile] = concrete(cap, c.rbt_mpa * s.long);
        let all = cap.weighs();
        // Every pile as far from its place as the others and to the same side.
        let stands = |e: f64| {
            let sides = [(0, 0), (0, 1), (1, 0), (1, 1)];
            let turned = sides.iter().all(|to| {
                let turn = all[0] * e;
                cap.upright(props[0], *to, 1.0, turn, all, own.over)
            });
            // The basket takes the one that went the farthest out.
            turned
                && cap.strayed(e).all(|moved| {
                    let used = concrete(&moved, c.rbt_mpa * s.long);
                    ties(&moved, (0, rs.rs_mpa, 0)) <= 1.0 && used.iter().all(|u| *u <= 1.0)
                })
        };
        let room = share * cap.room(self.norms.details().cover.ground);
        let off = largest_that(room, stands);
        let full = |q: &Foot| q.full;
        let poor = cap.concrete_used(&s.shear, h0, c.rbt_n_mpa * wrong.concrete, &full);
        let most = cap.piles.iter().map(|q| q.full).fold(0.0, f64::max);
        let aside = [(0, 0), (0, 1), (1, 0), (1, 1)].map(|to| {
            largest_that(10.0, |times| {
                let turn = most * wrong.pile_mm;
                cap.upright(props[1], to, times, turn, [all[1]; 2], own.bears)
            })
        });
        let over = |used: f64| 1.0 / used.max(0.1);
        Some(CapHeld {
            basket: b,
            used: ties(cap, (0, rs.rs_mpa, 0)),
            crack: ways
                .iter()
                .map(|(k, n)| self.cap_opens(cap, *k, b.d, *n))
                .fold(0.0, f64::max),
            shear,
            punch: [column, pile],
            foot: self.foot(cap, b, props[0], bars as f64)?,
            off: (off / own.round_mm).floor() * own.round_mm,
            left: BTreeMap::from([
                (Mistake::Bottom, over(ties(cap, (2, rs.rs_n_mpa, 1)))),
                (
                    Mistake::Concrete,
                    over(poor.into_iter().fold(0.0, f64::max)),
                ),
                (
                    Mistake::Pile,
                    aside.into_iter().fold(f64::INFINITY, f64::min),
                ),
            ]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acts::{Act, Place, Run};
    use crate::column;

    /// Under a column 300 wide: two piles 550 apart pull with 275 - 75 of the force of each; the
    /// third pile of a triangle, 317 from the column, with 317 - 100 of its own, its part of the
    /// foot being a third of it; one right under the column with nothing.
    #[test]
    fn what_piles_pull_by_hand() {
        let near = |got: f64, want: f64| assert!((got / want - 1.0).abs() < 1e-3, "{got} {want}");
        near(pulled(&[[-275.0, 1.0], [275.0, 1.0]], 300.0), 200.0);
        near(
            pulled(&[[-158.5, 1.0], [-158.5, 1.0], [317.0, 1.0]], 300.0),
            217.0,
        );
        // The third pile pulls with all of it alone, the other two with a half of it each.
        let three = [[-158.5, 1.0], [-158.5, 1.0], [317.0, 1.0]];
        near(pulled_alone(&three, 2, 300.0), 217.0);
        near(pulled_alone(&three, 0, 300.0), 217.0 / 2.0);
        assert_eq!(pulled_alone(&[[0.0, 1.0], [0.0, 1.0]], 1, 300.0), 0.0);
        assert!(pulled(&[[0.0, 5.0]], 300.0) < 1e-9);
        assert_eq!(pulled(&[], 300.0), 0.0);
        // The heavier pile is the one that pulls when the column brings a moment.
        let aside = pulled(&[[-275.0, 0.8], [275.0, 1.2]], 300.0);
        assert!(aside > 200.0 && aside < 1.2 * 200.0, "{aside}");
    }

    /// A pile in the corner of a cap by the formula of the Chinese code: the cracks run to the
    /// column 100 away along both axes and to the edges 450 from the inner faces of the pile.
    #[test]
    fn a_corner_pile_by_hand() {
        let (h0, rbt) = (500.0, 1.0);
        let beside = [
            Beside {
                holds: None,
                edge: 150.0,
            },
            Beside {
                holds: Some(100.0),
                edge: 1050.0,
            },
        ];
        let used = pushed([300.0; 2], 1e6, [beside; 2], [0.56, 0.2], h0, rbt);
        let hand = 0.56 / 0.45 * 2.0 * (450.0 + 50.0) * h0;
        assert!((used * hand / 1e6 - 1.0).abs() < 1e-9, "{used}");
        // Farther from the column it goes through more easily.
        let far = beside.map(|s| Beside {
            holds: s.holds.map(|a| 4.0 * a),
            ..s
        });
        assert!(pushed([300.0; 2], 1e6, [far; 2], [0.56, 0.2], h0, rbt) > used);
    }

    /// Two piles 550 apart, each let 1.5 times what it bears: they turn back a quarter of the
    /// whole load by the half of their distance, and nothing when they bear too much already.
    #[test]
    fn a_pair_turns_a_load_back() {
        let id = PilId::new(1);
        let cap_id = FtgId::new(1);
        let foot = |x: f64| Foot {
            id: &id,
            at: [x, 0.0],
            side: 180.0,
            up: vec![100.0],
            long: 90.0,
            full: 100.0,
            allow: Some(150.0),
        };
        let cap = Cap {
            id: &cap_id,
            concrete: "B25",
            h: 600.0,
            edges: [[475.0; 2], [200.0; 2]],
            column: [300.0; 2],
            post: 0,
            piles: vec![foot(-275.0), foot(275.0)],
            inside: 50.0,
        };
        // 150 on one and 50 on the other of 200.
        assert_eq!(cap.couple(0, 1.0, 200.0, 1.0), Some(100.0 * 275.0));
        assert_eq!(cap.couple(1, 1.0, 200.0, 1.0), Some(0.0));
        assert_eq!(cap.couple(0, 1.0, 400.0, 1.0), None);
        // A pile 180 wide 200 from the edge under a basket 40 from it: 70 mm to each side.
        assert_eq!(cap.room(40.0), 70.0);
        assert_eq!(cap.along(), 0);
        assert_eq!(cap.kind().0, [950, 400, 600]);
    }

    /// A column 300 mm square with four bars of 12 mm on one pile that stands aside. By hand it
    /// holds 21.6 kN·m by its bars and half of its thrust by (300 - x), 46 kN·m under 200 kN and
    /// 24.5 under 20: the load of 200 kN may stand 0.23 m aside. The wind that lifts the roof and
    /// leaves a tenth of the load turns the cap ten times less, and only a moment of its own that
    /// the column hardly holds makes that the worst (PR 5.4).
    #[test]
    fn a_light_load_turns_a_cap_less() {
        let norms = sikkatu_norms::package("sp-ru").unwrap();
        let tie = TieBar {
            grade: "A240".into(),
            class: "A240".into(),
            d: 8.0,
            ribbed: false,
            rsw: 170.0,
        };
        let judge = column::Judge {
            norms,
            rebar: "A500",
            tie: &tie,
            over: 25.0,
        };
        let far = |acts: &[(f64, f64)]| {
            let of = |(kn, knm): &(f64, f64)| Act {
                n: [kn * 1e3; 2],
                side: [-knm * 1e6, knm * 1e6],
                ..Act::default()
            };
            let run = Run {
                id: "col-1".into(),
                places: vec![Place {
                    at: 0.0,
                    strength: acts.iter().map(of).collect(),
                    long: Vec::new(),
                    full: Vec::new(),
                }],
                free: vec![[0.0, 3000.0]],
                meets: Vec::new(),
            };
            let post = column::Post {
                run: &run,
                base: None,
                sides: [300.0; 2],
                length: 3000.0,
                storeys: vec![3000.0],
                concrete: "B25",
            };
            let stem = judge.stem(&post, column::Cage { side: 2, d: 12 }, None, false);
            let props = Props {
                foot: stem.clone(),
                above: stem,
                ..Props::default()
            };
            let (id, cap_id) = (PilId::new(1), FtgId::new(1));
            let cap = Cap {
                id: &cap_id,
                concrete: "B25",
                h: 600.0,
                edges: [[250.0; 2]; 2],
                column: [300.0; 2],
                post: 0,
                piles: vec![Foot {
                    id: &id,
                    at: [0.0; 2],
                    side: 200.0,
                    up: vec![200e3],
                    long: 200e3,
                    full: 200e3,
                    allow: Some(400e3),
                }],
                inside: 50.0,
            };
            largest_that(1000.0, |e| {
                cap.upright(&props, (0, 1), 1.0, 200e3 * e, [200e3; 2], 1.0)
            })
        };
        let heavy = far(&[(200.0, 0.0)]);
        assert!((210.0..250.0).contains(&heavy), "{heavy}");
        assert_eq!(far(&[(200.0, 0.0), (20.0, 5.0)]), heavy);
        let windy = far(&[(200.0, 0.0), (20.0, 12.0)]);
        assert!((50.0..180.0).contains(&windy), "{windy}");
    }
}
