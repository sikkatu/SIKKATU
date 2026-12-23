// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask solve-golden` (PR 4.4). A process of its own: the analysis takes a hundred
//! megabytes, and the test of the memory `tablet-report` measures would count them.

use xtask::solve::{differing, run};

#[test]
fn the_analysis_of_the_samples_matches() {
    let root = xtask::workspace_root();
    assert_eq!(differing(&root), Ok(Vec::new()));
    assert_eq!(run(&["--force".to_string()]), 2);
    assert_eq!(run(&[]), 0);
}
