// SPDX-License-Identifier: AGPL-3.0-or-later
//! The house as one sees it from outside: its smooth faces ([`super::blocks`]), the doors and
//! windows in them, and its roofs. [`crate::view`] then finds what of all that is hidden.

use std::collections::BTreeMap;

use sikkatu_model::facade::type_of;
use sikkatu_model::roof::{slopes_of, upright_mm, Slope};
use sikkatu_model::solid::{Solid, P3};
use sikkatu_model::{Opening, OpeningKind, OpeningType, Operation, Project, RoofKind};

use super::blocks::{faces, ground, seen, tops, Body, Kind, Look};
use super::storey::{Along, Box4};
use crate::paper::{far, P2};

/// How many sashes a window has one beside another, or a door leaves, by how it opens and how wide
/// it is: as the file of the model has them.
pub fn leaves(kind: OpeningKind, op: Operation, wide_mm: i64) -> usize {
    const SASH_MM: i64 = 700;
    const TWO_MM: i64 = 2400;
    const DOOR_MM: i64 = 1500;
    match (kind, op) {
        (_, Operation::Fixed) | (OpeningKind::Door, Operation::Hinged) => 1,
        (OpeningKind::Window, Operation::Hinged) => match wide_mm {
            w if w <= SASH_MM => 1,
            w if w <= 2 * SASH_MM => 2,
            _ => 3,
        },
        (OpeningKind::Door, _) => 1 + usize::from(wide_mm >= DOOR_MM),
        (OpeningKind::Window, _) => 2 + 2 * usize::from(wide_mm > TWO_MM),
    }
}

/// The bars of the frame of a window and of a door, millimetres.
const BAR_MM: f64 = 60.0;

/// The lines of a door or a window in its opening `u` by `z`: its frame, its sashes, what of a door
/// is glass.
pub(super) fn frame_lines(
    o: &Opening,
    ty: Option<&OpeningType>,
    u: [f64; 2],
    z: [f64; 2],
) -> Vec<[P2; 2]> {
    let op = ty.map_or(Operation::Hinged, |t| t.operation_or_default());
    let n = leaves(o.kind, op, o.width_mm.0);
    let mut out = Vec::new();
    let mut ring = |[x0, y0, x1, y1]: Box4| {
        let q = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        out.extend((0..4).map(|i| [q[i], q[(i + 1) % 4]]));
    };
    let glass = o.kind == OpeningKind::Window || ty.is_some_and(OpeningType::glazed);
    let foot = if o.kind == OpeningKind::Door {
        0.0
    } else {
        BAR_MM
    };
    let inner = [u[0] + BAR_MM, z[0] + foot, u[1] - BAR_MM, z[1] - BAR_MM];
    ring(inner);
    let one = (inner[2] - inner[0]) / n as f64;
    for i in 0..n {
        let from = inner[0] + one * i as f64;
        let leaf = [from, inner[1], from + one, inner[3]];
        if glass {
            // The pane in its sash.
            let bar = BAR_MM * 0.8;
            ring([leaf[0] + bar, leaf[1] + bar, leaf[2] - bar, leaf[3] - bar]);
        }
        if i > 0 {
            ring([from, leaf[1], from, leaf[3]]);
        }
    }
    out
}

/// The panes among such lines, their inner rings, with the corners where `on` puts them.
pub(super) fn panes(lines: &[[P2; 2]], on: &dyn Fn(P2) -> P2) -> Vec<Vec<P2>> {
    let rings = lines.as_chunks::<4>().0.iter().skip(1);
    let all = rings.map(|r| r.map(|l| on(l[0])).to_vec());
    // The line between two sashes is a ring of no width.
    all.filter(|r| (r[0][0] - r[1][0]).abs() > 1.0).collect()
}

/// The doors and windows where they stand in their walls, no nearer than `cut`.
pub(super) fn fillings(p: &Project, from: &Look, cut: f64, out: &mut Vec<Body>) {
    for o in &p.arch.openings {
        let host = p.arch.walls.iter().find(|w| w.id == o.host);
        let Some((w, line)) = host.and_then(|w| Some((w, Along::of(w)?))) else {
            continue;
        };
        let looks = line.out[0] * from.out[0] + line.out[1] * from.out[1];
        let level = p.levels.iter().find(|l| l.id == w.level);
        let (Some(l), Some(wall)) = (level, type_of(p, w)) else {
            continue;
        };
        if looks.abs() < 0.5 {
            continue;
        }
        let ty = p.lib.opening_types.iter().find(|t| t.id == o.opening_type);
        let [inside, core] = wall.faces();
        let half = ty.map_or(75.0, |t| t.depth_or_default().0 as f64) / 2.0;
        let q = (core - inside) / 2.0 + half * looks.signum();
        let deep = from.see(line.at(0.0, q))[1];
        if deep > cut {
            continue;
        }
        let ends = [o.offset_mm.0, o.offset_mm.0 + o.width_mm.0];
        let [a, b] = ends.map(|t| from.see(line.at(t as f64, 0.0))[0]);
        let u = [a.min(b), a.max(b)];
        let z = [o.sill_mm.0, o.head_mm.0].map(|v| (l.elevation_mm.0 + v) as f64);
        let q = [[u[0], z[0]], [u[1], z[0]], [u[1], z[1]], [u[0], z[1]]];
        let on = |v: P2| from.at(v[0], v[1], deep);
        let kind = match o.kind {
            OpeningKind::Door => Kind::Door,
            OpeningKind::Window => Kind::Window,
        };
        let lines = frame_lines(o, ty, u, z);
        out.push(Body {
            kind,
            id: o.id.as_str().to_string(),
            solid: Solid {
                faces: vec![q.iter().map(|v| on(*v)).collect()],
                edges: lines.iter().map(|l| l.map(on)).collect(),
            },
        });
    }
}

/// From line to line of what covers a roof, millimetres.
const COVER_MM: f64 = 400.0;

/// The roofs, each slope as thick as it is, and lines down the slopes: the ribs of its sheets or the
/// rows of its tiles.
pub(super) fn roofs(p: &Project, out: &mut Vec<Body>) {
    for r in &p.arch.roofs {
        let id = r.id.as_str().to_string();
        let thick = r.thickness_or_default().0 as f64;
        let mut lines = Vec::new();
        for s in slopes_of(r) {
            let up = upright_mm(r).unwrap_or(thick * s.long());
            let ring: Vec<P3> = s.ring().iter().map(|q| q.map(|v| v)).collect();
            out.push(Body {
                kind: Kind::Roof,
                id: id.clone(),
                solid: Solid::pushed(&ring, [0.0, 0.0, up]),
            });
            if r.kind != RoofKind::Flat {
                lines.extend(ribs(&s, up + 3.0));
            }
        }
        out.push(Body {
            kind: Kind::Cover,
            id,
            solid: Solid {
                faces: Vec::new(),
                edges: lines,
            },
        });
    }
}

/// Lines straight up a slope, so high over its underside.
fn ribs(s: &Slope, over: f64) -> Vec<[P3; 2]> {
    let [gx, gy] = s.rise;
    let long = (gx * gx + gy * gy).sqrt();
    if long < 1e-6 {
        return Vec::new();
    }
    let up = [gx / long, gy / long];
    let side = [-up[1], up[0]];
    let of = |q: &P3, w: P2| q[0] * w[0] + q[1] * w[1];
    let across: Vec<f64> = s.ring().iter().map(|q| of(q, side)).collect();
    let (lo, hi) = across
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let n = ((hi - lo) / COVER_MM).floor();
    let mut at = lo + (hi - lo - n * COVER_MM) / 2.0;
    let mut out = Vec::new();
    while at < hi {
        let mut on: Vec<f64> = Vec::new();
        for (i, a) in s.ring().iter().enumerate() {
            let b = &s.ring()[(i + 1) % s.ring().len()];
            let (u, v) = (of(a, side), of(b, side));
            if (u > at) != (v > at) {
                let t = (at - u) / (v - u);
                on.push(of(a, up) + (of(b, up) - of(a, up)) * t);
            }
        }
        on.sort_by(f64::total_cmp);
        for [a, b] in on.as_chunks::<2>().0 {
            let point = |t: f64| {
                let [x, y] = [0, 1].map(|c| side[c] * at + up[c] * t);
                [x, y, s.z(x, y) + over]
            };
            out.push([point(*a), point(*b)]);
        }
        at += COVER_MM;
    }
    out
}

/// Lines that are drawn already: where two bodies end at one place there is one line.
#[derive(Default)]
pub(super) struct Drawn {
    /// By the way a line goes and how far it is from the middle of everything.
    lines: BTreeMap<(i64, i64), Vec<P2>>,
}

impl Drawn {
    /// The parts of a line that are not drawn yet; from now on they are.
    pub fn left(&mut self, a: P2, b: P2) -> Vec<[P2; 2]> {
        const LEAST_MM: f64 = 2.0;
        let long = far(a, b);
        if long < LEAST_MM {
            return Vec::new();
        }
        let mut way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        if way[0] < -1e-9 || way[0] < 1e-9 && way[1] < 0.0 {
            way = way.map(|v| -v);
        }
        let of = |q: P2| q[0] * way[0] + q[1] * way[1];
        let off = a[0] * way[1] - a[1] * way[0];
        let key = ((way[1] * 2000.0).round() as i64, off.round() as i64);
        let near = |c: i64, d: i64| self.lines.get(&(key.0 + c, key.1 + d));
        let own = (-1..=1).flat_map(|c| (-1..=1).map(move |d| (c, d)));
        let there: Vec<P2> = own
            .filter_map(|(c, d)| near(c, d))
            .flatten()
            .copied()
            .collect();
        let ends = [of(a).min(of(b)), of(a).max(of(b))];
        let mut left = vec![ends];
        for [u, v] in there {
            let parts = |[s, t]: P2| [[s, t.min(u)], [s.max(v), t]];
            left = left.into_iter().flat_map(parts).collect();
            left.retain(|[s, t]| t - s > LEAST_MM);
        }
        self.lines.entry(key).or_default().push(ends);
        let on = |t: f64| [t * way[0] + off * way[1], t * way[1] - off * way[0]];
        left.into_iter().map(|q| q.map(on)).collect()
    }
}

/// All of the house one may see from there over the ground.
pub(super) fn bodies(p: &Project, from: &Look) -> Vec<Body> {
    let mut out = Vec::new();
    faces(&seen(p, false), from, ground(p), f64::MAX, &mut out);
    fillings(p, from, f64::MAX, &mut out);
    roofs(p, &mut out);
    out
}

/// All of it one may see from over the corner between two of its sides.
pub(super) fn all_round(p: &Project, two: [&Look; 2]) -> Vec<Body> {
    let mut out = Vec::new();
    let all = seen(p, false);
    for from in two {
        faces(&all, from, ground(p), f64::MAX, &mut out);
        fillings(p, from, f64::MAX, &mut out);
    }
    tops(&all, ground(p), &mut out);
    roofs(p, &mut out);
    out
}
