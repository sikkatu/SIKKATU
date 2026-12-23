// SPDX-License-Identifier: AGPL-3.0-or-later
//! The agent of Sikkatu (PR 3.6): the dialogue `sikkatu chat` over the operations, the
//! guard of the text around the model, and the loop "check → fix".
//!
//! The rule of the layer: the model proposes, Rust decides. The agent is a client of
//! `dispatch` like the command line: it has no other way to the project, so the gates
//! and the guard of text hold for it as for any client. It keeps no state of its own:
//! what to do next comes from the project (`project.status`), and the replies of a
//! dialogue lie in `sessions/<name>.jsonl`.
//!
//! * [`chat`]: one turn of the dialogue; the template `data/prompts/chat.md`, the skills
//!   of the stage ([`skills`]), the replies of the session ([`session`]).
//! * [`guardrails`]: outside text cleaned and given as data, numbers given their source
//!   or marked as not verified.
//! * [`refine`]: the loop with its stops and the best state.
//! * [`private`]: where the plot lies never goes to the model (PR 3.11).
//! * [`trace`]: the summary of the trace of a session, `sikkatu trace summary` (PR 4.7).

pub mod chat;
pub mod guardrails;
pub mod private;
pub mod refine;
pub mod session;
pub mod texts;
pub mod trace;

pub use chat::{
    journal_lines, model_for, replies, run_dialogue, AgentStep, Chat, ChatError, ChatSetup, Show,
};
pub use refine::{refine, Outcome, Plant, Propose, Refiner, Stop};
pub use sikkatu_ops::skills;
