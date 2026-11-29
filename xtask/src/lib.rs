// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared helpers for the `cargo xtask` commands and their acceptance tests.

pub mod layering;
pub mod refs;
pub mod schema;
pub mod tablet;

use std::path::{Path, PathBuf};

/// Workspace root = the directory containing the root `Cargo.toml`.
pub fn workspace_root() -> PathBuf {
    let mut dir = std::env::current_dir().expect("cwd");
    loop {
        if dir.join("Cargo.toml").is_file()
            && std::fs::read_to_string(dir.join("Cargo.toml"))
                .map(|s| s.contains("[workspace]"))
                .unwrap_or(false)
        {
            return dir;
        }
        if !dir.pop() {
            panic!("не найден корневой Cargo.toml рабочего пространства");
        }
    }
}

/// Current project phase read from `sikkatu-ops/src/lib.rs`
/// (`pub const PHASE: u32 = N;`).
pub fn read_phase(root: &Path) -> u32 {
    let src = root.join("sikkatu-ops/src/lib.rs");
    let text = std::fs::read_to_string(&src).expect("нет sikkatu-ops/src/lib.rs");
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("pub const PHASE: u32 =") {
            let digits: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            return digits.parse().expect("PHASE — не число");
        }
    }
    panic!("в sikkatu-ops/src/lib.rs нет строки pub const PHASE: u32 = …;");
}

/// All files under `root`, as paths relative to `root`, sorted for stability.
pub fn walk_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect(root, root, &mut out);
    out.sort();
    out
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_path_buf());
        }
    }
}

/// Paths (relative to root) skipped by repository-wide file scans.
pub fn is_skipped(rel: &Path) -> bool {
    let s = rel.to_string_lossy();
    s.starts_with(".git/")
        || s.starts_with("target/")
        || s.starts_with("third_party/") || s.contains("/target/") || s.ends_with(".log")
        || s == "LICENSE"
}

/// Phase of a PR number like `N.M` (the integer before the dot).
pub fn pr_phase(pr: &str) -> Option<u32> {
    pr.split('.').next()?.parse().ok()
}
