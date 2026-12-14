// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one place that decides whether a project holds: every change, every analysis and
//! every release goes through the same checks and gets the same list of findings.
//!
//! [`Check`] reads the model and the rules and answers with a [`CheckReport`]; the
//! [`Suite`] runs the checks in order with `schema` as the gate and folds them into the
//! answer of `verify.all` ([`VerifyReport`]); [`gates`] says which findings keep an
//! operation from starting; [`RulePack`] holds the thresholds of norms as data, each with
//! its source.

pub mod check;
pub mod export;
pub mod gates;
pub mod rules;
pub mod schema;
pub mod suite;

pub use check::{Check, CheckCtx, CheckReport, Scope};
pub use export::{ExportCheck, EXPORT, NO_RELEASE};
pub use gates::{blocking, gate, gate_findings, Gate, Needs, GATES};
pub use rules::{Loaded, Rase, Rule, RulePack, Source};
pub use schema::{SchemaCheck, SCHEMA};
pub use suite::{
    not_verified, rules_of, verify, verify_in, verify_text, Input, Score, Skipped, Suite, SuiteRun,
    VerifyReport, BLOCKED_BY_SCHEMA,
};
