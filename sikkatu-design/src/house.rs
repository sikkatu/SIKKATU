// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bars of a whole house (PR 5.2).
//!
//! A program that chooses the bars of one beam after another gives each the least steel and the
//! house a dozen diameters. Here all of them are chosen at once: every set of a few diameters
//! the shops have is tried, with every bar for stirrups, and the house that is the cheapest to
//! buy and to tie is taken.
//!
//! Where beams of two directions meet over a column their bars must pass each other. So the
//! cages of the beams along X stand higher than the others by the thickest bar of the house,
//! the bars in the corners of a beam pass inside those of the columns, and each beam is
//! reckoned with its bars where they really are. The nets of the slabs go through the beams
//! too: the upper one over their bars, the lower one over their second row ([`crate::net`]).

use std::collections::BTreeMap;

use sikkatu_geom::{Location, Pt};
use sikkatu_model::rafters::CastBar;
use sikkatu_model::results::Forces;
use sikkatu_model::units::poly;
use sikkatu_model::{ColId, FootingKind, GrdId, Level, MaterialKind, Node, Project, Xy};
use sikkatu_norms::NormPackage;

use crate::acts::{largest, Acts, Run};
use crate::beam::{
    Asked, Extra, Face, Hung, Judge as Beams, Line, Options, Posts, Ready, Span, Studs, Support,
    Tied, Ties,
};
use crate::caps::{caps, Cap, Props};
use crate::column::{Base, Cage, Held, Judge as Columns, Post};
use crate::flights;
use crate::kinds::fewest;
use crate::net::{Judge as Plates, Plate};
use crate::practice::{practice, Shop, TieBar};
use crate::slabs::{Nets, Slabs, Table};
use crate::yard::TOUCH;

/// Why the bars of a house are not chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The house has no columns and no beams.
    NoFrame,
    /// The forces are not of the loads of the project.
    Stale,
    /// The project names no steel, or a class the package does not have.
    NoSteel,
    /// A concrete the package does not have, of this material.
    NoConcrete(String),
    /// No bars the shops have are enough for these parts: their sections are too small.
    TooWeak(Vec<String>),
}

/// A beam of the model or a grade beam, with what is needed of it.
pub(crate) struct Beam<'a> {
    pub id: &'a str,
    pub along_x: bool,
    /// Its line: the place across it and the height of its top.
    pub across: i64,
    pub top: i64,
    pub grade: bool,
    /// From end to end along the line.
    pub ends: [i64; 2],
    pub nodes: [&'a Node; 2],
    pub b: f64,
    pub h: f64,
    pub concrete: &'a str,
    pub run: &'a Run,
}

/// The house as it is reinforced.
pub struct House<'a> {
    pub p: &'a Project,
    pub forces: &'a Forces,
    pub acts: &'a Acts,
    /// What the roof has in the concrete: its studs and the bars of plates.
    pub(crate) cast: &'a [CastBar],
    /// How deep under the top of the beams at a height the slabs on them have their lower net.
    nets: BTreeMap<i64, f64>,
    pub norms: &'a dyn NormPackage,
    pub shop: &'a Shop,
    pub rebar: String,
    pub(crate) beams: Vec<Beam<'a>>,
    pub(crate) posts: Vec<(&'a ColId, Post<'a>)>,
    /// The beams of each line, from its start.
    pub(crate) lines: Vec<Vec<usize>>,
    /// The studs about each support of a line, up to the middles of the spans beside it.
    studs: Vec<Vec<Studs>>,
    /// Where the bars of a flight come up through each beam ([`Span::flight`]).
    flights: Vec<Option<[f64; 2]>>,
    /// The columns by their nodes.
    at: BTreeMap<(&'a GrdId, &'a GrdId), usize>,
    /// The columns that the two ends of each beam go into from beside, and how far beside its axis
    /// they are ([`House::beside_columns`]).
    aside: Vec<[Option<(usize, f64)>; 2]>,
}

/// How the top bars of a higher beam end where a line goes straight on into it (PR 5.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    /// Over those of the line, where the step is high enough for that.
    Over,
    /// About them, wherever the beam is wide enough.
    About,
    /// As they come: they find their places where they are laid, or they do not.
    Any,
}

impl Ends {
    /// The best first.
    pub const ALL: [Ends; 3] = [Ends::Over, Ends::About, Ends::Any];
}

/// The bars of the house.
pub struct Chosen {
    pub ends: Ends,
    pub set: Vec<i64>,
    pub tie: TieBar,
    pub columns: Vec<Held>,
    pub lines: Vec<Tied>,
    pub nets: Nets,
    /// What it costs, in kilograms of steel.
    pub price: f64,
}

/// The slabs of a house beside one kind of stirrups, with the nets that are enough for them.
struct Laid<'a> {
    slabs: Slabs<'a>,
    table: Table,
}

/// The steps spacers come in, mm.
const SPACER: f64 = 5.0;
/// What it costs when no bars of a line go past the studs of the roof and these have to be moved,
/// in kilograms of steel: more than any bars that do.
const MOVED: f64 = 100.0;

/// How the bars of a line keep off those of the others.
#[derive(Clone, Copy)]
struct Beside {
    /// How much concrete there is beside its stirrups, mm.
    mm: f64,
    /// How thick its top bars may be with their ribs.
    thickest: f64,
    /// Whether these go inside of those of a higher beam behind an end of the line.
    inside: bool,
    /// How much higher they lie than those of a lower beam behind its first and its last support.
    deep: [f64; 2],
}

/// How much room the thickest bar takes with its ribs, in steps the spacers come in, mm.
fn passes(d: i64) -> f64 {
    (d as f64 * practice().spacer_mm.ribs / SPACER).ceil() * SPACER
}

/// The class of a concrete of the project the package has.
pub(crate) fn concrete_of<'a>(
    p: &'a Project,
    norms: &dyn NormPackage,
    id: &sikkatu_model::MatId,
) -> Result<&'a str, Refused> {
    let m = p.lib.materials.iter().find(|m| &m.id == id);
    let class = m
        .map(|m| m.norm_class.as_str())
        .filter(|c| norms.concrete(c).is_some());
    class.ok_or_else(|| Refused::NoConcrete(id.to_string()))
}

/// The cap of piles or the raft under a column whose foot is at `foot`, with the thickest bars
/// that are laid along its bottom there.
fn base<'a>(
    p: &'a Project,
    norms: &dyn NormPackage,
    foot: [i64; 3],
    concrete: impl Fn(&sikkatu_model::MatId) -> Result<&'a str, Refused>,
) -> Result<Option<Base<'a>>, Refused> {
    /// Of a basket or of the net of a raft, mm.
    const THICK: f64 = 16.0;
    let s = &p.structure;
    let place = Pt::new(foot[0], foot[1]);
    let under = s.footings.iter().find(|f| {
        let here = |c: &Vec<Xy>| poly(c).locate(place) != Location::Outside;
        f.kind != FootingKind::GradeBeam && f.contour.as_ref().is_some_and(here)
    });
    let Some((f, h)) = under.and_then(|f| Some((f, f.thickness_mm?.0))) else {
        return Ok(None);
    };
    let bottom = f.top_z_mm.0 - h;
    let heads = s.piles.iter().filter(|q| q.cap == f.id);
    let heads = heads.map(|q| (q.head_z_mm.0 - bottom) as f64);
    let bars = heads.fold(0.0, f64::max);
    let bars = if bars > 0.0 {
        bars
    } else {
        norms.details().cover.ground
    };
    Ok(Some(Base {
        deep: (foot[2] - bottom) as f64 - bars - 2.0 * practice().spacer_mm.ribs * THICK,
        concrete: concrete(&f.material)?,
    }))
}

impl<'a> House<'a> {
    pub fn new(
        p: &'a Project,
        (forces, acts): (&'a Forces, &'a Acts),
        cast: &'a [CastBar],
        norms: &'a dyn NormPackage,
        shop: &'a Shop,
    ) -> Result<House<'a>, Refused> {
        let steel = p
            .lib
            .materials
            .iter()
            .find(|m| m.kind == MaterialKind::Rebar);
        let rebar = steel
            .map(|m| m.norm_class.clone())
            .ok_or(Refused::NoSteel)?;
        norms.rebar(&rebar).ok_or(Refused::NoSteel)?;
        let concrete = |id: &sikkatu_model::MatId| concrete_of(p, norms, id);
        let size = |id: &sikkatu_model::SecId| -> Option<(f64, f64)> {
            let s = p.lib.sections.iter().find(|s| &s.id == id)?;
            Some((s.b_mm.0 as f64, s.h_mm.0 as f64))
        };
        let axis = |id: &GrdId| p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
        let s = &p.structure;
        let mut posts = Vec::new();
        let mut at = BTreeMap::new();
        for c in &s.columns {
            let (Some(run), Some((b, h))) = (acts.of(c.id.as_str()), size(&c.section)) else {
                return Err(Refused::Stale);
            };
            let sides = if c.rotation_deg == 90 { [h, b] } else { [b, h] };
            let length = (c.top_z_mm.0 - c.bottom_z_mm.0) as f64;
            // From the middle of the beam below to the middle of the one above.
            let free = &run.free;
            let storeys = (0..free.len()).map(|i| {
                let low = if i > 0 {
                    (free[i - 1][1] + free[i][0]) / 2.0
                } else {
                    0.0
                };
                let high = match free.get(i + 1) {
                    Some(next) => (free[i][1] + next[0]) / 2.0,
                    None => length,
                };
                high - low
            });
            at.insert((&c.node.x, &c.node.y), posts.len());
            let (Some(x), Some(y)) = (axis(&c.node.x), axis(&c.node.y)) else {
                return Err(Refused::Stale);
            };
            posts.push((
                &c.id,
                Post {
                    storeys: storeys.collect(),
                    base: base(p, norms, [x, y, c.bottom_z_mm.0], concrete)?,
                    run,
                    sides,
                    length,
                    concrete: concrete(&c.material)?,
                },
            ));
        }
        let mut beams = Vec::new();
        let mut add = |id: &'a str,
                       (a, b): (&'a Node, &'a Node),
                       top: i64,
                       section: &sikkatu_model::SecId,
                       material: &sikkatu_model::MatId,
                       grade: bool|
         -> Result<(), Refused> {
            let along_x = a.y == b.y;
            let place = |n: &Node| axis(if along_x { &n.x } else { &n.y });
            let across = axis(if along_x { &a.y } else { &a.x });
            let found = (acts.of(id), size(section), place(a), place(b), across);
            let (Some(run), Some((w, h)), Some(u), Some(v), Some(across)) = found else {
                return Err(Refused::Stale);
            };
            let (ends, nodes) = if u <= v {
                ([u, v], [a, b])
            } else {
                ([v, u], [b, a])
            };
            beams.push(Beam {
                id,
                along_x,
                across,
                top,
                grade,
                ends,
                nodes,
                b: w,
                h,
                concrete: concrete(material)?,
                run,
            });
            Ok(())
        };
        for b in &s.beams {
            let level = p
                .levels
                .iter()
                .find(|l| l.id == b.level)
                .ok_or(Refused::Stale)?;
            add(
                b.id.as_str(),
                (&b.a, &b.b),
                b.top(level).0,
                &b.section,
                &b.material,
                false,
            )?;
        }
        for f in s
            .footings
            .iter()
            .filter(|f| f.kind == FootingKind::GradeBeam)
        {
            let (Some(a), Some(b), Some(section)) = (&f.a, &f.b, &f.section) else {
                return Err(Refused::Stale);
            };
            add(
                f.id.as_str(),
                (a, b),
                f.top_z_mm.0,
                section,
                &f.material,
                true,
            )?;
        }
        if posts.is_empty() && beams.is_empty() {
            return Err(Refused::NoFrame);
        }
        let mut nets: BTreeMap<i64, f64> = BTreeMap::new();
        for q in &s.slabs {
            let level = p.levels.iter().find(|l| l.id == q.level);
            let top = q.top(level.ok_or(Refused::Stale)?).0;
            let deep = q.thickness_mm.0 as f64 - practice().spacer_mm.frame;
            let had = nets.entry(top).or_default();
            *had = had.max(deep);
        }
        let mut out = House {
            p,
            forces,
            acts,
            cast,
            nets,
            norms,
            shop,
            rebar,
            beams,
            posts,
            lines: Vec::new(),
            studs: Vec::new(),
            flights: Vec::new(),
            at,
            aside: Vec::new(),
        };
        out.aside = out.beside_columns();
        out.lines = out.in_lines();
        out.studs = out.lines.iter().map(|l| out.studs_in(l)).collect();
        out.flights = out.flights_in();
        Ok(out)
    }

    /// Where the bars along the bottom of a flight that ends in a beam come up through it, for
    /// each beam.
    fn flights_in(&self) -> Vec<Option<[f64; 2]>> {
        let own = &practice().spacer_mm;
        let ways = flights::ways(
            self.p,
            own.frame + own.ribs * self.shop.main[0] as f64 / 2.0,
        );
        let of = |b: &Beam| {
            let (low, half) = (b.top as f64 - b.h, b.b / 2.0);
            ways.iter().find_map(|w| {
                let across = w.at + w.on * low - b.across as f64;
                let over = across + w.on * b.h / 2.0;
                let through = across.min(over) < half && across.max(over) > -half;
                let beside = w.side[0] < b.ends[1] as f64 && w.side[1] > b.ends[0] as f64;
                let high = w.z[0] < low && low < w.z[1];
                (w.along_x != b.along_x && through && beside && high).then_some([across, w.on])
            })
        };
        self.beams.iter().map(of).collect()
    }

    /// Whether the bars along the bottom of the flights that end in the line `l` pass those in the
    /// lower corners of it when its stirrups are `under` over its underside: they may lie a little
    /// deeper in the flight than they need. All bars are as thick as `passes`.
    fn flown(&self, l: usize, under: f64, tie: f64, passes: f64) -> bool {
        let b = &self.beams[self.lines[l][0]];
        let up = under + tie + passes / 2.0;
        let aside = b.b / 2.0 - practice().spacer_mm.frame - tie - passes / 2.0;
        let ways = self.lines[l].iter().filter_map(|i| self.flights[*i]);
        let mut corners = ways.flat_map(|way| [(way, -aside), (way, aside)]);
        corners.all(|([at, on], v)| {
            let far = (v - at - on * up).abs() / (1.0 + on * on).sqrt();
            far + f64::from(flights::DEEPER[0]) >= passes
        })
    }

    /// The studs of the roof about each support of a line, by where across it they stand: the
    /// bars over a support go no farther than the middles of the spans beside it.
    fn studs_in(&self, line: &[usize]) -> Vec<Studs> {
        let first = &self.beams[line[0]];
        let (k, top) = (usize::from(!first.along_x), first.top as f64);
        let mut axes = vec![first.ends[0] as f64];
        axes.extend(line.iter().map(|i| self.beams[*i].ends[1] as f64));
        // Along the line, across it, and half of the thickness, of those that go down into it.
        let upright = |c: &&CastBar| c.line.windows(2).all(|w| w[0][k] == w[1][k]);
        let studs = self.cast.iter().filter(upright).filter_map(|c| {
            let [a, b] = [c.line.first()?, c.line.last()?];
            let (low, high) = (a[2].min(b[2]), a[2].max(b[2]));
            let across = a[1 - k] - first.across as f64;
            let here = low < top && high > top - first.h && across.abs() < first.b / 2.0;
            here.then_some([a[k], across, c.d_mm / 2.0])
        });
        let studs: Vec<[f64; 3]> = studs.collect();
        let last = axes.len() - 1;
        let of = |j: usize| {
            let past = |d: f64| axes[j] + d;
            let from = past(if j > 0 {
                (axes[j - 1] - axes[j]) / 2.0
            } else {
                -first.b - first.h
            });
            let to = past(if j < last {
                (axes[j + 1] - axes[j]) / 2.0
            } else {
                first.b + first.h
            });
            let here = studs.iter().filter(|s| from <= s[0] && s[0] <= to);
            Posts::of(here.map(|s| [s[1], s[2]]))
        };
        (0..=last).map(of).collect()
    }

    /// The beams that go on in one line at one height, as wide as each other.
    fn in_lines(&self) -> Vec<Vec<usize>> {
        let mut order: Vec<usize> = (0..self.beams.len()).collect();
        let key = |i: &usize| {
            let b = &self.beams[*i];
            (b.grade, b.top, b.along_x, b.across, b.ends[0])
        };
        order.sort_by_key(key);
        let mut out: Vec<Vec<usize>> = Vec::new();
        for i in order {
            let b = &self.beams[i];
            let goes_on = out.last().is_some_and(|l| {
                let had = &self.beams[l[l.len() - 1]];
                (had.grade, had.top, had.along_x, had.across, had.ends[1])
                    == (b.grade, b.top, b.along_x, b.across, b.ends[0])
                    && had.b == b.b
            });
            match out.last_mut().filter(|_| goes_on) {
                Some(l) => l.push(i),
                None => out.push(vec![i]),
            }
        }
        out
    }

    /// The higher beam that goes on in the line `l` beyond its first support, and the one beyond its
    /// last, with the top bars of the line well inside of it: the beams under a terrace on a roof
    /// end so at the higher ones of the storey beside it (PR 5.7).
    fn higher(&self, l: usize) -> [Option<usize>; 2] {
        /// Under the top bars there is so much of it at the least, mm.
        const DEEP: i64 = 60;
        let ids = &self.lines[l];
        [0usize, 1].map(|end| {
            let b = &self.beams[ids[end * (ids.len() - 1)]];
            let on = |o: &Beam| {
                let line = (o.grade, o.along_x, o.across) == (b.grade, b.along_x, b.across);
                let low = o.top - o.h.round() as i64;
                let higher = o.top > b.top && low + DEEP < b.top - DEEP;
                line && higher && o.ends[1 - end] == b.ends[end]
            };
            self.beams.iter().position(on)
        })
    }

    /// Whether there is one behind each of the two ends of a line.
    pub fn behind(&self, l: usize) -> [bool; 2] {
        self.higher(l).map(|b| b.is_some())
    }

    /// How far under the top of a line the beam behind each of its two ends goes down, mm.
    pub fn deep_behind(&self, l: usize) -> [Option<f64>; 2] {
        let top = self.beams[self.lines[l][0]].top as f64;
        let deep = |i: usize| top - (self.beams[i].top as f64 - self.beams[i].h);
        self.higher(l).map(|b| b.map(deep))
    }

    /// How much concrete each line has beside its stirrups. The corner bars pass inside those of
    /// the columns, wherever the faces are.
    fn besides(&self, tie: &TieBar, passes: f64, heights: &[[f64; 3]], ends: Ends) -> Vec<Beside> {
        /// Of so many thicknesses of bars the best is chosen.
        const ENOUGH: usize = 2;
        /// The ends of stirrups cross between the bars in the corners of one no narrower, mm.
        const HOOKS: f64 = 80.0;
        let spacer = &practice().spacer_mm;
        // Room for two bars that take so much.
        let gap = self.norms.details().gap.top;
        let fits = |b: &Beam, v: f64, thick: f64| b.b - 2.0 * (v + tie.d + thick) >= gap.max(thick);
        // Past the outer bars of a column that an end of a beam goes into from beside.
        let past = |b: &Beam, (c, off): (usize, f64), v: f64| {
            let across = self.posts[c].1.sides[usize::from(b.along_x)];
            let pair = |half: f64, off: f64| {
                [
                    [off - half, off - half + passes],
                    [off + half - passes, off + half],
                ]
            };
            let posts = pair(across / 2.0 - spacer.frame - tie.d, off);
            let corners = pair(b.b / 2.0 - v - tie.d, 0.0);
            corners
                .iter()
                .all(|p| posts.iter().all(|q| p[1] <= q[0] || q[1] <= p[0]))
        };
        let own = |l: &Vec<usize>| {
            let near = match self.beams[l[0]].grade {
                true => spacer.ground,
                false => spacer.frame,
            };
            let of = l.iter().flat_map(|i| {
                let b = &self.beams[*i];
                let columns = b.nodes.iter().filter_map(|n| self.column_at(n));
                columns.map(|c| {
                    let across = self.posts[c].1.sides[usize::from(b.along_x)];
                    spacer.frame + passes + spacer.between - (across - b.b) / 2.0
                })
            });
            let had = of.fold(near, f64::max);
            let clear = |v: &f64| {
                l.iter().all(|i| {
                    let mut near = self.aside[*i].iter().flatten();
                    near.all(|c| past(&self.beams[*i], *c, *v))
                })
            };
            let thin = self.shop.main[0] as f64;
            let more = (0..).map(|n| had + SPACER * f64::from(n));
            let mut more = more.take_while(|v| *v <= had || fits(&self.beams[l[0]], *v, thin));
            Beside {
                mm: more.find(clear).unwrap_or(had),
                thickest: f64::INFINITY,
                inside: false,
                deep: [f64::INFINITY; 2],
            }
        };
        let mut out: Vec<Beside> = self.lines.iter().map(own).collect();
        if ends == Ends::Any {
            return out;
        }
        // The bars of a higher beam turn down where those of a line go straight on into it (PR 5.6).
        // They end over these; or those of the line lie inside of them, nearer to each other from
        // one end of the line to the other, where the beam is wide enough for that. The higher lines
        // first.
        let first = |l: usize| &self.beams[self.lines[l][0]];
        let level = |l: usize| first(l).top as f64 - heights[l][0];
        let mut order: Vec<usize> = (0..out.len()).collect();
        order.sort_by_key(|l| std::cmp::Reverse(first(*l).top));
        let sizes = (0..).map(|n| passes - SPACER * f64::from(n));
        let sizes: Vec<f64> = sizes.take_while(|v| *v > 0.0).collect();
        for l in order {
            let ends_of = self.higher(l).into_iter().enumerate();
            let lines = ends_of.filter_map(|(end, b)| {
                let b = b?;
                let m = self.lines.iter().position(|m| m.contains(&b))?;
                Some((m, 1 - end))
            });
            let lines: Vec<(usize, usize)> = lines.collect();
            let steps = lines.iter().map(|(m, _)| level(*m) - level(l));
            let Some(step) = steps.reduce(f64::min) else {
                continue;
            };
            // Over: the thickest of the bars that have room, where there are some to choose from.
            let over = |d: &&i64| Beams::leg(**d as f64) + self::passes(**d) <= step;
            let over: Vec<i64> = self.shop.main.iter().filter(over).copied().collect();
            let over = over.last().filter(|_| over.len() >= ENOUGH).copied();
            // About: the thickest about two of the line that are not the thinnest, or else about
            // these.
            let wider = |m: usize| (first(m).b - first(l).b) / 2.0;
            let had = lines.iter().map(|(m, _)| out[*m].mm - wider(*m));
            let had = had.fold(f64::NEG_INFINITY, f64::max);
            let inside = |thick: f64| (had + thick + spacer.between).max(out[l].mm);
            let about = |least: i64| {
                let least = self::passes(least);
                sizes.iter().filter(|v| **v >= least).find_map(|thick| {
                    let v = inside(*thick);
                    let wide = first(l).b - 2.0 * (v + tie.d) >= HOOKS;
                    let fit = |own: &&f64| wide && **own >= least && fits(first(l), v, **own);
                    Some((*thick, *sizes.iter().find(fit)?))
                })
            };
            let main = &self.shop.main;
            let some = main[1.min(main.len() - 1)];
            // A line wider than the others has its bars beside them as they are.
            let past = lines.iter().map(|(m, _)| out[*m].mm - wider(*m));
            let past = past.fold(f64::INFINITY, f64::min) - out[l].mm - spacer.between;
            let past = sizes
                .iter()
                .find(|v| **v <= past && **v >= self::passes(some));
            if let Some(own) = past.filter(|_| ends == Ends::About || over.is_none()) {
                out[l].thickest = out[l].thickest.min(*own);
                out[l].inside = true;
                continue;
            }
            let about = about(some).or_else(|| about(main[0]));
            match (over, about) {
                (Some(d), about) if ends == Ends::Over || about.is_none() => {
                    for (m, end) in lines {
                        out[m].thickest = out[m].thickest.min(self::passes(d));
                        out[m].deep[end] = step;
                    }
                }
                (_, Some((thick, own))) => {
                    let v = inside(thick);
                    out[l].mm = v;
                    out[l].inside = true;
                    out[l].thickest = out[l].thickest.min(own);
                    for (m, _) in lines {
                        out[m].thickest = out[m].thickest.min(thick);
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Whether the beam `b` ends in the side of the beam `o`: at its height, or under a terrace on
    /// a roof, where the floor steps down (PR 5.7).
    fn ends_in(b: &Beam, o: &Beam) -> bool {
        let step = b.top < o.top && o.top - (o.h.round() as i64) < b.top;
        b.grade == o.grade && (b.top == o.top || step)
    }

    /// The storey whose floor lies on the ground.
    pub fn lowest(&self) -> Option<&'a Level> {
        self.p.levels.iter().min_by_key(|l| l.elevation_mm.0)
    }

    pub(crate) fn column_at(&self, n: &Node) -> Option<usize> {
        self.at.get(&(&n.x, &n.y)).copied()
    }

    /// The columns that beams go into without having them for supports: a beam that ends in the
    /// side of another so near to a column that a part of its width is in that (PR 5.6).
    fn beside_columns(&self) -> Vec<[Option<(usize, f64)>; 2]> {
        let axis = |id: &GrdId| self.p.grid.iter().find(|g| &g.id == id);
        let axis = |id: &GrdId| axis(id).map_or(f64::NAN, |g| g.pos_mm.0 as f64);
        let columns = self.p.structure.columns.iter().zip(&self.posts);
        // By the ways along a beam and across it: where each is and how wide.
        let columns: Vec<_> = columns
            .map(|(c, (_, post))| {
                let at = [axis(&c.node.x), axis(&c.node.y)];
                (at, post.sides, [c.bottom_z_mm.0, c.top_z_mm.0])
            })
            .collect();
        let of = |b: &Beam, end: usize| {
            let (k, low) = (usize::from(!b.along_x), b.top - b.h.round() as i64);
            columns.iter().enumerate().find_map(|(i, (at, sides, z))| {
                let along = (at[k] - b.ends[end] as f64).abs() < sides[k] / 2.0;
                let off = at[1 - k] - b.across as f64;
                let in_it = off.abs() < (sides[1 - k] + b.b) / 2.0 - 1.0;
                (along && in_it && z[0] < low && low < z[1]).then_some((i, off))
            })
        };
        let all = self.beams.iter().map(|b| {
            let free = |end: &usize| self.column_at(b.nodes[*end]).is_none();
            [0usize, 1].map(|end| Some(end).filter(free).and_then(|end| of(b, end)))
        });
        all.collect()
    }

    /// The line of the other direction whose bars are at an end of a beam.
    fn crossing(&self, b: &Beam, end: usize) -> Option<usize> {
        self.lines.iter().position(|l| {
            l.iter().any(|i| {
                let o = &self.beams[*i];
                let alike = (o.grade, o.top) == (b.grade, b.top) && o.along_x != b.along_x;
                let there = (o.ends[0]..=o.ends[1]).contains(&b.across);
                alike && there && o.across == b.ends[end]
            })
        })
    }

    /// The line that crosses an end of a beam, and how many bars of what thickness it has there
    /// between those in its corners, in the first row.
    pub(crate) fn across(
        &self,
        b: &Beam,
        end: usize,
        chosen: &[Tied],
    ) -> Option<(usize, u32, i64)> {
        let (c, at) = self.meets_at(b, end)?;
        let row = at.map(|j| chosen[c].over[j].row);
        Some((c, row.map_or(0, |r| r.n), row.map_or(0, |r| r.d)))
    }

    /// The line that crosses an end of a beam, and which of its supports is there.
    fn meets_at(&self, b: &Beam, end: usize) -> Option<(usize, Option<usize>)> {
        let c = self.crossing(b, end)?;
        let spans = self.lines[c].iter().map(|i| self.beams[*i].ends);
        let at = spans.enumerate().find_map(|(i, ends)| {
            let k = ends.iter().position(|v| *v == b.across)?;
            Some(i + k)
        });
        Some((c, at))
    }

    /// Whether the beam that crosses under an end of the line `l` has bars between those in its
    /// corners there, in the first row.
    fn busy(&self, l: usize, end: usize, chosen: &[Tied]) -> bool {
        let ids = &self.lines[l];
        let b = &self.beams[ids[end * (ids.len() - 1)]];
        b.along_x && self.across(b, end, chosen).is_some_and(|o| o.1 > 0)
    }

    /// Tells the ends of the lines how thick the bars of the beams are that cross under them.
    fn thicken(&self, lines: &mut [Line], chosen: &[Tied]) {
        for (l, line) in lines.iter_mut().enumerate() {
            let (ids, last) = (&self.lines[l], line.supports.len() - 1);
            for end in [0usize, 1] {
                let b = &self.beams[ids[end * (ids.len() - 1)]];
                let of = self.crossing(b, end).filter(|_| b.along_x);
                let thick = of.map_or(0.0, |c| practice().spacer_mm.ribs * chosen[c].top as f64);
                let support = &mut line.supports[end * last];
                support.thick = support.thick.max(thick);
            }
        }
    }

    /// The beams that end on the beam `i` between its ends, with what they bring.
    fn hung(&self, i: usize) -> Vec<Hung> {
        let on = &self.beams[i];
        let mut out = Vec::new();
        for b in &self.beams {
            if b.along_x == on.along_x || !Self::ends_in(b, on) {
                continue;
            }
            for (k, n) in b.nodes.iter().enumerate() {
                let here =
                    b.ends[k] == on.across && (on.ends[0] + 1..on.ends[1]).contains(&b.across);
                if !here || self.column_at(n).is_some() {
                    continue;
                }
                let place = if k == 0 {
                    b.run.places.first()
                } else {
                    b.run.places.last()
                };
                let force = place.map_or(0.0, |p| {
                    p.strength.iter().map(|a| largest(a.v)).fold(0.0, f64::max)
                });
                out.push(Hung {
                    id: b.id.to_string(),
                    at: (b.across - on.ends[0]) as f64,
                    width: b.b,
                    force,
                });
            }
        }
        out
    }

    /// The lines of the other direction whose bars the line `l` meets.
    fn meets(&self, l: usize) -> Vec<usize> {
        self.crosses(l, |b, o| o.top == b.top)
    }

    /// The same of those whose tops are at another height, where the floor steps down (PR 5.6).
    fn passes(&self, l: usize) -> Vec<usize> {
        self.crosses(l, |b, o| {
            let low = |b: &Beam| b.top - b.h.round() as i64;
            o.top != b.top && low(o) < b.top && low(b) < o.top
        })
    }

    /// The lines of the other direction one of whose beams crosses one of the line `l` and is as
    /// `like` says beside it.
    fn crosses(&self, l: usize, like: impl Fn(&Beam, &Beam) -> bool) -> Vec<usize> {
        let of = |i: &usize| &self.beams[*i];
        let cross = |b: &Beam, o: &Beam| {
            let alike = o.grade == b.grade && o.along_x != b.along_x && like(b, o);
            let there = (o.ends[0]..=o.ends[1]).contains(&b.across);
            alike && there && (b.ends[0]..=b.ends[1]).contains(&o.across)
        };
        let all = 0..self.lines.len();
        all.filter(|m| {
            let mut mine = self.lines[l].iter().map(of);
            mine.any(|b| self.lines[*m].iter().map(of).any(|o| cross(b, o)))
        })
        .collect()
    }

    /// How deep the bars of every line lie: from its top to the stirrups over those of the top,
    /// from its bottom to the stirrups under those of the bottom, and from the first row of a
    /// face to the second.
    ///
    /// Along X they lie over those along Y, `passes` farther from the bottom. Which of the two
    /// lies over the other makes no odds for what a house costs (0.1 % in the houses it was
    /// tried on), and one rule for all houses is easier to keep. Beams of two heights may pass
    /// each other without it: where the bottoms are farther apart than the bars are thick both
    /// lie as low as they may.
    ///
    /// Beside the bars in the corners of a line there may be studs of the roof all the way along
    /// it: where no bar of the shops is as long as that line, a piece of one lies under another,
    /// and those along Y lie deeper by as much.
    ///
    /// Where the bars of a flight come up through the bars in the lower corners of a line, these lie
    /// as much higher as those cannot give way ([`House::flown`], PR 5.7).
    fn heights(&self, tie: f64, passes: f64) -> Vec<[f64; 3]> {
        let spacer = &practice().spacer_mm;
        let top = self.over(tie);
        // Bars of the other direction pass between two rows of a face, and concrete does.
        let gap = &self.norms.details().gap;
        let thick = passes / spacer.ribs;
        let row = (thick + thick.max(gap.bottom).max(gap.top)).max(2.0 * passes);
        let first = |l: usize| &self.beams[self.lines[l][0]];
        let near = |l: usize| match first(l).grade {
            true => spacer.ground,
            false => spacer.frame,
        };
        let meets: Vec<Vec<usize>> = (0..self.lines.len()).map(|l| self.meets(l)).collect();
        // Where the floor steps down beams of other heights go across too, their undersides near.
        let past: Vec<Vec<usize>> = (0..self.lines.len()).map(|l| self.passes(l)).collect();
        let low = |l: usize| first(l).top as f64 - first(l).h;
        let steps = |from: f64, to: f64| {
            let all = (0..).map(move |i| from + SPACER * f64::from(i));
            all.take_while(move |v| *v <= to)
        };
        let clear = |a: f64, b: f64| (a - b).abs() >= passes - 1e-6;
        // As much higher the bars of a line along Y may lie, and one along X more than that.
        let flown = |l: usize, under: f64| self.flown(l, under, tie, passes);
        let high = |l: usize| match flown(l, near(l)) {
            true => 0.0,
            false => 2.0 * passes,
        };
        let along_y: Vec<f64> = (0..self.lines.len())
            .map(|l| {
                let mut tried = steps(near(l), near(l) + high(l));
                let free = tried.find(|under| flown(l, *under));
                free.filter(|_| !first(l).along_x).unwrap_or(near(l))
            })
            .collect();
        let mut out: Vec<[f64; 3]> = (0..self.lines.len())
            .map(|l| {
                let b = first(l);
                let near = near(l);
                let over = if b.grade { near } else { top };
                if !b.along_x {
                    return [over + self.lower(l, passes), along_y[l], 0.0];
                }
                // How much higher than this line has them those across it have their bars.
                let higher = |m: &usize| low(*m) - low(l) + along_y[*m] - near;
                let across = || meets[l].iter().chain(&past[l]).map(higher);
                let free = |under: &f64| across().all(|higher| clear(higher, under - near));
                let both = |under: &f64| free(under) && flown(l, *under);
                // Past the bars of two heights it is twice as far.
                let twice = if past[l].is_empty() {
                    0.0
                } else {
                    2.0 * passes
                };
                let most = near + passes + 2.0 * SPACER + twice;
                let all = steps(near, most + high(l)).find(both);
                if let Some(under) = all.filter(|_| high(l) > 0.0) {
                    return [over, under, 0.0];
                }
                let tried = || steps(near, most);
                // Between beams of three heights there may be no such place: the one farthest
                // from their bars, and no thicker ones than pass there (`House::unders`).
                let far = |under: f64| {
                    across().fold(passes, |a, higher| a.min((higher - under + near).abs()))
                };
                let farthest = || {
                    let more = |best: (f64, f64), u: f64| match far(u) > best.1 + 1e-6 {
                        true => (u, far(u)),
                        false => best,
                    };
                    tried().fold((near, far(near)), more).0
                };
                [over, tried().find(free).unwrap_or_else(farthest), 0.0]
            })
            .collect();
        // All the second rows of a floor lie as deep: so they pass each other as the first ones
        // do, and those of the other direction.
        for l in 0..self.lines.len() {
            if out[l][2] > 0.0 {
                continue;
            }
            let b = first(l);
            let of_floor = |m: &usize| (first(*m).grade, first(*m).top) == (b.grade, b.top);
            let floor: Vec<usize> = (0..self.lines.len()).filter(of_floor).collect();
            // The lower net of the slabs goes over the second row of the top.
            let net = self.nets.get(&b.top).filter(|_| !b.grade);
            let lower = self.lower(l, passes);
            let least = floor.iter().fold(row.max(lower + passes), |a, m| {
                a.max(net.map_or(0.0, |deep| deep - out[*m][0]))
            });
            let least = (least / SPACER).ceil() * SPACER;
            let mut apart = vec![lower];
            let mut behind: Vec<f64> = Vec::new();
            for m in &floor {
                let level = |i: usize| first(i).h - out[i][1];
                apart.extend(meets[*m].iter().map(|o| (level(*m) - level(*o)).abs()));
                // Where the floor steps down a second row goes between the bars of the beams across
                // it, that lie at another height, and, if it can, past those at the bottom of a
                // higher beam that goes on in its line.
                let faces = |i: usize| {
                    let (b, [over, under, _]) = (first(i), out[i]);
                    let (top, bar) = (b.top as f64, tie + passes / 2.0);
                    [top - over - bar, top - b.h + under + bar]
                };
                let [high, low] = faces(*m);
                let on = self.higher(*m).into_iter().flatten();
                let on = on.filter_map(|b| self.lines.iter().position(|l| l.contains(&b)));
                let rows = |z: f64| [high - z, z - low].into_iter().filter(|v| *v > 0.0);
                let across = self.passes(*m).into_iter().flat_map(faces);
                apart.extend(across.flat_map(rows));
                behind.extend(on.flat_map(faces).flat_map(rows));
            }
            // As far from them as there is room for, no deeper than for one bar more.
            let near = |row: f64| {
                let of = |all: &[f64]| {
                    let far = all.iter().map(|v| (row - v).abs());
                    far.fold(passes, f64::min)
                };
                [of(&apart), of(&behind)]
            };
            let tried = steps(least, least + 2.0 * passes);
            let best = tried.fold((least, near(least)), |best, row| {
                let [a, b] = near(row);
                let better = a > best.1[0] + 1e-6 || (a > best.1[0] - 1e-6 && b > best.1[1] + 1e-6);
                match better {
                    true => (row, [a, b]),
                    false => best,
                }
            });
            floor.iter().for_each(|m| out[*m][2] = best.0);
        }
        out
    }

    /// Whether a line has studs of the roof in it and is longer, as far as the outer faces of its
    /// last supports and down there, than any bar of the shops.
    fn pieced(&self, l: usize) -> bool {
        let of = |i: usize| &self.beams[self.lines[l][i]];
        let (first, last) = (of(0), of(self.lines[l].len() - 1));
        let ends = [first.run.free.first(), last.run.free.last()];
        let faces = [
            ends[0].map_or(0.0, |f| f[0]),
            ends[1].map_or(0.0, |f| (last.ends[1] - last.ends[0]) as f64 - f[1]),
        ];
        let down = 2.0 * Beams::leg(self.shop.main[0] as f64);
        let long = (last.ends[1] - first.ends[0]) as f64 + faces[0] + faces[1] + down;
        let studs = self.studs.get(l).into_iter().flatten();
        let has = studs.into_iter().any(|s| *s != Studs::default());
        has && long > self.shop.stock[self.shop.stock.len() - 1] as f64
    }

    /// How much lower than the top bars along X those along Y lie in the floor of a line, `passes`
    /// at the least.
    fn lower(&self, l: usize, passes: f64) -> f64 {
        let first = |l: usize| &self.beams[self.lines[l][0]];
        let floor = |l: usize| (first(l).grade, first(l).top);
        let mut lines = (0..self.lines.len()).filter(|m| first(*m).along_x);
        if !lines.any(|m| floor(m) == floor(l) && self.pieced(m)) {
            return passes;
        }
        let two = 2.0 * practice().spacer_mm.ribs * self.shop.main[0] as f64;
        passes.max((two / SPACER).ceil() * SPACER)
    }

    /// How far under the top of a line the bars of the lower nets of the slabs begin that cross
    /// it: endless where there are none.
    pub fn over_net(&self, line: usize, slabs: &Slabs, nets: &Nets) -> f64 {
        let first = &self.beams[self.lines[line][0]];
        // Those along X are the lowest.
        let layers = if first.along_x { 2.0 } else { 1.0 };
        let plates = slabs.plates.iter().zip(&nets.plates);
        let here = |p: &Plate| !first.grade && !p.raft && p.top == first.top as f64;
        let room = plates.filter(|(p, _)| here(p)).map(|(p, n)| {
            let body = &p.slabs[0].body;
            body.h - body.under - layers * practice().spacer_mm.ribs * n.net.d as f64
        });
        room.fold(f64::INFINITY, f64::min)
    }

    /// Which bars of `set` pass along the top of each line over the lower nets of the slabs: in
    /// a thin slab a thick one would go through the bars that cross it there. Where the floor
    /// steps down none is thicker than those that pass each other there.
    fn over_nets(
        &self,
        tie: &TieBar,
        lines: &[Line],
        (laid, nets): (&Laid, &Nets),
        set: &[i64],
    ) -> Vec<Vec<i64>> {
        let ribs = practice().spacer_mm.ribs;
        let of = |(l, line): (usize, &Line)| {
            let room = self.over_net(l, &laid.slabs, nets) + TOUCH;
            // The bars between those in the corners lie as deep as these.
            let sits = self.sits(tie, set)[1];
            let fits = |d: &&i64| {
                let over = line.over + tie.d + sits + ribs * **d as f64 <= room;
                over && passes(**d) <= line.thickest
            };
            set.iter().filter(fits).copied().collect()
        };
        lines.iter().enumerate().map(of).collect()
    }

    /// The least and the most the bars of `set` sit off the two sides of a stirrup.
    fn sits(&self, tie: &TieBar, set: &[i64]) -> [f64; 2] {
        let of = set.iter().map(|d| tie.sits(self.norms.details(), *d));
        of.fold([f64::INFINITY, 0.0], |[a, b], v| [a.min(v), b.max(v)])
    }

    /// Which bars of `set` pass along the bottom of each line between those of the beams across
    /// it: beams of three heights may leave less room there than the thickest needs.
    fn unders(&self, tie: &TieBar, lines: &[Line], set: &[i64]) -> Vec<Vec<i64>> {
        let ribs = practice().spacer_mm.ribs;
        let low = |l: usize| {
            let b = &self.beams[self.lines[l][0]];
            b.top as f64 - b.h + lines[l].under
        };
        let of = |l: usize| {
            let across = self.meets(l).into_iter().chain(self.passes(l));
            let room = across.fold(f64::INFINITY, |a, m| a.min((low(l) - low(m)).abs()));
            // The corners of the two may hold thick bars and thin ones.
            let [least, most] = self.sits(tie, set);
            let passes = |d: &&i64| ribs * **d as f64 + most - least <= room + TOUCH;
            set.iter().filter(passes).copied().collect()
        };
        (0..self.lines.len()).map(of).collect()
    }

    /// The bars of a column as the beams along X, or those along Y, meet them, its middle `off`
    /// beside their axis; none of one on the axis that has them in its corners only: these stand
    /// outside of the bars of the beams.
    fn posts_of(
        &self,
        tie: &TieBar,
        (c, off): (usize, f64),
        cage: Cage,
        along_x: bool,
    ) -> Option<Posts> {
        let across = self.posts[c].1.sides[usize::from(along_x)];
        let half = practice().spacer_mm.ribs * cage.d as f64 / 2.0;
        let far = across / 2.0 - self.columns(tie).edge(cage.d);
        (cage.side > 2 || off != 0.0).then(|| Posts::new(cage.side, [far, half, off]))
    }

    /// The lines with their bars where they are, `passes` between those of the two directions
    /// ([`House::heights`]); `cages` are those of the columns when they are known.
    fn placed(&self, tie: &TieBar, (passes, ends): (f64, Ends), cages: &[Cage]) -> Vec<Line<'a>> {
        type Told<'l> = (usize, ((&'l Vec<usize>, &'l Vec<Studs>), &'l [f64; 3]));
        let heights = self.heights(tie.d, passes);
        let besides = self.besides(tie, passes, &heights, ends);
        let line = |(n, ((l, studs), [over, under, row])): Told| {
            let mut supports = Vec::new();
            // Among the bars of a higher beam that turn down there others go straight on in pairs.
            let behind = self.behind(n).map(|b| b && besides[n].inside);
            for (j, i) in l.iter().enumerate() {
                let b = &self.beams[*i];
                let length = (b.ends[1] - b.ends[0]) as f64;
                let free = &b.run.free;
                let from = free.first().map_or(0.0, |f| f[0]);
                let to = free.last().map_or(0.0, |f| length - f[1]);
                let support = |k: usize, half: f64| {
                    let column = self.column_at(b.nodes[k]).map(|c| (c, 0.0));
                    let column = column.or(self.aside[*i][k]);
                    let under = self.crossing(b, k).filter(|_| b.along_x);
                    let cage = column.and_then(|c| Some((c, *cages.get(c.0)?)));
                    let last = k == 0 || j + 1 == l.len();
                    let deep = besides[n].deep[k];
                    Support {
                        width: 2.0 * half,
                        thick: practice().spacer_mm.ribs * self.shop.main[0] as f64,
                        busy: false,
                        bare: false,
                        under: last && behind[k],
                        deep: if last { deep } else { f64::INFINITY },
                        crossed: under.map(|l| {
                            let wide = self.beams[self.lines[l][0]].b;
                            [wide / 2.0 - besides[l].mm - tie.d, heights[l][0] - over]
                        }),
                        posts: cage.and_then(|(c, cage)| self.posts_of(tie, c, cage, b.along_x)),
                        studs: studs[j + k],
                    }
                };
                if j == 0 {
                    supports.push(support(0, from));
                }
                supports.push(support(1, to));
            }
            Line {
                // Nothing goes across under those along Y.
                lap: self.pieced(n).then(|| match self.beams[l[0]].along_x {
                    true => self.lower(n, passes),
                    false => f64::INFINITY,
                }),
                beside: besides[n].mm,
                thickest: besides[n].thickest,
                spans: l
                    .iter()
                    .map(|i| {
                        let b = &self.beams[*i];
                        Span {
                            run: b.run,
                            b: b.b,
                            h: b.h,
                            length: (b.ends[1] - b.ends[0]) as f64,
                            concrete: b.concrete,
                            hung: self.hung(*i),
                            flight: self.flights[*i],
                        }
                    })
                    .collect(),
                supports,
                under: *under,
                over: *over,
                row: *row,
            }
        };
        let all = self.lines.iter().zip(&self.studs);
        let mut out: Vec<Line> = all.zip(&heights).enumerate().map(line).collect();
        // Where not even the thinnest top bars of a line can go beyond the beam that crosses under
        // its end they turn down between the two in the corners of that.
        let (judge, d) = (self.beams(tie), self.shop.main[0] as f64);
        let mut bare = Vec::new();
        for (l, ids) in self.lines.iter().enumerate() {
            for end in [0usize, 1] {
                let b = &self.beams[ids[end * (ids.len() - 1)]];
                let support = Support {
                    busy: true,
                    ..out[l].supports[end * ids.len()]
                };
                let stuck = b.along_x && judge.ahead(&out[l], &support, d).is_none();
                bare.extend(self.meets_at(b, end).filter(|_| stuck));
            }
        }
        for (c, at) in bare {
            if let Some(j) = at {
                out[c].supports[j].bare = true;
            }
        }
        out
    }

    /// The columns and the beams whose bars were chosen, by the ids of the model.
    pub fn column_ids(&self) -> Vec<&'a ColId> {
        self.posts.iter().map(|p| p.0).collect()
    }

    /// Whether a beam lies along X.
    pub fn along_x(&self, id: &str) -> bool {
        self.beams.iter().any(|b| b.id == id && b.along_x)
    }

    pub fn posts(&self) -> impl Iterator<Item = &Post<'a>> {
        self.posts.iter().map(|p| &p.1)
    }

    pub fn line_ids(&self) -> Vec<Vec<&'a str>> {
        let ids = |l: &Vec<usize>| l.iter().map(|i| self.beams[*i].id).collect();
        self.lines.iter().map(ids).collect()
    }

    /// The lines as [`Chosen`] has them.
    pub fn lines(&self, c: &Chosen) -> Vec<Line<'a>> {
        let thick = c.set[c.set.len() - 1];
        let cages: Vec<Cage> = c.columns.iter().map(|h| h.cage).collect();
        let mut lines = self.placed(&c.tie, (passes(thick), c.ends), &cages);
        self.thicken(&mut lines, &c.lines);
        lines
    }

    pub fn beams<'b>(&'b self, tie: &'b TieBar) -> Beams<'b> {
        Beams {
            norms: self.norms,
            rebar: &self.rebar,
            tie,
            shop: self.shop,
        }
    }

    /// What nets are judged with.
    pub fn plates(&self) -> Plates<'_> {
        Plates {
            norms: self.norms,
            rebar: &self.rebar,
            shop: self.shop,
        }
    }

    /// The slabs of the house beside the stirrups of the design.
    pub fn slabs(&self, tie: &TieBar) -> Result<Slabs<'a>, Refused> {
        let over = self.over(tie.d) + tie.d;
        Slabs::new(self.p, self.forces, self.acts, self.norms, tie.d, over)
    }

    /// The caps of its piles.
    pub fn caps(&self) -> Result<Vec<Cap<'a>>, Refused> {
        let concrete = |id: &sikkatu_model::MatId| concrete_of(self.p, self.norms, id);
        caps(self.p, self.forces, &self.acts.ends, concrete)
    }

    /// What keeps the foot of each column upright when a pile under it stands aside: by the
    /// strengths and the loads of the design, and by those there really are.
    pub fn props(&self, c: &Chosen) -> Vec<[Props; 2]> {
        let lines = self.lines(c);
        let beams = self.beams(&c.tie);
        let columns = self.columns(&c.tie);
        let mut out: Vec<[Props; 2]> = vec![Default::default(); self.posts.len()];
        // How far over its foot the grade beams of a column end.
        let mut tops: Vec<Option<f64>> = vec![None; self.posts.len()];
        for ((ids, line), tied) in self.lines.iter().zip(&lines).zip(&c.lines) {
            let ready = line.ready();
            for (i, at) in ids.iter().enumerate() {
                let b = &self.beams[*at];
                for (end, node) in b.nodes.iter().enumerate() {
                    let Some(post) = self.column_at(node).filter(|_| b.grade) else {
                        continue;
                    };
                    let foot = self.p.structure.columns[post].bottom_z_mm.0;
                    let top = (b.top - foot) as f64;
                    tops[post] = Some(tops[post].map_or(top, |t: f64| t.max(top)));
                    for (state, made) in [false, true].into_iter().enumerate() {
                        // A beam that begins at the column is on its higher side.
                        let side = &mut out[post][state].beams[usize::from(!b.along_x)][1 - end];
                        side.extend(beams.end_holds(line, &ready[i], i, tied, (end, made)));
                    }
                }
            }
        }
        for (i, (_, post)) in self.posts.iter().enumerate() {
            let cage = c.columns[i].cage;
            for (state, made) in [false, true].into_iter().enumerate() {
                out[i][state].foot = columns.stem(post, cage, None, made);
                out[i][state].above = tops[i].and_then(|t| columns.stem(post, cage, Some(t), made));
            }
        }
        out
    }

    /// The concrete over the stirrups of the beams along X: the upper net of the slabs lies on
    /// their bars, and the thinnest net there is has to have its own concrete over it.
    fn over(&self, tie: f64) -> f64 {
        let own = &practice().spacer_mm;
        let dry = self.norms.details().cover.dry;
        let thin = self
            .shop
            .nets
            .iter()
            .min()
            .filter(|_| !self.nets.is_empty());
        let needs = thin.map_or(0.0, |d| dry.max(*d as f64) + own.ribs * *d as f64 - tie);
        own.frame.max((needs / SPACER).ceil() * SPACER)
    }

    pub fn columns<'b>(&'b self, tie: &'b TieBar) -> Columns<'b> {
        Columns {
            norms: self.norms,
            rebar: &self.rebar,
            tie,
            over: practice().spacer_mm.frame,
        }
    }

    /// The cages that hold each of the columns, with their prices: those that still carry the
    /// loads of use with any one mistake of a site, where there are such. Where four bars in the
    /// corners are enough no others are looked at: the middle of the side of a column is the
    /// way of the bars of the beams.
    fn cages(&self, tie: &TieBar) -> Vec<BTreeMap<Cage, (Held, f64)>> {
        /// Four bars cost so many times more than eight thin ones before these are looked at.
        const FAR: f64 = 1.3;
        let judge = self.columns(tie);
        let of = |p: &Post| {
            let mut out = BTreeMap::new();
            for d in &self.shop.main {
                for c in judge.cages(p, *d) {
                    if let Some(h) = judge.held(p, c) {
                        let price = judge.price(self.shop, p, &h);
                        out.insert(c, (h, price));
                    }
                }
            }
            let forgives = |c: &Cage| judge.mistakes(p, *c).iter().all(|m| m.1 >= 1.0);
            let good: Vec<Cage> = out.keys().filter(|c| forgives(c)).copied().collect();
            if !good.is_empty() {
                out.retain(|c, _| good.contains(c));
            }
            // Unless they are far heavier.
            let least = |corners: bool| {
                let of = out.iter().filter(|(c, _)| (c.side == 2) == corners);
                of.map(|(_, h)| h.1).fold(f64::INFINITY, f64::min)
            };
            if least(true) <= FAR * least(false) && least(true).is_finite() {
                out.retain(|c, _| c.side == 2);
            }
            out
        };
        self.posts.iter().map(|(_, p)| of(p)).collect()
    }

    /// The cages of the columns of the diameters of `set`: few kinds, for each size of column.
    fn caged(
        &self,
        all: &[BTreeMap<Cage, (Held, f64)>],
        set: &[i64],
    ) -> Result<(Vec<Held>, f64), Vec<String>> {
        let mut out: Vec<Option<Held>> = vec![None; all.len()];
        let (mut price, mut weak) = (0.0, Vec::new());
        let mut sizes: Vec<[f64; 2]> = self.posts.iter().map(|p| p.1.sides).collect();
        sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
        sizes.dedup();
        let each = self.shop.kinds.column;
        for size in sizes {
            let here: Vec<usize> = (0..all.len())
                .filter(|i| self.posts[*i].1.sides == size)
                .collect();
            let mut kinds: Vec<Cage> = here
                .iter()
                .flat_map(|i| all[*i].keys())
                .filter(|c| set.contains(&c.d))
                .copied()
                .collect();
            kinds.sort_unstable();
            kinds.dedup();
            let costs: Vec<Vec<Option<f64>>> = here
                .iter()
                .map(|i| kinds.iter().map(|k| all[*i].get(k).map(|h| h.1)).collect())
                .collect();
            let Some(to) = fewest(&costs, each) else {
                let none = |i: &&usize| kinds.iter().all(|k| !all[**i].contains_key(k));
                weak.extend(
                    here.iter()
                        .filter(none)
                        .map(|i| self.posts[*i].0.to_string()),
                );
                continue;
            };
            for (i, k) in here.iter().zip(&to) {
                let (held, cost) = &all[*i][&kinds[*k]];
                out[*i] = Some(held.clone());
                price += cost;
            }
            let mut used = to;
            used.sort_unstable();
            used.dedup();
            price += each * used.len() as f64;
        }
        match weak.is_empty() {
            true => Ok((out.into_iter().flatten().collect(), price)),
            false => Err(weak),
        }
    }

    /// The stirrups of all the spans: few pairs of steps for the whole house. `asked` says for a
    /// span what they are for.
    fn stepped(
        &self,
        judge: &Beams,
        lines: &[Line],
        ready: &[Vec<Ready>],
        asked: impl Fn(usize, usize) -> Asked,
    ) -> Result<(Vec<Vec<Ties>>, f64), Vec<String>> {
        let steps = &practice().steps_mm;
        let pairs: Vec<(usize, usize)> = (0..steps.len())
            .flat_map(|d| (d..steps.len()).map(move |s| (d, s)))
            .collect();
        let mut costs = Vec::new();
        let mut found = Vec::new();
        for (l, spans) in ready.iter().enumerate() {
            for (s, r) in spans.iter().enumerate() {
                let ask = asked(l, s);
                let used = judge.by_steps(r, &ask, steps);
                let said = judge.by_steps(r, &Asked { times: 1.0, ..ask }, steps);
                let one = |k: usize| (steps[k], used[k].as_slice());
                let of = |(d, w): &(usize, usize)| {
                    let said = [*d, *w].map(|k| said[k].as_slice());
                    judge.ties(&lines[l], r, one(*d), one(*w), said)
                };
                let of: Vec<Option<(Ties, f64)>> = pairs.iter().map(of).collect();
                costs.push(of.iter().map(|o| o.map(|t| t.1)).collect::<Vec<_>>());
                found.push(of);
            }
        }
        let each = self.shop.kinds.ties;
        let Some(to) = fewest(&costs, each) else {
            let ids = self.lines.iter().flatten().map(|i| self.beams[*i].id);
            let none = costs
                .iter()
                .zip(ids)
                .filter(|(c, _)| c.iter().all(Option::is_none));
            return Err(none.map(|(_, id)| id.to_string()).collect());
        };
        let mut it = found.iter().zip(&to).filter_map(|(f, k)| f[*k]);
        let (mut out, mut price) = (Vec::new(), 0.0);
        for spans in ready {
            let mut line = Vec::new();
            for (t, cost) in it.by_ref().take(spans.len()) {
                line.push(t);
                price += cost;
            }
            out.push(line);
        }
        let mut used = to;
        used.sort_unstable();
        used.dedup();
        Ok((out, price + each * used.len() as f64))
    }

    /// The cheapest house there is; the parts no bars are enough for, when there are any.
    pub fn choose(&self) -> Result<Chosen, Refused> {
        self.choose_of(&self.shop.sets())
    }

    /// The cheapest house of these sets of diameters. Where the floor steps down the bars of the
    /// higher beams end over those of the lower ones, or about these when no bars are enough so.
    pub fn choose_of(&self, sets: &[Vec<i64>]) -> Result<Chosen, Refused> {
        let ways = match self.steps() {
            true => &Ends::ALL[self.shop.ways[0]..self.shop.ways[1]],
            false => &Ends::ALL[..1],
        };
        let mut out = Err(Refused::TooWeak(Vec::new()));
        for ends in ways {
            out = self.choose_with(sets, *ends);
            // How the bars end at a step makes no odds for a part that is weak elsewhere.
            if !matches!(&out, Err(Refused::TooWeak(weak)) if self.at_steps(weak)) {
                break;
            }
        }
        out
    }

    /// Whether one of these parts is a beam that ends where the floor steps down, or a column there.
    fn at_steps(&self, ids: &[String]) -> bool {
        let is = |id: &str| ids.iter().any(|w| w == id);
        (0..self.lines.len()).any(|l| {
            let line = &self.lines[l];
            let higher = self.higher(l);
            [0usize, 1].iter().any(|end| {
                let Some(on) = higher[*end] else {
                    return false;
                };
                let own = &self.beams[line[end * (line.len() - 1)]];
                let post = self.column_at(own.nodes[*end]);
                let post = post.map(|c| self.posts[c].0.as_str());
                is(self.beams[on].id) || is(own.id) || post.is_some_and(is)
            })
        })
    }

    /// Whether the floor steps down somewhere.
    pub fn steps(&self) -> bool {
        (0..self.lines.len()).any(|l| self.behind(l).contains(&true))
    }

    fn choose_with(&self, sets: &[Vec<i64>], ends: Ends) -> Result<Chosen, Refused> {
        let mut best: Option<Chosen> = None;
        let mut weak: Vec<String> = Vec::new();
        for tie in &self.shop.ties {
            let slabs = self.slabs(tie)?;
            let table = slabs.table(&self.plates());
            let laid = Laid { slabs, table };
            if laid
                .table
                .beside(&laid.slabs, &self.plates(), &[])
                .is_none()
            {
                let ids = laid.slabs.weak(&self.plates());
                if weak.is_empty() || ids.len() < weak.len() {
                    weak = ids;
                }
                continue;
            }
            let cages = self.cages(tie);
            let mut heights: Vec<f64> = self.shop.main.iter().map(|d| passes(*d)).collect();
            heights.dedup();
            let mut before = f64::INFINITY;
            for height in &heights {
                let sets: Vec<&Vec<i64>> = sets
                    .iter()
                    .filter(|s| passes(s[s.len() - 1]) == *height)
                    .collect();
                let mut least = f64::INFINITY;
                match self.with(tie, (*height, ends), &cages, &laid, &sets) {
                    Ok(c) => {
                        least = c.price;
                        if best.as_ref().is_none_or(|b| c.price < b.price) {
                            best = Some(c);
                        }
                    }
                    Err(w) if weak.is_empty() || w.len() < weak.len() => weak = w,
                    Err(_) => {}
                }
                // Thicker bars than those that no longer pay do not pay either.
                if least > before {
                    break;
                }
                before = before.min(least);
            }
        }
        best.ok_or(Refused::TooWeak(weak))
    }

    /// The cheapest house of the sets whose thickest bar needs the place `height`.
    fn with(
        &self,
        tie: &TieBar,
        (height, ends): (f64, Ends),
        cages: &[BTreeMap<Cage, (Held, f64)>],
        laid: &Laid,
        sets: &[&Vec<i64>],
    ) -> Result<Chosen, Vec<String>> {
        let judge = self.beams(tie);
        let lines = self.placed(tie, (height, ends), &[]);
        let ready: Vec<Vec<Ready>> = lines.iter().map(Line::ready).collect();
        let hold = practice().beam.tie_bars;
        let thin: Vec<i64> = self
            .shop
            .main
            .iter()
            .copied()
            .filter(|d| passes(*d) <= height)
            .collect();
        // The bars are not known yet: as far from the face as one row of the thickest is, and
        // stirrups that hold the thinnest.
        let (ties, _) = self.stepped(&judge, &lines, &ready, |l, _| Asked {
            a: lines[l].under.max(lines[l].over) + tie.d + height / 2.0,
            corners: [thin[0]; 2],
            beside: judge.beside(&lines[l], thin[thin.len() - 1]),
            hold: hold * thin[0] as f64,
            times: 1.0,
        })?;
        // Of every line its top and its bottom bars by the thickness of those in the corners,
        // once for all sets with the same bars of the columns between these.
        type Sides = [Vec<Options>; 2];
        type Between = Vec<(Option<Posts>, Studs)>;
        let mut known: BTreeMap<(usize, Between), Sides> = BTreeMap::new();
        let sides = |l: usize, line: &Line| -> Sides {
            let top = |c: &i64| judge.top(line, &ready[l], &ties[l], *c, &thin);
            let bottom = |c: &i64| judge.bottom(line, &ready[l], &ties[l], *c, &thin);
            [
                thin.iter().filter_map(top).collect(),
                thin.iter().filter_map(bottom).collect(),
            ]
        };
        let cheapest = |of: &[Options], set: &[i64]| -> Option<(i64, Vec<Extra>, f64)> {
            let of = of.iter().filter(|o| set.contains(&o.corner));
            of.filter_map(|o| o.of(set).map(|(e, price)| (o.corner, e, price)))
                .min_by(|a, b| a.2.total_cmp(&b.2))
        };
        // With them the lines whose bars do not go past the studs of the roof.
        let mut found: Vec<(Chosen, Vec<usize>)> = Vec::new();
        let mut weak: Vec<String> = Vec::new();
        let mut failed = |ids: Vec<String>| {
            if weak.is_empty() || ids.len() < weak.len() {
                weak = ids;
            }
        };
        for set in sets.iter().copied() {
            let mut none = Vec::new();
            let nets = laid.table.beside(&laid.slabs, &self.plates(), set);
            let (columns, mut price) = self.caged(cages, set).unwrap_or_else(|ids| {
                none.extend(ids);
                (Vec::new(), 0.0)
            });
            let mut chosen = Vec::new();
            let held: Vec<Cage> = columns.iter().map(|h: &Held| h.cage).collect();
            let mut lines = self.placed(tie, (height, ends), &held);
            let over = match &nets {
                Some((nets, _)) => self.over_nets(tie, &lines, (laid, nets), set),
                None => vec![set.clone(); lines.len()],
            };
            let under = self.unders(tie, &lines, set);
            let mut stuck: Vec<usize> = Vec::new();
            for (l, ids) in self.lines.iter().enumerate() {
                let mut both = |line: &Line| {
                    let posts = line.supports.iter().map(|s| (s.posts, s.studs)).collect();
                    let of = known.entry((l, posts));
                    let [tops, bottoms] = of.or_insert_with(|| sides(l, line));
                    cheapest(tops, &over[l]).zip(cheapest(bottoms, &under[l]))
                };
                let mut bars = both(&lines[l]);
                if bars.is_none() && lines[l].has_studs() {
                    lines[l].forget_studs();
                    bars = both(&lines[l]);
                    if bars.is_some() {
                        price += MOVED;
                        stuck.push(l);
                    }
                }
                match bars {
                    Some((t, b)) => {
                        price += t.2 + b.2;
                        chosen.push(Tied {
                            top: t.0,
                            over: t.1,
                            bottom: b.0,
                            under: b.1,
                            ties: ties[l].clone(),
                        });
                    }
                    None => none.extend(ids.iter().map(|i| self.beams[*i].id.to_string())),
                }
            }
            if let (true, Some((nets, more))) = (none.is_empty(), nets) {
                price += self.shop.kinds.diameter * set.len() as f64 + more;
                let chosen = Chosen {
                    ends,
                    set: set.clone(),
                    tie: tie.clone(),
                    columns,
                    lines: chosen,
                    nets,
                    price,
                };
                found.push((chosen, stuck));
            } else {
                failed(none);
            }
        }
        found.sort_by(|a, b| a.0.price.total_cmp(&b.0.price));
        // With the corners as they were chosen, and where no house is enough so, with thicker ones.
        for thicker in [false, true] {
            for (c, stuck) in &found {
                let held: Vec<Cage> = c.columns.iter().map(|h| h.cage).collect();
                let mut lines = self.placed(tie, (height, ends), &held);
                stuck.iter().for_each(|l| lines[*l].forget_studs());
                let over = self.over_nets(tie, &lines, (laid, &c.nets), &c.set);
                let under = self.unders(tie, &lines, &c.set);
                let sets = (over.as_slice(), under.as_slice());
                match self.settled(&judge, &lines, &ready, sets, (c.lines.clone(), thicker)) {
                    Ok((lines, more)) => {
                        return Ok(Chosen {
                            ends,
                            set: c.set.clone(),
                            tie: c.tie.clone(),
                            columns: c.columns.clone(),
                            lines,
                            nets: c.nets.clone(),
                            price: c.price + more,
                        });
                    }
                    Err(ids) => failed(ids),
                }
            }
        }
        Err(weak)
    }

    /// The lines with the stirrups for the bars that were chosen, every span judged once more
    /// with all its bars where they are; where it does not hold, or a mistake on the site
    /// would bring it down, its line is chosen again as if its moments were larger, with `thicker`
    /// bars in its corners where nothing else is enough. With them what they cost more than
    /// before; else the beams for which nothing helps.
    fn settled(
        &self,
        judge: &Beams,
        lines: &[Line<'a>],
        ready: &[Vec<Ready>],
        (over, under): (&[Vec<i64>], &[Vec<i64>]),
        (mut chosen, thicker): (Vec<Tied>, bool),
    ) -> Result<(Vec<Tied>, f64), Vec<String>> {
        let own = &practice().beam;
        let sum = |t: &Tied| t.over.iter().chain(&t.under).map(|e| e.price).sum::<f64>();
        let had: f64 = chosen.iter().map(sum).sum();
        // What the thicker ones in the corners cost more than those that were chosen.
        let mut corners = 0.0;
        // By how much each line is asked for more, and each span for more stirrups.
        let mut more = vec![1.0f64; lines.len()];
        let mut closer: Vec<Vec<f64>> = ready.iter().map(|r| vec![1.0; r.len()]).collect();
        // The deepest its bars have lain, so that the way to them ends.
        let mut deepest: Vec<Vec<f64>> = ready.iter().map(|r| vec![0.0; r.len()]).collect();
        // The last of those that hold, for a house that cannot forgive every mistake.
        let mut holds: Option<(Vec<Tied>, f64)> = None;
        let mut weak: Vec<String> = Vec::new();
        let mut lines = lines.to_vec();
        // The lines whose bars do not go past the studs of the roof any more.
        let mut stuck: Vec<usize> = Vec::new();
        for _ in 0..20 {
            stuck.drain(..).for_each(|l| lines[l].forget_studs());
            // What turns down over a beam cannot do it between bars that go there.
            for (l, line) in lines.iter_mut().enumerate() {
                let last = line.supports.len() - 1;
                for end in [0usize, 1] {
                    let busy = self.busy(l, end, &chosen);
                    let support = &mut line.supports[end * last];
                    support.busy |= busy;
                }
            }
            self.thicken(&mut lines, &chosen);
            let lines = lines.as_slice();
            // From the face to the middle of the bars pulled.
            let deep = |t: &Tied, l: usize, s: usize| {
                let (span, under) = (&ready[l][s].span, t.bottom_of(s));
                let of = |j: usize| judge.deep(&lines[l], span, t.top_at(j), under);
                of(s).max(of(s + 1))
            };
            for (l, t) in chosen.iter().enumerate() {
                for (s, a) in deepest[l].iter_mut().enumerate() {
                    *a = a.max(deep(t, l, s));
                }
            }
            let ask = |l: usize, s: usize| {
                let (t, r) = (&chosen[l], &ready[l][s]);
                let over = [t.top_at(s), t.top_at(s + 1)];
                let warns = judge.warns(&lines[l], r, over, t.bottom_of(s));
                let warns = warns.clamp(1.0, own.warns);
                Asked {
                    a: deepest[l][s],
                    corners: [t.top, t.bottom],
                    beside: judge.beside(&lines[l], t.top.max(t.bottom)),
                    hold: own.tie_bars * t.top.min(t.bottom) as f64,
                    times: warns * closer[l][s],
                }
            };
            let (ties, ties_price) = match self.stepped(judge, lines, ready, ask) {
                Ok(t) => t,
                Err(ids) => {
                    weak = ids;
                    break;
                }
            };
            let (mut all_hold, mut all_forgive, mut lost) = (true, true, false);
            weak.clear();
            for (l, line) in lines.iter().enumerate() {
                let t = &mut chosen[l];
                t.ties.clone_from(&ties[l]);
                let large: Vec<Ready> = ready[l].iter().map(|r| r.times(more[l])).collect();
                let thin = [t.top.min(t.bottom)];
                let tops = [over[l].as_slice(), &thin].concat();
                let set = [under[l].as_slice(), &thin].concat();
                // The bars between those in the corners, and these where they have to be thicker.
                let enough = |top: bool| -> Option<(i64, Vec<Extra>)> {
                    let (had, of) = if top {
                        (t.top, &tops)
                    } else {
                        (t.bottom, &set)
                    };
                    let more = of.iter().copied().filter(|d| thicker && *d > had);
                    let mut all = core::iter::once(had).chain(more);
                    all.find_map(|d| {
                        let options = match top {
                            true => judge.top(line, &large, &t.ties, d, of),
                            false => judge.bottom(line, &large, &t.ties, d, of),
                        };
                        Some((d, options?.of(of)?.0))
                    })
                };
                let (Some((top, over)), Some((bottom, under))) = (enough(true), enough(false))
                else {
                    if line.has_studs() {
                        stuck.push(l);
                        all_hold = false;
                        continue;
                    }
                    let ids = self.lines[l].iter().map(|i| self.beams[*i].id.to_string());
                    weak.extend(ids);
                    lost = true;
                    continue;
                };
                if (top, bottom) != (t.top, t.bottom) {
                    let of = |a: i64, b: i64| {
                        judge.corners(line, a, true) + judge.corners(line, b, false)
                    };
                    corners += of(top, bottom) - of(t.top, t.bottom);
                    (t.top, t.bottom) = (top, bottom);
                    all_hold = false;
                }
                (t.over, t.under) = (over, under);
                // The stirrups were chosen for the bars there were.
                all_hold &= (0..ready[l].len()).all(|i| deep(t, l, i) <= deepest[l][i] + 0.1);
                for (i, r) in ready[l].iter().enumerate() {
                    let [bars, forgives, ties] = judge.stands(line, r, i, t);
                    if !(bars && forgives) {
                        more[l] *= 1.05;
                    }
                    if !ties {
                        closer[l][i] *= 1.1;
                    }
                    all_forgive &= forgives && ties;
                    all_hold &= bars;
                    if !bars {
                        weak.push(self.beams[self.lines[l][i]].id.to_string());
                    }
                }
            }
            if lost {
                break;
            }
            if all_hold {
                let now: f64 = chosen.iter().map(sum).sum();
                holds = Some((chosen.clone(), ties_price + now - had + corners));
                if all_forgive {
                    break;
                }
            }
        }
        holds.ok_or(weak)
    }
}

/// The bars of a face of a beam in words: `2∅12+1∅16`.
pub fn said(f: Face) -> String {
    let more = match f.more.n {
        0 => String::new(),
        n => format!("+{n}\u{2205}{}", f.more.d),
    };
    format!("2\u{2205}{}{more}", f.corner)
}
