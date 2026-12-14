// SPDX-License-Identifier: AGPL-3.0-or-later
//! The request that reads one reply of the user with the language model: the template
//! `data/prompts/brief-parse.md` (rules and allowed values first, the current brief and
//! the reply last, after HarnessBIM `PromptAssembler`, `agents/brief.py` 69-164), the
//! schema of [`crate::BriefFacts`], temperature 0. What goes to the model is the reply,
//! the brief in the words of the summary and the size of the plot; coordinates of the
//! plot, the project file and the keys never do.

use serde_json::Value;
use sikkatu_llm::{quote_problems, LlmError, Message, Problem, Prompt, Request};
use sikkatu_model::{Project, RoomKind};

use crate::summary::{feature_list, kind_name, state_lines};

/// The template text, compiled in.
pub const BRIEF_PARSE: &str = include_str!("../../data/prompts/brief-parse.md");

/// The class of the task in the records (`extract`).
pub const TASK: &str = "extract";

/// The largest answer, in tokens.
pub const MAX_TOKENS: u32 = 4000;

const KINDS: [RoomKind; 15] = [
    RoomKind::Living,
    RoomKind::Dining,
    RoomKind::Kitchen,
    RoomKind::Bedroom,
    RoomKind::Bathroom,
    RoomKind::Toilet,
    RoomKind::Hall,
    RoomKind::Corridor,
    RoomKind::Stair,
    RoomKind::Terrace,
    RoomKind::Carport,
    RoomKind::Storage,
    RoomKind::Utility,
    RoomKind::Office,
    RoomKind::Other,
];

/// The request that reads `text` against the brief of `p`.
pub fn parse_request(p: &Project, text: &str) -> Result<Request, LlmError> {
    let prompt = Prompt::parse(BRIEF_PARSE)?;
    let kinds = KINDS
        .iter()
        .map(|k| format!("{} ({})", crate::data::kind_key(*k), kind_name(*k)))
        .collect::<Vec<_>>()
        .join(", ");
    let current = state_lines(p).join("\n");
    let features = feature_list();
    let filled = prompt.render(&[
        ("kinds", &kinds),
        ("features", &features),
        ("current", &current),
        ("text", text),
    ]);
    let (system, user) = filled
        .split_once("\n--- user ---\n")
        .ok_or_else(|| LlmError::unavailable("prompt template: no '--- user ---' line"))?;
    Ok(Request {
        task: TASK.to_string(),
        prompt_id: prompt.id,
        prompt_version: prompt.version,
        system: system.trim_end().to_string(),
        messages: vec![Message::user(user.trim_end())],
        schema: None,
        temperature: 0.0,
        max_tokens: MAX_TOKENS,
    })
}

/// The checks of an answer besides its schema: every quote is in `text`, the number of
/// storeys is 1 to 3.
pub fn answer_problems(answer: &Value, text: &str) -> Vec<Problem> {
    let mut out = quote_problems(answer, text);
    if let Some(items) = answer.get("levels_count").and_then(Value::as_array) {
        for (i, it) in items.iter().enumerate() {
            let n = it.get("value").and_then(Value::as_u64).unwrap_or(0);
            if !(1..=3).contains(&n) {
                out.push(Problem::new(
                    format!("/levels_count/{i}/value"),
                    "a house has 1 to 3 storeys",
                ));
            }
        }
    }
    out
}
