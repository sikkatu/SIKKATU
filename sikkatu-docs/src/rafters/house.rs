// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the plans and the sections of a roof are drawn of: the axes of the house, the concrete
//! beams at its top, the edge of the roof and the members of the frame with their sections.

use std::collections::BTreeMap;

use sikkatu_model::rafters::{turned, End, Made, Member, Part, PartKind, RoofFrame, Way};
use sikkatu_model::{Beam, BeamKind, Column, GrdId, GridDir, Project, Roof};

use crate::paper::P2;

/// A concrete beam at the top of the house: along x, its axis, ends, top, width and depth.
pub struct Concrete {
    pub along_x: bool,
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
    pub top: f64,
    pub wide: f64,
    pub deep: f64,
}

impl Concrete {
    /// Whether the next one is the same beam beyond a column.
    fn goes_on(&self, next: &Concrete) -> bool {
        let same = |of: fn(&Concrete) -> f64| (of(self) - of(next)).abs() < 0.5;
        let alike = same(|c| c.pos) && same(|c| c.top) && same(|c| c.wide) && same(|c| c.deep);
        alike && self.along_x == next.along_x && next.lo <= self.hi + 0.5
    }
}

/// A concrete column over the storey, under a beam that is raised up to the roof: its corners in
/// plan, x0, y0, x1, y1, and from where to where it goes up.
pub struct Pillar {
    pub plan: [f64; 4],
    pub z: [f64; 2],
}

pub struct House<'a> {
    pub f: &'a RoofFrame,
    pub roof: &'a Roof,
    parts: BTreeMap<&'a str, &'a Part>,
    /// The axes across x and across y with their marks, from the least.
    pub axes: [Vec<(f64, &'a str)>; 2],
    pub beams: Vec<Concrete>,
    pub pillars: Vec<Pillar>,
    /// The top of the storey under the roof.
    pub top: f64,
    /// The axes of the outside walls, and the edge of the roof: x0, y0, x1, y1.
    pub walls: [f64; 4],
    pub edge: [f64; 4],
}

impl<'a> House<'a> {
    pub fn new(p: &'a Project, f: &'a RoofFrame) -> Option<House<'a>> {
        let roof = p.arch.roofs.iter().find(|r| r.id == f.roof)?;
        let around = |all: &mut dyn Iterator<Item = P2>| {
            all.fold(
                [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                |[a, b, c, d], [x, y]| [a.min(x), b.min(y), c.max(x), d.max(y)],
            )
        };
        let top = p.levels.iter().max_by_key(|l| l.elevation_mm.0)?;
        let ends = p.arch.walls.iter();
        let ends = ends.filter(|w| w.external && w.level == top.id);
        let mut ends = ends
            .flat_map(|w| [w.a, w.b])
            .map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
        let walls = around(&mut ends);
        let points = roof.planes.iter().flat_map(|q| &q.points);
        let mut points = points.map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
        let edge = around(&mut points);
        let beams = beams(p);
        let over = (top.elevation_mm.0 + top.height_mm.0) as f64;
        let axes = [GridDir::X, GridDir::Y].map(|dir| {
            let own = p.grid.iter().filter(|g| g.dir == dir);
            let mut own: Vec<(f64, &str)> =
                own.map(|g| (g.pos_mm.0 as f64, g.label.as_str())).collect();
            own.sort_by(|a, b| a.0.total_cmp(&b.0));
            own
        });
        (walls[0] < walls[2] && edge[0] < edge[2]).then(|| House {
            f,
            roof,
            parts: f.parts.iter().map(|x| (x.mark.as_str(), x)).collect(),
            axes,
            pillars: pillars(p, &beams, over),
            beams,
            top: over,
            walls,
            edge,
        })
    }

    pub fn members(&self) -> impl Iterator<Item = (&'a Member, &'a Part)> + '_ {
        let of = |m: &'a Member| Some((m, *self.parts.get(m.mark.as_str())?));
        self.f.members.iter().filter_map(of)
    }

    /// Whether the ridge runs along x. Without a member there it is square to the rafters, that
    /// all go one way; where four slopes meet in a point it runs the longer way.
    pub fn ridge_along_x(&self) -> bool {
        let of = |k: PartKind| self.members().filter(move |(_, p)| p.kind == k);
        if let Some((m, _)) = of(PartKind::Ridge).next() {
            return (m.b[0] - m.a[0]).abs() >= (m.b[1] - m.a[1]).abs();
        }
        let mut across = of(PartKind::Rafter).map(|(m, _)| m.a[0] == m.b[0]);
        match across.next() {
            Some(first) if across.all(|x| x == first) => first,
            _ => self.walls[2] - self.walls[0] >= self.walls[3] - self.walls[1],
        }
    }
}

/// Where an axis is.
fn axis(p: &Project, id: &GrdId) -> Option<f64> {
    let own = p.grid.iter().find(|g| &g.id == id);
    own.map(|g| g.pos_mm.0 as f64)
}

/// The columns that go on over the storey, whose top is at `over`: each from the underside of the
/// beams there to the raised beam on it.
fn pillars(p: &Project, beams: &[Concrete], over: f64) -> Vec<Pillar> {
    let low = beams.iter().filter(|b| (b.top - over).abs() < 1.0);
    let low = over - low.map(|b| b.deep).fold(0.0, f64::max);
    let of = |c: &Column| {
        let at = [axis(p, &c.node.x)?, axis(p, &c.node.y)?];
        let s = p.lib.sections.iter().find(|s| s.id == c.section)?;
        let (b, h) = (s.b_mm.0 as f64 / 2.0, s.h_mm.0 as f64 / 2.0);
        let [u, v] = if c.rotation_deg == 90 { [h, b] } else { [b, h] };
        let top = c.top_z_mm.0 as f64;
        let on = beams.iter().filter(|x| {
            let (along, off) = if x.along_x {
                (at[0], at[1])
            } else {
                (at[1], at[0])
            };
            let here = along >= x.lo - 0.5 && along <= x.hi + 0.5;
            here && (off - x.pos).abs() < 0.5 && (x.top - top).abs() < 0.5
        });
        let deep = on.map(|x| x.deep).fold(0.0, f64::max);
        let z = [low, top - deep];
        (z[1] > over + 1.0).then_some(Pillar {
            plan: [at[0] - u, at[1] - v, at[0] + u, at[1] + v],
            z,
        })
    };
    p.structure.columns.iter().filter_map(of).collect()
}

fn beams(p: &Project) -> Vec<Concrete> {
    let at = |id: &GrdId| axis(p, id);
    let of = |b: &Beam| {
        let level = p.levels.iter().find(|l| l.id == b.level)?;
        let (a, c) = ([at(&b.a.x)?, at(&b.a.y)?], [at(&b.b.x)?, at(&b.b.y)?]);
        let s = p.lib.sections.iter().find(|s| s.id == b.section);
        let along_x = a[1] == c[1];
        let (pos, u, v) = if along_x {
            (a[1], a[0], c[0])
        } else {
            (a[0], a[1], c[1])
        };
        Some(Concrete {
            along_x,
            pos,
            lo: u.min(v),
            hi: u.max(v),
            top: b.top(level).0 as f64,
            wide: s.map_or(200.0, |s| s.b_mm.0 as f64),
            deep: s.map_or(300.0, |s| s.h_mm.0 as f64),
        })
    };
    let all = p.structure.beams.iter();
    let mut all: Vec<Concrete> = all
        .filter(|b| b.kind == BeamKind::Roof)
        .filter_map(of)
        .collect();
    // Those that go on one after another are poured as one.
    all.sort_by(|a, b| {
        let line = |c: &Concrete| [c.pos, c.top, c.lo];
        let far = |[a, b]: [f64; 2]| a.total_cmp(&b);
        let by = [0, 1, 2].map(|k| far([line(a)[k], line(b)[k]]));
        by.into_iter()
            .fold(a.along_x.cmp(&b.along_x), std::cmp::Ordering::then)
    });
    let mut out: Vec<Concrete> = Vec::new();
    for c in all {
        match out.last_mut() {
            Some(o) if o.goes_on(&c) => o.hi = o.hi.max(c.hi),
            _ => out.push(c),
        }
    }
    out
}

/// How wide a section is, all its boards together.
pub fn side(m: &Made) -> f64 {
    f64::from(m.n) * m.b_mm
}

/// The outline of a member seen from above.
pub fn outline(m: &Member, made: &Made) -> Vec<P2> {
    let half = side(made) / 2.0;
    let w = Way::of(m);
    if w.long <= 0.0 {
        // A post, its deeper side the way it is turned.
        let (u, h) = (turned(m.turn_deg.unwrap_or(0)), made.h_mm / 2.0);
        let at = |x: f64, y: f64| [w.a[0] + u[0] * x - u[1] * y, w.a[1] + u[1] * x + u[0] * y];
        return vec![at(-h, -half), at(h, -half), at(h, half), at(-h, half)];
    }
    let far = |e: End, y: f64| match e {
        End::Square => 0.0,
        End::Left => y,
        End::Right => -y,
        End::Point => -y.abs(),
    };
    let at = |x: f64, y: f64| {
        let p = w.at(x, y, 0.0);
        [p[0], p[1]]
    };
    let mut out = Vec::new();
    let steps = |e: End| match e {
        End::Point => vec![-half, 0.0, half],
        _ => vec![-half, half],
    };
    for y in steps(m.ends[1]) {
        out.push(at(w.long + far(m.ends[1], y), y));
    }
    for y in steps(m.ends[0]).into_iter().rev() {
        out.push(at(-far(m.ends[0], y), y));
    }
    out
}
