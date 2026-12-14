// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `sikkatu` binary: every command becomes one call of `dispatch`.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(sikkatu_cli::main_with(&args));
}
