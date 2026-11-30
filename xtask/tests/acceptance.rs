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

/// PR 1.1: каталоги `data/`, `schema/`, `tests/` и `third_party/` существуют.
#[test]
fn required_dirs_exist() {
    let root = root();
    for d in ["data", "schema", "tests", "third_party"] {
        assert!(
            root.join(d).is_dir(),
            "нет каталога {d}/ (git не хранит пустые каталоги: положите .gitkeep)"
        );
    }
}

/// PR 1.1: у каждого крейта своя строка в `[workspace.members]`, и она одна из шестнадцати + `xtask`.
#[test]
fn workspace_members_are_the_sixteen_crates_and_xtask() {
    let text = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let members: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('"') && l.ends_with("\","))
        .map(|l| l.trim_matches(|c| c == '"' || c == ','))
        .collect();
    let mut expected: Vec<String> = [
        "geom", "model", "llm", "norms", "verify", "ifc", "brief", "struct", "plan", "solve",
        "design", "docs", "ops", "agent", "api", "cli",
    ]
    .iter()
    .map(|n| format!("sikkatu-{n}"))
    .collect();
    expected.push("xtask".into());
    let mut got: Vec<String> = members.iter().map(|s| s.to_string()).collect();
    got.sort();
    expected.sort();
    assert_eq!(got, expected);
}

/// Бинарник называется `sikkatu` (раздел 3, таблица крейтов: `sikkatu-cli`).
#[test]
fn cli_binary_is_named_sikkatu() {
    let text = std::fs::read_to_string(root().join("sikkatu-cli/Cargo.toml")).unwrap();
    assert!(text.contains("[[bin]]") && text.contains("name = \"sikkatu\""));
}

/// Каждый крейт берёт общие правила линтов из `[workspace.lints]`.
#[test]
fn every_member_inherits_workspace_lints() {
    let root = root();
    for entry in std::fs::read_dir(&root).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !(name.starts_with("sikkatu-") || name == "xtask") {
            continue;
        }
        let m = std::fs::read_to_string(entry.path().join("Cargo.toml")).unwrap();
        assert!(
            m.contains("[lints]") && m.contains("workspace = true"),
            "{name}: нет [lints] workspace = true"
        );
    }
}

/// `refs-check` с неверным `--pr` — ошибка использования (код 2), а не тихий успех.
#[test]
fn refs_check_rejects_bad_pr_argument() {
    for args in [
        vec!["--pr"],
        vec!["--pr", "abc"],
        vec!["--pr", "1.2.3"],
        vec!["1.3"],
    ] {
        let args: Vec<String> = args.into_iter().map(String::from).collect();
        assert_eq!(xtask::refs::run(&args), 2, "{args:?}");
    }
}
