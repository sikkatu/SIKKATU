// SPDX-License-Identifier: AGPL-3.0-or-later
//! The terraces on the roofs of a house on paper (PR 5.7): a plan of each with its falls, its drains
//! and where they are, what lies on its slab and what is to be fitted; the joints that keep the water
//! out are in [`super::terrace_joint`]. The words are those of `data/texts_*.json`, object `terrace`,
//! the numbers those of `data/terrace.json`.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::lang::{num, object, ByLang, TextFile};
use sikkatu_model::solid::around;
use sikkatu_model::terrace::{self, buildup, terrace_rules, Buildup, Falls};
use sikkatu_model::units::poly;
use sikkatu_model::{
    Drain, DrainKind, GridDir, Level, OpenSky, Opening, OpeningKind, Project, Space, Wall, WallType,
};

use super::cuts::metres;
use super::plan::{calls, circled, Call};
use super::table::Table;
use super::Page;
use crate::paper::{lines, plus, raised, sheets, style, wide, Fill, Ink, Paper, Stand, Taken, P2};
use crate::sheet::fill;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    heads: BTreeMap<String, String>,
    columns: BTreeMap<String, String>,
    marks: BTreeMap<String, String>,
    water: BTreeMap<String, String>,
    layers: BTreeMap<String, String>,
    notes: BTreeMap<String, String>,
    /// What a thing on a joint is: over the line of its note, and under it.
    told: BTreeMap<String, [String; 2]>,
    fall: String,
}

pub fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "terrace", &W)
}

/// The numbers the words want.
pub type Vars<'a> = &'a [(&'a str, String)];

fn of(map: &BTreeMap<String, String>, k: &str, vars: Vars) -> String {
    fill(map.get(k).map_or(k, String::as_str), vars)
}

impl Words {
    pub fn head(&self, k: &str) -> String {
        of(&self.heads, k, &[])
    }

    /// What a drain is, with what belongs to it.
    pub fn drain(&self, kind: DrainKind) -> String {
        let r = terrace_rules();
        let key = match kind {
            DrainKind::Gully => "gully",
            DrainKind::Spout => "spout",
            DrainKind::Overflow => "overflow",
        };
        let vars = [
            ("bore", r.drains.bore_mm.to_string()),
            ("w", r.overflow.wide_mm.to_string()),
            ("h", r.overflow.high_mm.to_string()),
        ];
        of(&self.water, key, &vars)
    }

    pub fn told(&self, k: &str, vars: Vars) -> [String; 2] {
        let two = self.told.get(k).cloned().unwrap_or_default();
        two.map(|t| fill(&t, vars))
    }

    /// A layer by its key among those of the loads.
    pub fn layer(&self, k: &str) -> String {
        let r = terrace_rules();
        let vars = [
            ("mm", r.tile_mm.to_string()),
            ("m", num(r.joints.each_mm as f64 / 1000.0)),
            ("pct", num(r.fall_pct)),
        ];
        of(&self.layers, k, &vars)
    }
}

/// A wall beside a terrace, or its parapet: along x or not, where its axis is and from where to
/// where it goes, which way the terrace is from it, and how far from the axis its faces are, that
/// on the terrace and the other.
#[derive(Clone, Copy)]
pub struct Edge<'a> {
    pub wall: &'a Wall,
    pub made: &'a WallType,
    pub along_x: bool,
    pub at: f64,
    pub lo: f64,
    pub hi: f64,
    pub to: f64,
    pub near: f64,
    pub far: f64,
}

impl Edge<'_> {
    /// The point `along` it and `out` of its axis towards the terrace.
    pub fn on(&self, along: f64, out: f64) -> P2 {
        let across = self.at + out * self.to;
        match self.along_x {
            true => [along, across],
            false => [across, along],
        }
    }

    /// The box between two places along it and two across.
    fn boxed(&self, lo: f64, hi: f64, from: f64, to: f64) -> [f64; 4] {
        let (a, b) = (self.on(lo, from), self.on(hi, to));
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        ]
    }
}

/// A terrace on a roof with what its sheets show of it.
pub struct Deck<'a> {
    pub p: &'a Project,
    /// Its number on the sheets.
    pub n: usize,
    pub space: &'a Space,
    pub sky: &'a OpenSky,
    pub level: &'a Level,
    pub laid: Buildup,
    pub falls: Falls,
    /// The slab under it: how much lower it lies than those of the rooms, and how thick it is.
    pub drop: f64,
    pub slab: f64,
    pub parapets: Vec<Edge<'a>>,
    pub walls: Vec<Edge<'a>>,
    ring: Vec<P2>,
}

/// The terraces on the roofs of the house, those with a slab.
pub fn decks(p: &Project) -> Vec<Deck<'_>> {
    let mut all: Vec<(&Space, &OpenSky)> = terrace::terraces(p).collect();
    all.sort_by_key(|(s, _)| s.id.number());
    let mut out = Vec::new();
    for (space, sky) in all {
        if let Some(d) = Deck::of(p, space, sky, out.len() + 1) {
            out.push(d);
        }
    }
    out
}

/// Whether two stretches have more than a hair in common.
fn meet(a: [f64; 2], b: [f64; 2]) -> bool {
    a[1].min(b[1]) - a[0].max(b[0]) > 1.0
}

impl<'a> Deck<'a> {
    fn of(p: &'a Project, space: &'a Space, sky: &'a OpenSky, n: usize) -> Option<Deck<'a>> {
        let level = p.levels.iter().find(|l| l.id == space.level)?;
        let contour = poly(&space.contour).to_ccw();
        let own = p.structure.slabs.iter().filter(|s| {
            let over = || sikkatu_geom::intersection(&poly(&s.contour), &contour);
            s.level == space.level && s.drop_mm.0 > 0 && over().is_ok_and(|o| o.area() > 0)
        });
        let (drop, slab) = own
            .map(|s| (s.drop_mm.0, s.thickness_mm.0))
            .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))?;
        let ring: Vec<P2> = (contour.points().iter())
            .map(|q| [q.x as f64, q.y as f64])
            .collect();
        let mut deck = Deck {
            p,
            n,
            space,
            sky,
            level,
            laid: buildup(space, sky),
            falls: Falls::of(&contour, &sky.drains),
            drop: drop as f64,
            slab: slab as f64,
            parapets: Vec::new(),
            walls: Vec::new(),
            ring,
        };
        for w in p.arch.walls.iter().filter(|w| w.level == space.level) {
            let parapet = terrace::parapet_of(p, w).is_some_and(|s| s.id == space.id);
            if let Some(e) = deck.edge(w, parapet) {
                let all = match parapet {
                    true => &mut deck.parapets,
                    false => &mut deck.walls,
                };
                all.push(e);
            }
        }
        (!deck.parapets.is_empty()).then_some(deck)
    }

    /// The wall `w` as an edge of the terrace, where it is one.
    fn edge(&self, w: &'a Wall, parapet: bool) -> Option<Edge<'a>> {
        let made = self.p.lib.wall_types.iter().find(|t| t.id == w.wall_type)?;
        let (a, b) = (
            [w.a.0 .0 as f64, w.a.1 .0 as f64],
            [w.b.0 .0 as f64, w.b.1 .0 as f64],
        );
        let along_x = a[1] == b[1];
        let k = usize::from(!along_x);
        let (at, lo, hi) = (a[1 - k], a[k].min(b[k]), a[k].max(b[k]));
        // Which way the terrace is from it: by the side of the ring it lies on.
        let n = self.ring.len();
        let to = (0..n).find_map(|i| {
            let (c, d) = (self.ring[i], self.ring[(i + 1) % n]);
            let own = (c[1] == d[1]) == along_x && (c[1 - k] - at).abs() < 0.5;
            let there = meet([c[k].min(d[k]), c[k].max(d[k])], [lo, hi]);
            // The terrace is on the left of its ring.
            let left = if (d[k] > c[k]) == along_x { 1.0 } else { -1.0 };
            (own && there).then_some(left)
        })?;
        let [inside, outside] = made.faces();
        let out = outside + made.outside_mm() as f64;
        let (near, far) = match (parapet, w.external) {
            (true, _) => (inside, out),
            (false, true) => (out, inside),
            _ => (inside.max(outside), inside.max(outside)),
        };
        Some(Edge {
            wall: w,
            made,
            along_x,
            at,
            lo,
            hi,
            to,
            near,
            far,
        })
    }

    /// The box of its contour.
    fn box_of(&self) -> [f64; 4] {
        self.basin(&|_| true).box_of()
    }

    /// Whether a point is on its floor, between the faces of the walls and the parapets.
    fn clear(&self, q: P2) -> bool {
        let off = |e: &Edge| {
            let k = usize::from(!e.along_x);
            let beside = q[k] > e.lo && q[k] < e.hi;
            let far = (q[1 - k] - e.at) * e.to;
            !beside || far >= e.near || far < 0.0
        };
        super::plan::holds(&self.ring, q) && self.parapets.iter().chain(&self.walls).all(off)
    }

    pub fn drains(&self, kind: DrainKind) -> impl Iterator<Item = &'a Drain> {
        let sky: &'a OpenSky = self.sky;
        sky.drains.iter().filter(move |d| d.kind == kind)
    }

    /// Its falls as they go to its drains.
    fn basin<'d>(&'d self, clear: &'d dyn Fn(P2) -> bool) -> Basin<'d> {
        let low = self
            .sky
            .drains
            .iter()
            .filter(|d| d.kind != DrainKind::Overflow);
        Basin {
            ring: &self.ring,
            low: low.map(|d| [d.at.0 .0 as f64, d.at.1 .0 as f64]).collect(),
            clear,
        }
    }

    /// The drains the falls go to.
    fn low(&self) -> Vec<P2> {
        self.basin(&|_| true).low
    }

    /// How far a point is from the nearest of them, by the longer way along x or along y.
    fn far(&self, q: P2) -> f64 {
        self.basin(&|_| true).far(q)
    }

    /// The top of the waterproofing over the level of its storey at a point; round a gully it is
    /// lower.
    pub fn wet(&self, q: P2) -> f64 {
        let rise = self.falls.at((q[0].round() as i64, q[1].round() as i64));
        self.laid.wet_mm(rise) as f64 - self.drop
    }

    /// The top of the paving over the level of its storey: level, or as the falls are there.
    pub fn paved(&self, q: P2) -> f64 {
        let r = terrace_rules();
        match r.paving[&self.sky.paving].level {
            true => (r.floor_mm - r.sill_mm) as f64,
            false => {
                let last = self.laid.layers.iter().rev();
                let over = last.take_while(|l| l.key != "membrane");
                self.wet(q) + over.map(|l| l.mm[1]).sum::<i64>() as f64
            }
        }
    }

    /// The doors that lead to it with the walls they are in, the widest first.
    pub fn doors(&self) -> Vec<(&Edge<'a>, &'a Opening)> {
        let mut out = Vec::new();
        for e in &self.walls {
            for o in self.p.arch.openings.iter().filter(|o| o.host == e.wall.id) {
                let mid = (span(e, o)[0] + span(e, o)[1]) / 2.0;
                let [x, y] = e.on(mid, e.near + 50.0);
                if o.kind == OpeningKind::Door && super::plan::holds(&self.ring, [x, y]) {
                    out.push((e, o));
                }
            }
        }
        out.sort_by_key(|(_, o)| (-o.width_mm.0, o.id.number()));
        out
    }

    /// The parapet with the fewest drains in it, the longest of those.
    pub fn plain(&self) -> Option<&Edge<'a>> {
        let busy = |e: &&Edge| {
            let own = self.sky.drains.iter();
            let on = own.filter(|q| on_line(e, [q.at.0 .0 as f64, q.at.1 .0 as f64]));
            on.count()
        };
        let long = |e: &&Edge| ((e.hi - e.lo) * 10.0) as i64;
        self.parapets.iter().min_by_key(|e| (busy(e), -long(e)))
    }

    /// The axis of the house on a line along x or along y.
    pub fn axis(&self, along_x: bool, at: f64) -> Option<&'a str> {
        let dir = if along_x { GridDir::Y } else { GridDir::X };
        let own = self.p.grid.iter();
        let mut own = own.filter(|g| g.dir == dir && (g.pos_mm.0 as f64 - at).abs() < 0.5);
        own.next().map(|g| g.label.as_str())
    }

    /// The lines its falls turn at.
    fn creases(&self) -> Vec<[P2; 2]> {
        self.basin(&|q| self.clear(q)).creases()
    }

    /// The parts of its floor that fall one way.
    fn facets(&self) -> Vec<(P2, Vec<P2>)> {
        self.basin(&|q| self.clear(q)).facets()
    }
}

/// A terrace or a flat roof whose screed falls to its drains.
pub struct Basin<'a> {
    pub ring: &'a [P2],
    pub low: Vec<P2>,
    /// Whether a point is on it, off the walls.
    pub clear: &'a dyn Fn(P2) -> bool,
}

impl Basin<'_> {
    fn box_of(&self) -> [f64; 4] {
        self.ring.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[a, b, c, d], [x, y]| [a.min(*x), b.min(*y), c.max(*x), d.max(*y)],
        )
    }

    /// How far a point is from the nearest of the drains, by the longer way along x or along y.
    pub fn far(&self, q: P2) -> f64 {
        let of = |d: &P2| (q[0] - d[0]).abs().max((q[1] - d[1]).abs());
        self.low.iter().map(of).fold(f64::MAX, f64::min)
    }

    /// The lines its falls turn at: valleys from the drains at 45 degrees and the ridges between
    /// them, where the way to the nearest drain changes.
    pub fn creases(&self) -> Vec<[P2; 2]> {
        const STEP: f64 = 25.0;
        const ASIDE: f64 = 20.0;
        const LEAST: f64 = 200.0;
        let low = &self.low;
        let [x0, y0, x1, y1] = self.box_of();
        let mut through: Vec<(P2, P2)> = Vec::new();
        for (i, a) in low.iter().enumerate() {
            for b in &low[i..] {
                for (x, y) in [(a[0], b[1]), (b[0], a[1])] {
                    through.push(([x, y], [1.0, 1.0]));
                    through.push(([x, y], [1.0, -1.0]));
                }
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                if a[0] != b[0] {
                    through.push((mid, [0.0, 1.0]));
                }
                if a[1] != b[1] {
                    through.push((mid, [1.0, 0.0]));
                }
            }
        }
        let long = (x1 - x0) + (y1 - y0);
        let steps = (long / STEP).ceil() as i64;
        let mut out: Vec<[P2; 2]> = Vec::new();
        for (on, way) in through {
            let beside = [-way[1] * ASIDE, way[0] * ASIDE];
            let turns = |t: i64| -> i8 {
                let q = plus(on, way, t as f64 * STEP);
                if !(self.clear)(q) {
                    return 0;
                }
                let of = |s: f64| self.far([q[0] + s * beside[0], q[1] + s * beside[1]]);
                let bend = of(1.0) + of(-1.0) - 2.0 * self.far(q);
                match bend {
                    b if b > 1.0 => 1,
                    b if b < -1.0 => -1,
                    _ => 0,
                }
            };
            let mut run: Option<(i8, i64)> = None;
            for t in -steps..=steps + 1 {
                let now = if t > steps { 0 } else { turns(t) };
                match run {
                    Some((was, _)) if was == now => {}
                    _ => {
                        if let Some((was, from)) = run.take() {
                            let ends = [from, t - 1].map(|t| plus(on, way, t as f64 * STEP));
                            let far =
                                (ends[1][0] - ends[0][0]).abs() + (ends[1][1] - ends[0][1]).abs();
                            if was != 0 && far > LEAST {
                                out.push(ends);
                            }
                        }
                        run = Some((now, t));
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            let key = |l: &[P2; 2]| [l[0][0], l[0][1], l[1][0], l[1][1]];
            let (a, b) = (key(a), key(b));
            (0..4)
                .map(|k| a[k].total_cmp(&b[k]))
                .fold(std::cmp::Ordering::Equal, std::cmp::Ordering::then)
        });
        out.dedup_by(|a, b| (0..2).all(|i| (0..2).all(|k| (a[i][k] - b[i][k]).abs() < 1.0)));
        out
    }

    /// The parts of its floor that fall one way: which way, and the middles of their cells of 100 mm,
    /// those nearest to the middle of the part first.
    pub fn facets(&self) -> Vec<(P2, Vec<P2>)> {
        const CELL: f64 = 100.0;
        /// A part smaller than this has no arrow, m².
        const LEAST: usize = 90;
        let low = &self.low;
        let [x0, y0, x1, y1] = self.box_of();
        let (n, m) = (
            ((x1 - x0) / CELL).ceil() as usize,
            ((y1 - y0) / CELL).ceil() as usize,
        );
        let at = |i: usize, j: usize| [x0 + (i as f64 + 0.5) * CELL, y0 + (j as f64 + 0.5) * CELL];
        // The drain a cell falls to and which way: 1 and 2 along x, 3 and 4 along y.
        let falls = |q: P2| -> Option<(usize, usize)> {
            if !(self.clear)(q) {
                return None;
            }
            let way = |d: &P2| [d[0] - q[0], d[1] - q[1]];
            let long = |d: &P2| way(d)[0].abs().max(way(d)[1].abs());
            let k = (0..low.len()).min_by(|a, b| long(&low[*a]).total_cmp(&long(&low[*b])))?;
            let [u, v] = way(&low[k]);
            let side = match u.abs() >= v.abs() {
                true => 1 + usize::from(u < 0.0),
                false => 3 + usize::from(v < 0.0),
            };
            Some((k, side))
        };
        let of: Vec<Vec<Option<(usize, usize)>>> = (0..n)
            .map(|i| (0..m).map(|j| falls(at(i, j))).collect())
            .collect();
        let mut seen = vec![vec![false; m]; n];
        let mut out = Vec::new();
        for i in 0..n {
            for j in 0..m {
                let Some(kind) = of[i][j].filter(|_| !seen[i][j]) else {
                    continue;
                };
                let (mut left, mut own) = (vec![(i, j)], Vec::new());
                seen[i][j] = true;
                while let Some((a, b)) = left.pop() {
                    own.push(at(a, b));
                    let next = [
                        (a + 1, b),
                        (a.wrapping_sub(1), b),
                        (a, b + 1),
                        (a, b.wrapping_sub(1)),
                    ];
                    for (c, d) in next {
                        if c < n && d < m && !seen[c][d] && of[c][d] == Some(kind) {
                            seen[c][d] = true;
                            left.push((c, d));
                        }
                    }
                }
                if own.len() < LEAST {
                    continue;
                }
                let count = own.len() as f64;
                let mid = own
                    .iter()
                    .fold([0.0; 2], |s, q| [s[0] + q[0] / count, s[1] + q[1] / count]);
                let off = |q: &P2| (q[0] - mid[0]).hypot2(q[1] - mid[1]);
                own.sort_by(|a, b| {
                    off(a)
                        .total_cmp(&off(b))
                        .then(a[0].total_cmp(&b[0]))
                        .then(a[1].total_cmp(&b[1]))
                });
                let way = match kind.1 {
                    1 => [1.0, 0.0],
                    2 => [-1.0, 0.0],
                    3 => [0.0, 1.0],
                    _ => [0.0, -1.0],
                };
                out.push((way, own));
            }
        }
        out
    }
}

/// The square of the length of a way.
trait Squared {
    fn hypot2(self, other: f64) -> f64;
}

impl Squared for f64 {
    fn hypot2(self, other: f64) -> f64 {
        self * self + other * other
    }
}

/// From where to where an opening is along its wall.
pub fn span(e: &Edge, o: &Opening) -> [f64; 2] {
    let k = usize::from(!e.along_x);
    let [a, b] = [e.wall.a, e.wall.b].map(|q| [q.0 .0 as f64, q.1 .0 as f64][k]);
    let sign = if b > a { 1.0 } else { -1.0 };
    let from = a + sign * o.offset_mm.0 as f64;
    let to = from + sign * o.width_mm.0 as f64;
    [from.min(to), from.max(to)]
}

/// How a layer is told: its name and how thick it is, from and to where that changes.
pub fn layer_rows(d: &Deck) -> Vec<[String; 2]> {
    let w = words();
    let mut rows: Vec<[String; 2]> = (d.laid.layers.iter().rev())
        .map(|l| {
            let (a, b) = (l.mm[0].min(l.mm[1]), l.mm[0].max(l.mm[1]));
            let thick = match a == b {
                true => a.to_string(),
                false => format!("{a}\u{2026}{b}"),
            };
            [w.layer(l.key), thick]
        })
        .collect();
    rows.push([w.layer("slab"), format!("{}", d.slab as i64)]);
    rows
}

/// The mark of a drain of its kind on the sheets.
fn mark(kind: DrainKind) -> String {
    let key = match kind {
        DrainKind::Gully => "gully",
        DrainKind::Spout => "spout",
        DrainKind::Overflow => "overflow",
    };
    of(&words().marks, key, &[])
}

/// The marks of the drains of all terraces: those of a kind have numbers one after another.
fn marked(all: &[Deck]) -> Vec<Vec<String>> {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let mut of = |d: &Drain| {
        let m = mark(d.kind);
        let n = count.entry(m.clone()).or_default();
        *n += 1;
        format!("{m}{n}")
    };
    let mut out = Vec::new();
    for d in all {
        out.push(d.sky.drains.iter().map(&mut of).collect());
    }
    out
}

/// Where the joints of the terraces are drawn: the number of each of them and its sheet, by the
/// name of the joint.
pub type Joints = BTreeMap<&'static str, (String, String)>;

/// Beside the floor on the paper: the rows of sizes with the marks of the axes on the left and
/// below, the room on the right and the head with what is over it.
const SIZES: f64 = 27.0;
const RIGHT: f64 = 12.0;
const HEAD: f64 = 12.0;
/// How far beyond a wall of the house its room is shown.
const ROOM: f64 = 9.0;
/// The strip under the plans, for the tables: no lower than that, and higher where the notes need it.
const STRIP: f64 = 84.0;
/// The first row of a note under the one before it, and each other row, millimetres of paper.
const NOTE: P2 = [4.4, 3.6];

/// The box a terrace is drawn in, all its walls with their caps.
fn body(d: &Deck) -> [f64; 4] {
    let over = terrace_rules().cap.over_mm as f64;
    let mut all: Vec<[f64; 4]> = vec![d.box_of()];
    for e in &d.parapets {
        all.push(e.boxed(e.lo, e.hi, -e.far - over, e.near));
    }
    for e in &d.walls {
        all.push(e.boxed(
            e.lo.max(d.box_of()[usize::from(!e.along_x)]),
            e.hi.min(d.box_of()[2 + usize::from(!e.along_x)]),
            -e.far,
            e.near,
        ));
    }
    all.into_iter()
        .reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .unwrap_or([0.0; 4])
}

/// How wide and high a terrace is on the paper with its sizes at a scale.
fn size(d: &Deck, k: f64) -> P2 {
    let [x0, y0, x1, y1] = body(d);
    [
        (x1 - x0) / k + SIZES + lower(d, false, k) + RIGHT + ROOM,
        (y1 - y0) / k + SIZES + lower(d, true, k) + HEAD + 2.0 * ROOM,
    ]
}

/// The sheet with the plans of the terraces, as large as they have room for beside each other.
pub fn plan(all: &[Deck], joints: &Joints) -> Result<Page, String> {
    let w = words();
    // The notes stand over the title block.
    let notes = notes(all);
    let rows: f64 = notes
        .iter()
        .map(|n| NOTE[0] + NOTE[1] * (n.len() as f64 - 1.0))
        .sum();
    let under = STRIP.max(sheets().title_mm[1] + rows + 7.0);
    let fits = |format: &str, k: f64| -> bool {
        let [wide, high] = inner(format);
        let sizes: Vec<P2> = all.iter().map(|d| size(d, k)).collect();
        let long: f64 = sizes.iter().map(|s| s[0]).sum();
        let tall = sizes.iter().map(|s| s[1]).fold(0.0, f64::max);
        long <= wide && tall + under <= high
    };
    let mut found = ("A2", 100.0);
    'all: for format in ["A3", "A2"] {
        for k in [50.0, 75.0, 100.0] {
            if fits(format, k) {
                found = (format, k);
                break 'all;
            }
        }
    }
    let (format, k) = found;
    let mut p = Paper::new(k)?;
    let [l, b, _, _] = sheets().margins_mm;
    let [wide_mm, high_mm] = inner(format);
    let marks = marked(all);
    // The plans side by side at the top, the room that is left between them.
    let sizes: Vec<P2> = all.iter().map(|d| size(d, k)).collect();
    let left = wide_mm - sizes.iter().map(|s| s[0]).sum::<f64>();
    let gap = left / all.len().max(1) as f64;
    let mut x = l + 2.0 + gap / 2.0;
    let mut told: Vec<&'static str> = Vec::new();
    for ((d, s), marks) in all.iter().zip(&sizes).zip(&marks) {
        let [x0, y0, ..] = body(d);
        let top = b + high_mm;
        let low = [false, true].map(|along_x| SIZES + lower(d, along_x, k));
        let at = [(x + low[0]) * k - x0, (top - s[1] + low[1] + ROOM) * k - y0];
        draw(d, &mut p, at, marks, joints, &mut told);
        x += s[0] + gap;
    }
    strip(all, &notes, &mut p, [wide_mm, under]);
    Ok(Page {
        name: "terraces".into(),
        title: w.head("plan"),
        paper: p,
        format,
        corner: [0.0; 2],
        aslant: false,
    })
}

/// The room inside the frame of a sheet, millimetres of paper.
pub fn inner(format: &str) -> P2 {
    let [w, h] = sheets().formats_mm[format];
    let [l, b, r, u] = sheets().margins_mm;
    [w - l - r - 4.0, h - b - u - 3.0]
}

/// The notes to the plans, each in its rows as wide as the title block.
fn notes(all: &[Deck]) -> Vec<Vec<String>> {
    let (w, r) = (words(), terrace_rules());
    let winter = all.iter().any(|d| d.drains(DrainKind::Gully).count() > 0);
    let vars = [
        ("pct", num(r.fall_pct)),
        ("r", r.gully.within_mm.to_string()),
        ("low", r.gully.lower_mm.to_string()),
        ("mm", r.upstand.mm.to_string()),
        ("grate", r.door.grate_mm.to_string()),
        ("m", num(r.joints.each_mm as f64 / 1000.0)),
        ("gap", r.joints.wide_mm.to_string()),
    ];
    let sill = [
        ("mm", r.sill_mm.to_string()),
        ("grate", r.door.grate_mm.to_string()),
    ];
    let drains = if winter { "gully" } else { "spout" };
    let long = sheets().title_mm[0] - 6.0;
    let keys = ["levels", drains, "upstand", "sill", "joints", "test"];
    let one = |key: &str| {
        let vars: Vars = if key == "sill" { &sill } else { &vars };
        lines(&of(&w.notes, key, vars), long / style().letters_mm.usual)
    };
    keys.into_iter().map(one).collect()
}

/// The tables on the left under the plans, the notes over the title block; the sheet is so wide
/// inside its frame, and the strip so high.
fn strip(all: &[Deck], notes: &[Vec<String>], p: &mut Paper, [wide_mm, under]: P2) {
    let w = words();
    let [l, b, _, _] = sheets().margins_mm;
    let title = sheets().title_mm;
    let k = p.scale;
    let room = wide_mm - title[0] - 4.0;
    let top = b + under - 4.0;
    // What lies on the slab; one table where it is the same on all of them.
    let rows: Vec<Vec<[String; 2]>> = all.iter().map(layer_rows).collect();
    let mut layers = Table::new(
        w.head("layers"),
        &[
            (of(&w.columns, "layer", &[]), 56.0, false),
            (of(&w.columns, "mm", &[]), 20.0, true),
        ],
    );
    let same = rows.windows(2).all(|r| r[0] == r[1]);
    let first = rows.first().cloned().unwrap_or_default();
    for (i, row) in first.iter().enumerate() {
        let thick = match same {
            true => row[1].clone(),
            false => {
                let mut own: Vec<&str> = rows
                    .iter()
                    .filter_map(|r| Some(r.get(i)?[1].as_str()))
                    .collect();
                own.dedup();
                own.join("; ")
            }
        };
        layers.rows.push(vec![row[0].clone(), thick]);
    }
    let layers = layers.fitted();
    let mut water = Table::new(
        w.head("water"),
        &[
            (of(&w.columns, "mark", &[]), 14.0, false),
            (
                of(&w.columns, "what", &[]),
                (room - layers.wide() - 6.0 - 28.0).max(48.0),
                false,
            ),
            (of(&w.columns, "count", &[]), 14.0, true),
        ],
    );
    for kind in [DrainKind::Gully, DrainKind::Spout, DrainKind::Overflow] {
        let n: usize = all.iter().map(|d| d.drains(kind).count()).sum();
        if n > 0 {
            water
                .rows
                .push(vec![mark(kind), w.drain(kind), n.to_string()]);
        }
    }
    let water = water.fitted();
    let at = |x: f64, y: f64| [(l + 3.0 + x) * k, y * k];
    layers.draw(p, at(0.0, top));
    water.draw(p, at(layers.wide() + 6.0, top));
    let high = style().letters_mm.usual;
    let mut y = top - 1.0;
    let x = wide_mm - title[0] + 2.0;
    for (i, rows) in notes.iter().enumerate() {
        for (j, row) in rows.iter().enumerate() {
            y -= NOTE[usize::from(j > 0)];
            if j == 0 {
                p.text(&format!("{}.", i + 1), at(x, y), high, Stand::Left, "TEXT");
            }
            p.text(row, at(x + 5.0, y), high, Stand::Left, "TEXT");
        }
    }
}

/// One terrace: its walls and parapets, the falls and the drains, the sizes.
fn draw(
    d: &Deck,
    p: &mut Paper,
    o: P2,
    marks: &[String],
    joints: &Joints,
    told: &mut Vec<&'static str>,
) {
    let w = words();
    let r = terrace_rules();
    let on = |q: P2| [q[0] + o[0], q[1] + o[1]];
    let moved = |b: [f64; 4]| [b[0] + o[0], b[1] + o[1], b[2] + o[0], b[3] + o[1]];
    let [x0, y0, x1, y1] = moved(body(d));
    let mut taken = Taken::default();
    let k = p.scale;
    // The parapets, each to the outer side of the next one, or to the wall of the house.
    let over = r.cap.over_mm as f64;
    let end = |e: &Edge, high: bool, over: f64| -> f64 {
        let own = if high { e.hi } else { e.lo };
        let sign = if high { 1.0 } else { -1.0 };
        let at = e.on(own, 0.0);
        let ends = |x: &&Edge| {
            let k = usize::from(!x.along_x);
            x.along_x != e.along_x
                && (at[1 - k] - x.at).abs() < 1.0
                && at[k] >= x.lo - 1.0
                && at[k] <= x.hi + 1.0
        };
        if let Some(x) = d.parapets.iter().find(ends) {
            return own + sign * (x.far + over);
        }
        match d.walls.iter().find(ends) {
            Some(x) => own - sign * x.near,
            None => own,
        }
    };
    let of_parapets = |over: f64| -> Vec<[f64; 4]> {
        let one = |e: &Edge| {
            let (lo, hi) = (end(e, false, over), end(e, true, over));
            moved(e.boxed(lo, hi, -e.far - over, e.near + over))
        };
        d.parapets.iter().map(one).collect()
    };
    for ring in around(&of_parapets(over)) {
        p.path(&ring, true, "CONC", Ink::Seen);
    }
    for ring in around(&of_parapets(0.0)) {
        p.path(&ring, true, "HIDDEN", Ink::Thin);
    }
    for b in of_parapets(over) {
        taken.take([b[0], b[1]], [b[2], b[3]]);
    }
    // The walls of the house beside it, cut over the doors and the windows.
    let floor = d.box_of();
    for e in &d.walls {
        let k2 = usize::from(!e.along_x);
        // A little beyond the terrace, where the wall goes on.
        const MORE: f64 = 250.0;
        let (lo, hi) = (e.lo.max(floor[k2] - MORE), e.hi.min(floor[k2 + 2] + MORE));
        let mut holes: Vec<([f64; 2], &Opening)> = (d.p.arch.openings.iter())
            .filter(|q| q.host == e.wall.id)
            .map(|q| (span(e, q), q))
            .filter(|(s, _)| s[1] > lo && s[0] < hi)
            .collect();
        holes.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        let mut from = lo;
        for to in holes.iter().map(|h| h.0).chain([[hi, hi]]) {
            if to[0] > from + 1.0 {
                let b = moved(e.boxed(from, to[0], -e.far, e.near));
                let ring = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
                p.fill(&ring, Fill::Brick);
                p.path(&ring, true, "CONC", Ink::Cut);
                taken.take([b[0], b[1]], [b[2], b[3]]);
            }
            from = from.max(to[1]);
        }
        for (s, q) in &holes {
            opening(d, p, e, *s, q, o, &mut taken);
        }
    }
    // The falls.
    for [a, b] in d.creases() {
        let (a, b) = (on(a), on(b));
        p.line(a, b, "ROOF", Ink::Thin);
        taken.line(a, b);
    }
    // The drains with their marks and the heights.
    let high = style().letters_mm.usual;
    let height = |v: f64| metres(d.level.elevation_mm.0 as f64 + v);
    for (q, name) in d.sky.drains.iter().zip(marks) {
        let c = [q.at.0 .0 as f64, q.at.1 .0 as f64];
        let at = on(c);
        match q.kind {
            DrainKind::Gully => gully(p, at, &mut taken),
            DrainKind::Spout | DrainKind::Overflow => {
                let Some(e) = d.parapets.iter().find(|e| on_line(e, c)) else {
                    continue;
                };
                let wide = match q.kind {
                    DrainKind::Spout => r.drains.bore_mm,
                    _ => r.overflow.wide_mm,
                } as f64;
                let along = c[usize::from(!e.along_x)];
                let b = moved(e.boxed(
                    along - wide / 2.0,
                    along + wide / 2.0,
                    -e.far - over,
                    e.near + over,
                ));
                let ring = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
                p.path(&ring, true, "STEEL", Ink::Cut);
                let (tail, head) = (
                    on(e.on(along, e.near + over)),
                    on(e.on(along, -e.far - over - p.mm(4.0))),
                );
                p.arrow(tail, head);
                taken.take(
                    [
                        tail[0].min(head[0]) - p.mm(0.8),
                        tail[1].min(head[1]) - p.mm(0.8),
                    ],
                    [
                        tail[0].max(head[0]) + p.mm(0.8),
                        tail[1].max(head[1]) + p.mm(0.8),
                    ],
                );
            }
        }
        // Its mark, and under that the height of the waterproofing there.
        let there = match q.kind {
            DrainKind::Overflow => d.wet(lowest(d)) + terrace::overflow_mm(d.space, d.sky) as f64,
            _ => d.wet(c),
        };
        let rows = [name.clone(), height(there)];
        beside(p, &mut taken, on(c), &rows, high, &|q| {
            d.clear([q[0] - o[0], q[1] - o[1]])
        });
    }
    // Where the falls end: the highest place, with the top of the paving.
    let top = d.ring.iter().map(|c| {
        let towards = |v: f64, lo: f64, hi: f64| if v - lo < hi - v { 1.0 } else { -1.0 };
        let [a, b, c2, d2] = floor;
        let (sx, sy) = (towards(c[0], a, c2), towards(c[1], b, d2));
        [c[0] + sx * 400.0, c[1] + sy * 400.0]
    });
    let top = top.max_by(|a, b| d.far(*a).total_cmp(&d.far(*b)));
    if let Some(q) = top {
        let rows = [height(d.wet(q)), format!("({})", height(d.paved(q)))];
        p.dot(on(q));
        beside(p, &mut taken, on(q), &rows, high, &|q| {
            d.clear([q[0] - o[0], q[1] - o[1]])
        });
    }
    // The arrows down the falls.
    let fall = fill(&w.fall, &[("pct", num(r.fall_pct))]);
    for (way, cells) in d.facets() {
        let long = p.mm(wide(&fall) * high + 3.0);
        let read = [way[0].abs(), way[1].abs()];
        let up = [-read[1], read[0]];
        let places: Vec<(P2, P2)> = (cells.iter())
            .filter_map(|c| {
                let low = plus(plus(on(*c), read, -long / 2.0), up, -p.mm(1.0));
                let all = [low, plus(low, read, long)];
                let far = all.map(|q| plus(q, up, p.mm(4.6)));
                let ok = all.iter().chain(&far).all(|q| {
                    let own = [q[0] - o[0], q[1] - o[1]];
                    cells
                        .iter()
                        .any(|c| (c[0] - own[0]).abs() <= 51.0 && (c[1] - own[1]).abs() <= 51.0)
                });
                ok.then_some((low, read))
            })
            .collect();
        let Some((low, _)) = taken.clear(&places, long, p.mm(4.6)) else {
            continue;
        };
        for b in Taken::along(low, read, long, p.mm(4.6)) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        let a = plus(low, up, p.mm(1.0));
        let b = plus(a, read, long);
        let forth = way[0] + way[1] > 0.0;
        p.arrow(if forth { a } else { b }, if forth { b } else { a });
        let text = plus(plus(a, read, long / 2.0), up, p.mm(1.0));
        p.text_along(&fall, text, high, read, Stand::Middle);
    }
    sizes(d, p, o, [x0, y0, x1, y1], &mut taken);
    // The head, the floor of it and its scale.
    let r2 = |v: f64| num((v * 10.0).round() / 10.0);
    let head = of(
        &w.heads,
        "one",
        &[("n", d.n.to_string()), ("area", r2(d.space.net_area_m2.0))],
    );
    let at = [x0, y1 + (ROOM + 5.0) * k];
    p.head(at, "", &[head], &format!("1:{}", k as i64));
    // What of it is drawn in a joint, each told once.
    let mut all: Vec<(P2, &'static str)> = Vec::new();
    if let Some((e, q)) = d.doors().first() {
        let s = span(e, q);
        all.push((e.on((s[0] + s[1]) / 2.0, e.near), "sill"));
    }
    if let Some(e) = d.plain() {
        all.push((e.on((e.lo + e.hi) / 2.0, 0.0), "parapet"));
    }
    for (kind, key) in [
        (DrainKind::Gully, "gully"),
        (DrainKind::Spout, "spout"),
        (DrainKind::Overflow, "overflow"),
    ] {
        let first = d.drains(kind).next();
        all.extend(first.map(|q| ([q.at.0 .0 as f64, q.at.1 .0 as f64], key)));
    }
    all.retain(|(_, key)| joints.contains_key(key) && !told.contains(key));
    told.extend(all.iter().map(|a| a.1));
    for (q, _) in &all {
        circled(p, &mut taken, on(*q));
    }
    let mid = [(floor[0] + floor[2]) / 2.0, (floor[1] + floor[3]) / 2.0];
    let calls_of: Vec<Call> = (all.iter())
        .map(|(q, key)| {
            let sign = |v: f64| if v < 0.0 { -1.0 } else { 1.0 };
            let (number, sheet) = &joints[key];
            // Not along the valleys, that leave a drain at 45 degrees.
            Call {
                at: on(*q),
                out: [sign(mid[0] - q[0]), 0.6 * sign(mid[1] - q[1])],
                number,
                sheet,
            }
        })
        .collect();
    calls(p, &mut taken, &calls_of);
}

/// A gully from above.
pub fn gully(p: &mut Paper, at: P2, taken: &mut Taken) {
    let half = p.mm(1.8);
    p.circle(at, half, "STEEL", Ink::Cut);
    for way in [[1.0, 0.0], [0.0, 1.0]] {
        p.line(
            plus(at, way, -half),
            plus(at, way, half),
            "STEEL",
            Ink::Thin,
        );
    }
    taken.take(plus(at, [-1.0, -1.0], half), plus(at, [1.0, 1.0], half));
}

/// The beginning of the marks of the gullies.
pub fn gully_mark() -> String {
    mark(DrainKind::Gully)
}

/// The drain that lies the lowest.
pub fn lowest(d: &Deck) -> P2 {
    d.low().first().copied().unwrap_or([0.0; 2])
}

/// Whether a drain is in a parapet.
pub fn on_line(e: &Edge, q: P2) -> bool {
    let k = usize::from(!e.along_x);
    (q[1 - k] - e.at).abs() < 1.0 && q[k] >= e.lo - 1.0 && q[k] <= e.hi + 1.0
}

/// A door or a window seen from above, with the name of the room behind it; before a door the
/// channel with its grating.
fn opening(d: &Deck, p: &mut Paper, e: &Edge, s: [f64; 2], q: &Opening, o: P2, taken: &mut Taken) {
    let moved = |b: [f64; 4]| [b[0] + o[0], b[1] + o[1], b[2] + o[0], b[3] + o[1]];
    let on = |a: P2| [a[0] + o[0], a[1] + o[1]];
    for v in [-e.far, e.near] {
        p.line(on(e.on(s[0], v)), on(e.on(s[1], v)), "CONC", Ink::Thin);
    }
    // The frame with its glass a third of the wall from outside.
    let third = e.near - (e.near + e.far) / 3.0;
    let glass = moved(e.boxed(s[0], s[1], third - 35.0, third + 35.0));
    let ring = |b: [f64; 4]| [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    p.path(&ring(glass), true, "CONC", Ink::Seen);
    p.line(
        on(e.on(s[0], third)),
        on(e.on(s[1], third)),
        "CONC",
        Ink::Thin,
    );
    let b = moved(e.boxed(s[0], s[1], -e.far, e.near));
    taken.take([b[0], b[1]], [b[2], b[3]]);
    if q.kind != OpeningKind::Door || !d.doors().iter().any(|(_, x)| x.id == q.id) {
        return;
    }
    let grate = terrace_rules().door.grate_mm as f64;
    let b = moved(e.boxed(s[0], s[1], e.near + 20.0, e.near + 20.0 + grate));
    p.path(&ring(b), true, "STEEL", Ink::Seen);
    let n = ((s[1] - s[0]) / 100.0).round().max(1.0);
    for i in 1..n as usize {
        let v = s[0] + (s[1] - s[0]) * i as f64 / n;
        let (a, c) = (e.on(v, e.near + 20.0), e.on(v, e.near + 20.0 + grate));
        p.line(on(a), on(c), "STEEL", Ink::Thin);
    }
    taken.take([b[0], b[1]], [b[2], b[3]]);
    // The room one comes from.
    let mid = (s[0] + s[1]) / 2.0;
    let inside = e.on(mid, -e.far - 50.0);
    let rooms = d.p.arch.spaces.iter().filter(|r| r.level == d.space.level);
    let mut rooms = rooms.filter(|r| r.id != d.space.id && r.open_sky.is_none());
    let room = rooms.find(|r| {
        let ring: Vec<P2> = (r.contour.iter())
            .map(|c| [c.0 .0 as f64, c.1 .0 as f64])
            .collect();
        super::plan::holds(&ring, inside)
    });
    let Some(room) = room else { return };
    let high = style().letters_mm.usual;
    let way = if e.along_x { [1.0, 0.0] } else { [0.0, 1.0] };
    let long = p.mm(wide(&room.name) * high);
    // Its foot on the wall's side where the room is over it or on its left.
    let over = match e.along_x {
        true => e.to < 0.0,
        false => e.to > 0.0,
    };
    let off = if over { 1.4 } else { 1.4 + high };
    let at = on(e.on(mid, -e.far - p.mm(off)));
    p.text_along(&room.name, at, high, way, Stand::Middle);
    for b in Taken::along(plus(at, way, -long / 2.0), way, long, p.mm(high)) {
        taken.take([b[0], b[1]], [b[2], b[3]]);
    }
}

/// A few short rows beside a point, where there is room for them on the floor.
fn beside(
    p: &mut Paper,
    taken: &mut Taken,
    at: P2,
    rows: &[String],
    high: f64,
    on: &dyn Fn(P2) -> bool,
) {
    let step = high * 1.45;
    let long = p.mm(rows.iter().map(|t| wide(t)).fold(0.0, f64::max) * high + 0.6);
    let tall = p.mm(step * rows.len() as f64);
    let mut places: Vec<(P2, P2)> = Vec::new();
    for far in [2.8, 4.5, 7.0, 10.0, 14.0, 19.0] {
        let f = p.mm(far);
        for (x, y) in [
            (f, -tall / 2.0),
            (-f - long, -tall / 2.0),
            (-long / 2.0, f),
            (-long / 2.0, -f - tall),
            (f, f * 0.6),
            (f, -f * 0.6 - tall),
            (-f - long, f * 0.6),
            (-f - long, -f * 0.6 - tall),
        ] {
            let low = [at[0] + x, at[1] + y];
            let far = [low[0] + long, low[1] + tall];
            if on(low) && on(far) && on([low[0], far[1]]) && on([far[0], low[1]]) {
                places.push((low, [1.0, 0.0]));
            }
        }
    }
    let Some((low, _)) = taken.first(&places, long, tall) else {
        return;
    };
    for (i, t) in rows.iter().enumerate() {
        let y = low[1] + tall - p.mm(step * (i + 1) as f64 - 0.7);
        p.text(t, [low[0] + p.mm(0.3), y], high, Stand::Left, "TEXT");
    }
}

/// Where the first row of sizes along X or along Y is parted: at the faces of what is across it and
/// at the drains.
fn parted(d: &Deck, along_x: bool) -> Vec<f64> {
    let floor = d.box_of();
    let c = usize::from(!along_x);
    let mut points: Vec<f64> = Vec::new();
    for e in d.parapets.iter().filter(|e| e.along_x != along_x) {
        points.extend([e.at - e.to * e.far, e.at + e.to * e.near]);
    }
    for e in d.walls.iter().filter(|e| e.along_x != along_x) {
        points.push(e.at + e.to * e.near);
    }
    for q in &d.sky.drains {
        let at = [q.at.0 .0 as f64, q.at.1 .0 as f64];
        // One in a parapet across this row is on the line of that.
        let mut across = d.parapets.iter().filter(|e| e.along_x != along_x);
        if !across.any(|e| on_line(e, at)) {
            points.push(at[c]);
        }
    }
    points.retain(|v| *v > floor[c] - 900.0 && *v < floor[c + 2] + 900.0);
    points.sort_by(f64::total_cmp);
    points.dedup_by(|a, b| (*a - *b).abs() < 5.0);
    points
}

/// How much farther from the terrace its rows of sizes stand, millimetres of paper: numbers too
/// long for their places go over the first of them.
fn lower(d: &Deck, along_x: bool, k: f64) -> f64 {
    let at = parted(d, along_x);
    let long: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    raised(&long, k)
}

/// The sizes on the left and below: the faces and the drains, then the axes with their marks.
fn sizes(d: &Deck, p: &mut Paper, o: P2, [x0, y0, x1, y1]: [f64; 4], taken: &mut Taken) {
    let floor = d.box_of();
    let k = p.scale;
    for along_x in [true, false] {
        let c = usize::from(!along_x);
        let points = parted(d, along_x);
        let low = lower(d, along_x, k);
        let way = if along_x { [1.0, 0.0] } else { [0.0, 1.0] };
        let edge = if along_x { y0 } else { x0 };
        let place = |v: f64, out: f64| -> P2 {
            let off = edge - out * k;
            match along_x {
                true => [v + o[0], off],
                false => [off, v + o[1]],
            }
        };
        let row: Vec<P2> = points.iter().map(|v| place(*v, 0.0)).collect();
        p.chain(&row, way, place(0.0, 7.0 + low));
        for b in p.numbers(&row, way, place(0.0, 7.0 + low), false) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        let dir = if along_x { GridDir::X } else { GridDir::Y };
        let own = d.p.grid.iter().filter(|g| g.dir == dir);
        let mut axes: Vec<(f64, &str)> = own
            .map(|g| (g.pos_mm.0 as f64, g.label.as_str()))
            .filter(|(v, _)| *v > floor[c] - 1.0 && *v < floor[c + 2] + 1.0)
            .collect();
        axes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let row: Vec<P2> = axes.iter().map(|a| place(a.0, 0.0)).collect();
        p.chain(&row, way, place(0.0, 14.0 + low));
        for b in p.numbers(&row, way, place(0.0, 14.0 + low), false) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
        let far = if along_x { y1 } else { x1 };
        for (v, _) in &axes {
            let to = match along_x {
                true => [*v + o[0], far + p.mm(2.0)],
                false => [far + p.mm(2.0), *v + o[1]],
            };
            p.axis(place(*v, 22.5 + low - crate::paper::BUBBLE_END), to);
        }
        let bubbles = axes.iter().map(|a| (place(a.0, 22.5 + low), a.1));
        let bubbles: Vec<(P2, &str)> = bubbles.collect();
        for b in p.bubbles(&bubbles, if along_x { [0.0, -1.0] } else { [-1.0, 0.0] }) {
            taken.take([b[0], b[1]], [b[2], b[3]]);
        }
    }
}
