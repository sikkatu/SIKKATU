// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the outdoor unit of a system stands (PR 8.5): on the ground the user has named, or by an
//! outer wall of the lowest storey, with the ways round it its papers ask for, clear of doors and
//! of the windows of rooms, inside the plot. It hums, so of all such places the better ones are
//! those from which the windows people sleep behind are far, and its pipes are short.

use sikkatu_geom::from_north;
use sikkatu_model::facade::{type_of, ways};
use sikkatu_model::vrf::{Place, Stands};
use sikkatu_model::{Deg, Mm, OpeningKind, RoomKind, Xy, Xyz};

use super::boxes::across;
use super::hang::turn;
use super::outdoor::Module;
use super::rooms::{apart, holds, indoors, plus, House, Rect, P2};
use super::rules::placement;

/// The free ground round an outdoor unit, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Free {
    pub front: f64,
    pub back: f64,
    pub side: f64,
    pub between: f64,
}

/// The way of the pipes from an outdoor unit that stands at a place, m: as if it were straight,
/// and how high it stands over the rooms.
pub type Way<'a> = &'a dyn Fn(P2, i64) -> (f64, f64);

/// A window or a door in an outer wall.
struct Hole {
    at: [f64; 3],
    room: Option<RoomKind>,
    window: bool,
}

/// The units of one system in a row.
struct Row<'a> {
    modules: &'a [&'a Module],
    wide: f64,
    deep: f64,
    between: f64,
}

/// All of them together a metre away, dB(A).
fn loud(modules: &[&Module]) -> Option<f64> {
    let sum = |all: f64, m: &&Module| Some(all + libm::pow(10.0, m.sound_db? / 10.0));
    let sum = modules.iter().try_fold(0.0, sum)?;
    (sum > 0.0).then(|| 10.0 * libm::log10(sum))
}

impl<'a> Row<'a> {
    fn of(modules: &'a [&'a Module], between: f64) -> Row<'a> {
        let wide: f64 = modules.iter().map(|m| m.size_mm[0] as f64).sum();
        Row {
            modules,
            wide: wide + between * modules.len().saturating_sub(1) as f64,
            deep: modules.iter().map(|m| m.size_mm[1]).max().unwrap_or(0) as f64,
            between,
        }
    }

    /// Its units along `along` round the middle `at`, looking along `front`.
    fn stands(&self, at: P2, along: P2, front: P2, z: i64) -> Vec<Stands> {
        let mut from = -self.wide / 2.0;
        let one = |m: &&Module| {
            let q = plus(at, along, from + m.size_mm[0] as f64 / 2.0);
            from += m.size_mm[0] as f64 + self.between;
            Stands {
                pos_mm: Xyz::new(libm::round(q[0]) as i64, libm::round(q[1]) as i64, z),
                rot_deg: Deg(turn(front)),
            }
        };
        self.modules.iter().map(one).collect()
    }
}

/// Whether a rectangle and what a ring goes round share anything.
fn covers(ring: &[P2], r: &Rect) -> bool {
    let n = ring.len();
    let edge = |i: usize| {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let long = apart(a, b);
        long > 0.0
            && r.meets(&Rect {
                at: [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                along: [(b[0] - a[0]) / long, (b[1] - a[1]) / long],
                half: [long / 2.0, 2.0],
            })
    };
    holds(ring, r.at) || (0..n).any(edge)
}

/// The house as one sees it from the garden.
pub struct Yard<'a> {
    h: &'a House<'a>,
    /// The ground, mm over 0.000.
    ground: i64,
    /// All that stands on the lowest storey: its rooms, its terraces, the carport.
    solids: Vec<Vec<P2>>,
    holes: Vec<Hole>,
    plot: Option<Vec<P2>>,
}

fn flat(all: &[Xy]) -> Vec<P2> {
    all.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]).collect()
}

impl<'a> Yard<'a> {
    pub fn of(h: &'a House<'a>) -> Yard<'a> {
        let p = h.p;
        let lowest = p.levels.first().map(|l| &l.id);
        let spaces = p.arch.spaces.iter();
        let solids = spaces
            .filter(|s| Some(&s.level) == lowest)
            .map(|s| flat(&s.contour));
        let mut holes = Vec::new();
        for (storey, level) in p.levels.iter().enumerate() {
            for w in p
                .arch
                .walls
                .iter()
                .filter(|w| w.external && w.level == level.id)
            {
                let (Some((along, out)), Some(ty)) = (ways(w), type_of(p, w)) else {
                    continue;
                };
                let a = [w.a.0 .0 as f64, w.a.1 .0 as f64];
                for o in p.arch.openings.iter().filter(|o| o.host == w.id) {
                    let mid = o.offset_mm.0 as f64 + o.width_mm.0 as f64 / 2.0;
                    let q = plus(plus(a, along, mid), out, ty.out_mm() as f64);
                    let room = h.at(storey, plus(plus(a, along, mid), out, -400.0));
                    let z = level.elevation_mm.0 + (o.sill_mm.0 + o.head_mm.0) / 2;
                    holes.push(Hole {
                        at: [q[0], q[1], z as f64],
                        room: room.map(|r| r.space.kind),
                        window: o.kind == OpeningKind::Window,
                    });
                }
            }
        }
        Yard {
            h,
            ground: p.site.ground_z_mm.as_ref().map_or(0, |g| g.value.0),
            solids: solids.collect(),
            holes,
            plot: p.site.boundary.as_ref().map(|b| flat(&b.value)),
        }
    }

    /// Where the underside of an outdoor unit is.
    pub fn base(&self) -> i64 {
        self.ground + placement().outdoor_mm.base
    }

    /// The window of a room people live in at which a row is the loudest: how far it is, m, and
    /// how loud it is there, dB(A); and what the bedrooms hear.
    fn heard(&self, row: &Row, at: P2) -> (Option<(f64, Option<f64>)>, Option<f64>) {
        let high = row.modules.iter().map(|m| m.size_mm[2]).max().unwrap_or(0) as f64;
        let z = self.base() as f64 + high / 2.0;
        let own = loud(row.modules);
        let lived = |h: &&Hole| {
            h.room
                .is_some_and(|k| k.habitable() || k == RoomKind::Kitchen)
        };
        let far = |h: &Hole| {
            let d = apart([h.at[0], h.at[1]], at);
            libm::hypot(d, h.at[2] - z).max(1000.0) / 1000.0
        };
        let db = |m: f64| own.map(|l| l - 20.0 * libm::log10(m));
        let nearest = self
            .holes
            .iter()
            .filter(lived)
            .map(far)
            .min_by(f64::total_cmp);
        let beds = self
            .holes
            .iter()
            .filter(|h| h.room == Some(RoomKind::Bedroom));
        let beds = beds.map(far).min_by(f64::total_cmp);
        (nearest.map(|m| (m, db(m))), beds.and_then(db))
    }

    /// What a place costs: the noise at the windows, and the pipes. Three metres of pipe more are
    /// worth a decibel less where one sleeps.
    fn cost(&self, row: &Row, at: P2, way: Way) -> f64 {
        let limit = placement().outdoor_sound_db;
        let (nearest, beds) = self.heard(row, at);
        let over = |db: Option<f64>, limit: f64| db.map_or(0.0, |db| (db - limit).max(0.0));
        let day = over(nearest.and_then(|n| n.1), limit.day);
        let night = over(beds, limit.night);
        day + 0.45 * night + 0.15 * way(at, self.base()).0
    }

    fn place(&self, row: &Row, at: P2, along: P2, front: P2, way: Way) -> Place {
        let tenth = |v: f64| libm::round(v * 10.0) / 10.0;
        let (nearest, _) = self.heard(row, at);
        let (equal_m, up_m) = way(at, self.base());
        let base = Rect {
            at,
            along,
            half: [row.wide / 2.0 + 100.0, row.deep / 2.0 + 100.0],
        };
        let whole = |q: P2| Xy(Mm(libm::round(q[0]) as i64), Mm(libm::round(q[1]) as i64));
        let north = self.h.p.site.north_angle_deg.as_ref();
        let side =
            north.map(|n| crate::cooling::side([front[0], front[1], 0.0], from_north(n.value.0)));
        Place {
            pad: base.corners().map(whole).to_vec(),
            said: false,
            side: side.map(str::to_string),
            modules: row.stands(at, along, front, self.base()),
            window_m: nearest.map(|n| tenth(n.0)),
            window_db: nearest.and_then(|n| n.1).map(tenth),
            equal_m: tenth(equal_m),
            up_m: tenth(up_m),
            // Whoever knows the tables says it.
            keeps: 0.0,
            gives_w: 0,
        }
    }

    /// The row on the ground the user has named: along its longer side, looking away from the
    /// house. With it, how much ground it needs where that is too small, mm.
    pub fn on_pad(
        &self,
        pad: &[Xy],
        modules: &[&Module],
        free: &Free,
        way: Way,
    ) -> (Place, Option<[f64; 2]>) {
        let row = Row::of(modules, free.between);
        let ring = flat(pad);
        let n = ring.len();
        let sides = (0..n).map(|i| (apart(ring[i], ring[(i + 1) % n]), i));
        let (long, i) = sides
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)))
            .unwrap_or((1.0, 0));
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let along = [(b[0] - a[0]) / long.max(1.0), (b[1] - a[1]) / long.max(1.0)];
        let across_it = [-along[1], along[0]];
        // The box round it along its longest side.
        let of = |axis: P2| {
            let on = ring
                .iter()
                .map(|q| (q[0] - a[0]) * axis[0] + (q[1] - a[1]) * axis[1]);
            let lo = on.clone().fold(f64::INFINITY, f64::min);
            (lo, on.fold(f64::NEG_INFINITY, f64::max))
        };
        let ((x0, x1), (y0, y1)) = (of(along), of(across_it));
        let at = plus(plus(a, along, (x0 + x1) / 2.0), across_it, (y0 + y1) / 2.0);
        // The front looks where the way is free for longer.
        let open = |front: P2| {
            let steps = (1..=40).map(|k| f64::from(k) * 250.0);
            let hits = |far: &f64| {
                let q = plus(at, front, row.deep / 2.0 + far);
                self.solids.iter().any(|s| holds(s, q))
            };
            steps.into_iter().find(hits).unwrap_or(f64::INFINITY)
        };
        let back = [-across_it[0], -across_it[1]];
        let front = match open(across_it) >= open(back) {
            true => across_it,
            false => back,
        };
        let mut place = self.place(&row, at, along, front, way);
        place.pad = pad.to_vec();
        place.said = true;
        let small = x1 - x0 < row.wide - 1.0 || y1 - y0 < row.deep - 1.0;
        (place, small.then_some([row.wide, row.deep]))
    }

    /// The best places by the walls of the lowest storey, each by another side of the house while
    /// there are such; `taken` is ground other units stand on. None where there is no room.
    pub fn places(
        &self,
        modules: &[&Module],
        free: &Free,
        way: Way,
        taken: &[Rect],
        wanted: usize,
    ) -> Vec<(Place, Rect)> {
        let p = self.h.p;
        let row = Row::of(modules, free.between);
        let rules = placement().outdoor_mm;
        let high = modules.iter().map(|m| m.size_mm[2]).max().unwrap_or(0);
        let Some(lowest) = p.levels.first() else {
            return Vec::new();
        };
        let mut all: Vec<(f64, P2, Rect, P2)> = Vec::new();
        for w in p
            .arch
            .walls
            .iter()
            .filter(|w| w.external && w.level == lowest.id)
        {
            let (Some((along, out)), Some(ty)) = (ways(w), type_of(p, w)) else {
                continue;
            };
            let a = [w.a.0 .0 as f64, w.a.1 .0 as f64];
            let off = ty.out_mm() as f64 + free.back + row.deep / 2.0;
            let step = rules.step as f64;
            let mut best: Option<(f64, P2, Rect, P2)> = None;
            let n = (w.length() / step) as i64;
            for i in 0..=n {
                let t = i as f64 * step;
                let inside = self.h.at(0, plus(plus(a, along, t), out, -400.0));
                if inside.is_none_or(|r| !indoors(r.space.kind)) {
                    continue;
                }
                let at = plus(plus(a, along, t), out, off);
                let rect = Rect {
                    at,
                    along,
                    half: [row.wide / 2.0, row.deep / 2.0],
                };
                // The ways at its sides and before it.
                let round = Rect {
                    at: plus(at, out, free.front / 2.0),
                    along,
                    half: [rect.half[0] + free.side, rect.half[1] + free.front / 2.0],
                };
                let blocked = self.solids.iter().any(|s| covers(s, &round));
                let meets = taken.iter().any(|r| r.meets(&round));
                let outside = |r: &Vec<P2>| rect.corners().iter().any(|q| !holds(r, *q));
                if blocked || meets || self.plot.as_ref().is_some_and(outside) {
                    continue;
                }
                let near = |h: &Hole| {
                    let on = (h.at[0] - at[0]) * along[0] + (h.at[1] - at[1]) * along[1];
                    let deep = (h.at[0] - at[0]) * out[0] + (h.at[1] - at[1]) * out[1];
                    let gap = on.abs() - rect.half[0];
                    let lived = h
                        .room
                        .is_some_and(|k| k.habitable() || k == RoomKind::Kitchen);
                    // Doors are gone through, windows of rooms are looked out of; a little one
                    // high in the wall of a bath is in nobody's way.
                    let low = h.at[2] < (self.base() + high) as f64 + 500.0;
                    low && deep.abs() < off + 500.0
                        && match (h.window, lived) {
                            (false, _) => gap < rules.opening as f64 + 450.0,
                            (true, true) => gap < rules.opening as f64,
                            (true, false) => gap < 0.0,
                        }
                };
                if self.holes.iter().any(near) {
                    continue;
                }
                let cost = self.cost(&row, at, way);
                if best.as_ref().is_none_or(|b| cost < b.0 - 1e-9) {
                    best = Some((cost, at, rect, out));
                }
            }
            all.extend(best);
        }
        all.sort_by(|a, b| {
            let at = |v: f64, w: f64| v.total_cmp(&w);
            at(a.0, b.0)
                .then(at(a.1[0], b.1[0]))
                .then(at(a.1[1], b.1[1]))
        });
        let mut out: Vec<(Place, Rect)> = Vec::new();
        for other_side in [true, false] {
            for (_, at, rect, front) in &all {
                if out.len() >= wanted {
                    break;
                }
                let along = rect.along;
                let place = self.place(&row, *at, along, *front, way);
                let same = |o: &(Place, Rect)| match other_side {
                    true => o.0.modules[0].rot_deg == place.modules[0].rot_deg,
                    false => across(o.1.at, *at) < 4000.0,
                };
                if !out.iter().any(same) {
                    out.push((place, *rect));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::outdoor::Outdoor;
    use super::super::rooms::tests::project;
    use super::super::tables::tests::pack;
    use super::*;

    const FREE: Free = Free {
        front: 1000.0,
        back: 1000.0,
        side: 1000.0,
        between: 100.0,
    };

    fn straight(at: P2, z: i64) -> (f64, f64) {
        (
            across(at, [8400.0, 8200.0]) / 1000.0,
            (z - 2700) as f64 / 1000.0,
        )
    }

    #[test]
    fn a_unit_stands_clear_of_doors_and_windows() {
        let p = project("house-b");
        let h = House::of(&p);
        let yard = Yard::of(&h);
        let v6r = Outdoor::of(&pack("midea-v6r-vrf-outdoor")).unwrap();
        let modules = v6r.modules(&v6r.sets[0]).unwrap();
        let all = yard.places(&modules, &FREE, &straight, &[], 3);
        assert!(!all.is_empty());
        let mut sides: Vec<f64> = Vec::new();
        for (place, rect) in &all {
            // It is outside, a metre from the wall, and nobody walks into it.
            assert!(yard.solids.iter().all(|s| !covers(s, rect)), "{place:?}");
            for hole in yard.holes.iter().filter(|h| !h.window) {
                assert!(
                    apart([hole.at[0], hole.at[1]], rect.at) > 1500.0,
                    "{place:?}"
                );
            }
            assert_eq!(place.modules.len(), 1);
            assert_eq!(place.modules[0].pos_mm.2 .0, yard.base());
            // 58 dB(A) a metre away.
            let (m, db) = (place.window_m.unwrap(), place.window_db.unwrap());
            assert!(
                (db - (58.0 - 20.0 * libm::log10(m))).abs() < 0.2,
                "{place:?}"
            );
            sides.push(place.modules[0].rot_deg.0);
        }
        // Each looks another way.
        sides.sort_by(f64::total_cmp);
        sides.dedup();
        assert_eq!(sides.len(), all.len());
    }

    #[test]
    fn two_joined_units_stand_in_a_row() {
        let p = project("house-b");
        let h = House::of(&p);
        let yard = Yard::of(&h);
        let v6r = Outdoor::of(&pack("midea-v6r-vrf-outdoor")).unwrap();
        let set = v6r.sets.iter().find(|s| s.hp == 20.0).unwrap();
        let modules = v6r.modules(set).unwrap();
        // The ground the user has named: 4 by 2 m in the garden, south of the house.
        let pad = [(4000, -3000), (8000, -3000), (8000, -1000), (4000, -1000)];
        let pad = pad.map(|(x, y)| Xy(Mm(x), Mm(y)));
        let (place, small) = yard.on_pad(&pad, &modules, &FREE, &straight);
        assert!(place.said && small.is_none());
        let at: Vec<[i64; 2]> = place
            .modules
            .iter()
            .map(|m| [m.pos_mm.0 .0, m.pos_mm.1 .0])
            .collect();
        // 990 wide each, 100 between them, looking away from the house.
        assert_eq!(at, [[5455, -2000], [6545, -2000]]);
        assert!(place.modules.iter().all(|m| m.rot_deg == Deg(0.0)));
        // On a metre of ground they do not stand.
        let little = [(4000, -2000), (5000, -2000), (5000, -1000), (4000, -1000)];
        let little = little.map(|(x, y)| Xy(Mm(x), Mm(y)));
        let (_, small) = yard.on_pad(&little, &modules, &FREE, &straight);
        assert_eq!(small, Some([2080.0, 790.0]));
    }
}
