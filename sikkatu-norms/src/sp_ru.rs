// SPDX-License-Identifier: AGPL-3.0-or-later
//! The package `sp-ru`: the Russian codes of practice, `data/norms/sp-ru/`.
//!
//! The data load whole or not at all: a number without its source, a source that names no
//! document of `documents.json`, an unknown field or a class twice is an error, which the
//! tests of this crate find, so a program that is built has its norms.
//!
//! The combinations follow one rule for any set of cases. Permanent cases are in each.
//! The others come in every subset, and within a subset each takes the lead once: the
//! first has the factor `first`, the second `second`, the rest `other`. A combination of
//! full loads takes the short values, one of long loads their long part and the factors
//! of long loads.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Map, Value};
use sikkatu_model::{
    sha256_hex, to_canonical_line, BhId, CmbId, Geology, LcId, PileInstall, RoomKind, Sha256Hex,
};

use crate::cite::{self, every_number_cited, Cite, Documents, Number};
use crate::details::Details;
use crate::ground::{GroundRules, Row, Stratum};
use crate::pile::{PileCapacity, PileSide, PileSpec};
use crate::report::{self, PileShape};
use crate::sections::{Sections, SectionsFile};
use crate::sp24::PileRules;
use crate::{
    Analysis, AreaLoad, Beside, CaseSpec, Combination, CombinationKind, Concrete, Drift, Duration,
    LimitState, Nature, NormPackage, PileLayout, Rebar, SnowCarried, SnowRegions, SnowValley,
    Source, Stiffness, Vibration,
};

/// The id of the package.
pub const ID: &str = "sp-ru";

const ANALYSIS: &str = include_str!("../../data/norms/sp-ru/analysis.json");
const DOCUMENTS: &str = include_str!("../../data/norms/sp-ru/documents.json");
const MATERIALS: &str = include_str!("../../data/norms/sp-ru/materials.json");
const LOADS: &str = include_str!("../../data/norms/sp-ru/loads.json");
const SEISMIC: &str = include_str!("../../data/norms/sp-ru/seismic.json");
const GROUND: &str = include_str!("../../data/norms/sp-ru/ground.json");
const PILES: &str = include_str!("../../data/norms/sp-ru/piles.json");
const SECTIONS: &str = include_str!("../../data/norms/sp-ru/sections.json");
const DETAILS: &str = include_str!("../../data/norms/sp-ru/details.json");
const VIBRATION: &str = include_str!("../../data/norms/sp-ru/vibration.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentsFile {
    #[allow(dead_code)]
    note: String,
    package: String,
    edition: String,
    documents: Documents,
}

/// Rows of numbers with one source for each field.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table<T> {
    sources: BTreeMap<String, Cite>,
    rows: Vec<T>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MaterialsFile {
    #[allow(dead_code)]
    note: String,
    concrete: Table<Concrete>,
    rebar: Table<Rebar>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Floor {
    kinds: Vec<RoomKind>,
    q_kpa: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Roof {
    q_kpa: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: LcId,
    nature: Nature,
    gamma_f: f64,
    source: Cite,
}

/// The factors of combined loads by their rank.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Psi {
    first: f64,
    /// Long loads have none: every one after the first takes `other`.
    #[serde(default)]
    second: Option<f64>,
    other: f64,
    source: Cite,
}

impl Psi {
    fn at(&self, rank: usize) -> f64 {
        match rank {
            0 => self.first,
            1 => self.second.unwrap_or(self.other),
            _ => self.other,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoadsFile {
    #[allow(dead_code)]
    note: String,
    floors: Vec<Floor>,
    roof: Roof,
    long_share: Number,
    cases: Vec<Case>,
    psi_short: Psi,
    psi_long: Psi,
    snow: SnowFile,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowFile {
    regions_kpa: Regions,
    gamma_f: Number,
    long_share: Number,
    slope: SnowSlope,
    carried: SnowOver,
    valley: SnowDown,
    step: SnowStep,
    drift: SnowDrift,
    parapet: SnowParapet,
}

/// Annex B, B.8: how much of the snow of the two roofs the wind brings to the wall between them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowDrift {
    from_upper: FromUpper,
    from_lower: FromLower,
    step_most_m: f64,
    most: f64,
    wide_most_m: f64,
    /// The drift goes no farther than so many steps.
    wide_steps: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FromUpper {
    to_deg: f64,
    flat: f64,
    steep: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FromLower {
    times: f64,
    wide_m: f64,
    least: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowParapet {
    most: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Regions {
    v: Vec<f64>,
    source: Cite,
}

/// All of the snow lies on a slope up to the first angle, none from the second.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowSlope {
    full_to_deg: f64,
    none_from_deg: f64,
    source: Cite,
}

/// Snow the wind carries over a ridge: so many times less and more of it on the two slopes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowOver {
    less: f64,
    more: f64,
    from_deg: f64,
    to_deg: f64,
    source: Cite,
}

/// Snow in a valley: so many times more at its line, all of it from the angle on.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowDown {
    more: f64,
    full_from_deg: f64,
    source: Cite,
}

/// Snow at a wall: so many times that of the ground, no higher than the wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnowStep {
    times: f64,
    density_kg_m3: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SeismicFile {
    #[allow(dead_code)]
    note: String,
    a_7_mps2: Number,
    beta_max: Number,
    points_min: Number,
    points_max: Number,
}

/// What is left of the stiffness of whole concrete.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Left {
    upright: f64,
    level: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnalysisFile {
    #[allow(dead_code)]
    note: String,
    forces: Left,
    sags: Left,
    torsion: Number,
    shear: Number,
    poisson: Number,
    sag_limits: SagLimits,
}

/// The spans, m, and the part of a span that may show as a sag, one for each.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SagLimits {
    span_m: Vec<f64>,
    part: Vec<f64>,
    source: Cite,
}

/// What of the loads sways with a house, and how many forms count (PR 6.1).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VibrationFile {
    #[allow(dead_code)]
    note: String,
    mass: MassShares,
    counts: Counts,
    enough: Number,
    each: Number,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MassShares {
    permanent: f64,
    short: f64,
    long: f64,
    source: Cite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Counts {
    v: Vec<usize>,
    source: Cite,
}

/// The scale of the package: the acceleration of the ground for 7 points, doubled for
/// each point more, the plateau of its spectrum, and the points it works in.
#[derive(Clone, Debug, PartialEq)]
pub struct SeismicScale {
    pub a_7_mps2: f64,
    pub beta_max: f64,
    pub points_min: u8,
    pub points_max: u8,
    pub source: Source,
}

/// The texts of the files of the package.
#[derive(Clone, Copy)]
struct Files<'a> {
    analysis: &'a str,
    documents: &'a str,
    materials: &'a str,
    loads: &'a str,
    seismic: &'a str,
    ground: &'a str,
    piles: &'a str,
    sections: &'a str,
    details: &'a str,
    vibration: &'a str,
}

const FILES: Files<'static> = Files {
    analysis: ANALYSIS,
    documents: DOCUMENTS,
    materials: MATERIALS,
    loads: LOADS,
    seismic: SEISMIC,
    ground: GROUND,
    piles: PILES,
    sections: SECTIONS,
    details: DETAILS,
    vibration: VIBRATION,
};

/// The package `sp-ru`.
pub struct SpRu {
    edition: String,
    hash: Sha256Hex,
    concrete: Table<Concrete>,
    rebar: Table<Rebar>,
    documents: Documents,
    floors: Vec<(Vec<RoomKind>, AreaLoad)>,
    roof: AreaLoad,
    cases: Vec<CaseSpec>,
    psi_short: Psi,
    psi_long: Psi,
    snow: SnowFile,
    snow_case: CaseSpec,
    carried: SnowCarried,
    valley: SnowValley,
    regions: SnowRegions,
    scale: SeismicScale,
    ground: GroundRules,
    piles: PileRules,
    analysis: Analysis,
    sag_limits: SagLimits,
    sections: Sections,
    details: Details,
    design_hash: Sha256Hex,
    vibration: Vibration,
}

/// The numeric fields of a row, all of which its table must cite.
fn numbers<T: serde::Serialize>(row: &T) -> Vec<String> {
    match serde_json::to_value(row) {
        Ok(Value::Object(m)) => m
            .into_iter()
            .filter(|(_, v)| v.is_number())
            .map(|(k, _)| k)
            .collect(),
        _ => Vec::new(),
    }
}

impl SpRu {
    /// Reads the package from the texts of its files.
    fn read(files: &Files) -> Result<SpRu, String> {
        fn parse<T: serde::de::DeserializeOwned>(name: &str, text: &str) -> Result<T, String> {
            serde_json::from_str(text).map_err(|e| format!("{name}: {e}"))
        }
        let d: DocumentsFile = parse("documents.json", files.documents)?;
        let m: MaterialsFile = parse("materials.json", files.materials)?;
        let l: LoadsFile = parse("loads.json", files.loads)?;
        let s: SeismicFile = parse("seismic.json", files.seismic)?;
        let ground: GroundRules = parse("ground.json", files.ground)?;
        let piles: PileRules = parse("piles.json", files.piles)?;
        piles.whole()?;
        let a: AnalysisFile = parse("analysis.json", files.analysis)?;
        if d.package != ID {
            return Err(format!("documents.json: package {}", d.package));
        }
        let whole = |c: &Cite| cite::whole(&d.documents, c);
        for (name, text) in [
            ("analysis.json", files.analysis),
            ("ground.json", files.ground),
            ("piles.json", files.piles),
            ("sections.json", files.sections),
            ("details.json", files.details),
        ] {
            every_number_cited(&d.documents, name, &parse(name, text)?)?;
        }
        let cited = |table: &str, sources: &BTreeMap<String, Cite>, fields: Vec<String>| {
            for f in &fields {
                match sources.get(f) {
                    Some(c) => drop(whole(c)?),
                    None => return Err(format!("{table}: {f} has no source")),
                }
            }
            match sources.keys().find(|k| !fields.contains(k)) {
                Some(k) => Err(format!("{table}: a source of no field, {k}")),
                None => Ok(()),
            }
        };
        let once = |table: &str, classes: Vec<&String>| {
            let twice = (1..classes.len()).find(|&i| classes[..i].contains(&classes[i]));
            match twice {
                Some(i) => Err(format!("{table}: {} twice", classes[i])),
                None => Ok(()),
            }
        };
        for row in &m.concrete.rows {
            cited("concrete", &m.concrete.sources, numbers(row))?;
        }
        for row in &m.rebar.rows {
            cited("rebar", &m.rebar.sources, numbers(row))?;
        }
        once(
            "concrete",
            m.concrete.rows.iter().map(|r| &r.class).collect(),
        )?;
        once("rebar", m.rebar.rows.iter().map(|r| &r.class).collect())?;
        whole(&l.psi_short.source)?;
        whole(&l.psi_long.source)?;
        whole(&l.long_share.source)?;

        let mut floors: Vec<(Vec<RoomKind>, AreaLoad)> = Vec::new();
        for f in l.floors {
            if let Some(k) = f
                .kinds
                .iter()
                .find(|k| floors.iter().any(|(had, _)| had.contains(k)))
            {
                return Err(format!("floors: {k:?} twice"));
            }
            let source = whole(&f.source)?;
            let q_kpa = f.q_kpa;
            floors.push((f.kinds, AreaLoad { q_kpa, source }));
        }
        let roof = AreaLoad {
            q_kpa: l.roof.q_kpa,
            source: whole(&l.roof.source)?,
        };
        let mut cases = Vec::new();
        for c in l.cases {
            cases.push(CaseSpec {
                id: c.id,
                nature: c.nature,
                gamma_f: c.gamma_f,
                long_share: match c.nature {
                    Nature::Permanent => 1.0,
                    Nature::Short => l.long_share.v,
                },
                instead_of: None,
                source: Some(whole(&c.source)?),
            });
        }
        let snow = l.snow;
        for c in [
            &snow.long_share.source,
            &snow.slope.source,
            &snow.step.source,
            &snow.drift.source,
            &snow.parapet.source,
        ] {
            whole(c)?;
        }
        let carried = SnowCarried {
            less: snow.carried.less,
            more: snow.carried.more,
            from_deg: snow.carried.from_deg,
            to_deg: snow.carried.to_deg,
            source: whole(&snow.carried.source)?,
        };
        let valley = SnowValley {
            more: snow.valley.more,
            full_from_deg: snow.valley.full_from_deg,
            source: whole(&snow.valley.source)?,
        };
        let less = 0.0 <= carried.less && carried.less <= 1.0 && 1.0 <= carried.more;
        if !(less && carried.from_deg < carried.to_deg && valley.full_from_deg > 0.0) {
            return Err("loads.json: the snow the wind carries".into());
        }
        let snow_case = CaseSpec {
            id: LcId::new(5),
            nature: Nature::Short,
            gamma_f: snow.gamma_f.v,
            long_share: snow.long_share.v,
            instead_of: None,
            source: Some(whole(&snow.gamma_f.source)?),
        };
        let regions = SnowRegions {
            ground_kpa: snow.regions_kpa.v.clone(),
            source: whole(&snow.regions_kpa.source)?,
        };
        let points = |n: &Number| -> Result<u8, String> {
            whole(&n.source)?;
            (0u8..=12)
                .find(|p| f64::from(*p) == n.v)
                .ok_or_else(|| format!("seismic.json: {} points", n.v))
        };
        whole(&s.beta_max.source)?;
        let scale = SeismicScale {
            a_7_mps2: s.a_7_mps2.v,
            beta_max: s.beta_max.v,
            points_min: points(&s.points_min)?,
            points_max: points(&s.points_max)?,
            source: whole(&s.a_7_mps2.source)?,
        };
        let left = |l: &Left| -> Result<Stiffness, String> {
            Ok(Stiffness {
                upright: l.upright,
                level: l.level,
                torsion: a.torsion.v,
                source: whole(&l.source)?,
            })
        };
        let analysis = Analysis {
            forces: left(&a.forces)?,
            sags: left(&a.sags)?,
            shear: a.shear.v,
            poisson: a.poisson.v,
            sag_source: whole(&a.sag_limits.source)?,
        };
        let limits = a.sag_limits;
        let rises = |v: &[f64]| v.len() > 1 && v.windows(2).all(|w| w[0] < w[1]);
        let paired = limits.span_m.len() == limits.part.len();
        if !(rises(&limits.span_m) && rises(&limits.part) && paired) {
            return Err("analysis.json: sag_limits do not rise in step".into());
        }
        let v: VibrationFile = parse("vibration.json", files.vibration)?;
        whole(&v.counts.source)?;
        whole(&v.each.source)?;
        if v.counts.v.is_empty() || v.counts.v.windows(2).any(|w| w[0] >= w[1]) {
            return Err("vibration.json: counts do not rise".into());
        }
        let vibration = Vibration {
            permanent: v.mass.permanent,
            short: v.mass.short,
            long: v.mass.long,
            mass_source: whole(&v.mass.source)?,
            counts: v.counts.v,
            enough: v.enough.v,
            each: v.each.v,
            forms_source: whole(&v.enough.source)?,
        };
        // The hash is of the data, whatever the order of keys and the spaces between them.
        let mut all = Map::new();
        for (name, text) in [
            ("analysis", files.analysis),
            ("documents", files.documents),
            ("ground", files.ground),
            ("loads", files.loads),
            ("materials", files.materials),
            ("piles", files.piles),
            ("seismic", files.seismic),
        ] {
            all.insert(name.into(), parse(name, text)?);
        }
        let line = to_canonical_line(&json!(all)).map_err(|e| format!("{e:?}"))?;
        // What a section is judged by, and how its bars are placed, change no load and no
        // force: they have a hash of their own.
        let details: Value = parse("details.json", files.details)?;
        let sections: Value = parse("sections.json", files.sections)?;
        let judged = to_canonical_line(&json!({"details": details, "sections": sections}))
            .map_err(|e| format!("{e:?}"))?;
        let details = Details::read(details, &d.documents)?;
        let sections: SectionsFile = parse("sections.json", files.sections)?;
        let sections = sections.read(&d.documents)?;
        Ok(SpRu {
            edition: d.edition,
            hash: sha256_hex(line.as_bytes()),
            concrete: m.concrete,
            rebar: m.rebar,
            documents: d.documents,
            floors,
            roof,
            cases,
            psi_short: l.psi_short,
            psi_long: l.psi_long,
            snow,
            snow_case,
            carried,
            valley,
            regions,
            scale,
            ground,
            piles,
            analysis,
            sag_limits: limits,
            sections,
            details,
            design_hash: sha256_hex(judged.as_bytes()),
            vibration,
        })
    }

    /// The source of a field of a row of materials (`rb_mpa`, `rs_mpa`).
    pub fn material_source(&self, field: &str) -> Option<Source> {
        let c = self
            .concrete
            .sources
            .get(field)
            .or_else(|| self.rebar.sources.get(field))?;
        cite::whole(&self.documents, c).ok()
    }

    /// The columns of the tables of SP 24 a row of the ground takes: `IL` under the tip
    /// (`None` for a sand or where no tip may stand) and along the shaft.
    pub fn pile_columns(&self, r: &Row) -> (Option<f64>, f64) {
        self.piles.columns(r)
    }

    /// The scale of seismicity.
    pub fn seismic_scale(&self) -> &SeismicScale {
        &self.scale
    }
}

/// The package, read once.
pub fn sp_ru() -> &'static SpRu {
    static P: OnceLock<SpRu> = OnceLock::new();
    P.get_or_init(|| SpRu::read(&FILES).unwrap_or_else(|e| panic!("data/norms/sp-ru: {e}")))
}

/// Every order of the cases of `set` that differs in which leads and which comes second:
/// the lead in turn, the rest as they are listed. With two cases these are all orders.
fn leads(set: &[usize]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (i, &first) in set.iter().enumerate() {
        let rest: Vec<usize> = [&set[..i], &set[i + 1..]].concat();
        if rest.len() < 2 {
            out.push([vec![first], rest].concat());
            continue;
        }
        for (k, &second) in rest.iter().enumerate() {
            out.push(
                [
                    vec![first, second],
                    rest[..k].to_vec(),
                    rest[k + 1..].to_vec(),
                ]
                .concat(),
            );
        }
    }
    out
}

/// A factor without the tail of binary fractions.
fn tidy(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

impl NormPackage for SpRu {
    fn id(&self) -> &str {
        ID
    }

    fn edition(&self) -> &str {
        &self.edition
    }

    fn hash(&self) -> &Sha256Hex {
        &self.hash
    }

    fn sections(&self) -> &Sections {
        &self.sections
    }

    fn details(&self) -> &Details {
        &self.details
    }

    fn design_hash(&self) -> &Sha256Hex {
        &self.design_hash
    }

    fn concrete(&self, class: &str) -> Option<&Concrete> {
        self.concrete.rows.iter().find(|r| r.class == class)
    }

    fn concrete_classes(&self) -> Vec<&str> {
        self.concrete
            .rows
            .iter()
            .map(|r| r.class.as_str())
            .collect()
    }

    fn rebar(&self, class: &str) -> Option<&Rebar> {
        self.rebar.rows.iter().find(|r| r.class == class)
    }

    fn floor_load(&self, kind: RoomKind) -> Option<&AreaLoad> {
        self.floors
            .iter()
            .find(|(kinds, _)| kinds.contains(&kind))
            .map(|(_, l)| l)
    }

    fn roof_load(&self) -> &AreaLoad {
        &self.roof
    }

    fn load_cases(&self) -> &[CaseSpec] {
        &self.cases
    }

    fn snow_case(&self) -> &CaseSpec {
        &self.snow_case
    }

    fn snow_regions(&self) -> &SnowRegions {
        &self.regions
    }

    fn snow_on_roof(&self, ground_kpa: f64, slope_deg: f64) -> f64 {
        let s = &self.snow.slope;
        let lies = (s.none_from_deg - slope_deg) / (s.none_from_deg - s.full_to_deg);
        ground_kpa * lies.clamp(0.0, 1.0)
    }

    fn snow_carried(&self) -> &SnowCarried {
        &self.carried
    }

    fn snow_valley(&self) -> &SnowValley {
        &self.valley
    }

    fn snow_at_wall(&self, ground_kpa: f64, step_mm: i64) -> f64 {
        let s = &self.snow.step;
        let step_m = step_mm.max(0) as f64 / 1000.0;
        let full = step_m * s.density_kg_m3 * crate::weights::G / 1000.0;
        (s.times * ground_kpa).min(full).max(ground_kpa)
    }

    fn snow_drift(&self, x: &Beside) -> Option<Drift> {
        let d = &self.snow.drift;
        let [step, upper, lower] = [x.step_mm, x.upper_mm, x.lower_mm].map(|v| v / 1000.0);
        if x.ground_kpa <= 0.0 || step < x.ground_kpa / 2.0 {
            return None;
        }
        let m1 = match x.upper_deg <= d.from_upper.to_deg {
            true => d.from_upper.flat,
            false => d.from_upper.steep,
        };
        let part = (lower / d.from_lower.wide_m).min(1.0).sqrt();
        let m2 = (d.from_lower.times * part).max(d.from_lower.least);
        let own = 1.0 + (m1 * upper + m2 * lower) / step.min(d.step_most_m);
        let beyond = 1.0 - 2.0 * m2;
        // No higher than up to the eaves: a metre of snow at a wall is some 2 kPa.
        let full = 2.0 * step / x.ground_kpa;
        let wide = match own <= full {
            true => 2.0 * step,
            false => {
                let spread = (own - beyond) / (full - beyond) * 2.0 * step;
                spread.min(d.wide_steps * step)
            }
        };
        Some(Drift {
            at: own.min(full).min(d.most),
            beyond,
            wide_mm: wide.min(d.wide_most_m) * 1000.0,
        })
    }

    fn snow_at_parapet(&self, ground_kpa: f64, high_mm: f64) -> Option<Drift> {
        let high = high_mm / 1000.0;
        if ground_kpa <= 0.0 || high <= ground_kpa / 2.0 {
            return None;
        }
        Some(Drift {
            at: (2.0 * high / ground_kpa).min(self.snow.parapet.most),
            beyond: 1.0,
            wide_mm: 2.0 * high_mm,
        })
    }

    fn combinations(&self, cases: &[CaseSpec]) -> Vec<Combination> {
        let (permanent, short): (Vec<&CaseSpec>, Vec<&CaseSpec>) =
            cases.iter().partition(|c| c.nature == Nature::Permanent);
        // The subsets of the short cases, the smaller first, each case leading in turn; none
        // with two that stand in place of each other.
        let kind = |i: usize| short[i].instead_of.as_ref().unwrap_or(&short[i].id);
        let apart = |s: &Vec<usize>| {
            let mut pairs = s.iter().enumerate();
            pairs.all(|(k, i)| s[..k].iter().all(|j| kind(*j) != kind(*i)))
        };
        let mut sets: Vec<Vec<usize>> = (1..1usize << short.len())
            .map(|bits| (0..short.len()).filter(|i| bits >> i & 1 == 1).collect())
            .filter(apart)
            .collect();
        sets.sort_by_key(|s: &Vec<usize>| (s.len(), s.clone()));
        let orders: Vec<Vec<usize>> = sets.iter().flat_map(|s| leads(s)).collect();

        let mut out = Vec::new();
        let mut add = |state: LimitState, duration: Duration, order: &[usize]| {
            let gamma = |c: &CaseSpec| match state {
                LimitState::Uls => c.gamma_f,
                LimitState::Sls => 1.0,
            };
            let mut terms: Vec<(LcId, f64)> = permanent
                .iter()
                .map(|c| (c.id.clone(), tidy(gamma(c))))
                .collect();
            for (rank, &i) in order.iter().enumerate() {
                let c = short[i];
                let part = match duration {
                    Duration::Full => self.psi_short.at(rank),
                    Duration::Long => c.long_share * self.psi_long.at(rank),
                };
                terms.push((c.id.clone(), tidy(gamma(c) * part)));
            }
            terms.sort_by(|a, b| a.0.cmp(&b.0));
            out.push(Combination {
                id: CmbId::new(out.len() as u64 + 1),
                state,
                kind: CombinationKind::Basic,
                duration,
                terms,
            });
        };
        for state in [LimitState::Uls, LimitState::Sls] {
            // The weight alone acts long.
            add(state, Duration::Long, &[]);
            for duration in [Duration::Long, Duration::Full] {
                for order in &orders {
                    add(state, duration, order);
                }
            }
        }
        out
    }

    fn analysis(&self) -> &Analysis {
        &self.analysis
    }

    fn vibration(&self) -> &Vibration {
        &self.vibration
    }

    fn sag_limit_mm(&self, span_mm: f64) -> f64 {
        let rows = &self.sag_limits;
        let at = |i: usize| {
            (
                rows.span_m[i] * 1000.0,
                rows.span_m[i] * 1000.0 / rows.part[i],
            )
        };
        match rows.span_m.iter().position(|s| span_mm <= s * 1000.0) {
            Some(0) => span_mm / rows.part[0],
            Some(i) => {
                let ((s0, sag0), (s1, sag1)) = (at(i - 1), at(i));
                sag0 + (sag1 - sag0) * (span_mm - s0) / (s1 - s0)
            }
            None => span_mm / rows.part[rows.part.len() - 1],
        }
    }

    fn strata(&self, g: &Geology, bh: &BhId) -> Option<Vec<Stratum>> {
        let bh = g.boreholes.iter().find(|b| b.id == *bh)?;
        Some(self.ground.strata(g, bh))
    }

    fn pile_capacity(
        &self,
        pile: &PileSpec,
        g: &Geology,
        bh: &BhId,
        head_mm: i64,
        tip_mm: i64,
    ) -> Option<Vec<PileCapacity>> {
        let ground = self.strata(g, bh)?;
        let c = self.concrete(&pile.concrete)?;
        let at = (head_mm, tip_mm);
        // The strength of the body: a rod built in where the soil begins to hold it.
        let b = &self.piles.body;
        let area_mm2 = (pile.side_mm * pile.side_mm) as f64;
        let bars = match &pile.rebar {
            Some((class, mm2)) => self.rebar(class)?.rsc_long_mpa * mm2,
            None => 0.0,
        };
        let squeezed = b.gamma_b1 * c.rb_mpa - pile.prestress_mpa.unwrap_or(0.0);
        let body_kn = self
            .piles
            .side(&ground, pile.side_mm, at, c.eb_mpa)
            .and_then(|s| self.piles.buckling(s.fixed_m, pile.side_mm))
            .map_or(0.0, |phi| phi * (squeezed * area_mm2 + bars) / 1000.0)
            .max(0.0);
        let shape = PileShape::Square {
            side_mm: pile.side_mm,
        };
        let one = |install: PileInstall| PileCapacity {
            install,
            report_kn: report::capacity(g, bh, install, shape, tip_mm)
                .and_then(|r| r.allowable.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)))
                .map(|(_, kn)| kn)
                .or_else(|| report::by_layers(g, bh, install, shape, head_mm, tip_mm)),
            soil: self.piles.soil(
                &ground,
                pile.side_mm,
                at,
                install == PileInstall::Prebored,
                self.cases[0].gamma_f,
            ),
            body_kn,
            maker_kn: pile.maker_kn,
        };
        Some(vec![one(PileInstall::Driven), one(PileInstall::Prebored)])
    }

    fn pile_side(
        &self,
        pile: &PileSpec,
        g: &Geology,
        bh: &BhId,
        head_mm: i64,
        tip_mm: i64,
    ) -> Option<PileSide> {
        let ground = self.strata(g, bh)?;
        let eb = self.concrete(&pile.concrete)?.eb_mpa;
        self.piles
            .side(&ground, pile.side_mm, (head_mm, tip_mm), eb)
    }

    fn pile_layout(&self) -> PileLayout {
        PileLayout {
            spacing_sides: self.piles.spacing_sides.v,
            seismic_depth_m: self.piles.into.seismic_m,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_with(file: &str, from: &str, to: &str) -> Result<SpRu, String> {
        let mut f = FILES;
        let text = match file {
            "analysis" => &mut f.analysis,
            "documents" => &mut f.documents,
            "materials" => &mut f.materials,
            "loads" => &mut f.loads,
            "seismic" => &mut f.seismic,
            "ground" => &mut f.ground,
            "vibration" => &mut f.vibration,
            _ => &mut f.piles,
        };
        assert!(text.contains(from), "{file}: no {from}");
        let changed = text.replacen(from, to, 1);
        *text = &changed;
        SpRu::read(&f)
    }

    /// No number stands without its document, edition and clause: the package does not load
    /// otherwise.
    #[test]
    fn every_number_has_source() {
        let p = sp_ru();
        for (file, from, to) in [
            ("analysis", "\"doc\": \"sp430\"", "\"doc\": \"sp431\""),
            ("analysis", "[1, 3, 6,", "[1, 6, 6,"),
            ("documents", "\"sp63\"", "\"sp36\""),
            (
                "materials",
                "\"clause\": \"\u{442}",
                "\"clause\": \"\", \"x\": \"\u{442}",
            ),
            ("materials", "\"rb_mpa\": {\"doc\"", "\"rb_mpb\": {\"doc\""),
            ("materials", "\"doc\": \"sp63\"", "\"doc\": \"sp64\""),
            ("materials", "\"class\": \"B20\"", "\"class\": \"B15\""),
            ("loads", "\"doc\": \"sp20\"", "\"doc\": \"\""),
            ("loads", "\"dining\"", "\"stair\""),
            ("seismic", "\"clause\": \"5.5\"", "\"clause\": \" \""),
            ("piles", "\"doc\": \"sp24\"", "\"doc\": \"sp25\""),
            ("piles", "\"depth_m\": [3, 4,", "\"depth_m\": [4,"),
            (
                "piles",
                "\"source\": {\"doc\": \"own\"",
                "\"sours\": {\"doc\": \"own\"",
            ),
            (
                "ground",
                "\"near_mm\": {\"v\": 1500, ",
                "\"near_mm\": {\"v\": 1500}, \"x\": {",
            ),
            ("vibration", "\"doc\": \"sp14\"", "\"doc\": \"sp15\""),
            ("vibration", "\"doc\": \"own\"", "\"doc\": \"\""),
            ("vibration", "[12, 24, 30]", "[12, 12, 30]"),
            ("vibration", "[12, 24, 30]", "[]"),
        ] {
            assert!(read_with(file, from, to).is_err(), "{file}: {from} -> {to}");
        }
        for field in ["rb_n_mpa", "eb_mpa", "creep_dry", "rs_mpa", "es_mpa"] {
            let s = p.material_source(field).unwrap();
            assert!(s.doc.contains("63.13330") && !s.edition.is_empty() && !s.clause.is_empty());
        }
        assert!(p.material_source("class").is_none());
        // Spaces and the order of keys do not change the hash; a number does.
        let same = read_with("loads", "{\n  \"note\"", "{\"note\"").unwrap();
        assert_eq!(same.hash(), p.hash());
        let other = read_with("loads", "\"q_kpa\": 0.7", "\"q_kpa\": 0.8").unwrap();
        assert_ne!(other.hash(), p.hash());
    }

    /// What of the loads sways with a house and how many of its forms count (PR 6.1): table 5.1
    /// and clause 5.9 of SP 14. The loads keep their hash.
    #[test]
    fn what_sways_with_a_house() {
        let p = sp_ru();
        let v = p.vibration();
        assert_eq!((v.permanent, v.long, v.short), (0.9, 0.8, 0.5));
        assert_eq!((v.enough, v.each), (0.9, 0.05));
        assert_eq!(v.counts, [12, 24, 30]);
        for (s, clause) in [(&v.mass_source, "5.1"), (&v.forms_source, "5.9")] {
            assert!(s.doc.contains("14.13330") && s.clause.starts_with(clause));
        }
        let other = read_with("vibration", "\"long\": 0.8", "\"long\": 0.7").unwrap();
        assert_eq!((other.vibration().long, other.hash()), (0.7, p.hash()));
    }

    #[test]
    fn every_kind_of_room_has_its_load() {
        let p = sp_ru();
        let kinds = [
            RoomKind::Living,
            RoomKind::Dining,
            RoomKind::Kitchen,
            RoomKind::Bedroom,
            RoomKind::Bathroom,
            RoomKind::Toilet,
            RoomKind::Hall,
            RoomKind::Corridor,
            RoomKind::Stair,
            RoomKind::Terrace,
            RoomKind::Carport,
            RoomKind::Storage,
            RoomKind::Utility,
            RoomKind::Office,
            RoomKind::Other,
        ];
        for k in kinds {
            let q = p.floor_load(k).unwrap_or_else(|| panic!("{k:?}")).q_kpa;
            assert!((1.5..=3.5).contains(&q), "{k:?}: {q}");
        }
        assert_eq!(p.floor_load(RoomKind::Bedroom).unwrap().q_kpa, 1.5);
        assert_eq!(p.floor_load(RoomKind::Stair).unwrap().q_kpa, 3.0);
        assert_eq!(p.roof_load().q_kpa, 0.7);
    }

    /// The leads of three cases: each first, each other second, the third last.
    #[test]
    fn each_case_leads_in_turn() {
        assert_eq!(leads(&[4]), [vec![4]]);
        assert_eq!(leads(&[4, 5]), [vec![4, 5], vec![5, 4]]);
        assert_eq!(
            leads(&[1, 2, 3]),
            [
                vec![1, 2, 3],
                vec![1, 3, 2],
                vec![2, 1, 3],
                vec![2, 3, 1],
                vec![3, 1, 2],
                vec![3, 2, 1]
            ]
        );
        assert_eq!(leads(&[1, 2, 3, 4]).len(), 12);
    }
}
