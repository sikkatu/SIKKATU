// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask solve-golden [--update]` (PR 4.4): what the analysis gives for each sample,
//! `results.json` of `solve.run`, against `tests/solve/<sample>.results.json`.
//!
//! The samples keep no loads in their models, so they are built anew each time: a change of
//! the loads, of the norms or of the analysis shows here number by number. The hash of
//! `forces.json` stands in the file, so the forces in every section are held as well, to the
//! last digit and on every machine. Without `--update` every sample whose file differs is
//! named and the exit code is 1; `--update` writes the files, never in CI.
//!
//! Whether the numbers are right is another question: `tests/solve/<sample>.expected.json`
//! has them from a separate calculation (`sikkatu-solve/tests/houses.rs`).

use std::path::Path;

use sikkatu_model::{to_canonical, Project};

/// The samples with a file in `tests/solve/`.
pub const SAMPLES: [&str; 2] = ["house-a", "house-b"];

/// `tests/fixtures/<name>/project.json` with its loads.
pub fn loaded(root: &Path, name: &str) -> Result<Project, String> {
    let path = root.join(format!("tests/fixtures/{name}/project.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut p =
        sikkatu_model::from_json_str(&text).map_err(|i| format!("{name}: {}", i.message))?;
    p.loads = sikkatu_struct::build_loads(&p, 1)
        .map_err(|e| format!("{name}: {e:?}"))?
        .0;
    Ok(p)
}

/// `results.json` of a sample.
pub fn text(root: &Path, name: &str) -> Result<String, String> {
    let p = loaded(root, name)?;
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str())
        .ok_or(format!("{name}: no norm package"))?;
    let a = sikkatu_solve::analyse(&p, norms).map_err(|e| format!("{name}: {e:?}"))?;
    to_canonical(&a.results).map_err(|e| format!("{name}: {e}"))
}

/// The samples whose results differ from those in `tests/solve/`.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for name in SAMPLES {
        let file = root.join(format!("tests/solve/{name}.results.json"));
        if std::fs::read_to_string(&file).ok() != Some(text(root, name)?) {
            out.push(name.to_string());
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> i32 {
    let update = match args {
        [] => false,
        [a] if a == "--update" => true,
        _ => {
            eprintln!("usage: cargo xtask solve-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    if update {
        if std::env::var_os("CI").is_some() {
            eprintln!("solve-golden: --update does not run in CI");
            return 2;
        }
        for name in SAMPLES {
            let file = root.join(format!("tests/solve/{name}.results.json"));
            let written = text(&root, name).and_then(|text| {
                std::fs::create_dir_all(root.join("tests/solve"))
                    .and_then(|()| std::fs::write(&file, text))
                    .map_err(|e| format!("{}: {e}", file.display()))
            });
            if let Err(e) = written {
                eprintln!("solve-golden: {e}");
                return 1;
            }
            println!("solve-golden: wrote tests/solve/{name}.results.json");
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("solve-golden: the analysis of the samples matches tests/solve/");
            0
        }
        Ok(d) => {
            for name in d {
                eprintln!(
                    "solve-golden: the analysis of {name} differs from tests/solve/{name}.results.json"
                );
            }
            1
        }
        Err(e) => {
            eprintln!("solve-golden: {e}");
            1
        }
    }
}
