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
//! A pitched roof pushes the beams it stands on aside, and the wind lifts it (PR 5.4). What the
//! newest `roof.run` found of that is taken while it is of the roof as it stands, goes through
//! the frame beside the forces of the analysis (`sikkatu_solve::brought`) and stays with the bars
//! (`brought.json`). Without it the answer says so (`note`).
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
use sikkatu_design::{reinforce, rules_hash, Asks, Over, Refused};
use sikkatu_model::brought::{Brought, BROUGHT};
use sikkatu_model::design::{Design, DESIGN, DESIGN_PREFIX};
use sikkatu_model::lang::list_sep;
use sikkatu_model::rafters::RoofFrame;
use sikkatu_model::rebar::{Rebar, REBAR};
use sikkatu_model::results::{scheme_hash, Forces, FORCES};
use sikkatu_model::{
    content_hash, sha256_hex, split_id, to_canonical, Code, FixedSize, Issue, Project, RoofKind,
    Severity, Sha256Hex,
};
use sikkatu_norms::country::Country;
use sikkatu_norms::NormPackage;
use sikkatu_struct::{place_of, Size};
use sikkatu_verify::{verify_in, Beside, Scope};

use crate::call::{reason_text, CallCode, CallError};
use crate::journal::Effect;
use crate::ops::{op_failed, rules_error};
use crate::rafters::roof_of;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::runs::{analysis_of, internal, runs_in_order, write_run, Analysed, RUNS};
use crate::sizes::size_text;
use crate::structure::{is_local, keep_local, local_bytes, local_files};

const OP: &str = "design.run";
/// The local files the bars are chosen by.
pub(crate) const LOCAL: [&str; 3] = ["materials", "rebar", "piles"];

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
        a.local = keep_local(root, &LOCAL)?;
    }
    serde_json::to_value(a).map_err(internal)
}

/// The country of the project with what its local files say of materials and bars; an error
/// names the files that do not read.
pub(crate) fn shops(
    model: &Project,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<Option<Country>, String> {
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
    /// Whether it was made for the frame, the loads and the roof as they stand, by the numbers of
    /// now.
    pub fresh: bool,
    pub design: Design,
    pub rules: Option<Sha256Hex>,
    /// The hash of the frame of the roof as it stands, where that has been worked out.
    pub roof: Option<Sha256Hex>,
}

fn read_design(root: &Path, run: &str, model: &Project) -> Option<Designed> {
    let text = fs::read_to_string(root.join(RUNS).join(run).join(DESIGN)).ok()?;
    let design: Design = serde_json::from_str(&text).ok()?;
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str())?;
    let now = scheme_hash(model, norms.hash()).ok()?;
    let rules = rules_now(model, root);
    let roof = crate::rafters::as_it_stands(root, model);
    let roof = roof.and_then(|f| content_hash(&f).ok());
    Some(Designed {
        run: run.to_string(),
        fresh: now == design.scheme_hash
            && rules.as_ref().is_none_or(|r| r == &design.rules_hash)
            && design.roof.as_ref().map(|r| &r.frame) == roof.as_ref(),
        design,
        rules,
        roof,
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

/// What the roof does to the frame the bars of a design are in, when its file is as it was
/// written.
pub fn brought_of(root: &Path, run: &str, design: &Design) -> Option<Brought> {
    let own = design.roof.as_ref()?;
    let text = fs::read_to_string(root.join(RUNS).join(run).join(BROUGHT)).ok()?;
    let found: Brought = serde_json::from_str(&text).ok()?;
    (content_hash(&found).ok()? == own.brought).then_some(found)
}

/// What the frame of a roof does to the frame of its house, for a call of `op`.
pub(crate) fn brought_by(
    op: &str,
    model: &Project,
    norms: &dyn NormPackage,
    roof: Option<&RoofFrame>,
    forces: &Forces,
) -> Result<Option<Brought>, CallError> {
    let of = |f| sikkatu_solve::brought(model, norms, f, forces);
    let found = roof.map(of).transpose();
    Ok(found.map_err(|e| crate::solve::refused(op, e))?.flatten())
}

/// A roof and what it does, for the bars of the house under it.
pub(crate) fn over<'a>(
    frame: Option<&'a RoofFrame>,
    brought: Option<&'a Brought>,
) -> Option<Over<'a>> {
    let both = frame.zip(brought);
    both.map(|(frame, brought)| Over { frame, brought })
}

/// Which run has the roof the bars of `answer` are for; where there is none and the rafters push at
/// the beams they stand on, nobody knows by how much, and the answer says so.
pub(crate) fn under_roof(answer: &mut Value, model: &Project, run: Option<&str>) {
    let mut roofs = model.arch.roofs.iter();
    match run {
        Some(run) => answer["roof"] = json!(run),
        None if roofs.any(|r| r.kind != RoofKind::Flat) => {
            answer["note"] = json!(reason_text("design-no-roof"));
        }
        None => {}
    }
}

/// The forces bars are chosen for: those of the analysis, and what the roof does.
pub(crate) type Acting<'a> = (&'a Forces, Option<&'a Brought>);

/// What the checks `design` and `bars` say of the bars.
pub(crate) fn findings(
    op: &str,
    model: &Project,
    (design, rebar): (&Design, &Rebar),
    (forces, brought): Acting,
    roof: Option<&RoofFrame>,
) -> Result<Vec<Issue>, CallError> {
    let beside = Beside {
        design: Some(design),
        rebar: Some(rebar),
        forces: Some(forces),
        brought,
        rafters: roof,
        ..Beside::default()
    };
    let report =
        verify_in(model, Some(Scope::Design), beside).map_err(|e| rules_error(op, model, e))?;
    Ok(report.issues)
}

/// The analysis the bars are chosen for with its forces: of the house as it stands, and
/// without an error.
fn analysed(model: &Project, ctx: &OpCtx) -> Result<(Analysed, Forces), CallError> {
    let none = || op_failed(OP, "design-no-analysis", &[]);
    let a = analysis_of(ctx.root, model).ok_or_else(none)?;
    let (modal, second) = (a.modal.as_ref(), a.second.as_ref());
    let found = crate::solve::findings(OP, model, &a.results, modal, second)?;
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

/// Why there are no bars, as the answer of the operation `op`.
pub(crate) fn refused(op: &str, model: &Project, e: Refused) -> CallError {
    match e {
        Refused::NoFrame => op_failed(op, "loads-no-frame", &[]),
        Refused::Stale => op_failed(op, "design-no-analysis", &[]),
        Refused::NoSteel => op_failed(op, "design-no-steel", &[]),
        Refused::NoConcrete(id) => {
            let detail = [("detail", id.clone())];
            let issue = Issue::new(Code::NormDataMissing, vec![id.clone()], &detail);
            op_failed(op, "solve-no-concrete", &[("id", id)]).issues(vec![issue])
        }
        Refused::TooWeak(mut ids) => {
            // Columns first, each kind by its numbers.
            ids.sort_by_key(|id| {
                let (kind, n) = split_id(id).unwrap_or_default();
                (kind != "col", kind.to_string(), n)
            });
            let mut vars = vec![("ids", ids.join(list_sep()))];
            let set = &model.design_settings;
            let named = |s: &FixedSize| {
                let size = size_text(Size::of(s)?);
                Some(format!("{} {size}", s.of))
            };
            let mut said: Vec<String> = set.sizes.iter().filter_map(named).collect();
            said.extend(set.concrete.iter().map(|c| c.grade.clone()));
            if said.is_empty() {
                return op_failed(op, "design-too-weak", &vars).data("ids", json!(ids));
            }
            // It may be one of those, and need not be the part that is named.
            vars.push(("list", said.join(list_sep())));
            op_failed(op, "design-too-weak-fixed", &vars)
                .data("ids", json!(ids))
                .data("fixed", crate::sizes::fixed_list(model))
        }
    }
}

/// The country of the project for a call of `op`, with what its local files say of materials,
/// bars and piles.
pub(crate) fn shops_here(
    op: &str,
    model: &Project,
    ctx: &OpCtx,
    named: Option<&BTreeMap<String, Sha256Hex>>,
) -> Result<Option<Country>, CallError> {
    let files = local_bytes(op, ctx, named, &LOCAL)?;
    shops(model, &files).map_err(|e| {
        let file = e.split(": ").next().unwrap_or_default().to_string();
        op_failed(op, "struct-local-file", &[("file", file)]).data("detail", json!(e))
    })
}

/// Writes a design into its run with the files `more`: the name of the run, and what an answer
/// says of it.
pub(crate) fn written(
    ctx: &OpCtx,
    (design, rebar): (&Design, &Rebar),
    brought: Option<&Brought>,
    more: &[(&str, &[u8])],
) -> Result<(String, Value), CallError> {
    let text = to_canonical(design).map_err(internal)?;
    let bars = to_canonical(rebar).map_err(internal)?;
    let roof = brought.map(to_canonical).transpose().map_err(internal)?;
    let run = format!(
        "{DESIGN_PREFIX}{}",
        &sha256_hex(text.as_bytes()).as_str()[..12]
    );
    if ctx.touches_files() {
        let mut files = vec![(DESIGN, text.as_bytes()), (REBAR, bars.as_bytes())];
        files.extend(roof.as_ref().map(|t| (BROUGHT, t.as_bytes())));
        files.extend(more);
        write_run(ctx, &run, &files)?;
    }
    let mut said = serde_json::to_value(&rebar.summary).map_err(internal)?;
    said["file"] = json!(format!("{RUNS}/{run}/{REBAR}"));
    let answer = json!({
        "run": run,
        "file": format!("{RUNS}/{run}/{DESIGN}"),
        "analysis": design.analysis,
        "steel": design.steel,
        "summary": design.summary,
        "rebar": said,
    });
    Ok((run, answer))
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
    let country = shops_here(OP, model, ctx, a.local.as_ref())?;
    let roof = roof_of(ctx.root, model).filter(|f| f.fresh);
    let frame = roof.as_ref().map(|f| &f.frame);
    let brought = brought_by(OP, model, norms, frame, &forces)?;
    let asks = Asks {
        forces: &forces,
        analysis: &analysis.run,
        scheme_hash: &analysis.results.scheme_hash,
        roof: over(frame, brought.as_ref()),
    };
    let design = reinforce(model, asks, norms, country.as_ref());
    let bars = design.map_err(|e| refused(OP, model, e))?;
    let bars = (&bars.0, &bars.1);
    let (_, mut answer) = written(ctx, bars, brought.as_ref(), &[])?;
    under_roof(&mut answer, model, roof.as_ref().map(|f| f.run.as_str()));
    let acting = (&forces, brought.as_ref());
    answer["issues"] = json!(findings(OP, model, bars, acting, frame)?);
    Ok(answer)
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
