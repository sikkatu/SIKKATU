// SPDX-License-Identifier: AGPL-3.0-or-later
//! `s-suanpan-probe --suanpan DIR --label NAME --work DIR [--items 2,3,4,5,6,8,9]`
//!
//! Runs the spike items against one suanPan installation and prints a Markdown report.
//! Exit code 1 when an acceptance check fails, 2 on usage errors.

use std::path::PathBuf;
use std::process::ExitCode;

use s_suanpan_probe::items::{self, Ctx};
use s_suanpan_probe::{Report, Suanpan};

fn usage() -> ExitCode {
    eprintln!(
        "usage: s-suanpan-probe --suanpan DIR --label NAME --work DIR [--items 2,3,4,5,6,8,9]"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut dir = None;
    let mut label = None;
    let mut work = None;
    let mut list = "2,3,4,5,6,8,9".to_string();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--suanpan" => dir = it.next().cloned(),
            "--label" => label = it.next().cloned(),
            "--work" => work = it.next().cloned(),
            "--items" => match it.next() {
                Some(v) => list = v.clone(),
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    let (Some(dir), Some(label), Some(work)) = (dir, label, work) else {
        return usage();
    };
    let sp = match Suanpan::locate(&PathBuf::from(&dir), &label) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("s-suanpan-probe: {e}");
            return ExitCode::from(2);
        }
    };
    let work = PathBuf::from(work).join(&label);
    if let Err(e) = std::fs::create_dir_all(&work) {
        eprintln!("s-suanpan-probe: {}: {e}", work.display());
        return ExitCode::from(2);
    }
    let mut report = Report::default();
    report.line(&format!("# suanPan `{label}`: `{}`", sp.launcher.display()));
    report.line("");
    {
        let mut ctx = Ctx {
            sp: &sp,
            work: work.clone(),
            report: &mut report,
        };
        for item in list.split(',').map(str::trim) {
            match item {
                "2" => items::item2(&mut ctx),
                "3" => items::item3(&mut ctx),
                "4" => items::item4(&mut ctx),
                "5" => items::item5(&mut ctx),
                "6" => items::item6(&mut ctx),
                "8" => items::item8(&mut ctx),
                "9" => items::item9(&mut ctx),
                _ => {
                    eprintln!("s-suanpan-probe: unknown item {item}");
                    return ExitCode::from(2);
                }
            }
        }
    }
    let failures: Vec<String> = report
        .failures()
        .iter()
        .map(|c| format!("item {}: {}", c.item, c.what))
        .collect();
    report.line("## Acceptance checks");
    report.line("");
    if failures.is_empty() {
        report.line(&format!(
            "All {} acceptance checks pass.",
            report.checks.iter().filter(|c| c.acceptance).count()
        ));
    } else {
        report.line(&format!("{} acceptance checks fail:", failures.len()));
        report.line("");
        for f in &failures {
            report.line(&format!("- {f}"));
        }
    }
    print!("{}", report.text);
    if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
