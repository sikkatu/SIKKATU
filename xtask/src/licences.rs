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

/// The files with licences in the folder of a crate. Of the crates of openbim-ifc we take the
/// open licence, not the one that is sold.
fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut all: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
    all.sort();
    let named = |p: &PathBuf| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        NAMES.iter().any(|n| name.to_uppercase().starts_with(n))
    };
    let mut out = Vec::new();
    for path in all.into_iter().filter(named) {
        if path.is_dir() {
            out.extend(files(&path));
        } else if !path.to_string_lossy().contains("Commercial") {
            out.push(path);
        }
    }
    out
}

/// The crates of others that `sikkatu` is built from for the target `triple`.
fn crates(triple: &str) -> Result<Vec<Value>, String> {
    let done = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--locked"])
        .args(["--filter-platform", triple])
        .current_dir(crate::workspace_root())
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !done.status.success() {
        return Err(String::from_utf8_lossy(&done.stderr).into_owned());
    }
    let v: Value = serde_json::from_slice(&done.stdout).map_err(|e| e.to_string())?;
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let id = |v: &Value| v.as_str().unwrap_or("").to_string();
    let packages: BTreeMap<String, Value> = list(&v["packages"])
        .into_iter()
        .map(|p| (id(&p["id"]), p))
        .collect();
    let uses: BTreeMap<String, Value> = list(&v["resolve"]["nodes"])
        .into_iter()
        .map(|n| (id(&n["id"]), n))
        .collect();
    let program = packages.iter().find(|(_, p)| p["name"] == "sikkatu-cli");
    let mut left = vec![program.ok_or("no sikkatu-cli")?.0.clone()];
    let mut seen: BTreeSet<String> = left.iter().cloned().collect();
    while let Some(one) = left.pop() {
        for dep in list(&uses[&one]["deps"]) {
            // What a crate needs to be built or tested is not in the program.
            let linked = list(&dep["dep_kinds"]).iter().any(|k| k["kind"].is_null());
            if linked && seen.insert(id(&dep["pkg"])) {
                left.push(id(&dep["pkg"]));
            }
        }
    }
    let of_others = |p: &Value| !p["source"].is_null();
    let all = seen.iter().map(|i| packages[i].clone()).filter(of_others);
    Ok(all.collect())
}

/// The licences of the crates in `sikkatu` for the target `triple`, as one text.
pub fn licences(triple: &str) -> Result<String, String> {
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut lines = Vec::new();
    for p in crates(triple)? {
        let word = |name: &str| p[name].as_str().unwrap_or("");
        let name = format!("{} {}", word("name"), word("version"));
        lines.push(format!(
            "{name}: {} {}",
            word("license"),
            word("repository")
        ));
        let dir = Path::new(word("manifest_path"));
        for path in files(dir.parent().unwrap_or(dir)) {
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
