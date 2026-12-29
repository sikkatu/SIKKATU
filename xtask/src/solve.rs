// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask solve-golden [--update]` (PR 4.4): what the analysis gives for each sample,
//! `results.json` and `modal.json` of `solve.run`, against `tests/solve/<sample>.results.json`
//! and `<sample>.modal.json` (PR 6.1); and for [`DRAWN`] the file a program draws it from,
//! `model.results.json` of a release, against `tests/solve/<sample>.model.results.json`
//! (PR 4.6).
//!
//! The samples keep no loads in their models, so they are built anew each time: a change of
//! the loads, of the norms or of the analysis shows here number by number. The hash of
//! `forces.json` stands in the file, so the forces in every section are held as well, to the
//! last digit and on every machine. Without `--update` every sample whose file differs is
//! named and the exit code is 1; `--update` writes the files, never in CI.
//!
//! Whether the numbers are right is another question: `tests/solve/<sample>.expected.json`
//! has them from a separate calculation (`sikkatu-solve/tests/houses.rs` and `sways.rs`).

use std::path::Path;

use sikkatu_model::loads_file::ModelFile;
use sikkatu_model::{sha256_hex, to_canonical, Project};
use sikkatu_solve::Analysis;

/// The samples with a file in `tests/solve/`.
pub const SAMPLES: [&str; 2] = ["house-a", "house-b"];
/// The sample whose results are kept as a drawing program gets them as well: an example of the
/// file for whoever writes such a program.
pub const DRAWN: &str = "house-a";

/// `tests/fixtures/<name>/project.json` with its loads.
pub fn loaded(root: &Path, name: &str) -> Result<Project, String> {
    loaded_as(root, name, |_| ())
}

/// The same house changed before it is loaded.
pub fn loaded_as(
    root: &Path,
    name: &str,
    change: impl FnOnce(&mut Project),
) -> Result<Project, String> {
    let path = root.join(format!("tests/fixtures/{name}/project.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut p =
        sikkatu_model::from_json_str(&text).map_err(|i| format!("{name}: {}", i.message))?;
    change(&mut p);
    with_loads(p, name)
}

/// A house with the loads it has as it stands.
pub fn with_loads(mut p: Project, name: &str) -> Result<Project, String> {
    p.loads = sikkatu_struct::build_loads(&p, 1)
        .map_err(|e| format!("{name}: {e:?}"))?
        .0;
    // As `loads.build` counts them.
    let last = p.loads.cases.iter().map(|c| c.id.number()).max();
    p.meta
        .next_id
        .insert("lc".to_string(), last.unwrap_or(0) + 1);
    Ok(p)
}

/// The files of a sample in `tests/solve/` with their texts.
pub fn texts(root: &Path, name: &str) -> Result<Vec<(String, String)>, String> {
    let p = loaded(root, name)?;
    let norms = sikkatu_norms::package(p.meta.norm_package.as_str())
        .ok_or(format!("{name}: no norm package"))?;
    let a = sikkatu_solve::analyse(&p, norms).map_err(|e| format!("{name}: {e:?}"))?;
    let text = to_canonical(&a.results).map_err(|e| format!("{name}: {e}"))?;
    let mut out = Vec::new();
    if name == DRAWN {
        out.push((format!("{name}.model.results.json"), drawn(&p, &a, &text)?));
    }
    out.push((format!("{name}.results.json"), text));
    out.push((format!("{name}.modal.json"), a.modal_json));
    Ok(out)
}

/// The analysis of `p` as `model.results.json` beside its `model.ifc`.
fn drawn(p: &Project, a: &Analysis, results: &str) -> Result<String, String> {
    let ifc = sikkatu_ifc::export(p, &sikkatu_ifc::IfcOptions::default());
    let of = ModelFile {
        file: sikkatu_verify::export::MODEL_IFC.to_string(),
        sha256: sha256_hex(&ifc.map_err(|e| e.to_string())?),
    };
    let uuid = p.meta.uuid.as_str();
    let guid = |id: &str| sikkatu_ifc::guid(uuid, &[id]);
    let run = format!("solve-{}", &sha256_hex(results.as_bytes()).as_str()[..12]);
    let run = sikkatu_struct::RunOf {
        run: &run,
        results: &a.results,
        forces: &a.forces,
        second: None,
        issues: &[],
    };
    let file = sikkatu_struct::results_file(p, run, of, &guid).ok_or("no results")?;
    file.to_text().map_err(|e| e.to_string())
}

/// The files in `tests/solve/` that differ from what the samples give.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for name in SAMPLES {
        for (file, text) in texts(root, name)? {
            let kept = std::fs::read_to_string(root.join("tests/solve").join(&file));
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
            let written = texts(&root, name).and_then(|files| {
                for (file, text) in files {
                    std::fs::write(root.join("tests/solve").join(&file), text)
                        .map_err(|e| format!("{file}: {e}"))?;
                    println!("solve-golden: wrote tests/solve/{file}");
                }
                Ok(())
            });
            if let Err(e) = written {
                eprintln!("solve-golden: {e}");
                return 1;
            }
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("solve-golden: the analysis of the samples matches tests/solve/");
            0
        }
        Ok(d) => {
            for file in d {
                eprintln!("solve-golden: the analysis differs from tests/solve/{file}");
            }
            1
        }
        Err(e) => {
            eprintln!("solve-golden: {e}");
            1
        }
    }
}
