// SPDX-License-Identifier: AGPL-3.0-or-later
//! The release directory `out/`: written whole into `out.tmp/` and swapped in through
//! `out.old/`, so a crash never leaves a half-written `out/` (PRoot may not support the
//! exchange of two directories, so the swap is two renames). The next `export.all`
//! cleans up after a crash: it removes `out.tmp/`, puts `out.old/` back when `out/` is
//! missing and removes it when `out/` is there. `edited/` and every other directory of
//! the project are left alone.
//!
//! `manifest.json` is the last file of the release and does not list itself; its keys are
//! sorted and it has no time but `generated_from`, the time of the model.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{sha256_hex, Project};

use crate::util::{crash, failpoint, sync_dir};

pub const OUT: &str = "out";
pub const OUT_TMP: &str = "out.tmp";
pub const OUT_OLD: &str = "out.old";
pub const MANIFEST: &str = "manifest.json";
/// The version of the format of `manifest.json`.
pub const MANIFEST_SCHEMA: u64 = 1;

/// One file of a release: its path in `out/`, the phase that brings it and its bytes.
pub struct ReleaseFile {
    pub path: String,
    pub phase: u64,
    pub bytes: Vec<u8>,
}

/// What a crash in the middle of a swap left behind, put right.
pub fn recover(root: &Path) -> io::Result<()> {
    let (out, tmp, old) = (root.join(OUT), root.join(OUT_TMP), root.join(OUT_OLD));
    if tmp.exists() {
        fs::remove_dir_all(&tmp)?;
    }
    if old.exists() {
        if out.exists() {
            fs::remove_dir_all(&old)?;
        } else {
            fs::rename(&old, &out)?;
        }
    }
    sync_dir(root)
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Writes `files` and then `manifest` into `out.tmp/` and swaps it in for `out/`.
/// The crash point `during-out-swap` ends the process between the two renames.
pub fn publish(root: &Path, files: &[ReleaseFile], manifest: &Value) -> io::Result<()> {
    stage(root, files)?;
    swap_in(root, manifest)
}

/// Puts right what a crash left and writes `files` into a new `out.tmp/`, whose path is
/// the answer: the release is checked there before [`swap_in`] or [`discard`].
pub fn stage(root: &Path, files: &[ReleaseFile]) -> io::Result<PathBuf> {
    recover(root)?;
    let tmp = root.join(OUT_TMP);
    fs::create_dir(&tmp)?;
    for f in files {
        let path = tmp.join(&f.path);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        write_synced(&path, &f.bytes)?;
    }
    Ok(tmp)
}

/// Removes a staged `out.tmp/` that is not to be released; `out/` stays as it was.
pub fn discard(root: &Path) -> io::Result<()> {
    let tmp = root.join(OUT_TMP);
    if tmp.exists() {
        fs::remove_dir_all(&tmp)?;
    }
    sync_dir(root)
}

/// Writes `manifest` as the last file of the staged `out.tmp/` and swaps it in for
/// `out/`.
pub fn swap_in(root: &Path, manifest: &Value) -> io::Result<()> {
    let (out, tmp, old) = (root.join(OUT), root.join(OUT_TMP), root.join(OUT_OLD));
    let text = sikkatu_model::to_canonical(manifest).map_err(io::Error::other)?;
    write_synced(&tmp.join(MANIFEST), text.as_bytes())?;
    sync_dir(&tmp)?;
    if out.exists() {
        fs::rename(&out, &old)?;
        sync_dir(root)?;
    }
    if failpoint("during-out-swap") {
        crash();
    }
    fs::rename(&tmp, &out)?;
    sync_dir(root)?;
    if old.exists() {
        fs::remove_dir_all(&old)?;
    }
    Ok(())
}

/// The entry of a file in `files` of the manifest.
pub fn file_entry(f: &ReleaseFile) -> Value {
    json!({
        "path": f.path,
        "bytes": f.bytes.len(),
        "sha256": sha256_hex(&f.bytes),
        "phase": f.phase,
    })
}

/// What the manifest says of the release besides its files and counts.
pub struct ManifestParts<'a> {
    pub model: &'a Project,
    pub rules_hash: &'a str,
    /// The summary of `verify.all` at the time of the release.
    pub verify: Value,
    pub files: &'a [ReleaseFile],
    pub counts: Value,
    pub options: Value,
    /// The analysis the files are made from, and the program that made it: `null` in a release
    /// without them (PR 4.6).
    pub run_id: Value,
    pub solver: Value,
    /// The runs the bars and the frame of the roof in it are of, `design` and `roof` (PR 5.5).
    pub runs: Value,
    /// Files that are not in the release though the project has something to make them from,
    /// each with the code and the words of the reason (PR 4.6).
    pub left_out: Vec<Value>,
    /// What the house is made of, in a release with its schedules (PR 5.5): the check of the
    /// release holds the schedules and the model against these numbers.
    pub quantities: Option<Value>,
}

/// `manifest.json`. `llm` arrives with the report. The norm package is named with the edition and
/// the hash of its data (PR 4.1).
pub fn manifest(m: ManifestParts) -> Value {
    let p = m.model;
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str());
    let mut out = json!({
        "schema": MANIFEST_SCHEMA,
        "project": {"uuid": p.meta.uuid.as_str(), "title": p.meta.title.as_str()},
        "generated_from": p.meta.updated_at.as_str(),
        "model_hash": p.model_hash().map(|h| h.as_str().to_string()).unwrap_or_default(),
        "rules_hash": m.rules_hash,
        "run_id": m.run_id,
        "runs": m.runs,
        "engine": {
            "version": env!("CARGO_PKG_VERSION"),
            "commit": option_env!("SIKKATU_COMMIT"),
        },
        "solver": m.solver,
        "norm_package": {
            "id": p.meta.norm_package,
            "edition": norms.map(|n| n.edition()),
            "hash": norms.map(|n| n.hash().as_str()),
        },
        "options": m.options,
        "files": m.files.iter().map(file_entry).collect::<Vec<_>>(),
        "left_out": m.left_out,
        "counts": m.counts,
        "verify": m.verify,
    });
    if let Some(q) = m.quantities {
        out["quantities"] = q;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<ReleaseFile> {
        vec![ReleaseFile {
            path: "model.ifc".into(),
            phase: 2,
            bytes: b"ISO-10303-21;".to_vec(),
        }]
    }

    #[test]
    fn a_swap_leaves_one_out_and_nothing_else() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        fs::create_dir_all(root.join("edited")).unwrap();
        fs::write(root.join("edited/model.ifc"), b"mine").unwrap();
        publish(root, &files(), &json!({"n": 1})).unwrap();
        publish(root, &files(), &json!({"n": 2})).unwrap();
        let mut names: Vec<String> = fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        assert_eq!(names, ["edited", "out"]);
        assert_eq!(fs::read(root.join("edited/model.ifc")).unwrap(), b"mine");
        assert_eq!(
            fs::read_to_string(root.join("out/manifest.json")).unwrap(),
            "{\n  \"n\": 2\n}\n"
        );
    }

    #[test]
    fn recovery_puts_back_what_a_crash_left() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        // Crash after the first rename: out.old/ without out/, a full out.tmp/.
        fs::create_dir_all(root.join(OUT_OLD)).unwrap();
        fs::write(root.join("out.old/manifest.json"), b"old").unwrap();
        fs::create_dir_all(root.join(OUT_TMP)).unwrap();
        fs::write(root.join("out.tmp/manifest.json"), b"new").unwrap();
        recover(root).unwrap();
        assert_eq!(fs::read(root.join("out/manifest.json")).unwrap(), b"old");
        assert!(!root.join(OUT_OLD).exists() && !root.join(OUT_TMP).exists());
        // Crash after the second rename: both out/ and out.old/.
        fs::create_dir_all(root.join(OUT_OLD)).unwrap();
        recover(root).unwrap();
        assert_eq!(fs::read(root.join("out/manifest.json")).unwrap(), b"old");
        assert!(!root.join(OUT_OLD).exists());
    }
}
