// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the plans and the sections of a roof are drawn of: the axes of the house, the concrete
//! beams at its top, the edge of the roof and the members of the frame with their sections.

use std::collections::BTreeMap;

use sikkatu_model::rafters::{tip, turned, End, Made, Member, Part, PartKind, RoofFrame, Way};
use sikkatu_model::roof::{edges, slopes_of, EdgeKind};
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

/// An outside wall under the roof, or the edge of a terrace under it: along x or not, where its
/// axis is and from where to where that goes, which way the house is from it, and where the edge
/// of the roof is beyond it.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    pub along_x: bool,
    pub pos: f64,
    pub lo: f64,
    pub hi: f64,
    pub inwards: f64,
    pub edge: f64,
    /// Nothing of the roof goes farther out there.
    pub outer: bool,
}

impl Side {
    /// Below the house, over it, on its left or on its right.
    pub fn place(&self) -> usize {
        match (self.along_x, self.inwards > 0.0) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        }
    }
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
    /// The corners of the edge of the roof one after another, against the clock.
    pub outline: Vec<P2>,
    /// The outside walls: below, above, on the left, on the right.
    pub sides: Vec<Side>,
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
        let outline = outline_of(roof, edge);
        // The concrete under the eaves, and the walls.
        let low = beams.iter().filter(|b| (b.top - over).abs() < 1.0);
        let mut lines: Vec<[P2; 2]> = low
            .map(|b| match b.along_x {
                true => [[b.lo, b.pos], [b.hi, b.pos]],
                false => [[b.pos, b.lo], [b.pos, b.hi]],
            })
            .collect();
        let ends = p.arch.walls.iter();
        let ends = ends.filter(|w| w.external && w.level == top.id);
        lines.extend(ends.map(|w| [w.a, w.b].map(|q| [q.0 .0 as f64, q.1 .0 as f64])));
        let sides = sides(&outline, &lines, walls, edge);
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
            outline,
            sides,
        })
    }

    /// From where to where there is a roof on the line at `at`, along x or along y: the part of it
    /// that `mid` is in, else the longest one.
    pub fn under_roof(&self, along_x: bool, at: f64, mid: f64) -> P2 {
        let k = usize::from(!along_x);
        if self.whole() {
            return [self.edge[k], self.edge[k + 2]];
        }
        let n = self.outline.len();
        let across = (0..n).filter_map(|i| {
            let (a, b) = (self.outline[i], self.outline[(i + 1) % n]);
            let (lo, hi) = (a[1 - k].min(b[1 - k]), a[1 - k].max(b[1 - k]));
            (lo < at && at <= hi).then_some(a[k])
        });
        let mut all: Vec<f64> = across.collect();
        all.sort_by(f64::total_cmp);
        let parts = || all.chunks(2).filter(|c| c.len() == 2).map(|c| [c[0], c[1]]);
        let own = parts().find(|c| c[0] <= mid && mid <= c[1]);
        let long = |c: &P2| c[1] - c[0];
        own.or_else(|| parts().max_by(|a, b| long(a).total_cmp(&long(b))))
            .unwrap_or([self.edge[k], self.edge[k + 2]])
    }

    /// Whether the roof is over a rectangle.
    pub fn whole(&self) -> bool {
        self.outline.len() == 4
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

/// The edge of a roof as one ring; that of all of it where it has no such ring.
fn outline_of(roof: &Roof, [x0, y0, x1, y1]: [f64; 4]) -> Vec<P2> {
    const NEAR_MM: f64 = 3.0;
    let whole = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let all = edges(&slopes_of(roof)).into_iter();
    let outer = |k: &EdgeKind| matches!(k, EdgeKind::Eaves | EdgeKind::Rake | EdgeKind::Top);
    let all = all.filter(|e| outer(&e.kind));
    let mut left: Vec<[P2; 2]> = all.map(|e| [[e.a[0], e.a[1]], [e.b[0], e.b[1]]]).collect();
    let near = |a: P2, b: P2| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < NEAR_MM;
    let Some([first, mut to]) = left.pop() else {
        return whole;
    };
    let mut ring = vec![first];
    while !near(to, first) {
        ring.push(to);
        let Some(i) = left.iter().position(|s| near(s[0], to) || near(s[1], to)) else {
            return whole;
        };
        let [a, b] = left.remove(i);
        to = if near(a, to) { b } else { a };
    }
    // The corners alone, from the lowest one on the left.
    let n = ring.len();
    let turns = |i: &usize| {
        let (a, b, c) = (ring[(i + n - 1) % n], ring[*i], ring[(i + 1) % n]);
        let (d, e) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        (d[0] * e[1] - d[1] * e[0]).abs() > 1.0
    };
    let mut ring: Vec<P2> = (0..n).filter(turns).map(|i| ring[i]).collect();
    let n = ring.len();
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - a[1] * b[0]
        })
        .sum();
    if n < 4 || !left.is_empty() {
        return whole;
    }
    if area < 0.0 {
        ring.reverse();
    }
    let low = |a: &&usize, b: &&usize| {
        let (a, b) = (ring[**a], ring[**b]);
        a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0]))
    };
    let all: Vec<usize> = (0..n).collect();
    let start = all.iter().min_by(low).copied().unwrap_or(0);
    ring.rotate_left(start);
    ring
}

/// The outside walls, each with the edge of the roof beyond it: of a rectangle its four sides,
/// else on the nearest of these lines inside that edge, from one such wall to the next.
fn sides(outline: &[P2], lines: &[[P2; 2]], around: [f64; 4], edge: [f64; 4]) -> Vec<Side> {
    /// A roof goes no farther beyond its walls.
    const FAR_MM: f64 = 3_000.0;
    let n = outline.len();
    let of = |i: usize| -> Side {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        let along_x = (a[1] - b[1]).abs() < (a[0] - b[0]).abs();
        let k = usize::from(!along_x);
        let (from, to) = (a[k].min(b[k]), a[k].max(b[k]));
        // The house is on the left of a ring that goes against the clock.
        let inwards = if (b[k] > a[k]) == along_x { 1.0 } else { -1.0 };
        let at = a[1 - k];
        let far = |l: &[P2; 2]| -> Option<f64> {
            let along = (l[0][1 - k] - l[1][1 - k]).abs() < 0.5;
            let (lo, hi) = (l[0][k].min(l[1][k]), l[0][k].max(l[1][k]));
            let far = (l[0][1 - k] - at) * inwards;
            let here = along && lo < to - 1.0 && hi > from + 1.0;
            (here && far > -1.0 && far < FAR_MM).then_some(far)
        };
        let near = lines.iter().filter_map(far).reduce(f64::min);
        let whole = if inwards > 0.0 {
            around[1 - k]
        } else {
            around[3 - k]
        };
        Side {
            along_x,
            pos: if n == 4 {
                whole
            } else {
                at + inwards * near.unwrap_or(0.0)
            },
            lo: from,
            hi: to,
            inwards,
            edge: at,
            outer: (at - edge[1 - k]).abs() < 1.0 || (at - edge[3 - k]).abs() < 1.0,
        }
    };
    let mut out: Vec<Side> = (0..n).map(of).collect();
    let pos: Vec<f64> = out.iter().map(|s| s.pos).collect();
    for (i, s) in out.iter_mut().enumerate() {
        let ends = [pos[(i + n - 1) % n], pos[(i + 1) % n]];
        (s.lo, s.hi) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
    }
    out.sort_by(|a, b| {
        a.place()
            .cmp(&b.place())
            .then(b.outer.cmp(&a.outer))
            .then(a.pos.total_cmp(&b.pos))
            .then(a.lo.total_cmp(&b.lo))
    });
    out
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
    let cut = tip(m, half);
    for y in steps(m.ends[1]) {
        let x = w.long + far(m.ends[1], y);
        match cut {
            // Its sharp corner is cut off: from the side it is on to the end, or back.
            Some(([a, b], left)) if y * left > 0.0 => {
                let on = [at(a, b), at(2.0 * a - x, y)];
                out.extend(if left > 0.0 { on } else { [on[1], on[0]] });
            }
            _ => out.push(at(x, y)),
        }
    }
    for y in steps(m.ends[0]).into_iter().rev() {
        out.push(at(-far(m.ends[0], y), y));
    }
    out
}
