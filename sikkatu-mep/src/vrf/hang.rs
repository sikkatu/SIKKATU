// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the indoor units of a room hang (PR 8.5). A duct unit goes over a lowered strip along an
//! inner wall and blows towards the windows, a wall unit under the ceiling of the same walls, a
//! cassette into the ceiling by the middle of the room, clear of the beams. Of all the places
//! that are high and wide enough the best one is taken: a long free way before it, a corridor or
//! a bath behind it, where its pipes go, no door and no window under it.

use sikkatu_model::mep::UnitForm;
use sikkatu_model::RoomKind;

use super::indoor::Unit;
use super::rooms::{apart, for_machines, plus, House, Inner, Rect, Side, P2};
use super::rules::placement;

/// A unit in its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hung {
    /// What of the plan it takes.
    pub rect: Rect,
    /// Its underside, mm over 0.000.
    pub under: i64,
    /// Where its front looks.
    pub front: P2,
    /// The ceiling under one that hides, mm over the floor.
    pub ceiling: Option<i64>,
}

/// Why a unit does not go into a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoPlace {
    /// The ceiling would come so low, mm over the floor; it may be so high at least.
    Low { would: i64, least: i64 },
    /// No wall is long and free enough.
    Narrow,
}

/// The highest place of the underside of a unit, mm over the floor: under a high roof it does not
/// go to the ridge.
const HIGHEST: i64 = 2700;
/// The step of the search, mm.
const STEP: f64 = 100.0;
/// The lowest underside of a wall unit, mm over the floor: over the heads of people.
const HEADS: i64 = 1900;

/// The turn of a machine whose front looks along `front`, degrees: before it is turned it looks
/// along −y.
pub fn turn(front: P2) -> f64 {
    let deg = libm::atan2(front[0], -front[1])
        .to_degrees()
        .rem_euclid(360.0);
    libm::round(deg * 10.0) / 10.0 % 360.0
}

/// A place that has been tried, with what is wrong with it; the least is the best.
type Tried = (f64, Hung);

/// What a wall costs a unit on it by what is behind it.
fn behind(kind: Option<RoomKind>) -> f64 {
    match kind {
        None => 2.0,
        Some(k) if for_machines(k) => 0.0,
        Some(RoomKind::Kitchen) => 0.4,
        Some(_) => 0.7,
    }
}

/// The way before a unit: too short, or what it costs.
fn before(room: &Inner, from: P2, to: P2) -> Option<f64> {
    let w = placement().way_mm;
    let (far, side, on) = room.way(from, to)?;
    if far < w.least as f64 {
        return None;
    }
    let short = (w.good as f64 - far).max(0.0) / 500.0;
    // The heat comes in by the windows: the air goes there.
    let faces = |h: &super::rooms::HoleIn| h.window && h.from - 1500.0 < on && on < h.to + 1500.0;
    let windows = room.sides[side].holes.iter().any(faces);
    Some(short - f64::from(u8::from(windows)))
}

struct Search<'a> {
    h: &'a House<'a>,
    room: &'a Inner<'a>,
    unit: &'a Unit,
    /// Units that hang there already.
    taken: Vec<Rect>,
}

impl Search<'_> {
    /// How high the ceiling of a cassette and of a strip under a duct may hang, at least.
    fn least(&self) -> i64 {
        let low = placement().lowest_mm;
        match self.unit.form {
            UnitForm::Duct => low.strip,
            _ => low.room,
        }
    }

    /// A unit by the wall `s`, with its middle at `t`.
    fn by_wall(&self, s: &Side, t: f64) -> Result<Tried, NoPlace> {
        let p = placement();
        let [w, d, h] = self.unit.size_mm;
        let (half, deep) = (w as f64 / 2.0, d as f64);
        let duct = self.unit.form == UnitForm::Duct;
        let (back, side) = match self.unit.form {
            UnitForm::Duct => (p.duct_mm.back as f64, p.duct_mm.side as f64),
            UnitForm::Floor => (0.0, p.floor_mm.side as f64),
            _ => (0.0, p.wall_mm.side as f64),
        };
        let (before_it, after_it) = (t - half, s.long - t - half);
        let hatch = !duct || before_it.max(after_it) >= p.duct_mm.hatch as f64;
        if before_it.min(after_it) < side || !hatch {
            return Err(NoPlace::Narrow);
        }
        let rect = Rect {
            at: plus(s.at(t), s.inward, back + deep / 2.0),
            along: s.along,
            half: [half, deep / 2.0],
        };
        let near = |r: &Rect| {
            let between = apart(r.at, rect.at) - r.half[0] - half;
            r.meets(&rect) || between < p.from_each_mm as f64 / 4.0
        };
        if !self.room.holds(&rect) || self.taken.iter().any(near) {
            return Err(NoPlace::Narrow);
        }
        let floor = self.room.floor;
        let front = match duct {
            true => p.duct_mm.front as f64,
            false => 0.0,
        };
        let over = || self.h.under(self.room.storey, &rect).ok_or(NoPlace::Narrow);
        let (under, ceiling) = match self.unit.form {
            UnitForm::Duct => {
                let under = (over()? - p.duct_mm.over - h).min(floor + HIGHEST);
                let ceiling = under - p.duct_mm.under - floor;
                if ceiling < self.least() {
                    return Err(NoPlace::Low {
                        would: ceiling,
                        least: self.least(),
                    });
                }
                (under, Some(ceiling))
            }
            UnitForm::Floor => (floor + p.floor_mm.over_floor, None),
            form => {
                let gap = match form {
                    UnitForm::Ceiling => 0,
                    _ => p.wall_mm.under_ceiling,
                };
                let top = (over()? - p.wall_mm.ceiling - gap).min(floor + HIGHEST);
                if top - h - floor < HEADS {
                    return Err(NoPlace::Low {
                        would: top - h - floor,
                        least: HEADS,
                    });
                }
                (top - h, None)
            }
        };
        let mut cost = before(
            self.room,
            plus(rect.at, s.inward, deep / 2.0 + front),
            s.inward,
        )
        .ok_or(NoPlace::Narrow)?;
        // A strip goes along the whole wall, a unit has its own place.
        let (from, to, low) = match ceiling {
            Some(c) => (0.0, s.long, c),
            None => (t - half - 50.0, t + half + 50.0, under - floor - 50),
        };
        for hole in s.holes.iter().filter(|x| x.from < to && x.to > from) {
            let floor_unit = self.unit.form == UnitForm::Floor;
            if hole.head > low || floor_unit && !hole.window {
                return Err(NoPlace::Narrow);
            }
            cost += match (duct, hole.window) {
                (false, true) => 3.0,
                (true, true) => 1.5,
                (false, false) => 1.2,
                (true, false) => 0.1,
            };
        }
        cost += behind(self.h.behind(self.room, s, t));
        cost += (t / s.long - 0.5).abs();
        if let Some(c) = ceiling {
            cost += (p.lowest_mm.room - c).max(0) as f64 / 100.0;
        }
        let hung = Hung {
            rect,
            under,
            front: s.inward,
            ceiling,
        };
        Ok((cost, hung))
    }

    /// A cassette with its middle at `at`.
    fn in_ceiling(&self, at: P2, along: P2, wanted: P2) -> Result<Tried, NoPlace> {
        let p = placement();
        let [w, d, h] = self.unit.size_mm;
        let [pw, pd, _] = self.unit.panel_mm.unwrap_or(self.unit.size_mm);
        let (wide, deep) = (w.max(pw) as f64 / 2.0, d.max(pd) as f64 / 2.0);
        let seen = Rect {
            at,
            along,
            half: [wide, deep],
        };
        let off = p.cassette_mm.from_wall as f64;
        if !self.room.holds(&seen.grown([off, off])) {
            return Err(NoPlace::Narrow);
        }
        let rect = Rect {
            half: [w as f64 / 2.0, d as f64 / 2.0],
            ..seen
        };
        let near = |r: &Rect| apart(r.at, at) < p.from_each_mm as f64;
        if self.taken.iter().any(near) {
            return Err(NoPlace::Narrow);
        }
        let over = self
            .h
            .under(self.room.storey, &rect)
            .ok_or(NoPlace::Narrow)?;
        let mut under = over - p.cassette_mm.over - h;
        if self.h.under_slope(self.room) {
            // The ceiling is level: it begins where the roof is the lowest over the room.
            let corners = self.room.ring.iter().map(|q| Rect {
                at: *q,
                along,
                half: [1.0, 1.0],
            });
            let least = corners
                .filter_map(|r| self.h.under(self.room.storey, &r))
                .min();
            under = under.min(least.unwrap_or(under) - p.wall_mm.ceiling);
        }
        let ceiling = (under - self.room.floor).min(HIGHEST + 300);
        if ceiling < self.least() {
            return Err(NoPlace::Low {
                would: ceiling,
                least: self.least(),
            });
        }
        // By the middle, and as high as it goes.
        let cost = apart(at, wanted) / 1000.0 + (HIGHEST - ceiling).max(0) as f64 / 50.0;
        let hung = Hung {
            rect,
            under: self.room.floor + ceiling,
            front: [along[1], -along[0]],
            ceiling: Some(ceiling),
        };
        Ok((cost, hung))
    }

    /// The best of the places along a wall.
    fn along(&self, s: &Side, all: &mut Best) {
        let half = self.unit.size_mm[0] as f64 / 2.0;
        let steps = ((s.long - 2.0 * half) / STEP) as i64;
        for i in 0..=steps.max(0) {
            // From the middle outwards, so that of equal places the middle one is taken.
            let off = f64::from((i as i32 + 1) / 2) * STEP * if i % 2 == 0 { 1.0 } else { -1.0 };
            all.try_one(self.by_wall(s, s.long / 2.0 + off));
        }
    }
}

/// The best place so far, and why the others were none.
#[derive(Default)]
struct Best {
    found: Option<Tried>,
    /// The ceiling that would come the least low.
    low: Option<[i64; 2]>,
}

impl Best {
    fn try_one(&mut self, tried: Result<Tried, NoPlace>) {
        match tried {
            Ok(t) if self.found.as_ref().is_none_or(|b| t.0 < b.0 - 1e-9) => self.found = Some(t),
            Ok(_) | Err(NoPlace::Narrow) => {}
            Err(NoPlace::Low { would, least }) => {
                if self.low.is_none_or(|[w, _]| would > w) {
                    self.low = Some([would, least]);
                }
            }
        }
    }

    fn why(&self) -> NoPlace {
        match self.low {
            Some([would, least]) => NoPlace::Low { would, least },
            None => NoPlace::Narrow,
        }
    }
}

/// The places of `n` units of one model in a room.
pub fn hang(h: &House, room: &Inner, unit: &Unit, n: u32) -> Result<Vec<Hung>, NoPlace> {
    let mut of = Search {
        h,
        room,
        unit,
        taken: Vec::new(),
    };
    if unit.form == UnitForm::Cassette {
        return in_ceiling(&mut of, n);
    }
    if n > 1 {
        // Several blow side by side from one wall, evenly along it.
        let mut best: Option<(f64, Vec<Hung>)> = None;
        for s in &room.sides {
            let at = |i: u32| s.long * (f64::from(i) + 0.5) / f64::from(n);
            let gap = s.long / f64::from(n) - unit.size_mm[0] as f64;
            if gap < placement().from_each_mm as f64 / 4.0 {
                continue;
            }
            let all: Result<Vec<Tried>, NoPlace> = (0..n).map(|i| of.by_wall(s, at(i))).collect();
            let Ok(all) = all else { continue };
            let cost: f64 = all.iter().map(|t| t.0).sum();
            if best.as_ref().is_none_or(|b| cost < b.0 - 1e-9) {
                best = Some((cost, all.into_iter().map(|t| t.1).collect()));
            }
        }
        if let Some((_, all)) = best {
            return Ok(all);
        }
    }
    let mut out: Vec<Hung> = Vec::new();
    for _ in 0..n {
        let mut best = Best::default();
        for s in &room.sides {
            of.along(s, &mut best);
        }
        let Some((_, one)) = best.found else {
            return Err(best.why());
        };
        of.taken.push(one.rect);
        out.push(one);
    }
    Ok(out)
}

fn in_ceiling(of: &mut Search, n: u32) -> Result<Vec<Hung>, NoPlace> {
    let room = of.room;
    let longest = |a: &&Side, b: &&Side| a.long.total_cmp(&b.long);
    // The first of the longest sides: the panel lies along it.
    let along = room.sides.iter().rev().max_by(longest);
    let along = along.map_or([1.0, 0.0], |s| s.along);
    let [lo, hi] = room.span();
    let wide = [hi[0] - lo[0], hi[1] - lo[1]];
    let mut out: Vec<Hung> = Vec::new();
    for i in 0..n {
        // Each in the middle of its own part of the room.
        let part = (f64::from(i) + 0.5) / f64::from(n);
        let wanted = match wide[0] >= wide[1] {
            true => [lo[0] + wide[0] * part, room.middle()[1]],
            false => [room.middle()[0], lo[1] + wide[1] * part],
        };
        let mut best = Best::default();
        let (nx, ny) = ((wide[0] / 2.0 / STEP) as i64, (wide[1] / 2.0 / STEP) as i64);
        for x in -nx..=nx {
            for y in -ny..=ny {
                let at = [wanted[0] + x as f64 * STEP, wanted[1] + y as f64 * STEP];
                best.try_one(of.in_ceiling(at, along, wanted));
            }
        }
        let Some((_, one)) = best.found else {
            return Err(best.why());
        };
        of.taken.push(one.rect);
        out.push(one);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::rooms::tests::project;
    use super::super::tables::tests::pack;
    use super::*;
    use sikkatu_model::SpcId;

    fn unit(pack_name: &str, model: &str) -> Unit {
        let all = Unit::all_of(&pack(&format!("midea-mi2-{pack_name}-vrf-indoor"))).unwrap();
        all.into_iter().find(|u| u.model == model).unwrap()
    }

    #[test]
    fn the_front_looks_where_it_is_turned() {
        assert_eq!(turn([0.0, -1.0]), 0.0);
        assert_eq!(turn([1.0, 0.0]), 90.0);
        assert_eq!(turn([0.0, 1.0]), 180.0);
        assert_eq!(turn([-1.0, 0.0]), 270.0);
    }

    /// The second bedroom upstairs: its window looks south, its door goes to the corridor in the
    /// north. The units hang by the corridor and blow to the window.
    #[test]
    fn units_hang_by_the_corridor_and_blow_to_the_window() {
        let p = project("house-b");
        let h = House::of(&p);
        let room = h.room(&SpcId::new(9)).unwrap();
        for u in [unit("t2", "MI2-28T2DHN1"), unit("g", "MI2-28GDN1")] {
            let hung = hang(&h, room, &u, 1).unwrap();
            assert_eq!(hung.len(), 1);
            assert_eq!(hung[0].front, [0.0, -1.0], "{u:?}");
            assert!(hung[0].rect.at[1] > 7000.0, "{hung:?}");
            let over_floor = hung[0].under - room.floor;
            assert!((HEADS..=HIGHEST).contains(&over_floor), "{over_floor}");
            assert_eq!(hung[0].ceiling.is_some(), u.form == UnitForm::Duct);
        }
    }

    /// The living room, 7.2 by 3.6 m, with a beam 360 mm deep across its middle: a cassette
    /// hangs beside the beam, two of them on both sides of it.
    #[test]
    fn a_cassette_hangs_clear_of_the_beam() {
        let p = project("house-b");
        let h = House::of(&p);
        let room = h.room(&SpcId::new(1)).unwrap();
        let u = unit("q4c", "MI2-45Q4CDHN1");
        let one = hang(&h, room, &u, 1).unwrap()[0];
        assert!((one.rect.at[0] - 6600.0).abs() > 300.0, "{one:?}");
        // 3100 less 140 of slab, 30 of hangers and 260 of the unit; the floor is 62 thick.
        assert_eq!(one.ceiling, Some(2608));
        let two = hang(&h, room, &u, 2).unwrap();
        assert!(two[0].rect.at[0] < 6600.0 && two[1].rect.at[0] > 6600.0);
        assert!(two.iter().all(|t| t.ceiling == Some(2608)));
    }

    #[test]
    fn a_low_storey_hides_nothing() {
        let mut p = project("house-b");
        p.levels[1].elevation_mm.0 = 2800;
        p.levels[0].height_mm.0 = 2800;
        let h = House::of(&p);
        let room = h.room(&SpcId::new(1)).unwrap();
        let u = unit("q4c", "MI2-45Q4CDHN1");
        let why = hang(&h, room, &u, 1).unwrap_err();
        assert_eq!(
            why,
            NoPlace::Low {
                would: 2308,
                least: 2500
            }
        );
        // On a wall there is room for one.
        assert!(hang(&h, room, &unit("g", "MI2-45GDN1"), 1).is_ok());
    }
}
