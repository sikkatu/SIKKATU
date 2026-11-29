// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask tablet-report --pr N.M` — runs every command of PR N.M that is
//! marked "планшет" (section 16, rule 5) and writes `tablet-report-N.M.md`
//! with exit code, seconds and peak memory of each. The project must not
//! change. The per-PR tablet command table arrives with phase 2 PRs; until
//! then the report states that the PR has no tablet commands and succeeds.

pub fn run(args: &[String]) -> i32 {
    let pr = match parse_pr_arg(args) {
        Some(p) => p,
        None => {
            eprintln!("tablet-report: нужен --pr N.M, например: tablet-report --pr 1.1");
            return 2;
        }
    };
    let root = crate::workspace_root();
    let commands: Vec<String> = Vec::new();
    let mut report = String::new();
    report.push_str(&format!("# tablet-report {pr}\n\n"));
    if commands.is_empty() {
        report.push_str("Команд с пометкой «планшет» у этого PR нет — выполнять нечего.\n");
    } else {
        report.push_str("| Команда | Код выхода | Секунды | Пиковая память |\n");
        report.push_str("| --- | --- | --- | --- |\n");
        for c in &commands {
            report.push_str(&format!("| `{c}` | — | — | — |\n"));
        }
    }
    let path = root.join(format!("tablet-report-{pr}.md"));
    if let Err(e) = std::fs::write(&path, report) {
        eprintln!("tablet-report: не удалось записать {}: {e}", path.display());
        return 1;
    }
    println!("tablet-report: записан {}", path.display());
    0
}

fn parse_pr_arg(args: &[String]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--pr" {
            if let Some(s) = args.get(i + 1) {
                let mut it = s.split('.');
                let (a, b, c) = (it.next(), it.next(), it.next());
                let ok = matches!((a, b, c), (Some(a), Some(b), None)
                    if !a.is_empty() && !b.is_empty()
                        && a.chars().all(|ch| ch.is_ascii_digit())
                        && b.chars().all(|ch| ch.is_ascii_digit()));
                if ok {
                    return Some(s.clone());
                }
            }
            return None;
        }
        i += 1;
    }
    None
}
