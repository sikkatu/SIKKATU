// SPDX-License-Identifier: AGPL-3.0-or-later
//! The operations of the sketch and the boreholes (PR 3.3): `sketch.read`, `sketch.add`,
//! `sketch.render` and `geology.import`; `sketch.remove` and `sketch.replace` (PR 3.13),
//! which take objects away from `inputs/sketch.dxf` by handle or a room by its name. The work
//! is `sikkatu-brief`'s; here are the arguments, the files and the codes. The draft of the
//! boreholes that `geology.read` (`crate::soil_report`, PR 3.9) makes of a report in PDF is
//! taken by `geology.import` with what the user has answered to its discrepancies (`fix`,
//! PR 6.9).
//!
//! A file of the user is named by its path inside `inputs/` of the project (never
//! `inputs/local/`, which holds keys, nor `inputs/blobs/`), by the hash of a blob
//! already in `inputs/blobs/` or sent to the server and waiting beside the project
//! ([`crate::staging`], PR 6.7), or (`geology.import`) given as `data`. Before the call is
//! journaled its bytes are kept in `inputs/blobs/<sha256>` and the arguments name that
//! blob, so repeating the line reads the same bytes whatever happened to the file since
//! (a dry run reads the file and keeps nothing). A `file` given with a `blob` is only its
//! name.
//!
//! A sketch or a borehole file with an error writes nothing: `op-failed` with
//! `sketch-invalid` or `geology-invalid` and the findings in `error.issues`; warnings
//! go with the facts in `findings`.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::geology::{self, Place};
use sikkatu_brief::missing;
use sikkatu_brief::sketch::{self, Item, RemoveError, Target};
use sikkatu_model::{sha256_hex, Issue, Project, Severity, Sha256Hex};

use crate::call::{CallCode, CallError};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::soil_report::{self, GeologyReadArgs};
use crate::staging::{adopt, waiting};

/// The largest sketch, bytes.
pub const DXF_MAX: u64 = 20 * 1024 * 1024;
/// The largest borehole file, bytes.
pub const GEOLOGY_MAX: u64 = 4 * 1024 * 1024;
/// The largest report in PDF, bytes (scans of 100 pages fit).
pub const PDF_MAX: u64 = 64 * 1024 * 1024;
/// The most pages of a report `geology.read` reads.
pub const PAGES_MAX: usize = 300;
/// What `geology.read` writes: the draft of the transfer.
pub const DRAFT_FILE: &str = "inputs/geology.draft.json";
/// The most objects one `sketch.add` draws.
pub const ITEMS_MAX: usize = 500;
/// The most objects one `sketch.remove` takes away.
pub const TARGETS_MAX: usize = 100;
/// The sketch `sketch.add`, `sketch.remove` and `sketch.replace` change.
pub const SKETCH_FILE: &str = "inputs/sketch.dxf";
/// What `sketch.render` writes.
pub const READBACK_FILE: &str = "inputs/sketch.readback.dxf";

pub(crate) fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// A path of a file of the user: relative, inside `inputs/`, not in `inputs/local/` or
/// `inputs/blobs/`, plain names only, at most 200 bytes.
pub fn input_path(file: &str) -> Result<PathBuf, ArgsError> {
    let bad = || ArgsError::new("/file", "file-path");
    if file.len() > 200 || file.contains('\\') {
        return Err(bad());
    }
    let p = Path::new(file);
    let parts: Vec<&str> = p
        .components()
        .map(|c| match c {
            Component::Normal(s) => s.to_str().ok_or(()),
            _ => Err(()),
        })
        .collect::<Result<_, _>>()
        .map_err(|()| bad())?;
    if parts.len() < 2 || parts[0] != "inputs" || matches!(parts[1], "local" | "blobs") {
        return Err(bad());
    }
    Ok(p.to_path_buf())
}

pub(crate) fn blob_path(root: &Path, sha: &Sha256Hex) -> PathBuf {
    root.join("inputs").join("blobs").join(sha.as_str())
}

/// Keeps `bytes` in `inputs/blobs/<sha256>`; the name is their hash.
pub fn put_blob(root: &Path, bytes: &[u8]) -> Result<Sha256Hex, CallError> {
    let sha = sha256_hex(bytes);
    let path = blob_path(root, &sha);
    if path.exists() {
        return Ok(sha);
    }
    let dir = root.join("inputs").join("blobs");
    fs::create_dir_all(&dir).map_err(internal)?;
    let tmp = dir.join(format!("{}.tmp", sha.as_str()));
    let mut f = fs::File::create(&tmp).map_err(internal)?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(internal)?;
    fs::rename(&tmp, &path).map_err(internal)?;
    Ok(sha)
}

/// The bytes of a blob, checked against its name.
pub fn get_blob(op: &str, root: &Path, sha: &Sha256Hex) -> Result<Vec<u8>, CallError> {
    let missing = || op_failed(op, "blob-missing", &[("blob", sha.as_str().to_string())]);
    let bytes = fs::read(blob_path(root, sha)).map_err(|_| missing())?;
    if sha256_hex(&bytes) != *sha {
        return Err(missing());
    }
    Ok(bytes)
}

/// The refusal of a file longer than the operation takes.
pub(crate) fn too_big(op: &str, file: &str, max: u64) -> CallError {
    op_failed(
        op,
        "file-too-big",
        &[("file", file.to_string()), ("max", max.to_string())],
    )
}

/// The bytes of a file of the project, at most `max`.
pub(crate) fn read_input(
    op: &str,
    root: &Path,
    file: &str,
    max: u64,
) -> Result<Vec<u8>, CallError> {
    let path = root.join(input_path(file).map_err(|e| e.into_call_error(op))?);
    let meta = fs::metadata(&path)
        .map_err(|_| op_failed(op, "file-missing", &[("file", file.to_string())]))?;
    if !meta.is_file() {
        return Err(op_failed(op, "file-missing", &[("file", file.to_string())]));
    }
    if meta.len() > max {
        return Err(too_big(op, file, max));
    }
    fs::read(&path).map_err(internal)
}

/// The bytes of a call, at most `max`: the blob when named, else the file. A dry run brings
/// no blob into the project, so it reads the one that waits beside it.
pub(crate) fn load(
    op: &str,
    ctx: &OpCtx,
    file: Option<&str>,
    blob: Option<&Sha256Hex>,
    max: u64,
) -> Result<Vec<u8>, CallError> {
    match (blob, file) {
        (Some(sha), _) => {
            let bytes = match get_blob(op, ctx.root, sha) {
                Err(e) if ctx.dry_run => waiting(ctx.root, sha).ok_or(e)?,
                other => other?,
            };
            if bytes.len() as u64 > max {
                return Err(too_big(op, &file_name(file, blob), max));
            }
            Ok(bytes)
        }
        (None, Some(f)) => read_input(op, ctx.root, f, max),
        (None, None) => Err(ArgsError::new("/file", "arg-missing").into_call_error(op)),
    }
}

/// The name a fact gives the file: the path, or the blob.
pub(crate) fn file_name(file: Option<&str>, blob: Option<&Sha256Hex>) -> String {
    match (file, blob) {
        (Some(f), _) => f.to_string(),
        (None, Some(sha)) => format!("inputs/blobs/{}", sha.as_str()),
        (None, None) => String::new(),
    }
}

fn errors_of(found: &[Issue]) -> bool {
    found.iter().any(|i| i.severity == Severity::Error)
}

// ---------------------------------------------------------------- arguments

/// `sketch.read {file?, blob?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchReadArgs {
    /// The DXF file inside `inputs/` of the project (`inputs/sketch.dxf`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The DXF file as a blob: of `inputs/blobs/`, or sent to the server before the call
    /// (`POST /blobs`). Sikkatu names the blob of `file` itself before the call is
    /// journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
}

impl Args for SketchReadArgs {
    fn check(&self) -> Result<(), ArgsError> {
        match (&self.file, &self.blob) {
            (None, None) => Err(ArgsError::new("/file", "arg-missing")),
            (Some(f), _) => input_path(f).map(|_| ()),
            _ => Ok(()),
        }
    }
}

/// The sketch `sketch.add`, `sketch.remove` or `sketch.replace` changes, as Sikkatu names
/// it before the call is journaled.
#[derive(Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Base {
    /// The blob of `inputs/sketch.dxf` as it was; `null` when there was none.
    pub blob: Option<Sha256Hex>,
}

/// `sketch.add {items}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchAddArgs {
    /// What to draw, in millimetres of the frame of the sketch.
    pub items: Vec<Item>,
    /// Set by Sikkatu: the sketch the items are drawn on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Base>,
}

impl Args for SketchAddArgs {
    fn check(&self) -> Result<(), ArgsError> {
        check_items(&self.items)
    }
}

fn check_items(items: &[Item]) -> Result<(), ArgsError> {
    if items.is_empty() {
        return Err(ArgsError::new("/items", "arg-missing"));
    }
    if items.len() > ITEMS_MAX {
        return Err(ArgsError::new("/items", "arg-too-long"));
    }
    for (i, it) in items.iter().enumerate() {
        if let Some((path, reason)) = sketch::item_problem(it) {
            return Err(ArgsError::new(&format!("/items/{i}{path}"), reason));
        }
    }
    Ok(())
}

/// `sketch.remove {items}` (PR 3.13).
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchRemoveArgs {
    /// What to take away: `{handle}` of an object of a layer `SKT_*`, or `{room, storey?}`
    /// by the name of a room; a room goes with the labels inside it.
    pub items: Vec<Target>,
    /// Set by Sikkatu: the sketch the objects are taken from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Base>,
}

impl Args for SketchRemoveArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.items.is_empty() {
            return Err(ArgsError::new("/items", "arg-missing"));
        }
        if self.items.len() > TARGETS_MAX {
            return Err(ArgsError::new("/items", "arg-too-long"));
        }
        for (i, t) in self.items.iter().enumerate() {
            if let Some((path, reason)) = sketch::target_problem(t) {
                return Err(ArgsError::new(&format!("/items/{i}{path}"), reason));
            }
        }
        Ok(())
    }
}

/// `sketch.replace {target, items}` (PR 3.13).
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SketchReplaceArgs {
    /// What to take away, as an item of `sketch.remove`.
    pub target: Target,
    /// What to draw in its place, as the items of `sketch.add`.
    pub items: Vec<Item>,
    /// Set by Sikkatu: the sketch the call changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Base>,
}

impl Args for SketchReplaceArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if let Some((path, reason)) = sketch::target_problem(&self.target) {
            return Err(ArgsError::new(&format!("/target{path}"), reason));
        }
        check_items(&self.items)
    }
}

/// The most places one `geology.import` puts right.
const FIXES_MAX: usize = 500;

/// One value of a borehole file that the user has put right.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fix {
    /// Its place in the file, a JSON Pointer: `at` of the discrepancy it answers, such as
    /// `/boreholes/0/samples/3/w_pct`.
    pub at: String,
    /// What is to stand there, in the units of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Right>,
    /// Takes away what stands there, a value or a whole sample; then there is no `value`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove: bool,
}

/// A number or words.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Right {
    Number(serde_json::Number),
    Text(String),
}

/// `text` of a borehole file with `fixes` in their places; the place that is none in it.
fn fixed(text: &str, fixes: &[Fix]) -> Result<String, String> {
    // What is no JSON the reading of the file refuses in its own words.
    let Ok(mut v) = serde_json::from_str::<Value>(text) else {
        return Ok(text.to_string());
    };
    // 50.0 blows are 50.
    let number = |x: f64| match x.fract() == 0.0 && x.abs() < 1e15 {
        true => Value::from(x as i64),
        false => Value::from(x),
    };
    // What goes away goes last and from the end: until then every place is where it was.
    let mut gone: Vec<(&str, usize)> = Vec::new();
    for f in fixes {
        let bad = || f.at.clone();
        let (holder, name) = f.at.rsplit_once('/').ok_or_else(bad)?;
        let words = v.pointer(&f.at).is_some_and(Value::is_string);
        let holder_at = v.pointer_mut(holder).ok_or_else(bad)?;
        let value = f.value.as_ref().map(|value| match value {
            Right::Number(n) => n.as_f64().map_or(Value::Null, number),
            // Models write a number as words too; where words stand, words they are.
            Right::Text(t) => {
                let x = t.trim().replace(',', ".").parse::<f64>().ok();
                let x = x.filter(|x| x.is_finite() && !words);
                x.map_or_else(|| Value::from(t.as_str()), number)
            }
        });
        let place = name.parse::<usize>();
        match (holder_at, value) {
            (Value::Object(fields), Some(value)) => {
                fields.insert(name.replace("~1", "/").replace("~0", "~"), value);
            }
            (Value::Object(fields), None) => {
                fields.remove(name);
            }
            (Value::Array(all), value) => {
                let i = place.ok().filter(|i| *i < all.len()).ok_or_else(bad)?;
                match value {
                    Some(value) => all[i] = value,
                    None => gone.push((holder, i)),
                }
            }
            _ => return Err(bad()),
        }
    }
    gone.sort_by_key(|(holder, i)| (std::cmp::Reverse(*i), *holder));
    gone.dedup();
    for (holder, i) in gone {
        if let Some(Value::Array(all)) = v.pointer_mut(holder) {
            all.remove(i);
        }
    }
    Ok(v.to_string())
}

/// `geology.import {file?, blob?, data?, fix?, place?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeologyImportArgs {
    /// The borehole file inside `inputs/` of the project (`inputs/geology.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The file as a blob: of `inputs/blobs/`, or sent to the server before the call
    /// (`POST /blobs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
    /// The file itself, format `sikkatu-geology/3` (or `/2`); kept as a blob before the
    /// call is journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// What the user has answered to the discrepancies of `geology.read` where the draft is
    /// not as it should be: the values to put right in the file as it is taken. The file
    /// itself stays as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fix: Vec<Fix>,
    /// Where one borehole of latitude and longitude is in the project; the others go
    /// around it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

impl Args for GeologyImportArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let given = [
            self.file.is_some(),
            self.blob.is_some(),
            self.data.is_some(),
        ];
        match given.iter().filter(|g| **g).count() {
            0 => return Err(ArgsError::new("/file", "arg-missing")),
            1 => {}
            _ if self.data.is_some() => return Err(ArgsError::new("/data", "arg-invalid")),
            _ => {}
        }
        if let Some(f) = &self.file {
            input_path(f)?;
        }
        if self.data.as_ref().is_some_and(|d| !d.is_object()) {
            return Err(ArgsError::new("/data", "arg-type"));
        }
        if self.fix.len() > FIXES_MAX {
            return Err(ArgsError::new("/fix", "arg-range"));
        }
        // What is to stand there, or that nothing is: not both, and not neither.
        let unclear = |f: &Fix| f.value.is_some() == f.remove;
        if let Some(i) = self.fix.iter().position(unclear) {
            let reason = if self.fix[i].remove {
                "arg-invalid"
            } else {
                "arg-missing"
            };
            return Err(ArgsError::new(&format!("/fix/{i}/value"), reason));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- preparing

/// `sketch.read`: the bytes of `file` become a blob named in the arguments.
fn prepare_read(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: SketchReadArgs = typed(args)?;
    match (&a.blob, &a.file) {
        (Some(sha), _) => adopt("sketch.read", root, sha, DXF_MAX)?,
        (None, Some(f)) => {
            let bytes = read_input("sketch.read", root, f, DXF_MAX)?;
            a.blob = Some(put_blob(root, &bytes)?);
        }
        (None, None) => {}
    }
    serde_json::to_value(a).map_err(internal)
}

/// The sketch as it is before a call that changes it, kept as a blob (or `null`).
fn base_now(op: &str, root: &Path) -> Result<Base, CallError> {
    let blob = if root.join(SKETCH_FILE).is_file() {
        let bytes = read_input(op, root, SKETCH_FILE, DXF_MAX)?;
        Some(put_blob(root, &bytes)?)
    } else {
        None
    };
    Ok(Base { blob })
}

/// `sketch.add`: the sketch as it is before the call becomes a blob (or `null`).
fn prepare_add(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: SketchAddArgs = typed(args)?;
    a.base = Some(base_now("sketch.add", root)?);
    serde_json::to_value(a).map_err(internal)
}

/// `sketch.remove`: as `sketch.add`.
fn prepare_remove(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: SketchRemoveArgs = typed(args)?;
    a.base = Some(base_now("sketch.remove", root)?);
    serde_json::to_value(a).map_err(internal)
}

/// `sketch.replace`: as `sketch.add`.
fn prepare_replace(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: SketchReplaceArgs = typed(args)?;
    a.base = Some(base_now("sketch.replace", root)?);
    serde_json::to_value(a).map_err(internal)
}

/// `geology.import`: `file` or `data` becomes a blob named in the arguments.
fn prepare_geology(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: GeologyImportArgs = typed(args)?;
    if let Some(sha) = &a.blob {
        adopt("geology.import", root, sha, GEOLOGY_MAX)?;
    } else {
        let bytes = match (&a.file, a.data.take()) {
            (_, Some(d)) => serde_json::to_vec_pretty(&d).map_err(internal)?,
            (Some(f), None) => read_input("geology.import", root, f, GEOLOGY_MAX)?,
            (None, None) => return serde_json::to_value(a).map_err(internal),
        };
        a.blob = Some(put_blob(root, &bytes)?);
    }
    serde_json::to_value(a).map_err(internal)
}

// ---------------------------------------------------------------- operations

/// Reads a sketch: refused with its errors, else its facts are written.
fn sketch_read(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: SketchReadArgs = typed(args)?;
    let bytes = load(
        "sketch.read",
        ctx,
        a.file.as_deref(),
        a.blob.as_ref(),
        DXF_MAX,
    )?;
    let file = file_name(a.file.as_deref(), a.blob.as_ref());
    take_sketch(model, "sketch.read", &bytes, &file)
}

fn take_sketch(
    model: &mut Project,
    op: &str,
    bytes: &[u8],
    file: &str,
) -> Result<Value, CallError> {
    let s = sketch::read(bytes)
        .map_err(|e| op_failed(op, "sketch-file-invalid", &[("detail", e.0)]))?;
    let found = sketch::check(&s);
    if errors_of(&found) {
        return Err(op_failed(op, "sketch-invalid", &[]).issues(found));
    }
    let applied = sketch::apply_sketch(model, &s, file, bytes);
    let m = missing(model);
    let mut out = json!({
        "file": file,
        "sha256": sha256_hex(bytes).as_str(),
        "facts_added": applied.facts_added,
        "assumptions": applied.assumptions,
        "rooms": sketch::rooms_report(&s),
        "neighbours": sketch::graph(&s),
        "findings": found,
        "questions": m.questions,
    });
    // A far sketch is read from the corner of its plot: its points are millimetres from
    // there (PR 3.13).
    if s.origin_mm != (0, 0) {
        out["origin_mm"] = json!([s.origin_mm.0, s.origin_mm.1]);
    }
    Ok(out)
}

/// Draws items into `inputs/sketch.dxf` and reads the result as `sketch.read` does;
/// nothing is written when the result has an error.
fn sketch_add(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: SketchAddArgs = typed(args)?;
    let base = base_bytes("sketch.add", ctx, a.base.as_ref())?;
    let bytes = sketch::add(base.as_deref(), &a.items)
        .map_err(|e| op_failed("sketch.add", "sketch-file-invalid", &[("detail", e.0)]))?;
    keep_sketch(model, "sketch.add", ctx, &bytes)
}

/// The bytes of the sketch a call changes: its blob, else (a dry run) the file as it is.
fn base_bytes(op: &str, ctx: &OpCtx, base: Option<&Base>) -> Result<Option<Vec<u8>>, CallError> {
    match base {
        Some(Base { blob: Some(sha) }) => Ok(Some(get_blob(op, ctx.root, sha)?)),
        Some(Base { blob: None }) => Ok(None),
        None if ctx.root.join(SKETCH_FILE).is_file() => {
            Ok(Some(read_input(op, ctx.root, SKETCH_FILE, DXF_MAX)?))
        }
        None => Ok(None),
    }
}

/// Reads the changed sketch as `sketch.read` does and, unless it has an error, writes it.
fn keep_sketch(
    model: &mut Project,
    op: &str,
    ctx: &OpCtx,
    bytes: &[u8],
) -> Result<Value, CallError> {
    let value = take_sketch(model, op, bytes, SKETCH_FILE)?;
    if ctx.touches_files() {
        put_blob(ctx.root, bytes)?;
        write_file(ctx.root, SKETCH_FILE, bytes)?;
    }
    Ok(value)
}

fn remove_error(op: &str, e: RemoveError) -> CallError {
    match e {
        RemoveError::Unknown(t) => op_failed(op, "sketch-target-unknown", &[("target", t)]),
        RemoveError::Many(t, handles) => op_failed(
            op,
            "sketch-target-many",
            &[
                ("target", t),
                ("handles", handles.join(sikkatu_model::lang::list_sep())),
            ],
        )
        .data("handles", json!(handles)),
        RemoveError::File(e) => op_failed(op, "sketch-file-invalid", &[("detail", e.0)]),
    }
}

/// Takes objects away from `inputs/sketch.dxf` and reads the result as `sketch.read`
/// does; nothing is written when the result has an error (PR 3.13).
fn sketch_remove(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let op = "sketch.remove";
    let a: SketchRemoveArgs = typed(args)?;
    let base =
        base_bytes(op, ctx, a.base.as_ref())?.ok_or_else(|| op_failed(op, "sketch-none", &[]))?;
    let (bytes, gone) = sketch::remove(&base, &a.items).map_err(|e| remove_error(op, e))?;
    let mut value = keep_sketch(model, op, ctx, &bytes)?;
    value["removed"] = json!(gone);
    Ok(value)
}

/// Takes an object away from `inputs/sketch.dxf` and draws items in its place, in one
/// call: as `sketch.remove` and `sketch.add` (PR 3.13).
fn sketch_replace(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let op = "sketch.replace";
    let a: SketchReplaceArgs = typed(args)?;
    let base =
        base_bytes(op, ctx, a.base.as_ref())?.ok_or_else(|| op_failed(op, "sketch-none", &[]))?;
    let (bytes, gone) =
        sketch::replace(&base, &a.target, &a.items).map_err(|e| remove_error(op, e))?;
    let mut value = keep_sketch(model, op, ctx, &bytes)?;
    value["removed"] = json!(gone);
    Ok(value)
}

pub(crate) fn write_file(root: &Path, rel: &str, bytes: &[u8]) -> Result<(), CallError> {
    let path = root.join(rel);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(internal)?;
    }
    let mut tmp = path.clone().into_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut f = fs::File::create(&tmp).map_err(internal)?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(internal)?;
    fs::rename(&tmp, &path).map_err(internal)
}

/// Draws the sketch the model was read from back into `inputs/sketch.readback.dxf`.
fn sketch_render(model: &mut Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let Some(input) = model.meta.sketch.clone() else {
        return Err(op_failed("sketch.render", "sketch-none", &[]));
    };
    let bytes = get_blob("sketch.render", ctx.root, &input.sha256)?;
    let s = sketch::read(&bytes)
        .map_err(|e| op_failed("sketch.render", "sketch-file-invalid", &[("detail", e.0)]))?;
    let out = sketch::render(&s)
        .map_err(|e| op_failed("sketch.render", "sketch-file-invalid", &[("detail", e.0)]))?;
    if ctx.touches_files() {
        write_file(ctx.root, READBACK_FILE, &out)?;
    }
    Ok(json!({
        "file": READBACK_FILE,
        "sha256": sha256_hex(&out).as_str(),
        "from": input.file,
        "rooms": sketch::rooms_report(&s),
        "neighbours": sketch::graph(&s),
    }))
}

/// Takes the borehole file into the block `geology`: refused with its errors or when a
/// borehole has no place in the project.
fn geology_import(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: GeologyImportArgs = typed(args)?;
    let op = "geology.import";
    let bytes = match &a.data {
        // A dry run: the data as given.
        Some(d) if a.blob.is_none() => serde_json::to_vec_pretty(d).map_err(internal)?,
        _ => load(op, ctx, a.file.as_deref(), a.blob.as_ref(), GEOLOGY_MAX)?,
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| op_failed(op, "geology-file-invalid", &[("detail", "UTF-8".into())]))?;
    let text = match &a.fix[..] {
        [] => text,
        fix => fixed(&text, fix).map_err(|at| op_failed(op, "geology-fix", &[("detail", at)]))?,
    };
    let read = geology::read(&text);
    let mut f = read.map_err(|e| op_failed(op, e.reason, &[("detail", e.detail)]))?;
    geology::on_its_side(&mut f, &model.site);
    let found = geology::check(&f);
    if errors_of(&found) {
        return Err(op_failed(op, "geology-invalid", &[]).issues(found));
    }
    let (at, by) = geology::place(&f, &model.site, a.place.as_ref())
        .map_err(|e| op_failed(op, e.reason, &[("detail", e.detail)]))?;
    geology::import(model, &f, &at, ctx.seq);
    // The draft of `geology.read` is taken: the user has answered it, and the skill that
    // asks about it is no longer needed. Its bytes stay as the blob the line names.
    if a.file.as_deref() == Some(DRAFT_FILE) && ctx.touches_files() {
        let _ = fs::remove_file(ctx.root.join(DRAFT_FILE));
    }
    let samples: usize = f.boreholes.iter().map(|b| b.samples.len()).sum();
    let mut out = json!({
        "boreholes": f.boreholes.len(),
        "samples": samples,
        "piles": f.piles.len(),
        "shallow": f.shallow.len(),
        "recommendations": f.recommendations.len(),
        "placed_by": by,
        "findings": found,
    });
    for (k, n) in [
        ("layers", f.layers.len()),
        ("cpt", f.cpt.len()),
        ("pile_params", f.pile_params.len()),
    ] {
        if n > 0 {
            out[k] = json!(n);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- the registry

fn def(
    name: &'static str,
    kind: Kind,
    args: fn(&Value) -> Result<Value, ArgsError>,
    schema: fn() -> Value,
    prepare: Option<crate::registry::PrepareFn>,
) -> OpDef {
    OpDef {
        name,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 3,
        kind,
        args,
        schema,
        prepare,
    }
}

fn destructive(mut op: OpDef) -> OpDef {
    op.effect = EffectRule::Fixed(Effect::Destructive);
    op
}

/// The operations of the sketch, in the order of the catalog.
pub fn sketch_ops() -> Vec<OpDef> {
    vec![
        def(
            "sketch.read",
            Kind::Write(sketch_read),
            parse_args::<SketchReadArgs>,
            schema_of::<SketchReadArgs>,
            Some(prepare_read),
        ),
        def(
            "sketch.add",
            Kind::Write(sketch_add),
            parse_args::<SketchAddArgs>,
            schema_of::<SketchAddArgs>,
            Some(prepare_add),
        ),
        destructive(def(
            "sketch.remove",
            Kind::Write(sketch_remove),
            parse_args::<SketchRemoveArgs>,
            schema_of::<SketchRemoveArgs>,
            Some(prepare_remove),
        )),
        destructive(def(
            "sketch.replace",
            Kind::Write(sketch_replace),
            parse_args::<SketchReplaceArgs>,
            schema_of::<SketchReplaceArgs>,
            Some(prepare_replace),
        )),
        def(
            "sketch.render",
            Kind::Write(sketch_render),
            parse_args::<crate::ops::NoArgs>,
            schema_of::<crate::ops::NoArgs>,
            None,
        ),
    ]
}

/// `geology.read` and `geology.import`.
pub fn geology_ops() -> Vec<OpDef> {
    let mut read = def(
        "geology.read",
        Kind::Write(soil_report::geology_read),
        parse_args::<GeologyReadArgs>,
        schema_of::<GeologyReadArgs>,
        Some(soil_report::prepare),
    );
    read.llm = LlmUse::Required;
    vec![
        read,
        def(
            "geology.import",
            Kind::Write(geology_import),
            parse_args::<GeologyImportArgs>,
            schema_of::<GeologyImportArgs>,
            Some(prepare_geology),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_of_inputs() {
        assert!(input_path("inputs/sketch.dxf").is_ok());
        assert!(input_path("inputs/geology/report.json").is_ok());
        for bad in [
            "sketch.dxf",
            "inputs",
            "/inputs/sketch.dxf",
            "inputs/../project.json",
            "inputs/local/llm.json",
            "inputs/blobs/abc",
            "inputs\\sketch.dxf",
            "./inputs/sketch.dxf",
        ] {
            assert_eq!(input_path(bad).unwrap_err().reason, "file-path", "{bad}");
        }
    }
}
