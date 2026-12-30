// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask design-golden [--update]` (PR 5.2): the bars of each sample, `design.json` and
//! `rebar.json` (PR 5.3) of `design.run`, against `tests/design/<sample>.design.json` and
//! `<sample>.rebar.json`.
//!
//! The samples are analysed anew, so a change of the loads, of the analysis, of the norms, of
//! our practice (`data/rebar.json`) or of the choice itself shows here bar by bar, to the last
//! digit and on every machine. Without `--update` every sample whose file differs is named and
//! the exit code is 1; `--update` writes the files, never in CI.
//!
//! Whether the bars are enough is another question: the checks `design` and `bars` of
//! `verify.all` reckon them by code of their own, and the tests `the_bars_of_the_samples_are_enough`
//! and `every_bar_of_the_samples_is_right` ask them.

use std::path::Path;

use sikkatu_model::design::Design;
use sikkatu_model::modal::Modal;
use sikkatu_model::rebar::Rebar;
use sikkatu_model::results::{Forces, Results};
use sikkatu_model::{sha256_hex, to_canonical, Project};

pub use crate::solve::SAMPLES;

/// Where the files are.
const DIR: &str = "tests/design";

/// A sample with its analysis and its bars.
#[derive(Clone)]
pub struct Designed {
    pub p: Project,
    pub results: Results,
    pub modal: Modal,
    pub forces: Forces,
    pub design: Design,
    pub rebar: Rebar,
}

/// The bars of a sample, with its model and the forces they were chosen for.
pub fn designed(root: &Path, name: &str) -> Result<Designed, String> {
    designed_of(crate::solve::loaded(root, name)?, name)
}

/// The same for a house with its loads.
pub fn designed_of(p: Project, name: &str) -> Result<Designed, String> {
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str())
        .ok_or(format!("{name}: no norm package"))?;
    let a = sikkatu_solve::analyse(&p, norms).map_err(|e| format!("{name}: {e:?}"))?;
    let results = to_canonical(&a.results).map_err(|e| format!("{name}: {e}"))?;
    let run = format!("solve-{}", &sha256_hex(results.as_bytes()).as_str()[..12]);
    let place = sikkatu_struct::place_of(&p);
    let country = place.known.then_some(place.country);
    let asks = sikkatu_design::Asks {
        forces: &a.forces,
        analysis: &run,
        scheme_hash: &a.results.scheme_hash,
        roof: None,
    };
    let (design, rebar) = sikkatu_design::reinforce(&p, asks, norms, country)
        .map_err(|e| format!("{name}: {e:?}"))?;
    Ok(Designed {
        p,
        results: a.results,
        modal: a.modal,
        forces: a.forces,
        design,
        rebar,
    })
}

/// The two files of a sample with their names.
fn texts(root: &Path, name: &str) -> Result<[(String, String); 2], String> {
    let d = designed(root, name)?;
    let e = |e| format!("{name}: {e}");
    Ok([
        (
            format!("{name}.design.json"),
            to_canonical(&d.design).map_err(e)?,
        ),
        (
            format!("{name}.rebar.json"),
            to_canonical(&d.rebar).map_err(e)?,
        ),
    ])
}

/// The files in `tests/design/` that differ from what the samples give.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for name in SAMPLES {
        for (file, text) in texts(root, name)? {
            let kept = std::fs::read_to_string(root.join(DIR).join(&file));
            if kept.ok() != Some(text) {
                out.push(file);
            }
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
            let written = texts(&root, name).and_then(|files| {
                for (file, text) in files {
                    let file = format!("{DIR}/{file}");
                    std::fs::write(root.join(&file), text).map_err(|e| format!("{file}: {e}"))?;
                    println!("design-golden: wrote {file}");
                }
                Ok(())
            });
            if let Err(e) = written {
                eprintln!("design-golden: {e}");
                return 1;
            }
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
