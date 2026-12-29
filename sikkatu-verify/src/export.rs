// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `export`: the release in `out/` reads back as it was written. `model.ifc`
//! is read with `openbim-ifc`, and its products per class and the hash of their
//! `GlobalId`s are held against `counts.ifc` of `manifest.json`, which `export.all`
//! wrote from the model (and which `export.all` itself held against the model before it
//! published the release). Anything else is `ifc-roundtrip-mismatch`. The schedules have to sum
//! up to the `quantities` of the manifest, and those to the house ([`crate::quantities`],
//! PR 5.5) and to what the parts and the bars of `model.ifc` say they are made of (PR 5.6), else it
//! is `quantity-mismatch`. The drawings have to be those that were counted there, and one has to be
//! able to build by them ([`crate::drawings`], PR 6.4), else it is `dxf-roundtrip-mismatch` or
//! `sheet-incomplete`.
//!
//! Without a release (no `out/manifest.json`, or a manifest with none of these) the check does not
//! run: `checks_skipped` says `no-release`. The release of an older model is checked all the same:
//! the files are held against what was written, not against the model of today (`out.list` says
//! whether the release is fresh).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_ifc::{mismatch_issue, read_back, Census, Measured};
use sikkatu_model::{Code, Issue};

use crate::check::{Check, CheckCtx, CheckReport, Scope};
use crate::drawings::{self, lists_drawings};
use crate::quantities::{differences, in_model, mismatch};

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
        vec![
            Code::IfcRoundtripMismatch,
            Code::QuantityMismatch,
            Code::DxfRoundtripMismatch,
            Code::SheetIncomplete,
        ]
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
        let holds = |m: &Value| lists_ifc(m) || !m["quantities"].is_null() || lists_drawings(m);
        manifest(ctx)
            .is_some_and(|m| !holds(&m))
            .then_some(NO_RELEASE)
    }

    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        let mut issues = Vec::new();
        let mut stats = BTreeMap::new();
        let dir = ctx.release.expect("skip() leaves no release out");
        let manifest = manifest(ctx);
        let drawn = match manifest.as_ref().is_none_or(lists_ifc) {
            true => building(dir, manifest.as_ref(), &mut issues, &mut stats),
            false => None,
        };
        if let Some(m) = &manifest {
            let now = ctx
                .model
                .model_hash()
                .is_ok_and(|h| m["model_hash"] == h.as_str());
            let mut diff = differences(dir, m, now.then_some((ctx.model, None)));
            diff.extend(drawn.map(|d| in_model(m, &d)).unwrap_or_default());
            if !diff.is_empty() {
                issues.push(mismatch(&diff));
            }
            let diff = drawings::differences(dir, m);
            if !diff.is_empty() {
                issues.push(drawings::mismatch(&diff));
            }
            issues.extend(drawings::incomplete(dir, m, now.then_some(ctx.model)));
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

/// The model of the building against what the manifest counts; what it says it is made of.
fn building(
    dir: &Path,
    manifest: Option<&Value>,
    issues: &mut Vec<Issue>,
    stats: &mut BTreeMap<String, f64>,
) -> Option<Measured> {
    let counts = manifest.and_then(|m| Census::counts_of(&m["counts"]["ifc"]));
    match (counts, fs::read(dir.join(MODEL_IFC))) {
        (None, _) => issues.push(
            mismatch_issue(&["manifest.json counts.ifc".to_string()])
                .with_data("reason", json!("manifest")),
        ),
        (Some(_), Err(_)) => issues.push(
            mismatch_issue(&[format!("{MODEL_IFC} -")]).with_data("reason", json!("missing")),
        ),
        (Some((products, hash)), Ok(bytes)) => match read_back(&bytes) {
            Err(e) => issues.push(
                mismatch_issue(&[MODEL_IFC.to_string()])
                    .with_data("reason", json!("unreadable"))
                    .with_data("detail", json!(e)),
            ),
            Ok((found, made_of)) => {
                stats.insert(
                    "ifc_products".to_string(),
                    found.products.values().sum::<u64>() as f64,
                );
                let diff = Census::differences(&products, &hash, &found);
                if !diff.is_empty() {
                    issues.push(mismatch_issue(&diff).with_data("reason", json!("counts")));
                }
                return Some(made_of);
            }
        },
    }
    None
}
