// SPDX-License-Identifier: AGPL-3.0-or-later
//! The flanks of the grade beams a facing of bricks stands on (PR 4.9).
//!
//! A facing stands beside the axis of its grade beam and would twist it. So the beam is as wide as
//! the outside of the facing, and what it is wider by, the flank, goes from column to column as a
//! beam of its own with its own bars, the same at the top and at the bottom. Rings go round the
//! flank and the beam together: two strips side by side that are tied to each other. What stands
//! farther out than the bars of the flank has its lever about the axis of the beam: the flank is
//! asked for that much more than its load, and the beam for less than it is reinforced for anyway.
//!
//! Over its supports a flank that goes on is bent the other way, and gives there what it does not
//! have to take in the span: with the same bars at both faces four fifths of the moment of a beam
//! alone are enough for both ([`GOES_ON`]).
//!
//! A flank passes its columns outside and hangs on them: the caps may lie deeper than its underside.
//! At each column it is a short bracket. Hooks lift what it brings there: they go under its lower
//! bars, up outside of the outer ones, and across under the upper bars of the beams through the
//! column, between its bars, as far as they need to hold.

use sikkatu_model::catalog::wall_data;
use sikkatu_model::facade::flank_rect;
use sikkatu_model::rebar::Role;
use sikkatu_model::{Load, Project, Xy};
use sikkatu_norms::Duration;

use crate::beam::{Judge, Line};
use crate::courses::Course;
use crate::crack::{as_made, Opens, Pulled};
use crate::house::{Beam, Chosen, House, Refused};
use crate::laps::{Pieces, TooLong};
use crate::practice::{area, practice};
use crate::rod::{times, P3};
use crate::section::{materials, Forces, Section};
use crate::shape::{Bar, Shape};
use crate::shear::{Stirrups as Legs, Web};
use crate::yard::{stations, Lay, Row, Stirrups, Yard};

/// What of the moment of a beam alone the bars of a flank hold that goes on past a support, at
/// both faces. The most over the middle support of two spans is all of it and in the span 0.56:
/// a fifth of the first moves into the second.
const GOES_ON: f64 = 0.8;
/// For four fifths of it to be enough in the span at an end of a line the moment over its one inner
/// support has to be 4·(1 - √0.8) = 0.42 of the moment of a beam alone, with a little to spare.
const LEANS: f64 = 0.45;
/// How much of the sag of a beam alone a flank has that goes on.
const SAGS_ON: f64 = 0.6;
/// A narrower one may have one bar at a face, mm.
const NARROW: f64 = 150.0;
/// The arm of the forces in a bracket, by its depth, and how many times the moment at the face of
/// its column its upper bars are asked for, as is usual for short ones.
const ARM: f64 = 0.9;
const SHORT: f64 = 1.25;
/// The most hooks at a column.
const HOOKS: u32 = 4;
/// Between a bar of a flank and the stirrups of a column it passes, mm.
const PASSES: f64 = 5.0;

/// A line of load beside the axis of a beam: from where to where along it, how far from the axis,
/// and how heavy it is at the two, N/mm, and with the factor of its case.
struct Laid {
    ends: [f64; 2],
    off: f64,
    heavy: [f64; 2],
    factor: f64,
}

/// The flank of one beam.
struct Part<'a> {
    id: &'a str,
    /// Its place in the line.
    span: usize,
    /// From where to where it goes; the middles of the supports of its beam and their faces.
    ends: [f64; 2],
    axes: [f64; 2],
    free: [f64; 2],
    laid: Vec<Laid>,
}

/// What a flank is asked for as a beam alone, N and mm.
struct Asked {
    /// The most it is bent, with the factors of the loads and without, and what it presses its
    /// supports with at their faces.
    moment: [f64; 2],
    shear: f64,
    /// What the loads turn it about the side of its beam with, by the millimetre.
    turns: f64,
    /// What comes to the middles of its supports.
    bears: [f64; 2],
}

/// A column a run passes: where along its line, half of its side along it and across it, half of
/// the width of the grade beam that crosses the line there, and whether that one goes on into the
/// house. At a corner that goes in a flank ends at the side of that beam, before the column, and
/// does not hang on it.
#[derive(Clone)]
struct Post {
    at: f64,
    half: [f64; 2],
    crossed: f64,
    goes_in: bool,
    hangs: bool,
    /// What stands at its outer face, from its middle along the line and half as thick: its bars,
    /// and those of the crossing beam that are bent down there.
    stands: Vec<[f64; 2]>,
}

/// Flanks that go on from one beam of a line to the next: they have the same bars.
pub struct Run<'a> {
    /// The line of the house.
    line: usize,
    along_x: bool,
    parts: Vec<Part<'a>>,
    /// The columns at the ends of its beams, one more than there are of these.
    posts: Vec<Post>,
    /// Which side of the axis they are on, and how far from it their two sides are.
    sign: f64,
    near: f64,
    far: f64,
    h: f64,
    concrete: &'a str,
    /// The concrete over the rings, under them and beside them.
    over: f64,
    under: f64,
    beside: f64,
    /// What stands in the way of its bars at the columns: no nearer to the axis than this.
    inside: f64,
    /// The thickest bar in a corner of its rings.
    corner: i64,
    /// From the top of the beams to where the upper bars of both ways end.
    deep: f64,
    /// Where the house has a corner that goes in, bars of two flanks cross each other and the beams
    /// there: from the underside to where the lower bars of the beams along X end, and nothing
    /// elsewhere.
    crossed: f64,
}

/// The bars of a run: as many along the top as along the bottom, how far apart its rings are, and
/// the hooks that hang it on each column: how thick they are, and how far under the top of the
/// beams the middle of their upper sides is.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub d: i64,
    pub n: u32,
    pub step: i64,
    pub hook: i64,
    pub level: f64,
    pub hooks: Vec<Hooks>,
}

/// How thick the bars of a flank and its hooks are, and where the upper sides of these go.
#[derive(Clone, Copy)]
struct Thick {
    d: i64,
    hook: i64,
    level: f64,
}

/// The hooks at a column: how many, and how far into it they go from its outer face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hooks {
    pub n: u32,
    pub into: f64,
}

impl Held {
    fn thick(&self) -> Thick {
        Thick {
            d: self.d,
            hook: self.hook,
            level: self.level,
        }
    }
}

impl Laid {
    /// How heavy it is at a place.
    fn at(&self, u: f64) -> f64 {
        let [a, b] = self.ends;
        if u < a || b < u {
            return 0.0;
        }
        self.heavy[0] + (self.heavy[1] - self.heavy[0]) * (u - a) / (b - a)
    }
}

/// What lies on a beam beside its axis, `across`.
fn laid(p: &Project, id: &str, along_x: bool, across: f64) -> Vec<Laid> {
    let of = |q: &Xy| match along_x {
        true => [q.0 .0 as f64, q.1 .0 as f64],
        false => [q.1 .0 as f64, q.0 .0 as f64],
    };
    let mut out = Vec::new();
    for c in &p.loads.cases {
        for l in &c.loads {
            let Load::Line { on, a, b, kn_m, .. } = l else {
                continue;
            };
            let ([u, v], [w, _]) = (of(a), of(b));
            let (off, [q, r]) = ((v - across).abs(), [kn_m[0].0, kn_m[1].0]);
            if on == id && off >= 1.0 && (u - w).abs() >= 1.0 {
                let (ends, heavy) = if u < w {
                    ([u, w], [q, r])
                } else {
                    ([w, u], [r, q])
                };
                out.push(Laid {
                    ends,
                    off,
                    heavy,
                    factor: c.gamma_f.0,
                });
            }
        }
    }
    out
}

impl Part<'_> {
    /// What it is asked for when its bars are `centre` from the axis of the beam, whose side is
    /// `near` from it.
    fn asks(&self, centre: f64, near: f64) -> Asked {
        const PIECES: u32 = 80;
        // How heavy each piece of it between two places is, and where its middle is.
        let pieces = |[a, b]: [f64; 2], of: &dyn Fn(&Laid) -> f64| -> Vec<[f64; 2]> {
            let long = (b - a) / f64::from(PIECES);
            let of = |i: u32| {
                let u = a + long * (f64::from(i) + 0.5);
                [
                    u,
                    long * self.laid.iter().map(|l| l.at(u) * of(l)).sum::<f64>(),
                ]
            };
            (0..PIECES).map(of).collect()
        };
        let lever = |l: &Laid| (l.off / centre).max(1.0);
        let strong = |l: &Laid| l.factor * lever(l);
        let alone = |of: &dyn Fn(&Laid) -> f64| -> [f64; 2] {
            let [a, b] = self.free;
            let all = pieces(self.free, of);
            let left: f64 = all.iter().map(|[u, q]| q * (b - u) / (b - a)).sum();
            let whole: f64 = all.iter().map(|p| p[1]).sum();
            let (mut v, mut m, mut most) = (left, 0.0, 0.0f64);
            let long = (b - a) / f64::from(PIECES);
            for [_, q] in all {
                m += v * long - q * long / 2.0;
                v -= q;
                most = most.max(m);
            }
            [most, left.max(whole - left)]
        };
        let ([moment, shear], [service, _]) = (alone(&strong), alone(&lever));
        let turning = pieces(self.ends, &|l: &Laid| l.factor * (l.off - near).max(0.0));
        let long = (self.ends[1] - self.ends[0]) / f64::from(PIECES);
        let [a, b] = self.axes;
        let mut bears = [0.0; 2];
        for [u, q] in pieces(self.ends, &strong) {
            bears[0] += q * (b - u) / (b - a);
            bears[1] += q * (u - a) / (b - a);
        }
        Asked {
            moment: [moment, service],
            shear,
            turns: turning.iter().map(|p| p[1] / long).fold(0.0, f64::max),
            bears,
        }
    }

    fn free_span(&self) -> f64 {
        self.free[1] - self.free[0]
    }
}

/// What stands at the outer face of the column at an end of a beam: [`Post::stands`].
fn stands(house: &House, c: &Chosen, lines: &[Line], (b, end): (&Beam, usize)) -> Vec<[f64; 2]> {
    let ribs = practice().spacer_mm.ribs;
    // So many side by side, the first and the last so far from the middle.
    let row = |n: u32, far: f64, d: i64| -> Vec<[f64; 2]> {
        let at = |i: u32| far * (2.0 * f64::from(i) / f64::from(n.max(2) - 1) - 1.0);
        (0..n).map(|i| [at(i), ribs * d as f64 / 2.0]).collect()
    };
    let mut out = Vec::new();
    if let Some(i) = house.column_at(b.nodes[end]) {
        let (side, cage) = (
            house.posts[i].1.sides[usize::from(!b.along_x)],
            c.columns[i].cage,
        );
        let edge = house.columns(&c.tie).edge(cage.d);
        out.extend(row(cage.side, side / 2.0 - edge, cage.d));
    }
    if let Some((l, n, d)) = house.across(b, end, &c.lines) {
        let (line, top) = (&lines[l], c.lines[l].top);
        let sits = c.tie.sits(house.norms.details(), top);
        let far = line.spans[0].b / 2.0 - line.beside - c.tie.d - sits - ribs * top as f64 / 2.0;
        out.extend(row(2, far, top));
        out.extend(row(n + 2, far, d).into_iter().skip(1).take(n as usize));
    }
    out
}

/// The flanks of the house, those that go on together; `corner` is the thickest bar in a corner of
/// their rings.
fn runs<'a>(house: &House<'a>, c: &Chosen, corner: i64) -> Vec<Run<'a>> {
    let p = house.p;
    let mut out: Vec<Run> = Vec::new();
    if p.structure.footings.iter().all(|f| f.flank.is_none()) {
        return out;
    }
    let lines = house.lines(c);
    let grade = house.lines.iter().zip(&lines);
    let grade = grade.filter(|(of, _)| of.iter().any(|k| house.beams[*k].grade));
    let over = grade.map(|(_, l)| l.over).fold(0.0, f64::max);
    let deep = over
        + c.tie.d
        + c.tie.sits(house.norms.details(), corner)
        + practice().spacer_mm.ribs * corner as f64;
    for (n, (of, line)) in house.lines.iter().zip(&lines).enumerate() {
        for (i, k) in of.iter().enumerate() {
            let b = &house.beams[*k];
            let footing = p.structure.footings.iter().find(|f| f.id.as_str() == b.id);
            let Some(r) = footing.and_then(|f| flank_rect(p, f)) else {
                continue;
            };
            let across = b.across as f64;
            let (ends, sides) = match b.along_x {
                true => ([r.x0, r.x1], [r.y0, r.y1]),
                false => ([r.y0, r.y1], [r.x0, r.x1]),
            };
            let (ends, sides) = (ends.map(|v| v as f64), sides.map(|v| v as f64 - across));
            let sign = if sides[1] > 0.0 { 1.0 } else { -1.0 };
            let far = sides[0].abs().max(sides[1].abs());
            let axes = b.ends.map(|v| v as f64);
            let half = [i, i + 1].map(|j| line.supports[j].width / 2.0);
            // Past the stirrups of the beam, and past the columns.
            let posts = b.nodes.iter().filter_map(|n| house.column_at(n));
            let posts = posts.map(|c| house.posts[c].1.sides[usize::from(b.along_x)] / 2.0);
            let inside = posts.fold(b.b / 2.0, f64::max) - line.beside;
            let part = Part {
                id: b.id,
                span: i,
                ends,
                axes,
                free: [axes[0] + half[0], axes[1] - half[1]],
                laid: laid(p, b.id, b.along_x, across),
            };
            let post = |k: usize| -> Post {
                let at = b.ends[k];
                let sides = house.column_at(b.nodes[k]).map(|c| house.posts[c].1.sides);
                let [x, y] = sides.unwrap_or_default().map(|v| v / 2.0);
                let across = house.beams.iter().filter(|o| {
                    let there = (o.ends[0]..=o.ends[1]).contains(&b.across);
                    o.grade && o.along_x != b.along_x && o.across == at && there
                });
                let goes_in =
                    |o: &Beam| o.ends.iter().any(|v| ((v - b.across) as f64) * sign < 0.0);
                let half = if b.along_x { [x, y] } else { [y, x] };
                // How far past the middle of the column the flank goes.
                let past = [at as f64 - ends[0], ends[1] - at as f64][k];
                Post {
                    at: at as f64,
                    half,
                    crossed: across.clone().map(|o| o.b / 2.0).fold(0.0, f64::max),
                    goes_in: across.clone().any(goes_in),
                    hangs: past >= half[0] / 2.0,
                    stands: stands(house, c, &lines, (b, k)),
                }
            };
            let goes_on = |r: &&mut Run| {
                let last = &r.parts[r.parts.len() - 1];
                let beside = r.line == n && last.span + 1 == i && r.sign == sign && r.far == far;
                beside && (last.ends[1] - ends[0]).abs() < 1.0
            };
            if let Some(run) = out.last_mut().filter(goes_on) {
                run.inside = run.inside.max(inside);
                run.parts.push(part);
                if let Some(last) = run.posts.last_mut() {
                    last.hangs = true;
                }
                run.posts.push(post(1));
                continue;
            }
            out.push(Run {
                line: n,
                along_x: b.along_x,
                parts: vec![part],
                posts: vec![post(0), post(1)],
                sign,
                near: b.b / 2.0,
                far,
                h: b.h,
                concrete: b.concrete,
                over: line.over,
                under: line.under,
                beside: line.beside,
                inside,
                corner,
                deep,
                crossed: 0.0,
            });
        }
    }
    if out.iter().any(|r| r.posts.iter().any(|p| !p.hangs)) {
        let along_x = |of: &Vec<usize>| {
            of.iter()
                .any(|k| house.beams[*k].grade && house.beams[*k].along_x)
        };
        let of = house.lines.iter().zip(&lines).filter(|(of, _)| along_x(of));
        let under = of.map(|(_, l)| l.under).fold(0.0, f64::max);
        let crossed = under + deep - over;
        out.iter_mut().for_each(|r| r.crossed = crossed);
    }
    out
}

impl Run<'_> {
    fn wide(&self) -> f64 {
        self.far - self.near
    }

    fn goes_on(&self) -> bool {
        self.parts.len() > 1
    }

    /// What of the moment of a beam alone its bars hold.
    fn share(&self) -> f64 {
        if self.goes_on() {
            GOES_ON
        } else {
            1.0
        }
    }

    /// The middles of `n` bars along the top and of as many along the bottom, from the axis of the
    /// beam, the outer ones first: near the edge, where the bricks are, with room for a lap beside
    /// the outer one. The lower ones lie in the bends of the hooks, the upper ones close in the
    /// corners of the rings. The ends of these find a way past a lower one when it is as much
    /// farther in as it is up, or up enough. None where there is no room for so many.
    fn places(&self, j: &Judge, t: Thick, n: u32) -> Option<[Vec<f64>; 2]> {
        let own = practice();
        let thick = own.spacer_mm.ribs * t.d as f64;
        let up = self.deep(j, t)[1] - thick / 2.0 - self.in_rings(j, self.under, t.d);
        let turns = j.tie.corner(j.norms.details(), self.corner);
        let past = core::f64::consts::SQRT_2 * (turns + (thick + j.tie.d) / 2.0);
        let (close, hooked) = (self.in_rings(j, self.beside, t.d), self.in_hooks(j, t));
        let (high, low) = if up < past {
            let low = hooked.max(close + up);
            (low - up, low)
        } else {
            let low = hooked.max(close);
            (low - (up - past).min(low - close), low)
        };
        let apart = thick + own.bars.over_mm;
        let lap = if self.lapped(j) { thick + 0.5 } else { 0.0 };
        let row = |from: f64| -> Vec<f64> {
            let first = self.far - from - thick / 2.0;
            let of = |i: u32| first - apart * f64::from(i) - lap * f64::from(i.min(1));
            (0..n).map(of).collect()
        };
        let all = [row(high), row(low)];
        let least = self.inside + PASSES + thick / 2.0;
        (*all[1].last()? >= least).then_some(all)
    }

    /// From a face to its bars, `d` thick: the rings go round them, with the concrete `cover` over
    /// these, and are bent for the thickest bar in a corner of theirs.
    fn in_rings(&self, j: &Judge, cover: f64, d: i64) -> f64 {
        cover + j.tie.d + sits(j, self.corner, d)
    }

    /// The same at a column, from the edge and from the bottom to a bar in the bend of a hook.
    fn in_hooks(&self, j: &Judge, t: Thick) -> f64 {
        let [thick, hook] = [t.d, t.hook].map(|d| practice().spacer_mm.ribs * d as f64);
        let free = j.radius(t.hook as f64) - (hook + thick) / 2.0;
        let sits = free.max(0.0) * (1.0 - core::f64::consts::FRAC_1_SQRT_2);
        j.norms.details().cover.ground + hook + sits + 0.5
    }

    /// From the top and from the bottom to the middles of its bars. Where bars of two flanks cross
    /// those along X go over the others, and these over the lower bars of the beams along X.
    fn deep(&self, j: &Judge, t: Thick) -> [f64; 2] {
        let thick = practice().spacer_mm.ribs * t.d as f64;
        let over = self.in_rings(j, self.over, t.d);
        let under = self.in_rings(j, self.under, t.d).max(self.in_hooks(j, t));
        let under = match self.crossed > 0.0 {
            true => under.max(self.crossed + 0.5) + if self.along_x { thick + 0.5 } else { 0.0 },
            false => under,
        };
        [over, under].map(|c| c + thick / 2.0)
    }

    /// From where to where its bars go: at a corner of the house past the column, at one that goes
    /// in to the far side of the beam that holds it there. In the ground there is more concrete
    /// over their ends than over the rings.
    fn goes(&self, j: &Judge) -> [f64; 2] {
        let cover = self.beside.max(j.norms.details().cover.ground);
        let last = self.parts.len() - 1;
        let end = |post: &Post, u: f64, way: f64| match post.hangs || post.crossed == 0.0 {
            true => u - way * cover,
            false => post.at + way * (post.crossed - cover),
        };
        [
            end(&self.posts[0], self.parts[0].ends[0], -1.0),
            end(&self.posts[last + 1], self.parts[last].ends[1], 1.0),
        ]
    }

    /// Whether the shops have no bars so long.
    fn lapped(&self, j: &Judge) -> bool {
        let [from, to] = self.goes(j);
        let longest = j.shop.stock.last().copied().unwrap_or_default();
        to - from > longest as f64
    }

    /// From the top of the beams to where the bars end that a hook goes under: the upper ones of
    /// both ways, and its own, some of which lie under those they are lapped with.
    fn tops(&self, j: &Judge, d: i64) -> f64 {
        let thick = practice().spacer_mm.ribs * d as f64;
        let lap = if self.lapped(j) { thick + 0.5 } else { 0.0 };
        self.deep.max(self.in_rings(j, self.over, d) + thick + lap)
    }

    /// Whether so many bars are enough, with the widest step of the rings that is.
    fn tried(&self, j: &Judge, t: Thick, n: u32) -> Option<Held> {
        let places = self.places(j, t, n)?;
        let centre = places[1].iter().sum::<f64>() / f64::from(n);
        let (b, h, one) = (self.wide(), self.h, area(t.d as f64));
        let steel = f64::from(n) * one;
        let deep = self.deep(j, t);
        let h0 = h - deep[0].max(deep[1]);
        let details = j.norms.details();
        if steel < details.least.stocky_pct / 100.0 * b * h0 {
            return None;
        }
        let middle = (self.far + self.near) / 2.0;
        let rows = [h / 2.0 - deep[0], deep[1] - h / 2.0];
        let bars = rows.iter().zip(&places).flat_map(|(y, row)| {
            let of = row.iter().map(|x| Bar {
                x: x - middle,
                y: *y,
                area: one,
            });
            of.collect::<Vec<Bar>>()
        });
        let bars: Vec<Bar> = bars.collect();
        // What stands on it stands there for good.
        let (concrete, rebar) = materials(j.norms, self.concrete, j.rebar, Duration::Long, false)?;
        let section = Section::new(Shape::rect(b, h, bars.clone())?, concrete, rebar);
        let made = Pulled::section(b, h, &bars, as_made(j.norms, self.concrete, j.rebar)?)?;
        let (mix, bar) = (j.norms.concrete(self.concrete)?, j.norms.rebar(j.rebar)?);
        let share = self.share();
        let asks: Vec<Asked> = self
            .parts
            .iter()
            .map(|p| p.asks(centre, self.near))
            .collect();
        for (part, ask) in self.parts.iter().zip(&asks) {
            let [moment, service] = ask.moment.map(|m| m * share);
            let long = part.free_span();
            for (top, a) in [(true, deep[0]), (false, deep[1])] {
                let bent = Forces {
                    n: 0.0,
                    mx: if top { -moment } else { moment },
                    my: 0.0,
                };
                let pulled = Pulled {
                    by: &details.crack,
                    b,
                    h,
                    bars: &bars,
                    steel,
                    d: t.d as f64,
                    a,
                    ribbed: true,
                    section: &made,
                    es: bar.es_mpa,
                    concrete: mix,
                    top,
                };
                let opens = Opens { n: 0.0, m: service };
                if !section.holds(&bent) || pulled.used(opens, opens) > 1.0 {
                    return None;
                }
            }
            // It sags with its beam, which has sagged under all else before the bricks are laid.
            let stiff = mix.eb_mpa * j.norms.analysis().sags.level;
            let whole = (self.far + self.near) * h * h * h / 12.0;
            let goes_on = if self.goes_on() { SAGS_ON } else { 1.0 };
            let sags = 5.0 / 48.0 * ask.moment[1] * long * long / (stiff * whole) * goes_on;
            if sags > long / wall_data().facing_sag_part as f64 {
                return None;
            }
        }
        let more = self.more(&asks).into_iter().map(|[a, b]| a.max(b));
        let shear = asks
            .iter()
            .zip(more)
            .map(|(a, more)| a.shear + more)
            .fold(0.0, f64::max);
        let turns = asks.iter().map(|a| a.turns).fold(0.0, f64::max);
        Some(Held {
            d: t.d,
            n,
            step: self.step(j, h0, shear, turns)?,
            hook: t.hook,
            level: t.level,
            hooks: self.hooks(j, t, (n, centre))?,
        })
    }

    /// What the moments over the supports of its parts add to what these press them with, N: the
    /// inner supports have one moment, the least that the rest can lean on, and the outer ones none.
    /// So only the first and the last part press their inner support with more than half of what
    /// is on them.
    fn more(&self, asks: &[Asked]) -> Vec<[f64; 2]> {
        let last = asks.len() - 1;
        let of = |(i, a): (usize, &Asked)| {
            let at_an_end = i == 0 || i == last;
            a.moment[0] * if at_an_end { LEANS } else { 1.0 - GOES_ON }
        };
        let over = asks.iter().enumerate().map(of).fold(0.0, f64::max);
        let more = |(i, p): (usize, &Part)| {
            let v = over / p.free_span();
            match (i == 0, i == last) {
                (true, false) => [0.0, v],
                (false, true) => [v, 0.0],
                _ => [0.0, 0.0],
            }
        };
        self.parts.iter().enumerate().map(more).collect()
    }

    /// The hooks at each column of a flank of so many bars at a face, whose middle is `centre` from
    /// the axis: what the flank brings there hangs on their legs, and their upper sides hold the
    /// bracket back.
    fn hooks(&self, j: &Judge, t: Thick, (bars, centre): (u32, f64)) -> Option<Vec<Hooks>> {
        let own = practice();
        let details = j.norms.details();
        let (rebar, by) = (j.norms.rebar(j.rebar)?, &j.norms.sections().shear);
        let rbt = j.norms.concrete(self.concrete)?.rbt_mpa * j.norms.sections().long;
        let (d, thick) = (t.hook as f64, own.spacer_mm.ribs * t.hook as f64);
        let h0 = self.h - t.level;
        // Between the two sides of a hook there is room for its two bends.
        if h0 - details.cover.ground - thick / 2.0 < 2.0 * j.radius(d) {
            return None;
        }
        let asks: Vec<Asked> = self
            .parts
            .iter()
            .map(|p| p.asks(centre, self.near))
            .collect();
        let more = self.more(&asks);
        let of = |(k, post): (usize, &Post)| -> Option<Hooks> {
            let bears = |i: usize, end: usize| asks[i].bears[end] + more[i][end];
            let left = k.checked_sub(1).map_or(0.0, |i| bears(i, 1));
            let brings = left + if k < asks.len() { bears(k, 0) } else { 0.0 };
            let [along, across] = post.half;
            if !post.hangs {
                // Its lower bars go on into the beam it ends at: what it brings there pulls them.
                let into = 2.0 * post.crossed - details.cover.ground;
                let whole = j.whole_length(t.d as f64, self.concrete);
                let all = f64::from(bars) * area(t.d as f64);
                let holds = all * rebar.rs_mpa * (into / whole).min(1.0);
                return (brings <= holds).then_some(Hooks { n: 0, into: 0.0 });
            }
            let (whole, one) = (j.whole_length(d, self.concrete), area(d));
            // Nor has its lower end any beside a narrow flank.
            if self.far - details.cover.ground - thick - across < j.radius(d) {
                return None;
            }
            if brings > by.most * rbt * 2.0 * along * h0 {
                return None;
            }
            // From where it hangs to the face of the column, and to the outer bars in it.
            let out = centre - across;
            let lever = (SHORT * out).max(out + self.beside).max(0.0);
            let pulls = brings * lever / (ARM * h0);
            let needs = (brings / rebar.rsw_mpa).max(pulls / rebar.rs_mpa) / one;
            // Through the column, and on along the beam that goes into the house.
            let through = 2.0 * across - self.beside;
            (2..=self.room(j, post, d))
                .filter(|n| f64::from(*n) >= needs)
                .find_map(|n| {
                    let used = pulls / (f64::from(n) * one * rebar.rs_mpa);
                    let into = (whole * used).max(through);
                    let into = (into / own.bars.round_mm).ceil() * own.bars.round_mm;
                    (post.goes_in || into <= through + own.bars.round_mm).then_some(Hooks {
                        n,
                        into: if post.goes_in { into } else { through },
                    })
                })
        };
        self.posts.iter().enumerate().map(of).collect()
    }

    /// How many hooks `d` thick find their places in a column, beside what stands there.
    fn room(&self, j: &Judge, post: &Post, d: f64) -> u32 {
        /// How finely places are looked for, and what is left beside each for a hand, mm.
        const STEP: f64 = 3.0;
        const HAND: f64 = 2.0;
        let thick = practice().spacer_mm.ribs * d;
        let wide = self.between(j, post, d);
        let apart = thick + j.norms.details().gap.top.max(d);
        let steps = (2.0 * wide / STEP).floor().max(0.0) as u32;
        let (mut n, mut last) = (0, f64::NEG_INFINITY);
        for u in (0..=steps).map(|i| STEP * f64::from(i) - wide) {
            let free = |s: &[f64; 2]| (u - s[0]).abs() >= s[1] + thick / 2.0 + HAND;
            if u - last >= apart && post.stands.iter().all(free) {
                (n, last) = (n + 1, u);
            }
        }
        n.min(HOOKS)
    }

    /// How far from the middle of a column a hook `d` thick may come: inside of its bars.
    fn between(&self, j: &Judge, post: &Post, d: f64) -> f64 {
        post.half[0] - self.beside - j.tie.d - 1.5 * practice().spacer_mm.ribs * d
    }

    /// The widest step of the rings: their outer legs with the concrete of the flank hold the
    /// shear force, and their upper sides alone all that turns it down beside its beam.
    fn step(&self, j: &Judge, h0: f64, shear: f64, turns: f64) -> Option<i64> {
        let sections = j.norms.sections();
        let (by, rule) = (&sections.shear, &j.norms.details().step);
        let c = j.norms.concrete(self.concrete)?;
        let web = Web {
            b: self.wide(),
            h0,
            rb: c.rb_mpa * sections.long,
            rbt: c.rbt_mpa * sections.long,
            along: 0.0,
        };
        let most = match shear <= web.weakest(by, None).force() {
            true => (rule.plain_depths * h0).min(rule.plain_mm),
            false => (rule.needed_depths * h0)
                .min(rule.needed_mm)
                .min(web.widest_step(shear)),
        };
        let one = area(j.tie.d);
        let arm = practice().cap.arm * (self.h - self.over - j.tie.d / 2.0);
        let most = most.min(one * j.tie.rsw * arm / turns.max(1.0));
        let holds = |step: &&i64| {
            let legs = Legs {
                area: one,
                step: **step as f64,
                rsw: j.tie.rsw,
            };
            **step as f64 <= most && shear <= web.takes(by, Some(&legs))
        };
        practice().steps_mm.iter().filter(holds).max().copied()
    }

    /// The fewest bars of a thickness that are enough.
    fn held(&self, j: &Judge, t: Thick) -> Option<Held> {
        let least = if self.wide() > NARROW { 2 } else { 1 };
        (least..=6).find_map(|n| self.tried(j, t, n))
    }

    /// How much steel its bars and its hooks are, mm³.
    fn steel(&self, held: &Held) -> f64 {
        let long = self.parts[self.parts.len() - 1].ends[1] - self.parts[0].ends[0];
        let hook =
            |(p, k): (&Post, &Hooks)| f64::from(k.n) * (k.into + self.far - p.half[1] + self.h);
        let hooks: f64 = self.posts.iter().zip(&held.hooks).map(hook).sum();
        let bars = 2.0 * f64::from(held.n) * long;
        area(held.d as f64) * bars + area(held.hook as f64) * hooks
    }
}

/// How much farther in than the two sides of a ring that is bent for a bar `thickest` thick one of
/// `d` sits in its corner.
fn sits(j: &Judge, thickest: i64, d: i64) -> f64 {
    let half = (j.tie.d + practice().spacer_mm.ribs * d as f64) / 2.0;
    let bend = j.tie.corner(j.norms.details(), thickest.max(d));
    (bend - half) * (1.0 - core::f64::consts::FRAC_1_SQRT_2)
}

/// How far under the top of the beams the middles of the upper sides of the hooks of a run are:
/// alike in all of the house, those of the runs along X over the others, which they cross in the
/// columns at its corners.
fn level(runs: &[Run], j: &Judge, along_x: bool, [d, hook]: [i64; 2]) -> f64 {
    let tops = runs.iter().map(|r| r.tops(j, d)).fold(0.0, f64::max);
    tops + 1.0 + practice().spacer_mm.ribs * hook as f64 * if along_x { 0.5 } else { 1.5 }
}

/// The flanks of a house with their bars.
pub type Flanks<'a> = Vec<(Run<'a>, Held)>;

/// The cheapest bars of a house that are enough under its facing too: where none of theirs are, the
/// cheapest with a bar and a hook among them that are.
pub fn chosen(house: &House) -> Result<Chosen, Refused> {
    let mut best = house.choose()?;
    let mut sets: Option<Vec<Vec<i64>>> = None;
    while let Err(weak) = held(house, &best) {
        let left = sets.get_or_insert_with(|| {
            let mut good = pairs(&house.shop.main);
            good.retain(|p| held_by(house, &best, &[*p]).is_ok());
            let mut all = house.shop.sets();
            all.retain(|s| good.iter().any(|p| p.iter().all(|d| s.contains(d))));
            all
        });
        left.retain(|s| *s != best.set);
        best = match house.choose_of(left) {
            Ok(c) => c,
            Err(_) => return Err(weak),
        };
    }
    Ok(best)
}

/// Every one of some thicknesses for the bars with every one for the hooks.
fn pairs(of: &[i64]) -> Vec<[i64; 2]> {
    of.iter()
        .flat_map(|d| of.iter().map(|hook| [*d, *hook]))
        .collect()
}

/// The bars of the flanks of the house and their hooks, of the thicknesses it has; the beams that
/// are too low for any when there are such.
pub fn held<'a>(house: &House<'a>, c: &Chosen) -> Result<Flanks<'a>, Refused> {
    held_by(house, c, &pairs(&c.set))
}

/// The same with bars and hooks of one of these pairs of thicknesses: with bars the rings round
/// which are bent no rounder than the stirrups of their beams, when there are such that are enough.
/// A rounder ring would go through the bars in the corners of the beam.
fn held_by<'a>(house: &House<'a>, c: &Chosen, of: &[[i64; 2]]) -> Result<Flanks<'a>, Refused> {
    /// Rings are as round as stirrups to this, mm.
    const ROUND: f64 = 0.5;
    let bars = of.iter().map(|p| &p[0]);
    let corner = c.set.iter().chain(bars).max().copied().unwrap_or_default();
    let runs = runs(house, c, corner);
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    let judge = house.beams(&c.tie);
    let round = |d: i64| c.tie.corner(house.norms.details(), d);
    let own = runs.iter().filter_map(|r| {
        let has = |l: &Vec<usize>| l.iter().any(|k| house.beams[*k].id == r.parts[0].id);
        let t = &c.lines[house.lines.iter().position(has)?];
        Some(round(t.top.max(t.bottom)))
    });
    let own = own.fold(f64::INFINITY, f64::min);
    let mut best: Option<((bool, f64), Vec<Held>)> = None;
    let mut weak: Vec<String> = Vec::new();
    for &[d, hook] in of {
        let one = |r: &Run| {
            let level = level(&runs, &judge, r.along_x, [d, hook]);
            r.held(&judge, Thick { d, hook, level })
        };
        let all: Vec<Option<Held>> = runs.iter().map(one).collect();
        let none = runs.iter().zip(&all).filter(|(_, h)| h.is_none());
        let none = none.flat_map(|(r, _)| r.parts.iter().map(|p| p.id.to_string()));
        let none: Vec<String> = none.collect();
        if !none.is_empty() {
            if weak.is_empty() || none.len() < weak.len() {
                weak = none;
            }
            continue;
        }
        let all: Vec<Held> = all.into_iter().flatten().collect();
        let steel = runs.iter().zip(&all).map(|(r, h)| r.steel(h)).sum::<f64>();
        let price = (round(d) > own + ROUND, steel);
        if best.as_ref().is_none_or(|b| price < b.0) {
            best = Some((price, all));
        }
    }
    let (_, all) = best.ok_or(Refused::TooWeak(weak))?;
    Ok(runs.into_iter().zip(all).collect())
}

/// Lays the bars along the flanks and the hooks at the columns, after the bars of the beams.
pub fn lay(yard: &mut Yard, judge: &Judge, courses: &[Course], all: &Flanks) {
    let course = |run: &Run| courses.iter().find(|c| c.ids.contains(&run.parts[0].id));
    for (run, held) in all {
        if let Some(c) = course(run) {
            bars(yard, judge, c, (run, held));
        }
    }
    for (run, held) in all {
        if let Some(c) = course(run) {
            hooks(yard, judge, c, (run, held));
        }
    }
}

/// Puts the rings round the flanks and their beams, between the stirrups of these.
pub fn tie(yard: &mut Yard, judge: &Judge, courses: &[Course], all: &Flanks) {
    for (run, held) in all {
        let of = |c: &&Course| c.ids.contains(&run.parts[0].id);
        if let Some(c) = courses.iter().find(of) {
            (0..run.parts.len()).for_each(|i| rings(yard, judge, c, (run, held), i));
        }
    }
}

/// The bars along the top and along the bottom of a run, from one of its ends to the other.
fn bars(yard: &mut Yard, judge: &Judge, c: &Course, (run, held): (&Run, &Held)) {
    let (f, own, d) = (c.frame, &practice().bars, held.d as f64);
    let thick = practice().spacer_mm.ribs * d;
    let [from, to] = run.goes(judge);
    let stock = &judge.shop.stock;
    // An end may be a little shorter, so that the lengths come out round.
    let play = 2.0 * practice().cut.fine_mm as f64;
    let deep = run.deep(judge, held.thick());
    let Some(places) = run.places(judge, held.thick(), held.n) else {
        return;
    };
    let row = Row {
        part: run.parts[0].id,
        role: Role::Flank,
        d: held.d,
        r: judge.radius(d),
        along: f.beside(),
        most: 0.0,
        least: 0.0,
        out: [0.0; 2],
        room: [play; 2],
    };
    // Where the bars of a face are cut when the shops have none so long: turned end for end every
    // other one, so that no two laps side by side are in one place, nor those of the outer bars at
    // the top and at the bottom.
    let cut = [true, false].map(|top| {
        run.lapped(judge).then(|| {
            let rules = judge.norms.details();
            let anchor = judge.whole_length(d, run.concrete);
            let lap = rules.lapped(d, anchor, held.n == 1);
            let lap = ((lap + 2.0 * play) / own.round_mm).ceil() * own.round_mm;
            let long = TooLong {
                d: held.d,
                from,
                to,
                extra: [0.0; 2],
                lap,
                place: rules.lap.zone * lap,
                stock,
            };
            long.pieces(|a, b| needed(run, [a, b], top))
        })
    });
    let beside = corners(&cut, [from, to]);
    for (k, z) in [c.top - deep[0], c.top - run.h + deep[1]]
        .into_iter()
        .enumerate()
    {
        for (n, v) in places[k].iter().enumerate() {
            let Some(cut) = &cut[k] else {
                let line = [from + play, to - play].map(|u| f.at(u, run.sign * v, z));
                row.lay(yard, &line, &[0.0]);
                continue;
            };
            for i in 0..cut.count() {
                let ([a, b], _) = cut.piece(i, [from, to], n % 2 != k);
                // Every other piece beside those it is lapped with: of the outer bar farther in, of
                // the others, which columns and rings are close to, over or under them.
                let away = thick + 0.5;
                let (aside, inwards) = match (n, i % 2 == beside[k], i % 2 == 1) {
                    (0, true, _) => (away, 0.0),
                    (1.., _, true) => (0.0, if k == 0 { -away } else { away }),
                    _ => (0.0, 0.0),
                };
                let line = [a + play, b - play];
                let line = line.map(|u| f.at(u, run.sign * (v - aside), z + inwards));
                row.lay(yard, &line, &[0.0]);
            }
        }
    }
}

/// Which pieces of the outer bars, the first ones and every other, 0, or the rest, 1, make way for
/// those they are lapped with, at the top and at the bottom. The ends of the rings go round a
/// corner with one bar in it: all along there is to be such a one at the top or at the bottom.
fn corners(cut: &[Option<Pieces>; 2], [from, to]: [f64; 2]) -> [usize; 2] {
    // Where a corner has one bar in it.
    let alone = |k: usize, aside: usize| -> Vec<[f64; 2]> {
        let Some(cut) = &cut[k] else {
            return vec![[from, to]];
        };
        let at = |i: usize| cut.piece(i, [from, to], k == 1).0;
        // But where it is lapped with those before and after it.
        let of = |i: usize| {
            let [mut a, mut b] = at(i);
            for o in (0..cut.count()).filter(|o| *o != i).map(at) {
                if o[0] < a {
                    a = a.max(o[1]);
                } else {
                    b = b.min(o[0]);
                }
            }
            [a, b]
        };
        (0..cut.count())
            .filter(|i| i % 2 != aside)
            .map(of)
            .collect()
    };
    let covered = |[top, bottom]: [usize; 2]| -> f64 {
        let mut all = [alone(0, top), alone(1, bottom)].concat();
        all.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let (mut sum, mut reach) = (0.0, from);
        for [a, b] in all {
            sum += (b - a.max(reach)).max(0.0);
            reach = reach.max(b);
        }
        sum
    };
    let ways = [[1, 0], [0, 1], [1, 1], [0, 0]];
    let mut best = ways[0];
    for w in ways {
        if covered(w) > covered(best) + 1.0 {
            best = w;
        }
    }
    best
}

/// The hooks that hang a run on its columns, between the bars that are there.
fn hooks(yard: &mut Yard, judge: &Judge, c: &Course, (run, held): (&Run, &Held)) {
    let (f, own, ribs) = (c.frame, &practice().bars, practice().spacer_mm.ribs);
    let (d, r) = (held.hook as f64, judge.radius(held.hook as f64));
    let thick = ribs * d;
    let cover = judge.norms.details().cover.ground;
    let outer = run.far - cover - thick / 2.0;
    let low = c.top - run.h + cover + thick / 2.0;
    let first = c.top - held.level;
    // Under all of the lower bars.
    let last = run.places(judge, held.thick(), held.n);
    let last = last.and_then(|p| p[1].last().copied()).unwrap_or(outer);
    let leg = (own.leg_bars * d).max(own.leg_mm);
    let leg = leg.max(outer - last + ribs * held.d as f64);
    let all = run.posts.iter().zip(&held.hooks).enumerate();
    for (k, (post, hooks)) in all.filter(|(_, (_, h))| h.n > 0) {
        let across = post.half[1];
        let line = |u: f64, z: f64| -> Vec<P3> {
            let at = |v: f64, z: f64| f.at(post.at + u, run.sign * v, z);
            vec![
                at(across - hooks.into, z),
                at(outer, z),
                at(outer, low),
                at((outer - leg).max(across + thick / 2.0), low),
            ]
        };
        // Evenly over the column inside of its bars, each at the nearest free place; where they
        // do not all find one so, one after another from a side.
        let wide = run.between(judge, post, d);
        let even = |i: u32| wide * (2.0 * (f64::from(i) + 0.5) / f64::from(hooks.n) - 1.0);
        let apart = thick + judge.norms.details().gap.top.max(d);
        let found = |yard: &Yard, z: f64, roomy: bool| -> Option<Vec<f64>> {
            const STEP: f64 = 3.0;
            let steps = (2.0 * wide / STEP).floor().max(0.0) as u32;
            let at = (0..=steps).map(|i| STEP * f64::from(i) - wide);
            let free = |u: &f64| {
                let body = [yard.body(held.hook, false, &line(*u, z), r)];
                yard.free(&body[0], &[]) && (!roomy || yard.roomy(&body, [0.0; 3], true, &[]))
            };
            let free: Vec<f64> = at.filter(free).collect();
            let clear = |u: &f64, out: &[f64]| out.iter().all(|o| (u - o).abs() >= apart);
            let mut out: Vec<f64> = Vec::new();
            for i in 0..hooks.n {
                let near = |u: &f64| (u - even(i)).abs();
                let of = free.iter().filter(|u| clear(u, &out));
                out.extend(of.min_by(|a, b| near(a).total_cmp(&near(b))).copied());
            }
            if out.len() < hooks.n as usize {
                out.clear();
                for u in &free {
                    if out.len() < hooks.n as usize && clear(u, &out) {
                        out.push(*u);
                    }
                }
            }
            (out.len() == hooks.n as usize).then_some(out)
        };
        // Better a little deeper than with less concrete beside the bars of the beams than there
        // has to be.
        let ways = [true, false]
            .into_iter()
            .flat_map(|roomy| (0..8).map(move |i| (first - 10.0 * f64::from(i), roomy)));
        let best = ways
            .filter_map(|(z, roomy)| Some((z, found(yard, z, roomy)?)))
            .next();
        yard.tight += usize::from(best.is_none());
        let (z, mut at) = best.unwrap_or_else(|| (first, (0..hooks.n).map(even).collect()));
        at.sort_by(f64::total_cmp);
        for u in &at {
            let body = yard.body(held.hook, false, &line(*u, z), r);
            yard.space.put(body);
        }
        yard.lays.push(Lay {
            part: run.parts[k.min(run.parts.len() - 1)].id.to_string(),
            role: Role::FlankHook,
            d: held.hook,
            ties: false,
            line: line(at[0], z),
            r,
            room: 0.0,
            start: 0.5,
            along: f.along(),
            places: at.iter().map(|u| u - at[0]).collect(),
        });
    }
}

/// How much of the bars of a face is needed at the most from `a` to `b`, where a lap may come:
/// near the supports at the top, between them at the bottom. A lap is not to be where the rings
/// are not.
fn needed(run: &Run, [a, b]: [f64; 2], top: bool) -> f64 {
    let first = practice().bars.first_mm;
    let part = run
        .parts
        .iter()
        .find(|p| p.free[0] + first <= a && b <= p.free[1] - first);
    let Some(part) = part else {
        return crate::laps::NEVER;
    };
    let share = |u: f64| (u - part.free[0]) / part.free_span();
    let of = |u: f64| {
        let s = share(u);
        let alone = 4.0 * s * (1.0 - s);
        match top {
            true => (GOES_ON * (1.0 - s).max(s) - alone).max(0.0) / GOES_ON,
            false => (alone / GOES_ON).min(1.0),
        }
    };
    let steps = (0..=8).map(|i| a + (b - a) * f64::from(i) / 8.0);
    let needs = steps.map(of).fold(0.0, f64::max);
    needs
        * if needs > practice().bars.needed {
            10.0
        } else {
            1.0
        }
}

/// Rings of a run: where along it, from where to where across it, how far apart they are, how far
/// aside one may come, and the thickest bar in a corner of theirs.
struct Rings {
    at: Vec<f64>,
    from: f64,
    to: f64,
    gap: f64,
    far: f64,
    corner: i64,
}

/// The rings of the flank `i` of a run: round it and its beam between the faces of its supports, and
/// round it alone beyond the last column at a corner of the house.
fn rings(yard: &mut Yard, judge: &Judge, c: &Course, (run, held): (&Run, &Held), i: usize) {
    let rules = &practice().bars;
    let part = &run.parts[i];
    let step = held.step as f64;
    let Some(places) = run.places(judge, held.thick(), held.n) else {
        return;
    };
    // Close round the bars, so that their ends go round those in the corners.
    let ribs = practice().spacer_mm.ribs * held.d as f64;
    let past = ribs / 2.0 + run.in_rings(judge, run.beside, held.d);
    let outer = places[0][0] + past;
    let [a, b] = [
        part.free[0].max(part.ends[0]),
        part.free[1].min(part.ends[1]),
    ];
    let mut all = vec![Rings {
        at: stations(a, b, rules.first_mm, [step, 0.0, step]),
        from: -run.near,
        to: outer,
        gap: step,
        far: 5.0 * rules.aside_mm,
        corner: held.d.max(c.tied.top).max(c.tied.bottom),
    }];
    let cover = judge.norms.details().cover.ground;
    // Past the column the flank of the other wall is beside this one: its ring goes round all of
    // its bars and no farther. The outer one may be lapped beside itself.
    let lapped = if held.n == 1 { ribs + 0.5 } else { 0.0 };
    let inner = places[1][places[1].len() - 1] - lapped - past;
    let outside = [
        (i == 0).then(|| [part.ends[0] + cover, 2.0 * part.axes[0] - part.free[0]]),
        (i + 1 == run.parts.len())
            .then(|| [2.0 * part.axes[1] - part.free[1], part.ends[1] - cover]),
    ];
    for [a, b] in outside.into_iter().flatten() {
        if b - a > 2.0 * rules.first_mm {
            all.push(Rings {
                at: stations(a, b, rules.first_mm, [step, 0.0, step]),
                from: inner,
                to: outer,
                gap: step,
                far: rules.aside_mm,
                corner: held.d,
            });
        }
    }
    all.iter()
        .for_each(|r| put(yard, judge, c, run, (part.id, r)));
}

/// Puts rings round a flank, with its beam or alone.
fn put(yard: &mut Yard, judge: &Judge, c: &Course, run: &Run, (part, all): (&str, &Rings)) {
    let (f, tie) = (c.frame, judge.tie.d);
    let outer = run.sign * (all.to - run.beside - tie / 2.0);
    let inner = run.sign * (all.from + run.beside + tie / 2.0);
    let high = c.top - run.over - tie / 2.0;
    let low = c.top - run.h + run.under + tie / 2.0;
    let half = [(outer - inner).abs() / 2.0, (high - low) / 2.0];
    let (across, level) = ((outer + inner) / 2.0, (high + low) / 2.0);
    let out = times(f.beside(), run.sign);
    let back = times(out, -1.0);
    let (up, under) = ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]);
    let stirrups = Stirrups {
        part,
        role: Role::FlankRing,
        along: f.along(),
        far: all.far,
        gap: all.gap,
        r: yard.corner(all.corner),
        // Their ends go round the bars in the corners: in the beam and at the edge.
        ways: vec![[back, up], [out, under], [out, up], [back, under]],
        turns: 2,
        back: true,
    };
    let r = stirrups.r;
    yard.stirrups(&stirrups, &all.at, |yard, u, ways, end| {
        yard.ring(f.at(u, across, level), half, ways, r, end)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice::{Shop, TieBar};
    use sikkatu_norms::package;

    /// Bricks 120 mm thick and 6 m high on a span of 5 m between columns of 300: 12.96 kN/m with
    /// 1.1, and the concrete under them, 235 by 400.
    fn part(span: usize, from: f64) -> Part<'static> {
        let line = |off: f64, heavy: f64| Laid {
            ends: [from, from + 5000.0],
            off,
            heavy: [heavy; 2],
            factor: 1.1,
        };
        Part {
            id: "ftg-1",
            span,
            ends: [from, from + 5000.0],
            axes: [from, from + 5000.0],
            free: [from + 150.0, from + 4850.0],
            laid: vec![line(300.0, 12.96), line(242.5, 2.3)],
        }
    }

    fn run(spans: usize) -> Run<'static> {
        Run {
            line: 0,
            along_x: true,
            parts: (0..spans).map(|i| part(i, 5000.0 * i as f64)).collect(),
            posts: (0..=spans)
                .map(|i| Post {
                    at: 5000.0 * i as f64,
                    half: [150.0; 2],
                    crossed: 125.0,
                    goes_in: true,
                    hangs: true,
                    // Four bars of the column, and two of the beam from inside.
                    stands: [98.0, 75.0]
                        .iter()
                        .flat_map(|v| [[-v, 9.0], [*v, 7.0]])
                        .collect(),
                })
                .collect(),
            sign: 1.0,
            near: 125.0,
            far: 360.0,
            h: 400.0,
            concrete: "B25",
            over: 35.0,
            under: 35.0,
            beside: 35.0,
            inside: 115.0,
            corner: 16,
            deep: 80.0,
            crossed: 0.0,
        }
    }

    #[test]
    fn asked_by_hand() {
        // With its bars at 280 from the axis the bricks count 300/280 times.
        let ask = part(0, 0.0).asks(280.0, 125.0);
        let q = 1.1 * (12.96 * 300.0 / 280.0 + 2.3);
        let near = |a: f64, b: f64| (a - b).abs() <= 0.002 * b;
        assert!(
            near(ask.moment[0], q * 4700.0 * 4700.0 / 8.0),
            "{}",
            ask.moment[0]
        );
        assert!(near(ask.moment[1], q / 1.1 * 4700.0 * 4700.0 / 8.0));
        assert!(near(ask.shear, q * 4700.0 / 2.0), "{}", ask.shear);
        assert!(near(ask.bears[0], q * 2500.0) && near(ask.bears[1], q * 2500.0));
        // 175 and 117.5 mm from the side of the beam.
        assert!(
            near(ask.turns, 1.1 * (12.96 * 175.0 + 2.3 * 117.5)),
            "{}",
            ask.turns
        );
    }

    fn thick(r: &Run, j: &Judge, d: i64, hook: i64) -> Thick {
        let level = level(core::slice::from_ref(r), j, r.along_x, [d, hook]);
        Thick { d, hook, level }
    }

    /// Three bars of 16 at each face for a flank that goes on, two would hold it and open cracks
    /// wider than 0.3 mm; rings no farther apart than half of the depth; two hooks of 16 at each
    /// column.
    #[test]
    fn bars_by_hand() {
        let norms = package("sp-ru").unwrap();
        let tie = TieBar {
            grade: "A500".into(),
            class: "A500".into(),
            d: 8.0,
            ribbed: true,
            rsw: 300.0,
        };
        let shop = Shop::of(None, norms, "A500", "A500").unwrap();
        let judge = Judge {
            norms,
            rebar: "A500",
            tie: &tie,
            shop: &shop,
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let (r, one) = (run(3), run(1));
        let t = thick(&r, &judge, 16, 16);
        let held = r.held(&judge, t).unwrap();
        // Two bars have to hold 0.8·19.5·4.7²/8 = 43 kN·m over an arm of 0.3 m: 330 mm² of 402.
        // Without the factors of the loads these have 325 MPa, and that opens too wide cracks.
        assert_eq!((r.tried(&judge, t, 2), held.n, held.step), (None, 3, 150));
        // One span alone takes a quarter more.
        assert_eq!(one.held(&judge, thick(&one, &judge, 16, 16)), None);
        assert!(one.held(&judge, thick(&one, &judge, 20, 16)).is_some());
        // The lower outer bar lies in the bend of the hooks, which are 40 mm from the edge; the
        // upper one close in the corner of the rings, 35 mm from it; the next ones a lap and 30 mm
        // farther in.
        let [high, low] = r.places(&judge, t, 3).unwrap();
        let bar = 1.08 * 16.0;
        let sits = |bend: f64, thick: f64| (bend - thick / 2.0) * (1.0 - 0.5f64.sqrt());
        assert!(near(
            low[0],
            360.0 - 40.0 - bar - sits(48.0, 2.0 * bar) - 0.5 - bar / 2.0
        ));
        assert!(near(
            high[0],
            360.0 - 35.0 - 8.0 - sits(24.0, 8.0 + bar) - bar / 2.0
        ));
        assert!([&high, &low]
            .iter()
            .all(|r| near(r[0] - r[1], 2.0 * bar + 30.5)));
        assert!([&high, &low].iter().all(|r| near(r[1] - r[2], bar + 30.0)));
        // An inner column next to the end gets half of what is on the flanks at both of its sides,
        // and what the moment over it adds: more than three legs of 12 hold, and less than two of
        // 16.
        let centre = low.iter().sum::<f64>() / 3.0;
        let asks: Vec<Asked> = r.parts.iter().map(|p| p.asks(centre, 125.0)).collect();
        let v = 0.45 * asks[0].moment[0] / 4700.0;
        let more = r.more(&asks);
        assert!(near(more[0][1], v) && near(more[2][0], v));
        assert_eq!((more[0][0], more[1], more[2][1]), (0.0, [0.0; 2], 0.0));
        let brings = asks[0].bears[1] + v + asks[1].bears[0];
        assert!((105e3..120e3).contains(&brings), "{brings}");
        assert!(3.0 * area(12.0) * 300.0 < brings && brings < 2.0 * area(16.0) * 300.0);
        assert_eq!(held.hooks, [Hooks { n: 2, into: 300.0 }; 4]);
        assert_eq!(r.held(&judge, thick(&r, &judge, 16, 12)), None);
        // Between two bars bent down there three hooks find a place, with one in the middle two.
        let mut post = r.posts[1].clone();
        assert_eq!(r.room(&judge, &post, 16.0), 3);
        post.stands.push([0.0, 7.0]);
        assert_eq!(r.room(&judge, &post, 16.0), 2);
        // A beam too low for its bricks has none.
        let low = Run { h: 200.0, ..run(1) };
        assert_eq!(low.held(&judge, thick(&low, &judge, 16, 16)), None);
    }
}
