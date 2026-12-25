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
//! * Addresses: `https://` to the host of a profile, `http://` only to this machine or,
//!   when the profile says `private_http`, to an IP of a private network; no redirects
//!   ([`check_address`]).
//! * [`guard`]: outside text reaches the model only cleaned and inside a block of data;
//!   the numbers with units of an answer are found for the mark of what is not verified.
//!
//! * Pictures ([`Image`], PR 3.9): a message may carry pictures (a scanned page of a
//!   report); a request of the class [`TaskClass::Vision`] goes to the profile that reads
//!   them (`vision` of `llm.json`, else the profile of the file when it says `images: true`).
//!   A picture is keyed and recorded by what it is, never by its bytes.
//! * Live models of today (PR 3.11): the temperature goes only where the profile takes it,
//!   the token limit in the field the profile names; a forced schema goes only when it is
//!   within what the API compiles ([`forced_schema`]); why the model stopped is read, and an
//!   answer cut at its token limit or declined is its own error ([`LlmError::Truncated`],
//!   [`LlmError::Refused`]); 429, 408, 5xx and a broken connection are asked again after a
//!   growing pause or the `retry-after` of the profile; the cache of `live` serves no answer
//!   that failed its checks or stopped short; `llm.jsonl` is appended under its own lock and
//!   a torn last line is set aside into `llm.jsonl.torn`; the answers of a journal line are
//!   kept with its number, so its repeat takes those answers. A server that forces a schema
//!   does not show it to the model, so a template names the fields of its answer itself
//!   ([`fields_in_words`]); the thinking a server leaves in the text is not read.
//! * A model for each kind of work (PR 4.7): every request names its class
//!   ([`TaskClass`]), and the table [`route`] of `llm.json` gives the class its profile, its
//!   temperature and its token limit. `budget.tokens_per_project` is what the project may
//!   spend, counted from its `llm.jsonl` ([`spent`]): once it is spent the client asks
//!   nobody ([`LlmError::BudgetExhausted`]), while what is on record still answers. Answers
//!   asked ahead of an operation are held on the disk until it is over ([`Held`]), so a
//!   program killed meanwhile loses none. Who listens ([`Watch`]) hears where each request
//!   went, how long it took and what it cost.
//! * The model of the caller (PR 6.9, [`lent`]): a program that has a model of its own lends it
//!   for a call to a project that has no settings of one. Several requests can be answered at
//!   a time ([`LlmClient::structured_all`]), and what is wrong with one answer does not take the
//!   others with it.
//!
//! This is the only crate that talks to the network.

mod ahead;
mod client;
mod config;
mod error;
pub mod guard;
pub mod lent;
mod prompt;
mod record;
pub mod route;
pub mod spend;
mod structured;
mod transport;
pub mod watch;

pub use ahead::{Held, LLM_AHEAD};
pub use client::{
    base64, forced_schema, keep_records, Ask, Going, LlmClient, Mode, LLM_JSONL, LLM_TORN,
    OPTIONAL_MAX, UNIONS_MAX,
};
pub use config::{
    check_address, Budget, Config, Format, Profile, TokensField, LLM_FILE, RETRIES, RETRIES_MAX,
    TIMEOUT_S,
};
pub use error::{LlmError, Nearest, Problem};
pub use guard::{
    data_block, quantities, sanitize_external_text, sanitize_json, tag_unverified, Flag, Quantity,
    UNVERIFIED,
};
pub use lent::Lent;
pub use prompt::Prompt;
pub use record::{
    canonical, sha256_hex, Image, Message, Record, RecordRequest, RecordResponse, Request, Role,
    Usage, STOP_LENGTH, STOP_REFUSAL,
};
pub use route::{Route, Routed, TaskClass};
pub use spend::{spent, spent_total, Spent};
pub use structured::{
    broke_off, fields_in_words, find_quote, parse_tolerant, quote_in, quote_problems, schema_of,
    type_in_words, words_of, QuoteMatch, Structured,
};
pub use transport::{Failure, Reply, Transport, UreqTransport};
pub use watch::{Asked, Asking, Source, Watch, OUTCOMES};
