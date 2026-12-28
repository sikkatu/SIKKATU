// SPDX-License-Identifier: AGPL-3.0-or-later
//! The section along a valley: its leg from the eaves over the corner of the walls up to where
//! the ridges meet, what bears it, how far from that corner all of it is, and where the short
//! rafters come to it.

use core::f64::consts::PI;

use sikkatu_model::rafters::{JointKind, Member, Part, PartKind, Way};
use sikkatu_model::solid::{Solid, P3};

use super::cuts::{all_bodies, Cut, Of, Section, Shows};
use super::house::{side, House};
use super::whole::point_of;
use super::words::words;
use super::{Page, Refs};
use crate::paper::{far, plus, sheets, wide, Fill, Ink, Paper, Taken, ALIKE, P2};
use crate::view::{look, Seen};

/// So far beyond the top of the valley what goes on from there is drawn, and so far behind the
/// plane; the concrete no farther than that.
const BEYOND_MM: f64 = 900.0;
const DEEP_MM: f64 = 1_200.0;
const CONCRETE_MM: f64 = 300.0;

fn flat(v: [i64; 3]) -> P2 {
    [v[0] as f64, v[1] as f64]
}

/// The leg of a valley from its eaves to its top, whatever pieces it is of: its two ends.
struct Leg {
    a: P2,
    b: P2,
    half: f64,
}

impl Leg {
    fn of(h: &House) -> Option<Leg> {
        let own = || h.members().filter(|(_, q)| q.kind == PartKind::Valley);
        let first = |m: &Member| !own().any(|(o, _)| near(flat(o.b), flat(m.a)));
        let (m, part) = own().find(|(m, _)| first(m))?;
        let mut b = m.b;
        while let Some((o, _)) = own().find(|(o, _)| near(flat(o.a), flat(b))) {
            b = o.b;
        }
        Some(Leg {
            a: flat(m.a),
            b: flat(b),
            half: side(&part.made) / 2.0,
        })
    }

    fn way(&self) -> P2 {
        let long = far(self.a, self.b).max(1.0);
        [0, 1].map(|k| (self.b[k] - self.a[k]) / long)
    }

    /// How far along it a place is, and how far to its left.
    fn on(&self, p: P2) -> P2 {
        let ([u, v], d) = (self.way(), [p[0] - self.a[0], p[1] - self.a[1]]);
        [d[0] * u + d[1] * v, d[1] * u - d[0] * v]
    }
}

fn near(a: P2, b: P2) -> bool {
    far(a, b) < 60.0
}

/// The corner of the walls a valley goes up from: where its line meets two of them.
fn corner(h: &House, leg: &Leg) -> P2 {
    let inner = || h.sides.iter().filter(|s| !s.outer);
    let pairs = inner().flat_map(|a| inner().map(move |b| (a, b)));
    let places = pairs.filter(|(a, b)| a.along_x && !b.along_x);
    let places = places.map(|(a, b)| [b.pos, a.pos]);
    let off = |p: &P2| {
        let [on, off] = leg.on(*p);
        off.abs() + on.min(0.0).abs()
    };
    let best = places.min_by(|a, b| off(a).total_cmp(&off(b)));
    best.filter(|p| off(p) < 20.0).unwrap_or(leg.a)
}

/// The section along the first valley there is, right beside its leg: one looks to the side of
/// that of the ridges at its top which has the nearest post under it.
pub fn cut(h: &House) -> Option<Cut> {
    let leg = Leg::of(h)?;
    let [u, v] = leg.way();
    let from = corner(h, &leg);
    let posts = h.members().filter(|(_, q)| q.kind == PartKind::Post);
    let posts: Vec<P2> = posts.map(|(m, _)| flat(m.a)).collect();
    // The ridges that end there: which way they go, and how far the first post under them is.
    let ridges = h.members().filter(|(_, q)| q.kind == PartKind::Ridge);
    let ridges = ridges.filter_map(|(m, _)| {
        let (a, b) = (flat(m.a), flat(m.b));
        let (near, end) = if far(a, leg.b) < far(b, leg.b) {
            (a, b)
        } else {
            (b, a)
        };
        let own = posts.iter().filter(|p| under_ridge(**p, a, b));
        let post = own.map(|p| far(*p, leg.b)).fold(f64::MAX, f64::min);
        let way = [end[0] - near[0], end[1] - near[1]];
        (far(near, leg.b) < AT_TOP_MM).then_some((post, way))
    });
    let ridge = ridges.min_by(|a, b| a.0.total_cmp(&b.0)).map(|r| r.1);
    let left = ridge.is_none_or(|d| d[1] * u - d[0] * v >= 0.0);
    let side = if left { 1.0 } else { -1.0 };
    let way = [u * side, v * side];
    let along = |p: P2| (p[0] - from[0]) * way[0] + (p[1] - from[1]) * way[1];
    let (a, b) = (along(leg.a), along(leg.b) + side * BEYOND_MM);
    Some(Cut {
        shows: Shows::AlongValley,
        along_x: false,
        at: leg.half + 1.0,
        deep: DEEP_MM,
        mid: 0.0,
        askew: Some([from, way]),
        reach: [a.min(b), a.max(b)],
    })
}

/// What ends so near to the top of the leg belongs to that place.
const AT_TOP_MM: f64 = 400.0;

/// Whether a place is under a ridge from `c` to `d`.
fn under_ridge(p: P2, c: P2, d: P2) -> bool {
    let k = usize::from((c[0] - d[0]).abs() < (c[1] - d[1]).abs());
    let here = (c[1 - k] - p[1 - k]).abs() < 60.0;
    here && c[k].min(d[k]) < p[k] && p[k] < c[k].max(d[k])
}

/// What of the frame it shows: the leg, what stands under it or under the ends of the ridges at
/// its top on the side one looks to, those ends, and the plates beside its foot.
fn shown(h: &House, leg: &Leg, (foot, way): (P2, P2), m: &Member, part: &Part) -> bool {
    const UNDER_MM: f64 = 1_300.0;
    let (a, b) = (flat(m.a), flat(m.b));
    let at_top = far(a, leg.b).min(far(b, leg.b));
    // Under the leg, or near its top under a ridge that ends there.
    let under = |p: P2| {
        let [on, off] = leg.on(p);
        let behind = (p[1] - foot[1]) * way[0] - (p[0] - foot[0]) * way[1] > -60.0;
        let ridge = |(o, q): (&Member, &Part)| {
            let (c, d) = (flat(o.a), flat(o.b));
            let ends = far(c, leg.b).min(far(d, leg.b)) < AT_TOP_MM;
            q.kind == PartKind::Ridge && ends && under_ridge(p, c, d)
        };
        let near = far(p, leg.b) < UNDER_MM && h.members().any(ridge);
        behind && near || off.abs() < 60.0 && on > 0.0 && on < far(leg.a, leg.b)
    };
    match part.kind {
        PartKind::Valley => leg.on(a)[1].abs() < 60.0 && leg.on(b)[1].abs() < 60.0,
        PartKind::Ridge | PartKind::Hip => at_top < AT_TOP_MM,
        PartKind::Post => under(a),
        PartKind::Girder => {
            let w = Way::of(m);
            let posts = h.members().filter(|(o, q)| {
                let d = [o.a[0] as f64 - w.a[0], o.a[1] as f64 - w.a[1]];
                let on = d[0] * w.along[0] + d[1] * w.along[1];
                let off = d[1] * w.along[0] - d[0] * w.along[1];
                let own = q.kind == PartKind::Post && off.abs() < 60.0;
                own && on > 0.0 && on < w.long
            });
            let mut posts = posts.map(|(o, _)| flat(o.a));
            posts.any(under)
        }
        PartKind::Plate => far(a, foot).min(far(b, foot)) < UNDER_MM,
        _ => false,
    }
}

/// Between the edge of the paper and what is drawn.
const LEFT: f64 = 14.0;
const RIGHT: f64 = 38.0;
const OVER: f64 = 30.0;
const UNDER: f64 = 34.0;

pub fn section(h: &House, refs: &Refs, number: usize, c: &Cut) -> Result<Page, String> {
    let w = words();
    let (Some(leg), Some([foot, way])) = (Leg::of(h), c.askew) else {
        return Err("the roof has no valley".into());
    };
    let line = (foot, way);
    let along = |p: P2| (p[0] - foot[0]) * way[0] + (p[1] - foot[1]) * way[1];
    // Behind the plane, and no farther along it than it is told.
    let behind = |s: &Solid, deep: f64| {
        let [u, v] = way;
        let looks: P3 = [-v, u, 0.0];
        let on = |s: f64, off: f64| [foot[0] + u * s - v * off, foot[1] + v * s + u * off, 0.0];
        let ends = [
            (on(c.reach[0] - 50.0, 0.0), [-u, -v, 0.0]),
            (on(c.reach[1], 0.0), [u, v, 0.0]),
            (on(0.0, deep - c.at), looks),
        ];
        let cut = |s: Solid, (at, out): (P3, P3)| s.inside(at, out);
        ends.into_iter().fold(s.clone(), cut)
    };
    let all = all_bodies(h);
    let posts: Vec<P2> = h
        .members()
        .filter(|(m, q)| {
            matches!(q.kind, PartKind::Post | PartKind::Girder) && shown(h, &leg, line, m, q)
        })
        .flat_map(|(m, _)| [flat(m.a), flat(m.b)])
        .collect();
    // Of the concrete what the leg crosses, and what stands under a post that is seen.
    let bears = |s: &Solid| {
        let points = || s.faces.iter().flatten();
        let span =
            |k: usize| points().fold([f64::MAX, f64::MIN], |[a, b], p| [a.min(p[k]), b.max(p[k])]);
        let (x, y) = (span(0), span(1));
        let on = |p: &P2| x[0] < p[0] && p[0] < x[1] && y[0] < p[1] && p[1] < y[1];
        let crossed = (0..=40).any(|i| {
            let k = f64::from(i) / 40.0;
            on(&[0, 1].map(|c| foot[c] + (leg.b[c] - foot[c]) * k))
        });
        crossed || posts.iter().any(on)
    };
    let solids: Vec<Solid> = all
        .iter()
        .map(|(s, of)| match of {
            Of::Member(m, q) if shown(h, &leg, line, m, q) => match q.kind {
                PartKind::Plate => behind(s, CONCRETE_MM + leg.half),
                _ => behind(s, DEEP_MM),
            },
            Of::Beam { .. } if bears(s) => behind(s, CONCRETE_MM + leg.half),
            _ => Solid::default(),
        })
        .collect();
    let seen = look(&solids, &c.eye(), Some(c.near()), 1e6);
    let ends = seen.strokes.iter().flat_map(|s| [s.a, s.b]);
    let edge = [c.reach[0], f64::MAX, c.reach[1], f64::MIN];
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
        **k >= 20.0
            && (x1 - x0) / **k + LEFT + RIGHT <= inner[0]
            && (z1 - z0) / **k + OVER + UNDER <= inner[1]
    };
    let scales = &sheets().scales;
    let scale = *scales.iter().find(fits).ok_or("no sheet is large enough")?;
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
        along_ridge: false,
        reach: [x0, z0, x1, z1],
        taken: Taken::default(),
    };
    for s in &seen.strokes {
        section.taken.line(s.a, s.b);
    }
    section.keep_in(p, inner);
    for j in 0..h.f.details.len() {
        let here = refs.on_section[j] == Some(number);
        if let Some(at) = super::cuts::place(h, c, j).filter(|_| here) {
            super::plan::circled(p, &mut section.taken, at);
        }
    }
    // The heights of the concrete, of a beam under posts and of the top of the frame.
    let high = |n: usize| {
        let all = solids[n].faces.iter().flatten();
        all.map(|q| q[2]).fold(f64::MIN, f64::max)
    };
    let seen_of = |of: &Of| match of {
        Of::Beam { .. } => true,
        Of::Member(_, q) => q.kind == PartKind::Girder,
        _ => false,
    };
    let drawn = seen.strokes.iter().map(|s| s.of);
    let mut tops: Vec<f64> = drawn.filter(|n| seen_of(&all[*n].1)).map(high).collect();
    tops.push(z1);
    section.heights(p, tops);
    // Along it: the edge of the roof, the corner, what stands under it, its top; and where the
    // short rafters come to it.
    let [near_row, far_row] = [9.0, 17.0].map(|mm| [0.0, z0 - p.mm(mm)]);
    let jacks: Vec<f64> = jacks(h, &leg).into_iter().map(along).collect();
    let mut at: Vec<f64> = vec![along(leg.a), 0.0, along(leg.b)];
    let stand = h
        .members()
        .filter(|(m, q)| q.kind == PartKind::Post && shown(h, &leg, line, m, q));
    for (m, _) in stand {
        let (low, high) = (c.see(m.a).0, c.see(m.b).0);
        let out = [0.0, p.mm(2.0)];
        p.axis(plus(low, out, -1.0), plus(high, out, 1.0));
        at.push(low[0]);
    }
    let points = |v: &[f64]| -> Vec<P2> { v.iter().map(|x| [*x, z0]).collect() };
    // The axes of those rafters on the leg.
    let on_leg = h
        .members()
        .find(|(m, q)| q.kind == PartKind::Valley && shown(h, &leg, line, m, q));
    if let Some((m, part)) = on_leg {
        let (from, to) = (c.see(m.a).0, c.see(m.b).0);
        let high = part.made.h_mm * Way::of(m).steep();
        for x in &jacks {
            let z = from[1] + (to[1] - from[1]) * (x - from[0]) / (to[0] - from[0]);
            p.axis([*x, z - p.mm(2.0)], [*x, z + high + p.mm(2.0)]);
        }
    }
    let mut told = jacks;
    if !told.is_empty() {
        told.extend([0.0, along(leg.b)]);
        for b in p.steps(&points(&told), [1.0, 0.0], near_row, (false, ALIKE)) {
            section.taken.take([b[0], b[1]], [b[2], b[3]]);
        }
    }
    p.chain(&points(&at), [1.0, 0.0], far_row);
    // The corner of the walls by the marks of its axes.
    let mark = |k: usize| {
        let own = h.axes[k].iter().find(|(v, _)| (v - foot[k]).abs() < 1.0);
        own.map(|(_, label)| (*label).to_string())
    };
    p.axis([0.0, z0 - p.mm(26.0)], [0.0, z0 + 0.35 * (z1 - z0)]);
    if let (Some(x), Some(y)) = (mark(0), mark(1)) {
        p.bubbles(
            &[([0.0, z0 - p.mm(29.0)], &format!("{x}/{y}"))],
            [0.0, -1.0],
        );
    }
    names(&mut section, p, &all, &solids, &seen);
    section.joints(p, refs, number);
    let name = format!("{0}\u{2013}{0}", number + 1);
    let text = format!("{} {name}", w.head("section"));
    p.head(
        [x0, z1 + p.mm(OVER - 8.0)],
        "",
        core::slice::from_ref(&text),
        &format!("1:{}", scale as i64),
    );
    let k = p.scale;
    let spare = [
        inner[0] - (x1 - x0) / k - LEFT - RIGHT,
        inner[1] - (z1 - z0) / k - OVER - UNDER,
    ];
    let corner = [
        x0 - (l + LEFT + spare[0] / 2.0) * k,
        z0 - (b + title[1] + UNDER + spare[1] / 2.0) * k,
    ];
    Ok(Page {
        name: format!("section-{}", number + 1),
        title: text,
        paper,
        format: "A3",
        corner,
        aslant: false,
    })
}

/// Where the axes of the short rafters at a valley cross its line.
fn jacks(h: &House, leg: &Leg) -> Vec<P2> {
    let [u, v] = leg.way();
    let mut out: Vec<(f64, P2)> = Vec::new();
    for (m, _) in h.members().filter(|(_, q)| q.kind == PartKind::Jack) {
        let w = Way::of(m);
        // Along the walls the line goes on as much as across them.
        let k = usize::from(w.along[0].abs() > 0.5);
        let s = (w.a[k] - leg.a[k]) / [u, v][k];
        let at = [leg.a[0] + u * s, leg.a[1] + v * s];
        let ends = far(at, [w.a[0], w.a[1]]) < leg.half * 1.5 + 60.0;
        if ends && s > 0.0 && s < far(leg.a, leg.b) {
            out.push((s, at));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.dedup_by(|a, b| (a.0 - b.0).abs() < 2.0);
    out.into_iter().map(|x| x.1).collect()
}

/// The marks of what is seen, with their sections; of the leg how steep it is too.
fn names(s: &mut Section, p: &mut Paper, all: &[(Solid, Of)], solids: &[Solid], seen: &Seen) {
    let w = words();
    let mut told: Vec<&Member> = Vec::new();
    for (n, (_, of)) in all.iter().enumerate() {
        let Of::Member(m, part) = of else { continue };
        // Where it is seen; one of several boards is enough.
        let own = seen.strokes.iter().filter(|l| l.of == n);
        let own = own.flat_map(|l| [l.a, l.b]);
        let [x0, z0, x1, z1] = own.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, p| {
            [
                a[0].min(p[0]),
                a[1].min(p[1]),
                a[2].max(p[0]),
                a[3].max(p[1]),
            ]
        });
        if x0 >= x1 || told.iter().any(|o| core::ptr::eq(*o, *m)) {
            continue;
        }
        let (a, b) = (s.c.see(m.a).0, s.c.see(m.b).0);
        let name = format!("{} {}", m.mark, w.made(&part.made));
        let d = [b[0] - a[0], b[1] - a[1]];
        let long = far(a, b);
        let mid = [(x0 + x1) / 2.0, (z0 + z1) / 2.0];
        let on = point_of(seen, &s.c.eye(), &solids[n], n);
        if on.is_none() && !matches!(part.kind, PartKind::Post | PartKind::Valley) {
            continue;
        }
        told.push(m);
        match part.kind {
            PartKind::Post => {
                s.post(p, (&m.mark, &name), (mid, z1 - z0), (x1 - x0) / 2.0);
            }
            PartKind::Valley => {
                let way = [d[0] / long, d[1] / long];
                let up = if way[0] < 0.0 {
                    [way[1], -way[0]]
                } else {
                    [-way[1], way[0]]
                };
                let deg = libm::atan2(d[1].abs(), d[0].abs()) * 180.0 / PI;
                let deg = (deg * 10.0).round() / 10.0;
                let name = format!("{name}, {}\u{b0}", sikkatu_model::lang::num(deg));
                let over = part.made.h_mm + p.mm(3.5);
                let places = [0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74];
                let places = places.map(|k| plus(plus(a, d, k), up, over));
                if wide(&name) * 2.5 * p.scale > long || !s.free_word(p, &name, &places, way) {
                    let at = plus(plus(a, d, 0.5), up, part.made.h_mm * 0.5);
                    let ways = [9.0, 13.0, 18.0];
                    let ways = ways.map(|f| [[f, f], [-f, f]].map(|v| (at, v)));
                    s.pointed(p, &[&name, &m.mark], &ways.concat());
                }
            }
            PartKind::Ridge | PartKind::Hip | PartKind::Girder => {
                let at = on.unwrap_or(mid);
                let middle = (s.reach[0] + s.reach[2]) / 2.0;
                let k = if at[0] < middle { -1.0 } else { 1.0 };
                let down = part.kind == PartKind::Girder;
                let ways = [8.0, 12.0, 17.0, 23.0, 29.0].into_iter().flat_map(|f| {
                    let y = if down { -f } else { f };
                    [[k * f * 0.7, y], [-k * f * 0.7, y]]
                });
                let ways: Vec<(P2, P2)> = ways.map(|v| (at, v)).collect();
                s.pointed(p, &[&name, &m.mark], &ways);
            }
            _ => {}
        }
    }
}

/// Whether a joint is of what this section is for.
pub fn shows(kind: JointKind, of: Option<PartKind>) -> bool {
    matches!(
        (kind, of),
        (
            JointKind::HipFoot | JointKind::HipTop | JointKind::Jack | JointKind::PostTop,
            Some(PartKind::Valley)
        ) | (
            JointKind::PostFoot | JointKind::Beam,
            Some(PartKind::Girder)
        )
    )
}
