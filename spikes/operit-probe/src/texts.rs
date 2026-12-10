// SPDX-License-Identifier: AGPL-3.0-or-later
//! The texts a user or a model reads: tool and operation descriptions, the summary, refusal
//! messages. They are Russian on purpose (the probe checks that Cyrillic survives every route),
//! and the repository keeps source files English, so they live in `texts.json` next to
//! `Cargo.toml` and are compiled in.
use std::sync::OnceLock;

use serde_json::Value;

static TEXTS: OnceLock<Value> = OnceLock::new();

fn all() -> &'static Value {
    TEXTS.get_or_init(|| {
        serde_json::from_str(include_str!("../texts.json")).expect("texts.json is valid JSON")
    })
}

/// The text at a JSON pointer such as `/ops/wait`. A missing key is a bug in the probe, and
/// the tests read every key the code uses.
pub fn t(pointer: &str) -> &'static str {
    all()
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("texts.json has no string at {pointer}"))
}

/// A text with `{name}` placeholders filled in.
pub fn fill(pointer: &str, pairs: &[(&str, &str)]) -> String {
    let mut s = t(pointer).to_string();
    for (k, v) in pairs {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

/// The summary `model.summary` returns; the Operit package compares it character by character.
pub fn summary() -> &'static str {
    t("/summary")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_placeholders() {
        assert!(summary().contains('\u{0451}'));
        assert_eq!(
            fill("/progress", &[("done", "5"), ("total", "70")]),
            "\u{0436}\u{0434}\u{0451}\u{043c}: 5 \u{0441} \u{0438}\u{0437} 70"
        );
        for key in [
            "/instructions",
            "/prompt",
            "/prompt_title",
            "/cad_title",
            "/test/project",
            "/test/word",
            "/test/key",
        ] {
            assert!(!t(key).is_empty(), "{key}");
        }
    }

    #[test]
    #[should_panic(expected = "texts.json has no string at /nope")]
    fn missing_key_panics() {
        t("/nope");
    }
}
