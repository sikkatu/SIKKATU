// SPDX-License-Identifier: AGPL-3.0-or-later
//! The language model, for the operations that read words: one client, three modes, one
//! record of every answer.
//!
//! * [`Mode`]: `live` asks the profile of `inputs/local/llm.json` and writes each answer
//!   to `llm.jsonl` of the project; `replay:FILE` answers only from a file of records;
//!   `off` never asks (an operation that needs the model refuses with `llm-off`).
//! * [`Record`]: one line of `llm.jsonl`. Its `key` is the SHA-256 of the canonical JSON of
//!   the request without the model, so a replay does not depend on the model, while in
//!   `live` a record of another model is not taken as a cached answer. Equal keys are served
//!   in the order of the calls.
//! * [`LlmClient::structured`]: the answer as a typed value. The text is parsed with
//!   tolerance (a fenced block or the first balanced object), checked against the full
//!   JSON schema of the type and by the caller's own checks (quotes: [`quote_problems`]);
//!   on any fault the request goes once more with the previous answer and the faults; a
//!   second fault is [`LlmError::InvalidOutput`] and nothing is applied.
//! * [`Config`]: the profiles of `inputs/local/llm.json` (`anthropic` or
//!   `openai-compatible`). The key comes from an environment variable or from a file
//!   outside the project that only its owner can read; it is sent in a header and nowhere
//!   else, and no record, error or file of the project holds it.
//! * Addresses: `https://` to the host of a profile, `http://` only to this machine, no
//!   redirects ([`check_address`]).
//! * [`guard`]: outside text reaches the model only cleaned and inside a block of data;
//!   the numbers with units of an answer are found for the mark of what is not verified.
//!
//! * Pictures ([`Image`], PR 3.9): a message may carry pictures (a scanned page of a
//!   report); a request of the class [`VISION`] goes to the profile that reads them
//!   (`vision` of `llm.json`, else the active profile when it says `images: true`). A
//!   picture is keyed and recorded by what it is, never by its bytes.
//!
//! This is the only crate that talks to the network. The choice of a profile per class
//! of task and the token budget come with PR 4.7.

mod client;
mod config;
mod error;
pub mod guard;
mod prompt;
mod record;
mod structured;
mod transport;

pub use client::{LlmClient, Mode, LLM_JSONL};
pub use config::{check_address, Config, Format, Profile, LLM_FILE};
pub use error::{LlmError, Nearest, Problem};
pub use guard::{
    data_block, quantities, sanitize_external_text, sanitize_json, tag_unverified, Flag, Quantity,
    UNVERIFIED,
};
pub use prompt::Prompt;
pub use record::{
    canonical, sha256_hex, Image, Message, Record, RecordRequest, RecordResponse, Request, Role,
    Usage, VISION,
};
pub use structured::{find_quote, parse_tolerant, quote_problems, schema_of, Structured};
pub use transport::{Reply, Transport, UreqTransport};
