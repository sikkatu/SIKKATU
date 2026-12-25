// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether the bars of the beams and the columns pass each other where they meet (PR 5.2): a
//! part of the check `design`, for a design without a list of its bars; where there is one the
//! check `bars` looks at each of them.
//!
//! Every bar is laid where the file of the design has it. Where a beam goes over a column its
//! bars go between those of the column; where two beams cross, the bars of one lie over those of
//! the other. A bar with ribs is thicker than its number, and is counted so.

use std::collections::BTreeMap;

use sikkatu_model::design::{Design, LineBars, MoreBars};
use sikkatu_model::{GrdId, Node, Project};

/// How many times thicker a bar is than its number says: its ribs.
const RIBS: f64 = 1.08;
/// By less than this two bars may be in each other's way: a hand moves them apart, mm.
const BY_HAND: f64 = 1.0;
/// A support is no wider than twice this, mm: so far past the reach of its bars they are
/// looked for.
const SUPPORT: f64 = 250.0;

/// Two parts whose bars are in each other's way, and by how much, mm.
#[derive(Clone, Debug, PartialEq)]
pub struct InTheWay {
    pub a: String,
    pub b: String,
    pub short: f64,
}

/// A bar of a beam at a place: how far beside the axis its middle is, from where to where it is
/// in height, and how thick.
struct Lies {
    span: String,
    beside: f64,
    z: [f64; 2],
    d: f64,
}

struct Span {
    id: String,
    /// From where to where along the line.
    from: i64,
    to: i64,
    b: f64,
    h: f64,
}

/// A line of beams where it is.
struct Laid<'a> {
    bars: &'a LineBars,
    across: i64,
    top: f64,
    spans: Vec<Span>,
}

impl Laid<'_> {
    fn has(&self, at: i64) -> bool {
        self.spans.iter().any(|s| (s.from..=s.to).contains(&at))
    }

    /// Whether the line ends there.
    fn ends(&self, at: i64) -> bool {
        self.spans.first().is_some_and(|s| s.from == at)
            || self.spans.last().is_some_and(|s| s.to == at)
    }

    /// The bars of a face with two in its corners: how far beside the axis and how deep from
    /// the near side of the first row each is, and how thick.
    fn face(&self, b: f64, tie: f64, corner: i64, more: Option<MoreBars>) -> Vec<[f64; 3]> {
        let c = corner as f64;
        let half = |d: f64| b / 2.0 - self.bars.beside_mm as f64 - tie - d / 2.0;
        let mut out = vec![[-half(c), 0.0, c], [half(c), 0.0, c]];
        let Some(m) = more else {
            return out;
        };
        let d = m.d_mm as f64;
        let first = m.n - m.second.min(m.n);
        for i in 1..=first {
            let x = -half(c) + 2.0 * half(c) * f64::from(i) / f64::from(first + 1);
            out.push([x, 0.0, d]);
        }
        for i in 0..m.second {
            let x = match m.second {
                1 => 0.0,
                n => -half(d) + 2.0 * half(d) * f64::from(i) / f64::from(n - 1),
            };
            out.push([x, self.bars.row_mm as f64, d]);
        }
        out
    }

    /// The bars there are at a place of the line; at the top only, when `top`.
    fn at(&self, at: i64, tie: f64, top: bool) -> Vec<Lies> {
        let mut out = Vec::new();
        for (i, s) in self.spans.iter().enumerate() {
            if !(s.from..=s.to).contains(&at) {
                continue;
            }
            let more = [(i, s.from), (i + 1, s.to)].into_iter().find_map(|(j, x)| {
                let q = self.bars.supports.get(j)?;
                let near = (at - x).abs() as f64 <= q.reach_mm.0 + SUPPORT;
                q.more.filter(|_| near)
            });
            let mut face = |up: bool, over: i64, corner: i64, more: Option<MoreBars>| {
                for [beside, deep, d] in self.face(s.b, tie, corner, more) {
                    let near = over as f64 + tie + deep;
                    let thick = d * RIBS;
                    let z = match up {
                        true => [self.top - near - thick, self.top - near],
                        false => [self.top - s.h + near, self.top - s.h + near + thick],
                    };
                    out.push(Lies {
                        span: s.id.clone(),
                        beside,
                        z,
                        d,
                    });
                }
            };
            face(true, self.bars.over_mm, self.bars.top_d_mm, more);
            if !top {
                let more = self.bars.spans[i].more;
                face(false, self.bars.under_mm, self.bars.bottom_d_mm, more);
            }
        }
        out
    }
}

/// The lines of the design where they are; those whose beams the model has.
fn laid<'a>(p: &Project, d: &'a Design) -> Vec<Laid<'a>> {
    let axes: BTreeMap<&GrdId, i64> = p.grid.iter().map(|g| (&g.id, g.pos_mm.0)).collect();
    let s = &p.structure;
    let size = |id: &sikkatu_model::SecId| {
        let q = p.lib.sections.iter().find(|q| &q.id == id)?;
        Some((q.b_mm.0 as f64, q.h_mm.0 as f64))
    };
    let of = |id: &str| -> Option<(&Node, &Node, f64, (f64, f64))> {
        if let Some(b) = s.beams.iter().find(|b| b.id.as_str() == id) {
            let level = p.levels.iter().find(|l| l.id == b.level)?;
            return Some((&b.a, &b.b, b.top(level).0 as f64, size(&b.section)?));
        }
        let f = s.footings.iter().find(|f| f.id.as_str() == id)?;
        let size = size(f.section.as_ref()?)?;
        Some((f.a.as_ref()?, f.b.as_ref()?, f.top_z_mm.0 as f64, size))
    };
    let line = |l: &'a LineBars| -> Option<Laid<'a>> {
        let mut spans = Vec::new();
        let (mut across, mut top) = (0, 0.0);
        for q in &l.spans {
            let (a, b, z, (width, high)) = of(&q.id)?;
            let along = |n: &Node| axes.get(if l.along_x { &n.x } else { &n.y }).copied();
            let (u, v) = (along(a)?, along(b)?);
            across = *axes.get(if l.along_x { &a.y } else { &a.x })?;
            top = z;
            spans.push(Span {
                id: q.id.clone(),
                from: u.min(v),
                to: u.max(v),
                b: width,
                h: high,
            });
        }
        Some(Laid {
            bars: l,
            across,
            top,
            spans,
        })
    };
    d.lines.iter().filter_map(line).collect()
}

/// The parts whose bars are in each other's way, each pair once with the worst of its bars.
pub fn joints(p: &Project, d: &Design) -> Vec<InTheWay> {
    let tie = d.steel.ties.d_mm as f64;
    let mut found: BTreeMap<(String, String), f64> = BTreeMap::new();
    let mut put = |a: &str, b: &str, short: f64| {
        if short > BY_HAND {
            let key = if a < b { (a, b) } else { (b, a) };
            let had = found.entry((key.0.to_string(), key.1.to_string()));
            let had = had.or_insert(0.0);
            *had = had.max(short);
        }
    };
    let lines = laid(p, d);
    let axis = |id: &GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
    for c in &p.structure.columns {
        let bars = d.columns.iter().find(|q| q.id == c.id);
        let section = p.lib.sections.iter().find(|s| s.id == c.section);
        let (Some(q), Some(s), Some(x), Some(y)) =
            (bars, section, axis(&c.node.x), axis(&c.node.y))
        else {
            continue;
        };
        let (b, h) = (s.b_mm.0 as f64, s.h_mm.0 as f64);
        let [wide, high] = if c.rotation_deg == 90 { [h, b] } else { [b, h] };
        let thick = q.bars.d_mm as f64;
        let edge = q.cover_mm as f64 + tie + thick / 2.0;
        let side = q.bars.n / 4 + 1;
        // Where the bars stand along a side, from its middle: some of those of the other two
        // sides stand in the same rows.
        let rows = |long: f64| {
            (0..side).map(move |i| {
                let step = (long - 2.0 * edge) / f64::from(side - 1);
                -long / 2.0 + edge + step * f64::from(i)
            })
        };
        for l in &lines {
            let (at, across, over) = match l.bars.along_x {
                true => (x, y, high),
                false => (y, x, wide),
            };
            let through = l.top > c.bottom_z_mm.0 as f64 && l.top <= c.top_z_mm.0 as f64 + 1.0;
            if l.across != across || !l.has(at) || !through {
                continue;
            }
            for bar in l.at(at, tie, false) {
                for row in rows(over) {
                    let apart = (bar.beside - row).abs() - (bar.d + thick) / 2.0 * RIBS;
                    put(&bar.span, c.id.as_str(), -apart);
                }
            }
        }
    }
    for (i, l) in lines.iter().enumerate() {
        for m in &lines[i + 1..] {
            if l.bars.along_x != m.bars.along_x {
                if !(l.has(m.across) && m.has(l.across)) {
                    continue;
                }
                for u in l.at(m.across, tie, false) {
                    for v in m.at(l.across, tie, false) {
                        put(&u.span, &v.span, u.z[1].min(v.z[1]) - u.z[0].max(v.z[0]));
                    }
                }
                continue;
            }
            // Two lines that end at one support from its two sides: their top bars go to its
            // far sides, past each other.
            let ends = [&l.spans, &m.spans].map(|s| s.iter().flat_map(|s| [s.from, s.to]));
            let [mut of_l, of_m] = ends;
            let of_m: Vec<i64> = of_m.collect();
            let at = of_l.find(|x| l.ends(*x) && m.ends(*x) && of_m.contains(x));
            let Some(at) = at.filter(|_| l.across == m.across && l.top == m.top) else {
                continue;
            };
            for u in l.at(at, tie, true) {
                for v in m.at(at, tie, true) {
                    let level = u.z[1].min(v.z[1]) - u.z[0].max(v.z[0]);
                    let apart = (u.beside - v.beside).abs() - (u.d + v.d) / 2.0 * RIBS;
                    put(&u.span, &v.span, level.min(-apart));
                }
            }
        }
    }
    let all = found.into_iter();
    all.map(|((a, b), short)| InTheWay { a, b, short })
        .collect()
}
