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

use sikkatu_model::results::{
    scheme_hash, Balance, BarForces, BeamResult, ColumnResult, ColumnSaid, End, Forces, PileForces,
    PileResult, PileSaid, Results, Row, Sag, SagSaid, SchemeSize, Settles, SlabForces, SlabResult,
    Summary, Ways, FORCES_FORMAT, RESULTS_FORMAT, SOLVER, VERSION,
};
use sikkatu_model::{sha256_hex, LoadNature, Project, Real};
use sikkatu_norms::weights::G;
use sikkatu_norms::{CaseSpec, Duration, LimitState, NormPackage};

use crate::deck::Deck;
use crate::house::{Field, House, Run, RunKind, Unfit};
use crate::second;
use crate::statics::{Solved, Structure};

/// The two files of a run.
pub struct Analysis {
    pub results: Results,
    pub forces: Forces,
    /// The bytes of `forces.json`, on one line: `results.json` has their hash.
    pub forces_json: String,
}

/// The factors of a combination by the cases of the project.
type Factors = Vec<f64>;

/// Numbers by load cases: how the parts a house is solved in make its rows, and the rows
/// its combinations.
struct Cases {
    rows: Vec<Row>,
    /// Of each part, the rows its gain and its loss go to.
    to: Vec<[usize; 2]>,
    /// Of each case, the rows of its most and its least.
    of: Vec<[usize; 2]>,
    permanent: Vec<bool>,
    strength: Vec<Factors>,
    long: Vec<Factors>,
}

impl Cases {
    fn new(p: &Project, norms: &dyn NormPackage, house: &House) -> Cases {
        let cases = &p.loads.cases;
        let split = |case: usize| house.parts.iter().any(|q| q.case == case && q.split);
        let (mut rows, mut of) = (Vec::new(), Vec::new());
        for (i, c) in cases.iter().enumerate() {
            let first = rows.len();
            let ends: &[Option<End>] = if split(i) {
                &[Some(End::Most), Some(End::Least)]
            } else {
                &[None]
            };
            rows.extend(ends.iter().map(|end| Row {
                case: c.id.clone(),
                end: *end,
            }));
            of.push([first, rows.len() - 1]);
        }
        let specs: Vec<CaseSpec> = cases.iter().map(CaseSpec::from).collect();
        let all = norms.combinations(&specs);
        let factors = |state: LimitState, long: bool| -> Vec<Factors> {
            let wanted = all
                .iter()
                .filter(|c| c.state == state && (!long || c.duration == Duration::Long));
            wanted
                .map(|c| {
                    let of = |id| c.terms.iter().find(|t| &t.0 == id).map_or(0.0, |t| t.1);
                    cases.iter().map(|q| of(&q.id)).collect()
                })
                .collect()
        };
        Cases {
            to: house.parts.iter().map(|q| of[q.case]).collect(),
            rows,
            of,
            permanent: cases
                .iter()
                .map(|c| c.nature == LoadNature::Permanent)
                .collect(),
            strength: factors(LimitState::Uls, false),
            long: factors(LimitState::Sls, true),
        }
    }

    /// The rows of a number given by parts.
    fn rows(&self, by_part: impl Iterator<Item = f64>) -> Vec<f64> {
        let mut out = vec![0.0; self.rows.len()];
        for (v, [most, least]) in by_part.zip(&self.to) {
            out[if v > 0.0 { *most } else { *least }] += v;
        }
        out
    }

    /// The most and the least under any of the combinations.
    fn ends(&self, of: &[Factors], rows: &[f64]) -> (f64, f64) {
        let mut out = (f64::NEG_INFINITY, f64::INFINITY);
        for factors in of {
            let end = |k: usize| -> f64 {
                let each = factors.iter().zip(&self.of);
                each.map(|(f, of)| f * rows[of[k]]).sum()
            };
            out = (out.0.max(end(0)), out.1.min(end(1)));
        }
        out
    }

    /// The same under all the loads without factors: what lies there always, and of the rest
    /// what makes the number larger, or smaller.
    fn plain(&self, rows: &[f64]) -> (f64, f64) {
        let mut out = (0.0, 0.0);
        for (always, [most, least]) in self.permanent.iter().zip(&self.of) {
            let (hi, lo) = (rows[*most], rows[*least]);
            out.0 += if *always { hi } else { hi.max(0.0) };
            out.1 += if *always { lo } else { lo.min(0.0) };
        }
        out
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
    at: Vec<f64>,
    /// By places, then by the parts of a section (`n vy vz t my mz`), then by rows; kN, kN·m.
    values: Vec<[Vec<f64>; 6]>,
}

impl Along {
    fn new(parts: &Parts, cases: &Cases, run: &Run) -> Along {
        let units = [1e3, 1e3, 1e3, 1e6, 1e6, 1e6];
        let here = |bar: usize, x: f64| -> [Vec<f64>; 6] {
            let by_part: Vec<[f64; 6]> = parts
                .solved
                .iter()
                .map(|s| parts.structure.section(s, bar, x).parts())
                .collect();
            std::array::from_fn(|k| cases.rows(by_part.iter().map(|v| v[k] / units[k])))
        };
        let mut out = Along {
            at: Vec::new(),
            values: Vec::new(),
        };
        for (i, w) in run.at.windows(2).enumerate() {
            let bar = run.first + i;
            let start = here(bar, 0.0);
            // The same on both sides of a joint is one place.
            let same = out.values.last().is_some_and(|last| {
                let pairs = last.iter().flatten().zip(start.iter().flatten());
                pairs.into_iter().all(|(a, b)| fine(*a) == fine(*b))
            });
            if !same {
                out.at.push(w[0]);
                out.values.push(start);
            }
            out.at.push(w[1]);
            out.values.push(here(bar, parts.structure.length(bar)));
        }
        out
    }

    /// The most and the least of a part of the section at each place under the combinations
    /// for strength.
    fn design<'s>(
        &'s self,
        cases: &'s Cases,
        part: usize,
    ) -> impl Iterator<Item = (f64, (f64, f64))> + 's {
        let ends = move |v: &[Vec<f64>; 6]| cases.ends(&cases.strength, &v[part]);
        self.at.iter().copied().zip(self.values.iter().map(ends))
    }

    /// The largest size of a part of the section.
    fn largest(&self, cases: &Cases, part: usize) -> f64 {
        self.design(cases, part)
            .fold(0.0, |m, (_, (hi, lo))| m.max(hi).max(-lo))
    }

    fn file(&self, id: &str) -> BarForces {
        let rows = self.values.first().map_or(0, |v| v[0].len());
        let part = |k: usize| -> Vec<Vec<Real>> {
            (0..rows)
                .map(|r| self.values.iter().map(|v| fine(v[k][r])).collect())
                .collect()
        };
        BarForces {
            id: id.to_string(),
            at_mm: self.at.iter().map(|v| tenth(*v)).collect(),
            n: part(0),
            vy: part(1),
            vz: part(2),
            t: part(3),
            my: part(4),
            mz: part(5),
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
        let way = |(i, out, span, mm): (usize, bool, f64, f64)| (line[i].1, Way { out, span, mm });
        points.into_iter().map(way).collect()
    }

    /// The most under what acts long.
    fn long(&self, by_part: impl Iterator<Item = f64>) -> f64 {
        let rows = self.cases.rows(by_part);
        self.cases.ends(&self.cases.long, &rows).0
    }

    /// The way that takes the largest share of its limit.
    fn worst(&self, ways: impl Iterator<Item = Way>) -> Option<Sag> {
        let share = |w: &Way| w.mm / self.norms.sag_limit_mm(w.span);
        ways.filter(|w| w.mm > 0.0)
            .max_by(|a, b| share(a).total_cmp(&share(b)))
            .map(|w| Sag {
                mm: tenth(w.mm),
                span_mm: near(w.span, 1.0),
                limit_mm: tenth(self.norms.sag_limit_mm(w.span)),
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
        let ways = self.along(&line, &supports);
        self.worst(ways.into_iter().map(|(_, w)| w))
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
        self.worst(ways.into_values())
    }

    /// The lines across a field along X, then along Y, each as long as its plates go on.
    fn lines(&self, f: &Field) -> Vec<Line> {
        let mut at: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        // The sides of the plates: from which corner, along X or not.
        let mut sides: BTreeSet<(bool, usize, usize)> = BTreeSet::new();
        for (&(i, j), plate) in &f.plates {
            let joints = self.parts.house.scheme.plates[*plate].joints;
            let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            at.extend(corners.into_iter().zip(joints));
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

/// The analysis of a project under its loads.
pub fn analyse(p: &Project, norms: &dyn NormPackage) -> Result<Analysis, Unfit> {
    analysed(p, norms, false).map(|a| a.0)
}

/// The same, and its scheme for another program to calculate it again.
pub fn analyse_twice(p: &Project, norms: &dyn NormPackage) -> Result<(Analysis, Deck), Unfit> {
    analysed(p, norms, true)
}

fn analysed(p: &Project, norms: &dyn NormPackage, deck: bool) -> Result<(Analysis, Deck), Unfit> {
    let stiff = norms.analysis();
    // The sags first, and nothing of their scheme is kept: one of the two is large enough.
    let mut sags = {
        let house = House::new(p, norms, &stiff.sags)?;
        let sags = Sags {
            parts: &Parts::new(&house)?,
            cases: &Cases::new(p, norms, &house),
            norms,
        };
        sags.all()
    };
    let house = House::new(p, norms, &stiff.forces)?;
    let parts = Parts::new(&house)?;
    let cases = Cases::new(p, norms, &house);

    let mut bars = Vec::new();
    let (mut columns, mut beams) = (Vec::new(), Vec::new());
    for run in &house.runs {
        let along = Along::new(&parts, &cases, run);
        bars.push(along.file(&run.id));
        let shear = along.largest(&cases, VY).max(along.largest(&cases, VZ));
        match run.kind {
            RunKind::Column => {
                let ids = p.structure.columns.iter().map(|c| &c.id);
                let Some(id) = ids.into_iter().find(|id| id.as_str() == run.id) else {
                    continue;
                };
                let foot = along.values.first().map_or(0.0, |v| -cases.plain(&v[N]).1);
                let press = along
                    .design(&cases, N)
                    .fold(0.0, |m: f64, (_, e)| m.max(-e.1));
                columns.push(ColumnResult {
                    id: id.clone(),
                    foot_kn: fine(foot),
                    press_kn: fine(press),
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
        let mut file = SlabForces {
            id: f.id.clone(),
            x_mm: f.xs.iter().map(|v| tenth(*v)).collect(),
            y_mm: f.ys.iter().map(|v| tenth(*v)).collect(),
            cells: f.plates.keys().map(|c| [c.0 as u32, c.1 as u32]).collect(),
            x: vec![Vec::new(); cases.rows.len()],
            y: vec![Vec::new(); cases.rows.len()],
            xy: vec![Vec::new(); cases.rows.len()],
        };
        let (mut bottom, mut top) = ([0.0f64; 2], [0.0f64; 2]);
        for plate in f.plates.values() {
            let by_part: Vec<[f64; 3]> = parts
                .solved
                .iter()
                .map(|s| parts.structure.moments(s, *plate, 0.0, 0.0))
                .collect();
            for (k, to) in [&mut file.x, &mut file.y, &mut file.xy]
                .into_iter()
                .enumerate()
            {
                let rows = cases.rows(by_part.iter().map(|m| m[k] / 1e3));
                if k < 2 {
                    let (hi, lo) = cases.ends(&cases.strength, &rows);
                    bottom[k] = bottom[k].max(hi);
                    top[k] = top[k].max(-lo);
                }
                for (to, v) in to.iter_mut().zip(&rows) {
                    to.push(fine(*v));
                }
            }
        }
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
    let mut back = vec![0.0; p.loads.cases.len()];
    for (i, (pile, spring)) in house.piles.iter().zip(&house.scheme.springs).enumerate() {
        let press: Vec<[f64; 3]> = parts
            .solved
            .iter()
            .map(|s| parts.structure.press(s, i).map(|n| n / 1e3))
            .collect();
        for (part, v) in house.parts.iter().zip(&press) {
            back[part.case] += v[2];
        }
        let [x, y, up] = [0, 1, 2].map(|k| cases.rows(press.iter().map(|v| v[k])));
        let (kn, least) = cases.plain(&up);
        let side = [&x, &y].map(|rows| {
            let (hi, lo) = cases.plain(rows);
            hi.max(-lo)
        });
        let of_model = p.structure.piles.iter().find(|q| q.id == *pile);
        piles.push(PileResult {
            id: pile.clone(),
            kn: fine(kn),
            least_kn: fine(least),
            allow_kn: of_model.and_then(|q| q.allow_kn),
            design_kn: fine(cases.ends(&cases.strength, &up).0),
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

    let balance = p.loads.cases.iter().zip(&back).map(|(c, back)| Balance {
        case: c.id.clone(),
        loads_kn: fine(c.loads.iter().map(|l| l.kn()).sum()),
        piles_kn: fine(*back),
    });
    let forces = Forces {
        format: FORCES_FORMAT.to_string(),
        version: VERSION,
        rows: cases.rows.clone(),
        bars,
        slabs: slab_files,
        piles: pile_files,
    };
    let forces_json = serde_json::to_string(&forces).map_err(|e| Unfit::Broken(e.to_string()))?;
    let results = Results {
        format: RESULTS_FORMAT.to_string(),
        version: VERSION,
        solver: SOLVER,
        scheme_hash: scheme_hash(p, norms.hash()).map_err(|e| Unfit::Broken(e.to_string()))?,
        forces_sha256: sha256_hex(forces_json.as_bytes()),
        scheme: SchemeSize {
            joints: house.scheme.joints.len() as u64,
            bars: house.scheme.bars.len() as u64,
            plates: house.scheme.plates.len() as u64,
            unknowns: parts.structure.unknowns() as u64,
        },
        balance: balance.collect(),
        summary: summary(&piles, &columns, &beams, &slabs),
        piles,
        columns,
        beams,
        slabs,
    };
    let deck = match deck {
        true => second::deck(&house, &parts.structure, &parts.solved),
        false => Deck::default(),
    };
    let analysis = Analysis {
        results,
        forces,
        forces_json,
    };
    Ok((analysis, deck))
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
    }
}
