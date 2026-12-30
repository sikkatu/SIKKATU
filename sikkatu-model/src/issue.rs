// SPDX-License-Identifier: AGPL-3.0-or-later
//! Findings. Every check of Sikkatu returns [`Issue`] records; their codes are declared
//! once, here, in [`Code`] (kebab-case in JSON), so an issue with an unknown code does
//! not compile. The Russian `message` and `hint` come from templates in
//! `data/messages_ru.json`, one pair per code; `{ids}`, `{id}` and the named parameters
//! of a finding are put into them.
//!
//! Issues sort by severity, code and first id; the optional `data` object does not take
//! part in the order.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::ids::cmp_ids;

/// How bad a finding is. `error` blocks the release, `warning` is shown, `info` is a note.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// The groups of the code catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Model,
    FactSources,
    SketchAndSite,
    SketchAndBoreholes,
    Boreholes,
    BriefAndLlm,
    Staleness,
    Plan,
    Warnings,
    FrameAndPiles,
    Analysis,
    Design,
    Export,
    CadLink,
    Report,
    Rules,
    VendorPacks,
    MepInputs,
    MepStaleness,
    Hvac,
    VentilationAndOpenings,
    Water,
    SewerAndFixtures,
    MepRoutes,
}

macro_rules! codes {
    ($($variant:ident => $text:literal, $group:ident, $sev:ident;)*) => {
        /// Every code of the catalogue, in catalogue order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Code {
            $($variant,)*
        }

        impl Code {
            /// All codes in catalogue order.
            pub const ALL: &'static [Code] = &[$(Code::$variant,)*];

            /// The kebab-case name.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Code::$variant => $text,)*
                }
            }

            /// The group of the catalogue.
            pub fn group(self) -> Group {
                match self {
                    $(Code::$variant => Group::$group,)*
                }
            }

            /// The severity the catalogue gives; a few checks lower it case by case.
            pub fn default_severity(self) -> Severity {
                match self {
                    $(Code::$variant => Severity::$sev,)*
                }
            }

            /// The code with this kebab-case name.
            pub fn parse(s: &str) -> Option<Code> {
                match s {
                    $($text => Some(Code::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

codes! {
    SchemaInvalid => "schema-invalid", Model, Error;
    RefMissing => "ref-missing", Model, Error;
    IdDuplicate => "id-duplicate", Model, Error;
    OriginMissing => "origin-missing", Model, Error;
    CoordNotFinite => "coord-not-finite", Model, Error;
    SizeNotPositive => "size-not-positive", Model, Error;
    LevelOrder => "level-order", Model, Error;
    ContourOpen => "contour-open", Model, Error;
    ContourSelfIntersect => "contour-self-intersect", Model, Error;
    OpeningOutsideWall => "opening-outside-wall", Model, Error;
    EnvelopeOpen => "envelope-open", Model, Error;
    OpeningOverlap => "opening-overlap", Model, Error;
    OpeningTypeMismatch => "opening-type-mismatch", Model, Error;
    RoofPlanePoint => "roof-plane-point", Model, Error;
    SchemaMissingSource => "schema-missing-source", FactSources, Error;
    SketchUnitsSuspect => "sketch-units-suspect", SketchAndSite, Error;
    SketchOpenContour => "sketch-open-contour", SketchAndSite, Error;
    SketchSelfIntersect => "sketch-self-intersect", SketchAndSite, Error;
    SiteNoBoundary => "site-no-boundary", SketchAndSite, Error;
    SketchRoomOutsidePlot => "sketch-room-outside-plot", SketchAndBoreholes, Warning;
    SketchRoomOverlap => "sketch-room-overlap", SketchAndBoreholes, Warning;
    SketchLabelUnknown => "sketch-label-unknown", SketchAndBoreholes, Warning;
    SketchLabelMissing => "sketch-label-missing", SketchAndBoreholes, Warning;
    SketchLabelMany => "sketch-label-many", SketchAndBoreholes, Warning;
    SketchOpeningOffWall => "sketch-opening-off-wall", SketchAndBoreholes, Warning;
    SketchStairMissing => "sketch-stair-missing", SketchAndBoreholes, Warning;
    SketchEntityUnused => "sketch-entity-unused", SketchAndBoreholes, Warning;
    SketchOriginMoved => "sketch-origin-moved", SketchAndBoreholes, Warning;
    SketchPlotMany => "sketch-plot-many", SketchAndBoreholes, Warning;
    SketchPlotMissing => "sketch-plot-missing", SketchAndBoreholes, Warning;
    GeologyGwtMissing => "geology-gwt-missing", SketchAndBoreholes, Warning;
    GeologyNSuspect => "geology-n-suspect", SketchAndBoreholes, Warning;
    GeologyDepthOrder => "geology-depth-order", Boreholes, Error;
    GeologyMissing => "geology-missing", Boreholes, Error;
    BriefMissingBlocking => "brief-missing-blocking", BriefAndLlm, Error;
    BriefConflict => "brief-conflict", BriefAndLlm, Error;
    BriefInfeasible => "brief-infeasible", BriefAndLlm, Error;
    LlmInvalidOutput => "llm-invalid-output", BriefAndLlm, Error;
    StalePlan => "stale-plan", Staleness, Warning;
    StaleResults => "stale-results", Staleness, Warning;
    StaleDesign => "stale-design", Staleness, Warning;
    StaleRoof => "stale-roof", Staleness, Warning;
    PlanRoomOverlap => "plan-room-overlap", Plan, Error;
    PlanGap => "plan-gap", Plan, Error;
    PlanOutsideBuildable => "plan-outside-buildable", Plan, Error;
    RoomAreaLow => "room-area-low", Plan, Error;
    RoomAreaHigh => "room-area-high", Plan, Error;
    RoomWidthLow => "room-width-low", Plan, Error;
    RoomNoDaylight => "room-no-daylight", Plan, Error;
    PlanNoSun => "plan-no-sun", Plan, Warning;
    RoomUnreachable => "room-unreachable", Plan, Error;
    RoomFromOutside => "room-from-outside", Plan, Warning;
    WallOffGrid => "wall-off-grid", Plan, Error;
    StairGeometry => "stair-geometry", Plan, Error;
    OpeningNearNode => "opening-near-node", Plan, Error;
    PlanFootprintMismatch => "plan-footprint-mismatch", Plan, Error;
    ProgramMismatch => "program-mismatch", Plan, Error;
    BriefUnmet => "brief-unmet", Plan, Error;
    WallMissing => "wall-missing", Plan, Error;
    WallHeightMismatch => "wall-height-mismatch", Plan, Error;
    RoomAreaMismatch => "room-area-mismatch", Plan, Error;
    RoofMisplaced => "roof-misplaced", Plan, Error;
    TerraceUnsound => "terrace-unsound", Plan, Error;
    DoorToVoid => "door-to-void", Plan, Error;
    SpanOverLimit => "span-over-limit", Plan, Error;
    PlanNoCandidate => "plan-no-candidate", Plan, Error;
    SketchShiftOver => "sketch-shift-over", Plan, Error;
    RoomAreaOffTarget => "room-area-off-target", Warnings, Warning;
    ColumnInRoom => "column-in-room", Warnings, Warning;
    GeologyFar => "geology-far", Warnings, Warning;
    LandingUnheld => "landing-unheld", Warnings, Warning;
    RelationMismatch => "relation-mismatch", Warnings, Warning;
    SolverVersionMismatch => "solver-version-mismatch", Warnings, Warning;
    SecondSolverFailed => "second-solver-failed", Warnings, Warning;
    HandCountDiffers => "hand-count-differs", Warnings, Warning;
    LoadPathBroken => "load-path-broken", FrameAndPiles, Error;
    LateralSystemMissing => "lateral-system-missing", FrameAndPiles, Error;
    ColumnGap => "column-gap", FrameAndPiles, Error;
    PileMissingUnderColumn => "pile-missing-under-column", FrameAndPiles, Error;
    PileSpacing => "pile-spacing", FrameAndPiles, Error;
    ElementFloating => "element-floating", FrameAndPiles, Error;
    BearingMissing => "bearing-missing", FrameAndPiles, Error;
    BearingLengthLow => "bearing-length-low", FrameAndPiles, Error;
    ElementOverlap => "element-overlap", FrameAndPiles, Error;
    PileNoCapacity => "pile-no-capacity", FrameAndPiles, Error;
    PileCapTooBig => "pile-cap-too-big", FrameAndPiles, Error;
    NormDataMissing => "norm-data-missing", Analysis, Error;
    SolverFailed => "solver-failed", Analysis, Error;
    EquilibriumError => "equilibrium-error", Analysis, Error;
    SolversDiffer => "solvers-differ", Analysis, Error;
    LoadsDiffer => "loads-differ", Analysis, Error;
    ModalMassLow => "modal-mass-low", Analysis, Error;
    PileOverload => "pile-overload", Design, Error;
    PileUplift => "pile-uplift", Design, Error;
    UtilOver => "util-over", Design, Error;
    RebarOverMax => "rebar-over-max", Design, Error;
    DetailingViolation => "detailing-violation", Design, Error;
    SlendernessOver => "slenderness-over", Design, Error;
    DesignNotConverged => "design-not-converged", Design, Error;
    IfcRoundtripMismatch => "ifc-roundtrip-mismatch", Export, Error;
    IfcMeshFailed => "ifc-mesh-failed", Export, Error;
    DxfRoundtripMismatch => "dxf-roundtrip-mismatch", Export, Error;
    SheetIncomplete => "sheet-incomplete", Export, Warning;
    QuantityMismatch => "quantity-mismatch", Export, Error;
    PricesInvalid => "prices-invalid", Export, Error;
    EditsNoBaseline => "edits-no-baseline", Export, Error;
    EditsForeignFile => "edits-foreign-file", Export, Error;
    CadApiUnreachable => "cad-api-unreachable", CadLink, Warning;
    ClaimNoRef => "claim-no-ref", Report, Error;
    ClaimValueMismatch => "claim-value-mismatch", Report, Error;
    ReportNoLimitsBlock => "report-no-limits-block", Report, Error;
    RuleSourceMissing => "rule-source-missing", Rules, Error;
    RuleInvalid => "rule-invalid", Rules, Error;
    VendorUnconfirmed => "vendor-unconfirmed", VendorPacks, Error;
    VendorIncomplete => "vendor-incomplete", VendorPacks, Error;
    VendorConflict => "vendor-conflict", VendorPacks, Error;
    MepInputMissing => "mep-input-missing", MepInputs, Error;
    MepNoPlantRoom => "mep-no-plant-room", MepInputs, Error;
    MepLoadsPreliminary => "mep-loads-preliminary", MepStaleness, Warning;
    StaleMep => "stale-mep", MepStaleness, Warning;
    VrfNoIndoor => "vrf-no-indoor", Hvac, Error;
    VrfNoCandidate => "vrf-no-candidate", Hvac, Error;
    VrfLimit => "vrf-limit", Hvac, Error;
    VrfSize => "vrf-size", Hvac, Error;
    VrfConcentration => "vrf-concentration", Hvac, Error;
    VrfDrain => "vrf-drain", Hvac, Error;
    HydroRule => "hydro-rule", Hvac, Error;
    VentFlow => "vent-flow", VentilationAndOpenings, Error;
    VentFanPressure => "vent-fan-pressure", VentilationAndOpenings, Error;
    VentNoTransfer => "vent-no-transfer", VentilationAndOpenings, Warning;
    MepOpening => "mep-opening", VentilationAndOpenings, Error;
    MepOpeningLate => "mep-opening-late", VentilationAndOpenings, Error;
    WaterJoint => "water-joint", Water, Error;
    WaterMaterial => "water-material", Water, Error;
    WaterHydraulic => "water-hydraulic", Water, Error;
    WaterExpansion => "water-expansion", Water, Error;
    WaterInsulation => "water-insulation", Water, Error;
    WaterHotWait => "water-hot-wait", Water, Warning;
    WaterQuality => "water-quality", Water, Warning;
    SewerRule => "sewer-rule", SewerAndFixtures, Error;
    FixturesNoRoom => "fixtures-no-room", SewerAndFixtures, Error;
    MepNoRoute => "mep-no-route", MepRoutes, Error;
    MepSlope => "mep-slope", MepRoutes, Error;
    MepUnconnected => "mep-unconnected", MepRoutes, Error;
    MepStructConflict => "mep-struct-conflict", MepRoutes, Error;
    MepClash => "mep-clash", MepRoutes, Error;
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Code {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Code {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Code::parse(&s).ok_or_else(|| de::Error::custom(format!("unknown code {s:?}")))
    }
}

impl JsonSchema for Code {
    fn schema_name() -> Cow<'static, str> {
        "Code".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let names: Vec<&str> = Code::ALL.iter().map(|c| c.as_str()).collect();
        json_schema!({ "type": "string", "enum": names })
    }
}

/// One finding.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub code: Code,
    pub severity: Severity,
    /// The elements the finding is about.
    pub ids: Vec<String>,
    pub message: String,
    pub hint: String,
    /// Data for programs; keys depend on the code (`check`, `missing`, `rule`, `seq`,
    /// `ids`, `locked`, `path`, `reason`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Map<String, Value>>,
}

/// The message and hint templates of a code.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    pub message: String,
    pub hint: String,
}

/// The finding templates of `data/messages_<lang>.json` (its `issues` object) in the
/// language of the call, read once per language. The same file holds the messages of
/// call codes (`calls`) and the reasons they name (`reasons`), read by `sikkatu-ops`.
pub fn templates() -> &'static BTreeMap<String, Template> {
    static T: crate::lang::ByLang<BTreeMap<String, Template>> = crate::lang::ByLang::new();
    crate::lang::object(crate::lang::TextFile::Messages, "issues", &T)
}

fn render(template: &str, ids: &[String], params: &[(&str, String)]) -> String {
    let mut s = template.replace("{ids}", &ids.join(crate::lang::list_sep()));
    s = s.replace("{id}", ids.first().map_or("", String::as_str));
    for (k, v) in params {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

impl Issue {
    /// A finding with the catalogue severity; `params` fill the named placeholders.
    pub fn new(code: Code, ids: Vec<String>, params: &[(&str, String)]) -> Issue {
        let (message, hint) = match templates().get(code.as_str()) {
            Some(t) => (
                render(&t.message, &ids, params),
                render(&t.hint, &ids, params),
            ),
            None => (code.as_str().to_string(), String::new()),
        };
        Issue {
            code,
            severity: code.default_severity(),
            ids,
            message,
            hint,
            data: None,
        }
    }

    /// The same finding with another severity.
    pub fn with_severity(mut self, severity: Severity) -> Issue {
        self.severity = severity;
        self
    }

    /// The same finding with one more key in `data`.
    pub fn with_data(mut self, key: &str, value: Value) -> Issue {
        self.data
            .get_or_insert_with(Map::new)
            .insert(key.to_string(), value);
        self
    }

    /// The order of a report: severity, code, first id (none first).
    pub fn order(&self, other: &Issue) -> Ordering {
        let first = |i: &Issue| i.ids.first().cloned();
        self.severity
            .cmp(&other.severity)
            .then_with(|| self.code.as_str().cmp(other.code.as_str()))
            .then_with(|| match (first(self), first(other)) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (Some(a), Some(b)) => cmp_ids(&a, &b),
            })
    }
}

/// Sorts findings into report order; the sort is stable.
pub fn sort_issues(issues: &mut [Issue]) {
    issues.sort_by(|a, b| a.order(b));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_a_template_and_no_other_key_exists() {
        let t = templates();
        for c in Code::ALL {
            let tpl = t
                .get(c.as_str())
                .unwrap_or_else(|| panic!("no template for {c}"));
            assert!(
                !tpl.message.trim().is_empty() && !tpl.hint.trim().is_empty(),
                "{c}"
            );
        }
        for k in t.keys() {
            assert!(Code::parse(k).is_some(), "template for unknown code {k}");
        }
        assert_eq!(t.len(), Code::ALL.len());
    }

    #[test]
    fn codes_are_kebab_and_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for c in Code::ALL {
            let s = c.as_str();
            assert!(seen.insert(s), "{s} twice");
            assert!(
                s.split('-').all(|w| !w.is_empty()
                    && w.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())),
                "{s}"
            );
            assert_eq!(Code::parse(s), Some(*c));
        }
        assert_eq!(Code::ALL.len(), 146);
        assert_eq!(
            Code::ALL
                .iter()
                .filter(|c| c.group() == Group::Model)
                .count(),
            14
        );
    }

    #[test]
    fn issue_json_and_order() {
        let i = Issue::new(
            Code::RefMissing,
            vec!["wal-12".into()],
            &[("where", "wal-12.level".into()), ("ref", "lvl-9".into())],
        );
        assert!(
            i.message.contains("wal-12") && i.message.contains("lvl-9"),
            "{}",
            i.message
        );
        let text = serde_json::to_string(&i).unwrap();
        assert!(text.starts_with(r#"{"code":"ref-missing","severity":"error","ids":["wal-12"],"#));
        let back: Issue = serde_json::from_str(&text).unwrap();
        assert_eq!(back, i);
        let mut v = vec![
            Issue::new(Code::StalePlan, vec![], &[]),
            Issue::new(Code::RefMissing, vec!["wal-10".into()], &[]),
            Issue::new(Code::RefMissing, vec!["wal-2".into()], &[]),
            Issue::new(Code::IdDuplicate, vec![], &[]).with_data("path", "/x".into()),
        ];
        sort_issues(&mut v);
        let got: Vec<(&str, Option<&str>)> = v
            .iter()
            .map(|i| (i.code.as_str(), i.ids.first().map(String::as_str)))
            .collect();
        assert_eq!(
            got,
            [
                ("id-duplicate", None),
                ("ref-missing", Some("wal-2")),
                ("ref-missing", Some("wal-10")),
                ("stale-plan", None)
            ]
        );
    }
}
