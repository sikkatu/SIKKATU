// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shared helpers for the `cargo xtask` commands and their acceptance tests.

pub mod back;
pub mod brief;
pub mod cad_record;
pub mod chain;
pub mod chat;
pub mod design;
pub mod export_check;
pub mod geology;
pub mod ifc_golden;
pub mod layering;
pub mod licences;
pub mod loads;
pub mod look;
pub mod mep;
pub mod mutants;
pub mod operit;
pub mod pile;
pub mod plan;
pub mod rafters;
pub mod refs;
pub mod schema;
pub mod second;
pub mod section;
pub mod sizes;
pub mod sketch;
pub mod smoke;
pub mod solve;
pub mod structure;
pub mod tablet;
pub mod trace;
pub mod vendor;
pub mod verify_golden;
pub mod vrf;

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
            panic!("workspace root Cargo.toml not found");
        }
    }
}

/// Current project phase read from `sikkatu-ops/src/lib.rs`
/// (`pub const PHASE: u32 = N;`).
pub fn read_phase(root: &Path) -> u32 {
    let src = root.join("sikkatu-ops/src/lib.rs");
    let text = std::fs::read_to_string(&src).expect("sikkatu-ops/src/lib.rs not found");
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("pub const PHASE: u32 =") {
            let digits: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            return digits.parse().expect("PHASE is not a number");
        }
    }
    panic!("sikkatu-ops/src/lib.rs has no line pub const PHASE: u32 = ...;");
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
            // Skip `.git` and `target`: no project files there, and after a build
            // `target/` holds tens of thousands of files.
            if is_pruned_dir(&entry.file_name().to_string_lossy()) {
                continue;
            }
            collect(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_path_buf());
        }
    }
}

/// Catalogues that the file walk skips.
fn is_pruned_dir(name: &str) -> bool {
    name == ".git" || name == "target"
}

/// All directories under `root` (relative paths), pruned like `walk_files`.
pub fn walk_dirs(root: &Path) -> Vec<PathBuf> {
    fn go(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() && !is_pruned_dir(&entry.file_name().to_string_lossy()) {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
                go(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    go(root, root, &mut out);
    out.sort();
    out
}

/// Paths (relative to root) skipped by repository-wide file scans.
pub fn is_skipped(rel: &Path) -> bool {
    let s = rel.to_string_lossy();
    s.starts_with(".git/")
        || s.starts_with("target/")
        || s.starts_with("third_party/")
        || s.contains("/target/")
        || s.ends_with(".log")
        || s == "LICENSE"
}

/// `true` if the string is a PR number of the form `N.M` (both parts non-empty decimals).
pub fn is_pr_number(s: &str) -> bool {
    let mut it = s.split('.');
    let (a, b, c) = (it.next(), it.next(), it.next());
    matches!((a, b, c), (Some(a), Some(b), None)
        if !a.is_empty() && !b.is_empty()
            && a.bytes().all(|x| x.is_ascii_digit())
            && b.bytes().all(|x| x.is_ascii_digit()))
}

/// Phase of a PR number like `N.M` (the integer before the dot).
pub fn pr_phase(pr: &str) -> Option<u32> {
    pr.split('.').next()?.parse().ok()
}
