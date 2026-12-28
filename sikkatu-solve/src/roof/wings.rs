// SPDX-License-Identifier: AGPL-3.0-or-later
//! The slopes of a roof over a house of two wings, an L of any proportions whose walls go along x
//! and y. Every slope stands on a wall of its own and is as steep as the others,
//! so that in plan each two of them meet along a line between their walls: a ridge between two
//! that look at each other, a hip over a corner of the house, a valley over a corner that looks
//! into it, and between the ends of two ridges of different height one more hip, that comes down
//! to no wall.
//!
//! The rafters lie in strips ([`places`]): one rafter goes up a slope to a ridge or to a hip,
//! there another one goes down the next slope to the eaves or into a valley, and from there on
//! the next one up again. All of them are as wide as the strip, so that every rafter has the next
//! one right before its end.

use sikkatu_model::roof::{edges, slopes_of, Edge, EdgeKind};
use sikkatu_model::{Level, Project, Roof, RoofKind};

use super::net::along_crease;
use super::shape::{
    beside, clear_between, clearest, joined, on_a_hip, Crease, Face, Keep, Posts, Rim, Shape, Side,
    Top, UnderRidge, CLEAR_MM,
};

/// The corners of the planes are whole millimetres, and so are their heights: a wall is no
/// farther than this from where the slope would come down to its top.
const NEAR_MM: f64 = 12.0;
/// The same between two lines in plan.
const ROUND_MM: f64 = 3.0;

/// A line a roof may stand on: the axis of an outside wall, or the open edge of a terrace.
struct Line {
    along_x: bool,
    pos: f64,
    lo: f64,
    hi: f64,
}

fn stands_on(p: &Project, top: &Level) -> Vec<Line> {
    let walls = p.arch.walls.iter();
    let walls = walls.filter(|w| w.external && w.level == top.id);
    let walls = walls.map(|w| (w.a, w.b));
    let rooms = p.arch.spaces.iter().filter(|s| s.level == top.id);
    let sides = rooms.flat_map(|s| {
        let n = s.contour.len();
        (0..n).map(move |i| (s.contour[i], s.contour[(i + 1) % n]))
    });
    let of = |(a, b): (sikkatu_model::Xy, sikkatu_model::Xy)| {
        let (a, b) = (
            [a.0 .0 as f64, a.1 .0 as f64],
            [b.0 .0 as f64, b.1 .0 as f64],
        );
        let along_x = a[1] == b[1];
        let k = usize::from(!along_x);
        ((a[1 - k] - b[1 - k]).abs() < 0.5).then(|| Line {
            along_x,
            pos: a[1 - k],
            lo: a[k].min(b[k]),
            hi: a[k].max(b[k]),
        })
    };
    walls.chain(sides).filter_map(of).collect()
}

/// The coordinate of a point along the eaves of a slope, and how far in it is.
fn on(f: &Face, p: [f64; 3]) -> [f64; 2] {
    let (s, across) = if f.along_x {
        (p[0], p[1])
    } else {
        (p[1], p[0])
    };
    [s, (across - f.foot) * f.inwards]
}

/// The slopes of the roof `r` with its band along the eaves (its tangent and how far in it goes)
/// over the storey `top`; `None` where they are not of the kind this module is about.
pub fn slopes(
    p: &Project,
    r: &Roof,
    top: &Level,
    tan: f64,
    band: Option<(f64, f64)>,
) -> Option<Shape> {
    let z = (top.elevation_mm.0 + top.height_mm.0) as f64;
    let eaves = r.overhang_mm.0 as f64;
    let planes = slopes_of(r);
    if planes.len() != r.planes.len() || !matches!(r.kind, RoofKind::Hip | RoofKind::Gable) {
        return None;
    }
    let lines = stands_on(p, top);
    let all = edges(&planes);
    // Which way each plane goes up, along which axis its eaves run and how steep it is.
    let way = |i: usize| -> Option<(bool, f64, f64)> {
        let [x, y] = planes[i].rise;
        let (along_x, up, aside) = if y.abs() > x.abs() {
            (true, y, x)
        } else {
            (false, x, y)
        };
        (aside.abs() < 0.01 * up.abs()).then_some((along_x, up.signum(), up.abs()))
    };
    // The plane above the line where a slope bends is that of the slope below it.
    let above = |i: usize| -> Option<usize> {
        let of = |e: &&Edge| e.kind == EdgeKind::Break && (e.plane == i || e.with == Some(i));
        let e = all.iter().find(of)?;
        if e.plane == i {
            e.with
        } else {
            Some(e.plane)
        }
    };
    let eaved = |i: usize| {
        all.iter()
            .any(|e| e.plane == i && e.kind == EdgeKind::Eaves)
    };
    let mut faces: Vec<Face> = Vec::new();
    for i in (0..planes.len()).filter(|i| eaved(*i)) {
        let (along_x, inwards, steep) = way(i)?;
        let own = band.map_or(tan, |b| b.0);
        if (steep - own).abs() > 0.01 {
            return None;
        }
        let up = match band {
            Some(_) => above(i).unwrap_or(i),
            None => i,
        };
        // Down to the top of the walls.
        let q = planes[i].ring()[0];
        let across = if along_x { q[1] } else { q[0] };
        let foot = across + (z - q[2]) / (own * inwards);
        let near = lines.iter().filter(|l| l.along_x == along_x).map(|l| l.pos);
        let foot = near
            .filter(|v| (v - foot).abs() <= NEAR_MM)
            .min_by(|a, b| (a - foot).abs().total_cmp(&(b - foot).abs()))?;
        faces.push(Face {
            along_x,
            foot,
            inwards,
            from: 0.0,
            to: 0.0,
            deep: 0.0,
            ends: [Side::Gable; 2],
            over: Vec::new(),
            under: Vec::new(),
            eaves,
            rake: 0.0,
            z,
            tan,
            band,
            deg: r.slope_deg.0,
            band_deg: r.edge.map_or(r.slope_deg.0, |e| e.slope_deg.0),
            planes: [i, up],
            keep: Keep::default(),
        });
    }
    faces.sort_by(|a, b| {
        let key = |f: &Face| (!f.along_x, f.inwards < 0.0);
        a.foot.total_cmp(&b.foot).then(key(a).cmp(&key(b)))
    });
    faces.sort_by_key(|f| !f.along_x);
    let owner: Vec<Option<usize>> = (0..planes.len())
        .map(|i| faces.iter().position(|f| f.planes.contains(&i)))
        .collect();
    if owner.contains(&None) {
        return None;
    }
    let face_of = |i: usize| owner[i];
    // Where slopes meet the way in is half of that between two walls that look at each other.
    let halves: Vec<f64> = faces
        .iter()
        .flat_map(|a| faces.iter().map(move |b| (a, b)))
        .filter(|(a, b)| a.along_x == b.along_x && a.inwards > 0.0 && b.inwards < 0.0)
        .map(|(a, b)| (b.foot - a.foot) / 2.0)
        .collect();
    let whole = |t: f64| -> Option<f64> {
        if (t + eaves).abs() <= NEAR_MM {
            return Some(-eaves);
        }
        let near = halves.iter().copied().filter(|h| (h - t).abs() <= ROUND_MM);
        near.min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
    };
    let mut creases: Vec<Crease> = Vec::new();
    for e in all
        .iter()
        .filter(|e| matches!(e.kind, EdgeKind::Hip | EdgeKind::Valley))
    {
        let valley = e.kind == EdgeKind::Valley;
        let (a, b) = (face_of(e.plane)?, face_of(e.with?)?);
        // The one along x first.
        let two = if faces[a].along_x { [a, b] } else { [b, a] };
        let (f, g) = (&faces[two[0]], &faces[two[1]]);
        if !f.along_x || g.along_x {
            return None;
        }
        let [lo, hi] = [e.a, e.b].map(|q| (on(f, q)[1], on(g, q)[1]));
        if (lo.0 - lo.1).abs() > ROUND_MM || (hi.0 - hi.1).abs() > ROUND_MM {
            return None;
        }
        let (lo, hi) = (lo.0.min(hi.0), lo.0.max(hi.0));
        let bend = |t: f64| band.is_some_and(|b| (t - b.1).abs() <= ROUND_MM);
        let own = |t: f64| if bend(t) { Some(t) } else { whole(t) };
        let (from, to) = (own(lo)?, own(hi)?);
        let c = Crease {
            valley,
            faces: two,
            corner: [g.foot, f.foot],
            way: [g.inwards, f.inwards],
            from,
            to,
        };
        // The two parts of one that bends are one.
        match creases
            .iter_mut()
            .find(|o| o.faces == two && o.valley == valley)
        {
            Some(o) => (o.from, o.to) = (o.from.min(from), o.to.max(to)),
            None => creases.push(c),
        }
    }
    // Two wings and no more: over a T or a U the check does not yet tell the slopes apart that go
    // up the same way.
    if creases.iter().filter(|c| c.valley).count() != 1 {
        return None;
    }
    // Those over the corners of the house round it, then the others.
    let mid = [0, 1].map(|k| {
        let own = creases.iter().map(|c| c.corner[k]);
        let (lo, hi) = (
            own.clone().fold(f64::MAX, f64::min),
            own.fold(f64::MIN, f64::max),
        );
        (lo + hi) / 2.0
    });
    creases.sort_by(|a, b| {
        let key = |c: &Crease| {
            let round = match (c.corner[0] > mid[0], c.corner[1] > mid[1]) {
                (false, false) => 0,
                (true, false) => 1,
                (true, true) => 2,
                (false, true) => 3,
            };
            (c.from >= 0.0, round)
        };
        key(a)
            .cmp(&key(b))
            .then(a.corner[0].total_cmp(&b.corner[0]))
            .then(a.corner[1].total_cmp(&b.corner[1]))
            .then(a.from.total_cmp(&b.from))
    });
    // The wall under the end of a gable: the one next to the edge of the roof there.
    let gable = |f: &Face, edge: f64, inside: f64| -> Option<f64> {
        const FAR_MM: f64 = 2_500.0;
        let (a, b) = (f.foot, f.foot + f.inwards * 200.0);
        let (a, b) = (a.min(b), a.max(b));
        let here = |l: &&Line| l.along_x != f.along_x && l.lo < b - 50.0 && l.hi > a + 50.0;
        let far = |l: &Line| (l.pos - edge) * inside;
        let near = lines.iter().filter(here).map(|l| (far(l), l.pos));
        let near = near.filter(|(d, _)| *d > -ROUND_MM && *d < FAR_MM);
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    };
    // The ends of the eaves of each slope, and its lines above and beside them. Beyond the walls
    // of the gables the roof goes on as far everywhere.
    let mut rakes: Vec<f64> = Vec::new();
    for (i, f) in faces.iter_mut().enumerate() {
        let own = |e: &&Edge| e.plane == f.planes[0] && e.kind == EdgeKind::Eaves;
        let along: Vec<f64> = all
            .iter()
            .filter(own)
            .flat_map(|e| [e.a, e.b])
            .map(|q| on(f, q)[0])
            .collect();
        let (lo, hi) = (
            along.iter().copied().fold(f64::MAX, f64::min),
            along.iter().copied().fold(f64::MIN, f64::max),
        );
        let mut ends = [(Side::Gable, 0.0); 2];
        let mut rake = 0.0f64;
        for (k, (edge, inside)) in [(lo, 1.0), (hi, -1.0)].into_iter().enumerate() {
            let k0 = usize::from(!f.along_x);
            let meets = |c: &&Crease| {
                let at = c.corner[k0] - c.way[k0] * eaves;
                c.faces.contains(&i) && c.from < 0.0 && (at - edge).abs() <= NEAR_MM
            };
            ends[k] = match creases.iter().find(meets) {
                Some(c) => {
                    let side = if c.valley { Side::Valley } else { Side::Hip };
                    (side, c.corner[k0])
                }
                None => {
                    let at = gable(f, edge, inside)?;
                    rakes.push((at - edge).abs());
                    rake = rake.max((at - edge).abs());
                    (Side::Gable, at)
                }
            };
        }
        (f.from, f.to, f.rake) = (ends[0].1, ends[1].1, rake);
        f.ends = ends.map(|e| e.0);
        if f.to - f.from < 1.0 {
            return None;
        }
    }
    if rakes.iter().any(|r| (r - rakes[0]).abs() > NEAR_MM) {
        return None;
    }
    let mut ridges: Vec<Top> = Vec::new();
    for e in all.iter().filter(|e| e.kind == EdgeKind::Ridge) {
        let (a, b) = (face_of(e.plane)?, face_of(e.with?)?);
        let (f, g) = (&faces[a], &faces[b]);
        if f.along_x != g.along_x || f.inwards == g.inwards {
            return None;
        }
        let (pos, deep) = ((f.foot + g.foot) / 2.0, (f.foot - g.foot).abs() / 2.0);
        let k = usize::from(!f.along_x);
        let end = |q: [f64; 3]| -> Option<f64> {
            let s = q[k];
            let of = creases.iter().flat_map(|c| [c.from, c.to].map(|t| (c, t)));
            let nodes = of
                .filter(|(_, t)| (t - deep).abs() < 0.01)
                .map(|(c, t)| {
                    [
                        c.corner[k] + c.way[k] * t,
                        c.corner[1 - k] + c.way[1 - k] * t,
                    ]
                })
                .filter(|v| (v[1] - pos).abs() < 0.01)
                .map(|v| v[0]);
            let near = nodes.filter(|v| (v - s).abs() <= ROUND_MM);
            let near = near.min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs()));
            // Over a gable it ends over the wall.
            near.or_else(|| {
                let at = [f.from, f.to].into_iter().zip(f.ends);
                let at = at.filter(|(_, e)| *e == Side::Gable).map(|x| x.0);
                at.min_by(|a, b| (a - s).abs().total_cmp(&(b - s).abs()))
            })
        };
        let (u, v) = (end(e.a)?, end(e.b)?);
        ridges.push(Top {
            along_x: f.along_x,
            pos,
            lo: u.min(v),
            hi: u.max(v),
            z: z + f.rise(deep),
            deep,
            faces: [a.min(b), a.max(b)],
        });
    }
    // Over a square part of the house four slopes come to one point: a ridge without a length,
    // for what meets there to have a place in common.
    let ends = creases.iter().flat_map(|c| [(c, c.from), (c, c.to)]);
    let ends: Vec<([f64; 2], usize)> = ends
        .filter(|(_, t)| *t > 0.0)
        .map(|(c, t)| (along_crease(c, t), c.faces[0]))
        .collect();
    let one = |p: &[f64; 2], q: &[f64; 2]| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < 0.01;
    for (n, (p, _)) in ends.iter().enumerate() {
        let at = |r: &Top| {
            let (s, across) = if r.along_x {
                (p[0], p[1])
            } else {
                (p[1], p[0])
            };
            (across - r.pos).abs() < 0.01 && s > r.lo - 0.01 && s < r.hi + 0.01
        };
        let here = ends.iter().filter(|(q, _)| one(p, q));
        if ends[..n].iter().any(|(q, _)| one(p, q)) || here.clone().count() < 3 {
            continue;
        }
        if ridges.iter().any(at) {
            continue;
        }
        let mut two: Vec<usize> = here.map(|(_, i)| *i).collect();
        two.sort_unstable();
        two.dedup();
        let [a, b] = two[..] else { return None };
        let (f, g) = (&faces[a], &faces[b]);
        let deep = (f.foot - g.foot).abs() / 2.0;
        ridges.push(Top {
            along_x: true,
            pos: (f.foot + g.foot) / 2.0,
            lo: p[0],
            hi: p[0],
            z: z + f.rise(deep),
            deep,
            faces: [a, b],
        });
    }
    ridges.sort_by(|a, b| {
        b.z.total_cmp(&a.z)
            .then(a.along_x.cmp(&b.along_x))
            .then(a.lo.total_cmp(&b.lo))
    });
    for (i, f) in faces.iter_mut().enumerate() {
        let k = usize::from(!f.along_x);
        for c in creases.iter().filter(|c| c.faces.contains(&i)) {
            let at = |t: f64| c.corner[k] + c.way[k] * t;
            let (a, b) = (at(c.from.max(0.0)), at(c.to));
            let rim = Rim {
                lo: a.min(b),
                hi: a.max(b),
                s: c.corner[k],
                way: c.way[k],
                t: 0.0,
            };
            if c.valley {
                f.under.push(rim);
            } else {
                f.over.push(rim);
            }
        }
        for r in ridges.iter().filter(|r| r.faces.contains(&i)) {
            f.over.push(Rim {
                lo: r.lo,
                hi: r.hi,
                s: r.lo,
                way: 0.0,
                t: r.deep,
            });
        }
        f.over
            .sort_by(|a, b| a.lo.total_cmp(&b.lo).then(a.hi.total_cmp(&b.hi)));
        f.under.sort_by(|a, b| a.lo.total_cmp(&b.lo));
        f.deep = f
            .over
            .iter()
            .flat_map(|r| [r.at(r.lo), r.at(r.hi)])
            .fold(0.0, f64::max);
        // Its upper edge goes on without a gap from end to end.
        let whole = f.over.windows(2).all(|w| (w[0].hi - w[1].lo).abs() < 0.01);
        let (lo, hi) = f.reach();
        let under = f.under.iter().map(|r| r.lo).fold(f.from, f64::min);
        let beyond = f.under.iter().map(|r| r.hi).fold(f.to, f64::max);
        if !whole || f.over.is_empty() || (lo - under).abs() > 0.01 || (hi - beyond).abs() > 0.01 {
            return None;
        }
    }
    let end = |k: usize, most: bool| {
        let own = lines.iter().map(|l| match (l.along_x == (k == 0), most) {
            (true, false) => l.lo,
            (true, true) => l.hi,
            _ => l.pos,
        });
        if most {
            own.fold(f64::MIN, f64::max)
        } else {
            own.fold(f64::MAX, f64::min)
        }
    };
    Some(Shape {
        faces,
        creases,
        ridges,
        kind: r.kind,
        whole: false,
        posts: Posts::default(),
        around: [end(0, false), end(1, false), end(0, true), end(1, true)],
        under: Vec::new(),
        columns: Vec::new(),
        floor: 0.0,
        at_ridge: UnderRidge::default(),
    })
}

/// A part of a slope a strip of rafters goes over: where along its eaves the strip begins and
/// ends there.
#[derive(Clone, Copy, Debug)]
struct Cell {
    face: usize,
    a: f64,
    b: f64,
}

/// Rafters one after another from eaves to eaves, or from a valley, over all slopes they cross.
#[derive(Clone, Debug)]
struct Strip {
    wide: f64,
    cells: Vec<Cell>,
}

/// What is at an end of a strip: the rafter over the wall of a gable, the corner of the house
/// where a hip ends and the rafters on it get shorter and shorter, or a place where hips, valleys
/// and ridges meet, on one of the slopes at the least.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Gable,
    Corner,
    /// How much of a bay the nearest rafter stays away from there, and how far at the least.
    Open(f64, f64),
}

/// Two places along the eaves are one.
const SAME_MM: f64 = 0.5;

impl Shape {
    /// What is beyond the lines a slope ends at above and below the place `s` along its eaves:
    /// the next slope, and where along its eaves that is.
    fn beyond(&self, i: usize, s: f64) -> Vec<(usize, f64)> {
        let k = usize::from(!self.faces[i].along_x);
        let other = |two: [usize; 2]| if two[0] == i { two[1] } else { two[0] };
        let within = |v: f64, lo: f64, hi: f64| v >= lo - SAME_MM && v <= hi + SAME_MM;
        let mut out: Vec<(usize, f64)> = Vec::new();
        for r in self.ridges.iter().filter(|r| r.faces.contains(&i)) {
            if within(s, r.lo, r.hi) {
                out.push((other(r.faces), s));
            }
        }
        for c in self.creases.iter().filter(|c| c.faces.contains(&i)) {
            let t = (s - c.corner[k]) * c.way[k];
            if within(t, c.from.max(0.0), c.to) {
                out.push((other(c.faces), c.corner[1 - k] + c.way[1 - k] * t));
            }
        }
        out
    }

    /// The strips of its rafters: each as wide on every slope it goes over.
    fn strips(&self) -> Vec<Strip> {
        // Where one ends on any of the slopes it ends on all of them.
        let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); self.faces.len()];
        let mut left: Vec<(usize, f64)> = Vec::new();
        for (i, f) in self.faces.iter().enumerate() {
            let rims = f.over.iter().chain(&f.under);
            left.extend(rims.flat_map(|r| [(i, r.lo), (i, r.hi)]));
            left.extend([(i, f.from), (i, f.to)]);
        }
        const MOST: usize = 4_096;
        for _ in 0..MOST {
            let Some((i, s)) = left.pop() else { break };
            if cuts[i].iter().any(|v| (v - s).abs() < SAME_MM) {
                continue;
            }
            cuts[i].push(s);
            left.extend(self.beyond(i, s));
        }
        let mut cells: Vec<Cell> = Vec::new();
        for (i, own) in cuts.iter_mut().enumerate() {
            own.sort_by(f64::total_cmp);
            let own = own.windows(2).map(|w| Cell {
                face: i,
                a: w[0],
                b: w[1],
            });
            cells.extend(own);
        }
        let mut out: Vec<Strip> = Vec::new();
        let mut taken = vec![false; cells.len()];
        for n in 0..cells.len() {
            if taken[n] {
                continue;
            }
            taken[n] = true;
            let mut own = vec![cells[n]];
            let mut at = 0;
            while let Some(c) = own.get(at).copied() {
                at += 1;
                // By a point in the middle, and one a little farther to its end.
                let mid = (c.a + c.b) / 2.0;
                let more = mid + (c.b - c.a) / 4.0;
                let (here, there) = (self.beyond(c.face, mid), self.beyond(c.face, more));
                for ((face, s), (_, t)) in here.into_iter().zip(there) {
                    let next = (0..cells.len()).find(|m| {
                        let o = &cells[*m];
                        o.face == face && o.a < s && s < o.b
                    });
                    let Some(m) = next.filter(|m| !taken[*m]) else {
                        continue;
                    };
                    taken[m] = true;
                    let o = cells[m];
                    own.push(if t > s {
                        o
                    } else {
                        Cell {
                            a: o.b,
                            b: o.a,
                            ..o
                        }
                    });
                }
            }
            out.push(Strip {
                wide: (cells[n].b - cells[n].a).abs(),
                cells: own,
            });
        }
        out
    }

    /// What is where the cell ends that comes to `s` from the side of `from`.
    fn at_end(&self, c: &Cell, s: f64) -> End {
        let plates = self.posts.plates;
        let f = &self.faces[c.face];
        for (v, side) in [f.from, f.to].into_iter().zip(f.ends) {
            if side == Side::Gable && (v - s).abs() < SAME_MM {
                return End::Gable;
            }
        }
        let t = f.top(s);
        if t < SAME_MM {
            return End::Corner;
        }
        // Where a valley comes down to the walls its shoe is on the concrete: the plate beside
        // that begins with the angle of the first rafter, or a rafter of steel has a shoe of its
        // own. On the valley itself they are nearer.
        let foot = if plates { 380.0 } else { 260.0 };
        let hung = if plates { 200.0 } else { 0.0 };
        let k = usize::from(!f.along_x);
        let own = self
            .creases
            .iter()
            .filter(|o| o.valley && o.faces.contains(&c.face));
        if own.clone().any(|o| (o.corner[k] - s).abs() < SAME_MM) {
            let on_wall = f.low((c.a + c.b) / 2.0) < 0.0;
            return End::Open(0.5, if on_wall { foot } else { hung });
        }
        // The top of two hips at the end of a ridge: plates along all three, and those along the
        // ridge are longer, seen from above.
        const ON_HIP: f64 = 0.4;
        // At the top of a valley all of them are at the ridge and in its narrow corners.
        const AT_STAR: f64 = 0.6;
        let ends = self.creases.iter().flat_map(|c| [(c, c.from), (c, c.to)]);
        let mut ends = ends.filter(|(c, v)| (v - t).abs() < SAME_MM && self.is_at(c, *v, f, s));
        let star = |c: &Crease, v: f64| {
            let p = along_crease(c, v);
            self.creases.iter().filter(|o| o.valley).any(|o| {
                let q = along_crease(o, o.to);
                (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < SAME_MM
            })
        };
        if plates && ends.any(|(c, v)| star(c, v)) {
            return End::Open(AT_STAR, self.posts.rooms.star_mm);
        }
        let here = |c: &&Crease| (c.to - t).abs() < SAME_MM && self.is_at(c, c.to, f, s);
        let mut tops = self.creases.iter().filter(here);
        let hips = plates && tops.clone().count() > 1 && tops.all(|c| !c.valley);
        if !hips {
            return End::Open(0.5, 0.0);
        }
        let mid = (c.a + c.b) / 2.0;
        let level = f
            .over
            .iter()
            .any(|r| r.way == 0.0 && r.lo < mid && mid < r.hi);
        if level {
            End::Open(1.0 - ON_HIP, self.posts.rooms.hips_mm)
        } else {
            End::Open(ON_HIP, self.posts.rooms.hips_mm)
        }
    }

    /// Whether the place so far in on a hip or a valley is right over `s` on the slope `f`.
    fn is_at(&self, c: &Crease, t: f64, f: &Face, s: f64) -> bool {
        let p = [0, 1].map(|k| c.corner[k] + c.way[k] * t);
        let [u, v] = on(f, [p[0], p[1], 0.0]);
        (u - s).abs() < SAME_MM && (v - t).abs() < SAME_MM
    }

    /// Where the rafters of every slope lie, by strips: no farther than `step` from each other,
    /// none shorter than `least`, with room for what holds the hips, the valleys and the ridges
    /// where those meet, and clear of the heads of posts.
    pub(super) fn in_strips(&self, step: f64, least: f64) -> Vec<Vec<f64>> {
        /// A bay may be so much wider than a step beside a strip too narrow for a rafter.
        const WIDEST: f64 = 1.2;
        /// No nearer than that to where members meet.
        const NEAREST: f64 = 0.4;
        let strips = self.strips();
        // What the nearest rafter leaves free at both ends of each: the least of what any of its
        // slopes asks for, for the sum over two strips side by side is a bay.
        let ends: Vec<[End; 2]> = strips
            .iter()
            .map(|x| {
                let of = |k: usize| {
                    let all = x.cells.iter();
                    let all = all.map(|c| self.at_end(c, if k == 0 { c.a } else { c.b }));
                    let all: Vec<End> = all.collect();
                    let far = |e: &End| match e {
                        End::Open(_, least) => *least,
                        _ => 0.0,
                    };
                    if all.contains(&End::Gable) {
                        End::Gable
                    } else if all.contains(&End::Corner) {
                        End::Corner
                    } else {
                        let most = all.iter().copied().max_by(|a, b| far(a).total_cmp(&far(b)));
                        most.unwrap_or(End::Open(0.5, 0.0))
                    }
                };
                [of(0), of(1)]
            })
            .collect();
        let mut out: Vec<Vec<f64>> = vec![Vec::new(); self.faces.len()];
        // A strip so narrow that no rafter has room there: right where it begins one does on the
        // slope it is on twice.
        let empty = |i: usize| {
            let least = ends[i].map(|e| match e {
                End::Open(_, least) => least,
                _ => f64::NEG_INFINITY,
            });
            let least = least[0] + least[1];
            // Where the ends need more than that together the plates go on from one to the other.
            least >= 0.0 && strips[i].wide <= least.max((WIDEST - (1.0 - NEAREST)) * step)
        };
        for (i, x) in strips.iter().enumerate() {
            let put = |out: &mut Vec<Vec<f64>>, u: f64| {
                for c in &x.cells {
                    let s = c.a + (c.b - c.a) * u / x.wide;
                    let f = &self.faces[c.face];
                    if f.top(s) - f.low(s).max(0.0) >= least {
                        out[c.face].push(s);
                    }
                }
            };
            if empty(i) {
                for (f, g) in self.faces.iter().enumerate() {
                    let own: Vec<&Cell> = x.cells.iter().filter(|c| c.face == f).collect();
                    let ends = |c: &Cell| [c.a, c.b];
                    let twice = own.iter().enumerate().find_map(|(k, c)| {
                        own[k + 1..].iter().find_map(|o| {
                            let same = |v: &f64| ends(o).iter().any(|w| (w - v).abs() < SAME_MM);
                            ends(c).into_iter().find(same)
                        })
                    });
                    if let Some(s) = twice.filter(|s| g.top(*s) >= least) {
                        out[f].push(s);
                    }
                }
                continue;
            }
            // How free a place of the strip is on each of its slopes.
            let free = |u: f64| {
                let of = |c: &Cell| self.free(c.face, c.a + (c.b - c.a) * u / x.wide);
                x.cells.iter().map(of).fold(1.0, f64::min)
            };
            // Between two rafters of timber near by there may have to be room for a beam.
            let bay = if self.posts.plates { 510.0 } else { 0.0 };
            for u in along(x.wide, ends[i], [bay, step], least, &free) {
                put(&mut out, u);
            }
        }
        for v in &mut out {
            v.sort_by(f64::total_cmp);
            v.dedup_by(|a, b| (*a - *b).abs() < SAME_MM);
        }
        out
    }

    /// How much of the room it needs beside the posts a rafter has whose ends are at `s`.
    fn free(&self, i: usize, s: f64) -> f64 {
        let f = &self.faces[i];
        let k = usize::from(!f.along_x);
        let mut out = 1.0f64;
        let ridges = self.ridges.iter().zip(&self.posts.ridges);
        for (r, posts) in ridges.filter(|(r, _)| r.faces.contains(&i)) {
            if s >= r.lo - SAME_MM && s <= r.hi + SAME_MM {
                let far = posts.iter().map(|p| (p - s).abs() / CLEAR_MM);
                out = far.fold(out, f64::min);
            }
        }
        let creases = self.creases.iter().zip(&self.posts.creases);
        for (c, posts) in creases.filter(|(c, _)| c.faces.contains(&i)) {
            let t = (s - c.corner[k]) * c.way[k];
            if t < c.from.max(0.0) || t > c.to {
                continue;
            }
            // On a valley they come to its side beyond their axis, on a hip before that.
            let far = |p: &f64| beside(if c.valley { 2.0 * p - t } else { t }, *p);
            out = posts.iter().map(far).fold(out, f64::min);
            out = out.min(joined(f.band, t, c.valley));
        }
        out
    }
}

/// Where rafters lie in a strip `wide` with that at its ends, from the first of these: no farther
/// than `step` from each other, or a little farther where they would else be nearer than `bay`, as
/// `free` of what is under them as can be.
fn along(
    wide: f64,
    ends: [End; 2],
    [bay, step]: [f64; 2],
    least: f64,
    free: &dyn Fn(f64) -> f64,
) -> Vec<f64> {
    const WIDEST: f64 = 1.2;
    const MORE: usize = 6;
    const CLOSEST: f64 = 0.4;
    /// The angles beside two rafters take so much of the bay a beam does.
    const ANGLES: f64 = 0.5;
    /// So much farther from the ends of the strip where there is no room any nearer.
    const FARTHER: f64 = 0.45;
    // One in a gable is where it is.
    let inside = |u: f64| {
        let first = ends[0] == End::Gable && u < SAME_MM;
        !first && (ends[1] != End::Gable || u < wide - SAME_MM)
    };
    let free = &|u: f64| if inside(u) { free(u) } else { 1.0 };
    if let Some(k) = ends.iter().position(|e| *e == End::Corner) {
        // From where the hip ends down to its foot.
        let (part, far) = match ends[1 - k] {
            End::Open(v, far) => (v, far),
            _ => (0.5, 0.0),
        };
        let at = |t: f64| if k == 0 { t } else { wide - t };
        let own = part * step;
        let first = [own, own.max(0.8 * step)];
        let short = if far > 0.0 {
            // The first of them so far from the top however close they are.
            let own = own.max(far);
            let first = [0.0, first[1] - own.min(first[1])];
            on_a_hip(wide - own, step, least, 0.0, first, &|t| free(at(t)))
        } else {
            on_a_hip(wide, step, least, part, first, &|t| free(at(t)))
        };
        return short.into_iter().map(at).collect();
    }
    let part = |e: End| match e {
        End::Open(v, far) => [v, far],
        _ => [0.0; 2],
    };
    let ([a, near], [b, far]) = (part(ends[0]), part(ends[1]));
    // So many of them, with bays all alike but for those at the ends.
    let of = |n: usize| -> Vec<f64> {
        let bays = (n - 1) as f64 + a + b;
        if bays <= 0.0 {
            return vec![0.0];
        }
        let bay = wide / bays;
        let (lo, hi) = ((a * bay).max(near), (b * bay).max(far));
        if n == 1 {
            return vec![if hi > b * bay { wide - hi } else { lo }];
        }
        if lo > a * bay || hi > b * bay {
            let bay = (wide - lo - hi) / (n - 1) as f64;
            return (0..n).map(|i| lo + i as f64 * bay).collect();
        }
        (0..n).map(|i| (a + i as f64) * bay).collect()
    };
    let first = (1..).find(|n| wide / ((*n - 1) as f64 + a + b).max(1e-9) <= step + 1e-6);
    let mut first = first.unwrap_or(1);
    let bay_of = |n: usize| wide / ((n - 1) as f64 + a + b).max(1e-9);
    if first > 2 && bay_of(first) < bay && bay_of(first - 1) <= WIDEST * step {
        first -= 1;
    }
    // None nearer to the next than that: the angles of both have room between them.
    let closest = (CLOSEST * step).max(ANGLES * bay);
    let apart = |v: &Vec<f64>| v.windows(2).all(|w| w[1] - w[0] >= closest);
    while first > 1 && !apart(&of(first)) {
        first -= 1;
    }
    let many = (first..=first + MORE).map(of);
    let even = clearest(
        many.enumerate()
            .filter(|(i, v)| *i == 0 || apart(v))
            .map(|x| x.1),
        free,
    );
    if even.iter().all(|u| free(*u) >= 1.0) {
        return even;
    }
    let open = [a, b].map(|v| if v > 0.0 { v + FARTHER } else { v });
    let lay = |ends, most| clear_between(wide, ends, [near, far], [closest, step, most], free);
    let ways = [
        lay([a, b], step),
        even,
        lay(open, step),
        lay(open, WIDEST * step),
    ];
    clearest(ways.into_iter().filter(|v| !v.is_empty()), free)
}
