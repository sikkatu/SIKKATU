// SPDX-License-Identifier: AGPL-3.0-or-later
//! The terraces on the roof of the lower storey (PR 5.7): whether the house stands where winters
//! are, and where the water of a terrace goes. A flat roof has its gullies by the same rules
//! (PR 6.4).
//!
//! Where there is a winter the pipes stand in the warm house: two gullies at the least, so far
//! from the parapet that the waterproofing round them can be laid, each beside a wall of the storey
//! below and away from its windows, best in the corner of a room: there the pipe goes down in a
//! box. Where there is none the water goes through the parapet into a pipe outside, away from the
//! windows too. Of the places the ones are taken from which the farthest point of the terrace is
//! the nearest: the screed is the thinner. An overflow goes through the parapet as near to a drain
//! as it can.

use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::extent::free_floor;
use sikkatu_model::facade::type_of;
use sikkatu_model::terrace::{on_parapet_mm, parapet_of, terrace_rules};
use sikkatu_model::units::poly;
use sikkatu_model::{
    Drain, DrainKind, LvlId, Mm, OpenSky, Paving, Project, Roof, RoofKind, RoomKind, Space, SpcId,
    Wall, Xy,
};
use sikkatu_struct::place_of;
use sikkatu_verify::layout::{wall_line, WallLine};

use crate::corner::latitude;

/// Whether water freezes in a pipe outside at the plot of `p`: by the snow of the site where that is
/// known, else by its place on the map or by its country.
pub fn winter(p: &Project) -> bool {
    if let Some(s) = &p.site.snow {
        return s.value.ground_kpa.0 > 0.0;
    }
    match latitude(p) {
        Some(lat) => !(-23.5..=23.5).contains(&lat),
        None => place_of(p).code.as_deref() != Some("th"),
    }
}

/// What a terrace on a roof of the house of `p` is made of, before its drains have their places: as
/// the user has said, tiles on supports where he has not.
pub fn sky(p: &Project) -> OpenSky {
    let said = p.brief.roof.as_ref().and_then(|r| r.value.paving);
    OpenSky {
        paving: said.unwrap_or(Paving::Pedestals),
        insulation_mm: Mm(if winter(p) {
            terrace_rules().insulation.mm
        } else {
            0
        }),
        drains: Vec::new(),
    }
}

/// The least height of a storey whose rooms have a terrace of an ordinary size over them, whole
/// 100 mm: the falls go no farther than `FALL_MM` to a drain.
pub fn storey_mm(p: &Project) -> i64 {
    const FALL_MM: i64 = 4500;
    const SLAB_MM: i64 = 200;
    let r = terrace_rules();
    let sky = sky(p);
    // A square whose corner is so far from a drain in its middle.
    let c = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
    let s = Space {
        id: SpcId::new(1),
        level: sikkatu_model::LvlId::new(1),
        kind: sikkatu_model::RoomKind::Terrace,
        name: String::new(),
        contour: c.map(|q| Xy::new(q.0 * FALL_MM, q.1 * FALL_MM)).to_vec(),
        net_area_m2: sikkatu_model::Real(0.0),
        open_sides: Vec::new(),
        open_sky: None,
        origin: None,
    };
    let middle = Drain {
        kind: DrainKind::Gully,
        at: Xy::new(0, 0),
    };
    let sky = OpenSky {
        drains: vec![middle],
        ..sky
    };
    let drop = sikkatu_model::terrace::drop_mm(&s, &sky);
    let least = r.room_mm.least + drop + SLAB_MM + r.floor_mm;
    (least + 99).div_euclid(100) * 100
}

/// From place to place of a drain, mm.
const STEP_MM: i64 = 300;
/// How far the box of a pipe, or a pipe outside, stays from a door or a window, mm.
const CLEAR_MM: i64 = 250;
/// What a metre from the corner of a room below costs against the rise of the falls, mm.
const OUT_OF_CORNER: i64 = 8;

/// A place a drain may have: where it is, and what it costs beside the falls.
struct Spot {
    at: (i64, i64),
    cost: i64,
}

/// A wall round a terrace, its parapet or that of the house beside it.
struct Round<'a> {
    wall: &'a Wall,
    parapet: bool,
    along_x: bool,
    pos: i64,
    lo: i64,
    hi: i64,
    /// Towards the terrace, across its line.
    inwards: i64,
    /// How far in that way the axis of a gully is from its line at the least, whole 50 mm: so far
    /// from its face that the waterproofing can be laid round it.
    clear: i64,
}

fn round<'a>(p: &'a Project, s: &Space) -> Vec<Round<'a>> {
    let contour = poly(&s.contour);
    let of = |w: &'a Wall| {
        let l = wall_line(w)?;
        let on = |v: i64| {
            let t = (l.lo + l.hi) / 2;
            let q = if l.along_x {
                (t, l.pos + v)
            } else {
                (l.pos + v, t)
            };
            contour.locate(Pt::new(q.0, q.1)) == Location::Inside
        };
        let inwards = match (on(10), on(-10)) {
            (true, false) => 1,
            (false, true) => -1,
            _ => return None,
        };
        let t = type_of(p, w)?;
        let parapet = parapet_of(p, w).is_some();
        let wool = s.open_sky.as_ref().map_or(0, on_parapet_mm);
        let face = match parapet {
            true => t.faces()[0].ceil() as i64 + wool,
            false => t.out_mm(),
        };
        let clear = face + terrace_rules().drains.from_parapet_mm;
        Some(Round {
            wall: w,
            parapet,
            along_x: l.along_x,
            pos: l.pos,
            lo: l.lo,
            hi: l.hi,
            inwards,
            clear: (clear + 49).div_euclid(50) * 50,
        })
    };
    let own = p.arch.walls.iter().filter(|w| w.level == s.level);
    own.filter_map(of).collect()
}

impl Round<'_> {
    /// A gully at `q` can have its place, as far as this wall is concerned.
    fn lets(&self, q: (i64, i64)) -> bool {
        let (t, across) = if self.along_x { q } else { (q.1, q.0) };
        t < self.lo || t > self.hi || (across - self.pos) * self.inwards >= self.clear
    }
}

/// A wall round a terrace with the walls below it.
struct Side<'a> {
    of: &'a Round<'a>,
    /// Doors and windows of the storey below on its line, those of its own, and the ends of walls
    /// that meet it below.
    holes: Vec<(i64, i64)>,
    corners: Vec<i64>,
}

fn sides<'a>(p: &Project, s: &Space, round: &'a [Round<'a>]) -> Vec<Side<'a>> {
    let below = {
        let own = p.levels.iter().find(|l| l.id == s.level);
        let own = own.map_or(0, |l| l.elevation_mm.0);
        let under = p.levels.iter().filter(|l| l.elevation_mm.0 < own);
        under.max_by_key(|l| l.elevation_mm.0).map(|l| &l.id)
    };
    let holes = |w: &Wall, l: &WallLine| {
        let on = p.arch.openings.iter().filter(|o| o.host == w.id);
        on.map(|o| l.span_of(o)).collect::<Vec<_>>()
    };
    let of = |r: &'a Round<'a>| {
        let own = wall_line(r.wall).map(|l| holes(r.wall, &l));
        let mut out = Side {
            of: r,
            holes: own.unwrap_or_default(),
            corners: vec![r.lo, r.hi],
        };
        for v in p.arch.walls.iter().filter(|v| Some(&v.level) == below) {
            let Some(l) = wall_line(v) else { continue };
            if l.along_x == r.along_x && l.pos == r.pos {
                out.corners.extend([l.lo, l.hi]);
                out.holes.extend(holes(v, &l));
            } else if l.along_x != r.along_x && (l.lo == r.pos || l.hi == r.pos) {
                out.corners.push(l.pos);
            }
        }
        out
    };
    round.iter().map(of).collect()
}

impl Side<'_> {
    fn free(&self, t: i64) -> bool {
        let clear = |h: &(i64, i64)| t <= h.0 - CLEAR_MM || h.1 + CLEAR_MM <= t;
        self.holes.iter().all(clear)
    }

    fn at(&self, t: i64, in_mm: i64) -> (i64, i64) {
        let across = self.of.pos + self.of.inwards * in_mm;
        if self.of.along_x {
            (t, across)
        } else {
            (across, t)
        }
    }

    /// The places along it so far from its line, none in front of a door or a window below, and none
    /// nearer than `ends` to the ends of it.
    fn spots(&self, in_mm: i64, ends: [i64; 2]) -> Vec<Spot> {
        let (from, to) = (self.of.lo + ends[0], self.of.hi - ends[1]);
        let mut at: Vec<i64> = (from..=to).step_by(STEP_MM as usize).chain([to]).collect();
        // Beside the walls that meet it below.
        let beside = |c: &i64| [c - 400, *c, c + 400];
        at.extend(self.corners.iter().flat_map(beside));
        at.retain(|t| (from..=to).contains(t) && self.free(*t));
        at.sort_unstable();
        at.dedup();
        let far = |t: i64| {
            self.corners
                .iter()
                .map(|c| (c - t).abs())
                .min()
                .unwrap_or(0)
        };
        let of = |t: i64| Spot {
            at: self.at(t, in_mm),
            cost: (far(t) - 600).max(0) * OUT_OF_CORNER / 1000,
        };
        at.into_iter().map(of).collect()
    }
}

/// How far the farthest of `points` is from the nearest of `drains`, as the falls go.
fn farthest(points: &[(i64, i64)], drains: &[(i64, i64)]) -> i64 {
    let far = |q: &(i64, i64)| {
        let of = |d: &(i64, i64)| (q.0 - d.0).abs().max((q.1 - d.1).abs());
        drains.iter().map(of).min().unwrap_or(0)
    };
    points.iter().map(far).max().unwrap_or(0)
}

/// The ways of the water from all the points to the nearest of `drains`, added up.
fn together(points: &[(i64, i64)], drains: &[(i64, i64)]) -> i64 {
    let near = |p: &(i64, i64)| {
        let of = |d: &(i64, i64)| (d.0 - p.0).abs().max((d.1 - p.1).abs());
        drains.iter().map(of).min().unwrap_or(0)
    };
    points.iter().map(near).sum()
}

/// The corners of a contour and a net of points in it.
fn net(contour: &Poly) -> Vec<(i64, i64)> {
    let xs = || contour.points().iter().map(|q| q.x);
    let ys = || contour.points().iter().map(|q| q.y);
    let (x0, x1) = (xs().min().unwrap_or(0), xs().max().unwrap_or(0));
    let (y0, y1) = (ys().min().unwrap_or(0), ys().max().unwrap_or(0));
    let net = (y0..=y1)
        .step_by(300)
        .flat_map(|y| (x0..=x1).step_by(300).map(move |x| (x, y)));
    let inside = |q: &(i64, i64)| contour.locate(Pt::new(q.0, q.1)) != Location::Outside;
    let net = net.filter(inside);
    net.chain(contour.points().iter().map(|q| (q.x, q.y)))
        .collect()
}

/// The `want` places of `spots` from which the farthest of `points` is the nearest: the best two
/// together, then one more after another where it helps most, all of the points where the farthest
/// does not tell. No two are nearer to each other than `apart`, or than a half of it where the spots
/// leave no other choice.
fn best_of(points: &[(i64, i64)], spots: &[Spot], want: usize, apart: i64) -> Vec<(i64, i64)> {
    let fall = terrace_rules().fall_pct / 100.0;
    let off = |a: (i64, i64), b: (i64, i64), least: i64| {
        let d = (a.0 - b.0, a.1 - b.1);
        d.0 * d.0 + d.1 * d.1 >= least * least
    };
    let ways = [apart, apart / 2, 0];
    let mut taken: Vec<(i64, i64)> = Vec::new();
    if want >= 2 && spots.len() >= 2 {
        let two = ways.iter().find_map(|least| {
            let mut best: Option<(i64, usize, usize)> = None;
            for i in 0..spots.len() {
                for j in i + 1..spots.len() {
                    let (a, b) = (&spots[i], &spots[j]);
                    if !off(a.at, b.at, *least) {
                        continue;
                    }
                    let far = farthest(points, &[a.at, b.at]);
                    let cost = (fall * far as f64).round() as i64 + a.cost + b.cost;
                    if best.is_none_or(|x| (cost, i, j) < x) {
                        best = Some((cost, i, j));
                    }
                }
            }
            best
        });
        taken.extend(two.iter().flat_map(|b| [spots[b.1].at, spots[b.2].at]));
    }
    while taken.len() < want && taken.len() < spots.len() {
        let cost = |k: usize| {
            let all = [&taken[..], &[spots[k].at]].concat();
            let far = farthest(points, &all);
            let cost = (fall * far as f64).round() as i64 + spots[k].cost;
            (cost, together(points, &all), k)
        };
        let free = |least: i64| {
            let own = (0..spots.len()).filter(|k| !taken.contains(&spots[*k].at));
            own.filter(|k| taken.iter().all(|q| off(*q, spots[*k].at, least)))
                .min_by_key(|k| cost(*k))
        };
        let Some(k) = ways.iter().find_map(|least| free(*least)) else {
            break;
        };
        taken.push(spots[k].at);
    }
    taken.sort_unstable();
    taken
}

/// Where the water of the terrace `s` goes.
fn drained(p: &Project, s: &Space) -> Vec<Drain> {
    let r = terrace_rules();
    let contour = poly(&s.contour).to_ccw();
    let round = round(p, s);
    let sides = sides(p, s, &round);
    let parapets = || sides.iter().filter(|x| x.of.parapet);
    let points = net(&contour);
    let area = contour.area() as f64 / 1e6;
    let warm = s.open_sky.as_ref().is_some_and(|k| k.insulation_mm.0 == 0);
    let from_ends = [r.drains.from_parapet_mm; 2];
    let mut spots: Vec<Spot> = Vec::new();
    if warm {
        spots.extend(parapets().flat_map(|x| x.spots(0, from_ends)));
    } else {
        for x in &sides {
            // As near to the wall as a gully may be, and to those at its ends.
            let end = |at: i64| {
                let across = |w: &&Round| {
                    w.along_x != x.of.along_x && w.pos == at && w.lo <= x.of.pos && x.of.pos <= w.hi
                };
                round
                    .iter()
                    .filter(across)
                    .map(|w| w.clear)
                    .max()
                    .unwrap_or(0)
            };
            spots.extend(x.spots(x.of.clear, [end(x.of.lo), end(x.of.hi)]));
        }
        spots.retain(|q| round.iter().all(|w| w.lets(q.at)));
    }
    let least = if warm { 1 } else { r.drains.least };
    let want = ((area / r.drains.each_m2).ceil() as usize).max(least);
    let taken = best_of(&points, &spots, want, 0);
    let kind = if warm {
        DrainKind::Spout
    } else {
        DrainKind::Gully
    };
    let put = |kind, q: (i64, i64)| Drain {
        kind,
        at: Xy::new(q.0, q.1),
    };
    let mut out: Vec<Drain> = taken.iter().map(|q| put(kind, *q)).collect();
    // The overflow: beside a drain, with room for both openings where both go through the parapet.
    let apart = if warm {
        r.overflow.wide_mm + r.drains.bore_mm + 300
    } else {
        0
    };
    let over = parapets().flat_map(|x| x.spots(0, from_ends));
    let near = |q: &(i64, i64)| {
        let of = |d: &(i64, i64)| (q.0 - d.0).abs().max((q.1 - d.1).abs());
        taken.iter().map(of).min().unwrap_or(0)
    };
    let over = over.map(|x| x.at).filter(|q| near(q) >= apart);
    out.extend(
        over.min_by_key(|q| (near(q), *q))
            .map(|q| put(DrainKind::Overflow, q)),
    );
    out
}

/// The drains of every terrace on a roof of the plan `p`, whose doors and windows have their places.
pub fn drains(p: &Project) -> Vec<(SpcId, Vec<Drain>)> {
    let all = p.arch.spaces.iter().filter(|s| s.open_sky.is_some());
    all.map(|s| (s.id.clone(), drained(p, s))).collect()
}

/// How far the axis of a pipe in the corner of a room is from the faces of its walls, mm: the box
/// round it is as small as it can be.
const IN_CORNER_MM: i64 = 150;
/// How far the axis of a pipe beside the house is from the face of the wall, mm.
const OUTSIDE_MM: i64 = 150;
/// Two gullies of a flat roof are no nearer to each other than this, mm: a half of the side of the
/// square each of them is for (`drains.each_m2`). Nearer ones do the work of one.
const APART_MM: i64 = 3500;

/// The places a gully of a flat roof may have in the house: in the corners of the rooms of the
/// highest storey, where the pipe is hidden in a box, best where nobody sleeps or sits. It goes on
/// down beside a wall of every storey below, through no door and before no window.
fn in_corners(p: &Project) -> Vec<Spot> {
    let mut levels: Vec<_> = p.levels.iter().collect();
    levels.sort_by_key(|l| -l.elevation_mm.0);
    let Some(top) = levels.first() else {
        return Vec::new();
    };
    // What it costs to have a pipe in a room, against the rise of the falls, mm.
    let cost = |k: RoomKind| match k {
        RoomKind::Bathroom | RoomKind::Toilet | RoomKind::Utility | RoomKind::Storage => 0,
        RoomKind::Hall | RoomKind::Corridor | RoomKind::Kitchen => 10,
        _ => 30,
    };
    let wells = |q: Pt| {
        let mut all = p.arch.stairs.iter();
        all.any(|t| {
            let (a, b) = (&t.rect.min, &t.rect.max);
            a.0 .0 <= q.x && q.x <= b.0 .0 && a.1 .0 <= q.y && q.y <= b.1 .0
        })
    };
    // How far a place is from the nearest wall of a storey, and none in a wall, in a door or before
    // a window.
    let beside = |q: Pt, level: &LvlId| -> Option<i64> {
        let mut near = i64::MAX;
        for w in p.arch.walls.iter().filter(|w| &w.level == level) {
            let (Some(l), Some(t)) = (wall_line(w), type_of(p, w)) else {
                continue;
            };
            let (along, across) = if l.along_x { (q.x, q.y) } else { (q.y, q.x) };
            if along < l.lo || along > l.hi {
                continue;
            }
            let [inside, outside] = t.faces();
            let face = inside.max(outside).ceil() as i64;
            let off = (across - l.pos).abs() - face;
            if off < IN_CORNER_MM - 50 {
                return None;
            }
            let holes = p.arch.openings.iter().filter(|o| o.host == w.id);
            let mut holes = holes.map(|o| l.span_of(o));
            let before = holes.any(|h| h.0 - CLEAR_MM < along && along < h.1 + CLEAR_MM);
            if before && off < 600 {
                return None;
            }
            near = near.min(off);
        }
        Some(near)
    };
    let mut out = Vec::new();
    for s in p
        .arch
        .spaces
        .iter()
        .filter(|s| s.level == top.id && s.open_sky.is_none())
    {
        for (ring, _) in free_floor(p, s) {
            let n = ring.len();
            for i in 0..n {
                let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
                let way =
                    |p: (i64, i64), q: (i64, i64)| ((q.0 - p.0).signum(), (q.1 - p.1).signum());
                let (u, v) = (way(a, b), way(b, c));
                // Only where the room is on the inner side of the corner.
                if u.0 * v.1 - u.1 * v.0 <= 0 {
                    continue;
                }
                let at = |k: i64| (b.0 + k * (v.0 - u.0), b.1 + k * (v.1 - u.1));
                let q = at(IN_CORNER_MM);
                let here = Pt::new(q.0, q.1);
                let down = levels.iter().map(|l| beside(here, &l.id));
                let Some(off) = down.collect::<Option<Vec<i64>>>().filter(|_| !wells(here)) else {
                    continue;
                };
                // Where it stands free in a room below, its box is in the way.
                let free = off.iter().filter(|v| **v > 2 * IN_CORNER_MM).count() as i64;
                out.push(Spot {
                    at: q,
                    cost: cost(s.kind) + 100 * free,
                });
            }
        }
    }
    out
}

/// The places it may have beside the house, in the overhang over an outside wall, away from the
/// windows of all storeys.
fn in_overhang(p: &Project, contour: &Poly) -> Vec<Spot> {
    let mut out = Vec::new();
    let top = p
        .levels
        .iter()
        .max_by_key(|l| l.elevation_mm.0)
        .map(|l| &l.id);
    for w in p
        .arch
        .walls
        .iter()
        .filter(|w| w.external && Some(&w.level) == top)
    {
        let (Some(l), Some(t)) = (wall_line(w), type_of(p, w)) else {
            continue;
        };
        let holes: Vec<(i64, i64)> = p
            .arch
            .openings
            .iter()
            .filter_map(|o| {
                let host = p.arch.walls.iter().find(|w| w.id == o.host)?;
                let own = wall_line(host)?;
                (own.along_x == l.along_x && own.pos == l.pos).then(|| own.span_of(o))
            })
            .collect();
        let off = t.out_mm() + OUTSIDE_MM;
        let ends = [l.lo + 300, l.hi - 300];
        let all = (ends[0]..=ends[1])
            .step_by(STEP_MM as usize)
            .chain([ends[1]]);
        for along in all {
            let free = holes
                .iter()
                .all(|h| along <= h.0 - CLEAR_MM || h.1 + CLEAR_MM <= along);
            for across in [l.pos + off, l.pos - off] {
                let q = if l.along_x {
                    (along, across)
                } else {
                    (across, along)
                };
                let there = Pt::new(q.0, q.1);
                let inside = p.arch.spaces.iter().any(|s| {
                    Some(&s.level) == top && poly(&s.contour).locate(there) != Location::Outside
                });
                if free && !inside && contour.locate(there) == Location::Inside {
                    out.push(Spot { at: q, cost: 0 });
                }
            }
        }
    }
    out
}

/// Where the water of the flat roof `r` goes: to two gullies at the least, those from which its
/// farthest point is the nearest, for the screed is the thinner. Where a winter is they stand in the
/// warm house, else beside it.
fn off_the_roof(p: &Project, r: &Roof) -> Vec<Drain> {
    let rules = &terrace_rules().drains;
    let Some(plane) = r.planes.first().filter(|_| r.kind == RoofKind::Flat) else {
        return Vec::new();
    };
    let ring = plane.points.iter().map(|q| Pt::new(q.0 .0, q.1 .0));
    let contour = Poly::new(ring.collect()).to_ccw();
    let mut spots = match winter(p) {
        true => in_corners(p),
        false => in_overhang(p, &contour),
    };
    if spots.is_empty() {
        spots = in_corners(p);
    }
    spots.sort_by_key(|s| (s.at, s.cost));
    spots.dedup_by_key(|s| s.at);
    let area = contour.area() as f64 / 1e6;
    let want = ((area / rules.each_m2).ceil() as usize).max(rules.least);
    let taken = best_of(&net(&contour), &spots, want, APART_MM);
    let put = |q: &(i64, i64)| Drain {
        kind: DrainKind::Gully,
        at: Xy::new(q.0, q.1),
    };
    taken.iter().map(put).collect()
}

/// Gives the terraces and the flat roofs of `p` their drains.
pub fn drain(p: &mut Project) {
    let roofs: Vec<Vec<Drain>> = p.arch.roofs.iter().map(|r| off_the_roof(p, r)).collect();
    for (r, all) in p.arch.roofs.iter_mut().zip(roofs) {
        r.drains = all;
    }
    for (id, all) in drains(p) {
        let s = p.arch.spaces.iter_mut().find(|s| s.id == id);
        if let Some(k) = s.and_then(|s| s.open_sky.as_mut()) {
            k.drains = all;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json, Value};

    /// The houses of the variants of the brief `name`, with so much snow on the ground.
    fn houses(name: &str, snow_kpa: f64) -> Vec<Project> {
        let read = |file: String| -> Value {
            let path = format!("{}/../tests/{file}", env!("CARGO_MANIFEST_DIR"));
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
        };
        let words = read(format!("briefs/{name}.brief.json"));
        let plans = read(format!("plans/{name}.seed1.json"));
        let house = |c: &Value| {
            let mut p = Project::new(
                sikkatu_model::Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
                sikkatu_model::Title::parse(name).unwrap(),
                sikkatu_model::Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
            );
            p.site = from_value(words["site"].clone()).unwrap();
            p.site.snow = Some(sikkatu_model::Fact {
                value: from_value(json!({"ground_kpa": snow_kpa})).unwrap(),
                source: from_value(json!({"kind": "user", "op": 1, "quote": "snow"})).unwrap(),
            });
            p.brief = from_value(words["brief"].clone()).unwrap();
            p.levels = from_value(c["levels"].clone()).unwrap();
            p.lib.materials = from_value(c["lib"]["materials"].clone()).unwrap();
            p.lib.wall_types = from_value(c["lib"]["wall_types"].clone()).unwrap();
            p.lib.opening_types = from_value(c["lib"]["opening_types"].clone()).unwrap();
            p.arch = from_value(c["arch"].clone()).unwrap();
            drain(&mut p);
            p
        };
        plans["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(house)
            .collect()
    }

    /// A flat roof has gullies enough for its area, two at the least. Where there is a winter each
    /// goes down inside, off the walls of every storey, through no door and before no window; where
    /// there is none it goes down beside the house, away from the windows of every storey.
    #[test]
    fn a_flat_roof_has_its_gullies() {
        for (name, snow_kpa) in [("b03", 0.0), ("b03", 1.8), ("b05", 0.0), ("b05", 1.8)] {
            for p in houses(name, snow_kpa) {
                assert_eq!(winter(&p), snow_kpa > 0.0);
                let r = &p.arch.roofs[0];
                assert_eq!((r.kind, p.arch.roofs.len()), (RoofKind::Flat, 1));
                let ring: Vec<Xy> = r.planes[0].points.iter().map(|q| Xy(q.0, q.1)).collect();
                let whole = poly(&ring).to_ccw();
                // A pipe of 100 mm is enough for 50 square metres.
                let want = ((whole.area() as f64 / 50e6).ceil() as usize).max(2);
                assert_eq!(r.drains.len(), want, "{name}");
                // Two of them side by side would do the work of one.
                for (i, a) in r.drains.iter().enumerate() {
                    for b in &r.drains[i + 1..] {
                        let d = [a.at.0 .0 - b.at.0 .0, a.at.1 .0 - b.at.1 .0];
                        assert!(d[0] * d[0] + d[1] * d[1] >= 1750 * 1750, "{name} {d:?}");
                    }
                }
                for d in &r.drains {
                    let at = Pt::new(d.at.0 .0, d.at.1 .0);
                    assert_eq!(d.kind, DrainKind::Gully);
                    assert_eq!(whole.locate(at), Location::Inside, "{name} {at:?}");
                    let rooms = p.arch.spaces.iter();
                    let within = rooms.filter(|s| poly(&s.contour).locate(at) != Location::Outside);
                    let storeys = if snow_kpa > 0.0 { p.levels.len() } else { 0 };
                    assert_eq!(within.count(), storeys, "{name} {at:?}");
                    for w in &p.arch.walls {
                        // Along the wall from its first end, and off its axis.
                        let [ax, ay, bx, by] = [w.a.0 .0, w.a.1 .0, w.b.0 .0, w.b.1 .0];
                        let (dx, dy) = ((bx - ax).signum(), (by - ay).signum());
                        let along = (at.x - ax) * dx + (at.y - ay) * dy;
                        let off = ((at.x - ax) * dy - (at.y - ay) * dx).abs();
                        if !(0..=(bx - ax).abs() + (by - ay).abs()).contains(&along) {
                            continue;
                        }
                        assert!(
                            off >= 150,
                            "{name} {at:?} is {off} mm from the axis of {}",
                            w.id
                        );
                        for o in p
                            .arch
                            .openings
                            .iter()
                            .filter(|o| o.host == w.id && off < 600)
                        {
                            let (from, to) = (o.offset_mm.0, o.offset_mm.0 + o.width_mm.0);
                            assert!(along < from || to < along, "{name} {at:?} before {}", o.id);
                        }
                    }
                }
            }
        }
    }
}
