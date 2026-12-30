// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the loads of the house lie, and what each part of its frame weighs by itself (PR 5.8):
//! for the check `weights` ([`crate::weighed`]).
//!
//! All of the frame together may weigh what it has to while one of its beams weighs nothing: a
//! hundredth of a house is lost in the rounding of the rest. So every slab, beam, column and cap
//! is weighed by its own section, less the slabs that go through it, and every cap has the soil
//! up to the ground over it. And a load may be as large as it has to be and lie somewhere else:
//! each has to be on the part of the frame it names.

use sikkatu_model::{
    Beam, Column, Footing, FootingKind, Load, LoadWhat, LvlId, Node, Project, SecId, Slab, Xy,
};
use sikkatu_norms::weights::{weights, G};

use crate::concrete::Concrete;
use crate::weighed::{area, far, points, within, Counted, CONCRETE, P2};

/// The model with what is asked of it again and again.
struct Frame<'a> {
    p: &'a Project,
    /// The slabs with their outlines, the openings of the stairs in them and from what height to
    /// what they are.
    slabs: Vec<(Vec<P2>, Vec<[P2; 2]>, P2)>,
}

/// kN of so many mm3 of concrete.
fn kn(mm3: f64) -> f64 {
    mm3 * 1e-9 * CONCRETE * G / 1000.0
}

fn inside(c: &[P2], q: P2) -> bool {
    // A bit of a rectangle round a place is in an outline when the place is.
    const BIT: f64 = 1.0;
    let low = q.map(|v| v - BIT / 2.0);
    within(c, [low, low.map(|v| v + BIT)]) > 0.5 * BIT * BIT
}

impl<'a> Frame<'a> {
    fn new(p: &'a Project) -> Frame<'a> {
        let of = |q: &'a Slab| {
            let level = p.levels.iter().find(|l| l.id == q.level)?;
            let top = q.top(level).0 as f64;
            let wells = p.arch.stairs.iter().filter(|t| q.holes.contains(&t.id));
            let wells =
                wells.map(|t| [&t.rect.min, &t.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]));
            let z = [top - q.thickness_mm.0 as f64, top];
            Some((points(&q.contour), wells.collect(), z))
        };
        Frame {
            p,
            slabs: p.structure.slabs.iter().filter_map(of).collect(),
        }
    }

    fn at(&self, n: &Node) -> P2 {
        [&n.x, &n.y].map(|id| {
            let g = self.p.grid.iter().find(|g| &g.id == id);
            g.map_or(0.0, |g| g.pos_mm.0 as f64)
        })
    }

    fn section(&self, id: &SecId) -> P2 {
        let s = self.p.lib.sections.iter().find(|s| &s.id == id);
        s.map_or([0.0; 2], |s| [s.b_mm.0 as f64, s.h_mm.0 as f64])
    }

    fn level(&self, id: &LvlId) -> f64 {
        let l = self.p.levels.iter().find(|l| &l.id == id);
        l.map_or(0.0, |l| l.elevation_mm.0 as f64)
    }

    /// How much of an upright line over a place, from one height to another, is in slabs.
    fn in_slabs(&self, q: P2, z: P2) -> f64 {
        let of = |(c, wells, own): &(Vec<P2>, Vec<[P2; 2]>, P2)| {
            let both = own[1].min(z[1]) - own[0].max(z[0]);
            let well = wells
                .iter()
                .any(|[a, b]| (0..2).all(|k| a[k] < q[k] && q[k] < b[k]));
            if both > 0.0 && !well && inside(c, q) {
                both
            } else {
                0.0
            }
        };
        self.slabs.iter().map(of).sum()
    }

    /// The concrete of a beam from `a` to `b` along its axis, less the slabs in it, mm3.
    fn beam(&self, [a, b]: [P2; 2], [w, h]: P2, top: f64) -> f64 {
        const ALONG: usize = 8;
        const ACROSS: usize = 8;
        let long = far(a, b);
        if long < 1.0 {
            return 0.0;
        }
        let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let mut high = 0.0;
        for i in 0..ALONG {
            for j in 0..ACROSS {
                let t = (i as f64 + 0.5) / ALONG as f64 * long;
                let v = ((j as f64 + 0.5) / ACROSS as f64 - 0.5) * w;
                let q = [
                    a[0] + way[0] * t - way[1] * v,
                    a[1] + way[1] * t + way[0] * v,
                ];
                high += h - self.in_slabs(q, [top - h, top]);
            }
        }
        high / (ALONG * ACROSS) as f64 * w * long
    }

    /// The same of a column.
    fn column(&self, c: &Column) -> f64 {
        const EACH: usize = 6;
        let [b, h] = self.section(&c.section);
        let half = if c.rotation_deg == 90 { [h, b] } else { [b, h] };
        let at = self.at(&c.node);
        let z = [c.bottom_z_mm.0 as f64, c.top_z_mm.0 as f64];
        let mut high = 0.0;
        for i in 0..EACH {
            for j in 0..EACH {
                let of =
                    |n: usize, k: usize| at[k] + ((n as f64 + 0.5) / EACH as f64 - 0.5) * half[k];
                high += (z[1] - z[0]).max(0.0) - self.in_slabs([of(i, 0), of(j, 1)], z);
            }
        }
        high / (EACH * EACH) as f64 * b * h
    }
}

fn xy(q: &Xy) -> P2 {
    [q.0 .0 as f64, q.1 .0 as f64]
}

/// How far a place is beside the axis from `a` to `b`, and past its ends.
fn beside(q: P2, [a, b]: [P2; 2]) -> P2 {
    let long = far(a, b).max(1.0);
    let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
    let v = [q[0] - a[0], q[1] - a[1]];
    let along = v[0] * way[0] + v[1] * way[1];
    [
        (v[1] * way[0] - v[0] * way[1]).abs(),
        (-along).max(along - long).max(0.0),
    ]
}

/// The weight of each part of the frame, by its own section, with what the loads have of it.
pub(crate) fn frame(p: &Project) -> Vec<Counted> {
    let f = Frame::new(p);
    let s = &p.structure;
    let loads: Vec<&Load> = p
        .loads
        .cases
        .iter()
        .flat_map(|c| &c.loads)
        .filter(|l| l.what() == LoadWhat::Frame)
        .collect();
    let mut out = Vec::new();
    let mut hold = |of: &str, needs: f64, mine: &dyn Fn(&Load) -> bool| {
        let own = loads.iter().filter(|l| l.on() == of && mine(l));
        out.push(Counted {
            what: LoadWhat::Frame,
            of: of.to_string(),
            has: own.map(|l| l.kn()).sum(),
            needs: kn(needs),
        });
    };
    let all = |_: &Load| true;
    for q in &s.slabs {
        let c = points(&q.contour);
        let wells = p.arch.stairs.iter().filter(|t| q.holes.contains(&t.id));
        let open: f64 = wells
            .map(|t| within(&c, [xy(&t.rect.min), xy(&t.rect.max)]))
            .sum();
        hold(
            q.id.as_str(),
            (area(&c) - open) * q.thickness_mm.0 as f64,
            &all,
        );
    }
    for c in &s.columns {
        hold(c.id.as_str(), f.column(c), &all);
    }
    // A beam weighs what is between the faces of what holds it: from where to where its load is,
    // and that is not much shorter than its axis. What it has beside its axis is a flank.
    let mut line = |id: &str, axis: [P2; 2], size: P2, top: f64, graded: bool| {
        let on = |l: &Load| match l {
            Load::Line { a, b, .. } => [a, b]
                .iter()
                .all(|q| beside(xy(q), axis)[0] < 1.0)
                .then(|| [xy(a), xy(b)]),
            _ => None,
        };
        let own = loads.iter().filter(|l| l.on() == id).find_map(|l| on(l));
        /// The faces of what holds a beam are no farther from its ends.
        const HELD: f64 = 450.0;
        let from = own.unwrap_or(axis);
        let short = far(axis[0], axis[1]) - far(from[0], from[1]) > 2.0 * HELD;
        let from = if short { axis } else { from };
        let mm3 = match graded {
            true => size[0] * size[1] * far(from[0], from[1]),
            false => f.beam(from, size, top),
        };
        hold(id, mm3, &|l| on(l).is_some());
    };
    for b in &s.beams {
        let b: &Beam = b;
        let level = p.levels.iter().find(|l| l.id == b.level);
        let top = level.map_or(f.level(&b.level), |l| b.top(l).0 as f64);
        let axis = [f.at(&b.a), f.at(&b.b)];
        line(b.id.as_str(), axis, f.section(&b.section), top, false);
    }
    for g in &s.footings {
        let g: &Footing = g;
        if let (Some(a), Some(b), Some(section)) = (&g.a, &g.b, &g.section) {
            let axis = [f.at(a), f.at(b)];
            let top = g.top_z_mm.0 as f64;
            line(g.id.as_str(), axis, f.section(section), top, true);
        }
    }
    for g in &s.footings {
        if let (Some(c), Some(h)) = (&g.contour, g.thickness_mm) {
            hold(g.id.as_str(), area(&points(c)) * h.0 as f64, &all);
        }
    }
    out
}

/// The soil over each cap: up to the ground, but for what of the frame stands there.
pub(crate) fn soil(p: &Project, concrete: &Concrete) -> Vec<Counted> {
    /// How far apart the lines are along which it is measured, mm.
    const EVERY: f64 = 25.0;
    let ground = p.site.ground_z_mm.as_ref();
    let Some(ground) = ground.map(|z| z.value.0 as f64) else {
        return Vec::new();
    };
    let low = p.levels.iter().map(|l| l.elevation_mm.0).min().unwrap_or(0) as f64;
    let mut out = Vec::new();
    for f in &p.structure.footings {
        let caps = f.kind == FootingKind::PileCap;
        let Some(c) = f.contour.as_deref().filter(|_| caps) else {
            continue;
        };
        let (c, top) = (points(c), f.top_z_mm.0 as f64);
        let of = |k: usize| {
            let all = c.iter().map(|q| q[k]);
            [
                all.clone().fold(f64::INFINITY, f64::min),
                all.fold(f64::NEG_INFINITY, f64::max),
            ]
        };
        let [x, y] = [of(0), of(1)];
        let [n, m] = [x, y].map(|v| ((v[1] - v[0]) / EVERY).ceil().max(1.0) as usize);
        let mut high = 0.0;
        for i in 0..n * m {
            let at = |v: P2, i: usize, n: usize| v[0] + (v[1] - v[0]) * (i as f64 + 0.5) / n as f64;
            let q = [at(x, i % n, n), at(y, i / n, m)];
            // The first of the frame over the cap ends the soil, or stands in it.
            if within(&c, [q, [q[0] + 0.1, q[1] + 0.1]]) <= 0.0 {
                continue;
            }
            let up = concrete.upright(q);
            let taken = up.iter().any(|z| z[0] <= top + 1.0 && z[1] > top + 1.0);
            high += if taken {
                0.0
            } else {
                (ground.min(low) - top).max(0.0)
            };
        }
        let mm3 = high * (x[1] - x[0]) * (y[1] - y[0]) / (n * m) as f64;
        let own = p.loads.cases.iter().flat_map(|c| &c.loads);
        let own = own.filter(|l| l.what() == LoadWhat::Soil && l.on() == f.id.as_str());
        out.push(Counted {
            what: LoadWhat::Soil,
            of: f.id.to_string(),
            has: own.map(|l| l.kn()).sum(),
            needs: mm3 * 1e-9 * weights().soil_kg_m3 * G / 1000.0,
        });
    }
    out
}

/// How far the loads are from the parts of the frame they name: of each part the farthest, mm.
pub(crate) fn off(p: &Project) -> Vec<(String, f64)> {
    let f = Frame::new(p);
    let s = &p.structure;
    // How far a place is out of an outline, by the nearest of its sides.
    let out_of = |c: &[P2], q: P2| -> f64 {
        if inside(c, q) {
            return 0.0;
        }
        let next = c.iter().cycle().skip(1);
        let sides = c.iter().zip(next).map(|(a, b)| {
            let [v, t] = beside(q, [*a, *b]);
            (v * v + t * t).sqrt()
        });
        sides.fold(f64::INFINITY, f64::min)
    };
    let slab = |id: &str| s.slabs.iter().find(|q| q.id.as_str() == id);
    let footing = |id: &str| s.footings.iter().find(|q| q.id.as_str() == id);
    let from_axis = |q: P2, axis: [P2; 2], w: f64| -> f64 {
        // Half of the width of a beam and the flank before it, and the same past its ends.
        const PAST: f64 = 450.0;
        let [v, t] = beside(q, axis);
        (v - (w / 2.0).max(PAST)).max(t - PAST).max(0.0)
    };
    let far_of = |id: &str, q: P2| -> Option<f64> {
        if let Some(q2) = slab(id) {
            return Some(out_of(&points(&q2.contour), q));
        }
        if let Some(b) = s.beams.iter().find(|b| b.id.as_str() == id) {
            return Some(from_axis(
                q,
                [f.at(&b.a), f.at(&b.b)],
                f.section(&b.section)[0],
            ));
        }
        if let Some(g) = footing(id) {
            if let Some(c) = &g.contour {
                return Some(out_of(&points(c), q));
            }
            let (a, b) = (g.a.as_ref()?, g.b.as_ref()?);
            let w = g.section.as_ref().map_or(0.0, |s| f.section(s)[0]);
            return Some(from_axis(q, [f.at(a), f.at(b)], w));
        }
        let c = s.columns.iter().find(|c| c.id.as_str() == id)?;
        let size = f.section(&c.section);
        Some((far(q, f.at(&c.node)) - size[0].max(size[1])).max(0.0))
    };
    let mut out: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for l in p.loads.cases.iter().flat_map(|c| &c.loads) {
        let places: Vec<P2> = match l {
            Load::Area { contour, .. } => points(contour),
            Load::Line { a, b, .. } => vec![xy(a), xy(b)],
            Load::Point { at, .. } => vec![xy(at)],
            Load::Height { .. } => Vec::new(),
        };
        let away = places
            .into_iter()
            .map(|q| far_of(l.on(), q).unwrap_or(f64::INFINITY));
        let away = away.fold(0.0, f64::max);
        let had = out.entry(l.on()).or_insert(0.0);
        *had = had.max(away);
    }
    out.into_iter()
        .filter(|o| o.1 > 1.0)
        .map(|(id, v)| (id.to_string(), v))
        .collect()
}
