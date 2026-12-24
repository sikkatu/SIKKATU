// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask loads-golden [--update]` (PR 4.3): `model.loads.json` of each sample, the
//! file a program draws the loads from, against `tests/loads/<sample>.loads.json`.
//!
//! The samples keep no loads in their models: they are built anew each time, so a change of
//! the weights, of the norms or of the way down shows here line by line. Without `--update`
//! every sample whose file differs is named and the exit code is 1; `--update` writes the
//! files, never in CI.

use std::path::Path;

use sikkatu_model::loads_file::ModelFile;

/// The samples with a file in `tests/loads/`.
pub const SAMPLES: [&str; 2] = ["house-a", "house-b"];

/// `model.loads.json` of `tests/fixtures/<name>/project.json` with its loads.
pub fn text(root: &Path, name: &str) -> Result<String, String> {
    let path = root.join(format!("tests/fixtures/{name}/project.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut p =
        sikkatu_model::from_json_str(&text).map_err(|i| format!("{name}: {}", i.message))?;
    p.loads = sikkatu_struct::build_loads(&p, 1)
        .map_err(|e| format!("{name}: {e:?}"))?
        .0;
    let ifc = sikkatu_ifc::export(&p, &sikkatu_ifc::IfcOptions::default())
        .map_err(|e| format!("{name}: {e}"))?;
    let of = ModelFile {
        file: sikkatu_verify::export::MODEL_IFC.to_string(),
        sha256: sikkatu_model::sha256_hex(&ifc),
    };
    let uuid = p.meta.uuid.as_str();
    let guid = |id: &str| sikkatu_ifc::guid(uuid, &[id]);
    let file =
        sikkatu_struct::loads_file(&p, of, &guid, None).ok_or(format!("{name}: no loads"))?;
    file.to_text().map_err(|e| format!("{name}: {e}"))
}

/// The samples whose file differs from the one in `tests/loads/`.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for name in SAMPLES {
        let file = root.join(format!("tests/loads/{name}.loads.json"));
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
            eprintln!("usage: cargo xtask loads-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    if update {
        if std::env::var_os("CI").is_some() {
            eprintln!("loads-golden: --update does not run in CI");
            return 2;
        }
        for name in SAMPLES {
            let file = root.join(format!("tests/loads/{name}.loads.json"));
            let written = text(&root, name).and_then(|text| {
                std::fs::create_dir_all(root.join("tests/loads"))
                    .and_then(|()| std::fs::write(&file, text))
                    .map_err(|e| format!("{}: {e}", file.display()))
            });
            if let Err(e) = written {
                eprintln!("loads-golden: {e}");
                return 1;
            }
            println!("loads-golden: wrote tests/loads/{name}.loads.json");
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("loads-golden: the loads of the samples match tests/loads/");
            0
        }
        Ok(d) => {
            for name in d {
                eprintln!(
                    "loads-golden: the loads of {name} differ from tests/loads/{name}.loads.json"
                );
            }
            1
        }
        Err(e) => {
            eprintln!("loads-golden: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loads_of_the_samples_match() {
        let root = crate::workspace_root();
        assert_eq!(differing(&root), Ok(Vec::new()));
        assert_eq!(run(&["--force".to_string()]), 2);
        assert_eq!(run(&[]), 0);
    }
}
