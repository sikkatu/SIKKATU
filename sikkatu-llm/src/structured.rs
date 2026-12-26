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

/// The text of an answer without the thinking before it.
fn after_thinking(text: &str) -> &str {
    let from = text.rfind(THINK_END).map_or(0, |i| i + THINK_END.len());
    text[from..].trim()
}

/// Whether an answer has nothing but thinking in it, or not even that.
pub(crate) fn is_wordless(text: &str) -> bool {
    let t = after_thinking(text);
    t.is_empty() || t.starts_with("<think>")
}

/// The words of a message that came as a list of pieces, the thinking of the model apart from
/// them (`[{"type": "thinking", ...}, {"type": "text", "text": "..."}]`, PR 6.9): the API of
/// Mistral answers so, and a program that does not expect it hands the list on as it is.
pub(crate) fn of_pieces(content: &Value) -> Option<String> {
    let pieces = content.as_array().filter(|all| !all.is_empty())?;
    let known = |p: &Value| p["type"].is_string();
    let words = |p: &Value| match p["type"].as_str() {
        Some("text" | "output_text") => p["text"].as_str().map(str::to_string),
        _ => None,
    };
    pieces
        .iter()
        .all(known)
        .then(|| pieces.iter().filter_map(words).collect())
}

/// The words of an answer of which only the text is there: that of its pieces, when it is a list
/// of them ([`of_pieces`]).
pub fn words_of(text: &str) -> String {
    let listed = text.trim_start().starts_with('[');
    let list = listed
        .then(|| serde_json::from_str::<Value>(text).ok())
        .flatten();
    list.and_then(|v| of_pieces(&v))
        .unwrap_or_else(|| text.to_string())
}

/// Whether the JSON object an answer had to be broke off (PR 6.9): it began and has no end, or
/// there is nothing at all but thinking. So an answer that ran into a token limit is known where
/// nobody says why the model stopped.
pub fn broke_off(text: &str) -> bool {
    let t = after_thinking(text);
    match t.find('{') {
        Some(at) => balanced_end(t, at).is_none(),
        None => is_wordless(text),
    }
}

/// The JSON of an answer, read with tolerance: the whole text, else a fenced block
/// (` ```json ` or ` ``` `), else the first balanced object in the text. The thinking of a
/// reasoning model that a server leaves in the text (`<think>...</think>` before the
/// answer, PR 3.11) is not read: only what follows its end.
pub fn parse_tolerant(text: &str) -> Result<Value, Problem> {
    let t = after_thinking(text);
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
/// The most names of one enumeration that are written out: the kinds of rooms, which are
/// more, have their own place in the templates.
const NAMES_MAX: usize = 12;

/// The names a schema allows when it is an enumeration of names: in one list, or those with
/// words of their own each in its own branch.
fn names_of(s: &Value) -> Option<Vec<&str>> {
    if let Some(v) = s.get("const") {
        return v.as_str().map(|name| vec![name]);
    }
    if let Some(values) = s.get("enum").and_then(Value::as_array) {
        let names = values.iter().filter(|v| !v.is_null());
        return names.map(Value::as_str).collect();
    }
    let branches = s.get("oneOf")?.as_array()?;
    let names: Option<Vec<Vec<&str>>> = branches.iter().map(names_of).collect();
    names.map(|n| n.concat())
}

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
    if let Some(names) = names_of(s) {
        return match names.len() {
            1..=NAMES_MAX => names.join("|"),
            _ => "string".to_string(),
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

/// Lower case and no white space: how quotes were compared before PR 3.12, and still are
/// to tell an exact quote from one found with slips.
fn squeeze(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The characters of a text as quotes are compared, each with the bytes of the text it
/// comes from: lower case, no white space and no quotation marks, Cyrillic yo (U+0451) as
/// ye (U+0435), every dash a hyphen.
fn folded(s: &str) -> Vec<(char, usize, usize)> {
    let mut out = Vec::new();
    for (at, c) in s.char_indices() {
        let end = at + c.len_utf8();
        if c.is_whitespace()
            || matches!(
                c,
                '"' | '\''
                    | '`'
                    | '\u{00ab}'
                    | '\u{00bb}'
                    | '\u{2018}'
                    | '\u{2019}'
                    | '\u{201a}'
                    | '\u{201c}'
                    | '\u{201d}'
                    | '\u{201e}'
            )
        {
            continue;
        }
        for l in c.to_lowercase() {
            let l = match l {
                '\u{0451}' => '\u{0435}',
                '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
                other => other,
            };
            out.push((l, at, end));
        }
    }
    out
}

/// How many slips a quote of `n` compared characters may have: none below six, then one
/// per fifteen, at least one. A quote in a script where one sign is a whole word or
/// syllable (Chinese, Japanese, Korean, Thai, Lao, Khmer, Myanmar) has none: south and
/// north differ there by one sign (PR 3.12).
fn slips(q: &[char]) -> usize {
    let dense = q.iter().any(|&c| {
        matches!(c,
            '\u{3040}'..='\u{30ff}'
                | '\u{3400}'..='\u{4dbf}'
                | '\u{4e00}'..='\u{9fff}'
                | '\u{f900}'..='\u{faff}'
                | '\u{1100}'..='\u{11ff}'
                | '\u{ac00}'..='\u{d7af}'
                | '\u{0e00}'..='\u{0eff}'
                | '\u{1000}'..='\u{109f}'
                | '\u{1780}'..='\u{17ff}')
    });
    if dense || q.len() < 6 {
        0
    } else {
        (q.len() / 15).max(1)
    }
}

/// Where a quote stands in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuoteMatch {
    /// The bytes of the text the quote stands on.
    pub span: std::ops::Range<usize>,
    /// Word for word, ignoring white space and case (the comparison before PR 3.12).
    pub exact: bool,
}

/// Where `quote` stands in `text` (PR 3.12). Compared without white space, case,
/// quotation marks, the kind of dash and the dots of yo; a quote of six characters and
/// more may differ by a slip per fifteen (a typo of the user the model corrected), but
/// its digits never: a number is the user's or not there. A quote of one character
/// stands only for a text that is that one character.
pub fn quote_in(text: &str, quote: &str) -> Option<QuoteMatch> {
    let q: Vec<char> = folded(quote).into_iter().map(|c| c.0).collect();
    let t = folded(text);
    if q.is_empty() || t.is_empty() {
        return None;
    }
    let exact = !squeeze(quote).is_empty() && squeeze(text).contains(&squeeze(quote));
    let span = |a: usize, b: usize| t[a].1..t[b - 1].2;
    if q.len() < 2 {
        let whole = t.len() == q.len() && t.iter().zip(&q).all(|(a, b)| a.0 == *b);
        return whole.then(|| QuoteMatch {
            span: span(0, t.len()),
            exact,
        });
    }
    let tc: Vec<char> = t.iter().map(|c| c.0).collect();
    if let Some(at) = tc.windows(q.len()).position(|w| w == q.as_slice()) {
        return Some(QuoteMatch {
            span: span(at, at + q.len()),
            exact,
        });
    }
    let budget = slips(&q);
    if budget == 0 {
        return None;
    }
    let digits =
        |c: &[char]| -> Vec<char> { c.iter().copied().filter(char::is_ascii_digit).collect() };
    let want = digits(&q);
    // The least edits of the quote onto a part of the text ending at each character
    // (Sellers): every column holds the cost and where that part starts.
    let m = q.len();
    let mut col: Vec<(usize, usize)> = (0..=m).map(|i| (i, 0)).collect();
    let mut best: Option<(usize, usize, usize)> = None;
    for j in 1..=tc.len() {
        let mut next = vec![(0, j); m + 1];
        for i in 1..=m {
            let sub = (
                col[i - 1].0 + usize::from(q[i - 1] != tc[j - 1]),
                col[i - 1].1,
            );
            let skip_quote = (next[i - 1].0 + 1, next[i - 1].1);
            let skip_text = (col[i].0 + 1, col[i].1);
            next[i] = [sub, skip_quote, skip_text]
                .into_iter()
                .min_by_key(|c| c.0)
                .expect("three choices");
        }
        let (cost, start) = next[m];
        if cost <= budget && best.is_none_or(|b| cost < b.0) && digits(&tc[start..j]) == want {
            best = Some((cost, start, j));
        }
        col = next;
    }
    best.map(|(_, a, b)| QuoteMatch {
        span: span(a, b),
        exact: false,
    })
}

/// Whether `quote` stands in `text` ([`quote_in`]). An empty quote is not found.
pub fn find_quote(text: &str, quote: &str) -> bool {
    quote_in(text, quote).is_some()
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
    fn an_answer_that_broke_off_is_known() {
        for whole in [
            r#"{"a": [1, "}"]}"#,
            "```json\n{\"a\": 1}\n```",
            "Here it is: {\"a\": 1}.",
            "<think>{ hm </think>{}",
            "I cannot read this page.",
        ] {
            assert!(!broke_off(whole), "{whole}");
        }
        for cut in [
            r#"{"a": [1, 2"#,
            "```json\n{\"a\": \"50/4",
            "<think>Row by row: { 1.50 ...",
            "<think>all of it</think>",
            "",
        ] {
            assert!(broke_off(cut), "{cut}");
        }
    }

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
        // The names of an enumeration are all told, those with words of their own as well
        // (PR 8.2), but for a list as long as that of the rooms.
        let walls = json!({"oneOf": [
            {"type": "string", "enum": ["aac", "brick"]},
            {"description": "Blocks with holes.", "type": "string", "const": "hollow_block"},
        ]});
        assert_eq!(type_in_words(&walls, &walls), "aac|brick|hollow_block");
        let maybe = json!({"anyOf": [walls, {"type": "null"}]});
        assert_eq!(type_in_words(&maybe, &maybe), "aac|brick|hollow_block");
        let many: Vec<String> = (0..13).map(|n| format!("room_{n}")).collect();
        let rooms = json!({"type": "string", "enum": many});
        assert_eq!(type_in_words(&rooms, &rooms), "string");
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

    /// A typo of the user the model corrected in its quote is found, and the quote is
    /// then the user's words; a number is never found by a slip (PR 3.12).
    #[test]
    fn quotes_with_slips() {
        // The words of the owner, 18 December: "sanzel" for "sanuzel" (a bathroom),
        // written as escapes: the sources stay English.
        let text = "\u{0421}\u{0430}\u{043d}\u{0437}\u{0435}\u{043b} \u{043d}\u{0430} \u{043f}\u{0435}\u{0440}\u{0432}\u{043e}\u{043c} \u{044d}\u{0442}\u{0430}\u{0436}\u{0435}.";
        let quote = "\u{0441}\u{0430}\u{043d}\u{0443}\u{0437}\u{0435}\u{043b} \u{043d}\u{0430} \u{043f}\u{0435}\u{0440}\u{0432}\u{043e}\u{043c} \u{044d}\u{0442}\u{0430}\u{0436}\u{0435}";
        let m = quote_in(text, quote).expect("one slip in 21 characters");
        assert!(!m.exact);
        assert_eq!(&text[m.span.clone()], &text[..text.len() - 1]);
        // Another kind of dash and quotation marks are no slips at all.
        let text = "a two-storey \u{00ab}house\u{00bb}";
        let m = quote_in(text, "two\u{2013}storey house").unwrap();
        assert_eq!(&text[m.span], "two-storey \u{00ab}house");
        // Digits are the user's: 25 is not 26, however long the quote.
        let text = "bedrooms of not less than 25 square metres";
        assert!(find_quote(
            text,
            "bedroms of not less than 25 square metres"
        ));
        assert!(!find_quote(
            text,
            "bedrooms of not less than 26 square metres"
        ));
        assert!(!find_quote(
            text,
            "bedrooms of not less than 250 square metres"
        ));
        // Two slips in a short quote are too many; a short quote takes none.
        assert!(!find_quote("entry from the south", "entry from the north"));
        assert!(!find_quote("a hall", "hell"));
        // Chinese and Thai take no slip: south is not north by one sign.
        let zh = "\u{5165}\u{53e3}\u{5728}\u{5357}\u{8fb9}\u{ff0c}\u{9760}\u{8fd1}\u{9053}\u{8def}";
        assert!(find_quote(zh, "\u{5165}\u{53e3}\u{5728}\u{5357}\u{8fb9}"));
        assert!(!find_quote(
            zh,
            "\u{5165}\u{53e3}\u{5728}\u{5317}\u{8fb9}\u{ff0c}\u{9760}\u{8fd1}\u{9053}\u{8def}"
        ));
        let th = "\u{0e17}\u{0e32}\u{0e07}\u{0e40}\u{0e02}\u{0e49}\u{0e32}\u{0e14}\u{0e49}\u{0e32}\u{0e19}\u{0e43}\u{0e15}\u{0e49}";
        assert!(!find_quote(th, "\u{0e17}\u{0e32}\u{0e07}\u{0e40}\u{0e02}\u{0e49}\u{0e32}\u{0e14}\u{0e49}\u{0e32}\u{0e19}\u{0e40}\u{0e2b}\u{0e19}\u{0e37}\u{0e2d}"));
        // One character stands only for a whole text of one character.
        assert!(find_quote(" 3 ", "3"));
        assert!(!find_quote("3 storeys", "3"));
        assert!(!find_quote("a house", "a"));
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
