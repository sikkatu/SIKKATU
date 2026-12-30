// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the cages of a house hold when they are finished (PR 5.3), a part of the check `bars`
//! ([`crate::bars`]).
//!
//! A section is cut through a cage where it stands, and each bar in it counts for as much of its
//! strength as the concrete on both sides of the section holds (10.3.25 of the code): nothing
//! at its end, all of it as far from its end as it is to be anchored. So one way of reckoning
//! judges all at once: how far bars go into the supports, where they are cut off, how they are
//! lapped.
//!
//! * A beam is cut along leaning cracks as well as straight across (8.1.35): the bars at the
//!   foot of a crack, with the stirrups it crosses, take the moment at its other end.
//! * A column is cut at its foot, at its head and wherever its bars are lapped.
//! * A slab is cut in strips ([`crate::slabs`]), and the laps of its nets are measured.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use sikkatu_model::design::{CapBars, ColumnBars, LineBars, PlateBars};
use sikkatu_model::rebar::{BarShape, Role};
use sikkatu_model::results::Forces;
use sikkatu_model::{FootingKind, GrdId, Issue, Node};
use sikkatu_norms::details::Anchor;
use sikkatu_norms::ends::Ends;

use crate::bars::{dot, on, sub, Solid, P3, RIBS};
use crate::design::{area, bent, broken, places, texts, Judge, Lifted, Places, Rod, APART};
use crate::slabs;

/// By how much more than a step two stirrups may be apart, for one of them to pass a bar: between
/// the supports of a beam or a column, and where beams meet at a column or a flight has its bars,
/// mm.
const MOVED: f64 = 25.0;
const ASIDE: f64 = 50.0;
/// Lengths are written with so little left out, mm.
const WRITTEN: f64 = 1.5;
/// Where the bars of beams leave a stirrup of a column no other place it is so far from its own,
/// mm: less than half of what a builder may be off (SP 70, table 5.10).
const PLACED: f64 = 10.0;
/// The bars of a beam end no farther than this from the far side of its last support, mm.
const FAR_SIDE: f64 = 120.0;
/// The first stirrup of a beam is nearer to the face than this part of a step.
const FIRST: f64 = 0.85;
/// The bars of a basket turn up no lower than so much under what the design says, mm.
const LOWER: f64 = 100.0;

/// A bar with how long it is up to each of its places.
struct Rope<'s, 'a> {
    solid: &'s Solid<'a>,
    sums: Vec<f64>,
    turned: [bool; 2],
    /// How far it goes on for concrete to hold all of it.
    whole: f64,
}

/// A bar in a section: where, how much of it counts, its area and its number.
#[derive(Clone, Copy)]
struct Cross {
    at: P3,
    share: f64,
    d: i64,
    rope: usize,
}

/// How much of its strength a bar has `l` from its end (10.3.25); nothing nearer to it than a
/// bar is let to end in a support (10.3.27).
fn held(a: &Anchor, l: f64, d: f64, whole: f64, turned: bool) -> f64 {
    let k = if turned { a.helped } else { 1.0 };
    match l + WRITTEN < a.end_bars * d {
        true => 0.0,
        false => ((l + WRITTEN) / (k * a.pulled * whole)).min(1.0),
    }
}

impl<'s, 'a> Rope<'s, 'a> {
    fn new(solid: &'s Solid<'a>, whole: f64) -> Rope<'s, 'a> {
        let mut sums = vec![0.0];
        for w in solid.line.windows(2) {
            let v = sub(w[1], w[0]);
            sums.push(sums[sums.len() - 1] + dot(v, v).sqrt());
        }
        // Whether its first corner and its last are sharp ones.
        let axis: Vec<P3> = solid
            .position
            .axis_mm
            .iter()
            .map(|p| p.map(|v| v.0))
            .collect();
        let sharp = |w: &[P3]| {
            let (u, v) = (sub(w[1], w[0]), sub(w[2], w[1]));
            dot(u, v) < 0.5 * (dot(u, u) * dot(v, v)).sqrt()
        };
        let n = axis.len();
        let turned = match n > 2 {
            true => [sharp(&axis[..3]), sharp(&axis[n - 3..])],
            false => [false; 2],
        };
        Rope {
            solid,
            sums,
            turned,
            whole,
        }
    }

    /// Where it goes through the plane where the coordinate `k` is `at`, along `k` rather than
    /// across, and how much of it counts there.
    fn cross(&self, a: &Anchor, k: usize, at: f64) -> Option<(P3, f64)> {
        let line = &self.solid.line;
        let last = self.sums[self.sums.len() - 1];
        for (i, w) in line.windows(2).enumerate() {
            let (p, q) = (w[0][k], w[1][k]);
            let long = self.sums[i + 1] - self.sums[i];
            if (p.min(q)..=p.max(q)).contains(&at) && (q - p).abs() > 0.7 * long {
                let t = (at - p) / (q - p);
                let from = self.sums[i] + t * long;
                let d = self.solid.position.d_mm as f64;
                let share = held(a, from, d, self.whole, self.turned[0]).min(held(
                    a,
                    last - from,
                    d,
                    self.whole,
                    self.turned[1],
                ));
                return Some((on(w[0], w[1], t), share));
            }
        }
        None
    }

    /// How long it is from the plane where the coordinate `k` is `at` to its end below, or to
    /// the one above.
    fn past(&self, k: usize, at: f64, up: bool) -> Option<f64> {
        let line = self.solid.line.windows(2).enumerate();
        for (i, w) in line {
            let (p, q) = (w[0][k], w[1][k]);
            if (p.min(q)..=p.max(q)).contains(&at) && (q - p).abs() > 1e-6 {
                let from = self.sums[i];
                let from = from + (at - p) / (q - p) * (self.sums[i + 1] - from);
                let rest = self.sums[self.sums.len() - 1] - from;
                return Some(if up == (q > p) { rest } else { from });
            }
        }
        None
    }

    /// From where to where it goes along the coordinate `k`.
    fn reach(&self, k: usize) -> [f64; 2] {
        let of = self.solid.line.iter().map(|p| p[k]);
        [
            of.clone().fold(f64::INFINITY, f64::min),
            of.fold(f64::NEG_INFINITY, f64::max),
        ]
    }

    fn thick(&self) -> f64 {
        RIBS * self.solid.position.d_mm as f64
    }
}

/// The bars in a section; two that are lapped there count for one.
fn section(ropes: &[Rope], a: &Anchor, k: usize, at: f64) -> Vec<Cross> {
    let mut all: Vec<Cross> = Vec::new();
    for (n, r) in ropes.iter().enumerate() {
        let Some((p, share)) = r.cross(a, k, at) else {
            continue;
        };
        let d = r.solid.position.d_mm;
        let beside = all.iter_mut().find(|c| {
            let v = sub(c.at, p);
            c.d == d && dot(v, v).sqrt() < r.thick() + 3.0 && (c.share < 1.0 || share < 1.0)
        });
        match beside {
            Some(c) => c.share = (c.share + share).min(1.0),
            None => all.push(Cross {
                at: p,
                share,
                d,
                rope: n,
            }),
        }
    }
    all
}

/// A beam of a line where it is.
struct Span<'a> {
    id: &'a str,
    from: f64,
    to: f64,
    size: [f64; 2],
    concrete: &'a str,
}

struct Line<'a> {
    bars: &'a LineBars,
    /// The coordinate it goes along, and where it is across that.
    along: usize,
    across: f64,
    top: f64,
    spans: Vec<Span<'a>>,
}

fn lines<'a>(j: &'a Judge) -> Vec<Line<'a>> {
    let p = j.model;
    let axis = |id: &GrdId| {
        let g = p.grid.iter().find(|g| &g.id == id);
        g.map_or(0.0, |g| g.pos_mm.0 as f64)
    };
    let of = |bars: &'a LineBars| -> Option<Line<'a>> {
        let mut out: Option<Line> = None;
        for s in &bars.spans {
            let beam = p.structure.beams.iter().find(|b| b.id.as_str() == s.id);
            let grade = p.structure.footings.iter().find(|f| f.id.as_str() == s.id);
            let (a, b, section, material, top): (&Node, &Node, _, _, _) = match (beam, grade) {
                (Some(b), _) => {
                    let level = p.levels.iter().find(|l| l.id == b.level)?;
                    (&b.a, &b.b, &b.section, &b.material, b.top(level).0)
                }
                (_, Some(f)) => (
                    f.a.as_ref()?,
                    f.b.as_ref()?,
                    f.section.as_ref()?,
                    &f.material,
                    f.top_z_mm.0,
                ),
                _ => return None,
            };
            let (a, b) = ([axis(&a.x), axis(&a.y)], [axis(&b.x), axis(&b.y)]);
            let along = usize::from(!bars.along_x);
            let line = out.get_or_insert(Line {
                bars,
                along,
                across: a[1 - along],
                top: top as f64,
                spans: Vec::new(),
            });
            line.spans.push(Span {
                id: &s.id,
                from: a[along].min(b[along]),
                to: a[along].max(b[along]),
                size: j.size(section)?,
                concrete: j.concrete(material)?,
            });
        }
        out
    };
    j.design.lines.iter().filter_map(of).collect()
}

/// What a face of a beam is asked for at its places, of all the loads and of what acts long: the
/// moment under each of the combinations, and the force that presses the beam, the least there
/// is with it.
struct Asked {
    at: Vec<f64>,
    acts: [Vec<Vec<[f64; 2]>>; 2],
}

impl Asked {
    fn new(p: &Places, top: bool) -> Asked {
        let of = |lasts: bool| {
            let acts = |all: &Vec<crate::design::Act>| -> Vec<[f64; 2]> {
                let all = all.iter().filter(|a| a.lasts == lasts);
                let of = |a: &crate::design::Act| [if top { -a.m[0] } else { a.m[1] }, a.n[0]];
                all.map(of).collect()
            };
            p.strength.iter().map(acts).collect()
        };
        Asked {
            at: p.at.clone(),
            acts: [of(false), of(true)],
        }
    }

    /// The moment at a place, less what the pressing force takes of it with the arm `arm`: it
    /// acts in the middle of the section as one more pulled bar would.
    fn read(&self, k: usize, u: f64, arm: f64) -> f64 {
        let last = self.at.len().saturating_sub(1);
        let after = self.at.iter().position(|a| *a >= u).unwrap_or(last);
        let before = if u < self.at[after] {
            after.saturating_sub(1)
        } else {
            after
        };
        let (a, b) = (self.at[before], self.at[after]);
        let t = ((u - a) / (b - a).max(1e-9)).clamp(0.0, 1.0);
        let of = |[m, n]: &[f64; 2]| m - n * arm;
        let both = self.acts[k][before].iter().zip(&self.acts[k][after]);
        let all = both.map(|(p, q)| of(p) + (of(q) - of(p)) * t);
        all.fold(0.0, f64::max)
    }
}

/// A line of beams: its sections, its laps, its stirrups.
fn line(
    j: &Judge,
    l: &Line,
    ropes: &[Rope],
    ties: &[&Solid],
    forces: &dyn Fn(&str) -> Option<Places>,
) -> Vec<Issue> {
    let t = texts();
    let r = j.details();
    let mut out = Vec::new();
    let k = l.along;
    let Some(steel) = j.norms.rebar(&j.design.steel.class) else {
        return out;
    };
    let leg = area(j.design.steel.ties.d_mm) * j.design.steel.ties.mpa.0;
    for (i, s) in l.spans.iter().enumerate() {
        let [b, h] = s.size;
        let own = &l.bars.spans[i];
        let middle = l.top - h / 2.0;
        // The bars of a face at a place along the line.
        let face = |u: f64, top: bool| -> Vec<Cross> {
            let mut all = section(ropes, &r.anchor, k, u);
            all.retain(|c| (c.at[2] > middle) == top && (c.at[1 - k] - l.across).abs() < b / 2.0);
            all
        };
        let count = |all: &[Cross], d: i64| all.iter().filter(|c| c.d == d).count() as f64;
        // As many as the design says: in the middle of the span at the bottom, over the supports
        // at the top.
        let half = (s.from + s.to) / 2.0;
        let p = forces(s.id).filter(|p| !p.free.is_empty());
        let faces = p
            .as_ref()
            .map(|p| [p.free[0][0], p.free[p.free.len() - 1][1]]);
        let [a, z] = faces.map_or([half; 2], |f| f.map(|u| s.from + u));
        for (top, u, corner, more) in [
            (false, half, l.bars.bottom_d_mm, own.more),
            (true, a, l.bars.top_d_mm, l.bars.supports[i].more),
            (true, z, l.bars.top_d_mm, l.bars.supports[i + 1].more),
        ] {
            if top && faces.is_none() {
                continue;
            }
            let here = face(u, top);
            let mut needs: BTreeMap<i64, f64> = BTreeMap::from([(corner, 2.0)]);
            if let Some(m) = more {
                *needs.entry(m.d_mm).or_default() += f64::from(m.n);
            }
            for (d, n) in needs {
                let has = count(&here, d);
                if has < n {
                    out.push(broken(s.id, "missing", &t.missing, has, n));
                }
            }
        }
        let mut at: Vec<f64> = ties
            .iter()
            .filter(|q| q.set.part() == s.id)
            .map(|q| mean(q, k))
            .collect();
        at.sort_by(f64::total_cmp);
        let Some(p) = p else { continue };
        out.extend(steps(s.id, &at, [a, z], |u| {
            let near = (u - a).min(z - u) < own.ties.zone_mm.0 + 1.0;
            (if near {
                own.ties.near_mm
            } else {
                own.ties.between_mm
            }) as f64
        }));
        // The first and the last of them stand beside the faces.
        let inside = || at.iter().filter(|u| (a..=z).contains(u));
        if let Some((first, last)) = inside().next().zip(inside().next_back()) {
            let near = own.ties.near_mm as f64;
            let (has, needs) = ((first - a).max(z - last), near / 2.0);
            // Out of the way of another bar it may stand a little farther, but not a whole step.
            if has > (needs + MOVED).max(FIRST * near) + WRITTEN {
                out.push(broken(s.id, "step", &t.step, has, needs));
            }
        }
        let Some(c) = j.norms.concrete(s.concrete) else {
            continue;
        };
        let mut worst = (1.0 + APART, 0.0);
        for top in [false, true] {
            let asked = Asked::new(&p, top);
            // Where bars begin and stop to count, and between the places of the forces.
            let mut spots: Vec<f64> = p.at.iter().map(|u| s.from + u).collect();
            let between = spots.windows(2).map(|w| (w[0] + w[1]) / 2.0);
            let between: Vec<f64> = between.collect();
            spots.extend(between);
            for rope in ropes {
                let [low, high] = rope.reach(k);
                let d = rope.solid.position.d_mm as f64;
                let far = [(r.anchor.bars * d).max(r.anchor.mm), rope.whole];
                for f in far {
                    spots.extend([low + f, high - f, low + f - 5.0, high - f + 5.0]);
                }
            }
            spots.retain(|u| (a..=z).contains(u));
            spots.sort_by(f64::total_cmp);
            spots.dedup_by(|p, q| (*p - *q).abs() < 1.0);
            for u in &spots {
                // The force of the bars of a face, and how deep it is from the pressed edge.
                let pull = |of: bool| -> [f64; 2] {
                    let here = face(*u, of);
                    let force = |c: &Cross| c.share * area(c.d) * steel.rs_mpa;
                    let all: f64 = here.iter().map(force).sum();
                    let deep = here.iter().map(|c| {
                        let deep = if top {
                            c.at[2] - l.top + h
                        } else {
                            l.top - c.at[2]
                        };
                        force(c) * deep
                    });
                    [all, deep.sum::<f64>() / all.max(1.0)]
                };
                let (own, other) = (pull(top), pull(!top));
                for lasts in [0usize, 1] {
                    let rb = c.rb_mpa
                        * if lasts == 1 {
                            j.norms.sections().long
                        } else {
                            1.0
                        };
                    let takes = both(own, other, rb * b, steel.rs_mpa / steel.es_mpa);
                    let arm = (h - own[0] / (rb * b)).max(0.0) / 2.0;
                    for i in 0..=8 {
                        let far = h * f64::from(i) / 4.0;
                        for sign in [-1.0, 1.0] {
                            let end = u + sign * far;
                            if !(a..=z).contains(&end) {
                                continue;
                            }
                            // The stirrups the crack crosses turn about its far end.
                            let (low, high) = (u.min(end), u.max(end));
                            let across = at.iter().filter(|v| (low..=high).contains(v));
                            let tied: f64 = across.map(|v| 2.0 * leg * (end - v).abs()).sum();
                            let m = asked.read(lasts, end - s.from, arm);
                            let used = m / (takes + tied).max(1.0);
                            if used > worst.0 {
                                worst = (used, *u);
                            }
                        }
                    }
                }
            }
        }
        if worst.0 > 1.0 + APART {
            out.push(short(s.id, worst.0, &[worst.1 - s.from]));
        }
    }
    let faces = |c: &Rope| c.solid.set.role;
    out.extend(laps(j, ropes, k, faces));
    out.extend(into_last(j, l, ropes, forces));
    // A bend of a stirrup always has a bar in it.
    for q in ties {
        let here = section(ropes, &r.anchor, k, mean(q, k));
        out.extend(loose(q, &here, ropes));
    }
    out
}

/// Whether the bars in the corners of a line go into its last supports as far as concrete needs to
/// hold all of them, or to their far side.
fn into_last(
    j: &Judge,
    l: &Line,
    ropes: &[Rope],
    forces: &dyn Fn(&str) -> Option<Places>,
) -> Option<Issue> {
    let k = l.along;
    let free = |s: &Span| forces(s.id).filter(|p| !p.free.is_empty()).map(|p| p.free);
    let (first, last) = (l.spans.first()?, l.spans.last()?);
    // The axis of a support and how far from it its face is.
    let begins = (first.from, free(first)?[0][0]);
    let ends = free(last)?;
    let ends = (last.to, last.to - last.from - ends[ends.len() - 1][1]);
    let mut worst: Option<(f64, f64, &str)> = None;
    for (role, d) in [
        (Role::Top, l.bars.top_d_mm),
        (Role::Bottom, l.bars.bottom_d_mm),
    ] {
        let mine = || ropes.iter().filter(|r| r.solid.set.role == role);
        let whole = mine().map(|r| r.whole).fold(0.0, f64::max);
        let holds = j.details().anchored(d as f64, whole, 1.0);
        for (end, (axis, half)) in [begins, ends].into_iter().enumerate() {
            let sign = [-1.0, 1.0][end];
            let mut past: Vec<f64> = mine()
                .map(|r| (r.reach(k)[end] - axis) * sign + half)
                .collect();
            past.sort_by(|a, b| b.total_cmp(a));
            // Of the two in the corners the shorter one.
            let has = past.get(1).copied().unwrap_or(0.0).max(0.0);
            // A thick one turns down between the bars of the beam that crosses there; on the ground
            // there is more concrete over them.
            let ground = if first.id.starts_with("ftg") {
                15.0
            } else {
                0.0
            };
            let short = FAR_SIDE + ground + 2.0 * (d as f64 - 16.0).max(0.0);
            let needs = holds.min(2.0 * half - short);
            if has < needs - WRITTEN && worst.is_none_or(|w| has - needs < w.0 - w.1) {
                worst = Some((has, needs, [first.id, last.id][end]));
            }
        }
    }
    worst.map(|(has, needs, id)| broken(id, "ends", &texts().ends, has, needs))
}

/// The moment a section takes with the bars that are pulled and those of its other face, each
/// `[force at the most, depth]`: concrete is pressed with `rb` on every millimetre of the depth,
/// and gives up at a strain of 0.0035. Bars of the other face below the pressed zone are pulled
/// as well; `yields` is the strain at which a bar has all of its strength.
fn both([own, h0]: [f64; 2], [other, near]: [f64; 2], rb: f64, yields: f64) -> f64 {
    let helps = |x: f64| {
        let strain = 0.0035 * (near * 0.8 / x.max(1.0) - 1.0);
        other * (strain / yields).clamp(0.0, 1.0)
    };
    // How high the zone is that holds all that is pulled.
    let (mut low, mut high) = (0.0, h0.max(1.0));
    for _ in 0..30 {
        let x = (low + high) / 2.0;
        (low, high) = match rb * x < own + helps(x) {
            true => (x, high),
            false => (low, x),
        };
    }
    (own * (h0 - high / 2.0) + helps(high) * (near - high / 2.0)).max(0.0)
}

/// Bars that take less than they are asked for, at a place along a part or on the plan.
fn short(id: &str, used: f64, at: &[f64]) -> Issue {
    let at: Vec<f64> = at.iter().map(|v| v.round()).collect();
    broken(id, "short", &texts().short, (100.0 / used).floor(), 100.0)
        .with_data("at_mm", serde_json::json!(at))
}

/// Where a stirrup stands along `k`.
fn mean(s: &Solid, k: usize) -> f64 {
    s.line.iter().map(|p| p[k]).sum::<f64>() / s.line.len() as f64
}

/// Whether the stirrups between two faces stand as near to each other as `step` says.
fn steps(id: &str, at: &[f64], [a, z]: [f64; 2], step: impl Fn(f64) -> f64) -> Option<Issue> {
    let mut worst: Option<(f64, f64, f64)> = None;
    let mut before = a;
    let inside = at.iter().copied().filter(|u| (a..=z).contains(u));
    for u in inside.chain([z]) {
        let needs = step(before).max(step(u));
        let more = u - before - needs - MOVED - WRITTEN;
        if more > 0.0 && worst.is_none_or(|w| more > w.0) {
            worst = Some((more, u - before, needs));
        }
        before = u;
    }
    worst.map(|(_, has, needs)| broken(id, "step", &texts().step, has, needs))
}

/// The bars that go on in place of others: for how long, and whether those beside them do so in
/// the same place.
fn laps(j: &Judge, ropes: &[Rope], k: usize, face: impl Fn(&Rope) -> Role) -> Vec<Issue> {
    let r = j.details();
    let mut out = Vec::new();
    /// Two bars beside each other, one of which goes on where the other ends.
    struct Lap {
        /// Its middle and its length.
        at: f64,
        long: f64,
        needs: f64,
        /// The bar that ends at its far end and the one that begins at its near one, and how far
        /// apart they are.
        bars: [usize; 2],
        apart: f64,
    }
    let mut all: Vec<Lap> = Vec::new();
    for (m, a) in ropes.iter().enumerate() {
        for (n, b) in ropes.iter().enumerate().skip(m + 1) {
            let d = a.solid.position.d_mm;
            if face(a) != face(b) || d != b.solid.position.d_mm {
                continue;
            }
            let ([a0, a1], [b0, b1]) = (a.reach(k), b.reach(k));
            let (low, high) = (a0.max(b0), a1.min(b1));
            let needs = r.lapped(d as f64, a.whole.max(b.whole), false);
            // Bars that go side by side for longer than that are no lap, nor are those that end
            // in one place.
            const SAME: f64 = 100.0;
            if high - low < 1.0
                || high - low > 3.0 * needs
                || (a0 >= b0 - SAME && a1 <= b1 + SAME)
                || (b0 >= a0 - SAME && b1 <= a1 + SAME)
            {
                continue;
            }
            let at = (low + high) / 2.0;
            let near = |r: &Rope| r.cross(&j.details().anchor, k, at).map(|c| c.0);
            let Some((p, q)) = near(a).zip(near(b)) else {
                continue;
            };
            let v = sub(p, q);
            let apart = dot(v, v).sqrt();
            // Farther apart than four thicknesses they do not help each other (10.3.30).
            if apart > 5.0 * a.thick() {
                continue;
            }
            all.push(Lap {
                at,
                long: high - low,
                needs,
                bars: if a1 < b1 { [m, n] } else { [n, m] },
                apart,
            });
        }
    }
    // An end is lapped with the bar nearest to it, not with those of the next corner, which in a
    // narrow beam are not far either.
    let nearest = |l: &Lap, end: usize| {
        let of = all.iter().filter(|o| o.bars[end] == l.bars[end]);
        l.apart <= of.fold(f64::INFINITY, |a, o| a.min(o.apart)) + WRITTEN
    };
    let kept: Vec<bool> = all.iter().map(|l| nearest(l, 0) || nearest(l, 1)).collect();
    let mut kept = kept.into_iter();
    all.retain(|_| kept.next() == Some(true));
    for l in all.iter().filter(|l| l.long < l.needs - WRITTEN) {
        let id = ropes[l.bars[0].min(l.bars[1])].solid.id();
        out.push(broken(&id, "lap", &texts().lap, l.long, l.needs));
    }
    // How many bars end in the laps `which` holds for: one bar is not lapped twice in one place.
    let lapped = |of: Role, which: &dyn Fn(&Lap) -> bool| {
        let own = || {
            all.iter()
                .filter(|q| face(&ropes[q.bars[0]]) == of && which(q))
        };
        let ends = |k: usize| own().map(|q| q.bars[k]).collect::<BTreeSet<_>>().len();
        ends(0).min(ends(1)) as f64
    };
    for Lap { at, long, bars, .. } in &all {
        let m = bars[0].min(bars[1]);
        let of = face(&ropes[m]);
        // The bars in the section at its middle; two that are lapped there count for one.
        let there = ropes.iter().filter(|q| {
            let [low, high] = q.reach(k);
            face(q) == of && low < *at && *at < high
        });
        let two = lapped(of, &|q| (q.at - at).abs() < 0.5 * q.long);
        let bars = there.count() as f64 - two;
        let same = lapped(of, &|q| (q.at - at).abs() < r.lap.zone * long - WRITTEN);
        // More of them have to be so much longer. Of an odd number of bars, lapped by turns in two
        // places, one more is in the one than in the other.
        let needs = r.lap.all * ropes[m].whole;
        let most = (r.lap.share * bars).ceil().max(1.0);
        if same > most && *long < needs - WRITTEN {
            let id = ropes[m].solid.id();
            out.push(broken(&id, "lap", &texts().lap, *long, needs));
            break;
        }
    }
    out
}

/// The corners of a stirrup that goes round. Its two whole sides are in the middle; the corner its
/// ends go round is where the others would meet.
pub(crate) fn corners(q: &Solid) -> Option<[P3; 4]> {
    if q.position.shape != BarShape::Ring {
        return None;
    }
    let axis = q.set.axis(q.position, q.n);
    let k = axis.len() / 2;
    let [a, b, c] = [axis[k - 1], axis[k], axis[k + 1]];
    Some([a, b, c, on(b, on(a, c, 0.5), 2.0)])
}

/// How far from a corner of a stirrup the middle of a bar `thick` in it is at the most: where bars
/// are lapped one of the two is beside it.
pub(crate) fn in_corner(q: &Solid, thick: f64) -> f64 {
    let tie = q.position.d_mm as f64;
    let r = q.position.mandrel_mm.map_or(0.0, |m| (m.0 + tie) / 2.0);
    (thick + tie) / 2.0 + r + thick + WRITTEN
}

/// A corner of a stirrup without a bar.
fn loose(q: &Solid, here: &[Cross], ropes: &[Rope]) -> Option<Issue> {
    let empty = corners(q)?.iter().any(|p| {
        !here.iter().any(|c| {
            let v = sub(c.at, *p);
            dot(v, v).sqrt() <= in_corner(q, ropes[c.rope].thick())
        })
    });
    empty.then(|| broken(&q.id(), "loose", &texts().loose, 0.0, 1.0))
}

/// The columns: their feet, heads and laps, and their stirrups.
fn columns(j: &Judge, by: &Parts, forces: &dyn Fn(&str) -> Option<Places>) -> Vec<Issue> {
    let t = texts();
    let r = j.details();
    let s = &j.model.structure;
    let mut out = Vec::new();
    for c in &j.design.columns {
        let id = c.id.as_str();
        let Some(post) = s.columns.iter().find(|q| q.id == c.id) else {
            continue;
        };
        let (Some([b, h]), Some(concrete)) = (j.size(&post.section), j.concrete(&post.material))
        else {
            continue;
        };
        let size = if post.rotation_deg == 90 {
            [h, b]
        } else {
            [b, h]
        };
        let mine = by.get(id);
        let bars = mine.iter().filter(|q| q.set.role == Role::Column);
        let bars: Vec<&Solid> = bars.copied().collect();
        // The foundation holds the feet.
        let foot = s
            .footings
            .iter()
            .find(|f| f.kind != FootingKind::GradeBeam && f.top_z_mm == post.bottom_z_mm);
        let below = foot
            .and_then(|f| j.concrete(&f.material))
            .unwrap_or(concrete);
        let whole = |d: i64| {
            let of = |c: &str| by.whole(j, c, d);
            of(concrete).max(of(below))
        };
        let ropes: Vec<Rope> = bars
            .iter()
            .map(|q| Rope::new(q, whole(q.position.d_mm)))
            .collect();
        let (low, high) = (post.bottom_z_mm.0 as f64, post.top_z_mm.0 as f64);
        let at = |z: f64| section(&ropes, &r.anchor, 2, z);
        let here = at((low + high) / 2.0);
        let has = here.iter().filter(|q| q.d == c.bars.d_mm).count() as f64;
        if has < f64::from(c.bars.n) {
            out.push(broken(id, "missing", &t.missing, has, f64::from(c.bars.n)));
        }
        let ties: Vec<&Solid> = mine
            .iter()
            .filter(|q| q.set.role == Role::ColumnTie)
            .copied()
            .collect();
        out.extend(
            ties.iter()
                .filter_map(|q| loose(q, &at(mean(q, 2)), &ropes)),
        );
        out.extend(laps(j, &ropes, 2, |_| Role::Column));
        // However little they are pulled, all of them go into the foundation as far as any bar
        // has to (10.3.25).
        if foot.is_some() {
            let deep = ropes.iter().filter_map(|q| q.past(2, low, false));
            let deep: Vec<f64> = deep.collect();
            let all = deep.len() as f64 >= f64::from(c.bars.n);
            let has = deep.into_iter().fold(f64::INFINITY, f64::min);
            let has = if all { has } else { 0.0 };
            let d = c.bars.d_mm as f64;
            let needs = r.anchored(d, whole(c.bars.d_mm), 0.0);
            if has < needs - WRITTEN {
                out.push(broken(id, "foot", &t.foot, has, needs));
            }
        }
        let mut z: Vec<f64> = ties.iter().map(|q| mean(q, 2)).collect();
        z.sort_by(f64::total_cmp);
        out.extend(all_along(j, c, &ropes, &z));
        let Some(p) = forces(id).filter(|p| !p.free.is_empty()) else {
            continue;
        };
        let side = size[0].max(size[1]);
        let lapped = |z: f64| {
            // Where the pieces of its bars end.
            let ends = ropes.iter().flat_map(|q| q.reach(2));
            let mut inner = ends.filter(|e| *e > low + 1.0 && *e < high - 300.0);
            inner.any(|e| (e - z).abs() < 1.0)
        };
        for f in &p.free {
            let [a, b] = f.map(|v| low + v);
            let all = z.iter().any(|v| (a..=b).contains(v) && lapped(*v));
            out.extend(steps(id, &z, [a, b], |u| {
                let near = all || (u - a).min(b - u) < side + 1.0;
                (if near { c.dense_mm } else { c.step_mm }) as f64
            }));
        }
        // All the cage where it is used the most, and where not all of its bars count.
        let rods = |here: &[Cross]| -> Vec<Rod> {
            let of = |q: &Cross| {
                let [x, y] = [0, 1].map(|k| q.at[k] - middle(&bars, k));
                (x, y, q.share * area(q.d))
            };
            here.iter().map(of).collect()
        };
        let edge = c.cover_mm as f64 + j.tie() + RIBS * c.bars.d_mm as f64 / 2.0;
        let all = rods(&here);
        let judged = |here: &[Cross], only: Option<usize>| {
            let of = (size, edge, concrete);
            bent(j, of, (&rods(here), &all), &p, high - low, (only, 1.0))
        };
        let mut worst = (judged(&here, None), (high - low) / 2.0);
        for (i, u) in p.at.iter().enumerate() {
            let here = at(low + u);
            let whole = here.iter().all(|q| q.share > 0.999);
            if !whole || here.len() as f64 != has {
                let used = judged(&here, Some(i));
                if used > worst.0 {
                    worst = (used, *u);
                }
            }
        }
        if worst.0 > 1.0 + APART {
            out.push(short(id, worst.0, &[worst.1]));
        }
    }
    out
}

/// Whether the stirrups of a column go on in its foundation and in the beams that meet at it, from
/// the lower ends of its bars to the upper ones.
fn all_along(j: &Judge, c: &ColumnBars, ropes: &[Rope], z: &[f64]) -> Option<Issue> {
    let n = c.bars.n as usize;
    let [mut low, mut high]: [Vec<f64>; 2] =
        [0, 1].map(|k| ropes.iter().map(|r| r.reach(2)[k]).collect());
    low.sort_by(f64::total_cmp);
    high.sort_by(|a, b| b.total_cmp(a));
    // The last of them to end, of as many as there are.
    let (low, high) = (low.get(n - 1)?, high.get(n - 1)?);
    let (dense, step) = (c.dense_mm as f64, c.step_mm as f64);
    // The bars of the beams push them aside there: as far as pressed bars may go without one.
    let r = &j.details().held;
    let most = (r.bars * c.bars.d_mm as f64).min(r.mm).max(step + MOVED);
    let (first, last) = match z {
        [first, .., last] => (first, last),
        _ => {
            return Some(broken(
                c.id.as_str(),
                "step",
                &texts().step,
                high - low,
                step,
            ))
        }
    };
    let mut worst = (0.0, 0.0, 0.0);
    let mut asks = |has: f64, needs: f64, more: f64| {
        if has - needs - more > worst.0 {
            worst = (has - needs - more, has, needs);
        }
    };
    asks(first - low, dense, MOVED);
    asks(high - last, most, PLACED);
    for w in z.windows(2) {
        asks(w[1] - w[0], most, PLACED);
    }
    let (over, has, needs) = worst;
    (over > 0.0).then(|| broken(c.id.as_str(), "step", &texts().step, has, needs))
}

/// The middle of the bars of a column along `k`.
fn middle(bars: &[&Solid], k: usize) -> f64 {
    let of = bars
        .iter()
        .flat_map(|q| q.line.iter())
        .filter(|p| p[2] > 0.0);
    let (low, high) = of.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
        (a.min(p[k]), b.max(p[k]))
    });
    (low + high) / 2.0
}

/// The bars of the parts of the house.
struct Parts<'s, 'a>(BTreeMap<&'s str, Vec<&'s Solid<'a>>>);

impl<'s, 'a> Parts<'s, 'a> {
    fn new(all: &'s [Solid<'a>]) -> Parts<'s, 'a> {
        let mut out: BTreeMap<&str, Vec<&Solid>> = BTreeMap::new();
        for s in all {
            out.entry(s.set.part()).or_default().push(s);
        }
        Parts(out)
    }

    fn get(&self, id: &str) -> &[&'s Solid<'a>] {
        self.0.get(id).map_or(&[], Vec::as_slice)
    }

    /// How far a bar goes on for a concrete to hold all of it.
    fn whole(&self, j: &Judge, concrete: &str, d: i64) -> f64 {
        let of = (
            j.norms.concrete(concrete),
            j.norms.rebar(&j.design.steel.class),
        );
        match of {
            (Some(c), Some(s)) => j
                .details()
                .whole_length(d as f64, true, s.rs_mpa, c.rbt_mpa),
            _ => f64::INFINITY,
        }
    }
}

/// The bars of the nets that lie one way at one face, as strips of the plan.
struct Strip {
    v: f64,
    u: [f64; 2],
    /// How much farther it goes past each end round its bend.
    more: [f64; 2],
    turned: [bool; 2],
    d: i64,
    whole: f64,
    /// Whether it lies between the bars of the net, one more, and not in place of one of them.
    between: bool,
    /// Of the two in the corners of a beam that goes the same way, the axis of the beam: between
    /// them its own bars lie, and not those of the net.
    beam: Option<f64>,
}

/// The nets of a plate as they are laid.
pub(crate) struct Laid {
    /// `[top][way]`.
    strips: [[Vec<Strip>; 2]; 2],
    deep: [[f64; 2]; 2],
    anchor: Anchor,
    /// The widest way between two bars where the slab was looked at, and where.
    widest: Cell<(f64, [f64; 2])>,
}

impl Laid {
    fn new(j: &Judge, by: &Parts, p: &PlateBars, beams: &[Line], z: [f64; 2]) -> Option<Laid> {
        let part = p.slabs.first()?.id.as_str();
        let whole = by.whole(j, j.concrete(material(j, part)?)?, p.d_mm);
        let mut out = Laid {
            strips: Default::default(),
            deep: [[0.0; 2]; 2],
            anchor: (*j.details().anchor).clone(),
            widest: Cell::new((0.0, [0.0; 2])),
        };
        for s in by.get(part) {
            let middle = (z[0] + z[1]) / 2.0;
            if s.set.role == Role::RoundEdge {
                out.round(s, middle, whole, p.d_mm);
                continue;
            }
            let top = match s.set.role {
                Role::NetTop | Role::MoreTop => 1,
                Role::NetBottom | Role::MoreBottom => 0,
                // Those along the edge of an opening are in place of the first ones of the net.
                Role::Edge => usize::from(s.line[0][2] > middle),
                _ => continue,
            };
            let rope = Rope::new(s, whole);
            // Its longest part lies flat.
            let flat = s.line.windows(2).enumerate();
            let flat = flat.max_by(|a, b| {
                let long = |w: &[P3]| dot(sub(w[1], w[0]), sub(w[1], w[0]));
                long(a.1).total_cmp(&long(b.1))
            })?;
            let (i, w) = flat;
            let way = usize::from((w[1][1] - w[0][1]).abs() > (w[1][0] - w[0][0]).abs());
            let last = rope.sums[rope.sums.len() - 1];
            let (mut u, mut more, mut turned) = (
                [w[0][way], w[1][way]],
                [rope.sums[i], last - rope.sums[i + 1]],
                rope.turned,
            );
            if u[0] > u[1] {
                (u, more, turned) = ([u[1], u[0]], [more[1], more[0]], [turned[1], turned[0]]);
            }
            out.strips[top][way].push(Strip {
                v: w[0][1 - way],
                u,
                more,
                turned,
                d: p.d_mm,
                whole,
                between: matches!(s.set.role, Role::MoreTop | Role::MoreBottom),
                beam: None,
            });
            if s.set.role != Role::Edge {
                let deep = if top == 1 {
                    z[1] - w[0][2]
                } else {
                    w[0][2] - z[0]
                };
                out.deep[top][way] = out.deep[top][way].max(deep);
            }
        }
        // Over a beam that goes the same way its bars are in place of those of the net.
        for l in beams.iter().filter(|l| (l.top - z[1]).abs() < 1.0) {
            for s in &l.spans {
                for (top, sign) in [(0, -1.0), (0, 1.0), (1, -1.0), (1, 1.0)] {
                    out.strips[top][l.along].push(Strip {
                        v: l.across + sign * (s.size[0] / 2.0 - 35.0),
                        u: [s.from - 200.0, s.to + 200.0],
                        more: [1e4; 2],
                        turned: [false; 2],
                        d: p.d_mm,
                        whole,
                        between: false,
                        beam: Some(l.across),
                    });
                }
            }
        }
        let sort = |s: &mut Vec<Strip>| s.sort_by(|a, b| a.v.total_cmp(&b.v));
        out.strips.iter_mut().flatten().for_each(sort);
        Some(out)
    }

    /// The two parts of a bar bent round the edge of an opening: beside the bars of the nets that
    /// end there, each held by the other one round the bend.
    fn round(&mut self, s: &Solid, middle: f64, whole: f64, d: i64) {
        let rope = Rope::new(s, whole);
        let last = rope.sums[rope.sums.len() - 1];
        for (i, w) in s.line.windows(2).enumerate() {
            let flat = sub(w[1], w[0]);
            let way = usize::from(flat[1].abs() > flat[0].abs());
            if flat[way].abs() < 0.9 * (last / s.line.len() as f64) || flat[2].abs() > 1.0 {
                continue;
            }
            let (mut u, mut more) = (
                [w[0][way], w[1][way]],
                [rope.sums[i], last - rope.sums[i + 1]],
            );
            if u[0] > u[1] {
                (u, more) = ([u[1], u[0]], [more[1], more[0]]);
            }
            self.strips[usize::from(w[0][2] > middle)][way].push(Strip {
                v: w[0][1 - way],
                u,
                more,
                turned: more.map(|m| m > 0.0),
                d,
                whole,
                between: false,
                beam: None,
            });
        }
    }

    /// From the face to the middle of the bars.
    pub fn deep(&self, top: bool, way: usize) -> f64 {
        self.deep[usize::from(top)][way]
    }

    /// The steel by the metre across the parts `across` of a section at `at`: each bar counts
    /// for the way to the next ones, and the last one before an opening, which begins at `shut`,
    /// for the way to its edge.
    pub fn steel(
        &self,
        top: bool,
        way: usize,
        at: f64,
        across: &[[f64; 2]],
        shut: [Option<f64>; 2],
    ) -> f64 {
        // Where each lies, how much of its steel is held there, and the beam it is a corner of.
        let mut bars: Vec<(f64, f64, Option<f64>)> = Vec::new();
        let mut last = false;
        for s in &self.strips[usize::from(top)][way] {
            if at < s.u[0] - 1.0 || s.u[1] + 1.0 < at {
                continue;
            }
            let d = s.d as f64;
            let end = |k: usize, l: f64| held(&self.anchor, l + s.more[k], d, s.whole, s.turned[k]);
            let share = end(0, at - s.u[0]).min(end(1, s.u[1] - at));
            let one = share * area(s.d);
            // Pieces that are lapped, and a bar round an edge beside one that ends there, are
            // one bar.
            match bars.last_mut() {
                Some(b) if s.v - b.0 < 40.0 && !last && !s.between => {
                    b.1 = (b.1 + one).min(area(s.d));
                    b.2 = b.2.or(s.beam);
                }
                _ => bars.push((s.v, one, s.beam)),
            }
            last = s.between;
        }
        let here = |b: &(f64, f64, Option<f64>)| {
            shut[0].is_none_or(|edge| edge < b.0) && shut[1].is_none_or(|edge| b.0 < edge)
        };
        if bars.iter().filter(|b| here(b)).count() > 1 {
            bars.retain(here);
        }
        if bars.len() < 2 {
            return 0.0;
        }
        let (mut sum, mut wide) = (0.0, 0.0);
        let last = bars.len() - 2;
        let mut parts = vec![0.0f64; last + 1];
        for [a, b] in across {
            for i in 0..=last {
                let ((v0, a0, _), (v1, a1, _)) = (bars[i], bars[i + 1]);
                // The first and the last reach out to the edges.
                let from = if i == 0 { f64::NEG_INFINITY } else { v0 };
                let to = if i == last { f64::INFINITY } else { v1 };
                let part = b.min(to) - a.max(from);
                if part > 0.0 {
                    parts[i] += part;
                    sum += part * (a0 + a1) / 2.0 / (v1 - v0) * 1000.0;
                }
            }
            wide += b - a;
        }
        // Between two bars there may be an opening.
        for (w, part) in bars.windows(2).zip(parts) {
            let gap = w[1].0 - w[0].0;
            let in_beam = w[0].2.is_some() && w[0].2 == w[1].2;
            if !in_beam && part > 0.95 * gap && gap > self.widest.get().0 {
                self.widest.set((gap, [at, w[0].0]));
            }
        }
        sum / wide
    }
}

/// All the cages against what the design says there is and what the analysis asks for.
pub(crate) fn cages(
    j: &Judge,
    all: &[Solid],
    forces: Option<&Forces>,
    roof: Option<&Lifted>,
) -> Vec<Issue> {
    let by = Parts::new(all);
    let ends = forces.and_then(|f| Ends::new(&j.model.loads.cases, &f.rows, j.norms));
    let of = |id: &str| -> Option<Places> {
        let bar = forces?.bars.iter().find(|b| b.id == id)?;
        Some(places(bar, ends.as_ref()?, roof))
    };
    let mut out = columns(j, &by, &of);
    let all = lines(j);
    for l in &all {
        let mine = || l.spans.iter().flat_map(|s| by.get(s.id)).copied();
        let along = |r: Role| {
            matches!(
                r,
                Role::Top | Role::Bottom | Role::OverSupport | Role::InSpan
            )
        };
        let concrete = l.spans[0].concrete;
        let ropes: Vec<Rope> = mine()
            .filter(|s| along(s.set.role))
            .map(|s| Rope::new(s, by.whole(j, concrete, s.position.d_mm)))
            .collect();
        let ties: Vec<&Solid> = mine().filter(|s| s.set.role == Role::Tie).collect();
        out.extend(line(j, l, &ropes, &ties, &of));
    }
    for p in &j.design.plates {
        let Some(first) = p.slabs.first() else {
            continue;
        };
        let Some(z) = heights(j, &first.id) else {
            continue;
        };
        let Some(laid) = Laid::new(j, &by, p, &all, z) else {
            continue;
        };
        for (id, used, at) in slabs::laid(j, p, &laid, forces.zip(ends.as_ref())) {
            if used > 1.0 + APART {
                out.push(short(&id, used, &at));
            }
        }
        let concrete = material(j, &first.id).and_then(|m| j.concrete(m));
        let whole = by.whole(j, concrete.unwrap_or_default(), p.d_mm);
        out.extend(netted(j, by.get(&first.id), whole));
        let ((has, at), step) = (laid.widest.get(), p.step_mm as f64);
        // Beside the stirrups of a beam a bar has no place: it goes to one side or to the other.
        if has > 1.5 * step + WRITTEN {
            out.push(
                broken(&first.id, "far", &texts().far, has, step)
                    .with_data("at_mm", serde_json::json!(at)),
            );
        }
    }
    out.extend(others(j, &by));
    out
}

/// The laps of the bars of a net, which go both ways at both faces.
fn netted(j: &Judge, bars: &[&Solid], whole: f64) -> Vec<Issue> {
    let nets = [
        Role::NetBottom,
        Role::MoreBottom,
        Role::NetTop,
        Role::MoreTop,
    ];
    let mut out = Vec::new();
    for (role, k) in nets.into_iter().flat_map(|r| [(r, 0), (r, 1)]) {
        // The way its longest part goes.
        let along = |s: &&&Solid| {
            let far = |k: usize| {
                let of = s.line.iter().map(|p| p[k]);
                of.clone().fold(f64::NEG_INFINITY, f64::max) - of.fold(f64::INFINITY, f64::min)
            };
            s.set.role == role && far(k) > far(1 - k)
        };
        let ropes = bars.iter().filter(along).map(|s| Rope::new(s, whole));
        let ropes: Vec<Rope> = ropes.collect();
        out.extend(laps(j, &ropes, k, |_| role));
    }
    out
}

/// What a slab or a raft is made of.
fn material<'j>(j: &'j Judge, id: &str) -> Option<&'j sikkatu_model::MatId> {
    let s = &j.model.structure;
    let slab = s
        .slabs
        .iter()
        .find(|q| q.id.as_str() == id)
        .map(|q| &q.material);
    slab.or_else(|| {
        s.footings
            .iter()
            .find(|f| f.id.as_str() == id)
            .map(|f| &f.material)
    })
}

/// The heights a slab or a raft lies between.
fn heights(j: &Judge, id: &str) -> Option<[f64; 2]> {
    let s = &j.model.structure;
    if let Some(q) = s.slabs.iter().find(|q| q.id.as_str() == id) {
        let level = j.model.levels.iter().find(|l| l.id == q.level)?;
        let top = q.top(level).0 as f64;
        return Some([top - q.thickness_mm.0 as f64, top]);
    }
    let f = s.footings.iter().find(|f| f.id.as_str() == id)?;
    let top = f.top_z_mm.0 as f64;
    Some([top - f.thickness_mm?.0 as f64, top])
}

/// The bars of a basket: evenly from side to side, and turned up at both ends as far as the design
/// says.
fn basket(c: &CapBars, mine: &[&Solid]) -> Option<Issue> {
    let (t, id) = (texts(), c.id.as_str());
    let mut low = f64::INFINITY;
    for k in [0usize, 1] {
        let mut at: Vec<f64> = Vec::new();
        for s in mine.iter().filter(|s| s.set.role == Role::Basket) {
            let line = s.set.axis(s.position, s.n);
            let [Some(a), Some(b)] = [line.first(), line.last()] else {
                continue;
            };
            if (a[k] - b[k]).abs() < (a[1 - k] - b[1 - k]).abs() {
                continue;
            }
            at.push(a[1 - k]);
            let foot = line.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
            low = low.min(a[2].min(b[2]) - foot);
        }
        at.sort_by(f64::total_cmp);
        let [first, .., last] = at[..] else {
            continue;
        };
        let even = (last - first) / (at.len() - 1) as f64;
        let widest = at.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
        if widest > 1.5 * even + WRITTEN {
            return Some(broken(id, "far", &t.far, widest, even));
        }
    }
    let up = c.up_mm as f64;
    (low < up - LOWER).then(|| broken(id, "ends", &t.ends, low, up))
}

/// Bars thinner than the design says: the stirrups and rings of a part, a basket, a parapet.
fn thin(j: &Judge, by: &Parts) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut asks = |id: &str, bars: &mut dyn Iterator<Item = &&Solid>, d: i64| {
        let least = bars.map(|s| s.position.d_mm).min();
        if let Some(has) = least.filter(|v| *v < d) {
            out.push(broken(id, "thin", &texts().thin, has as f64, d as f64));
        }
    };
    for (id, all) in &by.0 {
        let mut ties = all.iter().filter(|s| s.position.ties);
        asks(id, &mut ties, j.design.steel.ties.d_mm);
    }
    for c in &j.design.caps {
        let id = c.id.as_str();
        let mut bars = by.get(id).iter().filter(|s| s.set.role == Role::Basket);
        asks(id, &mut bars, c.d_mm);
    }
    for p in &j.design.parapets {
        let id = p.id.as_str();
        asks(id, &mut by.get(id).iter(), p.net.d_mm);
    }
    out
}

/// The caps, the flights and the floor on the ground: as many bars as the design says.
fn others(j: &Judge, by: &Parts) -> Vec<Issue> {
    let t = texts();
    let mut out = thin(j, by);
    for c in &j.design.caps {
        let id = c.id.as_str();
        let mine = by.get(id);
        // The way its bottom goes.
        let way = |s: &&&Solid| {
            let far = |k: usize| {
                let of = s.line.iter().map(|p| p[k]);
                of.clone().fold(f64::NEG_INFINITY, f64::max) - of.fold(f64::INFINITY, f64::min)
            };
            usize::from(far(1) > far(0))
        };
        for k in [0, 1] {
            let bars = mine.iter().filter(|s| s.set.role == Role::Basket);
            let has = bars.filter(|s| way(s) == k).count() as f64;
            let needs = f64::from(c.n[k]);
            if has < needs {
                out.push(broken(id, "missing", &t.missing, has, needs));
            }
        }
        out.extend(basket(c, mine));
        let rings = mine.iter().filter(|s| s.set.role == Role::BasketRing);
        let (has, needs) = (rings.count() as f64, f64::from(c.rings));
        if has < needs {
            out.push(broken(id, "missing", &t.missing, has, needs));
        }
    }
    // The bars of a set that lie in a row, no farther apart than the design says.
    let rows = |id: &str, role: Role, step: f64| -> Option<Issue> {
        let mut sets: BTreeMap<(u32, u32), Vec<f64>> = BTreeMap::new();
        for s in by.get(id).iter().filter(|s| s.set.role == role) {
            let key = (s.set.pos, s.set.first());
            sets.entry(key).or_default().push(s.set.places_mm[s.n].0);
        }
        if sets.is_empty() {
            return Some(broken(id, "missing", &t.missing, 0.0, 1.0));
        }
        let gaps = sets
            .values()
            .flat_map(|v| v.windows(2).map(|w| w[1] - w[0]));
        let most = gaps.fold(0.0f64, f64::max);
        (most > step + ASIDE + WRITTEN).then(|| broken(id, "far", &t.far, most, step))
    };
    for f in &j.design.flights {
        let step = f.step_mm.max(f.net.step_mm) as f64;
        out.extend(rows(f.id.as_str(), Role::Flight, step));
    }
    let low = j.model.levels.iter().min_by_key(|l| l.elevation_mm.0);
    if let Some((g, l)) = j.design.ground.as_ref().zip(low) {
        // A grade beam may be between two bars.
        let step = g.net.step_mm as f64 * 4.0;
        out.extend(rows(l.id.as_str(), Role::NetTop, step));
    }
    out
}
