// SPDX-License-Identifier: AGPL-3.0-or-later
//! The loads of the house counted once more (PR 5.8), the check `loads`: `loads-differ`.
//!
//! Everything the house is analysed and reinforced for begins with its loads, and an analysis
//! holds whatever loads it is given: its balance says that none of them was lost on the way to the
//! piles, and not that there were enough of them. What a square metre of a floor or of a wall
//! weighs comes here from the same tables; how much there is of everything is measured another
//! way, and what the loads of the model have is held against it:
//!
//! * the frame with the stairs: the concrete along upright lines through all of the house
//!   ([`crate::quantities::poured`]);
//! * each wall: along upright lines in its face, less the frame and the openings in it, with its
//!   doors and windows and with the layers in front of it;
//! * each room: its floor and those who walk there, by its outline less the openings of stairs;
//!   each slab: its ceiling;
//! * each roof: the planes it has, each as large as it is on its slope, and who mends it;
//! * each heavy thing of the user, by its mass, and what lies over a whole roof;
//! * what a load comes from is where the load is;
//! * the factors of the cases are those of the package, and the weight said of a case is that of
//!   its loads.
//!
//! It shares no code with `loads.build`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_model::catalog::STAIR_WAIST_MM;
use sikkatu_model::facade::type_of;
use sikkatu_model::landing::{self, Edge};
use sikkatu_model::lang::{num, object, ByLang, TextFile};
use sikkatu_model::terrace::{drop_mm, parapet_of};
use sikkatu_model::things::{self, over_roofs, Placed};
use sikkatu_model::{
    Code, FootingKind, Issue, Load, LoadWhat, Project, Roof, RoomKind, Slab, Space, StairKind,
    Wall, Xyz,
};
use sikkatu_norms::weights::{weights, G};
use sikkatu_norms::NormPackage;

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::concrete::{points_of, stair, Block, Concrete};
use crate::structure::{StaleLoadsCheck, NO_FRAME, NO_LOADS};

pub(crate) type P2 = [f64; 2];

/// How far down a floor may step, mm.
const STEP: f64 = 400.0;
/// How far apart the lines are along which a wall is measured, mm.
const EVERY: f64 = 50.0;
/// Reinforced concrete, kg/m3.
pub(crate) const CONCRETE: f64 = 2500.0;

/// The texts of the check (`data/texts_<lang>.json`, object `loads_check`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    /// `{id}` has `{has}` kN in the loads and is counted to `{needs}` kN.
    weight: String,
    /// The names of what has no id: the frame, and all the walls together.
    frame: String,
    walls: String,
    /// The load of `{id}` is `{has}` mm away from it.
    aside: String,
    /// A part of the wall `{id}` has `{has}` kN/m in the loads and is counted to `{needs}` kN/m.
    part: String,
    /// The factor of the case `{id}` is `{has}`, and `{needs}` by the norms.
    factor: String,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "loads_check", &T)
}

/// What a part of the house weighs or carries: what the loads of the model have, and what it is
/// counted to here, kN.
pub struct Counted {
    pub what: LoadWhat,
    pub of: String,
    pub has: f64,
    pub needs: f64,
}

/// The area of an outline of any shape, mm2.
pub(crate) fn area(c: &[P2]) -> f64 {
    let next = c.iter().cycle().skip(1);
    let twice: f64 = c
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    (twice / 2.0).abs()
}

pub(crate) fn far(a: P2, b: P2) -> f64 {
    let v = [b[0] - a[0], b[1] - a[1]];
    (v[0] * v[0] + v[1] * v[1]).sqrt()
}

pub(crate) fn points(c: &[sikkatu_model::Xy]) -> Vec<P2> {
    c.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]).collect()
}

/// From where to where an outline is, along X and along Y.
fn size(c: &[P2]) -> [P2; 2] {
    let of = |k: usize| {
        let all = c.iter().map(|p| p[k]);
        [
            all.clone().fold(f64::INFINITY, f64::min),
            all.fold(f64::NEG_INFINITY, f64::max),
        ]
    };
    [of(0), of(1)]
}

/// How much of a rectangle is in an outline with right angles, mm2: by the strips the corners of
/// both cut it into.
pub(crate) fn within(c: &[P2], [low, high]: [P2; 2]) -> f64 {
    let cuts = |k: usize| {
        let mut all: Vec<f64> = c.iter().map(|p| p[k].clamp(low[k], high[k])).collect();
        all.extend([low[k], high[k]]);
        all.sort_by(f64::total_cmp);
        all.dedup();
        all
    };
    let inside = |p: P2| {
        let next = c.iter().cycle().skip(1);
        let cross = c.iter().zip(next).filter(|(a, b)| {
            (a[0] > p[0]) != (b[0] > p[0])
                && a[1] + (b[1] - a[1]) * (p[0] - a[0]) / (b[0] - a[0]) < p[1]
        });
        cross.count() % 2 == 1
    };
    let mut out = 0.0;
    for x in cuts(0).windows(2) {
        for y in cuts(1).windows(2) {
            if inside([(x[0] + x[1]) / 2.0, (y[0] + y[1]) / 2.0]) {
                out += (x[1] - x[0]) * (y[1] - y[0]);
            }
        }
    }
    out
}

/// The area of a plane in space, m2, and that of its plan.
fn plane(points: &[Xyz]) -> [f64; 2] {
    let at = |i: usize| {
        let q = &points[i % points.len()];
        [q.0 .0 as f64, q.1 .0 as f64, q.2 .0 as f64]
    };
    let o = at(0);
    let mut n = [0.0; 3];
    for i in 1..points.len().saturating_sub(1) {
        let (a, b) = (at(i), at(i + 1));
        let (u, v) = (
            [0, 1, 2].map(|k| a[k] - o[k]),
            [0, 1, 2].map(|k| b[k] - o[k]),
        );
        n[0] += u[1] * v[2] - u[2] * v[1];
        n[1] += u[2] * v[0] - u[0] * v[2];
        n[2] += u[0] * v[1] - u[1] * v[0];
    }
    let whole = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    [whole, n[2].abs()].map(|v| v / 2.0 * 1e-6)
}

/// A short piece of a wall: how far its middle is from the start of the wall, from what to what it
/// weighs, and how much of that the layers in front of it do, kN.
#[derive(Clone, Copy, Debug)]
struct Piece {
    at: f64,
    kn: P2,
    before: f64,
}

/// The house with what is needed to weigh its parts.
struct House<'a> {
    p: &'a Project,
    norms: &'a dyn NormPackage,
    concrete: Concrete,
    /// The height of the lowest floor.
    low: f64,
    raft: bool,
}

impl<'a> House<'a> {
    fn new(p: &'a Project, norms: &'a dyn NormPackage) -> House<'a> {
        let footings = &p.structure.footings;
        House {
            p,
            norms,
            concrete: Concrete::new(p),
            low: p.levels.iter().map(|l| l.elevation_mm.0).min().unwrap_or(0) as f64,
            raft: footings.iter().any(|f| f.kind == FootingKind::Raft),
        }
    }

    fn level(&self, id: &sikkatu_model::LvlId) -> f64 {
        let l = self.p.levels.iter().find(|l| &l.id == id);
        l.map_or(0.0, |l| l.elevation_mm.0 as f64)
    }

    fn density(&self, id: &sikkatu_model::MatId) -> f64 {
        let m = self.p.lib.materials.iter().find(|m| &m.id == id);
        m.map_or(0.0, |m| m.density_kg_m3.0)
    }

    /// What a wall weighs, by short pieces of it. What of the frame is under it, over it and in it
    /// is looked for along three lines through its thickness: a thin wall may stand on the edge of
    /// a beam.
    fn wall(&self, w: &Wall) -> Vec<Piece> {
        let thick = type_of(self.p, w).map_or(0, |t| t.thickness_mm.0) as f64;
        let sides = [-0.4, 0.0, 0.4].map(|k| self.face(w, k * thick));
        let mut whole = sides.iter().filter(|s| !s.is_empty());
        let Some(first) = whole.next() else {
            return Vec::new();
        };
        let mut out = first.clone();
        for side in whole {
            for (all, own) in out.iter_mut().zip(side) {
                all.kn = [all.kn[0].min(own.kn[0]), all.kn[1].max(own.kn[1])];
                all.before = all.before.max(own.before);
            }
        }
        // The floor on the ground bears what the beam in the ground does not.
        if sides.iter().any(Vec::is_empty) {
            out.iter_mut().for_each(|q| q.kn[0] = 0.0);
        }
        out
    }

    /// The same along one line, so far to the left of the middle of its core.
    fn face(&self, w: &Wall, by: f64) -> Vec<Piece> {
        let Some(ty) = type_of(self.p, w) else {
            return Vec::new();
        };
        let [a, b] = points_of(w);
        let long = far(a, b);
        if long < 1.0 {
            return Vec::new();
        }
        let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let floor = self.level(&w.level);
        // A parapet stands on the slab of its terrace, and is part of the frame here.
        let guard = parapet_of(self.p, w).and_then(|s| Some(drop_mm(s, s.open_sky.as_ref()?)));
        let z0 = floor - guard.unwrap_or(0) as f64;
        // Its rooms are on the left; the middle of its core.
        let [inside, outside] = ty.faces();
        let aside = (inside - outside) / 2.0 + by;
        let top = w.top();
        let high = |t: f64| {
            let k = top.windows(2).position(|s| t <= s[1].0);
            let s = &top[k.unwrap_or(top.len() - 2)..];
            let part = (t - s[0].0) / (s[1].0 - s[0].0).max(1e-9);
            s[0].1 + (s[1].1 - s[0].1) * part
        };
        let holes: Vec<[f64; 4]> = self
            .p
            .arch
            .openings
            .iter()
            .filter(|o| o.host == w.id)
            .map(|o| {
                let from = o.offset_mm.0;
                [from, from + o.width_mm.0, o.sill_mm.0, o.head_mm.0].map(|v| v as f64)
            })
            .collect();
        // On the lowest floor it goes down to the beam in the ground under it, or stands on the
        // floor there, which bears it to the ground; on a raft it goes down through what is laid
        // on that.
        let sunk = floor == self.low && !self.raft;
        let deep = match (sunk, floor == self.low) {
            (true, _) => 1000.0,
            (_, true) => 400.0,
            _ => 0.0,
        };
        let n = (long / EVERY).ceil().max(1.0);
        let one = long / n;
        let weighs = |rho: f64, mm: f64| rho * mm / 1000.0 * G / 1000.0;
        let core = weighs(self.density(&ty.material), ty.thickness_mm.0 as f64);
        let layers = ty.outside.iter().filter_map(|l| {
            let rho = self.density(l.material.as_ref()?);
            Some(weighs(rho, l.thickness_mm.0 as f64))
        });
        let layers: f64 = layers.sum();
        let mut out = Vec::new();
        let mut borne = 0.0;
        for i in 0..n as u32 {
            let t = (f64::from(i) + 0.5) * one;
            let at = [
                a[0] + way[0] * t - way[1] * aside,
                a[1] + way[1] * t + way[0] * aside,
            ];
            let mut frame = self.concrete.upright(at);
            let end = floor + high(t);
            // Its foot is on the last of the concrete under it.
            let under = frame.iter().filter(|f| f[0] < z0 + 1.0 && f[1] > z0 - deep);
            let foot = under.map(|f| f[1]).fold(f64::NEG_INFINITY, f64::max);
            borne += if foot.is_finite() { one } else { 0.0 };
            let foot = if foot.is_finite() && foot < end {
                foot.min(z0)
            } else {
                z0
            };
            if guard.is_some() {
                frame.clear();
            }
            // Under a terrace on a roof the beam over the wall is lower than the next floor: the wall
            // ends there. Under a roof it goes on over the beam.
            let without = |f: &P2, up: f64| (up.min(end) - f[0].max(foot)).max(0.0);
            let taken: f64 = frame.iter().map(|f| without(f, f[1])).sum();
            let ends = |f: &P2| if end - f[1] < STEP { end } else { f[1] };
            let least: f64 = frame.iter().map(|f| without(f, ends(f))).sum();
            let here = holes.iter().filter(|h| h[0] < t && t < h[1]);
            let hole: f64 = here.map(|h| h[3].min(high(t)) - h[2]).sum::<f64>().max(0.0);
            let body = |taken: f64| {
                let free = end - foot - taken - hole;
                free.max(0.0) * core + hole * weights().opening.kpa()
            };
            let before = (end - foot - hole).max(0.0) * layers;
            let [least, most, before] = [body(least), body(taken), before].map(|v| v * one * 1e-6);
            out.push(Piece {
                at: t,
                kn: [least + before, most + before],
                before,
            });
        }
        if sunk && borne < long / 2.0 {
            return Vec::new();
        }
        out
    }

    /// The parts of a wall between the ends of its loads: what the loads have there, and from what to
    /// what it is counted to, kN by the metre. All of a wall may weigh what it has to while a part of
    /// it is lost and another is there twice. The layers in front of it go round the corners of the
    /// house, and what of them stands before the end of the next wall is on its last part.
    fn stretches(&self, w: &Wall, pieces: &[Piece]) -> Vec<(f64, P2)> {
        /// A shorter part says nothing: the lines through it are few, mm.
        const LEAST: f64 = 300.0;
        let [a, b] = points_of(w);
        let long = far(a, b).max(1.0);
        let way = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
        let along = |q: &sikkatu_model::Xy| {
            (q.0 .0 as f64 - a[0]) * way[0] + (q.1 .0 as f64 - a[1]) * way[1]
        };
        let mine = self.p.loads.cases.iter().flat_map(|c| &c.loads);
        let mine = mine.filter(|l| l.from() == Some(w.id.as_str()));
        let lines = mine.filter_map(|l| match l {
            Load::Line { a, b, kn_m, .. } => {
                let (u, v) = (along(a), along(b));
                Some(([u.min(v), u.max(v)], (kn_m[0].0 + kn_m[1].0) / 2.0))
            }
            _ => None,
        });
        let lines: Vec<(P2, f64)> = lines.collect();
        let mut cuts: Vec<f64> = lines.iter().flat_map(|l| l.0).collect();
        cuts.extend([0.0, long]);
        cuts.retain(|c| (0.0..=long).contains(c));
        cuts.sort_by(f64::total_cmp);
        let round = type_of(self.p, w).map_or(0, |t| {
            let before = t.outside.iter().map(|l| l.thickness_mm.0);
            t.thickness_mm.0 + before.sum::<i64>()
        });
        let round = round as f64;
        let mut out = Vec::new();
        for c in cuts.windows(2) {
            if c[1] - c[0] < LEAST {
                continue;
            }
            let here = lines.iter().filter(|l| l.0[0] <= c[0] && c[1] <= l.0[1]);
            let has: f64 = here.clone().map(|l| l.1).sum();
            // What goes round a corner lies evenly on the last of the lines.
            let end = here.filter(|l| l.0[0] < 1.0 || l.0[1] > long - 1.0);
            let end = end.map(|l| l.0[1] - l.0[0]).fold(f64::INFINITY, f64::min);
            // The lines whose pieces are all in this part.
            let half = long / pieces.len().max(1) as f64 / 2.0 - 1e-6;
            let own = pieces
                .iter()
                .filter(|q| c[0] <= q.at - half && q.at + half <= c[1]);
            // As many pieces as there are middles of them in this part.
            let sum = own.fold([0.0; 4], |s, q| {
                let next = [1.0, q.kn[0], q.kn[1], q.before];
                [0, 1, 2, 3].map(|k| s[k] + next[k])
            });
            let one = sum[0] * long / pieces.len().max(1) as f64;
            let [least, most, before] =
                [sum[1], sum[2], sum[3]].map(|kn| kn / one.max(1e-9) * 1000.0);
            out.push((has, [least, most + before * round / end]));
        }
        out
    }

    /// The part of a room that is floor over a part of the frame, m2: without the openings the
    /// stairs come up through.
    fn floor(&self, r: &Space) -> f64 {
        let c = points(&r.contour);
        let slabs = self.p.structure.slabs.iter().filter(|q| q.level == r.level);
        let slabs: Vec<&Slab> = slabs.collect();
        let raft = self.raft && self.level(&r.level) == self.low;
        if slabs.is_empty() && !raft {
            return 0.0;
        }
        let stairs = self.p.arch.stairs.iter().filter(|s| s.to == r.level);
        let open: f64 = stairs
            .map(|s| {
                let [a, b] = [&s.rect.min, &s.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
                within(&c, [a, b])
            })
            .sum();
        (area(&c) - open) * 1e-6
    }

    /// What a stair weighs and what those on it do, kN: all of it, and what of that its foot puts
    /// down where it begins and the far edge of its landing where that rests. A flight bears on both
    /// its ends; a straight stair with its landings is one bent plate.
    fn stair(&self, t: &sikkatu_model::Stair) -> [[f64; 3]; 2] {
        let rho = |mm3: f64| mm3 * 1e-9 * CONCRETE * G / 1000.0;
        let q = self
            .norms
            .floor_load(RoomKind::Stair)
            .map_or(0.0, |q| q.q_kpa);
        let rise = (self.level(&t.to) - self.level(&t.from)) / f64::from(t.risers.max(1));
        let step = rise * t.tread_mm.0 as f64 / 2.0 * t.width_mm.0 as f64;
        let clear = [&t.rect.min, &t.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
        let mut parts: Vec<[f64; 2]> = Vec::new();
        let top = self.level(&t.to) - 1.0;
        let mut blocks = stair(self.p, t);
        blocks.retain(|b| !matches!(b, Block::Plan { z, .. } if z[1] > top));
        blocks.sort_by_key(|b| matches!(b, Block::Plan { .. }));
        for (b, (flight, mm3)) in blocks.iter().zip(self.concrete.of_stair(self.p, t)) {
            // Where one walks: over a flight, less its last tread, and over a landing.
            let mm2 = match b {
                Block::Slope { wide, contour, .. } => (contour[1][0] - t.tread_mm.0 as f64) * wide,
                Block::Plan { z, .. } if z[1] - z[0] > 2.0 * STAIR_WAIST_MM as f64 => 0.0,
                // Nobody walks on what of a landing is in the wall that bears it.
                Block::Plan { contour, .. } => within(contour, clear),
            };
            let steps = if flight {
                (mm2 / (t.tread_mm.0 as f64 * t.width_mm.0 as f64)).round() * step
            } else {
                0.0
            };
            let finish = mm2 * 1e-6 * weights().stair.kpa();
            parts.push([rho(mm3 + steps) + finish, mm2 * 1e-6 * q]);
        }
        let of = |k: usize| {
            let all: f64 = parts.iter().map(|q| q[k]).sum();
            let flight = |i: usize| parts.get(i).map_or(0.0, |q| q[k]) / 2.0;
            match t.kind {
                StairKind::UShape => [all, flight(0), all - flight(0) - flight(1)],
                StairKind::Straight => [all, all / 2.0, 0.0],
            }
        };
        [of(0), of(1)]
    }

    fn roof(&self, r: &Roof) -> P2 {
        let all = r.planes.iter().filter(|q| q.points.len() > 2);
        all.map(|q| plane(&q.points))
            .fold([0.0; 2], |s, q| [s[0] + q[0], s[1] + q[1]])
    }
}

/// The parts of the walls with what their loads have and from what to what they are counted to, kN
/// by the metre.
pub fn stretched(p: &Project, norms: &dyn NormPackage) -> Vec<(String, (f64, P2))> {
    let h = House::new(p, norms);
    let walls = p.arch.walls.iter();
    let of = walls.flat_map(|w| {
        let all = h.stretches(w, &h.wall(w)).into_iter();
        all.map(|q| (w.id.to_string(), q)).collect::<Vec<_>>()
    });
    of.collect()
}

/// Every part of the house that is weighed here with what the loads of the model have of it.
pub fn counted(p: &Project, norms: &dyn NormPackage) -> Vec<Counted> {
    let s = &p.structure;
    let h = House::new(p, norms);
    let mut has: BTreeMap<(LoadWhat, &str), f64> = BTreeMap::new();
    let mut frame = 0.0;
    for c in &p.loads.cases {
        // Snow that lies another way and water stand in place of others.
        if c.instead_of.is_some() {
            continue;
        }
        for l in &c.loads {
            if l.what() == LoadWhat::Frame {
                frame += l.kn();
            }
            if let Some(from) = l.from() {
                *has.entry((l.what(), from)).or_default() += l.kn();
            } else if l.what() == LoadWhat::Ceiling {
                *has.entry((LoadWhat::Ceiling, l.on())).or_default() += l.kn();
            }
        }
    }
    let snowed = has.keys().filter(|k| k.0 == LoadWhat::Snow).map(|k| k.1);
    let snowed: BTreeSet<&str> = snowed.collect();
    let mut out = Vec::new();
    let mut hold = |what: LoadWhat, of: &str, needs: f64| {
        let has = has.get(&(what, of)).copied().unwrap_or(0.0);
        out.push(Counted {
            what,
            of: of.to_string(),
            has,
            needs,
        });
    };
    let mut guards = 0.0;
    for w in &p.arch.walls {
        let pieces = h.wall(w);
        let all = pieces
            .iter()
            .fold([0.0; 2], |s, q| [s[0] + q.kn[0], s[1] + q.kn[1]]);
        let had = has
            .get(&(LoadWhat::Wall, w.id.as_str()))
            .copied()
            .unwrap_or(0.0);
        let kn = had.clamp(all[0], all[1].max(all[0]));
        // The concrete of a parapet lies on the frame as a wall does.
        if parapet_of(p, w).is_some() {
            guards += pieces.iter().map(|q| q.kn[1] - q.before).sum::<f64>();
        }
        hold(LoadWhat::Wall, w.id.as_str(), kn);
    }
    for r in &p.arch.spaces {
        let m2 = h.floor(r);
        let laid = match &r.open_sky {
            Some(sky) => sikkatu_model::terrace::buildup(r, sky).kg_m2() * G / 1000.0,
            None => weights().floor(r.kind).kpa(),
        };
        let q = norms.floor_load(r.kind).map_or(0.0, |q| q.q_kpa);
        hold(LoadWhat::Floor, r.id.as_str(), m2 * laid);
        hold(LoadWhat::People, r.id.as_str(), m2 * q);
    }
    for q in &s.slabs {
        let wells = p.arch.stairs.iter().filter(|t| q.holes.contains(&t.id));
        let c = points(&q.contour);
        let open: f64 = wells
            .map(|t| {
                let [a, b] = [&t.rect.min, &t.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
                within(&c, [a, b])
            })
            .sum();
        let m2 = (area(&c) - open) * 1e-6;
        hold(
            LoadWhat::Ceiling,
            q.id.as_str(),
            m2 * weights().ceiling.kpa(),
        );
    }
    for r in &p.arch.roofs {
        let [slope, plan] = h.roof(r);
        hold(
            LoadWhat::Roof,
            r.id.as_str(),
            slope * weights().roof(r.kind).kpa(),
        );
        // Snow is taken where it weighs more than those who mend the roof.
        let snow = snowed.contains(r.id.as_str());
        let what = if snow {
            LoadWhat::Snow
        } else {
            LoadWhat::Repair
        };
        hold(what, r.id.as_str(), plan * h.norms.roof_load().q_kpa);
        // What lies all over it comes from the roof as its covering does.
        let over = over_roofs(p).filter_map(|x| {
            let usual = sikkatu_norms::things::things().over_roof(x.kind, r.kind, None)?;
            Some(x.kg_m2.map_or(usual, |m| m.0))
        });
        let kg: f64 = over.sum();
        hold(LoadWhat::Thing, r.id.as_str(), slope * kg * G / 1000.0);
    }
    let rho = |mm3: f64| mm3 * 1e-9 * CONCRETE * G / 1000.0;
    for t in &p.arch.stairs {
        let [weighs, people] = h.stair(t);
        // What the lowest flight puts on the ground is no load of the frame, nor is a landing that
        // nothing holds, which is told by itself (`landing-unheld`): of these answers the one the
        // loads are nearest to.
        let ground = !h.raft && h.level(&t.from) == h.low;
        let held = matches!(landing::edge(p, t), None | Some(Edge::In(_)));
        let held = held || landing::posts(p, t).is_some();
        for (what, [all, foot, far]) in [(LoadWhat::Stair, weighs), (LoadWhat::People, people)] {
            let had = has.get(&(what, t.id.as_str())).copied().unwrap_or(0.0);
            let mut may = vec![all];
            if !held {
                may.push(all - far);
            }
            if ground {
                may.extend(may.clone().iter().map(|v| v - foot));
            }
            let near = may.into_iter();
            let near = near.min_by(|a, b| (had - a).abs().total_cmp(&(had - b).abs()));
            hold(what, t.id.as_str(), near.unwrap_or(all));
        }
    }
    for (t, place) in things::places(p) {
        // What stands on the floor that lies on the ground is no load of the frame.
        let ground = |at: &Placed| !t.on_roof && !h.raft && h.level(at.level) == h.low;
        let Some(at) = place.ok() else {
            continue;
        };
        let kn = t.mass_kg.map_or(0.0, |m| m.0) * G / 1000.0;
        hold(
            LoadWhat::Thing,
            t.id.as_str(),
            if ground(&at) { 0.0 } else { kn },
        );
    }
    out.extend(crate::borne::frame(p));
    out.extend(crate::borne::soil(p, &h.concrete));
    out.push(Counted {
        what: LoadWhat::Frame,
        of: String::new(),
        has: frame,
        needs: rho(crate::quantities::framed(p)) - guards,
    });
    out
}

/// How far what the loads have may be from what is counted here: from what part of it to what
/// part, and so much more either way, kN.
fn apart(c: &Counted) -> ([f64; 2], f64) {
    match c.what {
        // The layers in front of a wall go round the corners of the house, and what stands before
        // one storey may come down on another.
        LoadWhat::Wall if c.of.is_empty() => ([0.94, 1.06], 0.5),
        LoadWhat::Wall => ([0.75, 1.2], 2.0),
        // A flight ends a little under what it leads to: that is not in the loads.
        LoadWhat::Stair => ([0.87, 1.05], 0.1),
        LoadWhat::Frame if c.of.is_empty() => ([0.99, 1.01], 0.3),
        LoadWhat::Frame => ([0.97, 1.03], 0.1),
        LoadWhat::Soil => ([0.95, 1.05], 0.1),
        LoadWhat::Snow => ([0.99, f64::INFINITY], 0.3),
        _ => ([0.997, 1.003], 0.05),
    }
}

/// How far the load of a part of a wall may be from what that weighs: what part of it, and so much
/// more, kN by the metre.
const PART: P2 = [0.06, 0.15];
/// How far from what a load comes from its middle may be, mm: a stair rests on the beam before it.
const ASIDE: f64 = 1000.0;
const STAIR: f64 = 2500.0;

/// Where the parts of the house are on the plan, by their ids.
fn places(p: &Project) -> BTreeMap<&str, [P2; 2]> {
    let mut out: BTreeMap<&str, [P2; 2]> = BTreeMap::new();
    for w in &p.arch.walls {
        out.insert(w.id.as_str(), size(&points_of(w)));
    }
    for r in &p.arch.spaces {
        out.insert(r.id.as_str(), size(&points(&r.contour)));
    }
    for s in &p.arch.stairs {
        out.insert(s.id.as_str(), size(&points(&[s.rect.min, s.rect.max])));
    }
    for r in &p.arch.roofs {
        let all = r.planes.iter().flat_map(|q| &q.points);
        let all: Vec<P2> = all.map(|q| [q.0 .0 as f64, q.1 .0 as f64]).collect();
        out.insert(r.id.as_str(), size(&all));
    }
    out
}

/// The loads that are not where what they come from is: of each the farthest, mm.
fn astray(p: &Project) -> Vec<(String, f64)> {
    let at = places(p);
    let mut sums: BTreeMap<(&str, LoadWhat), [f64; 3]> = BTreeMap::new();
    for l in p.loads.cases.iter().flat_map(|c| &c.loads) {
        if let Some((from, q)) = l.from().zip(l.middle()) {
            let s = sums.entry((from, l.what())).or_default();
            let kn = l.kn();
            *s = [s[0] + kn, s[1] + kn * q[0], s[2] + kn * q[1]];
        }
    }
    let mut out: BTreeMap<&str, f64> = BTreeMap::new();
    for ((from, _), [kn, x, y]) in sums {
        let Some(place) = at.get(from).filter(|_| kn > 0.0) else {
            continue;
        };
        let most = if from.starts_with("str") {
            STAIR
        } else {
            ASIDE
        };
        let q = [x / kn, y / kn];
        let far = [0, 1].map(|k| (place[k][0] - q[k]).max(q[k] - place[k][1]).max(0.0));
        let far = far[0].max(far[1]);
        if far > most {
            let had = out.entry(from).or_insert(0.0);
            *had = had.max(far);
        }
    }
    out.into_iter()
        .map(|(id, far)| (id.to_string(), far))
        .collect()
}

/// The factors and the shares of the cases that are not those of the package.
fn factors(p: &Project, norms: &dyn NormPackage) -> Vec<(String, [f64; 2])> {
    let mut out = Vec::new();
    for c in p.loads.cases.iter().filter(|c| c.instead_of.is_none()) {
        let snow = c.loads.iter().any(|l| l.what() == LoadWhat::Snow);
        let known = match snow {
            true => Some(norms.snow_case()),
            false => norms.load_cases().iter().find(|s| s.id == c.id),
        };
        let Some(s) = known else { continue };
        let own = [(c.gamma_f.0, s.gamma_f), (c.long_share.0, s.long_share)];
        let off = own.into_iter().find(|(a, b)| (a - b).abs() > 1e-6);
        out.extend(off.map(|(a, b)| (c.id.to_string(), [a, b])));
    }
    out
}

/// The findings about the loads: of each kind of them one, with all it is about.
fn issues(p: &Project, norms: &dyn NormPackage) -> Vec<Issue> {
    /// So many of them are said in words.
    const SAID: usize = 3;
    let t = texts();
    let round = |v: f64| (v * 10.0).round() / 10.0;
    let mut out = Vec::new();
    let mut say = |rule: &str, all: Vec<(String, String, P2)>| {
        if all.is_empty() {
            return;
        }
        let words: Vec<&str> = all.iter().take(SAID).map(|q| q.1.as_str()).collect();
        let ids = all.iter().map(|q| q.0.clone()).filter(|id| !id.is_empty());
        let rows = all.iter().map(
            |(id, _, [has, needs])| json!({"id": id, "has": round(*has), "needs": round(*needs)}),
        );
        let rows: Vec<Value> = rows.collect();
        out.push(
            Issue::new(
                Code::LoadsDiffer,
                ids.collect(),
                &[("detail", words.join("; "))],
            )
            .with_data("rule", json!(rule))
            .with_data("rows", json!(rows)),
        );
    };
    let mut all = counted(p, norms);
    let walls = all.iter().filter(|c| c.what == LoadWhat::Wall);
    let walls = walls.fold([0.0; 2], |s, c| [s[0] + c.has, s[1] + c.needs]);
    all.push(Counted {
        what: LoadWhat::Wall,
        of: String::new(),
        has: walls[0],
        needs: walls[1],
    });
    for c in &p.loads.cases {
        let needs = c.loads.iter().map(|l| l.kn()).sum();
        let what = LoadWhat::Floor;
        let (of, has) = (c.id.to_string(), c.total_kn.0);
        all.push(Counted {
            what,
            of,
            has,
            needs,
        });
    }
    let off = all.iter().filter(|c| {
        let ([least, most], more) = apart(c);
        c.has < least * c.needs - more || most * c.needs + more < c.has
    });
    let mut off: Vec<&Counted> = off.collect();
    off.sort_by(|a, b| (b.has - b.needs).abs().total_cmp(&(a.has - a.needs).abs()));
    let name = |c: &Counted| match (c.of.as_str(), c.what) {
        ("", LoadWhat::Wall) => t.walls.clone(),
        ("", _) => t.frame.clone(),
        (id, _) => id.to_string(),
    };
    let rows = off.into_iter().map(|c| {
        let words = t.weight.replace("{id}", &name(c));
        let words = words.replace("{has}", &num(round(c.has)));
        let words = words.replace("{needs}", &num(round(c.needs)));
        (c.of.clone(), words, [c.has, c.needs])
    });
    say("weight", rows.collect());
    // Of each wall the part that differs the most.
    let mut parts: BTreeMap<String, P2> = BTreeMap::new();
    for (id, (has, [least, most])) in stretched(p, norms) {
        let needs = has.clamp(least, most);
        let less = (has - needs).abs();
        if less > PART[0] * needs + PART[1] {
            let had = parts.entry(id).or_insert([has, needs]);
            if less > (had[0] - had[1]).abs() {
                *had = [has, needs];
            }
        }
    }
    let rows = parts.into_iter().map(|(id, [has, needs])| {
        let words = t.part.replace("{id}", &id);
        let words = words.replace("{has}", &num(round(has)));
        (
            id,
            words.replace("{needs}", &num(round(needs))),
            [has, needs],
        )
    });
    say("part", rows.collect());
    let astray = astray(p).into_iter().chain(crate::borne::off(p));
    let rows = astray.map(|(id, far)| {
        let words = t.aside.replace("{id}", &id);
        let words = words.replace("{has}", &num(far.round()));
        (id, words, [far, 0.0])
    });
    say("aside", rows.collect());
    let rows = factors(p, norms).into_iter().map(|(id, [has, needs])| {
        let words = t.factor.replace("{id}", &id).replace("{has}", &num(has));
        (id, words.replace("{needs}", &num(needs)), [has, needs])
    });
    say("factor", rows.collect());
    out
}

pub const WEIGHTS: &str = "weights";

/// The check `weights`.
pub struct WeightsCheck;

impl Check for WeightsCheck {
    fn id(&self) -> &'static str {
        WEIGHTS
    }

    fn scope(&self) -> Scope {
        Scope::Struct
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::LoadsDiffer]
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        let p = ctx.model;
        match p.structure.columns.is_empty() && p.structure.beams.is_empty() {
            true => Some(NO_FRAME),
            false => p.loads.built_from.is_none().then_some(NO_LOADS),
        }
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        // The loads of a house that has changed since are those of another one: `stale-loads`.
        let fresh = StaleLoadsCheck.run(ctx).issues.is_empty();
        let norms = ctx.norms.filter(|_| fresh);
        CheckReport {
            check: WEIGHTS,
            scope: Scope::Struct,
            model_hash: ctx.model.model_hash().ok(),
            issues: norms.map_or_else(Vec::new, |n| issues(ctx.model, n)),
            stats: BTreeMap::new(),
        }
    }
}

/// The parts of the frame with loads that are not on them, with how far off these are, mm.
pub fn placed(p: &Project) -> Vec<(String, f64)> {
    crate::borne::off(p)
}
