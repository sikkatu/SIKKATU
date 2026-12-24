// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask tablet-report --pr N.M` runs every command of PR N.M marked
//! `tablet` in `tests/acceptance.tsv` and writes `tablet-report-N.M.md` with
//! exit code, seconds and peak memory of each. The project must not change.
//! Rows come from `tests/acceptance.tsv` with the English header
//! `pr<TAB>where<TAB>command<TAB>expected` and `where` values
//! `ci`, `tablet`, `manual`, `key`.
//!
//! Peak memory is the process tree high-water mark (`ru_maxrss` via `wait4`),
//! reported in MiB. If any command exits non-zero the report is still written
//! but the whole run fails with exit code 1.
use std::path::Path;

/// One row of `tests/acceptance.tsv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub pr: String,
    pub where_: String,
    pub command: String,
    pub expected: String,
}

/// Allowed `where` column values.
pub const WHERE_VALUES: [&str; 4] = ["ci", "tablet", "manual", "key"];

/// The single tab column separator, built without a literal tab escape.
pub const STR_TAB: &str = "\u{9}";

/// Parses `tests/acceptance.tsv`: exact English header, exact four columns
/// per row, `where` limited to the four known values. Any violation is an
/// error naming the offending line; `run_in` then exits with code 1.
pub fn parse_acceptance_tsv(text: &str) -> Result<Vec<Row>, String> {
    let mut rows: Vec<Row> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i == 0 {
            let want = ["pr", "where", "command", "expected"].join(STR_TAB);
            if line != want {
                return Err(format!(
                    "bad header line 1: expected {}, got {}",
                    want, line
                ));
            }
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let cols: Vec<&str> = line.split(STR_TAB).collect();
        if cols.len() != 4 {
            return Err(format!(
                "line {}: expected 4 columns, got {}",
                i + 1,
                cols.len()
            ));
        }
        if !WHERE_VALUES.contains(&cols[1]) {
            return Err(format!("line {}: unknown where value {}", i + 1, cols[1]));
        }
        rows.push(Row {
            pr: cols[0].to_string(),
            where_: cols[1].to_string(),
            command: cols[2].to_string(),
            expected: cols[3].to_string(),
        });
    }
    Ok(rows)
}

/// A written report must never be committed by accident. `checks` whether
/// the file name matches any ignore pattern in `.gitignore` (simple glob).
pub fn report_is_ignored(gitignore_text: &str, report_name: &str) -> bool {
    gitignore_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("#"))
        .any(|pat| crate::refs::glob::glob_match(pat, report_name))
}

/// `true` when the workspace `.gitignore` carries the `tablet-report-*.md` rule.
pub fn workspace_gitignore_ignores_reports(root: &Path) -> bool {
    std::fs::read_to_string(root.join(".gitignore"))
        .map(|t| report_is_ignored(&t, "tablet-report-9.9.md"))
        .unwrap_or(false)
}
fn parse_pr_arg(args: &[String]) -> Option<String> {
    let i = args.iter().position(|a| a == "--pr")?;
    let value = args.get(i + 1)?;
    crate::is_pr_number(value).then(|| value.clone())
}

/// Exit code written to the report when the command could not be started.
const SPAWN_FAILED: i32 = 127;

/// Runs `cmd` through `sh -c` in `root`, as [`measured`] does.
fn run_command(root: &std::path::Path, cmd: &str) -> (i32, f64, f64) {
    let mut sh = std::process::Command::new("sh");
    sh.arg("-c")
        .arg(cmd)
        .current_dir(root)
        .stdin(std::process::Stdio::null());
    measured(sh, cmd)
}

/// Runs a command to its end: exit code, wall seconds, peak memory of this
/// child alone (KiB of `ru_maxrss` converted to MiB), collected with `wait4`
/// per child so one command cannot inherit another's peak. A child begins with
/// what its parent holds: the parent of a measured one should hold little.
///
/// A command that cannot be started or reaped is a failure (exit code 127 or
/// -1 in the report), never a silent success.
pub fn measured(mut command: std::process::Command, cmd: &str) -> (i32, f64, f64) {
    let start = std::time::Instant::now();
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("cannot start `{cmd}`: {e}");
            return (SPAWN_FAILED, start.elapsed().as_secs_f64(), 0.0);
        }
    };
    let pid = child.id() as libc::pid_t;
    let mut wstatus: libc::c_int = 0;
    // The only `unsafe` in xtask. SAFETY: `wait4` waits for this one `pid`, a
    // live child of this process that no other code reaps (the `Child` handle
    // is not waited on before this call, and other threads, such as parallel
    // tests, wait only for their own pids); `wstatus` and `usage` are stack
    // locals that outlive the call, and an all-zero `rusage` is a valid value
    // of that plain C struct. EINTR is retried; any other error comes back as
    // `rc == -1` and is handled below.
    #[allow(unsafe_code)]
    let (rc, peak_kib) = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        let rc = loop {
            let rc = libc::wait4(pid, &mut wstatus, 0, &mut usage);
            if rc == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break rc;
        };
        (rc, usage.ru_maxrss)
    };
    if rc != pid {
        eprintln!(
            "wait4 failed for `{cmd}`: {}",
            std::io::Error::last_os_error()
        );
        return (-1, start.elapsed().as_secs_f64(), 0.0);
    }
    let secs = start.elapsed().as_secs_f64();
    // The child has been reaped by `wait4` above; `try_wait` only tells the
    // handle so it does not look like a zombie to the linter (it returns
    // Err(ECHILD) and is ignored).
    let _ = child.try_wait();
    let status = if libc::WIFEXITED(wstatus) {
        libc::WEXITSTATUS(wstatus)
    } else if libc::WIFSIGNALED(wstatus) {
        128 + libc::WTERMSIG(wstatus)
    } else {
        -1
    };
    (status, secs, peak_kib as f64 / 1024.0)
}

/// Runs the `tablet` commands of PR `pr` from `tests/acceptance.tsv` and
/// writes `tablet-report-{pr}.md`. Missing file or parse error -> exit 1;
/// no rows -> report note, exit 0; any failing command -> exit 1 after the
/// full report is written.
pub fn run_in(root: &std::path::Path, pr: &str) -> i32 {
    let text = match std::fs::read_to_string(root.join("tests/acceptance.tsv")) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("tablet-report: cannot read tests/acceptance.tsv: {e}");
            return 1;
        }
    };
    let rows = match parse_acceptance_tsv(&text) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("tablet-report: tests/acceptance.tsv: {e}");
            return 1;
        }
    };
    let report_path = root.join(format!("tablet-report-{pr}.md"));
    let picked: Vec<&Row> = rows
        .iter()
        .filter(|r| r.pr == pr && r.where_ == "tablet")
        .collect();
    let mut body = format!("# Tablet report for PR {pr}\n\n");
    if picked.is_empty() {
        body.push_str("No tablet commands for this PR.\n");
        if std::fs::write(&report_path, &body).is_err() {
            return 1;
        }
        println!("tablet-report: no tablet commands for PR {pr}");
        return 0;
    }
    body.push_str("| command | exit code | seconds | peak memory (MiB) |\n");
    body.push_str("| --- | --- | --- | --- |\n");
    let mut failed = false;
    for row in &picked {
        let (code, secs, peak) = run_command(root, &row.command);
        if code != 0 {
            failed = true;
        }
        // A `|` inside the command would break the markdown table row.
        let cmd_cell = row.command.replace('|', "\\|");
        body.push_str(&format!(
            "| `{}` | {} | {:.3} | {:.1} |\n",
            cmd_cell, code, secs, peak
        ));
    }
    if std::fs::write(&report_path, &body).is_err() {
        eprintln!("tablet-report: cannot write {}", report_path.display());
        return 1;
    }
    println!("tablet-report: wrote {}", report_path.display());
    if failed {
        1
    } else {
        0
    }
}

/// Entry point of `cargo xtask tablet-report --pr N.M`.
pub fn run(args: &[String]) -> i32 {
    match parse_pr_arg(args) {
        Some(pr) => run_in(&crate::workspace_root(), &pr),
        None => {
            eprintln!("tablet-report: --pr N.M is required");
            2
        }
    }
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

    fn tsv(rows: &[(&str, &str, &str, &str)]) -> String {
        let mut s = ["pr", "where", "command", "expected"].join(STR_TAB);
        s.push(char::from(10));
        for (pr, w, cmd, exp) in rows {
            s.push_str(&[*pr, *w, *cmd, *exp].join(STR_TAB));
            s.push(char::from(10));
        }
        s
    }

    #[test]
    fn missing_acceptance_tsv_fails_with_code_one() {
        let t = tmp("no-file");
        assert_eq!(run_in(&t, "9.9"), 1);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn bad_header_is_reported_with_code_one() {
        let t = tmp("bad-header");
        std::fs::write(
            t.join("tests/acceptance.tsv"),
            "pr,where,command,expected\n",
        )
        .unwrap();
        assert_eq!(run_in(&t, "9.9"), 1);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn row_with_three_columns_is_reported() {
        let t = tmp("three-col");
        let mut s = ["pr", "where", "command", "expected"].join(STR_TAB);
        s.push(char::from(10));
        s.push_str(&["9.9", "tablet", "true"].join(STR_TAB));
        s.push(char::from(10));
        std::fs::write(t.join("tests/acceptance.tsv"), s).unwrap();
        assert_eq!(run_in(&t, "9.9"), 1);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn unknown_where_value_is_reported() {
        let t = tmp("where-phone");
        std::fs::write(
            t.join("tests/acceptance.tsv"),
            tsv(&[("9.9", "phone", "true", "ok")]),
        )
        .unwrap();
        assert_eq!(run_in(&t, "9.9"), 1);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn failing_command_writes_full_report_and_exit_one() {
        let t = tmp("fail-one");
        std::fs::write(
            t.join("tests/acceptance.tsv"),
            tsv(&[
                ("9.9", "tablet", "true", "ok"),
                ("9.9", "tablet", "false", "ok"),
            ]),
        )
        .unwrap();
        assert_eq!(run_in(&t, "9.9"), 1);
        let report = std::fs::read_to_string(t.join("tablet-report-9.9.md")).unwrap();
        assert!(report.contains("`true`"), "report: {report}");
        assert!(report.contains("`false`"), "report: {report}");
        let _ = std::fs::remove_dir_all(&t);
    }

    /// A child begins with what its parent holds, and the tests beside this one hold tens of
    /// megabytes: the big command takes far more than they do.
    #[test]
    fn peak_memory_is_recorded_in_mib() {
        let t = tmp("peak-mem");
        let big = "x=$(head -c 160000000 /dev/zero | tr '\\0' a); echo ${#x}";
        std::fs::write(
            t.join("tests/acceptance.tsv"),
            tsv(&[
                ("9.9", "tablet", big, "ok"),
                ("9.9", "tablet", "true", "ok"),
            ]),
        )
        .unwrap();
        assert_eq!(run_in(&t, "9.9"), 0);
        let report = std::fs::read_to_string(t.join("tablet-report-9.9.md")).unwrap();
        let mut peaks: Vec<f64> = Vec::new();
        for line in report.lines() {
            if line.starts_with("| `") {
                let cells: Vec<&str> = line.split(" | ").collect();
                if let Some(v) = cells.get(3) {
                    peaks.push(v.trim().trim_end_matches('|').trim().parse().unwrap());
                }
            }
        }
        assert_eq!(peaks.len(), 2, "report: {report}");
        assert!(
            peaks[0] >= 150.0,
            "big command peak {} MiB, report: {report}",
            peaks[0]
        );
        assert!(
            peaks[1] < 150.0,
            "true peak {} MiB, report: {report}",
            peaks[1]
        );
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn command_that_cannot_start_is_a_failure() {
        let missing =
            std::env::temp_dir().join(format!("xtask-tablet-no-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&missing);
        let (code, _, peak) = run_command(&missing, "true");
        assert_eq!(code, SPAWN_FAILED);
        assert_eq!(peak, 0.0);
    }

    #[test]
    fn exit_code_and_signal_are_reported() {
        let t = tmp("codes");
        assert_eq!(run_command(&t, "exit 3").0, 3);
        assert_eq!(run_command(&t, "kill -9 $$").0, 128 + 9);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn report_files_are_gitignored() {
        let rule = "tablet-report-*.md";
        let with_rule = rule;
        assert!(report_is_ignored(with_rule, "tablet-report-9.9.md"));
        assert!(!report_is_ignored("*.log", "tablet-report-9.9.md"));
        let t = tmp("ignored");
        std::fs::write(t.join(".gitignore"), rule).unwrap();
        assert!(workspace_gitignore_ignores_reports(&t));
        std::fs::write(t.join(".gitignore"), "*.log").unwrap();
        assert!(!workspace_gitignore_ignores_reports(&t));
        let _ = std::fs::remove_dir_all(&t);
    }
    #[test]
    fn pr_without_rows_reports_nothing_to_do() {
        let t = tmp("no-rows");
        std::fs::write(
            t.join("tests/acceptance.tsv"),
            tsv(&[("1.1", "tablet", "true", "ok")]),
        )
        .unwrap();
        assert_eq!(run_in(&t, "9.9"), 0);
        let report = std::fs::read_to_string(t.join("tablet-report-9.9.md")).unwrap();
        assert!(report.contains("No tablet commands"), "report: {report}");
        let _ = std::fs::remove_dir_all(&t);
    }
}
