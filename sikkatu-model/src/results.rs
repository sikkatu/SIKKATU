// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the analysis of a house gives (PR 4.4), in the directory of its run,
//! `runs/solve-<hash>/`:
//!
//! * `results.json`: what a person, the checks and the design read: the piles, the largest
//!   forces in each part of the frame under the combinations of loads, how far floors and
//!   beams sag;
//! * `forces.json`: the forces in every section of every bar and slab by load cases, for the
//!   design and for a program that draws them;
//! * `modal.json`: how the house sways by itself ([`crate::modal`], PR 6.1).
//!
//! The analysis is linear, so a combination of loads is the sum of the cases times its
//! factors. People, and those who mend a roof, may be on some slabs and not on others: such
//! a case has two rows, the most and the least any such choice gives.
//!
//! The numbers are the same to the last digit on every machine.
//!
//! Where another program for such work is at hand, it calculates the house again (PR 4.5):
//!
//! * `second.json`: what it found beside ours ([`Second`]). It is no part of the name of the run:
//!   a machine without that program gives the same run.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::canonical::content_hash;
use crate::ids::*;
use crate::model::Project;
use crate::units::{Real, Xy};

/// The names of the files in the directory of a run.
pub const RESULTS: &str = "results.json";
pub const FORCES: &str = "forces.json";
pub const SECOND: &str = "second.json";
/// What the name of a run of the analysis begins with.
pub const RUN_PREFIX: &str = "solve-";
/// The values of `format`.
pub const RESULTS_FORMAT: &str = "sikkatu-results";
pub const FORCES_FORMAT: &str = "sikkatu-forces";
pub const SECOND_FORMAT: &str = "sikkatu-second";
/// The version of the files.
pub const VERSION: u32 = 1;
/// The version of the analysis itself: raised when the program begins to give other numbers
/// for the same house. 2: the largest forces of a part are those between the faces of what
/// holds it (PR 4.6). 3: how the house sways by itself (PR 6.1).
pub const SOLVER: u32 = 3;

/// `results.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Results {
    /// Always `sikkatu-results`.
    pub format: String,
    pub version: u32,
    /// The version of the analysis that made it.
    pub solver: u32,
    /// The hash of all the analysis reads of the project ([`scheme_hash`]).
    pub scheme_hash: Sha256Hex,
    /// Of the bytes of `forces.json`.
    pub forces_sha256: Sha256Hex,
    /// Of the bytes of `modal.json`. Not in an analysis before version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal_sha256: Option<Sha256Hex>,
    pub scheme: SchemeSize,
    pub balance: Vec<Balance>,
    pub summary: Summary,
    pub piles: Vec<PileResult>,
    pub columns: Vec<ColumnResult>,
    pub beams: Vec<BeamResult>,
    pub slabs: Vec<SlabResult>,
}

/// What the house became for the analysis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SchemeSize {
    pub joints: u64,
    pub bars: u64,
    pub plates: u64,
    pub unknowns: u64,
}

/// Of a load case: what lies on the house and what its piles give back, kN, and how far the
/// middles of the two are from each other on the plan: a load of the right size in a wrong place
/// shows in the second (PR 4.6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Balance {
    pub case: LcId,
    pub loads_kn: Real,
    pub piles_kn: Real,
    /// Not in an analysis of version 1.
    #[serde(default)]
    pub apart_mm: Real,
}

/// The few numbers to say first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Summary {
    /// The number of piles.
    pub piles: u64,
    /// The pile nearest to what it may carry; the most loaded one where nobody has reckoned
    /// that.
    pub pile: Option<PileSaid>,
    /// Piles that carry more than they may, and those that are pulled up.
    pub over: Vec<PilId>,
    pub pulled: Vec<PilId>,
    pub settles: Settles,
    /// The column that brings the most down.
    pub column: Option<ColumnSaid>,
    /// The slab and the beam that sag the most for their spans.
    pub slab: Option<SagSaid>,
    pub beam: Option<SagSaid>,
    /// How the house sways by itself. Not in an analysis before version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sways: Option<Sways>,
}

/// The modes that move the most of the house along X, along Y and round its middle (PR 6.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sways {
    pub x: Sway,
    pub y: Sway,
    pub twist: Sway,
    /// One of the two slowest modes turns the house more than it shifts it: its columns hold its
    /// ends more weakly than its middle.
    pub twists_first: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sway {
    /// The number of the mode in `modal.json`.
    pub mode: u32,
    /// To and fro once, s. A real house is several times faster: its walls hold it too.
    pub period_s: Real,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PileSaid {
    pub id: PilId,
    /// Under all the loads without factors, tonnes.
    pub t: Real,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_t: Option<Real>,
    /// The first of the second, %.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_pct: Option<Real>,
}

/// How far the heads of the piles go down under all the loads without factors, mm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Settles {
    pub least_mm: Real,
    pub most_mm: Real,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnSaid {
    pub id: ColId,
    /// At its foot under all the loads without factors, tonnes.
    pub t: Real,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SagSaid {
    pub id: String,
    #[serde(flatten)]
    pub sag: Sag,
}

/// How far a part sags between its supports, or its free end below its support, under what
/// acts long: an estimate for concrete with cracks, before its reinforcement is known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Sag {
    pub mm: Real,
    /// Between the supports; twice the length of a cantilever.
    pub span_mm: Real,
    /// What the norms allow over that span where it shows.
    pub limit_mm: Real,
    /// Where on the plan. Not in an analysis of version 1.
    #[serde(default)]
    pub at: Xy,
    /// The combination of what acts long that makes it so large, with people only where they
    /// make it larger (PR 4.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combination: Option<CmbId>,
}

/// A pile. All loads together without factors, but for `design_kn`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PileResult {
    pub id: PilId,
    /// The most and the least it can carry down, kN; below zero it is pulled up.
    pub kn: Real,
    pub least_kn: Real,
    /// What it may carry, of the project the analysis was made for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_kn: Option<Real>,
    /// The most under the combinations for strength.
    pub design_kn: Real,
    /// The most to the side.
    pub side_kn: Real,
    pub settles_mm: Real,
}

/// A column: the largest forces along it under the combinations for strength, those that bend
/// it between the faces of the beams.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnResult {
    pub id: ColId,
    /// At its foot under all the loads without factors.
    pub foot_kn: Real,
    /// The most it is pressed with.
    pub press_kn: Real,
    /// Bent along X and along Y of the plan.
    pub along_x_knm: Real,
    pub along_y_knm: Real,
    pub shear_kn: Real,
}

/// A beam of a floor or a roof, or a grade beam (`ftg-`): the largest forces along it under
/// the combinations for strength, between the faces of the columns or the beams that hold it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BeamResult {
    pub id: String,
    pub length_mm: Real,
    /// The moment that stretches its bottom.
    pub bottom_knm: Real,
    /// The moments that stretch its top at its two ends, the one of `a` first.
    pub top_knm: [Real; 2],
    pub shear_kn: Real,
    pub twist_knm: Real,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sag: Option<Sag>,
}

/// A slab or a raft (`ftg-`): the largest moments per metre of width under the combinations
/// for strength, in the middles of its rectangles and at the faces of the beams, columns and
/// piles it meets, not over them. `x` is what bars along X take.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SlabResult {
    pub id: String,
    /// Those that stretch its bottom and its top.
    pub bottom_knm_m: Ways,
    pub top_knm_m: Ways,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sag: Option<Sag>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Ways {
    pub x: Real,
    pub y: Real,
}

/// `forces.json`. Loads without factors; every list by cases has a row for each of `rows`.
///
/// How far the joints move (`moved`, PR 4.6) is of the scheme for sags, its concrete with
/// cracks; the forces are of the scheme for forces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Forces {
    /// Always `sikkatu-forces`.
    pub format: String,
    pub version: u32,
    pub rows: Vec<Row>,
    pub bars: Vec<BarForces>,
    pub slabs: Vec<SlabForces>,
    pub piles: Vec<PileForces>,
}

/// What a row of the forces is of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Row {
    pub case: LcId,
    /// Of a case that may lie on some slabs only; without it the row is all of the case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<End>,
}

/// The two ends of what a case can give. All of the case is the sum of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Most,
    Least,
}

/// The forces along a column, a beam or a grade beam, kN and kN·m, by rows and then by the
/// places of `at_mm`. A force that jumps at a place has the place twice.
///
/// Between the places of `meets_mm` the jumps are those of the mesh: a slab hands its load
/// over joint by joint, and the middle of the two numbers is the force there.
///
/// Of a beam `n` is tension, `vz` and `my` act in its upright plane (`my` above zero
/// stretches its bottom), `vy` and `mz` in its level plane, `t` twists it. A column goes up:
/// its y is X of the plan and its z is Y; `mz` bends it along X, `my` along Y.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BarForces {
    pub id: String,
    /// From its start: the foot of a column, the end of a beam with the least x or y. Its
    /// joints and the ends of `free_mm`.
    pub at_mm: Vec<Real>,
    pub n: Vec<Vec<Real>>,
    pub vy: Vec<Vec<Real>>,
    pub vz: Vec<Vec<Real>>,
    pub t: Vec<Vec<Real>>,
    pub my: Vec<Vec<Real>>,
    pub mz: Vec<Vec<Real>>,
    /// The places where other bars meet it or a pile stands under it.
    pub meets_mm: Vec<Real>,
    /// Its parts between the faces of what holds it: of a beam all but what is inside a column
    /// or the beam that carries it, of a column all but what is inside the beams. There its
    /// reinforcement is chosen, and there the numbers do not depend on how fine the slabs are
    /// cut (PR 4.6).
    pub free_mm: Vec<[Real; 2]>,
    /// Its joints, and how far each moves, mm along X, along Y and up, by rows and then by
    /// joints.
    pub joints_mm: Vec<Real>,
    pub moved: Vec<Vec<[Real; 3]>>,
}

/// The places of a run whose forces count between `free`, its parts between the faces of what
/// holds it: each by two of `at` whose mean is the force there. A step of the mesh has two
/// numbers and is one place; where something meets the run (`jumps`) each side is a place of
/// its own, but not the side that is inside of what it meets.
pub fn between_faces(at: &[f64], jumps: &[bool], free: &[[f64; 2]]) -> Vec<(usize, usize)> {
    let some = |of: &dyn Fn(f64, f64) -> bool| free.iter().any(|[a, b]| of(*a, *b));
    let mut out = Vec::new();
    let mut i = 0;
    while i < at.len() {
        let x = at[i];
        let twice = at.get(i + 1) == Some(&x);
        if twice && jumps[i] {
            if some(&|a, b| a < x && x <= b) {
                out.push((i, i));
            }
            if some(&|a, b| a <= x && x < b) {
                out.push((i + 1, i + 1));
            }
        } else if some(&|a, b| a <= x && x <= b) {
            out.push((i, i + usize::from(twice)));
        }
        i += 1 + usize::from(twice);
    }
    out
}

impl BarForces {
    /// The places to read its forces at, all along it or only between the faces of what holds
    /// it, as of [`between_faces`].
    pub fn places(&self, all: bool) -> Vec<(usize, usize)> {
        let at: Vec<f64> = self.at_mm.iter().map(|v| v.0).collect();
        let jumps: Vec<bool> = self
            .at_mm
            .iter()
            .map(|v| self.meets_mm.contains(v))
            .collect();
        let free: Vec<[f64; 2]> = match all {
            true => vec![[f64::NEG_INFINITY, f64::INFINITY]],
            false => self.free_mm.iter().map(|f| [f[0].0, f[1].0]).collect(),
        };
        between_faces(&at, &jumps, &free)
    }

    /// How far a place has moved, by rows: on the line between the joints next to it.
    pub fn moved_at(&self, at: Real) -> Vec<[f64; 3]> {
        let joints = &self.joints_mm;
        let after = joints.iter().position(|j| j.0 >= at.0);
        let b = after.unwrap_or(joints.len().saturating_sub(1));
        let a = b.saturating_sub(usize::from(joints[b] != at));
        let far = match a == b {
            true => 0.0,
            false => (at.0 - joints[a].0) / (joints[b].0 - joints[a].0),
        };
        let between = |row: &Vec<[Real; 3]>| {
            [0, 1, 2].map(|k| row[a][k].0 + (row[b][k].0 - row[a][k].0) * far)
        };
        self.moved.iter().map(between).collect()
    }
}

/// The moments of a slab or a raft in the middles of its rectangles, kN·m per metre of
/// width, by rows and then by `cells`; above zero they stretch its bottom.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SlabForces {
    pub id: String,
    /// The lines that cut it, from the origin of the project.
    pub x_mm: Vec<Real>,
    pub y_mm: Vec<Real>,
    /// Of each rectangle the numbers of the lines at its lower sides.
    pub cells: Vec<[u32; 2]>,
    /// What bars along X take, what bars along Y take, and the twisting moment.
    pub x: Vec<Vec<Real>>,
    pub y: Vec<Vec<Real>>,
    pub xy: Vec<Vec<Real>>,
    /// The corners of the rectangles by the numbers of the lines, and how far each moves, as
    /// the joints of a bar.
    pub corners: Vec<[u32; 2]>,
    pub moved: Vec<Vec<[Real; 3]>>,
    /// The rectangles whose middle is over a beam, a column or a pile, by their places in
    /// `cells`: near a point that holds the slab its moments grow without an end, the finer it
    /// is cut the larger, and mean nothing (PR 4.6).
    pub over: Vec<u32>,
    pub faces: SlabFaces,
}

/// The moments of a slab at the faces of the beams, columns and piles it meets, as in its
/// rectangles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SlabFaces {
    /// Where on the plan, mm.
    pub at: Vec<[Real; 2]>,
    pub x: Vec<Vec<Real>>,
    pub y: Vec<Vec<Real>>,
    pub xy: Vec<Vec<Real>>,
}

/// What a pile presses with, kN, by rows: along X, along Y and up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PileForces {
    pub id: PilId,
    pub x: Vec<Real>,
    pub y: Vec<Real>,
    pub up: Vec<Real>,
}

/// `second.json`: the same house calculated once more by another program, with all its loads at
/// once and without factors, and how far the two are apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Second {
    /// Always `sikkatu-second`.
    pub format: String,
    pub version: u32,
    /// The program, and its version when it has said one: `suanPan 4.4.0`.
    pub program: String,
    /// Why it has given nothing to compare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<NoSecond>,
    pub compared: Vec<Compared>,
}

impl Second {
    /// Whether the two calculations agree; `None` when there is no second one.
    pub fn agrees(&self) -> Option<bool> {
        match self.failed {
            Some(_) => None,
            None => Some(self.compared.iter().all(Compared::agrees)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NoSecond {
    pub why: Why,
    /// In the words of the program or of the system, the limit it met, the file it has not
    /// written.
    pub detail: String,
}

/// Why another program has given no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// It could not be started.
    Start,
    /// It had not finished in the time it was given (`detail`: seconds).
    Time,
    /// It printed without end.
    Output,
    /// It ended with an error.
    Error,
    /// Some of its answers are not there (`detail`: the file).
    Answer,
}

/// One kind of numbers of both calculations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Compared {
    pub what: What,
    /// In how many places both were asked for it.
    pub places: u64,
    /// The largest of these numbers in the house, here.
    pub largest: Real,
    /// The largest difference, and the most that two kinds of finite elements may make.
    pub apart: Real,
    pub allowed: Real,
    /// The part of the house where it is, and both numbers there.
    pub at: String,
    pub ours: Real,
    pub theirs: Real,
}

impl Compared {
    pub fn agrees(&self) -> bool {
        self.apart.0 <= self.allowed.0
    }
}

/// What the numbers of two calculations are of.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// What a pile carries, kN.
    Pile,
    /// How far a place goes down, mm.
    Down,
    /// What presses or pulls a column or a beam, kN.
    Axial,
    /// What bends it, kN·m.
    Bend,
    /// What bends a slab, kN·m per metre of width.
    Slab,
    /// How far a column goes sideways when the house is pushed in its modes, mm (PR 6.1).
    Sway,
}

impl What {
    /// What both calculations of a house under its loads are asked for.
    pub const UNDER_LOADS: [What; 5] =
        [What::Pile, What::Down, What::Axial, What::Bend, What::Slab];
    pub const ALL: [What; 6] = [
        What::Pile,
        What::Down,
        What::Axial,
        What::Bend,
        What::Slab,
        What::Sway,
    ];
}

/// The hash of all the analysis reads of a project: the frame, the loads with their factors,
/// the grid, the levels, the materials and sections, the wells of the stairs and the data of
/// the norm package. Names, words and what the rest of the plan says leave it as it is.
pub fn scheme_hash(p: &Project, norms: &Sha256Hex) -> Result<Sha256Hex, serde_json::Error> {
    let cases: Vec<_> = p
        .loads
        .cases
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "nature": c.nature,
                "gamma_f": c.gamma_f,
                "long_share": c.long_share,
                "loads": c.loads,
            })
        })
        .collect();
    let st = &p.structure;
    let wells: Vec<_> = p
        .arch
        .stairs
        .iter()
        .filter(|s| st.slabs.iter().any(|q| q.holes.contains(&s.id)))
        .map(|s| json!({"id": s.id, "rect": s.rect}))
        .collect();
    let grid: Vec<_> = p
        .grid
        .iter()
        .map(|g| json!({"id": g.id, "dir": g.dir, "at": g.pos_mm}))
        .collect();
    let levels: Vec<_> = p
        .levels
        .iter()
        .map(|l| json!({"id": l.id, "at": l.elevation_mm, "h": l.height_mm}))
        .collect();
    let materials: Vec<_> = p
        .lib
        .materials
        .iter()
        .map(|m| json!({"id": m.id, "class": m.norm_class}))
        .collect();
    content_hash(&json!({
        "columns": st.columns,
        "beams": st.beams,
        "slabs": st.slabs,
        "footings": st.footings,
        "piles": st.piles,
        "grid": grid,
        "levels": levels,
        "materials": materials,
        "sections": p.lib.sections,
        "wells": wells,
        "cases": cases,
        "norms": norms,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A beam from a column to a column, with another beam on it at 3000: a step of the mesh at
    /// 1500, faces at 150 and 5850.
    fn beam() -> BarForces {
        let real = |v: &[f64]| v.iter().map(|v| Real(*v)).collect::<Vec<Real>>();
        let none = vec![vec![Real(0.0); 9]];
        BarForces {
            id: "bem-1".into(),
            at_mm: real(&[
                0.0, 150.0, 1500.0, 1500.0, 3000.0, 3000.0, 4500.0, 5850.0, 6000.0,
            ]),
            n: none.clone(),
            vy: none.clone(),
            vz: none.clone(),
            t: none.clone(),
            my: none.clone(),
            mz: none,
            meets_mm: real(&[0.0, 3000.0, 6000.0]),
            free_mm: vec![[Real(150.0), Real(5850.0)]],
            joints_mm: real(&[0.0, 1500.0, 3000.0, 4500.0, 6000.0]),
            moved: vec![[0.0, 1.0, 3.0, 2.0, 0.0]
                .map(|v| [Real(0.0), Real(0.0), Real(-v)])
                .to_vec()],
        }
    }

    #[test]
    fn a_step_of_the_mesh_is_one_place_and_a_jump_is_two() {
        let b = beam();
        let all = [
            (0, 0),
            (1, 1),
            (2, 3),
            (4, 4),
            (5, 5),
            (6, 6),
            (7, 7),
            (8, 8),
        ];
        assert_eq!(b.places(true), all);
        assert_eq!(b.places(false), all[1..7]);
        // Where a beam rests inside the face of another, only its free side counts.
        let at = [0.0, 1000.0, 1000.0, 2000.0];
        let free = [[1000.0, 2000.0]];
        let jumps = [true; 4];
        assert_eq!(between_faces(&at, &jumps, &free), [(2, 2), (3, 3)]);
    }

    #[test]
    fn a_face_moves_as_the_joints_beside_it() {
        let b = beam();
        let up = |at: f64| b.moved_at(Real(at))[0][2];
        assert_eq!(up(0.0), 0.0);
        assert_eq!(up(3000.0), -3.0);
        assert!((up(150.0) + 0.1).abs() < 1e-12);
        assert!((up(5850.0) + 0.2).abs() < 1e-12);
    }
}
