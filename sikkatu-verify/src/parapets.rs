// SPDX-License-Identifier: AGPL-3.0-or-later
//! The parapets of the terraces on roofs (PR 5.6), a part of the check `bars` ([`crate::bars`]).
//! It shares no code with what chose and laid their bars and looks at them where they lie:
//!
//! * upright bars go from well inside the beam under a parapet nearly to its top, no farther apart
//!   than a thin slab lets them be, with one more at each side of an opening for the water;
//! * they take the wind of the windiest region and those who lean on the top, whichever way the
//!   wind blows, with as much of each bar as the concrete of the beam holds;
//! * the bars along it lie from its foot to its top and from end to end, and go round each corner
//!   beside those of the next parapet;
//! * no bar goes through an opening for the water.

use sikkatu_model::terrace::{self, drop_mm, parapet_of, Through};
use sikkatu_model::{GrdId, Issue, Wall};

use crate::bars::{dot, sub, Solid, P3};
use crate::concrete::points_of;
use crate::design::{area, broken, over, texts, Judge, APART};

/// The wind of the windiest region, kPa, with its gusts at 10 m over an open coast, on a wall that
/// stands alone, at its end; the factors of the wind and of those who lean on it, kN/m, and what
/// of these goes with it.
const WIND_KPA: f64 = 0.85;
const GUSTS: f64 = 1.76;
const ALONE: f64 = 2.1;
const WIND_MORE: f64 = 1.4;
const LEAN_KN_M: f64 = 0.5;
const LEAN_MORE: f64 = 1.2;
const LEAN_WITH: f64 = 0.9;

/// Bars that work are no farther apart in a slab no thicker than the first, mm, and in a thicker
/// one so many thicknesses of it and no more than the last (10.3.8); others no farther than this.
const THIN_SLAB: f64 = 150.0;
const APART_THIN: f64 = 200.0;
const APART_PARTS: f64 = 1.5;
const APART_MOST: f64 = 400.0;
const ALONG_MOST: f64 = 250.0;
/// A bar may stand so far aside of its place to pass another one, mm.
const ASIDE: f64 = 45.0;
/// The last bars are no farther than this from the ends of the concrete, from its foot and from
/// its top.
const END: f64 = 110.0;
/// From the face of an opening to the middle of the bar beside it, at the most.
const BESIDE: f64 = 95.0;

/// A parapet as the model has it.
struct Shape<'a> {
    w: &'a Wall,
    /// Along it, 0 or 1, and between which places of that its concrete is.
    k: usize,
    ends: [f64; 2],
    /// Whether another parapet meets it there.
    corners: [bool; 2],
    /// Its inner and its outer face over the beam, across it.
    faces: [f64; 2],
    z: [f64; 2],
    holes: Vec<Through>,
    floor: f64,
}

fn shape<'a>(j: &Judge<'a>, w: &'a Wall) -> Option<Shape<'a>> {
    let p = j.model;
    let s = parapet_of(p, w)?;
    let floor = p.levels.iter().find(|l| l.id == w.level)?.elevation_mm.0;
    let foot = floor - drop_mm(s, s.open_sky.as_ref()?);
    let [a, b] = points_of(w);
    let k = usize::from(a[1] != b[1]);
    let way = (b[k] - a[k]).signum();
    let out = if k == 0 { -way } else { way };
    let faces = |w: &Wall| {
        let ty = p.lib.wall_types.iter().find(|t| t.id == w.wall_type);
        ty.map_or([0.0; 2], |t| t.faces())
    };
    // No farther out than the side of the beam under it.
    let grid = |id: &GrdId| {
        p.grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    let beams = p.structure.beams.iter().filter(|q| {
        let at = |n: &sikkatu_model::Node| [grid(&n.x), grid(&n.y)];
        let (c, d) = (at(&q.a), at(&q.b));
        q.top_z_mm.map(|v| v.0) == Some(foot)
            && c[1 - k] == Some(a[1 - k])
            && d[1 - k] == Some(a[1 - k])
    });
    let half = beams.filter_map(|q| Some(j.size(&q.section)?[0] / 2.0));
    let half = half.reduce(f64::min)?;
    let [inside, outside] = faces(w);
    let across = [a[1 - k] - out * inside, a[1 - k] + out * outside.min(half)];
    let others: Vec<&Wall> = {
        let all = p.arch.walls.iter();
        let same = all.filter(|o| o.id != w.id && o.level == w.level);
        same.filter(|o| parapet_of(p, o).is_some()).collect()
    };
    let (low, high) = if a[k] <= b[k] { (a, b) } else { (b, a) };
    let mut ends = [low[k], high[k]];
    let mut corners = [false; 2];
    for (e, q) in [low, high].iter().enumerate() {
        let far = if e == 0 { -1.0 } else { 1.0 };
        corners[e] = others.iter().any(|o| points_of(o).contains(q));
        // At the house there is a column or a wall, half of it on this side.
        ends[e] -= if corners[e] {
            0.0
        } else {
            far * at_house(j, *q, k, foot)
        };
    }
    Some(Shape {
        w,
        k,
        ends,
        corners,
        faces: across,
        z: [foot as f64, (floor + w.height_mm.0) as f64],
        holes: terrace::through(p, w),
        floor: floor as f64,
    })
}

/// Half of the column at the house beside a parapet, or of the wall there.
fn at_house(j: &Judge, q: [f64; 2], k: usize, foot: i64) -> f64 {
    let p = j.model;
    let grid = |id: &GrdId| {
        p.grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    let columns =
        p.structure.columns.iter().filter(|c| {
            c.top_z_mm.0 > foot + 100 && [grid(&c.node.x), grid(&c.node.y)] == q.map(Some)
        });
    let half = columns.filter_map(|c| Some(j.size(&c.section)?[k] / 2.0));
    half.fold(100.0, f64::max)
}

/// An upright bar where it goes through the foot of a parapet: its place along that and across it,
/// how long it is under the foot, the height of its top, and how thick it is.
struct Upright {
    at: f64,
    across: f64,
    down: f64,
    top: f64,
    d: i64,
}

fn length(line: &[P3]) -> f64 {
    let of = |w: &[P3]| {
        let v = sub(w[1], w[0]);
        dot(v, v).sqrt()
    };
    line.windows(2).map(of).sum()
}

fn uprights(s: &Shape, mine: &[&Solid]) -> Vec<Upright> {
    let foot = s.z[0];
    let mut out: Vec<Upright> = Vec::new();
    for b in mine {
        for (i, w) in b.line.windows(2).enumerate() {
            let (low, high) = (w[0][2].min(w[1][2]), w[0][2].max(w[1][2]));
            if !(low < foot - 1.0 && foot + 1.0 < high) {
                continue;
            }
            // The part of the bar that is under the foot, along it.
            let down = if w[0][2] < w[1][2] {
                length(&b.line[..=i]) + foot - low
            } else {
                length(&b.line[i + 1..]) + foot - low
            };
            let top = b
                .line
                .iter()
                .map(|q| q[2])
                .fold(f64::NEG_INFINITY, f64::max);
            out.push(Upright {
                at: w[0][s.k],
                across: w[0][1 - s.k],
                down,
                top,
                d: b.position.d_mm,
            });
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// How the upright bars stand, and whether they are enough.
fn upright(j: &Judge, s: &Shape, bars: &[Upright]) -> Vec<Issue> {
    let (t, id) = (texts(), s.w.id.as_str());
    let long = s.ends[1] - s.ends[0];
    let thick = (s.faces[1] - s.faces[0]).abs();
    let most = match thick <= THIN_SLAB {
        true => APART_THIN,
        false => (APART_PARTS * thick).min(APART_MOST),
    };
    let whole: Vec<&Upright> = bars.iter().filter(|b| b.top >= s.z[1] - END).collect();
    let needs = (long / most).floor();
    if whole.is_empty() {
        return vec![broken(id, "missing", &t.missing, 0.0, needs)];
    }
    let mut out = Vec::new();
    // From end to end: in a corner the last bar may be one of the next parapet.
    let mut at: Vec<f64> = whole.iter().map(|b| b.at).collect();
    for (e, end) in s.ends.iter().enumerate() {
        let near = at
            .iter()
            .map(|v| (v - end).abs())
            .fold(f64::INFINITY, f64::min);
        let most = if s.corners[e] { most + ASIDE } else { END };
        if near > most {
            out.push(broken(id, "far", &t.far, near, most));
        }
    }
    at.sort_by(f64::total_cmp);
    let mut far = 0.0f64;
    for w in at.windows(2) {
        let hole = s
            .holes
            .iter()
            .find(|h| w[0] < h.at as f64 && (h.at as f64) < w[1]);
        let more = hole.map_or(0.0, |h| h.wide_mm as f64 + 2.0 * BESIDE - most);
        far = far.max(w[1] - w[0] - more.max(0.0));
    }
    if far > most + ASIDE {
        out.push(broken(id, "far", &t.far, far, most));
    }
    // By the metre, with as much of each bar as the concrete under the foot holds.
    let ty = j
        .model
        .lib
        .wall_types
        .iter()
        .find(|q| q.id == s.w.wall_type);
    let concrete = ty.and_then(|q| j.concrete(&q.material));
    let made = concrete.and_then(|c| Some((c, j.made(c, false, false)?)));
    let Some((concrete, m)) = made else {
        return out;
    };
    let rbt = j.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
    let high = s.z[1] - s.z[0];
    let said = j.model.design_settings.rafters.as_ref();
    let wind = said
        .and_then(|r| r.wind_kpa)
        .map_or(WIND_KPA, |v| v.0.max(WIND_KPA));
    let wind = wind * GUSTS * ALONE / 1000.0 * high * high / 2.0;
    let lean = LEAN_KN_M * LEAN_WITH * high;
    let asks = (wind * WIND_MORE + lean * LEAN_MORE) * 1000.0;
    let r = j.details();
    let (mut steel, mut holds) = (0.0, 0.0);
    let mut h0 = f64::INFINITY;
    for b in &whole {
        let one = r.whole_length(b.d as f64, true, m.rs, rbt);
        steel += area(b.d) * 1000.0 / long;
        holds += area(b.d) * 1000.0 / long * (b.down / one).min(1.0);
        // Pressed at one face or at the other.
        let near = s.faces.map(|f| (b.across - f).abs());
        h0 = h0.min(near[0]).min(near[1]);
    }
    let takes = |steel: f64| {
        let pull = m.rs * steel;
        pull * (h0 - pull / (m.rb * 1000.0) / 2.0)
    };
    let used = asks / takes(steel).max(1e-6);
    if used > 1.0 + APART {
        out.push(over(id, "strength", &t.strength, used));
    } else {
        let has = takes(holds) / asks;
        if has < 1.0 - APART {
            let pct = |v: f64| (v * 100.0).round();
            out.push(broken(id, "short", &t.short, pct(has), 100.0));
        }
    }
    let d = whole.iter().map(|b| b.d).max().unwrap_or(0) as f64;
    let bars = [steel, thick - h0, d];
    let crack = j.cracks(concrete, [1000.0, thick], bars, (wind + lean) * 1000.0);
    if crack > 1.0 + 2.0 * APART {
        out.push(over(id, "crack", &t.crack, crack));
    }
    out
}

/// The heights of the bars that go along a parapet past the place `at` of it.
fn heights(s: &Shape, all: &[&Solid], at: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for b in all {
        for w in b.line.windows(2) {
            let (low, high) = (w[0][s.k].min(w[1][s.k]), w[0][s.k].max(w[1][s.k]));
            let level = (w[0][2] - w[1][2]).abs() < 1.0 && w[0][2] > s.z[0];
            let [a, b] = s.faces;
            let within = a.min(b) - 1.0 < w[0][1 - s.k] && w[0][1 - s.k] < a.max(b) + 1.0;
            if level && within && low <= at && at <= high {
                out.push(w[0][2]);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 30.0);
    out
}

/// The bars along a parapet: from its foot to its top at both its ends and in its middle.
fn along(s: &Shape, all: &[&Solid]) -> Vec<Issue> {
    let (t, id) = (texts(), s.w.id.as_str());
    let mut far = (0.0f64, ALONG_MOST);
    let near = [s.ends[0] + 100.0, s.ends[1] - 100.0];
    // Beside an opening rather than in it.
    let beside = |at: f64| {
        let in_it = |h: &&Through| (at - h.at as f64).abs() < h.wide_mm as f64 / 2.0 + BESIDE;
        let hole = s.holes.iter().find(in_it);
        hole.map_or(at, |h| h.at as f64 + h.wide_mm as f64 / 2.0 + BESIDE + 1.0)
    };
    for at in [near[0], (near[0] + near[1]) / 2.0, near[1]].map(beside) {
        let mut z = heights(s, all, at);
        if z.is_empty() {
            let needs = ((s.z[1] - s.z[0]) / ALONG_MOST).floor();
            return vec![broken(id, "missing", &t.missing, 0.0, needs)];
        }
        let ends = [z[0] - s.z[0], s.z[1] - z[z.len() - 1]];
        far.0 = far.0.max(ends[0].max(ends[1]) + ALONG_MOST - END);
        // The parapets round a terrace have their bars at the same heights: over the openings of
        // all of them.
        z.dedup();
        for w in z.windows(2) {
            far.0 = far.0.max(w[1] - w[0]);
        }
    }
    match far.0 > far.1 + ASIDE {
        true => vec![broken(id, "far", &t.far, far.0, far.1)],
        false => Vec::new(),
    }
}

/// The corners of the parapets: at each height bars go on round them, beside those of the other
/// one for as long as a lap is.
fn corners(j: &Judge, s: &Shape, others: &[Shape], all: &[&Solid]) -> Vec<Issue> {
    let (t, id) = (texts(), s.w.id.as_str());
    let mut out = Vec::new();
    for e in [0, 1] {
        let q = if points_of(s.w)[0][s.k] == s.ends[e] {
            0
        } else {
            1
        };
        let q = points_of(s.w)[q];
        let meets = |o: &&Shape| o.w.id != s.w.id && points_of(o.w).contains(&q);
        let Some(o) = others
            .iter()
            .find(meets)
            .filter(|_| s.corners[e] && s.k == 0)
        else {
            continue;
        };
        let inner = |s: &Shape| s.faces[0];
        // How far a bar goes on into each of the two past the inner face of the other.
        let (mut n, mut least, mut needs) = (0, f64::INFINITY, 0.0);
        for b in all {
            let line = &b.line;
            let into = |s: &Shape, other: &Shape| {
                let far = (s.ends[0] + s.ends[1]) / 2.0;
                let way = (far - inner(other)).signum();
                let of = line.iter().filter(|v| {
                    let [a, b] = s.faces;
                    a.min(b) < v[1 - s.k] && v[1 - s.k] < a.max(b)
                });
                of.map(|v| (v[s.k] - inner(other)) * way)
                    .fold(f64::NEG_INFINITY, f64::max)
            };
            let (one, two) = (into(s, o), into(o, s));
            if one > 0.0 && two > 0.0 {
                n += 1;
                least = least.min(one.min(two));
                let d = b.position.d_mm as f64;
                let l = &j.details().lap;
                needs = f64::max(needs, l.mm.max(l.bars * d));
            }
        }
        let heights = heights(s, all, (s.ends[0] + s.ends[1]) / 2.0).len();
        if n < heights.max(1) {
            out.push(broken(id, "missing", &t.missing, n as f64, heights as f64));
        } else if least < needs {
            out.push(broken(id, "lap", &t.lap, least, needs));
        }
    }
    out
}

/// A bar that goes through an opening for the water.
fn holes(s: &Shape, mine: &[&Solid]) -> Vec<Issue> {
    for h in &s.holes {
        let half = h.wide_mm as f64 / 2.0;
        let at = [h.at as f64 - half, h.at as f64 + half];
        let z = h.z.map(|v| s.floor + v as f64);
        for b in mine {
            let through = b.line.windows(2).any(|w| {
                // Bars go along the parapet or up it, so the box round one is no larger than it.
                let within = |v: usize, [low, high]: [f64; 2]| {
                    let (c, d) = (w[0][v].min(w[1][v]), w[0][v].max(w[1][v]));
                    c - b.half < high && low < d + b.half
                };
                within(s.k, at) && within(2, z)
            });
            if through {
                let id = b.id();
                return vec![broken(&id, "outside", &texts().cover, 0.0, 30.0)];
            }
        }
    }
    Vec::new()
}

/// The parapets of a house.
pub(crate) fn parapets(j: &Judge, all: &[Solid]) -> Vec<Issue> {
    let walls = &j.model.arch.walls;
    let shapes: Vec<Shape> = walls.iter().filter_map(|w| shape(j, w)).collect();
    let mut out = Vec::new();
    for s in &shapes {
        let of = |id: &str| -> Vec<&Solid> { all.iter().filter(|b| b.set.part() == id).collect() };
        let mine = of(s.w.id.as_str());
        out.extend(upright(j, s, &uprights(s, &mine)));
        let every: Vec<&Solid> = {
            let ids: Vec<&str> = shapes.iter().map(|o| o.w.id.as_str()).collect();
            all.iter().filter(|b| ids.contains(&b.set.part())).collect()
        };
        out.extend(along(s, &every));
        out.extend(corners(j, s, &shapes, &every));
        out.extend(holes(s, &mine));
    }
    out
}
