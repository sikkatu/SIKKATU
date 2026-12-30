// SPDX-License-Identifier: AGPL-3.0-or-later
//! The checks are checked (PR 5.8): every mistake of `tests/mutants` gives the errors it has to, and
//! of the damages done to the samples as many are noticed as `tests/mutants/seen.tsv` says.
//! `cargo xtask verify-mutants` tells which of them are not as they were, and `--update` writes the
//! numbers anew.

#[test]
fn the_checks_notice_what_is_spoilt() {
    assert_eq!(xtask::mutants::run(&[]), 0);
}
