// SPDX-License-Identifier: AGPL-3.0-or-later
//! The analysis of a house: its scheme solved for every load case, the largest forces under
//! the combinations of the norm package, and how far floors and beams sag.
//!
//! People, and those who mend a roof, may be on one slab and not on the next (SP 20, section
//! 8): each slab with such loads is solved by itself. Adding up only what makes a number
//! larger gives the worst of all the ways to load the slabs at once, without trying them.
//!
//! Forces come from the scheme as stiff as the package says for forces; the sags come from a
//! second one, softer by its cracks, under what acts long.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use sikkatu_model::modal::Modal;
use sikkatu_model::results::{
    between_faces, scheme_hash, Balance, BarForces, BeamResult, ColumnResult, ColumnSaid, End,
    Forces, PileForces, PileResult, PileSaid, Results, Row, Sag, SagSaid, SchemeSize, Settles,
    SlabFaces, SlabForces, SlabResult, Summary, Ways, FORCES_FORMAT, RESULTS_FORMAT, SOLVER,
    VERSION,
};
use sikkatu_model::{sha256_hex, to_canonical, GrdId, LoadCase, Mm, Project, Real, Xy};
use sikkatu_norms::ends::Ends;
use sikkatu_norms::weights::G;
use sikkatu_norms::NormPackage;

use crate::deck::Deck;
use crate::faces::Met;
use crate::house::{Field, House, Run, RunKind, Unfit};
use crate::modal::Swaying;
use crate::second;
use crate::statics::{Solved, Structure};

/// The three files of a run.
pub struct Analysis {
    pub results: Results,
    pub forces: Forces,
    /// The bytes of `forces.json`, on one line: `results.json` has their hash.
    pub forces_json: String,
    pub modal: Modal,
    /// And those of `modal.json`.
    pub modal_json: String,
}

/// A house for another program to calculate again: under its loads, and pushed in its modes.
#[derive(Default)]
pub struct Decks {
    pub loads: Deck,
    pub sways: Deck,
}

/// Numbers by load cases: how the parts a house is solved in make its rows, and the rows
/// its combinations.
struct Cases {
    rows: Vec<Row>,
    /// Of each part, the rows its gain and its loss go to.
    to: Vec<[usize; 2]>,
    ends: Ends,
}

impl Cases {
    fn new(p: &Project, norms: &dyn NormPackage, house: &House) -> Result<Cases, Unfit> {
        let cases = &p.loads.cases;
        let split = |case: usize| house.parts.iter().any(|q| q.case == case && q.split);
        let mut rows = Vec::new();
        for (i, c) in cases.iter().enumerate() {
            let ends: &[Option<End>] = if split(i) {
                &[Some(End::Most), Some(End::Least)]
            } else {
                &[None]
            };
            rows.extend(ends.iter().map(|end| Row {
                case: c.id.clone(),
                end: *end,
            }));
        }
        let ends = Ends::new(cases, &rows, norms);
        let ends = ends.ok_or_else(|| Unfit::Broken("two load cases of one id".to_string()))?;
        Ok(Cases {
            to: house.parts.iter().map(|q| ends.of[q.case]).collect(),
            rows,
            ends,
        })
    }

    /// The rows of a number given by parts.
    fn rows(&self, by_part: impl Iterator<Item = f64>) -> Vec<f64> {
        let mut out = vec![0.0; self.rows.len()];
        for (v, [most, least]) in by_part.zip(&self.to) {
            out[if v > 0.0 { *most } else { *least }] += v;
        }
        out
    }

    /// The most and the least under the combinations for strength.
    fn strength(&self, rows: &[f64]) -> (f64, f64) {
        self.ends.under(&self.ends.strength, rows)
    }

    /// The same under all the loads without factors.
    fn plain(&self, rows: &[f64]) -> (f64, f64) {
        self.ends.plain(rows)
    }
}

/// A house solved for every one of its parts.
struct Parts<'a> {
    house: &'a House,
    structure: Structure<'a>,
    solved: Vec<Solved>,
}

impl<'a> Parts<'a> {
    fn new(house: &'a House) -> Result<Parts<'a>, Unfit> {
        let structure = Structure::new(&house.scheme)
            .map_err(|loose| Unfit::Loose(house.part_at(loose.joint)))?;
        let solved = house.scheme.cases.iter().map(|c| structure.solve(c));
        Ok(Parts {
            solved: solved.collect(),
            house,
            structure,
        })
    }

    /// How far a joint has gone down, by parts, mm.
    fn down(&self, joint: usize) -> impl Iterator<Item = f64> + '_ {
        self.solved.iter().map(move |s| -s.shifts[joint][2])
    }

    /// How far every joint has moved, by rows.
    fn moves(&self, cases: &Cases) -> Moves {
        let of = |j: usize| {
            let rows = |k: usize| cases.rows(self.solved.iter().map(|s| s.shifts[j][k]));
            [rows(0), rows(1), rows(2)]
        };
        Moves((0..self.house.scheme.joints.len()).map(of).collect())
    }
}

/// Along X, along Y and up, by joints and then by rows, mm.
struct Moves(Vec<[Vec<f64>; 3]>);

impl Moves {
    /// Of these joints, by rows and then by joints.
    fn of(&self, joints: &[usize], rows: usize) -> Vec<Vec<[Real; 3]>> {
        let row = |r: usize| {
            let joints = joints.iter();
            joints
                .map(|j| [0, 1, 2].map(|k| fine(self.0[*j][k][r])))
                .collect()
        };
        (0..rows).map(row).collect()
    }
}

/// Rounded, and never minus zero.
fn near(v: f64, step: f64) -> Real {
    Real((v * step).round() / step + 0.0)
}

/// Forces and moments to 0.01, millimetres of sags and settlements to 0.1.
fn fine(v: f64) -> Real {
    near(v, 100.0)
}

fn tenth(v: f64) -> Real {
    near(v, 10.0)
}

/// The forces along a run: six numbers by rows at each place.
struct Along {
    /// Its joints, a joint twice where the two sides differ, and the faces of what holds it.
    at: Vec<f64>,
    /// By places, then by the parts of a section (`n vy vz t my mz`), then by rows; kN, kN·m.
    values: Vec<[Vec<f64>; 6]>,
    /// Whether the two numbers of a place are the two sides of something that meets the run
    /// there, and not a step of the mesh.
    jumps: Vec<bool>,
    /// Its parts between the faces of what holds it ([`crate::faces`]).
    free: Vec<[f64; 2]>,
}

impl Along {
    fn new(parts: &Parts, cases: &Cases, run: &Run, met: &Met) -> Along {
        // `x` from the start of the bar `i` of the run, by parts.
        let section = |i: usize, x: f64| -> Vec<[f64; 6]> {
            let solved = parts.solved.iter();
            solved
                .map(|s| parts.structure.section(s, run.first + i, x).parts())
                .collect()
        };
        let units = [1e3, 1e3, 1e3, 1e6, 1e6, 1e6];
        let rows = |by_part: &[[f64; 6]]| -> [Vec<f64>; 6] {
            std::array::from_fn(|k| cases.rows(by_part.iter().map(|v| v[k] / units[k])))
        };
        // A slab hands its load over joint by joint, so the shear and the twist go down by
        // steps, and the first step at a column is the larger the shorter it is. A step tells
        // the truth in its middle: at a face they are on the line through the middles of two,
        // on both sides of the face where the mesh is even there.
        let middle = |i: usize| (run.at[i] + run.at[i + 1]) / 2.0;
        let long = |i: usize| run.at[i + 1] - run.at[i];
        let at_face = |i: usize, x: f64| -> Vec<[f64; 6]> {
            let mut here = section(i, x - run.at[i]);
            // The step next to `i` over `joint`, if nothing meets the run in between and it is
            // no sliver at the corner of a well.
            let next = |k: usize, joint: usize| {
                let good = !met.other(run.joints[joint]) && long(k) >= long(i) / 2.0;
                good.then_some(k)
            };
            let before = i.checked_sub(1).and_then(|k| next(k, i));
            let after = Some(i + 1).filter(|k| k + 1 < run.at.len());
            let after = after.and_then(|k| next(k, k));
            let near = match x < middle(i) {
                true => before.or(after),
                false => after.or(before),
            };
            if let Some(k) = near {
                let half = |i: usize| section(i, long(i) / 2.0);
                let share = (x - middle(i)) / (middle(k) - middle(i));
                for (to, (a, b)) in here.iter_mut().zip(half(i).iter().zip(&half(k))) {
                    for c in [VY, VZ, T] {
                        to[c] = a[c] + (b[c] - a[c]) * share;
                    }
                }
            }
            here
        };
        // A face as good as in a joint is there.
        let snap = |x: f64| {
            let joint = run.at.iter().find(|a| (*a - x).abs() <= 0.5);
            joint.copied().unwrap_or(x)
        };
        let free: Vec<[f64; 2]> = met.free(parts.house, run);
        let mut out = Along {
            at: Vec::new(),
            values: Vec::new(),
            jumps: Vec::new(),
            free: free.into_iter().map(|part| part.map(snap)).collect(),
        };
        let faces: Vec<f64> = out.free.iter().flatten().copied().collect();
        for (i, w) in run.at.windows(2).enumerate() {
            let start = rows(&section(i, 0.0));
            // The same on both sides of a joint is one place.
            let same = out.values.last().is_some_and(|last| {
                let pairs = last.iter().flatten().zip(start.iter().flatten());
                pairs.into_iter().all(|(a, b)| fine(*a) == fine(*b))
            });
            let jump = met.other(run.joints[i]);
            if !same {
                out.put(w[0], start, jump);
            }
            for x in faces.iter().filter(|x| w[0] < **x && **x < w[1]) {
                out.put(*x, rows(&at_face(i, *x)), false);
            }
            let end = rows(&section(i, parts.structure.length(run.first + i)));
            out.put(w[1], end, met.other(run.joints[i + 1]));
        }
        out
    }

    fn put(&mut self, at: f64, values: [Vec<f64>; 6], jump: bool) {
        self.at.push(at);
        self.values.push(values);
        self.jumps.push(jump);
    }

    /// The most and the least of a part of the section under the combinations for strength,
    /// place by place between the faces of what holds the run.
    fn design(&self, cases: &Cases, part: usize) -> Vec<(f64, (f64, f64))> {
        let places = between_faces(&self.at, &self.jumps, &self.free);
        let here = |(i, j): (usize, usize)| {
            let pairs = self.values[i][part].iter().zip(&self.values[j][part]);
            let mean: Vec<f64> = pairs.map(|(a, b)| (a + b) / 2.0).collect();
            (self.at[i], cases.strength(&mean))
        };
        places.into_iter().map(here).collect()
    }

    /// The largest size of a part of the section between the faces.
    fn largest(&self, cases: &Cases, part: usize) -> f64 {
        let all = self.design(cases, part);
        all.iter()
            .fold(0.0, |m: f64, (_, (hi, lo))| m.max(*hi).max(-lo))
    }

    /// The forces of a run.
    fn file(&self, run: &Run, met: &Met, moves: &Moves) -> BarForces {
        let rows = self.values.first().map_or(0, |v| v[0].len());
        let part = |k: usize| -> Vec<Vec<Real>> {
            (0..rows)
                .map(|r| self.values.iter().map(|v| fine(v[k][r])).collect())
                .collect()
        };
        let joints = run.at.iter().zip(&run.joints);
        let meets = joints.filter(|(_, j)| met.other(**j));
        // A column longer here than in the house (`over`): its highest free part is as much
        // shorter there, and what is above it as much lower.
        let last = self.free.last().copied().unwrap_or([0.0, 0.0]);
        let real = |v: f64| -> f64 {
            let [lo, hi] = last;
            if run.over == 0.0 || v <= lo {
                v
            } else if v >= hi {
                v - run.over
            } else {
                lo + (v - lo) * (hi - run.over - lo) / (hi - lo)
            }
        };
        let real = |v: f64| tenth(real(v));
        BarForces {
            id: run.id.clone(),
            meets_mm: meets.map(|(at, _)| real(*at)).collect(),
            free_mm: self.free.iter().map(|part| part.map(real)).collect(),
            joints_mm: run.at.iter().map(|v| real(*v)).collect(),
            moved: moves.of(&run.joints, rows),
            at_mm: self.at.iter().map(|v| real(*v)).collect(),
            n: part(N),
            vy: part(VY),
            vz: part(VZ),
            t: part(T),
            my: part(MY),
            mz: part(MZ),
        }
    }
}

const N: usize = 0;
const VY: usize = 1;
const VZ: usize = 2;
const T: usize = 3;
const MY: usize = 4;
const MZ: usize = 5;

/// Points of a beam or of a line across a slab that bends as one: where they are and their
/// joints.
type Line = Vec<(f64, usize)>;

/// How far points go down below what holds them.
struct Sags<'a> {
    parts: &'a Parts<'a>,
    cases: &'a Cases,
    norms: &'a dyn NormPackage,
}

/// Between two supports, or out from one: a point belongs to the shortest of the first kind,
/// to one of the second only where there is none.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct Way {
    out: bool,
    span: f64,
    mm: f64,
    /// The combination that makes it, by its place.
    under: usize,
}

impl Sags<'_> {
    /// Of every beam and slab that sags, by its id.
    fn all(&self) -> BTreeMap<String, Sag> {
        let house = self.parts.house;
        let supports: BTreeSet<usize> = house.runs.iter().flat_map(|r| r.joints.clone()).collect();
        let shown = |r: &&Run| matches!(r.kind, RunKind::Beam { grade: false, .. });
        let beams = house.runs.iter().filter(shown);
        let beams = beams.map(|r| (r.id.clone(), self.beam(r)));
        let slabs = house.fields.iter().filter(|f| !f.raft);
        let slabs = slabs.map(|f| (f.id.clone(), self.slab(f, &supports)));
        let all = beams.chain(slabs);
        all.filter_map(|(id, sag)| Some((id, sag?))).collect()
    }

    /// The points of a line by its supports, the places in it.
    fn along(&self, line: &Line, supports: &[usize]) -> Vec<(usize, Way)> {
        let down = |i: usize| self.parts.down(line[i].1);
        let mut points = Vec::new();
        for w in supports.windows(2) {
            let ((a, _), (b, _)) = (line[w[0]], line[w[1]]);
            for (i, (at, _)) in line.iter().enumerate().take(w[1]).skip(w[0] + 1) {
                let s = (at - a) / (b - a);
                let ends = down(w[0]).zip(down(w[1]));
                let below = down(i)
                    .zip(ends)
                    .map(|(z, (z0, z1))| z - (z0 + (z1 - z0) * s));
                points.push((i, false, b - a, self.long(below)));
            }
        }
        // The free ends beyond the first and the last support.
        if let (Some(&first), Some(&last)) = (supports.first(), supports.last()) {
            let mut free =
                |from: usize, points_out: &mut dyn Iterator<Item = usize>, end: usize| {
                    let span = 2.0 * (line[end].0 - line[from].0).abs();
                    for i in points_out {
                        let below = down(i).zip(down(from)).map(|(z, z0)| z - z0);
                        points.push((i, true, span, self.long(below)));
                    }
                };
            free(first, &mut (0..first), 0);
            free(last, &mut (last + 1..line.len()), line.len() - 1);
        }
        let way = |(i, out, span, (mm, under)): (usize, bool, f64, (f64, usize))| {
            let way = Way {
                out,
                span,
                mm,
                under,
            };
            (line[i].1, way)
        };
        points.into_iter().map(way).collect()
    }

    /// The most under what acts long, and the combination it is under.
    fn long(&self, by_part: impl Iterator<Item = f64>) -> (f64, usize) {
        self.cases.ends.worst_long(&self.cases.rows(by_part))
    }

    /// The way that takes the largest share of its limit, by the joints.
    fn worst(&self, ways: impl Iterator<Item = (usize, Way)>) -> Option<Sag> {
        let share = |w: &Way| w.mm / self.norms.sag_limit_mm(w.span);
        ways.filter(|(_, w)| w.mm > 0.0)
            .max_by(|a, b| share(&a.1).total_cmp(&share(&b.1)))
            .map(|(joint, w)| {
                let [x, y, _] = self.parts.house.scheme.joints[joint];
                Sag {
                    mm: tenth(w.mm),
                    span_mm: near(w.span, 1.0),
                    limit_mm: tenth(self.norms.sag_limit_mm(w.span)),
                    at: Xy(Mm(x.round() as i64), Mm(y.round() as i64)),
                    combination: self.cases.ends.ids.get(w.under).cloned(),
                }
            })
    }

    /// A beam between its ends; an end nothing holds hangs from the other.
    fn beam(&self, run: &Run) -> Option<Sag> {
        let line: Line = run
            .at
            .iter()
            .copied()
            .zip(run.joints.iter().copied())
            .collect();
        let last = line.len() - 1;
        let held = |i: &usize| {
            let joint = line[*i].1;
            let others = self.parts.house.runs.iter();
            others
                .filter(|o| o.id != run.id && o.joints.contains(&joint))
                .any(|o| !o.carries_on(run))
        };
        let mut supports: Vec<usize> = [0, last].into_iter().filter(held).collect();
        if supports.is_empty() {
            supports = vec![0, last];
        }
        self.worst(self.along(&line, &supports).into_iter())
    }

    /// A slab along the lines that cut it, between the beams and columns they cross.
    fn slab(&self, f: &Field, supports: &BTreeSet<usize>) -> Option<Sag> {
        let mut best: HashMap<usize, Way> = HashMap::new();
        for line in self.lines(f) {
            let on: Vec<usize> = (0..line.len())
                .filter(|i| supports.contains(&line[*i].1))
                .collect();
            for (joint, way) in self.along(&line, &on) {
                let to = best.entry(joint).or_insert(way);
                if way < *to {
                    *to = way;
                }
            }
        }
        // By joints, so that the answer does not depend on the order of the map.
        let ways: BTreeMap<usize, Way> = best.into_iter().collect();
        self.worst(ways.into_iter())
    }

    /// The lines across a field along X, then along Y, each as long as its plates go on.
    fn lines(&self, f: &Field) -> Vec<Line> {
        let at = f.corners(self.parts.house);
        // The sides of the plates: from which corner, along X or not.
        let mut sides: BTreeSet<(bool, usize, usize)> = BTreeSet::new();
        for &(i, j) in f.plates.keys() {
            sides.extend([
                (true, j, i),
                (true, j + 1, i),
                (false, i, j),
                (false, i + 1, j),
            ]);
        }
        let point = |along_x: bool, line: usize, k: usize| -> (f64, usize) {
            let (i, j) = if along_x { (k, line) } else { (line, k) };
            (if along_x { f.xs[i] } else { f.ys[j] }, at[&(i, j)])
        };
        let mut out: Vec<Line> = Vec::new();
        let mut last = None;
        for &(along_x, line, k) in sides.iter().rev() {
            if last != Some((along_x, line, k + 1)) {
                out.push(vec![point(along_x, line, k + 1)]);
            }
            if let Some(l) = out.last_mut() {
                l.push(point(along_x, line, k));
            }
            last = Some((along_x, line, k));
        }
        // From the least place on.
        out.iter_mut().for_each(|l| l.reverse());
        out
    }
}

impl Field {
    /// The joints at the corners of its plates, by the numbers of the lines.
    fn corners(&self, house: &House) -> BTreeMap<(usize, usize), usize> {
        let mut at = BTreeMap::new();
        for (&(i, j), plate) in &self.plates {
            let joints = house.scheme.plates[*plate].joints;
            let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            at.extend(corners.into_iter().zip(joints));
        }
        at
    }
}

impl Run {
    /// Whether it is a beam in line with `other`: one that ends where the other does holds it
    /// no more than itself.
    fn carries_on(&self, other: &Run) -> bool {
        match (self.kind, other.kind) {
            (RunKind::Beam { along_x: a, .. }, RunKind::Beam { along_x: b, .. }) => a == b,
            _ => false,
        }
    }
}

/// Forces up or down with what they turn about the axes of the plan.
#[derive(Clone, Copy, Debug, Default)]
struct Weight {
    kn: f64,
    /// Times their places along X and along Y, kN·mm.
    turns: [f64; 2],
}

impl Weight {
    /// A force along X, along Y and up at a place.
    fn push(&mut self, [fx, fy, up]: [f64; 3], [x, y, z]: [f64; 3]) {
        self.kn += up;
        self.turns[0] += up * x - fx * z;
        self.turns[1] += up * y - fy * z;
    }

    /// How far the middles of the two are from each other, mm. Nothing has no middle.
    fn apart(&self, other: &Weight) -> f64 {
        if self.kn.abs() < 1.0 || other.kn.abs() < 1.0 {
            return 0.0;
        }
        let d = [0, 1].map(|k| self.turns[k] / self.kn - other.turns[k] / other.kn);
        (d[0] * d[0] + d[1] * d[1]).sqrt()
    }
}

/// What lies on the house in a load case, from the model and not from the scheme.
fn lying(p: &Project, case: &LoadCase) -> Weight {
    let line = |id: &GrdId| {
        p.grid
            .iter()
            .find(|g| &g.id == id)
            .map(|g| g.pos_mm.0 as f64)
    };
    let on_column = |id: &str| {
        let c = p.structure.columns.iter().find(|c| c.id.as_str() == id)?;
        Some([line(&c.node.x)?, line(&c.node.y)?])
    };
    let mut out = Weight::default();
    for l in &case.loads {
        let [x, y] = (l.middle().or_else(|| on_column(l.on()))).unwrap_or_default();
        out.push([0.0, 0.0, l.kn()], [x, y, 0.0]);
    }
    out
}

/// The analysis of a project under its loads.
pub fn analyse(p: &Project, norms: &dyn NormPackage) -> Result<Analysis, Unfit> {
    analyse_cut(p, norms, 1)
}

/// The same with each rectangle of its slabs cut once more, into `cut` by `cut`: how far the
/// numbers go then says how well the mesh describes the house.
pub fn analyse_cut(p: &Project, norms: &dyn NormPackage, cut: usize) -> Result<Analysis, Unfit> {
    analysed(p, norms, cut, false).map(|a| a.0)
}

/// The same, and its scheme for another program to calculate it again.
pub fn analyse_twice(p: &Project, norms: &dyn NormPackage) -> Result<(Analysis, Decks), Unfit> {
    analysed(p, norms, 1, true)
}

fn analysed(
    p: &Project,
    norms: &dyn NormPackage,
    cut: usize,
    decks: bool,
) -> Result<(Analysis, Decks), Unfit> {
    let stiff = norms.analysis();
    // The sags first, and nothing of their scheme is kept: one of the two is large enough.
    let (mut sags, moves) = {
        let house = House::new(p, norms, &stiff.sags, cut)?;
        let (parts, cases) = (&Parts::new(&house)?, &Cases::new(p, norms, &house)?);
        let sags = Sags {
            parts,
            cases,
            norms,
        };
        (sags.all(), parts.moves(cases))
    };
    let house = House::new(p, norms, &stiff.forces, cut)?;
    let parts = Parts::new(&house)?;
    let cases = Cases::new(p, norms, &house)?;
    let met = Met::new(&house);

    let mut bars = Vec::new();
    let (mut columns, mut beams) = (Vec::new(), Vec::new());
    for run in &house.runs {
        let along = Along::new(&parts, &cases, run, &met);
        bars.push(along.file(run, &met, &moves));
        let shear = along.largest(&cases, VY).max(along.largest(&cases, VZ));
        match run.kind {
            RunKind::Column => {
                let ids = p.structure.columns.iter().map(|c| &c.id);
                let Some(id) = ids.into_iter().find(|id| id.as_str() == run.id) else {
                    continue;
                };
                let foot = along.values.first().map_or(0.0, |v| -cases.plain(&v[N]).1);
                let press = along.values.iter().map(|v| -cases.strength(&v[N]).1);
                columns.push(ColumnResult {
                    id: id.clone(),
                    foot_kn: fine(foot),
                    press_kn: fine(press.fold(0.0, f64::max)),
                    along_x_knm: fine(along.largest(&cases, MZ)),
                    along_y_knm: fine(along.largest(&cases, MY)),
                    shear_kn: fine(shear),
                });
            }
            RunKind::Beam { .. } => {
                let (mut bottom, mut top) = (0.0f64, [0.0f64; 2]);
                for (at, (hi, lo)) in along.design(&cases, MY) {
                    bottom = bottom.max(hi);
                    let end = usize::from(at > run.length() / 2.0);
                    top[end] = top[end].max(-lo);
                }
                beams.push(BeamResult {
                    id: run.id.clone(),
                    length_mm: tenth(run.length()),
                    bottom_knm: fine(bottom),
                    top_knm: top.map(fine),
                    shear_kn: fine(shear),
                    twist_knm: fine(along.largest(&cases, T)),
                    sag: sags.remove(&run.id),
                });
            }
        }
    }

    let mut slabs = Vec::new();
    let mut slab_files = Vec::new();
    for f in &house.fields {
        let corners = f.corners(&house);
        let mut file = SlabForces {
            id: f.id.clone(),
            x_mm: f.xs.iter().map(|v| tenth(*v)).collect(),
            y_mm: f.ys.iter().map(|v| tenth(*v)).collect(),
            cells: f.plates.keys().map(|c| [c.0 as u32, c.1 as u32]).collect(),
            x: vec![Vec::new(); cases.rows.len()],
            y: vec![Vec::new(); cases.rows.len()],
            xy: vec![Vec::new(); cases.rows.len()],
            corners: corners.keys().map(|c| [c.0 as u32, c.1 as u32]).collect(),
            moved: moves.of(
                &corners.values().copied().collect::<Vec<_>>(),
                cases.rows.len(),
            ),
            over: Vec::new(),
            faces: SlabFaces::default(),
        };
        let spots = met.spots(&house, f);
        let (mut bottom, mut top) = ([0.0f64; 2], [0.0f64; 2]);
        // The rows of the three moments at a place; those that count go into the largest.
        let mut at = |plate: usize, [x, y]: [f64; 2], counts: bool| -> [Vec<Real>; 3] {
            let solved = parts.solved.iter();
            let by_part: Vec<[f64; 3]> = solved
                .map(|s| parts.structure.moments(s, plate, x, y))
                .collect();
            [0, 1, 2].map(|k| {
                let rows = cases.rows(by_part.iter().map(|m| m[k] / 1e3));
                if k < 2 && counts {
                    let (hi, lo) = cases.strength(&rows);
                    bottom[k] = bottom[k].max(hi);
                    top[k] = top[k].max(-lo);
                }
                rows.into_iter().map(fine).collect()
            })
        };
        // A slab all over its beams has no other place to look at.
        let all_over = spots.over.len() == f.plates.len() && spots.faces.is_empty();
        let put = |to: [&mut Vec<Vec<Real>>; 3], values: [Vec<Real>; 3]| {
            for (to, values) in to.into_iter().zip(values) {
                to.iter_mut().zip(values).for_each(|(to, v)| to.push(v));
            }
        };
        for (n, plate) in f.plates.values().enumerate() {
            let counts = all_over || spots.over.binary_search(&n).is_err();
            let values = at(*plate, [0.0; 2], counts);
            put([&mut file.x, &mut file.y, &mut file.xy], values);
        }
        let none = || vec![Vec::new(); cases.rows.len()];
        let faces = &mut file.faces;
        (faces.x, faces.y, faces.xy) = (none(), none(), none());
        for spot in &spots.faces {
            faces.at.push(spot.at.map(tenth));
            let values = at(spot.plate, spot.own, true);
            put([&mut faces.x, &mut faces.y, &mut faces.xy], values);
        }
        file.over = spots.over.iter().map(|n| *n as u32).collect();
        let ways = |v: [f64; 2]| Ways {
            x: fine(v[0]),
            y: fine(v[1]),
        };
        slabs.push(SlabResult {
            id: f.id.clone(),
            bottom_knm_m: ways(bottom),
            top_knm_m: ways(top),
            sag: sags.remove(&f.id),
        });
        slab_files.push(file);
    }

    let mut piles = Vec::new();
    let mut pile_files = Vec::new();
    let mut back = vec![Weight::default(); p.loads.cases.len()];
    for (i, (pile, spring)) in house.piles.iter().zip(&house.scheme.springs).enumerate() {
        let press: Vec<[f64; 3]> = parts
            .solved
            .iter()
            .map(|s| parts.structure.press(s, i).map(|n| n / 1e3))
            .collect();
        let of_model = p.structure.piles.iter().find(|q| q.id == *pile);
        let head = of_model.map_or([0.0; 3], |q| {
            [q.x_mm.0, q.y_mm.0, q.head_z_mm.0].map(|v| v as f64)
        });
        for (part, v) in house.parts.iter().zip(&press) {
            back[part.case].push(*v, head);
        }
        let [x, y, up] = [0, 1, 2].map(|k| cases.rows(press.iter().map(|v| v[k])));
        let (kn, least) = cases.plain(&up);
        let side = [&x, &y].map(|rows| {
            let (hi, lo) = cases.plain(rows);
            hi.max(-lo)
        });
        piles.push(PileResult {
            id: pile.clone(),
            kn: fine(kn),
            least_kn: fine(least),
            allow_kn: of_model.and_then(|q| q.allow_kn),
            design_kn: fine(cases.strength(&up).0),
            side_kn: fine((side[0] * side[0] + side[1] * side[1]).sqrt()),
            settles_mm: tenth(kn * 1e3 / spring.k[2]),
        });
        let file = |rows: Vec<f64>| rows.into_iter().map(fine).collect();
        pile_files.push(PileForces {
            id: pile.clone(),
            x: file(x),
            y: file(y),
            up: file(up),
        });
    }

    let balance = p.loads.cases.iter().zip(&back).map(|(c, back)| {
        let lies = lying(p, c);
        Balance {
            case: c.id.clone(),
            loads_kn: fine(lies.kn),
            piles_kn: fine(back.kn),
            apart_mm: tenth(lies.apart(back)),
        }
    });
    let forces = Forces {
        format: FORCES_FORMAT.to_string(),
        version: VERSION,
        rows: cases.rows.clone(),
        bars,
        slabs: slab_files,
        piles: pile_files,
    };
    let broken = |e: serde_json::Error| Unfit::Broken(e.to_string());
    let forces_json = serde_json::to_string(&forces).map_err(broken)?;
    let scheme_hash = scheme_hash(p, norms.hash()).map_err(broken)?;
    let rule = norms.vibration();
    let swaying = Swaying::new(&house, &parts.structure, p, rule)?;
    let modal = swaying.file(&house.scheme.joints, rule, &scheme_hash);
    let modal_json = to_canonical(&modal).map_err(broken)?;
    let results = Results {
        format: RESULTS_FORMAT.to_string(),
        version: VERSION,
        solver: SOLVER,
        scheme_hash,
        forces_sha256: sha256_hex(forces_json.as_bytes()),
        modal_sha256: Some(sha256_hex(modal_json.as_bytes())),
        scheme: SchemeSize {
            joints: house.scheme.joints.len() as u64,
            bars: house.scheme.bars.len() as u64,
            plates: house.scheme.plates.len() as u64,
            unknowns: parts.structure.unknowns() as u64,
        },
        balance: balance.collect(),
        summary: Summary {
            sways: modal.sways(),
            ..summary(&piles, &columns, &beams, &slabs)
        },
        piles,
        columns,
        beams,
        slabs,
    };
    let decks = match decks {
        true => Decks {
            loads: second::deck(&house, &parts.structure, &parts.solved),
            sways: second::pushed(&house, &swaying),
        },
        false => Decks::default(),
    };
    let analysis = Analysis {
        results,
        forces,
        forces_json,
        modal,
        modal_json,
    };
    Ok((analysis, decks))
}

fn summary(
    piles: &[PileResult],
    columns: &[ColumnResult],
    beams: &[BeamResult],
    slabs: &[SlabResult],
) -> Summary {
    let tonnes = |kn: Real| tenth(kn.0 / G);
    let used = |q: &PileResult| q.allow_kn.map(|a| q.kn.0 / a.0);
    let rank = |q: &PileResult| (used(q).unwrap_or(0.0), q.kn.0);
    let most = |a: &&PileResult, b: &&PileResult| {
        let (a, b) = (rank(a), rank(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    };
    let settles = |pick: fn(f64, f64) -> f64| {
        let all = piles.iter().map(|q| q.settles_mm.0);
        Real(all.reduce(pick).unwrap_or(0.0))
    };
    let names = |wrong: &dyn Fn(&PileResult) -> bool| {
        let found = piles.iter().filter(|q| wrong(q));
        found.map(|q| q.id.clone()).collect()
    };
    let share = |s: &Sag| s.mm.0 / s.limit_mm.0;
    let sag = |all: &mut dyn Iterator<Item = (&String, &Option<Sag>)>| {
        all.filter_map(|(id, s)| Some((id, s.as_ref()?)))
            .max_by(|a, b| share(a.1).total_cmp(&share(b.1)))
            .map(|(id, s)| SagSaid {
                id: id.clone(),
                sag: s.clone(),
            })
    };
    Summary {
        piles: piles.len() as u64,
        pile: piles.iter().max_by(most).map(|q| PileSaid {
            id: q.id.clone(),
            t: tonnes(q.kn),
            allow_t: q.allow_kn.map(tonnes),
            used_pct: used(q).map(|v| near(v * 100.0, 1.0)),
        }),
        over: names(&|q| q.allow_kn.is_some_and(|a| q.kn.0 > a.0)),
        pulled: names(&|q| q.least_kn.0 < 0.0),
        settles: Settles {
            least_mm: settles(f64::min),
            most_mm: settles(f64::max),
        },
        column: columns
            .iter()
            .max_by(|a, b| a.foot_kn.0.total_cmp(&b.foot_kn.0))
            .map(|c| ColumnSaid {
                id: c.id.clone(),
                t: tonnes(c.foot_kn),
            }),
        slab: sag(&mut slabs.iter().map(|s| (&s.id, &s.sag))),
        beam: sag(&mut beams.iter().map(|b| (&b.id, &b.sag))),
        sways: None,
    }
}
