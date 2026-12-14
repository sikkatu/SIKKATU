// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `export`: the release in `out/` reads back as it was written. `model.ifc`
//! is read with `openbim-ifc`, and its products per class and the hash of their
//! `GlobalId`s are held against `counts.ifc` of `manifest.json`, which `export.all`
//! wrote from the model (and which `export.all` itself held against the model before it
//! published the release). Anything else is `ifc-roundtrip-mismatch`.
//!
//! Without a release (no `out/manifest.json`, or a manifest without `model.ifc`) the
//! check does not run: `checks_skipped` says `no-release`. The release of an older model
//! is checked all the same: the file is held against what was written, not against the
//! model of today (`out.list` says whether the release is fresh).

use std::collections::BTreeMap;
use std::fs;

use serde_json::{json, Value};
use sikkatu_ifc::{mismatch_issue, read_census, Census};
use sikkatu_model::Code;

use crate::check::{Check, CheckCtx, CheckReport, Scope};

pub const EXPORT: &str = "export";
/// Why `export` did not run: there is no release with an IFC file.
pub const NO_RELEASE: &str = "no-release";
/// The IFC file of a release.
pub const MODEL_IFC: &str = "model.ifc";

pub struct ExportCheck;

/// `manifest.json` of the release, if it parses.
fn manifest(ctx: &CheckCtx) -> Option<Value> {
    let dir = ctx.release?;
    let text = fs::read_to_string(dir.join("manifest.json")).ok()?;
    serde_json::from_str(&text).ok()
}

fn lists_ifc(m: &Value) -> bool {
    m["files"]
        .as_array()
        .is_some_and(|f| f.iter().any(|x| x["path"] == MODEL_IFC))
}

impl Check for ExportCheck {
    fn id(&self) -> &'static str {
        EXPORT
    }

    fn scope(&self) -> Scope {
        Scope::Export
    }

    fn codes(&self) -> Vec<Code> {
        vec![Code::IfcRoundtripMismatch]
    }

    fn skip(&self, ctx: &CheckCtx) -> Option<&'static str> {
        let has_manifest = ctx
            .release
            .is_some_and(|d| d.join("manifest.json").exists());
        if !has_manifest {
            return Some(NO_RELEASE);
        }
        // A manifest that does not parse is a release that does not read back: `run`
        // says so.
        match manifest(ctx) {
            Some(m) if !lists_ifc(&m) => Some(NO_RELEASE),
            _ => None,
        }
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let mut issues = Vec::new();
        let mut stats = BTreeMap::new();
        let dir = ctx.release.expect("skip() leaves no release out");
        let counts = manifest(ctx).and_then(|m| Census::counts_of(&m["counts"]["ifc"]));
        match (counts, fs::read(dir.join(MODEL_IFC))) {
            (None, _) => issues.push(
                mismatch_issue(&["manifest.json counts.ifc".to_string()])
                    .with_data("reason", json!("manifest")),
            ),
            (Some(_), Err(_)) => issues.push(
                mismatch_issue(&[format!("{MODEL_IFC} -")]).with_data("reason", json!("missing")),
            ),
            (Some((products, hash)), Ok(bytes)) => match read_census(&bytes) {
                Err(e) => issues.push(
                    mismatch_issue(&[MODEL_IFC.to_string()])
                        .with_data("reason", json!("unreadable"))
                        .with_data("detail", json!(e)),
                ),
                Ok(found) => {
                    stats.insert(
                        "ifc_products".to_string(),
                        found.products.values().sum::<u64>() as f64,
                    );
                    let diff = Census::differences(&products, &hash, &found);
                    if !diff.is_empty() {
                        issues.push(mismatch_issue(&diff).with_data("reason", json!("counts")));
                    }
                }
            },
        }
        CheckReport {
            check: EXPORT,
            scope: Scope::Export,
            model_hash: ctx.model.model_hash().ok(),
            issues,
            stats,
        }
    }
}
