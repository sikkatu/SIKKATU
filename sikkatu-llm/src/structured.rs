// SPDX-License-Identifier: AGPL-3.0-or-later
//! A structured answer: tolerant parsing, the full JSON schema, the quotes of the user.

use serde_json::Value;

use crate::error::Problem;

/// A typed answer and how it came.
#[derive(Clone, Debug, PartialEq)]
pub struct Structured<T> {
    pub value: T,
    /// The answer as JSON, as it was checked.
    pub json: Value,
    /// 1, or 2 when the answer came after a repair.
    pub attempt: u8,
}

/// The end of the thinking of a reasoning model in the text of its answer.
const THINK_END: &str = "</think>";

/// The JSON schema of `T`, as `schemars` writes it.
pub fn schema_of<T: schemars::JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).expect("a schema serialises")
}

/// The end of the JSON object that starts at byte `start` of `s` (which is `{`): the
/// first place where the braces outside strings balance.
fn balanced_end(s: &str, start: usize) -> Option<usize> {
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for (i, c) in s[start..].char_indices() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + i + c.len_utf8());
                }
            }
            _ => {}
        }
    }
    None
}

/// The JSON of an answer, read with tolerance: the whole text, else a fenced block
/// (` ```json ` or ` ``` `), else the first balanced object in the text. The thinking of a
/// reasoning model that a server leaves in the text (`<think>...</think>` before the
/// answer, PR 3.11) is not read: only what follows its end.
pub fn parse_tolerant(text: &str) -> Result<Value, Problem> {
    let t = match text.rfind(THINK_END) {
        Some(i) => &text[i + THINK_END.len()..],
        None => text,
    };
    let t = t.trim();
    if let Ok(v) = serde_json::from_str::<Value>(t) {
        return Ok(v);
    }
    if let Some(open) = t.find("```") {
        let after = &t[open + 3..];
        let after = after.strip_prefix("json").unwrap_or(after);
        if let Some(close) = after.find("```") {
            if let Ok(v) = serde_json::from_str::<Value>(after[..close].trim()) {
                return Ok(v);
            }
        }
    }
    let mut from = 0;
    while let Some(i) = t[from..].find('{') {
        let start = from + i;
        if let Some(end) = balanced_end(t, start) {
            if let Ok(v) = serde_json::from_str::<Value>(&t[start..end]) {
                return Ok(v);
            }
        }
        from = start + 1;
    }
    Err(Problem::new("", "the answer holds no JSON object"))
}

/// Every place where `instance` breaks `schema`, as JSON Pointers into the answer.
pub(crate) fn schema_problems(schema: &Value, instance: &Value) -> Vec<Problem> {
    let validator = match jsonschema::validator_for(schema) {
        Ok(v) => v,
        Err(e) => {
            return vec![Problem::new(
                "",
                format!("the schema itself is invalid: {e}"),
            )]
        }
    };
    validator
        .iter_errors(instance)
        .map(|e| Problem::new(e.instance_path().to_string(), e.to_string()))
        .collect()
}

/// The type of a schema in a few words, as a template shows it to the model:
/// `integer`, `[string]`, `a|b` for a few allowed values, `{a: integer, b?: string}` (`?`:
/// the field may be left out). A server that forces a schema does not show it to the model
/// (PR 3.11), so the template names the fields itself.
pub fn type_in_words(root: &Value, s: &Value) -> String {
    type_of(root, s, 0)
}

/// The fields of the object schema `s` in a few words, `hidden` left out:
/// `a: integer, b?: string`.
pub fn fields_in_words(root: &Value, s: &Value, hidden: &[&str]) -> String {
    fields(root, s, 0, hidden)
}

/// How deep [`type_of`] follows a schema: a schema that refers to itself ends there.
const WORDS_DEPTH: u32 = 16;

fn type_of(root: &Value, s: &Value, depth: u32) -> String {
    if depth > WORDS_DEPTH {
        return "object".to_string();
    }
    if let Some(r) = s.get("$ref").and_then(Value::as_str) {
        let name = r.trim_start_matches("#/$defs/");
        return match root.get("$defs").and_then(|d| d.get(name)) {
            Some(d) => type_of(root, d, depth + 1),
            None => name.to_string(),
        };
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(list) = s.get(key).and_then(Value::as_array) {
            let parts: Vec<String> = list
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) != Some("null"))
                .map(|b| type_of(root, b, depth + 1))
                .collect();
            return parts.join("|");
        }
    }
    if let Some(values) = s.get("enum").and_then(Value::as_array) {
        let names: Vec<String> = values
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if !names.is_empty() && names.len() <= 8 {
            return names.join("|");
        }
        return "string".to_string();
    }
    let ty = match s.get("type") {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(ts)) => ts
            .iter()
            .filter_map(Value::as_str)
            .find(|t| *t != "null")
            .unwrap_or("object")
            .to_string(),
        _ => "object".to_string(),
    };
    match ty.as_str() {
        "array" => match s.get("items") {
            Some(items) => format!("[{}]", type_of(root, items, depth + 1)),
            None => "[]".to_string(),
        },
        "object" => match s.get("properties").and_then(Value::as_object) {
            Some(_) => format!("{{{}}}", fields(root, s, depth + 1, &[])),
            None => "object".to_string(),
        },
        other => other.to_string(),
    }
}

fn fields(root: &Value, s: &Value, depth: u32, hidden: &[&str]) -> String {
    let required: Vec<&str> = s["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    s["properties"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| !hidden.contains(&name.as_str()))
        .map(|(name, p)| {
            let opt = if required.contains(&name.as_str()) {
                ""
            } else {
                "?"
            };
            format!("{name}{opt}: {}", type_of(root, p, depth))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Lower case and no white space: how quotes are compared.
fn squeeze(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `quote` is in `text` word for word, ignoring white space and case. An empty
/// quote is not found.
pub fn find_quote(text: &str, quote: &str) -> bool {
    let q = squeeze(quote);
    !q.is_empty() && squeeze(text).contains(&q)
}

fn escape_pointer(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn walk_quotes(v: &Value, path: &str, text: &str, out: &mut Vec<Problem>) {
    match v {
        Value::Object(map) => {
            if let Some(src) = map.get("source").and_then(Value::as_object) {
                if src.get("kind").and_then(Value::as_str) == Some("user") {
                    let at = format!("{path}/source/quote");
                    match src.get("quote").and_then(Value::as_str) {
                        Some(q) if find_quote(text, q) => {}
                        Some(_) => {
                            out.push(Problem::new(at, "the quote is not in the user's words"))
                        }
                        None => out.push(Problem::new(at, "a fact of the user needs a quote")),
                    }
                }
            }
            for (k, child) in map {
                walk_quotes(child, &format!("{path}/{}", escape_pointer(k)), text, out);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                walk_quotes(child, &format!("{path}/{i}"), text, out);
            }
        }
        _ => {}
    }
}

/// The facts of `answer` whose `source.kind` is `user` and whose `source.quote` is not in
/// `user_text` (ignoring white space and case): one problem each, at the quote.
pub fn quote_problems(answer: &Value, user_text: &str) -> Vec<Problem> {
    let mut out = Vec::new();
    walk_quotes(answer, "", user_text, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tolerant_parsing() {
        assert_eq!(parse_tolerant(r#" {"a": 1} "#).unwrap(), json!({"a": 1}));
        assert_eq!(
            parse_tolerant("Here:\n```json\n{\"a\": 2}\n```\nDone.").unwrap(),
            json!({"a": 2})
        );
        assert_eq!(
            parse_tolerant("```\n{\"a\": 3}\n```").unwrap(),
            json!({"a": 3})
        );
        // The first balanced object, braces inside strings do not count.
        assert_eq!(
            parse_tolerant(r#"Answer: {"a": "}{", "b": {"c": 1}} and then {"d": 2}"#).unwrap(),
            json!({"a": "}{", "b": {"c": 1}})
        );
        assert_eq!(
            parse_tolerant(r#"x {broken} y {"e": 5}"#).unwrap(),
            json!({"e": 5})
        );
        assert!(parse_tolerant("no json here").is_err());
        assert!(parse_tolerant("{\"a\": ").is_err());
    }

    #[test]
    fn thinking_left_in_the_text_is_not_read() {
        // A brace in the thinking would be the first balanced object.
        let text = "<think>The user wants {\"floors\": 2}? No: levels_count.</think>\n{\"levels_count\": 2}";
        assert_eq!(parse_tolerant(text).unwrap(), json!({"levels_count": 2}));
        assert_eq!(
            parse_tolerant("<think>a</think><think>b {\"x\": 1}</think> ```json\n{\"y\": 2}\n```")
                .unwrap(),
            json!({"y": 2})
        );
        assert!(parse_tolerant("<think>{\"x\": 1}</think>").is_err());
    }

    #[test]
    fn a_schema_in_words() {
        let s = json!({
            "type": "object", "required": ["a"],
            "properties": {
                "a": {"type": "integer"},
                "b": {"type": ["string", "null"]},
                "c": {"type": "array", "items": {"$ref": "#/$defs/C"}},
                "d": {"enum": ["x", "y"]}
            },
            "$defs": {"C": {"type": "object", "required": ["k"],
                            "properties": {"k": {"type": "number"}, "q": {"type": "boolean"}}}}
        });
        assert_eq!(
            fields_in_words(&s, &s, &[]),
            "a: integer, b?: string, c?: [{k: number, q?: boolean}], d?: x|y"
        );
        assert_eq!(fields_in_words(&s, &s, &["b", "c"]), "a: integer, d?: x|y");
        assert_eq!(
            type_in_words(&s, &s["properties"]["c"]),
            "[{k: number, q?: boolean}]"
        );
        // A schema that refers to itself ends at the depth of the words.
        let r = json!({"$ref": "#/$defs/N", "$defs": {"N": {"type": "object", "properties": {
            "next": {"$ref": "#/$defs/N"}}}}});
        let w = type_in_words(&r, &r);
        assert!(w.starts_with("{next?: {next?: "), "start {w:?}");
        assert!(
            w.contains("{next?: object}") && w.ends_with("}}"),
            "end {w:?}"
        );
        assert!(w.matches("next").count() <= WORDS_DEPTH as usize, "{w}");
    }

    #[test]
    fn quotes_ignore_space_and_case() {
        let text = "We want  a two-storey\nhouse, entry from the south.";
        assert!(find_quote(text, "two-storey house"));
        assert!(find_quote(text, "ENTRY FROM THE SOUTH"));
        assert!(!find_quote(text, "entry from the north"));
        assert!(!find_quote(text, "  "));
        // Case folding is Unicode, not ASCII only: Cyrillic "DOM" in capitals
        // (written as escapes, the sources stay English) matches "dom".
        assert!(find_quote(
            "\u{0434}\u{043e}\u{043c}",
            "\u{0414}\u{041e}\u{041c}"
        ));
        let answer = json!({"facts": [
            {"value": 2, "source": {"kind": "user", "quote": "two-storey house"}},
            {"value": "N", "source": {"kind": "user", "quote": "entry from the north"}},
            {"value": 1, "source": {"kind": "default", "rule": "x"}},
            {"value": 3, "source": {"kind": "user"}}
        ]});
        let p = quote_problems(&answer, text);
        assert_eq!(
            p.iter().map(|p| p.pointer.as_str()).collect::<Vec<_>>(),
            ["/facts/1/source/quote", "/facts/3/source/quote"]
        );
    }

    #[test]
    fn the_schema_is_checked_in_full() {
        let schema = json!({
            "type": "object",
            "properties": {"n": {"type": "integer", "minimum": 1}, "s": {"type": "string", "pattern": "^[a-z]+$"}},
            "required": ["n"],
            "additionalProperties": false
        });
        assert!(schema_problems(&schema, &json!({"n": 2, "s": "ab"})).is_empty());
        let p = schema_problems(&schema, &json!({"n": 0, "s": "AB", "x": 1}));
        let at: Vec<&str> = p.iter().map(|p| p.pointer.as_str()).collect();
        assert!(
            at.contains(&"/n") && at.contains(&"/s") && at.contains(&""),
            "{p:?}"
        );
    }
}
