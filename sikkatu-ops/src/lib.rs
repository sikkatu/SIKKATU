// SPDX-License-Identifier: AGPL-3.0-or-later
//! Operation registry, dispatch, gates, journal, transactions and project lock.
//!
//! Every interface turns its input into a [`Call`] and hands it to [`dispatch`], which
//! answers with a [`Reply`]: the registry ([`registry`], operations in [`ops`]), the
//! effect gates ([`gates`]), the project lock ([`lock`]), the journal ([`journal`]) and
//! the transaction with crash recovery and snapshots ([`store`]) are only reached
//! through it. What the servers share with the dialogue is here too: the skills an agent
//! reads ([`skills`]), the files a client sends before the call that uses them
//! ([`staging`]), what a screen beside the conversation shows of a project ([`screen`],
//! [`sheets`], [`solid`]) and what is deleted there ([`deleted`]), and what goes to SikkatuCAD
//! ([`exchange`]) and comes back from it ([`edits`]).

pub mod answer;
pub mod brief;
pub mod call;
pub mod cooling;
pub mod deleted;
pub mod design;
pub mod dispatch;
pub mod earth;
pub mod edits;
pub mod exchange;
pub mod gates;
pub mod inputs;
pub mod iterate;
pub mod journal;
pub mod llm;
pub mod loads;
pub mod lock;
pub mod mep;
mod names;
pub mod ops;
pub mod packs;
pub mod plan;
pub mod plot;
pub mod quantities;
pub mod rafters;
pub mod registry;
pub mod release;
pub mod replay;
pub mod runs;
pub mod screen;
pub mod second;
pub mod sheets;
pub mod sizes;
pub mod skills;
pub mod soil_report;
pub mod solid;
pub mod solve;
pub mod staging;
pub mod status;
pub mod store;
pub mod structure;
pub mod things;
pub mod tools;
pub mod trace;
pub mod util;
pub mod vendor;
pub mod vrf;
pub mod walls;

pub use call::{
    op_description, reason_text, Call, CallCode, CallError, LlmMode, Reply, ReplyStats,
};
pub use design::{design_of, rebar_of, Designed};
pub use dispatch::{
    cli_actor, dispatch, dispatch_with, project_dir, random_uuid, Env, RegistryReplay, Terminal,
};
pub use gates::{Decision, Policy, GATES_FILE};
pub use journal::{
    open_line, seal, zero_hash, Actor, Channel, Counts, Effect, Journal, Line, Stats,
};
pub use llm::{ModelCalls, Progress};
pub use lock::{lock_project, LockMode, LOCK_POLL, LOCK_WAIT};
pub use rafters::{roof_of, Framed};
pub use registry::{
    Args, ArgsError, CheckFn, EffectRule, Kind, LlmUse, OpCtx, OpDef, PrepareFn, Registry,
};
pub use runs::{analysis_of, Analysed};
/// What the servers need of the crates they do not depend on (PR 6.7, PR 6.8).
pub use sikkatu_llm::base64;
/// The languages of the user and the language of the texts of a call (PR 3.17).
pub use sikkatu_model::lang;
pub use sikkatu_model::{sha256_hex, Sha256Hex, SCHEMA_VERSION};
pub use sikkatu_verify::{gate, Gate, Needs};
pub use status::{fresh_plan_runs, stage_of, Stage};
pub use store::{
    Ctx, Done, Invocation, Opened, Repairs, Replay, Store, Work, EXTERNAL_EDIT, SNAPSHOTS_KEPT,
};
pub use tools::{CadMode, Tools, TOOLS_FILE};
pub use trace::Tracer;
pub use util::utc_now;

/// Current project phase; read by `cargo xtask refs-check` to decide which
/// PR rows of `tests/refs.tsv` are already expected to be in place.
pub const PHASE: u32 = 5;
