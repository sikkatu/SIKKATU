// SPDX-License-Identifier: AGPL-3.0-or-later
//! The model of the one who calls (PR 6.9): a program that has a language model of its own and
//! no settings for one here (`inputs/local/llm.json`) may lend it for the time of a call. The
//! package of Operit does: the user has chosen a model there and pays for it, and has none to
//! tell Sikkatu about.
//!
//! A request goes to the lender as it would go to a profile of the format
//! `openai-compatible`, only that a [`Transport`] of the caller takes it in place of the
//! network. Its answer is kept, checked, repaired and served again as that of any profile, under
//! the name [`LENT`] and the name of the model.

use std::sync::Arc;

use crate::config::{Budget, Config, Format, Profile};
use crate::transport::Transport;

/// The name of the profile in the records and the trace.
pub const LENT: &str = "lent";

/// How long one answer may take, seconds: the lender repeats what fails by itself, and one
/// request may wait there for another.
pub const LENT_S: u64 = 900;

/// A model lent for a call.
#[derive(Clone)]
pub struct Lent {
    /// What it is called: an answer of another model is no answer of this one.
    pub model: String,
    /// Whether it reads pictures.
    pub images: bool,
    /// The most tokens it writes in one answer, when its lender knows that.
    pub max_tokens: Option<u32>,
    /// How many requests it takes at a time.
    pub at_once: usize,
    /// Who takes a request to it and comes back with the answer.
    pub by: Arc<dyn Transport>,
}

impl std::fmt::Debug for Lent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lent")
            .field("model", &self.model)
            .field("images", &self.images)
            .field("max_tokens", &self.max_tokens)
            .field("at_once", &self.at_once)
            .finish()
    }
}

impl Lent {
    /// The settings a project would have if its user had written this model down.
    pub(crate) fn config(&self) -> Config {
        let profile = Profile {
            format: Format::OpenAiCompatible,
            // Nobody listens there and nothing goes there: `by` has the request.
            url: "http://127.0.0.1".to_string(),
            model: self.model.clone(),
            key_env: None,
            key_file: None,
            constrained: false,
            anthropic_version: None,
            timeout_s: Some(LENT_S),
            images: self.images,
            send_temperature: None,
            max_tokens_field: None,
            retries: Some(0),
            private_http: false,
            extra_body: None,
            max_tokens: self.max_tokens,
        };
        Config {
            mode: None,
            profile: LENT.to_string(),
            profiles: [(LENT.to_string(), profile)].into(),
            vision: None,
            route: Default::default(),
            budget: Budget::default(),
        }
    }
}
