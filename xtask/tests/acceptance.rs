// SPDX-License-Identifier: AGPL-3.0-or-later
//! Acceptance tests of PR 1.1 (section 16): `layering`, `refs_tsv_valid`,
//! `license_headers`. All are run by `cargo test -p xtask` in CI.

use std::path::PathBuf;

fn root() -> PathBuf {
    xtask::workspace_root()
}

#[test]
fn layering() {
    let problems = xtask::layering::layering_problems(&root());
    assert!(
        problems.is_empty(),
        "нарушены правила зависимостей раздела 3:\n{}",
        problems.join("\n")
    );
}

#[test]
fn refs_tsv_valid() {
    let path = root().join("tests").join("refs.tsv");
    let text = std::fs::read_to_string(&path).expect("нет tests/refs.tsv");
    let problems = xtask::refs::refs_tsv_problems(&text);
    assert!(
        problems.is_empty(),
        "tests/refs.tsv не проходит правила 7 раздела 17:\n{}",
        problems.join("\n")
    );
}

#[test]
fn license_headers() {
    let root = root();
    let mut missing: Vec<String> = Vec::new();
    for rel in xtask::walk_files(&root) {
        if xtask::is_skipped(&rel) {
            continue;
        }
        let s = rel.to_string_lossy();
        let ext_ok = s.ends_with(".rs") || s.ends_with(".sh") || s.ends_with(".py");
        if ext_ok {
            let text = std::fs::read_to_string(root.join(&rel)).unwrap_or_default();
            let mut lines = text.lines();
            let first = lines.next().unwrap_or("");
            let shebang = first.starts_with("#!");
            let target = if shebang {
                // .sh/.py with shebang: SPDX goes on the next line.
                lines.next().unwrap_or("")
            } else {
                first
            };
            if !target.contains("SPDX-License-Identifier: AGPL-3.0-or-later") {
                missing.push(s.to_string());
            }
        }
        if s.ends_with("Cargo.toml") {
            let text = std::fs::read_to_string(root.join(&rel)).unwrap_or_default();
            if !text.contains("license.workspace = true")
                && !text.contains("license = \"AGPL-3.0-or-later\"")
            {
                missing.push(s.to_string());
            }
        }
    }
    // LICENSE must sit at the root.
    if !root.join("LICENSE").is_file() {
        missing.push("LICENSE (нет в корне)".to_string());
    }
    assert!(
        missing.is_empty(),
        "нет строки SPDX-License-Identifier (или license.workspace) в:\n{}",
        missing.join("\n")
    );
}
