// SPDX-License-Identifier: AGPL-3.0-or-later
//! The licences of what the program is made of (PR 6.9). Who gives a program away gives the
//! texts of the licences with it: those of every crate it is built from, as they came with
//! the crate, each text once with the crates it is of. The package of Operit has them beside
//! the program (`cargo xtask operit-pkg --program FILE`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// How the names of such files begin.
const NAMES: [&str; 6] = [
    "COPYING",
    "COPYRIGHT",
    "LICENCE",
    "LICENSE",
    "NOTICE",
    "UNLICENSE",
];

/// What is in the folder `dir`, by its name.
fn inside(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten();
    let mut all: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
    all.sort();
    all
}

/// The files with licences in the folder of a crate. Of the crates of openbim-ifc we take the
/// open licence, not the one that is sold.
fn files(dir: &Path) -> Vec<PathBuf> {
    let named = |p: &PathBuf| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        NAMES.iter().any(|n| name.to_uppercase().starts_with(n))
    };
    let mut out = Vec::new();
    for path in inside(dir).into_iter().filter(named) {
        if path.is_dir() {
            out.extend(files(&path));
        } else if !path.to_string_lossy().contains("Commercial") {
            out.push(path);
        }
    }
    out
}

/// The same of a crate whose folder is `dir`. One that came with the rest of its repository, as
/// the core of SikkatuCAD (PR 6.10), has its licence over its folder, and those of the letters it
/// draws with in one of the folders inside.
fn files_of(dir: &Path) -> Vec<PathBuf> {
    let mut out = files(dir);
    if out.is_empty() {
        // Cargo marks the folder that it has put there.
        let whole = |d: &Path| d.join(".cargo-ok").exists();
        let end = dir.ancestors().position(whole).unwrap_or(0);
        let over = dir.ancestors().take(end + 1).map(files);
        out = over.into_iter().find(|f| !f.is_empty()).unwrap_or_default();
        for folder in inside(dir).iter().filter(|p| p.is_dir()) {
            out.extend(files(folder));
        }
    }
    out
}

/// What cargo says to `args` in this workspace.
fn cargo(args: &[&str]) -> Result<String, String> {
    let done = Command::new(env!("CARGO"))
        .args(args)
        .arg("--locked")
        .current_dir(crate::workspace_root())
        .output()
        .map_err(|e| format!("cargo {}: {e}", args[0]))?;
    if !done.status.success() {
        return Err(String::from_utf8_lossy(&done.stderr).into_owned());
    }
    String::from_utf8(done.stdout).map_err(|e| e.to_string())
}

/// The crates of others that `sikkatu` with the `features` is built from for the target `triple`.
fn crates(triple: &str, features: &[&str]) -> Result<Vec<Value>, String> {
    let of: Vec<String> = features
        .iter()
        .map(|f| format!("sikkatu-cli/{f}"))
        .collect();
    let of = of.join(",");
    // The tree has what is built, each as `name v1.2.3`; the metadata also what might be.
    let tree = [
        "tree",
        "--package",
        "sikkatu-cli",
        "--features",
        &of,
        "--target",
        triple,
    ];
    let normal = ["--edges", "normal", "--prefix", "none", "--format", "{p}"];
    let tree = cargo(&[&tree[..], &normal[..]].concat())?;
    let built: BTreeSet<(&str, &str)> = tree
        .lines()
        .filter_map(|l| {
            let mut words = l.split(' ');
            Some((words.next()?, words.next()?.strip_prefix('v')?))
        })
        .collect();
    let all = ["metadata", "--format-version", "1", "--features", &of];
    let all = cargo(&[&all[..], &["--filter-platform", triple]].concat())?;
    let all: Value = serde_json::from_str(&all).map_err(|e| e.to_string())?;
    let word = |p: &Value, name: &str| p[name].as_str().unwrap_or("").to_string();
    let ours = |p: &&Value| {
        let (name, version) = (word(p, "name"), word(p, "version"));
        !p["source"].is_null() && built.contains(&(name.as_str(), version.as_str()))
    };
    let packages = all["packages"].as_array().into_iter().flatten();
    Ok(packages.filter(ours).cloned().collect())
}

/// The licences of the crates in `sikkatu` with the `features` for the target `triple`, as one
/// text.
pub fn licences(triple: &str, features: &[&str]) -> Result<String, String> {
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut lines = Vec::new();
    for p in crates(triple, features)? {
        let word = |name: &str| p[name].as_str().unwrap_or("");
        let name = format!("{} {}", word("name"), word("version"));
        // Where its sources are; of one that came out of a repository, the commit too.
        let from = match word("repository") {
            "" => word("source").trim_start_matches("git+"),
            from => from,
        };
        lines.push(format!("{name}: {} {from}", word("license")));
        let dir = Path::new(word("manifest_path"));
        for path in files_of(dir.parent().unwrap_or(dir)) {
            let text = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let text = String::from_utf8_lossy(&text).trim().to_string();
            let of = texts.entry(text).or_default();
            if !of.contains(&name) {
                of.push(name.clone());
            }
        }
    }
    lines.sort();
    let mut out = String::from("The program sikkatu is built from these crates as well:\n\n");
    out.push_str(&lines.join("\n"));
    let mut texts: Vec<(Vec<String>, String)> = texts.into_iter().map(|(t, of)| (of, t)).collect();
    texts.sort();
    for (of, text) in texts {
        out.push_str(&format!(
            "\n\n{}\n{}\n\n{text}",
            "=".repeat(80),
            of.join(", ")
        ));
    }
    out.push('\n');
    Ok(out)
}
