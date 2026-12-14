// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `schema`: the group "model" of the catalogue, as `sikkatu_model::validate`
//! finds it (HarnessBIM `verify/proofs.py` 28-131). An error here stops the other checks.

use std::collections::BTreeMap;

use sikkatu_model::{validate, Code, Group};

use crate::check::{Check, CheckCtx, CheckReport, Scope};

/// The id of the gate check.
pub const SCHEMA: &str = "schema";

/// Schema, references, units, contours, openings inside walls, finite coordinates,
/// positive sizes, level bands, a closed envelope.
pub struct SchemaCheck;

impl Check for SchemaCheck {
    fn id(&self) -> &'static str {
        SCHEMA
    }

    fn scope(&self) -> Scope {
        Scope::Model
    }

    fn codes(&self) -> Vec<Code> {
        Code::ALL
            .iter()
            .copied()
            .filter(|c| c.group() == Group::Model)
            .collect()
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let mut stats = BTreeMap::new();
        stats.insert("elements".to_string(), ctx.model.element_count() as f64);
        CheckReport {
            check: SCHEMA,
            scope: Scope::Model,
            model_hash: ctx.model.model_hash().ok(),
            issues: validate(ctx.model),
            stats,
        }
    }
}
