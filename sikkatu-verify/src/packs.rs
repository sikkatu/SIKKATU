// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `vendor` (scope `mep`, PR 8.3): the makers' data the building services are designed
//! by. A pack the house refers to is there, is what a person has confirmed, says one thing where
//! its documents say it, and has what a system cannot be designed without.
//!
//! A house whose services nobody has designed yet is not asked about them with the rest: a pack
//! that waits for a person keeps no drawing of its frame back. Asked for the scope `mep`, and
//! before a system is designed, it is.
//!
//! This crate reads no documents and no packs: who has the files of the project says what is wrong
//! with them ([`Packs`]).

use std::collections::BTreeMap;

use serde_json::Value;
use sikkatu_model::{Code, Issue, Project};

use crate::check::{Check, CheckCtx, CheckReport, Scope};

/// The id of the check of the makers' data.
pub const VENDOR: &str = "vendor";
/// Why it is skipped where nobody gives the files of the project.
pub const NO_PACKS: &str = "no-packs";

/// The packs of a project, read when they are asked for.
pub trait Packs {
    /// What is wrong with those the model refers to, in the codes of [`VendorCheck`].
    fn issues(&self, model: &Project) -> Vec<Issue>;

    /// A pack the model refers to, as its file has it; none that is not there, or not the one a
    /// person has confirmed.
    fn json(&self, model: &Project, name: &str) -> Option<Value>;
}

/// Whether the makers' data are confirmed, whole and of one mind.
pub struct VendorCheck;

impl Check for VendorCheck {
    fn id(&self) -> &'static str {
        VENDOR
    }

    fn scope(&self) -> Scope {
        Scope::Mep
    }

    fn codes(&self) -> Vec<Code> {
        vec![
            Code::VendorUnconfirmed,
            Code::VendorIncomplete,
            Code::VendorConflict,
        ]
    }

    fn concerns(&self, model: &Project) -> bool {
        self.asked(model) && model.mep.derived_from.is_some()
    }

    fn asked(&self, model: &Project) -> bool {
        !model.mep.inputs.packs.is_empty()
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        ctx.packs.is_none().then_some(NO_PACKS)
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let issues = ctx.packs.map(|p| p.issues(ctx.model));
        CheckReport {
            check: VENDOR,
            scope: Scope::Mep,
            model_hash: ctx.model.model_hash().ok(),
            issues: issues.unwrap_or_default(),
            stats: BTreeMap::new(),
        }
    }
}
