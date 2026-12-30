// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one place that decides whether a project holds: every change, every analysis and
//! every release goes through the same checks and gets the same list of findings.
//!
//! [`Check`] reads the model and the rules and answers with a [`CheckReport`]; the
//! [`Suite`] runs the checks in order with `schema` as the gate and folds them into the
//! answer of `verify.all` ([`VerifyReport`]); [`gates`] says which findings keep an
//! operation from starting; [`RulePack`] holds the thresholds of norms as data, each with
//! its source; [`cad`] asks the core of SikkatuCAD about the IFC file of a release
//! ([`CadView`]: `cadtool`, the core in the process, or a record), and [`cad_api`] speaks with
//! the application itself.

pub mod bars;
mod borne;
pub mod brief;
pub mod cad;
pub mod cad_api;
mod cages;
mod caps;
pub mod carpentry;
pub mod check;
pub mod concrete;
pub mod contact;
pub mod design;
pub mod drawings;
pub mod export;
mod flanks;
pub mod gates;
pub mod input;
pub mod joints;
pub mod layout;
pub mod mep;
mod nets;
pub mod norms;
pub mod packs;
mod parapets;
pub mod plan;
mod posts;
pub mod quantities;
pub mod rafters;
pub mod results;
pub mod rules;
pub mod run;
pub mod schema;
mod slabs;
pub mod slopes;
mod strays;
pub mod structure;
pub mod suite;
pub mod sun;
mod terrace;
pub mod vrf;
pub mod walk;
pub mod weighed;
pub mod whole;

pub use bars::{BarsCheck, BARS};
pub use brief::{brief_issues, BriefCheck, BRIEF};
pub use cad::{
    cad_lib, mesh_findings, mesh_issue, CadRecorded, CadTool, CadView, MeshCheck, LIB_BUILT, MESH,
    MESH_REQUEST, NO_CAD_VIEW,
};
pub use check::{Beside, Check, CheckCtx, CheckReport, Scope};
pub use contact::{
    BearingCheck, FloatingCheck, OverlapCheck, RelationsCheck, BEARING, FLOATING, OVERLAP,
    RELATIONS,
};
pub use design::{DesignCheck, DESIGN, NO_DESIGN};
pub use export::{ExportCheck, EXPORT, NO_RELEASE};
pub use gates::{blocking, gate, gate_findings, Gate, Needs, GATES};
pub use input::{InputCheck, INPUT};
pub use mep::StaleMepCheck;
pub use mep::{designed, LoadsCheck, MepInputCheck, LOADS, MEP_INPUT, NO_COOLING, STALE_MEP};
pub use norms::{NormDataCheck, NORM_DATA};
pub use packs::{Packs, VendorCheck, NO_PACKS, VENDOR};
pub use plan::{plan_issues, PlanCheck, StalePlanCheck, PLAN, STALE_PLAN};
pub use rafters::{RaftersCheck, NO_RAFTERS, RAFTERS};
pub use results::{ResultsCheck, NO_RESULTS, RESULTS};
pub use rules::{Loaded, Rase, Rule, RulePack, Source};
pub use schema::{SchemaCheck, SCHEMA};
pub use structure::{
    chain, ContinuityCheck, LateralCheck, LoadPathCheck, PilesCheck, StaleLoadsCheck,
    StaleStructCheck, CONTINUITY, LATERAL, LOAD_PATH, NO_FRAME, NO_LOADS, PILES, STALE_LOADS,
    STALE_STRUCT,
};
pub use suite::{
    not_verified, rules_of, skipped_lines, verify, verify_in, verify_text, Input, Score, Skipped,
    Suite, SuiteRun, VerifyReport, BLOCKED_BY_SCHEMA,
};
pub use vrf::{VrfCheck, VRF};
pub use weighed::{WeightsCheck, WEIGHTS};
