// SPDX-License-Identifier: AGPL-3.0-or-later
//! The norms as data behind one trait (PR 4.1). What a code of practice says stands in
//! `data/norms/<package>/`, every number with its document, edition and clause; the rest
//! of the program asks [`NormPackage`] and names no clause of its own.
//!
//! * [`package`]: a package by its id (`meta.norm_package`); v1 has `sp-ru` ([`sp_ru`]);
//! * [`seismic`]: the seismicity of a site in the points of the package from the spectral
//!   accelerations of a national standard (`data/hazards/<country>/`);
//! * [`report`]: the capacity of a pile by the tables of the site investigation report.
//!
//! The thresholds the checks of a plan judge by are rules of their own
//! (`data/rules/<package>.json`, `sikkatu-verify`).

pub mod report;
pub mod seismic;
pub mod sp_ru;

use serde::{Deserialize, Serialize};
use sikkatu_model::{CmbId, LcId, MaterialKind, Project, RoomKind, Sha256Hex};

/// Where a number comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub doc: String,
    pub edition: String,
    pub clause: String,
}

/// Heavy concrete of a class, MPa: characteristic values (`_n`, also the design ones of
/// the serviceability states), design values of the ultimate states without the factors
/// of working conditions, the initial modulus, the creep coefficient by the humidity of
/// the air (above 75 %, 40 to 75 %, below 40 %).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Concrete {
    pub class: String,
    pub rb_n_mpa: f64,
    pub rbt_n_mpa: f64,
    pub rb_mpa: f64,
    pub rbt_mpa: f64,
    pub eb_mpa: f64,
    pub creep_humid: f64,
    pub creep_normal: f64,
    pub creep_dry: f64,
}

/// Reinforcement of a class, MPa: the characteristic strength, the design strength in
/// tension, in compression under a long and under only a short load, of the transverse
/// bars, and the modulus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rebar {
    pub class: String,
    pub rs_n_mpa: f64,
    pub rs_mpa: f64,
    pub rsc_long_mpa: f64,
    pub rsc_short_mpa: f64,
    pub rsw_mpa: f64,
    pub es_mpa: f64,
}

/// A uniform imposed load: its characteristic value, kPa.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AreaLoad {
    pub q_kpa: f64,
    pub source: Source,
}

/// How long a load case acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Nature {
    /// All the time: the weight.
    Permanent,
    /// For a short time, with a part that acts long (`long_share`).
    Short,
}

/// A load case the package knows: the factor of its loads and the part of it that acts
/// long (1 for a permanent one).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CaseSpec {
    pub id: LcId,
    pub nature: Nature,
    pub gamma_f: f64,
    pub long_share: f64,
    pub source: Source,
}

/// The limit state a combination is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LimitState {
    /// Strength and stability.
    #[serde(rename = "ULS")]
    Uls,
    /// Deflections and cracks.
    #[serde(rename = "SLS")]
    Sls,
}

/// A basic combination, or one with a special action (an earthquake, phase 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombinationKind {
    Basic,
    Special,
}

/// Every load of a combination, or only what acts long: concrete is weaker and creeps
/// under the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Duration {
    Full,
    Long,
}

/// One combination: the forces of the load cases times their factors, added up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Combination {
    pub id: CmbId,
    pub state: LimitState,
    pub kind: CombinationKind,
    pub duration: Duration,
    pub terms: Vec<(LcId, f64)>,
}

/// A value the analysis of a project needs and the package does not have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Missing {
    /// The element that needs it (`mat-1`).
    pub id: String,
    /// What it asks for (`B27`).
    pub what: String,
}

/// A package of norms.
pub trait NormPackage: Sync {
    /// The id a project names (`sp-ru`).
    fn id(&self) -> &str;
    /// The edition of the data.
    fn edition(&self) -> &str;
    /// The SHA-256 of the data in canonical form: loads and results remember it.
    fn hash(&self) -> &Sha256Hex;
    fn concrete(&self, class: &str) -> Option<&Concrete>;
    fn rebar(&self, class: &str) -> Option<&Rebar>;
    /// The imposed load on the floor of a room.
    fn floor_load(&self, kind: RoomKind) -> Option<&AreaLoad>;
    /// The imposed load on a roof nobody walks on but to mend it.
    fn roof_load(&self) -> &AreaLoad;
    /// The vertical load cases of a house, `lc-1` to `lc-5`: the frame, the floors and
    /// walls, the roof, the imposed loads on floors and on the roof.
    fn load_cases(&self) -> &[CaseSpec];
    /// The combinations of `cases`, numbered from `cmb-1`.
    fn combinations(&self, cases: &[CaseSpec]) -> Vec<Combination>;

    /// What the analysis of `p` needs of the package and does not find: the class of every
    /// concrete and reinforcement of the library, the load of every kind of room.
    fn missing(&self, p: &Project) -> Vec<Missing> {
        let materials = p.lib.materials.iter().filter(|m| match m.kind {
            MaterialKind::Concrete => self.concrete(&m.norm_class).is_none(),
            MaterialKind::Rebar => self.rebar(&m.norm_class).is_none(),
            // Infill gives weight alone, by its own density.
            MaterialKind::Masonry => false,
        });
        let rooms = p
            .arch
            .spaces
            .iter()
            .filter(|s| self.floor_load(s.kind).is_none());
        materials
            .map(|m| Missing {
                id: m.id.to_string(),
                what: m.norm_class.clone(),
            })
            .chain(rooms.map(|s| {
                Missing {
                    id: s.id.to_string(),
                    what: serde_json::to_value(s.kind)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or_default(),
                }
            }))
            .collect()
    }
}

/// The package with this id.
pub fn package(id: &str) -> Option<&'static dyn NormPackage> {
    (id == sp_ru::ID).then(|| sp_ru::sp_ru() as &dyn NormPackage)
}
