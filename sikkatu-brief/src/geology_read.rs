// SPDX-License-Identifier: AGPL-3.0-or-later
//! A site investigation report in PDF read by the language model into a draft of the
//! transfer (format `sikkatu-geology/3`) and a list of discrepancies (PR 3.9).
//! `geology.read` runs it; `geology.import` takes the draft once the user has answered
//! the discrepancies.
//!
//! 1. The pages ([`crate::pdf`]): a page with text goes to the model as its lines, inside
//!    a block of data cleaned by the guard (`sikkatu_llm::guard`); a page without text (a
//!    scan) goes alone, as a picture, to the class of task `vision`.
//! 2. Two readings ([`Which`]): the first takes the pages in their order with the template
//!    `geology-read-a`, the second from the last page back with `geology-read-b`, worded
//!    otherwise, so the two also cut the report in other places. What goes in a request, and how
//!    an answer is put right, is in [`crate::geology_ask`].
//! 3. The model copies every number and unit as printed, each line with its page and a
//!    quote ([`Reading`]); the quote must stand on its page ([`crate::pdf::line_of`]); a value
//!    whose quote is not there is not taken. A scan has no text to look in: there the two
//!    readings must quote alike.
//! 4. Rust turns the lines into entries keyed by what they describe (a sample by its
//!    borehole and depth, a layer by its number) in the units of the model
//!    ([`crate::geology_data`]), compares the two readings entry by entry, checks the
//!    report's own arithmetic and words, and builds the draft from the first
//!    reading, adding what only the second found. Where the two differ, the report itself decides
//!    what it can (PR 6.9): of two numbers the one that is printed in its line, and only once for
//!    one thing; what one reading passed over is taken from the other when it is printed there;
//!    and of two readings of a row the one whose sums come out ([`by_its_sums`]). Every other
//!    difference, every mistake of the report and every value taken by a rule rather than read
//!    is a [`Discrepancy`] with its page and its words in the language of the user
//!    (`data/messages_<lang>.json`, object `geology_read`), and with the place of its value in the
//!    draft; none of them is a fault of the model, and the user decides each.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use sikkatu_llm::guard::{sanitize_external_text, without_brackets};
use sikkatu_model::input::{sample_inside, sample_out_of_limits, SAMPLE_LIMITS};
use sikkatu_model::{
    BhId, BhLayer, Cpt, CptPoint, GeoLayer, GeoReport, LayerParam, LayerValue, Mm, PageRef,
    PileInstall, PileParam, PileTable, Real, Recommendation, Sample, ShallowTable, SoilValue,
    TipValue, ValueKind,
};

use crate::geology::{BoreholeIn, GeologyFile, FORMAT};
use crate::geology_ask::Part;
use crate::geology_data::{
    self, absent, borehole_key, boreholes_of, convert, formula_of, number, range_of, soil_of, spt,
    Printed, ValueError,
};
use crate::geology_depths::{
    self as depths, depth_in, level_in, unnamed, Found, Holes, HIGHEST_MM,
};
use crate::pdf::{found_across_loosely, line_of, loose, measured_in, norm, numbers_in, Page};

// ---------------------------------------------------------------- the answer of the model

/// The decimal mark of a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Mark {
    #[serde(rename = ",")]
    Comma,
    #[serde(rename = ".")]
    Dot,
}

impl Mark {
    pub(crate) fn char(self) -> char {
        match self {
            Mark::Comma => ',',
            Mark::Dot => '.',
        }
    }
}

/// What a line about the report as a whole says.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ReportWhat {
    Object,
    Address,
    Lab,
    Date,
    Engineer,
    Licence,
    ReportId,
    Boreholes,
}

/// Where in the report it is said.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ReportPlace {
    Cover,
    Introduction,
    Certification,
    Other,
}

/// What a value of a layer is, as the model names it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Param {
    Density,
    UnitWeight,
    WaterContent,
    LiquidityIndex,
    PlasticityIndex,
    VoidRatio,
    Cohesion,
    FrictionAngle,
    Modulus,
    Bearing,
    Saturation,
}

/// The section of a pile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Square,
    Round,
}

/// What a page says about the report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportLine {
    pub what: ReportWhat,
    pub place: ReportPlace,
    #[serde(default)]
    pub text: String,
    /// For `boreholes`: the number, in digits.
    #[serde(default)]
    pub number: String,
    pub page: u32,
    pub quote: String,
}

/// The head of a borehole log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogLine {
    #[serde(default)]
    pub borehole: String,
    #[serde(default)]
    pub ground: String,
    #[serde(default)]
    pub water: String,
    #[serde(default)]
    pub end: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub lat: String,
    #[serde(default)]
    pub lon: String,
    pub page: u32,
    pub quote: String,
}

/// A sample: a row of a log or of a summary of the laboratory.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SampleLine {
    #[serde(default)]
    pub borehole: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub uscs: String,
    #[serde(default)]
    pub blows: String,
    #[serde(default)]
    pub n: String,
    #[serde(default)]
    pub w: String,
    #[serde(default)]
    pub ll: String,
    #[serde(default)]
    pub pl: String,
    #[serde(default)]
    pub pi: String,
    #[serde(default)]
    pub gamma: String,
    #[serde(default)]
    pub gamma_unit: String,
    #[serde(default)]
    pub uc: String,
    #[serde(default)]
    pub uc_unit: String,
    #[serde(default)]
    pub qu: String,
    #[serde(default)]
    pub qu_unit: String,
    pub page: u32,
    pub quote: String,
}

/// A layer or soil element of the report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerLine {
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub name: String,
    pub page: u32,
    pub quote: String,
}

/// One value of a layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerValueLine {
    #[serde(default)]
    pub layer: String,
    pub param: Param,
    pub kind: ValueKind,
    #[serde(default)]
    pub column: String,
    #[serde(default)]
    pub v: String,
    #[serde(default)]
    pub unit: String,
    pub page: u32,
    pub quote: String,
}

/// A layer in a borehole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogLayerLine {
    #[serde(default)]
    pub borehole: String,
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub top: String,
    #[serde(default)]
    pub bottom: String,
    #[serde(default)]
    pub thickness: String,
    #[serde(default)]
    pub unit: String,
    pub page: u32,
    pub quote: String,
}

/// A row of a cone penetration test.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CptLine {
    #[serde(default)]
    pub test: String,
    #[serde(default)]
    pub depth: String,
    #[serde(default)]
    pub depth_unit: String,
    #[serde(default)]
    pub qc: String,
    #[serde(default)]
    pub qc_unit: String,
    #[serde(default)]
    pub fs: String,
    #[serde(default)]
    pub fs_unit: String,
    #[serde(default)]
    pub u2: String,
    #[serde(default)]
    pub u2_unit: String,
    pub page: u32,
    pub quote: String,
}

/// The data of a calculation of piles at a borehole.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PileTableLine {
    #[serde(default)]
    pub borehole: String,
    pub install: PileInstall,
    #[serde(default)]
    pub friction_from: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub concrete: String,
    #[serde(default)]
    pub concrete_unit: String,
    /// The safety factors as printed (`2.5 and 3.0`).
    #[serde(default)]
    pub fs: String,
    pub page: u32,
    pub quote: String,
}

/// The friction of a layer along a pile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrictionLine {
    #[serde(default)]
    pub borehole: String,
    pub install: PileInstall,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub v: String,
    #[serde(default)]
    pub v_unit: String,
    pub page: u32,
    pub quote: String,
}

/// At a depth of the tip: the friction per metre of perimeter down to it and the bearing
/// under it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TipLine {
    #[serde(default)]
    pub borehole: String,
    pub install: PileInstall,
    #[serde(default)]
    pub tip: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub qsf_per_m: String,
    #[serde(default)]
    pub qsf_unit: String,
    #[serde(default)]
    pub qb: String,
    #[serde(default)]
    pub qb_unit: String,
    pub page: u32,
    pub quote: String,
}

/// An allowable load at one safety factor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QaCell {
    #[serde(default)]
    pub fs: String,
    #[serde(default)]
    pub v: String,
}

/// A row of a table of the capacity of piles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PileRowLine {
    #[serde(default)]
    pub borehole: String,
    pub install: PileInstall,
    #[serde(default)]
    pub size: String,
    pub shape: Shape,
    #[serde(default)]
    pub size_unit: String,
    #[serde(default)]
    pub tip: String,
    #[serde(default)]
    pub tip_unit: String,
    #[serde(default)]
    pub qsf: String,
    #[serde(default)]
    pub qeb: String,
    #[serde(default)]
    pub wp: String,
    #[serde(default)]
    pub qu: String,
    #[serde(default)]
    pub force_unit: String,
    #[serde(default)]
    pub qa: Vec<QaCell>,
    pub page: u32,
    pub quote: String,
}

/// The parameters of a pile in a layer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PileParamLine {
    #[serde(default)]
    pub layer: String,
    pub install: PileInstall,
    #[serde(default)]
    pub qsik: String,
    #[serde(default)]
    pub qpk: String,
    #[serde(default)]
    pub unit: String,
    pub page: u32,
    pub quote: String,
}

/// An allowable pressure under a footing at a depth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PressureLine {
    #[serde(default)]
    pub borehole: String,
    #[serde(default)]
    pub depth: String,
    #[serde(default)]
    pub depth_unit: String,
    #[serde(default)]
    pub qa: String,
    #[serde(default)]
    pub unit: String,
    pub page: u32,
    pub quote: String,
}

/// The cohesion a pressure was computed with, at a depth.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CohesionLine {
    #[serde(default)]
    pub borehole: String,
    #[serde(default)]
    pub depth: String,
    #[serde(default)]
    pub depth_unit: String,
    #[serde(default)]
    pub c: String,
    #[serde(default)]
    pub unit: String,
    pub page: u32,
    pub quote: String,
}

/// How the pressures of a borehole were computed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PressureMethodLine {
    #[serde(default)]
    pub borehole: String,
    #[serde(default)]
    pub formula: String,
    #[serde(default)]
    pub b: String,
    #[serde(default)]
    pub l: String,
    #[serde(default)]
    pub size_unit: String,
    #[serde(default)]
    pub fs: String,
    pub page: u32,
    pub quote: String,
}

/// A recommendation of the report, word for word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecommendationLine {
    #[serde(default)]
    pub text: String,
    pub page: u32,
}

/// A name of a borehole printed on a page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LabelLine {
    #[serde(default)]
    pub label: String,
    pub page: u32,
    pub quote: String,
}

/// The answer to one request of a reading: the tables of its pages as printed. Every
/// field is plain, and a field or a section that was left out is empty: nothing is printed for
/// it. A profile that forces the schema has all of them required, within the limits of its
/// grammar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    pub decimal_mark: Mark,
    #[serde(default)]
    pub report: Vec<ReportLine>,
    #[serde(default)]
    pub logs: Vec<LogLine>,
    #[serde(default)]
    pub samples: Vec<SampleLine>,
    #[serde(default)]
    pub layers: Vec<LayerLine>,
    #[serde(default)]
    pub layer_values: Vec<LayerValueLine>,
    #[serde(default)]
    pub log_layers: Vec<LogLayerLine>,
    #[serde(default)]
    pub cpt: Vec<CptLine>,
    #[serde(default)]
    pub pile_tables: Vec<PileTableLine>,
    #[serde(default)]
    pub pile_friction: Vec<FrictionLine>,
    #[serde(default)]
    pub pile_tips: Vec<TipLine>,
    #[serde(default)]
    pub pile_rows: Vec<PileRowLine>,
    #[serde(default)]
    pub pile_params: Vec<PileParamLine>,
    #[serde(default)]
    pub pressures: Vec<PressureLine>,
    #[serde(default)]
    pub cohesions: Vec<CohesionLine>,
    #[serde(default)]
    pub pressure_methods: Vec<PressureMethodLine>,
    #[serde(default)]
    pub recommendations: Vec<RecommendationLine>,
    #[serde(default)]
    pub labels: Vec<LabelLine>,
}

// ---------------------------------------------------------------- the pages

/// The first or the second reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    A,
    B,
}

/// A page as the reading takes it: its lines as printed, and as the model sees them, laid out
/// as on the page and cleaned by the guard.
#[derive(Clone, Debug, PartialEq)]
pub struct PageText {
    pub number: u32,
    pub lines: Vec<String>,
    pub shown: Vec<String>,
}

/// An instruction the guard found in the text of a page: it reached the model only as
/// `[flagged:<category>]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PageFlag {
    pub page: u32,
    pub rule: String,
    pub category: String,
    pub text: String,
}

/// The pages as the model sees them, and the flags of the guard.
pub fn shown_pages(pages: &[Page]) -> (Vec<PageText>, Vec<PageFlag>) {
    let mut out = Vec::new();
    let mut flags = Vec::new();
    for p in pages {
        let mut shown = Vec::new();
        for l in &p.laid {
            let (clean, found) = sanitize_external_text(l);
            flags.extend(found.into_iter().map(|f| PageFlag {
                page: p.number,
                rule: f.rule,
                category: f.category,
                text: f.text,
            }));
            shown.push(without_brackets(&clean));
        }
        out.push(PageText {
            number: p.number,
            lines: p.lines.clone(),
            shown,
        });
    }
    (out, flags)
}

// ---------------------------------------------------------------- discrepancies

/// What the user is asked about: a difference of the two readings, a mistake of the
/// report, a value left out or taken by a rule. Not a fault of the model.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Discrepancy {
    /// `reading-mismatch`, `pi-mismatch`, `arithmetic`, `boreholes-count`, ... (the keys of
    /// `geology_read` in `data/messages_ru.json`).
    pub kind: String,
    /// The page of the report it is about.
    pub page: u32,
    /// What it is about, in the report's own names (`B-1, 5.0 ft, PI`).
    pub what: String,
    /// The values: the first reading's and the second's, the printed one and the
    /// computed one, ...
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// The quotes the values come with.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub quotes: Vec<String>,
    /// The words for the user.
    pub text: String,
    /// Where the value is in the draft (PR 6.9), a JSON Pointer; to its element when the draft
    /// has no place for the value itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// `values` as the draft would have them, in its units: what to put `at` that place.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub given: Vec<Json>,
    /// The other places of the draft the same is asked of, when one answer is for all of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    #[serde(skip)]
    about: Option<About>,
    /// What else it is about, when it was said of several things.
    #[serde(skip)]
    others: Vec<About>,
    /// By what part of itself a sum of the report is off.
    #[serde(skip)]
    off: f64,
    /// What a line said whose quote is not on its page.
    #[serde(skip)]
    said: BTreeMap<&'static str, Val>,
}

/// What a discrepancy is about: a thing of the report and its field, or the whole of it.
type About = (Kind, String, &'static str);

impl Discrepancy {
    /// The same about `field` of the entry `e`.
    fn of(self, e: &Entry, field: &'static str) -> Discrepancy {
        self.about(e.kind, &e.key, field)
    }

    fn about(mut self, kind: Kind, key: &str, field: &'static str) -> Discrepancy {
        self.about = Some((kind, key.to_string(), field));
        self
    }

    /// The same with its values as the draft would have them, when every one of them is one.
    fn given(mut self, values: &[Option<Json>]) -> Discrepancy {
        self.given = values
            .iter()
            .cloned()
            .collect::<Option<_>>()
            .unwrap_or_default();
        self
    }
}

/// The texts of the discrepancies, `data/messages_<lang>.json` object `geology_read`, in
/// the language of the call (PR 3.17).
fn texts() -> &'static BTreeMap<String, String> {
    static T: sikkatu_model::lang::ByLang<BTreeMap<String, String>> =
        sikkatu_model::lang::ByLang::new();
    sikkatu_model::lang::object(sikkatu_model::lang::TextFile::Messages, "geology_read", &T)
}

/// The kinds of discrepancies, each with its text.
pub const KINDS: [&str; 36] = [
    "page-unread",
    "page-once",
    "page-picture",
    "page-aside",
    "page-recognized",
    "depth-by-scale",
    "range-taken",
    "rows-left",
    "quote-not-found",
    "number-unreadable",
    "unit-unknown",
    "report-conflict",
    "reading-mismatch",
    "reading-first-only",
    "reading-second-only",
    "scan-quote",
    "pi-mismatch",
    "spt-sum",
    "out-of-limits",
    "sample-outside",
    "sample-cut",
    "layer-order",
    "level-alone",
    "borehole-bare",
    "thickness",
    "arithmetic",
    "boreholes-count",
    "site-names",
    "borehole-unknown",
    "layer-unknown",
    "assumed-fs",
    "assumed-sample-end",
    "assumed-ground",
    "assumed-end",
    "assumed-concrete",
    "assumed-friction-from",
];

fn discrepancy(
    kind: &str,
    page: u32,
    what: &str,
    values: &[String],
    quotes: &[String],
    extra: &[(&str, String)],
) -> Discrepancy {
    let template = texts()
        .get(kind)
        .cloned()
        .unwrap_or_else(|| kind.to_string());
    let mut text = template
        .replace("{page}", &page.to_string())
        .replace("{what}", what)
        .replace("{a}", values.first().map_or("", String::as_str))
        .replace("{b}", values.get(1).map_or("", String::as_str))
        .replace("{quote}", quotes.first().map_or("", String::as_str));
    for (k, v) in extra {
        text = text.replace(&format!("{{{k}}}"), v);
    }
    Discrepancy {
        kind: kind.to_string(),
        page,
        what: what.to_string(),
        values: values.to_vec(),
        quotes: quotes.to_vec(),
        text,
        at: None,
        given: Vec::new(),
        also: Vec::new(),
        about: None,
        others: Vec::new(),
        off: 0.0,
        said: BTreeMap::new(),
    }
}

/// The pages of which not all was read, and what was not taken from the others (PR 6.9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lost {
    /// By the first reading, and by the second.
    pub first: BTreeSet<u32>,
    pub second: BTreeSet<u32>,
    /// By neither, being pictures for a model that sees none.
    pub pictures: BTreeSet<u32>,
    /// By neither, being pictures with a line or two under them, when the rest of the report has
    /// told what there is to know of its boreholes.
    pub aside: BTreeSet<u32>,
    /// Those with rows of tables that one of the readings has and the other has not.
    pub once: BTreeSet<u32>,
    /// The rows of tables from which others were taken, and which neither has taken.
    pub rows: BTreeMap<u32, Vec<String>>,
    /// Those that are pictures with a text under them that another program has recognized, read
    /// by that text.
    pub recognized: BTreeSet<u32>,
    /// Those with samples whose depth is read off the scale of a log.
    pub by_scale: BTreeSet<u32>,
}

impl Lost {
    /// What the user is told of them.
    fn said(&self) -> impl Iterator<Item = Discrepancy> + '_ {
        let both = &self.first & &self.second;
        let one = &(&(&self.first | &self.second) | &self.once) - &both;
        let pages = [
            ("page-unread", both),
            ("page-once", one),
            ("page-picture", self.pictures.clone()),
            ("page-aside", self.aside.clone()),
            ("page-recognized", self.recognized.clone()),
            ("depth-by-scale", self.by_scale.clone()),
        ];
        let pages = pages.into_iter().filter_map(|(kind, pages)| {
            let list = in_runs(&pages);
            let of = [("pages", list.clone())];
            Some(discrepancy(kind, *pages.first()?, &list, &[], &[], &of))
        });
        let rows = self.rows.iter().filter_map(|(page, rows)| {
            let of = [("n", rows.len().to_string())];
            let quotes = &rows[..rows.len().min(ROWS_QUOTED)];
            Some(discrepancy(
                "rows-left",
                *page,
                rows.first()?,
                &[],
                quotes,
                &of,
            ))
        });
        pages.chain(rows)
    }
}

/// So many rows that were not taken are quoted for a page.
const ROWS_QUOTED: usize = 5;

/// Numbers of pages as people write them: `3, 7-9`.
pub(crate) fn in_runs(pages: &BTreeSet<u32>) -> String {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for p in pages {
        match runs.last_mut() {
            Some((_, to)) if *to + 1 == *p => *to = *p,
            _ => runs.push((*p, *p)),
        }
    }
    let one = |(a, b): &(u32, u32)| match b - a {
        0 => a.to_string(),
        1 => format!("{a}, {b}"),
        _ => format!("{a}-{b}"),
    };
    runs.iter().map(one).collect::<Vec<_>>().join(", ")
}

// ---------------------------------------------------------------- entries

/// What an entry describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Report,
    Log,
    Sample,
    Layer,
    LayerValue,
    LogLayer,
    Cpt,
    PileTable,
    Friction,
    Tip,
    PileRow,
    PileParam,
    Pressure,
    Cohesion,
    PressureMethod,
    Recommendation,
    Label,
}

/// A value of an entry: a number in the unit of the model with how it was printed, or
/// words.
#[derive(Clone, Debug)]
enum Val {
    /// `scale`: the units of the model in one printed unit; `unit`: as printed.
    Num {
        v: f64,
        p: Printed,
        shown: String,
        scale: f64,
        unit: String,
    },
    Text(String),
}

impl PartialEq for Val {
    fn eq(&self, other: &Val) -> bool {
        match (self, other) {
            (Val::Num { v: a, .. }, Val::Num { v: b, .. }) => {
                (a - b).abs() <= 1e-9 * a.abs().max(1.0)
            }
            (Val::Text(a), Val::Text(b)) => loose(a) == loose(b),
            _ => false,
        }
    }
}

impl Val {
    fn show(&self) -> String {
        match self {
            Val::Num { shown, .. } => shown.clone(),
            Val::Text(t) => t.clone(),
        }
    }

    fn num(&self) -> Option<f64> {
        match self {
            Val::Num { v, .. } => Some(*v),
            Val::Text(_) => None,
        }
    }

    fn text(&self) -> String {
        match self {
            Val::Num { shown, .. } => shown.clone(),
            Val::Text(t) => t.clone(),
        }
    }

    /// The value as the draft would have it.
    fn json(&self) -> Option<Json> {
        match self {
            Val::Num { v, .. } if v.fract() == 0.0 => Some(Json::from(*v as i64)),
            Val::Num { v, .. } => Some(Json::from(*v)),
            Val::Text(t) => Some(
                t.trim()
                    .parse::<u32>()
                    .map_or(Json::from(t.trim()), Json::from),
            ),
        }
    }

    /// Its digits, when it is one number.
    fn digits(&self) -> Option<String> {
        let number = match self {
            Val::Num { shown, .. } => numbers_in(shown).into_iter().next()?,
            Val::Text(t) => {
                let mut all = numbers_in(t);
                let one = all
                    .pop()
                    .filter(|n| all.is_empty() && t.trim().len() == n.len());
                one?
            }
        };
        Some(number.replace('.', ""))
    }

    /// Whether `text` prints the value.
    fn is_in(&self, text: &str) -> bool {
        match self {
            Val::Num { shown, .. } => {
                let digits = |n: &String| n.replace('.', "");
                let own = numbers_in(shown);
                let own = own.first().map(digits);
                own.is_some_and(|own| measured_in(text).iter().any(|n| digits(n) == own))
            }
            Val::Text(t) => loose(text).contains(&loose(t)),
        }
    }
}

/// One thing the report says, from the lines of one reading.
#[derive(Clone, Debug)]
struct Entry {
    kind: Kind,
    key: String,
    what: String,
    page: u32,
    quote: String,
    /// The printed line the quote stands in; the quote itself on a scan.
    line: String,
    scan: bool,
    /// The decimal mark of the report, for the numbers a check computes.
    mark: char,
    fields: BTreeMap<&'static str, Val>,
    /// The fields whose values are printed where the entry was read; none are known on a scan.
    printed: BTreeSet<&'static str>,
    /// Those that share their number with another field, though it is printed once: one of the
    /// two was read out of the column of the other.
    shared: BTreeSet<&'static str>,
    /// The page and the line every field was read in, and all that speak of the thing.
    places: BTreeMap<&'static str, (u32, String)>,
    lines: BTreeSet<(u32, String)>,
}

impl Entry {
    /// Whether the value of `f` is printed for `f`, as far as the line tells.
    fn is_plain(&self, f: &str) -> bool {
        self.printed.contains(f) && !self.shared.contains(f)
    }

    /// Whether `other` reads the number that is `f` here as something else: they differ about
    /// the column it is in, and neither has passed it over.
    fn in_another_column(&self, f: &str, other: &Entry) -> bool {
        let (Some(digits), Some(place)) =
            (self.fields.get(f).and_then(Val::digits), self.places.get(f))
        else {
            return false;
        };
        let once = count_of(&digits, &place.1) == 1;
        let mut theirs = other.fields.iter();
        once && theirs.any(|(g, v)| {
            *g != f
                && other.places.get(g) == Some(place)
                && v.digits().as_ref() == Some(&digits)
                && self.fields.get(g) != Some(v)
        })
    }
}

/// How often `line` prints the number of these digits.
pub(crate) fn count_of(digits: &str, line: &str) -> usize {
    let all = measured_in(line);
    all.iter().filter(|n| n.replace('.', "") == digits).count()
}

/// Whether a text says that a value is beyond a limit, as `>50.0` of what an instrument could not
/// measure: it is read, and there is no number to take.
fn beyond(text: &str) -> bool {
    let mut c = text.trim().chars();
    let sign = c.next().is_some_and(|c| "<>\u{2264}\u{2265}".contains(c));
    let rest = c.as_str().trim_start_matches('=').trim();
    sign && rest.starts_with(|c: char| c.is_ascii_digit())
}

/// Lines become entries: the printed values converted, the problems as discrepancies.
struct Conv<'a> {
    mark: char,
    page: u32,
    what: String,
    quote: String,
    /// The entry the line becomes, once it is known which.
    about: Option<About>,
    out: &'a mut Vec<Discrepancy>,
}

impl Conv<'_> {
    fn fail(&mut self, e: ValueError) {
        let (kind, v) = match e {
            ValueError::Number(t) => ("number-unreadable", t),
            ValueError::Unit(u) => ("unit-unknown", u),
        };
        let d = discrepancy(
            kind,
            self.page,
            &self.what,
            &[v],
            std::slice::from_ref(&self.quote),
            &[],
        );
        let about = self.about.clone();
        self.out.push(Discrepancy { about, ..d });
    }

    /// `text` in `unit` as `quantity` in `to`, rounded to `places` when converted.
    fn qty(
        &mut self,
        quantity: &str,
        text: &str,
        unit: &str,
        to: &str,
        places: u32,
    ) -> Option<Val> {
        if beyond(text) {
            return None;
        }
        match convert(quantity, text, unit, to, places, self.mark) {
            Ok(Some(v)) => Some(Val::Num {
                v: v.v,
                p: v.printed,
                shown: shown(text, unit),
                scale: v.scale,
                unit: unit.trim().to_string(),
            }),
            Ok(None) => None,
            Err(e) => {
                self.fail(e);
                None
            }
        }
    }

    /// The same of a value of the ground, which many reports print as a range (`17,0 \u{2013}
    /// 20,0`): the end that is worse to build on, the `larger` or the smaller, and a remark.
    fn worse(
        &mut self,
        (quantity, to, places): (&str, &str, u32),
        (text, unit): (&str, &str),
        larger: bool,
    ) -> Option<Val> {
        let Some(ends) = range_of(text, self.mark) else {
            return self.qty(quantity, text, unit, to, places);
        };
        let one = &ends[usize::from(larger)];
        let got = self.qty(quantity, one, unit, to, places)?;
        let of = [shown(text, unit), shown(one, unit)];
        let quotes = std::slice::from_ref(&self.quote);
        let d = discrepancy("range-taken", self.page, &self.what, &of, quotes, &[]);
        let about = self.about.clone().map(|(kind, key, _)| (kind, key, "v"));
        self.out.push(Discrepancy { about, ..d });
        Some(got)
    }

    fn mm(&mut self, text: &str, unit: &str) -> Option<Val> {
        let got = self.qty("length", text, unit, "mm", 0)?;
        self.on_earth(got)
    }

    /// The length `got`, when there is one like it: a draft with a point left out of a number
    /// could not be taken at all.
    fn on_earth(&mut self, got: Val) -> Option<Val> {
        if got.num().is_some_and(|v| v.abs() <= HIGHEST_MM) {
            return Some(got);
        }
        self.fail(ValueError::Number(got.show()));
        None
    }

    /// A depth: printed as one, or as a level where that of the ground is `ground`.
    fn depth(&mut self, text: &str, unit: &str, ground: Option<f64>) -> Option<Val> {
        let Some(level) = level_in(text) else {
            return self.mm(text, unit);
        };
        let mut got = self.mm(level, unit)?;
        let (Val::Num { v, .. }, Some(ground)) = (&mut got, ground) else {
            let quotes = std::slice::from_ref(&self.quote);
            let d = discrepancy(
                "level-alone",
                self.page,
                &self.what,
                &[got.show()],
                quotes,
                &[],
            );
            let about = self.about.clone();
            self.out.push(Discrepancy { about, ..d });
            return None;
        };
        *v = ground - *v;
        self.on_earth(got)
    }

    /// A plain number (percent, an index, a safety factor).
    fn plain(&mut self, text: &str) -> Option<Val> {
        if absent(text) || beyond(text) {
            return None;
        }
        match number(text, self.mark) {
            Some(p) => Some(Val::Num {
                v: p.v,
                p,
                shown: text.trim().to_string(),
                scale: 1.0,
                unit: String::new(),
            }),
            None => {
                self.fail(ValueError::Number(text.to_string()));
                None
            }
        }
    }
}

/// A printed value with its unit, for the eyes of the user.
fn shown(text: &str, unit: &str) -> String {
    let (t, u) = (unnamed(text).trim(), unit.trim());
    if u.is_empty() || u == "%" {
        format!("{t}{u}")
    } else {
        format!("{t} {u}")
    }
}

fn put(fields: &mut BTreeMap<&'static str, Val>, k: &'static str, v: Option<Val>) {
    if let Some(v) = v {
        fields.insert(k, v);
    }
}

fn text_val(s: &str) -> Option<Val> {
    (!absent(s)).then(|| Val::Text(s.trim().to_string()))
}

fn install_key(i: PileInstall) -> &'static str {
    match i {
        PileInstall::Driven => "driven",
        PileInstall::Prebored => "prebored",
        PileInstall::Bored => "bored",
    }
}

/// The names of the model for a parameter of a layer, the quantity of its unit, the
/// unit and places of the model.
fn param_of(p: Param) -> (LayerParam, &'static str, &'static str, u32) {
    match p {
        Param::Density | Param::UnitWeight => (LayerParam::GammaKnM3, "unit_weight", "kN/m3", 1),
        Param::WaterContent => (LayerParam::WPct, "percent", "%", 1),
        Param::LiquidityIndex => (LayerParam::Il, "none", "", 2),
        Param::PlasticityIndex => (LayerParam::IpPct, "percent", "%", 1),
        Param::VoidRatio => (LayerParam::E, "none", "", 3),
        Param::Cohesion => (LayerParam::CKpa, "pressure", "kPa", 1),
        Param::FrictionAngle => (LayerParam::PhiDeg, "angle", "deg", 1),
        Param::Modulus => (LayerParam::EMpa, "pressure", "MPa", 1),
        Param::Bearing => (LayerParam::FakKpa, "pressure", "kPa", 1),
        Param::Saturation => (LayerParam::Sr, "none", "", 2),
    }
}

fn param_key(p: LayerParam) -> &'static str {
    match p {
        LayerParam::GammaKnM3 => "gamma_kn_m3",
        LayerParam::WPct => "w_pct",
        LayerParam::Il => "il",
        LayerParam::IpPct => "ip_pct",
        LayerParam::E => "e",
        LayerParam::CKpa => "c_kpa",
        LayerParam::PhiDeg => "phi_deg",
        LayerParam::EMpa => "e_mpa",
        LayerParam::FakKpa => "fak_kpa",
        LayerParam::Sr => "sr",
    }
}

fn kind_key(k: ValueKind) -> &'static str {
    match k {
        ValueKind::Normative => "normative",
        ValueKind::Design => "design",
        ValueKind::Value => "value",
    }
}

/// The unit of a percent or an index as the model may write it: none, or `%`.
fn unitless(quantity: &str, unit: &str) -> String {
    if quantity == "percent" && unit.trim().is_empty() {
        "%".to_string()
    } else {
        unit.to_string()
    }
}

/// The entries whose values stand about on the page, in a heading or a sentence, and not in one
/// line of a table.
const SCATTERED: [Kind; 4] = [
    Kind::Log,
    Kind::PileTable,
    Kind::PressureMethod,
    Kind::Report,
];

/// What the lines of an answer need to know of the rest of the report.
#[derive(Default)]
struct Known {
    holes: Holes,
    /// The layers that some borehole goes through twice, with the key of that borehole.
    twice: BTreeSet<(String, String)>,
}

/// The lines of one answer as entries. `pages` are the pages of the report as shown;
/// `part` the pages of the request. A line whose page is not in the part, or whose
/// quote is not on its page, is left out with a discrepancy.
fn entries_of(
    r: &Reading,
    part: &Part,
    pages: &[PageText],
    known: &Known,
    out: &mut Vec<Discrepancy>,
) -> Vec<Entry> {
    let mark = r.decimal_mark.char();
    let hole = |borehole: &str| known.holes.get(&borehole_key(borehole)).copied();
    let from = |borehole: &str| hole(borehole).and_then(|h| h.from());
    let mut list = Vec::new();
    let page_of = |n: u32| pages.iter().find(|p| p.number == n);
    // The line a quote stands in (a scan: the quote itself; the readings compare them).
    let line_at = |page: u32, quote: &str| -> Option<String> {
        if !part.pages.contains(&page) {
            return None;
        }
        if part.scan {
            return Some(quote.trim().to_string()).filter(|q| !norm(q).is_empty());
        }
        let p = page_of(page)?;
        line_of(&p.lines, quote).or_else(|| line_of(&p.shown, quote))
    };
    let mut entry = |kind: Kind,
                     key: String,
                     what: String,
                     page: u32,
                     quote: &str,
                     fill: &mut dyn FnMut(&mut Conv, &mut BTreeMap<&'static str, Val>),
                     out: &mut Vec<Discrepancy>| {
        let Some(line) = line_at(page, quote) else {
            let mut said = BTreeMap::new();
            let mut c = Conv {
                mark,
                page,
                what: what.clone(),
                quote: quote.to_string(),
                about: None,
                out: &mut Vec::new(),
            };
            fill(&mut c, &mut said);
            let quotes = [quote.to_string()];
            let d = discrepancy("quote-not-found", page, &what, &[], &quotes, &[]);
            out.push(Discrepancy { said, ..d }.about(kind, &key, ""));
            return;
        };
        let mut fields = BTreeMap::new();
        let mut c = Conv {
            mark,
            page,
            what: what.clone(),
            quote: quote.to_string(),
            about: Some((kind, key.clone(), "")),
            out,
        };
        fill(&mut c, &mut fields);
        let around = match page_of(page) {
            Some(p) if SCATTERED.contains(&kind) => p.lines.join(" "),
            _ => line.clone(),
        };
        let stands = |(f, v): (&&'static str, &Val)| v.is_in(&around).then_some(*f);
        let printed = fields.iter().filter_map(stands);
        let printed = if part.scan {
            BTreeSet::new()
        } else {
            printed.collect()
        };
        // In a heading or a sentence one number may well be said of two things.
        let row = !part.scan && !SCATTERED.contains(&kind);
        let same = |d: &String| {
            fields
                .values()
                .filter(|v| v.digits().as_ref() == Some(d))
                .count()
        };
        let share = |(f, v): (&&'static str, &Val)| {
            let digits = v
                .digits()
                .filter(|d| row && same(d) > count_of(d, &line).max(1));
            digits.map(|_| *f)
        };
        let shared = fields.iter().filter_map(share).collect();
        let places = fields.keys().map(|f| (*f, (page, line.clone()))).collect();
        let lines = [(page, line.clone())].into();
        // Copied word for word it stays as it was copied; else it is the line itself.
        let word_for_word = norm(&line).contains(&norm(quote));
        let quote = if word_for_word { quote.trim() } else { &line };
        list.push(Entry {
            kind,
            key,
            what,
            page,
            quote: quote.to_string(),
            line,
            scan: part.scan,
            mark,
            fields,
            printed,
            shared,
            places,
            lines,
        });
    };
    for l in &r.report {
        let key = format!("{:?}/{:?}", l.what, l.place);
        let what = format!("{:?}", l.what).to_lowercase();
        entry(
            Kind::Report,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "text", text_val(&l.text));
                put(f, "number", c.plain(&l.number));
            },
            out,
        );
    }
    for l in &r.logs {
        let key = borehole_key(&l.borehole);
        entry(
            Kind::Log,
            key,
            l.borehole.clone(),
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "label", text_val(&l.borehole));
                put(f, "ground_mm", c.mm(&l.ground, &l.unit));
                let ground = hole(&l.borehole).and_then(|h| h.ground());
                for (k, text) in [("water_mm", &l.water), ("end_mm", &l.end)] {
                    let level = level_in(text).is_some();
                    let got = c.depth(text, &l.unit, ground);
                    let got = got.map(|v| match v {
                        // Water printed below the ground (-1.20) is at a depth of 1.20, and
                        // what stands over it is at the ground.
                        Val::Num {
                            v,
                            p,
                            shown,
                            scale,
                            unit,
                        } => {
                            let v = if level { v.max(0.0) } else { v.abs() };
                            Val::Num {
                                v,
                                p,
                                shown,
                                scale,
                                unit,
                            }
                        }
                        text => text,
                    });
                    put(f, k, got);
                }
                put(f, "lat", text_val(&l.lat));
                put(f, "lon", text_val(&l.lon));
            },
            out,
        );
    }
    for l in &r.samples {
        let what = format!("{}, {}", l.borehole.trim(), shown(&l.from, &l.unit));
        let mut start = None;
        let mut sink = Vec::new();
        {
            let mut c = Conv {
                mark,
                page: l.page,
                what: what.clone(),
                quote: l.quote.clone(),
                about: None,
                out: &mut sink,
            };
            if let Some(Val::Num { v, .. }) = c.depth(&l.from, &l.unit, from(&l.borehole)) {
                start = Some(v as i64);
            }
        }
        let Some(from_mm) = start else {
            out.extend(sink);
            continue;
        };
        let key = format!("{}@{from_mm}", borehole_key(&l.borehole));
        entry(
            Kind::Sample,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "label", text_val(&l.borehole));
                let from = from(&l.borehole);
                put(f, "from_mm", c.depth(&l.from, &l.unit, from));
                put(f, "to_mm", c.depth(&l.to, &l.unit, from));
                put(f, "method", text_val(&l.method));
                put(f, "uscs", text_val(&l.uscs));
                put(f, "blows", text_val(&l.blows));
                put(f, "n", text_val(&l.n));
                put(f, "w_pct", c.plain(&l.w));
                put(f, "ll_pct", c.plain(&l.ll));
                put(f, "pl_pct", c.plain(&l.pl));
                put(f, "pi_pct", c.plain(&l.pi));
                put(
                    f,
                    "gamma_kn_m3",
                    c.qty("unit_weight", &l.gamma, &l.gamma_unit, "kN/m3", 1),
                );
                put(f, "uc_kpa", c.qty("pressure", &l.uc, &l.uc_unit, "kPa", 1));
                put(f, "qu_kpa", c.qty("pressure", &l.qu, &l.qu_unit, "kPa", 1));
            },
            out,
        );
    }
    for l in &r.layers {
        let key = layer_key(&l.layer);
        entry(
            Kind::Layer,
            key,
            layer_name(&l.layer),
            l.page,
            &l.quote,
            &mut |_, f| {
                put(f, "name", text_val(&l.name));
            },
            out,
        );
    }
    for l in &r.layer_values {
        let (param, quantity, to, places) = param_of(l.param);
        let layer = layer_key(&l.layer);
        let key = format!("{layer}/{}/{}", param_key(param), kind_key(l.kind));
        let what = format!("{}, {}", layer_name(&l.layer), l.column.trim());
        entry(
            Kind::LayerValue,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                let unit = unitless(quantity, &l.unit);
                f.insert("layer", Val::Text(layer.clone()));
                f.insert("param", Val::Text(param_key(param).to_string()));
                f.insert("kind", Val::Text(kind_key(l.kind).to_string()));
                // Wet and loose ground is the worse.
                let of_water = [
                    LayerParam::WPct,
                    LayerParam::Il,
                    LayerParam::E,
                    LayerParam::Sr,
                ];
                let v = c.worse(
                    (quantity, to, places),
                    (&l.v, &unit),
                    of_water.contains(&param),
                );
                put(f, "v", v);
            },
            out,
        );
    }
    for l in &r.log_layers {
        let layer = layer_key(&l.layer);
        // A borehole may go through the same layer twice; where layers are called by their soil
        // nothing else tells one from another.
        let of = (borehole_key(&l.borehole), layer.clone());
        let again = !name_in(&layer).is_empty() || known.twice.contains(&of);
        let at = depth_in(&l.top, &l.unit, from(&l.borehole), mark).filter(|_| again);
        let at = at.map_or(String::new(), |t| format!("@{}", t as i64));
        let key = format!("{}/{layer}{at}", borehole_key(&l.borehole));
        let what = format!("{}, {}", l.borehole.trim(), layer_name(&l.layer));
        entry(
            Kind::LogLayer,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "label", text_val(&l.borehole));
                put(f, "layer", text_val(&layer));
                let from = from(&l.borehole);
                put(f, "top_mm", c.depth(&l.top, &l.unit, from));
                put(f, "bottom_mm", c.depth(&l.bottom, &l.unit, from));
                put(f, "thickness_mm", c.mm(&l.thickness, &l.unit));
            },
            out,
        );
    }
    for l in &r.cpt {
        let mut sink = Vec::new();
        let depth = {
            let mut c = Conv {
                mark,
                page: l.page,
                what: l.test.clone(),
                quote: l.quote.clone(),
                about: None,
                out: &mut sink,
            };
            c.mm(&l.depth, &l.depth_unit).and_then(|v| v.num())
        };
        let Some(d) = depth else {
            out.extend(sink);
            continue;
        };
        let key = format!("{}@{}", l.test.trim(), d as i64);
        let what = format!("{}, {}", l.test.trim(), shown(&l.depth, &l.depth_unit));
        entry(
            Kind::Cpt,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "label", text_val(&l.test));
                put(f, "depth_mm", c.mm(&l.depth, &l.depth_unit));
                put(f, "qc_mpa", c.qty("pressure", &l.qc, &l.qc_unit, "MPa", 3));
                put(f, "fs_kpa", c.qty("pressure", &l.fs, &l.fs_unit, "kPa", 1));
                put(f, "u2_kpa", c.qty("pressure", &l.u2, &l.u2_unit, "kPa", 1));
            },
            out,
        );
    }
    for l in &r.pile_tables {
        let key = format!("{}/{}", borehole_key(&l.borehole), install_key(l.install));
        let what = format!("{}, {}", l.borehole.trim(), install_key(l.install));
        entry(
            Kind::PileTable,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "label", text_val(&l.borehole));
                let from = from(&l.borehole);
                put(
                    f,
                    "friction_from_mm",
                    c.depth(&l.friction_from, &l.unit, from),
                );
                put(
                    f,
                    "concrete_t_m3",
                    c.qty("unit_weight", &l.concrete, &l.concrete_unit, "t/m3", 2),
                );
                put(f, "fs", text_val(&l.fs));
            },
            out,
        );
    }
    for l in &r.pile_friction {
        let mut sink = Vec::new();
        let ground = from(&l.borehole);
        let from = {
            let mut c = Conv {
                mark,
                page: l.page,
                what: l.borehole.clone(),
                quote: l.quote.clone(),
                about: None,
                out: &mut sink,
            };
            c.depth(&l.from, &l.unit, ground).and_then(|v| v.num())
        };
        let Some(from) = from else {
            out.extend(sink);
            continue;
        };
        let key = format!(
            "{}/{}@{}",
            borehole_key(&l.borehole),
            install_key(l.install),
            from as i64
        );
        let what = format!(
            "{}, {}, {}",
            l.borehole.trim(),
            install_key(l.install),
            shown(&l.from, &l.unit)
        );
        entry(
            Kind::Friction,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "from_mm", c.depth(&l.from, &l.unit, ground));
                put(f, "to_mm", c.depth(&l.to, &l.unit, ground));
                put(f, "v", c.qty("force_per_length", &l.v, &l.v_unit, "t/m", 2));
            },
            out,
        );
    }
    for l in &r.pile_tips {
        let mut sink = Vec::new();
        let ground = from(&l.borehole);
        let tip = {
            let mut c = Conv {
                mark,
                page: l.page,
                what: l.borehole.clone(),
                quote: l.quote.clone(),
                about: None,
                out: &mut sink,
            };
            c.depth(&l.tip, &l.unit, ground).and_then(|v| v.num())
        };
        let Some(tip) = tip else {
            out.extend(sink);
            continue;
        };
        let key = format!(
            "{}/{}@{}",
            borehole_key(&l.borehole),
            install_key(l.install),
            tip as i64
        );
        let what = format!(
            "{}, {}, {}",
            l.borehole.trim(),
            install_key(l.install),
            shown(&l.tip, &l.unit)
        );
        entry(
            Kind::Tip,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "tip_mm", c.depth(&l.tip, &l.unit, ground));
                put(
                    f,
                    "qsf_t_per_m",
                    c.qty("force_per_length", &l.qsf_per_m, &l.qsf_unit, "t/m", 2),
                );
                put(
                    f,
                    "qb_t_m2",
                    c.qty("pressure", &l.qb, &l.qb_unit, "t/m2", 2),
                );
            },
            out,
        );
    }
    for l in &r.pile_rows {
        let mut sink = Vec::new();
        let ground = from(&l.borehole);
        let (size, tip) = {
            let mut c = Conv {
                mark,
                page: l.page,
                what: l.borehole.clone(),
                quote: l.quote.clone(),
                about: None,
                out: &mut sink,
            };
            (
                c.mm(&l.size, &l.size_unit).and_then(|v| v.num()),
                c.depth(&l.tip, &l.tip_unit, ground).and_then(|v| v.num()),
            )
        };
        let (Some(size), Some(tip)) = (size, tip) else {
            out.extend(sink);
            continue;
        };
        let shape = match l.shape {
            Shape::Square => "square",
            Shape::Round => "round",
        };
        let key = format!(
            "{}/{}/{shape}{}@{}",
            borehole_key(&l.borehole),
            install_key(l.install),
            size as i64,
            tip as i64
        );
        let what = format!(
            "{}, {} {}, {}",
            l.borehole.trim(),
            shape,
            shown(&l.size, &l.size_unit),
            shown(&l.tip, &l.tip_unit)
        );
        entry(
            Kind::PileRow,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                f.insert("shape", Val::Text(shape.to_string()));
                put(f, "size_mm", c.mm(&l.size, &l.size_unit));
                put(f, "tip_mm", c.depth(&l.tip, &l.tip_unit, ground));
                put(f, "qsf_t", c.qty("force", &l.qsf, &l.force_unit, "t", 2));
                put(f, "qeb_t", c.qty("force", &l.qeb, &l.force_unit, "t", 2));
                put(f, "wp_t", c.qty("force", &l.wp, &l.force_unit, "t", 2));
                put(f, "qu_t", c.qty("force", &l.qu, &l.force_unit, "t", 2));
                for (i, cell) in l.qa.iter().take(QA_KEYS.len()).enumerate() {
                    put(f, QA_KEYS[i].0, c.plain(&cell.fs));
                    put(
                        f,
                        QA_KEYS[i].1,
                        c.qty("force", &cell.v, &l.force_unit, "t", 2),
                    );
                }
            },
            out,
        );
    }
    for l in &r.pile_params {
        let key = format!("{}/{}", layer_key(&l.layer), install_key(l.install));
        let what = format!("{}, {}", layer_name(&l.layer), install_key(l.install));
        entry(
            Kind::PileParam,
            key,
            what,
            l.page,
            &l.quote,
            &mut |c, f| {
                let kpa = ("pressure", "kPa", 1);
                put(f, "qsik_kpa", c.worse(kpa, (&l.qsik, &l.unit), false));
                put(f, "qpk_kpa", c.worse(kpa, (&l.qpk, &l.unit), false));
            },
            out,
        );
    }
    for (kind, rows) in [
        (
            Kind::Pressure,
            r.pressures
                .iter()
                .map(|l| {
                    (
                        &l.borehole,
                        &l.depth,
                        &l.depth_unit,
                        &l.qa,
                        &l.unit,
                        l.page,
                        &l.quote,
                    )
                })
                .collect::<Vec<_>>(),
        ),
        (
            Kind::Cohesion,
            r.cohesions
                .iter()
                .map(|l| {
                    (
                        &l.borehole,
                        &l.depth,
                        &l.depth_unit,
                        &l.c,
                        &l.unit,
                        l.page,
                        &l.quote,
                    )
                })
                .collect(),
        ),
    ] {
        for (bh, depth, depth_unit, v, unit, page, quote) in rows {
            let mut sink = Vec::new();
            let ground = from(bh);
            let d = {
                let mut c = Conv {
                    mark,
                    page,
                    what: bh.clone(),
                    quote: quote.clone(),
                    about: None,
                    out: &mut sink,
                };
                c.depth(depth, depth_unit, ground).and_then(|v| v.num())
            };
            let Some(d) = d else {
                out.extend(sink);
                continue;
            };
            let key = format!("{}@{}", borehole_key(bh), d as i64);
            let what = format!("{}, {}", bh.trim(), shown(depth, depth_unit));
            entry(
                kind,
                key,
                what,
                page,
                quote,
                &mut |c, f| {
                    put(f, "label", text_val(bh));
                    put(f, "depth_mm", c.depth(depth, depth_unit, ground));
                    put(f, "v", c.worse(("pressure", "t/m2", 2), (v, unit), false));
                },
                out,
            );
        }
    }
    for l in &r.pressure_methods {
        let key = borehole_key(&l.borehole);
        entry(
            Kind::PressureMethod,
            key,
            l.borehole.trim().to_string(),
            l.page,
            &l.quote,
            &mut |c, f| {
                put(f, "formula", text_val(&l.formula));
                put(f, "b_mm", c.mm(&l.b, &l.size_unit));
                put(f, "l_mm", c.mm(&l.l, &l.size_unit));
                put(f, "fs", c.plain(&l.fs));
            },
            out,
        );
    }
    for l in &r.labels {
        let key = format!("{}/{}", l.page, borehole_key(&l.label));
        entry(
            Kind::Label,
            key,
            l.label.trim().to_string(),
            l.page,
            &l.quote,
            &mut |_, f| {
                put(f, "label", text_val(&l.label));
            },
            out,
        );
    }
    for l in &r.recommendations {
        let key = format!("{}/{}", l.page, norm(&l.text));
        let ok = part.pages.contains(&l.page)
            && (part.scan
                || page_of(l.page).is_some_and(|p| {
                    found_across_loosely(&p.lines, &l.text)
                        || found_across_loosely(&p.shown, &l.text)
                }));
        let what = l.text.chars().take(60).collect::<String>();
        if !ok {
            out.push(discrepancy(
                "quote-not-found",
                l.page,
                &what,
                &[],
                std::slice::from_ref(&l.text),
                &[],
            ));
            continue;
        }
        let mut fields = BTreeMap::new();
        fields.insert("text", Val::Text(l.text.trim().to_string()));
        list.push(Entry {
            kind: Kind::Recommendation,
            key,
            what,
            page: l.page,
            quote: l.text.trim().to_string(),
            line: l.text.trim().to_string(),
            scan: part.scan,
            mark,
            fields,
            printed: BTreeSet::new(),
            shared: BTreeSet::new(),
            places: BTreeMap::new(),
            lines: BTreeSet::new(),
        });
    }
    list
}

/// The fields of the allowable loads of a row, for up to four safety factors.
const QA_KEYS: [(&str, &str); 4] = [
    ("fs1", "qa1_t"),
    ("fs2", "qa2_t"),
    ("fs3", "qa3_t"),
    ("fs4", "qa4_t"),
];

/// The entries of a reading, one per thing: the lines about one thing (a sample in the
/// log and in the summary of the laboratory) are joined; a value two lines print
/// differently is a `report-conflict`.
fn merge(list: Vec<Entry>, out: &mut Vec<Discrepancy>) -> BTreeMap<(Kind, String), Entry> {
    let mut map: BTreeMap<(Kind, String), Entry> = BTreeMap::new();
    for e in list {
        match map.get_mut(&(e.kind, e.key.clone())) {
            None => {
                map.insert((e.kind, e.key.clone()), e);
            }
            Some(have) => {
                have.lines.extend(e.lines.iter().cloned());
                for (k, v) in e.fields.clone() {
                    // Of two numbers the one that is no neighbour's is the one of this column.
                    let better = !have.is_plain(k) && e.is_plain(k);
                    match have.fields.get(k) {
                        Some(old) if *old == v && better => take_over(have, k, &e),
                        Some(old) if *old == v => {}
                        Some(_) if have.is_plain(k) && e.shared.contains(k) => {}
                        None => take_over(have, k, &e),
                        Some(_) if better && have.shared.contains(k) => take_over(have, k, &e),
                        // At one depth there may be a test and a bag of soil, and each goes down as
                        // far as it does.
                        Some(old) if e.kind == Kind::Sample && k == "to_mm" => {
                            if v.num() < old.num() {
                                take_over(have, k, &e);
                            }
                        }
                        // The name of a site or a laboratory is written in many ways.
                        Some(Val::Text(_)) if k == "label" || e.kind == Kind::Report => {}
                        Some(old) => {
                            let d = discrepancy(
                                "report-conflict",
                                e.page,
                                &format!("{}, {}", have.what, field_name(k)),
                                &[old.show(), v.show()],
                                &[have.quote.clone(), e.quote.clone()],
                                &[],
                            );
                            out.push(d.of(have, k).given(&[old.json(), v.json()]));
                        }
                    }
                }
            }
        }
    }
    map
}

/// Puts the field `k` of `from` in the place of that of `to`, with what is known of it.
fn take_over(to: &mut Entry, k: &'static str, from: &Entry) {
    let sets = [
        (&mut to.printed, &from.printed),
        (&mut to.shared, &from.shared),
    ];
    for (own, theirs) in sets {
        own.remove(k);
        own.extend(theirs.get(k));
    }
    to.fields
        .extend(from.fields.get_key_value(k).map(|(k, v)| (*k, v.clone())));
    to.places
        .extend(from.places.get_key_value(k).map(|(k, v)| (*k, v.clone())));
}

/// The name of a layer in the key of an entry, whose parts a slash parts.
pub(crate) fn layer_key(name: &str) -> String {
    name.trim().replace(['/', '@'], "\u{2215}")
}

/// A layer of the report as the user reads it (`layer 1` in the words of `data/messages_ru.json`).
fn layer_name(id: &str) -> String {
    texts()
        .get("layer")
        .map_or_else(|| id.trim().to_string(), |t| t.replace("{id}", id.trim()))
}

/// The name of a field for the user.
fn field_name(k: &str) -> &str {
    match k {
        "w_pct" => "w",
        "ll_pct" => "LL",
        "pl_pct" => "PL",
        "pi_pct" => "PI",
        "n" => "N",
        "il" => "IL",
        "gamma_kn_m3" => "\u{3b3}",
        "uc_kpa" => "qu (pocket)",
        "qu_kpa" => "qu",
        "to_mm" => "to",
        "from_mm" => "from",
        "ground_mm" => "ground",
        "water_mm" => "water",
        "end_mm" => "end",
        "top_mm" => "top",
        "bottom_mm" => "bottom",
        "thickness_mm" => "thickness",
        "qc_mpa" => "qc",
        "fs_kpa" => "fs",
        "u2_kpa" => "u2",
        "qsf_t" => "Qsf",
        "qeb_t" => "Qeb",
        "wp_t" => "Wp",
        "qu_t" => "Qu",
        "qsik_kpa" => "qsik",
        "qpk_kpa" => "qpk",
        "qsf_t_per_m" => "Qsf/m",
        "qb_t_m2" => "qb",
        "concrete_t_m3" => "concrete",
        "friction_from_mm" => "friction from",
        "b_mm" => "B",
        "l_mm" => "L",
        other => other,
    }
}

// ---------------------------------------------------------------- two readings

type Entries = BTreeMap<(Kind, String), Entry>;

/// What only checks the rest of a report: the draft has no place for it, so nobody is asked which
/// of two readings of it is right.
const BESIDE: [Kind; 2] = [Kind::PileRow, Kind::Cohesion];

/// A thing two readings see otherwise, and the page does not tell which of them is right.
struct Open {
    at: (Kind, String),
    /// Its fields as the second reading has them, where the two differ.
    theirs: Vec<(&'static str, Option<Val>)>,
    /// What to ask the user, when nothing else tells.
    asks: Vec<Discrepancy>,
}

/// Whether the other reading has nothing at all from the line of the entry `x`, which prints
/// what `x` says: it passed the line over, and there is nothing to choose between.
fn passed_over(x: &Entry, other: &Entries) -> bool {
    let values = x.fields.iter().filter(|(_, v)| v.num().is_some());
    // The safety factors of a row stand over their columns.
    let of_row = |f: &&&str| x.kind != Kind::PileRow || !f.starts_with("fs");
    let mut values = values.map(|(f, _)| f).filter(of_row);
    let same_line = |e: &&Entry| e.kind == x.kind && e.page == x.page && e.line == x.line;
    !x.scan && values.all(|f| x.printed.contains(f)) && !other.values().any(|e| same_line(&e))
}

/// The remarks on the lines of one reading (`own`, what came of them) without those the other
/// reading has made good, and how many these are: a line whose quote is not on the page, a
/// number or a unit that is none, where the other has the same thing with a quote that is there
/// and no such trouble.
fn not_made_good(
    remarks: Vec<Discrepancy>,
    own: &Entries,
    (other, others): (&Entries, &[Discrepancy]),
) -> (Vec<Discrepancy>, usize) {
    let before = remarks.len();
    let trouble = ["quote-not-found", "number-unreadable", "unit-unknown"];
    let trouble = |d: &Discrepancy| trouble.contains(&d.kind.as_str());
    // Two lines that say the same to the other reading, which has seen both.
    let agree = |d: &Discrepancy| {
        let Some((kind, key, _)) = d.about.as_ref().filter(|_| d.kind == "report-conflict") else {
            return false;
        };
        let at = (*kind, key.clone());
        let seen = |(e, there): (&Entry, &Entry)| e.lines.is_subset(&there.lines);
        let both = own.get(&at).zip(other.get(&at));
        let same = |o: &Discrepancy| (&o.kind, &o.about) == (&d.kind, &d.about);
        both.is_some_and(seen) && !others.iter().any(same)
    };
    let same = |d: &Discrepancy, kind: Kind, key: &str| {
        let of = d.about.as_ref();
        of.is_some_and(|(k, of, _)| (*k, of.as_str()) == (kind, key))
    };
    let made_good = |d: &Discrepancy| {
        let Some((kind, key, _)) = d.about.as_ref().filter(|_| trouble(d)) else {
            return false;
        };
        let at = (*kind, key.clone());
        let Some(there) = other.get(&at) else {
            return false;
        };
        let more = own.get(&at).is_none_or(|e| {
            let kept = e.fields.keys().all(|f| there.fields.contains_key(f));
            kept && there.fields.len() > e.fields.len()
        });
        more && !others.iter().any(|o| trouble(o) && same(o, *kind, key))
    };
    // What a line said without a quote stands in another with one, whoever read that.
    let quoted = |d: &Discrepancy| {
        let Some((kind, key, _)) = d.about.as_ref().filter(|_| !d.said.is_empty()) else {
            return false;
        };
        let at = (*kind, key.clone());
        let mut all = [own, other].into_iter().filter_map(|of| of.get(&at));
        all.any(|e| d.said.iter().all(|(f, v)| e.fields.get(f) == Some(v)))
    };
    let good = |d: &Discrepancy| made_good(d) || agree(d) || quoted(d);
    let left: Vec<Discrepancy> = remarks.into_iter().filter(|d| !good(d)).collect();
    let good = before - left.len();
    (left, good)
}

/// The two readings compared thing by thing; what goes into the draft: the first
/// reading, with what only the second found; how many differences the page itself has
/// settled, and those it has not. Of a page that one of them has `lost`, the other alone is
/// heard.
fn compare(
    a: &Entries,
    b: &Entries,
    lost: &Lost,
    out: &mut Vec<Discrepancy>,
) -> (Entries, usize, Vec<Open>) {
    let mut merged = a.clone();
    let mut settled = 0;
    let mut open = Vec::new();
    let keys: BTreeSet<&(Kind, String)> = a.keys().chain(b.keys()).collect();
    // Layers without numbers each reading calls in its own words: one of them is heard.
    let named = |of: &Entries, e: &Entry| {
        let by_name = |e: &Entry| {
            e.kind == Kind::LogLayer
                && get(e, "layer").is_some_and(|l| !name_in(&l.text()).is_empty())
        };
        let borehole = e.key.split('/').next().unwrap_or("");
        let own = prefixed(of, Kind::LogLayer, &format!("{borehole}/"));
        by_name(e) && own.into_iter().any(by_name)
    };
    for key in keys {
        // A name, a sentence of the report: each reading takes what it finds worth taking, and
        // whether it is there its quote has said.
        let free = matches!(key.0, Kind::Label | Kind::Recommendation | Kind::Report)
            || BESIDE.contains(&key.0);
        match (a.get(key), b.get(key)) {
            (Some(_), None) if free => {}
            (Some(x), None) if named(b, x) => settled += 1,
            (None, Some(y)) if named(a, y) => {}
            (Some(x), None) if lost.second.contains(&x.page) => {}
            (None, Some(y)) if free => {
                merged.insert(key.clone(), y.clone());
            }
            (Some(x), None) if passed_over(x, b) => settled += 1,
            (Some(x), None) => out.push(
                discrepancy(
                    "reading-first-only",
                    x.page,
                    &x.what,
                    &[],
                    std::slice::from_ref(&x.quote),
                    &[],
                )
                .of(x, ""),
            ),
            (None, Some(y)) => {
                if passed_over(y, a) {
                    settled += 1;
                } else if !lost.first.contains(&y.page) {
                    out.push(
                        discrepancy(
                            "reading-second-only",
                            y.page,
                            &y.what,
                            &[],
                            std::slice::from_ref(&y.quote),
                            &[],
                        )
                        .of(y, ""),
                    );
                }
                merged.insert(key.clone(), y.clone());
            }
            (Some(x), Some(y)) => {
                let Some(m) = merged.get_mut(key) else {
                    continue;
                };
                let (by_page, differ) = compare_fields(x, y, m);
                settled += by_page;
                let agree = differ.theirs.is_empty() && differ.asks.is_empty();
                open.extend((!agree).then_some(differ));
                // A scan has no text to look a quote up in: the numbers of the line must agree,
                // when nothing was said of its values.
                if x.scan && agree && numbers_in(&x.quote) != numbers_in(&y.quote) {
                    let quotes = [x.quote.clone(), y.quote.clone()];
                    let d = discrepancy("scan-quote", x.page, &x.what, &quotes, &quotes, &[]);
                    out.push(d.of(x, ""));
                }
            }
            (None, None) => {}
        }
    }
    (merged, settled, open)
}

/// Compares what two readings say of one thing; `m` is what goes into the draft, the first of
/// them. How many of their differences the page has settled, and what it has not.
fn compare_fields(x: &Entry, y: &Entry, m: &mut Entry) -> (usize, Open) {
    let mut settled = 0;
    let mut open = Open {
        at: (x.kind, x.key.clone()),
        theirs: Vec::new(),
        asks: Vec::new(),
    };
    let fields: BTreeSet<&'static str> = x.fields.keys().chain(y.fields.keys()).copied().collect();
    for f in fields {
        if f == "label" || (x.kind == Kind::Report && f == "text") {
            continue;
        }
        let what = if f == "v" {
            x.what.clone()
        } else {
            format!("{}, {}", x.what, field_name(f))
        };
        let (u, v) = (x.fields.get(f), y.fields.get(f));
        // What the second reading says, when the page tells that it is right.
        let theirs = |m: &mut Entry| match y.fields.contains_key(f) {
            true => take_over(m, f, y),
            false => {
                m.fields.remove(f);
            }
        };
        let columns = match (u, v) {
            (Some(u), Some(v)) if u == v => continue,
            (Some(_), Some(_)) => match (x.is_plain(f), y.is_plain(f)) {
                (true, false) => {
                    settled += 1;
                    continue;
                }
                (false, true) => {
                    theirs(m);
                    settled += 1;
                    continue;
                }
                _ => true,
            },
            // A number that is something else to the other reading.
            (Some(_), None) if x.in_another_column(f, y) => {
                if x.shared.contains(f) {
                    theirs(m);
                    settled += 1;
                    continue;
                }
                true
            }
            (None, Some(_)) if y.in_another_column(f, x) => {
                if y.shared.contains(f) {
                    settled += 1;
                    continue;
                }
                true
            }
            _ => false,
        };
        let quotes = [x.quote.clone(), y.quote.clone()];
        let ask = if columns {
            let shown = [u, v].map(|v| v.map_or("\u{2014}".to_string(), Val::show));
            let given =
                [u, v].map(|v| Some(v.map_or(Json::Null, |v| v.json().unwrap_or_default())));
            open.theirs.push((f, v.cloned()));
            let d = discrepancy("reading-mismatch", x.page, &what, &shown, &quotes, &[]);
            d.of(x, f).given(&given)
        } else {
            // One has passed it over: it is taken, and the user asked when it is not to be seen.
            let (e, quote) = match u {
                Some(_) => (x, &quotes[..1]),
                None => {
                    theirs(m);
                    (y, &quotes[1..])
                }
            };
            if e.printed.contains(f) {
                settled += 1;
                continue;
            }
            let kind = match u {
                Some(_) => "reading-first-only",
                None => "reading-second-only",
            };
            let d = discrepancy(kind, e.page, &what, &[], quote, &[]);
            d.of(e, f).given(&[u.or(v).and_then(Val::json)])
        };
        open.asks.push(ask);
    }
    if BESIDE.contains(&x.kind) {
        open.asks.clear();
    }
    (settled, open)
}

/// Lets the report say itself which of two readings of a thing is right, where the page does not
/// (PR 6.9): the one with which more of its own sums come out and fewer of its values are beyond
/// their limits, for a number read out of the next column breaks them. What is not told so is
/// asked of the user, and the first reading stays in the draft meanwhile. How many differences
/// were settled.
fn by_its_sums(
    merged: &mut Entries,
    open: Vec<Open>,
    boreholes: &BTreeMap<String, String>,
    out: &mut Vec<Discrepancy>,
) -> usize {
    let beyond = |e: &Entry| {
        let is = |(field, lo, hi): &&(&'static str, f64, f64)| {
            let v = match (e.kind, get(e, "param")) {
                (Kind::Sample, _) => num_of(e, field),
                (Kind::LayerValue, Some(Val::Text(p))) if p == field => num_of(e, "v"),
                _ => None,
            };
            v.is_some_and(|v| v < *lo || v > *hi)
        };
        SAMPLE_LIMITS.iter().filter(is).count()
    };
    let faults = |m: &Entries| {
        let mut all = Vec::new();
        check_report(m, boreholes, &mut all);
        all.len() + m.values().map(beyond).sum::<usize>()
    };
    let mut settled = 0;
    for o in open {
        let (ours, first) = (faults(merged), merged.get(&o.at).cloned());
        if let Some(m) = merged.get_mut(&o.at).filter(|_| !o.theirs.is_empty()) {
            for (f, v) in o.theirs {
                m.fields.remove(f);
                m.fields.extend(v.map(|v| (f, v)));
            }
        }
        let second = faults(merged);
        if ours <= second {
            merged.extend(first.map(|e| (o.at, e)));
        }
        if ours == second {
            out.extend(o.asks);
        } else {
            settled += o.asks.len();
        }
    }
    settled
}

// ---------------------------------------------------------------- the checks of the report

fn get<'a>(e: &'a Entry, k: &str) -> Option<&'a Val> {
    e.fields.get(k)
}

fn num_of(e: &Entry, k: &str) -> Option<f64> {
    get(e, k).and_then(Val::num)
}

/// Half a unit of the last printed digit of a value, in the units of the model.
fn half(e: &Entry, k: &str) -> f64 {
    match get(e, k) {
        Some(Val::Num { p, scale, .. }) => p.half_unit() * scale,
        _ => 0.0,
    }
}

/// A number for the user: as few decimals as it needs, at most `places`.
fn fmt(v: f64, places: u32) -> String {
    let s = format!("{:.*}", places as usize, v);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// A number a check computed, as the report would print it next to `field` of `e`: its
/// decimal mark and the unit printed with that field.
fn as_printed(e: &Entry, field: &str, v: f64, places: u32) -> String {
    let n = fmt(v, places).replace('.', &e.mark.to_string());
    match get(e, field) {
        Some(Val::Num { unit, .. }) => shown(&n, unit),
        _ => n,
    }
}

/// A laboratory calculates with more digits than it prints: sums within this part of their value
/// come out.
const OF_SUMS: f64 = 5e-4;

/// `printed` against the value of a formula: a discrepancy when they differ by more than
/// `tolerance` (the rounding of the printed numbers it rests on) and [`OF_SUMS`].
#[allow(clippy::too_many_arguments)]
fn arithmetic(
    e: &Entry,
    field: &'static str,
    computed: f64,
    tolerance: f64,
    formula: &str,
    places: u32,
    out: &mut Vec<Discrepancy>,
) {
    let Some(printed) = get(e, field) else { return };
    let Some(v) = printed.num() else { return };
    if (v - computed).abs() > tolerance + OF_SUMS * computed.abs() + 1e-9 {
        let d = discrepancy(
            "arithmetic",
            e.page,
            &format!("{}, {}", e.what, field_name(field)),
            &[printed.show(), as_printed(e, field, computed, places)],
            std::slice::from_ref(&e.quote),
            &[("formula", formula.to_string())],
        );
        let off = (v - computed).abs() / computed.abs().max(1e-9);
        out.push(Discrepancy { off, ..d }.of(e, field));
    }
}

/// The report checked against itself: the plasticity index, the blows of an SPT,
/// the limits of a sample, the thickness of a layer, the friction and the capacity of
/// piles, the pressure by its formula, the number of boreholes, the object of the
/// introduction and of the certification, every borehole a page names.
fn check_report(m: &Entries, boreholes: &BTreeMap<String, String>, out: &mut Vec<Discrepancy>) {
    let of = |k: Kind| m.values().filter(move |e| e.kind == k);
    // Samples.
    for e in of(Kind::Sample) {
        if let (Some(ll), Some(pl), Some(pi)) =
            (num_of(e, "ll_pct"), num_of(e, "pl_pct"), get(e, "pi_pct"))
        {
            let tol = 0.1 + half(e, "ll_pct") + half(e, "pl_pct") + half(e, "pi_pct");
            if (pi.num().unwrap_or(0.0) - (ll - pl)).abs() > tol + 1e-9 {
                let d = discrepancy(
                    "pi-mismatch",
                    e.page,
                    &e.what,
                    &[pi.show(), as_printed(e, "pi_pct", ll - pl, 2)],
                    std::slice::from_ref(&e.quote),
                    &[],
                );
                out.push(d.of(e, ""));
            }
        }
        if let (Some(Val::Text(b)), Some(Val::Text(n))) = (get(e, "blows"), get(e, "n")) {
            if let (Ok(s), Ok(nv)) = (spt(b, ""), n.trim().parse::<u32>()) {
                if let Some(sum) = s.sum_of_last_two.filter(|x| *x != nv) {
                    let d = discrepancy(
                        "spt-sum",
                        e.page,
                        &e.what,
                        &[n.clone(), sum.to_string()],
                        std::slice::from_ref(&e.quote),
                        &[],
                    );
                    out.push(d.of(e, "n").given(&[Some(nv.into()), Some(sum.into())]));
                }
            }
        }
    }
    // Layers in boreholes: the printed thickness is the bottom less the top.
    for e in of(Kind::LogLayer) {
        let (Some(t), Some(b), Some(th)) = (
            num_of(e, "top_mm"),
            num_of(e, "bottom_mm"),
            get(e, "thickness_mm"),
        ) else {
            continue;
        };
        let tol = half(e, "top_mm") + half(e, "bottom_mm") + half(e, "thickness_mm");
        let v = th.num().unwrap_or(0.0);
        if (v - (b - t)).abs() > tol + 1e-6 {
            let scale = match th {
                Val::Num { scale, .. } if *scale > 0.0 => *scale,
                _ => 1.0,
            };
            let d = discrepancy(
                "thickness",
                e.page,
                &e.what,
                &[th.show(), as_printed(e, "thickness_mm", (b - t) / scale, 2)],
                std::slice::from_ref(&e.quote),
                &[],
            );
            out.push(d.of(e, ""));
        }
    }
    // Piles: the friction down to a tip is the friction of the layers from where it
    // starts, by their share; a row of capacity follows from the tip of its depth.
    for t in of(Kind::PileTable) {
        let prefix = format!("{}@", t.key);
        let from = num_of(t, "friction_from_mm");
        let layers: Vec<&Entry> = m
            .range((Kind::Friction, prefix.clone())..)
            .take_while(|((k, key), _)| *k == Kind::Friction && key.starts_with(&prefix))
            .map(|(_, e)| e)
            .collect();
        let tips: Vec<&Entry> = m
            .range((Kind::Tip, prefix.clone())..)
            .take_while(|((k, key), _)| *k == Kind::Tip && key.starts_with(&prefix))
            .map(|(_, e)| e)
            .collect();
        for tip in &tips {
            let (Some(z), Some(from)) = (num_of(tip, "tip_mm"), from) else {
                continue;
            };
            let mut sum = 0.0;
            let mut tol = half(tip, "qsf_t_per_m");
            for l in &layers {
                let (Some(a), Some(b), Some(v)) =
                    (num_of(l, "from_mm"), num_of(l, "to_mm"), num_of(l, "v"))
                else {
                    continue;
                };
                let overlap = (z.min(b) - from.max(a)).max(0.0);
                if b > a && overlap > 0.0 {
                    let share = overlap / (b - a);
                    sum += v * share;
                    tol += half(l, "v") * share;
                }
            }
            arithmetic(
                tip,
                "qsf_t_per_m",
                sum,
                tol,
                "\u{3a3} fs \u{b7} share",
                2,
                out,
            );
        }
        let concrete = num_of(t, "concrete_t_m3");
        let rows: Vec<&Entry> = {
            let p = format!("{}/", t.key);
            m.range((Kind::PileRow, p.clone())..)
                .take_while(|((k, key), _)| *k == Kind::PileRow && key.starts_with(&p))
                .map(|(_, e)| e)
                .collect()
        };
        for r in rows {
            let (Some(size), Some(z)) = (num_of(r, "size_mm"), num_of(r, "tip_mm")) else {
                continue;
            };
            let round = matches!(get(r, "shape"), Some(Val::Text(s)) if s == "round");
            let d = size / 1000.0;
            let (perimeter, area) = if round {
                (std::f64::consts::PI * d, std::f64::consts::PI * d * d / 4.0)
            } else {
                (4.0 * d, d * d)
            };
            if let Some(tip) = tips.iter().find(|x| num_of(x, "tip_mm") == Some(z)) {
                if let Some(q) = num_of(tip, "qsf_t_per_m") {
                    let tol = half(tip, "qsf_t_per_m") * perimeter + half(r, "qsf_t");
                    arithmetic(
                        r,
                        "qsf_t",
                        q * perimeter,
                        tol,
                        "Qsf/m \u{b7} perimeter",
                        2,
                        out,
                    );
                }
                if let Some(qb) = num_of(tip, "qb_t_m2") {
                    let tol = half(tip, "qb_t_m2") * area + half(r, "qeb_t");
                    arithmetic(r, "qeb_t", qb * area, tol, "qb \u{b7} area", 2, out);
                }
            }
            if let Some(c) = concrete {
                let tol = half(t, "concrete_t_m3") * area * z / 1000.0 + half(r, "wp_t");
                arithmetic(
                    r,
                    "wp_t",
                    c * area * z / 1000.0,
                    tol,
                    "concrete \u{b7} area \u{b7} length",
                    2,
                    out,
                );
            }
            if let (Some(qsf), Some(qeb), Some(wp)) =
                (num_of(r, "qsf_t"), num_of(r, "qeb_t"), num_of(r, "wp_t"))
            {
                let tol = half(r, "qsf_t") + half(r, "qeb_t") + half(r, "wp_t") + half(r, "qu_t");
                arithmetic(
                    r,
                    "qu_t",
                    qsf + qeb - wp,
                    tol,
                    "Qsf + Qeb \u{2212} Wp",
                    2,
                    out,
                );
            }
            if let Some(qu) = num_of(r, "qu_t") {
                for (fs_key, qa_key) in QA_KEYS {
                    let Some(fs) = num_of(r, fs_key).filter(|f| *f > 0.0) else {
                        continue;
                    };
                    let tol = half(r, "qu_t") / fs + half(r, qa_key);
                    let label = format!(
                        "Qa FS {}",
                        get(r, fs_key).map(Val::show).unwrap_or_default()
                    );
                    if let Some(printed) = get(r, qa_key) {
                        let v = printed.num().unwrap_or(0.0);
                        if (v - qu / fs).abs() > tol + 1e-9 {
                            out.push(discrepancy(
                                "arithmetic",
                                r.page,
                                &format!("{}, {label}", r.what),
                                &[printed.show(), as_printed(r, qa_key, qu / fs, 2)],
                                std::slice::from_ref(&r.quote),
                                &[("formula", "Qu / FS".to_string())],
                            ));
                        }
                    }
                }
            }
        }
    }
    // Pressures by the formula the report names: Skempton, qa = c Nc / FS with
    // Nc = 5 (1 + 0.2 B/L) (1 + 0.2 Df/B), Df/B at most 2.5; the cohesion as printed is
    // a band of half a unit of its last digit.
    for p in of(Kind::Pressure) {
        let bh = p.key.split('@').next().unwrap_or("");
        // The method and the cohesion of the borehole; else those printed on the same
        // page at the same depth (a table may carry the name of another borehole,
        // which `borehole-unknown` says).
        let same_page = |k: Kind| m.values().filter(move |e| e.kind == k && e.page == p.page);
        let Some(method) = m
            .get(&(Kind::PressureMethod, bh.to_string()))
            .or_else(|| same_page(Kind::PressureMethod).next())
        else {
            continue;
        };
        let skempton = matches!(get(method, "formula"), Some(Val::Text(f)) if formula_of(f).as_deref() == Some("skempton"));
        let (Some(b), Some(fs)) = (num_of(method, "b_mm"), num_of(method, "fs")) else {
            continue;
        };
        let l = num_of(method, "l_mm").unwrap_or(b);
        let depth = num_of(p, "depth_mm");
        let Some(c) = m.get(&(Kind::Cohesion, p.key.clone())).or_else(|| {
            same_page(Kind::Cohesion).find(|c| depth.is_some() && num_of(c, "depth_mm") == depth)
        }) else {
            continue;
        };
        let (Some(cv), Some(df), Some(qa)) =
            (num_of(c, "v"), num_of(p, "depth_mm"), num_of(p, "v"))
        else {
            continue;
        };
        if !skempton || b <= 0.0 || l <= 0.0 || fs <= 0.0 {
            continue;
        }
        let nc = 5.0 * (1.0 + 0.2 * b / l) * (1.0 + 0.2 * (df / b).min(2.5));
        let hc = half(c, "v");
        let (lo, hi) = ((cv - hc) * nc / fs, (cv + hc) * nc / fs);
        let hq = half(p, "v");
        if qa < lo - hq - 1e-9 || qa > hi + hq + 1e-9 {
            let d = discrepancy(
                "arithmetic",
                p.page,
                &format!("{}, qa", p.what),
                &[
                    get(p, "v").map(Val::show).unwrap_or_default(),
                    as_printed(p, "v", cv * nc / fs, 2),
                ],
                &[p.quote.clone(), c.quote.clone()],
                &[(
                    "formula",
                    format!(
                        "c \u{b7} Nc / FS (Skempton), c = {}",
                        get(c, "v").map(Val::show).unwrap_or_default()
                    ),
                )],
            );
            let computed = geology_data::round_to(cv * nc / fs, 2);
            let values = [get(p, "v").and_then(Val::json), Some(computed.into())];
            out.push(d.of(p, "v").given(&values));
        }
    }
    // The number of boreholes the text gives against the logs.
    for e in of(Kind::Report).filter(|e| e.key.starts_with("Boreholes/")) {
        if let Some(n) = num_of(e, "number") {
            if (n - boreholes.len() as f64).abs() > 0.5 {
                out.push(discrepancy(
                    "boreholes-count",
                    e.page,
                    &e.what,
                    &[fmt(n, 0), boreholes.len().to_string()],
                    std::slice::from_ref(&e.quote),
                    &[],
                ));
            }
        }
    }
    // The object of the introduction (or the cover) and of the certification.
    for what in ["Object", "Address"] {
        let first = ["Introduction", "Cover"]
            .iter()
            .find_map(|place| m.get(&(Kind::Report, format!("{what}/{place}"))));
        let cert = m.get(&(Kind::Report, format!("{what}/Certification")));
        if let (Some(a), Some(c)) = (first, cert) {
            let (ta, tc) = (
                get(a, "text").map(Val::text).unwrap_or_default(),
                get(c, "text").map(Val::text).unwrap_or_default(),
            );
            let same = |s: &str| -> String {
                s.chars()
                    .filter(|ch| ch.is_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect()
            };
            if same(&ta) != same(&tc) {
                out.push(discrepancy(
                    "site-names",
                    c.page,
                    &a.what,
                    &[ta, tc],
                    &[a.quote.clone(), c.quote.clone()],
                    &[("page_a", a.page.to_string())],
                ));
            }
        }
    }
    // Every borehole a page names has a log.
    let cpt: BTreeSet<String> = of(Kind::Cpt)
        .filter_map(|e| get(e, "label").map(|v| borehole_key(&v.text())))
        .collect();
    for e in of(Kind::Label) {
        let label = get(e, "label").map(Val::text).unwrap_or_default();
        let key = borehole_key(&label);
        if !boreholes.contains_key(&key) && !cpt.contains(&key) {
            out.push(discrepancy(
                "borehole-unknown",
                e.page,
                &label,
                std::slice::from_ref(&label),
                std::slice::from_ref(&e.quote),
                &[],
            ));
        }
    }
}

// ---------------------------------------------------------------- the draft

/// One answer of a reading with the pages it was asked about.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub part: Part,
    pub reading: Reading,
}

/// What a reading of a report gives: the draft of the transfer and what to ask the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub draft: GeologyFile,
    pub discrepancies: Vec<Discrepancy>,
    /// How many differences of the readings the page itself has settled (PR 6.9).
    pub settled: usize,
}

/// Where the value `about` names is in the draft: a JSON Pointer to it, or to its element when
/// the draft has no such value; none when it has no such element either.
fn place_of(draft: &GeologyFile, ids: &Ids, (kind, key, field): &About) -> Option<String> {
    let own = |of: &str| {
        if of.is_empty() {
            String::new()
        } else {
            format!("/{of}")
        }
    };
    let (first, rest) = key.split_once(['@', '/']).unwrap_or((key, ""));
    let borehole = || {
        let id = &ids.get(first)?.0;
        draft.boreholes.iter().position(|b| b.id == *id)
    };
    let mm = || rest.rsplit('@').next().and_then(|t| t.parse::<i64>().ok());
    let pile = |table: &str| {
        let (bh, install) = table.split_once('/')?;
        let (id, install) = (&ids.get(bh)?.0, install_of_key(install));
        let of = |t: &PileTable| t.borehole == *id && t.install == install;
        draft.piles.iter().position(of)
    };
    match kind {
        Kind::Log => {
            let field = match *field {
                "ground_mm" => "ground_z_mm",
                "water_mm" => "gwt_depth_mm",
                other => other,
            };
            Some(format!("/boreholes/{}{}", borehole()?, own(field)))
        }
        Kind::Sample => {
            let (b, from) = (borehole()?, mm()?);
            let of = |s: &Sample| s.from_mm.0 == from;
            // One that is a part of another is where that one is.
            let within = |s: &Sample| (s.from_mm.0..s.to_mm.0).contains(&from);
            let mut all = draft.boreholes[b].samples.iter();
            let i = all.clone().position(of).or_else(|| all.position(within))?;
            let field = match *field {
                "blows" => "n",
                "uc_kpa" => "uc_pocket_kpa",
                "pi_pct" => "",
                other => other,
            };
            Some(format!("/boreholes/{b}/samples/{i}{}", own(field)))
        }
        Kind::LogLayer => {
            let b = borehole()?;
            let (layer, top) = match rest.rsplit_once('@') {
                Some((layer, top)) => (layer, top.parse::<i64>().ok()),
                None => (rest, None),
            };
            let of = |l: &BhLayer| {
                let there = |t: i64| (l.top_mm.0..l.bottom_mm.0).contains(&t);
                l.layer == layer && top.is_none_or(there)
            };
            let i = draft.boreholes[b].layers.iter().position(of)?;
            let field = if *field == "thickness_mm" { "" } else { field };
            Some(format!("/boreholes/{b}/layers/{i}{}", own(field)))
        }
        Kind::Layer | Kind::LayerValue => {
            let i = draft.layers.iter().position(|l| l.id == first)?;
            let Some((param, value)) = rest.split_once('/') else {
                return Some(format!("/layers/{i}{}", own(field)));
            };
            let (param, value) = (param_of_key(param)?, kind_of_key(value));
            let of = |v: &SoilValue| v.param == param && v.kind == value;
            let v = draft.layers[i].values.iter().position(of)?;
            Some(format!("/layers/{i}/values/{v}{}", own(field)))
        }
        Kind::Cpt => {
            let i = draft.cpt.iter().position(|c| c.id == first)?;
            let depth = mm()?;
            let of = |p: &CptPoint| p.depth_mm.0 == depth;
            let p = draft.cpt[i].points.iter().position(of)?;
            Some(format!("/cpt/{i}/points/{p}{}", own(field)))
        }
        Kind::PileTable => {
            let field = if *field == "fs" { "fs_options" } else { field };
            Some(format!("/piles/{}{}", pile(key)?, own(field)))
        }
        Kind::Friction | Kind::Tip => {
            let (table, depth) = (pile(key.split_once('@')?.0)?, mm()?);
            let of = &draft.piles[table];
            let friction = *kind == Kind::Friction;
            let (list, i) = if friction {
                let is = |l: &LayerValue| l.from_mm.0 == depth;
                ("fs_t_per_m", of.fs_t_per_m.iter().position(is)?)
            } else {
                let is = |t: &TipValue| t.tip_mm.0 == depth;
                ("qb_t_m2", of.qb_t_m2.iter().position(is)?)
            };
            // The friction down to a tip follows from that of the layers.
            let field = match *field {
                "qb_t_m2" => "v",
                "qsf_t_per_m" => "",
                other => other,
            };
            Some(format!("/piles/{table}/{list}/{i}{}", own(field)))
        }
        Kind::PileParam => {
            let (layer, install) = key.rsplit_once('/')?;
            let install = install_of_key(install);
            let of = |p: &PileParam| p.layer == layer && p.install == install;
            let i = draft.pile_params.iter().position(of)?;
            Some(format!("/pile_params/{i}{}", own(field)))
        }
        Kind::Pressure => {
            let (id, depth) = (&ids.get(first)?.0, mm()?);
            let of = |t: &ShallowTable| t.borehole == *id && t.depth_mm.0 == depth;
            let i = draft.shallow.iter().position(of)?;
            let field = if *field == "v" { "qa_t_m2" } else { field };
            Some(format!("/shallow/{i}{}", own(field)))
        }
        Kind::Report
        | Kind::PileRow
        | Kind::Cohesion
        | Kind::PressureMethod
        | Kind::Recommendation
        | Kind::Label => None,
    }
}

fn param_of_key(k: &str) -> Option<LayerParam> {
    [
        LayerParam::GammaKnM3,
        LayerParam::WPct,
        LayerParam::Il,
        LayerParam::IpPct,
        LayerParam::E,
        LayerParam::CKpa,
        LayerParam::PhiDeg,
        LayerParam::EMpa,
        LayerParam::FakKpa,
        LayerParam::Sr,
    ]
    .into_iter()
    .find(|p| param_key(*p) == k)
}

fn kind_of_key(k: &str) -> ValueKind {
    match k {
        "normative" => ValueKind::Normative,
        "design" => ValueKind::Design,
        _ => ValueKind::Value,
    }
}

/// The number of a borehole of the model (`bh-12` is 12).
fn bh_number(id: &BhId) -> u64 {
    id.as_str()
        .rsplit('-')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

fn install_of_key(k: &str) -> PileInstall {
    match k {
        "prebored" => PileInstall::Prebored,
        "bored" => PileInstall::Bored,
        _ => PileInstall::Driven,
    }
}

/// Degrees as printed: decimal (`8.607165`, `98,0459 E`) or degrees, minutes and seconds
/// (`8°36'25.8"N`); south and west are negative. A coordinate of a grid is none.
pub fn degrees(text: &str) -> Option<f64> {
    let t = text.trim().to_uppercase();
    let sides = ['S', 'W'];
    let neg = t.ends_with(sides) || t.starts_with(sides) || t.starts_with(['-', '\u{2212}']);
    let t = if t.contains('.') {
        t
    } else {
        t.replace(',', ".")
    };
    let parts: Vec<f64> = t
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|p| p.trim_matches('.'))
        .filter(|p| !p.is_empty())
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let whole = |v: &f64| v.fract() == 0.0;
    let v = match parts.as_slice() {
        [d] => *d,
        [d, m] if whole(d) && *m < 60.0 => d + m / 60.0,
        [d, m, s] if whole(d) && whole(m) && *m < 60.0 && *s < 60.0 => d + m / 60.0 + s / 3600.0,
        _ => return None,
    };
    (v <= 180.0).then_some(if neg { -v } else { v })
}

fn src(e: &Entry) -> PageRef {
    PageRef {
        page: e.page,
        quote: Some(e.quote.clone()),
    }
}

fn mm_of(e: &Entry, k: &str) -> Option<i64> {
    num_of(e, k).map(|v| v.round() as i64)
}

/// The values of the safety factors a text prints (`2.5 and 3.0`).
fn factors(text: &str) -> Vec<f64> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .filter_map(|p| {
            let p = p.trim_matches([',', '.']);
            (!p.is_empty()).then(|| number(p, if p.contains(',') { ',' } else { '.' }))?
        })
        .map(|p| p.v)
        .collect()
}

/// A value in the units of the model a limit is in (`28,7 kN/m³`), after the printed
/// value it comes from when that differs (`2,93 g/cm3 -> 28,7 kN/m3` in the units of the report).
fn in_model(e: &Entry, field: &str, v: f64, printed: Option<String>) -> String {
    let unit = match field {
        "gamma_kn_m3" => " kN/m\u{b3}",
        "w_pct" => "%",
        _ => "",
    };
    let model = format!("{}{unit}", fmt(v, 2).replace('.', &e.mark.to_string()));
    match printed {
        Some(p) if norm(&p) != norm(&model) => format!("{p} \u{2192} {model}"),
        _ => model,
    }
}

fn limits_text(lo: f64, hi: f64) -> String {
    format!("{}\u{2026}{}", fmt(lo, 2), fmt(hi, 2))
}

/// The boreholes by their keys: each with its id and the name the report gives it.
type Ids = BTreeMap<String, (BhId, String)>;

/// The boreholes of the report: every borehole a log, a sample or a layer is in, by its
/// key; numbered as the report numbers them when those numbers are whole and distinct,
/// else in the order of their keys.
fn borehole_ids(m: &Entries) -> Ids {
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    for e in m.values() {
        let key = match e.kind {
            Kind::Log => e.key.clone(),
            Kind::Sample | Kind::LogLayer => {
                e.key.split(['@', '/']).next().unwrap_or("").to_string()
            }
            _ => continue,
        };
        let label = get(e, "label")
            .map(Val::text)
            .unwrap_or_else(|| key.clone());
        keys.entry(key).or_insert(label);
    }
    let numbers: Vec<Option<u64>> = keys
        .keys()
        .map(|k| k.parse::<u64>().ok().filter(|n| *n > 0))
        .collect();
    let by_number = numbers.iter().all(Option::is_some);
    let mut ordered: Vec<(String, String)> = keys.into_iter().collect();
    if by_number {
        ordered.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or(0));
    }
    ordered
        .into_iter()
        .enumerate()
        .map(|(i, (k, label))| {
            let n = if by_number {
                k.parse().unwrap_or(i as u64 + 1)
            } else {
                i as u64 + 1
            };
            (k, (BhId::new(n), label))
        })
        .collect()
}

fn prefixed<'a>(m: &'a Entries, kind: Kind, prefix: &str) -> Vec<&'a Entry> {
    m.range((kind, prefix.to_string())..)
        .take_while(|((k, key), _)| *k == kind && key.starts_with(prefix))
        .map(|(_, e)| e)
        .collect()
}

/// The safety factor of an allowable pressure when the report does not print it.
const ALLOWABLE_FS: f64 = 3.0;
/// Two pieces of a layer nearer than this are one, mm: a depth may be read off a scale.
const GAP_MM: i64 = 100;

/// The name of a layer that is called by it and not by a number: nothing for `2`, `2a` and the
/// ringed digits of Chinese reports.
pub(crate) fn name_in(id: &str) -> String {
    let words = id
        .split(|c: char| !c.is_alphabetic())
        .any(|w| w.chars().count() > 2);
    let signs = id
        .chars()
        .filter(|c| *c > '\u{2e80}' && c.is_alphabetic())
        .count()
        > 1;
    if words || signs {
        id.trim().to_string()
    } else {
        String::new()
    }
}

/// The draft of the transfer from the entries that go into it.
fn draft_of(
    file: &str,
    pages: &[PageText],
    m: &Entries,
    (known, by_scale): (&Known, &BTreeSet<u32>),
    out: &mut Vec<Discrepancy>,
) -> GeologyFile {
    let drive = geology_data::units().spt_drive_mm;
    let ids = borehole_ids(m);
    let id_of = |key: &str| ids.get(key).map(|(id, _)| id.clone());
    let report_text = |what: &str| -> String {
        ["Cover", "Introduction", "Other", "Certification"]
            .iter()
            .find_map(|place| m.get(&(Kind::Report, format!("{what}/{place}"))))
            .and_then(|e| get(e, "text"))
            .map(Val::text)
            .unwrap_or_default()
    };
    let object = report_text("Object");
    let address = report_text("Address");
    let report = GeoReport {
        id: report_text("ReportId"),
        lab: report_text("Lab"),
        date: report_text("Date"),
        site_text: match (object.is_empty(), address.is_empty()) {
            (false, false) => format!("{object}, {address}"),
            (false, true) => object,
            _ => address,
        },
        engineer: report_text("Engineer"),
        licence: report_text("Licence"),
        file: file.to_string(),
    };
    // Layers first: the boreholes and the piles name them.
    let mut layer_ids: BTreeSet<String> = BTreeSet::new();
    let mut layers = Vec::new();
    let mut named: BTreeMap<String, &Entry> = BTreeMap::new();
    for e in m.values().filter(|e| e.kind == Kind::Layer) {
        named.insert(e.key.clone(), e);
    }
    for e in m.values().filter(|e| e.kind == Kind::LayerValue) {
        if let Some(Val::Text(l)) = get(e, "layer") {
            named.entry(l.clone()).or_insert(e);
        }
    }
    // Where layers have no numbers, a log calls them by their soil.
    for e in m.values().filter(|e| e.kind == Kind::LogLayer) {
        let soil = get(e, "layer")
            .map(Val::text)
            .filter(|l| soil_of(l).is_some());
        if let Some(l) = soil.filter(|l| !name_in(l).is_empty()) {
            named.entry(l).or_insert(e);
        }
    }
    for (id, first) in &named {
        let name = m
            .get(&(Kind::Layer, id.clone()))
            .and_then(|e| get(e, "name"))
            .map(Val::text)
            .unwrap_or_else(|| name_in(id));
        let mut values = Vec::new();
        for e in prefixed(m, Kind::LayerValue, &format!("{id}/")) {
            let (Some(Val::Text(pk)), Some(Val::Text(kk)), Some(v)) =
                (get(e, "param"), get(e, "kind"), num_of(e, "v"))
            else {
                continue;
            };
            let Some(param) = param_of_key(pk) else {
                continue;
            };
            for (field, lo, hi) in SAMPLE_LIMITS {
                if field == pk && (v < lo || v > hi) {
                    let d = discrepancy(
                        "out-of-limits",
                        e.page,
                        &e.what,
                        &[
                            in_model(e, field, v, get(e, "v").map(Val::show)),
                            limits_text(lo, hi),
                        ],
                        std::slice::from_ref(&e.quote),
                        &[],
                    );
                    out.push(d.of(e, "v"));
                }
            }
            values.push(SoilValue {
                param,
                kind: kind_of_key(kk),
                v: Real(v),
                src: src(e),
            });
        }
        layers.push(GeoLayer {
            id: id.clone(),
            soil: soil_of(&name),
            name,
            values,
            src: src(first),
        });
        layer_ids.insert(id.clone());
    }
    // Boreholes with their samples and layers.
    let mut boreholes = Vec::new();
    for (key, (id, label)) in &ids {
        let log = m.get(&(Kind::Log, key.clone()));
        let samples_of = prefixed(m, Kind::Sample, &format!("{key}@"));
        let layers_of = prefixed(m, Kind::LogLayer, &format!("{key}/"));
        let all = samples_of.iter().chain(&layers_of).map(|e| e.page);
        let page = log.map(|e| e.page).or(all.min()).unwrap_or(0);
        let first_layer = known.holes.get(key).and_then(|h| h.ground());
        let ground = log.and_then(|e| mm_of(e, "ground_mm"));
        let ground = ground.or(first_layer.map(|v| v.round() as i64));
        if ground.is_none() {
            let d = discrepancy("assumed-ground", page, label, &[], &[], &[]);
            out.push(d.about(Kind::Log, key, "ground_mm"));
        }
        let mut samples = Vec::new();
        // The pages of the samples printed with one depth: said once for the borehole.
        let mut one_depth: Vec<u32> = Vec::new();
        for e in &samples_of {
            let Some(from) = mm_of(e, "from_mm") else {
                continue;
            };
            let blows = get(e, "blows").map(Val::text).unwrap_or_default();
            let n_text = get(e, "n").map(Val::text).unwrap_or_default();
            let s = match spt(&blows, &n_text) {
                Ok(s) => s,
                Err(err) => {
                    let v = match err {
                        ValueError::Number(t) | ValueError::Unit(t) => t,
                    };
                    let d = discrepancy(
                        "number-unreadable",
                        e.page,
                        &e.what,
                        &[v],
                        std::slice::from_ref(&e.quote),
                        &[],
                    );
                    out.push(d.of(e, "n"));
                    geology_data::Spt {
                        n: None,
                        pen_mm: None,
                        refusal: false,
                        sum_of_last_two: None,
                    }
                }
            };
            let to = match mm_of(e, "to_mm") {
                Some(t) => t,
                None => {
                    one_depth.push(e.page);
                    from + drive
                }
            };
            let real = |k: &str| num_of(e, k).map(Real);
            let spt_given = !absent(&blows) || !absent(&n_text);
            samples.push(Found {
                of: *e,
                one_depth: mm_of(e, "to_mm").is_none(),
                by_scale: by_scale.contains(&e.page),
                sample: Sample {
                    from_mm: Mm(from),
                    to_mm: Mm(to),
                    method: get(e, "method").map(Val::text).unwrap_or_else(|| {
                        if spt_given {
                            "ss".to_string()
                        } else {
                            String::new()
                        }
                    }),
                    uscs: get(e, "uscs").map(Val::text),
                    n: s.n,
                    pen_mm: s.pen_mm.map(Mm),
                    refusal: s.refusal,
                    w_pct: real("w_pct"),
                    ll_pct: real("ll_pct"),
                    pl_pct: real("pl_pct"),
                    gamma_kn_m3: real("gamma_kn_m3"),
                    uc_pocket_kpa: real("uc_kpa"),
                    qu_kpa: real("qu_kpa"),
                    src: src(e),
                },
            });
        }
        let (samples, cut) = depths::in_order(samples);
        for (e, to) in cut {
            let printed = get(e, "to_mm").map_or(fmt(to.0 as f64 / 1000.0, 2), Val::show);
            let next = samples.iter().find(|(o, _)| std::ptr::eq(*o, e));
            let next = next.map_or(String::new(), |(_, s)| fmt(s.to_mm.0 as f64 / 1000.0, 2));
            let quotes = std::slice::from_ref(&e.quote);
            let d = discrepancy("sample-cut", e.page, &e.what, &[printed, next], quotes, &[]);
            out.push(d.of(e, "to_mm"));
        }
        if let Some(first) = one_depth.iter().min() {
            out.push(discrepancy(
                "assumed-sample-end",
                *first,
                label,
                &[one_depth.len().to_string()],
                &[],
                &[("drive", drive.to_string())],
            ));
        }
        let mut bh_layers = Vec::new();
        for e in &layers_of {
            let layer = get(e, "layer").map(Val::text).unwrap_or_default();
            let (Some(top), Some(bottom)) = (mm_of(e, "top_mm"), mm_of(e, "bottom_mm")) else {
                continue;
            };
            if !layer_ids.contains(&layer) {
                out.push(discrepancy(
                    "layer-unknown",
                    e.page,
                    &e.what,
                    &[layer],
                    std::slice::from_ref(&e.quote),
                    &[],
                ));
                continue;
            }
            if bottom <= top {
                let values =
                    ["top_mm", "bottom_mm"].map(|f| get(e, f).map_or(String::new(), Val::show));
                let quotes = std::slice::from_ref(&e.quote);
                out.push(discrepancy(
                    "layer-order",
                    e.page,
                    &e.what,
                    &values,
                    quotes,
                    &[],
                ));
                continue;
            }
            bh_layers.push(BhLayer {
                layer,
                top_mm: Mm(top),
                bottom_mm: Mm(bottom),
                src: src(e),
            });
        }
        bh_layers.sort_by_key(|l| l.top_mm.0);
        // One that goes on over two sheets of a log is one.
        bh_layers.dedup_by(|l, over| {
            let one = l.layer == over.layer && l.top_mm.0 - over.bottom_mm.0 <= GAP_MM;
            if one {
                over.bottom_mm = Mm(l.bottom_mm.0.max(over.bottom_mm.0));
            }
            one
        });
        let water = log.and_then(|e| Some((e, mm_of(e, "water_mm")?)));
        let deepest = samples
            .iter()
            .map(|(_, s)| s.to_mm.0)
            .chain(bh_layers.iter().map(|l| l.bottom_mm.0))
            .chain(water.map(|(_, v)| v))
            .max()
            .unwrap_or(0);
        let end = match log.and_then(|e| mm_of(e, "end_mm")).filter(|v| *v > 0) {
            Some(v) => v,
            None => {
                let value = fmt(deepest as f64 / 1000.0, 2);
                let d = discrepancy("assumed-end", page, label, &[value], &[], &[]);
                out.push(d.about(Kind::Log, key, "end_mm"));
                deepest
            }
        };
        let water = water.filter(|(e, v)| {
            let inside = *v <= end;
            if !inside {
                let printed = get(e, "water_mm").map_or(String::new(), Val::show);
                let values = [printed, limits_text(0.0, end as f64 / 1000.0)];
                let what = format!("{label}, {}", field_name("water_mm"));
                let quotes = std::slice::from_ref(&e.quote);
                let d = discrepancy("out-of-limits", e.page, &what, &values, quotes, &[]);
                out.push(d.of(e, "water_mm"));
            }
            inside
        });
        for (e, s) in &samples {
            if !sample_inside(s, Mm(end)) {
                let d = discrepancy(
                    "sample-outside",
                    e.page,
                    &e.what,
                    &[
                        fmt(s.from_mm.0 as f64 / 1000.0, 2),
                        fmt(end as f64 / 1000.0, 2),
                    ],
                    std::slice::from_ref(&e.quote),
                    &[],
                );
                out.push(d.of(e, ""));
            }
            for (field, v, lo, hi) in sample_out_of_limits(s) {
                let d = discrepancy(
                    "out-of-limits",
                    e.page,
                    &format!("{}, {}", e.what, field_name(field)),
                    &[in_model(e, field, v, None), limits_text(lo, hi)],
                    std::slice::from_ref(&e.quote),
                    &[],
                );
                out.push(d.of(e, field));
            }
        }
        let angle = |field: &str, most: f64| {
            let v = degrees(&get(log?, field)?.text())?;
            (v.abs() <= most).then_some(Real(v))
        };
        boreholes.push(BoreholeIn {
            id: id.clone(),
            label: Some(label.clone()),
            lat: angle("lat", 90.0),
            lon: angle("lon", 180.0),
            x_mm: None,
            y_mm: None,
            ground_z_mm: Mm(ground.unwrap_or(0)),
            gwt_depth_mm: water.map(|(_, v)| Mm(v)),
            end_mm: Mm(end),
            samples: samples.into_iter().map(|(_, s)| s).collect(),
            layers: bh_layers,
        });
    }
    // Piles by table: everything of a borehole and a way of installing.
    let mut tables: BTreeSet<String> = BTreeSet::new();
    for e in m.values() {
        if matches!(
            e.kind,
            Kind::PileTable | Kind::Friction | Kind::Tip | Kind::PileRow
        ) {
            let mut parts = e.key.split(['/', '@']);
            if let (Some(bh), Some(inst)) = (parts.next(), parts.next()) {
                tables.insert(format!("{bh}/{inst}"));
            }
        }
    }
    let mut piles = Vec::new();
    for t in &tables {
        let (bh, inst) = t.split_once('/').unwrap_or((t, "driven"));
        let head = m.get(&(Kind::PileTable, t.clone()));
        let friction = prefixed(m, Kind::Friction, &format!("{t}@"));
        let tips = prefixed(m, Kind::Tip, &format!("{t}@"));
        let rows = prefixed(m, Kind::PileRow, &format!("{t}/"));
        let first = head
            .or(friction.first().copied())
            .or(tips.first().copied())
            .or(rows.first().copied());
        let Some(first) = first else { continue };
        let Some(borehole) = id_of(bh) else {
            let label = get(first, "label")
                .map(Val::text)
                .unwrap_or_else(|| bh.to_string());
            out.push(discrepancy(
                "borehole-unknown",
                first.page,
                &label,
                std::slice::from_ref(&label),
                std::slice::from_ref(&first.quote),
                &[],
            ));
            continue;
        };
        let friction_from = match head.and_then(|e| mm_of(e, "friction_from_mm")) {
            Some(v) => v,
            None => {
                let v = friction
                    .iter()
                    .filter_map(|e| mm_of(e, "from_mm"))
                    .min()
                    .unwrap_or(0);
                let value = fmt(v as f64 / 1000.0, 2);
                let kind = "assumed-friction-from";
                let d = discrepancy(kind, first.page, &first.what, &[value], &[], &[]);
                out.push(d.about(Kind::PileTable, t, "friction_from_mm"));
                v
            }
        };
        let concrete = match head.and_then(|e| num_of(e, "concrete_t_m3")) {
            Some(v) => v,
            None => {
                let kind = "assumed-concrete";
                let d = discrepancy(kind, first.page, &first.what, &[], &[], &[]);
                out.push(d.about(Kind::PileTable, t, "concrete_t_m3"));
                2.4
            }
        };
        let mut fs_options = head
            .and_then(|e| get(e, "fs"))
            .map(|v| factors(&v.text()))
            .unwrap_or_default();
        if fs_options.is_empty() {
            for r in &rows {
                for (fk, _) in QA_KEYS {
                    if let Some(f) = num_of(r, fk) {
                        if !fs_options.contains(&f) {
                            fs_options.push(f);
                        }
                    }
                }
            }
        }
        piles.push(PileTable {
            borehole,
            install: install_of_key(inst),
            friction_from_mm: Mm(friction_from),
            fs_t_per_m: friction
                .iter()
                .filter_map(|e| {
                    Some(LayerValue {
                        from_mm: Mm(mm_of(e, "from_mm")?),
                        to_mm: Mm(mm_of(e, "to_mm")?),
                        v: Real(num_of(e, "v")?),
                    })
                })
                .collect(),
            qb_t_m2: tips
                .iter()
                .filter_map(|e| {
                    Some(TipValue {
                        tip_mm: Mm(mm_of(e, "tip_mm")?),
                        v: Real(num_of(e, "qb_t_m2")?),
                    })
                })
                .collect(),
            fs_options: fs_options.into_iter().map(Real).collect(),
            concrete_t_m3: Real(concrete),
            src: src(first),
        });
    }
    // As the transfer of a report lists them: by borehole, driven before bored.
    let rank = |i: PileInstall| match i {
        PileInstall::Driven => 0,
        PileInstall::Prebored => 1,
        PileInstall::Bored => 2,
    };
    piles.sort_by_key(|t| (bh_number(&t.borehole), rank(t.install)));
    // Piles by layer.
    let mut pile_params = Vec::new();
    for e in m.values().filter(|e| e.kind == Kind::PileParam) {
        let (layer, inst) = e.key.rsplit_once('/').unwrap_or((&e.key, "driven"));
        if !layer_ids.contains(layer) {
            out.push(discrepancy(
                "layer-unknown",
                e.page,
                &e.what,
                &[layer.to_string()],
                std::slice::from_ref(&e.quote),
                &[],
            ));
            continue;
        }
        let (qsik, qpk) = (num_of(e, "qsik_kpa"), num_of(e, "qpk_kpa"));
        if qsik.is_none() && qpk.is_none() {
            continue;
        }
        pile_params.push(PileParam {
            layer: layer.to_string(),
            install: install_of_key(inst),
            qsik_kpa: qsik.map(Real),
            qpk_kpa: qpk.map(Real),
            src: src(e),
        });
    }
    // Pressures under a footing.
    let mut shallow = Vec::new();
    for e in m.values().filter(|e| e.kind == Kind::Pressure) {
        let bh = e.key.split('@').next().unwrap_or("");
        let Some(borehole) = id_of(bh) else {
            let label = get(e, "label")
                .map(Val::text)
                .unwrap_or_else(|| bh.to_string());
            out.push(discrepancy(
                "borehole-unknown",
                e.page,
                &label,
                std::slice::from_ref(&label),
                std::slice::from_ref(&e.quote),
                &[],
            ));
            continue;
        };
        let fs = m
            .get(&(Kind::PressureMethod, bh.to_string()))
            .and_then(|x| num_of(x, "fs"));
        let (Some(depth), Some(qa)) = (mm_of(e, "depth_mm"), num_of(e, "v")) else {
            continue;
        };
        let fs = fs.unwrap_or_else(|| {
            let quote = std::slice::from_ref(&e.quote);
            let d = discrepancy("assumed-fs", e.page, &e.what, &[], quote, &[]);
            out.push(d.of(e, "fs"));
            ALLOWABLE_FS
        });
        shallow.push(ShallowTable {
            borehole,
            depth_mm: Mm(depth),
            qa_t_m2: Real(qa),
            fs: Real(fs),
            src: src(e),
        });
    }
    shallow.sort_by_key(|t| (bh_number(&t.borehole), t.depth_mm.0));
    // Cone penetration tests.
    let mut cpt: BTreeMap<String, Vec<CptPoint>> = BTreeMap::new();
    for e in m.values().filter(|e| e.kind == Kind::Cpt) {
        let label = get(e, "label").map(Val::text).unwrap_or_default();
        let (Some(depth), Some(qc)) = (mm_of(e, "depth_mm"), num_of(e, "qc_mpa")) else {
            continue;
        };
        cpt.entry(label).or_default().push(CptPoint {
            depth_mm: Mm(depth),
            qc_mpa: Real(qc),
            fs_kpa: num_of(e, "fs_kpa").map(Real),
            u2_kpa: num_of(e, "u2_kpa").map(Real),
            src: src(e),
        });
    }
    let cpt: Vec<Cpt> = cpt
        .into_iter()
        .map(|(id, mut points)| {
            points.sort_by_key(|p| p.depth_mm.0);
            Cpt { id, points }
        })
        .collect();
    // Recommendations in the order of the report.
    let mut recs: Vec<(u32, usize, String)> = m
        .values()
        .filter(|e| e.kind == Kind::Recommendation)
        .map(|e| {
            let text = get(e, "text").map(Val::text).unwrap_or_default();
            let at = pages
                .iter()
                .find(|p| p.number == e.page)
                .and_then(|p| norm(&p.lines.join(" ")).find(&norm(&text)))
                .unwrap_or(usize::MAX);
            (e.page, at, text)
        })
        .collect();
    recs.sort();
    // One reading takes a sentence, the other the paragraph it is in.
    let texts: Vec<(u32, String)> = recs.iter().map(|(p, _, t)| (*p, loose(t))).collect();
    let within = |(i, (page, _, _)): &(usize, &(u32, usize, String))| {
        let own = &texts[*i].1;
        let mut others = texts
            .iter()
            .enumerate()
            .filter(|(k, (p, _))| k != i && p == page);
        !others.any(|(k, (_, t))| t.contains(own) && (t != own || k < *i))
    };
    let recs: Vec<_> = recs
        .iter()
        .enumerate()
        .filter(within)
        .map(|(_, r)| r.clone())
        .collect();
    GeologyFile {
        schema: FORMAT.to_string(),
        report: Some(report),
        boreholes,
        piles,
        shallow,
        recommendations: recs
            .into_iter()
            .map(|(page, _, text)| Recommendation { text, page })
            .collect(),
        layers,
        cpt,
        pile_params,
    }
}

/// So many rows of a page are enough to tell that a reading has passed the page over.
const ROWS_MIN: usize = 3;

/// `lost` with the pages of which one reading has less than half of the rows the other has: it
/// has answered, but these are read once all the same.
fn one_sided(a: &Entries, b: &Entries, lost: &Lost) -> Lost {
    let rows = |of: &Entries| {
        let mut rows: BTreeMap<u32, BTreeSet<String>> = BTreeMap::new();
        let in_rows = |e: &&Entry| {
            let free = [Kind::Label, Kind::Recommendation, Kind::Report];
            !free.contains(&e.kind) && !SCATTERED.contains(&e.kind)
        };
        for (page, line) in of.values().filter(in_rows).flat_map(|e| &e.lines) {
            rows.entry(*page).or_default().insert(line.clone());
        }
        rows
    };
    let (first, second) = (rows(a), rows(b));
    let fewer = |one: &BTreeMap<u32, BTreeSet<String>>, other: &BTreeMap<u32, BTreeSet<String>>| {
        let of = |p: &u32| one.get(p).map_or(0, BTreeSet::len);
        let few =
            |(p, all): &(&u32, &BTreeSet<String>)| all.len() >= ROWS_MIN && of(p) * 2 < all.len();
        let pages = other.iter().filter(few).map(|(p, _)| *p);
        pages.collect::<BTreeSet<u32>>()
    };
    let mut lost = lost.clone();
    let (of_first, of_second) = (fewer(&first, &second), fewer(&second, &first));
    lost.first.extend(of_first.difference(&lost.second.clone()));
    lost.second
        .extend(of_second.difference(&lost.first.clone()));
    lost
}

/// The mistakes in the sums of a table told once for each of its columns, by the worst of them:
/// a laboratory that rounds in its own way is no fifty questions.
fn gathered(list: Vec<Discrepancy>) -> Vec<Discrepancy> {
    let column = |d: &Discrepancy| {
        let of = d.about.as_ref().filter(|_| d.kind == "arithmetic");
        of.map(|(kind, _, field)| (d.page, *kind, *field))
    };
    let mut worst: BTreeMap<_, (usize, usize)> = BTreeMap::new();
    for (i, d) in list.iter().enumerate() {
        if let Some(at) = column(d) {
            let (have, n) = worst.entry(at).or_insert((i, 0));
            *n += 1;
            if d.off > list[*have].off {
                *have = i;
            }
        }
    }
    let more = texts().get("arithmetic-more").cloned().unwrap_or_default();
    let one = |(i, mut d): (usize, Discrepancy)| {
        if let Some((have, n)) = column(&d).and_then(|at| worst.get(&at)) {
            if *have != i {
                return None;
            }
            if *n > 1 {
                d.text = format!("{} {}", d.text, more.replace("{n}", &(n - 1).to_string()));
            }
        }
        Some(d)
    };
    at_once(list.into_iter().enumerate().filter_map(one).collect())
}

/// So many different values two lines about one borehole may give each by itself.
const CONFLICTS: usize = 4;

/// What a report leaves out everywhere, or has wrong in the same way again and again.
const EVERYWHERE: [&str; 12] = [
    "arithmetic",
    "range-taken",
    "sample-cut",
    "level-alone",
    "borehole-bare",
    "borehole-unknown",
    "assumed-fs",
    "assumed-sample-end",
    "assumed-ground",
    "assumed-end",
    "assumed-concrete",
    "assumed-friction-from",
];

/// The same question about several things asked once, with the pages of all of them.
fn at_once(list: Vec<Discrepancy>) -> Vec<Discrepancy> {
    let mut out: Vec<Discrepancy> = Vec::new();
    // The others by the page and the name; both readings may have said the same.
    let mut said: BTreeMap<usize, BTreeSet<(u32, String)>> = BTreeMap::new();
    // Two tables of one borehole that say different things all along are one question.
    let borehole = |d: &Discrepancy| {
        let of = d.about.as_ref().filter(|_| d.kind == "report-conflict");
        of.map(|(kind, key, _)| (*kind, key.split(['@', '/']).next().map(str::to_string)))
    };
    let mut many: BTreeMap<_, BTreeSet<(String, &str)>> = BTreeMap::new();
    for d in &list {
        if let (Some(of), Some((_, key, field))) = (borehole(d), &d.about) {
            many.entry(of).or_default().insert((key.clone(), *field));
        }
    }
    let many = |d: &Discrepancy| borehole(d).filter(|of| many[of].len() > CONFLICTS);
    for d in list {
        // What is taken instead of something may be another thing for each borehole, and one
        // answer is still for all of them.
        let taken = d.kind.starts_with("assumed-");
        let taken = taken || ["range-taken", "sample-cut", "level-alone"].contains(&&d.kind[..]);
        let heap = many(&d);
        let same = |o: &Discrepancy| {
            let alike = taken || o.values == d.values || (heap.is_some() && many(o) == heap);
            o.kind == d.kind && alike
        };
        let known = heap.is_some() || EVERYWHERE.contains(&&d.kind[..]);
        match out.iter().position(same).filter(|_| known) {
            Some(i) => {
                let first = &mut out[i];
                if (d.page, &d.what) != (first.page, &first.what) {
                    said.entry(i).or_default().insert((d.page, d.what));
                }
                first.others.extend(d.about);
            }
            None => out.push(d),
        }
    }
    let more = texts().get("same-more").cloned().unwrap_or_default();
    for (i, others) in said {
        let of: BTreeSet<u32> = others.iter().map(|(page, _)| *page).collect();
        let more = more.replace("{n}", &others.len().to_string());
        out[i].text = format!("{} {}", out[i].text, more.replace("{pages}", &in_runs(&of)));
    }
    out
}

/// The sections whose lines are of a borehole.
const OF_BOREHOLES: [&str; 9] = [
    "samples",
    "log_layers",
    "pile_tables",
    "pile_friction",
    "pile_tips",
    "pile_rows",
    "pressures",
    "cohesions",
    "pressure_methods",
];

/// The answers with every line that is said of several boreholes at once (`BH1 to BH4`, `All
/// boreholes`) said of each of them. The boreholes there are, by their keys, are in `known`.
fn of_each(answers: &[Answer], known: &BTreeMap<String, String>) -> Vec<Answer> {
    let one = |a: &Answer| -> Answer {
        let several = |name: &str| !boreholes_of(name, known).is_empty();
        let mut v = serde_json::to_value(&a.reading).unwrap_or_default();
        let mut changed = false;
        for section in OF_BOREHOLES {
            let Some(lines) = v.get_mut(section).and_then(Json::as_array_mut) else {
                continue;
            };
            let name = |l: &Json| l["borehole"].as_str().unwrap_or("").to_string();
            if !lines.iter().any(|l| several(&name(l))) {
                continue;
            }
            changed = true;
            let each = |l: Json| -> Vec<Json> {
                let all = boreholes_of(&name(&l), known);
                if all.is_empty() {
                    return vec![l];
                }
                let of = |label: String| {
                    let mut l = l.clone();
                    l["borehole"] = label.into();
                    l
                };
                all.into_iter().map(of).collect()
            };
            *lines = std::mem::take(lines).into_iter().flat_map(each).collect();
        }
        let reading = changed.then(|| serde_json::from_value(v).ok()).flatten();
        Answer {
            part: a.part.clone(),
            reading: reading.unwrap_or_else(|| a.reading.clone()),
        }
    };
    answers.iter().map(one).collect()
}

/// Calls every layer that has a name and no number by one form of it: `SHALE` of one table is the
/// `Shale` of another. That of the boreholes goes before the others.
fn one_name(readings: [&mut Vec<Answer>; 2]) {
    let key = |name: &str| {
        let words = name.split_whitespace().map(str::to_lowercase);
        words.collect::<Vec<_>>().join(" ")
    };
    let mut forms: BTreeMap<String, String> = BTreeMap::new();
    let mut take = |name: &String| {
        if !name_in(name).is_empty() {
            let form = || name.trim().to_string();
            forms.entry(key(name)).or_insert_with(form);
        }
    };
    let all = || readings.iter().flat_map(|of| of.iter()).map(|a| &a.reading);
    all()
        .flat_map(|r| &r.log_layers)
        .for_each(|l| take(&l.layer));
    all().flat_map(|r| &r.layers).for_each(|l| take(&l.layer));
    all()
        .flat_map(|r| &r.layer_values)
        .for_each(|l| take(&l.layer));
    let put = |name: &mut String| {
        if let Some(form) = forms.get(&key(name)) {
            name.clone_from(form);
        }
    };
    for a in readings.into_iter().flatten() {
        let r = &mut a.reading;
        r.log_layers.iter_mut().for_each(|l| put(&mut l.layer));
        r.layers.iter_mut().for_each(|l| put(&mut l.layer));
        r.layer_values.iter_mut().for_each(|l| put(&mut l.layer));
        r.pile_params.iter_mut().for_each(|l| put(&mut l.layer));
    }
}

/// The boreholes the readings know, by their keys: those with a log, a sample or a layer.
fn boreholes_in<'a>(answers: impl Iterator<Item = &'a Answer>) -> BTreeMap<String, String> {
    let none = BTreeMap::new();
    let names = answers.flat_map(|a| {
        let r = &a.reading;
        let logs = r.logs.iter().map(|l| &l.borehole);
        let samples = r.samples.iter().map(|l| &l.borehole);
        logs.chain(samples)
            .chain(r.log_layers.iter().map(|l| &l.borehole))
    });
    let names = names.filter(|n| !absent(n) && boreholes_of(n, &none).is_empty());
    let mut out = BTreeMap::new();
    for n in names {
        out.entry(borehole_key(n))
            .or_insert_with(|| n.trim().to_string());
    }
    out
}

/// Takes the boreholes out of `m` of which nothing under the ground is known: a table of all
/// boreholes of a site may name one whose log is not in the report. The model of a project has no
/// place for them.
fn leave_bare(m: &mut Entries, out: &mut Vec<Discrepancy>) {
    let known: BTreeSet<String> = m
        .values()
        .filter(|e| matches!(e.kind, Kind::Sample | Kind::LogLayer))
        .filter_map(|e| e.key.split(['@', '/']).next().map(str::to_string))
        .collect();
    let deep = |e: &Entry| {
        ["end_mm", "water_mm"]
            .iter()
            .any(|f| mm_of(e, f).is_some_and(|v| v > 0))
    };
    let is = |e: &&Entry| e.kind == Kind::Log && !known.contains(&e.key) && !deep(e);
    let bare: Vec<Entry> = m.values().filter(is).cloned().collect();
    for e in bare {
        let quotes = std::slice::from_ref(&e.quote);
        out.push(discrepancy(
            "borehole-bare",
            e.page,
            &e.what,
            &[],
            quotes,
            &[],
        ));
        m.retain(|(kind, key), l| {
            let named =
                |l: &Entry| get(l, "label").is_some_and(|v| borehole_key(&v.text()) == e.key);
            !(*kind == Kind::Log && *key == e.key || *kind == Kind::Label && named(l))
        });
    }
}

/// The draft and the discrepancies of a report read twice. `file` is how the draft names
/// the report (`inputs/geology/report.pdf`); `pages` the pages as shown to the model; `lost`
/// those that were not read whole.
pub fn assemble(
    file: &str,
    pages: &[PageText],
    a: &[Answer],
    b: &[Answer],
    lost: &Lost,
) -> Outcome {
    let named = boreholes_in(a.iter().chain(b));
    let ([mut a, mut b], holes) = depths::settled([a, b].map(|of| of_each(of, &named)));
    one_name([&mut a, &mut b]);
    let twice = depths::twice(a.iter().chain(&b), &holes);
    let known = Known { holes, twice };
    let read = |answers: &[Answer]| {
        let (mut list, mut remarks) = (Vec::new(), Vec::new());
        for x in answers {
            list.extend(entries_of(&x.reading, &x.part, pages, &known, &mut remarks));
        }
        // In whatever order its pages were read, a thing is where the report has it first.
        list.sort_by_key(|e| e.page);
        (merge(list, &mut remarks), remarks)
    };
    let ((ea, ra), (eb, rb)) = (read(&a), read(&b));
    let lost = &one_sided(&ea, &eb, lost);
    let (of_a, good_a) = not_made_good(ra.clone(), &ea, (&eb, &rb));
    let (of_b, good_b) = not_made_good(rb, &eb, (&ea, &ra));
    let mut out: Vec<Discrepancy> = lost.said().chain(of_a).chain(of_b).collect();
    let (mut merged, by_page, open) = compare(&ea, &eb, lost, &mut out);
    leave_bare(&mut merged, &mut out);
    let ids = borehole_ids(&merged);
    let keys: BTreeMap<String, String> = ids
        .iter()
        .map(|(k, (_, l))| (k.clone(), l.clone()))
        .collect();
    let settled = by_page + by_its_sums(&mut merged, open, &keys, &mut out);
    check_report(&merged, &keys, &mut out);
    let draft = draft_of(file, pages, &merged, (&known, &lost.by_scale), &mut out);
    let out = gathered(out);
    // The same remark from both readings is said once; then by page.
    let mut seen = BTreeSet::new();
    let mut list: Vec<Discrepancy> = out
        .into_iter()
        .filter(|d| {
            seen.insert((
                d.kind.clone(),
                d.page,
                d.what.clone(),
                d.values.clone(),
                d.quotes.clone(),
            ))
        })
        .collect();
    list.sort_by_key(|d| d.page);
    for d in &mut list {
        d.at = d.about.take().and_then(|a| place_of(&draft, &ids, &a));
        let others = std::mem::take(&mut d.others);
        let mut also: Vec<String> = others
            .iter()
            .filter_map(|a| place_of(&draft, &ids, a))
            .collect();
        let mut seen: BTreeSet<String> = d.at.iter().cloned().collect();
        also.retain(|a| seen.insert(a.clone()));
        d.also = also;
        if d.at.is_none() {
            d.given.clear();
        }
    }
    Outcome {
        draft,
        discrepancies: list,
        settled: settled + good_a + good_b,
    }
}

/// What is in a draft, in a few lines: a long one stays in its file.
pub fn summary(draft: &GeologyFile) -> Json {
    let named = |id: &BhId| {
        let of = draft.boreholes.iter().find(|b| b.id == *id);
        of.and_then(|b| b.label.clone())
            .unwrap_or_else(|| id.as_str().to_string())
    };
    let boreholes: Vec<Json> = draft
        .boreholes
        .iter()
        .map(|b| {
            json!({
                "id": b.id,
                "label": b.label,
                "ground_z_mm": b.ground_z_mm,
                "gwt_depth_mm": b.gwt_depth_mm,
                "end_mm": b.end_mm,
                "samples": b.samples.len(),
                "layers": b.layers.len(),
                "lat_lon": b.lat.is_some() && b.lon.is_some(),
            })
        })
        .collect();
    let piles: Vec<Json> = draft
        .piles
        .iter()
        .map(|t| json!({"borehole": named(&t.borehole), "install": t.install}))
        .collect();
    let shallow: BTreeSet<String> = draft.shallow.iter().map(|t| named(&t.borehole)).collect();
    json!({
        "boreholes": boreholes,
        "layers": draft.layers.len(),
        "cpt": draft.cpt.len(),
        "piles": piles,
        "pile_params": draft.pile_params.len(),
        "shallow": shallow,
        "recommendations": draft.recommendations.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(n: u32, lines: &[&str]) -> Page {
        Page::of_lines(n, lines.iter().map(|l| l.to_string()).collect())
    }

    fn empty() -> Reading {
        serde_json::from_value(json!({"decimal_mark": "."})).unwrap()
    }

    #[test]
    fn every_kind_has_its_words() {
        for k in KINDS {
            let t = texts().get(k).unwrap_or_else(|| panic!("{k}"));
            assert!(t.contains("{page}") || t.contains("{pages}"), "{k}: {t}");
        }
        let d = discrepancy(
            "pi-mismatch",
            2,
            "B-1, 5.0 ft",
            &["21".into(), "19".into()],
            &[],
            &[],
        );
        assert!(
            d.text.contains("21") && d.text.contains("19") && d.text.contains('2'),
            "{}",
            d.text
        );
        assert_eq!(layer_name(" 1 "), "\u{441}\u{43b}\u{43e}\u{439} 1");
    }

    /// Two readings of a log. A quote that is not on its page leaves its line out, and two lines
    /// of the report that disagree are said. Of two numbers the one printed in the line is taken,
    /// a value or a row one reading passed over comes from the other; a number out of another
    /// column is printed there as well, so the user is asked, with its place in the draft.
    #[test]
    fn two_readings_are_compared_line_by_line() {
        let pages = vec![page(
            1,
            &[
                "LOG OF BORING B-1",
                "Elevation 10.0 m, water 1.20 m, depth 6.00 m",
                "1.00 - 1.45 CL 18.9 2.04 50",
                "2.00 - 2.45 CL 18.0 2.18 67",
                "Lab: B-1 1.00 w 19.9",
                "3.00 - 3.45 CL 41.2 19.7 17.0 44",
            ],
        )];
        let (shown, _) = shown_pages(&pages);
        let sample = |from: &str, to: &str, w: &str, n: &str, quote: &str| -> SampleLine {
            serde_json::from_value(
                json!({"borehole": "B-1", "from": from, "to": to, "unit": "m",
                "uscs": "CL", "n": n, "w": w, "page": 1, "quote": quote}),
            )
            .unwrap()
        };
        let mut a = empty();
        a.logs = vec![serde_json::from_value(
            json!({"borehole": "B-1", "ground": "10.0", "water": "1.20",
            "end": "6.00", "unit": "m", "page": 1,
            "quote": "Elevation 10.0 m, water 1.20 m, depth 6.00 m"}),
        )
        .unwrap()];
        a.samples = vec![
            sample("1.00", "1.45", "18.9", "50", "1.00 - 1.45 CL 18.9 2.04 50"),
            sample("1.00", "", "19.9", "", "Lab: B-1 1.00 w 19.9"),
            sample("4.00", "4.45", "17.0", "40", "4.00 - 4.45 CL 17.0 40"),
            sample(
                "3.00",
                "3.45",
                "17.0",
                "44",
                "3.00 - 3.45 CL 41.2 19.7 17.0 44",
            ),
        ];
        let mut b = a.clone();
        // A slip of the eye, a row and a value passed over, a value of another column.
        b.samples[0].n = "60".into();
        b.samples[3].w = "19.7".into();
        b.samples[3].n = String::new();
        b.samples.remove(1);
        b.samples.push(sample(
            "2.00",
            "2.45",
            "18.0",
            "67",
            "2.00-2.45 | CL | 18.0 | 2.18 | 67",
        ));
        let part = Part::text(vec![1]);
        let answer = |reading: Reading| Answer {
            part: part.clone(),
            reading,
        };
        let both = |a: &Reading, b: &Reading, lost: &Lost| {
            let (a, b) = (answer(a.clone()), answer(b.clone()));
            assemble("inputs/r.pdf", &shown, &[a], &[b], lost)
        };
        let out = both(&a, &b, &Lost::default());
        let kinds: Vec<&str> = out.discrepancies.iter().map(|d| d.kind.as_str()).collect();
        assert_eq!(
            kinds,
            ["quote-not-found", "report-conflict", "reading-mismatch"],
            "{:#?}",
            out.discrepancies
        );
        assert_eq!(out.settled, 3);
        let asked = &out.discrepancies[2];
        assert_eq!(asked.values, ["17.0", "19.7"]);
        assert_eq!(asked.at.as_deref(), Some("/boreholes/0/samples/2/w_pct"));
        assert_eq!(asked.given, [json!(17), json!(19.7)]);
        let bh = &out.draft.boreholes[0];
        assert_eq!((bh.id.as_str(), bh.label.as_deref()), ("bh-1", Some("B-1")));
        assert_eq!(
            (bh.ground_z_mm.0, bh.gwt_depth_mm.map(|m| m.0), bh.end_mm.0),
            (10_000, Some(1200), 6000)
        );
        let s: Vec<(i64, Option<u32>)> = bh.samples.iter().map(|s| (s.from_mm.0, s.n)).collect();
        assert_eq!(s, [(1000, Some(50)), (2000, Some(67)), (3000, Some(44))]);
        assert_eq!(bh.samples[0].w_pct.map(|w| w.0), Some(18.9));
        // What a careless quote stands in is the line of the report.
        assert_eq!(
            bh.samples[1].src.quote.as_deref(),
            Some("2.00 - 2.45 CL 18.0 2.18 67")
        );
        assert_eq!(out.draft.schema, FORMAT);
        // A row the other reading has under another name is no row it passed over.
        let mut other = a.clone();
        other.samples[3].borehole = "B-2".into();
        let out = both(&a, &other, &Lost::default());
        let kinds = |out: &Outcome| -> Vec<String> {
            let all = out.discrepancies.iter().map(|d| d.kind.clone());
            all.filter(|k| k.starts_with("reading") || k.starts_with("quote"))
                .collect()
        };
        assert_eq!(
            kinds(&out),
            [
                "quote-not-found",
                "reading-first-only",
                "reading-second-only"
            ]
        );
        // What one reading could not quote, name or read the other has made good.
        let mut well = a.clone();
        well.samples[2] = sample("2.00", "", "18.0", "67", "2.00 - 2.45 CL 18.0 2.18 67");
        let mut ill = well.clone();
        ill.samples[2].quote = "two metres down it is clay".into();
        ill.samples[3].w = "l7.0".into();
        let out = both(&well, &ill, &Lost::default());
        assert_eq!(kinds(&out), [] as [&str; 0], "{:#?}", out.discrepancies);
        assert!(out.settled >= 2, "{}", out.settled);
        let trouble = |out: &Outcome| {
            let is =
                |d: &&Discrepancy| ["quote-not-found", "number-unreadable"].contains(&&*d.kind);
            out.discrepancies.iter().filter(is).count()
        };
        assert_eq!(trouble(&out), 0);
        assert_eq!(trouble(&both(&ill, &ill, &Lost::default())), 2);
        // Nor what the same reading has quoted well elsewhere, the values being the same.
        let mut ill_and_well = ill.clone();
        ill_and_well.samples.push(well.samples[2].clone());
        let out = both(&ill_and_well, &ill_and_well, &Lost::default());
        assert_eq!(trouble(&out), 1, "the number");
        ill_and_well.samples[2].w = "18.9".into();
        let out = both(&ill_and_well, &ill_and_well, &Lost::default());
        assert_eq!(trouble(&out), 2);
        // A page one reading has lost is no difference between them.
        let once = Lost {
            second: [1].into(),
            ..Lost::default()
        };
        let mut fewer = other.clone();
        fewer.samples.clear();
        let out = both(&well, &fewer, &once);
        assert_eq!(kinds(&out), [] as [&str; 0], "{:#?}", out.discrepancies);
        assert_eq!(out.discrepancies[0].kind, "page-once");
        // What is in a draft, in a few lines.
        let v = summary(&out.draft);
        assert_eq!(v["boreholes"][0]["label"], "B-1");
        assert_eq!(v["boreholes"][0]["samples"], 3);
    }

    /// The page `lines` read as `a` and as `b` say.
    fn read_as(lines: &[&str], a: Json, b: Json) -> Outcome {
        let (shown, _) = shown_pages(&[page(1, lines)]);
        let answer = |mut v: Json| {
            v["decimal_mark"] = ".".into();
            for l in v
                .as_object_mut()
                .unwrap()
                .values_mut()
                .filter_map(Json::as_array_mut)
            {
                l.iter_mut().for_each(|l| l["page"] = 1.into());
            }
            Answer {
                part: Part::text(vec![1]),
                reading: serde_json::from_value(v).unwrap(),
            }
        };
        assemble(
            "r.pdf",
            &shown,
            &[answer(a)],
            &[answer(b)],
            &Lost::default(),
        )
    }

    /// What is asked, by kind and values, without the values taken by a rule.
    fn asked(out: &Outcome) -> Vec<(&str, Vec<&str>)> {
        let all = out
            .discrepancies
            .iter()
            .filter(|d| !d.kind.starts_with("assumed"));
        all.map(|d| {
            (
                d.kind.as_str(),
                d.values.iter().map(String::as_str).collect(),
            )
        })
        .collect()
    }

    /// Where two readings differ about the column of a number, the report itself decides what it
    /// can: a number printed once is one thing, and the sums of a row come out.
    #[test]
    fn the_report_settles_what_it_can() {
        let row = "3.00 - 3.45 CL 41.2 19.7 21.5 17.0 2.04 >50.0 44";
        let lines = ["BH-1", "Depth 6.00 m", row];
        let log = json!([{"borehole": "BH-1", "end": "6.00", "unit": "m", "quote": lines[1]}]);
        let of = |more: Json| {
            let mut l = json!({"borehole": "BH-1", "from": "3.00", "to": "3.45", "unit": "m",
                "ll": "41.2", "pl": "19.7", "pi": "21.5", "w": "17.0", "gamma": "2.04",
                "gamma_unit": "t/m3", "uc": ">50.0", "uc_unit": "t/m2", "n": "44", "quote": row});
            for (k, v) in more.as_object().unwrap() {
                l[k.as_str()] = v.clone();
            }
            json!({"logs": log, "samples": [l]})
        };
        let sample = |out: &Outcome| {
            let s = &out.draft.boreholes[0].samples[0];
            let of = |v: Option<Real>| v.map(|v| v.0);
            (of(s.ll_pct), of(s.pl_pct), of(s.w_pct), s.n)
        };
        let right = (Some(41.2), Some(19.7), Some(17.0), Some(44));
        // What an instrument could not measure is no number, and no trouble.
        let out = read_as(&lines, of(json!({})), of(json!({})));
        assert_eq!((asked(&out), sample(&out)), (vec![], right));
        assert_eq!(out.draft.boreholes[0].samples[0].uc_pocket_kpa, None);
        // 17.0 stands there once and is no pressure and no blows as well; the right reading may
        // be either of the two.
        let twice = json!({"n": "17.0", "uc": "17.0"});
        for (a, b) in [(json!({}), twice.clone()), (twice, json!({}))] {
            let out = read_as(&lines, of(a), of(b));
            assert_eq!((asked(&out), sample(&out)), (vec![], right));
            assert!(out.settled >= 2, "{}", out.settled);
        }
        // The limit of an instrument is no plasticity limit.
        let out = read_as(&lines, of(json!({"pl": "50.0"})), of(json!({})));
        assert_eq!((asked(&out), sample(&out)), (vec![], right));
        // PL and w taken for each other: with one of the readings PI is LL less PL.
        let swapped = json!({"pl": "17.0", "w": "19.7"});
        for (a, b) in [(json!({}), swapped.clone()), (swapped, json!({}))] {
            let out = read_as(&lines, of(a), of(b));
            assert_eq!((asked(&out), sample(&out)), (vec![], right));
        }
        // No soil weighs 44 t/m3.
        let heavy = json!({"gamma": "44", "n": ""});
        for (a, b) in [(json!({}), heavy.clone()), (heavy, json!({}))] {
            let out = read_as(&lines, of(a), of(b));
            assert_eq!((asked(&out), sample(&out)), (vec![], right));
        }
        // N and w for each other: nothing tells, and the user is asked, once for each.
        let out = read_as(&lines, of(json!({})), of(json!({"w": "44", "n": "17"})));
        let mismatch = |a, b| ("reading-mismatch", vec![a, b]);
        assert_eq!(asked(&out), [mismatch("44", "17"), mismatch("17.0", "44")]);
        assert_eq!(sample(&out), right);
        // One number, and each of them has it in a column the other leaves empty.
        let lines = [lines[0], lines[1], "4.00 - 4.45 CL 17.0 44"];
        let of = |field: &str| {
            let mut l = json!({"borehole": "BH-1", "from": "4.00", "to": "4.45", "unit": "m",
                "n": "44", "quote": lines[2]});
            l[field] = "17.0".into();
            json!({"logs": log, "samples": [l]})
        };
        let out = read_as(&lines, of("w"), of("ll"));
        let nothing = "\u{2014}";
        assert_eq!(
            asked(&out),
            [mismatch(nothing, "17.0"), mismatch("17.0", nothing)]
        );
        let asked = out.discrepancies.iter().find(|d| d.values[0] == "17.0");
        let asked = asked.unwrap();
        assert_eq!(asked.at.as_deref(), Some("/boreholes/0/samples/0/w_pct"));
        assert_eq!(asked.given, [json!(17), Json::Null]);
        assert_eq!(sample(&out), (None, None, Some(17.0), Some(44)));
    }

    /// A sample stands in its log and in the summary of the laboratory. A value that one reading
    /// took out of the blows of the log is asked about, whether or not it has the other line.
    #[test]
    fn a_value_of_the_wrong_line_is_asked_about() {
        let lines = [
            "BH-1",
            "Depth 6.00 m",
            "3.00 - 3.45 SS CL 50/4\"",
            "3.00 - 3.45 CL 18.2 2.18 50/4\"",
        ];
        let log = json!([{"borehole": "BH-1", "end": "6.00", "unit": "m", "quote": lines[1]}]);
        let row = |i: usize, w: &str| {
            json!({"borehole": "BH-1", "from": "3.00", "to": "3.45", "unit": "m", "uscs": "CL",
                "blows": "50/4\"", "w": w, "quote": lines[i]})
        };
        let of = |rows: &[Json]| json!({"logs": log, "samples": rows});
        let right = of(&[row(2, ""), row(3, "18.2")]);
        for ill in [of(&[row(2, "4"), row(3, "18.2")]), of(&[row(2, "4")])] {
            for (a, b, is) in [(&right, &ill, ["18.2", "4"]), (&ill, &right, ["4", "18.2"])] {
                let out = read_as(&lines, a.clone(), b.clone());
                assert_eq!(asked(&out), [("reading-mismatch", is.to_vec())]);
            }
        }
    }

    /// The sums of a table that do not come out are one remark on it, by the worst of them; what
    /// only checks the report is nothing to choose a reading of.
    #[test]
    fn a_table_is_no_heap_of_questions() {
        let lines = |qeb: [&str; 4]| {
            let mut all = vec![
                "BH-1 driven, concrete 2.4 t/m3, FS 2.5".to_string(),
                "Depth 6.00 m".to_string(),
                "0.00 - 6.00 6.00".to_string(),
            ];
            let depths = ["3.00", "4.00", "5.00", "6.00"];
            all.extend(depths.map(|d| format!("{d} {d} 278.0")));
            // The friction on the four sides of 0.20 m.
            let of = ["2.40", "3.20", "4.00", "4.80"];
            let row = |i: usize| format!("0.20 {} {} end {}", qeb[i], of[i], depths[i]);
            all.extend((0..4).map(row));
            all
        };
        let read = |lines: &[String], wp: Option<&str>| {
            let pile = |more: Json, quote: &String| {
                let mut l = json!({"borehole": "BH-1", "install": "driven", "quote": quote});
                let more = more.as_object().unwrap().clone();
                l.as_object_mut().unwrap().extend(more);
                l
            };
            let cells = |l: &String| -> Vec<String> { l.split(' ').map(str::to_string).collect() };
            let tip = |l: &String| {
                let c = cells(l);
                let of = json!({"tip": c[0], "unit": "m", "qsf_per_m": c[1], "qsf_unit": "t/m",
                    "qb": c[2], "qb_unit": "t/m2"});
                pile(of, l)
            };
            let row = |l: &String| {
                let c = cells(l);
                let of = json!({"size": c[0], "shape": "square", "size_unit": "m", "tip": c[4],
                    "tip_unit": "m", "qsf": c[2], "qeb": c[1], "force_unit": "t"});
                pile(of, l)
            };
            let mut rows: Vec<Json> = lines[7..].iter().map(row).collect();
            if let Some(wp) = wp {
                rows[0]["wp"] = wp.into();
            }
            let head = json!({"friction_from": "0.00", "unit": "m", "concrete": "2.4",
                "concrete_unit": "t/m3", "fs": "2.5"});
            let friction = json!({"from": "0.00", "to": "6.00", "unit": "m", "v": "6.00",
                "v_unit": "t/m"});
            json!({
                "logs": [{"borehole": "BH-1", "end": "6.00", "unit": "m", "quote": lines[1]}],
                "pile_tables": [pile(head, &lines[0])],
                "pile_friction": [pile(friction, &lines[2])],
                "pile_tips": lines[3..7].iter().map(tip).collect::<Vec<_>>(),
                "pile_rows": rows,
            })
        };
        let out = |qeb: [&str; 4], wp: Option<&str>| {
            let lines = lines(qeb);
            let all: Vec<&str> = lines.iter().map(String::as_str).collect();
            read_as(&all, read(&lines, wp), read(&lines, None))
        };
        // 278 t/m2 on 0.04 m2 are 11.12 t; a laboratory has more digits than it prints.
        assert_eq!(asked(&out(["11.12"; 4], None)), []);
        assert_eq!(asked(&out(["11.125"; 4], None)), []);
        // A weight that is not printed there and only one reading has: the draft takes none.
        assert_eq!(asked(&out(["11.12"; 4], Some("0.29"))), []);
        let ill = out(["11.12", "11.21", "12.12", "11.21"], None);
        assert_eq!(asked(&ill), [("arithmetic", vec!["12.12 t", "11.12 t"])]);
        let of = |d: &&Discrepancy| d.kind == "arithmetic";
        let text = &ill.discrepancies.iter().find(of).unwrap().text;
        assert!(text.ends_with(": 2."), "{text}");
    }

    /// The samples of two boreholes under the name of one are one question; a few values that a
    /// report prints in two ways are asked about one by one.
    #[test]
    fn two_tables_of_one_borehole_are_one_question() {
        let out = |rows: usize| {
            let first = ["1.00 18.9 50", "2.00 18.0 67", "3.00 19.4 58"];
            let second = ["1.00 12.5 30", "2.00 13.4 66", "3.00 14.6 62"];
            let mut lines = vec!["BH-1 depth 6.00 m", "BH-2 depth 6.00 m"];
            lines.extend(&first[..rows]);
            lines.extend(&second[..rows]);
            let sample = |l: &&str| {
                let c: Vec<&str> = l.split(' ').collect();
                json!({"borehole": "BH-2", "from": c[0], "unit": "m", "w": c[1], "n": c[2],
                    "quote": l})
            };
            let log = |l: &&str| {
                let name = l.split(' ').next().unwrap();
                json!({"borehole": name, "end": "6.00", "unit": "m", "quote": l})
            };
            let v = json!({"logs": lines[..2].iter().map(log).collect::<Vec<_>>(),
                "samples": lines[2..].iter().map(sample).collect::<Vec<_>>()});
            read_as(&lines, v.clone(), v)
        };
        let conflicts = |out: &Outcome| -> Vec<(usize, bool)> {
            let of = out.discrepancies.iter();
            let of = of.filter(|d| d.kind == "report-conflict");
            of.map(|d| (d.also.len(), d.text.contains(" 5: ")))
                .collect()
        };
        assert_eq!(conflicts(&out(2)), [(0, false); 4]);
        let heap = out(3);
        assert_eq!(conflicts(&heap), [(5, true)], "{:#?}", heap.discrepancies);
    }

    /// A page of which one reading has hardly anything was read once.
    #[test]
    fn a_page_one_reading_passed_over_is_told() {
        let rows = [
            "1.00 1.45 18.9 50",
            "2.00 2.45 18.0 67",
            "3.00 3.45 19.4 58",
            "4.00 4.45 17.1 40",
        ];
        let lines = [&["BH-1", "Depth 6.00 m"][..], &rows].concat();
        let read = |n: usize| {
            let row = |l: &&str| {
                let c: Vec<&str> = l.split(' ').collect();
                json!({"borehole": "BH-1", "from": c[0], "to": c[1], "unit": "m", "w": c[2],
                    "n": c[3], "quote": l})
            };
            json!({"logs": [{"borehole": "BH-1", "end": "6.00", "unit": "m", "quote": lines[1]}],
                "samples": rows[..n].iter().map(row).collect::<Vec<_>>()})
        };
        for (a, b, is) in [
            (4, 4, None),
            (4, 2, None),
            (4, 1, Some("page-once")),
            (0, 4, Some("page-once")),
        ] {
            let out = read_as(&lines, read(a), read(b));
            let kinds: Vec<&str> = asked(&out).into_iter().map(|(k, _)| k).collect();
            assert_eq!(kinds, is.into_iter().collect::<Vec<_>>(), "{a} {b}");
            assert_eq!(out.draft.boreholes[0].samples.len(), 4);
        }
    }

    /// Every place a question names is one of the draft.
    #[test]
    fn a_question_knows_its_place_in_the_draft() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/geology/pdf");
        let mut places = 0;
        for file in std::fs::read_dir(dir).unwrap() {
            let file = file.unwrap().path();
            let name = file.display().to_string();
            if !name.ends_with(".draft.json") {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            let v: Json = serde_json::from_str(&text).unwrap();
            for d in v["discrepancies"].as_array().unwrap() {
                let also = d["also"].as_array().into_iter().flatten();
                for at in d["at"]
                    .as_str()
                    .into_iter()
                    .chain(also.filter_map(Json::as_str))
                {
                    let (element, _) = at.rsplit_once('/').unwrap();
                    assert!(v["draft"].pointer(element).is_some(), "{name}: {d}");
                    places += 1;
                }
            }
        }
        assert!(places > 20, "{places}");
    }

    #[test]
    fn coordinates_of_many_countries() {
        let names = include_str!("../../tests/geology/names.json");
        let names: Json = serde_json::from_str(names).unwrap();
        for v in names["degrees"].as_array().unwrap() {
            let said = degrees(v[0].as_str().unwrap());
            let same = match (said, v[1].as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                (a, b) => a == b,
            };
            assert!(same, "{v} is {said:?}");
        }
    }

    /// Reports leave out what their reader knows, and print what no model of a project can have. The
    /// draft has the rest, `geology.import` takes it, and what is not in it is told.
    #[test]
    fn a_draft_can_be_taken_whatever_the_report_lacks() {
        let lines = [
            "BH-1 12.40 9.10 15.0 19.2 99.0",
            "BH-2 12.10 40.0 15.0 530000 180000",
            "BH-3 - 9.00 - - -",
            "BH-4 11.90 - - - -",
            "BH-1 fill 12.40 10.90",
            "BH-1 clay 10.90 2.40 -2.60",
            "BH-2 sand 1.5 0.9",
            "BH-2 clay 2.0",
            "BH-2 1.00-3.00 18",
            "BH-2 2.50 14",
        ];
        let pages = [page(1, &lines)];
        let at = |i: usize, mut v: Json| {
            v["page"] = 1.into();
            v["quote"] = lines[i].into();
            v["unit"] = "m".into();
            v
        };
        let v = json!({
            "decimal_mark": ".",
            "logs": [
                at(0, json!({"borehole": "BH-1", "ground": "12.40", "water": "elevation 9.10",
                    "end": "15.0", "lat": "19.2", "lon": "99.0"})),
                at(1, json!({"borehole": "BH-2", "ground": "12.10", "water": "40.0", "end": "15.0",
                    "lat": "530000", "lon": "180000"})),
                at(2, json!({"borehole": "BH-3", "water": "elevation 9.00"})),
                at(3, json!({"borehole": "BH-4", "ground": "11.90"})),
            ],
            "log_layers": [
                at(4, json!({"borehole": "BH-1", "layer": "fill", "top": "12.40", "bottom": "10.90"})),
                // The log goes on over another sheet in the middle of the clay.
                at(5, json!({"borehole": "BH-1", "layer": "clay", "top": "10.90", "bottom": "2.40"})),
                at(5, json!({"borehole": "BH-1", "layer": "Clay", "top": "2.40", "bottom": "-2.60"})),
                at(7, json!({"borehole": "BH-2", "layer": "clay", "top": "2.0"})),
            ],
            "samples": [
                at(8, json!({"borehole": "BH-2", "from": "1.00", "to": "3.00", "w": "18"})),
                at(9, json!({"borehole": "BH-2", "from": "2.50", "n": "14"})),
            ],
        });
        let reading: Reading = serde_json::from_value(v).unwrap();
        let read = |reading: &Reading| {
            let part = Part::text(vec![1]);
            let answers = [Answer {
                part,
                reading: reading.clone(),
            }];
            let (shown, _) = shown_pages(&pages);
            assemble("r.pdf", &shown, &answers, &answers, &Lost::default())
        };
        let got = read(&reading);
        let [one, two] = &got.draft.boreholes[..] else {
            panic!("{:#?}", got.draft.boreholes);
        };
        let layers = |b: &BoreholeIn| -> Vec<(i64, i64)> {
            b.layers
                .iter()
                .map(|l| (l.top_mm.0, l.bottom_mm.0))
                .collect()
        };
        assert_eq!(layers(one), [(0, 1500), (1500, 15_000)]);
        assert_eq!(
            (one.gwt_depth_mm, one.lat),
            (Some(Mm(3300)), Some(Real(19.2)))
        );
        // A layer without a bottom goes to the end of its borehole.
        assert_eq!(layers(two), [(2000, 15_000)]);
        assert_eq!((two.gwt_depth_mm, two.lat, two.lon), (None, None, None));
        let samples = |b: &BoreholeIn| -> Vec<(i64, i64)> {
            b.samples.iter().map(|s| (s.from_mm.0, s.to_mm.0)).collect()
        };
        assert_eq!(samples(two), [(1000, 2500), (2500, 2950)]);
        let kinds: Vec<(&str, &str)> = got
            .discrepancies
            .iter()
            .map(|d| (&d.kind[..], &d.what[..]))
            .collect();
        let want = [
            ("level-alone", "BH-3"),
            ("borehole-bare", "BH-3"),
            ("sample-cut", "BH-2, 1.00 m"),
            ("assumed-sample-end", "BH-2"),
            ("out-of-limits", "BH-2, water"),
        ];
        assert_eq!(kinds, want, "{:#?}", got.discrepancies);
        assert!(crate::geology::check(&got.draft)
            .iter()
            .all(|i| i.code.as_str() == "geology-gwt-missing"));
        // A layer whose rows do not agree which way is down is left out.
        let mut other = reading;
        let mut wrong = other.log_layers[3].clone();
        (wrong.top, wrong.bottom) = ("1.5".into(), "0.9".into());
        wrong.quote = lines[6].into();
        let mut more = wrong.clone();
        (more.layer, more.top, more.bottom) = ("silt".into(), "0".into(), "0.9".into());
        other.log_layers[3].bottom = "15.0".into();
        other.log_layers.extend([wrong, more]);
        let got = read(&other);
        assert_eq!(layers(&got.draft.boreholes[1]), [(0, 900), (2000, 15_000)]);
        let of = |d: &&Discrepancy| d.kind == "layer-order";
        let said: Vec<&Discrepancy> = got.discrepancies.iter().filter(of).collect();
        assert!(said[0].text.contains("1.5 m") && said[0].text.contains("0.9 m"));
        // A number that lost its point is no height of a place on earth.
        other.logs[0].ground = "12400".into();
        other.samples[1].from = "99999999999999999999".into();
        let got = read(&other);
        let of = |d: &&Discrepancy| d.kind == "number-unreadable";
        assert_eq!(got.discrepancies.iter().filter(of).count(), 2);
        let text = serde_json::to_string(&got.draft).unwrap();
        assert!(crate::geology::read(&text).is_ok(), "{text}");
    }

    #[test]
    fn pages_are_listed_as_people_write_them() {
        let pages = |all: &[u32]| all.iter().copied().collect::<BTreeSet<u32>>();
        assert_eq!(in_runs(&pages(&[3, 7, 8, 9, 12, 13])), "3, 7-9, 12, 13");
        assert_eq!(Lost::default().said().count(), 0);
        let lost = Lost {
            first: pages(&[2, 3]),
            second: pages(&[3, 9]),
            pictures: pages(&[5, 6, 7]),
            once: pages(&[3, 9, 12]),
            rows: [(8, vec!["1.00 2 3".into(); 7])].into(),
            ..Lost::default()
        };
        let said: Vec<Discrepancy> = lost.said().collect();
        assert_eq!(said[3].quotes.len(), ROWS_QUOTED);
        assert!(said[3].text.contains(" 7"), "{}", said[3].text);
        let said: Vec<_> = said
            .iter()
            .map(|d| {
                (
                    d.kind.as_str(),
                    d.page,
                    d.what.as_str(),
                    d.text.contains(&d.what),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                ("page-unread", 3, "3", true),
                ("page-once", 2, "2, 9, 12", true),
                ("page-picture", 5, "5-7", true),
                ("rows-left", 8, "1.00 2 3", true),
            ]
        );
    }

    /// The report th-geo-01 against itself, as PR 3.3 checked it by a script: every row of
    /// its capacity tables, every friction at a tip and every pressure, from
    /// `tests/geology/th01/`, printed as the report prints them. The only mistakes are the
    /// four pressures of 34.17 at 3.00 m that the formula of the report, with the cohesion
    /// of 21.88, makes 34.13.
    #[test]
    fn th01_arithmetic_has_only_its_one_mistake() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/geology/th01");
        let read = |f: &str| -> Json {
            serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{f}")).unwrap()).unwrap()
        };
        let (g, t) = (read("geology.json"), read("report-tables.json"));
        let f2 = |v: &Json| format!("{:.2}", v.as_f64().unwrap());
        let m2 = |v: &Json| format!("{:.2}", v.as_f64().unwrap() / 1000.0);
        let bh = |id: &Json| format!("BH-{}", &id.as_str().unwrap()[3..]);
        let mut r = empty();
        let mut lines: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        let mut line = |page: u32, q: String| -> String {
            lines.entry(page).or_default().push(q.clone());
            q
        };
        for log in g["boreholes"].as_array().unwrap() {
            let q = line(50, format!("{} 6.00", bh(&log["id"])));
            r.logs.push(
                serde_json::from_value(
                    json!({"borehole": bh(&log["id"]), "ground": "", "water": "",
                "end": "6.00", "unit": "m", "lat": "", "lon": "", "page": 50, "quote": q}),
                )
                .unwrap(),
            );
        }
        for p in g["piles"].as_array().unwrap() {
            let tb = t["piles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["borehole"] == p["borehole"] && x["install"] == p["install"])
                .unwrap();
            let (b, inst) = (bh(&p["borehole"]), p["install"].as_str().unwrap());
            let calc = tb["calc_page"].as_u64().unwrap() as u32;
            let head = line(
                calc,
                format!(
                    "{b} {inst} from {} concrete 2.4 FS 2.5 and 3.0",
                    m2(&p["friction_from_mm"])
                ),
            );
            r.pile_tables.push(
                serde_json::from_value(json!({"borehole": b, "install": inst,
                "friction_from": m2(&p["friction_from_mm"]), "unit": "m", "concrete": "2.4",
                "concrete_unit": "t/m3", "fs": "2.5 and 3.0", "page": calc, "quote": head}))
                .unwrap(),
            );
            for l in p["fs_t_per_m"].as_array().unwrap() {
                let q = line(
                    calc,
                    format!(
                        "{} - {} {}",
                        m2(&l["from_mm"]),
                        m2(&l["to_mm"]),
                        f2(&l["v"])
                    ),
                );
                r.pile_friction.push(
                    serde_json::from_value(json!({"borehole": b, "install": inst,
                    "from": m2(&l["from_mm"]), "to": m2(&l["to_mm"]), "unit": "m", "v": f2(&l["v"]),
                    "v_unit": "t/m", "page": calc, "quote": q}))
                    .unwrap(),
                );
            }
            for x in tb["qsf_t_per_m_at_tip"].as_array().unwrap() {
                let qb = p["qb_t_m2"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|y| y["tip_mm"] == x["tip_mm"])
                    .unwrap();
                let q = line(
                    calc,
                    format!("{} {} (Lp) {} Aeb", m2(&x["tip_mm"]), f2(&x["v"]), qb["v"]),
                );
                r.pile_tips.push(serde_json::from_value(json!({"borehole": b, "install": inst,
                    "tip": m2(&x["tip_mm"]), "unit": "m", "qsf_per_m": f2(&x["v"]), "qsf_unit": "t/m",
                    "qb": qb["v"].to_string(), "qb_unit": "t/m2", "page": calc, "quote": q})).unwrap());
            }
            let page = tb["page"].as_u64().unwrap() as u32;
            for row in tb["rows"].as_array().unwrap() {
                let (size, shape) = match row.get("side_mm") {
                    Some(s) => (m2(s), "square"),
                    None => (m2(&row["dia_mm"]), "round"),
                };
                let cells = [
                    size.clone(),
                    m2(&row["tip_mm"]),
                    f2(&row["qsf_t"]),
                    f2(&row["qeb_t"]),
                    f2(&row["wp_t"]),
                    f2(&row["qu_t"]),
                    f2(&row["qa_t"]["2.5"]),
                    f2(&row["qa_t"]["3.0"]),
                ];
                let q = line(page, format!("{inst} {}", cells.join(" ")));
                r.pile_rows.push(serde_json::from_value(json!({"borehole": b, "install": inst, "size": size,
                    "shape": shape, "size_unit": "m", "tip": cells[1], "tip_unit": "m", "qsf": cells[2],
                    "qeb": cells[3], "wp": cells[4], "qu": cells[5], "force_unit": "t",
                    "qa": [{"fs": "2.5", "v": cells[6]}, {"fs": "3.0", "v": cells[7]}],
                    "page": page, "quote": q})).unwrap());
            }
        }
        for s in t["shallow"].as_array().unwrap() {
            let (b, page) = (bh(&s["borehole"]), s["page"].as_u64().unwrap() as u32);
            let q = line(page, format!("{b} Skempton B = L = 2.00 m FS = 5.0"));
            r.pressure_methods.push(
                serde_json::from_value(json!({"borehole": b, "formula": "Skempton (1951)",
                "b": "2.00", "l": "2.00", "size_unit": "m", "fs": "5.0", "page": page, "quote": q}))
                .unwrap(),
            );
            for (row, c) in s["rows"]
                .as_array()
                .unwrap()
                .iter()
                .zip(s["c_t_m2"].as_array().unwrap())
            {
                let d = m2(&row["depth_mm"]);
                let q = line(page, format!("{d} {}", f2(&row["qa_t_m2"])));
                r.pressures.push(
                    serde_json::from_value(json!({"borehole": b, "depth": d, "depth_unit": "m",
                    "qa": f2(&row["qa_t_m2"]), "unit": "t/m2", "page": page, "quote": q}))
                    .unwrap(),
                );
                let q = line(page, format!("C {d} {}", f2(c)));
                r.cohesions.push(
                    serde_json::from_value(json!({"borehole": b, "depth": d, "depth_unit": "m",
                    "c": f2(c), "unit": "t/m2", "page": page, "quote": q}))
                    .unwrap(),
                );
            }
        }
        let pages: Vec<Page> = lines
            .into_iter()
            .map(|(n, l)| Page::of_lines(n, l))
            .collect();
        let numbers: Vec<u32> = pages.iter().map(|p| p.number).collect();
        let (shown, _) = shown_pages(&pages);
        let part = Part::text(numbers);
        let out = assemble(
            "th01.pdf",
            &shown,
            &[Answer {
                part: part.clone(),
                reading: r.clone(),
            }],
            &[Answer { part, reading: r }],
            &Lost::default(),
        );
        // The same row of every borehole has it, and it is asked about once.
        let found: Vec<&Discrepancy> = out
            .discrepancies
            .iter()
            .filter(|d| !d.kind.starts_with("assumed"))
            .collect();
        let [d] = found[..] else {
            panic!("{:#?}", out.discrepancies);
        };
        assert_eq!((&d.kind[..], d.page), ("arithmetic", 35));
        assert_eq!(d.values, ["34.17 t/m2", "34.13 t/m2"]);
        assert!(d.text.contains("36-38"), "{}", d.text);
        let places: Vec<&String> = d.at.iter().chain(&d.also).collect();
        assert_eq!(places.len(), 4, "{places:?}");
        assert!(places.iter().all(|p| p.ends_with("/qa_t_m2")), "{places:?}");
        // Every table is in the draft, as the transfer of PR 3.3 holds it.
        assert_eq!(out.draft.piles.len(), 8);
        assert_eq!(out.draft.shallow.len(), 16);
        let p = &out.draft.piles[0];
        assert_eq!(
            serde_json::to_value(&p.fs_t_per_m).unwrap(),
            g["piles"][0]["fs_t_per_m"]
        );
        let tips: Vec<(i64, f64)> = p.qb_t_m2.iter().map(|x| (x.tip_mm.0, x.v.0)).collect();
        let want: Vec<(i64, f64)> = g["piles"][0]["qb_t_m2"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| (x["tip_mm"].as_i64().unwrap(), x["v"].as_f64().unwrap()))
            .collect();
        assert_eq!(tips, want);
    }
}
