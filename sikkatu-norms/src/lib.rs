// SPDX-License-Identifier: AGPL-3.0-or-later
//! The norms as data behind one trait (PR 4.1). What a code of practice says stands in
//! `data/norms/<package>/`, every number with its document, edition and clause; the rest
//! of the program asks [`NormPackage`] and names no clause of its own.
//!
//! * [`package`]: a package by its id (`meta.norm_package`); v1 has `sp-ru` ([`sp_ru`]);
//! * [`seismic`]: the seismicity of a site in the points of the package from the spectral
//!   accelerations of a national standard (`data/hazards/<country>/`);
//! * [`ground`]: the ground of a report as the tables of the codes name it;
//! * [`report`]: the capacity of a pile by the method of the site investigation report;
//! * [`pile`]: what a driven pile may carry, the least of the report, the maker, the code
//!   and its own strength;
//! * [`country`]: the concrete, the steel and the piles sold in a country
//!   (`data/countries/`);
//! * [`sections`]: what the strength of a reinforced concrete section is reckoned from;
//! * [`details`]: how bars are placed in it;
//! * [`weights`]: what floors, roofs, stairs and doors weigh (`data/loads.json`, PR 4.3);
//! * [`ends`]: how large and how small a number can be under the combinations of loads.
//!
//! The thresholds the checks of a plan judge by are rules of their own
//! (`data/rules/<package>.json`, `sikkatu-verify`).

mod cite;
pub mod country;
pub mod details;
pub mod ends;
pub mod ground;
pub mod pile;
pub mod report;
pub mod sections;
pub mod seismic;
mod sp24;
pub mod sp_ru;
pub mod things;
pub mod weights;

use serde::{Deserialize, Serialize};
use sikkatu_model::{
    BhId, CmbId, Geology, LcId, LoadCase, MaterialKind, Project, RoomKind, Sha256Hex,
};

use crate::ground::Stratum;
use crate::pile::{PileCapacity, PileSide, PileSpec};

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
pub use sikkatu_model::LoadNature as Nature;

/// A load case the package knows: the factor of its loads and the part of it that acts
/// long (1 for a permanent one).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CaseSpec {
    pub id: LcId,
    pub nature: Nature,
    pub gamma_f: f64,
    pub long_share: f64,
    /// The case it stands in place of: no combination has both.
    pub instead_of: Option<LcId>,
    /// Of the factor; a case read from a project does not repeat it.
    pub source: Option<Source>,
}

impl From<&LoadCase> for CaseSpec {
    fn from(c: &LoadCase) -> CaseSpec {
        CaseSpec {
            id: c.id.clone(),
            nature: c.nature,
            gamma_f: c.gamma_f.0,
            long_share: c.long_share.0,
            instead_of: c.instead_of.clone(),
            source: None,
        }
    }
}

/// A lower roof beside a higher part of the house, seen across the wall between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beside {
    pub ground_kpa: f64,
    /// From the lower roof to the eaves of the upper one, mm.
    pub step_mm: f64,
    /// How far each of the two goes from the wall: the wind sweeps the snow of so much of them.
    pub upper_mm: f64,
    pub lower_mm: f64,
    /// The slope of the upper one.
    pub upper_deg: f64,
}

/// The snow that has drifted to a wall or to a parapet, as times that on the ground: at it, less
/// and less over `wide_mm`, and so much beyond.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drift {
    pub at: f64,
    pub beyond: f64,
    pub wide_mm: f64,
}

impl Drift {
    /// How much lies `mm` from the wall.
    pub fn times(&self, mm: f64) -> f64 {
        match mm < self.wide_mm {
            true => self.beyond + (self.at - self.beyond) * (1.0 - mm / self.wide_mm),
            false => self.beyond,
        }
    }
}

/// The snow regions of a package: the weight of snow on the ground of each, kPa.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SnowRegions {
    pub ground_kpa: Vec<f64>,
    pub source: Source,
}

/// The snow the wind carries over a ridge: on one side of it less than fell, on the other
/// more, for slopes from one angle to another.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SnowCarried {
    pub less: f64,
    pub more: f64,
    pub from_deg: f64,
    pub to_deg: f64,
    pub source: Source,
}

impl SnowCarried {
    /// Whether it is reckoned with on a slope.
    pub fn on(&self, slope_deg: f64) -> bool {
        (self.from_deg..=self.to_deg).contains(&slope_deg)
    }
}

/// The snow that gathers in a valley: at its line `more` times more than fell on slopes of an
/// angle and steeper, less on flatter ones; up the slope it is less and less, at its top as much
/// as fell.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SnowValley {
    pub more: f64,
    pub full_from_deg: f64,
    pub source: Source,
}

impl SnowValley {
    /// How much more there is at the line of a valley, in shares of what fell.
    pub fn at_line(&self, slope_deg: f64) -> f64 {
        self.more * (slope_deg / self.full_from_deg).clamp(0.0, 1.0)
    }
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

/// How much of the stiffness of whole concrete is left in a part of the frame before its
/// reinforcement is known: shares of the initial modulus.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stiffness {
    /// In what stands: columns.
    pub upright: f64,
    /// In what lies: beams, slabs, the foundation.
    pub level: f64,
    /// Of the torsional stiffness of a beam, whatever its share in bending.
    pub torsion: f64,
    pub source: Source,
}

/// How the package has a frame analysed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Analysis {
    /// For the forces in its parts.
    pub forces: Stiffness,
    /// For how far floors and beams sag.
    pub sags: Stiffness,
    /// The shear modulus in shares of the initial modulus.
    pub shear: f64,
    pub poisson: f64,
    /// Of the largest sag ([`NormPackage::sag_limit_mm`]).
    pub sag_source: Source,
}

/// How the package has the free vibrations of a house found (PR 6.1).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Vibration {
    /// How much of a design load sways with the house: of one that is there always, of one that
    /// is there for a short time, and of the part of such a load that acts long.
    pub permanent: f64,
    pub short: f64,
    pub long: f64,
    pub mass_source: Source,
    /// How many forms are looked for; the next number where these move too little of the house.
    pub counts: Vec<usize>,
    /// The share of the mass the forms must move along X and along Y.
    pub enough: f64,
    /// No form that moves more than this share may be left out.
    pub each: f64,
    pub forms_source: Source,
}

/// How piles stand.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct PileLayout {
    /// The least distance between the axes of two piles, in sides of the pile.
    pub spacing_sides: f64,
    /// How deep a pile stands in the ground where the earth shakes, m.
    pub seismic_depth_m: f64,
}

/// A package of norms.
pub trait NormPackage: Sync {
    /// The id a project names (`sp-ru`).
    fn id(&self) -> &str;
    /// The edition of the data.
    fn edition(&self) -> &str;
    /// The SHA-256 of the data in canonical form: loads and results remember it.
    fn hash(&self) -> &Sha256Hex;
    /// What the strength of a section is reckoned from (PR 5.1).
    fn sections(&self) -> &sections::Sections;
    /// How bars are placed in concrete (PR 5.2).
    fn details(&self) -> &details::Details;
    /// The SHA-256 of these two: a design remembers it beside [`NormPackage::hash`], which does
    /// not cover them, as no load and no force depends on them.
    fn design_hash(&self) -> &Sha256Hex;
    fn concrete(&self, class: &str) -> Option<&Concrete>;
    /// The classes of concrete there are, from the weakest up.
    fn concrete_classes(&self) -> Vec<&str>;
    fn rebar(&self, class: &str) -> Option<&Rebar>;
    /// The imposed load on the floor of a room.
    fn floor_load(&self, kind: RoomKind) -> Option<&AreaLoad>;
    /// The imposed load on a roof nobody walks on but to mend it.
    fn roof_load(&self) -> &AreaLoad;
    /// The vertical load cases of a house, `lc-1` to `lc-5`: the frame, the floors and
    /// walls, the roof, the imposed loads on floors and on the roof.
    fn load_cases(&self) -> &[CaseSpec];
    /// `lc-5` where snow is the larger load on the roof: it has a factor of its own.
    fn snow_case(&self) -> &CaseSpec;
    fn snow_regions(&self) -> &SnowRegions;
    /// The snow on a slope of this angle where the ground bears `ground_kpa`, kPa of the plan,
    /// as it falls and with nothing to keep it from sliding off.
    fn snow_on_roof(&self, ground_kpa: f64, slope_deg: f64) -> f64;
    /// How the wind carries it over a ridge (PR 5.7): a case for each side it carries it to, in
    /// place of `lc-5`.
    fn snow_carried(&self) -> &SnowCarried;
    /// How it gathers in a valley (PR 5.7).
    fn snow_valley(&self) -> &SnowValley;
    /// The snow that gathers on a lower roof at the wall of a higher part of the house,
    /// `step_mm` high, kPa of the plan.
    fn snow_at_wall(&self, ground_kpa: f64, step_mm: i64) -> f64;
    /// How it drifts there to the wall over a terrace on a roof (PR 5.7), none where the step is too
    /// low for it, and to the parapet round that.
    fn snow_drift(&self, x: &Beside) -> Option<Drift>;
    fn snow_at_parapet(&self, ground_kpa: f64, high_mm: f64) -> Option<Drift>;
    /// The combinations of `cases`, numbered from `cmb-1`.
    fn combinations(&self, cases: &[CaseSpec]) -> Vec<Combination>;

    /// What a frame is analysed with before its reinforcement is known (PR 4.4).
    fn analysis(&self) -> &Analysis;
    /// What of the loads sways with a house, and how many of its forms of vibration count (PR
    /// 6.1). [`NormPackage::hash`] does not cover it: no load depends on it, and no force yet.
    fn vibration(&self) -> &Vibration;
    /// The largest sag of a beam or a floor in view over a span, mm, under what acts long; a
    /// cantilever counts as a span twice its length.
    fn sag_limit_mm(&self, span_mm: f64) -> f64;

    /// The strata of a borehole as the tables of the package take them.
    fn strata(&self, g: &Geology, bh: &BhId) -> Option<Vec<Stratum>>;
    /// What a pile from `head_mm` to `tip_mm` under the ground may carry at a borehole:
    /// driven as it is and into a leader hole. `None` when the borehole or the class of
    /// the pile is not known.
    fn pile_capacity(
        &self,
        pile: &PileSpec,
        g: &Geology,
        bh: &BhId,
        head_mm: i64,
        tip_mm: i64,
    ) -> Option<Vec<PileCapacity>>;
    /// How the same pile stands against a sideways load; `None` also where all of it is in
    /// soil that holds nothing.
    fn pile_side(
        &self,
        pile: &PileSpec,
        g: &Geology,
        bh: &BhId,
        head_mm: i64,
        tip_mm: i64,
    ) -> Option<PileSide>;
    fn pile_layout(&self) -> PileLayout;

    /// What the analysis of `p` needs of the package and does not find: the class of every
    /// concrete and reinforcement of the library, the load of every kind of room.
    fn missing(&self, p: &Project) -> Vec<Missing> {
        let materials = p.lib.materials.iter().filter(|m| match m.kind {
            MaterialKind::Concrete => self.concrete(&m.norm_class).is_none(),
            MaterialKind::Rebar => self.rebar(&m.norm_class).is_none(),
            // What the walls are of gives weight alone, by its own density.
            MaterialKind::Masonry
            | MaterialKind::Panel
            | MaterialKind::Insulation
            | MaterialKind::Facing => false,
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
