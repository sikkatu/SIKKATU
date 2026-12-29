// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask export-check [--only ifc|dxf|schedules] [--update]` (PR 6.4): the release of the two
//! samples, `house-a` and `house-b`, and of a plan with little room for its words, `narrow`, made the
//! way a user makes it (`export.all`), twice: the same bytes both times. Then the check `export` of `verify.all` reads all of it back, by readers that
//! know nothing of who wrote the files, and finds nothing.
//!
//! What the drawings of each sample are stands in `tests/drawing/<sample>.tsv`, a line for each: its
//! paper and its scale, how many things are drawn and how many sizes, and the first of its SHA-256,
//! the same on every machine. `--update` writes these, never in CI: whoever changes a sheet looks at
//! it first.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::brief::TempDir;

/// The samples with the directories of `tests/` their projects are in.
pub const SAMPLES: [(&str, &str); 3] = [
    ("house-a", "fixtures/house-a"),
    ("house-b", "fixtures/house-b"),
    ("narrow", "drawing/narrow"),
];
/// The parts of a release there are.
const PARTS: [&str; 3] = ["ifc", "dxf", "schedules"];
const HEAD: &str = "sheet\tpaper\tscale\tthings\tsizes\tsha256\n";

/// What came out of a sample: the lines about its drawings, and what is wrong.
#[derive(Debug, Default)]
pub struct Checked {
    pub files: usize,
    pub drawings: String,
    pub wrong: Vec<String>,
}

/// The files of a release by their paths.
fn files(out: &Path, manifest: &Value) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let all = manifest["files"].as_array().into_iter().flatten();
    let one = |f: &Value| {
        let path = f["path"].as_str().unwrap_or_default().to_string();
        let bytes = fs::read(out.join(&path)).map_err(|e| format!("{path}: {e}"))?;
        Ok((path, bytes))
    };
    all.map(one).collect()
}

/// The line about a drawing.
fn line(path: &str, bytes: &[u8]) -> Result<String, String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let text = String::from_utf8_lossy(bytes);
    let sheet = sikkatu_docs::on_screen::Sheet::read(&text).ok_or(format!("{name}: no sheet"))?;
    let census = sikkatu_docs::legible::census(bytes);
    let things: u64 = census.layers.values().flat_map(|own| own.values()).sum();
    let sizes = census
        .layers
        .values()
        .filter_map(|own| own.get("DIMENSION"));
    let hash = sikkatu_model::sha256_hex(bytes);
    Ok(format!(
        "{name}\t{}\t1:{}\t{things}\t{}\t{}\n",
        sheet.format(),
        sheet.paper().1,
        sizes.sum::<u64>(),
        &hash.as_str()[..16],
    ))
}

/// Makes the release of a sample twice in `dir` and reads it back.
pub fn check(
    root: &Path,
    dir: &Path,
    (sample, from): (&str, &str),
    only: Option<&str>,
) -> Result<Checked, String> {
    let p = dir.join(sample);
    crate::second::sample(&root.join("tests").join(from), &p)?;
    let args = only.map_or(json!({}), |o| json!({"only": o}));
    let must = |op: &str, args: Value| {
        let r = crate::second::call(op, args, &p, None);
        r.result
            .clone()
            .filter(|_| r.ok)
            .ok_or(format!("{sample}: {op}: {}", r.to_json()))
    };
    let mut out = Checked::default();
    let first = files(&p.join("out"), &must("export.all", args.clone())?)?;
    let second = files(&p.join("out"), &must("export.all", args)?)?;
    let unlike = first
        .iter()
        .filter(|(path, bytes)| second.get(*path) != Some(*bytes));
    out.wrong
        .extend(unlike.map(|(path, _)| format!("{path}: other bytes the second time")));
    let found = must("verify.all", json!({"scope": "export"}))?;
    let issues = found["issues"].as_array().into_iter().flatten();
    out.wrong
        .extend(issues.map(|i| i["message"].as_str().unwrap_or_default().to_string()));
    out.files = first.len();
    out.drawings = HEAD.to_string();
    for (path, bytes) in first.iter().filter(|(path, _)| path.ends_with(".dxf")) {
        out.drawings.push_str(&line(path, bytes)?);
        // A word nobody can read is no error of the file.
        let faults = sikkatu_docs::legible::faults(bytes).into_iter();
        let struck = sikkatu_docs::legible::struck(bytes);
        out.wrong
            .extend(faults.chain(struck).map(|f| format!("{path}: {f}")));
    }
    Ok(out)
}

fn kept(root: &Path, sample: &str) -> PathBuf {
    root.join(format!("tests/drawing/{sample}.tsv"))
}

pub fn run(args: &[String]) -> i32 {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (only, update) = match words[..] {
        [] => (None, false),
        ["--update"] => (None, true),
        ["--only", part] if PARTS.contains(&part) => (Some(part), false),
        _ => {
            eprintln!(
                "usage: cargo xtask export-check [--only {}] [--update]",
                PARTS.join("|")
            );
            return 2;
        }
    };
    if update && std::env::var_os("CI").is_some() {
        eprintln!("export-check: --update does not run in CI");
        return 2;
    }
    match all(only, update) {
        Ok(wrong) if wrong.is_empty() => {
            println!("export-check: the releases of the samples read back as they were written");
            0
        }
        Ok(wrong) => {
            for w in wrong {
                eprintln!("export-check: {w}");
            }
            1
        }
        Err(e) => {
            eprintln!("export-check: {e}");
            1
        }
    }
}

/// What is wrong with the releases of the samples.
pub fn all(only: Option<&str>, update: bool) -> Result<Vec<String>, String> {
    let (root, dir) = (crate::workspace_root(), TempDir::new("export-check")?);
    let mut wrong = Vec::new();
    for (sample, from) in SAMPLES {
        let c = check(&root, dir.path(), (sample, from), only)?;
        println!("export-check: {sample}: {} files", c.files);
        wrong.extend(c.wrong.iter().map(|w| format!("{sample}: {w}")));
        let file = kept(&root, sample);
        if update {
            fs::create_dir_all(root.join("tests/drawing")).map_err(|e| e.to_string())?;
            fs::write(&file, &c.drawings).map_err(|e| format!("{}: {e}", file.display()))?;
            println!("export-check: wrote tests/drawing/{sample}.tsv");
        } else if only.is_none_or(|o| o == "dxf") {
            let text = fs::read_to_string(&file).unwrap_or_default();
            let new: Vec<&str> = c
                .drawings
                .lines()
                .filter(|l| !text.lines().any(|k| k == *l))
                .collect();
            let gone = text
                .lines()
                .filter(|l| !c.drawings.lines().any(|k| k == *l));
            let other = new.into_iter().chain(gone);
            let name = |l: &str| l.split('\t').next().unwrap_or_default().to_string();
            let mut names: Vec<String> = other.map(name).collect();
            names.sort();
            names.dedup();
            let differs = |n| format!("{sample}: {n} is not that of tests/drawing/{sample}.tsv");
            wrong.extend(names.into_iter().map(differs));
        }
    }
    Ok(wrong)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The release of the samples as CI looks at it; and nothing but a part there is.
    #[test]
    fn the_releases_of_the_samples_read_back() {
        assert_eq!(all(None, false), Ok(Vec::new()));
        for bad in [&["--only", "pdf"][..], &["--force"], &["--only"]] {
            let args: Vec<String> = bad.iter().map(|a| a.to_string()).collect();
            assert_eq!(run(&args), 2, "{bad:?}");
        }
    }
}
