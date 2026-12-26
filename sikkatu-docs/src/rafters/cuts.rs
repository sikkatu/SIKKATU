// SPDX-License-Identifier: AGPL-3.0-or-later
//! The two sections of a roof: across its ridge beside a pair of rafters, and along it. What
//! the plane goes through is hatched, what stands right behind it is seen; the marks, the
//! slopes, the heights by the zero of the house, the axes, and where the joints are.

use core::f64::consts::PI;

use sikkatu_model::rafters::{
    batten_places, bodies, turned, Detail, JointKind, Member, Part, PartKind, RafterKind, Way, What,
};
use sikkatu_model::solid::{Solid, P3};

use super::house::{side, House};
use super::words::words;
use super::{Page, Refs};
use crate::paper::{far, plus, sheets, wide, Fill, Ink, Paper, Stand, Taken, BUBBLE_END, P2};
use crate::view::{look, Eye};

/// Where a section goes: `along_x` its paper lies along x of the house, else along y; the
/// plane at `at` on the other axis, one looks at what is behind it.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub along_x: bool,
    pub at: f64,
    /// How far behind the plane things are drawn.
    deep: f64,
}

impl Cut {
    fn eye(&self) -> Eye {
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
    fn near(&self) -> f64 {
        if self.along_x {
            -self.at
        } else {
            self.at
        }
    }

    /// On the paper, and how far behind the plane.
    fn see(&self, p: [i64; 3]) -> (P2, f64) {
        let [x, y, near] = self.eye().see(p.map(|v| v as f64));
        ([x, y], self.near() - near)
    }

    /// The way one looks in plan.
    fn looks(&self) -> P2 {
        if self.along_x {
            [0.0, 1.0]
        } else {
            [-1.0, 0.0]
        }
    }
}

/// The sections of a roof: across the ridge beside the pair of rafters that has the most posts
/// under it, and along the ridge.
pub fn cuts(h: &House) -> [Cut; 2] {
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
            along_x: !ridge_x,
            // Before the pair, on the side one looks from.
            at: if ridge_x { line + half } else { line - half },
            deep: half + 60.0,
        },
        Cut {
            along_x: ridge_x,
            at: if ridge_x {
                pos.0 - pos.1 / 2.0 - 25.0
            } else {
                pos.0 + pos.1 / 2.0 + 25.0
            },
            deep: step * 0.8 + 60.0,
        },
    ]
}

/// The lines of the sections on a plan.
pub fn marks(h: &House, p: &mut Paper, taken: &mut Taken) {
    let [x0, y0, x1, y1] = h.edge;
    let off = p.mm(0.5);
    for (i, c) in cuts(h).iter().enumerate() {
        let name = (i + 1).to_string();
        let ends = if c.along_x {
            [
                ([x0 - off, c.at], [-1.0, 0.0]),
                ([x1 + off, c.at], [1.0, 0.0]),
            ]
        } else {
            [
                ([c.at, y0 - off], [0.0, -1.0]),
                ([c.at, y1 + off], [0.0, 1.0]),
            ]
        };
        for (at, out) in ends {
            let [x0, y0, x1, y1] = p.cut_mark(at, out, c.looks(), &name);
            taken.take([x0, y0], [x1, y1]);
        }
    }
}

/// What a body of a section is.
#[derive(Clone, Copy)]
enum Of<'a> {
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
    fn steel(&self) -> bool {
        match self {
            Of::Member(_, part) => part.made.t_mm.is_some(),
            Of::Cover { steel } => *steel,
            Of::Beam { .. } | Of::Pillar => false,
        }
    }

    fn concrete(&self) -> bool {
        matches!(self, Of::Beam { .. } | Of::Pillar)
    }
}

/// Everything there is at the top of the house as bodies: the members, the concrete beams, and
/// the columns over the storey.
fn all_bodies<'a>(h: &House<'a>) -> Vec<(Solid, Of<'a>)> {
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

/// The two sections, each on a sheet of its own.
pub fn sections(h: &House, refs: &Refs) -> Result<Vec<Page>, String> {
    let w = words();
    let frame = all_bodies(h);
    let mut out = Vec::new();
    for (i, c) in cuts(h).iter().enumerate() {
        let steel = h.f.material == RafterKind::Steel;
        let beside = covers(h, c, i == 1).into_iter();
        let beside = beside.map(|s| (s, Of::Cover { steel }));
        let all: Vec<(Solid, Of)> = frame.iter().cloned().chain(beside).collect();
        let own = |m: &Member, q: &Part| seen_in(h, c, i == 1, m, q);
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
        let k = usize::from(!c.along_x);
        let edge = [h.edge[k], f64::MAX, h.edge[k + 2], f64::MIN];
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
            along_ridge: i == 1,
            reach: [x0, z0, x1, z1],
            taken: Taken::default(),
        };
        for s in &seen.strokes {
            section.taken.line(s.a, s.b);
        }
        for j in 0..h.f.details.len() {
            let here = refs.on_section[j] == Some(i);
            if let Some(at) = place(h, c, j).filter(|_| here) {
                super::plan::circled(p, &mut section.taken, at);
            }
        }
        if i == 0 {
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
        section.covering_along(p);
        section.heights(p, tops);
        section.axes(p);
        section.names(p);
        section.hips(p);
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
        PartKind::Hip if along_ridge => last > 0.0,
        _ => across || here,
    }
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
struct Section<'a, 'b> {
    h: &'b House<'a>,
    c: &'b Cut,
    /// Whether it goes along the ridge.
    along_ridge: bool,
    /// The corners of what is seen.
    reach: [f64; 4],
    taken: Taken,
}

impl<'a> Section<'a, '_> {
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
        // The longest one on the right, where the roof goes down from the words; of a shed that
        // goes down to the left the words go that way.
        let longest = |k: f64| {
            let all = self.behind().into_iter().filter(|(_, part, a, b)| {
                matches!(part.kind, PartKind::Rafter | PartKind::Jack) && (a[0] - b[0]) * k > 1.0
            });
            let one = all.max_by(|x, y| far(x.2, x.3).total_cmp(&far(y.2, y.3)));
            one.map(|one| (k, one))
        };
        let Some((k, (m, part, a, b))) = longest(1.0).or_else(|| longest(-1.0)) else {
            return;
        };
        let step = |mm: i64| ("step", mm.to_string());
        let rows = [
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
        ];
        const HIGH: f64 = 2.5;
        const ROW: f64 = 4.4;
        let long = rows.iter().map(|r| wide(r)).fold(0.0, f64::max) * HIGH + 2.0;
        // As far down the slope as the words have room for before the heights.
        let half = b[0] + (a[0] - b[0]) * 0.5;
        let x = if k > 0.0 {
            half.min(self.reach[2] - p.mm(long))
        } else {
            half.max(self.reach[0] + p.mm(long))
        };
        if (x - b[0]) * k < p.mm(4.0) {
            return;
        }
        let way = Way::of(m);
        let t = (x - a[0]) / (b[0] - a[0]);
        let under = a[1] + (b[1] - a[1]) * t;
        let high = part.made.h_mm * way.steep();
        let top = under + high + batten.made.h_mm * way.steep() + p.mm(7.0);
        let last = top + p.mm(ROW * (rows.len() - 1) as f64);
        let left = if k > 0.0 { x } else { x - p.mm(long) };
        p.line([x, under + high / 2.0], [x, last], "TEXT", Ink::Thin);
        p.dot([x, under + high / 2.0]);
        for (i, row) in rows.iter().rev().enumerate() {
            let y = top + p.mm(ROW * i as f64);
            p.line([left, y], [left + p.mm(long), y], "TEXT", Ink::Thin);
            p.text(
                row,
                [left + p.mm(1.0), y + p.mm(0.8)],
                HIGH,
                Stand::Left,
                "TEXT",
            );
        }
        self.taken.line([x, under], [x, last]);
        self.taken.take(
            [left, top - p.mm(0.5)],
            [left + p.mm(long), last + p.mm(ROW)],
        );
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

    /// The battens over the rafters behind the plane, and the covering over them.
    fn covering(&mut self, p: &mut Paper) {
        let batten = self.h.f.parts.iter().find(|q| q.kind == PartKind::Batten);
        let Some(b) = batten else { return };
        let (broad, high) = (b.made.b_mm, b.made.h_mm);
        for (m, part, a, _) in self.behind() {
            let own = matches!(
                part.kind,
                PartKind::Rafter | PartKind::Jack | PartKind::Edge
            );
            let w = Way::of(m);
            if !own || w.long < 1.0 {
                continue;
            }
            let steep = w.steep();
            let k = if self.c.see(m.b).0[0] > a[0] {
                1.0
            } else {
                -1.0
            };
            let on = |x: f64, z: f64| {
                let x = x + z * w.tan;
                [
                    a[0] + k * (x - z * w.tan) / steep,
                    a[1] + (x * w.tan + z) / steep,
                ]
            };
            let step = self.h.f.batten_step_mm as f64;
            for s in batten_places(w.long * steep, step, broad) {
                let ring = [
                    on(s, part.made.h_mm),
                    on(s + broad, part.made.h_mm),
                    on(s + broad, part.made.h_mm + high),
                    on(s, part.made.h_mm + high),
                ];
                p.path(&ring, true, "BATTEN", Ink::Seen);
            }
            let top = part.made.h_mm + high;
            let lines = [top, top + 0.6 * p.scale].map(|z| [on(0.0, z), on(w.long * steep, z)]);
            for [a, b] in lines {
                p.line(a, b, "ROOF", Ink::Seen);
                self.taken.line(a, b);
            }
        }
    }

    /// Along the ridge of a gable or a shed: the batten over the rafters the plane goes through
    /// from end to end of the eaves, with the covering over it and the boards along its ends.
    fn covering_along(&mut self, p: &mut Paper) {
        let part = |k: PartKind| self.h.f.parts.iter().find(|q| q.kind == k);
        let hips = part(PartKind::Hip).is_some();
        let Some(batten) = part(PartKind::Batten).filter(|_| self.along_ridge && !hips) else {
            return;
        };
        let own = |k: PartKind| matches!(k, PartKind::Rafter | PartKind::Edge);
        let tops = self.through().into_iter().filter(|(_, q, _)| own(q.kind));
        let top = tops.map(|(m, q, at)| at[1] + q.made.h_mm * Way::of(m).steep());
        let top = top.fold(f64::MIN, f64::max);
        let k = usize::from(!self.c.along_x);
        let [lo, hi] = [self.h.edge[k], self.h.edge[k + 2]];
        if top == f64::MIN {
            return;
        }
        let over = top + batten.made.h_mm;
        let ring = |a: P2, b: P2| [a, [b[0], a[1]], b, [a[0], b[1]]];
        p.path(&ring([lo, top], [hi, over]), true, "BATTEN", Ink::Seen);
        if let Some(b) = part(PartKind::Barge) {
            for (at, out) in [(lo, -1.0), (hi, 1.0)] {
                let far = [at + out * side(&b.made), over];
                p.path(
                    &ring([at, over - b.made.h_mm], far),
                    true,
                    "TIMBER",
                    Ink::Seen,
                );
            }
        }
        for z in [0.6, 1.2].map(|mm| over + p.mm(mm)) {
            p.line([lo, z], [hi, z], "ROOF", Ink::Seen);
            self.taken.line([lo, z], [hi, z]);
        }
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
    fn free_word(&mut self, p: &mut Paper, text: &str, places: &[P2], way: P2) -> bool {
        let (all, long) = beginnings(p, text, places, way);
        let free = self.taken.is_free(&all, long, p.mm(2.5));
        if free {
            self.word(p, text, places, way);
        }
        free
    }

    /// The mark of the ridge over the roof, on a shelf with a line down to it.
    fn over_ridge(&mut self, p: &mut Paper, name: &str, at: P2) {
        let ways = [9.0, 13.0, 17.0, 21.0]
            .into_iter()
            .flat_map(|up| [-1.0, 1.0].map(|k| (at, [k * up * 0.7, up])));
        self.pointed(p, name, &ways.collect::<Vec<_>>());
    }

    /// A text on a shelf with a line to what it is of: from which point, and how far from that
    /// the shelf begins on the paper; the first of them where the text stands free.
    fn pointed(&mut self, p: &mut Paper, name: &str, ways: &[(P2, P2)]) {
        const HIGH: f64 = 2.5;
        let long = p.mm(wide(name) * HIGH);
        let shelves: Vec<(P2, f64, P2)> = ways
            .iter()
            .map(|(at, d)| (*at, d[0].signum(), plus(*at, *d, p.scale)))
            .collect();
        let of = |(_, k, s): &(P2, f64, P2)| {
            let left = if *k < 0.0 {
                s[0] - long - p.mm(0.6)
            } else {
                s[0] + p.mm(0.6)
            };
            ([left, s[1] + p.mm(0.8)], [1.0, 0.0])
        };
        let places: Vec<(P2, P2)> = shelves.iter().map(of).collect();
        let Some((left, _)) = self.taken.first(&places, long, p.mm(HIGH)) else {
            return;
        };
        let Some(i) = places.iter().position(|q| q.0 == left) else {
            return;
        };
        let (at, k, shelf) = shelves[i];
        p.dot(at);
        p.line(at, shelf, "TEXT", Ink::Thin);
        p.line(
            shelf,
            [shelf[0] + k * (long + p.mm(1.2)), shelf[1]],
            "TEXT",
            Ink::Thin,
        );
        self.taken.line(at, shelf);
        p.text(name, left, HIGH, Stand::Left, "TEXT");
    }

    /// The mark of a post beside it, with its section where there is room for that: its middle
    /// and how high it is, and half its side.
    fn post(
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
        self.pointed(p, mark, &ways.collect::<Vec<_>>());
    }

    /// The marks of the hips behind the plane, under them.
    fn hips(&mut self, p: &mut Paper) {
        let w = words();
        let middle = (self.reach[0] + self.reach[2]) / 2.0;
        let mut told: Vec<&str> = Vec::new();
        for (m, part) in self.h.members() {
            let ((a, da), (b, db)) = (self.c.see(m.a), self.c.see(m.b));
            if part.kind != PartKind::Hip || !self.along_ridge || da.max(db) < self.c.deep {
                continue;
            }
            // Its lower edge stands free under the rafters before it.
            let way = [b[0] - a[0], b[1] - a[1]];
            let k = if (a[0] + b[0]) / 2.0 < middle {
                1.0
            } else {
                -1.0
            };
            let mut ways = Vec::new();
            for down in [7.0, 11.0, 16.0, 22.0, 28.0] {
                for t in [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8] {
                    let mut at = plus(a, way, t);
                    at[1] += p.mm(0.7);
                    ways.push((at, [k * down * 0.6, -down]));
                }
            }
            // What it is made of is told once.
            let name = if told.contains(&&*m.mark) {
                m.mark.clone()
            } else {
                told.push(&m.mark);
                format!("{} {}", m.mark, w.made(&part.made))
            };
            self.pointed(p, &name, &ways);
        }
    }

    /// The marks of the members with their sections and slopes.
    fn names(&mut self, p: &mut Paper) {
        let w = words();
        // Purlins first: they stand in one place.
        for (m, part, at) in self.through() {
            let high = part.made.h_mm;
            let half = side(&part.made) / 2.0;
            let name = match part.kind {
                PartKind::Purlin | PartKind::Ridge => format!("{} {}", m.mark, w.made(&part.made)),
                PartKind::Plate => m.mark.clone(),
                _ => continue,
            };
            let long = p.mm(wide(&name) * 2.5) / 2.0;
            if part.kind == PartKind::Ridge {
                self.over_ridge(p, &name, [at[0], at[1] + high / 2.0]);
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
                self.pointed(p, &name, &ways);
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
                    if short || !self.free_word(p, &name, &places, way) {
                        let places = along.map(|k| on(k * 0.4));
                        self.word(p, &m.mark, &places, way);
                    }
                }
                PartKind::Ridge => {
                    let top = a[1] + part.made.h_mm;
                    let places = [
                        [mid[0], a[1] - p.mm(3.6)],
                        [mid[0], a[1] - p.mm(8.0)],
                        [mid[0], a[1] - p.mm(12.0)],
                        [mid[0], top + p.mm(6.0)],
                    ];
                    self.word(p, &name, &places, [1.0, 0.0]);
                }
                _ => {}
            }
        }
    }

    /// The axes the plane crosses, with their marks and what is between them.
    fn axes(&mut self, p: &mut Paper) {
        let [_, z0, _, z1] = self.reach;
        let axes = &self.h.axes[usize::from(!self.c.along_x)];
        let low = z0 - p.mm(UNDER - 5.0);
        let mut points: Vec<P2> = Vec::new();
        for (v, _) in axes {
            p.axis([*v, low + p.mm(BUBBLE_END)], [*v, z0 + 0.35 * (z1 - z0)]);
            points.push([*v, z0]);
        }
        let marks: Vec<(P2, &str)> = axes.iter().map(|(v, l)| ([*v, low], &**l)).collect();
        p.bubbles(&marks, [0.0, -1.0]);
        // With how far the roof goes beyond the outer ones.
        let k = usize::from(!self.c.along_x);
        let edge = [self.h.edge[k], self.h.edge[k + 2]].map(|v| [v, z0]);
        let all: Vec<P2> = points.iter().copied().chain(edge).collect();
        let on = [0.0, z0 - p.mm(9.0)];
        p.chain(&all, [1.0, 0.0], on);
        for b in p.numbers(&all, [1.0, 0.0], on, false) {
            self.taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        if points.len() > 2 {
            let ends = [points[0], points[points.len() - 1]];
            p.chain(&ends, [1.0, 0.0], [0.0, z0 - p.mm(17.0)]);
        }
    }

    /// The heights by the zero of the house, on the right of the section: these, and those of
    /// the purlins that are cut.
    fn heights(&mut self, p: &mut Paper, mut at: Vec<f64>) {
        let [_, _, x1, _] = self.reach;
        let through = self.through();
        let tops = through.iter().filter(|t| t.1.kind == PartKind::Purlin);
        at.extend(tops.map(|(_, part, q)| q[1] + part.made.h_mm));
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 2.0);
        let mut last = f64::MIN;
        for z in at {
            // Two heights need room for their numbers.
            if z - last < p.mm(6.0) {
                continue;
            }
            last = z;
            let x = x1 + p.mm(12.0);
            p.line([x1 + p.mm(3.0), z], [x + p.mm(5.0), z], "TEXT", Ink::Thin);
            let value = metres(z);
            p.level([x, z], &value, true);
            let far = [x + p.mm(wide(&value) * 2.5 + 2.0), z + p.mm(8.0)];
            self.taken.take([x1 + p.mm(3.0), z - p.mm(0.5)], far);
        }
    }

    /// Where the joints are that this section shows.
    fn joints(&mut self, p: &mut Paper, refs: &Refs, section: usize) {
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
            super::plan::call(
                p,
                &mut self.taken,
                at,
                out,
                &refs.numbers[i],
                &refs.sheets[i],
            );
        }
    }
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
