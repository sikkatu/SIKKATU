// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask design-golden [--update]` (PR 5.2): the bars of the columns and the beams of
//! each sample, `design.json` of `design.run`, against `tests/design/<sample>.design.json`.
//!
//! The samples are analysed anew, so a change of the loads, of the analysis, of the norms, of
//! our practice (`data/rebar.json`) or of the choice itself shows here bar by bar, to the last
//! digit and on every machine. Without `--update` every sample whose file differs is named and
//! the exit code is 1; `--update` writes the files, never in CI.
//!
//! Whether the bars are enough is another question: the check `design` of `verify.all` reckons
//! them by code of its own, and the test `the_bars_of_the_samples_are_enough` asks it.

use std::path::Path;

use sikkatu_model::design::Design;
use sikkatu_model::results::Forces;
use sikkatu_model::{sha256_hex, to_canonical, Project};

pub use crate::solve::SAMPLES;

/// Where the files are.
const DIR: &str = "tests/design";

/// The bars of a sample, with its model and the forces they were chosen for.
pub fn designed(root: &Path, name: &str) -> Result<(Project, Forces, Design), String> {
    let p = crate::solve::loaded(root, name)?;
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str())
        .ok_or(format!("{name}: no norm package"))?;
    let a = sikkatu_solve::analyse(&p, norms).map_err(|e| format!("{name}: {e:?}"))?;
    let results = to_canonical(&a.results).map_err(|e| format!("{name}: {e}"))?;
    let run = format!("solve-{}", &sha256_hex(results.as_bytes()).as_str()[..12]);
    let place = sikkatu_struct::place_of(&p);
    let country = place.known.then_some(place.country);
    let scheme = &a.results.scheme_hash;
    let design = sikkatu_design::reinforce(&p, &a.forces, &run, scheme, norms, country)
        .map_err(|e| format!("{name}: {e:?}"))?;
    Ok((p, a.forces, design))
}

fn text(root: &Path, name: &str) -> Result<String, String> {
    let (_, _, design) = designed(root, name)?;
    to_canonical(&design).map_err(|e| format!("{name}: {e}"))
}

/// The files in `tests/design/` that differ from what the samples give.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for name in SAMPLES {
        let file = format!("{name}.design.json");
        let kept = std::fs::read_to_string(root.join(DIR).join(&file));
        if kept.ok() != Some(text(root, name)?) {
            out.push(file);
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> i32 {
    let update = match args {
        [] => false,
        [a] if a == "--update" => true,
        _ => {
            eprintln!("usage: cargo xtask design-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    if update {
        if std::env::var_os("CI").is_some() {
            eprintln!("design-golden: --update does not run in CI");
            return 2;
        }
        for name in SAMPLES {
            let file = format!("{DIR}/{name}.design.json");
            let written = text(&root, name).and_then(|t| {
                std::fs::write(root.join(&file), t).map_err(|e| format!("{file}: {e}"))
            });
            if let Err(e) = written {
                eprintln!("design-golden: {e}");
                return 1;
            }
            println!("design-golden: wrote {file}");
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("design-golden: the bars of the samples match {DIR}/");
            0
        }
        Ok(d) => {
            for file in d {
                eprintln!("design-golden: the bars differ from {DIR}/{file}");
            }
            1
        }
        Err(e) => {
            eprintln!("design-golden: {e}");
            1
        }
    }
}
