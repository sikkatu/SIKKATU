// SPDX-License-Identifier: AGPL-3.0-or-later
//! The piles as members of concrete (PR 5.2).
//!
//! The maker reinforces a pile for the day it is lifted by a crane, and seldom says with how
//! much. In the ground it bears a thrust and bends a little under the level force at its head,
//! and the soil holds it from all sides; the concrete alone has to be enough for that. The wires
//! of a prestressed pile press its concrete before any load does: such a pile is judged with
//! all of that pressure and with none of it.

use sikkatu_model::results::Forces;
use sikkatu_model::{PilId, Project};
use sikkatu_norms::country::Country;
use sikkatu_norms::ends::Ends;
use sikkatu_norms::pile::{PileBent, PileSide, PileSpec};
use sikkatu_norms::{Duration, NormPackage};

use crate::column::Way;
use crate::section::{materials, Forces as Acting, Section};
use crate::shape::{Bar, Shape};

/// A pile in the ground.
#[derive(Clone, Debug)]
pub struct Shaft<'a> {
    /// Its side, mm, and the class of its concrete.
    pub side: f64,
    pub concrete: &'a str,
    /// The class of its bars and where they are; none where nobody knows them.
    pub bars: (&'a str, Vec<Bar>),
    /// The pressure its wires leave in the concrete, MPa.
    pub squeezed: f64,
    pub bed: PileSide,
}

/// What a pile takes under a combination: the thrust at its head, N, the level forces along X
/// and along Y, N, and the moments there, N·mm.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Head {
    pub n: f64,
    pub h: [f64; 2],
    pub m: [f64; 2],
}

/// How a pile is used: under one of its loads the most.
#[derive(Clone, Debug, PartialEq)]
pub struct PileHeld {
    pub used: f64,
    pub head: Head,
    /// The largest moment along it, with what an accident sets the thrust aside by and what the
    /// pile bends under it, N·mm, and how deep under the head it is, mm.
    pub moment: f64,
    pub at: f64,
    pub combination: usize,
    /// The pressure of its wires it was judged with, MPa.
    pub squeezed: f64,
}

impl Shaft<'_> {
    /// How much of its strength the forces at its head take: they would have to grow, all
    /// together, `1 / used` times to break it. With the moment and its place.
    pub fn used(&self, norms: &dyn NormPackage, q: Head) -> Option<(f64, f64, f64)> {
        let (c, s) = materials(norms, self.concrete, self.bars.0, Duration::Long, false)?;
        let bars = &self.bars.1;
        let section = Section::new(Shape::rect(self.side, self.side, bars.clone())?, c, s);
        let d = norms.details();
        let e = [norms.concrete(self.concrete)?.eb_mpa, s.es];
        let whole = self.side * self.side;
        let of_steel = |of: &dyn Fn(&Bar) -> f64| bars.iter().map(|b| b.area * of(b)).sum::<f64>();
        let arm = bars.iter().map(|b| 2.0 * b.y.abs()).fold(0.0, f64::max);
        let way = |steel_i: f64| Way {
            b: self.side,
            h: self.side,
            steel_i,
            arm: if arm > 0.0 { arm } else { self.side },
        };
        let ways = [way(of_steel(&|b| b.x * b.x)), way(of_steel(&|b| b.y * b.y))];
        // It may bend out over the length to where the soil holds it as if it were built in.
        let height = self.bed.fixed_m * 1000.0 / d.height.share;
        let bent = [0, 1].map(|k| -> PileBent { self.bed.bent(q.h[k] / 1e3, q.m[k] / 1e6) });
        let grown = |k: usize| {
            let m = bent[k].knm * 1e6;
            Some(ways[k].grown(d, e, height, q.n, m, [q.n, m])?.0)
        };
        let m = [grown(0)?, grown(1)?];
        let deep = usize::from(bent[1].knm > bent[0].knm);
        let mut used = 0.0f64;
        for squeezed in [0.0, self.squeezed * whole] {
            let holds = |times: f64| {
                section.holds(&Acting {
                    n: q.n * times + squeezed,
                    mx: m[1] * times,
                    my: m[0] * times,
                })
            };
            // The pressure of the wires does not grow with the load.
            let (mut a, mut b) = (0.0, 100.0);
            if !holds(1e-6) {
                return Some((f64::INFINITY, m[deep], bent[deep].at_m * 1000.0));
            }
            for _ in 0..40 {
                let v = (a + b) / 2.0;
                if holds(v) {
                    a = v;
                } else {
                    b = v;
                }
            }
            used = used.max(1.0 / a.max(1e-9));
        }
        Some((used, m[deep], bent[deep].at_m * 1000.0))
    }
}

/// The piles of a house with how their concrete is used. A pile whose ground nobody knows is
/// left out.
pub fn piles<'a>(
    p: &'a Project,
    forces: &Forces,
    ends: &Ends,
    norms: &dyn NormPackage,
    rebar: &str,
    country: Option<&Country>,
) -> Vec<(&'a PilId, PileHeld)> {
    let of = |q: &'a sikkatu_model::Pile| -> Option<(&'a PilId, PileHeld)> {
        let r = forces.piles.iter().find(|r| r.id == q.id)?;
        let section = p.lib.sections.iter().find(|s| s.id == q.section)?;
        let material = p.lib.materials.iter().find(|m| m.id == q.material)?;
        let ground = p.geology.boreholes.iter().find(|b| b.id == q.borehole)?;
        let spec = PileSpec {
            side_mm: section.b_mm.0,
            concrete: material.norm_class.clone(),
            rebar: None,
            prestress_mpa: None,
            maker_kn: None,
        };
        let sold = country.iter().flat_map(|c| &c.piles);
        let sold = sold
            .filter(|c| c.spec.side_mm == spec.side_mm)
            .find_map(|c| c.spec.prestress_mpa);
        let head = (ground.ground_z_mm.0 - q.head_z_mm.0).max(0);
        let shaft = Shaft {
            side: spec.side_mm as f64,
            concrete: &material.norm_class,
            bars: (rebar, Vec::new()),
            squeezed: sold.unwrap_or(0.0),
            bed: norms.pile_side(&spec, &p.geology, &q.borehole, head, head + q.length_mm.0)?,
        };
        let rows = |v: &Vec<sikkatu_model::Real>| v.iter().map(|v| v.0 * 1e3).collect::<Vec<f64>>();
        let (up, x, y) = (rows(&r.up), rows(&r.x), rows(&r.y));
        let mut worst: Option<PileHeld> = None;
        for (c, at) in ends.strength.iter().zip(&ends.strength_at) {
            let one = std::slice::from_ref(c);
            let far = |rows: &[f64]| {
                let (most, least) = ends.under(one, rows);
                most.abs().max(least.abs())
            };
            let (most, least) = ends.under(one, &up);
            for n in [most, least] {
                let head = Head {
                    n,
                    h: [far(&x), far(&y)],
                    m: [0.0; 2],
                };
                let (used, moment, deep) = shaft.used(norms, head)?;
                if worst.as_ref().is_none_or(|w| used > w.used) {
                    worst = Some(PileHeld {
                        used,
                        head,
                        moment,
                        at: deep,
                        combination: *at,
                        squeezed: shaft.squeezed,
                    });
                }
            }
        }
        Some((&q.id, worst?))
    };
    p.structure.piles.iter().filter_map(of).collect()
}
