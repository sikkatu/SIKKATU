// SPDX-License-Identifier: AGPL-3.0-or-later
//! The posts under the landings of stairs (PR 5.4), a part of the check `bars` ([`crate::bars`]).
//! It shares no code with the choice of their bars and looks at them where they lie:
//!
//! * a post has a bar in each of its corners that begins well inside of what is under it and goes
//!   on into the landing, and stirrups that keep these from bending out;
//! * what the loads of the model press it with, out of its middle by as much as it stands beside
//!   the axis of a grade beam, is no more than its section takes;
//! * the bars along the edge of the landing take what bends it between the posts, and its concrete
//!   the shear force there;
//! * the bars round a post in the ledge of a beam keep the ledge from turning down;
//! * a slab is not punched by the post on it.

use sikkatu_model::catalog::STAIR_WAIST_MM;
use sikkatu_model::landing::{self, Foot, Post, POST_MM};
use sikkatu_model::rebar::Role;
use sikkatu_model::{Footing, GrdId, Issue, Load, LoadWhat, Node, Stair, StairStart};

use crate::bars::Solid;
use crate::design::{area, broken, over, texts, Judge, APART};

/// A stirrup may stand so far aside of its place to pass a bar, mm.
const ASIDE: f64 = 45.0;
/// The bars of a post are no thinner than this, and go into the landing and into what is under
/// them no less than so far: into a thin slab to its middle.
const THIN_MM: f64 = 12.0;
const INTO_MM: f64 = 100.0;
const DEEP_MM: f64 = 250.0;
/// A post may be so much out of its place, mm.
const OFF_MM: f64 = 20.0;
/// From the underside of a slab to its bars, about, mm.
const COVER_MM: f64 = 35.0;
/// The arm of the forces in a bracket, by its depth.
const ARM: f64 = 0.9;

/// What the loads of the model press a post with, N: with their factors all of them and what
/// lasts, and without factors what lasts.
fn pressed(j: &Judge, s: &Stair, at: [i64; 2], all: bool) -> [f64; 3] {
    let p = j.model;
    let height = |t: &Stair| {
        let l = p.levels.iter().find(|l| l.id == t.from);
        l.map_or(0, |l| l.elevation_mm.0)
    };
    let mine = |id: &str| {
        let t = p.arch.stairs.iter().find(|t| t.id.as_str() == id);
        t.is_some_and(|t| t.id == s.id || all && height(t) > height(s))
    };
    let mut out = [0.0; 3];
    for c in &p.loads.cases {
        for l in &c.loads {
            let Load::Point {
                what: LoadWhat::Stair | LoadWhat::People,
                from: Some(from),
                at: q,
                kn,
                ..
            } = l
            else {
                continue;
            };
            if [q.0 .0, q.1 .0] == at && mine(from) {
                let n = kn.0 * 1000.0;
                let (more, lasts) = (c.gamma_f.0, c.long_share.0);
                out[0] += n * more;
                out[1] += n * more * lasts;
                out[2] += n * lasts;
            }
        }
    }
    out
}

/// A grade beam under a post: which way it goes, where its axis is, half of its width and its
/// depth.
fn beam(j: &Judge, id: &str) -> Option<(usize, f64, f64, f64)> {
    let p = j.model;
    let f: &Footing = p.structure.footings.iter().find(|f| f.id.as_str() == id)?;
    let grid = |id: &GrdId| {
        let g = p.grid.iter().find(|g| &g.id == id)?;
        Some(g.pos_mm.0 as f64)
    };
    let place = |n: &Node| Some([grid(&n.x)?, grid(&n.y)?]);
    let (a, b) = (place(f.a.as_ref()?)?, place(f.b.as_ref()?)?);
    let k = usize::from(a[1] != b[1]);
    let [wide, deep] = j.size(f.section.as_ref()?)?;
    Some((k, a[1 - k], wide / 2.0, deep))
}

/// How thick what is under a post is.
fn thick(j: &Judge, on: &Foot) -> f64 {
    let s = &j.model.structure;
    match on {
        Foot::Landing(_) => STAIR_WAIST_MM as f64,
        Foot::Grade(id, _) => beam(j, id.as_str()).map_or(0.0, |b| b.3),
        Foot::Plate(id) => {
            let slab = s.slabs.iter().find(|q| q.id.as_str() == id);
            let plate = s.footings.iter().find(|f| f.id.as_str() == id);
            let of = slab.map(|q| q.thickness_mm);
            of.or_else(|| plate?.thickness_mm)
                .map_or(0.0, |t| t.0 as f64)
        }
    }
}

/// The upright bars of a post: where each is from its middle, from where to where it goes, and how
/// thick it is.
fn upright(q: &Post, mine: &[&Solid]) -> Vec<([f64; 2], [f64; 2], i64)> {
    let middle = q.middle().map(|v| v as f64);
    let bars = mine.iter().filter(|s| s.set.role == Role::Post);
    let legs = bars.flat_map(|s| {
        // With the turn along its foot.
        let low = s.line.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let d = s.position.d_mm;
        s.line.windows(2).map(move |w| (w[0], w[1], low, d))
    });
    let legs = legs.filter_map(|(a, b, low, d)| {
        let aside = [0, 1].map(|k| (a[k] - b[k]).abs());
        let at = [0, 1].map(|k| a[k] - middle[k]);
        let inside = at.iter().all(|v| v.abs() < POST_MM as f64 / 2.0);
        let up = aside.iter().all(|v| *v < 1.0) && (a[2] - b[2]).abs() > q.high();
        (up && inside).then_some((at, [low, a[2].max(b[2])], d))
    });
    legs.collect()
}

/// A post with its bars.
fn post(j: &Judge, s: &Stair, q: &Post, mine: &[&Solid], concrete: &str) -> Vec<Issue> {
    let (t, id) = (texts(), s.id.as_str());
    let mut out = Vec::new();
    let into = (thick(j, &q.on) / 2.0).min(DEEP_MM);
    let bars = upright(q, mine);
    let goes = |z: [f64; 2]| z[0] <= q.z[0] - into && q.z[1] + INTO_MM <= z[1];
    let bars: Vec<_> = bars.into_iter().filter(|b| goes(b.1)).collect();
    let in_corner = |x: f64, y: f64| {
        let quarter = POST_MM as f64 / 8.0;
        bars.iter()
            .any(|b| b.0[0] * x > quarter && b.0[1] * y > quarter)
    };
    let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
    let held = corners.iter().filter(|(x, y)| in_corner(*x, *y)).count();
    if held < 4 {
        out.push(broken(id, "missing", &t.missing, held as f64, 4.0));
        return out;
    }
    let d = bars.iter().map(|b| b.2).min().unwrap_or(0) as f64;
    if d < THIN_MM {
        out.push(broken(id, "thin", &t.thin, d, THIN_MM));
    }
    // The stirrups from its foot to the landing.
    let rule = &j.details().held;
    let most = (rule.bars * d).min(rule.mm);
    let within = |v: &Solid| {
        let r = &q.rect;
        let [x, y, _] = v.line[2];
        (r.x0 as f64..=r.x1 as f64).contains(&x) && (r.y0 as f64..=r.y1 as f64).contains(&y)
    };
    let ties = mine.iter().filter(|v| v.set.role == Role::PostTie);
    let mut at: Vec<f64> = ties
        .filter(|v| within(v))
        .map(|v| v.line[v.line.len() / 2][2])
        .collect();
    at.extend(q.z);
    at.sort_by(f64::total_cmp);
    let gap = at.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    if gap > most + ASIDE {
        out.push(broken(id, "step", &t.step, gap, most));
    }
    // Out of its middle, in the middle of its height the more for its own bend.
    let aside = match &q.on {
        Foot::Grade(on, _) => beam(j, on.as_str())
            .map_or(0.0, |(k, axis, ..)| (q.middle()[1 - k] as f64 - axis).abs()),
        _ => 0.0,
    };
    let side = POST_MM as f64;
    let off = OFF_MM.max(side / 30.0).max(q.high() / 600.0) + aside;
    let steel = 2.0 * area(d as i64);
    let near = bars
        .iter()
        .map(|b| b.0[0].abs().min(b.0[1].abs()))
        .fold(side, f64::min);
    let (h0, a) = (side / 2.0 + near, side / 2.0 - near);
    let [all, long, _] = pressed(j, s, q.middle(), true);
    let mut used = 0.0f64;
    for (n, lasts) in [(all, false), (long, true)] {
        let Some(m) = j.made(concrete, lasts, true) else {
            continue;
        };
        let eb = j.norms.concrete(concrete).map_or(1.0, |c| c.eb_mpa);
        let square = side * side;
        let bends = 0.15 * eb * square * square / 12.0 * 9.87 / (q.high() * q.high());
        let out_of = off / (1.0 - n / bends).max(1e-6);
        // 8.1.14 of the code, as many bars at both faces.
        let x = n / (m.rb * side);
        used = used.max(if x < 2.0 * a {
            n * (out_of - (h0 - a) / 2.0) / (m.rs * steel * (h0 - a))
        } else {
            let takes = m.rb * side * x * (h0 - x / 2.0) + m.rsc * steel * (h0 - a);
            n * (out_of + (h0 - a) / 2.0) / takes
        });
        used = used.max(n / (0.8 * m.rb * side * side));
    }
    if used > 1.0 + APART {
        out.push(over(id, "strength", &t.strength, used));
    }
    // What is under it: a slab as at its edge, two sides of the post alone.
    if let Foot::Plate(on) = &q.on {
        let deep = thick(j, &q.on) - COVER_MM;
        let rbt = j.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
        let used = all / (rbt * 2.0 * (side + deep) * deep);
        if used > 1.0 + APART {
            let text = t.punch.replace("{other}", id);
            out.push(over(on, "punch", &text, used));
        }
    }
    out
}

/// The edge of a landing between its posts.
fn edge(j: &Judge, s: &Stair, two: &[Post; 2], mine: &[&Solid], concrete: &str) -> Vec<Issue> {
    let (t, id) = (texts(), s.id.as_str());
    // Along the edge, across it, and which way is inwards.
    let along_x = matches!(s.start_or_default(), StairStart::YMin | StairStart::YMax);
    let (k, across) = if along_x { (0, 1) } else { (1, 0) };
    let [min, max] = [&s.rect.min, &s.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
    let far = match s.start_or_default() {
        StairStart::XMin | StairStart::YMin => max[across],
        StairStart::XMax | StairStart::YMax => min[across],
    };
    let at = [0, 1].map(|i| two[i].middle()[k] as f64);
    let span = (at[1] - at[0]).abs();
    let h = STAIR_WAIST_MM as f64;
    let strip = POST_MM as f64 + h;
    let under = two[0].z[1];
    // The bars along it in the lower half, from post to post.
    let (mut steel, mut deep, mut d) = (0.0, 0.0f64, 0);
    for v in mine {
        let along = matches!(v.set.role, Role::Edge | Role::FlightAcross);
        let (a, b) = (v.line[0], v.line[v.line.len() - 1]);
        let level = (a[2] - b[2]).abs() < 1.0 && a[2] < under + h / 2.0 && a[2] > under;
        let here = (a[across] - b[across]).abs() < 1.0 && (a[across] - far).abs() <= strip;
        let goes = a[k].min(b[k]) <= at[0].min(at[1]) && at[0].max(at[1]) <= a[k].max(b[k]);
        if along && level && here && goes {
            steel += area(v.position.d_mm);
            deep = deep.max(a[2] - under);
            d = d.max(v.position.d_mm);
        }
    }
    if steel == 0.0 {
        return vec![broken(id, "missing", &t.missing, 0.0, 2.0)];
    }
    // Only what comes to it from its own stair, evenly over its length.
    let all = [0, 1].map(|i| pressed(j, s, two[i].middle(), false));
    let long = span + POST_MM as f64;
    let by_mm = |i: usize| (all[0][i] + all[1][i]) / long;
    let bends = |i: usize| by_mm(i) * span * span / 8.0;
    let mut out = Vec::new();
    let mut used = 0.0f64;
    for (i, lasts) in [(0, false), (1, true)] {
        let Some(m) = j.made(concrete, lasts, false) else {
            continue;
        };
        let pull = m.rs * steel;
        let takes = pull * (h - deep - pull / (m.rb * strip) / 2.0);
        used = used.max(bends(i) / takes);
    }
    if used > 1.0 + APART {
        out.push(over(id, "strength", &t.strength, used));
    }
    let crack = j.cracks(concrete, [strip, h], [steel, deep, d as f64], bends(2));
    if crack > 1.0 + 2.0 * APART {
        out.push(over(id, "crack", &t.crack, crack));
    }
    // At the faces of the posts; a slab without stirrups holds at least half of this.
    let rbt = j.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
    let force = by_mm(0) * (span - POST_MM as f64) / 2.0;
    let sheared = force / (0.5 * rbt * strip * (h - deep));
    if sheared > 1.0 + APART {
        out.push(over(id, "shear", &t.shear, sheared));
    }
    out
}

/// The ledge of a grade beam under a post.
fn ledge(j: &Judge, s: &Stair, q: &Post, all: &[Solid]) -> Vec<Issue> {
    let Foot::Grade(id, Some(_)) = &q.on else {
        return Vec::new();
    };
    let (t, id) = (texts(), id.as_str());
    let Some((k, axis, half, deep)) = beam(j, id) else {
        return Vec::new();
    };
    let material = j
        .model
        .structure
        .footings
        .iter()
        .find(|f| f.id.as_str() == id);
    let concrete = material.and_then(|f| j.concrete(&f.material));
    let Some((concrete, m)) = concrete.and_then(|c| Some((c, j.made(c, false, false)?))) else {
        return Vec::new();
    };
    let middle = q.middle().map(|v| v as f64);
    let way = (middle[1 - k] - axis).signum();
    let face = axis + way * half;
    let out_of = ((middle[1 - k] - face) * way).max(0.0) + OFF_MM;
    let rbt = j.norms.concrete(concrete).map_or(1.0, |c| c.rbt_mpa);
    // Each of their legs that goes on past the outer bars of the post, by how far it goes into the
    // beam and how high over its underside it is.
    let mut holds = 0.0;
    let mut n = 0;
    for v in all
        .iter()
        .filter(|v| v.set.part() == id && v.set.role == Role::Ledge)
    {
        for w in v.line.windows(2) {
            let across = (w[0][k] - w[1][k]).abs() < 1.0 && (w[0][2] - w[1][2]).abs() < 1.0;
            let beside = (w[0][k] - middle[k]).abs() < POST_MM as f64 / 2.0 + 20.0;
            let [a, b] = [w[0], w[1]].map(|p| (p[1 - k] - face) * way);
            let (inside, outside) = (-a.min(b), a.max(b));
            let past = (middle[1 - k] - face) * way;
            if !(across && beside && inside > 0.0 && outside > past) {
                continue;
            }
            n += 1;
            let whole = j
                .details()
                .whole_length(v.position.d_mm as f64, true, m.rs, rbt);
            let arm = ARM * (w[0][2] - (q.z[0] - deep));
            holds += area(v.position.d_mm) * m.rs * (inside / whole).min(1.0) * arm.max(0.0);
        }
    }
    if n < 4 {
        return vec![broken(id, "missing", &t.missing, f64::from(n), 4.0)];
    }
    let [press, ..] = pressed(j, s, q.middle(), true);
    let used = press * out_of / holds;
    match used > 1.0 + APART {
        true => vec![over(id, "strength", &t.strength, used)],
        false => Vec::new(),
    }
}

/// The posts under the landings of a house, the edges of these and the ledges.
pub(crate) fn posts(j: &Judge, all: &[Solid]) -> Vec<Issue> {
    let p = j.model;
    let slab = p.structure.slabs.first();
    let Some(concrete) = slab.and_then(|q| j.concrete(&q.material)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for s in &p.arch.stairs {
        let Some(two) = landing::posts(p, s) else {
            continue;
        };
        let mine: Vec<&Solid> = all
            .iter()
            .filter(|v| v.set.part() == s.id.as_str())
            .collect();
        for q in &two {
            out.extend(post(j, s, q, &mine, concrete));
            out.extend(ledge(j, s, q, all));
        }
        out.extend(edge(j, s, &two, &mine, concrete));
    }
    out
}
