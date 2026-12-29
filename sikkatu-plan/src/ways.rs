// SPDX-License-Identifier: AGPL-3.0-or-later
//! What to change when no plan holds (PR 3.19): the changes of the brief or of the plot
//! that give a house, each one checked by building that house, so that the advice after a
//! refusal is a fact and not a guess.
//!
//! The changes are tried in series, in each the nearest to the words of the user first:
//! the setbacks the program took by itself, the area of the house, one storey more or
//! less, the house without a room that is not lived in, the neighbours and the storeys the
//! brief binds, the setbacks the user named, the limit of the footprint; before all of them
//! a rectangle in place of an L or a U, and two storeys for a U (PR 5.7). The first try of
//! a series that gives a house is a way. When no single change helps, two at once are
//! tried: a storey more with nearer setbacks, then each of them with a smaller house.
//!
//! A try is the search of [`crate::generate`] for one variant with the seed asked for, so
//! the same call for the brief with this change gives a house for certain. A series builds
//! about `states` states at most (`ways` of `data/plan_weights.json`) and knows nothing of
//! the others: they run at once on the cores the device has, and the answer turns neither
//! on their number nor on their speed.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_model::input::num;
use sikkatu_model::units::Real;
use sikkatu_model::{
    AdjacencyRule, AnyLevel, Fact, FootprintShape, Mm, ProgramLevel, Project, RoomKind, Side,
    Source, SpcId,
};
use sikkatu_verify::plan::{fill, plan_texts};

use crate::race::race;
use crate::{search_all, Candidate, Failure, NoCandidate, Options};

/// The numbers of the search for ways.
#[derive(Clone, Debug, Deserialize)]
pub struct Limits {
    /// States a series of tries builds before it gives up.
    pub states: u64,
    /// Ways given at most.
    pub most: usize,
    /// The step of the area, as a share of the area asked for, rounded to 5 m².
    pub area_step: f64,
    /// How much smaller, and how much larger, the house may get, as shares.
    pub area_down: f64,
    pub area_up: f64,
    pub setback_step_mm: i64,
    /// No setback is brought under this: a wall with windows nearer to the land of the
    /// neighbour is for the rules of the place to allow.
    pub setback_least_mm: i64,
    /// The most storeys a house has.
    pub storeys: u8,
    /// The kinds of rooms a house may do without, the first to go first.
    pub rooms: Vec<RoomKind>,
    /// How many of its rooms, and how many of its bonds, are tried one by one.
    pub each: usize,
}

/// One change of the brief or of the plot.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Changed {
    /// `area` (m²), `storeys`, `setbacks` (mm by side of the boundary), `room` (its id, the
    /// house does without it), `neighbours` (two ids no longer bound), `storey` (of a room),
    /// `footprint` (its limit is dropped), `shape` (`rect` in place of `L` or `U`, PR 5.7).
    pub what: &'static str,
    pub value: Value,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub was: Value,
}

/// The house a way gives: its sides by the axes of the walls and its storeys.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Built {
    pub w_mm: i64,
    pub d_mm: i64,
    pub storeys: usize,
}

/// A way out: a change, or two at once, and the house they give.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Way {
    pub changes: Vec<Changed>,
    pub house: Built,
    /// In the language of the project.
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Change {
    Area(f64),
    Storeys(u8),
    /// The new setback of every side, and the sides brought nearer.
    Setbacks(Vec<i64>, Vec<Side>),
    Without(SpcId),
    Unbound(SpcId, SpcId),
    Storey(SpcId, Option<u8>),
    AnyFootprint,
    /// A rectangle in place of an L or a U (PR 5.7).
    Rectangle,
}

fn name_of(p: &Project, id: &SpcId) -> String {
    p.brief
        .program
        .iter()
        .find(|r| &r.id == id)
        .map_or_else(|| id.to_string(), |r| r.name.clone())
}

/// The value of `f` changed, its source kept; a new fact is an assumption.
fn set<T>(f: &mut Option<Fact<T>>, v: T) {
    match f {
        Some(f) => f.value = v,
        None => {
            *f = Some(Fact::new(
                v,
                Source::Assumption {
                    reason: "ways".into(),
                },
            ));
        }
    }
}

/// The larger of the setbacks of `sides`, mm.
fn was_mm(p: &Project, to: &[i64]) -> i64 {
    p.site
        .setbacks
        .iter()
        .flat_map(|s| s.value.iter())
        .zip(to)
        .filter(|(m, t)| m.0 > **t)
        .map(|(m, _)| m.0)
        .max()
        .unwrap_or(0)
}

fn assumed(p: &Project) -> bool {
    p.site
        .setbacks
        .as_ref()
        .is_some_and(|s| !matches!(s.source, Source::User { .. } | Source::File { .. }))
}

impl Change {
    fn apply(&self, p: &mut Project) {
        match self {
            Change::Area(a) => set(&mut p.brief.total_area_m2, Real(*a)),
            Change::Storeys(n) => {
                set(&mut p.brief.levels_count, *n);
                // A room of a storey that goes stands where it fits.
                for r in &mut p.brief.program {
                    if matches!(r.level, ProgramLevel::Index(i) if i >= *n) {
                        r.level = ProgramLevel::Any(AnyLevel::Any);
                    }
                }
            }
            Change::Setbacks(to, _) => {
                set(
                    &mut p.site.setbacks,
                    to.iter().map(|&m| Mm(m)).collect::<Vec<_>>(),
                );
            }
            Change::Without(id) => {
                let gone = p.brief.program.iter().position(|r| &r.id == id);
                if let Some(i) = gone {
                    let r = p.brief.program.remove(i);
                    let open = sikkatu_model::program::plan_rules().is_open(r.kind);
                    if let (Some(t), false) = (&mut p.brief.total_area_m2, open) {
                        t.value = Real(t.value.0 - r.area_m2.value.target.0);
                    }
                }
                for r in &mut p.brief.program {
                    r.adjacent.retain(|a| &a.to != id);
                    if r.ensuite_of.as_ref() == Some(id) {
                        r.ensuite_of = None;
                    }
                }
            }
            Change::Unbound(a, b) => {
                for r in &mut p.brief.program {
                    let other = if &r.id == a {
                        b
                    } else if &r.id == b {
                        a
                    } else {
                        continue;
                    };
                    r.adjacent
                        .retain(|x| &x.to != other || x.rel != AdjacencyRule::Must);
                    if r.ensuite_of.as_ref() == Some(other) {
                        r.ensuite_of = None;
                    }
                }
            }
            Change::Storey(id, to) => {
                if let Some(r) = p.brief.program.iter_mut().find(|r| &r.id == id) {
                    r.level = to.map_or(ProgramLevel::Any(AnyLevel::Any), ProgramLevel::Index);
                }
            }
            Change::AnyFootprint => {
                if let Some(f) = &mut p.brief.footprint {
                    f.value.max_area_m2 = None;
                    f.value.max_side_mm = None;
                }
            }
            Change::Rectangle => {
                if let Some(f) = &mut p.brief.footprint {
                    f.value.shape = FootprintShape::Rect;
                    f.value.yard = None;
                }
            }
        }
    }

    fn told(&self, p: &Project) -> Changed {
        let new = |what, value, was| Changed { what, value, was };
        match self {
            Change::Area(a) => new(
                "area",
                json!(a),
                p.brief
                    .total_area_m2
                    .as_ref()
                    .map_or(Value::Null, |t| json!(t.value.0)),
            ),
            Change::Storeys(n) => new(
                "storeys",
                json!(n),
                json!(p.brief.levels_count.as_ref().map_or(1, |l| l.value)),
            ),
            Change::Setbacks(to, _) => new(
                "setbacks",
                json!(to),
                json!(p.site.setbacks.as_ref().map(|s| s
                    .value
                    .iter()
                    .map(|m| m.0)
                    .collect::<Vec<_>>())),
            ),
            Change::Without(id) => new("room", json!(id), Value::Null),
            Change::Unbound(a, b) => new("neighbours", json!([a, b]), Value::Null),
            Change::Storey(id, to) => new(
                "storey",
                json!({"room": id, "storey": to.map(|l| l + 1)}),
                Value::Null,
            ),
            Change::AnyFootprint => new("footprint", Value::Null, Value::Null),
            Change::Rectangle => new("shape", json!("rect"), json!(crate::said_shape(p))),
        }
    }

    fn text(&self, p: &Project, o: &Options) -> String {
        let t = &plan_texts().ways;
        let m = |mm: i64| num(mm as f64 / 1000.0);
        match self {
            Change::Area(a) => match &p.brief.total_area_m2 {
                Some(was) => fill(&t.area, &[("value", num(*a)), ("was", num(was.value.0))]),
                None => fill(
                    &t.area_unnamed,
                    &[("value", num(*a)), ("was", num(asked_m2(p, o).round()))],
                ),
            },
            Change::Storeys(n) => {
                let was = p.brief.levels_count.as_ref().map_or(1, |l| l.value);
                fill(
                    &t.storeys,
                    &[("value", n.to_string()), ("was", was.to_string())],
                )
            }
            Change::Setbacks(to, sides) => {
                let key = |s: &Side| match s {
                    Side::N => "N",
                    Side::E => "E",
                    Side::S => "S",
                    Side::W => "W",
                };
                let word = |k: &str| t.sides.get(k).cloned().unwrap_or_default();
                let named = match sides.as_slice() {
                    [a, b] => fill(
                        &plan_texts().pair,
                        &[("a", word(key(a))), ("b", word(key(b)))],
                    ),
                    _ => word("all"),
                };
                let was = was_mm(p, to);
                let value = to
                    .iter()
                    .zip(p.site.setbacks.iter().flat_map(|s| s.value.iter()))
                    .filter(|(t, m)| **t < m.0)
                    .map(|(t, _)| *t)
                    .max()
                    .unwrap_or(0);
                let tpl = if assumed(p) {
                    &t.setbacks_assumed
                } else {
                    &t.setbacks
                };
                fill(
                    tpl,
                    &[("sides", named), ("value", m(value)), ("was", m(was))],
                )
            }
            Change::Without(id) => fill(&t.room, &[("name", name_of(p, id))]),
            Change::Unbound(a, b) => {
                fill(&t.neighbours, &[("a", name_of(p, a)), ("b", name_of(p, b))])
            }
            Change::Storey(id, Some(l)) => fill(
                &t.storey,
                &[("name", name_of(p, id)), ("value", (l + 1).to_string())],
            ),
            Change::Storey(id, None) => fill(&t.any_storey, &[("name", name_of(p, id))]),
            Change::AnyFootprint => t.footprint.clone(),
            Change::Rectangle => match crate::said_shape(p) {
                FootprintShape::U => t.rectangle_u.clone(),
                _ => t.rectangle.clone(),
            },
        }
    }
}

/// The house of `c` in short.
fn built(c: &Candidate) -> Built {
    let [x0, y0, x1, y1] = c.footprint;
    Built {
        w_mm: x1 - x0,
        d_mm: y1 - y0,
        storeys: c.levels.len(),
    }
}

/// The project and the request once the changes are made.
fn changed(p: &Project, o: &Options, with: &[Change]) -> (Project, Options) {
    let mut q = p.clone();
    for c in with {
        c.apply(&mut q);
    }
    let fewer = with.iter().any(|c| matches!(c, Change::Storeys(_)));
    let at = Options {
        // The storeys an agent chose are for the storeys of the brief as it is.
        zoning: o.zoning.clone().filter(|_| !fewer),
        ..o.clone()
    };
    (q, at)
}

/// The house the changes give with the seed asked for, if one stands within about `limit`
/// states, and the states built.
fn attempt(p: &Project, o: &Options, with: &[Change], limit: u64) -> (Option<Built>, u64) {
    let (q, at) = changed(p, o, with);
    let one = Options { variants: 1, ..at };
    match search_all(&q, &one, 0, limit) {
        Ok(g) => (g.candidates.first().map(built), g.states),
        Err(Failure::NoCandidate(n)) => (None, n.states),
        Err(Failure::Zoning(_)) => (None, 0),
    }
}

/// The house the user is shown first once the changes are made: an [`attempt`] stops at the
/// first that stands, and the search for all the variants may find a better one (PR 5.7).
fn shown_first(p: &Project, o: &Options, with: &[Change]) -> Option<Built> {
    let (q, at) = changed(p, o, with);
    let g = search_all(&q, &at, 0, u64::MAX).ok()?;
    g.candidates.first().map(built)
}

/// The side a side of the boundary of the plot looks to.
fn faces(a: (i64, i64), b: (i64, i64), ccw: bool) -> Side {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    // The outward normal: right of the side for a counter-clockwise contour.
    let (nx, ny) = if ccw { (dy, -dx) } else { (-dy, dx) };
    if nx.abs() >= ny.abs() {
        if nx > 0 {
            Side::E
        } else {
            Side::W
        }
    } else if ny > 0 {
        Side::N
    } else {
        Side::S
    }
}

/// The setbacks brought nearer step by step: on the two sides across which the land inside
/// the setbacks is narrower, and on all.
fn setbacks(p: &Project, l: &Limits) -> Vec<Vec<Change>> {
    let (Some(b), Some(s)) = (&p.site.boundary, &p.site.setbacks) else {
        return Vec::new();
    };
    let pts: Vec<(i64, i64)> = b.value.iter().map(|v| (v.0 .0, v.1 .0)).collect();
    let n = pts.len();
    let now: Vec<i64> = s.value.iter().map(|m| m.0).collect();
    if n < 3 || now.len() != n {
        return Vec::new();
    }
    let area2: i128 = (0..n)
        .map(|i| {
            let (u, v) = (pts[i], pts[(i + 1) % n]);
            i128::from(u.0) * i128::from(v.1) - i128::from(v.0) * i128::from(u.1)
        })
        .sum();
    let to: Vec<Side> = (0..n)
        .map(|i| faces(pts[i], pts[(i + 1) % n], area2 > 0))
        .collect();
    // The largest setback of the sides of the boundary that look to one of `sides`.
    let most = |sides: &[Side]| {
        (0..n)
            .filter(|&i| sides.contains(&to[i]))
            .map(|i| now[i])
            .max()
            .unwrap_or(0)
    };
    let left = |v: fn(&(i64, i64)) -> i64, a: Side, b: Side| {
        let across = pts.iter().map(v).max().unwrap_or(0) - pts.iter().map(v).min().unwrap_or(0);
        across - most(&[a]) - most(&[b])
    };
    let tight = if left(|p| p.0, Side::W, Side::E) <= left(|p| p.1, Side::S, Side::N) {
        vec![Side::W, Side::E]
    } else {
        vec![Side::S, Side::N]
    };
    let step = l.setback_step_mm.max(1);
    let mut out: Vec<Vec<Change>> = Vec::new();
    for sides in [tight, vec![Side::S, Side::E, Side::N, Side::W]] {
        let first = (most(&sides) - 1).div_euclid(step);
        let last = (l.setback_least_mm + step - 1).div_euclid(step);
        out.push(
            (last..=first)
                .rev()
                .map(|k| {
                    let v = k * step;
                    let new = (0..n)
                        .map(|i| {
                            if sides.contains(&to[i]) {
                                now[i].min(v)
                            } else {
                                now[i]
                            }
                        })
                        .collect();
                    Change::Setbacks(new, sides.clone())
                })
                .collect(),
        );
    }
    out.retain(|g| !g.is_empty());
    out
}

/// The area the house is asked for, m²: the one the brief names, else what its rooms take
/// with their walls.
pub(crate) fn asked_m2(p: &Project, o: &Options) -> f64 {
    if let Some(t) = &p.brief.total_area_m2 {
        return t.value.0;
    }
    let k = crate::weights::base().search.k;
    crate::zoning::program(p, o.zoning.as_ref()).map_or(0.0, |prog| {
        let floor = (0..prog.levels)
            .map(|l| {
                prog.on_level(l)
                    .iter()
                    .map(|&i| prog.rooms[i].target)
                    .sum::<f64>()
            })
            .fold(0.0f64, f64::max);
        floor * k * prog.levels as f64
    })
}

/// Areas of the house near the one asked for, the nearest first: smaller ones, and where
/// the rooms did not lay out in the place they had (`both`) larger ones too.
fn areas(p: &Project, o: &Options, l: &Limits, both: bool) -> Vec<Change> {
    let asked = asked_m2(p, o);
    if asked <= 0.0 {
        return Vec::new();
    }
    let step = ((asked * l.area_step / 5.0).round() * 5.0).max(5.0);
    let mut down = ((asked - 0.5) / 5.0).floor() * 5.0;
    let mut up = ((asked + 0.5) / 5.0).ceil() * 5.0;
    let mut out = Vec::new();
    loop {
        let (low, high) = (
            down >= asked * (1.0 - l.area_down) && down > 0.0,
            both && up <= asked * (1.0 + l.area_up),
        );
        if low {
            out.push(Change::Area(down));
        }
        if high {
            out.push(Change::Area(up));
        }
        if !low && !high {
            return out;
        }
        down -= step;
        up += step;
    }
}

/// One storey more, one storey less.
fn storeys(p: &Project, l: &Limits, less: bool) -> Vec<Change> {
    let n = p.brief.levels_count.as_ref().map_or(1, |l| l.value);
    // A U has two storeys and no other number (PR 5.7).
    if crate::said_shape(p) == FootprintShape::U {
        return if n == 2 {
            Vec::new()
        } else {
            vec![Change::Storeys(2)]
        };
    }
    let mut out = Vec::new();
    if n < l.storeys {
        out.push(Change::Storeys(n + 1));
    }
    // A room two storeys high keeps the house as high as it is.
    let mut rooms = p.brief.program.iter();
    let high = rooms.any(|r| r.double_height.as_ref().is_some_and(|d| d.value));
    if less && n > 1 && !high {
        out.push(Change::Storeys(n - 1));
    }
    out
}

/// The rooms bound by the brief (`must`, an ensuite and its bedroom), each two once.
fn bonds(p: &Project) -> Vec<(SpcId, SpcId)> {
    let mut out: Vec<(SpcId, SpcId)> = Vec::new();
    for r in &p.brief.program {
        let must = r
            .adjacent
            .iter()
            .filter(|a| a.rel == AdjacencyRule::Must)
            .map(|a| a.to.clone());
        for to in must.chain(r.ensuite_of.clone()) {
            let two = (r.id.clone(), to);
            if !out
                .iter()
                .any(|o| *o == two || (o.0 == two.1 && o.1 == two.0))
            {
                out.push(two);
            }
        }
    }
    out
}

/// Changes tried one after another: the first of them that gives a house ends the series.
struct Series {
    /// Groups of tries, the nearest to the brief first in each; the next group is tried
    /// when the one before gives no house.
    groups: Vec<Vec<Vec<Change>>>,
    /// The farther a change of a group goes, the more place the house has: the farthest is
    /// tried first, then the nearest that still gives a house is looked for by halves.
    halve: bool,
}

impl Series {
    /// Single changes, one after another.
    fn each(changes: Vec<Change>) -> Series {
        Series {
            groups: vec![changes.into_iter().map(|c| vec![c]).collect()],
            halve: false,
        }
    }

    /// Setbacks ever nearer, together with the changes `with`.
    fn nearer(groups: Vec<Vec<Change>>, with: &[Change]) -> Series {
        Series {
            groups: groups
                .into_iter()
                .map(|g| {
                    g.into_iter()
                        .map(|c| with.iter().cloned().chain([c]).collect())
                        .collect()
                })
                .collect(),
            halve: true,
        }
    }
}

/// How a series ended: with a house, or with the farthest thing it tried.
enum End {
    House(Vec<Change>, Built),
    Vain(Vec<Change>),
}

/// The first try of the series that gives a house; it gives up after about `states`
/// states.
fn walk(p: &Project, o: &Options, s: &Series, states: u64) -> Option<End> {
    let mut left = states;
    let mut vain = None;
    let mut stands = |with: &Vec<Change>| {
        if left == 0 {
            return None;
        }
        let (house, spent) = attempt(p, o, with, left);
        left = left.saturating_sub(spent);
        house
    };
    for group in &s.groups {
        if !s.halve {
            for with in group {
                if let Some(h) = stands(with) {
                    return Some(End::House(with.clone(), h));
                }
            }
            vain = group.last();
            continue;
        }
        let Some(far) = group.last() else { continue };
        let Some(mut house) = stands(far) else {
            vain = Some(far);
            continue;
        };
        let (mut lo, mut hi) = (0, group.len() - 1);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match stands(&group[mid]) {
                Some(h) => {
                    house = h;
                    hi = mid;
                }
                None => lo = mid + 1,
            }
        }
        return Some(End::House(group[hi].clone(), house));
    }
    vain.map(|with| End::Vain(with.clone()))
}

/// The ends of the series in their order, as many at once as the device has cores; a series
/// after `most` ways is left alone ([`race`]).
fn walk_all(p: &Project, o: &Options, all: &[Series], l: &Limits) -> Vec<Option<End>> {
    let ends = race(
        all.len(),
        l.most,
        |k, _| walk(p, o, &all[k], l.states),
        |e| matches!(e, Some(End::House(..))),
    );
    ends.into_iter().map(Option::flatten).collect()
}

/// Every single change worth a try, in series.
fn singles(p: &Project, o: &Options, n: &NoCandidate, l: &Limits) -> Vec<Series> {
    let level = |id: &SpcId| {
        p.brief
            .program
            .iter()
            .find(|r| &r.id == id)
            .and_then(|r| match r.level {
                ProgramLevel::Index(i) => Some(i),
                ProgramLevel::Any(_) => None,
            })
    };
    let one = |c: Change| Series::each(vec![c]);
    let bound = bonds(p);
    if n.is_apart() {
        // Two rooms bound on different storeys: one goes to the storey of the other, or
        // they are not bound.
        return bound
            .iter()
            .filter_map(|(a, b)| Some((a, b, level(a)?, level(b)?)))
            .filter(|(_, _, la, lb)| la != lb)
            .flat_map(|(a, b, la, lb)| {
                [
                    one(Change::Storey(a.clone(), Some(lb))),
                    one(Change::Storey(b.clone(), Some(la))),
                    one(Change::Unbound(a.clone(), b.clone())),
                ]
            })
            .collect();
    }
    let no_place = n.is_no_place();
    let mut out: Vec<Series> = Vec::new();
    let nearer = || Series::nearer(setbacks(p, l), &[]);
    if assumed(p) {
        out.push(nearer());
    }
    out.push(Series::each(areas(p, o, l, !no_place)));
    out.extend(storeys(p, l, !no_place).into_iter().map(one));
    // Rooms the house can do without: those nobody asked for first.
    let mut rooms: Vec<(bool, usize, &SpcId)> = p
        .brief
        .program
        .iter()
        .filter_map(|r| {
            let at = l.rooms.iter().position(|k| *k == r.kind)?;
            let said = matches!(r.area_m2.source, Source::User { .. });
            Some((said, at, &r.id))
        })
        .collect();
    rooms.sort();
    out.extend(
        rooms
            .into_iter()
            .take(l.each)
            .map(|(_, _, id)| one(Change::Without(id.clone()))),
    );
    if !no_place {
        out.extend(
            bound
                .into_iter()
                .take(l.each)
                .map(|(a, b)| one(Change::Unbound(a, b))),
        );
    }
    out.push(Series::each(
        p.brief
            .program
            .iter()
            .filter(|r| matches!(r.level, ProgramLevel::Index(_)))
            .take(l.each)
            .map(|r| Change::Storey(r.id.clone(), None))
            .collect(),
    ));
    if !assumed(p) {
        out.push(nearer());
    }
    if let Some(f) = p.brief.footprint.as_ref().map(|f| &f.value) {
        if f.max_area_m2.is_some() || f.max_side_mm.is_some() {
            out.push(one(Change::AnyFootprint));
        }
        // The nearest to an L or a U that does not stand is the same house without its yard.
        if matches!(f.shape, FootprintShape::L | FootprintShape::U) {
            out.insert(0, one(Change::Rectangle));
        }
    }
    out.retain(|s| s.groups.iter().any(|g| !g.is_empty()));
    out
}

/// Two changes at once: a storey more with nearer setbacks, a storey more with a smaller
/// house, a smaller house with nearer setbacks.
fn pairs(p: &Project, o: &Options, l: &Limits) -> Vec<Series> {
    let more = storeys(p, l, false).pop();
    let smaller = areas(p, o, l, false);
    let mut out: Vec<Series> = Vec::new();
    if let Some(m) = &more {
        out.push(Series::nearer(setbacks(p, l), std::slice::from_ref(m)));
        out.push(Series {
            groups: vec![smaller.iter().map(|a| vec![m.clone(), a.clone()]).collect()],
            halve: false,
        });
    }
    out.push(Series {
        groups: smaller
            .iter()
            .flat_map(|a| {
                Series::nearer(setbacks(p, l), std::slice::from_ref(a))
                    .groups
                    .pop()
            })
            .collect(),
        halve: true,
    });
    out.retain(|s| s.groups.iter().any(|g| !g.is_empty()));
    out
}

/// What the search for ways found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub ways: Vec<Way>,
    /// The sentence for the user: the ways, or what was tried in vain.
    pub advice: String,
}

/// The ways out of the refusal `n` of the brief of `p`; none for a brief with no plot.
pub fn find(p: &Project, o: &Options, n: &NoCandidate) -> Found {
    if p.site.boundary.is_none() {
        return Found::default();
    }
    let l = &crate::weights::base().ways;
    let t = &plan_texts().ways;
    let text = |cs: &[Change]| {
        let mut parts = cs.iter().map(|c| c.text(p, o));
        let first = parts.next().unwrap_or_default();
        parts.fold(first, |a, b| fill(&t.both, &[("a", a), ("b", b)]))
    };
    let m = |mm: i64| num(mm as f64 / 1000.0);
    let mut ends = walk_all(p, o, &singles(p, o, n, l), l);
    let found = |ends: &[Option<End>]| ends.iter().any(|e| matches!(e, Some(End::House(..))));
    let two = !found(&ends) && !n.is_apart();
    if two {
        let more = walk_all(p, o, &pairs(p, o, l), l);
        if found(&more) {
            ends = more;
        }
    }
    let mut houses: Vec<(Vec<Change>, Built)> = Vec::new();
    let mut vain: Vec<String> = Vec::new();
    for e in ends.into_iter().flatten() {
        match e {
            End::House(cs, h) if houses.len() < l.most => houses.push((cs, h)),
            End::House(..) => {}
            End::Vain(cs) => vain.push(text(&cs)),
        }
    }
    let first = race(
        houses.len(),
        houses.len(),
        |k, _| shown_first(p, o, &houses[k].0),
        |_| true,
    );
    let ways: Vec<Way> = (houses.into_iter().zip(first))
        .map(|((cs, h), first)| {
            let h = first.flatten().unwrap_or(h);
            Way {
                changes: cs.iter().map(|c| c.told(p)).collect(),
                text: fill(
                    &t.way,
                    &[("text", text(&cs)), ("w", m(h.w_mm)), ("d", m(h.d_mm))],
                ),
                house: h,
            }
        })
        .collect();
    let list = |v: &[String]| match v {
        [one] => one.clone(),
        _ => v
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}) {s}", i + 1))
            .collect::<Vec<_>>()
            .join("; "),
    };
    let texts: Vec<String> = ways.iter().map(|w| w.text.clone()).collect();
    let advice = if !ways.is_empty() {
        let tpl = if two { &t.checked_two } else { &t.checked };
        fill(tpl, &[("list", list(&texts))])
    } else if vain.is_empty() {
        String::new()
    } else {
        fill(&t.none, &[("list", list(&vain))])
    };
    Found { ways, advice }
}
