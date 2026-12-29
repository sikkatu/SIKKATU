// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checks of the frame (PR 4.2): they read the model alone and share no code with
//! `struct.derive`, so they judge a frame drawn by hand or edited as well.
//!
//! * `load-path`: every column, beam and slab has a chain of supports down to a pile. A
//!   beam lies at each end on a column or on a beam across it that goes on through that
//!   point or hangs there, or hangs itself from a column a beam goes on beyond; a slab
//!   lies on beams along two of its sides or more, a strip up to [`HANGS_MM`] wide on
//!   one, or on three columns and more; a column stands on a cap or a raft with piles.
//!   Only the element that lacks its own support is named; what stands on it is in
//!   `data.above`. [`chain`] says the chain of an element in words.
//!   The landing of a U-shaped stair lies on the wall at its far edge; a panel or a thin wall
//!   does not bear it, and posts under it have nothing to stand on (`landing-unheld`, PR 4.9).
//! * `lateral`: along x and along y at least two lines of the frame have beams between
//!   columns on every deck.
//! * `continuity`: a column goes without a gap from the floor of the lowest storey to the
//!   highest beam that ends at it and to the top of the last storey over it.
//! * `piles`: under every column a cap or a raft with a pile of that column, two piles no
//!   closer than the norm package allows (`pile-spacing`), a borehole within the distance
//!   of `data/struct_rules.json` (`geology-far`); a frame without any borehole has no
//!   foundation (`geology-missing`).
//! * `stale-struct`: the frame was made from the plan, the grid, the storeys, the boreholes
//!   and the snow and ground level of the site as they stand (`struct.derived_from`, code
//!   `stale-plan`).
//! * `stale-loads` (PR 4.3): the loads were built from the frame, the plan, the library, the
//!   site and the norm package as they stand (`loads.built_from`, code `stale-plan`).
//!
//! A project without a frame skips them ([`NO_FRAME`]), one without loads the last
//! ([`NO_LOADS`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::json;
use sikkatu_geom::{Location, Poly, Pt};
use sikkatu_model::catalog::STAIR_WALL_LEAST_MM;
use sikkatu_model::landing::{self, Edge};
use sikkatu_model::lang::{list_sep, object, ByLang, TextFile};
use sikkatu_model::{
    content_hash, lib_loads_hash, site_loads_hash, Beam, BeamKind, Code, Column, Footing,
    FootingKind, Issue, Node, Project, Sha256Hex, Slab, Space, Xy,
};

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::contact::floating;

pub const LOAD_PATH: &str = "load-path";
pub const LATERAL: &str = "lateral";
pub const CONTINUITY: &str = "continuity";
pub const PILES: &str = "piles";
pub const STALE_STRUCT: &str = "stale-struct";
pub const STALE_LOADS: &str = "stale-loads";

/// Why the checks of the frame do not run: there is none.
pub const NO_FRAME: &str = "no-frame";
/// Why `stale-loads` does not run: no loads have been built.
pub const NO_LOADS: &str = "no-loads";

/// The widest strip of a slab that may hang from one beam.
pub const HANGS_MM: i64 = 2000;

/// Heights and places agree within a millimetre.
const TOL_MM: i64 = 1;

/// The texts of the checks (`data/texts_<lang>.json`, object `struct_check`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    column: String,
    beam: String,
    slab: String,
    on_column: String,
    on_beam: String,
    on_cap: String,
    on_raft: String,
    on_piles: String,
    spacing: String,
    landing_panel: String,
    landing_thin: String,
    landing_open: String,
    stale: String,
    stale_loads: String,
    blocks: BTreeMap<String, String>,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    object(TextFile::Texts, "struct_check", &T)
}

/// How far a borehole may be from a column (`data/struct_rules.json`).
fn borehole_far_mm() -> i64 {
    #[derive(Deserialize)]
    struct File {
        pile: Pile,
    }
    #[derive(Deserialize)]
    struct Pile {
        borehole_far_mm: i64,
    }
    static V: OnceLock<i64> = OnceLock::new();
    *V.get_or_init(|| {
        serde_json::from_str::<File>(include_str!("../../data/struct_rules.json"))
            .expect("data/struct_rules.json has pile.borehole_far_mm")
            .pile
            .borehole_far_mm
    })
}

fn has_frame(p: &Project) -> bool {
    let s = &p.structure;
    !(s.columns.is_empty() && s.beams.is_empty() && s.slabs.is_empty())
}

/// The point lies in the contour or on its edge.
fn covers(ring: &[Xy], q: (i64, i64)) -> bool {
    let ring = ring.iter().map(|v| Pt::new(v.0 .0, v.1 .0)).collect();
    Poly::new(ring).locate(Pt::new(q.0, q.1)) != Location::Outside
}

/// A stretch of a line along x or y at a height.
#[derive(Clone, Copy, Debug)]
struct Line {
    along_x: bool,
    pos: i64,
    lo: i64,
    hi: i64,
    top: i64,
    /// Its underside.
    low: i64,
}

impl Line {
    /// Whether what lies with its top at `top` lies on this beam: at its height, or, under a
    /// terrace on a roof, where the floor steps down, in the side of it (PR 5.7).
    fn bears(&self, top: i64) -> bool {
        (self.top - top).abs() <= TOL_MM || self.top > top && self.low < top
    }

    fn ends(&self) -> [(i64, i64); 2] {
        [self.lo, self.hi].map(|t| {
            if self.along_x {
                (t, self.pos)
            } else {
                (self.pos, t)
            }
        })
    }

    /// Whether the point lies on the stretch, its ends included.
    fn holds(&self, q: (i64, i64)) -> bool {
        let (t, pos) = if self.along_x { q } else { (q.1, q.0) };
        pos == self.pos && self.lo <= t && t <= self.hi
    }
}

/// The frame with its places worked out.
struct View<'a> {
    p: &'a Project,
    columns: Vec<(&'a Column, (i64, i64))>,
    beams: Vec<(&'a Beam, Line)>,
}

/// What holds an element: its supports by their kind and their place in the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Column(usize),
    Beam(usize),
}

impl<'a> View<'a> {
    fn of(p: &'a Project) -> View<'a> {
        let axis: BTreeMap<&str, i64> =
            p.grid.iter().map(|g| (g.id.as_str(), g.pos_mm.0)).collect();
        let at = |n: &Node| Some((*axis.get(n.x.as_str())?, *axis.get(n.y.as_str())?));
        let level = |id: &str| p.levels.iter().find(|l| l.id.as_str() == id);
        let columns = p
            .structure
            .columns
            .iter()
            .filter_map(|c| Some((c, at(&c.node)?)))
            .collect();
        let beams = p
            .structure
            .beams
            .iter()
            .filter_map(|b| {
                let (a, z, l) = (at(&b.a)?, at(&b.b)?, level(b.level.as_str())?);
                let top = b.top(l).0;
                let deep = p.lib.sections.iter().find(|s| s.id == b.section);
                let low = top - deep.map_or(0, |s| s.h_mm.0);
                let line = match (a.0 == z.0, a.1 == z.1) {
                    (false, true) => Line {
                        along_x: true,
                        pos: a.1,
                        lo: a.0.min(z.0),
                        hi: a.0.max(z.0),
                        top,
                        low,
                    },
                    (true, false) => Line {
                        along_x: false,
                        pos: a.0,
                        lo: a.1.min(z.1),
                        hi: a.1.max(z.1),
                        top,
                        low,
                    },
                    _ => return None,
                };
                Some((b, line))
            })
            .collect();
        View { p, columns, beams }
    }

    /// The cap or the raft with piles a column stands on.
    fn foot(&self, c: usize) -> Option<&'a Footing> {
        let (column, at) = self.columns[c];
        self.p.structure.footings.iter().find(|f| {
            f.kind != FootingKind::GradeBeam
                && !f.piles.is_empty()
                && (f.top_z_mm.0 - column.bottom_z_mm.0).abs() <= TOL_MM
                && f.contour.as_ref().is_some_and(|c| covers(c, at))
        })
    }

    /// Whether a column has what it stands on. A frame without any footing waits for its
    /// foundation: its columns end the chains.
    fn stands(&self, c: usize) -> bool {
        self.p.structure.footings.is_empty() || self.foot(c).is_some()
    }

    /// The column at `q` a beam with its top at `top` can lie on.
    fn column_at(&self, q: (i64, i64), top: i64) -> Option<usize> {
        self.columns
            .iter()
            .position(|(c, at)| *at == q && c.bottom_z_mm.0 < top && top <= c.top_z_mm.0 + TOL_MM)
    }

    /// What holds beam `b` at its end `q`: a column; a beam across it that goes on through
    /// the point or hangs there; or, where another beam goes on along the same line, what
    /// holds that one at its far end. Two beams that only end at each other do not hold
    /// each other. `seen` are the beams of the line passed on the way.
    fn under_end(&self, b: usize, q: (i64, i64), seen: &mut BTreeSet<usize>) -> Option<On> {
        let l = &self.beams[b].1;
        if let Some(c) = self.column_at(q, l.top) {
            return Some(On::Column(c));
        }
        let level = |o: &Line| (o.top - l.top).abs() <= TOL_MM;
        let lower = self.beams[b].0.kind == BeamKind::Floor && self.beams[b].0.top_z_mm.is_some();
        let bears = |o: &Line| level(o) || lower && o.bears(l.top);
        let across = |f: &dyn Fn(&Line) -> bool| {
            self.beams
                .iter()
                .position(|(_, o)| o.along_x != l.along_x && bears(o) && o.holds(q) && f(o))
        };
        if let Some(i) = across(&|o| !o.ends().contains(&q)) {
            return Some(On::Beam(i));
        }
        seen.insert(b);
        let next = self.beams.iter().enumerate().find(|(i, (_, o))| {
            !seen.contains(i)
                && o.along_x == l.along_x
                && o.pos == l.pos
                && level(o)
                && o.ends().contains(&q)
        });
        if let Some((i, (_, o))) = next {
            let [lo, hi] = o.ends();
            let far = if lo == q { hi } else { lo };
            if let Some(on) = self.under_end(i, far, seen) {
                return Some(on);
            }
        }
        // The beam across is drawn as two that meet here, or hangs from its column.
        let below = across(&|o| o.ends()[1] == q);
        let above = across(&|o| o.ends()[0] == q);
        match (below, above) {
            (Some(i), Some(_)) => Some(On::Beam(i)),
            (Some(i), None) | (None, Some(i)) => self.hangs(i, q).then_some(On::Beam(i)),
            (None, None) => None,
        }
    }

    /// Beam `b` hangs with its end `q`: a column holds its other end, and a beam no
    /// shorter goes on beyond that column.
    fn hangs(&self, b: usize, q: (i64, i64)) -> bool {
        let l = &self.beams[b].1;
        let [lo, hi] = l.ends();
        let held = if lo == q { hi } else { lo };
        self.column_at(held, l.top).is_some()
            && self.beams.iter().enumerate().any(|(i, (_, o))| {
                i != b
                    && o.along_x == l.along_x
                    && o.pos == l.pos
                    && (o.top - l.top).abs() <= TOL_MM
                    && o.ends().contains(&held)
                    && o.hi - o.lo >= l.hi - l.lo
            })
    }

    /// What beam `b` lies on; `None` when an end has nothing under it. A beam that hangs
    /// from a column lies on it alone.
    fn under_beam(&self, b: usize) -> Option<Vec<On>> {
        let l = self.beams[b].1;
        let ends = l.ends().map(|q| self.under_end(b, q, &mut BTreeSet::new()));
        match ends {
            [Some(a), Some(z)] => Some(vec![a, z]),
            [Some(on @ On::Column(_)), None] => self.hangs(b, l.ends()[1]).then(|| vec![on]),
            [None, Some(on @ On::Column(_))] => self.hangs(b, l.ends()[0]).then(|| vec![on]),
            _ => None,
        }
    }

    /// The beams and columns a slab lies on; `None` when they do not hold it.
    fn under_slab(&self, s: &Slab) -> Option<Vec<On>> {
        let l = self.p.levels.iter().find(|l| l.id == s.level)?;
        let top = s.top(l).0;
        let xs = || s.contour.iter().map(|v| v.0 .0);
        let ys = || s.contour.iter().map(|v| v.1 .0);
        let (x0, x1) = (xs().min()?, xs().max()?);
        let (y0, y1) = (ys().min()?, ys().max()?);
        // Beams that run along an edge of the slab or under it, by their lines.
        let mut lines: BTreeSet<(bool, i64)> = BTreeSet::new();
        let mut on = Vec::new();
        for (i, (_, b)) in self.beams.iter().enumerate() {
            if !(b.top == top || s.drop_mm.0 > 0 && b.bears(top)) && (b.top - top).abs() > TOL_MM {
                continue;
            }
            let (across, along) = if b.along_x {
                ((y0, y1), (x0, x1))
            } else {
                ((x0, x1), (y0, y1))
            };
            let (lo, hi) = (b.lo.max(along.0), b.hi.min(along.1));
            if b.pos < across.0 || b.pos > across.1 || hi <= lo {
                continue;
            }
            // Its middle over the slab: inside, or on the edge.
            let mid = (lo + hi) / 2;
            let q = if b.along_x {
                (mid, b.pos)
            } else {
                (b.pos, mid)
            };
            if covers(&s.contour, q) {
                lines.insert((b.along_x, b.pos));
                on.push(On::Beam(i));
            }
        }
        let narrow = (x1 - x0).min(y1 - y0) <= HANGS_MM;
        if lines.len() >= 2 || lines.len() == 1 && narrow {
            return Some(on);
        }
        let posts: Vec<On> = (0..self.columns.len())
            .filter(|&c| {
                let (column, at) = self.columns[c];
                covers(&s.contour, at)
                    && column.bottom_z_mm.0 < top
                    && top <= column.top_z_mm.0 + TOL_MM
            })
            .map(On::Column)
            .collect();
        (posts.len() >= 3).then_some(posts)
    }

    fn name(&self, on: On) -> &str {
        match on {
            On::Column(c) => self.columns[c].0.id.as_str(),
            On::Beam(b) => self.beams[b].0.id.as_str(),
        }
    }

    /// The chain from `on` down in words, one support a step; it ends early where the
    /// next one is missing.
    fn down(&self, mut on: On, out: &mut String) {
        let t = texts();
        let say = |tpl: &str, id: &str| tpl.replace("{id}", id);
        let mut seen = BTreeSet::new();
        loop {
            match on {
                On::Beam(b) => {
                    let next = self.under_beam(b).and_then(|v| v.first().copied());
                    let Some(next) = next.filter(|_| seen.insert(b)) else {
                        return;
                    };
                    on = next;
                    out.push_str(&match on {
                        On::Beam(_) => say(&t.on_beam, self.name(on)),
                        On::Column(_) => say(&t.on_column, self.name(on)),
                    });
                }
                On::Column(c) => {
                    let Some(f) = self.foot(c) else {
                        return;
                    };
                    let raft = f.kind == FootingKind::Raft;
                    out.push_str(&say(
                        if raft { &t.on_raft } else { &t.on_cap },
                        f.id.as_str(),
                    ));
                    let id = &self.columns[c].0.id;
                    let own: Vec<&str> = self
                        .p
                        .structure
                        .piles
                        .iter()
                        .filter(|x| x.cap == f.id && x.column.as_ref() == Some(id))
                        .map(|x| x.id.as_str())
                        .collect();
                    if !own.is_empty() {
                        out.push_str(&t.on_piles.replace("{ids}", &own.join(list_sep())));
                    }
                    return;
                }
            }
        }
    }
}

/// The chain of supports of a column, a beam or a slab in words, as far down as it goes:
/// "column col-3 on pile cap ftg-2 on piles pil-4, pil-5".
pub fn chain(p: &Project, id: &str) -> Option<String> {
    let v = View::of(p);
    let t = texts();
    if let Some(c) = v.columns.iter().position(|(c, _)| c.id.as_str() == id) {
        let mut out = t.column.replace("{id}", id);
        v.down(On::Column(c), &mut out);
        return Some(out);
    }
    if let Some(b) = v.beams.iter().position(|(b, _)| b.id.as_str() == id) {
        let mut out = t.beam.replace("{id}", id);
        v.down(On::Beam(b), &mut out);
        return Some(out);
    }
    let s = p.structure.slabs.iter().find(|s| s.id.as_str() == id)?;
    let mut out = t.slab.replace("{id}", id);
    if let Some(on) = v.under_slab(s).and_then(|v| v.first().copied()) {
        out.push_str(
            &match on {
                On::Beam(_) => &t.on_beam,
                On::Column(_) => &t.on_column,
            }
            .replace("{id}", v.name(on)),
        );
        v.down(on, &mut out);
    }
    Some(out)
}

/// The parts of the frame `load-path` finds nothing under.
pub(crate) fn unheld(p: &Project) -> BTreeSet<String> {
    let all = load_path_issues(p).0;
    all.into_iter().flat_map(|i| i.ids).collect()
}

/// The elements without a support of their own, each with what stands on it.
fn load_path_issues(p: &Project) -> (Vec<Issue>, usize) {
    let v = View::of(p);
    let slabs: Vec<Option<Vec<On>>> = p.structure.slabs.iter().map(|s| v.under_slab(s)).collect();
    let mut beams: Vec<Option<Vec<On>>> = (0..v.beams.len()).map(|b| v.under_beam(b)).collect();
    // Beams that only lie on one another in a ring lie on nothing.
    let mut down: BTreeSet<usize> = BTreeSet::new();
    loop {
        let more: Vec<usize> = (0..beams.len())
            .filter(|b| !down.contains(b))
            .filter(|&b| {
                beams[b].iter().flatten().any(|on| match on {
                    On::Column(_) => true,
                    On::Beam(o) => down.contains(o),
                })
            })
            .collect();
        if more.is_empty() {
            break;
        }
        down.extend(more);
    }
    for (b, under) in beams.iter_mut().enumerate() {
        if !down.contains(&b) {
            *under = None;
        }
    }
    // The elements that lean on `on`, one over the other.
    let above = |on: On| -> Vec<String> {
        let mut held: Vec<On> = vec![on];
        let mut out: Vec<String> = Vec::new();
        let mut i = 0;
        while i < held.len() {
            for (b, under) in beams.iter().enumerate() {
                let next = On::Beam(b);
                if under.iter().flatten().any(|o| *o == held[i]) && !held.contains(&next) {
                    held.push(next);
                    out.push(v.name(next).to_string());
                }
            }
            i += 1;
        }
        for (s, under) in p.structure.slabs.iter().zip(&slabs) {
            if under.iter().flatten().any(|o| held.contains(o)) {
                out.push(s.id.to_string());
            }
        }
        out
    };
    let mut out = Vec::new();
    let mut push = |id: String, on: Vec<String>| {
        let words = chain(p, &id);
        let mut i = Issue::new(Code::LoadPathBroken, vec![id], &[]);
        if let Some(words) = words {
            i = i.with_data("chain", json!(words));
        }
        if !on.is_empty() {
            i = i.with_data("above", json!(on));
        }
        out.push(i);
    };
    for (c, (column, _)) in v.columns.iter().enumerate() {
        if !v.stands(c) {
            push(column.id.to_string(), above(On::Column(c)));
        }
    }
    for (b, (beam, _)) in v.beams.iter().enumerate() {
        if beams[b].is_none() {
            push(beam.id.to_string(), above(On::Beam(b)));
        }
    }
    for (s, under) in p.structure.slabs.iter().zip(&slabs) {
        if under.is_none() {
            push(s.id.to_string(), Vec::new());
        }
    }
    let all = v.columns.len() + v.beams.len() + slabs.len();
    (out, all)
}

/// Fewer than two lines of beams between columns that every deck has, along x or y.
fn lateral_issues(p: &Project) -> Vec<Issue> {
    let v = View::of(p);
    let at: BTreeSet<(i64, i64)> = v.columns.iter().map(|c| c.1).collect();
    let mut decks: Vec<i64> = p
        .levels
        .iter()
        .map(|l| l.elevation_mm.0 + l.height_mm.0)
        .collect();
    decks.sort_unstable();
    let top = decks.last().copied().unwrap_or(0);
    let mut out = Vec::new();
    for (along_x, name) in [(true, "X"), (false, "Y")] {
        let lines = |z: i64| -> BTreeSet<i64> {
            v.beams
                .iter()
                .map(|(_, l)| l)
                .filter(|l| l.along_x == along_x && l.ends().iter().all(|q| at.contains(q)))
                // Above the last storey only a roof goes on.
                .filter(|l| l.top == z || z == top && l.top > z)
                .map(|l| l.pos)
                .collect()
        };
        let common = decks
            .iter()
            .map(|&z| lines(z))
            .reduce(|a, b| a.intersection(&b).copied().collect())
            .unwrap_or_default();
        if common.len() < 2 {
            out.push(
                Issue::new(
                    Code::LateralSystemMissing,
                    Vec::new(),
                    &[("detail", name.to_string())],
                )
                .with_data("direction", json!(name))
                .with_data("lines", json!(common.len())),
            );
        }
    }
    out
}

/// Columns with a gap between the lowest floor and what they have to reach.
fn continuity_issues(p: &Project) -> Vec<Issue> {
    let v = View::of(p);
    let mut at: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, (_, q)) in v.columns.iter().enumerate() {
        at.entry(*q).or_default().push(i);
    }
    let floor = p.levels.iter().map(|l| l.elevation_mm.0).min().unwrap_or(0);
    let top_of = |s: &Space| {
        let l = p.levels.iter().find(|l| l.id == s.level)?;
        Some(l.elevation_mm.0 + l.height_mm.0)
    };
    // Under the slab of a terrace on a roof alone a column ends as much lower as the slab is.
    let ends = |z: i64, q: (i64, i64)| -> i64 {
        let over = p.structure.slabs.iter().filter(|s| {
            let l = p.levels.iter().find(|l| l.id == s.level);
            l.is_some_and(|l| l.elevation_mm.0 == z) && covers(&s.contour, q)
        });
        z - over.map(|s| s.drop_mm.0).min().unwrap_or(0)
    };
    let mut out = Vec::new();
    for (q, columns) in at {
        let storey = p
            .arch
            .spaces
            .iter()
            // A terrace on the roof of the storey below has nothing over it (PR 5.7).
            .filter(|s| s.open_sky.is_none() && covers(&s.contour, q))
            .filter_map(top_of)
            .max()
            .map(|z| ends(z, q));
        let beam = v
            .beams
            .iter()
            .filter(|(_, l)| l.ends().contains(&q))
            .map(|(_, l)| l.top)
            .max();
        let need = storey.max(beam).unwrap_or(floor);
        let mut parts: Vec<(i64, i64, &Column)> = columns
            .iter()
            .map(|&i| {
                let c = v.columns[i].0;
                (c.bottom_z_mm.0, c.top_z_mm.0, c)
            })
            .collect();
        parts.sort_by_key(|x| (x.0, x.1));
        let mut reached = floor;
        let mut last = parts[0].2;
        let mut gap: Option<(i64, i64, &Column)> = None;
        for (lo, hi, c) in &parts {
            if *lo > reached + TOL_MM && reached < need {
                gap.get_or_insert((reached, *lo, *c));
            }
            if *hi > reached {
                reached = *hi;
                last = *c;
            }
        }
        if gap.is_none() && reached + TOL_MM < need {
            gap = Some((reached, need, last));
        }
        if let Some((from, to, c)) = gap {
            out.push(
                Issue::new(Code::ColumnGap, vec![c.id.to_string()], &[])
                    .with_data("from_z_mm", json!(from))
                    .with_data("to_z_mm", json!(to)),
            );
        }
    }
    out
}

/// Columns without piles, piles too close, boreholes too far or none at all.
fn pile_issues(ctx: &CheckCtx) -> Vec<Issue> {
    let p = ctx.model;
    let v = View::of(p);
    let mut out = Vec::new();
    if p.geology.boreholes.is_empty() && p.structure.footings.is_empty() {
        out.push(Issue::new(Code::GeologyMissing, Vec::new(), &[]));
        return out;
    }
    for (c, at) in &v.columns {
        // The level of the cap is the matter of the load path.
        let own = p.structure.piles.iter().any(|x| {
            x.column.as_ref() == Some(&c.id)
                && p.structure.footings.iter().any(|f| {
                    f.id == x.cap
                        && f.piles.contains(&x.id)
                        && f.contour.as_ref().is_some_and(|c| covers(c, *at))
                })
        });
        if !own {
            out.push(Issue::new(
                Code::PileMissingUnderColumn,
                vec![c.id.to_string()],
                &[],
            ));
        }
    }
    let side = |x: &sikkatu_model::Pile| {
        p.lib
            .sections
            .iter()
            .find(|s| s.id == x.section)
            .map_or(0, |s| s.b_mm.0.max(s.h_mm.0))
    };
    let times = ctx.norms.map_or(3.0, |n| n.pile_layout().spacing_sides);
    let piles = &p.structure.piles;
    for (i, a) in piles.iter().enumerate() {
        for b in &piles[i + 1..] {
            let (dx, dy) = (a.x_mm.0 - b.x_mm.0, a.y_mm.0 - b.y_mm.0);
            let least = (times * side(a).max(side(b)) as f64).ceil() as i64;
            if dx.abs() >= least || dy.abs() >= least {
                continue;
            }
            let apart = ((dx * dx + dy * dy) as f64).sqrt();
            if apart + (TOL_MM as f64) < least as f64 {
                let detail = texts()
                    .spacing
                    .replace("{gap}", &format!("{apart:.0}"))
                    .replace("{min}", &least.to_string());
                out.push(
                    Issue::new(
                        Code::PileSpacing,
                        vec![a.id.to_string(), b.id.to_string()],
                        &[("detail", detail)],
                    )
                    .with_data("gap_mm", json!(apart.round() as i64))
                    .with_data("min_mm", json!(least)),
                );
            }
        }
    }
    let far = i128::from(borehole_far_mm()).pow(2);
    let lone: Vec<String> = v
        .columns
        .iter()
        .filter(|(_, q)| {
            !p.geology.boreholes.iter().any(|b| {
                let (dx, dy) = (i128::from(b.x_mm.0 - q.0), i128::from(b.y_mm.0 - q.1));
                dx * dx + dy * dy <= far
            })
        })
        .map(|(c, _)| c.id.to_string())
        .collect();
    if !lone.is_empty() && !p.geology.boreholes.is_empty() {
        out.push(Issue::new(Code::GeologyFar, lone, &[]));
    }
    out
}

/// The landings of the stairs whose far edge nothing holds: a panel or a thin wall is there, or no
/// wall (PR 4.9), and posts have nothing to stand on there (PR 5.4).
fn landing_issues(p: &Project) -> Vec<Issue> {
    let t = texts();
    let of = |s: &sikkatu_model::Stair| {
        if landing::posts(p, s).is_some() {
            return None;
        }
        let (words, mm) = match landing::edge(p, s)? {
            Edge::In(_) => return None,
            Edge::Panel(mm) => (&t.landing_panel, Some(mm)),
            Edge::Thin(mm) => (&t.landing_thin, Some(mm)),
            Edge::Open => (&t.landing_open, None),
        };
        let least = STAIR_WALL_LEAST_MM.to_string();
        let detail = words
            .replace("{mm}", &mm.unwrap_or(0).to_string())
            .replace("{least}", &least);
        let issue = Issue::new(
            Code::LandingUnheld,
            vec![s.id.to_string()],
            &[("detail", detail)],
        );
        Some(match mm {
            Some(mm) => issue.with_data("wall_mm", json!(mm)),
            None => issue,
        })
    };
    p.arch.stairs.iter().filter_map(of).collect()
}

/// A block, its hash now and the one written when something was made from it.
type Made<'a> = (
    &'static str,
    Result<Sha256Hex, serde_json::Error>,
    &'a Sha256Hex,
);

/// The finding `stale-plan` of `block` made from inputs of which some have changed since.
fn changed(block: &str, words: &str, from: Vec<Made>) -> Vec<Issue> {
    let changed: Vec<&str> = from
        .into_iter()
        .filter(|(_, now, was)| now.as_ref().ok() != Some(was))
        .map(|(name, ..)| name)
        .collect();
    if changed.is_empty() {
        return Vec::new();
    }
    let t = texts();
    let names: Vec<&str> = changed
        .iter()
        .map(|c| t.blocks.get(*c).map_or(*c, String::as_str))
        .collect();
    let detail = words.replace("{blocks}", &names.join(list_sep()));
    vec![
        Issue::new(Code::StalePlan, Vec::new(), &[("detail", detail)])
            .with_data("block", json!(block))
            .with_data("changed", json!(changed)),
    ]
}

/// The blocks the frame was made from that have changed since.
fn stale_issues(p: &Project) -> Vec<Issue> {
    let Some(d) = &p.structure.derived_from else {
        return Vec::new();
    };
    let mut from = vec![
        ("arch", content_hash(&p.arch), &d.arch),
        ("grid", content_hash(&p.grid), &d.grid),
        ("levels", content_hash(&p.levels), &d.levels),
        ("geology", content_hash(&p.geology), &d.geology),
    ];
    if let Some(site) = &d.site {
        from.push(("site", site_loads_hash(p), site));
    }
    changed("struct", &texts().stale, from)
}

/// The blocks the loads were built from that have changed since.
fn stale_loads(ctx: &CheckCtx) -> Vec<Issue> {
    let p = ctx.model;
    let Some(d) = &p.loads.built_from else {
        return Vec::new();
    };
    let mut from = vec![
        ("struct", content_hash(&p.structure), &d.structure),
        ("arch", content_hash(&p.arch), &d.arch),
        ("lib", lib_loads_hash(p), &d.lib),
        ("site", site_loads_hash(p), &d.site),
    ];
    if let Some(n) = ctx.norms {
        from.push(("norms", Ok(n.hash().clone()), &d.norms));
    }
    changed("loads", &texts().stale_loads, from)
}

macro_rules! frame_check {
    ($name:ident, $id:expr, $codes:expr, $run:expr) => {
        frame_check!($name, $id, $codes, $run, |_| None);
    };
    ($name:ident, $id:expr, $codes:expr, $run:expr, $skip:expr) => {
        pub struct $name;

        impl Check for $name {
            fn id(&self) -> &'static str {
                $id
            }

            fn scope(&self) -> Scope {
                Scope::Struct
            }

            fn codes(&self) -> Vec<Code> {
                $codes.to_vec()
            }

            fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
                let skip: fn(&Project) -> Option<&'static str> = $skip;
                (!has_frame(ctx.model))
                    .then_some(NO_FRAME)
                    .or_else(|| skip(ctx.model))
            }

            fn run(&self, ctx: &CheckCtx) -> CheckReport {
                let run: fn(&CheckCtx) -> (Vec<Issue>, BTreeMap<String, f64>) = $run;
                let (issues, stats) = run(ctx);
                CheckReport {
                    check: $id,
                    scope: Scope::Struct,
                    model_hash: ctx.model.model_hash().ok(),
                    issues,
                    stats,
                }
            }
        }
    };
}

frame_check!(StaleStructCheck, STALE_STRUCT, [Code::StalePlan], |ctx| {
    (stale_issues(ctx.model), BTreeMap::new())
});
frame_check!(
    StaleLoadsCheck,
    STALE_LOADS,
    [Code::StalePlan],
    |ctx| (stale_loads(ctx), BTreeMap::new()),
    |p| p.loads.cases.is_empty().then_some(NO_LOADS)
);
frame_check!(
    LoadPathCheck,
    LOAD_PATH,
    [Code::LoadPathBroken, Code::LandingUnheld],
    |ctx| {
        let (mut issues, all) = load_path_issues(ctx.model);
        // What hangs in the air is told by `floating`.
        let floats = floating(ctx.model);
        issues.retain(|i| !i.ids.iter().any(|id| floats.contains(id)));
        issues.extend(landing_issues(ctx.model));
        let stats = BTreeMap::from([("load_paths".to_string(), all as f64)]);
        (issues, stats)
    }
);
frame_check!(LateralCheck, LATERAL, [Code::LateralSystemMissing], |ctx| {
    (lateral_issues(ctx.model), BTreeMap::new())
});
frame_check!(ContinuityCheck, CONTINUITY, [Code::ColumnGap], |ctx| {
    (continuity_issues(ctx.model), BTreeMap::new())
});
frame_check!(
    PilesCheck,
    PILES,
    [
        Code::GeologyMissing,
        Code::PileMissingUnderColumn,
        Code::PileSpacing,
        Code::GeologyFar
    ],
    |ctx| (pile_issues(ctx), BTreeMap::new())
);
