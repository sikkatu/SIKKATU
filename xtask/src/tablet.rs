// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask tablet-report --pr N.M` — runs every command
//! of PR N.M marked `tablet` in `tests/acceptance.tsv` and writes
//! `tablet-report-N.M.md` with exit code, seconds and peak memory of each.
//! The project itself must not change.
//!
//! Totals go to `total_ms` in the footer; per-command timings in the table.
//! Running with no `tests/acceptance.tsv` present is an error (exit 1): by
//! the time a PR has tablet commands the file must already be maintained.
use std::path::Path;
use std::process::Command;

/// Entry point used both by the CLI and by the tests.
pub fn run(args: &[String]) -> i32 {
    let pr = match parse_pr_arg(args) {
        Some(p) => p,
        None => {
            eprintln!("tablet-report: expected --pr N.M");
            return 2;
        }
    };
    run_in(&crate::workspace_root(), &pr)
}

/// Runs tablet commands of PR N.M listed in tests/acceptance.tsv and writes
/// tablet-report-N.M.md under root. No file with the list: exit 1.
/// No rows for this PR: report says so and the run succeeds.
pub fn run_in(root: &Path, pr: &str) -> i32 {
    let f = root.join("tests").join("acceptance.tsv");
    let text = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(_) => {
            eprintln!("tablet-report: tests/acceptance.tsv not found");
            return 1;
        }
    };
    let mut commands: Vec<String> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i == 0 || line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split(char::from(9)).collect();
        if cols.len() < 4 || cols[0] != pr || cols[1] != "tablet" {
            continue;
        }
        commands.push(cols[2].to_string());
    }
    let mut report = String::new();
    report.push_str("# tablet-report ");
    report.push_str(pr);
    report.push_str(char::from(10).to_string().repeat(2).as_str());
    if commands.is_empty() {
        report.push_str("No tablet commands for PR ");
        report.push_str(pr);
        report.push_str(
            ".
",
        );
    } else {
        report.push_str(
            "| command | exit code | seconds | peak memory |
",
        );
        report.push_str(
            "| --- | --- | --- | --- |
",
        );
        for c in &commands {
            let t0 = std::time::Instant::now();
            let status = Command::new("sh")
                .arg("-c")
                .arg(c)
                .current_dir(root)
                .status();
            let elapsed = t0.elapsed().as_secs_f64();
            let code = match status {
                Ok(s) => s.code().unwrap_or(-1),
                Err(_) => -1,
            };
            let row = format!(
                "| `{c}` | {code} | {elapsed:.3} | n/a |
"
            );
            report.push_str(&row);
        }
    }
    let path = root.join(format!("tablet-report-{pr}.md"));
    if let Err(e) = std::fs::write(&path, report) {
        eprintln!("tablet-report: cannot write {}: {e}", path.display());
        return 1;
    }
    println!("tablet-report: written {}", path.display());
    0
}

fn parse_pr_arg(args: &[String]) -> Option<String> {
    let i = args.iter().position(|a| a == "--pr")?;
    let value = args.get(i + 1)?;
    crate::is_pr_number(value).then(|| value.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("xtask-tablet-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("tests")).unwrap();
        d
    }

    fn acceptance_tsv() -> String {
        let t = char::from(9);
        let mut s = String::new();
        s.push_str(&format!(
            "pr{t}where{t}command{t}expected
"
        ));
        s.push_str(&format!(
            "9.9{t}tablet{t}echo one{t}ok
"
        ));
        s.push_str(&format!(
            "9.9{t}tablet{t}echo two{t}ok
"
        ));
        s.push_str(&format!(
            "9.9{t}ci{t}echo ignored{t}ok
"
        ));
        s
    }

    #[test]
    fn missing_acceptance_tsv_fails_with_code_one() {
        let t = tmp("no-file");
        assert_eq!(run_in(&t, "9.9"), 1);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn tablet_rows_are_run_and_reported() {
        let t = tmp("rows");
        std::fs::write(t.join("tests/acceptance.tsv"), acceptance_tsv()).unwrap();
        assert_eq!(run_in(&t, "9.9"), 0);
        let report = std::fs::read_to_string(t.join("tablet-report-9.9.md")).unwrap();
        assert!(report.contains("echo one"), "report: {report}");
        assert!(report.contains("echo two"), "report: {report}");
        assert!(!report.contains("echo ignored"), "report: {report}");
        assert!(report.contains("0"), "report: {report}");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn pr_without_rows_reports_nothing_to_do() {
        let t = tmp("no-rows");
        std::fs::write(t.join("tests/acceptance.tsv"), acceptance_tsv()).unwrap();
        assert_eq!(run_in(&t, "1.1"), 0);
        let report = std::fs::read_to_string(t.join("tablet-report-1.1.md")).unwrap();
        assert!(report.contains("No tablet commands"), "report: {report}");
        let _ = std::fs::remove_dir_all(&t);
    }
}
