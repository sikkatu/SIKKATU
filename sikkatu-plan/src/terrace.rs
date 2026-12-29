// SPDX-License-Identifier: AGPL-3.0-or-later
//! The terraces on the roof of the lower storey (PR 5.7): whether the house stands where winters
//! are, and where the water of a terrace goes.
//!
//! Where there is a winter the pipes stand in the warm house: two gullies at the least, so far
//! from the parapet that the waterproofing round them can be laid, each beside a wall of the storey
//! below and away from its windows, best in the corner of a room: there the pipe goes down in a
//! box. Where there is none the water goes through the parapet into a pipe outside, away from the
//! windows too. Of the places the ones are taken from which the farthest point of the terrace is
//! the nearest: the screed is the thinner. An overflow goes through the parapet as near to a drain
//! as it can.

use sikkatu_geom::{Location, Pt};
use sikkatu_model::facade::type_of;
use sikkatu_model::terrace::{on_parapet_mm, parapet_of, terrace_rules};
use sikkatu_model::units::poly;
use sikkatu_model::{Drain, DrainKind, Mm, OpenSky, Paving, Project, Space, SpcId, Wall, Xy};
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

/// Where the water of the terrace `s` goes.
fn drained(p: &Project, s: &Space) -> Vec<Drain> {
    let r = terrace_rules();
    let contour = poly(&s.contour).to_ccw();
    let round = round(p, s);
    let sides = sides(p, s, &round);
    let parapets = || sides.iter().filter(|x| x.of.parapet);
    let points: Vec<(i64, i64)> = {
        let xs = || contour.points().iter().map(|q| q.x);
        let ys = || contour.points().iter().map(|q| q.y);
        let (x0, x1) = (xs().min().unwrap_or(0), xs().max().unwrap_or(0));
        let (y0, y1) = (ys().min().unwrap_or(0), ys().max().unwrap_or(0));
        let net = (y0..=y1)
            .step_by(300)
            .flat_map(|y| (x0..=x1).step_by(300).map(move |x| (x, y)));
        let inside =
            |q: &(i64, i64)| contour.locate(sikkatu_geom::Pt::new(q.0, q.1)) != Location::Outside;
        let net = net.filter(inside);
        net.chain(contour.points().iter().map(|q| (q.x, q.y)))
            .collect()
    };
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
    let mut taken: Vec<(i64, i64)> = Vec::new();
    if want >= 2 && spots.len() >= 2 {
        // The best two together, then one more where it helps most.
        let mut best: Option<(i64, usize, usize)> = None;
        for i in 0..spots.len() {
            for j in i + 1..spots.len() {
                let (a, b) = (&spots[i], &spots[j]);
                let far = farthest(&points, &[a.at, b.at]);
                let cost = (r.fall_pct / 100.0 * far as f64).round() as i64 + a.cost + b.cost;
                if best.is_none_or(|x| (cost, i, j) < x) {
                    best = Some((cost, i, j));
                }
            }
        }
        taken.extend(best.iter().flat_map(|b| [spots[b.1].at, spots[b.2].at]));
    }
    while taken.len() < want && taken.len() < spots.len() {
        let cost = |k: usize| {
            let all = [&taken[..], &[spots[k].at]].concat();
            let far = farthest(&points, &all);
            (r.fall_pct / 100.0 * far as f64).round() as i64 + spots[k].cost
        };
        let free = (0..spots.len()).filter(|k| !taken.contains(&spots[*k].at));
        let Some(k) = free.min_by_key(|k| (cost(*k), *k)) else {
            break;
        };
        taken.push(spots[k].at);
    }
    taken.sort_unstable();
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

/// Gives the terraces of `p` their drains.
pub fn drain(p: &mut Project) {
    for (id, all) in drains(p) {
        let s = p.arch.spaces.iter_mut().find(|s| s.id == id);
        if let Some(k) = s.and_then(|s| s.open_sky.as_mut()) {
            k.drains = all;
        }
    }
}
