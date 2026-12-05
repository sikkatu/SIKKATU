// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask` — build and check commands for the Sikkatu workspace.
//! `cargo xtask --help` lists the commands; each one is a module of the
//! `xtask` library (`schema`, `tablet`, `refs`).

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
            eprintln!("xtask: unknown command {other:?}");
            print_help();
            2
        }
    }
}

fn print_help() {
    println!("cargo xtask - Sikkatu helper commands");
    println!();
    println!(
        "  schema [--check]         build schema/project.schema.json from types (placeholder until PR 1.3)"
    );
    println!("  tablet-report --pr N.M   run tablet commands of PR N.M and write the report");
    println!(
        "  refs-check [--pr N.M]    verify the reference sets in tests/refs.tsv against the files"
    );
}
