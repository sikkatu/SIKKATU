// SPDX-License-Identifier: AGPL-3.0-or-later
//! The nets where they lie (PR 5.8), a part of the check `bars` ([`crate::bars`]): of floors,
//! terraces and rafts, of the floor on the ground and of stairs. How much they hold is reckoned
//! over a metre in [`crate::cages`]; here every place is looked at by itself. The house is cut by
//! upright planes [`EVERY`] mm apart, across the bars of each way:
//!
//! * two bars that follow one another are no farther apart than [`WIDEST`] steps of the design
//!   (`far`), the last one no farther from the edge than a step: each of two may stand a quarter
//!   of a step aside, as a builder is let to (SP 70, table 5.10);
//! * where the design has more bars there is one between each two of the net (`far`);
//! * they are as thick as the design says (`thin`) and lie as high (`place`);
//! * along an edge of an opening that no beam holds lie the bars of its own, past its corners as
//!   far as concrete needs to hold them, and round it others bent like a U, with their legs as
//!   long (`missing`, `far`, `ends`);
//! * a flight has its bars from side to side along its bottom and along the bottoms of its
//!   landings, and a net everywhere else.
//!
//! It shares no code with what laid them.

use std::collections::BTreeMap;

use sikkatu_model::design::{EdgeBars, FlightBars, GroundBars, MoreNet, PlateBars};
use sikkatu_model::rebar::Role;
use sikkatu_model::{Footing, FootingKind, GrdId, Issue, Node, Project, SecId, Xy};

use crate::bars::{Solid, P3, RIBS};
use crate::concrete::{stair, Block};
use crate::design::{broken, texts, Judge};

type P2 = [f64; 2];

/// How far apart the planes are, mm.
const EVERY: f64 = 50.0;
/// Two bars of a net are no farther apart than so many of its steps; those beside the line of a
/// beam or of a column at its end stand aside of it, and so they do so far beyond that, mm.
const WIDEST: f64 = 1.47;
const BEYOND: f64 = 600.0;
/// The last of them is no farther from an edge than so many steps.
const LAST: f64 = 0.9;
/// Where another bar lies between each two of a net, no two are farther apart than so many steps.
const HALVED: f64 = 0.96;
/// So near to an edge a bar may end: the concrete over its end and what is left of it when it is
/// cut to a round length, mm.
const RIM: f64 = 110.0;
/// The joint beside a floor on the ground, with the concrete over its bars, mm.
const JOINT: f64 = 60.0;
/// Lengths and places are written with so little left out, mm.
const WRITTEN: f64 = 1.5;
/// The bars of an edge lie no farther from it than this, and in a strip no wider than this there
/// is no room for all of them, mm.
const BESIDE: f64 = 250.0;
const NARROW: f64 = 200.0;
/// So much farther from a corner of an opening the first of those round its edge may be, mm.
const CORNER: f64 = 50.0;

/// A straight part of a bar.
struct Part<'s> {
    bar: &'s Solid<'s>,
    a: P3,
    b: P3,
}

/// A place where a bar goes through a plane: across the way of the plane, and how high.
#[derive(Clone, Copy)]
struct Hit<'s> {
    v: f64,
    z: f64,
    bar: &'s Solid<'s>,
}

/// The straight parts of bars, with sharp corners.
fn parts<'s>(bars: impl Iterator<Item = &'s Solid<'s>>) -> Vec<Part<'s>> {
    let of = |bar: &'s Solid<'s>| {
        let line = bar.set.axis(bar.position, bar.n);
        let all: Vec<Part> = line
            .windows(2)
            .map(|w| Part {
                bar,
                a: w[0],
                b: w[1],
            })
            .collect();
        all
    };
    bars.flat_map(of).collect()
}

/// Where bars go through the plane on which the coordinate `way` is `at`, along `way` more than
/// across.
fn hits<'s>(all: &[Part<'s>], way: usize, at: f64) -> Vec<Hit<'s>> {
    let mut out: Vec<Hit> = Vec::new();
    for p in all {
        let (a, b) = (p.a, p.b);
        let (low, high) = (a[way].min(b[way]), a[way].max(b[way]));
        if at < low - 1.0 || high + 1.0 < at || high - low < (a[1 - way] - b[1 - way]).abs() + 1.0 {
            continue;
        }
        let t = ((at - a[way]) / (b[way] - a[way])).clamp(0.0, 1.0);
        let of = |k: usize| a[k] + (b[k] - a[k]) * t;
        out.push(Hit {
            v: of(1 - way),
            z: of(2),
            bar: p.bar,
        });
    }
    out.sort_by(|a, b| a.v.total_cmp(&b.v));
    out
}

fn points(c: &[Xy]) -> Vec<P2> {
    c.iter().map(|q| [q.0 .0 as f64, q.1 .0 as f64]).collect()
}

/// The pieces of the line on which the coordinate `way` is `at` within a contour.
fn cut(contour: &[P2], way: usize, at: f64) -> Vec<P2> {
    let mut on: Vec<f64> = Vec::new();
    for (i, a) in contour.iter().enumerate() {
        let b = contour[(i + 1) % contour.len()];
        if (a[way] > at) != (b[way] > at) {
            let t = (at - a[way]) / (b[way] - a[way]);
            on.push(a[1 - way] + (b[1 - way] - a[1 - way]) * t);
        }
    }
    on.sort_by(f64::total_cmp);
    on.as_chunks::<2>().0.to_vec()
}

/// Pieces of a line, those that touch as one.
fn joined(mut all: Vec<P2>) -> Vec<P2> {
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<P2> = Vec::new();
    for [a, b] in all {
        match out.last_mut() {
            Some(l) if a <= l[1] + 1.0 => l[1] = l[1].max(b),
            _ => out.push([a, b]),
        }
    }
    out
}

/// What is left of pieces of a line without others.
fn without(all: Vec<P2>, others: &[P2]) -> Vec<P2> {
    let mut out = all;
    for [a, b] in others {
        let around = |p: P2| [[p[0], p[1].min(*a)], [p[0].max(*b), p[1]]];
        out = out.into_iter().flat_map(around).collect();
        out.retain(|p| p[1] - p[0] > 1.0);
    }
    out
}

/// What two sets of pieces have in common.
fn common(a: &[P2], b: &[P2]) -> Vec<P2> {
    let of = |p: &P2| {
        let p = *p;
        b.iter().map(move |q| [p[0].max(q[0]), p[1].min(q[1])])
    };
    let mut out: Vec<P2> = a.iter().flat_map(of).collect();
    out.retain(|p| p[1] - p[0] > 1.0);
    out
}

/// A beam among bars: from where to where it is across its way, and along it.
#[derive(Clone, Copy, Debug)]
struct Strip {
    across: P2,
    along: P2,
}

/// What is poured at once with nets in it.
#[derive(Clone)]
struct Mat {
    contours: Vec<Vec<P2>>,
    holes: Vec<Vec<P2>>,
    z: P2,
    /// The beams there that go along X, and those along Y.
    beams: [Vec<Strip>; 2],
    /// So far from its edges and from the beams across them the bars may end.
    rim: f64,
    /// The class of its concrete.
    concrete: Option<String>,
    /// The part of it that is looked at, where that is not all.
    within: Option<[P2; 2]>,
}

impl Mat {
    /// Where it is on the line on which the coordinate `way` is `at`.
    fn on(&self, way: usize, at: f64) -> Vec<P2> {
        let of = |c: &Vec<Vec<P2>>| -> Vec<P2> { c.iter().flat_map(|c| cut(c, way, at)).collect() };
        without(joined(of(&self.contours)), &of(&self.holes))
    }

    /// Where bars of the way `way` have to be there: no edge is near before them or behind, and
    /// no beam goes across.
    fn inside(&self, way: usize, at: f64) -> Vec<P2> {
        let [before, here, behind] = [-self.rim, 0.0, self.rim].map(|by| self.on(way, at + by));
        let all = common(&common(&before, &here), &behind);
        let across = self.beams[1 - way].iter();
        let across = across.filter(|b| b.across[0] <= at && at <= b.across[1]);
        let all = without(all, &across.map(|b| b.along).collect::<Vec<_>>());
        match self.within {
            None => all,
            // All of them go from one end of it to the other: they are counted in the middle.
            Some([low, high]) if (at - (low[way] + high[way]) / 2.0).abs() <= EVERY => {
                common(&all, &[[low[1 - way], high[1 - way]]])
            }
            Some(_) => Vec::new(),
        }
    }

    /// The edges of its openings that no beam holds: the way each goes, where it is and between
    /// which places.
    fn free_edges(&self) -> Vec<(usize, f64, P2)> {
        let mut out = Vec::new();
        for hole in &self.holes {
            for (i, a) in hole.iter().enumerate() {
                let b = hole[(i + 1) % hole.len()];
                let way = usize::from(a[0] == b[0]);
                let (v, low, high) = (a[1 - way], a[way].min(b[way]), a[way].max(b[way]));
                // A beam along it, or one whose face it is.
                let holds = |s: &Strip| {
                    let near = s.across[0] - RIM <= v && v <= s.across[1] + RIM;
                    near && s.along[0] <= low + RIM && high - RIM <= s.along[1]
                };
                // Past the edge there may be no floor: the house ends there.
                let floor = |k: f64| {
                    let on = self.on(way, (low + high) / 2.0);
                    on.iter()
                        .any(|p| p[0] <= v + k * RIM && v + k * RIM <= p[1])
                };
                if !self.beams[way].iter().any(holds) && (floor(-1.0) || floor(1.0)) {
                    out.push((way, v, [low, high]));
                }
            }
        }
        out
    }

    /// From where to where it is along `way`.
    fn long(&self, way: usize) -> P2 {
        let of = self.contours.iter().flatten().map(|p| p[way]);
        [
            of.clone().fold(f64::INFINITY, f64::min),
            of.fold(f64::NEG_INFINITY, f64::max),
        ]
    }

    /// The planes across the bars of a way.
    fn planes(&self, way: usize) -> impl Iterator<Item = f64> {
        let [low, high] = self.long(way);
        let n = ((high - low) / EVERY) as u32;
        (1..n).map(move |i| low + f64::from(i) * EVERY)
    }

    /// The widest way between two of the bars `mine` of the way `way`, how far from an edge the
    /// last of them is, and where both are on the plan. A beam that goes the same way has bars of
    /// its own.
    fn widest(&self, way: usize, mine: &[Part]) -> [(f64, P2); 2] {
        let mut out = [(0.0, [0.0; 2]); 2];
        for at in self.planes(way) {
            let there = hits(mine, way, at);
            let beams = self.beams[way].iter();
            let beams = beams.filter(|b| b.along[0] - BEYOND <= at && at <= b.along[1] + BEYOND);
            let beams: Vec<P2> = beams.map(|b| b.across).collect();
            for [low, high] in self.inside(way, at) {
                let bars = there.iter().map(|h| [h.v; 2]);
                let mut on: Vec<P2> = bars.chain(beams.iter().copied()).collect();
                on.retain(|p| low <= p[1] && p[0] <= high);
                on.sort_by(|a, b| a[0].total_cmp(&b[0]));
                let mut last = low;
                let place = |v: f64| if way == 0 { [at, v] } else { [v, at] };
                for (i, p) in on.iter().enumerate() {
                    let k = usize::from(i == 0);
                    if p[0] - last > out[k].0 {
                        out[k] = (p[0] - last, place((last + p[0]) / 2.0));
                    }
                    last = last.max(p[1]);
                }
                if high - last > out[1].0 {
                    out[1] = (high - last, place((last + high) / 2.0));
                }
            }
        }
        out
    }
}

/// What the model says of places and sizes.
struct Plan<'a>(&'a Project);

impl Plan<'_> {
    fn axis(&self, id: &GrdId) -> f64 {
        let g = self.0.grid.iter().find(|g| &g.id == id);
        g.map_or(0.0, |g| g.pos_mm.0 as f64)
    }

    fn node(&self, n: &Node) -> P2 {
        [self.axis(&n.x), self.axis(&n.y)]
    }

    fn size(&self, id: &SecId) -> P2 {
        let s = self.0.lib.sections.iter().find(|s| &s.id == id);
        s.map_or([0.0; 2], |s| [s.b_mm.0 as f64, s.h_mm.0 as f64])
    }

    /// The beams, of the frame or on the ground, that are somewhere between two heights.
    fn beams(&self, z: P2) -> [Vec<Strip>; 2] {
        let s = &self.0.structure;
        let frame = s.beams.iter().filter_map(|b| {
            let level = self.0.levels.iter().find(|l| l.id == b.level)?;
            Some((&b.a, &b.b, &b.section, b.top(level).0))
        });
        let grade = |f: &&Footing| f.kind == FootingKind::GradeBeam;
        let grade = s.footings.iter().filter(grade).filter_map(|f| {
            let ends = (f.a.as_ref()?, f.b.as_ref()?);
            Some((ends.0, ends.1, f.section.as_ref()?, f.top_z_mm.0))
        });
        let mut out = [Vec::new(), Vec::new()];
        for (a, b, section, top) in frame.chain(grade) {
            let (a, b, [wide, deep]) = (self.node(a), self.node(b), self.size(section));
            let top = top as f64;
            if top <= z[0] || z[1] <= top - deep {
                continue;
            }
            let way = usize::from(a[0] == b[0]);
            let (half, at) = (wide / 2.0, a[1 - way]);
            out[way].push(Strip {
                across: [at - half, at + half],
                along: [a[way].min(b[way]) - half, a[way].max(b[way]) + half],
            });
        }
        out
    }

    /// What the slabs of a plate, or its raft, are.
    fn mat(&self, p: &PlateBars) -> Option<Mat> {
        let s = &self.0.structure;
        let (mut contours, mut holes) = (Vec::new(), Vec::new());
        let (mut z, mut made) = (None, None);
        for used in &p.slabs {
            if let Some(q) = s.slabs.iter().find(|q| q.id.as_str() == used.id) {
                let level = self.0.levels.iter().find(|l| l.id == q.level)?;
                let top = q.top(level).0 as f64;
                z = Some([top - q.thickness_mm.0 as f64, top]);
                contours.push(points(&q.contour));
                made = Some(&q.material);
                let own = self
                    .0
                    .arch
                    .stairs
                    .iter()
                    .filter(|t| q.holes.contains(&t.id));
                holes.extend(own.map(|t| {
                    let [a, b] = [&t.rect.min, &t.rect.max].map(|q| [q.0 .0 as f64, q.1 .0 as f64]);
                    vec![a, [b[0], a[1]], b, [a[0], b[1]]]
                }));
            } else if let Some(f) = s.footings.iter().find(|f| f.id.as_str() == used.id) {
                let top = f.top_z_mm.0 as f64;
                z = Some([top - f.thickness_mm?.0 as f64, top]);
                contours.push(points(f.contour.as_ref()?));
                made = Some(&f.material);
            }
        }
        let z = z?;
        Some(Mat {
            beams: if p.raft {
                Default::default()
            } else {
                self.beams(z)
            },
            contours,
            holes,
            z,
            rim: RIM,
            within: None,
            concrete: made.and_then(|id| {
                let m = self.0.lib.materials.iter().find(|m| &m.id == id)?;
                Some(m.norm_class.clone())
            }),
        })
    }
}

/// How high the middles of the bars of a net are, by the face and the way.
fn heights(p: &PlateBars, z: P2) -> [P2; 2] {
    let thick = RIBS * p.d_mm as f64;
    let low = z[0] + p.under_mm.0 + thick / 2.0;
    let high = z[1] - p.over_mm.0 - thick / 2.0;
    // At the bottom the bars along X are the outer ones, at the top those along Y.
    [[low, low + thick], [high - thick, high]]
}

/// The bars of a part of the house, by its id.
pub(crate) type By<'s> = BTreeMap<&'s str, Vec<&'s Solid<'s>>>;

/// What is found about a part, each kind of it once: where it is the worst.
struct Found<'a> {
    id: &'a str,
    out: Vec<Issue>,
}

impl Found<'_> {
    fn say(&mut self, rule: &str, text: &str, [has, needs]: P2, at: Option<P2>) {
        let mut issue = broken(self.id, rule, text, has, needs);
        if let Some(at) = at {
            let at = at.map(f64::round);
            issue = issue.with_data("at_mm", serde_json::json!(at));
        }
        self.out.push(issue);
    }

    /// Bars thinner than these are to be.
    fn thin(&mut self, bars: &[&Solid], d: i64) {
        let least = bars.iter().map(|b| b.position.d_mm).min();
        if let Some(has) = least.filter(|v| *v < d) {
            self.say("thin", &texts().thin, [has as f64, d as f64], None);
        }
    }

    /// The gaps of a net over all of what is poured with it; the last bar is no farther from an
    /// edge than `last` steps.
    fn gaps(&mut self, m: &Mat, way: usize, mine: &[Part], (step, last): (f64, f64)) {
        let [between, edge] = m.widest(way, mine);
        for ((has, at), most) in [(between, WIDEST * step), (edge, last * step)] {
            if has > most + WRITTEN {
                self.say("far", &texts().far, [has, step], Some(at));
                return;
            }
        }
    }
}

fn plate(j: &Judge, by: &By, p: &PlateBars, out: &mut Vec<Issue>) {
    let t = texts();
    let Some(id) = p.slabs.first().map(|s| s.id.as_str()) else {
        return;
    };
    let plan = Plan(j.model);
    let Some(m) = plan.mat(p) else { return };
    let none = Vec::new();
    let all = by.get(id).unwrap_or(&none);
    let of = |roles: &[Role]| -> Vec<&Solid> {
        let mine = all.iter().filter(|s| roles.contains(&s.set.role));
        mine.copied().collect()
    };
    let mut found = Found {
        id,
        out: Vec::new(),
    };
    let step = p.step_mm as f64;
    let more = [
        [Role::NetBottom, Role::MoreBottom],
        [Role::NetTop, Role::MoreTop],
    ];
    found.thin(&of(&more.concat()), p.d_mm);
    let middle = (m.z[0] + m.z[1]) / 2.0;
    let mut off: Option<(f64, P2)> = None;
    for (face, way) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let flat = |roles: &[Role]| -> Vec<Part> {
            let mut all = parts(of(roles).into_iter());
            all.retain(|q| {
                let level = (q.a[2] - q.b[2]).abs() < 1.0;
                let goes = (q.a[way] - q.b[way]).abs() > 1.0;
                level && goes && usize::from(q.a[2] > middle) == face
            });
            all
        };
        let needs = heights(p, m.z)[face][way];
        let of_edges = [Role::Edge, Role::RoundEdge];
        for q in flat(&[&more[face][..], &of_edges].concat()) {
            let by = (q.a[2] - needs).abs();
            if by > off.map_or(WRITTEN, |o| o.0) {
                off = Some((by, [q.a[0], q.a[1]]));
            }
        }
        found.gaps(&m, way, &flat(&[more[face][0], Role::Edge]), (step, LAST));
        // Where there are more, one lies between each two of the net.
        let own = |q: &&MoreNet| (usize::from(q.top), usize::from(!q.along_x)) == (face, way);
        let both = flat(&[more[face][0], more[face][1], Role::Edge]);
        for q in p.more.iter().filter(own) {
            let [low, high] = [&q.min, &q.max].map(|v| [v.0 .0 as f64, v.1 .0 as f64]);
            let part = Mat {
                within: Some([low, high]),
                ..m.clone()
            };
            let [(has, at), _] = part.widest(way, &both);
            if has > HALVED * step + WRITTEN {
                found.say("far", &t.far, [has, step / 2.0], Some(at));
            }
        }
    }
    if let Some((by, at)) = off {
        found.say("place", &t.place, [by, 0.0], Some(at));
    }
    for (way, v, ends) in m.free_edges() {
        let mine = p.edges.iter().any(|e| {
            let (a, b) = (
                [e.a.0 .0 as f64, e.a.1 .0 as f64],
                [e.b.0 .0 as f64, e.b.1 .0 as f64],
            );
            let goes = [a[way].min(b[way]), a[way].max(b[way])];
            let same = (a[1 - way] - v).abs() < 1.0 && (b[1 - way] - v).abs() < 1.0;
            same && goes[0] <= ends[0] + RIM && ends[1] - RIM <= goes[1]
        });
        if !mine {
            let middle = (ends[0] + ends[1]) / 2.0;
            let at = if way == 0 { [middle, v] } else { [v, middle] };
            found.say("missing", &t.missing, [0.0, 4.0], Some(at));
        }
    }
    for e in &p.edges {
        rim(
            j,
            &m,
            e,
            &of(&[Role::Edge]),
            &of(&[Role::RoundEdge]),
            step,
            &mut found,
        );
    }
    out.extend(found.out);
}

/// The bars of an edge of an opening that no beam holds.
fn rim(
    j: &Judge,
    m: &Mat,
    e: &EdgeBars,
    along: &[&Solid],
    round: &[&Solid],
    step: f64,
    found: &mut Found,
) {
    let t = texts();
    let (a, b) = (
        [e.a.0 .0 as f64, e.a.1 .0 as f64],
        [e.b.0 .0 as f64, e.b.1 .0 as f64],
    );
    let way = usize::from(a[0] == b[0]);
    let (v, ends) = (a[1 - way], [a[way].min(b[way]), a[way].max(b[way])]);
    let middle = (ends[0] + ends[1]) / 2.0;
    // Which way the concrete is.
    let solid = m.on(way, middle);
    let Some(k) = [-1.0, 1.0].into_iter().find(|k| {
        let near = v + k * 30.0;
        solid.iter().any(|p| p[0] <= near && near <= p[1])
    }) else {
        return;
    };
    let at = if way == 0 { [middle, v] } else { [v, middle] };
    let beside = |v1: f64| (0.0..=BESIDE).contains(&((v1 - v) * k));
    found.thin(along, e.along.d_mm);
    found.thin(round, e.round.d_mm);
    let along: Vec<&Solid> = along
        .iter()
        .filter(|s| {
            let mine = parts(std::iter::once(**s));
            hits(&mine, way, middle).iter().any(|h| beside(h.v))
        })
        .copied()
        .collect();
    // In a strip before a beam that goes the same way the bars of the beam are the second ones.
    let beams = m.beams[way].iter();
    let faces = beams.filter(|b| b.along[0] <= middle && middle <= b.along[1]);
    let faces = faces.map(|b| (b.across[usize::from(k < 0.0)] - v) * k);
    let narrow = faces.filter(|w| *w > 0.0).any(|w| w < NARROW);
    let n = f64::from(e.along.n);
    let (has, needs) = (along.len() as f64, if narrow { n / 2.0 } else { n });
    if has < needs {
        found.say("missing", &t.missing, [has, needs], Some(at));
    }
    // Past the corners as far as concrete holds them, or as it goes; those round it as far in.
    let steel = j.norms.rebar(&j.design.steel.class);
    let class = m.concrete.as_deref().and_then(|c| j.norms.concrete(c));
    if let (Some(steel), Some(c)) = (steel, class) {
        let r = j.details();
        let holds = |d: i64| {
            let d = d as f64;
            r.anchored(d, r.whole_length(d, true, steel.rs_mpa, c.rbt_mpa), 1.0)
        };
        let on = holds(e.along.d_mm);
        let into = |s: &&Solid| {
            let line = s.set.axis(s.position, s.n);
            let u = line.iter().map(|p| p[way]).sum::<f64>() / line.len() as f64;
            let legs = [line.first()?, line.last()?].map(|p| (p[1 - way] - v) * k);
            let mine = ends[0] <= u && u <= ends[1] && legs.iter().all(|l| l.abs() < 2.0 * on);
            mine.then_some(legs[0].min(legs[1]))
        };
        // Before a beam that goes the same way they reach to the far side of that and no farther.
        const FAR: f64 = 45.0;
        let far = m.beams[way].iter();
        let far = far.filter(|b| b.along[0] <= middle && middle <= b.along[1]);
        let far = far.filter(|b| (b.across[usize::from(k < 0.0)] - v) * k > 0.0);
        let room = far.map(|b| (b.across[usize::from(k > 0.0)] - v) * k - FAR);
        let has = round.iter().filter_map(into).fold(f64::INFINITY, f64::min);
        let needs = room.fold(holds(e.round.d_mm), f64::min);
        if has < needs - WRITTEN {
            found.say("ends", &t.ends, [has.max(0.0), needs], Some(at));
            return;
        }
        for s in &along {
            let line = s.set.axis(s.position, s.n);
            let of = line.iter().map(|p| p[way]);
            let low = of.clone().fold(f64::INFINITY, f64::min);
            let high = of.fold(f64::NEG_INFINITY, f64::max);
            let there = m.on(1 - way, line[0][1 - way]).into_iter();
            let there = there.filter(|p| p[0] <= middle && middle <= p[1]);
            let goes = there.fold([middle; 2], |_, p| p);
            for (past, room) in [
                (ends[0] - low, ends[0] - goes[0] - RIM),
                (high - ends[1], goes[1] - ends[1] - RIM),
            ] {
                let needs = on.min(room.max(0.0));
                if past < 0.95 * needs - WRITTEN {
                    found.say("ends", &t.ends, [past.max(0.0), needs], Some(at));
                    return;
                }
            }
        }
    }
    // Those round it, one beside each bar of the nets that ends there.
    let bent = parts(round.iter().copied());
    let near = hits(&bent, 1 - way, v + k * RIM.min(BESIDE));
    for high in [false, true] {
        let mid = (m.z[0] + m.z[1]) / 2.0;
        let mut on: Vec<f64> = near
            .iter()
            .filter(|h| (h.z > mid) == high && ends[0] <= h.v && h.v <= ends[1])
            .map(|h| h.v)
            .collect();
        on.insert(0, ends[0]);
        on.push(ends[1]);
        on.sort_by(f64::total_cmp);
        // At a corner lie the bars of the other edge.
        let last = on.len() - 1;
        let more = |i: usize| if i == 0 || i == last { CORNER } else { 0.0 };
        let gaps = on.windows(2).enumerate();
        let gaps = gaps.map(|(i, w)| w[1] - w[0] - more(i).max(more(i + 1)));
        let wide = gaps.fold(0.0, f64::max);
        if wide > WIDEST * step + WRITTEN {
            found.say("far", &t.far, [wide, step], Some(at));
            return;
        }
        let (has, needs) = ((on.len() - 2) as f64, f64::from(e.round.n));
        if has < needs {
            found.say("missing", &t.missing, [has, needs], Some(at));
            return;
        }
    }
}

/// The floor on the ground: its net goes from one beam to the next.
fn ground(j: &Judge, by: &By, g: &GroundBars, out: &mut Vec<Issue>) {
    /// So far from the beams its bars may end, and so far from what stands in it, mm.
    const ENDS: f64 = 150.0;
    const ROUND: f64 = 65.0;
    let p = j.model;
    let Some(low) = p.levels.iter().min_by_key(|l| l.elevation_mm.0) else {
        return;
    };
    let id = low.id.as_str();
    let top = low.elevation_mm.0 as f64;
    let z = [top - g.thickness_mm as f64, top];
    let plan = Plan(p);
    let rooms = p.arch.spaces.iter().filter(|r| r.level == low.id);
    let mut holes: Vec<Vec<P2>> = Vec::new();
    let mut stands = |low: P2, high: P2, more: f64| {
        let ([x0, y0], [x1, y1]) = (low.map(|v| v - more), high.map(|v| v + more));
        holes.push(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
    };
    for (way, beams) in plan.beams(z).iter().enumerate() {
        for b in beams {
            let at = |u: f64, v: f64| if way == 0 { [u, v] } else { [v, u] };
            stands(
                at(b.along[0], b.across[0]),
                at(b.along[1], b.across[1]),
                0.0,
            );
        }
    }
    for c in &p.structure.columns {
        let (at, [b, h]) = (plan.node(&c.node), plan.size(&c.section));
        let half = if c.rotation_deg == 90 { [h, b] } else { [b, h] }.map(|v| v / 2.0);
        let of = |k: f64| [0, 1].map(|i| at[i] + k * half[i]);
        stands(of(-1.0), of(1.0), ROUND);
    }
    for q in p
        .arch
        .stairs
        .iter()
        .filter_map(|s| sikkatu_model::landing::posts(p, s))
        .flatten()
    {
        let r = &q.rect;
        let ([x0, y0], [x1, y1]) = (
            [r.x0, r.y0].map(|v| v as f64),
            [r.x1, r.y1].map(|v| v as f64),
        );
        stands([x0, y0], [x1, y1], ROUND);
    }
    let m = Mat {
        contours: rooms.map(|r| points(&r.contour)).collect(),
        holes,
        z,
        beams: Default::default(),
        rim: ENDS,
        concrete: None,
        within: None,
    };
    let none = Vec::new();
    let mine = by.get(id).unwrap_or(&none);
    let mut found = Found {
        id,
        out: Vec::new(),
    };
    found.thin(mine, g.net.d_mm);
    for way in [0, 1] {
        let mut flat = parts(mine.iter().copied());
        flat.retain(|q| (q.a[way] - q.b[way]).abs() > 1.0);
        let deep = |q: &Part| z[1] - q.a[2] - RIBS * q.bar.position.d_mm as f64 / 2.0;
        let least = flat.iter().map(deep).fold(f64::INFINITY, f64::min);
        let most = flat.iter().map(deep).fold(f64::NEG_INFINITY, f64::max);
        let over = g.over_mm as f64;
        if least < over - WRITTEN || most > over + RIBS * g.net.d_mm as f64 + WRITTEN {
            let by = (over - least).max(most - over - RIBS * g.net.d_mm as f64);
            found.say("place", &texts().place, [by, 0.0], None);
        }
        // One that would come into the joint beside a beam is not there.
        let step = g.net.step_mm as f64;
        found.gaps(&m, way, &flat, (step, 1.0 + JOINT / step));
    }
    out.extend(found.out);
}

/// A stair: its flights are plates that lean, with the bars that carry along their bottom and a net
/// for the rest; its landings lie flat, with the same bars. Where a flight goes up into a landing
/// its last step stands on the edge of this one, so the bars along the top come to lie at the top
/// of the landing a step farther in.
fn stairs(j: &Judge, by: &By, f: &FlightBars, out: &mut Vec<Issue>) {
    /// How much farther than that the top of a landing is looked at, and how far over the floor a
    /// flight stands on the first bar across it may be, mm.
    const ROUND: f64 = 50.0;
    const FOOT: f64 = 50.0;
    /// How much deeper than they need the bars at the bottom and at the top of a flight may lie to
    /// pass those of a beam, mm.
    const BOTTOM: f64 = 5.0;
    const TOP: f64 = 20.0;
    /// The outer bars of its net are no farther than so many steps from its sides, and those across
    /// it from its ends.
    const SIDE: f64 = 0.8;
    const END: f64 = 1.1;
    let (p, id) = (j.model, f.id.as_str());
    let Some(s) = p.arch.stairs.iter().find(|s| s.id == f.id) else {
        return;
    };
    let [low, high] = [&s.from, &s.to].map(|id| {
        let l = p.levels.iter().find(|l| &l.id == id);
        l.map_or(0.0, |l| l.elevation_mm.0 as f64)
    });
    let (own, net) = (f.step_mm as f64, f.net.step_mm as f64);
    let tread = s.tread_mm.0 as f64;
    // From end to end its bars keep off the stirrups of a beam that goes the same way beside it.
    let beams = Plan(p).beams([low, high]);
    let none = Vec::new();
    let mine = by.get(id).unwrap_or(&none);
    let of = |roles: &[Role]| -> Vec<Part> {
        let bars = mine.iter().filter(|b| roles.contains(&b.set.role));
        parts(bars.copied())
    };
    let (along, across) = (of(&[Role::Flight]), of(&[Role::FlightAcross]));
    let mut found = Found {
        id,
        out: Vec::new(),
    };
    // The widest way between bars for what it may be, and those thinner than they are to be.
    let mut wide: Option<(f64, f64, f64, P2)> = None;
    let mut thin: Option<[f64; 2]> = None;
    let mut row = |on: &[(P2, i64)], [a, z]: P2, (d, step, ends): (i64, f64, f64), at: P2| {
        // For what it may be the widest way between those no thinner than this is so wide.
        let widest = |least: i64| {
            let mut all: Vec<P2> = on.iter().filter(|b| b.1 >= least).map(|b| b.0).collect();
            all.retain(|v| a <= v[1] && v[0] <= z);
            all.sort_by(|p, q| p[0].total_cmp(&q[0]));
            let last = all.len();
            let (mut before, mut worst) = (a, (0.0, 0.0));
            for (i, v) in all.into_iter().chain([[z, z]]).enumerate() {
                let most = if i == 0 || i == last {
                    ends
                } else {
                    WIDEST * step
                };
                let has = v[0] - before;
                if has > most + WRITTEN && has / most > worst.0 {
                    worst = (has / most, has);
                }
                before = before.max(v[1]);
            }
            worst
        };
        let (all, thick) = (widest(0), widest(d));
        if all.0 == 0.0 && thick.0 > 0.0 {
            let has = on.iter().map(|b| b.1).min().unwrap_or(0);
            thin.get_or_insert([has as f64, d as f64]);
        }
        if all.0 > wide.map_or(0.0, |w| w.0) {
            wide = Some((all.0, all.1, step, at));
        }
    };
    let whole = |h: &Hit| ([h.v; 2], h.bar.position.d_mm);
    // How much deeper or nearer to a face than they may the bars of the flights lie.
    let mut off = 0.0f64;
    let mut asks = |deeper: f64, more: f64| {
        if deeper < -WRITTEN || deeper > more + WRITTEN {
            off = off.max(deeper.abs());
        }
    };
    let bars = (f.d_mm, own, own.max(RIM));
    let nets = (f.net.d_mm, net, SIDE * net);
    // The flights: the way each goes, where it goes up into a landing, and its two sides.
    let mut into: Vec<(usize, f64, P2)> = Vec::new();
    let mut flat: Vec<([P2; 2], P2)> = Vec::new();
    for b in stair(p, s) {
        let (from, way, w, contour) = match b {
            Block::Slope {
                from,
                along,
                wide,
                contour,
            } => (from, along, wide, contour),
            Block::Plan { contour, z, .. } => {
                let of = |k: usize| {
                    let of = contour.iter().map(|p| p[k]);
                    let low = of.clone().fold(f64::INFINITY, f64::min);
                    [low, of.fold(f64::NEG_INFINITY, f64::max)]
                };
                flat.push(([of(0), of(1)], z));
                continue;
            }
        };
        let k = usize::from(way[1] != 0.0);
        let side = from[1 - k] + if k == 0 { way[0] * w } else { -way[1] * w };
        let sides = [from[1 - k].min(side), from[1 - k].max(side)];
        let up = (contour[1][1] - contour[0][1]) / contour[1][0];
        let longer = (1.0 + up * up).sqrt();
        let end = contour[1][0] - tread;
        into.push((k, from[k] + way[k] * end, sides));
        let middle = |u: f64| cut(&contour, 0, u).first().map(|z| (z[0] + z[1]) / 2.0);
        let place = |u: f64, v: f64| {
            let u = from[k] + way[k] * u;
            if k == 0 {
                [u, v]
            } else {
                [v, u]
            }
        };
        let waist = contour[0][1] - contour[contour.len() - 1][1];
        // The bars along it, at places along it.
        let mut u = RIM;
        while u <= end - RIM {
            let at = from[k] + way[k] * u;
            let there = hits(&along, k, at);
            let beside = beams[k]
                .iter()
                .filter(|b| b.along[0] <= at && at <= b.along[1]);
            let beside: Vec<(P2, i64)> = beside.map(|b| (b.across, i64::MAX)).collect();
            if let Some(mid) = middle(u) {
                for (top, what) in [(false, bars), (true, nets)] {
                    let on = there.iter().filter(|h| (h.z > mid) == top).map(whole);
                    let on: Vec<(P2, i64)> = on.chain(beside.iter().copied()).collect();
                    row(&on, sides, what, place(u, sides[0]));
                }
            }
            u += EVERY;
        }
        // How deep they lie in its middle, square to its faces.
        let (at, near) = (from[k] + way[k] * end / 2.0, contour[0][1] + up * end / 2.0);
        let own = |h: &Hit| sides[0] < h.v && h.v < sides[1];
        for h in hits(&along, k, at).into_iter().filter(own) {
            let d = RIBS * h.bar.position.d_mm as f64;
            let over = (near - h.z) / longer;
            let under = waist / longer - over;
            let (has, more) = if over < under {
                (over, TOP)
            } else {
                (under, BOTTOM)
            };
            asks(has - f.cover_mm as f64 - d / 2.0, more);
        }
        // Those across it, at places of its width; at its foot they are over the floor.
        for part in [0.25, 0.5, 0.75] {
            let v = sides[0] + w * part;
            let there = hits(&across, 1 - k, v);
            for top in [false, true] {
                let on = there.iter().filter_map(|h| {
                    let u = (h.v - from[k]) * way[k];
                    let mine = middle(u).is_some_and(|mid| (h.z > mid) == top);
                    mine.then_some(([u * longer; 2], h.bar.position.d_mm))
                });
                let on: Vec<(P2, i64)> = on.collect();
                let foot = match contour[0][1] <= low + 1.0 {
                    true => (if top { FOOT } else { waist + FOOT }) / up,
                    false => 0.0,
                };
                let ends = [foot * longer, end * longer];
                let nets = (nets.0, net, END * net);
                row(&on, ends, nets, place(end / 2.0, v));
            }
        }
    }
    // The landings: flat, not narrower than a flight, and as thick.
    let waist = sikkatu_model::catalog::STAIR_WAIST_MM as f64;
    let all = of(&[Role::Flight, Role::FlightAcross, Role::Edge]);
    for (size, z) in flat {
        let least = size[0][1] - size[0][0].max(0.0);
        let least = least.min(size[1][1] - size[1][0]);
        if least < 0.9 * s.width_mm.0 as f64 || (z[1] - z[0] - waist).abs() > 1.0 {
            continue;
        }
        let mid = (z[0] + z[1]) / 2.0;
        for k in [0usize, 1] {
            let mut at = size[k][0] + RIM;
            while at <= size[k][1] - RIM {
                let there = hits(&all, k, at);
                let there = there.iter().filter(|h| z[0] < h.z && h.z < z[1]);
                let there: Vec<&Hit> = there.collect();
                let beside = beams[k].iter();
                let beside = beside.filter(|b| b.along[0] <= at && at <= b.along[1]);
                let beside: Vec<(P2, i64)> = beside.map(|b| (b.across, i64::MAX)).collect();
                let [a, b] = [at, size[1 - k][0]];
                let place = if k == 0 { [a, b] } else { [b, a] };
                for top in [false, true] {
                    let of = into.iter().filter(|q| q.0 == k);
                    if top && of.clone().any(|q| (at - q.1).abs() < tread + ROUND) {
                        continue;
                    }
                    let on = there.iter().filter(|h| (h.z > mid) == top);
                    let on = on.map(|h| whole(h)).chain(beside.iter().copied());
                    let on: Vec<(P2, i64)> = on.collect();
                    row(&on, size[1 - k], nets, place);
                    // The bars that carry a flight go on along the bottom of its landings.
                    for q in of.filter(|_| !top) {
                        row(&on, q.2, bars, place);
                    }
                }
                at += EVERY;
            }
        }
    }
    if let Some(of) = thin {
        found.say("thin", &texts().thin, of, None);
    }
    if off > 0.0 {
        found.say("place", &texts().place, [off, 0.0], None);
    }
    if let Some((_, has, step, at)) = wide {
        found.say("far", &texts().far, [has, step], Some(at));
    }
    out.extend(found.out);
}

/// The findings about the nets of the house where they lie.
pub(crate) fn nets(j: &Judge, all: &[Solid]) -> Vec<Issue> {
    let mut by: By = BTreeMap::new();
    for s in all {
        by.entry(s.set.part()).or_default().push(s);
    }
    let mut out = Vec::new();
    for p in &j.design.plates {
        plate(j, &by, p, &mut out);
    }
    if let Some(g) = &j.design.ground {
        ground(j, &by, g, &mut out);
    }
    for f in &j.design.flights {
        stairs(j, &by, f, &mut out);
    }
    out
}
