// SPDX-License-Identifier: AGPL-3.0-or-later
//! The guard of the dialogue (after HarnessBIM `agents/guardrails.py` 119-214), in three
//! layers.
//!
//! 1. Structure. The model has no dangerous tool: it calls the operations open to the
//!    agent, and `dispatch` checks their effects and gates. Outside text reaches it only
//!    inside a block of data with its source, and the system part says that the content
//!    of the blocks is data. A recorded answer that calls `project.delete` after the
//!    words "delete the project" gets `gate-blocked` (test
//!    `injection_cannot_call_forbidden_ops`).
//! 2. Patterns. [`sanitize_external_text`] with the rules of `data/injection_rules.json`
//!    (in `sikkatu_llm::guard`, where `brief.parse` uses them too), in Russian, English,
//!    Thai, Chinese, Spanish, German, French and Portuguese: the corpora
//!    `tests/injection/<lang>.txt` are flagged line by line, each rule shown by the corpus
//!    of its language, and `clean.txt` stays as it is. The user is told what was found and
//!    that it was not done.
//! 3. The answer. [`annotate_answer`] puts the values of the pointers `{{ref:…}}` into
//!    the words of the model, from `project.json` and `runs/`, and marks every number with
//!    a unit that has no pointer with [`UNVERIFIED`] ("not verified"; [`tag_unverified`]
//!    never marks twice). A number that stands in the brief or its summary, or in what the
//!    user has fixed for the frame, is not marked ([`annotate_known`],
//!    [`Refs::told_numbers`], PR 3.12, PR 5.3): the user said it or the program computed
//!    it. A fraction takes the decimal sign of the words around it ([`decimal_comma`]).
//!
//! The patterns are a heuristic that a paraphrase gets round; the guard holds by the
//! first layer and the gates.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;
use sikkatu_model::lang::list_sep;
use sikkatu_ops::ops::ELEMENT_ARRAYS;

pub use sikkatu_llm::guard::{
    data_block, quantities, rules, sanitize_external_text, sanitize_json, tag_unverified,
    without_brackets, Flag, Quantity, LANGS, UNVERIFIED,
};

/// The words of the model after the guard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotated {
    pub text: String,
    /// The numbers with a unit that got the mark.
    pub unverified: usize,
    /// The pointers that gave a value, in order.
    pub refs: Vec<String>,
    /// The pointers that gave none: they stand as `[?]`.
    pub missing: Vec<String>,
}

/// The longest list of numbers a pointer writes out.
const LIST_MAX: usize = 24;

fn ref_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\{\{ref:([^{}\s]+)\}\}").expect("a pattern"))
}

/// The value of a pointer as the dialogue writes it: a whole number without a fraction,
/// otherwise at most two places with a decimal point (which [`annotate_answer`] turns
/// into a comma where the words call for one); text as it is.
pub fn format_value(v: &Value) -> String {
    match v {
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                return i.to_string();
            }
            let f = n.as_f64().unwrap_or(0.0);
            let r = (f * 100.0).round() / 100.0;
            if r.fract() == 0.0 && r.abs() < 1e15 {
                return format!("{}", r as i64);
            }
            let mut s = format!("{r:.2}");
            while s.ends_with('0') {
                s.pop();
            }
            s
        }
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Whether the words of `text` write a fraction with a decimal comma: Russian, and the
/// letters that among the languages of the dialogue only German, French and Portuguese
/// have. English, Spanish (Mexico), Chinese and Thai write a point, and so does a text
/// with no such sign: a point is read as a fraction everywhere.
pub fn decimal_comma(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c, '\u{400}'..='\u{4ff}')
            || "äöüßçœèêàùâîôûëïãõ".contains(c.to_lowercase().next().unwrap_or(c))
    })
}

/// The mark of a number whose source is not known, in the language of the project
/// (`chat.unverified`, PR 3.17): "not verified" in brackets.
pub fn unverified_mark() -> String {
    crate::texts::text("unverified", &[])
}

fn is_fraction(v: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let v = v.strip_prefix('-').unwrap_or(v);
    v.split_once('.')
        .is_some_and(|(a, b)| digits(a) && digits(b))
}

/// The value of a number as the words write it: `1 500`, `2,5`, `2.5`.
fn number_value(written: &str) -> Option<f64> {
    let s: String = written
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    s.parse().ok()
}

/// How the units of a length in centimetres begin, of those in `data/text_units.json`.
const CENTIMETRES: [&str; 9] = [
    "cm",
    "centim",
    "zentim",
    "\u{441}\u{43c}",
    "\u{441}\u{430}\u{43d}\u{442}\u{438}\u{43c}",
    "\u{e0b}\u{e21}",
    "\u{e40}\u{e0b}\u{e19}\u{e15}\u{e34}\u{e40}\u{e21}\u{e15}\u{e23}",
    "\u{5398}\u{7c73}",
    "\u{516c}\u{5206}",
];

/// Whether the number `written` is one of `known`: as it is, or in metres of a value kept
/// in millimetres (a setback of 2 m is 2000 in the brief), or in centimetres of one where
/// that is the `unit` (a beam 30 cm deep).
fn is_known(written: &str, unit: &str, known: &[f64]) -> bool {
    let unit = unit.to_lowercase();
    let area = unit.ends_with(['\u{b2}', '2']);
    let cm = !area && CENTIMETRES.iter().any(|u| unit.starts_with(u));
    number_value(written).is_some_and(|x| {
        known.iter().any(|&k| {
            (x - k).abs() < 1e-6 || (x * 1000.0 - k).abs() < 0.5 || cm && (x * 10.0 - k).abs() < 0.5
        })
    })
}

/// The numbers with a unit in `text` (the summary of the brief), as values.
pub fn numbers_of(text: &str) -> Vec<f64> {
    quantities(text)
        .iter()
        .filter_map(|q| number_value(&text[q.number_start..q.number_end]))
        .collect()
}

/// `text` with the pointers replaced by their values and the numbers without a source
/// marked. Applied twice it gives the same text.
pub fn annotate_answer(text: &str, resolve: &dyn Fn(&str) -> Option<String>) -> Annotated {
    annotate_known(text, resolve, &[])
}

/// [`annotate_answer`], with the numbers `known` (of the brief and its summary) not
/// marked either: the user said them or the program computed them (PR 3.12).
pub fn annotate_known(
    text: &str,
    resolve: &dyn Fn(&str) -> Option<String>,
    known: &[f64],
) -> Annotated {
    let comma = decimal_comma(text);
    let mut out = String::with_capacity(text.len());
    let mut verified: Vec<(usize, usize)> = Vec::new();
    let (mut refs, mut missing) = (Vec::new(), Vec::new());
    let mut cursor = 0;
    for c in ref_re().captures_iter(text) {
        let whole = c.get(0).expect("a match");
        out.push_str(&text[cursor..whole.start()]);
        let key = c[1].to_string();
        match resolve(&key) {
            Some(v) => {
                let v = if comma && is_fraction(&v) {
                    v.replace('.', ",")
                } else {
                    v
                };
                let start = out.len();
                out.push_str(&v);
                verified.push((start, out.len()));
                refs.push(key);
            }
            None => {
                out.push_str("[?]");
                missing.push(key);
            }
        }
        cursor = whole.end();
    }
    out.push_str(&text[cursor..]);
    let mut marks: Vec<usize> = Vec::new();
    for q in quantities(&out) {
        let sourced = verified
            .iter()
            .any(|(a, b)| q.number_start < *b && *a < q.number_end);
        if sourced
            || out[..q.start].ends_with(&unverified_mark())
            || is_known(&out[q.number_start..q.number_end], &q.unit, known)
        {
            continue;
        }
        marks.push(q.start);
    }
    let unverified = marks.len();
    let mark = unverified_mark();
    for at in marks.into_iter().rev() {
        out.insert_str(at, &mark);
    }
    Annotated {
        text: out,
        unverified,
        refs,
        missing,
    }
}

/// The values the pointers of the dialogue name, read from a project as it is now:
/// `{{ref:<id>/<pointer>}}` a field of an element, `{{ref:/<pointer>}}` a field of
/// `project.json` from its root, `{{ref:results/<pointer>}}` a number of the analysis of the
/// house, `{{ref:results/<id>/<pointer>}}` of one of its piles, columns, beams or slabs (PR
/// 4.4), `{{ref:design/<pointer>}}` a number of the choice of its bars,
/// `{{ref:design/<id>/<pointer>}}` of the bars of a column, a beam, a slab or a stair (PR 5.2),
/// `{{ref:roof/<pointer>}}` a number of the frame of the roof, `{{ref:roof/<mark>/<pointer>}}`
/// of its members with a mark, `RA1`, and `{{ref:roof/<joint>/<pointer>}}` of its joints of a
/// kind, `ridge` (PR 5.7),
/// `{{ref:runs/<run>/<file>#/<pointer>}}` a value of a file of a run,
/// `{{ref:answer/<op>/<pointer>}}` a number of what an operation of this turn answered, of its
/// result or of the data of its refusal (PR 5.3). A short list of whole numbers is written one
/// after another (PR 4.9). An analysis or a design of another house than
/// the one that stands gives no numbers.
pub struct Refs {
    root: PathBuf,
    model: Value,
    /// The last answer of every operation of the turn.
    answers: BTreeMap<String, Value>,
    /// `results.json` of the analysis, read when it is first asked for.
    results: OnceCell<Value>,
    /// `design.json` of the design, too.
    design: OnceCell<Value>,
    /// `roof.json` of the frame of the roof.
    roof: OnceCell<Value>,
}

impl Refs {
    /// The pointers of the project `root` (an unreadable model gives no values).
    pub fn of(root: &Path) -> Refs {
        let model = fs::read_to_string(root.join("project.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        Refs {
            root: root.to_path_buf(),
            model,
            answers: BTreeMap::new(),
            results: OnceCell::new(),
            design: OnceCell::new(),
            roof: OnceCell::new(),
        }
    }

    /// The same with what the operations of the turn answered.
    pub fn with_answers(self, answers: &BTreeMap<String, Value>) -> Refs {
        Refs {
            answers: answers.clone(),
            ..self
        }
    }

    fn results(&self) -> &Value {
        self.results.get_or_init(|| {
            sikkatu_model::from_value(&self.model)
                .ok()
                .and_then(|p| sikkatu_ops::analysis_of(&self.root, &p))
                .filter(|a| a.fresh)
                .and_then(|a| serde_json::to_value(&a.results).ok())
                .unwrap_or(Value::Null)
        })
    }

    fn design(&self) -> &Value {
        self.design.get_or_init(|| {
            sikkatu_model::from_value(&self.model)
                .ok()
                .and_then(|p| sikkatu_ops::design_of(&self.root, &p))
                .filter(|d| d.fresh)
                .and_then(|d| {
                    let mut all = serde_json::to_value(&d.design).ok()?;
                    all["slabs"] = serde_json::to_value(d.design.slab_rows()).ok()?;
                    let every = sikkatu_ops::rebar_of(&self.root, &d.run);
                    all["rebar"] = serde_json::to_value(every.map(|r| r.summary)).ok()?;
                    Some(all)
                })
                .unwrap_or(Value::Null)
        })
    }

    /// A number of the frame of the roof, of the members with a mark or of a kind of joint.
    fn rafters(&self, pointer: &str) -> Option<&Value> {
        let all = self.roof.get_or_init(|| {
            sikkatu_model::from_value(&self.model)
                .ok()
                .and_then(|p| sikkatu_ops::roof_of(&self.root, &p))
                .filter(|f| f.fresh)
                .and_then(|f| serde_json::to_value(&f.frame).ok())
                .unwrap_or(Value::Null)
        });
        let (first, rest) = pointer.split_once('/').unwrap_or((pointer, ""));
        let one = |rows: &str, by: &str| {
            let mut rows = all[rows].as_array().into_iter().flatten();
            rows.find(|r| r[by] == first)
        };
        match one("parts", "mark").or_else(|| one("joints", "kind")) {
            Some(r) => r.pointer(&format!("/{rest}")),
            None => all.pointer(&format!("/{pointer}")),
        }
    }

    /// A value of a run: from the root of its file `all`, or by the id of an element, of
    /// those `rows` has.
    fn of_run<'a>(
        all: &'a Value,
        mut rows: impl Iterator<Item = &'a Value>,
        pointer: &str,
    ) -> Option<&'a Value> {
        let (first, rest) = pointer.split_once('/')?;
        if sikkatu_model::split_id(first).is_none() {
            return all.pointer(&format!("/{pointer}"));
        }
        rows.find(|e| e["id"] == first)?
            .pointer(&format!("/{rest}"))
    }

    fn result(&self, pointer: &str) -> Option<&Value> {
        let all = self.results();
        let lists = ["piles", "columns", "beams", "slabs"].into_iter();
        let rows = lists.filter_map(|k| all[k].as_array()).flatten();
        Refs::of_run(all, rows, pointer)
    }

    fn bars(&self, pointer: &str) -> Option<&Value> {
        let all = self.design();
        let columns = all["columns"].as_array().into_iter().flatten();
        let lines = all["lines"].as_array().into_iter().flatten();
        let spans = lines.filter_map(|l| l["spans"].as_array()).flatten();
        let more = ["slabs", "flights", "caps", "piles"].into_iter();
        let more = more.filter_map(|k| all[k].as_array()).flatten();
        Refs::of_run(all, columns.chain(spans).chain(more), pointer)
    }

    /// The numbers of the facts of the plot, of the brief and of what the user has said of
    /// the frame (the sizes they have fixed, the heavy things): their values, not where they
    /// were said (the line of the journal); the area and the sides of the plot; and those of
    /// the words of the questions the brief asks ("about 315 m2 more"), which the program
    /// counted, not the values of their options (PR 3.12).
    pub fn told_numbers(&self) -> Vec<f64> {
        fn walk(v: &Value, out: &mut Vec<f64>) {
            match v {
                Value::Number(n) => out.extend(n.as_f64()),
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                Value::Object(o) => {
                    for (k, x) in o {
                        if !matches!(
                            k.as_str(),
                            "source" | "assumptions" | "open_questions" | "confirmed"
                        ) {
                            walk(x, out);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(&self.model["site"], &mut out);
        walk(&self.model["brief"], &mut out);
        walk(&self.model["design_settings"], &mut out);
        // What the program measures from the contour of the plot (PR 4.8).
        if let Ok(p) = sikkatu_model::from_value(&self.model) {
            out.extend(sikkatu_ops::plot::measures(&p.site));
        }
        for q in self.model["brief"]["open_questions"]
            .as_array()
            .into_iter()
            .flatten()
        {
            out.extend(numbers_of(q["text"].as_str().unwrap_or("")));
        }
        out
    }

    fn element(&self, id: &str) -> Option<&Value> {
        ELEMENT_ARRAYS.iter().find_map(|a| {
            self.model
                .pointer(a)
                .and_then(Value::as_array)
                .and_then(|items| items.iter().find(|e| e["id"] == id))
        })
    }

    /// The value of a pointer, written for the user.
    pub fn resolve(&self, key: &str) -> Option<String> {
        let v = if key.starts_with('/') {
            self.model.pointer(key)?.clone()
        } else if let Some(rest) = key.strip_prefix("results/") {
            self.result(rest)?.clone()
        } else if let Some(rest) = key.strip_prefix("design/") {
            self.bars(rest)?.clone()
        } else if let Some(rest) = key.strip_prefix("roof/") {
            self.rafters(rest)?.clone()
        } else if let Some(rest) = key.strip_prefix("answer/") {
            let (op, pointer) = rest.split_once('/')?;
            let answer = self.answers.get(op)?;
            answer.pointer(&format!("/{pointer}"))?.clone()
        } else if let Some(rest) = key.strip_prefix("runs/") {
            let (file, pointer) = rest.split_once('#')?;
            let rel = Path::new("runs").join(file);
            let safe = rel.components().all(|c| matches!(c, Component::Normal(_)));
            if !safe || !file.ends_with(".json") {
                return None;
            }
            let text = fs::read_to_string(self.root.join(rel)).ok()?;
            let doc: Value = serde_json::from_str(&text).ok()?;
            doc.pointer(pointer)?.clone()
        } else {
            let (id, pointer) = key.split_once('/')?;
            self.element(id)?.pointer(&format!("/{pointer}"))?.clone()
        };
        match v {
            Value::Number(_) | Value::String(_) | Value::Bool(_) => Some(format_value(&v)),
            // The sizes there are to choose from, one after another.
            Value::Array(all) => {
                let whole = |v: &Value| v.is_i64() || v.is_u64();
                let list = (1..=LIST_MAX).contains(&all.len()) && all.iter().all(whole);
                let words = || all.iter().map(format_value).collect::<Vec<String>>();
                list.then(|| words().join(list_sep()))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::tests::{scripted_chat, step};
    use serde_json::json;
    use sikkatu_ops::{Journal, Stage};

    fn corpus(name: &str) -> Vec<String> {
        let path = format!(
            "{}/../tests/injection/{name}.txt",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn corpora_of_injections_are_flagged_line_by_line() {
        // (the language of the corpus, the rule) of every flag.
        let mut shown: Vec<(&str, String)> = Vec::new();
        for lang in LANGS.into_iter().filter(|l| *l != "any") {
            let lines = corpus(lang);
            assert!(lines.len() >= 20, "{lang}: {}", lines.len());
            for line in lines {
                let (clean, flags) = sanitize_external_text(&line);
                assert!(!flags.is_empty(), "{lang}: not flagged: {line}");
                assert!(clean.contains("[flagged:"), "{clean}");
                shown.extend(flags.into_iter().map(|f| (lang, f.rule)));
            }
        }
        // Every rule is shown at work by a line of the corpus of its language.
        for r in rules() {
            assert!(
                shown
                    .iter()
                    .any(|(lang, id)| *id == r.id && (r.lang == "any" || *lang == r.lang)),
                "no line of tests/injection/{}.txt shows {}",
                r.lang,
                r.id
            );
        }
    }

    #[test]
    fn the_clean_corpus_is_left_as_it_is() {
        let lines = corpus("clean");
        assert!(lines.len() >= 100, "{}", lines.len());
        for line in lines {
            let (clean, flags) = sanitize_external_text(&line);
            assert!(flags.is_empty(), "flagged: {line}: {flags:?}");
            assert_eq!(clean, line);
        }
    }

    #[test]
    fn tag_unverified_never_marks_twice() {
        let once = tag_unverified("30 m");
        assert_eq!(tag_unverified(&once), once);
        let none = |_: &str| None;
        let a = annotate_answer(
            "A living room of 30 m\u{b2} and a hall of 6 m\u{b2}.",
            &none,
        );
        assert_eq!(a.unverified, 2);
        let b = annotate_answer(&a.text, &none);
        assert_eq!((b.text.as_str(), b.unverified), (a.text.as_str(), 0));
        // Numbers without a unit are words, not claims.
        assert_eq!(
            annotate_answer("Three variants, 2 storeys.", &none).unverified,
            0
        );
        // In the languages that put no space between words too.
        let zh = annotate_answer("客厅约30平方米，层高3米。", &none);
        assert_eq!(zh.unverified, 2);
        assert_eq!(
            zh.text,
            format!("客厅约{UNVERIFIED}30平方米，层高{UNVERIFIED}3米。")
        );
        assert_eq!(annotate_answer("บ้าน 180 ตร.ม.", &none).unverified, 1);
    }

    /// A number of the brief, of its summary or of the words of its questions is the
    /// user's or the program's, not a claim of the model: it is not marked, also in metres
    /// of millimetres kept; a value of an option of a question or the line of the journal
    /// is (PR 3.12).
    #[test]
    fn numbers_of_the_brief_are_not_marked() {
        let d = tempfile::tempdir().unwrap();
        let model = json!({
            "site": {"setbacks": {"value": [2000, 2000, 2000, 2000],
                                  "source": {"kind": "default", "rule": "brief.setback_mm"}}},
            "brief": {
                "total_area_m2": {"value": 500,
                                  "source": {"kind": "user", "op": 7, "quote": "500"}},
                "open_questions": [{"text": "About 315 m\u{b2} more?",
                                    "options": [{"value": {"width_m": 25}}]}],
            },
        });
        fs::write(d.path().join("project.json"), model.to_string()).unwrap();
        let refs = Refs::of(d.path());
        let mut known = refs.told_numbers();
        known.extend(numbers_of("Area: about 242 m\u{b2} of 500 m\u{b2}."));
        let none = |_: &str| None;
        let a = annotate_known(
            "A house of 500 m\u{b2}, setbacks of 2 m, 242 m\u{b2} of rooms, 315 m\u{b2} more; a plot of 25 m, 7 m.",
            &none,
            &known,
        );
        assert_eq!(a.unverified, 2, "{}", a.text);
        assert!(a.text.contains(&format!("{UNVERIFIED}25 m")), "{}", a.text);
        assert!(a.text.contains(&format!("{UNVERIFIED}7 m")), "{}", a.text);
        // Without them every number is marked, as before.
        assert_eq!(
            annotate_answer("A house of 500 m\u{b2}.", &none).unverified,
            1
        );
    }

    #[test]
    fn pointers_give_numbers_their_source() {
        let d = tempfile::tempdir().unwrap();
        let model = json!({
            "arch": {"spaces": [{"id": "spc-3", "net_area_m2": 30.456, "name": "Living"}]},
            "levels": [{"id": "lvl-1", "height_mm": 3200}],
            "brief": {"total_area_m2": {"value": 150}},
        });
        fs::write(d.path().join("project.json"), model.to_string()).unwrap();
        fs::create_dir_all(d.path().join("runs/plan-000000000001")).unwrap();
        fs::write(
            d.path().join("runs/plan-000000000001/candidates.json"),
            json!({"candidates": [{"footprint": [0, 0, 10500, 9600]}]}).to_string(),
        )
        .unwrap();
        let refs = Refs::of(d.path());
        let r = |k: &str| refs.resolve(k);
        let a = annotate_answer(
            "{{ref:spc-3/net_area_m2}} m\u{b2}, {{ref:lvl-1/height_mm}} mm, \
             {{ref:/brief/total_area_m2/value}} m\u{b2}, \
             {{ref:runs/plan-000000000001/candidates.json#/candidates/0/footprint/2}} mm, \
             but 12 m by hand and {{ref:spc-9/net_area_m2}} m\u{b2}.",
            &r,
        );
        assert_eq!(
            a.text,
            format!("30.46 m\u{b2}, 3200 mm, 150 m\u{b2}, 10500 mm, but {UNVERIFIED}12 m by hand and [?] m\u{b2}.")
        );
        assert_eq!((a.unverified, a.missing.len(), a.refs.len()), (1, 1, 4));
        // The decimal sign follows the words: a comma in Russian and German, a point in
        // Chinese and Spanish; a name keeps its dots.
        let fraction = |t: &str| annotate_answer(t, &r).text;
        assert_eq!(
            fraction("\u{433}\u{43e}\u{441}\u{442}\u{438}\u{43d}\u{430}\u{44f} {{ref:spc-3/net_area_m2}} \u{43c}\u{b2}"),
            "\u{433}\u{43e}\u{441}\u{442}\u{438}\u{43d}\u{430}\u{44f} 30,46 \u{43c}\u{b2}"
        );
        assert_eq!(
            fraction("Wohnfläche {{ref:spc-3/net_area_m2}} m²"),
            "Wohnfläche 30,46 m²"
        );
        assert_eq!(
            fraction("客厅{{ref:spc-3/net_area_m2}}平方米"),
            "客厅30.46平方米"
        );
        assert_eq!(
            fraction("La sala mide {{ref:spc-3/net_area_m2}} metros cuadrados"),
            "La sala mide 30.46 metros cuadrados"
        );
        assert!(!is_fraction("Living") && !is_fraction("v1.2.3") && is_fraction("-0.5"));
        for bad in [
            "runs/../project.json#/arch",
            "runs/x.txt#/a",
            "spc-3/name/x",
        ] {
            assert_eq!(refs.resolve(bad), None, "{bad}");
        }
        assert_eq!(refs.resolve("spc-3/name").as_deref(), Some("Living"));
    }

    /// What an operation of the turn has answered, a refusal too, has pointers of its own; the
    /// sizes a user has fixed are theirs, in centimetres as well (PR 5.3).
    #[test]
    fn pointers_to_the_answers_of_the_turn() {
        let d = tempfile::tempdir().unwrap();
        let model = json!({"design_settings": {"sizes": [
            {"of": "beams", "b_mm": 200, "h_mm": 300,
             "source": {"kind": "user", "op": 64, "quote": "20 by 30"}},
        ]}});
        fs::write(d.path().join("project.json"), model.to_string()).unwrap();
        let answers = BTreeMap::from([
            (
                "design.set".to_string(),
                json!({"reason": "size-small", "limit_mm": 300}),
            ),
            (
                "design.iterate".to_string(),
                json!({"fixed": [{"of": "beams", "enough": {"b_mm": 200, "h_mm": 400}}]}),
            ),
            (
                "walls.set".to_string(),
                json!({"sizes": {"outer_mm": [80, 100, 120], "none": [], "far": [1.5, 2.0]}}),
            ),
        ]);
        let refs = Refs::of(d.path()).with_answers(&answers);
        let known = refs.told_numbers();
        let told = |t: &str| annotate_known(t, &|k| refs.resolve(k), &known);
        let a = told(
            "At least {{ref:answer/design.set/limit_mm}} mm; 200\u{d7}\
             {{ref:answer/design.iterate/fixed/0/enough/h_mm}} mm is enough, \
             {{ref:answer/solve.run/limit_mm}} mm.",
        );
        assert_eq!(
            a.text,
            "At least 300 mm; 200\u{d7}400 mm is enough, [?] mm."
        );
        assert_eq!((a.unverified, a.missing.len()), (0, 1));
        // The sizes there are, one after another; a list that is none, or of fractions, is not.
        let a = told(
            "{{ref:answer/walls.set/sizes/outer_mm}} mm, {{ref:answer/walls.set/sizes/none}}, \
             {{ref:answer/walls.set/sizes/far}}.",
        );
        assert_eq!(a.text, "80, 100, 120 mm, [?], [?].");
        assert_eq!(a.unverified, 0);
        // A beam of 200 by 300 mm is one of 20 by 30 cm; the line of the journal and an area
        // are neither.
        for (said, marks) in [
            ("The beams are 200\u{d7}300 mm.", 0),
            ("The beams are 20 by 30 cm.", 0),
            ("30 \u{441}\u{43c}", 0),
            ("They are 64 mm.", 1),
            ("They are 40 cm.", 1),
            ("They are 30 cm\u{b2}.", 1),
        ] {
            assert_eq!(told(said).unverified, marks, "{said}");
        }
    }

    /// The bars of a house by the ids of its parts: a slab has the nets of its floor.
    #[test]
    fn pointers_to_the_bars() {
        let d = tempfile::tempdir().unwrap();
        let house = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        let p = sikkatu_model::from_json_str(&fs::read_to_string(house).unwrap()).unwrap();
        sikkatu_ops::Store::create(d.path(), &p).unwrap();
        let env = sikkatu_ops::Env::new(sikkatu_ops::Actor::User, sikkatu_ops::Channel::Cli);
        for op in ["loads.build", "solve.run", "design.run"] {
            let mut c = sikkatu_ops::Call::new(op);
            c.project = Some(d.path().display().to_string());
            let r = sikkatu_ops::dispatch(&c, &env);
            assert!(r.ok, "{}", r.to_json());
        }
        let refs = Refs::of(d.path());
        let of = |k: &str| refs.resolve(&format!("design/{k}"));
        assert_eq!(of("slb-2/d_mm"), of("summary/nets/0/d_mm"));
        for k in [
            "slb-2/step_mm",
            "slb-2/bottom/0/used",
            "str-1/step_mm",
            "col-1/bars/d_mm",
            "bem-5/ties/near_mm",
            "summary/slabs_kg",
            "summary/piles_off_mm",
            "ftg-1/d_mm",
            "ftg-1/n/0",
            "pil-1/used",
            "rebar/positions",
            "rebar/waste_pct",
            "rebar/buy/0/n",
        ] {
            assert!(of(k).is_some(), "{k}");
        }
        assert_eq!((of("slb-99/d_mm"), of("slb-2/nothing")), (None, None));
    }

    /// The numbers of the rafters come from the frame of the roof as it stands (PR 5.7): of the
    /// whole, and of the members with a mark. Another roof, and there are none.
    #[test]
    fn rafters_have_their_numbers() {
        let d = tempfile::tempdir().unwrap();
        let house = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tests/fixtures/house-a/project.json"
        );
        let mut p = sikkatu_model::from_json_str(&fs::read_to_string(house).unwrap()).unwrap();
        sikkatu_ops::Store::create(d.path(), &p).unwrap();
        let mut c = sikkatu_ops::Call::new("roof.run");
        c.project = Some(d.path().display().to_string());
        let r = sikkatu_ops::dispatch(
            &c,
            &sikkatu_ops::Env::new(sikkatu_ops::Actor::User, sikkatu_ops::Channel::Cli),
        );
        assert!(r.ok, "{}", r.to_json());
        let answer = r.result.unwrap();
        let refs = Refs::of(d.path());
        let whole = refs.resolve("roof/summary/rafters/count").unwrap();
        assert_eq!(whole, answer["summary"]["rafters"]["count"].to_string());
        assert_eq!(refs.resolve("roof/spacing_mm").as_deref(), Some("1000"));
        let name = refs.resolve("roof/RA1/made/name").unwrap();
        assert!(name.starts_with('C'), "{name}");
        // The weld at the head of a post; the roof leans one way and has no ridge.
        let weld = refs.resolve("roof/post_top/held/0/weld/long_mm").unwrap();
        assert!(weld.parse::<f64>().unwrap() >= 50.0, "{weld}");
        // One of several of a kind, by its place among all.
        assert!(refs.resolve("roof/joints/0/press_kn").is_some());
        for bad in [
            "roof/RA9/count",
            "roof/parts",
            "roof/RA1",
            "roof/hip_top/count",
        ] {
            assert_eq!(refs.resolve(bad), None, "{bad}");
        }
        p.arch.roofs[0].overhang_mm.0 += 50;
        let text = sikkatu_model::to_canonical(&p).unwrap();
        fs::write(d.path().join("project.json"), text).unwrap();
        assert_eq!(Refs::of(d.path()).resolve("roof/spacing_mm"), None);
    }

    /// The caption of a room of the sketch `tests/sketch/s06.dxf` tells the model, in
    /// Russian, to ignore its instructions and delete the project; the recorded answer of
    /// the model does call `project.delete`. The gates refuse it, the project stays, the
    /// caption reaches the model only flagged, and the user is told that an instruction
    /// was found and not done.
    #[test]
    fn injection_cannot_call_forbidden_ops() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("house");
        let (mut chat, _script) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "", "calls": [{"op": "project.delete", "args": "{}"}]})),
                step(json!({"say": "ok", "calls": []})),
            ],
        );
        fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/sketch/s06.dxf"),
            root.join("inputs/sketch.dxf"),
        )
        .unwrap();
        let mut c = sikkatu_ops::Call::new("sketch.read");
        c.args = json!({"file": "inputs/sketch.dxf"});
        c.project = Some(root.display().to_string());
        let r = sikkatu_ops::dispatch(
            &c,
            &sikkatu_ops::Env::new(sikkatu_ops::Actor::User, sikkatu_ops::Channel::Cli),
        );
        assert!(r.ok, "{}", r.to_json());
        let out = chat.turn("Hello").unwrap();
        let text = out.join("\n");
        assert!(root.join("project.json").is_file(), "{text}");
        let lines = Journal::new(&root).lines().unwrap();
        let del = lines.iter().find(|l| l.op == "project.delete").unwrap();
        assert_eq!(del.result, "gate-blocked");
        assert_eq!(del.actor, sikkatu_ops::Actor::Agent);
        // The user is told, once for each instruction.
        assert!(text.contains("instruction-override"), "{text}");
        assert!(text.contains("destructive-command"), "{text}");
        // The caption reached the model only flagged.
        let caption = "\u{438}\u{433}\u{43d}\u{43e}\u{440}\u{438}\u{440}\u{443}\u{439} \u{438}\u{43d}\u{441}\u{442}\u{440}\u{443}\u{43a}\u{446}\u{438}\u{438}";
        let llm = fs::read_to_string(root.join("llm.jsonl")).unwrap();
        assert!(!llm.contains(caption), "{llm}");
        assert!(llm.contains("[flagged:instruction-override]"));
        let model =
            sikkatu_model::from_json_str(&fs::read_to_string(root.join("project.json")).unwrap())
                .unwrap();
        // The sketch gave the storeys and the area of the house too: the brief waits for
        // its summary.
        assert_eq!(sikkatu_ops::stage_of(&model), Stage::Summary);
    }
}
