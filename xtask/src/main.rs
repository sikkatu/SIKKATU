// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask` — build and check commands for the Sikkatu workspace.
//! Commands and their PRs come from the xtask catalogue (section 17).

fn main() {
    let code = run(std::env::args().skip(1).collect());
    std::process::exit(code);
}

fn run(args: Vec<String>) -> i32 {
    let cmd = args.first().map(String::as_str);
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    match cmd {
        None | Some("--help") | Some("-h") | Some("help") => {
            print_help();
            0
        }
        Some("schema") => xtask::schema::run(&rest),
        Some("tablet-report") => xtask::tablet::run(&rest),
        Some("refs-check") => xtask::refs::run(&rest),
        Some(other) => {
            eprintln!("xtask: неизвестная команда «{other}»");
            print_help();
            2
        }
    }
}

fn print_help() {
    println!("cargo xtask — служебные команды Sikkatu");
    println!();
    println!(
        "  schema [--check]         строит schema/project.schema.json из типов (PR 1.1: заглушка)"
    );
    println!(
        "  tablet-report --pr N.M   отчёт команд пометки «планшет» для PR N.M (PR 1.1: заглушка)"
    );
    println!(
        "  refs-check [--pr N.M]    сверяет реестр наборов tests/refs.tsv с файлами (раздел 17)"
    );
}
