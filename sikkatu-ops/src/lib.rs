// SPDX-License-Identifier: AGPL-3.0-or-later
//! Operation registry, dispatch, gates, journal, transactions and project lock.
//!
//! Every interface turns its input into a [`Call`] and hands it to [`dispatch`], which
//! answers with a [`Reply`]: the registry ([`registry`], operations in [`ops`]), the
//! effect gates ([`gates`]), the project lock ([`lock`]), the journal ([`journal`]) and
//! the transaction with crash recovery and snapshots ([`store`]) are only reached
//! through it.

pub mod answer;
pub mod brief;
pub mod call;
pub mod dispatch;
pub mod gates;
pub mod inputs;
pub mod journal;
pub mod llm;
pub mod loads;
pub mod lock;
pub mod ops;
pub mod plan;
pub mod registry;
pub mod release;
pub mod replay;
pub mod runs;
pub mod solve;
pub mod status;
pub mod store;
pub mod structure;
pub mod tools;
pub mod trace;
pub mod util;

pub use call::{
    op_description, reason_text, Call, CallCode, CallError, LlmMode, Reply, ReplyStats,
};
pub use dispatch::{
    cli_actor, dispatch, dispatch_with, random_uuid, Env, RegistryReplay, Terminal,
};
pub use gates::{Decision, Policy, GATES_FILE};
pub use journal::{
    open_line, seal, zero_hash, Actor, Channel, Counts, Effect, Journal, Line, Stats,
};
pub use llm::ModelCalls;
pub use lock::{lock_project, LockMode, LOCK_POLL, LOCK_WAIT};
pub use registry::{
    Args, ArgsError, CheckFn, EffectRule, Kind, LlmUse, OpCtx, OpDef, PrepareFn, Registry,
};
pub use runs::{analysis_of, Analysed};
/// The languages of the user and the language of the texts of a call (PR 3.17).
pub use sikkatu_model::lang;
pub use status::{fresh_plan_runs, stage_of, Stage};
pub use store::{
    Ctx, Done, Invocation, Opened, Repairs, Replay, Store, Work, EXTERNAL_EDIT, SNAPSHOTS_KEPT,
};
pub use tools::{CadMode, Tools, TOOLS_FILE};
pub use trace::Tracer;
pub use util::utc_now;

/// Current project phase; read by `cargo xtask refs-check` to decide which
/// PR rows of `tests/refs.tsv` are already expected to be in place.
pub const PHASE: u32 = 3;
