// SPDX-License-Identifier: AGPL-3.0-or-later
//! The scheme of a house: its frame, foundation and piles as joints, bars, plates and
//! springs, and its load cases as loads on them.
//!
//! * A slab and the beams under it share joints at the level of their tops, a raft lies at its
//!   top, grade beams at the axis of the deepest of them. Slabs and rafts are cut into
//!   rectangles of up to [`STEP_MM`] by lines through every beam, column, pile and edge; a
//!   beam has a joint at each line.
//! * The slab of a terrace on a roof lies some 0.3 m lower than the floor beside it (PR 5.7), and
//!   the beam between the two holds both. Here they lie on one level and share the joints of that
//!   beam, as everything of a deck does whatever its depth, and the columns under such a slab are
//!   as much longer.
//! * A column goes from its foot to its top with a joint at each deck it meets.
//! * A pile is a spring under its head, tied rigidly to the foot of the column of its cap, or
//!   to the raft over it. The ground under a raft carries nothing.
//! * Concrete is as soft as the norm package says before its reinforcement is known
//!   ([`Stiffness`]).
//!
//! The loads of people and of those who mend the roof are split by the slab they lie on, so
//! that [`crate::analysis`] can leave out those that would help.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use sikkatu_model::{
    BeamKind, FootingKind, Load, LoadCase, LoadNature, LoadWhat, MatId, Node, PilId, Project,
    SecId, Xy,
};
use sikkatu_norms::{NormPackage, Stiffness};

use crate::scheme::{Bar, Plate, Put, Scheme, Spring, V3};

/// The largest side of a rectangle of a slab, mm.
pub const STEP_MM: f64 = 300.0;
/// How far a load may lie beyond the edge of a slab and still be on it, mm.
const BEYOND_MM: f64 = 300.0;
/// How far the end of a column and what it meets may differ in height, mm.
const FOOT_MM: i64 = 60;

/// Why a house has no scheme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfit {
    NoFrame,
    NoLoads,
    /// The frame stands on nothing: no piles.
    NoPiles,
    /// The package does not know the concrete of this material.
    NoConcrete(String),
    /// Loads that find nothing under them, by the elements they are on.
    Lost(Vec<String>),
    /// The part of the frame nothing holds.
    Loose(String),
    /// What should not happen, in the words of the library that failed.
    Broken(String),
}

/// A beam, a grade beam or a column as a chain of bars.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: String,
    pub kind: RunKind,
    pub joints: Vec<usize>,
    /// Where the joints stand along it, mm from its start.
    pub at: Vec<f64>,
    /// The first of its bars in the scheme.
    pub first: usize,
    /// Where it starts along its line, mm of the plan or of height.
    pub start: f64,
    /// The sides of its section, mm: of a beam its width and its depth, of a column along X and
    /// along Y.
    pub size: [f64; 2],
    /// How much longer it is here than in the house: a column under the slab of a terrace on a
    /// roof goes up to the level of the storey here (PR 5.7), mm.
    pub over: f64,
    /// How much lower than here it lies in the house: a beam under such a slab, mm.
    pub low: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    /// Along X or along Y.
    Beam {
        along_x: bool,
        grade: bool,
    },
    Column,
}

impl Run {
    pub fn length(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }
}

/// A slab or a raft cut into plates.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub id: String,
    pub raft: bool,
    /// The lines of its deck, mm.
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    /// Its plates in the scheme by the lines at their lower sides.
    pub plates: BTreeMap<(usize, usize), usize>,
}

/// A case of the scheme: a load case of the project, or the part of it on one slab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The number of the case in the project.
    pub case: usize,
    /// Whether the case is split, and may be there in part.
    pub split: bool,
}

/// A house as a scheme.
pub struct House {
    pub scheme: Scheme,
    pub parts: Vec<Part>,
    pub runs: Vec<Run>,
    pub fields: Vec<Field>,
    /// The pile of each spring, and its sides along X and along Y, mm.
    pub piles: Vec<PilId>,
    pub pile_sizes: Vec<[f64; 2]>,
    /// What the elements of the model that carry loads have become.
    under: BTreeMap<String, Under>,
}

/// Along x or along y between two places.
#[derive(Clone, Copy)]
struct Line {
    along_x: bool,
    pos: i64,
    lo: i64,
    hi: i64,
}

impl Line {
    fn at(&self, t: f64) -> (f64, f64) {
        if self.along_x {
            (t, self.pos as f64)
        } else {
            (self.pos as f64, t)
        }
    }

    fn holds(&self, (x, y): (i64, i64)) -> bool {
        let (t, pos) = if self.along_x { (x, y) } else { (y, x) };
        pos == self.pos && self.lo <= t && t <= self.hi
    }
}

struct Beam {
    id: String,
    line: Line,
    size: (f64, f64),
    e: f64,
    grade: bool,
    /// How much lower it lies in the house.
    low: i64,
}

struct Slab {
    id: String,
    contour: Vec<(i64, i64)>,
    holes: Vec<Vec<(i64, i64)>>,
    t: f64,
    e: f64,
    raft: bool,
}

struct Post {
    id: String,
    at: (i64, i64),
    bottom: i64,
    top: i64,
    /// How much higher that is than in the house.
    over: i64,
    size: (f64, f64),
    e: f64,
}

#[derive(Default)]
struct Deck {
    slabs: Vec<Slab>,
    beams: Vec<Beam>,
    piles: Vec<(i64, i64)>,
}

/// The joints by their places: the same place is the same joint.
#[derive(Default)]
struct Net {
    joints: Vec<V3>,
    at: HashMap<[u64; 3], usize>,
}

impl Net {
    fn key(p: V3) -> [u64; 3] {
        // Minus zero is zero.
        p.map(|v| (v + 0.0).to_bits())
    }

    fn joint(&mut self, p: V3) -> usize {
        let next = self.joints.len();
        let j = *self.at.entry(Net::key(p)).or_insert(next);
        if j == next {
            self.joints.push(p);
        }
        j
    }

    fn find(&self, (x, y): (i64, i64), z: i64) -> Option<usize> {
        self.at
            .get(&Net::key([x as f64, y as f64, z as f64]))
            .copied()
    }
}

/// The places between `marks`, no two farther apart than [`STEP_MM`], and each such step cut
/// into `cut` more.
fn steps(marks: &BTreeSet<i64>, cut: usize) -> Vec<f64> {
    let marks: Vec<i64> = marks.iter().copied().collect();
    let mut out: Vec<f64> = Vec::new();
    for w in marks.windows(2) {
        let (a, d) = (w[0] as f64, (w[1] - w[0]) as f64);
        let n = (d / STEP_MM).ceil().max(1.0) as usize * cut;
        out.extend((0..n).map(|k| a + d * k as f64 / n as f64));
    }
    out.extend(marks.last().map(|m| *m as f64));
    out
}

/// Whether the point lies inside a contour.
fn inside(ring: &[(i64, i64)], x: f64, y: f64) -> bool {
    let mut odd = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let (ax, ay, bx, by) = (a.0 as f64, a.1 as f64, b.0 as f64, b.1 as f64);
        if (ay > y) != (by > y) && x < ax + (y - ay) * (bx - ax) / (by - ay) {
            odd = !odd;
        }
    }
    odd
}

fn ring(contour: &[Xy]) -> Vec<(i64, i64)> {
    contour.iter().map(|p| (p.0 .0, p.1 .0)).collect()
}

/// What a load can lie on.
#[derive(Clone, Copy)]
enum Under {
    Run(usize),
    Field(usize),
    /// A cap: the joint at the foot of its column and where it stands.
    Cap(usize, (f64, f64)),
}

impl House {
    /// The scheme of `p`. Each rectangle its slabs are cut into is cut once more, into `cut`
    /// along X by `cut` along Y: 1 leaves it whole.
    pub fn new(
        p: &Project,
        norms: &dyn NormPackage,
        soft: &Stiffness,
        cut: usize,
    ) -> Result<House, Unfit> {
        let st = &p.structure;
        if st.columns.is_empty() {
            return Err(Unfit::NoFrame);
        }
        if p.loads.cases.is_empty() {
            return Err(Unfit::NoLoads);
        }
        if st.piles.is_empty() {
            return Err(Unfit::NoPiles);
        }
        let reader = Reader { p, norms, soft };
        let (decks, posts) = (reader.decks()?, reader.posts()?);
        let mut b = Builder {
            net: Net::default(),
            scheme: Scheme::default(),
            runs: Vec::new(),
            fields: Vec::new(),
            under: BTreeMap::new(),
            shear: norms.analysis().shear,
            torsion: soft.torsion / soft.level,
            cut: cut.max(1),
        };
        for (z, deck) in &decks {
            b.deck(*z, deck, &posts, norms.analysis().poisson);
        }
        let heights: Vec<i64> = decks.keys().copied().collect();
        for post in &posts {
            b.post(post, &heights);
        }
        let (piles, pile_sizes) = b.piles(p, &posts).into_iter().unzip();
        let mut house = House {
            scheme: b.scheme,
            parts: Vec::new(),
            runs: b.runs,
            fields: b.fields,
            piles,
            pile_sizes,
            under: b.under,
        };
        house.scheme.joints = b.net.joints;
        if let Some(id) = house.hangs() {
            return Err(Unfit::Loose(id));
        }
        house.loads(p)?;
        Ok(house)
    }

    /// A column with nothing under its foot: it would hang from the frame it should carry.
    fn hangs(&self) -> Option<String> {
        let s = &self.scheme;
        let mut met = vec![0; s.joints.len()];
        let bars = s.bars.iter().flat_map(|b| b.joints);
        let plates = s.plates.iter().flat_map(|p| p.joints);
        for j in bars.chain(plates).chain(s.springs.iter().map(|q| q.joint)) {
            met[j] += 1;
        }
        let mut columns = self.runs.iter().filter(|r| r.kind == RunKind::Column);
        columns.find(|r| met[r.joints[0]] < 2).map(|r| r.id.clone())
    }

    /// The part of the frame a joint belongs to.
    pub fn part_at(&self, joint: usize) -> String {
        let run = self.runs.iter().find(|r| r.joints.contains(&joint));
        if let Some(r) = run {
            return r.id.clone();
        }
        let plate = |i: &usize| self.scheme.plates[*i].joints.contains(&joint);
        let field = self.fields.iter().find(|f| f.plates.values().any(plate));
        field.map_or_else(String::new, |f| f.id.clone())
    }

    fn loads(&mut self, p: &Project) -> Result<(), Unfit> {
        let mut lost: BTreeSet<String> = BTreeSet::new();
        for (case, c) in p.loads.cases.iter().enumerate() {
            let split = splits(c);
            // One part for each slab, one for all that lies elsewhere.
            let mut parts: BTreeMap<&str, Vec<Put>> = BTreeMap::new();
            for load in &c.loads {
                let on = load.on();
                let mut puts = Vec::new();
                self.lay(load, &mut puts);
                let got: f64 = puts.iter().map(|put| put.sum()[2]).sum();
                let want = -load.kn() * 1000.0;
                if (got - want).abs() > 1e-6 * want.abs().max(1.0) {
                    lost.insert(on.to_string());
                }
                let slab = split && matches!(self.under.get(on), Some(Under::Field(_)));
                parts
                    .entry(if slab { on } else { "" })
                    .or_default()
                    .extend(puts);
            }
            if parts.is_empty() {
                parts.insert("", Vec::new());
            }
            for (_, puts) in parts {
                self.parts.push(Part { case, split });
                self.scheme.cases.push(puts);
            }
        }
        if lost.is_empty() {
            Ok(())
        } else {
            Err(Unfit::Lost(lost.into_iter().collect()))
        }
    }

    /// The height of what a load lies on, of a column its top; none where it lies on nothing.
    pub(crate) fn height_of(&self, on: &str) -> Option<f64> {
        let joint = match *self.under.get(on)? {
            Under::Run(r) => *self.runs[r].joints.last()?,
            Under::Field(f) => {
                let plate = self.fields[f].plates.values().next()?;
                self.scheme.plates[*plate].joints[0]
            }
            Under::Cap(joint, _) => joint,
        };
        Some(self.scheme.joints[joint][2])
    }

    /// The heights where something lies, from the lowest up.
    pub(crate) fn decks(&self) -> Vec<f64> {
        let beams = self.runs.iter().filter(|r| r.kind != RunKind::Column);
        let on_beams = beams.filter_map(|r| r.joints.first().copied());
        let plates = self.fields.iter().filter_map(|f| f.plates.values().next());
        let on_plates = plates.map(|p| self.scheme.plates[*p].joints[0]);
        let mut all: Vec<f64> = on_beams
            .chain(on_plates)
            .map(|j| self.scheme.joints[j][2])
            .collect();
        all.sort_by(f64::total_cmp);
        all.dedup();
        all
    }

    /// A load of `n` N down at a place of the deck at the height `z`: on the beam there or no
    /// farther from it than `near`, else on the slab there, else on the beam nearest to it.
    pub(crate) fn put_at(&self, z: f64, at: (f64, f64), n: f64, near: f64, out: &mut Vec<Put>) {
        let f = [0.0, 0.0, -n];
        // The nearest beam: how far it is, and how far along it.
        let mut best: Option<(f64, &Run, f64)> = None;
        for run in &self.runs {
            let RunKind::Beam { along_x, .. } = run.kind else {
                continue;
            };
            let Some([x, y, height]) = run.joints.first().map(|j| self.scheme.joints[*j]) else {
                continue;
            };
            if height != z {
                continue;
            }
            let (along, aside) = match along_x {
                true => (at.0 - x, at.1 - y),
                false => (at.1 - y, at.0 - x),
            };
            let t = along.clamp(0.0, run.length());
            let far = (aside * aside + (along - t) * (along - t)).sqrt();
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, run, t));
            }
        }
        let beam = best.filter(|b| b.0 <= near);
        if beam.is_none() {
            let level = |f: &&Field| {
                let plate = f.plates.values().next();
                plate.is_some_and(|p| self.scheme.joints[self.scheme.plates[*p].joints[0]][2] == z)
            };
            for field in self.fields.iter().filter(level) {
                if field.under(at).is_some() {
                    field.point(at, f, out);
                    return;
                }
            }
        }
        if let Some((_, run, t)) = best {
            run.point(t, f, out);
        }
    }

    /// One load on what is under it, if anything is.
    pub(crate) fn lay(&self, load: &Load, out: &mut Vec<Put>) {
        let Some(under) = self.under.get(load.on()) else {
            return;
        };
        let down = |n: f64| [0.0, 0.0, -n];
        match (load, under) {
            (
                Load::Area {
                    kpa,
                    contour,
                    holes,
                    ..
                },
                Under::Field(f),
            ) => {
                let holes: Vec<_> = holes.iter().map(|h| ring(h)).collect();
                self.fields[*f].area(&ring(contour), &holes, -kpa.0 * 1e-3, out);
            }
            (Load::Area { contour, .. }, Under::Cap(joint, at)) => {
                let (x, y) = middle(&ring(contour));
                out.push(at_arm(*joint, *at, (x, y), load.kn() * 1000.0));
            }
            (Load::Line { a, b, kn_m, .. }, _) => {
                let (a, b) = (
                    (a.0 .0 as f64, a.1 .0 as f64),
                    (b.0 .0 as f64, b.1 .0 as f64),
                );
                let q = [kn_m[0].0, kn_m[1].0];
                match under {
                    Under::Run(r) => {
                        let run = &self.runs[*r];
                        // A facing stands beside its beam (PR 4.9): on the foundation on a
                        // strip of its own, on a floor on an angle that turns the edge of it.
                        match (self.beside(run, a, b), run.kind) {
                            (Some(aside), RunKind::Beam { grade: true, .. }) => {
                                self.on_strip(run, aside, (a, b), q, out);
                            }
                            (aside, _) => {
                                self.line_on_run(run, a, b, q, out);
                                if let Some(aside) = aside {
                                    self.turn(run, aside, (a, b), q, out);
                                }
                            }
                        }
                    }
                    Under::Field(f) => self.fields[*f].line(a, b, q, out),
                    Under::Cap(joint, at) => {
                        let n = load.kn() * 1000.0;
                        let part = if q[0] + q[1] == 0.0 {
                            0.5
                        } else {
                            (q[0] + 2.0 * q[1]) / 3.0 / (q[0] + q[1])
                        };
                        let to = (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part);
                        out.push(at_arm(*joint, *at, to, n));
                    }
                }
            }
            (Load::Height { z_mm, kn_m, .. }, Under::Run(r)) => {
                let run = &self.runs[*r];
                let at = [z_mm[0].0 as f64 - run.start, z_mm[1].0 as f64 - run.start];
                run.spread(at, [down(kn_m.0); 2], out);
            }
            (Load::Point { at, kn, .. }, _) => {
                let to = (at.0 .0 as f64, at.1 .0 as f64);
                let f = down(kn.0 * 1000.0);
                match under {
                    Under::Run(r) => {
                        let run = &self.runs[*r];
                        let t = match run.kind {
                            // On top of the column.
                            RunKind::Column => run.length(),
                            RunKind::Beam { along_x: true, .. } => to.0 - run.start,
                            RunKind::Beam { .. } => to.1 - run.start,
                        };
                        run.point(t, f, out);
                        // A post beside the axis of a beam turns it (PR 5.4).
                        self.turned(run, to, kn.0 * 1000.0, out);
                    }
                    Under::Field(i) => self.fields[*i].point(to, f, out),
                    Under::Cap(joint, at) => out.push(at_arm(*joint, *at, to, kn.0 * 1000.0)),
                }
            }
            _ => {}
        }
    }

    fn line_on_run(
        &self,
        run: &Run,
        a: (f64, f64),
        b: (f64, f64),
        kn_m: [f64; 2],
        out: &mut Vec<Put>,
    ) {
        let along = |p: (f64, f64)| match run.kind {
            RunKind::Beam { along_x: false, .. } => p.1 - run.start,
            _ => p.0 - run.start,
        };
        let q = kn_m.map(|q| [0.0, 0.0, -q]);
        let (from, to) = (along(a), along(b));
        if from == to {
            // It crosses the beam: all of it at one point.
            let l = ((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1)).sqrt();
            let f = [0.0, 0.0, (q[0][2] + q[1][2]) / 2.0 * l];
            run.point(from, f, out);
        } else if from < to {
            run.spread([from, to], q, out);
        } else {
            run.spread([to, from], [q[1], q[0]], out);
        }
    }

    /// How far from the axis of a beam a line load is that goes along it and beside it, along Y
    /// for a beam along X; none of a load on the beam itself.
    fn beside(&self, run: &Run, a: (f64, f64), b: (f64, f64)) -> Option<f64> {
        let RunKind::Beam { along_x, .. } = run.kind else {
            return None;
        };
        let [x, y, _] = self.scheme.joints[*run.joints.first()?];
        let aside = |p: (f64, f64)| if along_x { p.1 - y } else { p.0 - x };
        let (from, to) = (aside(a), aside(b));
        let half = run.size[0] / 2.0;
        ((from - to).abs() < 0.5 && from.abs() >= half).then_some(from)
    }

    /// The moment of a load of `n` N down at a place beside the axis of a beam, at the two joints
    /// next to it by how near they are.
    fn turned(&self, run: &Run, to: (f64, f64), n: f64, out: &mut Vec<Put>) {
        let RunKind::Beam { along_x, .. } = run.kind else {
            return;
        };
        let Some([x, y, _]) = run.joints.first().map(|j| self.scheme.joints[*j]) else {
            return;
        };
        let (t, aside) = match along_x {
            true => (to.0 - run.start, to.1 - y),
            false => (to.1 - run.start, to.0 - x),
        };
        if aside.abs() < 0.5 || run.at.len() < 2 {
            return;
        }
        let t = t.clamp(0.0, run.length());
        let last = run.at.len() - 1;
        let i = run.at.partition_point(|a| *a <= t).clamp(1, last) - 1;
        let share = (t - run.at[i]) / (run.at[i + 1] - run.at[i]);
        for (joint, part) in [(run.joints[i], 1.0 - share), (run.joints[i + 1], share)] {
            let m = match along_x {
                true => [-n * aside * part, 0.0, 0.0],
                false => [0.0, n * aside * part, 0.0],
            };
            let f = [0.0; 3];
            out.push(Put::Joint { joint, f, m });
        }
    }

    /// The moments of a line load `aside` of the axis of a beam: of each of its bars at the two
    /// joints of the bar, by where the load is. The slab at its other side takes them.
    fn turn(
        &self,
        run: &Run,
        aside: f64,
        (a, b): ((f64, f64), (f64, f64)),
        kn_m: [f64; 2],
        out: &mut Vec<Put>,
    ) {
        let RunKind::Beam { along_x, .. } = run.kind else {
            return;
        };
        let along = |p: (f64, f64)| if along_x { p.0 } else { p.1 } - run.start;
        let (from, to) = (along(a), along(b));
        if (from - to).abs() < 0.5 {
            return;
        }
        // A force down, `aside` along Y from an axis along X, turns about X against the clock
        // where it is before the axis; along X from an axis along Y, the other way.
        let at = |t: f64| {
            let turn = -(kn_m[0] + (kn_m[1] - kn_m[0]) * (t - from) / (to - from)) * aside;
            if along_x {
                turn
            } else {
                -turn
            }
        };
        let (lo, hi) = (from.min(to), from.max(to));
        let last = run.at.len().saturating_sub(2);
        for (i, w) in run.at.windows(2).enumerate() {
            // What goes past an end of the beam is on that end.
            let u = if i == 0 { lo } else { lo.max(w[0]) };
            let v = if i == last { hi } else { hi.min(w[1]) };
            if v <= u {
                continue;
            }
            let (p, q) = (at(u), at(v));
            let all = (p + q) / 2.0 * (v - u);
            let middle = match (p + q).abs() < 1e-12 {
                true => (u + v) / 2.0,
                false => u + (v - u) * (p + 2.0 * q) / (3.0 * (p + q)),
            };
            let share = ((middle - w[0]) / (w[1] - w[0])).clamp(0.0, 1.0);
            for (joint, part) in [(run.joints[i], 1.0 - share), (run.joints[i + 1], share)] {
                let m = all * part;
                let m = if along_x {
                    [m, 0.0, 0.0]
                } else {
                    [0.0, m, 0.0]
                };
                let f = [0.0; 3];
                out.push(Put::Joint { joint, f, m });
            }
        }
    }

    /// The strip of a grade beam `aside` of its axis carries what stands on it by itself from one
    /// end of the beam to the other: each end has its share, at the place where the strip is.
    fn on_strip(
        &self,
        run: &Run,
        aside: f64,
        (a, b): ((f64, f64), (f64, f64)),
        kn_m: [f64; 2],
        out: &mut Vec<Put>,
    ) {
        let RunKind::Beam { along_x, .. } = run.kind else {
            return;
        };
        let along = |p: (f64, f64)| if along_x { p.0 } else { p.1 } - run.start;
        let (from, to) = (along(a), along(b));
        let all = (kn_m[0] + kn_m[1]) / 2.0 * (to - from).abs();
        let middle = match kn_m[0] + kn_m[1] {
            sum if sum.abs() < 1e-12 => (from + to) / 2.0,
            sum => from + (to - from) * (kn_m[0] + 2.0 * kn_m[1]) / (3.0 * sum),
        };
        let far = all * middle / run.length();
        let ends = [(run.joints.first(), all - far), (run.joints.last(), far)];
        for (joint, n) in ends {
            let Some(joint) = joint else { continue };
            let [x, y, _] = self.scheme.joints[*joint];
            let to = if along_x {
                (x, y + aside)
            } else {
                (x + aside, y)
            };
            out.push(at_arm(*joint, (x, y), to, n));
        }
    }
}

/// Whether a case may be there on some slabs and not on others: SP 20 has the loads of its
/// section 8 so; snow goes by schemes of its own.
fn splits(c: &LoadCase) -> bool {
    c.nature == LoadNature::Short
        && c.loads
            .iter()
            .all(|l| matches!(l.what(), LoadWhat::People | LoadWhat::Repair))
}

/// A load of `n` N at `to` on a joint at `at`, with its lever.
fn at_arm(joint: usize, at: (f64, f64), to: (f64, f64), n: f64) -> Put {
    let (x, y) = (to.0 - at.0, to.1 - at.1);
    Put::Joint {
        joint,
        f: [0.0, 0.0, -n],
        m: [-n * y, n * x, 0.0],
    }
}

/// The middle of the area of a contour.
fn middle(ring: &[(i64, i64)]) -> (f64, f64) {
    let (mut a, mut x, mut y) = (0.0, 0.0, 0.0);
    for (i, p) in ring.iter().enumerate() {
        let q = ring[(i + 1) % ring.len()];
        let (px, py, qx, qy) = (p.0 as f64, p.1 as f64, q.0 as f64, q.1 as f64);
        let c = px * qy - qx * py;
        a += c;
        x += (px + qx) * c;
        y += (py + qy) * c;
    }
    (x / (3.0 * a), y / (3.0 * a))
}

impl Run {
    /// A point load `t` from the start; beyond an end it is on that end.
    fn point(&self, t: f64, f: V3, out: &mut Vec<Put>) {
        if self.at.len() < 2 {
            return;
        }
        let t = t.clamp(0.0, self.length());
        let last = self.at.len() - 1;
        let i = self.at.partition_point(|a| *a <= t).clamp(1, last) - 1;
        out.push(Put::BarPoint {
            bar: self.first + i,
            at: t - self.at[i],
            f,
        });
    }

    /// A load between two places, a straight line between its values at them. What lies beyond
    /// an end is on that end.
    fn spread(&self, [from, to]: [f64; 2], q: [V3; 2], out: &mut Vec<Put>) {
        let at = |t: f64| {
            let s = (t - from) / (to - from);
            [0, 1, 2].map(|k| q[0][k] + (q[1][k] - q[0][k]) * s)
        };
        let whole = |a: f64, b: f64| {
            let (u, v) = (at(a), at(b));
            [0, 1, 2].map(|k| (u[k] + v[k]) / 2.0 * (b - a))
        };
        let l = self.length();
        if from < 0.0 {
            self.point(0.0, whole(from, to.min(0.0)), out);
        }
        for (i, w) in self.at.windows(2).enumerate() {
            let (a, b) = (from.max(w[0]), to.min(w[1]));
            if a < b {
                out.push(Put::Bar {
                    bar: self.first + i,
                    from: a - w[0],
                    to: b - w[0],
                    q: [at(a), at(b)],
                });
            }
        }
        if to > l {
            self.point(l, whole(from.max(l), to), out);
        }
    }
}

impl Field {
    /// The number of the gap between lines `v` falls into, and its neighbour when it lies on
    /// a line.
    fn gaps(lines: &[f64], v: f64) -> impl Iterator<Item = usize> {
        let hi = lines.partition_point(|x| *x <= v);
        let lo = lines.partition_point(|x| *x < v);
        let last = lines.len() - 1;
        [hi, lo]
            .into_iter()
            .filter(move |i| (1..=last).contains(i))
            .map(|i| i - 1)
    }

    /// The plate under a point, or the nearest one with the point moved to its edge when that
    /// is no farther than [`BEYOND_MM`].
    fn under(&self, (x, y): (f64, f64)) -> Option<((usize, usize), (f64, f64))> {
        for i in Field::gaps(&self.xs, x) {
            for j in Field::gaps(&self.ys, y) {
                if self.plates.contains_key(&(i, j)) {
                    return Some(((i, j), (x, y)));
                }
            }
        }
        let mut best = (f64::INFINITY, (0, 0), (x, y));
        for &(i, j) in self.plates.keys() {
            let to = (
                x.clamp(self.xs[i], self.xs[i + 1]),
                y.clamp(self.ys[j], self.ys[j + 1]),
            );
            let d = (to.0 - x) * (to.0 - x) + (to.1 - y) * (to.1 - y);
            if d < best.0 {
                best = (d, (i, j), to);
            }
        }
        (best.0 <= BEYOND_MM * BEYOND_MM).then_some((best.1, best.2))
    }

    fn put(&self, (i, j): (usize, usize), (x, y): (f64, f64), f: V3) -> Put {
        Put::PlatePoint {
            plate: self.plates[&(i, j)],
            x: x - self.xs[i],
            y: y - self.ys[j],
            f,
        }
    }

    fn point(&self, at: (f64, f64), f: V3, out: &mut Vec<Put>) {
        if let Some((cell, to)) = self.under(at) {
            out.push(self.put(cell, to, f));
        }
    }

    /// A load along a line, kN/m at its ends: from line to line of the field at three points
    /// that give the same as all of it.
    fn line(&self, a: (f64, f64), b: (f64, f64), kn_m: [f64; 2], out: &mut Vec<Put>) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt();
        if l == 0.0 {
            return;
        }
        let mut cuts = vec![0.0, 1.0];
        for (lines, from, d) in [(&self.xs, a.0, dx), (&self.ys, a.1, dy)] {
            if d != 0.0 {
                cuts.extend(lines.iter().map(|v| (v - from) / d));
            }
        }
        cuts.retain(|s| (0.0..=1.0).contains(s));
        cuts.sort_by(f64::total_cmp);
        for w in cuts.windows(2) {
            let (mid, half) = ((w[0] + w[1]) / 2.0, (w[1] - w[0]) / 2.0);
            if half <= 0.0 {
                continue;
            }
            let place = |s: f64| (a.0 + dx * s, a.1 + dy * s);
            let Some((cell, _)) = self.under(place(mid)) else {
                continue;
            };
            let (i, j) = cell;
            for (g, weight) in crate::scheme::gauss3() {
                let s = mid + g * half;
                let q = kn_m[0] + (kn_m[1] - kn_m[0]) * s;
                let (x, y) = place(s);
                let to = (
                    x.clamp(self.xs[i], self.xs[i + 1]),
                    y.clamp(self.ys[j], self.ys[j + 1]),
                );
                out.push(self.put(cell, to, [0.0, 0.0, -q * weight * half * l]));
            }
        }
    }

    /// An even pressure on a part of the field: every rectangle of it that lies on a plate.
    fn area(&self, contour: &[(i64, i64)], holes: &[Vec<(i64, i64)>], p: f64, out: &mut Vec<Put>) {
        let all = || contour.iter().chain(holes.iter().flatten());
        let marks = |pick: &dyn Fn(&(i64, i64)) -> i64| -> Vec<f64> {
            let set: BTreeSet<i64> = all().map(pick).collect();
            set.into_iter().map(|v| v as f64).collect()
        };
        let (mx, my) = (marks(&|q| q.0), marks(&|q| q.1));
        let cut = |lo: f64, hi: f64, marks: &[f64]| -> Vec<f64> {
            let mut v = vec![lo];
            v.extend(marks.iter().filter(|m| lo < **m && **m < hi));
            v.push(hi);
            v
        };
        for (&(i, j), &plate) in &self.plates {
            let (x0, x1, y0, y1) = (self.xs[i], self.xs[i + 1], self.ys[j], self.ys[j + 1]);
            if x1 <= mx[0] || x0 >= mx[mx.len() - 1] || y1 <= my[0] || y0 >= my[my.len() - 1] {
                continue;
            }
            for wx in cut(x0, x1, &mx).windows(2) {
                for wy in cut(y0, y1, &my).windows(2) {
                    let (x, y) = ((wx[0] + wx[1]) / 2.0, (wy[0] + wy[1]) / 2.0);
                    if inside(contour, x, y) && !holes.iter().any(|h| inside(h, x, y)) {
                        out.push(Put::Plate {
                            plate,
                            x: [wx[0] - x0, wx[1] - x0],
                            y: [wy[0] - y0, wy[1] - y0],
                            p,
                        });
                    }
                }
            }
        }
    }
}

/// Reads the frame of a project.
struct Reader<'a> {
    p: &'a Project,
    norms: &'a dyn NormPackage,
    soft: &'a Stiffness,
}

impl Reader<'_> {
    fn node(&self, n: &Node) -> Option<(i64, i64)> {
        let pos = |id| self.p.grid.iter().find(|g| &g.id == id).map(|g| g.pos_mm.0);
        Some((pos(&n.x)?, pos(&n.y)?))
    }

    fn size(&self, id: &SecId) -> Option<(f64, f64)> {
        let s = self.p.lib.sections.iter().find(|s| &s.id == id)?;
        Some((s.b_mm.0 as f64, s.h_mm.0 as f64))
    }

    /// The modulus of a material that has `share` of its stiffness left.
    fn modulus(&self, id: &MatId, share: f64) -> Result<f64, Unfit> {
        let class = self.p.lib.materials.iter().find(|m| &m.id == id);
        class
            .and_then(|m| self.norms.concrete(&m.norm_class))
            .map(|c| c.eb_mpa * share)
            .ok_or_else(|| Unfit::NoConcrete(id.to_string()))
    }

    /// None for a beam across both axes or of no length: its loads are then named as lost.
    fn line(&self, a: &Node, b: &Node) -> Option<Line> {
        let (a, b) = (self.node(a)?, self.node(b)?);
        let line = |along_x, pos, p: i64, q: i64| Line {
            along_x,
            pos,
            lo: p.min(q),
            hi: p.max(q),
        };
        match (a.0 == b.0, a.1 == b.1) {
            (false, true) => Some(line(true, a.1, a.0, b.0)),
            (true, false) => Some(line(false, a.0, a.1, b.1)),
            _ => None,
        }
    }

    /// The decks by the heights of their tops.
    fn decks(&self) -> Result<BTreeMap<i64, Deck>, Unfit> {
        let st = &self.p.structure;
        let level = |id| self.p.levels.iter().find(|l| &l.id == id);
        let mut decks: BTreeMap<i64, Deck> = BTreeMap::new();
        for s in &st.slabs {
            let Some(l) = level(&s.level) else { continue };
            let wells = s.holes.iter().filter_map(|h| {
                let r = &self.p.arch.stairs.iter().find(|r| &r.id == h)?.rect;
                let (x0, y0, x1, y1) = (r.min.0 .0, r.min.1 .0, r.max.0 .0, r.max.1 .0);
                Some(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)])
            });
            decks
                .entry(s.top(l).0 + s.drop_mm.0)
                .or_default()
                .slabs
                .push(Slab {
                    id: s.id.to_string(),
                    contour: ring(&s.contour),
                    holes: wells.collect(),
                    t: s.thickness_mm.0 as f64,
                    e: self.modulus(&s.material, self.soft.level)?,
                    raft: false,
                });
        }
        for b in &st.beams {
            let (Some(l), Some(line), Some(size)) = (
                level(&b.level),
                self.line(&b.a, &b.b),
                self.size(&b.section),
            ) else {
                continue;
            };
            let top = match b.kind {
                BeamKind::Floor => l.elevation_mm.0,
                _ => b.top(l).0,
            };
            decks.entry(top).or_default().beams.push(Beam {
                id: b.id.to_string(),
                line,
                size,
                e: self.modulus(&b.material, self.soft.level)?,
                grade: false,
                low: top - b.top(l).0,
            });
        }
        // Grade beams of one top meet each other, so they lie on one level.
        let mut deepest: BTreeMap<i64, i64> = BTreeMap::new();
        for f in &st.footings {
            let section = f
                .section
                .as_ref()
                .filter(|_| f.kind == FootingKind::GradeBeam);
            if let Some((_, h)) = section.and_then(|s| self.size(s)) {
                let h_mm = deepest.entry(f.top_z_mm.0).or_default();
                *h_mm = (*h_mm).max(h as i64);
            }
        }
        for f in &st.footings {
            let top = f.top_z_mm.0;
            match (f.kind, &f.contour, f.thickness_mm, &f.a, &f.b, &f.section) {
                (FootingKind::GradeBeam, _, _, Some(a), Some(b), Some(s)) => {
                    let (Some(line), Some(size)) = (self.line(a, b), self.size(s)) else {
                        continue;
                    };
                    let z = top - deepest.get(&top).map_or(0, |h| h / 2);
                    decks.entry(z).or_default().beams.push(Beam {
                        id: f.id.to_string(),
                        line,
                        size,
                        e: self.modulus(&f.material, self.soft.level)?,
                        grade: true,
                        low: 0,
                    });
                }
                (FootingKind::Raft, Some(c), Some(t), ..) => {
                    let deck = decks.entry(top).or_default();
                    deck.slabs.push(Slab {
                        id: f.id.to_string(),
                        contour: ring(c),
                        holes: Vec::new(),
                        t: t.0 as f64,
                        e: self.modulus(&f.material, self.soft.level)?,
                        raft: true,
                    });
                    let piles = st.piles.iter().filter(|q| q.cap == f.id);
                    deck.piles.extend(piles.map(|q| (q.x_mm.0, q.y_mm.0)));
                }
                _ => {}
            }
        }
        Ok(decks)
    }

    /// The tops of the beams that lie lower than their floor, with that floor.
    fn lower(&self) -> BTreeMap<i64, i64> {
        let of = |b: &sikkatu_model::Beam| {
            let l = self.p.levels.iter().find(|l| l.id == b.level)?;
            let low = b.kind == BeamKind::Floor && b.top_z_mm.is_some();
            low.then(|| (b.top(l).0, l.elevation_mm.0))
        };
        self.p.structure.beams.iter().filter_map(of).collect()
    }

    fn posts(&self) -> Result<Vec<Post>, Unfit> {
        let lower = self.lower();
        let mut out = Vec::new();
        for c in &self.p.structure.columns {
            let (Some(at), Some((b, h))) = (self.node(&c.node), self.size(&c.section)) else {
                continue;
            };
            let turned = c.rotation_deg % 180 != 0;
            out.push(Post {
                id: c.id.to_string(),
                at,
                bottom: c.bottom_z_mm.0,
                top: *lower.get(&c.top_z_mm.0).unwrap_or(&c.top_z_mm.0),
                over: lower.get(&c.top_z_mm.0).map_or(0, |z| z - c.top_z_mm.0),
                size: if turned { (h, b) } else { (b, h) },
                e: self.modulus(&c.material, self.soft.upright)?,
            });
        }
        Ok(out)
    }
}

struct Builder {
    net: Net,
    scheme: Scheme,
    runs: Vec<Run>,
    fields: Vec<Field>,
    under: BTreeMap<String, Under>,
    shear: f64,
    /// The share of the torsional stiffness of a beam beside that of its modulus.
    torsion: f64,
    cut: usize,
}

impl Builder {
    fn deck(&mut self, z: i64, deck: &Deck, posts: &[Post], nu: f64) {
        let meets = |c: &&Post| c.bottom - FOOT_MM <= z && z <= c.top + FOOT_MM;
        let columns: Vec<(i64, i64)> = posts.iter().filter(meets).map(|c| c.at).collect();
        let (mut xs, mut ys) = (BTreeSet::new(), BTreeSet::new());
        for s in &deck.slabs {
            for q in s.contour.iter().chain(s.holes.iter().flatten()) {
                xs.insert(q.0);
                ys.insert(q.1);
            }
        }
        for q in columns.iter().chain(&deck.piles) {
            xs.insert(q.0);
            ys.insert(q.1);
        }
        for b in &deck.beams {
            let l = &b.line;
            let (along, across) = if l.along_x {
                (&mut xs, &mut ys)
            } else {
                (&mut ys, &mut xs)
            };
            along.extend([l.lo, l.hi]);
            across.insert(l.pos);
        }
        let (lines_x, lines_y) = (steps(&xs, self.cut), steps(&ys, self.cut));
        let zf = z as f64;
        for s in &deck.slabs {
            let mut plates = BTreeMap::new();
            for (j, wy) in lines_y.windows(2).enumerate() {
                for (i, wx) in lines_x.windows(2).enumerate() {
                    let (x, y) = ((wx[0] + wx[1]) / 2.0, (wy[0] + wy[1]) / 2.0);
                    if !inside(&s.contour, x, y) || s.holes.iter().any(|h| inside(h, x, y)) {
                        continue;
                    }
                    let corners = [(0, 0), (1, 0), (1, 1), (0, 1)];
                    let joints = corners.map(|(a, b)| self.net.joint([wx[a], wy[b], zf]));
                    plates.insert((i, j), self.scheme.plates.len());
                    self.scheme.plates.push(Plate {
                        joints,
                        t: s.t,
                        e: s.e,
                        nu,
                    });
                }
            }
            self.under
                .insert(s.id.clone(), Under::Field(self.fields.len()));
            self.fields.push(Field {
                id: s.id.clone(),
                raft: s.raft,
                xs: lines_x.clone(),
                ys: lines_y.clone(),
                plates,
            });
        }
        for b in &deck.beams {
            let l = &b.line;
            let places: Vec<f64> = if deck.slabs.is_empty() {
                // Beams alone meet at their crossings and columns only.
                let mut marks = BTreeSet::from([l.lo, l.hi]);
                let crossings = deck.beams.iter().filter(|o| o.line.along_x != l.along_x);
                marks.extend(crossings.filter_map(|o| {
                    let q = if l.along_x {
                        (o.line.pos, l.pos)
                    } else {
                        (l.pos, o.line.pos)
                    };
                    (l.holds(q) && o.line.holds(q)).then_some(o.line.pos)
                }));
                let on = columns.iter().filter(|q| l.holds(**q));
                marks.extend(on.map(|q| if l.along_x { q.0 } else { q.1 }));
                steps(&marks, self.cut)
            } else {
                let lines = if l.along_x { &lines_x } else { &lines_y };
                let (lo, hi) = (l.lo as f64, l.hi as f64);
                let on = lines.iter().filter(|t| lo <= **t && **t <= hi);
                on.copied().collect()
            };
            let kind = RunKind::Beam {
                along_x: l.along_x,
                grade: b.grade,
            };
            let points: Vec<V3> = places
                .iter()
                .map(|t| {
                    let (x, y) = l.at(*t);
                    [x, y, zf]
                })
                .collect();
            self.run(&b.id, kind, &points, &places, b.size, b.e, self.torsion);
            if let Some(run) = self.runs.last_mut() {
                run.low = b.low as f64;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        id: &str,
        kind: RunKind,
        points: &[V3],
        places: &[f64],
        size: (f64, f64),
        e: f64,
        torsion: f64,
    ) {
        let joints: Vec<usize> = points.iter().map(|p| self.net.joint(*p)).collect();
        let first = self.scheme.bars.len();
        for w in joints.windows(2) {
            let bar = Bar::rectangle([w[0], w[1]], size, e, e * self.shear, torsion);
            self.scheme.bars.push(bar);
        }
        self.under
            .insert(id.to_string(), Under::Run(self.runs.len()));
        self.runs.push(Run {
            id: id.to_string(),
            kind,
            joints,
            at: places.iter().map(|t| t - places[0]).collect(),
            first,
            start: places[0],
            size: [size.0, size.1],
            over: 0.0,
            low: 0.0,
        });
    }

    /// A column, with a joint at every deck that has one at its place.
    fn post(&mut self, c: &Post, decks: &[i64]) {
        let mut zs: BTreeSet<i64> = decks
            .iter()
            .copied()
            .filter(|z| c.bottom - FOOT_MM <= *z && *z <= c.top + FOOT_MM)
            .filter(|z| self.net.find(c.at, *z).is_some())
            .collect();
        for end in [c.bottom, c.top] {
            if !zs.iter().any(|z| (z - end).abs() <= FOOT_MM) {
                zs.insert(end);
            }
        }
        let places: Vec<f64> = zs.iter().map(|z| *z as f64).collect();
        let (x, y) = (c.at.0 as f64, c.at.1 as f64);
        let points: Vec<V3> = places.iter().map(|z| [x, y, *z]).collect();
        self.run(&c.id, RunKind::Column, &points, &places, c.size, c.e, 1.0);
        if let Some(run) = self.runs.last_mut() {
            run.over = c.over as f64;
        }
    }

    /// The springs of the piles, and the caps for the loads on them. The pile of each spring
    /// and its sides.
    fn piles(&mut self, p: &Project, posts: &[Post]) -> Vec<(PilId, [f64; 2])> {
        let sides = |id: &SecId| {
            let s = p.lib.sections.iter().find(|s| &s.id == id);
            s.map_or([0.0; 2], |s| [s.b_mm.0 as f64, s.h_mm.0 as f64])
        };
        let mut names = Vec::new();
        for f in &p.structure.footings {
            if f.kind == FootingKind::GradeBeam {
                continue;
            }
            let raft = f.kind == FootingKind::Raft;
            let contour = f.contour.as_deref().map(ring).unwrap_or_default();
            let mut foot = None;
            if !raft {
                // The column that stands on the cap.
                let stands = |c: &&Post| {
                    let (x, y) = (c.at.0 as f64, c.at.1 as f64);
                    (c.bottom - f.top_z_mm.0).abs() <= FOOT_MM && inside(&contour, x, y)
                };
                let Some(c) = posts.iter().find(stands) else {
                    continue;
                };
                let run = self.runs.iter().find(|r| r.id == c.id);
                let Some(joint) = run.map(|r| r.joints[0]) else {
                    continue;
                };
                let at = self.net.joints[joint];
                let cap = Under::Cap(joint, (at[0], at[1]));
                self.under.insert(f.id.to_string(), cap);
                foot = Some(joint);
            }
            for q in p.structure.piles.iter().filter(|q| q.cap == f.id) {
                let place = (q.x_mm.0, q.y_mm.0);
                let Some(joint) = foot.or_else(|| self.net.find(place, f.top_z_mm.0)) else {
                    continue;
                };
                let at = self.net.joints[joint];
                let head = [place.0 as f64, place.1 as f64, q.head_z_mm.0 as f64];
                let (side, up) = (q.k_h_kn_per_mm.value.0, q.k_v_kn_per_mm.value.0);
                self.scheme.springs.push(Spring {
                    joint,
                    arm: [0, 1, 2].map(|k| head[k] - at[k]),
                    k: [side, side, up].map(|k| k * 1000.0),
                });
                names.push((q.id.clone(), sides(&q.section)));
            }
        }
        names
    }
}
