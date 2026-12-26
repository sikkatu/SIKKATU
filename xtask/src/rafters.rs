// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask rafters-golden [--update]` (PR 5.7): the frame of the roof of `house-a`, a shed
//! over two spans, of steel and of timber: `roof.json` of `roof.run` against
//! `tests/rafters/house-a.<material>.json`.
//!
//! A change of the loads, of our rules (`data/rafters.json`) or of the choice itself shows here
//! member by member and joint by joint. Without `--update` every file that differs is named and
//! the exit code is 1; `--update` writes them, never in CI. The other roofs, a gable, hips and
//! hips with two slopes, go the whole way in `cargo xtask chain`, on x86_64 and on ARM64.
//!
//! Whether the members are enough is another question: the check `rafters` of `verify.all`
//! reckons them by code of its own, and the test `the_rafters_of_the_sample_are_enough` asks it.

use std::fs;
use std::path::Path;

use serde_json::json;
use sikkatu_model::rafters::{RoofFrame, ROOF};
use sikkatu_model::{from_json_str, Project};

use crate::brief::TempDir;

/// Where the files are.
const DIR: &str = "tests/rafters";
pub const MATERIALS: [&str; 2] = ["steel", "timber"];

/// The model as it is after `roof.run` and the file of the run.
fn made(root: &Path, material: &str) -> Result<(Project, String), String> {
    let dir = TempDir::new("rafters").map_err(|e| e.to_string())?;
    let p = dir.path().join("house-a");
    crate::second::sample(&root.join("tests/fixtures/house-a"), &p)?;
    let r = crate::second::call("roof.run", json!({"material": material}), &p, None);
    let Some(answer) = r.result.as_ref().filter(|_| r.ok) else {
        return Err(format!("roof.run: {}", r.to_json()));
    };
    let run = answer["run"].as_str().unwrap_or_default();
    let read =
        |file: &Path| fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
    let text = read(&p.join("runs").join(run).join(ROOF))?;
    let model = from_json_str(&read(&p.join("project.json"))?).map_err(|i| i.message)?;
    Ok((model, text))
}

/// The frame of the sample of a material, with the model it was made for.
pub fn framed(root: &Path, material: &str) -> Result<(Project, RoofFrame), String> {
    let (model, text) = made(root, material)?;
    let frame = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok((model, frame))
}

fn file(material: &str) -> String {
    format!("{DIR}/house-a.{material}.json")
}

/// The files in `tests/rafters/` that differ from what the sample gives.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for m in MATERIALS {
        let kept = fs::read_to_string(root.join(file(m)));
        if kept.ok() != Some(made(root, m)?.1) {
            out.push(file(m));
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> i32 {
    let update = match args {
        [] => false,
        [a] if a == "--update" => true,
        _ => {
            eprintln!("usage: cargo xtask rafters-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    if update {
        if std::env::var_os("CI").is_some() {
            eprintln!("rafters-golden: --update does not run in CI");
            return 2;
        }
        for m in MATERIALS {
            let file = file(m);
            let written = made(&root, m)
                .and_then(|(_, t)| fs::write(root.join(&file), t).map_err(|e| e.to_string()));
            if let Err(e) = written {
                eprintln!("rafters-golden: {file}: {e}");
                return 1;
            }
            println!("rafters-golden: wrote {file}");
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("rafters-golden: {} files match", MATERIALS.len());
            0
        }
        Ok(d) => {
            for file in d {
                eprintln!("rafters-golden: {file} differs from what roof.run gives");
            }
            1
        }
        Err(e) => {
            eprintln!("rafters-golden: {e}");
            1
        }
    }
}
