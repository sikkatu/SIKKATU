// SPDX-License-Identifier: AGPL-3.0-or-later
//! The operations of phase 2: the catalog, creating, restoring and deleting a project,
//! purging snapshots, reading the journal, reading the model and the release, the
//! checks (`verify.all`, PR 2.4) and the release of the IFC file (`export.all`, PR 2.5);
//! the list of the registry also takes in `project.list`, `project.status` and
//! `ops.replay` of PR 3.6.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use schemars::{json_schema, JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};
use sikkatu_model::loads_file::{ModelFile, MODEL_LOADS};
use sikkatu_model::results_file::MODEL_RESULTS;
use sikkatu_model::{
    from_json_str, split_id, validate, Code, Issue, LoadCase, LoadWhat, LvlId, Project, Severity,
    Title, PREFIXES,
};
use sikkatu_verify::{rules_of, Beside, Input, Scope, Suite, VerifyReport};

use crate::call::{CallCode, CallError};
use crate::journal::{Effect, Journal};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::sheets::{has_bars, has_roof};

/// What a project directory may hold (the layout of a project, plus the lock and the
/// temporary file of a durable write); `project.delete` removes a directory only when it
/// holds nothing else.
pub const PROJECT_ENTRIES: [&str; 20] = [
    ".lock",
    ".commit",
    ".commit.tmp",
    "project.json",
    "project.json.tmp",
    "project.json.broken",
    "ops.jsonl",
    "ops.jsonl.torn",
    "llm.jsonl",
    "llm.jsonl.torn",
    ".llm-ahead.jsonl",
    "snapshots",
    "sessions",
    "trace",
    "inputs",
    "runs",
    "out",
    "out.tmp",
    "out.old",
    "edited",
];

/// The arrays of the model whose items are elements (they have an id of their own), as
/// JSON pointers into `project.json`; the same list `Project::element_count` counts.
pub const ELEMENT_ARRAYS: [&str; 25] = [
    "/geology/boreholes",
    "/levels",
    "/grid",
    "/lib/materials",
    "/lib/sections",
    "/lib/wall_types",
    "/lib/opening_types",
    "/arch/spaces",
    "/arch/walls",
    "/arch/openings",
    "/arch/stairs",
    "/arch/roofs",
    "/struct/columns",
    "/struct/beams",
    "/struct/slabs",
    "/struct/footings",
    "/struct/piles",
    "/loads/cases",
    "/design_settings/things",
    "/mep/equipment",
    "/mep/nets",
    "/mep/segments",
    "/mep/fittings",
    "/mep/fixtures",
    "/mep/openings",
];

pub(crate) fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// `op-failed` of `op` with a reason of `data/messages_ru.json`.
pub fn op_failed(op: &str, reason: &str, params: &[(&str, String)]) -> CallError {
    let mut all = vec![("op", op.to_string())];
    all.extend(params.iter().cloned());
    CallError::with_reason(CallCode::OpFailed, reason, &all)
}

/// `bad-args` of `op` found while the operation runs (an id that is not in the model).
pub(crate) fn bad_arg(
    op: &str,
    path: &str,
    reason: &'static str,
    params: &[(&str, String)],
) -> CallError {
    let mut all = vec![("op", op.to_string()), ("path", path.to_string())];
    all.extend(params.iter().cloned());
    CallError::with_reason(CallCode::BadArgs, reason, &all).data("path", Value::from(path))
}

// ---------------------------------------------------------------- arguments

/// No arguments.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

impl Args for NoArgs {}

/// The norm packages Sikkatu knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub enum NormPackageId {
    #[serde(rename = "sp-ru")]
    SpRu,
}

impl NormPackageId {
    pub fn as_str(self) -> &'static str {
        match self {
            NormPackageId::SpRu => "sp-ru",
        }
    }
}

fn sp_ru() -> NormPackageId {
    NormPackageId::SpRu
}

/// `project.new {title, norm_package?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectNewArgs {
    pub title: Title,
    #[serde(default = "sp_ru")]
    pub norm_package: NormPackageId,
}

impl Args for ProjectNewArgs {}

/// `project.restore {seq}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestoreArgs {
    #[schemars(range(min = 1))]
    pub seq: u64,
}

impl Args for RestoreArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.seq == 0 {
            return Err(ArgsError::new("/seq", "arg-range"));
        }
        Ok(())
    }
}

/// `snapshots.purge {keep?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PurgeArgs {
    #[serde(default)]
    pub keep: u64,
}

impl Args for PurgeArgs {}

fn twenty() -> u64 {
    20
}

/// `ops.log {from?, limit?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpsLogArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub from: Option<u64>,
    #[serde(default = "twenty")]
    #[schemars(range(min = 1, max = 100))]
    pub limit: u64,
}

impl Args for OpsLogArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.from == Some(0) {
            return Err(ArgsError::new("/from", "arg-range"));
        }
        if !(1..=100).contains(&self.limit) {
            return Err(ArgsError::new("/limit", "arg-range"));
        }
        Ok(())
    }
}

/// `model.get {id?, pointer?}`: exactly one of the two.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelGetArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer: Option<String>,
}

impl Args for ModelGetArgs {
    fn check(&self) -> Result<(), ArgsError> {
        match (&self.id, &self.pointer) {
            (Some(_), Some(_)) | (None, None) => Err(ArgsError::new("", "id-or-pointer")),
            (None, Some(p)) if !(p.is_empty() || p.starts_with('/')) => {
                Err(ArgsError::new("/pointer", "arg-invalid"))
            }
            _ => Ok(()),
        }
    }
}

/// An element prefix of the model (`wal`, `spc`, ...).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ElementKind(String);

impl<'de> Deserialize<'de> for ElementKind {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<ElementKind, D::Error> {
        let s = String::deserialize(d)?;
        if PREFIXES.contains(&s.as_str()) {
            Ok(ElementKind(s))
        } else {
            Err(serde::de::Error::custom(format!(
                "unknown element kind `{s}`"
            )))
        }
    }
}

impl JsonSchema for ElementKind {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ElementKind".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "enum": PREFIXES})
    }
}

fn fifty() -> u64 {
    50
}

/// `model.list {kind, level?, offset?, limit?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelListArgs {
    pub kind: ElementKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<LvlId>,
    #[serde(default)]
    pub offset: u64,
    #[serde(default = "fifty")]
    #[schemars(range(min = 1, max = 200))]
    pub limit: u64,
}

impl Args for ModelListArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if !(1..=200).contains(&self.limit) {
            return Err(ArgsError::new("/limit", "arg-range"));
        }
        Ok(())
    }
}

/// The scope of `verify.all`: one area of the checks, or all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerifyScope {
    #[default]
    All,
    Model,
    Input,
    Plan,
    Struct,
    Results,
    Design,
    Mep,
    Export,
    Report,
}

impl VerifyScope {
    /// The scope of the suite; `None` for all.
    pub fn scope(self) -> Option<Scope> {
        Some(match self {
            VerifyScope::All => return None,
            VerifyScope::Model => Scope::Model,
            VerifyScope::Input => Scope::Input,
            VerifyScope::Plan => Scope::Plan,
            VerifyScope::Struct => Scope::Struct,
            VerifyScope::Results => Scope::Results,
            VerifyScope::Design => Scope::Design,
            VerifyScope::Mep => Scope::Mep,
            VerifyScope::Export => Scope::Export,
            VerifyScope::Report => Scope::Report,
        })
    }
}

/// The parts of a release `export.all {only}` names: `ifc` is the model of the building with
/// what goes beside it, `schedules` what the house is made of (PR 5.5), `dxf` the drawings and the
/// points it is set out by (PR 6.4); the others arrive with their writers (report 6, PDF 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportPart {
    Ifc,
    Schedules,
    Dxf,
    Report,
    Pdf,
}

/// How many bars the IFC file carries (bars arrive with phase 5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RebarArg {
    #[default]
    Full,
    Main,
    None,
}

impl RebarArg {
    fn ifc(self) -> sikkatu_ifc::Rebar {
        match self {
            RebarArg::Full => sikkatu_ifc::Rebar::Full,
            RebarArg::Main => sikkatu_ifc::Rebar::Main,
            RebarArg::None => sikkatu_ifc::Rebar::None,
        }
    }
}

/// `export.all {only?, rebar?}`. Until PR 7.6 `only` is one part; a part without a
/// writer in this version is `bad-args`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<ExportPart>,
    #[serde(default)]
    pub rebar: RebarArg,
}

impl Args for ExportArgs {
    fn check(&self) -> Result<(), ArgsError> {
        match self.only {
            None | Some(ExportPart::Ifc | ExportPart::Schedules | ExportPart::Dxf) => Ok(()),
            Some(_) => Err(ArgsError::new("/only", "export-no-writer")),
        }
    }
}

/// `verify.all {scope?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyArgs {
    #[serde(default)]
    pub scope: VerifyScope,
}

impl Args for VerifyArgs {}

// ---------------------------------------------------------------- the registry

macro_rules! op {
    ($name:literal, $effect:expr, $agent:literal, $kind:expr, $args:ty) => {
        OpDef {
            name: $name,
            effect: $effect,
            llm: LlmUse::None,
            agent: $agent,
            phase: 2,
            kind: $kind,
            args: parse_args::<$args>,
            schema: schema_of::<$args>,
            prepare: None,
        }
    };
}

/// The operations of Sikkatu, in the order of the catalog: those of phase 2; from PR 3.2
/// the brief and the site (`crate::brief`); from PR 3.6 where a project stands
/// (`crate::status`) and the replay of its journal (`crate::replay`).
pub fn all() -> Vec<OpDef> {
    use Effect::*;
    use EffectRule::Fixed;
    let mut all = vec![
        op!("ops.catalog", Fixed(Read), true, Kind::Catalog, NoArgs),
        op!(
            "project.new",
            Fixed(Additive),
            true,
            Kind::Create,
            ProjectNewArgs
        ),
        OpDef {
            phase: 3,
            ..op!(
                "project.list",
                Fixed(Read),
                true,
                Kind::List,
                crate::status::ListArgs
            )
        },
        OpDef {
            phase: 3,
            ..op!(
                "project.status",
                Fixed(Read),
                true,
                Kind::Read(crate::status::project_status),
                NoArgs
            )
        },
        op!(
            "project.restore",
            Fixed(Destructive),
            true,
            Kind::Write(project_restore),
            RestoreArgs
        ),
        op!(
            "project.delete",
            Fixed(Irreversible),
            false,
            Kind::Delete,
            NoArgs
        ),
        OpDef {
            phase: 3,
            ..op!(
                "runs.purge",
                Fixed(Irreversible),
                false,
                Kind::Write(runs_purge),
                PurgeArgs
            )
        },
        op!(
            "snapshots.purge",
            Fixed(Irreversible),
            false,
            Kind::Write(snapshots_purge),
            PurgeArgs
        ),
        op!(
            "ops.log",
            Fixed(Read),
            true,
            Kind::Read(ops_log),
            OpsLogArgs
        ),
        op!(
            "ops.verify",
            Fixed(Read),
            true,
            Kind::Read(ops_verify),
            NoArgs
        ),
        OpDef {
            phase: 3,
            ..op!(
                "ops.replay",
                Fixed(Read),
                false,
                Kind::Read(crate::replay::ops_replay),
                crate::replay::ReplayArgs
            )
        },
        op!(
            "model.summary",
            Fixed(Read),
            true,
            Kind::Read(model_summary),
            NoArgs
        ),
        op!(
            "model.get",
            Fixed(Read),
            true,
            Kind::Read(model_get),
            ModelGetArgs
        ),
        op!(
            "model.list",
            Fixed(Read),
            true,
            Kind::Read(model_list),
            ModelListArgs
        ),
    ];
    // In the order of the catalog (`tests/ops_catalog.tsv`).
    all.extend(crate::runs::ops());
    all.push(op!(
        "out.list",
        Fixed(Read),
        true,
        Kind::Read(out_list),
        NoArgs
    ));
    all.extend(crate::brief::ops());
    all.extend(crate::plan::ops());
    all.extend(crate::answer::ops());
    all.extend(crate::walls::ops());
    all.extend(crate::structure::ops());
    all.extend(crate::things::ops());
    all.extend(crate::loads::ops());
    all.extend(crate::solve::ops());
    all.extend(crate::design::ops());
    all.extend(crate::iterate::ops());
    all.extend(crate::sizes::ops());
    all.extend(crate::rafters::ops());
    all.push(op!(
        "verify.all",
        Fixed(Read),
        true,
        Kind::Check(verify_all),
        VerifyArgs
    ));
    all.extend(crate::vendor::ops());
    all.extend(crate::mep::ops());
    all.extend(crate::cooling::ops());
    all.extend(crate::vrf::ops());
    all.extend(crate::quantities::ops());
    all.push(op!(
        "export.all",
        Fixed(Additive),
        true,
        Kind::Write(export_all),
        ExportArgs
    ));
    all.extend(crate::exchange::ops());
    all.extend(crate::edits::ops());
    all
}

// ---------------------------------------------------------------- project

/// The project `project.new` writes: empty blocks, the current schema, the norm package
/// of the arguments.
pub fn new_project(
    args: &Value,
    uuid: sikkatu_model::Uuid,
    now: sikkatu_model::Timestamp,
) -> Result<(Project, Value), CallError> {
    let a: ProjectNewArgs = typed(args)?;
    let mut p = Project::new(uuid, a.title, now);
    p.meta.norm_package = a.norm_package.as_str().to_string();
    let result = json!({
        "schema_version": p.meta.schema_version.to_string(),
        "norm_package": p.meta.norm_package,
    });
    Ok((p, result))
}

fn snapshot_path(root: &Path, seq: u64) -> std::path::PathBuf {
    root.join("snapshots").join(format!("{seq}.json"))
}

/// `project.restore {seq}`: `snapshots/<seq>.json` becomes the model ([`restore_into`]).
/// The store copies the current model into the snapshot of this call when it commits
/// (after the snapshot asked for is read, so the oldest one can be restored too).
fn project_restore(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: RestoreArgs = typed(args)?;
    let snap = read_snapshot(ctx.root, a.seq)?;
    restore_into(model, snap);
    let snapshot = if ctx.dry_run {
        Value::Null
    } else {
        Value::from(ctx.seq)
    };
    Ok(json!({"restored": a.seq, "snapshot": snapshot}))
}

/// The model of `snapshots/<seq>.json`: `snapshot-missing` when there is none,
/// `snapshot-invalid` when it does not read as a model.
pub(crate) fn read_snapshot(root: &Path, seq: u64) -> Result<Project, CallError> {
    let path = snapshot_path(root, seq);
    let n = ("seq", seq.to_string());
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(op_failed("project.restore", "snapshot-missing", &[n])
                .data("seq", Value::from(seq)))
        }
        Err(e) => return Err(internal(e)),
    };
    from_json_str(&text).map_err(|issue| {
        op_failed(
            "project.restore",
            "snapshot-invalid",
            std::slice::from_ref(&n),
        )
        .data("seq", Value::from(seq))
        .issues(vec![issue])
    })
}

/// `snap` becomes the model: the project keeps its identity (id, title, time of
/// creation), and the id counters keep the larger value of the two (a number given out
/// once is not given out again). The same for a restore and for its replay
/// (`ops.replay`, which starts from the model `project.new` made with that identity).
pub fn restore_into(model: &mut Project, mut snap: Project) {
    for (prefix, n) in &model.meta.next_id {
        let e = snap.meta.next_id.entry(prefix.clone()).or_insert(*n);
        *e = (*e).max(*n);
    }
    snap.meta.uuid = model.meta.uuid.clone();
    snap.meta.title = model.meta.title.clone();
    snap.meta.created_at = model.meta.created_at.clone();
    *model = snap;
}

/// The numbers of the snapshots in `snapshots/`, in order.
fn snapshot_numbers(root: &Path) -> Result<Vec<u64>, CallError> {
    let dir = root.join("snapshots");
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(internal(e)),
    };
    let mut seqs: Vec<u64> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".json"))
                .and_then(|n| n.parse().ok())
        })
        .collect();
    seqs.sort_unstable();
    Ok(seqs)
}

/// `snapshots.purge {keep?}`: keeps the last `keep` snapshots and removes the others.
/// The model does not change.
fn snapshots_purge(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: PurgeArgs = typed(args)?;
    let seqs = snapshot_numbers(ctx.root)?;
    let cut = seqs.len().saturating_sub(a.keep as usize);
    let (removed, kept) = seqs.split_at(cut);
    if ctx.touches_files() {
        for s in removed {
            fs::remove_file(snapshot_path(ctx.root, *s)).map_err(internal)?;
        }
    }
    Ok(json!({"removed": removed, "kept": kept}))
}

/// `runs.purge {keep?}` (PR 3.10): removes the runs of `runs/` but the `keep` newest
/// (by the line that made them); the model is not touched. The variants of a removed
/// run can no longer be applied; `plan.generate` makes them again. What SikkatuCAD was given
/// ([`crate::exchange::PUBLISHED`]) is no run and stays.
fn runs_purge(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: PurgeArgs = typed(args)?;
    let mut runs = crate::runs::runs_in_order(ctx.root)?;
    runs.retain(|r| r != crate::exchange::PUBLISHED);
    let cut = runs.len().saturating_sub(a.keep as usize);
    let (removed, kept) = runs.split_at(cut);
    if ctx.touches_files() {
        for r in removed {
            fs::remove_dir_all(ctx.root.join("runs").join(r)).map_err(internal)?;
        }
    }
    Ok(json!({"removed": removed, "kept": kept}))
}

/// The entries of a project directory that `project.delete` would remove, and those
/// that are not the project's.
pub fn project_entries(root: &Path) -> Result<(Vec<String>, Vec<String>), CallError> {
    let mut ours = Vec::new();
    let mut foreign = Vec::new();
    for e in fs::read_dir(root).map_err(internal)? {
        let name = e
            .map_err(internal)?
            .file_name()
            .to_string_lossy()
            .to_string();
        if PROJECT_ENTRIES.contains(&name.as_str()) {
            ours.push(name);
        } else {
            foreign.push(name);
        }
    }
    ours.sort();
    foreign.sort();
    Ok((ours, foreign))
}

/// The refusal of `op` to delete a project whose directory holds `foreign` too, which are not
/// the project's.
pub fn foreign_files(op: &str, foreign: Vec<String>) -> CallError {
    let entries = [("entries", foreign.join(sikkatu_model::lang::list_sep()))];
    op_failed(op, "delete-foreign-files", &entries).data("entries", json!(foreign))
}

// ---------------------------------------------------------------- journal

/// `ops.log {from?, limit?}`: journal lines from number `from`, or the last `limit`.
fn ops_log(_: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: OpsLogArgs = typed(args)?;
    let lines = Journal::new(ctx.root).lines()?;
    let limit = a.limit as usize;
    let picked: Vec<_> = match a.from {
        Some(from) => lines.iter().filter(|l| l.seq >= from).take(limit).collect(),
        None => lines[lines.len().saturating_sub(limit)..].iter().collect(),
    };
    Ok(json!({"lines": picked, "last": lines.last().map(|l| l.seq)}))
}

/// `ops.verify`: walks the chain; a broken line is `ops-chain-broken` with its number.
fn ops_verify(_: &Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let (lines, last_hash) = Journal::new(ctx.root).verify()?;
    Ok(json!({"lines": lines, "last_hash": last_hash}))
}

// ---------------------------------------------------------------- model

/// Every element of the model: its id, the pointer to it and its JSON.
pub fn elements(model: &Project) -> Result<Vec<(String, String, Value)>, CallError> {
    let v = serde_json::to_value(model).map_err(internal)?;
    let mut out = Vec::new();
    for array in ELEMENT_ARRAYS {
        for (i, e) in v
            .pointer(array)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let id = e["id"].as_str().unwrap_or("").to_string();
            out.push((id, format!("{array}/{i}"), e.clone()));
        }
    }
    Ok(out)
}

/// `model.summary`: counts by kind, levels, rooms with their use and area, and the
/// number of findings; no coordinates.
fn model_summary(model: &Project, _: &Value, _: &OpCtx) -> Result<Value, CallError> {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for (id, _, _) in elements(model)? {
        if let Some((prefix, _)) = split_id(&id) {
            *counts.entry(prefix.to_string()).or_default() += 1;
        }
    }
    let levels: Vec<Value> = model
        .levels
        .iter()
        .map(|l| {
            json!({"id": l.id, "name": l.name, "elevation_mm": l.elevation_mm,
                   "height_mm": l.height_mm})
        })
        .collect();
    let spaces: Vec<Value> = model
        .arch
        .spaces
        .iter()
        .map(|s| {
            json!({"id": s.id, "level": s.level, "kind": s.kind, "name": s.name,
                   "net_area_m2": s.net_area_m2})
        })
        .collect();
    let issues = validate(model);
    let n = |sev: Severity| issues.iter().filter(|i| i.severity == sev).count();
    Ok(json!({
        "title": model.meta.title,
        "norm_package": model.meta.norm_package,
        "counts": counts,
        "levels": levels,
        "spaces": spaces,
        "issues": {"errors": n(Severity::Error), "warnings": n(Severity::Warning)},
    }))
}

/// The loads of a case in short: how many there are and what they add up to by what they
/// are, kN. A house has hundreds of them.
fn case_digest(c: &LoadCase) -> Value {
    let mut kn: BTreeMap<LoadWhat, f64> = BTreeMap::new();
    for l in &c.loads {
        *kn.entry(l.what()).or_default() += l.kn();
    }
    let kn: BTreeMap<LoadWhat, f64> = kn
        .into_iter()
        .map(|(w, v)| (w, (v * 10.0).round() / 10.0))
        .collect();
    json!({"count": c.loads.len(), "kn": kn})
}

/// `model.get {id?, pointer?}`: an element by id (with its origin) or a part of
/// `project.json` by JSON pointer. A load case by its id has a digest in place of its loads
/// (`case_digest`); the pointer `/loads/cases/0/loads` gives them all.
fn model_get(model: &Project, args: &Value, _: &OpCtx) -> Result<Value, CallError> {
    let a: ModelGetArgs = typed(args)?;
    if let Some(id) = a.id {
        let found = elements(model)?.into_iter().find(|(i, _, _)| *i == id);
        return match found {
            Some((id, pointer, mut value)) => {
                if let Some(c) = model.loads.cases.iter().find(|c| c.id.as_str() == id) {
                    value["loads"] = case_digest(c);
                }
                Ok(json!({"pointer": pointer, "value": value}))
            }
            None => Err(bad_arg("model.get", "/id", "id-unknown", &[("id", id)])),
        };
    }
    let pointer = a.pointer.unwrap_or_default();
    let v = serde_json::to_value(model).map_err(internal)?;
    match v.pointer(&pointer) {
        Some(value) => Ok(json!({"pointer": pointer, "value": value})),
        None => Err(bad_arg(
            "model.get",
            "/pointer",
            "pointer-missing",
            &[("pointer", pointer)],
        )),
    }
}

/// `model.list {kind, level?, offset?, limit?}`: the ids and the plain fields (strings,
/// numbers, flags; no contours, no origins) of the elements of one kind.
fn model_list(model: &Project, args: &Value, _: &OpCtx) -> Result<Value, CallError> {
    let a: ModelListArgs = typed(args)?;
    let level = a.level.as_ref().map(|l| l.as_str().to_string());
    let all: Vec<Value> = elements(model)?
        .into_iter()
        .filter(|(id, _, _)| split_id(id).is_some_and(|(p, _)| p == a.kind.0))
        .filter(|(_, _, e)| {
            level
                .as_ref()
                .is_none_or(|l| e["level"].as_str() == Some(l))
        })
        .map(|(_, _, e)| {
            let brief: Map<String, Value> = e
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, v)| !(v.is_array() || v.is_object() || v.is_null()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            Value::Object(brief)
        })
        .collect();
    let items: Vec<&Value> = all
        .iter()
        .skip(a.offset as usize)
        .take(a.limit as usize)
        .collect();
    Ok(json!({"kind": a.kind, "total": all.len(), "offset": a.offset, "items": items}))
}

// ---------------------------------------------------------------- release

/// A path of `manifest.json`: relative, inside `out/`.
pub(crate) fn safe_relative(p: &str) -> bool {
    !p.is_empty()
        && !p.starts_with('/')
        && !p.contains('\\')
        && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

/// `out.list`: the files of `out/` by `manifest.json`, each `ok`, `changed` or
/// `missing`, and whether the release was made from the model as it is now.
fn out_list(model: &Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let out = ctx.root.join("out");
    let text = match fs::read_to_string(out.join("manifest.json")) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(json!({"manifest": false, "fresh": null, "files": []}))
        }
        Err(e) => return Err(internal(e)),
    };
    let invalid = || op_failed("out.list", "manifest-invalid", &[]);
    let m: Value = serde_json::from_str(&text).map_err(|_| invalid())?;
    let made_from = m["model_hash"].as_str().ok_or_else(invalid)?;
    let now = model.model_hash().map_err(internal)?;
    let mut files = Vec::new();
    for f in m["files"].as_array().ok_or_else(invalid)? {
        let (Some(path), Some(bytes), Some(sha)) = (
            f["path"].as_str(),
            f["bytes"].as_u64(),
            f["sha256"].as_str(),
        ) else {
            return Err(invalid());
        };
        if !safe_relative(path) {
            return Err(invalid());
        }
        let state = match fs::read(out.join(path)) {
            Ok(b) if b.len() as u64 == bytes && sikkatu_model::sha256_hex(&b).as_str() == sha => {
                "ok"
            }
            Ok(_) => "changed",
            Err(e) if e.kind() == io::ErrorKind::NotFound => "missing",
            Err(e) => return Err(internal(e)),
        };
        files.push(json!({"path": path, "bytes": bytes, "sha256": sha, "state": state}));
    }
    // Of the bars and the roof as they stand, as well as of the model.
    let of_now = made_from == now.as_str()
        && has_roof(&m, crate::rafters::roof_of(ctx.root, model).as_ref())
        && has_bars(&m, crate::design::design_of(ctx.root, model).as_ref());
    Ok(json!({
        "manifest": true,
        "fresh": of_now,
        "model_hash": made_from,
        "files": files,
    }))
}

// ---------------------------------------------------------------- checks

/// `verify.all {scope?}`: the suite of `sikkatu-verify` on the model, with the rule pack
/// of its norm package. The answer is the `VerifyReport` of the suite; its findings are
/// the findings of the reply, so the command line exits with 1 when one is an `error`.
fn verify_all(
    model: &Project,
    args: &Value,
    ctx: &OpCtx,
) -> Result<(Value, Vec<Issue>), CallError> {
    let a: VerifyArgs = typed(args)?;
    let out = ctx.root.join(crate::release::OUT);
    let scope = a.scope.scope();
    // The core of SikkatuCAD only matters to the scope of the release.
    let cad = match scope {
        None | Some(Scope::Export) => crate::tools::cad_view_for("verify.all", ctx.root)?,
        Some(_) => None,
    };
    let worked = crate::status::Worked::of(ctx.root, model);
    let designed = &worked.design;
    // The forces are read only for bars that are judged by them.
    let forces = match (&worked.analysis, designed) {
        (Some(a), Some(d)) if d.fresh && matches!(scope, None | Some(Scope::Design)) => {
            crate::design::forces_of(ctx.root, a)
        }
        _ => None,
    };
    let rebar = match (designed, &forces) {
        (Some(d), Some(_)) => crate::design::rebar_of(ctx.root, &d.run),
        _ => None,
    };
    let brought = match (designed, &forces) {
        (Some(d), Some(_)) => crate::design::brought_of(ctx.root, &d.run, &d.design),
        _ => None,
    };
    let beside = Beside {
        release: Some(&out),
        rebar: rebar.as_ref(),
        forces: forces.as_ref(),
        brought: brought.as_ref(),
        cad: cad.as_deref(),
        ..worked.beside()
    };
    let report = checked("verify.all", model, scope, beside, ctx)?;
    let issues = report.issues.clone();
    let value = serde_json::to_value(&report).map_err(internal)?;
    Ok((value, issues))
}

/// The answer of the suite on `model` for the operation `op`, with what stands beside the
/// model; the time of each check goes to the trace of the session (PR 4.7).
fn checked(
    op: &str,
    model: &Project,
    scope: Option<Scope>,
    beside: Beside,
    ctx: &OpCtx,
) -> Result<VerifyReport, CallError> {
    let rules = rules_of(model).map_err(|e| rules_error(op, model, e))?;
    let run = Suite::standard().run_with(Input::Model(model), rules, scope, beside);
    if let Some(t) = ctx.trace {
        t.checks(op, &run);
    }
    Ok(run.into_report(rules, Some(model.meta.norm_package.as_str())))
}

/// `op-failed` for a norm package without a rule pack (`norm-package-unknown`) or with
/// one that does not load (`rules-invalid`, its findings in `error.issues`).
pub fn rules_error(op: &str, model: &Project, e: Option<Vec<Issue>>) -> CallError {
    let package = ("package", model.meta.norm_package.clone());
    match e {
        None => op_failed(op, "norm-package-unknown", std::slice::from_ref(&package)),
        Some(issues) => {
            op_failed(op, "rules-invalid", std::slice::from_ref(&package)).issues(issues)
        }
    }
}

/// `export.all {only?, rebar?}`: the release of the model. The gates of the checks have
/// let the call through (dispatch). The IFC file is built, read back and held against
/// the model (`op-failed` with `ifc-roundtrip-mismatch` when it differs). Then, unless
/// this is a dry run or a replay, it is written into `out.tmp/` and the suite runs on
/// it with the core of SikkatuCAD that `inputs/local/tools.json` chooses: a product the
/// core cannot build is `op-failed` with `ifc-mesh-failed`, `out.tmp/` is removed and
/// `out/` stays as it was; otherwise `manifest.json` completes `out.tmp/`, which
/// replaces `out/`. The answer is the manifest. The model is not changed.
///
/// With loads in the model (`loads.build`, PR 4.3) `model.loads.json` goes beside
/// `model.ifc`: the loads and their way to the ground for a program that draws them. With an
/// analysis of the house as it stands (`solve.run`) so does `model.results.json` (PR 4.6):
/// how it bends and sags and what its piles carry. An analysis of an older house, and one
/// that cannot be believed, gives no file: `left_out` says why. A house whose plot has a
/// place on the map goes out as `model.kml` too (PR 4.8), to be seen where it will stand. The
/// frame of the roof as it stands (`roof.run`, PR 5.7) is in `model.ifc`; its sheets go into
/// `drawings/` beside those of the house (PR 6.4, `sikkatu_docs::arch`), its schedule into
/// `schedules/`. There are the schedules of the whole house too (PR 5.5, `crate::quantities`):
/// what it is made of and how much, and what `model.ifc` says of its elements is the same. Of a
/// house without the bars of a design as it stands those of the bars are `left_out`. By
/// `setout.csv` the house is marked on its plot. The drawings are read back as well (`op-failed`
/// with `dxf-roundtrip-mismatch`).
fn export_all(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: ExportArgs = typed(args)?;
    let roof = crate::rafters::roof_of(ctx.root, model).filter(|f| f.fresh);
    let counted = crate::quantities::Counted::of("export.all", ctx.root, model, roof.as_ref())?;
    let bill = counted.bill(model);
    let rebar = a.rebar.ifc();
    let options = crate::quantities::dressed(model, (&counted, &bill), roof.as_ref(), rebar);
    let released = crate::solve::released(model, ctx.root)?;
    let mut made = made_of(a.only, model, (&counted, &bill), &released, &options)?;
    if wants(a.only, ExportPart::Ifc) {
        made.left_out.extend(counted.no_bars(rebar));
    }
    let quantities = wants(a.only, ExportPart::Schedules).then(|| bill.summary());
    // A replay repeats the line after a crash and touches no file: no outside program.
    let cad = if ctx.replay {
        None
    } else {
        crate::tools::cad_view_for("export.all", ctx.root)?
    };
    let analysis = match &released {
        crate::solve::Released::Run(r) => Some(&r.analysis),
        _ => None,
    };
    let staged = if ctx.touches_files() {
        Some(crate::release::stage(ctx.root, &made.files).map_err(internal)?)
    } else {
        None
    };
    // What the analysis finds wrong is counted in the manifest and shown in its file; it does
    // not keep the model back.
    // The bars and the frame of the roof are judged where they go out.
    let packs = crate::vendor::OnDisk(ctx.root.to_path_buf());
    let bars = counted.bars.as_ref().filter(|_| quantities.is_some());
    let beside = Beside {
        release: staged.as_deref(),
        cad: cad.as_deref(),
        results: analysis.map(|a| &a.results),
        modal: analysis.and_then(|a| a.modal.as_ref()),
        second: analysis.and_then(|a| a.second.as_ref()),
        packs: Some(&packs),
        rafters: roof.as_ref().map(|f| &f.frame),
        rafters_rules: roof.as_ref().and_then(|f| f.rules.as_ref()),
        ..bars.map(|b| b.beside(roof.as_ref())).unwrap_or_default()
    };
    let report = match checked("export.all", model, None, beside, ctx) {
        Ok(r) => r,
        Err(e) => {
            if staged.is_some() {
                crate::release::discard(ctx.root).map_err(internal)?;
            }
            return Err(e);
        }
    };
    let mesh: Vec<Issue> = report
        .issues
        .iter()
        .filter(|i| i.code == Code::IfcMeshFailed)
        .cloned()
        .collect();
    if !mesh.is_empty() {
        if staged.is_some() {
            crate::release::discard(ctx.root).map_err(internal)?;
        }
        return Err(op_failed("export.all", "ifc-mesh", &[]).issues(mesh));
    }
    let verify = json!({
        "checks_run": report.checks_run,
        "checks_skipped": report.checks_skipped,
        "errors": report.score().errors,
        "warnings": report.score().warnings,
        "not_verified": report.not_verified.len(),
    });
    // The bars are in the schedules and in the model of the building, the marks they give the piles
    // among the points to set the house out by.
    let drawn = options.bars.is_some() && wants(a.only, ExportPart::Ifc);
    let drawn = drawn && rebar != sikkatu_ifc::Rebar::None;
    let manifest = crate::release::manifest(crate::release::ManifestParts {
        model,
        rules_hash: report.rules_hash.as_str(),
        verify,
        files: &made.files,
        counts: made.counts,
        options: match a.only {
            Some(only) => json!({"rebar": a.rebar, "only": only}),
            None => json!({"rebar": a.rebar}),
        },
        runs: json!({
            "design": counted.run.as_ref().filter(|_| a.only != Some(ExportPart::Ifc) || drawn),
            "roof": roof.as_ref().map(|f| &f.run),
        }),
        run_id: made.run_id,
        solver: made.solver,
        left_out: made.left_out,
        quantities,
    });
    if let Some(dir) = &staged {
        // The schedules against the house, measured another way.
        let of = Some((&*model, bars.map(|b| b.rebar())));
        let odd = sikkatu_verify::quantities::differences(dir, &manifest, of);
        if !odd.is_empty() {
            crate::release::discard(ctx.root).map_err(internal)?;
            let odd = sikkatu_verify::quantities::mismatch(&odd);
            return Err(op_failed("export.all", "quantities", &[]).issues(vec![odd]));
        }
        // And the drawings as they are on the disk.
        let odd = sikkatu_verify::drawings::differences(dir, &manifest);
        if !odd.is_empty() {
            crate::release::discard(ctx.root).map_err(internal)?;
            let odd = sikkatu_verify::drawings::mismatch(&odd);
            return Err(op_failed("export.all", "drawings", &[]).issues(vec![odd]));
        }
        crate::release::swap_in(ctx.root, &manifest).map_err(internal)?;
    }
    Ok(manifest)
}

/// Whether a release of the part `only`, or of all of them, has `part`.
fn wants(only: Option<ExportPart>, part: ExportPart) -> bool {
    only.is_none_or(|o| o == part)
}

/// The files of a release with all of its parts, or with the part `only`: the model of the
/// building with what goes beside it, the drawings with the points the house is set out by, the
/// schedules.
fn made_of(
    only: Option<ExportPart>,
    model: &Project,
    (counted, bill): (&crate::quantities::Counted, &sikkatu_docs::quantities::Bill),
    released: &crate::solve::Released,
    options: &sikkatu_ifc::IfcOptions,
) -> Result<Made, CallError> {
    let mut made = match wants(only, ExportPart::Ifc) {
        true => files_of("export.all", model, released, counted, options)?,
        false => Made {
            counts: json!({}),
            ..Made::default()
        },
    };
    if wants(only, ExportPart::Dxf) {
        let all = drawings_of(model, options)?;
        let count = |f: &crate::release::ReleaseFile| {
            (
                f.path.clone(),
                json!(sikkatu_docs::legible::census(&f.bytes)),
            )
        };
        let counts: serde_json::Map<String, Value> = all.iter().map(count).collect();
        made.counts["dxf"] = Value::Object(counts);
        made.files.extend(all);
        // The marks of the piles are those of the bars in this release.
        let bars = counted.bars.as_ref().map(|b| b.design());
        made.files.push(crate::release::ReleaseFile {
            path: SETOUT.into(),
            phase: 6,
            bytes: sikkatu_docs::arch::points(model, bars).csv().into_bytes(),
        });
    }
    if wants(only, ExportPart::Schedules) {
        if let Some(frame) = &options.rafters {
            made.files.push(crate::release::ReleaseFile {
                path: format!(
                    "{}/{}",
                    crate::quantities::SCHEDULES,
                    crate::rafters::SCHEDULE
                ),
                phase: 5,
                bytes: sikkatu_docs::rafters::csv(frame).into_bytes(),
            });
        }
        made.files
            .extend(crate::quantities::files(model, counted, bill)?);
        made.left_out.extend(counted.left_out(bill));
    }
    Ok(made)
}

/// The points a house is set out by, in a release.
const SETOUT: &str = "setout.csv";

/// The sheets of a house by their numbers: those of the house itself (PR 6.4), those of the frame of
/// its roof and of the terraces on the roofs of the lower storey, which it may have without a frame
/// too (PR 5.7).
pub(crate) fn drawings_of(
    model: &Project,
    options: &sikkatu_ifc::IfcOptions,
) -> Result<Vec<crate::release::ReleaseFile>, CallError> {
    let uuid = model.meta.uuid.as_str();
    let name = |id: &str| sikkatu_ifc::guid(uuid, &[id]);
    let house = sikkatu_docs::arch::papers(model, &name).map_err(internal)?;
    let roof = match &options.rafters {
        Some(frame) => sikkatu_docs::rafters::papers(model, frame),
        None => sikkatu_docs::rafters::of_terraces(model),
    };
    let one = |phase: u64| {
        move |(name, bytes): (String, Vec<u8>)| crate::release::ReleaseFile {
            path: format!("drawings/{name}"),
            phase,
            bytes,
        }
    };
    let roof = roof.map_err(internal)?.into_iter().map(one(5));
    Ok(house.into_iter().map(one(6)).chain(roof).collect())
}

/// The files made of a house, and what the manifest says of them.
#[derive(Default)]
pub(crate) struct Made {
    pub files: Vec<crate::release::ReleaseFile>,
    pub counts: Value,
    pub run_id: Value,
    pub solver: Value,
    pub left_out: Vec<Value>,
}

/// The files of the house `model` for the operation `op`: the IFC file, held against the
/// model, and what goes beside it. No check has looked at the house yet: a release waits for
/// them, a look at the house in SikkatuCAD (`out.publish`, PR 6.10) does not.
pub(crate) fn files_of(
    op: &str,
    model: &Project,
    released: &crate::solve::Released,
    counted: &crate::quantities::Counted,
    options: &sikkatu_ifc::IfcOptions,
) -> Result<Made, CallError> {
    let bytes = sikkatu_ifc::export(model, options).map_err(internal)?;
    let want = sikkatu_ifc::expected_with(model, options);
    let found = sikkatu_ifc::read_census(&bytes).map_err(internal)?;
    if let Some(issue) = want.mismatch(&found) {
        return Err(op_failed(op, "ifc-roundtrip", &[]).issues(vec![issue]));
    }
    let ifc = sikkatu_verify::export::MODEL_IFC;
    let of = ModelFile {
        file: ifc.to_string(),
        sha256: sikkatu_model::sha256_hex(&bytes),
    };
    let mut counts = json!({"ifc": want.to_json()});
    let mut files = vec![crate::release::ReleaseFile {
        path: ifc.into(),
        phase: 2,
        bytes,
    }];
    // The loads beside the model, for a program that draws them, with the piles by the
    // analysis where it may go out.
    let uuid = model.meta.uuid.as_str();
    let name = |id: &str| {
        let words: Vec<&str> = id.split('/').collect();
        sikkatu_ifc::guid(uuid, &words)
    };
    let run = match released {
        crate::solve::Released::Run(r) => Some(r.of()),
        _ => None,
    };
    if let Some(loads) = sikkatu_struct::loads_file(model, of.clone(), &name, run.as_ref()) {
        counts["loads"] = json!({"loads": loads.loads.len(), "passes": loads.passes.len()});
        files.push(crate::release::ReleaseFile {
            path: MODEL_LOADS.into(),
            phase: 4,
            bytes: loads.to_text().map_err(internal)?.into_bytes(),
        });
    }
    let mut left_out = Vec::new();
    let mut solver = Value::Null;
    let mut run_id = Value::Null;
    match released {
        crate::solve::Released::None => {}
        crate::solve::Released::LeftOut(issue) => left_out.push(json!({
            "path": MODEL_RESULTS,
            "code": issue.code,
            "message": issue.message,
        })),
        crate::solve::Released::Run(r) => {
            let mut file = sikkatu_struct::results_file(model, r.of(), of, &name)
                .ok_or_else(|| internal("another norm package"))?;
            counted.told(&mut file, &options.marks, &name);
            counts["results"] = json!({
                "bars": file.bars.len(),
                "slabs": file.slabs.len(),
                "piles": file.piles.len(),
            });
            files.push(crate::release::ReleaseFile {
                path: MODEL_RESULTS.into(),
                phase: 4,
                bytes: file.to_text().map_err(internal)?.into_bytes(),
            });
            run_id = file.run.into();
            solver = r.solver.clone();
        }
    }
    if let Some(bytes) = crate::earth::kml(model) {
        files.push(crate::release::ReleaseFile {
            path: crate::earth::MODEL_KML.into(),
            phase: 4,
            bytes,
        });
    }
    Ok(Made {
        files,
        counts,
        run_id,
        solver,
        left_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house_a() -> Project {
        let p = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn element_arrays_are_the_elements_the_model_counts() {
        let p = house_a();
        let all = elements(&p).unwrap();
        assert_eq!(all.len(), p.element_count());
        assert!(all.len() > 10);
        for (id, pointer, value) in &all {
            assert!(split_id(id).is_some(), "{id}");
            assert!(PREFIXES.contains(&split_id(id).unwrap().0), "{id}");
            let v = serde_json::to_value(&p).unwrap();
            assert_eq!(v.pointer(pointer), Some(value));
        }
    }

    #[test]
    fn verify_scopes_are_the_scopes_of_the_suite() {
        let names: Vec<Value> = Scope::ALL.iter().map(|s| json!(s.as_str())).collect();
        for (s, name) in Scope::ALL.iter().zip(&names) {
            let v: VerifyScope = serde_json::from_value(name.clone()).unwrap();
            assert_eq!(v.scope(), Some(*s));
        }
        let all: VerifyScope = serde_json::from_value(json!("all")).unwrap();
        assert_eq!(all.scope(), None);
        let schema = schema_of::<VerifyArgs>();
        let listed = schema
            .pointer("/$defs/VerifyScope/enum")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(listed.len(), Scope::ALL.len() + 1);
    }

    #[test]
    fn release_paths_stay_inside_out() {
        for ok in ["model.ifc", "drawings/a1.dxf"] {
            assert!(safe_relative(ok), "{ok}");
        }
        for bad in [
            "",
            "/etc/passwd",
            "../project.json",
            "a/../b",
            "a//b",
            "a\\b",
            "./a",
        ] {
            assert!(!safe_relative(bad), "{bad}");
        }
    }
}
