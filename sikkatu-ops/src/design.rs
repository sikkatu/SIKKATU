// SPDX-License-Identifier: AGPL-3.0-or-later
//! `design.run` (PR 5.2): the bars of the columns, the beams, the slabs, the stairs and the pile
//! caps for the forces of the analysis (`sikkatu-design`). The model stays as it is; the bars go
//! into `runs/design-<hash>/`: how many and how thick (`design.json`,
//! [`sikkatu_model::design`]), and each of them as it is cut, bent and laid (`rebar.json`,
//! [`sikkatu_model::rebar`], PR 5.3).
//!
//! The answer names the run, the steel, the few numbers to say first (`summary`: how much steel
//! and how many hours of work, how many kinds of columns, the part used the most, the mistake
//! on the site that leaves the least; `rebar`: how many bars of how many positions, what to buy
//! and how much of it is left over) and what the checks `design` and `bars` say of them: they
//! reckon the same parts anew, another way.
//!
//! The bars are those the shops of the country have; the files `inputs/local/<country>-rebar.json`
//! and `-materials.json` of the project go before them, and `-piles.json` says what piles the
//! house stands on. A house that has not been analysed as it stands, or whose analysis finds an
//! error, has no forces to choose for.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_design::{reinforce, rules_hash, Refused};
use sikkatu_model::design::{Design, DESIGN, DESIGN_PREFIX};
use sikkatu_model::lang::list_sep;
use sikkatu_model::rebar::{Rebar, REBAR};
use sikkatu_model::results::{scheme_hash, Forces, FORCES};
use sikkatu_model::{
    sha256_hex, split_id, to_canonical, Code, Issue, Project, Severity, Sha256Hex,
};
use sikkatu_norms::country::Country;
use sikkatu_struct::place_of;
use sikkatu_verify::{verify_in, Beside, Scope};

use crate::call::{CallCode, CallError};
use crate::inputs::{get_blob, put_blob};
use crate::journal::Effect;
use crate::ops::{op_failed, rules_error};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::runs::{analysis_of, internal, runs_in_order, write_run, Analysed, RUNS};
use crate::structure::{is_local, local_files};

const OP: &str = "design.run";
/// The local files the bars are chosen by.
const LOCAL: [&str; 3] = ["materials", "rebar", "piles"];

/// `design.run {local?}`.
#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DesignRunArgs {
    /// The files of the project with local bars and materials, kept as blobs before the line
    /// is journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<BTreeMap<String, Sha256Hex>>,
}

impl Args for DesignRunArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let names = self.local.iter().flatten().map(|(n, _)| n);
        if names.into_iter().any(|n| !is_local(n, &LOCAL)) {
            return Err(ArgsError::new("/local", "arg-invalid"));
        }
        Ok(())
    }
}

fn prepare(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: DesignRunArgs = typed(args)?;
    if a.local.is_none() {
        let mut blobs = BTreeMap::new();
        for (name, bytes) in local_files(root, &LOCAL) {
            blobs.insert(name, put_blob(root, &bytes)?);
        }
        a.local = Some(blobs).filter(|b| !b.is_empty());
    }
    serde_json::to_value(a).map_err(internal)
}

/// The country of the project with what its local files say of materials and bars; an error
/// names the files that do not read.
fn shops(model: &Project, files: &BTreeMap<String, Vec<u8>>) -> Result<Option<Country>, String> {
    let place = place_of(model);
    let text = |what: &str| -> Option<String> {
        let name = format!("{}-{what}", place.code.as_ref()?);
        let bytes = files.get(&name)?;
        Some(String::from_utf8_lossy(bytes).to_string())
    };
    let named = |what: &str, e: String| {
        let code = place.code.clone().unwrap_or_default();
        format!("inputs/local/{code}-{what}.json: {e}")
    };
    let (materials, bars, piles) = (text("materials"), text("rebar"), text("piles"));
    if !place.known && materials.is_none() && bars.is_none() && piles.is_none() {
        return Ok(None);
    }
    let mut c = place
        .country
        .with_local(materials.as_deref(), None)
        .map_err(|e| named("materials", e))?;
    if piles.is_some() {
        c = c
            .with_local(None, piles.as_deref())
            .map_err(|e| named("piles", e))?;
    }
    if let Some(bars) = bars {
        c = c.with_bars(&bars).map_err(|e| named("rebar", e))?;
    }
    Ok(Some(c))
}

/// The hash of the numbers bars would be chosen by now. None where they do not read: the design
/// is then judged as it is.
pub fn rules_now(model: &Project, root: &Path) -> Option<Sha256Hex> {
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str())?;
    let files = local_files(root, &LOCAL).into_iter().collect();
    rules_hash(model, norms, shops(model, &files).ok()?.as_ref())
}

/// A design in `runs/`.
pub struct Designed {
    pub run: String,
    /// Whether it was made for the frame and the loads as they stand, by the numbers of now.
    pub fresh: bool,
    pub design: Design,
    pub rules: Option<Sha256Hex>,
}

fn read_design(root: &Path, run: &str, model: &Project) -> Option<Designed> {
    let text = fs::read_to_string(root.join(RUNS).join(run).join(DESIGN)).ok()?;
    let design: Design = serde_json::from_str(&text).ok()?;
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str())?;
    let now = scheme_hash(model, norms.hash()).ok()?;
    let rules = rules_now(model, root);
    Some(Designed {
        run: run.to_string(),
        fresh: now == design.scheme_hash && rules.as_ref().is_none_or(|r| r == &design.rules_hash),
        design,
        rules,
    })
}

/// The design the project has: the newest one made for the house as it stands, else the newest
/// of all.
pub fn design_of(root: &Path, model: &Project) -> Option<Designed> {
    let mut newest = None;
    for run in runs_in_order(root).ok()?.iter().rev() {
        if !run.starts_with(DESIGN_PREFIX) {
            continue;
        }
        let Some(d) = read_design(root, run, model) else {
            continue;
        };
        if d.fresh {
            return Some(d);
        }
        newest.get_or_insert(d);
    }
    newest
}

/// Every bar of the design of a run; none of one that was made before there were such files.
pub fn rebar_of(root: &Path, run: &str) -> Option<Rebar> {
    let text = fs::read_to_string(root.join(RUNS).join(run).join(REBAR)).ok()?;
    serde_json::from_str(&text).ok()
}

/// The design of a run by its name.
pub(crate) fn design_in(root: &Path, run: &str, model: &Project) -> Option<Designed> {
    run.starts_with(DESIGN_PREFIX)
        .then(|| read_design(root, run, model))
        .flatten()
}

/// The forces of the analysis a design was made for, when its file is as it was written.
pub fn forces_of(root: &Path, a: &Analysed) -> Option<Forces> {
    let text = fs::read_to_string(root.join(RUNS).join(&a.run).join(FORCES)).ok()?;
    let whole = sha256_hex(text.as_bytes()) == a.results.forces_sha256;
    whole.then(|| serde_json::from_str(&text).ok()).flatten()
}

/// What the checks `design` and `bars` say of the bars.
fn findings(
    model: &Project,
    (design, rebar): (&Design, &Rebar),
    forces: &Forces,
) -> Result<Vec<Issue>, CallError> {
    let beside = Beside {
        design: Some(design),
        rebar: Some(rebar),
        forces: Some(forces),
        ..Beside::default()
    };
    let report =
        verify_in(model, Some(Scope::Design), beside).map_err(|e| rules_error(OP, model, e))?;
    Ok(report.issues)
}

/// The analysis the bars are chosen for with its forces: of the house as it stands, and
/// without an error.
fn analysed(model: &Project, ctx: &OpCtx) -> Result<(Analysed, Forces), CallError> {
    let none = || op_failed(OP, "design-no-analysis", &[]);
    let a = analysis_of(ctx.root, model).ok_or_else(none)?;
    let found = crate::solve::findings(model, &a.results, a.second.as_ref())?;
    let stops = |i: &Issue| i.severity == Severity::Error || i.code == Code::StaleResults;
    let stops: Vec<Issue> = found.into_iter().filter(stops).collect();
    if !stops.is_empty() {
        let op = [("op", OP.to_string())];
        let e = CallError::with_reason(CallCode::ChecksBlocked, "checks-gate", &op);
        return Err(e.issues(stops));
    }
    let forces = forces_of(ctx.root, &a).ok_or_else(none)?;
    Ok((a, forces))
}

fn refused(e: Refused) -> CallError {
    match e {
        Refused::NoFrame => op_failed(OP, "loads-no-frame", &[]),
        Refused::Stale => op_failed(OP, "design-no-analysis", &[]),
        Refused::NoSteel => op_failed(OP, "design-no-steel", &[]),
        Refused::NoConcrete(id) => {
            let detail = [("detail", id.clone())];
            let issue = Issue::new(Code::NormDataMissing, vec![id.clone()], &detail);
            op_failed(OP, "solve-no-concrete", &[("id", id)]).issues(vec![issue])
        }
        Refused::TooWeak(mut ids) => {
            // Columns first, each kind by its numbers.
            ids.sort_by_key(|id| {
                let (kind, n) = split_id(id).unwrap_or_default();
                (kind != "col", kind.to_string(), n)
            });
            let at = ids.join(list_sep());
            op_failed(OP, "design-too-weak", &[("ids", at)]).data("ids", json!(ids))
        }
    }
}

/// `design.run`.
fn design_run(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: DesignRunArgs = typed(args)?;
    let package = model.meta.norm_package.as_str();
    let norms = sikkatu_norms::package(package).ok_or_else(|| {
        let package = [("package", package.to_string())];
        op_failed(OP, "norm-package-unknown", &package)
    })?;
    let (analysis, forces) = analysed(model, ctx)?;
    let files: BTreeMap<String, Vec<u8>> = match &a.local {
        Some(names) => names
            .iter()
            .map(|(n, sha)| Ok((n.clone(), get_blob(OP, ctx.root, sha)?)))
            .collect::<Result<_, CallError>>()?,
        None if ctx.dry_run => local_files(ctx.root, &LOCAL).into_iter().collect(),
        None => BTreeMap::new(),
    };
    let country = shops(model, &files).map_err(|e| {
        let file = e.split(": ").next().unwrap_or_default().to_string();
        op_failed(OP, "struct-local-file", &[("file", file)]).data("detail", json!(e))
    })?;
    let scheme = &analysis.results.scheme_hash;
    let design = reinforce(
        model,
        &forces,
        &analysis.run,
        scheme,
        norms,
        country.as_ref(),
    );
    let (design, rebar) = design.map_err(refused)?;
    let text = to_canonical(&design).map_err(internal)?;
    let bars = to_canonical(&rebar).map_err(internal)?;
    let run = format!(
        "{DESIGN_PREFIX}{}",
        &sha256_hex(text.as_bytes()).as_str()[..12]
    );
    if ctx.touches_files() {
        let files = [(DESIGN, text.as_bytes()), (REBAR, bars.as_bytes())];
        write_run(ctx, &run, &files)?;
    }
    let mut said = serde_json::to_value(&rebar.summary).map_err(internal)?;
    said["file"] = json!(format!("{RUNS}/{run}/{REBAR}"));
    Ok(json!({
        "run": run,
        "file": format!("{RUNS}/{run}/{DESIGN}"),
        "analysis": analysis.run,
        "steel": design.steel,
        "summary": design.summary,
        "rebar": said,
        "issues": findings(model, (&design, &rebar), &forces)?,
    }))
}

/// The operation that chooses the bars.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 5,
        kind: Kind::Write(design_run),
        args: parse_args::<DesignRunArgs>,
        schema: schema_of::<DesignRunArgs>,
        prepare: Some(prepare),
    }]
}
