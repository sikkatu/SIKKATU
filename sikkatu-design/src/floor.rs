// SPDX-License-Identifier: AGPL-3.0-or-later
//! The floors, the flat roofs and the rafts of a house as they are reinforced (PR 5.2): what is
//! poured at once is one [`Plate`], with what the analysis says of its slabs.

use std::collections::BTreeMap;

use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::results::Forces;
use sikkatu_model::units::poly;
use sikkatu_model::{Footing, FootingKind, Load, MatId, Node, Project};
use sikkatu_norms::ends::Ends;
use sikkatu_norms::NormPackage;

use crate::acts::{largest, Act, Acts};
use crate::house::Refused;
use crate::net::{Body, Over, Plate, Slab};
use crate::plan::{Axis, Plan};
use crate::plate::ways;
use crate::practice::practice;
use crate::punch::Press;
use crate::through::{cuts, Cut};

/// The plates of a house: its floors and flat roofs from the lowest up, and its rafts. `tie` is
/// how thick the stirrups of its beams are, `over` how far under their top the bars of those
/// along X lie.
pub fn plates<'a>(
    p: &'a Project,
    forces: &'a Forces,
    acts: &Acts,
    norms: &dyn NormPackage,
    tie: f64,
    over: f64,
) -> Result<Vec<Plate<'a>>, Refused> {
    let ends = &acts.ends;
    let concrete = |id: &MatId| -> Result<&'a str, Refused> {
        let m = p.lib.materials.iter().find(|m| &m.id == id);
        let class = m.map(|m| m.norm_class.as_str());
        let class = class.filter(|c| norms.concrete(c).is_some());
        class.ok_or_else(|| Refused::NoConcrete(id.to_string()))
    };
    let own = practice();
    let (cover, ground) = (own.spacer_mm.frame, norms.details().cover.ground);
    let wide = |h: f64| [own.net.wide(h), own.net.falls_mm];
    let of = |id: &str| {
        forces
            .slabs
            .iter()
            .find(|s| s.id == id)
            .ok_or(Refused::Stale)
    };
    let mut out = Vec::new();
    // By the height of its top: a storey may have slabs at two heights.
    let mut floors: BTreeMap<i64, Vec<&'a sikkatu_model::Slab>> = BTreeMap::new();
    for s in &p.structure.slabs {
        let level = p.levels.iter().find(|l| l.id == s.level);
        let top = s.top(level.ok_or(Refused::Stale)?).0;
        floors.entry(top).or_default().push(s);
    }
    for (top, slabs) in floors {
        let contours: Vec<Poly> = slabs.iter().map(|s| poly(&s.contour).to_ccw()).collect();
        let wells = slabs.iter().flat_map(|s| &s.holes).filter_map(|id| {
            let stair = p.arch.stairs.iter().find(|r| &r.id == id)?;
            Some(rect(stair.rect.min, stair.rect.max))
        });
        let wells: Vec<Poly> = wells.collect();
        let plan = Plan::new(&contours, &wells, &beams(p, top), cover, tie);
        let mut all = Vec::new();
        for (s, contour) in slabs.iter().zip(&contours) {
            let h = s.thickness_mm.0 as f64;
            let f = of(s.id.as_str())?;
            // A wall may stand right beside a beam, nearer than the middle of a rectangle.
            let mut across = cuts(f, ends, own.net.wide(h), &[]);
            across.push(Cut {
                force: shear(p, ends, s.id.as_str(), contour),
                far: f64::INFINITY,
            });
            all.push(Slab {
                id: s.id.as_str(),
                body: Body {
                    h,
                    concrete: concrete(&s.material)?,
                    under: cover,
                    over: Over::Beams(over),
                    least_pct: 0.0,
                },
                ways: ways(f, ends, wide(h), &plan),
                cuts: across,
            });
        }
        out.push(Plate {
            raft: false,
            top: top as f64,
            slabs: all,
            plan,
            presses: Vec::new(),
        });
    }
    for r in &p.structure.footings {
        let (Some(contour), Some(h)) = (&r.contour, r.thickness_mm) else {
            continue;
        };
        if r.kind != FootingKind::Raft {
            continue;
        }
        let f = of(r.id.as_str())?;
        let h = h.0 as f64;
        let contour = poly(contour).to_ccw();
        let presses = presses(p, r, &contour, forces, acts);
        let plan = Plan::new(&[contour], &[], &[], ground, 0.0);
        let slab = Slab {
            id: r.id.as_str(),
            body: Body {
                h,
                concrete: concrete(&r.material)?,
                under: ground,
                over: Over::Concrete(cover),
                least_pct: own.net.raft_pct,
            },
            ways: ways(f, ends, wide(h), &plan),
            cuts: cuts(f, ends, own.net.wide(h), &presses),
        };
        out.push(Plate {
            raft: true,
            top: r.top_z_mm.0 as f64,
            slabs: vec![slab],
            plan,
            presses,
        });
    }
    Ok(out)
}

/// What presses on the raft `r`: its columns from above and its piles from below.
fn presses(p: &Project, r: &Footing, contour: &Poly, forces: &Forces, acts: &Acts) -> Vec<Press> {
    let size = |id: &sikkatu_model::SecId| {
        let s = p.lib.sections.iter().find(|s| &s.id == id);
        s.map_or([0.0; 2], |s| [s.b_mm.0 as f64, s.h_mm.0 as f64])
    };
    // From a point to the edges of the raft along an axis.
    let edges = |at: [f64; 2]| {
        [0usize, 1].map(|k| {
            let mut out = [f64::INFINITY; 2];
            for (a, b) in contour.sides() {
                let (a, b) = ([a.x as f64, a.y as f64], [b.x as f64, b.y as f64]);
                let across = 1 - k;
                if (a[across] < at[across]) == (b[across] < at[across]) {
                    continue;
                }
                let far = (at[across] - a[across]) / (b[across] - a[across]);
                let way = a[k] + (b[k] - a[k]) * far - at[k];
                let side = usize::from(way > 0.0);
                out[side] = out[side].min(way.abs());
            }
            out
        })
    };
    let axis = |id| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    let mut out = Vec::new();
    for c in &p.structure.columns {
        let (Some(x), Some(y)) = (axis(&c.node.x), axis(&c.node.y)) else {
            continue;
        };
        let stands =
            c.bottom_z_mm.0 <= r.top_z_mm.0 && contour.locate(Pt::new(x, y)) != Location::Outside;
        let foot = acts.of(c.id.as_str()).and_then(|run| run.places.first());
        let (true, Some(foot)) = (stands, foot) else {
            continue;
        };
        let [b, h] = size(&c.section);
        let most = |of: fn(&Act) -> f64| foot.strength.iter().map(of).fold(0.0, f64::max);
        let at = [x as f64, y as f64];
        out.push(Press {
            id: c.id.to_string(),
            at,
            size: if c.rotation_deg == 90 { [h, b] } else { [b, h] },
            from_below: false,
            inside: 0.0,
            force: most(|a| a.n[1]),
            turns: [most(|a| largest(a.side)), most(|a| largest(a.m))],
            edges: edges(at),
        });
    }
    let bottom = r.top_z_mm.0 - r.thickness_mm.map_or(0, |t| t.0);
    for id in &r.piles {
        let q = p.structure.piles.iter().find(|q| &q.id == id);
        let f = forces.piles.iter().find(|f| &f.id == id);
        let (Some(q), Some(f)) = (q, f) else { continue };
        let up: Vec<f64> = f.up.iter().map(|v| v.0 * 1e3).collect();
        let at = [q.x_mm.0 as f64, q.y_mm.0 as f64];
        out.push(Press {
            id: q.id.to_string(),
            at,
            size: size(&q.section),
            from_below: true,
            inside: (q.head_z_mm.0 - bottom).max(0) as f64,
            force: acts.ends.worst(&up)[0].0,
            turns: [0.0; 2],
            edges: edges(at),
        });
    }
    out
}

fn rect(a: sikkatu_model::Xy, b: sikkatu_model::Xy) -> Poly {
    sikkatu_geom::ortho::Rect::new(a.0 .0, a.1 .0, b.0 .0, b.1 .0).poly()
}

/// The beams whose top is at the height `top`, each with half of its width; round the slab of a
/// terrace on a roof also those it ends in the side of, where the floor steps down (PR 5.7).
fn beams(p: &Project, top: i64) -> Vec<(Axis, f64)> {
    let at = |n: &Node| {
        let of = |id| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
        Some(Pt::new(of(&n.x)?, of(&n.y)?))
    };
    let steps = p.structure.slabs.iter().any(|s| {
        let level = p.levels.iter().find(|l| l.id == s.level);
        s.drop_mm.0 > 0 && level.is_some_and(|l| s.top(l).0 == top)
    });
    let all = p.structure.beams.iter().filter(|b| {
        let level = p.levels.iter().find(|l| l.id == b.level);
        let Some(at) = level.map(|l| b.top(l).0) else {
            return false;
        };
        let deep = p.lib.sections.iter().find(|s| s.id == b.section);
        let step = steps && at > top && deep.is_some_and(|s| at - s.h_mm.0 < top);
        at == top || step
    });
    let of = |b: &sikkatu_model::Beam| {
        let size = p.lib.sections.iter().find(|s| s.id == b.section)?;
        Some((Axis::of(at(&b.a)?, at(&b.b)?), size.b_mm.0 as f64 / 2.0))
    };
    all.filter_map(of).collect()
}

/// The most shear force at the edges of a slab, N by the millimetre: half of the way between its
/// beams has its load go to each of them, and a wall may stand right beside one.
fn shear(p: &Project, ends: &Ends, id: &str, contour: &Poly) -> f64 {
    let area = contour.area() as f64;
    let mut even = Vec::new();
    let mut walls = Vec::new();
    for c in &p.loads.cases {
        let on = c.loads.iter().filter(|l| l.on() == id);
        let mut all = 0.0;
        let mut line = 0.0f64;
        for l in on {
            match l {
                Load::Line { kn_m, .. } => {
                    line = line.max(kn_m[0].0.max(kn_m[1].0));
                    all += l.kn();
                }
                _ => all += l.kn(),
            }
        }
        even.push(all * 1e3 / area);
        walls.push(line);
    }
    let points = contour.points();
    let span = |v: fn(&Pt) -> i64| {
        let of = points.iter().map(v);
        (of.clone().max().unwrap_or(0) - of.min().unwrap_or(0)) as f64
    };
    let short = span(|q| q.x).min(span(|q| q.y));
    let by = |f: &Vec<f64>, v: &[f64]| -> f64 { f.iter().zip(v).map(|(f, v)| f * v).sum() };
    let under = ends
        .strength
        .iter()
        .map(|f| by(f, &even) * short / 2.0 + by(f, &walls));
    under.fold(0.0, f64::max)
}
