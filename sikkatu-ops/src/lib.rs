// SPDX-License-Identifier: AGPL-3.0-or-later
//! Operation registry, dispatch, gates, journal, transactions and project lock.
//! The real content arrives in PR 1.4 (journal, transaction, lock) and PR 2.2
//! (registry, dispatch, gates). This placeholder keeps the crate and the
//! `PHASE` constant in place so that `cargo xtask refs-check` can read it.

/// Current project phase; read by `cargo xtask refs-check` to decide which
/// PR rows of `tests/refs.tsv` are already expected to be in place.
pub const PHASE: u32 = 0;
