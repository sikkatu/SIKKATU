// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the heavy things of the user stand (PR 4.8): the loads, the drawing and the answers
//! ask this one place.
//!
//! A thing stands in its room where the user has said, or in the middle of the largest free
//! rectangle of the room: clear of the stairs and of the things before it, its long side
//! along the longer side. The middle of a room is the hardest place for the slab under it, so
//! a thing the user later puts at a wall is never heavier for the house. A thing on the roof
//! stands over a room in the same way; without one, over the largest room right under the
//! roof. It needs a flat roof: rafters carry no tank.
//!
//! What lies over a whole roof has no place of its own ([`over_roofs`]). Solar panels the
//! brief asks for are among it: the user does not have to say it twice.

use crate::catalog::roof_rules;
use crate::units::poly;
use crate::{
    LvlId, Mm, Project, Real, Rect, Roof, RoofKind, Source, Space, ThgId, Thing, ThingKind, Xy,
};
use sikkatu_geom::{Location, Poly, Pt};

/// Half of a thick wall: rooms are measured along the axes of their walls.
const WALL_MM: i64 = 100;
/// How far beyond that a place said by the user may reach: people round their numbers.
const ROUND_MM: i64 = 100;
/// How far the underside of a flat roof may be from the top of its storey.
const ROOF_MM: i64 = 600;

/// A thing in its place.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed<'a> {
    pub thing: &'a Thing,
    pub room: &'a Space,
    /// The storey of the room; a thing on the roof stands on the roof over it.
    pub level: &'a LvlId,
    /// What it covers of the floor or of the roof.
    pub rect: Rect,
    /// Its underside and its top.
    pub z: [Mm; 2],
}

/// Why a thing has no place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nowhere {
    /// The plan has no such room.
    NoRoom,
    /// It is larger than the free part of the room, or stands outside it.
    NoSpace,
    /// The room is not under a roof: another storey is over it.
    Storey,
    /// The roof over the room is pitched.
    Pitched,
}

fn corners(r: &Rect) -> [Pt; 4] {
    let (a, b) = (r.min, r.max);
    [(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)].map(|(x, y)| Pt::new(x.0, y.0))
}

/// Every corner in the contour or on its line.
fn holds(room: &Poly, r: &Rect) -> bool {
    let inside = |q: &Pt| room.locate(*q) != Location::Outside;
    corners(r).iter().all(inside)
}

fn apart(a: &Rect, b: &Rect) -> bool {
    a.max.0 <= b.min.0 || b.max.0 <= a.min.0 || a.max.1 <= b.min.1 || b.max.1 <= a.min.1
}

/// The largest rectangle inside a contour clear of `taken` that `w` by `d` fits into either
/// way round, half a wall off its sides.
fn largest(contour: &[Xy], taken: &[Rect], (w, d): (i64, i64)) -> Option<Rect> {
    let room = poly(contour);
    let lines = |of: fn(&Xy) -> i64| {
        let mut v: Vec<i64> = contour.iter().map(of).collect();
        v.extend(taken.iter().flat_map(|r| [of(&r.min), of(&r.max)]));
        v.sort_unstable();
        v.dedup();
        v
    };
    let (xs, ys) = (lines(|q| q.0 .0), lines(|q| q.1 .0));
    let free = |i: usize, j: usize| {
        let r = Rect {
            min: Xy::new(xs[i], ys[j]),
            max: Xy::new(xs[i + 1], ys[j + 1]),
        };
        let mid = Pt::new((xs[i] + xs[i + 1]) / 2, (ys[j] + ys[j + 1]) / 2);
        let inside = room.contains(mid);
        inside && holds(&room, &r) && taken.iter().all(|t| apart(t, &r))
    };
    let (nx, ny) = (xs.len().saturating_sub(1), ys.len().saturating_sub(1));
    // The cells that are not free, summed from the corner.
    let mut sum = vec![vec![0u32; ny + 1]; nx + 1];
    for i in 0..nx {
        for j in 0..ny {
            let here = u32::from(!free(i, j));
            sum[i + 1][j + 1] = sum[i][j + 1] + sum[i + 1][j] - sum[i][j] + here;
        }
    }
    let mut best: Option<(i128, Rect)> = None;
    for i0 in 0..nx {
        for i1 in i0 + 1..=nx {
            for j0 in 0..ny {
                for j1 in j0 + 1..=ny {
                    let shut = sum[i1][j1] + sum[i0][j0] - sum[i0][j1] - sum[i1][j0];
                    let (a, b) = (xs[i1] - xs[i0], ys[j1] - ys[j0]);
                    let (ca, cb) = (a - 2 * WALL_MM, b - 2 * WALL_MM);
                    let fits = w <= ca && d <= cb || d <= ca && w <= cb;
                    let area = i128::from(a) * i128::from(b);
                    if shut == 0 && fits && best.as_ref().is_none_or(|x| area > x.0) {
                        let r = Rect {
                            min: Xy::new(xs[i0], ys[j0]),
                            max: Xy::new(xs[i1], ys[j1]),
                        };
                        best = Some((area, r));
                    }
                }
            }
        }
    }
    best.map(|b| b.1)
}

/// `w` by `d` about a middle.
fn about(x: i64, y: i64, w: i64, d: i64) -> Rect {
    let min = Xy::new(x - w / 2, y - d / 2);
    Rect {
        min,
        max: Xy::new(min.0 .0 + w, min.1 .0 + d),
    }
}

/// The place of a thing of `w` by `d` in a contour.
fn spot(
    contour: &[Xy],
    taken: &[Rect],
    at: Option<Xy>,
    (w, d): (i64, i64),
) -> Result<Rect, Nowhere> {
    if let Some(q) = at {
        // Any part of the room is wide enough for a place the user has said.
        let room = poly(contour);
        let inside = |r: &Rect| {
            let less = Rect {
                min: Xy::new(r.min.0 .0 + ROUND_MM, r.min.1 .0 + ROUND_MM),
                max: Xy::new(r.max.0 .0 - ROUND_MM, r.max.1 .0 - ROUND_MM),
            };
            holds(&room, &less)
        };
        let both = [(w, d), (d, w)].map(|(w, d)| about(q.0 .0, q.1 .0, w, d));
        return both.into_iter().find(inside).ok_or(Nowhere::NoSpace);
    }
    let r = largest(contour, taken, (w, d)).ok_or(Nowhere::NoSpace)?;
    let (a, b) = (r.max.0 .0 - r.min.0 .0, r.max.1 .0 - r.min.1 .0);
    let (long, short) = (w.max(d), w.min(d));
    let mut ways = [(long, short), (short, long)];
    if a < b {
        ways.reverse();
    }
    let fits = |s: &(i64, i64)| s.0 <= a - 2 * WALL_MM && s.1 <= b - 2 * WALL_MM;
    let (w, d) = ways.into_iter().find(fits).unwrap_or(ways[0]);
    let mid = |lo: Mm, hi: Mm| lo.0 + (hi.0 - lo.0) / 2;
    Ok(about(mid(r.min.0, r.max.0), mid(r.min.1, r.max.1), w, d))
}

/// The roof over a room of storey `l`, if nothing else is over the room, and the top of its
/// covering.
fn roof_over<'a>(p: &'a Project, room: &Space) -> Result<(&'a Roof, i64), Nowhere> {
    let level = p.levels.iter().find(|l| l.id == room.level);
    let top = level.map_or(0, |l| l.elevation_mm.0 + l.height_mm.0);
    let body = poly(&room.contour);
    let r = largest(&room.contour, &[], (1, 1)).ok_or(Nowhere::NoSpace)?;
    let mid = Pt::new(
        r.min.0 .0 + (r.max.0 .0 - r.min.0 .0) / 2,
        r.min.1 .0 + (r.max.1 .0 - r.min.1 .0) / 2,
    );
    let over = |s: &&Space| {
        let l = p.levels.iter().find(|l| l.id == s.level);
        l.is_some_and(|l| l.elevation_mm.0 >= top) && poly(&s.contour).contains(mid)
    };
    if body.is_empty() || p.arch.spaces.iter().find(over).is_some() {
        return Err(Nowhere::Storey);
    }
    let mut pitched = false;
    for roof in &p.arch.roofs {
        for plane in &roof.planes {
            let ring: Vec<Xy> = plane.points.iter().map(|q| Xy(q.0, q.1)).collect();
            if !poly(&ring).contains(mid) {
                continue;
            }
            if roof.kind != RoofKind::Flat {
                pitched = true;
                continue;
            }
            let z = plane.points.iter().map(|q| q.2 .0).max().unwrap_or(top);
            if (z - top).abs() <= ROOF_MM {
                let thick = roof
                    .thickness_mm
                    .map_or(roof_rules().of(RoofKind::Flat).thickness_mm, |t| t.0);
                return Ok((roof, z + thick));
            }
        }
    }
    Err(if pitched {
        Nowhere::Pitched
    } else {
        Nowhere::Storey
    })
}

/// The wish of the brief for solar panels (`brief.features`).
const SOLAR: &str = "solar_panels";

/// What lies over every roof of the house.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverRoof<'a> {
    pub kind: ThingKind,
    /// By the square metre of the slope, when the user has said it.
    pub kg_m2: Option<Real>,
    /// Of a thing of the user; a wish of the brief has none.
    pub thing: Option<&'a ThgId>,
    pub source: &'a Source,
}

/// Solar panels only the brief speaks of. Where the walls are covered with them (`walls.set`) the
/// brief meant those, and the roof has none until the user says so of it.
pub fn wished(p: &Project) -> Option<OverRoof<'_>> {
    let said = |t: &Thing| t.kind == ThingKind::SolarPanels;
    if p.design_settings.things().iter().any(said) || crate::walls::solar_walls(p) {
        return None;
    }
    let wish = p.brief.features.iter().find(|f| f.value == SOLAR)?;
    Some(OverRoof {
        kind: ThingKind::SolarPanels,
        kg_m2: None,
        thing: None,
        source: &wish.source,
    })
}

/// The things that lie over the whole roof.
pub fn over_roofs(p: &Project) -> impl Iterator<Item = OverRoof<'_>> {
    let things = p.design_settings.things().iter();
    let things = things.filter(|t| t.kind.over_roof()).map(|t| OverRoof {
        kind: t.kind,
        kg_m2: t.kg_m2,
        thing: Some(&t.id),
        source: &t.source,
    });
    things.chain(wished(p))
}

/// The things of `p` that have a place of their own, in the order of the project: where each
/// stands, or why it stands nowhere. What lies over a whole roof is not among them.
pub fn places(p: &Project) -> Vec<(&Thing, Result<Placed<'_>, Nowhere>)> {
    let mut done: Vec<(&Thing, Result<Placed, Nowhere>)> = Vec::new();
    for t in p.design_settings.things() {
        if t.kind.over_roof() {
            continue;
        }
        let place = place(p, t, &done);
        done.push((t, place));
    }
    done
}

fn place<'a>(
    p: &'a Project,
    t: &'a Thing,
    before: &[(&Thing, Result<Placed, Nowhere>)],
) -> Result<Placed<'a>, Nowhere> {
    let [w, d, h] = t.size_mm.map_or([0; 3], |s| s.map(|v| v.0));
    let named = |id| p.arch.spaces.iter().find(|s| &s.id == id);
    let room = match (&t.room, t.on_roof) {
        (Some(id), _) => named(id).ok_or(Nowhere::NoRoom)?,
        (None, false) => return Err(Nowhere::NoRoom),
        // The largest room right under a flat roof.
        (None, true) => {
            let mut why = Nowhere::NoRoom;
            let mut best: Option<(i128, &Space)> = None;
            for s in &p.arch.spaces {
                match roof_over(p, s) {
                    Ok(_) => {
                        let area = poly(&s.contour).area();
                        if best.is_none_or(|b| area > b.0) {
                            best = Some((area, s));
                        }
                    }
                    Err(Nowhere::Pitched) => why = Nowhere::Pitched,
                    Err(_) => {}
                }
            }
            best.map(|b| b.1).ok_or(why)?
        }
    };
    let mut taken: Vec<Rect> = before
        .iter()
        .filter_map(|(o, x)| Some((o, x.as_ref().ok()?)))
        .filter(|(o, x)| o.on_roof == t.on_roof && x.level == &room.level)
        .map(|(_, x)| x.rect.clone())
        .collect();
    let z = if t.on_roof {
        roof_over(p, room)?.1
    } else {
        let here = |s: &&crate::Stair| s.from == room.level || s.to == room.level;
        taken.extend(p.arch.stairs.iter().filter(here).map(|s| s.rect.clone()));
        let level = p.levels.iter().find(|l| l.id == room.level);
        level.map_or(0, |l| l.elevation_mm.0)
    };
    Ok(Placed {
        thing: t,
        room,
        level: &room.level,
        rect: spot(&room.contour, &taken, t.at, (w, d))?,
        z: [Mm(z), Mm(z + h)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Real, Source, SpcId, ThgId, ThingKind};

    fn house() -> Project {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        crate::from_json_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn thing(n: u64, room: Option<u64>, size: [i64; 3]) -> Thing {
        Thing {
            id: ThgId::new(n),
            kind: ThingKind::WaterTank,
            name: None,
            mass_kg: Some(Real(1020.0)),
            kg_m2: None,
            size_mm: Some(size.map(Mm)),
            on_roof: false,
            room: room.map(SpcId::new),
            at: None,
            source: Source::Assumption {
                reason: "test".into(),
            },
        }
    }

    fn rects(p: &Project) -> Vec<Result<[i64; 4], Nowhere>> {
        let of = |r: &Rect| [r.min.0 .0, r.min.1 .0, r.max.0 .0, r.max.1 .0];
        let all = places(p).into_iter();
        all.map(|(_, x)| x.map(|x| of(&x.rect))).collect()
    }

    #[test]
    fn in_the_middle_of_its_room_clear_of_the_stair_and_of_the_others() {
        let mut p = house();
        p.design_settings.things = Some(vec![
            thing(1, Some(5), [1100, 1100, 1400]),
            // The hall with the stair, x 6000..9600, y 4000..11200: the stair starts at 8200.
            thing(2, Some(7), [600, 1500, 2000]),
            // Beside the first: the larger rest of the room is above or below it.
            thing(3, Some(5), [600, 600, 1000]),
            thing(4, Some(9), [3000, 3000, 1000]),
            thing(5, Some(99), [100, 100, 100]),
            thing(6, None, [100, 100, 100]),
        ]);
        let got = rects(&p);
        // spc-5 is 3000..6000 by 4000..7600.
        assert_eq!(got[0], Ok([3950, 5250, 5050, 6350]));
        assert_eq!(got[1], Ok([7500, 5350, 8100, 6850]));
        assert_eq!(got[2], Ok([4200, 4325, 4800, 4925]));
        assert_eq!(got[3], Err(Nowhere::NoSpace));
        assert_eq!(
            (got[4], got[5]),
            (Err(Nowhere::NoRoom), Err(Nowhere::NoRoom))
        );
        let places = places(&p);
        let tank = places[0].1.as_ref().unwrap();
        assert_eq!(
            (tank.level.as_str(), tank.z),
            ("lvl-2", [Mm(3100), Mm(4500)])
        );
    }

    #[test]
    fn where_the_user_has_said() {
        let mut p = house();
        let at = |x, y, size| Thing {
            at: Some(Xy::new(x, y)),
            ..thing(1, Some(5), size)
        };
        let put = |p: &mut Project, t: Thing| {
            p.design_settings.things = Some(vec![t]);
            rects(p)[0]
        };
        assert_eq!(
            put(&mut p, at(3700, 4700, [1000, 1000, 1])),
            Ok([3200, 4200, 4200, 5200])
        );
        // Across, where it fits only so.
        let long = at(3500, 5800, [3000, 600, 1]);
        assert_eq!(put(&mut p, long), Ok([3200, 4300, 3800, 7300]));
        assert_eq!(
            put(&mut p, at(3100, 4700, [1000, 1000, 1])),
            Err(Nowhere::NoSpace)
        );
    }

    #[test]
    fn on_a_flat_roof_only() {
        let mut p = house();
        let mut tank = thing(1, None, [1100, 1100, 1400]);
        tank.on_roof = true;
        p.design_settings.things = Some(vec![tank.clone()]);
        assert_eq!(rects(&p), [Err(Nowhere::Pitched)]);
        let roof = &mut p.arch.roofs[0];
        roof.kind = RoofKind::Flat;
        roof.thickness_mm = Some(Mm(200));
        for q in &mut roof.planes[0].points {
            q.2 = Mm(6200);
        }
        // Over the hall, the largest room of the upper storey: 6000..9600 by 4000..11200.
        // The stair does not come up here.
        assert_eq!(rects(&p), [Ok([7250, 7050, 8350, 8150])]);
        let z = places(&p)[0].1.as_ref().unwrap().z;
        assert_eq!(z, [Mm(6400), Mm(7800)]);
        // Over a room of the user; none under another storey.
        tank.room = Some(SpcId::new(9));
        p.design_settings.things = Some(vec![tank.clone()]);
        assert_eq!(rects(&p), [Ok([10550, 8850, 11650, 9950])]);
        tank.room = Some(SpcId::new(1));
        p.design_settings.things = Some(vec![tank]);
        assert_eq!(rects(&p), [Err(Nowhere::Storey)]);
    }

    #[test]
    fn the_largest_part_of_a_room_with_a_corner() {
        let at = |v: &[(i64, i64)]| v.iter().map(|q| Xy::new(q.0, q.1)).collect::<Vec<Xy>>();
        // An L: 6 by 2 metres below, 2 by 6 on the left.
        let l = at(&[
            (0, 0),
            (6000, 0),
            (6000, 2000),
            (2000, 2000),
            (2000, 7000),
            (0, 7000),
        ]);
        let r = largest(&l, &[], (1000, 1000)).unwrap();
        assert_eq!((r.min, r.max), (Xy::new(0, 0), Xy::new(2000, 7000)));
        assert!(largest(&l, &[], (2500, 2500)).is_none());
        // Its long side goes along the long side of what is free.
        let q = spot(&l, &[], None, (3000, 800)).unwrap();
        assert_eq!((q.min, q.max), (Xy::new(600, 2000), Xy::new(1400, 5000)));
    }
}
