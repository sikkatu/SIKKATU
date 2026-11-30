// SPDX-License-Identifier: AGPL-3.0-or-later
//! Mask expansion for `refs-check` (section 17, rule 6): `*` and `?` as in
//! `glob`; `{a,b}` and `{01..10}` (zero-padded ranges) expand here. An
//! expanded path without `*`/`?` must exist and be non-empty; with them — at
//! least one matching non-empty file; a catalogue is non-empty when at any
//! depth it has a non-empty file.

use std::path::{Path, PathBuf};

/// Expands brace expressions in a mask into concrete masks.
pub fn expand_braces(mask: &str) -> Vec<String> {
    let open = match mask.find('{') {
        Some(o) => o,
        None => return vec![mask.to_string()],
    };
    let close = match mask[open..].find('}') {
        Some(c) => open + c,
        None => return vec![mask.to_string()],
    };
    let inner = &mask[open + 1..close];
    let variants: Vec<String> = if let Some((a, b)) = inner.split_once("..") {
        // Numeric range with optional zero padding, e.g. 01..10.
        let parse = |s: &str| -> Option<(u32, usize)> {
            let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                return None;
            }
            digits.parse::<u32>().ok().map(|v| (v, digits.len()))
        };
        match (parse(a), parse(b)) {
            (Some((lo, pad)), Some((hi, _))) if lo <= hi => (lo..=hi)
                .map(|n| format!("{:0>width$}", n, width = pad))
                .collect(),
            _ => vec![inner.to_string()],
        }
    } else {
        inner.split(',').map(str::to_string).collect()
    };
    let mut out = Vec::new();
    for v in variants {
        let expanded = format!("{}{}{}", &mask[..open], v, &mask[close + 1..]);
        out.extend(expand_braces(&expanded));
    }
    out
}

/// Checks a single simple glob (with `*`/`?`) against a relative path.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    match_here(pattern.as_bytes(), path.as_bytes())
}

/// Как в `glob`: `*` и `?` не заходят за `/` (то есть не выходят за один элемент пути).
fn match_here(pat: &[u8], txt: &[u8]) -> bool {
    if pat.is_empty() {
        return txt.is_empty();
    }
    if pat[0] == b'*' {
        // Skip consecutive stars.
        let mut i = 0;
        while i < pat.len() && pat[i] == b'*' {
            i += 1;
        }
        let rest = &pat[i..];
        let mut j = 0;
        loop {
            if match_here(rest, &txt[j..]) {
                return true;
            }
            if j == txt.len() || txt[j] == b'/' {
                return false;
            }
            j += 1;
        }
    }
    if txt.is_empty() {
        return false;
    }
    if (pat[0] == b'?' && txt[0] != b'/') || pat[0] == txt[0] {
        return match_here(&pat[1..], &txt[1..]);
    }
    false
}

/// Non-empty matching files (relative paths) for a full mask.
pub fn expand(root: &Path, mask: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for m in expand_braces(mask) {
        if !m.contains('*') && !m.contains('?') {
            let p = root.join(&m);
            if is_nonempty_file(&p) || (p.is_dir() && dir_has_content(&p)) {
                out.push(PathBuf::from(&m));
            }
            continue;
        }
        // Маска с `*`/`?` может попасть и в файл, и в каталог (`tests/fixtures/bad/*`):
        // каталог считается найденным, если в нём на любой глубине есть непустой файл.
        let files = crate::walk_files(root);
        let dirs = crate::walk_dirs(root);
        for rel in files.into_iter().chain(dirs) {
            if !glob_match(&m, &rel.to_string_lossy()) {
                continue;
            }
            let full = root.join(&rel);
            if is_nonempty_file(&full) || (full.is_dir() && dir_has_content(&full)) {
                out.push(rel);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// First path segment (candidate catalogue) of the first non-brace mask.
pub fn first_dir_candidate(root: &Path, files: &[String]) -> Option<String> {
    for f in files {
        if f.contains('{') {
            continue;
        }
        // Take the directory of the first expanded literal path.
        let p = root.join(f);
        if let Some(parent) = p.parent() {
            if parent.exists() {
                return Some(f.clone());
            }
        }
    }
    None
}

/// `SOURCE.md` lookup for kind Э: in the catalogue of the file's mask and up
/// to `tests/` or `data/` inclusive. Must contain the keys Кто, Дата, Источник.
pub fn find_source_md(root: &Path, file_mask: &str) -> bool {
    // Catalogue = literal directory of the mask without single file name.
    let mut dir = root.join(file_mask);
    if dir.is_file()
        || file_mask.contains('*')
        || file_mask.contains('?')
        || file_mask.contains('{')
    {
        dir = root.join(file_mask).parent().unwrap_or(root).to_path_buf();
    }
    // Walk up until (and including) tests/ or data/; also allow the root of those.
    let mut cur = dir.clone();
    loop {
        let cand = cur.join("SOURCE.md");
        if is_nonempty_file(&cand) && source_md_ok(&cand) {
            return true;
        }
        let name = cur.file_name().map(|n| n.to_string_lossy().to_string());
        if name.as_deref() == Some("tests") || name.as_deref() == Some("data") {
            // Checked the boundary catalogue itself already; stop after it.
            return false;
        }
        if !cur.pop() || cur == root {
            // Also allow SOURCE.md directly in tests/ or data/ root.
            if root.join("tests").join("SOURCE.md").is_file() {
                return true;
            }
            return false;
        }
        if !cur.starts_with(root) {
            return false;
        }
    }
}

fn source_md_ok(path: &Path) -> bool {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut kto = false;
    let mut data = false;
    let mut ist = false;
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Кто:") {
            if !rest.trim().is_empty() {
                kto = true;
            }
        }
        if let Some(rest) = l.strip_prefix("Дата:") {
            if !rest.trim().is_empty() {
                data = true;
            }
        }
        if let Some(rest) = l.strip_prefix("Источник:") {
            if !rest.trim().is_empty() {
                ist = true;
            }
        }
    }
    kto && data && ist
}

pub fn is_nonempty_file(p: &Path) -> bool {
    p.is_file() && std::fs::metadata(p).map(|m| m.len() > 0).unwrap_or(false)
}

pub fn dir_has_content(dir: &Path) -> bool {
    walk_check(dir)
}

fn walk_check(dir: &Path) -> bool {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if walk_check(&path) {
                    return true;
                }
            } else if is_nonempty_file(&path) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_does_not_cross_slash() {
        assert!(glob_match("tests/a/*.json", "tests/a/x.json"));
        assert!(!glob_match("tests/a/*.json", "tests/a/b/x.json"));
        assert!(glob_match("tests/*/x.json", "tests/a/x.json"));
        assert!(!glob_match("tests/*/x.json", "tests/a/b/x.json"));
        assert!(!glob_match("tests/a?x", "tests/a/x"));
        assert!(glob_match("tests/a?x", "tests/abx"));
    }

    #[test]
    fn braces_and_ranges() {
        assert_eq!(
            expand_braces("tests/ref/ref-{01..03}/hand.md"),
            vec![
                "tests/ref/ref-01/hand.md",
                "tests/ref/ref-02/hand.md",
                "tests/ref/ref-03/hand.md"
            ]
        );
        assert_eq!(
            expand_braces("data/th-{materials,piles}.json"),
            vec!["data/th-materials.json", "data/th-piles.json"]
        );
    }

    #[test]
    fn star_matches_directory_with_nested_file() {
        let tmp = std::env::temp_dir().join(format!("xtask-glob-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("tests/bad/one/deep")).unwrap();
        std::fs::write(tmp.join("tests/bad/one/deep/f.json"), "{}").unwrap();
        std::fs::create_dir_all(tmp.join("tests/empty/dir")).unwrap();
        assert!(!expand(&tmp, "tests/bad/*").is_empty());
        assert!(expand(&tmp, "tests/bad/*.json").is_empty());
        assert!(expand(&tmp, "tests/empty/*").is_empty());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
