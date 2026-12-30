// SPDX-License-Identifier: AGPL-3.0-or-later
//! The flanks of the grade beams a facing of bricks stands on (PR 4.9), a part of the check
//! `bars` ([`crate::bars`]). It shares no code with the choice of their bars and looks at them
//! where they lie:
//!
//! * the loads of the model beside the axis of a beam stand on the bars of its flank, with their
//!   lever about that axis where they are farther out than the bars;
//! * a flank holds when the moments its bars take at every place, and over its supports, together
//!   reach the moment of a beam alone (the static theorem of plasticity); a bar counts by how
//!   far it goes on past the place;
//! * its concrete and the outer legs of its rings hold the shear force, and the upper sides of
//!   the rings all that turns it down beside the beam;
//! * at each column what the flanks beside it bring hangs on the hooks that go round their lower
//!   bars, and the upper sides of these, held in the column, keep the bracket from turning down:
//!   by a quarter more than its moment at the face of the column, as short brackets are made.

use sikkatu_model::facade::flank_rect;
use sikkatu_model::rebar::Role;
use sikkatu_model::{Footing, GrdId, Issue, Load, Node, Xy};

use crate::bars::{Solid, P3, RIBS};
use crate::cages::{corners, in_corner};
use crate::design::{area, broken, over, texts, Judge, Made, APART};

/// A ring may stand so far aside of its place to pass a bar, mm.
const ASIDE: f64 = 80.0;
/// The arm of the forces in a bracket, by its depth, and how many times the moment at the face of
/// its column the upper bars of a short one are asked for.
const ARM: f64 = 0.9;
const SHORT: f64 = 1.25;

/// A line of load: from where to where along the beam, N/mm there with the factor of its case, and
/// how far it is from the axis.
struct Laid {
    from: f64,
    to: f64,
    heavy: [f64; 2],
    off: f64,
}

/// A flank as the model has it.
struct Flank<'m> {
    f: &'m Footing,
    concrete: &'m str,
    /// The axis its beam goes along.
    k: usize,
    /// Which way it is from the axis of the beam, and where that is.
    out: f64,
    axis: f64,
    /// From where to where it goes along the beam; its two sides from the axis.
    long: [f64; 2],
    near: f64,
    far: f64,
    top: f64,
    h: f64,
    /// The middles of the columns at the ends of the beam, and their faces; half of their sides
    /// across it; half of the width of the beam across there that it runs into, if any.
    nodes: [f64; 2],
    faces: [f64; 2],
    posts: [f64; 2],
    crossed: [f64; 2],
    loads: Vec<Laid>,
}

/// The bars of a flank: how far from the axis of the beam their middle is, and how thick the
/// concrete outside of the outer ones is.
struct Bars<'s, 'a> {
    all: Vec<&'s Solid<'a>>,
    rings: Vec<&'s Solid<'a>>,
    centre: f64,
}

fn reach(s: &Solid, k: usize) -> [f64; 2] {
    let of = s.line.iter().map(|p| p[k]);
    [
        of.clone().fold(f64::INFINITY, f64::min),
        of.fold(f64::NEG_INFINITY, f64::max),
    ]
}

impl<'m> Flank<'m> {
    fn read(j: &'m Judge, f: &'m Footing) -> Option<Flank<'m>> {
        let p = j.model;
        let r = flank_rect(p, f)?;
        let (a, b) = (f.a.as_ref()?, f.b.as_ref()?);
        let k = usize::from(a.y != b.y);
        let grid = |id: &GrdId| {
            p.grid
                .iter()
                .find(|g| &g.id == id)
                .map(|g| g.pos_mm.0 as f64)
        };
        let place = |n: &Node| Some([grid(&n.x)?, grid(&n.y)?]);
        let [width, h] = j.size(f.section.as_ref()?)?;
        let half = |n: &Node, k: usize| -> f64 {
            let c = p.structure.columns.iter().find(|c| &c.node == n);
            let s = c.and_then(|c| j.size(&c.section).map(|s| (s, c.rotation_deg == 90)));
            s.map_or(0.0, |(s, turned)| s[if turned { 1 - k } else { k }] / 2.0)
        };
        let ends = [a, b].map(|n| place(n).map(|q| (q[k], half(n, k), half(n, 1 - k))));
        let (one, two) = (ends[0]?, ends[1]?);
        let (low, high) = if one.0 <= two.0 {
            (one, two)
        } else {
            (two, one)
        };
        let axis = place(a)?[1 - k];
        let sides = [[r.x0, r.x1], [r.y0, r.y1]].map(|v| v.map(|v| v as f64));
        let across = sides[1 - k].map(|v| v - axis);
        let out = if across[0] + across[1] > 0.0 {
            1.0
        } else {
            -1.0
        };
        let far = across[0].abs().max(across[1].abs());
        let middle = axis + out * (width / 2.0 + far) / 2.0;
        let crossed = |node: f64| -> f64 {
            let wide = |o: &Footing| {
                let (a, b) = (place(o.a.as_ref()?)?, place(o.b.as_ref()?)?);
                let goes = [a[1 - k].min(b[1 - k]), a[1 - k].max(b[1 - k])];
                let there = a[k] == node && b[k] == node;
                let there = there && goes[0] <= middle && middle <= goes[1];
                let [wide, _] = j.size(o.section.as_ref()?)?;
                there.then_some(wide / 2.0)
            };
            p.structure
                .footings
                .iter()
                .filter_map(wide)
                .fold(0.0, f64::max)
        };
        let at = |q: &Xy| {
            let q = [q.0 .0 as f64, q.1 .0 as f64];
            [q[k], (q[1 - k] - axis).abs()]
        };
        let mut loads = Vec::new();
        for c in &p.loads.cases {
            for l in &c.loads {
                let Load::Line { on, a, b, kn_m, .. } = l else {
                    continue;
                };
                let ([u, off], [w, _]) = (at(a), at(b));
                if on != f.id.as_str() || off < 1.0 || u == w {
                    continue;
                }
                let [q, r] = kn_m.map(|q| q.0 * c.gamma_f.0);
                loads.push(Laid {
                    from: u.min(w),
                    to: u.max(w),
                    heavy: if u < w { [q, r] } else { [r, q] },
                    off,
                });
            }
        }
        Some(Flank {
            f,
            concrete: j.concrete(&f.material)?,
            k,
            out,
            axis,
            long: sides[k],
            near: width / 2.0,
            far,
            top: f.top_z_mm.0 as f64,
            h,
            nodes: [low.0, high.0],
            faces: [low.0 + low.1, high.0 - high.1],
            posts: [low.2, high.2],
            crossed: [low.0, high.0].map(crossed),
            loads,
        })
    }

    fn bars<'s, 'a>(&self, all: &'s [Solid<'a>]) -> Bars<'s, 'a> {
        let within = |s: &&Solid| {
            s.line.iter().all(|p| {
                let v = (p[1 - self.k] - self.axis) * self.out;
                (0.0..=self.far).contains(&v) && self.top - self.h <= p[2] && p[2] <= self.top
            })
        };
        let along = |s: &&Solid| {
            let [a, b] = reach(s, self.k);
            a < self.faces[1] && self.faces[0] < b
        };
        let bars = all.iter().filter(|s| s.set.role == Role::Flank);
        let bars: Vec<&Solid> = bars.filter(within).filter(along).collect();
        let id = self.f.id.as_str();
        let rings = all.iter().filter(|s| s.set.role == Role::FlankRing);
        let rings = rings.filter(|s| s.set.part() == id).collect();
        let (mut whole, mut turned) = (0.0, 0.0);
        for s in &bars {
            let one = area(s.position.d_mm);
            whole += one;
            turned += one * (s.line[0][1 - self.k] - self.axis).abs();
        }
        Bars {
            all: bars,
            rings,
            centre: if whole > 0.0 { turned / whole } else { 0.0 },
        }
    }

    /// A corner of a ring at the side of the flank without a bar in it.
    fn loose(&self, bars: &Bars) -> Option<Issue> {
        /// The corners of its rings are so near to its side; the lower bars lie in the bends of
        /// the hooks, which are wider, by so much farther from them, mm.
        const SIDE: f64 = 80.0;
        const HOOKED: f64 = 30.0;
        let away = |p: &P3| (p[1 - self.k] - self.axis) * self.out;
        let empty = |ring: &&&Solid| {
            let all = corners(ring).unwrap_or_default();
            let mut outer = all.iter().filter(|p| away(p) > self.far - SIDE);
            outer.any(|p| {
                !bars.all.iter().any(|s| {
                    let [a, b] = reach(s, self.k);
                    let q = s.line[0];
                    let (v, z) = (q[1 - self.k] - p[1 - self.k], q[2] - p[2]);
                    let lower = if p[2] < self.top - self.h / 2.0 {
                        HOOKED
                    } else {
                        0.0
                    };
                    let near = in_corner(ring, RIBS * s.position.d_mm as f64) + lower;
                    a <= p[self.k] && p[self.k] <= b && (v * v + z * z).sqrt() <= near
                })
            })
        };
        let first = bars.rings.iter().find(empty)?;
        Some(broken(&first.id(), "loose", &texts().loose, 0.0, 1.0))
    }

    /// The loads on it in small parts: where each is and how heavy, by what `of` says of a line.
    fn parts(&self, [a, b]: [f64; 2], of: impl Fn(&Laid) -> f64) -> Vec<(f64, f64)> {
        const LONG: f64 = 40.0;
        let mut out = Vec::new();
        for l in &self.loads {
            let (from, to) = (l.from.max(a), l.to.min(b));
            if to - from < 1.0 {
                continue;
            }
            let n = ((to - from) / LONG).ceil();
            let one = (to - from) / n;
            for i in 0..n as u32 {
                let u = from + one * (f64::from(i) + 0.5);
                let t = (u - l.from) / (l.to - l.from);
                let q = l.heavy[0] + (l.heavy[1] - l.heavy[0]) * t;
                out.push((u, q * one * of(l)));
            }
        }
        out
    }

    /// The moment its bars of a face take at a place, N·mm.
    fn takes(&self, bars: &Bars, top: bool, u: f64, m: &Made, whole: &dyn Fn(i64) -> f64) -> f64 {
        let middle = self.top - self.h / 2.0;
        let (mut pull, mut high) = (0.0, 0.0);
        for s in &bars.all {
            let z = s.line[0][2];
            let [a, b] = reach(s, self.k);
            let past = (u - a).min(b - u);
            if (z > middle) != top || past <= 0.0 {
                continue;
            }
            let one = area(s.position.d_mm) * m.rs * (past / whole(s.position.d_mm)).min(1.0);
            pull += one;
            high += one * z;
        }
        if pull <= 0.0 {
            return 0.0;
        }
        let z = high / pull;
        let deep = if top {
            z - self.top + self.h
        } else {
            self.top - z
        };
        let pressed = pull / (m.rb * (self.far - self.near));
        (pull * (deep - pressed / 2.0)).max(0.0)
    }
}

/// Whether another flank of the same line goes on from this one at its end `end`.
fn goes_on(all: &[Flank], f: &Flank, end: usize) -> bool {
    all.iter().any(|o| {
        let same = o.k == f.k && o.axis == f.axis && o.out == f.out && o.far == f.far;
        same && o.f.id != f.f.id && (o.long[1 - end] - f.long[end]).abs() < 1.0
    })
}

/// How a flank is held between its supports: how much of the strength of its bars is asked for
/// there, and what the moments over them add to what it presses the first support with and take
/// from the last, N.
fn bent(all: &[Flank], f: &Flank, bars: &Bars, m: &Made, whole: &dyn Fn(i64) -> f64) -> [f64; 2] {
    let [a, b] = f.faces;
    let long = b - a;
    let parts = f.parts(f.faces, |l| (l.off / bars.centre).max(1.0));
    // Over the supports it goes on past.
    let over_support = [0usize, 1].map(|end| match goes_on(all, f, end) {
        true => f.takes(bars, true, f.faces[end], m, whole),
        false => 0.0,
    });
    // By how each part of the load bends a beam alone at a place.
    let alone = |x: f64| -> f64 {
        let one = |(u, q): &(f64, f64)| q * (x.min(*u) - a) * (b - x.max(*u)) / long;
        parts.iter().map(one).sum()
    };
    let mut worst = 0.0f64;
    // How much of what is over the supports has to be there for the rest to hold.
    let mut leans = 0.0f64;
    for i in 1..40 {
        let s = f64::from(i) / 40.0;
        let x = a + long * s;
        let (asked, takes) = (alone(x), f.takes(bars, false, x, m, whole));
        let more = over_support[0] * (1.0 - s) + over_support[1] * s;
        worst = worst.max(asked / (takes + more).max(1.0));
        if more > 0.0 {
            leans = leans.max((asked - takes) / more);
        }
    }
    let turn = leans.clamp(0.0, 1.0) * (over_support[0] - over_support[1]) / long;
    [worst, turn]
}

/// What a flank brings to the columns at its ends, N.
fn bears(f: &Flank, centre: f64, turn: f64) -> [f64; 2] {
    let [a, b] = f.nodes;
    let parts = f.parts(f.long, |l| (l.off / centre).max(1.0));
    let left: f64 = parts.iter().map(|(u, q)| q * (b - u) / (b - a)).sum();
    let all: f64 = parts.iter().map(|p| p.1).sum();
    [left + turn, all - left - turn]
}

fn flank(j: &Judge, all: &[Flank], f: &Flank, bars: &Bars) -> Vec<Issue> {
    let (id, t) = (f.f.id.as_str(), texts());
    let mut out = Vec::new();
    let Some(m) = j.made(f.concrete, true, false) else {
        return out;
    };
    if bars.all.is_empty() || bars.rings.is_empty() {
        let has = usize::from(!bars.all.is_empty()) + usize::from(!bars.rings.is_empty());
        return vec![broken(id, "missing", &t.missing, has as f64, 2.0)];
    }
    out.extend(f.loose(bars));
    let details = j.details();
    let rbt = j.norms.concrete(f.concrete).map_or(1.0, |c| c.rbt_mpa);
    let whole = |d: i64| details.whole_length(d as f64, true, m.rs, rbt);
    let [a, b] = f.faces;
    let [worst, turn] = bent(all, f, bars, &m, &whole);
    if worst > 1.0 + APART {
        out.push(over(id, "strength", &t.strength, worst));
    }
    // At the faces of its supports: what a beam alone presses them with, and what the moments over
    // them add.
    let parts = f.parts(f.faces, |l| (l.off / bars.centre).max(1.0));
    let left: f64 = parts.iter().map(|(u, q)| q * (b - u) / (b - a)).sum();
    let right = parts.iter().map(|p| p.1).sum::<f64>() - left;
    let v = (left + turn).max(right - turn);
    let deep = bars.all.iter().map(|s| {
        let z = s.line[0][2];
        (z - f.top + f.h).max(f.top - z)
    });
    let h0 = deep.fold(f64::INFINITY, f64::min);
    // Those between the columns: past the last of them there are more.
    let middle = |s: &&Solid| (reach(s, f.k)[0] + reach(s, f.k)[1]) / 2.0;
    let mut at: Vec<f64> = bars
        .rings
        .iter()
        .map(middle)
        .filter(|u| a < *u && *u < b)
        .collect();
    at.sort_by(f64::total_cmp);
    let gaps = [&[a][..], &at, &[b]].concat();
    let widest = gaps.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
    let web = [f.far - f.near, h0];
    let used = j.torn(f.concrete, web, v, (1.0, widest - ASIDE));
    if used > 1.0 + APART {
        out.push(over(id, "shear", &t.shear, used));
    }
    // The upper sides of the rings hold what turns it down at the side of the beam.
    let ties = &j.design.steel.ties;
    let high = bars.rings.iter().map(|s| {
        s.line
            .iter()
            .map(|p| p[2])
            .fold(f64::NEG_INFINITY, f64::max)
    });
    let arm = ARM * (high.fold(f64::INFINITY, f64::min) - f.top + f.h);
    let holds = ties.mpa.0 * area(ties.d_mm) * arm;
    let turns = |a: f64, b: f64| -> f64 {
        let of = f.parts([a, b], |l| (l.off - f.near).max(0.0));
        of.iter().map(|p| p.1).sum::<f64>()
    };
    let rule = &details.step;
    let most = (rule.plain_depths * h0).min(rule.plain_mm);
    let mut wide: Option<(f64, f64)> = None;
    for w in gaps.windows(2) {
        let has = w[1] - w[0];
        let needs = most.min(has * holds / turns(w[0], w[1]).max(1.0));
        let more = has - needs - ASIDE;
        if more > 0.0 && wide.is_none_or(|(h, n)| more > h - n - ASIDE) {
            wide = Some((has, needs));
        }
    }
    if let Some((has, needs)) = wide {
        out.push(broken(id, "step", &t.step, has, needs));
    }
    out
}

/// What the hooks at the end `end` of a flank hold: the shares used of their legs, on which hangs
/// what it brings there with the flank beside it, and of their upper sides.
fn hangs(
    j: &Judge,
    f: &Flank,
    (end, bars): (usize, &Bars),
    brings: f64,
    solids: &[Solid],
) -> [f64; 2] {
    let steel = j.norms.rebar(&j.design.steel.class);
    let (Some(steel), Some(m)) = (steel, j.made(f.concrete, true, false)) else {
        return [0.0; 2];
    };
    let rbt = j.norms.concrete(f.concrete).map_or(1.0, |c| c.rbt_mpa);
    let (node, post) = (f.nodes[end], f.posts[end]);
    let beside = (f.faces[end] - node).abs();
    let bottom = bars
        .all
        .iter()
        .map(|s| s.line[0][2])
        .fold(f64::INFINITY, f64::min);
    // The legs, how much of them holds in the column, and how high the lowest of their upper
    // sides is.
    let (mut legs, mut held, mut high) = (0.0, 0.0, f.top);
    for s in solids.iter().filter(|s| s.set.role == Role::FlankHook) {
        let out = |p: &[f64; 3]| (p[1 - f.k] - f.axis) * f.out;
        let [u, _] = reach(s, f.k);
        let far = s.line.iter().map(out).fold(f64::NEG_INFINITY, f64::max);
        let near = s.line.iter().map(out).fold(f64::INFINITY, f64::min);
        let low = s.line.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let z = s
            .line
            .iter()
            .map(|p| p[2])
            .fold(f64::NEG_INFINITY, f64::max);
        let here = (u - node).abs() <= beside && z <= f.top && f.top - f.h <= low;
        // Round the bars of the flank.
        if here && far <= f.far && far > bars.centre && low < bottom {
            let whole = j
                .details()
                .whole_length(s.position.d_mm as f64, true, m.rs, rbt);
            legs += area(s.position.d_mm);
            held += area(s.position.d_mm) * ((post - near) / whole).clamp(0.0, 1.0);
            high = high.min(z);
        }
    }
    let arm = ARM * (high - f.top + f.h);
    let lever = SHORT * (bars.centre - post).max(0.0);
    [
        brings / (legs * steel.rsw_mpa).max(1.0),
        brings * lever / arm / (held * m.rs).max(1.0),
    ]
}

/// The columns the flanks hang on.
fn hung(j: &Judge, all: &[Flank], bars: &[Bars], solids: &[Solid]) -> Vec<Issue> {
    let mut out = Vec::new();
    let brings: Vec<[f64; 2]> = all
        .iter()
        .zip(bars)
        .map(|(f, bars)| {
            let Some(m) = j
                .made(f.concrete, true, false)
                .filter(|_| !bars.all.is_empty())
            else {
                return [0.0; 2];
            };
            let rbt = j.norms.concrete(f.concrete).map_or(1.0, |c| c.rbt_mpa);
            let whole = |d: i64| j.details().whole_length(d as f64, true, m.rs, rbt);
            bears(f, bars.centre, bent(all, f, bars, &m, &whole)[1])
        })
        .collect();
    for (i, (f, own)) in all.iter().zip(bars).enumerate() {
        for end in [0usize, 1] {
            // The flank beside it hangs on the same hooks; its end is looked at once.
            let beside = all.iter().position(|o| {
                let same = o.k == f.k && o.axis == f.axis && o.out == f.out;
                same && o.f.id != f.f.id && (o.nodes[1 - end] - f.nodes[end]).abs() < 1.0
            });
            if own.all.is_empty() || (end == 0 && beside.is_some()) {
                continue;
            }
            let way = [-1.0, 1.0][end];
            let half = (f.faces[end] - f.nodes[end]).abs();
            if beside.is_none() && (f.long[end] - f.nodes[end]) * way < half / 2.0 {
                // It ends before the column, at the side of a beam: its lower bars go on into that,
                // and what it brings there pulls them.
                let Some(m) = j.made(f.concrete, true, false) else {
                    continue;
                };
                let rbt = j.norms.concrete(f.concrete).map_or(1.0, |c| c.rbt_mpa);
                // From the side of that beam.
                let side = f.nodes[end] - way * f.crossed[end];
                let holds = own.all.iter().filter(|s| s.line[0][2] < f.top - f.h / 2.0);
                let holds = holds.map(|s| {
                    let d = s.position.d_mm;
                    let past = (reach(s, f.k)[end] - side) * way;
                    let whole = j.details().whole_length(d as f64, true, m.rs, rbt);
                    area(d) * m.rs * (past / whole).clamp(0.0, 1.0)
                });
                let used = brings[i][end] / holds.sum::<f64>().max(1.0);
                if used > 1.0 + APART {
                    let has = (100.0 / used).floor();
                    out.push(broken(f.f.id.as_str(), "short", &texts().short, has, 100.0));
                }
                continue;
            }
            let more = beside.map_or(0.0, |o| brings[o][1 - end]);
            let [legs, upper] = hangs(j, f, (end, own), brings[i][end] + more, solids);
            let used = legs.max(upper);
            let (id, t) = (f.f.id.as_str(), texts());
            if used > 100.0 {
                out.push(broken(id, "missing", &t.missing, 0.0, 2.0));
            } else if used > 1.0 + APART {
                out.push(over(id, "strength", &t.strength, used));
            }
        }
    }
    out
}

/// The findings about the flanks of the house.
pub(crate) fn flanks(j: &Judge, solids: &[Solid]) -> Vec<Issue> {
    let all = j.model.structure.footings.iter();
    let all: Vec<Flank> = all.filter_map(|f| Flank::read(j, f)).collect();
    let bars: Vec<Bars> = all.iter().map(|f| f.bars(solids)).collect();
    let mut out: Vec<Issue> = Vec::new();
    for (f, bars) in all.iter().zip(&bars) {
        out.extend(flank(j, &all, f, bars));
    }
    out.extend(hung(j, &all, &bars, solids));
    out
}
