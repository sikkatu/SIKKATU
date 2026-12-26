// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask ifc-golden [--update]` — the IFC file of each sample against
//! `tests/ifc/<sample>.sha256`, one `sha256sum` line: one model gives the same bytes on
//! every machine (x86_64 in CI, aarch64 on the tablet).
//!
//! Without `--update` every sample whose file differs is named and the exit code is 1.
//! `--update` writes the lines anew; it does not run in CI (`CI` set), because a changed
//! file is looked at and explained in the PR.

use std::path::Path;

/// The samples with a line in `tests/ifc/`, each with its project: two houses, and the
/// building services with something of every kind (PR 8.2).
const SAMPLES: [(&str, &str); 3] = [
    ("house-a", "tests/fixtures/house-a/project.json"),
    ("house-b", "tests/fixtures/house-b/project.json"),
    ("services", "tests/mep/ifc/project.json"),
];

/// The `sha256sum` line of the IFC file of the sample `name`, whose project is `from`.
fn line(root: &Path, name: &str, from: &str) -> Result<String, String> {
    let path = root.join(from);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let model =
        sikkatu_model::from_json_str(&text).map_err(|i| format!("{name}: {}", i.message))?;
    let bytes = sikkatu_ifc::export(&model, &sikkatu_ifc::IfcOptions::default())
        .map_err(|e| format!("{name}: {e}"))?;
    Ok(format!(
        "{}  {name}.ifc\n",
        sikkatu_model::sha256_hex(&bytes).as_str()
    ))
}

/// The samples whose file differs from their line.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (name, from) in SAMPLES {
        let file = root.join(format!("tests/ifc/{name}.sha256"));
        if std::fs::read_to_string(&file).ok() != Some(line(root, name, from)?) {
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
            eprintln!("usage: cargo xtask ifc-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    if update {
        if std::env::var_os("CI").is_some() {
            eprintln!("ifc-golden: --update does not run in CI");
            return 2;
        }
        for (name, from) in SAMPLES {
            let file = root.join(format!("tests/ifc/{name}.sha256"));
            let written = line(&root, name, from).and_then(|text| {
                std::fs::create_dir_all(root.join("tests/ifc"))
                    .and_then(|()| std::fs::write(&file, text))
                    .map_err(|e| format!("{}: {e}", file.display()))
            });
            if let Err(e) = written {
                eprintln!("ifc-golden: {e}");
                return 1;
            }
            println!("ifc-golden: wrote tests/ifc/{name}.sha256");
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("ifc-golden: the IFC files of the samples match tests/ifc/");
            0
        }
        Ok(d) => {
            for name in d {
                eprintln!(
                    "ifc-golden: the IFC file of {name} differs from tests/ifc/{name}.sha256"
                );
            }
            1
        }
        Err(e) => {
            eprintln!("ifc-golden: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ifc_golden_matches_and_refuses_other_arguments() {
        let root = crate::workspace_root();
        assert_eq!(differing(&root), Ok(Vec::new()));
        assert_eq!(run(&["--force".to_string()]), 2);
        assert_eq!(run(&[]), 0);
    }
}
