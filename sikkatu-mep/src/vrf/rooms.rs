// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rooms of a house as a machine sees them (PR 8.5): what is free between the walls and the
//! columns, what is behind every wall, and how high the slab, the beams or the roof are over any
//! place.

use sikkatu_geom::{without, Poly, Pt};
use sikkatu_model::facade::{type_of, ways};
use sikkatu_model::roof::{slopes_of, Slope};
use sikkatu_model::terrace::terrace_rules;
use sikkatu_model::{
    Node, OpeningKind, Project, RoofKind, RoomKind, SecId, SlabKind, Space, SpcId, Wall,
};

use super::rules::placement;

pub type P2 = [f64; 2];

pub(super) fn plus(a: P2, d: P2, by: f64) -> P2 {
    [a[0] + d[0] * by, a[1] + d[1] * by]
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn apart(a: P2, b: P2) -> f64 {
    libm::hypot(a[0] - b[0], a[1] - b[1])
}

/// A turned rectangle: its middle, the way of its width, half its width and half its depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub at: P2,
    pub along: P2,
    pub half: P2,
}

impl Rect {
    pub fn corners(&self) -> [P2; 4] {
        let across = [-self.along[1], self.along[0]];
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[u, v]| {
            let q = plus(self.at, self.along, u * self.half[0]);
            plus(q, across, v * self.half[1])
        })
    }

    /// A point in its own axes.
    fn own(&self, q: P2) -> P2 {
        let d = [q[0] - self.at[0], q[1] - self.at[1]];
        [dot(d, self.along), dot(d, [-self.along[1], self.along[0]])]
    }

    /// Whether the line from `a` to `b` goes through its inside.
    fn cut_by(&self, a: P2, b: P2) -> bool {
        let (a, b) = (self.own(a), self.own(b));
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for i in 0..2 {
            let half = self.half[i] - 1.0;
            let d = b[i] - a[i];
            if d.abs() < 1e-9 {
                if a[i].abs() >= half {
                    return false;
                }
                continue;
            }
            let (s, t) = ((-half - a[i]) / d, (half - a[i]) / d);
            from = from.max(s.min(t));
            to = to.min(s.max(t));
        }
        from < to
    }

    /// Whether two of them share more than an edge.
    pub fn meets(&self, other: &Rect) -> bool {
        let apart_by = |r: &Rect, s: &Rect| {
            let axes = [r.along, [-r.along[1], r.along[0]]];
            axes.iter().enumerate().any(|(i, axis)| {
                let on = s
                    .corners()
                    .map(|q| dot([q[0] - r.at[0], q[1] - r.at[1]], *axis));
                let least = on.iter().copied().fold(f64::INFINITY, f64::min);
                let most = on.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                least >= r.half[i] - 1.0 || most <= 1.0 - r.half[i]
            })
        };
        !(apart_by(self, other) || apart_by(other, self))
    }

    pub fn grown(&self, by: P2) -> Rect {
        Rect {
            half: [self.half[0] + by[0], self.half[1] + by[1]],
            ..*self
        }
    }
}

pub(super) fn holds(ring: &[P2], q: P2) -> bool {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a[1] > q[1]) != (b[1] > q[1]) {
            let x = a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            inside ^= q[0] < x;
        }
    }
    inside
}

/// How far from a line of `ring` a point is.
pub(super) fn from_ring(ring: &[P2], q: P2) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| from_line(ring[i], ring[(i + 1) % n], q))
        .fold(f64::INFINITY, f64::min)
}

pub(super) fn from_line(a: P2, b: P2, q: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let long = dot(d, d);
    let t = match long > 0.0 {
        true => (dot([q[0] - a[0], q[1] - a[1]], d) / long).clamp(0.0, 1.0),
        false => 0.0,
    };
    apart(plus(a, d, t), q)
}

/// A door or a window in a side of a room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoleIn {
    /// Along the side, mm.
    pub from: f64,
    pub to: f64,
    /// Its top over the floor.
    pub head: i64,
    pub window: bool,
}

/// A straight side of what is free in a room; the room is on the left of its way.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub a: P2,
    pub along: P2,
    pub long: f64,
    /// Into the room.
    pub inward: P2,
    pub holes: Vec<HoleIn>,
}

impl Side {
    pub fn at(&self, t: f64) -> P2 {
        plus(self.a, self.along, t)
    }
}

/// A room, free of its walls and of the columns in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Inner<'a> {
    pub space: &'a Space,
    /// The number of its storey, from 0.
    pub storey: usize,
    /// Its finished floor, mm over 0.000.
    pub floor: i64,
    pub ring: Vec<P2>,
    pub sides: Vec<Side>,
}

impl Inner<'_> {
    /// Whether a rectangle is all in the free part of the room.
    pub fn holds(&self, r: &Rect) -> bool {
        let n = self.ring.len();
        let near = |q: P2| holds(&self.ring, q) || from_ring(&self.ring, q) <= 1.5;
        r.corners().into_iter().all(near)
            && !(0..n).any(|i| r.cut_by(self.ring[i], self.ring[(i + 1) % n]))
    }

    /// The middle of the box round it.
    pub fn middle(&self) -> P2 {
        let [lo, hi] = self.span();
        [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]
    }

    /// The corners of the box round it.
    pub fn span(&self) -> [P2; 2] {
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for q in &self.ring {
            for i in 0..2 {
                lo[i] = lo[i].min(q[i]);
                hi[i] = hi[i].max(q[i]);
            }
        }
        [lo, hi]
    }

    /// How far one can go from `q` along `to` before a wall, and the side one comes to.
    pub fn way(&self, q: P2, to: P2) -> Option<(f64, usize, f64)> {
        let mut best: Option<(f64, usize, f64)> = None;
        for (i, s) in self.sides.iter().enumerate() {
            let turn = to[0] * s.along[1] - to[1] * s.along[0];
            if turn.abs() < 1e-9 {
                continue;
            }
            let d = [s.a[0] - q[0], s.a[1] - q[1]];
            let far = (d[0] * s.along[1] - d[1] * s.along[0]) / turn;
            let on = (d[0] * to[1] - d[1] * to[0]) / turn;
            let there = far > 1.0 && (-1.0..=s.long + 1.0).contains(&on);
            if there && best.is_none_or(|b| far < b.0) {
                best = Some((far, i, on));
            }
        }
        best
    }

    pub fn windows(&self) -> bool {
        self.sides.iter().flat_map(|s| &s.holes).any(|h| h.window)
    }
}

/// What is over the rooms of a storey.
#[derive(Clone, Debug)]
enum Over {
    /// A slab: its outline and its underside.
    Slab(Vec<P2>, i64),
    /// A beam.
    Beam(Rect, i64),
    /// A roof on rafters.
    Slope(Vec<P2>, Slope),
}

/// The house.
pub struct House<'a> {
    pub p: &'a Project,
    pub rooms: Vec<Inner<'a>>,
    /// By storey.
    over: Vec<Vec<Over>>,
}

fn ring_of(p: &Poly) -> Vec<P2> {
    p.points()
        .iter()
        .map(|q| [q.x as f64, q.y as f64])
        .collect()
}

fn as_poly(ring: &[P2]) -> Poly {
    let pts = ring.iter().map(|q| {
        let of = |v: f64| libm::round(v) as i64;
        Pt::new(of(q[0]), of(q[1]))
    });
    Poly::new(pts.collect())
}

fn contour(s: &Space) -> Poly {
    let c = s.contour.iter().map(|q| Pt::new(q.0 .0, q.1 .0));
    Poly::new(c.collect()).to_ccw()
}

/// The strip a wall takes of the plan with all that covers it, a little longer than its axis, so
/// that the corners are closed.
fn strip(p: &Project, w: &Wall) -> Option<Vec<P2>> {
    let (along, out) = ways(w)?;
    let (inside, outside) = match type_of(p, w) {
        Some(t) => (t.faces()[0], t.out_mm() as f64),
        None => (75.0, 75.0),
    };
    let ends = [w.a, w.b].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    let half = inside.max(outside);
    let (a, b) = (plus(ends[0], along, -half), plus(ends[1], along, half));
    Some(vec![
        plus(a, out, outside),
        plus(b, out, outside),
        plus(b, out, -inside),
        plus(a, out, -inside),
    ])
}

/// What of a beam is seen beside the walls under it: the lining of a wall covers what sticks out
/// of it a little.
fn seen(beam: &Rect, walls: &[Poly]) -> impl Iterator<Item = Rect> {
    const LITTLE: f64 = 60.0;
    let shapes =
        without(&as_poly(&beam.corners()).to_ccw(), walls).map_or(Vec::new(), |r| r.shapes);
    let beam = *beam;
    shapes.into_iter().filter_map(move |s| {
        let own = ring_of(&s.outer).into_iter().map(|q| beam.own(q));
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for q in own {
            for i in 0..2 {
                (lo[i], hi[i]) = (lo[i].min(q[i]), hi[i].max(q[i]));
            }
        }
        let half = [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0];
        let across = [-beam.along[1], beam.along[0]];
        let at = plus(beam.at, beam.along, (lo[0] + hi[0]) / 2.0);
        (half[0].min(half[1]) * 2.0 > LITTLE).then_some(Rect {
            at: plus(at, across, (lo[1] + hi[1]) / 2.0),
            half,
            ..beam
        })
    })
}

/// Whether the walls of a kind of room can hide machines over their ceiling, and nobody minds
/// their sound.
pub fn for_machines(kind: RoomKind) -> bool {
    use RoomKind::*;
    matches!(
        kind,
        Corridor | Hall | Utility | Storage | Bathroom | Toilet | Stair
    )
}

/// A room of the house and not a place outside it.
pub fn indoors(kind: RoomKind) -> bool {
    !matches!(kind, RoomKind::Terrace | RoomKind::Carport)
}

impl<'a> House<'a> {
    pub fn of(p: &'a Project) -> House<'a> {
        let mut h = House {
            p,
            rooms: Vec::new(),
            over: Vec::new(),
        };
        for (i, level) in p.levels.iter().enumerate() {
            let walls: Vec<&Wall> = p
                .arch
                .walls
                .iter()
                .filter(|w| w.level == level.id)
                .collect();
            let strips = walls.iter().filter_map(|w| strip(p, w));
            let strips: Vec<Poly> = strips.map(|s| as_poly(&s).to_ccw()).collect();
            h.over.push(h.lids(i, &strips));
            h.inner(i, &walls, strips);
        }
        h
    }

    fn node(&self, n: &Node) -> Option<P2> {
        let axis = |id| {
            let g = self.p.grid.iter().find(|g| &g.id == id)?;
            Some(g.pos_mm.0 as f64)
        };
        Some([axis(&n.x)?, axis(&n.y)?])
    }

    fn section(&self, id: &SecId) -> Option<[i64; 2]> {
        let s = self.p.lib.sections.iter().find(|s| &s.id == id)?;
        Some([s.b_mm.0, s.h_mm.0])
    }

    /// What is over a storey whose walls take `walls` of the plan.
    fn lids(&self, storey: usize, walls: &[Poly]) -> Vec<Over> {
        let p = self.p;
        let level = &p.levels[storey];
        let next = p.levels.get(storey + 1);
        let mut out = Vec::new();
        for s in &p.structure.slabs {
            let of = match s.kind {
                SlabKind::Floor => next.filter(|l| l.id == s.level),
                SlabKind::Roof => Some(level).filter(|l| l.id == s.level),
            };
            if let Some(l) = of {
                let ring = s.contour.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
                out.push(Over::Slab(ring.collect(), s.top(l).0 - s.thickness_mm.0));
            }
        }
        for b in &p.structure.beams {
            let floor = b.kind == sikkatu_model::BeamKind::Floor;
            let of = match floor {
                true => next.filter(|l| l.id == b.level),
                false => Some(level).filter(|l| l.id == b.level),
            };
            let (Some(l), Some(from), Some(to)) = (of, self.node(&b.a), self.node(&b.b)) else {
                continue;
            };
            let (long, Some([wide, high])) = (apart(from, to), self.section(&b.section)) else {
                continue;
            };
            if long < 1.0 {
                continue;
            }
            let rect = Rect {
                at: [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0],
                along: [(to[0] - from[0]) / long, (to[1] - from[1]) / long],
                half: [long / 2.0, wide as f64 / 2.0],
            };
            let under = b.top(l).0 - high;
            out.extend(seen(&rect, walls).map(|r| Over::Beam(r, under)));
        }
        let floor = level.elevation_mm.0 as f64;
        for r in p.arch.roofs.iter().filter(|r| r.kind != RoofKind::Flat) {
            for s in slopes_of(r) {
                let ring: Vec<P2> = s.ring().iter().map(|q| [q[0], q[1]]).collect();
                let mean = s.ring().iter().map(|q| q[2]).sum::<f64>() / ring.len().max(1) as f64;
                if mean > floor + 1500.0 {
                    out.push(Over::Slope(ring, s));
                }
            }
        }
        out
    }

    fn inner(&mut self, storey: usize, walls: &[&Wall], mut solid: Vec<Poly>) {
        let p = self.p;
        let level = &p.levels[storey];
        let (from, to) = (
            level.elevation_mm.0,
            level.elevation_mm.0 + level.height_mm.0,
        );
        for c in &p.structure.columns {
            if c.bottom_z_mm.0 >= to - 500 || c.top_z_mm.0 <= from + 500 {
                continue;
            }
            if let (Some(at), Some([b, h])) = (self.node(&c.node), self.section(&c.section)) {
                let half = match c.rotation_deg % 180 {
                    90 => [h as f64 / 2.0, b as f64 / 2.0],
                    _ => [b as f64 / 2.0, h as f64 / 2.0],
                };
                let along = [1.0, 0.0];
                solid.push(as_poly(&Rect { at, along, half }.corners()));
            }
        }
        for space in p.arch.spaces.iter().filter(|s| s.level == level.id) {
            let free = match without(&contour(space), &solid) {
                Ok(r) => r.shapes.into_iter().max_by_key(|s| s.outer.area()),
                Err(_) => None,
            };
            let Some(free) = free else { continue };
            let ring = ring_of(&free.outer.to_ccw());
            let mut sides = sides_of(&ring);
            for w in walls {
                self.holes(w, &mut sides);
            }
            self.rooms.push(Inner {
                space,
                storey,
                floor: from + terrace_rules().floor_mm,
                ring,
                sides,
            });
        }
    }

    /// The doors and windows of a wall in the sides that lie along it.
    fn holes(&self, w: &Wall, sides: &mut [Side]) {
        let Some((along, out)) = ways(w) else { return };
        let thick = type_of(self.p, w).map_or(150.0, |t| t.faces()[0] + t.out_mm() as f64);
        let a = [w.a.0 .0 as f64, w.a.1 .0 as f64];
        for s in sides {
            let turn = s.along[0] * along[1] - s.along[1] * along[0];
            let off = dot([s.a[0] - a[0], s.a[1] - a[1]], out).abs();
            if turn.abs() > 0.01 || off > thick + 5.0 {
                continue;
            }
            for o in self.p.arch.openings.iter().filter(|o| o.host == w.id) {
                let from = o.offset_mm.0 as f64;
                let ends = [from, from + o.width_mm.0 as f64].map(|t| {
                    let q = plus(a, along, t);
                    dot([q[0] - s.a[0], q[1] - s.a[1]], s.along)
                });
                let (from, to) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
                if to > 0.0 && from < s.long {
                    s.holes.push(HoleIn {
                        from,
                        to,
                        head: o.head_mm.0,
                        window: o.kind == OpeningKind::Window || o.sill_mm.0 > 0,
                    });
                }
            }
        }
    }

    pub fn room(&self, id: &SpcId) -> Option<&Inner<'a>> {
        self.rooms.iter().find(|r| &r.space.id == id)
    }

    /// The room of a storey a point is in, walls and all.
    pub fn at(&self, storey: usize, q: P2) -> Option<&Inner<'a>> {
        let here = |r: &&Inner| {
            let ring: Vec<P2> = ring_of(&contour(r.space));
            r.storey == storey && holds(&ring, q)
        };
        self.rooms.iter().find(here)
    }

    /// What is behind a side of a room: the kind of the room there, none outside.
    pub fn behind(&self, room: &Inner, s: &Side, t: f64) -> Option<RoomKind> {
        // Through the thickest inner wall.
        const BEHIND: f64 = 350.0;
        let there = self.at(room.storey, plus(s.at(t), s.inward, -BEHIND))?;
        indoors(there.space.kind).then_some(there.space.kind)
    }

    /// The lowest thing over a rectangle on a storey, mm over 0.000: a slab, a beam or the lining
    /// of a roof. None where a part of it has nothing over it, as in a stairwell.
    pub fn under(&self, storey: usize, r: &Rect) -> Option<i64> {
        let mut all: Vec<P2> = r.corners().to_vec();
        all.push(r.at);
        let level = &self.p.levels[storey];
        let framed = !self.p.structure.slabs.is_empty();
        let mut least = i64::MAX;
        for q in &all {
            let mut here: Option<i64> = None;
            let mut lower = |z: i64| here = Some(here.map_or(z, |h: i64| h.min(z)));
            for over in &self.over[storey] {
                match over {
                    Over::Slab(ring, z) if holds(ring, *q) || from_ring(ring, *q) < 1.0 => {
                        lower(*z);
                    }
                    Over::Slope(ring, s) if holds(ring, *q) => {
                        let z = s.z(q[0], q[1]) as i64 - placement().rafters_mm;
                        lower(z);
                    }
                    _ => {}
                }
            }
            // A house nobody has made a frame for has slabs as usual.
            if here.is_none() && !framed {
                let top = level.elevation_mm.0 + level.height_mm.0;
                here = Some(top - placement().slab_mm);
            }
            least = least.min(here?);
        }
        for over in &self.over[storey] {
            if let Over::Beam(b, z) = over {
                if b.meets(r) {
                    least = least.min(*z);
                }
            }
        }
        Some(least)
    }

    /// Whether the room is under a roof on rafters.
    pub fn under_slope(&self, room: &Inner) -> bool {
        let at = room.middle();
        let sloped = |o: &Over| matches!(o, Over::Slope(ring, _) if holds(ring, at));
        let slab = |o: &Over| matches!(o, Over::Slab(ring, _) if holds(ring, at));
        let over = &self.over[room.storey];
        over.iter().any(sloped) && !over.iter().any(slab)
    }
}

fn sides_of(ring: &[P2]) -> Vec<Side> {
    let n = ring.len();
    let one = |i: usize| {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let long = apart(a, b);
        let along = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        Side {
            a,
            along,
            long,
            inward: [-along[1], along[0]],
            holes: Vec::new(),
        }
    };
    (0..n).map(one).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use sikkatu_model::from_json_str;

    pub fn project(name: &str) -> Project {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let at = at.join(format!("../tests/fixtures/{name}/project.json"));
        from_json_str(&std::fs::read_to_string(at).unwrap()).unwrap()
    }

    fn id(n: u64) -> SpcId {
        SpcId::new(n)
    }

    fn rect(at: P2, half: P2) -> Rect {
        Rect {
            at,
            along: [1.0, 0.0],
            half,
        }
    }

    #[test]
    fn a_room_is_free_between_its_walls_and_columns() {
        let p = project("house-b");
        let h = House::of(&p);
        assert_eq!(h.rooms.len(), p.arch.spaces.len());
        // The second bedroom upstairs, 6600 to 10200 by 4000 to 7600 along the axes.
        let r = h.room(&id(9)).unwrap();
        let [lo, hi] = r.span();
        assert!(lo[0] > 6600.0 && hi[0] < 10200.0 && lo[1] > 4000.0 && hi[1] < 7600.0);
        assert_eq!(r.floor, 3162);
        assert!(r.windows());
        // All of it but its walls.
        let inside = as_poly(&r.ring).area() as f64 / 1e6;
        assert!((inside - r.space.net_area_m2.0).abs() < 0.3, "{inside}");
        // The middle is free, a wall is not.
        assert!(r.holds(&rect([8400.0, 5800.0], [500.0, 500.0])));
        assert!(!r.holds(&rect([6700.0, 5800.0], [500.0, 500.0])));
        // From the middle to the wall with the window and to the one of the corridor.
        let (south, side, _) = r.way([8400.0, 5800.0], [0.0, -1.0]).unwrap();
        assert!((1650.0..1800.0).contains(&south), "{south}");
        assert!(r.sides[side].holes.iter().any(|h| h.window));
        let (_, side, on) = r.way([8400.0, 5800.0], [0.0, 1.0]).unwrap();
        assert_eq!(h.behind(r, &r.sides[side], on), Some(RoomKind::Corridor));
        let west = r.way([8400.0, 5800.0], [-1.0, 0.0]).unwrap();
        assert_eq!(
            h.behind(r, &r.sides[west.1], west.2),
            Some(RoomKind::Bedroom)
        );
    }

    #[test]
    fn a_machine_goes_under_the_slab_the_beam_and_the_roof() {
        let p = project("house-b");
        let h = House::of(&p);
        // Under the slab of the second storey, 140 mm of it.
        let free = rect([4800.0, 5800.0], [300.0, 300.0]);
        assert_eq!(h.under(0, &free), Some(3100 - 140));
        // The beam between the living room and the bedrooms over it, 500 deep, crosses the room:
        // 6600 along x, from 4000 to 8800 along y.
        let under_beam = rect([6600.0, 5800.0], [300.0, 300.0]);
        assert_eq!(h.under(0, &under_beam), Some(3100 - 500));
        // Those in the walls stand no more in the way than the walls do.
        let by_wall = rect([3400.0, 5800.0], [320.0, 300.0]);
        assert_eq!(h.under(0, &by_wall), Some(3100 - 140));
        // The roof rises from the wall to the ridge, and its lowest corner counts.
        let low = h.under(1, &rect([4800.0, 4500.0], [100.0, 100.0])).unwrap();
        let high = h.under(1, &rect([4800.0, 7000.0], [100.0, 100.0])).unwrap();
        assert!(low < high && low > 3162 + 2000, "{low} {high}");
        assert!(h.under_slope(h.room(&id(8)).unwrap()));
        assert!(!h.under_slope(h.room(&id(1)).unwrap()));
    }

    #[test]
    fn rectangles_meet_when_they_share_more_than_an_edge() {
        let a = rect([0.0, 0.0], [100.0, 50.0]);
        assert!(a.meets(&rect([150.0, 0.0], [60.0, 50.0])));
        assert!(!a.meets(&rect([160.0, 0.0], [60.0, 50.0])));
        let turned = Rect {
            at: [130.0, 80.0],
            along: [core::f64::consts::FRAC_1_SQRT_2; 2],
            half: [100.0, 10.0],
        };
        assert!(a.meets(&turned));
        assert!(!a.meets(&Rect {
            at: [175.0, 130.0],
            ..turned
        }));
    }
}
