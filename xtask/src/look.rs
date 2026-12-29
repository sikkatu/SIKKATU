// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the analysis of a house is held to before it is believed (PR 4.6), read from the files of
//! a project that has gone the whole way (`cargo xtask chain`):
//!
//! * the piles give back what lies on the house, case by case, and where it lies;
//! * what each column brings down and each group of piles carries, beside the same loads
//!   counted by the lever, floor by floor, without any analysis (`sikkatu_struct::way_down`);
//! * what its columns and beams are reinforced with, how much of the strength is used and
//!   what the worst mistake on the site leaves (PR 5.2);
//! * what the rafters of its roof weigh and how much of their strength is used (PR 5.7);
//! * how much concrete and shuttering its release says it takes, and its schedules (PR 5.5);
//! * its drawings (PR 6.4);
//! * how fast it sways by itself, and what part of it the modes found move (PR 6.1);
//! * the same project taken the same way once more has the same files, byte for byte;
//! * with every rectangle of its slabs cut into four the numbers stay where they are.
//!
//! How the house is calculated by another program is the business of `cargo xtask
//! second-check`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sikkatu_model::design::{CapKind, Design, NetKind, DESIGN, DESIGN_PREFIX};
use sikkatu_model::modal::{Modal, MODAL};
use sikkatu_model::rafters::{RoofFrame, ROOF, ROOF_PREFIX};
use sikkatu_model::rebar::{Rebar, REBAR};
use sikkatu_model::results::{Balance, Forces, Results, SagSaid, SlabForces, RUN_PREFIX};
use sikkatu_model::{from_json_str, sha256_hex, Project, Real, Timestamp};
use sikkatu_norms::weights::G;
use sikkatu_solve::{analyse_cut, Analysis};
use sikkatu_struct::way_down;

/// What a house is reinforced with (PR 5.2).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bars {
    pub run: String,
    pub kg: f64,
    /// Of it in the slabs, the raft, the stairs and the floor on the ground.
    pub slabs_kg: f64,
    /// And in the caps of its piles.
    pub caps_kg: f64,
    pub hours: f64,
    pub diameters_mm: Vec<i64>,
    /// The nets of the slabs: a diameter at a step, and in how many places one more bar goes
    /// between every two.
    pub nets: String,
    /// The caps by how many piles they lie on: how many bars along the longer side and across
    /// it.
    pub caps: String,
    /// How far from its place any pile may stand, mm.
    pub off_mm: Option<i64>,
    /// How many kinds of columns there are.
    pub kinds: usize,
    /// How much of its strength the part most used uses.
    pub used: f64,
    /// How many times all the loads the weakest part still carries after the worst mistake.
    pub forgives: f64,
    /// Every bar (PR 5.3): how many there are of how many positions, how many are lapped, and
    /// how much of what is bought is left over, %.
    pub every: u64,
    pub positions: u32,
    pub laps: u64,
    pub left_pct: f64,
}

/// The frame of its roof (PR 5.7).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rafters {
    pub run: String,
    pub material: String,
    pub spacing_mm: i64,
    pub kg: f64,
    pub pieces: u32,
    /// How much of its strength the member or the joint most used needs.
    pub used: f64,
    /// How many sheets show it, and the hash of them all as they are on one and the same day.
    pub sheets: usize,
    pub drawn: String,
}

/// What it is made of (PR 5.5): the concrete and the shuttering by the manifest of its release, and
/// how many schedules there are with the hash of them all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Takes {
    pub concrete_m3: f64,
    pub order_m3: f64,
    pub forms_m2: f64,
    pub schedules: usize,
    pub written: String,
}

/// Its drawings (PR 6.4): how many sheets there are of the house itself, and the hash of them all with
/// the points it is set out by, whatever day it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sheets {
    pub sheets: usize,
    pub drawn: String,
}

/// How it sways by itself (PR 6.1).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Swings {
    /// To and fro once along X, along Y and round its middle, s.
    pub periods_s: [f64; 3],
    pub twists_first: bool,
    /// How many modes were taken, and what part of the house they move along X and along Y, %.
    pub modes: usize,
    pub moved_pct: [f64; 2],
}

/// What was found of a house.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// The analysis, and the first of the SHA-256 of the file a program draws it from.
    pub run: String,
    pub drawn: String,
    /// All that lies on the house, tonnes.
    pub weight_t: f64,
    pub piles: usize,
    pub unknowns: u64,
    /// Of what it may carry the pile nearest to that does, %.
    pub pile_pct: Option<f64>,
    pub settles_mm: [f64; 2],
    /// Of the slab and of the beam that sag the most: how far, and how far they may.
    pub slab_mm: Option<[f64; 2]>,
    pub beam_mm: Option<[f64; 2]>,
    pub swings: Swings,
    /// The largest difference between the loads of a case and the answer of the piles, % of
    /// the loads, and between the middles of the two, mm.
    pub balance_pct: f64,
    pub apart_mm: f64,
    /// By the analysis for one by the lever, the least and the largest: at the feet of the
    /// columns, and in the groups of piles.
    pub columns: Beside,
    pub groups: Beside,
    pub bars: Bars,
    /// None under a flat roof.
    pub rafters: Option<Rafters>,
    pub takes: Takes,
    pub sheets: Sheets,
    /// The files that are not the same when the house goes the same way once more.
    pub unlike: Vec<String>,
    pub finer: Finer,
}

/// Numbers of two calculations beside each other: the least and the largest of the first for one
/// of the second, and of what.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Beside {
    pub least: (String, f64),
    pub most: (String, f64),
}

/// How far the largest numbers of a kind go when every rectangle of the slabs is cut into four,
/// % of the largest of the kind in the house.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Finer {
    /// What a pile carries.
    pub piles: f64,
    /// What bends columns and beams, and the shear of beams.
    pub bends: f64,
    pub shear: f64,
    /// What bends slabs and rafts, at the same places.
    pub slabs: f64,
    /// How long the house takes to sway to and fro, % of that.
    pub sways: f64,
}

impl Finer {
    /// What a mesh that is good enough leaves, %.
    pub const LIMITS: Finer = Finer {
        piles: 1.0,
        bends: 5.0,
        shear: 8.0,
        slabs: 8.0,
        sways: 1.0,
    };

    pub fn all(&self) -> [f64; 5] {
        [self.piles, self.bends, self.shear, self.slabs, self.sways]
    }
}

/// Those that carry less than this share of the mean say nothing of the way of the loads.
const LOADED: f64 = 0.3;

impl Beside {
    /// Of pairs of numbers by names, those far below the mean of the second left out.
    fn of(rows: &[(String, f64, f64)]) -> Beside {
        let mean = rows.iter().map(|r| r.2).sum::<f64>() / rows.len().max(1) as f64;
        let mut share: Vec<(String, f64)> = rows
            .iter()
            .filter(|r| r.2 > LOADED * mean)
            .map(|r| (r.0.clone(), r.1 / r.2))
            .collect();
        share.sort_by(|a, b| a.1.total_cmp(&b.1));
        match (share.first(), share.last()) {
            (Some(least), Some(most)) => Beside {
                least: least.clone(),
                most: most.clone(),
            },
            _ => Beside::default(),
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(path: PathBuf) -> Result<T, String> {
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The one run of a kind in the project at `p`.
fn run_of(p: &Path, kind: &str) -> Result<String, String> {
    let runs = fs::read_dir(p.join("runs")).map_err(|e| format!("runs: {e}"))?;
    let mut names = runs.flatten().map(|e| e.file_name().into_string());
    let found = names.find_map(|n| n.ok().filter(|n| n.starts_with(kind)));
    found.ok_or(format!("no run {kind}"))
}

/// The files of the analysis, of the bars, of the rafters and of the release under `p`, by
/// their paths.
fn made(p: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut out = BTreeMap::new();
    let runs = [RUN_PREFIX, DESIGN_PREFIX].map(|kind| run_of(p, kind));
    let [solve, design] = runs.map(|r| r.map(|r| format!("runs/{r}")));
    let roof = run_of(p, ROOF_PREFIX).ok().map(|r| format!("runs/{r}"));
    let dirs = [solve?, design?, "out".to_string()];
    for dir in dirs.into_iter().chain(roof) {
        for file in crate::walk_files(&p.join(&dir)) {
            let path = format!("{dir}/{}", file.display());
            let bytes = fs::read(p.join(&path)).map_err(|e| format!("{path}: {e}"))?;
            out.insert(path, bytes);
        }
    }
    Ok(out)
}

/// The house on one and the same day: that stands in the title blocks.
fn on_a_day(p: &Project) -> Result<Project, String> {
    let mut p = p.clone();
    p.meta.updated_at = Timestamp::parse("2026-01-01T00:00:00Z").map_err(|e| e.to_string())?;
    Ok(p)
}

/// How many files there are, and the hash of them all with their names.
fn hashed(all: &[(String, Vec<u8>)]) -> (usize, String) {
    let bytes = all
        .iter()
        .flat_map(|(name, b)| name.bytes().chain(b.iter().copied()));
    let bytes: Vec<u8> = bytes.collect();
    (all.len(), sha256_hex(&bytes).as_str()[..12].to_string())
}

/// The sheets that show the frame of a roof.
fn drawn(p: &Project, f: &RoofFrame) -> Result<(usize, String), String> {
    Ok(hashed(&sikkatu_docs::rafters::papers(&on_a_day(p)?, f)?))
}

/// The sheets of the house itself, with its points by the design `d`.
fn sheets(p: &Project, d: &Design) -> Result<Sheets, String> {
    let p = on_a_day(p)?;
    // The names in the file of the model are of this project alone.
    let mut all = sikkatu_docs::arch::papers(&p, &|id| id.to_string())?;
    let n = all.len();
    let points = sikkatu_docs::arch::points(&p, Some(d)).csv();
    all.push(("setout.csv".to_string(), points.into_bytes()));
    Ok(Sheets {
        sheets: n,
        drawn: hashed(&all).1,
    })
}

/// What the release of a house, its files `made`, says it is made of.
fn takes(made: &BTreeMap<String, Vec<u8>>) -> Result<Takes, String> {
    let of = |path: &str| made.get(path).map_or(&[][..], |b| b);
    let manifest: Value =
        serde_json::from_slice(of("out/manifest.json")).map_err(|e| e.to_string())?;
    let q = &manifest["quantities"];
    let number = |v: &Value| v.as_f64().ok_or("a manifest without quantities");
    let concrete = q["concrete"].as_array().into_iter().flatten();
    let order: Result<Vec<f64>, _> = concrete.map(|c| number(&c["order_m3"])).collect();
    let all = made
        .iter()
        .filter(|(path, _)| path.starts_with("out/schedules/"));
    let all: Vec<(&String, &Vec<u8>)> = all.collect();
    let bytes = all
        .iter()
        .flat_map(|(path, b)| path.bytes().chain(b.iter().copied()));
    Ok(Takes {
        concrete_m3: number(&q["concrete_m3"])?,
        order_m3: order?.iter().sum(),
        forms_m2: number(&q["formwork_m2"])?,
        schedules: all.len(),
        written: sha256_hex(&bytes.collect::<Vec<u8>>()).as_str()[..12].to_string(),
    })
}

/// Looks at the project at `p` and at the same one that went the same way `again`.
pub fn look(p: &Path, again: &Path) -> Result<Look, String> {
    let run = run_of(p, RUN_PREFIX)?;
    let text = fs::read_to_string(p.join("project.json")).map_err(|e| e.to_string())?;
    let model: Project = from_json_str(&text).map_err(|i| i.message)?;
    let dir = p.join("runs").join(&run);
    let results: Results = read(dir.join("results.json"))?;
    let forces: Forces = read(dir.join("forces.json"))?;
    let modal: Modal = read(dir.join(MODAL))?;
    let of_bars = run_of(p, DESIGN_PREFIX)?;
    let bars: Design = read(p.join("runs").join(&of_bars).join(DESIGN))?;
    let every: Rebar = read(p.join("runs").join(&of_bars).join(REBAR))?;
    let rafters = match run_of(p, ROOF_PREFIX) {
        Ok(run) => {
            let f: RoofFrame = read(p.join("runs").join(&run).join(ROOF))?;
            let (sheets, drawn) = drawn(&model, &f)?;
            Some(Rafters {
                sheets,
                drawn,
                run,
                material: format!("{:?}", f.material).to_lowercase(),
                spacing_mm: f.spacing_mm,
                kg: f.summary.kg,
                pieces: f.summary.pieces,
                used: f.summary.used,
            })
        }
        Err(_) => None,
    };
    let sheets = sheets(&model, &bars)?;
    let (first, second) = (made(p)?, made(again)?);
    let mut unlike: Vec<String> = first
        .iter()
        .filter(|(path, bytes)| second.get(*path) != Some(*bytes))
        .map(|(path, _)| path.clone())
        .collect();
    unlike.extend(second.into_keys().filter(|k| !first.contains_key(k)));
    let drawn = first.get("out/model.results.json");
    let drawn = drawn.map(|b| sha256_hex(b).as_str()[..12].to_string());

    // Snow that lies otherwise is the same snow: it stands in place of what is counted here.
    let cases = &model.loads.cases;
    let counts = |b: &&Balance| {
        let of = cases.iter().find(|c| c.id == b.case);
        of.is_some_and(|c| c.instead_of.is_none())
    };
    let counted = results.balance.iter().filter(counts);
    let kn: f64 = counted.map(|b| b.loads_kn.0).sum();
    let off =
        |b: &Balance| 100.0 * (b.piles_kn.0 - b.loads_kn.0).abs() / b.loads_kn.0.abs().max(1.0);
    let most = |v: &mut dyn Iterator<Item = f64>| v.fold(0.0, f64::max);
    let way = way_down(&model, &model.loads);
    let columns: Vec<(String, f64, f64)> = results
        .columns
        .iter()
        .map(|c| (c.id.to_string(), c.foot_kn.0, way.kn(c.id.as_str())))
        .collect();
    let mut groups: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for q in &results.piles {
        let pile = model.structure.piles.iter().find(|x| x.id == q.id);
        // The piles of one column stand together; of a raft some stand alone.
        let column = pile.and_then(|x| x.column.as_ref());
        let name = column.map_or(q.id.to_string(), |c| c.to_string());
        let to = groups.entry(name).or_default();
        *to = (to.0 + q.kn.0, to.1 + way.kn(q.id.as_str()));
    }
    let groups: Vec<_> = groups.into_iter().map(|(k, v)| (k, v.0, v.1)).collect();
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str()).ok_or("no norms")?;
    let cut = analyse_cut(&model, norms, 2).map_err(|e| format!("a finer mesh: {e:?}"))?;
    let s = &results.summary;
    let sag = |q: &Option<SagSaid>| q.as_ref().map(|q| [q.sag.mm.0, q.sag.limit_mm.0]);
    Ok(Look {
        drawn: drawn.unwrap_or_default(),
        weight_t: (kn / G * 10.0).round() / 10.0,
        piles: results.piles.len(),
        unknowns: results.scheme.unknowns,
        pile_pct: s.pile.as_ref().and_then(|q| q.used_pct).map(|v| v.0),
        settles_mm: [s.settles.least_mm.0, s.settles.most_mm.0],
        slab_mm: sag(&s.slab),
        beam_mm: sag(&s.beam),
        swings: Swings {
            periods_s: periods(&modal)?.map(|t| (t * 100.0).round() / 100.0),
            twists_first: s.sways.as_ref().is_some_and(|s| s.twists_first),
            modes: modal.modes.len(),
            moved_pct: [modal.moved_pct.x.0, modal.moved_pct.y.0],
        },
        balance_pct: most(&mut results.balance.iter().map(off)),
        apart_mm: most(&mut results.balance.iter().map(|b| b.apart_mm.0)),
        columns: Beside::of(&columns),
        groups: Beside::of(&groups),
        bars: Bars {
            run: of_bars,
            kg: bars.summary.kg.0,
            slabs_kg: bars.summary.slabs_kg.0,
            caps_kg: bars.summary.caps_kg.0,
            hours: bars.summary.hours.0,
            nets: nets(&bars),
            caps: caps(&bars),
            off_mm: bars.summary.piles_off_mm,
            diameters_mm: bars.steel.diameters_mm,
            kinds: bars.summary.columns.len(),
            used: bars.summary.most_used.map_or(0.0, |m| m.used.0),
            forgives: bars.summary.forgives.map_or(0.0, |w| w.carries.0),
            every: every.summary.bars,
            positions: every.summary.positions,
            laps: every.summary.laps,
            left_pct: every.summary.waste_pct.0,
        },
        rafters,
        takes: takes(&first)?,
        sheets,
        unlike,
        finer: Finer {
            sways: apart(periods(&modal)?, periods(&cut.modal)?),
            ..finer(&results, &forces, &cut)
        },
        run,
    })
}

/// How long a house takes to sway to and fro along X, along Y and round its middle, s.
fn periods(m: &Modal) -> Result<[f64; 3], String> {
    let s = m.sways().ok_or("no modes")?;
    let of = |n: u32| m.modes[n as usize - 1].period_s.0;
    Ok([&s.x, &s.y, &s.twist].map(|w| of(w.mode)))
}

/// The largest difference of two such numbers, % of the first.
fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    let pairs = a.iter().zip(&b);
    pairs.fold(0.0, |m, (a, b)| m.max(100.0 * (a - b).abs() / a))
}

/// The nets of a house in a word: `10@200+2`, with one of a raft `10@200 raft 12@200`.
fn nets(d: &Design) -> String {
    let of = |n: &NetKind| {
        let raft = if n.raft { "raft " } else { "" };
        let more = match n.more {
            0 => String::new(),
            m => format!("+{m}"),
        };
        format!("{raft}{}@{}{more}", n.d_mm, n.step_mm)
    };
    let all: Vec<String> = d.summary.nets.iter().map(of).collect();
    match all.is_empty() {
        true => "-".to_string(),
        false => all.join(" "),
    }
}

/// The caps of a house in a word, by the piles under one: `2:3x7d10 3:7x7d10`.
fn caps(d: &Design) -> String {
    let of = |k: &CapKind| format!("{}:{}x{}d{}", k.piles, k.n[0], k.n[1], k.d_mm);
    let mut all: Vec<String> = d.summary.caps.iter().map(of).collect();
    all.sort();
    all.dedup();
    match all.is_empty() {
        true => "-".to_string(),
        false => all.join(" "),
    }
}

/// Pairs of numbers of one kind.
#[derive(Default)]
struct Pairs(Vec<(f64, f64)>);

impl Pairs {
    fn put(&mut self, a: Real, b: Real) {
        self.0.push((a.0, b.0));
    }

    /// The largest difference, % of the largest of the first.
    fn pct(&self) -> f64 {
        let most = self.0.iter().fold(0.0f64, |m, p| m.max(p.0.abs()));
        let apart = self.0.iter().fold(0.0f64, |m, p| m.max((p.0 - p.1).abs()));
        100.0 * apart / most.max(1e-9)
    }
}

/// The first analysis beside the one on the finer mesh.
fn finer(r: &Results, f: &Forces, cut: &Analysis) -> Finer {
    let (q, g) = (&cut.results, &cut.forces);
    let [mut piles, mut bends, mut shear] = [(); 3].map(|()| Pairs::default());
    for (a, b) in r.piles.iter().zip(&q.piles) {
        piles.put(a.kn, b.kn);
    }
    for (a, b) in r.columns.iter().zip(&q.columns) {
        bends.put(a.along_x_knm, b.along_x_knm);
        bends.put(a.along_y_knm, b.along_y_knm);
    }
    for (a, b) in r.beams.iter().zip(&q.beams) {
        bends.put(a.bottom_knm, b.bottom_knm);
        bends.put(a.top_knm[0], b.top_knm[0]);
        bends.put(a.top_knm[1], b.top_knm[1]);
        shear.put(a.shear_kn, b.shear_kn);
    }
    // Floors and rafts apart: a raft bends far more than a floor.
    let slabs = |raft: bool| {
        let of = |s: &&SlabForces| s.id.starts_with("ftg-") == raft;
        let mut pairs = Pairs::default();
        for (a, b) in f.slabs.iter().zip(&g.slabs).filter(|(a, _)| of(a)) {
            in_four(a, b, &mut pairs);
        }
        pairs.pct()
    };
    Finer {
        piles: piles.pct(),
        bends: bends.pct(),
        shear: shear.pct(),
        slabs: slabs(false).max(slabs(true)),
        ..Finer::default()
    }
}

/// The moments of a slab under all the loads in the middle of each rectangle, and the mean of
/// those in the four it was cut into. What is over a beam, a column or a pile is left out.
fn in_four(a: &SlabForces, b: &SlabForces, to: &mut Pairs) {
    let at: BTreeMap<[u32; 2], usize> = b.cells.iter().copied().zip(0..).collect();
    let sum = |rows: &[Vec<Real>], i: usize| rows.iter().map(|r| r[i].0).sum::<f64>();
    for (n, [i, j]) in a.cells.iter().enumerate() {
        if a.over.binary_search(&(n as u32)).is_ok() {
            continue;
        }
        let four = [[0, 0], [1, 0], [0, 1], [1, 1]];
        let four: Vec<usize> = four
            .iter()
            .filter_map(|[k, l]| at.get(&[2 * i + k, 2 * j + l]).copied())
            .collect();
        for (one, cut) in [(&a.x, &b.x), (&a.y, &b.y)] {
            let mean = four.iter().map(|c| sum(cut, *c)).sum::<f64>() / four.len() as f64;
            to.put(Real(sum(one, n)), Real(mean));
        }
    }
}
