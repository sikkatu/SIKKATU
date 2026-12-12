// SPDX-License-Identifier: AGPL-3.0-or-later
//! Operation registry, dispatch, gates, journal, transactions and project lock.
//!
//! PR 1.4 brings the journal ([`journal`]), the project lock ([`lock`]), the
//! transaction with crash recovery and snapshots ([`store`]) and the call codes
//! ([`call`]). The registry, dispatch and gates arrive in PR 2.2.

pub mod call;
pub mod journal;
pub mod lock;
pub mod store;
pub mod util;

pub use call::{reason_text, CallCode, CallError};
pub use journal::{
    open_line, seal, zero_hash, Actor, Channel, Counts, Effect, Journal, Line, Stats,
};
pub use lock::{lock_project, LockMode, LOCK_POLL, LOCK_WAIT};
pub use store::{Call, Ctx, Done, Repairs, Replay, Store, Work, EXTERNAL_EDIT, SNAPSHOTS_KEPT};
pub use util::utc_now;

/// Current project phase; read by `cargo xtask refs-check` to decide which
/// PR rows of `tests/refs.tsv` are already expected to be in place.
pub const PHASE: u32 = 1;
