// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask rafters-golden [--update]` (PR 5.7): the frame of the roof of `house-a`, a shed
//! over two spans, of steel and of timber: `roof.json` of `roof.run` against
//! `tests/rafters/house-a.<material>.json`. Then two houses of a U with terraces on the roofs of
//! their wings ([`TERRACES`]): the project with its frame, `<house>.project.json`, and, of the one
//! under snow, the frame of its roof, `<house>.json`. The tests of the crates that know neither
//! the generator nor the operations read them.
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
/// The houses with terraces: water goes down through the house under snow, through the parapets
/// where there is no winter.
pub const TERRACES: [&str; 2] = ["b32-snow", "b33"];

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

/// The files of a house with terraces and what is in them.
fn terraces(root: &Path, name: &str) -> Result<Vec<(String, String)>, String> {
    let dir = TempDir::new(name).map_err(|e| e.to_string())?;
    let p = crate::second::planned(root, dir.path(), name)?;
    let read =
        |file: &Path| fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
    let call = |op: &str, args| {
        let r = crate::second::call(op, args, &p, None);
        r.result
            .clone()
            .filter(|_| r.ok)
            .ok_or_else(|| format!("{name}: {op}: {}", r.to_json()))
    };
    call("struct.derive", json!({"country": "th"}))?;
    let mut out = vec![(
        format!("{DIR}/{name}.project.json"),
        read(&p.join("project.json"))?,
    )];
    if name.ends_with(crate::second::UNDER_SNOW) {
        let run = call("roof.run", json!({}))?["run"].clone();
        let run = p.join("runs").join(run.as_str().unwrap_or_default());
        out.push((format!("{DIR}/{name}.json"), read(&run.join(ROOF))?));
    }
    Ok(out)
}

/// All files with what is in them.
fn all(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for m in MATERIALS {
        out.push((file(m), made(root, m)?.1));
    }
    for name in TERRACES {
        out.extend(terraces(root, name)?);
    }
    Ok(out)
}

/// The files in `tests/rafters/` that differ from what the samples give, and how many there are.
pub fn differing(root: &Path) -> Result<(Vec<String>, usize), String> {
    let all = all(root)?;
    let count = all.len();
    let other = |(file, text): &(String, String)| {
        fs::read_to_string(root.join(file)).ok().as_ref() != Some(text)
    };
    let out = all.into_iter().filter(other).map(|f| f.0).collect();
    Ok((out, count))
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
        let write = |(file, text): (String, String)| {
            fs::write(root.join(&file), text).map_err(|e| format!("{file}: {e}"))?;
            println!("rafters-golden: wrote {file}");
            Ok(())
        };
        let written: Result<(), String> =
            all(&root).and_then(|all| all.into_iter().try_for_each(write));
        if let Err(e) = written {
            eprintln!("rafters-golden: {e}");
            return 1;
        }
        return 0;
    }
    match differing(&root) {
        Ok((d, count)) if d.is_empty() => {
            println!("rafters-golden: {count} files match");
            0
        }
        Ok((d, _)) => {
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
