// SPDX-License-Identifier: AGPL-3.0-or-later
//! The brief and the site: the words of the user become facts with their sources.
//!
//! * [`BriefFacts`]: what one reply states, every statement with the user's words; the
//!   schema of the answer of the language model (template `brief-parse`) and of the
//!   `facts` an outside agent passes;
//! * [`parse_fallback`]: the same statements read without a model, for simple briefs;
//! * [`apply()`]: the statements become facts of `brief` and `site` (the program
//!   normalizer: rooms by kind, areas from `data/room_kinds.json`, bathrooms and setbacks
//!   by default as assumptions, `brief-conflict` for two values of one field);
//! * [`missing`] and [`summary`]: what the brief lacks with at most three questions, and
//!   the summary the user confirms, both from the data, not from a model;
//! * [`parse_request`]: the request to the model; [`SiteSet`]: the plot in numbers;
//! * [`limits`]: what one reply can state; beyond it nothing is taken (PR 3.10);
//! * [`plot`]: the plot from a map or from its papers (PR 4.8);
//! * [`geology`]: the transfer of a site investigation report (`sikkatu-geology/3`);
//!   [`pdf`], [`geology_ask`], [`geology_read`] and [`geology_data`]: a report in PDF read twice by the
//!   language model into a draft of that transfer and the discrepancies for the user
//!   (PR 3.9).

pub mod apply;
pub mod data;
pub mod facts;
pub mod fallback;
pub mod geology;
pub mod geology_ask;
pub mod geology_data;
mod geology_depths;
pub mod geology_read;
pub mod geology_tables;
pub mod geology_text;
pub mod grids;
pub mod limits;
pub mod logs;
pub mod numbers;
pub mod pdf;
pub mod plot;
pub mod program;
pub mod prompt;
pub mod site;
pub mod sketch;
pub mod summary;
pub mod tables;

pub use apply::{apply, defaults_of, fit_site, speak, Applied, Conflict, Lang};
pub use facts::{BriefFacts, RoomSaid, Said};
pub use fallback::parse_fallback;
pub use prompt::{answer_problems, asked_tail, parse_request, ASKED_MAX, BRIEF_PARSE};
pub use site::{SiteError, SiteSet};
pub use summary::{missing, summary, summary_hash, Missing};
