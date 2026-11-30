// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask refs-check [--pr N.M]` — verifies the reference-set registry
//! `tests/refs.tsv` against the files (section 17, rules 6 and 7).
//!
//! * Without `--pr`: rows whose PR phase is not later than `PHASE` (constant
//!   in `sikkatu-ops/src/lib.rs`), including rows prepared by the PR itself.
//! * With `--pr N.M`: rows whose PR number is not later than N.M; rows marked
//!   "создаёт PR" with exactly N.M are skipped (their files are created by
//!   that very PR).
//!
//! For each checked row: files matching the mask exist and are non-empty; for
//! kind Э a `SOURCE.md` with three keys exists. Missing items are listed,
//! exit code 1. The test `refs_tsv_valid` additionally checks format rules.

mod glob;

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
            eprintln!("использование: cargo xtask refs-check [--pr N.M]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    let phase = read_phase(&root);
    match check_all(&root, phase, pr_limit.as_deref()) {
        Ok(missing) if missing.is_empty() => {
            println!("refs-check: все наборы на месте");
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
                return Err(format!(
                    "строка 1: ждём 5 столбцов, в строке {}",
                    cols.len()
                ));
            }
            if cols != ["набор", "файлы", "вид", "готовит", "pr"] {
                return Err("строка 1: заголовок должен быть «набор файлы вид готовит pr»".into());
            }
            continue;
        }
        if cols.len() != 5 {
            return Err(format!(
                "строка {}: ждём 5 столбцов, в строке {}",
                i + 1,
                cols.len()
            ));
        }
        let row = Row {
            set: cols[0].to_string(),
            files: cols[1].split_whitespace().map(str::to_string).collect(),
            kind: cols[2].to_string(),
            prepares: cols[3].to_string(),
            pr: cols[4].to_string(),
        };
        rows.push(row);
    }
    Ok(rows)
}

/// Checks that the TSV itself follows rules 7 (used by tests `refs_tsv_valid`).
pub fn refs_tsv_problems(text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let rows = match parse_refs_tsv(text) {
        Ok(r) => r,
        Err(e) => return vec![e],
    };
    let mut seen: Vec<String> = Vec::new();
    for row in &rows {
        if !matches!(row.kind.as_str(), "Э" | "З" | "П" | "Р" | "О") {
            problems.push(format!(
                "набор «{}»: вид «{}» не из списка Э/З/П/Р/О",
                row.set, row.kind
            ));
        }
        let ok = crate::is_pr_number(&row.pr);
        if !ok {
            problems.push(format!("набор «{}»: PR «{}» не вида N.M", row.set, row.pr));
        } else if let Some(ph) = crate::pr_phase(&row.pr) {
            if ph > 9 {
                problems.push(format!("набор «{}»: фаза {} вне 0..9", row.set, ph));
            }
        }
        for mask in &row.files {
            if !(mask.starts_with("tests/") || mask.starts_with("data/")) {
                problems.push(format!(
                    "набор «{}»: маска «{}» ищет вне tests/ и data/",
                    row.set, mask
                ));
            }
            if seen.contains(mask) {
                problems.push(format!("набор «{}»: путь «{}» повторяется", row.set, mask));
            }
            seen.push(mask.clone());
        }
    }
    problems
}

/// Checks file presence for the selected rows; returns human messages.
pub fn check_all(
    root: &std::path::Path,
    phase: u32,
    pr_limit: Option<&str>,
) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(root.join("tests").join("refs.tsv"))
        .map_err(|e| format!("не удалось прочитать tests/refs.tsv: {e}"))?;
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
                    "набор «{}» (PR {}): нет файлов по маске {}",
                    row.set, row.pr, mask
                ));
            }
        }
        if row.kind == "Э" {
            // SOURCE.md is looked for in the catalogue of the first non-brace
            // literal file (or the first mask file) and up to tests/ or data/.
            if let Some(first) =
                glob::first_dir_candidate(root, &row.files).or_else(|| row.files.first().cloned())
            {
                if !glob::find_source_md(root, &first) {
                    out.push(format!(
                        "набор «{}» (PR {}): нет SOURCE.md с ключами Кто/Дата/Источник",
                        row.set, row.pr
                    ));
                }
            }
        }
    }
    Ok(out)
}

fn select_row(row: &Row, phase: u32, pr_limit: Option<&str>) -> bool {
    if let Some(limit) = pr_limit {
        let later = compare_pr(&row.pr, limit) == std::cmp::Ordering::Greater;
        if later {
            return false;
        }
        // Rows marked "создаёт PR" with exactly the requested PR are skipped.
        if row.pr == limit && row.prepares == "PR" {
            return false;
        }
        return true;
    }
    crate::pr_phase(&row.pr)
        .map(|ph| ph <= phase)
        .unwrap_or(false)
}

/// Compares PR numbers N.M numerically.
pub fn compare_pr(a: &str, b: &str) -> std::cmp::Ordering {
    let pa = (
        crate::pr_phase(a).unwrap_or(0),
        a.split('.')
            .nth(1)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0),
    );
    let pb = (
        crate::pr_phase(b).unwrap_or(0),
        b.split('.')
            .nth(1)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0),
    );
    pa.cmp(&pb)
}

/// `Ok(None)` — аргументов нет; `Ok(Some("N.M"))` — `--pr N.M`; всё остальное — ошибка
/// использования (код выхода 2), а не молчаливый успех.
fn parse_pr_arg(args: &[String]) -> Result<Option<String>, String> {
    let mut it = args.iter();
    let mut pr = None;
    while let Some(a) = it.next() {
        if a != "--pr" {
            return Err(format!("неизвестный аргумент «{a}»"));
        }
        let value = it.next().ok_or("после --pr нужен номер вида N.M")?;
        if !crate::is_pr_number(value) {
            return Err(format!("--pr «{value}»: ждём номер вида N.M, например 1.3"));
        }
        pr = Some(value.clone());
    }
    Ok(pr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pr_arg_is_strict() {
        assert_eq!(parse_pr_arg(&v(&[])), Ok(None));
        assert_eq!(parse_pr_arg(&v(&["--pr", "1.3"])), Ok(Some("1.3".into())));
        assert!(parse_pr_arg(&v(&["--pr"])).is_err());
        assert!(parse_pr_arg(&v(&["--pr", "abc"])).is_err());
        assert!(parse_pr_arg(&v(&["--pr", "1.2.3"])).is_err());
        assert!(parse_pr_arg(&v(&["--pr", "1."])).is_err());
        assert!(parse_pr_arg(&v(&["1.3"])).is_err());
    }
}
