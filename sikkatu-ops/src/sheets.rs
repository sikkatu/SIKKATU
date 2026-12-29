// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sheets of drawings of a project for a screen beside the conversation (PR 6.9): which there
//! are ([`Sheets::of`]), and one of them as a picture ([`picture`]). On paper they come from the
//! core of SikkatuCAD ([`crate::solid::Solids::print`]).
//!
//! They are those of the release. Until it has the frame of the roof as it stands (`roof.run`,
//! PR 5.7), they are those of the run of that. When the house has changed since, there may be
//! none of the house as it stands: then the ones before are shown, and it is said.
//!
//! A sheet is a DXF with a title block of ours ([`sikkatu_docs::on_screen`]); another file is
//! none.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use sikkatu_docs::on_screen::{Head, Sheet as Read, Word};
use sikkatu_model::{sha256_hex, Project};
use sikkatu_verify::cad::has_letter;

use crate::call::CallError;
use crate::design::Designed;
use crate::exchange::parsed;
use crate::lang::{of_project, Scope};
use crate::ops::safe_relative;
use crate::rafters::{roof_of, Framed, SCHEDULE};
use crate::release::{MANIFEST, OUT};
use crate::runs::RUNS;
use crate::screen::model_of;
use crate::solid::can;

/// A sheet of drawings.
#[derive(Clone, Debug, Serialize)]
pub struct Sheet {
    /// Where it is: in `out/`, or in the project when it begins with `runs/`.
    pub path: String,
    #[serde(flatten)]
    pub head: Head,
    /// Every word on it.
    #[serde(skip)]
    words: BTreeSet<String>,
    /// What its paper is called: `A3`.
    pub format: &'static str,
    /// The size of its paper, mm, and how many times as small the house is on it.
    #[serde(skip)]
    pub paper: ([f64; 2], f64),
}

/// The sheets of a house by their numbers.
#[derive(Clone, Debug, Serialize)]
pub struct Sheets {
    /// Whether they are of the house as it stands.
    pub fresh: bool,
    /// Whether this program can put them on paper ([`crate::solid::Solids::print`]).
    pub prints: bool,
    #[serde(rename = "of")]
    pub all: Vec<Sheet>,
}

/// The file of the sheet `path` of the project `root`.
pub fn file_of(root: &Path, path: &str) -> PathBuf {
    match path.split('/').next() {
        Some(RUNS) => root.join(path),
        _ => root.join(OUT).join(path),
    }
}

/// Whether the release of `manifest` has the frame of the roof `roof`, when that is the one of the
/// roof as it stands: a release that was made before it has not.
pub(crate) fn has_roof(manifest: &Value, roof: Option<&Framed>) -> bool {
    let Some(f) = roof.filter(|f| f.fresh) else {
        return true;
    };
    if manifest["runs"]["roof"] == f.run.as_str() {
        return true;
    }
    // One from before PR 5.5 does not name the run.
    let schedule = sha256_hex(sikkatu_docs::rafters::csv(&f.frame).as_bytes());
    let mut files = manifest["files"].as_array().into_iter().flatten();
    files.any(|of| {
        let path = of["path"].as_str().unwrap_or("");
        path.ends_with(SCHEDULE) && of["sha256"] == schedule.as_str()
    })
}

/// Whether the schedules and the model in the release of `manifest`, when these are of the bars of a
/// design, are of `design`, that of the house as it stands: bars that were chosen since then are
/// not in them (PR 5.5).
pub(crate) fn has_bars(manifest: &Value, design: Option<&Designed>) -> bool {
    let now = design.filter(|d| d.fresh).map(|d| d.run.as_str());
    let own = &manifest["runs"]["design"];
    (manifest["quantities"].is_null() && own.is_null()) || own.as_str() == now
}

impl Sheet {
    /// What is on it by the name of its file, `R-07_joints-1.dxf`: `joints`.
    fn kind(&self) -> &str {
        let name = self.path.split_once('_').map_or("", |(_, name)| name);
        name.split(['-', '.']).next().unwrap_or("")
    }
}

impl Sheets {
    /// Those of the project `root` with the model `model` and the frame `roof` of its roof; none
    /// while it has no sheets.
    pub fn of(root: &Path, model: &Project, roof: Option<&Framed>) -> Option<Sheets> {
        let manifest = parsed(&fs::read(root.join(OUT).join(MANIFEST)).unwrap_or_default());
        let read = |paths: Vec<String>| -> Vec<Sheet> {
            let all = paths.into_iter().filter_map(|path| {
                let bytes = fs::read(file_of(root, &path)).ok()?;
                let text = String::from_utf8_lossy(&bytes);
                let read = Read::read(&text)?;
                Some(Sheet {
                    path,
                    head: read.head().clone(),
                    words: read.words(),
                    format: read.format(),
                    paper: read.paper(),
                })
            });
            let mut all: Vec<Sheet> = all.collect();
            all.sort_by(|a, b| a.head.number.cmp(&b.head.number));
            all
        };
        let of_release = || {
            let files = manifest["files"].as_array().into_iter().flatten();
            let paths = files.filter_map(|f| f["path"].as_str());
            let sheets = paths.filter(|p| p.ends_with(".dxf") && safe_relative(p));
            read(sheets.map(Into::into).collect())
        };
        let of_run = || {
            let run = roof
                .map(|f| format!("{RUNS}/{}", f.run))
                .unwrap_or_default();
            let files = fs::read_dir(root.join(&run)).into_iter().flatten();
            let names = files.filter_map(|e| e.ok()?.file_name().into_string().ok());
            let sheets = names.filter(|n| n.ends_with(".dxf"));
            read(sheets.map(|n| format!("{run}/{n}")).collect())
        };
        let now = model.model_hash().ok()?;
        let whole = manifest["model_hash"] == now.as_str() && has_roof(&manifest, roof);
        let mut first = if whole { of_release() } else { Vec::new() };
        // A release of schedules alone has no sheets.
        if first.is_empty() && roof.is_some_and(|f| f.fresh) {
            first = of_run();
        }
        let fresh = !first.is_empty();
        let ways: [&dyn Fn() -> Vec<Sheet>; 2] = [&of_release, &of_run];
        let before = || ways.into_iter().map(|all| all()).find(|a| !a.is_empty());
        let all = Some(first).filter(|a| !a.is_empty()).or_else(before)?;
        let words = all.iter().flat_map(|s| &s.words);
        let letters: BTreeSet<char> = words.flat_map(|w| w.chars()).collect();
        let prints = can() && letters.into_iter().all(has_letter);
        Some(Sheets { fresh, prints, all })
    }

    /// The sheet with the number `number`.
    pub fn numbered(&self, number: &str) -> Option<&Sheet> {
        self.all.iter().find(|s| s.head.number == number)
    }

    /// The numbers of those to look at for the member `mark` of the roof: how it is cut, or, of
    /// one that is bought as it is, how many there are; then where it stands.
    pub fn of_part(&self, mark: &str) -> Vec<&str> {
        let on = |kinds: &[&str]| -> Vec<&str> {
            let all = self.all.iter().filter(|s| kinds.contains(&s.kind()));
            let named = all.filter(|s| s.words.contains(mark));
            named.map(|s| s.head.number.as_str()).collect()
        };
        let (cut, stands) = (on(&["parts"]), on(&["plates", "rafters"]));
        let first = if cut.is_empty() {
            on(&["schedule"])
        } else {
            cut
        };
        first
            .into_iter()
            .chain(stands.into_iter().take(1))
            .collect()
    }
}

/// The sheet `path` of the project `root` as SVG; none when it has no such sheet.
pub fn picture(root: &Path, path: &str) -> Result<Option<String>, CallError> {
    let model = model_of(root)?;
    let _lang = Scope::enter(of_project(&model));
    let roof = roof_of(root, &model);
    let sheets = Sheets::of(root, &model, roof.as_ref());
    let sheets = sheets.filter(|s| s.all.iter().any(|s| s.path == path));
    let Some((sheets, bytes)) = sheets.zip(fs::read(file_of(root, path)).ok()) else {
        return Ok(None);
    };
    // Of a frame that is there no more nobody knows the members.
    let frame = roof.filter(|f| f.fresh && sheets.fresh).map(|f| f.frame);
    let known = |word: &str| {
        let parts = frame.iter().flat_map(|f| &f.parts);
        match sheets.numbered(word) {
            Some(_) => Some(Word::Sheet),
            None => parts
                .into_iter()
                .any(|p| p.mark == word)
                .then_some(Word::Part),
        }
    };
    let text = String::from_utf8_lossy(&bytes);
    Ok(Read::read(&text).map(|sheet| sheet.picture(&known)))
}
