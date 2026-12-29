// SPDX-License-Identifier: AGPL-3.0-or-later
//! The house goes to SikkatuCAD, the application of the same device in which the user sees it
//! from all sides (PR 6.10): `out.publish`, over its HTTP API ([`sikkatu_verify::cad_api`]).
//! What he makes there comes back with `edits.fetch` ([`crate::edits`]).
//!
//! **The link.** The user copies the token of SikkatuCAD once. It stands with the port in one
//! file of his home, [`LINK`], for every project; `cad_api` of `inputs/local/tools.json` names
//! another one for its project. Both are read only when nobody else can read them, and nothing
//! of them goes into a reply, the journal or a trace. Without a link nothing is sent and
//! nothing is wrong.
//!
//! **What goes there.** A project has a folder in SikkatuCAD ([`folder_of`]). The house in it
//! is the house as it stands: the files of the release when they are of this house, else the
//! same files made for the occasion, a draft. The gates of `export.all` hold back what somebody
//! may build from; a look at a house that is not finished, or that has an error in it, is how
//! one finds the error. `folder.json` and `manifest.json` say that it is a draft. Loads that
//! were built of the house before it changed are left out of a draft, as such an analysis is.
//! Beside the house lies the sheet of its variants.
//!
//! SikkatuCAD reads what lies beside a model when it opens the model, and looks into
//! `manifest.json` for the reason when something is not there. So the model goes after its
//! loads, its results and the manifest, and `folder.json`, which makes the folder known, goes
//! last. A file that is there already is not sent again. What was sent before and belongs to
//! the house no more goes; what the user made there never does ([`is_users`]).
//!
//! A copy of every model that went there stays in `runs/published/`: the user edits that model,
//! whatever became of the house meanwhile, and his edits are to be read against it.
//!
//! SikkatuCAD that does not answer is a finding (`cad-api-unreachable`) and no failure: the
//! house is as good without it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sikkatu_ifc::{guid, planned, planned_with, IfcOptions};
use sikkatu_model::loads_file::MODEL_LOADS;
use sikkatu_model::rafters::RoofFrame;
use sikkatu_model::results_file::MODEL_RESULTS;
use sikkatu_model::{sha256_hex, Code, Issue, LcId, Project, Sha256Hex};
use sikkatu_verify::cad_api::{fits, CadApi, CadFile, Trouble, PORT};
use sikkatu_verify::export::MODEL_IFC;
use sikkatu_verify::{verify_in, Beside, Scope as Checks};

use crate::call::CallError;
use crate::design::design_of;
use crate::edits::{is_users, passports, short};
use crate::journal::Effect;
use crate::lang::{of_project, Scope};
use crate::lock::{lock_project, LockMode};
use crate::ops::{drawings_of, files_of, op_failed, rules_error, safe_relative};
use crate::plan::SHEET_FILE;
use crate::quantities::{dressed, Counted};
use crate::rafters::{roof_of, Framed};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::release::{MANIFEST, MANIFEST_SCHEMA, OUT};
use crate::runs::{internal, RUNS};
use crate::screen::model_of;
use crate::sheets::{has_bars, has_roof};
use crate::solve::{released, Released};
use crate::tools::{tools_for, CadLink};
use crate::util::{sync_dir, utc_now};

/// The port and the token of SikkatuCAD for every project, in the home of the user.
pub const LINK: &str = ".sikkatu/cad.json";
/// What SikkatuCAD calls a folder by, and what the folder tells of itself.
pub const FOLDER_FILE: &str = "folder.json";
/// The directory of `runs/` with the models that went to SikkatuCAD, each in a directory named
/// by the first digits of its SHA-256.
pub const PUBLISHED: &str = "published";
/// How many of them stay when `publish_keep` of `tools.json` does not say.
const KEEP: u64 = 5;
/// The digits of a hash that name a directory.
const NAMED_BY: usize = 12;
/// The largest `folder.json`, bytes.
const FOLDER_MAX: u64 = 256 * 1024;
/// How soon SikkatuCAD is asked once more to show a house.
const AGAIN: Duration = Duration::from_millis(500);
/// At most so many elements are pointed at, and so many notes answered, in one call.
const IDS_MAX: usize = 1000;
const ANSWERS_MAX: usize = 100;

// ---------------------------------------------------------------- the link

/// The file [`LINK`] of this machine, whether it is there or not.
pub fn home_link() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join(LINK))
}

/// SikkatuCAD for a call of `op` on the project `root`; `link` is the file of this machine.
pub fn cad_of(op: &str, root: &Path, link: Option<&Path>) -> Result<Option<CadApi>, CallError> {
    if let Some(own) = tools_for(op, root)?.cad_api {
        return Ok(Some(own.api()));
    }
    let Some(link) = link.filter(|l| l.exists()) else {
        return Ok(None);
    };
    let file = [("file", link.display().to_string())];
    let read = CadLink::read(link).ok_or_else(|| op_failed(op, "cad-link", &file))?;
    Ok(Some(read.api()))
}

/// Whether SikkatuCAD is linked for the project `root`.
pub fn is_linked(root: &Path, link: Option<&Path>) -> bool {
    matches!(cad_of("out.publish", root, link), Ok(Some(_)))
}

/// How the link in the file `link` stands, for a screen.
pub fn link_state(link: Option<&Path>) -> Value {
    let Some(link) = link.filter(|l| l.exists()) else {
        return json!({"linked": false});
    };
    let tried = CadLink::read(link).map(|l| tried(&l.api()));
    match tried {
        Some(Ok(version)) => json!({"linked": true, "ok": true, "version": version}),
        Some(Err(t)) => json!({"linked": true, "ok": false, "told": told(&t)}),
        None => json!({"linked": false}),
    }
}

/// Links SikkatuCAD at `port` with the token the user has copied there, when it answers to it;
/// else says why not.
pub fn make_link(link: &Path, port: Option<u16>, token: &str) -> Result<(), String> {
    let (port, token) = (port.unwrap_or(PORT), token.trim());
    tried(&CadApi::new(port, token)).map_err(|t| told(&t))?;
    write_link(link, port, token).map_err(|e| e.to_string())
}

/// The version of SikkatuCAD, when it takes files from who has its token.
fn tried(cad: &CadApi) -> Result<String, Trouble> {
    let version = cad.version()?;
    // To take away what is not there changes nothing, and only the full token may ask for it.
    cad.delete("sikkatu", "none").map(|()| version)
}

/// Keeps the port and the token in the file `link`, for its owner only.
pub fn write_link(link: &Path, port: u16, token: &str) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let dir = link.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut tmp = link.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    // One that was left behind may have another mode.
    let _ = fs::remove_file(&tmp);
    let mut open = fs::OpenOptions::new();
    let mut f = open.write(true).create_new(true).mode(0o600).open(&tmp)?;
    let text = json!({"port": port, "token": token}).to_string();
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    fs::rename(&tmp, link)?;
    sync_dir(dir)
}

/// The texts of the exchange, `data/messages_<lang>.json`, object `cad`.
pub(crate) fn words(key: &str, params: &[(&str, String)]) -> String {
    let all = &sikkatu_model::lang::TextFile::Messages.value()["cad"];
    let mut text = all[key].as_str().unwrap_or(key).to_string();
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// What is in the way, in words for the user.
fn told(t: &Trouble) -> String {
    let detail = |text: String| vec![("detail", text)];
    let (key, params) = match t {
        Trouble::Away => ("away", Vec::new()),
        Trouble::Silent => ("silent", Vec::new()),
        Trouble::Token => ("token", Vec::new()),
        Trouble::ReadOnly => ("read_only", Vec::new()),
        Trouble::Full(why) => ("full", detail(why.clone())),
        Trouble::Old => ("old", Vec::new()),
        Trouble::Other(status, why) => ("other", detail(format!("HTTP {status} {why}"))),
    };
    words(key, &params).trim().to_string()
}

/// The finding of a call that `cad` did not answer as it should.
pub(crate) fn unreachable(cad: &CadApi, t: &Trouble) -> Issue {
    let reason = match t {
        Trouble::Away => "away",
        Trouble::Silent => "silent",
        Trouble::Token => "token",
        Trouble::ReadOnly => "read-only",
        Trouble::Full(_) => "full",
        Trouble::Old => "old",
        Trouble::Other(..) => "other",
    };
    Issue::new(Code::CadApiUnreachable, Vec::new(), &[("detail", told(t))])
        .with_data("reason", json!(reason))
        .with_data("route", json!(cad.asked_last()))
}

/// The answer while nobody has linked SikkatuCAD: nothing is done, and nothing is wrong.
pub(crate) fn not_linked() -> Value {
    json!({"skipped": "no-cad-api", "how": words("how", &[])})
}

// ---------------------------------------------------------------- what goes there

/// The folder of the project `root` in SikkatuCAD: the name of its directory, else a name made
/// of its number, as a folder there has only letters of English, digits, `.`, `_` and `-`.
pub fn folder_of(root: &Path, model: &Project) -> String {
    let real = fs::canonicalize(root).ok();
    let name = real.as_deref().and_then(Path::file_name);
    let name = name.and_then(|n| n.to_str()).filter(|n| fits(n));
    name.map_or_else(
        || format!("p-{}", &model.meta.uuid.as_str()[..8]),
        str::to_string,
    )
}

/// Files by their names, with their bytes.
type Files = Vec<(String, Vec<u8>)>;

/// What the folder of a project is to hold.
pub struct Parcel {
    /// In the order they go: the model after what is read beside it.
    files: Files,
    /// The house is no release: it was made to be looked at.
    pub draft: bool,
    /// It has piles: without boreholes there are none.
    piles: bool,
    /// The frame of its roof, when that is of the roof as it stands.
    pub roof: Option<RoofFrame>,
    /// Of the house in it; none when there is no plan yet.
    pub model_hash: Option<Sha256Hex>,
}

impl Parcel {
    pub fn files(&self) -> &[(String, Vec<u8>)] {
        &self.files
    }

    pub fn file(&self, name: &str) -> Option<&[u8]> {
        let found = self.files.iter().find(|(n, _)| n == name);
        found.map(|(_, bytes)| bytes.as_slice())
    }

    /// Whether `look` can be had of it; else why not, in words.
    pub fn has(&self, look: Look) -> Result<(), String> {
        for (file, why) in look.needs() {
            if self.file(file).is_none() {
                return Err(self.left_out(file).unwrap_or_else(|| words(why, &[])));
            }
        }
        match look {
            Look::Piles if !self.piles => Err(words("no_piles", &[])),
            Look::Roof if self.roof.is_none() => Err(words("no_roof", &[])),
            _ => Ok(()),
        }
    }

    /// The sheet with the number `number`: a file begins with that of its sheet.
    fn sheet(&self, number: &str) -> Option<&str> {
        let mut all = self.files.iter().map(|(name, _)| name.as_str());
        all.find(|n| n.ends_with(".dxf") && n.split('_').next() == Some(number))
    }

    /// Why the file `name` is not in it, in the words of its manifest.
    fn left_out(&self, name: &str) -> Option<String> {
        let manifest = parsed(self.file(MANIFEST)?);
        let all = manifest["left_out"].as_array()?;
        let one = all.iter().find(|l| l["path"] == name)?;
        one["message"].as_str().map(str::to_string)
    }
}

/// Whether a file of the release goes to SikkatuCAD: what it opens, and what it reads beside a
/// model.
fn goes(name: &str) -> bool {
    let ending = name.rsplit('.').next().unwrap_or("").to_lowercase();
    matches!(ending.as_str(), "ifc" | "dxf" | "dwg") || name == MODEL_LOADS || name == MODEL_RESULTS
}

/// Its place in the row.
fn turn(name: &str) -> u8 {
    match name {
        MODEL_IFC => 2,
        n if n.ends_with(".json") => 0,
        _ => 1,
    }
}

/// The house `model` of the project `root` for its folder in SikkatuCAD.
pub fn parcel(op: &str, model: &Project, root: &Path) -> Result<Parcel, CallError> {
    let now = model.model_hash().map_err(internal)?;
    let analysis = released(model, root)?;
    let roof = roof_of(root, model).filter(|f| f.fresh);
    let of_release = release(op, (model, root), &now, &analysis, roof.as_ref())?;
    let draft = of_release.is_none() && !model.arch.walls.is_empty();
    let mut files = match of_release {
        Some(files) => files,
        None if draft => drafted(op, (model, root), &now, &analysis, roof.as_ref())?,
        None => Vec::new(),
    };
    let house = !files.is_empty();
    // The newest variants of the brief as it stands.
    let runs = crate::status::fresh_plan_runs(model, root)?;
    let sheet = runs.last().and_then(|r| r["sheet"].as_str());
    if let Some(bytes) = sheet.and_then(|s| fs::read(root.join(s)).ok()) {
        files.push((SHEET_FILE.to_string(), bytes));
    }
    files.sort_by_key(|(name, _)| turn(name));
    Ok(Parcel {
        files,
        draft,
        piles: !model.structure.piles.is_empty(),
        roof: roof.map(|f| f.frame),
        model_hash: house.then_some(now),
    })
}

/// The files of `out/` for SikkatuCAD, when they are whole, of the house `now`, of its newest
/// analysis and with the frame `roof` of its roof. A file in a directory of `out/` goes by its
/// name alone: a folder there has no folders in it.
fn release(
    op: &str,
    (model, root): (&Project, &Path),
    now: &Sha256Hex,
    analysis: &Released,
    roof: Option<&Framed>,
) -> Result<Option<Files>, CallError> {
    let out = root.join(OUT);
    let text = fs::read(out.join(MANIFEST)).unwrap_or_default();
    let manifest = parsed(&text);
    let run = match analysis {
        Released::Run(r) => json!(r.analysis.run),
        _ => Value::Null,
    };
    let of_now = manifest["model_hash"] == now.as_str() && manifest["run_id"] == run;
    let design = design_of(root, model);
    if !(of_now && has_roof(&manifest, roof) && has_bars(&manifest, design.as_ref())) {
        return Ok(None);
    }
    let mut files = vec![(MANIFEST.to_string(), text)];
    for f in manifest["files"].as_array().into_iter().flatten() {
        let path = f["path"].as_str().unwrap_or("");
        let name = path.rsplit('/').next().unwrap_or("");
        if !goes(name) || !safe_relative(path) {
            continue;
        }
        if files.iter().any(|(n, _)| n == name) {
            let file = [("file", name.to_string())];
            return Err(op_failed(op, "publish-name", &file));
        }
        let bytes = fs::read(out.join(path)).ok();
        let Some(bytes) = bytes.filter(|b| f["sha256"] == sha256_hex(b).as_str()) else {
            return Ok(None);
        };
        files.push((name.to_string(), bytes));
    }
    // One of schedules alone (`only`, PR 5.5) has no house to look at.
    let house = files.iter().any(|(name, _)| name == MODEL_IFC);
    Ok(house.then_some(files))
}

/// The same files made of the house as it stands.
fn drafted(
    op: &str,
    (model, root): (&Project, &Path),
    now: &Sha256Hex,
    analysis: &Released,
    roof: Option<&Framed>,
) -> Result<Files, CallError> {
    let counted = Counted::of(op, root, model, roof)?;
    let bill = counted.bill(model);
    let rebar = sikkatu_ifc::Rebar::Full;
    let options = dressed(model, (&counted, &bill), roof, rebar);
    let mut made = files_of(op, model, analysis, &counted, &options)?;
    made.left_out.extend(counted.no_bars(rebar));
    made.files.extend(drawings_of(model, &options)?);
    if let Some(late) = loads_late(op, model)? {
        made.files.retain(|f| f.path != MODEL_LOADS);
        made.left_out
            .push(json!({"path": MODEL_LOADS, "code": late.code, "message": late.message}));
    }
    let kept: Vec<_> = made.files.into_iter().filter(|f| goes(&f.path)).collect();
    let manifest = json!({
        "schema": MANIFEST_SCHEMA,
        "draft": true,
        "project": {"uuid": model.meta.uuid, "title": model.meta.title},
        "model_hash": now,
        "run_id": made.run_id,
        "files": kept.iter().map(crate::release::file_entry).collect::<Vec<_>>(),
        "left_out": made.left_out,
    });
    let text = sikkatu_model::to_canonical(&manifest).map_err(internal)?;
    // By their names alone, as those of a release.
    let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_string();
    let files = kept.into_iter().map(|f| (name(&f.path), f.bytes));
    Ok(files
        .chain([(MANIFEST.to_string(), text.into_bytes())])
        .collect())
}

/// What the checks say of loads that are of the house as it was before.
fn loads_late(op: &str, model: &Project) -> Result<Option<Issue>, CallError> {
    let found = verify_in(model, Some(Checks::Struct), Beside::default())
        .map_err(|e| rules_error(op, model, e))?;
    Ok(found.issues.into_iter().find(is_late))
}

/// Whether a finding says so.
pub(crate) fn is_late(i: &Issue) -> bool {
    let of = i.data.as_ref().and_then(|d| d.get("block"));
    i.code == Code::StalePlan && of == Some(&json!("loads"))
}

/// A file of JSON that another program wrote, or nobody: null when it is none.
pub(crate) fn parsed(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or_default()
}

// ---------------------------------------------------------------- sending

/// What came of sending: the names of the files.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Sent {
    pub published: Vec<String>,
    /// Those that were there already.
    pub skipped: Vec<String>,
    /// Those that were sent once and belong to the house no more.
    pub deleted: Vec<String>,
}

/// Makes the folder `folder` hold `parcel`; `there` is what is in it. `about` is what
/// `folder.json` says of the project.
fn send(
    cad: &CadApi,
    folder: &str,
    there: &[CadFile],
    parcel: &Parcel,
    mut about: Value,
) -> Result<Sent, Trouble> {
    let mut sent = Sent::default();
    let of = |name: &str| there.iter().find(|f| short(f) == name);
    let known = match of(FOLDER_FILE) {
        Some(_) => parsed(&cad.get(folder, FOLDER_FILE, FOLDER_MAX)?),
        None => Value::Null,
    };
    let names: Vec<&str> = parcel.files.iter().map(|(n, _)| n.as_str()).collect();
    // Results of the house before are gone before the house that has none comes.
    let before = known["files"].as_array().into_iter().flatten();
    for name in before.filter_map(Value::as_str) {
        if !names.contains(&name) && !is_users(name) && of(name).is_some() {
            cad.delete(folder, name)?;
            sent.deleted.push(name.to_string());
        }
    }
    for (name, bytes) in &parcel.files {
        if of(name).is_some_and(|f| f.sha256 == sha256_hex(bytes).as_str()) {
            sent.skipped.push(name.clone());
        } else {
            cad.put(folder, name, bytes)?;
            sent.published.push(name.clone());
        }
    }
    about["files"] = json!(names);
    // The time alone is no reason to write it anew.
    about["published_at"] = known["published_at"].clone();
    if about != known {
        about["published_at"] = utc_now().as_str().into();
        cad.put(folder, FOLDER_FILE, about.to_string().as_bytes())?;
        sent.published.push(FOLDER_FILE.to_string());
    }
    Ok(sent)
}

/// What `folder.json` says of the project: SikkatuCAD shows the title over the files.
fn about(root: &Path, model: &Project, parcel: &Parcel) -> Value {
    let title = model.meta.title.as_str().to_string();
    let real = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let name = real.file_name().unwrap_or_default().to_string_lossy();
    json!({
        "title": if parcel.draft { words("draft", &[("title", title)]) } else { title },
        "source": "sikkatu",
        "project": name,
        "model_hash": parcel.model_hash,
        "draft": parcel.draft,
    })
}

/// Sends `parcel` of the project `root` to its folder, where `there` is now, and keeps a copy of
/// the model that went.
fn publish(
    op: &str,
    model: &Project,
    root: &Path,
    cad: &CadApi,
    there: &[CadFile],
    parcel: &Parcel,
) -> Result<Result<Sent, Trouble>, CallError> {
    let folder = folder_of(root, model);
    let sent = send(cad, &folder, there, parcel, about(root, model, parcel));
    let house = parcel.file(MODEL_IFC).zip(parcel.file(MANIFEST));
    if let (Ok(_), Some((ifc, manifest))) = (&sent, house) {
        let keep = tools_for(op, root)?.publish_keep.unwrap_or(KEEP);
        keep_copy(root, ifc, manifest, keep.max(1) as usize).map_err(internal)?;
    }
    Ok(sent)
}

/// Puts `ifc` with its manifest into `runs/published/`, the newest of all, and lets go of the
/// oldest: `keep` stay, and those the user has edited.
fn keep_copy(root: &Path, ifc: &[u8], manifest: &[u8], keep: usize) -> io::Result<()> {
    let all = root.join(RUNS).join(PUBLISHED);
    let name = &sha256_hex(ifc).as_str()[..NAMED_BY].to_string();
    let dir = all.join(name);
    if !dir.is_dir() {
        let tmp = all.join(format!(".{name}.tmp"));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp)?;
        for (file, bytes) in [(MODEL_IFC, ifc), (MANIFEST, manifest)] {
            let mut f = fs::File::create(tmp.join(file))?;
            f.write_all(bytes)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &dir)?;
    }
    fs::File::open(&dir)?.set_modified(SystemTime::now())?;
    let edited: Vec<String> = passports(root)
        .filter_map(|p| {
            p["source"]["sha256"]
                .as_str()?
                .get(..NAMED_BY)
                .map(Into::into)
        })
        .collect();
    let mut others: Vec<(SystemTime, PathBuf)> = Vec::new();
    for e in fs::read_dir(&all)?.flatten() {
        let of = e.file_name().to_string_lossy().to_string();
        if of != *name && !edited.contains(&of) {
            others.push((e.metadata()?.modified()?, e.path()));
        }
    }
    others.sort();
    let cut = (others.len() + 1).saturating_sub(keep);
    for (_, old) in &others[..cut.min(others.len())] {
        fs::remove_dir_all(old)?;
    }
    Ok(())
}

/// The manifest of the model with the hash `sha256`, when it went to SikkatuCAD from the project
/// `root` and its copy is kept; else null.
pub fn published(root: &Path, sha256: &str) -> Value {
    let name = sha256.get(..NAMED_BY).filter(|n| fits(n)).unwrap_or("-");
    let file = root.join(RUNS).join(PUBLISHED).join(name).join(MANIFEST);
    parsed(&fs::read(file).unwrap_or_default())
}

// ---------------------------------------------------------------- showing

/// What SikkatuCAD is to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Look {
    /// The house from all sides.
    House,
    /// What lies where: people, floors, snow.
    Loads,
    /// The way of the weight from the roof down to the piles.
    Way,
    /// How much every column carries.
    Columns,
    /// How much every pile carries of what it may.
    Piles,
    /// How much of its strength every part uses.
    Used,
    /// How the slabs and the beams bend.
    Sag,
    /// The bending moments of the beams and the columns.
    Moments,
    /// The bending moments of the slabs.
    Slabs,
    /// The rafters under the covering of the roof: how much of its strength each of them uses.
    Roof,
    /// The sheet of the variants, to choose one and to write remarks.
    Variants,
}

impl Look {
    /// The file it is in.
    pub fn file(self) -> &'static str {
        match self {
            Look::Variants => SHEET_FILE,
            _ => MODEL_IFC,
        }
    }

    /// The files it needs, each with the words for why it is not there.
    fn needs(self) -> Vec<(&'static str, &'static str)> {
        let house = (MODEL_IFC, "no_house");
        match self {
            Look::House | Look::Roof => vec![house],
            Look::Loads | Look::Way | Look::Columns | Look::Piles => {
                vec![house, (MODEL_LOADS, "no_loads")]
            }
            Look::Used | Look::Sag | Look::Moments | Look::Slabs => {
                vec![house, (MODEL_RESULTS, "no_results")]
            }
            Look::Variants => vec![(SHEET_FILE, "no_variants")],
        }
    }

    /// What asks SikkatuCAD for it, in a `view` and in a `show` alike: the fields that belong to
    /// it. `roof` is the frame of the roof, and `storey` the GlobalId of the storey to look at,
    /// for the looks that are drawn storey by storey. A look that adds the loads of `model` up has
    /// the snow once ([`together`]).
    pub fn fields(
        self,
        model: &Project,
        roof: Option<&RoofFrame>,
        storey: Option<&str>,
    ) -> Map<String, Value> {
        let (name, mut of) = match self {
            Look::House | Look::Variants => return Map::new(),
            Look::Roof => return roof.map_or_else(Map::new, |f| rafters(model, f)),
            Look::Loads => ("loads", json!({"mode": "loads"})),
            Look::Way => ("loads", json!({"mode": "way"})),
            Look::Columns => ("loads", json!({"mode": "bear", "kind": "column"})),
            Look::Piles => ("loads", json!({"mode": "bear", "kind": "pile"})),
            Look::Used => ("results", json!({"mode": "used"})),
            Look::Sag => ("results", json!({"mode": "shape"})),
            Look::Moments => ("results", json!({"mode": "bars", "what": "moment"})),
            Look::Slabs => ("results", json!({"mode": "slabs"})),
        };
        if matches!(self, Look::Loads | Look::Moments | Look::Slabs) {
            if let Some(storey) = storey {
                of["storey"] = storey.into();
            }
        }
        if matches!(self, Look::Loads | Look::Way | Look::Columns) {
            if let Some(cases) = together(model) {
                of["cases"] = json!(cases);
            }
        }
        Map::from_iter([(name.to_string(), of)])
    }
}

/// Every member of the frame `f` of the roof of `model` by the GlobalId it is seen by, with its
/// mark ([`sikkatu_ifc::planned_with`]).
fn members<'a>(model: &Project, f: &'a RoofFrame) -> impl Iterator<Item = (String, &'a str)> {
    let uuid = model.meta.uuid.to_string();
    let braces = f.braces.iter().map(|b| b.mark.as_str());
    let members = f.members.iter().map(|m| m.mark.as_str());
    let all = [("member", 0), ("brace", f.members.len())];
    members.chain(braces).enumerate().map(move |(i, mark)| {
        let (what, before) = all[usize::from(i >= f.members.len())];
        let n = (i - before + 1).to_string();
        (guid(&uuid, &[f.roof.as_str(), what, &n]), mark)
    })
}

/// The marks of the members of the frame `f` that have a place of their own in the house.
pub(crate) fn placed(f: &RoofFrame) -> BTreeSet<&str> {
    let braces = f.braces.iter().map(|b| b.mark.as_str());
    let members = f.members.iter().map(|m| m.mark.as_str());
    members.chain(braces).collect()
}

/// The members of the frame `f` in the colours of how much of their strength they use, in
/// percent as on its sheets; the rest of the house is a shadow.
fn rafters(model: &Project, f: &RoofFrame) -> Map<String, Value> {
    let used = |mark: &str| f.parts.iter().find(|p| p.mark == mark).map(|p| p.used);
    let values = members(model, f).filter_map(|(guid, mark)| {
        let percent = (used(mark)? * 1000.0).round() / 10.0;
        Some((guid, json!(percent)))
    });
    let title = sikkatu_docs::rafters::words().column("used");
    let fields = [
        ("color_by", json!("values")),
        ("values", Value::Object(values.collect())),
        ("scale", json!({"title": title, "limit": 100})),
        ("no_value", json!("pale")),
    ];
    fields
        .map(|(name, of)| (name.to_string(), of))
        .into_iter()
        .collect()
}

/// The cases of the loads of `model` that are there together: without those that stand in place
/// of another, the same snow lying otherwise. None when all of them are.
pub(crate) fn together(model: &Project) -> Option<Vec<&LcId>> {
    let all = &model.loads.cases;
    let own = all.iter().filter(|c| c.instead_of.is_none());
    let own: Vec<&LcId> = own.map(|c| &c.id).collect();
    (own.len() < all.len()).then_some(own)
}

/// What was done about a note of the user: it stands under the note, and the note is closed.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteAnswer {
    /// The note, as `edits.fetch` gives it.
    pub note: String,
    /// What was done, in the language of the user.
    pub text: String,
}

/// `out.publish {show?, sheet?, ids?, storey?, answers?}`.
#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublishArgs {
    /// What SikkatuCAD is to show at once; without it the files are only sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<Look>,
    /// A sheet of drawings to open there instead, by its number (`R-03`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The elements to point at, by their ids (`col-3`), the members of the roof by their marks
    /// (`RA1`); the others grow pale.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// The storey that `loads`, `moments` and `slabs` are shown of, by its id (`lvl-2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storey: Option<String>,
    /// The notes of the user that are done with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<NoteAnswer>,
}

impl Args for PublishArgs {
    fn check(&self) -> Result<(), ArgsError> {
        for (path, n, most) in [
            ("/ids", self.ids.len(), IDS_MAX),
            ("/answers", self.answers.len(), ANSWERS_MAX),
        ] {
            if n > most {
                return Err(ArgsError::new(path, "arg-too-long"));
            }
        }
        Ok(())
    }
}

/// What the element `id` of `model` is called where it is seen, its GlobalId; none for one that
/// is not there. A roof is its slopes: it has no body of its own. The mark of a member of the
/// frame `roof` is that of all that are cut alike.
pub(crate) fn seen_as(model: &Project, roof: Option<&RoofFrame>, id: &str) -> Vec<String> {
    let uuid = model.meta.uuid.as_str();
    if let Some(r) = model.arch.roofs.iter().find(|r| r.id.as_str() == id) {
        let slope = |n: usize| guid(uuid, &[id, "plane", &n.to_string()]);
        return (1..=r.planes.len()).map(slope).collect();
    }
    let elements = planned(model).into_iter();
    let elements = elements.filter(|p| p.id.as_deref() == Some(id));
    let members = roof.into_iter().flat_map(|f| members(model, f));
    let alike = members.filter(|(_, mark)| *mark == id);
    elements
        .map(|p| p.guid)
        .chain(alike.map(|(guid, _)| guid))
        .collect()
}

/// The ids of the elements of `model` by the GlobalIds they are seen by ([`seen_as`]), and the
/// marks of the members of the frame `roof`.
pub(crate) fn ids_seen(model: &Project, roof: Option<&RoofFrame>) -> BTreeMap<String, String> {
    let of = planned(model).into_iter();
    let mut all: BTreeMap<String, String> = of.filter_map(|p| Some((p.guid, p.id?))).collect();
    for r in &model.arch.roofs {
        let slopes = seen_as(model, None, r.id.as_str()).into_iter();
        all.extend(slopes.map(|slope| (slope, r.id.to_string())));
    }
    let members = roof.into_iter().flat_map(|f| members(model, f));
    all.extend(members.map(|(guid, mark)| (guid, mark.to_string())));
    all
}

/// What stands in the way of the frame of the roof: its covering.
pub(crate) fn covering(model: &Project) -> Vec<String> {
    let roofs = model.arch.roofs.iter();
    roofs
        .flat_map(|r| seen_as(model, None, r.id.as_str()))
        .collect()
}

/// The request to SikkatuCAD that shows `look` of the house `model`, which `parcel` has, in the
/// folder of the project `root`.
fn show_request(
    op: &str,
    a: &PublishArgs,
    look: Look,
    model: &Project,
    parcel: &Parcel,
    folder: &str,
) -> Result<Value, CallError> {
    let roof = parcel.roof.as_ref();
    let seen = |id: &String| match seen_as(model, roof, id) {
        all if all.is_empty() => Err(op_failed(op, "id-unknown", &[("id", id.clone())])),
        all => Ok(all),
    };
    parcel
        .has(look)
        .map_err(|why| op_failed(op, "publish-no-look", &[("why", why)]))?;
    let mut request = Map::new();
    request.insert("op".into(), "show".into());
    request.insert("file".into(), format!("{folder}/{}", look.file()).into());
    let ids: Vec<Vec<String>> = a.ids.iter().map(seen).collect::<Result<_, _>>()?;
    let ids = ids.concat();
    if let Some(first) = ids.first() {
        request.insert("select".into(), first.clone().into());
        if ids.len() > 1 {
            request.insert("highlight".into(), json!(ids));
        }
    }
    let storey = a.storey.as_ref().map(seen).transpose()?;
    let storey = storey.as_ref().map(|s| s[0].as_str());
    request.extend(look.fields(model, roof, storey));
    if look == Look::Roof {
        // Here the covering is taken off by naming what stays.
        let covering = covering(model);
        let unseen = ["IFCSPACE", "IFCPILE", "IFCOPENINGELEMENT"];
        // Without the bars in the concrete.
        let house = IfcOptions {
            rafters: roof.cloned(),
            ground_mm: 1,
            ..IfcOptions::default()
        };
        let all = planned_with(model, &house).into_iter();
        let stays = all.filter(|p| !unseen.contains(&p.class) && !covering.contains(&p.guid));
        request.insert("isolate".into(), stays.map(|p| p.guid).collect());
    }
    Ok(request.into())
}

/// The request that opens the sheet with the number `number` there.
fn sheet_request(
    op: &str,
    number: &str,
    parcel: &Parcel,
    folder: &str,
) -> Result<Value, CallError> {
    let none = || {
        let why = words("no_sheet", &[("sheet", number.to_string())]);
        op_failed(op, "publish-no-look", &[("why", why)])
    };
    let name = parcel.sheet(number).ok_or_else(none)?;
    Ok(json!({"op": "show", "file": format!("{folder}/{name}")}))
}

/// What came of an exchange: what is told of it, and what SikkatuCAD would be asked once more
/// when it was out of sight.
struct Went {
    told: Value,
    show: Option<Value>,
}

/// Sends the house `model` of the project `root` as it stands, answers the notes that `a` names,
/// and has it shown when `a` says so.
fn go(
    op: &str,
    model: &Project,
    root: &Path,
    cad: &CadApi,
    a: &PublishArgs,
    try_only: bool,
) -> Result<Went, CallError> {
    let folder = folder_of(root, model);
    let there = match try_only {
        true => Ok(Vec::new()),
        false => cad.files(&folder),
    };
    let there = match there {
        Ok(there) => there,
        // Whoever does not answer now has nothing made for him.
        Err(t) => {
            let mut told = json!(Sent::default());
            told["folder"] = folder.into();
            told["findings"] = json!([unreachable(cad, &t)]);
            return Ok(Went { told, show: None });
        }
    };
    let parcel = parcel(op, model, root)?;
    let show = match (&a.sheet, a.show) {
        (Some(number), _) => Some(sheet_request(op, number, &parcel, &folder)?),
        (None, Some(look)) => Some(show_request(op, a, look, model, &parcel, &folder)?),
        (None, None) => None,
    };
    let mut told = json!({"folder": folder, "draft": parcel.draft});
    if try_only {
        told["files"] = parcel.files.iter().map(|(n, _)| n.as_str()).collect();
        return Ok(Went { told, show: None });
    }
    let sent = publish(op, model, root, cad, &there, &parcel)?;
    let files = json!(sent.clone().unwrap_or_default());
    for (name, value) in files.as_object().into_iter().flatten() {
        told[name] = value.clone();
    }
    let then = || -> Result<(), Trouble> {
        sent?;
        for one in &a.answers {
            crate::edits::answer(cad, root, &folder, &one.note, &one.text)?;
        }
        if !a.answers.is_empty() {
            told["answered"] = a.answers.len().into();
        }
        if let Some(request) = &show {
            shown(&mut told, cad.call(request)?["shown"] == true);
        }
        Ok(())
    };
    let trouble = then().err();
    told["findings"] = trouble.iter().map(|t| json!(unreachable(cad, t))).collect();
    let waits = told["shown"] == false;
    Ok(Went {
        told,
        show: show.filter(|_| waits),
    })
}

/// SikkatuCAD opens nothing while it is out of sight: it marks the house in its Inbox.
fn shown(told: &mut Value, now: bool) {
    told["shown"] = now.into();
    if now {
        told.as_object_mut().and_then(|t| t.remove("how"));
    } else {
        told["how"] = words("waits", &[]).into();
    }
}

/// `out.publish`: the house as it stands goes to SikkatuCAD, and is shown when that is asked
/// for.
fn out_publish(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    const OP: &str = "out.publish";
    let a: PublishArgs = typed(args)?;
    if ctx.replay {
        return Ok(json!({}));
    }
    let Some(cad) = cad_of(OP, ctx.root, ctx.cad)? else {
        return Ok(not_linked());
    };
    Ok(go(OP, model, ctx.root, &cad, &a, ctx.dry_run)?.told)
}

/// The same for a screen, and for the server that keeps SikkatuCAD at one with the project: the
/// project does not change by it, so no line of the journal tells of it. `link` is the file of
/// this machine. When SikkatuCAD is closed or out of sight it is asked again until `until`: the
/// user may be on his way there.
pub fn present(
    root: &Path,
    link: Option<&Path>,
    a: &PublishArgs,
    until: Instant,
) -> Result<Value, CallError> {
    const OP: &str = "out.publish";
    let model = model_of(root)?;
    let _lang = Scope::enter(of_project(&model));
    let Some(cad) = cad_of(OP, root, link)? else {
        return Ok(not_linked());
    };
    // Nobody is to wait for the project while SikkatuCAD is only waited for: the user may just be
    // opening it.
    loop {
        match cad.version() {
            Ok(_) => break,
            Err(Trouble::Away) if Instant::now() < until => sleep(AGAIN),
            Err(t) => return Ok(json!({"findings": [unreachable(&cad, &t)]})),
        }
    }
    let held = lock_project(root, LockMode::Exclusive)?;
    let model = model_of(root)?;
    let Went { mut told, show } = go(OP, &model, root, &cad, a, false)?;
    drop(held);
    if let Some(request) = show {
        while told["shown"] == false && Instant::now() < until {
            sleep(AGAIN);
            match cad.call(&request) {
                Ok(v) => shown(&mut told, v["shown"] == true),
                Err(t) => {
                    told["findings"] = json!([unreachable(&cad, &t)]);
                    break;
                }
            }
        }
    }
    Ok(told)
}

/// The operation of this module.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: "out.publish",
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 6,
        kind: Kind::Write(out_publish),
        args: parse_args::<PublishArgs>,
        schema: schema_of::<PublishArgs>,
        prepare: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_goes_after_what_is_read_beside_it() {
        let mut names = [
            MODEL_IFC,
            "a1.dxf",
            MODEL_RESULTS,
            SHEET_FILE,
            MANIFEST,
            MODEL_LOADS,
        ];
        names.sort_by_key(|n| turn(n));
        assert_eq!(names[5], MODEL_IFC);
        assert!(names[..3].iter().all(|n| n.ends_with(".json")));
        assert!(goes("A1.DXF") && !goes("model.kml") && !goes("report.pdf") && !goes("x.json"));
    }

    #[test]
    fn piles_are_shown_once_there_are_any() {
        let file = |name: &str| (name.to_string(), Vec::new());
        let mut parcel = Parcel {
            files: vec![file(MODEL_LOADS), file(MODEL_IFC)],
            draft: true,
            piles: false,
            roof: None,
            model_hash: None,
        };
        assert_eq!(parcel.has(Look::Way), Ok(()));
        assert_eq!(parcel.has(Look::Piles), Err(words("no_piles", &[])));
        parcel.piles = true;
        assert_eq!(parcel.has(Look::Piles), Ok(()));
        assert_eq!(parcel.has(Look::Used), Err(words("no_results", &[])));
        assert_eq!(parcel.has(Look::Roof), Err(words("no_roof", &[])));
    }

    #[test]
    fn a_sheet_is_found_by_its_number() {
        let file = |name: &str| (name.to_string(), Vec::new());
        let parcel = Parcel {
            files: ["R-01_notes.dxf", "R-10_joints-4.dxf", MODEL_IFC]
                .map(file)
                .into(),
            draft: true,
            piles: false,
            roof: None,
            model_hash: None,
        };
        assert_eq!(parcel.sheet("R-10"), Some("R-10_joints-4.dxf"));
        assert_eq!(parcel.sheet("R-1"), None);
        let opens = sheet_request("out.publish", "R-01", &parcel, "p-1").unwrap();
        assert_eq!(opens, json!({"op": "show", "file": "p-1/R-01_notes.dxf"}));
        let none = sheet_request("out.publish", "R-02", &parcel, "p-1").unwrap_err();
        assert!(none.message.contains("R-02"), "{none:?}");
    }

    #[test]
    fn publish_keeps_last() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let name = |i: u8| sha256_hex(&[i]).as_str()[..NAMED_BY].to_string();
        let keep = |i: u8| {
            keep_copy(root, &[i], b"{}", KEEP as usize).unwrap();
            // Two copies made within a tick of the clock of the disk have one time.
            std::thread::sleep(std::time::Duration::from_millis(15));
        };
        let left = || -> Vec<u8> {
            let there = |i: &u8| root.join("runs/published").join(name(*i)).is_dir();
            (1..=9).filter(there).collect()
        };
        (1..=6).for_each(keep);
        assert_eq!(left(), [2, 3, 4, 5, 6]);
        // The same model again is the newest one, and the one that was edited stays.
        keep(2);
        fs::create_dir_all(root.join("edited")).unwrap();
        let passport = json!({"source": {"sha256": sha256_hex(&[4])}});
        fs::write(root.join("edited/model.json"), passport.to_string()).unwrap();
        (7..=9).for_each(keep);
        assert_eq!(left(), [2, 4, 6, 7, 8, 9]);
        assert!(published(root, sha256_hex(&[9]).as_str()).is_object());
        assert!(published(root, sha256_hex(&[1]).as_str()).is_null());
        assert!(published(root, "../../../..").is_null());
    }

    #[test]
    fn the_link_is_for_its_owner_alone() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let link = d.path().join("home/.sikkatu/cad.json");
        write_link(&link, 8765, "abc").unwrap();
        write_link(&link, 9000, "def").unwrap();
        let mode = |m| fs::set_permissions(&link, fs::Permissions::from_mode(m)).unwrap();
        let now = fs::metadata(&link).unwrap().permissions().mode();
        assert_eq!(now & 0o777, 0o600);
        assert!(CadLink::read(&link).is_some_and(|l| l.port == 9000));
        mode(0o644);
        assert!(CadLink::read(&link).is_none());
        mode(0o600);
        fs::write(&link, r#"{"port": 8765}"#).unwrap();
        assert!(CadLink::read(&link).is_none());
    }
}
