// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask refs-check [--pr N.M]` — verifies the reference-set registry
//! `tests/refs.tsv` against the files (rules 6 and 7 of the tests chapter).
//!
//! * Without `--pr`: rows whose PR phase is not later than PHASE (constant in
//!   `sikkatu-ops/src/lib.rs`), including rows prepared by the PR itself.
//! * With `--pr N.M`: rows whose PR number is not later than N.M; rows marked
//!   "PR" in `prepared_by` with exactly N.M are skipped.
//!
//! For each checked row the mask files must exist and be non-empty; for kind
//! `ref` every expanded file must have a SOURCE.md with the keys Who, Date and
//! Source, searched up from the file, stopping at the first-level catalogue
//! under tests/ or data/. Missing items are listed, exit code 1 (2 on usage).

pub mod glob;

use crate::read_phase;

/// One registry row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub set: String,
    pub files: Vec<String>,
    pub kind: String,
    pub prepares: String,
    pub pr: String,
}

pub fn run(args: &[String]) -> i32 {
    let pr_limit = match parse_pr_arg(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("refs-check: {e}");
            eprintln!("usage: cargo xtask refs-check [--pr N.M]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    let phase = read_phase(&root);
    match check_all(&root, phase, pr_limit.as_deref()) {
        Ok(missing) if missing.is_empty() => {
            println!("refs-check: all reference sets in place");
            0
        }
        Ok(missing) => {
            for m in &missing {
                eprintln!("refs-check: {m}");
            }
            1
        }
        Err(e) => {
            eprintln!("refs-check: {e}");
            1
        }
    }
}

/// Parses `tests/refs.tsv`; returns rows or a format error message.
pub fn parse_refs_tsv(text: &str) -> Result<Vec<Row>, String> {
    let mut rows = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if i == 0 {
            if cols.len() != 5 {
                return Err(format!("row 1: expected 5 columns, got {}", cols.len()));
            }
            if cols != ["set", "files", "kind", "prepared_by", "pr"] {
                return Err("row 1: header must be set, files, kind, prepared_by, pr".into());
            }
            continue;
        }
        if cols.len() != 5 {
            return Err(format!(
                "row {}: expected 5 columns, got {}",
                i + 1,
                cols.len()
            ));
        }
        rows.push(Row {
            set: cols[0].to_string(),
            files: cols[1].split_whitespace().map(str::to_string).collect(),
            kind: cols[2].to_string(),
            prepares: cols[3].to_string(),
            pr: cols[4].to_string(),
        });
    }
    Ok(rows)
}

/// Allowed values of the `kind` column.
pub const KINDS: [&str; 5] = ["ref", "golden", "broken", "recorded", "sample"];

/// Allowed values of the `prepared_by` column (comma-separated list).
pub const PREPARERS: [&str; 4] = ["partner", "owner", "coder", "PR"];

/// Format checks for `tests/refs.tsv` (used by tests `refs_tsv_valid`).
pub fn refs_tsv_problems(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let rows = match parse_refs_tsv(text) {
        Ok(r) => r,
        Err(e) => return vec![e],
    };
    let mut seen: Vec<String> = Vec::new();
    for row in &rows {
        if !KINDS.contains(&row.kind.as_str()) {
            problems.push(format!(
                "set {}: kind {:?} is not one of {}",
                row.set,
                row.kind,
                KINDS.join("/")
            ));
        }
        for who in row.prepares.split(", ") {
            if !PREPARERS.contains(&who) {
                problems.push(format!(
                    "set {}: prepared_by {:?} is not one of {}",
                    row.set,
                    who,
                    PREPARERS.join("/")
                ));
            }
        }
        if row.prepares.is_empty() {
            problems.push(format!("set {}: prepared_by is empty", row.set));
        }
        if !crate::is_pr_number(&row.pr) {
            problems.push(format!("set {}: pr {:?} is not N.M", row.set, row.pr));
        } else if let Some(ph) = crate::pr_phase(&row.pr) {
            if ph > 9 {
                problems.push(format!("set {}: phase {} outside 0..9", row.set, ph));
            }
        }
        for mask in &row.files {
            if !(mask.starts_with("tests/") || mask.starts_with("data/")) {
                problems.push(format!(
                    "set {}: mask {:?} is outside tests/ and data/",
                    row.set, mask
                ));
            }
            for expanded in glob::expand_braces(mask) {
                if seen.contains(&expanded) {
                    problems.push(format!(
                        "set {}: path {:?} is repeated with another row",
                        row.set, expanded
                    ));
                }
                seen.push(expanded);
            }
        }
    }
    problems
}

/// Checks file presence and SOURCE.md for the selected rows.
pub fn check_all(
    root: &std::path::Path,
    phase: u32,
    pr_limit: Option<&str>,
) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(root.join("tests").join("refs.tsv"))
        .map_err(|e| format!("cannot read tests/refs.tsv: {e}"))?;
    let rows = parse_refs_tsv(&text)?;
    let mut out = Vec::new();
    for row in &rows {
        if !select_row(row, phase, pr_limit) {
            continue;
        }
        for mask in &row.files {
            let matches = glob::expand(root, mask);
            if matches.is_empty() {
                out.push(format!(
                    "set {} (PR {}): no files match mask {}",
                    row.set, row.pr, mask
                ));
            }
        }
        if row.kind == "ref" {
            for mask in &row.files {
                for m in glob::expand(root, mask) {
                    if !glob::find_source_md(root, &m) {
                        out.push(format!(
                            "set {}: {}: no SOURCE.md with Who/Date/Source",
                            row.set,
                            m.display()
                        ));
                    }
                }
            }
        }
    }
    Ok(out)
}

fn select_row(row: &Row, phase: u32, pr_limit: Option<&str>) -> bool {
    if let Some(limit) = pr_limit {
        if compare_pr(&row.pr, limit) == std::cmp::Ordering::Greater {
            return false;
        }
        // Rows prepared by the very PR (prepared_by contains "PR") with exactly
        // the requested number are skipped: that PR creates the files.
        let prepared_by_pr = row.prepares.split(", ").any(|p| p == "PR");
        return !(row.pr == limit && prepared_by_pr);
    }
    crate::pr_phase(&row.pr)
        .map(|ph| ph <= phase)
        .unwrap_or(false)
}

/// Compares PR numbers N.M numerically.
pub fn compare_pr(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> (u32, u32) {
        (
            crate::pr_phase(s).unwrap_or(0),
            s.split('.')
                .nth(1)
                .and_then(|m| m.parse().ok())
                .unwrap_or(0),
        )
    };
    split(a).cmp(&split(b))
}

/// `Ok(None)` — no args; `Ok(Some("N.M"))` — `--pr N.M`; anything else is a
/// usage error (exit code 2), never a silent success.
fn parse_pr_arg(args: &[String]) -> Result<Option<String>, String> {
    let mut it = args.iter();
    let mut pr = None;
    while let Some(a) = it.next() {
        if a != "--pr" {
            return Err(format!("unknown argument {a:?}"));
        }
        let value = it.next().ok_or("--pr needs an N.M number")?;
        if !crate::is_pr_number(value) {
            return Err(format!(
                "--pr {:?} is not an N.M number, for example 1.3",
                value
            ));
        }
        pr = Some(value.clone());
    }
    Ok(pr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-refs-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(p: &std::path::Path, content: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn src_md() -> String {
        let nl = char::from(10);
        format!(
            "Who: Test{}Date: 2026-01-01{}Source: Sikkatu reference set{}",
            nl, nl, nl
        )
    }

    #[test]
    fn source_md_found_per_expanded_file_under_ref() {
        let t = make_tmp("a");
        write(&t.join("tests/ref/ref-01/expected.json"), "{}");
        write(&t.join("tests/ref/ref-01/SOURCE.md"), &src_md());
        write(&t.join("tests/ref/ref-02/expected.json"), "{}");
        write(&t.join("tests/ref/ref-02/SOURCE.md"), &src_md());
        write(
            &t.join("tests/refs.tsv"),
            &refs_tsv("ref", "tests/ref/ref-{01..02}/expected.json"),
        );
        let missing = check_all(&t, 999, None).unwrap();
        assert!(missing.is_empty(), "got: {:?}", missing);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn source_md_missing_in_one_ref_directory_is_reported() {
        let t = make_tmp("b");
        write(&t.join("tests/ref/ref-01/expected.json"), "{}");
        write(&t.join("tests/ref/ref-01/SOURCE.md"), &src_md());
        write(&t.join("tests/ref/ref-02/expected.json"), "{}");
        write(
            &t.join("tests/refs.tsv"),
            &refs_tsv("ref", "tests/ref/ref-{01..02}/expected.json"),
        );
        let missing = check_all(&t, 999, None).unwrap();
        assert!(
            missing.iter().any(|m| m.contains("ref-02")),
            "got: {:?}",
            missing
        );
        let _ = std::fs::remove_dir_all(&t);
    }

    fn refs_tsv(kind: &str, mask: &str) -> String {
        let tab = char::from(9);
        let nl = char::from(10);
        let mut s = String::new();
        s.push_str(&format!(
            "set{t}files{t}kind{t}prepared_by{t}pr{n}",
            t = tab,
            n = nl
        ));
        s.push_str(&format!(
            "s1{t}{m}{t}{k}{t}coder{t}1.0{n}",
            t = tab,
            m = mask,
            k = kind,
            n = nl
        ));
        s
    }
}
