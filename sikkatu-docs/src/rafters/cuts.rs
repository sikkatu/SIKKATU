// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sections of a roof: across its ridge beside a pair of rafters, and along it; over a house
//! that is no rectangle across each other ridge too, and along a valley ([`super::valley`]).
//! What the plane goes through is hatched, what stands right behind it is seen; the marks, the
//! slopes, the heights by the zero of the house, the axes, and where the joints are.

use core::f64::consts::PI;

use sikkatu_model::rafters::{
    bodies, turned, Detail, JointKind, Member, Part, PartKind, RafterKind, Way, What,
};
use sikkatu_model::solid::{Solid, P3};

use super::house::{side, House};
use super::plan::{calls, Call};
use super::words::words;
use super::{Page, Refs};
use crate::paper::{far, plus, sheets, wide, Fill, Ink, Paper, Stand, Taken, BUBBLE_END, P2};
use crate::view::{look, Eye, Seen};

/// What a section shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    Across,
    AlongRidge,
    AlongValley,
}

/// Where a section goes: `along_x` its paper lies along x of the house, else along y; the
/// plane at `at` on the other axis, one looks at what is behind it.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub shows: Shows,
    pub along_x: bool,
    pub at: f64,
    /// How far behind the plane things are drawn.
    pub deep: f64,
    /// A place on its paper that is under the roof it is of.
    pub mid: f64,
    /// Along a valley: from the corner of the walls, the way of the paper; the plane stands `at`
    /// before the line of the valley then.
    pub askew: Option<[P2; 2]>,
    /// From where to where along that.
    pub reach: P2,
}

impl Cut {
    pub fn eye(&self) -> Eye {
        if let Some([[x, y], [u, v]]) = self.askew {
            return Eye::new([x, y, 0.0], [u, v, 0.0], [0.0, 0.0, 1.0]);
        }
        // Along x one looks from the side of small y, along y from that of large x: both ways
        // the coordinate grows to the right.
        let right = if self.along_x {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        Eye::new([0.0; 3], right, [0.0, 0.0, 1.0])
    }

    /// The plane as the eye reckons.
    pub fn near(&self) -> f64 {
        if self.askew.is_some() || !self.along_x {
            self.at
        } else {
            -self.at
        }
    }

    /// On the paper, and how far behind the plane.
    pub fn see(&self, p: [i64; 3]) -> (P2, f64) {
        let [x, y, near] = self.eye().see(p.map(|v| v as f64));
        ([x, y], self.near() - near)
    }

    /// From where to where there is a roof on its paper.
    pub fn roof(&self, h: &House) -> P2 {
        if self.askew.is_some() {
            return self.reach;
        }
        h.under_roof(self.along_x, self.at, self.mid)
    }

    /// The way one looks in plan.
    fn looks(&self) -> P2 {
        if let Some([_, [u, v]]) = self.askew {
            [-v, u]
        } else if self.along_x {
            [0.0, 1.0]
        } else {
            [-1.0, 0.0]
        }
    }
}

/// The sections of a roof: across the ridge beside the pair of rafters that has the most posts
/// under it, and along the ridge; over a house that is no rectangle across the other ridges and
/// along a valley.
pub fn cuts(h: &House) -> Vec<Cut> {
    if h.whole() {
        return whole(h).to_vec();
    }
    let ridges = ridges(h);
    let Some(main) = ridges.first() else {
        return whole(h).to_vec();
    };
    let [first, _] = whole(h);
    let mut out = vec![across(h, main).unwrap_or(first), along(h, main)];
    out.extend(ridges[1..].iter().filter_map(|r| across(h, r)));
    out.extend(super::valley::cut(h));
    out
}

/// A ridge as its beam lies: along x or not, where, from where to where, and how wide.
struct Top {
    along_x: bool,
    pos: f64,
    lo: f64,
    hi: f64,
    side: f64,
}

/// The ridges from the highest one down, each once however many pieces it is of.
fn ridges(h: &House) -> Vec<Top> {
    let mut out: Vec<Top> = Vec::new();
    for (m, part) in h.members().filter(|(_, p)| p.kind == PartKind::Ridge) {
        let along_x = (m.b[0] - m.a[0]).abs() >= (m.b[1] - m.a[1]).abs();
        let k = usize::from(!along_x);
        let pos = m.a[1 - k] as f64;
        let (lo, hi) = (m.a[k].min(m.b[k]) as f64, m.a[k].max(m.b[k]) as f64);
        let same = |r: &&mut Top| r.along_x == along_x && (r.pos - pos).abs() < 2.0;
        match out.iter_mut().find(same) {
            Some(r) => (r.lo, r.hi) = (r.lo.min(lo), r.hi.max(hi)),
            None => out.push(Top {
                along_x,
                pos,
                lo,
                hi,
                side: side(&part.made),
            }),
        }
    }
    out
}

/// Across a ridge beside a pair of rafters that is all there is of the roof from edge to edge,
/// to the millimetre rather than nearly, the one with the most posts under it, as near to the
/// middle of the ridge as can be.
fn across(h: &House, r: &Top) -> Option<Cut> {
    const NEAR_MM: f64 = 60.0;
    let k = usize::from(!r.along_x);
    let own = |(m, part): &(&Member, &Part)| {
        let rafter = matches!(part.kind, PartKind::Rafter | PartKind::Jack);
        let up = (m.b[1 - k] as f64 - r.pos).abs() < r.side / 2.0 + NEAR_MM;
        let at = m.a[k] as f64;
        rafter && m.a[k] == m.b[k] && up && r.lo - 1.0 <= at && at <= r.hi + 1.0
    };
    /// So far from the end of an edge of the roof its mark has room beside those of others.
    const CLEAR_MM: f64 = 1_000.0;
    let mut best: Option<([i64; 5], f64)> = None;
    for (m, _) in h.members().filter(own) {
        let at = m.a[k];
        let ends = h.members().filter(own).filter(|(o, _)| o.a[k] == at);
        let ends = ends.map(|(o, _)| o.a[1 - k] as f64);
        let (lo, hi) = ends.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let all = h.under_roof(!r.along_x, at as f64, r.pos);
        let posts = h
            .members()
            .filter(|(o, q)| q.kind == PartKind::Post && o.a[k] == at);
        let mid = (r.lo + r.hi) / 2.0;
        let far = h.outline.iter().map(|q| (q[k] - at as f64).abs());
        let short = (lo - all[0]).abs().max((hi - all[1]).abs());
        let score = [
            i64::from(lo < r.pos && r.pos < hi),
            i64::from(short < NEAR_MM) + i64::from(short < 1.0),
            i64::from(far.fold(f64::MAX, f64::min) > CLEAR_MM),
            posts.count() as i64,
            -(at as f64 - mid).abs() as i64,
        ];
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, at as f64));
        }
    }
    let (_, line) = best?;
    // Before the pair, on the side one looks from, and where the roof goes no farther than there.
    let at = |off: f64| if r.along_x { line + off } else { line - off };
    let under = |at: f64| h.under_roof(!r.along_x, at, r.pos);
    let own = under(line);
    let same = |off: &f64| {
        [*off, off + 30.0].into_iter().all(|off| {
            let all = under(at(off));
            (all[0] - own[0]).abs().max((all[1] - own[1]).abs()) < NEAR_MM
        })
    };
    // Nor right along the beam of another ridge, where it cuts no rafter.
    const BY_RIDGE_MM: f64 = 25.0;
    let others: Vec<Top> = ridges(h);
    let clear = |off: &f64| {
        let mut others = others.iter().filter(|o| o.along_x != r.along_x);
        others.all(|o| (o.pos - at(*off)).abs() >= o.side / 2.0 + BY_RIDGE_MM)
    };
    let half = (h.f.spacing_mm as f64 / 2.0).round();
    let offs = [1.0, 0.75, 0.5, 0.35, 0.2].map(|k| k * half);
    let off = offs.into_iter().find(|off| same(off) && clear(off));
    let off = off.or_else(|| offs.into_iter().find(same)).unwrap_or(half);
    Some(Cut {
        shows: Shows::Across,
        along_x: !r.along_x,
        at: at(off),
        deep: off + 60.0,
        mid: r.pos,
        askew: None,
        reach: [0.0; 2],
    })
}

/// Along a ridge, right beside it.
fn along(h: &House, r: &Top) -> Cut {
    let (off, step) = (r.side / 2.0 + 25.0, h.f.spacing_mm as f64);
    let mut c = Cut {
        shows: Shows::AlongRidge,
        along_x: r.along_x,
        at: if r.along_x { r.pos - off } else { r.pos + off },
        deep: step * 1.05 + 60.0,
        mid: (r.lo + r.hi) / 2.0,
        askew: None,
        reach: [0.0; 2],
    };
    // As far as the first rafter of the slopes beyond its ends.
    let beyond = |right: bool| {
        let all = h.members().filter_map(|(m, part)| {
            let ((a, da), (b, db)) = (c.see(m.a), c.see(m.b));
            let rafter = matches!(part.kind, PartKind::Rafter | PartKind::Jack);
            let own = rafter && (da - db).abs() < 1.0 && da > 0.0;
            (own && (a[0] > b[0]) == right).then_some(da)
        });
        all.fold(f64::MAX, f64::min)
    };
    let far = [true, false].map(beyond).into_iter();
    let far = far.filter(|d| *d < 2.0 * step).fold(0.0, f64::max);
    c.deep = c.deep.max(far + 10.0);
    c
}

/// The two sections of a roof over a rectangle.
fn whole(h: &House) -> [Cut; 2] {
    let ridge_x = h.ridge_along_x();
    let k = usize::from(!ridge_x);
    let step = h.f.spacing_mm as f64;
    let mid = (h.walls[k] + h.walls[k + 2]) / 2.0;
    // The lines of the rafters across the ridge: whole ones rather than those up to a hip.
    let mut best: Option<([i64; 3], f64)> = None;
    for (m, part) in h.members() {
        let own = matches!(part.kind, PartKind::Rafter | PartKind::Jack);
        if !own || m.a[k] != m.b[k] {
            continue;
        }
        let at = m.a[k];
        let posts = h
            .members()
            .filter(|(o, q)| q.kind == PartKind::Post && o.a[k] == at);
        let score = [
            i64::from(part.kind == PartKind::Rafter),
            posts.count() as i64,
            -(at as f64 - mid).abs() as i64,
        ];
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, at as f64));
        }
    }
    let line = best.map_or(mid, |b| b.1);
    let half = (step / 2.0).round();
    let pos = {
        let ridge = h.members().find(|(_, p)| p.kind == PartKind::Ridge);
        let t = 1 - k;
        let of = |(m, p): (&Member, &Part)| (m.a[t] as f64, side(&p.made));
        ridge.map_or(((h.walls[t] + h.walls[t + 2]) / 2.0, 100.0), of)
    };
    [
        Cut {
            shows: Shows::Across,
            along_x: !ridge_x,
            // Before the pair, on the side one looks from.
            at: if ridge_x { line + half } else { line - half },
            deep: half + 60.0,
            mid: pos.0,
            askew: None,
            reach: [0.0; 2],
        },
        Cut {
            shows: Shows::AlongRidge,
            along_x: ridge_x,
            at: if ridge_x {
                pos.0 - pos.1 / 2.0 - 25.0
            } else {
                pos.0 + pos.1 / 2.0 + 25.0
            },
            deep: step * 0.8 + 60.0,
            mid,
            askew: None,
            reach: [0.0; 2],
        },
    ]
}

/// The two ends of the line of a section right beside the roof, and which way each goes on.
fn mark_ends(h: &House, c: &Cut, off: f64) -> [(P2, P2); 2] {
    let [lo, hi] = c.roof(h);
    if let Some([from, way]) = c.askew {
        [
            (plus(from, way, lo - off), way.map(|v| -v)),
            (plus(from, way, hi + off), way),
        ]
    } else if c.along_x {
        [
            ([lo - off, c.at], [-1.0, 0.0]),
            ([hi + off, c.at], [1.0, 0.0]),
        ]
    } else {
        [
            ([c.at, lo - off], [0.0, -1.0]),
            ([c.at, hi + off], [0.0, 1.0]),
        ]
    }
}

/// The boxes the marks of the sections stand in where nothing is in their way.
pub fn mark_boxes(h: &House, p: &Paper) -> Vec<[f64; 4]> {
    let mut out = Vec::new();
    for (i, c) in cuts(h).iter().enumerate() {
        let name = (i + 1).to_string();
        let ends = mark_ends(h, c, p.mm(0.5));
        out.extend(ends.map(|(at, way)| p.cut_box(at, way, c.looks(), &name)));
    }
    out
}

/// The lines of the sections on a plan. Of a house with wings some of them end in its inner
/// corner: there they go out as far as the sizes leave room. Of a rectangle they go out where they
/// would stand on the words of `rows`.
pub fn marks(h: &House, p: &mut Paper, rows: &Taken, taken: &mut Taken) {
    let places: Vec<f64> = (0..=22).map(|i| 2.0 * f64::from(i)).collect();
    let off = p.mm(0.5);
    for (i, c) in cuts(h).iter().enumerate() {
        let name = (i + 1).to_string();
        for (at, out) in mark_ends(h, c, off) {
            let of = |far: &f64| plus(at, out, p.mm(*far));
            let bad = |far: &&f64| {
                let own = p.cut_box(of(far), out, c.looks(), &name);
                match h.whole() {
                    true => (rows.under(&own).0, 0),
                    false => taken.under(&own),
                }
            };
            let at = places.iter().min_by_key(bad).map_or(at, of);
            let [x0, y0, x1, y1] = p.cut_mark(at, out, c.looks(), &name);
            taken.take([x0, y0], [x1, y1]);
        }
    }
}

/// What a body of a section is.
#[derive(Clone, Copy)]
pub enum Of<'a> {
    Member(&'a Member, &'a Part),
    /// A concrete beam: whether it is raised over the storey.
    Beam {
        raised: bool,
    },
    /// A concrete column under one that is.
    Pillar,
    /// A board beside a joint, or a steel plate there.
    Cover {
        steel: bool,
    },
}

impl Of<'_> {
    pub fn steel(&self) -> bool {
        match self {
            Of::Member(_, part) => part.made.t_mm.is_some(),
            Of::Cover { steel } => *steel,
            Of::Beam { .. } | Of::Pillar => false,
        }
    }

    pub fn concrete(&self) -> bool {
        matches!(self, Of::Beam { .. } | Of::Pillar)
    }
}

/// Everything there is at the top of the house as bodies: the members, the concrete beams, and
/// the columns over the storey.
pub fn all_bodies<'a>(h: &House<'a>) -> Vec<(Solid, Of<'a>)> {
    let mut out = Vec::new();
    for (m, part) in h.members() {
        for b in bodies(m, &part.made) {
            out.push((b, Of::Member(m, part)));
        }
    }
    for b in &h.beams {
        let half = b.wide / 2.0;
        let (lo, hi) = (b.lo - half, b.hi + half);
        let (a, c) = (b.pos - half, b.pos + half);
        let z = [b.top - b.deep, b.top];
        let of = if b.along_x {
            Solid::upright([lo, a, z[0]], [hi, c, z[1]])
        } else {
            Solid::upright([a, lo, z[0]], [c, hi, z[1]])
        };
        let raised = b.top > h.top + 1.0;
        out.push((of, Of::Beam { raised }));
    }
    for q in &h.pillars {
        let [x0, y0, x1, y1] = q.plan;
        let of = Solid::upright([x0, y0, q.z[0]], [x1, y1, q.z[1]]);
        out.push((of, Of::Pillar));
    }
    out
}

/// The boards and the plates on both sides of the rafters that a section shows, where the roof
/// bends and at its ridge: those of the joint of that kind.
fn covers(h: &House, c: &Cut, along_ridge: bool) -> Vec<Solid> {
    let mut out = Vec::new();
    let mut put = |d: &Detail, at: P3, [u, v]: P2| {
        let turn = |p: P3| [u * p[0] - v * p[1], v * p[0] + u * p[1], p[2]];
        for t in &d.things {
            if matches!(t.what, What::Board | What::Cover) && t.t_mm.is_some() {
                let on = |p: &P3| {
                    let p = turn(*p);
                    [0, 1, 2].map(|k| at[k] + p[k])
                };
                let face: Vec<P3> = t.face.iter().map(on).collect();
                out.push(Solid::pushed(&face, turn(t.by)));
            }
        }
    };
    let rafter = |k: PartKind| matches!(k, PartKind::Rafter | PartKind::Jack | PartKind::Edge);
    let own = || {
        let all = h.members();
        all.filter(|(m, q)| rafter(q.kind) && seen_in(h, c, along_ridge, m, q))
    };
    for (low, _) in own() {
        // The piece that goes on from its upper end at another slope.
        let bent = low.lean_mm.is_some_and(|l| l[1] < 0);
        let Some((up, part)) = h.members().find(|(o, _)| bent && o.a == low.b) else {
            continue;
        };
        let of = h.f.details.iter().find(|d| {
            let marked = d.marks.is_empty() || d.marks.contains(&up.mark);
            d.kind == JointKind::Break && d.made.as_ref() == Some(&part.made) && marked
        });
        if let Some(d) = of {
            put(d, low.b.map(|v| v as f64), Way::of(low).along);
        }
    }
    let ridge = h.f.details.iter().find(|d| d.kind == JointKind::Ridge);
    if let (Some(d), false) = (ridge, along_ridge) {
        // Moved along the ridge to the rafters that are seen.
        let k = usize::from(c.along_x);
        if let Some((m, _)) = own().find(|(m, _)| m.b[1 - k] == d.at[1 - k]) {
            let mut at = d.at.map(|v| v as f64);
            at[k] = m.b[k] as f64;
            put(d, at, turned(d.turn_deg));
        }
    }
    out
}

/// Around a section on the paper: on its left, on its right for the heights, over it, under it
/// for the axes.
const LEFT: f64 = 16.0;
const RIGHT: f64 = 38.0;
const OVER: f64 = 30.0;
const UNDER: f64 = 32.0;

/// A height by the zero of the house, in metres.
pub fn metres(z: f64) -> String {
    let v = format!("{:+.3}", (z / 1000.0 * 1000.0).round() / 1000.0);
    let v = if v == "-0.000" || v == "+0.000" {
        "0.000".into()
    } else {
        v
    };
    if sikkatu_model::lang::current().decimal_comma() {
        v.replace('.', ",")
    } else {
        v
    }
}

/// The sections, each on a sheet of its own.
pub fn sections(h: &House, refs: &Refs) -> Result<Vec<Page>, String> {
    let w = words();
    let frame = all_bodies(h);
    let mut out = Vec::new();
    for (i, c) in cuts(h).iter().enumerate() {
        if c.shows == Shows::AlongValley {
            out.push(super::valley::section(h, refs, i, c)?);
            continue;
        }
        let along_ridge = c.shows == Shows::AlongRidge;
        let steel = h.f.material == RafterKind::Steel;
        let beside = covers(h, c, along_ridge).into_iter();
        let beside = beside.map(|s| (s, Of::Cover { steel }));
        let all: Vec<(Solid, Of)> = frame.iter().cloned().chain(beside).collect();
        let own = |m: &Member, q: &Part| seen_in(h, c, along_ridge, m, q);
        // The beams that posts seen here stand on, however far behind the plane.
        let posts = h
            .members()
            .filter(|(m, q)| q.kind == PartKind::Post && own(m, q));
        let feet: Vec<[f64; 3]> = posts.map(|(m, _)| m.a.map(|v| v as f64)).collect();
        let solids: Vec<Solid> = all
            .iter()
            .map(|(s, of)| match of {
                Of::Member(m, q) if !own(m, q) => Solid::default(),
                // Raised ones with their columns are what the rafters behind the plane lie on.
                Of::Beam { raised: false } if gone(c, s) && !feet.iter().any(|f| bears(s, *f)) => {
                    Solid::default()
                }
                _ => s.clone(),
            })
            .collect();
        let seen = look(&solids, &c.eye(), Some(c.near()), 1e6);
        let ends = seen.strokes.iter().flat_map(|s| [s.a, s.b]);
        // The battens and the covering go as far as the edge of the roof.
        let [lo, hi] = c.roof(h);
        let edge = [lo, f64::MAX, hi, f64::MIN];
        let [x0, z0, x1, z1] = ends.fold(edge, |a, p| {
            [
                a[0].min(p[0]),
                a[1].min(p[1]),
                a[2].max(p[0]),
                a[3].max(p[1]),
            ]
        });
        let title = sheets().title_mm;
        let [w_mm, t_mm] = sheets().formats_mm["A3"];
        let [l, b, r, u] = sheets().margins_mm;
        let inner = [w_mm - l - r, t_mm - b - u - title[1]];
        let fits = |k: &&f64| {
            **k >= 25.0
                && (x1 - x0) / **k + LEFT + RIGHT <= inner[0]
                && (z1 - z0) / **k + OVER + UNDER <= inner[1]
        };
        let scale = *sheets()
            .scales
            .iter()
            .find(fits)
            .ok_or("no sheet is large enough")?;
        let mut paper = Paper::new(scale)?;
        let p = &mut paper;
        for (n, ring) in &seen.cuts {
            let fill = match all[*n].1 {
                of if of.concrete() => Fill::Concrete,
                of if of.steel() => Fill::Solid,
                _ => Fill::Wood,
            };
            p.fill(ring, fill);
        }
        for s in &seen.strokes {
            let layer = match all[s.of].1 {
                of if of.concrete() => "CONC",
                of if of.steel() => "STEEL",
                _ => "TIMBER",
            };
            p.line(s.a, s.b, layer, if s.cut { Ink::Cut } else { Ink::Seen });
        }
        let mut section = Section {
            h,
            c,
            along_ridge,
            reach: [x0, z0, x1, z1],
            taken: Taken::default(),
        };
        section.keep_in(p, inner);
        for s in &seen.strokes {
            section.taken.line(s.a, s.b);
        }
        for j in 0..h.f.details.len() {
            let here = refs.on_section[j] == Some(i);
            if let Some(at) = place(h, c, j).filter(|_| here) {
                super::plan::circled(p, &mut section.taken, at);
            }
        }
        // Its title stands over its left end.
        let high = z1 + p.mm(OVER - 8.0);
        let (lo, hi) = ([x0, high - p.mm(7.0)], [x0 + p.mm(32.0), high + p.mm(5.0)]);
        section.taken.take(lo, hi);
        if !along_ridge {
            section.layers(p);
        }
        let wood = seen.strokes.iter().filter(|s| !all[s.of].1.concrete());
        let top = wood.flat_map(|s| [s.a[1], s.b[1]]).fold(f64::MIN, f64::max);
        // Those of the concrete beams that are seen.
        let high = |n: usize| {
            let all = solids[n].faces.iter().flatten();
            all.map(|q| q[2]).fold(f64::MIN, f64::max)
        };
        let beams = seen.strokes.iter().map(|s| s.of);
        let beams = beams.filter(|n| matches!(all[*n].1, Of::Beam { .. }));
        let mut tops: Vec<f64> = beams.map(high).collect();
        tops.push(top);
        section.covering(p);
        section.heights(p, tops);
        section.axes(p);
        section.names(p);
        section.hips(p, &seen, &all);
        section.joints(p, refs, i);
        let k = p.scale;
        let name = format!("{0}\u{2013}{0}", i + 1);
        let head = [x0, z1 + (OVER - 8.0) * k];
        let text = format!("{} {name}", w.head("section"));
        p.head(
            head,
            "",
            core::slice::from_ref(&text),
            &format!("1:{}", scale as i64),
        );
        // In the middle of the sheet.
        let spare = [
            inner[0] - (x1 - x0) / k - LEFT - RIGHT,
            inner[1] - (z1 - z0) / k - OVER - UNDER,
        ];
        let corner = [
            x0 - (l + LEFT + spare[0] / 2.0) * k,
            z0 - (b + title[1] + UNDER + spare[1] / 2.0) * k,
        ];
        out.push(Page {
            name: format!("section-{}", i + 1),
            title: text,
            paper,
            format: "A3",
            corner,
            aslant: false,
        });
    }
    Ok(out)
}

/// Whether a member is drawn in a section: right behind the plane, or cut by it. The posts under
/// a purlin that is cut are seen farther behind it; along the ridge the hips behind the plane
/// with their posts, of the rafters at its ends the nearest one on each side, and those of the
/// slopes beside it only where they are cut.
fn seen_in(h: &House, c: &Cut, along_ridge: bool, m: &Member, part: &Part) -> bool {
    let ((a, da), (b, db)) = (c.see(m.a), c.see(m.b));
    let (near, last) = (da.min(db), da.max(db));
    let half = side(&part.made) / 2.0;
    let here = last > -half && near < c.deep;
    let across = near < 0.0 && last > 0.0;
    match part.kind {
        PartKind::Post => {
            // Under a level beam that is cut the next one behind the plane.
            let under = |(o, q): (&Member, &Part)| {
                let ((p, dp), (_, dq)) = (c.see(o.a), c.see(o.b));
                let level = matches!(q.kind, PartKind::Purlin | PartKind::Ridge);
                level && (dp > 0.0) != (dq > 0.0) && (p[0] - a[0]).abs() < 1.0
            };
            // Under a hip behind it.
            let hip = |(o, q): (&Member, &Part)| {
                let w = Way::of(o);
                let d = [0, 1].map(|k| m.b[k] as f64 - w.a[k]);
                let on = d[0] * w.along[0] + d[1] * w.along[1];
                let off = d[1] * w.along[0] - d[0] * w.along[1];
                q.kind == PartKind::Hip && on > 0.0 && on < w.long && off.abs() < 5.0
            };
            let nearer = |(o, q): (&Member, &Part)| {
                let (p, d) = c.see(o.a);
                q.kind == PartKind::Post && (p[0] - a[0]).abs() < 1.0 && d > 0.0 && d < near - 1.0
            };
            let farther = h.members().any(under) || along_ridge && h.members().any(hip);
            here || near > 0.0 && farther && !h.members().any(nearer)
        }
        // With a post that stands on it.
        PartKind::Girder => {
            let w = Way::of(m);
            let on = |(o, q): (&Member, &Part)| {
                let d = [0, 1].map(|k| o.a[k] as f64 - w.a[k]);
                let on = d[0] * w.along[0] + d[1] * w.along[1];
                let off = d[1] * w.along[0] - d[0] * w.along[1];
                let own = q.kind == PartKind::Post && off.abs() < half + 20.0;
                own && on > 0.0 && on < w.long && seen_in(h, c, along_ridge, o, q)
            };
            across || here || last > 0.0 && h.members().any(on)
        }
        PartKind::Rafter | PartKind::Jack | PartKind::Edge if along_ridge => {
            // Another one before it, that looks the same but for its upper end.
            let before = |(o, q): (&Member, &Part)| {
                let ((p, dp), (e, dq)) = (c.see(o.a), c.see(o.b));
                let own = matches!(q.kind, PartKind::Rafter | PartKind::Jack | PartKind::Edge);
                let same = far(p, a) < 1.0 && (e[0] > p[0]) == (b[0] > a[0]);
                own && same && (dp - dq).abs() < 1.0 && dp > 0.0 && dp < near - 1.0
            };
            across || here && (da - db).abs() < 1.0 && !h.members().any(before)
        }
        PartKind::Hip | PartKind::Valley if along_ridge => last > 0.0,
        PartKind::Ridge => across || here || ridge_behind(h, c, m, half),
        _ => across || here,
    }
}

/// Whether a ridge is behind the plane, along it, and rafters the plane goes through lead there.
fn ridge_behind(h: &House, c: &Cut, m: &Member, half: f64) -> bool {
    let (da, db) = (c.see(m.a).1, c.see(m.b).1);
    let leads = |(o, q): (&Member, &Part)| {
        let (dp, dq) = (c.see(o.a).1, c.see(o.b).1);
        let own = matches!(q.kind, PartKind::Rafter | PartKind::Jack);
        own && dp.min(dq) < 0.0 && (dp.max(dq) - da).abs() < half + 60.0
    };
    da > 0.0 && (da - db).abs() < 1.0 && h.members().any(leads)
}

/// Whether a concrete beam is right under a point.
fn bears(s: &Solid, at: [f64; 3]) -> bool {
    /// The plate under a post, at the most.
    const PLATE_MM: f64 = 30.0;
    let all = || s.faces.iter().flatten();
    let on = |k: usize, room: [f64; 2]| {
        let (lo, hi) = all().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
        at[k] >= lo - room[0] && at[k] <= hi + room[1]
    };
    let top = all().map(|p| p[2]).fold(f64::MIN, f64::max);
    on(0, [1.0; 2]) && on(1, [1.0; 2]) && (at[2] - top).abs() <= PLATE_MM
}

/// Whether a concrete beam is too far behind the plane, or before it.
fn gone(c: &Cut, s: &Solid) -> bool {
    let near = s
        .faces
        .iter()
        .flatten()
        .map(|p| c.near() - c.eye().see(*p)[2]);
    near.fold(f64::MAX, f64::min) > c.deep
}

/// A section that is being drawn.
pub struct Section<'a, 'b> {
    pub h: &'b House<'a>,
    pub c: &'b Cut,
    /// Whether it goes along the ridge.
    pub along_ridge: bool,
    /// The corners of what is seen.
    pub reach: [f64; 4],
    pub taken: Taken,
}

impl<'a> Section<'a, '_> {
    /// Leaves words no room beyond the frame of the sheet, that has so much room for drawings and
    /// this one in its middle.
    pub fn keep_in(&mut self, p: &Paper, room: P2) {
        let [x0, z0, x1, z1] = self.reach;
        let spare = [
            room[0] - (x1 - x0) / p.scale - LEFT - RIGHT,
            room[1] - (z1 - z0) / p.scale - OVER - UNDER,
        ];
        let lo = [
            x0 - p.mm(LEFT + spare[0] / 2.0 - 1.0),
            z0 - p.mm(UNDER + spare[1] / 2.0 - 1.0),
        ];
        let hi = [0, 1].map(|c| lo[c] + p.mm(room[c] - 2.0));
        self.taken.within(lo, hi);
    }

    /// The members right behind the plane, with their two ends on the paper.
    fn behind(&self) -> Vec<(&'a Member, &'a Part, P2, P2)> {
        let own = |(m, part): (&'a Member, &'a Part)| {
            let ((a, da), (b, db)) = (self.c.see(m.a), self.c.see(m.b));
            let near = da > -1.0 && da < self.c.deep && (da - db).abs() < 1.0;
            let seen = seen_in(self.h, self.c, self.along_ridge, m, part);
            (near && seen).then_some((m, part, a, b))
        };
        self.h.members().filter_map(own).collect()
    }

    /// The posts that are drawn, with their two ends on the paper.
    fn posts(&self) -> Vec<(&'a Member, &'a Part, P2, P2)> {
        let own = |(m, part): (&'a Member, &'a Part)| {
            let seen =
                part.kind == PartKind::Post && seen_in(self.h, self.c, self.along_ridge, m, part);
            seen.then(|| (m, part, self.c.see(m.a).0, self.c.see(m.b).0))
        };
        self.h.members().filter_map(own).collect()
    }

    /// What lies on a rafter one over another: a line up through all of it, and a shelf for
    /// each.
    fn layers(&mut self, p: &mut Paper) {
        let w = words();
        let batten = self.h.f.parts.iter().find(|q| q.kind == PartKind::Batten);
        let Some(batten) = batten else { return };
        const HIGH: f64 = 2.5;
        const ROW: f64 = 4.4;
        let step = |mm: i64| ("step", mm.to_string());
        let told = |part: &Part| {
            [
                w.told(
                    if self.h.f.given.tiles {
                        "tiles"
                    } else {
                        "sheets"
                    },
                    &[],
                )[0]
                .clone(),
                w.told(
                    "batten",
                    &[
                        ("made", w.made(&batten.made)),
                        step(self.h.f.batten_step_mm),
                    ],
                )
                .join(" "),
                w.told(
                    "rafters",
                    &[("made", w.made(&part.made)), step(self.h.f.spacing_mm)],
                )
                .join(" "),
            ]
        };
        // On the longest rafter of those that go down to the right, or to the left; the words go
        // that way from it. Whether they stand on others there, and how many lines go through
        // them.
        let on = |k: f64| {
            let all = self.behind().into_iter().filter(|(_, part, a, b)| {
                matches!(part.kind, PartKind::Rafter | PartKind::Jack) && (a[0] - b[0]) * k > 1.0
            });
            let (m, part, a, b) = all.max_by(|x, y| far(x.2, x.3).total_cmp(&far(y.2, y.3)))?;
            let rows = told(part);
            let long = p.mm(rows.iter().map(|r| wide(r)).fold(0.0, f64::max) * HIGH + 2.0);
            // As far down the slope as the words have room for before the heights.
            let half = b[0] + (a[0] - b[0]) * 0.5;
            let x = if k > 0.0 {
                half.min(self.reach[2] - long)
            } else {
                half.max(self.reach[0] - p.mm(LEFT - 4.0) + long)
            };
            if (x - b[0]) * k < p.mm(4.0) {
                return None;
            }
            let way = Way::of(m);
            let high = part.made.h_mm * way.steep();
            let over = high + batten.made.h_mm * way.steep() + p.mm(7.0);
            let under = |x: f64| a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]);
            let left = |x: f64| if k > 0.0 { x } else { x - long };
            // Nearer to the ridge or to the eaves where another wing is behind the words.
            let on = |x: &f64| (x - b[0]) * k >= p.mm(4.0) && (a[0] - x) * k > p.mm(4.0);
            let lines = |x: &f64| {
                let (at, low) = (left(*x), under(*x) + over);
                let rows_mm = ROW * (rows.len() - 1) as f64 + HIGH + 1.0;
                self.taken.under(&[at, low, at + long, low + p.mm(rows_mm)])
            };
            let places = [0.0, -6.0, 6.0, -12.0, 12.0, -18.0, 18.0, 24.0, 30.0, 36.0];
            let places = places.map(|mm| x + k * p.mm(mm));
            let x = places.into_iter().filter(on).min_by_key(lines).unwrap_or(x);
            let at = [left(x), under(x) + over];
            Some((lines(&x), rows, long, [x, under(x) + high / 2.0], at))
        };
        // First on the right.
        let sides = [1.0, -1.0].into_iter().filter_map(on);
        let Some((_, rows, long, from, [left, top])) = sides.min_by_key(|s| s.0) else {
            return;
        };
        let x = from[0];
        let last = top + p.mm(ROW * (rows.len() - 1) as f64);
        p.line(from, [x, last], "TEXT", Ink::Thin);
        p.dot(from);
        for (i, row) in rows.iter().rev().enumerate() {
            let y = top + p.mm(ROW * i as f64);
            p.line([left, y], [left + long, y], "TEXT", Ink::Thin);
            p.text(
                row,
                [left + p.mm(1.0), y + p.mm(0.8)],
                HIGH,
                Stand::Left,
                "TEXT",
            );
        }
        self.taken.line(from, [x, last]);
        let far = [left + long, last + p.mm(ROW)];
        self.taken.take([left, top - p.mm(0.5)], far);
    }

    /// Whether the plane goes through a member.
    fn through(&self) -> Vec<(&'a Member, &'a Part, P2)> {
        let own = |(m, part): (&'a Member, &'a Part)| {
            let ((a, da), (b, db)) = (self.c.see(m.a), self.c.see(m.b));
            let k = da / (da - db);
            let on = (da > 0.0) != (db > 0.0);
            on.then(|| (m, part, plus(a, [b[0] - a[0], b[1] - a[1]], k)))
        };
        self.h.members().filter_map(own).collect()
    }

    /// A text along `way` whose middle is at the best of these places.
    fn word(&mut self, p: &mut Paper, text: &str, places: &[P2], way: P2) {
        const HIGH: f64 = 2.5;
        let (places, long) = beginnings(p, text, places, way);
        if let Some((at, way)) = self.taken.first(&places, long, p.mm(HIGH)) {
            p.text_along(text, at, HIGH, way, Stand::Left);
        }
    }

    /// The same where one of the places is clear of other words; else there is none.
    pub fn free_word(&mut self, p: &mut Paper, text: &str, places: &[P2], way: P2) -> bool {
        let (all, long) = beginnings(p, text, places, way);
        let free = self.taken.is_free(&all, long, p.mm(2.5));
        if free {
            self.word(p, text, places, way);
        }
        free
    }

    /// The mark of the ridge over the roof, on a shelf with a line down to it.
    fn over_ridge(&mut self, p: &mut Paper, names: &[&str], at: P2) {
        let ways = [9.0, 13.0, 17.0, 21.0]
            .into_iter()
            .flat_map(|up| [-1.0, 1.0].map(|k| (at, [k * up * 0.7, up])));
        self.pointed(p, names, &ways.collect::<Vec<_>>());
    }

    /// A text on a shelf with a line to what it is of: from which point, and how far from that
    /// the shelf begins on the paper. The first of them where the text stands on no other word,
    /// then where neither the point does nor the line goes through one, then with the fewest
    /// lines under the text. Where the first text has no such place the next one may stand.
    pub fn pointed(&mut self, p: &mut Paper, names: &[&str], ways: &[(P2, P2)]) {
        const HIGH: f64 = 2.5;
        // How far the text stands over its shelf, and what is clear of other words under that.
        const LIFT: f64 = 0.8;
        const CLEAR: f64 = 0.6;
        // The shelf is longer than the text at both ends.
        const END: f64 = 0.6;
        let r = p.mm(0.6);
        let dot = |at: P2| [at[0] - r, at[1] - r, at[0] + r, at[1] + r];
        let room = |name: &str, (at, d): &(P2, P2)| {
            let long = p.mm(wide(name) * HIGH + 2.0 * END);
            let shelf = plus(*at, *d, p.scale);
            let left = if d[0] < 0.0 {
                shelf[0] - long
            } else {
                shelf[0]
            };
            let low = shelf[1] - p.mm(CLEAR);
            [left, low, left + long, low + p.mm(CLEAR + LIFT + HIGH)]
        };
        let bad = |name: &str, way: &(P2, P2)| {
            let (taken, lines) = self.taken.under(&room(name, way));
            let on = self.taken.under(&dot(way.0)).0;
            let through = self.taken.struck([way.0, plus(way.0, way.1, p.scale)]);
            (taken, on, through, lines)
        };
        // A line or two through a text leave it to be read.
        const LINES: usize = 2;
        let of = |(i, name): (usize, &&str)| {
            let all = ways.iter().map(|way| (bad(name, way), way));
            let ((taken, on, through, lines), way) = all.min_by_key(|w| w.0)?;
            let more = lines.saturating_sub(LINES);
            Some(((taken, on, through, more, i), name.to_string(), way))
        };
        let best = names.iter().enumerate().filter_map(of);
        let Some((_, name, way)) = best.min_by_key(|b| b.0) else {
            return;
        };
        let (at, shelf) = (way.0, plus(way.0, way.1, p.scale));
        let [x0, y0, x1, y1] = room(&name, way);
        p.dot(at);
        p.line(at, shelf, "TEXT", Ink::Thin);
        p.line([x0, shelf[1]], [x1, shelf[1]], "TEXT", Ink::Thin);
        self.taken.lead(at, shelf);
        self.taken.take([x0, y0], [x1, y1]);
        let on = dot(at);
        self.taken.take([on[0], on[1]], [on[2], on[3]]);
        let foot = [x0 + p.mm(END), shelf[1] + p.mm(LIFT)];
        p.text(&name, foot, HIGH, Stand::Left, "TEXT");
    }

    /// The mark of a post beside it, with its section where there is room for that: its middle
    /// and how high it is, and half its side.
    pub fn post(
        &mut self,
        p: &mut Paper,
        (mark, name): (&str, &str),
        (mid, long): (P2, f64),
        half: f64,
    ) {
        for text in [name, mark] {
            let own = p.mm(wide(text) * 2.5);
            let most = ((long - own) / 2.0).max(0.0);
            let places = [0.0, 0.4, -0.4, 0.8, -0.8].map(|k| {
                [half + p.mm(3.4), -half - p.mm(0.9)].map(|x| [mid[0] + x, mid[1] + k * most])
            });
            if own <= long && self.free_word(p, text, &places.concat(), [0.0, 1.0]) {
                return;
            }
        }
        // With a line to it.
        let ways = [7.0, 11.0, 16.0, 22.0].into_iter().flat_map(|far| {
            let ends = [[1.0, -0.6], [-1.0, -0.6], [1.0, 0.6], [-1.0, 0.6]];
            ends.map(|[x, y]| (mid, [x * far, y * far]))
        });
        self.pointed(p, &[mark], &ways.collect::<Vec<_>>());
    }

    /// The marks of the hips and the valleys behind the plane, under them, where they are `seen`;
    /// `all` that is there.
    fn hips(&mut self, p: &mut Paper, seen: &Seen, all: &[(Solid, Of)]) {
        let w = words();
        let middle = (self.reach[0] + self.reach[2]) / 2.0;
        let mut told: Vec<&str> = Vec::new();
        let own = |q: &Part| matches!(q.kind, PartKind::Hip | PartKind::Valley);
        for (m, part) in self.h.members() {
            let ((a, da), (b, db)) = (self.c.see(m.a), self.c.see(m.b));
            if !own(part) || !self.along_ridge || da.max(db) < self.c.deep {
                continue;
            }
            // Another one before it hides it.
            let hidden = |(o, q): (&Member, &Part)| {
                const NEAR_MM: f64 = 60.0;
                let ((c, dc), (d, dd)) = (self.c.see(o.a), self.c.see(o.b));
                let same = far(a, c) < NEAR_MM && far(b, d) < NEAR_MM;
                own(q) && same && dc.min(dd) > 0.0 && dc + dd < da + db - 1.0
            };
            if self.h.members().any(hidden) {
                continue;
            }
            let way = [b[0] - a[0], b[1] - a[1]];
            // Over a point of its lower edge the middle of the longest part of it that nothing
            // hides: under the rafters before it, or beside a beam.
            let bare = |t: f64| {
                const STEPS: usize = 40;
                let low = plus(a, way, t);
                let step = part.made.h_mm * 1.25 / STEPS as f64;
                let at = |i: usize| [low[0], low[1] + step * (i as f64 + 0.5)];
                let own = |i: usize| {
                    let front = seen.front(at(i)).map(|f| all[f.0].1);
                    matches!(front, Some(Of::Member(o, _)) if o.mark == m.mark && o.a == m.a)
                };
                let (mut best, mut long) = (0, 0);
                let mut run = 0;
                for i in 0..STEPS {
                    run = if own(i) { run + 1 } else { 0 };
                    if run > long {
                        (best, long) = (i, run);
                    }
                }
                (step * long as f64 > p.mm(0.4)).then(|| at(best - (long - 1) / 2))
            };
            let along = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8, 0.1, 0.9];
            let bare: Vec<P2> = along.into_iter().filter_map(bare).collect();
            if bare.is_empty() {
                continue;
            }
            let k = if (a[0] + b[0]) / 2.0 < middle {
                1.0
            } else {
                -1.0
            };
            let mut ways = Vec::new();
            for k in [0.6, -0.6, 0.2, -0.2, 1.2, -1.2].map(|v| v * k) {
                for down in [7.0, 11.0, 16.0, 22.0, 28.0] {
                    ways.extend(bare.iter().map(|at| (*at, [k * down, -down])));
                }
            }
            // What it is made of is told once.
            let name = if told.contains(&&*m.mark) {
                m.mark.clone()
            } else {
                told.push(&m.mark);
                format!("{} {}", m.mark, w.made(&part.made))
            };
            self.pointed(p, &[&name, &m.mark], &ways);
        }
    }

    /// The marks of the members with their sections and slopes.
    fn names(&mut self, p: &mut Paper) {
        let w = words();
        // The ridge of another wing far behind the plane, along which its name stands.
        for (m, part) in self.h.members().filter(|x| x.1.kind == PartKind::Ridge) {
            let ((a, near), (b, _)) = (self.c.see(m.a), self.c.see(m.b));
            let half = side(&part.made) / 2.0;
            if self.along_ridge || near < self.c.deep || !ridge_behind(self.h, self.c, m, half) {
                continue;
            }
            let name = format!("{} {}", m.mark, w.made(&part.made));
            let (mid, top) = ((a[0] + b[0]) / 2.0, a[1] + part.made.h_mm);
            let spare = (far(a, b) - p.mm(wide(&name) * 2.5)).abs() / 2.0;
            let of = |k: f64| {
                let x = mid + k * spare;
                [
                    [x, top + p.mm(3.2)],
                    [x, top + p.mm(6.4)],
                    [x, a[1] - p.mm(3.6)],
                    [x, a[1] - p.mm(8.0)],
                ]
            };
            let along = [0.0, -0.5, 0.5, -1.0, 1.0];
            let places: Vec<P2> = along.into_iter().flat_map(of).collect();
            self.word(p, &name, &places, [1.0, 0.0]);
        }
        // Purlins before the others: they stand in one place.
        for (m, part, at) in self.through() {
            let high = part.made.h_mm;
            let half = side(&part.made) / 2.0;
            let name = match part.kind {
                PartKind::Purlin | PartKind::Ridge | PartKind::Girder => {
                    format!("{} {}", m.mark, w.made(&part.made))
                }
                PartKind::Plate => m.mark.clone(),
                _ => continue,
            };
            let long = p.mm(wide(&name) * 2.5) / 2.0;
            if part.kind == PartKind::Ridge {
                self.over_ridge(p, &[&name, &m.mark], [at[0], at[1] + high / 2.0]);
                continue;
            }
            let places = [
                [at[0] + half + long + p.mm(1.2), at[1] - p.mm(1.0)],
                [at[0] - half - long - p.mm(1.2), at[1] - p.mm(1.0)],
                [at[0] + half + long + p.mm(1.2), at[1] + high],
                [at[0] + half + long + p.mm(1.2), at[1] - p.mm(4.5)],
                [at[0] - half - long - p.mm(1.2), at[1] - p.mm(4.5)],
                [at[0] + half + long + p.mm(1.2), at[1] - p.mm(8.0)],
            ];
            // With a line to it where there is no room beside it.
            let ways = [9.0, 13.0, 18.0, 24.0, 30.0].into_iter().flat_map(|far| {
                let ends = [[1.0, -0.8], [-1.0, -0.8], [1.0, 0.8], [-1.0, 0.8]];
                ends.map(|[x, y]| ([at[0], at[1] + high / 2.0], [x * far, y * far]))
            });
            let ways: Vec<(P2, P2)> = ways.collect();
            if !self.free_word(p, &name, &places, [1.0, 0.0]) {
                self.pointed(p, &[&name, &m.mark], &ways);
            }
        }
        let mut told: Vec<(String, P2)> = Vec::new();
        let others = self
            .behind()
            .into_iter()
            .filter(|x| x.1.kind != PartKind::Post);
        for (m, part, a, b) in self.posts().into_iter().chain(others) {
            let name = format!("{} {}", m.mark, w.made(&part.made));
            let d = [b[0] - a[0], b[1] - a[1]];
            let (mid, long) = (plus(a, d, 0.5), far(a, b));
            // One of several that are seen as one.
            if told.iter().any(|(t, q)| *t == name && far(*q, mid) < 1.0) {
                continue;
            }
            told.push((name.clone(), mid));
            if part.kind == PartKind::Post {
                self.post(p, (&m.mark, &name), (mid, long), part.made.h_mm / 2.0);
                continue;
            }
            if long < p.mm(10.0) {
                continue;
            }
            let way = [d[0] / long, d[1] / long];
            let up = if way[0] < 0.0 {
                [way[1], -way[0]]
            } else {
                [-way[1], way[0]]
            };
            match part.kind {
                PartKind::Rafter | PartKind::Jack | PartKind::Edge => {
                    let deg = libm::atan2(d[1].abs(), d[0].abs()) * 180.0 / PI;
                    let name = format!("{name}, {}\u{b0}", sikkatu_model::lang::num(deg));
                    let over = part.made.h_mm + p.mm(4.2);
                    let on = |k: f64| plus(plus(mid, way, long * k), up, over);
                    // Not farther along than it goes itself.
                    let most = (0.5 - wide(&name) * 1.25 * p.scale / long).clamp(0.0, 0.3);
                    let along = [0.0, -0.33, 0.33, -0.66, 0.66, -1.0, 1.0];
                    let places = along.map(|k| on(k * most));
                    let short = wide(&name) * 2.5 * p.scale > long * 1.1;
                    if !short && self.free_word(p, &name, &places, way) {
                        continue;
                    }
                    let places = along.map(|k| on(k * 0.4));
                    if self.free_word(p, &m.mark, &places, way) {
                        continue;
                    }
                    // With a line to its lower edge.
                    let ways = [7.0, 11.0, 16.0, 22.0].into_iter().flat_map(|down| {
                        let at = [0.0, -0.3, 0.3].map(|k| plus(mid, way, long * k));
                        at.map(|at| [1.0, -1.0].map(|k| (at, [k * down * 0.6, -down])))
                    });
                    self.pointed(p, &[&m.mark], &ways.flatten().collect::<Vec<_>>());
                }
                PartKind::Ridge | PartKind::Girder => {
                    let top = a[1] + part.made.h_mm;
                    // Anywhere along it, first in its middle.
                    let most = (long - p.mm(wide(&name) * 2.5)).max(0.0) / 2.0;
                    let highs = [
                        a[1] - p.mm(3.6),
                        a[1] - p.mm(8.0),
                        a[1] - p.mm(12.0),
                        top + p.mm(6.0),
                        top + p.mm(9.5),
                    ];
                    let along = [0.0, -0.35, 0.35, -0.7, 0.7, -1.0, 1.0];
                    let of = |k: f64| highs.map(|y| [mid[0] + k * most, y]);
                    let places: Vec<P2> = along.into_iter().flat_map(of).collect();
                    if self.free_word(p, &name, &places, [1.0, 0.0]) {
                        continue;
                    }
                    // With a line to its middle or to a place beside that.
                    let mid = [mid[0], a[1] + part.made.h_mm / 2.0];
                    let ways = [9.0, 13.0, 18.0, 24.0, 30.0].into_iter().flat_map(|far| {
                        let at = [0.0, -0.3, 0.3].map(|k| plus(mid, way, long * k));
                        at.into_iter().flat_map(move |at| {
                            let ends = [[0.6, 1.0], [-0.6, 1.0], [0.6, -1.0], [-0.6, -1.0]];
                            ends.map(|[x, y]| (at, [x * far, y * far]))
                        })
                    });
                    self.pointed(p, &[&name, &m.mark], &ways.collect::<Vec<_>>());
                }
                _ => {}
            }
        }
    }

    /// The axes the plane crosses, with their marks and what is between them.
    fn axes(&mut self, p: &mut Paper) {
        let [_, z0, _, z1] = self.reach;
        // Those under this part of the roof.
        let [lo, hi] = self.c.roof(self.h);
        let axes = self.h.axes[usize::from(!self.c.along_x)].iter();
        let axes: Vec<_> = axes
            .filter(|(v, _)| lo - 1.0 <= *v && *v <= hi + 1.0)
            .collect();
        let low = z0 - p.mm(UNDER - 5.0);
        let mut points: Vec<P2> = Vec::new();
        for (v, _) in &axes {
            p.axis([*v, low + p.mm(BUBBLE_END)], [*v, z0 + 0.35 * (z1 - z0)]);
            points.push([*v, z0]);
        }
        let marks: Vec<(P2, &str)> = axes.iter().map(|(v, l)| ([*v, low], &**l)).collect();
        p.bubbles(&marks, [0.0, -1.0]);
        let (from, to) = (low - p.mm(BUBBLE_END), low + p.mm(BUBBLE_END));
        self.taken.take([lo, from], [hi, to]);
        // With how far the roof goes beyond the outer ones.
        let edge = [lo, hi].map(|v| [v, z0]);
        let all: Vec<P2> = points.iter().copied().chain(edge).collect();
        let on = [0.0, z0 - p.mm(9.0)];
        p.chain(&all, [1.0, 0.0], on);
        for b in p.numbers(&all, [1.0, 0.0], on, false) {
            self.taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        self.taken.line([lo, on[1]], [hi, on[1]]);
        for q in &all {
            self.taken.line(*q, [q[0], low]);
        }
        if points.len() > 2 {
            let ends = [points[0], points[points.len() - 1]];
            let on = [0.0, z0 - p.mm(17.0)];
            p.chain(&ends, [1.0, 0.0], on);
            for b in p.numbers(&ends, [1.0, 0.0], on, false) {
                self.taken.take([b[0], b[1]], [b[2], b[3]]);
            }
            self.taken.line([ends[0][0], on[1]], [ends[1][0], on[1]]);
        }
    }

    /// The heights by the zero of the house, on the right of the section: these, and those of
    /// the purlins that are cut.
    pub fn heights(&mut self, p: &mut Paper, mut at: Vec<f64>) {
        let [_, _, x1, _] = self.reach;
        let through = self.through();
        let tops = through.iter().filter(|t| t.1.kind == PartKind::Purlin);
        at.extend(tops.map(|(_, part, q)| q[1] + part.made.h_mm));
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 2.0);
        for (z, up) in levels(&at, p.scale) {
            let x = x1 + p.mm(12.0);
            p.line([x1 + p.mm(3.0), z], [x + p.mm(5.0), z], "TEXT", Ink::Thin);
            let value = metres(z);
            p.level([x, z], &value, up);
            let far = x + p.mm(wide(&value) * 2.5 + 2.0);
            let [low, high] = if up {
                [-0.5, LEVEL_MM]
            } else {
                [-LEVEL_MM, 0.5]
            };
            let (low, high) = (z + p.mm(low), z + p.mm(high));
            self.taken.take([x1 + p.mm(3.0), low], [far, high]);
        }
    }

    /// Where the joints are that this section shows.
    pub fn joints(&mut self, p: &mut Paper, refs: &Refs, section: usize) {
        let mut all = Vec::new();
        for (i, d) in self.h.f.details.iter().enumerate() {
            if refs.on_section[i] != Some(section) {
                continue;
            }
            let Some(at) = place(self.h, self.c, i) else {
                continue;
            };
            let mid = (self.reach[0] + self.reach[2]) / 2.0;
            let k = if at[0] < mid - 1.0 { -1.0 } else { 1.0 };
            let out = match d.kind {
                JointKind::Eaves | JointKind::Break => [k, 2.0],
                JointKind::Ridge | JointKind::HipTop => [1.0, 1.4],
                JointKind::PostFoot => [-k, 1.0],
                _ => [-k, -1.0],
            };
            all.push(Call {
                at,
                out,
                number: &refs.numbers[i],
                sheet: &refs.sheets[i],
            });
        }
        calls(p, &mut self.taken, &all);
    }
}

/// So much room the mark of a height takes over it, or under it, millimetres of paper.
const LEVEL_MM: f64 = 7.0;

/// Which of these heights are told, from the lowest one up, and whether the mark of each stands
/// over it: it hangs under one that has another too near over it. One that has no room for
/// either is left out, the last of them never is.
fn levels(at: &[f64], k: f64) -> Vec<(f64, bool)> {
    /// Nearer to each other than this they are one.
    const LEAST_MM: f64 = 0.8;
    let mut out: Vec<(f64, bool)> = Vec::new();
    for (i, z) in at.iter().enumerate() {
        let last = i + 1 == at.len();
        loop {
            let Some(&(low, _)) = out.last() else {
                break out.push((*z, true));
            };
            let far = (z - low) / k;
            if far >= LEVEL_MM {
                break out.push((*z, true));
            }
            let room = match out.len().checked_sub(2).map(|i| out[i]) {
                Some((under, true)) => (low - under) / k - LEVEL_MM,
                Some((under, false)) => (low - under) / k,
                None => f64::MAX,
            };
            if far >= LEAST_MM && room >= LEVEL_MM {
                out.pop();
                break out.extend([(low, false), (*z, true)]);
            }
            if !last || out.len() < 2 {
                break;
            }
            out.pop();
        }
    }
    out
}

/// Where a text along `way` begins that has its middle at each of these places, read from the
/// left, and how long it is.
fn beginnings(p: &Paper, text: &str, places: &[P2], way: P2) -> (Vec<(P2, P2)>, f64) {
    let way = if way[0] < 0.0 { way.map(|v| -v) } else { way };
    let long = p.mm(wide(text) * 2.5);
    let from = |q: &P2| (plus(*q, way, -long / 2.0), way);
    (places.iter().map(from).collect(), long)
}

/// Where a joint of the kind that is drawn is seen in a section, on its paper.
pub fn place(h: &House, c: &Cut, detail: usize) -> Option<P2> {
    let d = &h.f.details[detail];
    let near = |m: &Member| {
        let ((a, da), (b, db)) = (c.see(m.a), c.see(m.b));
        let own = da > -1.0 && da < c.deep && (da - db).abs() < 1.0;
        own.then_some((a, b))
    };
    let (at, deep) = c.see(d.at);
    let here = deep > -1.0 && deep < c.deep;
    if c.shows == Shows::AlongValley {
        // Its own joints: that before the plane too, right at its leg.
        let here = deep > -200.0 && deep < c.deep && c.reach[0] < at[0] && at[0] < c.reach[1];
        return (here && super::valley::shows(d.kind, d.of)).then_some(at);
    }
    // Those of a valley are on the section along that.
    if super::valley::shows(d.kind, d.of) && d.of == Some(PartKind::Valley) {
        return None;
    }
    match d.kind {
        JointKind::PostFoot => {
            // Under a hip they stand askew, on a shoe of their own.
            let askew = d.of == Some(PartKind::Hip);
            let own = |m: &Member| m.turn_deg.is_some_and(|t| t % 90 != 0) == askew;
            let posts = h.members();
            let posts = posts.filter(|(m, q)| q.kind == PartKind::Post && own(m));
            let mut all: Vec<P2> = posts.filter_map(|(m, _)| near(m)).map(|x| x.0).collect();
            all.sort_by(|a, b| a[0].total_cmp(&b[0]));
            all.first().copied()
        }
        JointKind::Break => {
            // Where the piece ends that is of this section.
            let of = h.members().find_map(|(m, q)| {
                let own = d.made.as_ref() == Some(&q.made) && m.lean_mm.is_some_and(|l| l[1] < 0);
                near(m).filter(|_| own).map(|x| x.1)
            });
            of.filter(|_| d.of == Some(PartKind::Rafter))
        }
        JointKind::HipFoot | JointKind::Jack | JointKind::Splice => None,
        _ => here.then_some(at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mark of a height hangs under it where another one is too near over it; one that has no
    /// room for that either is left out, but never the top of the roof.
    #[test]
    fn marks_of_heights_have_room() {
        let of = |at: &[f64]| levels(at, 50.0);
        let up = |z: f64| (z, true);
        let far = [3200.0, 3600.0, 5000.0];
        assert_eq!(of(&far), far.map(up));
        assert_eq!(of(&[3200.0, 3350.0]), [(3200.0, false), up(3350.0)]);
        let three = [3200.0, 4000.0, 4100.0];
        assert_eq!(of(&three), [up(3200.0), (4000.0, false), up(4100.0)]);
        assert_eq!(of(&[3200.0, 3700.0, 3900.0]), [3200.0, 3900.0].map(up));
        let four = [3200.0, 3700.0, 3900.0, 5000.0];
        assert_eq!(of(&four), [3200.0, 3700.0, 5000.0].map(up));
        assert_eq!(of(&[3200.0, 3210.0]), [up(3200.0)]);
    }
}
