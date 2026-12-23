// SPDX-License-Identifier: AGPL-3.0-or-later
//! The summary of a trace (PR 4.7): `cargo xtask trace-golden [--update]` holds
//! `tests/trace/expected.txt` against what `sikkatu trace summary` prints for the events of
//! `tests/trace/events.jsonl`; `--update` writes it anew (not in CI, where the test
//! `trace_summary` of `sikkatu-agent` compares it).

use std::fs;
use std::path::Path;

use sikkatu_agent::trace::{summary, Total};
use sikkatu_model::lang::{with, Lang};

const EXPECTED: &str = "tests/trace/expected.txt";

/// The summary of the events of `tests/trace/` in Russian, with the sum and the limit
/// `tests/trace/SOURCE.md` names.
fn golden(root: &Path) -> Result<String, String> {
    let file = root.join("tests/trace/events.jsonl");
    let text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let events = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let total = Total {
        spent: 118_240,
        limit: Some(3_000_000),
    };
    Ok(with(Lang::Ru, || summary("main", &events, total)))
}

/// `cargo xtask trace-golden`.
pub fn run(args: &[String]) -> i32 {
    let update = match args {
        [] => false,
        [one] if one == "--update" => true,
        _ => {
            eprintln!("usage: cargo xtask trace-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    let made = match golden(&root) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("trace-golden: {e}");
            return 1;
        }
    };
    let file = root.join(EXPECTED);
    if update {
        if let Err(e) = fs::write(&file, &made) {
            eprintln!("trace-golden: {EXPECTED}: {e}");
            return 1;
        }
        println!("trace-golden: wrote {EXPECTED}");
        return 0;
    }
    if fs::read_to_string(&file).is_ok_and(|t| t == made) {
        println!("trace-golden: {EXPECTED} matches the events of tests/trace/events.jsonl");
        0
    } else {
        eprintln!("trace-golden: {EXPECTED} differs from the summary made now:\n{made}");
        1
    }
}
