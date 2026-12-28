// SPDX-License-Identifier: AGPL-3.0-or-later
//! Acceptance tests: `layering`, `refs_tsv_valid`, `license_headers`, the `cad_lib_*` rules of
//! the optional SikkatuCAD library and the other workspace rules.
//! All are run by `cargo test -p xtask` in CI.

use std::path::PathBuf;

fn root() -> PathBuf {
    xtask::workspace_root()
}

#[test]
fn layering() {
    let problems = xtask::layering::layering_problems(&root());
    assert!(
        problems.is_empty(),
        "layering rules are broken:\n{}",
        problems.join("\n")
    );
}

#[test]
fn refs_tsv_valid() {
    let path = root().join("tests").join("refs.tsv");
    let text = std::fs::read_to_string(&path).expect("tests/refs.tsv not found");
    let problems = xtask::refs::refs_tsv_problems(&text);
    assert!(
        problems.is_empty(),
        "tests/refs.tsv breaks the registry format rules:\n{}",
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
        missing.push("LICENSE (missing at root)".to_string());
    }
    assert!(
        missing.is_empty(),
        "no SPDX-License-Identifier line (or license.workspace) in:\n{}",
        missing.join("\n")
    );
}

/// The directories `data/`, `schema/`, `tests/` and `third_party/` must exist.
#[test]
fn required_dirs_exist() {
    let root = root();
    for d in ["data", "schema", "tests", "third_party"] {
        assert!(
            root.join(d).is_dir(),
            "no directory {d}/ (git does not keep empty directories: add a .gitkeep)"
        );
    }
}

/// Every crate has its own line in `[workspace.members]`: exactly the eighteen crates plus `xtask`.
#[test]
fn workspace_members_are_the_eighteen_crates_and_xtask() {
    let text = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let members: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('"') && l.ends_with("\","))
        .map(|l| l.trim_matches(|c| c == '"' || c == ','))
        .collect();
    let mut expected: Vec<String> = [
        "geom", "model", "llm", "norms", "verify", "ifc", "brief", "struct", "plan", "solve",
        "design", "mep", "vendor", "docs", "ops", "agent", "api", "cli",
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

/// The binary is named `sikkatu` (crate `sikkatu-cli`).
#[test]
fn cli_binary_is_named_sikkatu() {
    let text = std::fs::read_to_string(root().join("sikkatu-cli/Cargo.toml")).unwrap();
    assert!(text.contains("[[bin]]") && text.contains("name = \"sikkatu\""));
}

/// Every crate except `xtask` inherits the shared lint rules from `[workspace.lints]`.
#[test]
fn every_member_inherits_workspace_lints() {
    let root = root();
    for entry in std::fs::read_dir(&root).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("sikkatu-") {
            continue;
        }
        let m = std::fs::read_to_string(entry.path().join("Cargo.toml")).unwrap();
        assert!(
            m.contains("[lints]") && m.contains("workspace = true"),
            "{name}: missing [lints] workspace = true"
        );
    }
}

/// `key = value` lines of every `[<prefix>.<tool>]` table, as `(tool.key, value)`.
fn lint_tables(manifest: &str, prefix: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut tool: Option<String> = None;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            let header = line.trim_matches(|c| c == '[' || c == ']');
            tool = header
                .strip_prefix(prefix)
                .and_then(|t| t.strip_prefix('.'))
                .map(str::to_string);
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let (Some(t), Some((k, v))) = (&tool, line.split_once('=')) {
            out.push((format!("{t}.{}", k.trim()), v.trim().to_string()));
        }
    }
    out.sort();
    out
}

/// A crate with its own `[lints]` table does not inherit `[workspace.lints]`, so
/// xtask repeats the workspace rules. They must stay equal, except that
/// `unsafe_code` is `deny` in xtask (one allowed block around `wait4`) and
/// `forbid` everywhere else.
#[test]
fn xtask_lints_match_workspace_except_unsafe_code() {
    let root = root();
    let ws = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let xt = std::fs::read_to_string(root.join("xtask/Cargo.toml")).unwrap();
    let ws_rules = lint_tables(&ws, "workspace.lints");
    let xt_rules = lint_tables(&xt, "lints");
    let unsafe_key = "rust.unsafe_code".to_string();
    assert!(
        ws_rules.contains(&(unsafe_key.clone(), "\"forbid\"".into())),
        "workspace must keep unsafe_code = \"forbid\": {ws_rules:?}"
    );
    assert!(
        xt_rules.contains(&(unsafe_key.clone(), "\"deny\"".into())),
        "xtask must set unsafe_code = \"deny\": {xt_rules:?}"
    );
    let strip = |v: &[(String, String)]| -> Vec<(String, String)> {
        v.iter()
            .filter(|(k, _)| *k != unsafe_key)
            .cloned()
            .collect()
    };
    assert_eq!(
        strip(&xt_rules),
        strip(&ws_rules),
        "xtask lint tables must repeat [workspace.lints] (except unsafe_code)"
    );
}

/// `tablet-report-*.md` is written into the workspace root and must never be committed.
#[test]
fn tablet_reports_are_gitignored() {
    assert!(xtask::tablet::workspace_gitignore_ignores_reports(&root()));
}

/// `refs-check` with a bad `--pr` is a usage error (exit 2), not a silent success.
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

/// The line of `cadbridge` in `sikkatu-verify/Cargo.toml`.
fn cadbridge_line(manifest: &str) -> Option<&str> {
    manifest
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("cadbridge ") || l.starts_with("cadbridge="))
}

/// The value of `key = "..."` inside an inline table line.
fn inline_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let at = line.find(&format!("{key} = \""))? + key.len() + 4;
    line[at..].split('"').next()
}

/// SikkatuCAD as a library (PR 2.1): `cadbridge` comes only through the cargo feature
/// `cad-lib` of `sikkatu-verify`, off by default, without its own default features (they
/// bring JNI), from the SikkatuCAD repository at an exact commit; `deny.toml` allows that
/// repository written the same way.
#[test]
fn cad_lib_dependency_is_optional_and_pinned() {
    let root = root();
    let manifest = std::fs::read_to_string(root.join("sikkatu-verify/Cargo.toml")).unwrap();
    let line = cadbridge_line(&manifest).expect("sikkatu-verify depends on cadbridge");
    assert!(line.contains("optional = true"), "{line}");
    assert!(line.contains("default-features = false"), "{line}");
    let git = inline_value(line, "git").expect("a git dependency");
    assert_eq!(git, "https://github.com/sikkatu/SikkatuCAD", "{line}");
    let rev = inline_value(line, "rev").expect("an exact rev");
    assert!(
        rev.len() == 40
            && rev
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "rev must be a full commit hash: {rev}"
    );
    assert!(
        manifest.contains("cad-lib = [\"dep:cadbridge\"]"),
        "feature cad-lib = [\"dep:cadbridge\"] in sikkatu-verify"
    );
    assert!(
        !manifest
            .lines()
            .any(|l| l.trim_start().starts_with("default =") && l.contains("cad-lib")),
        "cad-lib stays off by default"
    );
    let deny = std::fs::read_to_string(root.join("deny.toml")).unwrap();
    assert!(
        deny.contains(&format!("allow-git = [\"{git}\"]")),
        "deny.toml allows {git}"
    );
    assert!(
        deny.contains("all-features = true"),
        "cargo deny checks the optional tree too"
    );
}

/// `jni` never enters the lock file, and the crates SikkatuCAD shares with Sikkatu
/// (`acadrust`, `openbim-ifc`) stay one version each: with `cad-lib` a second version
/// would be a second copy in the binary, and a file checked by one copy would be
/// opened by the other.
#[test]
fn cad_lib_one_copy_of_shared_crates_and_no_jni() {
    let lock = std::fs::read_to_string(root().join("Cargo.lock")).unwrap();
    let versions = |name: &str| -> Vec<String> {
        let head = format!("[[package]]\nname = \"{name}\"\nversion = \"");
        lock.match_indices(&head)
            .map(|(i, _)| {
                lock[i + head.len()..]
                    .split('"')
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
            .collect()
    };
    assert!(
        versions("jni").is_empty(),
        "jni is in Cargo.lock: {:?}",
        versions("jni")
    );
    for shared in ["acadrust", "openbim-ifc"] {
        let v = versions(shared);
        assert!(v.len() <= 1, "{shared} in Cargo.lock more than once: {v:?}");
    }
    assert_eq!(versions("cadbridge").len(), 1, "cadbridge is locked once");
}
