// SPDX-License-Identifier: AGPL-3.0-or-later
//! The words the dialogue shows: `data/messages_ru.json`, objects `chat` and `stages`.
//! No user-facing text lives in the code.

use std::sync::OnceLock;

use serde_json::{Map, Value};

fn object(name: &str) -> &'static Map<String, Value> {
    static ALL: OnceLock<Value> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/messages_ru.json"))
            .expect("data/messages_ru.json is JSON")
    });
    all[name]
        .as_object()
        .unwrap_or_else(|| panic!("data/messages_ru.json has the object {name}"))
}

fn fill(template: &str, params: &[(&str, &str)]) -> String {
    let mut s = template.to_string();
    for (k, v) in params {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// The text `key` of the dialogue with its `{name}` places filled in; the key itself
/// when there is no such text.
pub fn text(key: &str, params: &[(&str, &str)]) -> String {
    let t = object("chat")
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(key);
    fill(t, params)
}

/// The words of a stage (`input` is "the brief").
pub fn stage_name(stage: &str) -> String {
    object("stages")
        .get(stage)
        .and_then(Value::as_str)
        .unwrap_or(stage)
        .to_string()
}

/// The word of a severity, as the command line writes it.
pub fn severity_word(severity: &str) -> String {
    object("cli")
        .get(&format!("severity_{severity}"))
        .and_then(Value::as_str)
        .unwrap_or(severity)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_the_code_names_is_there() {
        for key in [
            "hello",
            "you",
            "agent",
            "call_ok",
            "call_ok_no_seq",
            "call_refused",
            "call_skipped",
            "why_words_read",
            "why_summary_stale",
            "waiting",
            "why_refine_stopped",
            "why_args",
            "turn_recovered",
            "turn_recovered_none",
            "questions_head",
            "question",
            "variants_head",
            "variant",
            "variants_none",
            "plan_issues_head",
            "plan_issues_none",
            "plan_issue",
            "flag",
            "refine_converged",
            "refine_wishes",
            "refine_stopped",
            "refine_restored",
            "refine_reason_loop-detected",
            "refine_reason_iteration-limit",
            "refine_reason_no-proposal",
            "restore_reason",
            "steps_limit",
            "model_failed",
            "model_failed_read",
            "model_failed_again",
            "needs_model",
            "words_too_long",
            "shown",
        ] {
            assert!(object("chat").contains_key(key), "{key}");
        }
        for s in [
            "input",
            "summary",
            "plan",
            "edit",
            "structure",
            "analysis",
            "design",
            "release",
        ] {
            assert_ne!(stage_name(s), s);
        }
        assert_eq!(text("you", &[("text", "x")]).matches('x').count(), 1);
    }
}
