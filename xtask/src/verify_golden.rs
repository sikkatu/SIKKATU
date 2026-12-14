// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask verify-golden [--update]` — the answers of `verify.all` on the samples
//! against `tests/verify/<sample>.json`.
//!
//! The answer is `VerifyReport::steady_json`: canonical JSON without `timing_ms`, the
//! same bytes on every machine. Without `--update` every sample whose answer differs
//! from its file is named and the exit code is 1. `--update` writes the files anew; it
//! does not run in CI (`CI` set), because a changed answer is looked at and explained in
//! the PR. Tests never write into `tests/`; this command does.

use std::path::Path;

/// The samples with an answer in `tests/verify/`.
pub const SAMPLES: [&str; 2] = ["house-a", "house-b"];

/// The answer of `verify.all` on `tests/fixtures/<name>/project.json`.
pub fn answer(root: &Path, name: &str) -> Result<String, String> {
    let path = root.join(format!("tests/fixtures/{name}/project.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let report = sikkatu_verify::verify_text(&text, None)
        .map_err(|e| format!("{name}: the rule pack does not load: {e:?}"))?;
    Ok(report.steady_json())
}

/// The samples whose answer differs from their file, or the error that stopped the run.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for name in SAMPLES {
        let file = root.join(format!("tests/verify/{name}.json"));
        if std::fs::read_to_string(&file).ok() != Some(answer(root, name)?) {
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
            eprintln!("usage: cargo xtask verify-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    if update {
        if std::env::var_os("CI").is_some() {
            eprintln!("verify-golden: --update does not run in CI");
            return 2;
        }
        for name in SAMPLES {
            let file = root.join(format!("tests/verify/{name}.json"));
            let written = answer(&root, name).and_then(|text| {
                std::fs::create_dir_all(root.join("tests/verify"))
                    .and_then(|()| std::fs::write(&file, text))
                    .map_err(|e| format!("{}: {e}", file.display()))
            });
            if let Err(e) = written {
                eprintln!("verify-golden: {e}");
                return 1;
            }
            println!("verify-golden: wrote tests/verify/{name}.json");
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("verify-golden: tests/verify/ matches the answers of the samples");
            0
        }
        Ok(d) => {
            for name in d {
                eprintln!(
                    "verify-golden: the answer of {name} differs from tests/verify/{name}.json"
                );
            }
            1
        }
        Err(e) => {
            eprintln!("verify-golden: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_golden_matches_and_refuses_other_arguments() {
        let root = crate::workspace_root();
        assert_eq!(differing(&root), Ok(Vec::new()));
        assert_eq!(run(&["--force".to_string()]), 2);
        assert_eq!(run(&[]), 0);
    }
}
