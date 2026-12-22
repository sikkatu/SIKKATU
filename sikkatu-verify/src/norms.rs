// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `norm-data` (PR 4.1): every number of the norms the analysis of the project
//! needs is in its norm package. Without one the analysis would have to make it up, so
//! `solve.run` does not start (the gates before operations).

use std::collections::BTreeMap;

use serde_json::json;
use sikkatu_model::{Code, Issue};

use crate::check::{Check, CheckCtx, CheckReport, Scope};

/// The id of the check.
pub const NORM_DATA: &str = "norm-data";

pub struct NormDataCheck;

impl Check for NormDataCheck {
    fn id(&self) -> &'static str {
        NORM_DATA
    }

    fn scope(&self) -> Scope {
        Scope::Struct
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::NormDataMissing]
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let missing = match ctx.norms {
            Some(n) => n.missing(ctx.model),
            None => vec![sikkatu_norms::Missing {
                id: String::new(),
                what: ctx.model.meta.norm_package.clone(),
            }],
        };
        let issues = missing
            .into_iter()
            .map(|m| {
                let detail = match m.id.as_str() {
                    "" => m.what.clone(),
                    id => format!("{} ({id})", m.what),
                };
                let ids = Some(m.id).filter(|id| !id.is_empty());
                Issue::new(
                    Code::NormDataMissing,
                    ids.into_iter().collect(),
                    &[("detail", detail)],
                )
                .with_data("missing", json!([m.what]))
            })
            .collect();
        CheckReport {
            check: NORM_DATA,
            scope: Scope::Struct,
            model_hash: ctx.model.model_hash().ok(),
            issues,
            stats: BTreeMap::new(),
        }
    }
}
