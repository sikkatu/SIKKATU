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
    // The owner's status page in Russian, a translation of docs/PROJECT_STATUS.md
    // linked from README.ru.md (owner decision).
    if rel == "docs/PROJECT_STATUS.ru.md" {
        return true;
    }
    // probe.dxf keeps its Cyrillic test content intact.
    rel == "spikes/dxf/out/probe.dxf"
}

/// Every Unicode block of the Cyrillic script, not only the basic one
/// (U+0400–U+04FF): the supplement and the extended blocks carry letters too.
fn is_cyrillic(c: char) -> bool {
    matches!(c,
        '\u{0400}'..='\u{052F}'
            | '\u{1C80}'..='\u{1C8F}'
            | '\u{2DE0}'..='\u{2DFF}'
            | '\u{A640}'..='\u{A69F}'
            | '\u{1E030}'..='\u{1E08F}')
}

fn has_cyrillic(text: &str) -> bool {
    text.chars().any(is_cyrillic)
}

#[test]
fn cyrillic_blocks_are_all_seen() {
    for c in [
        '\u{0416}',
        '\u{0501}',
        '\u{1C80}',
        '\u{2DE0}',
        '\u{A640}',
        '\u{1E030}',
    ] {
        assert!(has_cyrillic(&c.to_string()), "U+{:04X}", c as u32);
    }
    assert!(!has_cyrillic("plain ASCII, \u{4E2D}\u{6587}"));
}

#[test]
fn english_only() {
    let root: PathBuf = xtask::workspace_root();
    let mut bad: Vec<String> = Vec::new();
    for rel in xtask::walk_files(&root) {
        let s = rel.to_string_lossy().to_string();
        // `is_skipped` leaves out vendored `third_party/` for the licence check,
        // but the notes written there by people must be English too.
        if xtask::is_skipped(&rel) && !s.starts_with("third_party/") {
            continue;
        }
        if allowed(&s) {
            continue;
        }
        // The extension is the part after the last dot of the file name
        // (Path::extension), not a suffix of the whole path: `ends_with("sh")`
        // would also match a file named e.g. "brush".
        let lang_ext = std::path::Path::new(&s)
            .extension()
            .map(|e| LANG_EXT.contains(&e.to_string_lossy().as_ref()))
            .unwrap_or(false);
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

/// `tests/acceptance.tsv` (from PR 1.4 on) has the English header and `where` values.
#[test]
fn acceptance_header_is_english() {
    let root: PathBuf = xtask::workspace_root();
    let path = root.join("tests").join("acceptance.tsv");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return; // not created yet
    };
    if let Err(e) = xtask::tablet::parse_acceptance_tsv(&text) {
        panic!("tests/acceptance.tsv: {e}");
    }
}
