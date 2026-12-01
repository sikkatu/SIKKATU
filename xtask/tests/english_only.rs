// SPDX-License-Identifier: AGPL-3.0-or-later
//! Test `english_only`: no Cyrillic in tracked source/doc files outside
//! `data/`, except the owner README files in the root and `*.expected.*`
//! (those carry user-facing or expected-output content by design).
//! The Cyrillic probe strings inside `spikes/dxf` are written as `\u{...}`
//! escapes in the `.rs` sources, so this test applies to `.rs` as well.

use std::path::PathBuf;

/// Extensions tracked by the language rule (docs, sources, config).
const LANG_EXT: [&str; 7] = ["rs", "sh", "py", "toml", "yml", "yaml", "md"];

/// `true` when this tracked file is allowed to contain Cyrillic.
fn allowed(rel: &str) -> bool {
    if rel.starts_with("data/") {
        return true;
    }
    if rel.starts_with("README") && rel.ends_with(".md") && !rel.contains('/') {
        return true;
    }
    if rel.contains(".expected.") {
        return true;
    }
    // probe.dxf keeps its Cyrillic test content intact.
    rel == "spikes/dxf/out/probe.dxf"
}

fn has_cyrillic(text: &str) -> bool {
    text.chars().any(|c| ('\u{400}'..='\u{4FF}').contains(&c))
}

#[test]
fn english_only() {
    let root: PathBuf = xtask::workspace_root();
    let mut bad: Vec<String> = Vec::new();
    for rel in xtask::walk_files(&root) {
        if xtask::is_skipped(&rel) {
            continue;
        }
        let s = rel.to_string_lossy().to_string();
        if allowed(&s) {
            continue;
        }
        let lang_ext = LANG_EXT
            .iter()
            .any(|ext| s.ends_with(ext) || s.ends_with(&format!(".{ext}")));
        if !lang_ext {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(root.join(&rel)) {
            if has_cyrillic(&text) {
                bad.push(s);
            }
        }
    }
    if !bad.is_empty() {
        bad.sort();
        panic!(
            "Cyrillic found in tracked English-only files (translate to English or mark as expected test data):\n{}",
            bad.join("\n")
        );
    }
}

#[test]
fn registry_header_is_english() {
    let root: PathBuf = xtask::workspace_root();
    let text = std::fs::read_to_string(root.join("tests").join("refs.tsv")).expect("refs.tsv");
    let header = text.lines().next().unwrap_or("");
    assert_eq!(
        header, "set\tfiles\tkind\tprepared_by\tpr",
        "tests/refs.tsv header must use the English column names"
    );
}
