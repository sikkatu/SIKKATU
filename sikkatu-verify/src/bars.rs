// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `bars` (PR 5.3): every bar of the house, as it is to be cut, bent and laid
//! ([`sikkatu_model::rebar`]).
//!
//! It builds the cages of the whole house bar by bar and looks at them as they will stand on the
//! site; it shares no code with what laid them. All that it finds is `detailing-violation` with
//! `data.rule`:
//!
//! * `list`: the numbers of the list, of the plan to cut and of what to buy do not agree;
//! * `bend`: a bar is bent tighter than the code lets it, or has no room for its bend;
//! * `outside`: there is too little concrete over a bar ([`crate::concrete`]);
//! * `through`: a bar goes through another one;
//! * `stud`: a bar goes through a stud the roof stands on, or through a bar of a plate that is cast
//!   in for it (PR 5.4);
//! * `gap`: two bars go side by side with less concrete between them than there has to be;
//! * `short`: the bars of a section, each as far as concrete holds it on both sides of the
//!   section, take less than the analysis asks for there ([`crate::cages`]);
//! * `foot`: the bars of a column go into its foundation less than any bar has to;
//! * `lap`: two bars go on in place of each other for too short a way;
//! * `missing`: a part has fewer bars than the design says, or none where it says there are;
//! * `loose`: a corner of a stirrup has no bar in it;
//! * `step`: two stirrups are farther apart than the design and the code let them, or the last of
//!   them is too far from the end of the bars it holds or from the face of a support;
//! * `far`: the same of the bars of a net ([`crate::nets`]) or of a basket;
//! * `ends`: a bar ends too near to a corner of an opening, to its bend or to the face of the last
//!   support of its beam;
//! * `place`: a bar lies higher or lower than the design says;
//! * `thin`: a bar is thinner than the design says.
//!
//! A bar is named by its part and its number there: `bem-3.b1`.

use std::collections::{BTreeMap, HashMap};

use sikkatu_model::canonical::content_hash;
use sikkatu_model::design::Design;
use sikkatu_model::rafters::{RoofFrame, SetKind};
use sikkatu_model::rebar::{BarSet, BarShape, Position, Rebar, Role};
use sikkatu_model::{Code, Issue};
use sikkatu_norms::details::Gap;

use crate::cages;
use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::concrete::Concrete;
use crate::design::{broken, judge, texts, Judge, Lifted, NO_DESIGN};
use crate::flanks;
use crate::nets;
use crate::parapets;
use crate::posts;
use crate::structure::NO_FRAME;

pub(crate) type P3 = [f64; 3];

pub(crate) fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The place `t` of the way from `a` to `b`.
pub(crate) fn on(a: P3, b: P3, t: f64) -> P3 {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

/// How many times thicker a bar is than its number says: its ribs.
pub(crate) const RIBS: f64 = 1.08;

/// A bar in the house.
pub struct Solid<'a> {
    pub set: &'a BarSet,
    pub position: &'a Position,
    pub n: usize,
    /// Its middle with round corners, in straight parts.
    pub line: Vec<P3>,
    pub half: f64,
}

impl Solid<'_> {
    /// The part of the house it is in and its number there.
    pub fn id(&self) -> String {
        format!(
            "{}.b{}",
            self.set.part(),
            self.set.first() as usize + self.n
        )
    }
}

/// The middle of a bar with every corner cut off by an arc of the radius `r`: the arc is halved
/// until its parts are short.
fn round(line: &[P3], r: f64) -> Vec<P3> {
    let mut out = Vec::new();
    for (i, p) in line.iter().enumerate() {
        let (Some(a), Some(b)) = (i.checked_sub(1).map(|k| line[k]), line.get(i + 1)) else {
            out.push(*p);
            continue;
        };
        let (u, v) = (sub(a, *p), sub(*b, *p));
        let (lu, lv) = (dot(u, u).sqrt(), dot(v, v).sqrt());
        // Half of the angle between the two sides.
        let c = (dot(u, v) / (lu * lv)).clamp(-1.0, 1.0);
        let tan = ((1.0 - c) / (1.0 + c).max(1e-12)).sqrt();
        if tan > 100.0 || r <= 0.0 {
            out.push(*p);
            continue;
        }
        let from = r / tan;
        let (s, e) = (on(*p, a, from / lu), on(*p, *b, from / lv));
        let sin = tan / (1.0 + tan * tan).sqrt();
        let half = on(*p, on(s, e, 0.5), 1.0);
        let inward = sub(half, *p);
        let far = dot(inward, inward).sqrt();
        let middle = on(*p, half, r / sin / far);
        let mut arc = vec![s, e];
        for _ in 0..3 {
            let mut finer = vec![arc[0]];
            for w in arc.windows(2) {
                let m = sub(on(w[0], w[1], 0.5), middle);
                let k = r / dot(m, m).sqrt();
                finer.push([0, 1, 2].map(|i| middle[i] + m[i] * k));
                finer.push(w[1]);
            }
            arc = finer;
        }
        out.extend(arc);
    }
    out
}

/// All the bars of the house.
pub fn solids(r: &Rebar) -> Vec<Solid<'_>> {
    let mut out = Vec::new();
    for set in &r.sets {
        let Some(position) = r.position(set.pos) else {
            continue;
        };
        let d = position.d_mm as f64;
        let radius = radius(position);
        for n in 0..set.places_mm.len() {
            out.push(Solid {
                set,
                position,
                n,
                line: round(&set.axis(position, n), radius),
                half: d / 2.0 * if position.ties { 1.0 } else { RIBS },
            });
        }
    }
    out
}

/// The least way from a place to a straight part.
fn to_part(p: P3, [a, b]: [P3; 2]) -> f64 {
    let v = sub(b, a);
    let t = (dot(sub(p, a), v) / dot(v, v).max(1e-12)).clamp(0.0, 1.0);
    let w = sub(p, on(a, b, t));
    dot(w, w).sqrt()
}

/// How near two straight parts come: at their ends, or where one passes over the other.
fn between(a: [P3; 2], b: [P3; 2]) -> f64 {
    let ends = [
        to_part(a[0], b),
        to_part(a[1], b),
        to_part(b[0], a),
        to_part(b[1], a),
    ];
    let least = ends.into_iter().fold(f64::INFINITY, f64::min);
    let (u, v, w) = (sub(a[1], a[0]), sub(b[1], b[0]), sub(b[0], a[0]));
    let n = cross(u, v);
    let nn = dot(n, n);
    if nn < 1e-9 * dot(u, u) * dot(v, v) {
        return least;
    }
    let s = dot(cross(w, v), n) / nn;
    let t = dot(cross(w, u), n) / nn;
    match (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
        true => least.min((dot(w, n) / nn.sqrt()).abs()),
        false => least,
    }
}

/// Two bars one of which goes through the other, and how deep, mm.
pub struct Through {
    pub a: usize,
    pub b: usize,
    pub deep: f64,
}

/// The straight parts of the bars no shorter than `long`, by the cells of space they pass
/// through or come nearer to than `near`: the number of the bar and of its part.
fn grid(all: &[Solid], near: f64, long: f64) -> HashMap<[i32; 3], Vec<(usize, usize)>> {
    const CELL: f64 = 200.0;
    let mut cells: HashMap<[i32; 3], Vec<(usize, usize)>> = HashMap::new();
    for (i, s) in all.iter().enumerate() {
        let by = s.half + near;
        for (k, w) in s.line.windows(2).enumerate() {
            let size = far(w[0], w[1]);
            if size < long {
                continue;
            }
            let parts = (size / CELL).ceil().max(1.0) as u32;
            let mut had: Vec<[i32; 3]> = Vec::new();
            for p in 0..parts {
                let ends = [p, p + 1].map(|q| on(w[0], w[1], f64::from(q) / f64::from(parts)));
                let side = |k: usize, up: bool| {
                    let (a, b) = (ends[0][k], ends[1][k]);
                    let v = if up { a.max(b) + by } else { a.min(b) - by };
                    (v / CELL).floor() as i32
                };
                for x in side(0, false)..=side(0, true) {
                    for y in side(1, false)..=side(1, true) {
                        for z in side(2, false)..=side(2, true) {
                            if !had.contains(&[x, y, z]) {
                                had.push([x, y, z]);
                            }
                        }
                    }
                }
            }
            for c in had {
                cells.entry(c).or_default().push((i, k));
            }
        }
    }
    cells
}

/// The bars that go through each other by more than `less`.
pub fn through(all: &[Solid], less: f64) -> Vec<Through> {
    let mut found: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for here in grid(all, 0.0, 0.0).values() {
        for (m, (i, k)) in here.iter().enumerate() {
            for (j, l) in &here[m + 1..] {
                if i == j {
                    continue;
                }
                let (a, b) = (&all[*i], &all[*j]);
                let near = between([a.line[*k], a.line[*k + 1]], [b.line[*l], b.line[*l + 1]]);
                let deep = a.half + b.half - near;
                if deep > less {
                    let had = found.entry((*i.min(j), *i.max(j))).or_insert(0.0);
                    *had = had.max(deep);
                }
            }
        }
    }
    let of = |((a, b), deep): ((usize, usize), f64)| Through { a, b, deep };
    found.into_iter().map(of).collect()
}

/// Bars that go side by side for longer than this need concrete between them, mm.
const BESIDE: f64 = 500.0;

/// The bars that go side by side with less concrete between them than it takes to flow in there
/// and to hold them (10.3.5): the two, the clear way between them, and what is needed. Where one
/// of them ends beside the other it hands its pull over to it, and bars that are lapped may
/// touch: how long they do is judged with the cages.
pub fn tight(gap: &Gap, all: &[Solid]) -> Vec<(usize, usize, f64, f64)> {
    /// No lap is longer than so many thicknesses.
    const LAP: f64 = 150.0;
    let most = gap.upright.max(gap.top).max(gap.bottom);
    let of_top = |r: Role| {
        matches!(
            r,
            Role::Top | Role::OverSupport | Role::NetTop | Role::MoreTop
        )
    };
    let mut found: BTreeMap<(usize, usize), (f64, f64)> = BTreeMap::new();
    for here in grid(all, most / 2.0, BESIDE).values() {
        for (m, (i, k)) in here.iter().enumerate() {
            for (j, l) in &here[m + 1..] {
                if i == j {
                    continue;
                }
                let (a, b) = (&all[*i], &all[*j]);
                // A stirrup touches the bars it holds: what lies along one of its sides has
                // concrete on the other.
                if a.position.ties != b.position.ties {
                    continue;
                }
                // Those along two parapets lie together at the corner of these.
                let corner = |s: &Solid| s.set.role == Role::ParapetAlong;
                if corner(a) && corner(b) && a.set.part() != b.set.part() {
                    continue;
                }
                let (p, q) = ([a.line[*k], a.line[*k + 1]], [b.line[*l], b.line[*l + 1]]);
                let (long, other) = (far(p[0], p[1]), far(q[0], q[1]));
                let way = sub(p[1], p[0]).map(|v| v / long);
                if dot(way, sub(q[1], q[0])).abs() < 0.9999 * other {
                    continue;
                }
                let on = q.map(|v| dot(sub(v, p[0]), way));
                let (low, high) = (on[0].min(on[1]), on[0].max(on[1]));
                let common = high.min(long) - low.max(0.0);
                if common < BESIDE {
                    continue;
                }
                let (c, d) = (a.position.d_mm as f64, b.position.d_mm as f64);
                // One of them goes on in place of the other.
                let reach = |s: &Solid| {
                    let of = s.line.iter().map(|v| dot(sub(*v, p[0]), way));
                    of.fold((f64::INFINITY, f64::NEG_INFINITY), |(m, n), v| {
                        (m.min(v), n.max(v))
                    })
                };
                let ((a0, a1), (b0, b1)) = (reach(a), reach(b));
                let goes_on = (a0 < b0 - 1.0 && a1 < b1 - 1.0) || (b0 < a0 - 1.0 && b1 < a1 - 1.0);
                if goes_on && common < LAP * c.min(d) {
                    continue;
                }
                let aside = sub(sub(q[0], p[0]), way.map(|v| v * on[0]));
                let over = aside[2] * aside[2] > aside[0] * aside[0] + aside[1] * aside[1];
                let top = of_top(a.set.role) && of_top(b.set.role) && !over;
                // Concrete falls down between the bars of what stands; past the side of a stirrup
                // or the turned end of a bar of a beam it goes along the beam.
                let stands = |s: &Solid| {
                    let role = s.set.role;
                    matches!(
                        role,
                        Role::Column | Role::Basket | Role::Post | Role::Parapet
                    )
                };
                let least = match (way[2].abs() > 0.7, top) {
                    (true, _) if stands(a) && stands(b) => gap.upright,
                    (_, true) => gap.top,
                    _ => gap.bottom,
                };
                let needs = least.max(c).max(d);
                let has = between(p, q) - (c + d) / 2.0;
                if has < needs {
                    let had = found.entry((*i.min(j), *i.max(j))).or_insert((has, needs));
                    if has - needs < had.0 - had.1 {
                        *had = (has, needs);
                    }
                }
            }
        }
    }
    let of = |((a, b), (has, needs))| (a, b, has, needs);
    found.into_iter().map(of).collect()
}

/// The bars that go through each other are said to when they do by more than this: a hand moves
/// them apart, mm.
const BY_HAND: f64 = 2.0;
/// Lengths and places are written with so little left out, mm.
const WRITTEN: f64 = 1.5;

/// The check `bars`.
pub const BARS: &str = "bars";

/// Whether the numbers of the file agree: of the positions, of the plan to cut, of what is
/// bought.
fn list(r: &Rebar) -> Vec<Issue> {
    let text = &texts().list;
    let mut out = Vec::new();
    // Every bar of a part has a number of its own.
    let mut numbers: BTreeMap<&str, Vec<[u32; 2]>> = BTreeMap::new();
    for s in &r.sets {
        let from = s.first();
        numbers
            .entry(s.part())
            .or_default()
            .push([from, from + s.places_mm.len() as u32]);
    }
    for (part, mut of) in numbers {
        of.sort_unstable();
        if let Some(w) = of.windows(2).find(|w| w[1][0] < w[0][1]) {
            let id = format!("{part}.b{}", w[1][0]);
            out.push(broken(&id, "list", text, 2.0, 1.0));
        }
    }
    // By the first bar of a position.
    let name = |pos: u32| {
        let set = r.sets.iter().find(|s| s.pos == pos);
        set.map_or_else(|| pos.to_string(), |s| s.id.clone())
    };
    let mut found = |pos: u32, has: f64, needs: f64| {
        out.push(broken(&name(pos), "list", text, has, needs));
    };
    let mut laid: BTreeMap<u32, u32> = BTreeMap::new();
    for s in &r.sets {
        *laid.entry(s.pos).or_default() += s.places_mm.len() as u32;
    }
    let mut cut: BTreeMap<u32, u32> = BTreeMap::new();
    for c in &r.cuts {
        for p in &c.pieces {
            *cut.entry(p.pos).or_default() += p.n * c.n;
            let same = |q: &Position| (q.d_mm, q.ties) == (c.d_mm, c.ties);
            if !r.position(p.pos).is_some_and(same) {
                found(p.pos, 0.0, c.d_mm as f64);
            }
        }
        // A cut takes 3 mm of a bar.
        let long = c.pieces.iter().map(|p| {
            let long = r.position(p.pos).map_or(0, |q| q.length_mm);
            i64::from(p.n) * long
        });
        let long: i64 = long.sum();
        let pieces: u32 = c.pieces.iter().map(|p| p.n).sum();
        let left = c.stock_mm - long;
        if left < 3 * i64::from(pieces.saturating_sub(1)) || left != c.left_mm {
            let first = c.pieces.first().map_or(0, |p| p.pos);
            found(first, long as f64, c.stock_mm as f64);
        }
    }
    for (i, p) in r.positions.iter().enumerate() {
        let n = f64::from(p.n);
        for has in [laid.get(&p.pos), cut.get(&p.pos)] {
            let has = f64::from(has.copied().unwrap_or(0));
            if has != n {
                found(p.pos, has, n);
            }
        }
        if p.pos as usize != i + 1 {
            found(p.pos, f64::from(p.pos), i as f64 + 1.0);
        }
        // As long as its middle, with its corners round.
        let axis: Vec<P3> = p.axis_mm.iter().map(|q| q.map(|v| v.0)).collect();
        let line = round(&axis, radius(p));
        let long: f64 = line.windows(2).map(|w| far(w[0], w[1])).sum();
        // An arc in eight parts is a little shorter.
        let less = 0.004 * radius(p) * axis.len() as f64 + WRITTEN;
        if (long - p.length_mm as f64).abs() > less {
            found(p.pos, long, p.length_mm as f64);
        }
    }
    let mut bought: BTreeMap<(bool, i64, i64), u32> = BTreeMap::new();
    for c in &r.cuts {
        *bought.entry((c.ties, c.d_mm, c.stock_mm)).or_default() += c.n;
    }
    for b in &r.summary.buy {
        let n = bought.remove(&(b.ties, b.d_mm, b.length_mm)).unwrap_or(0);
        if n != b.n {
            found(0, f64::from(b.n), f64::from(n));
        }
    }
    for n in bought.into_values() {
        found(0, 0.0, f64::from(n));
    }
    out
}

fn far(a: P3, b: P3) -> f64 {
    let v = sub(b, a);
    dot(v, v).sqrt()
}

/// The radius of the middle of a bar in its bends.
fn radius(p: &Position) -> f64 {
    p.mandrel_mm.map_or(0.0, |m| (m.0 + p.d_mm as f64) / 2.0)
}

/// Whether the bends are as wide as the code asks for, and the bar has room for each.
fn bends(j: &Judge, r: &Rebar) -> Vec<Issue> {
    let mut out = Vec::new();
    for p in r.positions.iter().filter(|p| p.shape != BarShape::Straight) {
        let ribbed = !p.ties || j.design.steel.ties.ribbed;
        let needs = j.details().mandrel(p.d_mm as f64, ribbed);
        let has = p.mandrel_mm.map_or(0.0, |m| m.0);
        let first = r.sets.iter().find(|s| s.pos == p.pos);
        let id = first.map_or(String::new(), |s| s.id.clone());
        if has < needs - 0.1 {
            out.push(broken(&id, "bend", &texts().bend, has, needs));
            continue;
        }
        let line: Vec<P3> = p.axis_mm.iter().map(|q| q.map(|v| v.0)).collect();
        let mut left: Vec<f64> = line.windows(2).map(|w| far(w[0], w[1])).collect();
        for (i, w) in line.windows(3).enumerate() {
            let (u, v) = (sub(w[0], w[1]), sub(w[2], w[1]));
            let c = dot(u, v) / (far(w[0], w[1]) * far(w[1], w[2]));
            let from = radius(p) * ((1.0 + c).max(0.0) / (1.0 - c)).sqrt();
            left[i] -= from;
            left[i + 1] -= from;
        }
        let short = left.iter().fold(0.0f64, |a, l| a.min(*l));
        if short < -WRITTEN {
            out.push(broken(&id, "bend", &texts().bend, has + 2.0 * short, has));
        }
    }
    out
}

/// The concrete over the bars: what the code asks for where each stands.
fn outside(j: &Judge, all: &[Solid]) -> Vec<Issue> {
    let c = &j.details().cover;
    let concrete = Concrete::new(j.model);
    let raft = |part: &str| {
        let f = j.model.structure.footings.iter();
        let mut of = f.filter(|f| f.id.as_str() == part);
        of.any(|f| f.kind == sikkatu_model::FootingKind::Raft)
    };
    let mut out: BTreeMap<(String, u32), (String, f64, f64)> = BTreeMap::new();
    for s in all {
        let part = s.set.part();
        let ground = part.starts_with("ftg");
        // The upper net of a raft is under the floor of the house.
        let inside = matches!(s.set.role, Role::NetTop | Role::MoreTop) && raft(part);
        // A parapet stands in the rain.
        let place = match (ground && !inside, part.starts_with("wal")) {
            (true, _) => c.ground,
            (_, true) => c.outdoor,
            _ => c.dry,
        };
        let d = s.position.d_mm as f64;
        let needs = c.over(place, d, s.position.ties) - WRITTEN;
        // Along it, and round its two ends.
        let mut least = f64::INFINITY;
        let last = s.line.len() - 1;
        for (i, w) in s.line.windows(2).enumerate() {
            let n = (far(w[0], w[1]) / 200.0).ceil().max(1.0) as u32;
            for k in 0..=n {
                let end = (i == 0 && k == 0) || (i + 1 == last && k == n);
                let half = if end { 0.0 } else { d / 2.0 };
                let at = on(w[0], w[1], f64::from(k) / f64::from(n));
                if !concrete.round(at, needs + half) {
                    least = least.min(concrete.over(at, needs + half) - half);
                }
            }
        }
        if least < needs {
            let key = (part.to_string(), s.set.pos);
            let had = out.entry(key).or_insert_with(|| (s.id(), least, needs));
            if least < had.1 {
                *had = (s.id(), least, needs);
            }
        }
    }
    let of = |(id, has, needs): (String, f64, f64)| {
        broken(
            &id,
            "outside",
            &texts().cover,
            has.max(0.0),
            needs + WRITTEN,
        )
    };
    out.into_values().map(of).collect()
}

/// The bars that go through others, once for two parts of the house.
fn clashes(all: &[Solid]) -> Vec<Issue> {
    let mut out: BTreeMap<(String, String), (f64, String, String)> = BTreeMap::new();
    for t in through(all, BY_HAND) {
        let (a, b) = (&all[t.a], &all[t.b]);
        let key = (a.set.part().to_string(), b.set.part().to_string());
        let had = out.entry(key).or_insert((0.0, a.id(), b.id()));
        if t.deep > had.0 {
            *had = (t.deep, a.id(), b.id());
        }
    }
    let of = |(deep, a, b): (f64, String, String)| {
        let text = texts().through.replace("{other}", &b);
        let mut issue = broken(&a, "through", &text, deep, 0.0);
        issue.ids.push(b);
        issue
    };
    out.into_values().map(of).collect()
}

/// The bars that go through what the roof has in the concrete: its studs, and the bars of the plates
/// cast in for it. Once for a part of the house, where they go the deepest.
fn studs(f: &RoofFrame, all: &[Solid]) -> Vec<Issue> {
    let around = |line: &[P3], half: f64| -> [P3; 2] {
        let of = |k: usize| line.iter().map(move |p| p[k]);
        let low = [0, 1, 2].map(|k| of(k).fold(f64::INFINITY, f64::min) - half);
        let high = [0, 1, 2].map(|k| of(k).fold(f64::NEG_INFINITY, f64::max) + half);
        [low, high]
    };
    let boxes: Vec<[P3; 2]> = all.iter().map(|s| around(&s.line, s.half)).collect();
    let mut out: BTreeMap<String, (f64, String, P3)> = BTreeMap::new();
    for set in &f.sets {
        let ribs = if set.kind == SetKind::Plate {
            RIBS
        } else {
            1.0
        };
        for cast in set.in_concrete() {
            let half = cast.d_mm / 2.0 * ribs;
            let own = around(&cast.line, half);
            for (s, of) in all.iter().zip(&boxes) {
                if (0..3).any(|k| own[1][k] < of[0][k] || of[1][k] < own[0][k]) {
                    continue;
                }
                let near = cast.line.windows(2).flat_map(|p| {
                    let bar = s.line.windows(2);
                    bar.map(move |q| between([p[0], p[1]], [q[0], q[1]]))
                });
                let deep = half + s.half - near.fold(f64::INFINITY, f64::min);
                let had = out.get(s.set.part()).map_or(BY_HAND, |h| h.0);
                if deep > had {
                    out.insert(s.set.part().to_string(), (deep, s.id(), cast.line[0]));
                }
            }
        }
    }
    let of = |(deep, id, at): (f64, String, P3)| {
        let [x, y] = [at[0], at[1]].map(f64::round);
        let text = texts().stud.replace("{at}", &format!("{x}; {y}"));
        broken(&id, "stud", &text, deep, 0.0).with_data("at_mm", serde_json::json!([x, y]))
    };
    out.into_values().map(of).collect()
}

/// The bars that go too near to others, once for two parts of the house.
fn beside(j: &Judge, all: &[Solid]) -> Vec<Issue> {
    let mut out: BTreeMap<(String, String), (f64, Issue)> = BTreeMap::new();
    for (a, b, has, needs) in tight(&j.details().gap, all) {
        let (a, b) = (&all[a], &all[b]);
        let less = needs - has;
        if less <= BY_HAND {
            continue;
        }
        let key = (a.set.part().to_string(), b.set.part().to_string());
        if out.get(&key).is_some_and(|had| had.0 >= less) {
            continue;
        }
        let mut issue = broken(&a.id(), "gap", &texts().gap, has.max(0.0), needs);
        issue.ids.push(b.id());
        out.insert(key, (less, issue));
    }
    out.into_values().map(|v| v.1).collect()
}

/// The parts that have the mark of another one and other bars than that: a builder ties all that
/// have one mark alike.
fn marks(d: &Design, r: &Rebar) -> Vec<Issue> {
    let mut tied: BTreeMap<&str, BTreeMap<(Role, u32), usize>> = BTreeMap::new();
    for s in &r.sets {
        let of = tied.entry(s.part()).or_default();
        *of.entry((s.role, s.pos)).or_default() += s.places_mm.len();
    }
    let lines = |grade: bool| {
        let own = d.lines.iter().map(|l| {
            let ids: Vec<&str> = l.spans.iter().map(|s| s.id.as_str()).collect();
            (l.mark, ids)
        });
        let own = own.filter(move |(_, ids)| ids.iter().any(|i| i.starts_with("ftg")) == grade);
        own.collect::<Vec<_>>()
    };
    let sorts: [Vec<(u32, Vec<&str>)>; 6] = [
        lines(true),
        lines(false),
        d.columns
            .iter()
            .map(|c| (c.mark, vec![c.id.as_str()]))
            .collect(),
        d.caps
            .iter()
            .map(|c| (c.mark, vec![c.id.as_str()]))
            .collect(),
        d.flights
            .iter()
            .map(|f| (f.mark, vec![f.id.as_str()]))
            .collect(),
        d.parapets
            .iter()
            .map(|w| (w.mark, vec![w.id.as_str()]))
            .collect(),
    ];
    let mut out = Vec::new();
    for all in sorts {
        let mut first: BTreeMap<u32, Vec<&str>> = BTreeMap::new();
        for (mark, ids) in all {
            let had = first.entry(mark).or_insert_with(|| ids.clone());
            let mut both = had.iter().zip(&ids);
            if had.len() != ids.len() || both.any(|(a, b)| tied.get(a) != tied.get(b)) {
                let text = texts().mark.replace("{other}", had[0]);
                let mut issue = broken(ids[0], "mark", &text, 0.0, 0.0);
                issue.ids.push(had[0].to_string());
                out.push(issue);
            }
        }
    }
    out
}

fn issues(ctx: &CheckCtx, d: &Design, r: &Rebar) -> Vec<Issue> {
    let Some(j) = judge(ctx, d) else {
        // The check `design` says that the design is stale.
        return Vec::new();
    };
    if content_hash(d).ok().as_ref() != Some(&r.design) {
        return vec![Issue::new(Code::StaleDesign, Vec::new(), &[])];
    }
    let mut out = list(r);
    out.extend(marks(d, r));
    let all = solids(r);
    out.extend(bends(&j, r));
    out.extend(outside(&j, &all));
    out.extend(clashes(&all));
    out.extend(ctx.rafters.iter().flat_map(|f| studs(f, &all)));
    out.extend(beside(&j, &all));
    let roof = Lifted::of(ctx);
    out.extend(cages::cages(&j, &all, ctx.forces, roof.as_ref()));
    out.extend(nets::nets(&j, &all));
    out.extend(flanks::flanks(&j, &all));
    out.extend(posts::posts(&j, &all));
    out.extend(parapets::parapets(&j, &all));
    out
}

pub struct BarsCheck;

impl Check for BarsCheck {
    fn id(&self) -> &'static str {
        BARS
    }

    fn scope(&self) -> Scope {
        Scope::Design
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::DetailingViolation, Code::StaleDesign]
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        let s = &ctx.model.structure;
        match s.columns.is_empty() && s.beams.is_empty() {
            true => Some(NO_FRAME),
            false => (ctx.design.is_none() || ctx.rebar.is_none()).then_some(NO_DESIGN),
        }
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let mut stats = BTreeMap::new();
        let mut all = Vec::new();
        if let Some((d, r)) = ctx.design.zip(ctx.rebar) {
            all = issues(ctx, d, r);
            let bars: usize = r.sets.iter().map(|s| s.places_mm.len()).sum();
            stats.insert("bars".to_string(), bars as f64);
        }
        CheckReport {
            check: BARS,
            scope: Scope::Design,
            model_hash: ctx.model.model_hash().ok(),
            issues: all,
            stats,
        }
    }
}
