// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a site investigation report says in words (PR 6.9): the question about the text of its
//! pages, and its answer.
//!
//! The rows of the tables are not in it: the program has them itself
//! ([`crate::geology_tables`]), and a reader that writes out four hundred numbers has no time
//! left for the sentence that says from what depth the friction is counted. Nor are the lines
//! that a report prints on page after page, but for the first time ([`often`]).
//!
//! The lines are shown with their numbers, and an answer says where a thing stands by them
//! (`4:12`, `40:5-9`) and not by copying the line: that is shorter, and the quote is then the
//! line itself.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value as Json};
use sikkatu_llm::{LlmError, Message, Prompt, Request};

use crate::geology_ask::{section_fields, words_of, Part, MAX_TOKENS, TASK};
use crate::geology_data::{self, absent, labels_in};
use crate::geology_read::{Answer, PageText, Reading, SampleLine, Which};
use crate::geology_tables::Tables;
use crate::pdf::{loose, numbers_in, Page};

/// The template of the first reading of the text.
pub const PROMPT_A: &str = include_str!("../../data/prompts/geology-text-a.md");
/// The template of the second one, worded otherwise.
pub const PROMPT_B: &str = include_str!("../../data/prompts/geology-text-b.md");

/// Characters of one question about the text, about, and pages in it, at most.
const TEXT_CHARS: usize = 8_000;
const TEXT_PAGES: usize = 24;
/// A line on so many pages is one of the paper and not of the page.
const OFTEN: usize = 6;
/// So many lines with a number and nothing else are the scale of a drawing.
const SCALE: usize = 8;
/// Two samples of a borehole no further apart than this are one, printed in two places.
const SAME_SAMPLE_MM: f64 = 310.0;
/// The widest gap between two words of a line that is shown, in spaces.
const GAP: usize = 4;

/// Some lines of some pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    /// The pages with the numbers of their lines, from 0.
    pub pages: Vec<(u32, Vec<usize>)>,
}

impl Text {
    pub fn numbers(&self) -> Vec<u32> {
        self.pages.iter().map(|(n, _)| *n).collect()
    }

    /// The two halves, when an answer had no room for all of it; none when there is nothing to
    /// part.
    pub fn halves(&self) -> Option<[Text; 2]> {
        let of = |pages: Vec<(u32, Vec<usize>)>| Text { pages };
        if let [(n, lines)] = &self.pages[..] {
            let (a, b) = lines.split_at(lines.len().div_ceil(2));
            let half = |lines: &[usize]| of(vec![(*n, lines.to_vec())]);
            return (!b.is_empty()).then(|| [half(a), half(b)]);
        }
        let (a, b) = self.pages.split_at(self.pages.len().div_ceil(2));
        (!b.is_empty()).then(|| [of(a.to_vec()), of(b.to_vec())])
    }
}

/// A line without its numbers.
fn words(l: &str) -> String {
    l.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// The lines that a report prints on page after page: its headings and footers, whatever number
/// the page has in them, and what it says anew on every sheet of a calculation.
pub fn often(pages: &[Page]) -> BTreeSet<String> {
    let mut all: BTreeMap<String, Vec<(u32, &String)>> = BTreeMap::new();
    for p in pages {
        let mut seen = BTreeSet::new();
        for l in p.lines.iter().filter(|l| seen.insert(words(l))) {
            all.entry(words(l)).or_default().push((p.number, l));
        }
    }
    let is = |(text, on): &(String, Vec<(u32, &String)>)| {
        if on.len() < OFTEN || text.trim().is_empty() {
            return false;
        }
        // The same words with other numbers say something else, but for the number of the page.
        let numbers: Vec<Vec<String>> = on.iter().map(|(_, l)| numbers_in(l)).collect();
        let places = numbers[0].len();
        let like = |i: usize| {
            let at = |k: usize| numbers[k].get(i).map(String::as_str).unwrap_or("");
            let same = (0..on.len()).all(|k| at(k) == at(0));
            let ahead = |k: usize| Some(at(k).parse::<i64>().ok()? - i64::from(on[k].0));
            let runs = |k: usize| ahead(k).is_some() && ahead(k) == ahead(on.len() - 1);
            // Boreholes one after another are not the numbers of pages.
            let named = on.iter().any(|(_, l)| !labels_in(l).is_empty());
            same || !named && (0..on.len()).filter(|k| runs(*k)).count() * 5 >= on.len() * 4
        };
        numbers.iter().all(|n| n.len() == places) && (0..places).all(like)
    };
    let all = all.into_iter().filter(is);
    all.flat_map(|(_, on)| on.into_iter().map(|(_, l)| l.clone()))
        .collect()
}

/// The questions of a reading about the text of `pages`: all of it but the rows of `tables`
/// and what is printed `often`. The second reading takes the pages from the last back.
pub fn parts(pages: &[Page], tables: &Tables, often: &BTreeSet<String>, which: Which) -> Vec<Text> {
    let mut told: BTreeSet<String> = BTreeSet::new();
    let mut all: Vec<(u32, Vec<usize>, usize)> = Vec::new();
    for p in pages {
        let taken = tables.taken(p.number);
        let alone = |l: &String| {
            let is = |c: char| c.is_ascii_digit() || " .,-+\u{2013}".contains(c);
            l.chars().all(is) && numbers_in(l).len() < 2
        };
        let scale = p.lines.iter().filter(|l| alone(l)).count() >= SCALE;
        let lines = (0..p.lines.len()).filter(|i| {
            let l = &p.lines[*i];
            let again = often.contains(l) && !told.insert(words(l));
            !taken.contains(i) && !again && !(scale && alone(l))
        });
        let lines: Vec<usize> = lines.collect();
        let chars = lines.iter().map(|i| p.lines[*i].chars().count() + 5).sum();
        if !lines.is_empty() {
            all.push((p.number, lines, chars));
        }
    }
    if which == Which::B {
        all.reverse();
    }
    // The questions go to the model at once: none is to be much longer than the others.
    let whole: usize = all.iter().map(|(_, _, chars)| chars).sum();
    let fair = whole / whole.div_ceil(TEXT_CHARS).max(1);
    let mut out: Vec<(Text, usize)> = Vec::new();
    for (n, lines, chars) in all {
        match out.last_mut() {
            Some((t, own)) if t.pages.len() < TEXT_PAGES && *own + chars / 2 <= fair => {
                t.pages.push((n, lines));
                *own += chars;
            }
            _ => {
                let pages = vec![(n, lines)];
                out.push((Text { pages }, chars));
            }
        }
    }
    // A few lines at the end are no question of their own.
    if let [.., _, (_, chars)] = &out[..] {
        if *chars * 4 < fair {
            let (rest, _) = out.pop().expect("there are two at least");
            let (last, _) = out.last_mut().expect("there is one more");
            last.pages.extend(rest.pages);
        }
    }
    out.into_iter().map(|(t, _)| t).collect()
}

/// A line as it is shown: its words, and a wide gap between two columns.
fn line(shown: &str) -> String {
    let mut out = String::new();
    let mut gap = 0;
    for c in shown.trim().chars() {
        gap = if c == ' ' { gap + 1 } else { 0 };
        if gap <= GAP {
            out.push(c);
        }
    }
    out
}

/// The sections of an answer about text, in the order a template tells of them.
const SECTIONS: [&str; 16] = [
    "report",
    "logs",
    "layers",
    "pile_tables",
    "pressure_methods",
    "recommendations",
    "samples",
    "layer_values",
    "log_layers",
    "cpt",
    "pile_friction",
    "pile_tips",
    "pile_rows",
    "pile_params",
    "pressures",
    "cohesions",
];

/// The fields of the sections `of` as a template names them, a section a line; where a thing
/// stands is said in `at`.
fn fields(of: &[&str]) -> String {
    let section = |name: &&str| {
        let own = section_fields(name).iter();
        let own = own.filter(|f| !["page", "quote", "text"].contains(*f) || **f == "text");
        let own = own.filter(|f| **name != *"recommendations" || **f != "text");
        let own: Vec<String> = own.map(|f| words_of(name, f)).collect();
        let all: Vec<String> = own.into_iter().chain(["at".to_string()]).collect();
        format!("{name}: {}", all.join(", "))
    };
    of.iter().map(section).collect::<Vec<_>>().join("\n")
}

/// The question of a reading about `text`. `pages` are the pages as the model sees them.
pub fn request(
    which: Which,
    text: &Text,
    tables: &Tables,
    pages: &[PageText],
) -> Result<Request, LlmError> {
    let prompt = Prompt::parse(match which {
        Which::A => PROMPT_A,
        Which::B => PROMPT_B,
    })?;
    let block = |(n, lines): &(u32, Vec<usize>)| {
        let page = pages.iter().find(|p| p.number == *n);
        let shown = page.map(|p| &p.shown[..]).unwrap_or_default();
        let taken = tables.taken(*n);
        let mut out: Vec<String> = Vec::new();
        let mut last = None;
        for i in lines {
            let between = last.map_or(0, |l| l + 1)..*i;
            if between.into_iter().any(|k| taken.contains(&k)) {
                out.push(TABLE.to_string());
            }
            let left = tables.left_of(*n, *i);
            let text = left
                .as_deref()
                .or(shown.get(*i).map(String::as_str))
                .unwrap_or_default();
            out.push(format!("{}| {}", i + 1, line(text)));
            last = Some(*i);
        }
        if taken.last().is_some_and(|t| last.is_none_or(|l| *t > l)) {
            out.push(TABLE.to_string());
        }
        format!(
            "<data source=\"report\" id=\"p{n}\">\n{}\n</data>",
            out.join("\n")
        )
    };
    let blocks: Vec<String> = text.pages.iter().map(block).collect();
    let numbers = text
        .numbers()
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>();
    let filled = prompt.render(&[
        ("glossary", &geology_data::glossary()),
        ("fields", &fields(&SECTIONS[..6])),
        ("rows", &fields(&SECTIONS[6..])),
        ("table", TABLE),
        ("list", &numbers.join(", ")),
        ("pages", &blocks.join("\n\n")),
    ]);
    let (system, user) = filled
        .split_once("\n--- user ---\n")
        .ok_or_else(|| LlmError::unavailable("prompt template: no '--- user ---' line"))?;
    Ok(Request {
        task: TASK,
        prompt_id: prompt.id,
        prompt_version: prompt.version,
        system: system.trim_end().to_string(),
        messages: vec![Message::user_with(user.trim_end(), Vec::new())],
        schema: Some(sikkatu_llm::schema_of::<Reading>()),
        temperature: 0.0,
        max_tokens: MAX_TOKENS,
    })
}

/// What stands in the place of the rows of a table.
const TABLE: &str = "[[table]]";

/// Where a thing stands: a page, and lines of it from one to another, from 0.
fn place(at: &str) -> Option<(u32, usize, usize)> {
    let (page, lines) = at.split_once(':')?;
    let number = |t: &str| {
        numbers_in(t)
            .first()?
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
    };
    let page = u32::try_from(number(page)?).ok()?;
    let (from, to) = match lines.split_once(['-', '\u{2013}']) {
        Some((a, b)) => (number(a)?, number(b)?),
        None => (number(lines)?, number(lines)?),
    };
    (from <= to).then(|| (page, from - 1, to - 1))
}

/// Puts the page and the line itself in the place of `at` in an answer about `text`.
pub fn mend(v: &mut Json, text: &Text, pages: &[PageText]) {
    let sections = |m: &mut Map<String, Json>| {
        for (name, lines) in m.iter_mut() {
            let lines = lines.as_array_mut().into_iter().flatten();
            for l in lines.filter_map(Json::as_object_mut) {
                put_place(name, l, pages);
            }
        }
    };
    match v {
        Json::Object(m) if m.values().all(Json::is_object) => m
            .values_mut()
            .filter_map(Json::as_object_mut)
            .for_each(sections),
        Json::Object(m) => sections(m),
        Json::Array(all) => all
            .iter_mut()
            .filter_map(Json::as_object_mut)
            .for_each(sections),
        _ => {}
    }
    crate::geology_ask::mend(v, &Part::text(text.numbers()), pages);
}

fn put_place(section: &str, l: &mut Map<String, Json>, pages: &[PageText]) {
    let at = match l.remove("at") {
        Some(Json::String(s)) => s,
        Some(Json::Array(all)) => match all.first().and_then(Json::as_str) {
            Some(s) => s.to_string(),
            None => return,
        },
        _ => return,
    };
    let Some((number, from, to)) = place(&at) else {
        return;
    };
    let Some(page) = pages.iter().find(|p| p.number == number) else {
        return;
    };
    let Some(last) = page.lines.len().checked_sub(1) else {
        return;
    };
    // One number past the end of the page is the last line of it.
    let from = if from == last + 1 { last } else { from };
    let lines = page.lines.get(from..=to.min(last)).unwrap_or_default();
    let Some(first) = lines.first() else {
        return;
    };
    l.insert("page".into(), number.into());
    if section == "recommendations" {
        let whole = lines.join(" ");
        let mark = |c: char| "-\u{2013}\u{2022}*\u{b7}".contains(c) || c.is_whitespace();
        let given = l.get("text").and_then(Json::as_str).unwrap_or("");
        // A sentence that begins and ends within its lines is given in its own words.
        if given.is_empty() || !loose(&whole).contains(&loose(given)) {
            l.insert("text".into(), whole.trim_start_matches(mark).into());
        }
        return;
    }
    // The line of the first value that is printed there, or in the one line of the page that
    // prints it: a number of a line may be off by one.
    let besides = [
        "unit", "place", "what", "page", "borehole", "layer", "install",
    ];
    let values = l
        .iter()
        .filter(|(k, _)| !besides.contains(&&k[..]) && !k.ends_with("_unit"));
    let values = values.filter_map(|(_, v)| match v {
        Json::String(s) => Some(loose(s)),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    });
    let values: Vec<String> = values.filter(|v| !v.is_empty()).collect();
    let has = |line: &&String| values.iter().any(|v| loose(line).contains(v));
    let there = lines.iter().find(has).or_else(|| {
        let mut all = page.lines.iter().filter(has);
        all.next().filter(|_| all.next().is_none())
    });
    let quote = there.unwrap_or(first).clone();
    l.insert("quote".into(), quote.into());
}

/// The answer `a` about text without the samples that the tables have, whose answers are
/// `tables`: a log with a graph prints them over again, the numbers where their values put them.
pub fn without(mut a: Answer, tables: &[Answer]) -> Answer {
    let depth = |r: &Reading, l: &SampleLine| -> Option<(String, f64)> {
        let v = geology_data::number(&l.from, r.decimal_mark.char())?.v;
        let (_, to_mm) = geology_data::factor("length", &l.unit)?;
        Some((geology_data::borehole_key(&l.borehole), v * to_mm))
    };
    let blown = |l: &SampleLine| !absent(&l.n) || !absent(&l.blows);
    let mut known: Vec<(String, f64, bool)> = Vec::new();
    for t in tables {
        let of = t.reading.samples.iter();
        let of = of.filter_map(|l| depth(&t.reading, l).map(|(b, d)| (b, d, blown(l))));
        known.extend(of);
    }
    let own = std::mem::take(&mut a.reading.samples);
    let has = |l: &SampleLine| {
        let Some((borehole, at)) = depth(&a.reading, l) else {
            return false;
        };
        let near = |(b, d, n): &(String, f64, bool)| {
            *b == borehole && (d - at).abs() <= SAME_SAMPLE_MM && (*n || !blown(l))
        };
        known.iter().any(near)
    };
    let own: Vec<SampleLine> = own.into_iter().filter(|l| !has(l)).collect();
    a.reading.samples = own;
    a
}

/// The boreholes the text of `pages` names, as lines of an answer about each page: those that
/// are called as the boreholes of `answers` are.
pub fn labels(pages: &[PageText], answers: &[Answer]) -> Vec<Answer> {
    let letters = |label: &str| -> String {
        let of = label.chars().filter(|c| c.is_alphabetic());
        of.flat_map(char::to_lowercase).collect()
    };
    let known: BTreeSet<String> = answers
        .iter()
        .flat_map(|a| {
            let logs = a.reading.logs.iter().map(|l| &l.borehole);
            logs.chain(a.reading.samples.iter().map(|l| &l.borehole))
        })
        .map(|l| letters(l))
        .collect();
    let of_page = |p: &PageText| {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for quote in &p.lines {
            for label in labels_in(quote) {
                let key = geology_data::borehole_key(&label);
                if known.contains(&letters(&label)) && seen.insert(key) {
                    let line =
                        serde_json::json!({"label": label, "page": p.number, "quote": quote});
                    out.push(line);
                }
            }
        }
        let v = serde_json::json!({"decimal_mark": ".", "labels": out});
        let reading = serde_json::from_value(v).ok()?;
        (!out.is_empty()).then(|| Answer {
            part: Part::text(vec![p.number]),
            reading,
        })
    };
    pages.iter().filter_map(of_page).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::geology_read::shown_pages;

    fn page(n: u32, lines: &[&str]) -> Page {
        Page::of_lines(n, lines.iter().map(|l| l.to_string()).collect())
    }

    fn all<'a>(pages: impl IntoIterator<Item = &'a Text>) -> BTreeSet<(u32, usize)> {
        let of = |(n, lines): &(u32, Vec<usize>)| lines.iter().map(|l| (*n, *l)).collect();
        let lines = pages.into_iter().flat_map(|t| t.pages.iter());
        lines.flat_map(|p| -> Vec<(u32, usize)> { of(p) }).collect()
    }

    /// The paper of a report is asked about once, whatever page it is; lines that say another thing
    /// with the same words every time are asked about every time.
    #[test]
    fn what_every_page_has_is_shown_once() {
        let pages: Vec<Page> = (1..9)
            .map(|n| {
                let foot = format!("Example Laboratory, page {n} of 8");
                let log = format!("LOG OF BORING B-{n}");
                let end = format!("Boring terminated at {} feet", 10 + n * n % 7);
                page(n, &["Report EX-1, March 2026", &log, &end, &foot])
            })
            .collect();
        let often = often(&pages);
        assert_eq!(often.len(), 1 + 8, "{often:?}");
        assert!(!often
            .iter()
            .any(|l| l.contains("BORING") || l.contains("feet")));
        let tables = Tables::default();
        let first = parts(&pages, &tables, &often, Which::A);
        let shown = all(&first);
        assert!(shown.contains(&(1, 0)) && !shown.contains(&(2, 0)));
        assert!((1..9).all(|n| shown.contains(&(n, 1)) && shown.contains(&(n, 2))));
        // Both readings are asked about the same lines, the second from the end.
        let second = parts(&pages, &tables, &often, Which::B);
        assert_eq!(all(&second), shown);
        assert_eq!((first[0].pages[0].0, second[0].pages[0].0), (1, 8));
        // A few pages have no paper: what they say twice they say twice.
        assert!(super::often(&pages[..4]).is_empty());
    }

    /// The questions go out at once, so none is much longer than another; a question whose answer
    /// has no room is halved down to a line.
    #[test]
    fn long_texts_go_in_even_parts() {
        let line = "The soil is described in the chapter about the soil of the site.";
        let pages: Vec<Page> = (1..31)
            .map(|n| page(n, &vec![line; if n == 30 { 2 } else { 20 }]))
            .collect();
        let of = parts(&pages, &Tables::default(), &BTreeSet::new(), Which::A);
        let long = |t: &Text| t.pages.iter().map(|(_, l)| l.len()).sum::<usize>();
        let (least, most) = (of.iter().map(long).min(), of.iter().map(long).max());
        assert!(
            of.len() > 3 && most.unwrap() * 2 <= least.unwrap() * 3,
            "{least:?} {most:?}"
        );
        assert_eq!(all(&of).len(), 29 * 20 + 2);
        let mut waiting = vec![of[0].clone()];
        let mut lines = 0;
        while let Some(t) = waiting.pop() {
            match t.halves() {
                Some(two) => {
                    assert_eq!(two.iter().map(long).sum::<usize>(), long(&t));
                    waiting.extend(two);
                }
                None => lines += long(&t),
            }
        }
        assert_eq!(lines, long(&of[0]));
    }

    /// An answer says where a thing stands, and the line itself is put there: that of its value,
    /// when the number of the line is off by one. A recommendation is its lines.
    #[test]
    fn a_place_becomes_the_line_that_stands_there() {
        let pages = [page(
            4,
            &[
                "Boring B-1",
                "Elevation 102.5 ft, water at 8.0 ft",
                "- Footings may be designed",
                "for 2,500 psf.",
            ],
        )];
        let (shown, _) = shown_pages(&pages);
        let text = Text {
            pages: vec![(4, vec![0, 1, 2, 3])],
        };
        let mended = |v: Json| {
            let mut v = v;
            mend(&mut v, &text, &shown);
            v
        };
        let v = mended(json!({
            "logs": [
                {"borehole": "B-1", "ground": "102.5", "unit": "ft", "at": "4:2"},
                {"borehole": "B-1", "water": "8.0", "unit": "ft", "at": "4:1"},
            ],
            "recommendations": [{"at": "4:3-4"}, {"at": "4:3\u{2013}4", "text": "for 2,500 psf."}]
        }));
        let line = "Elevation 102.5 ft, water at 8.0 ft";
        for l in v["logs"].as_array().unwrap() {
            assert_eq!((&l["page"], &l["quote"]), (&json!(4), &json!(line)));
        }
        let texts: Vec<&str> = (0..2)
            .map(|i| v["recommendations"][i]["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            texts,
            ["Footings may be designed for 2,500 psf.", "for 2,500 psf."]
        );
        for (at, want) in [
            ("4:2", Some((4, 1, 1))),
            ("p4: 3-4", Some((4, 2, 3))),
            ("4", None),
            ("4:0", None),
            ("4:4-3", None),
        ] {
            assert_eq!(place(at), want, "{at}");
        }
        // A place that is not there leaves the line without a quote; one line past the end of
        // the page is its last.
        for at in ["9:9", "4:6", "4:6-9", "4:99999999999999999999"] {
            let v = mended(
                json!({"logs": [{"borehole": "B-1", "ground": "1", "at": at}],
                "recommendations": [{"at": at}]}),
            );
            assert!(
                v["logs"][0].get("quote").is_none_or(|q| q == ""),
                "{at}: {v}"
            );
        }
        let v = mended(
            json!({"logs": [{"borehole": "B-1", "ground": "1", "at": "4:5"}],
            "recommendations": [{"at": "4:5"}, {"at": "4:5-7"}]}),
        );
        assert_eq!(v["logs"][0]["quote"], "for 2,500 psf.");
        assert_eq!(v["recommendations"][1]["text"], "for 2,500 psf.");
    }

    /// A log prints over again what the tables of its report have; what they have not stays.
    #[test]
    fn samples_of_a_table_are_not_taken_from_the_text_too() {
        let answer = |rows: &[(&str, &str, &str)]| {
            let row = |(borehole, from, n): &(&str, &str, &str)| {
                json!({"borehole": borehole,
                "from": from, "unit": "m", "n": n, "page": 1, "quote": ""})
            };
            let rows: Vec<Json> = rows.iter().map(row).collect();
            Answer {
                part: Part::text(vec![1]),
                reading: serde_json::from_value(json!({"decimal_mark": ".", "samples": rows}))
                    .unwrap(),
            }
        };
        let table = [answer(&[
            ("BH-1", "1.50", "9"),
            ("BH-1", "3.00", ""),
            ("BH-2", "1.50", "7"),
        ])];
        let text = answer(&[
            ("BH 1", "1.60", "9"),
            ("BH-1", "3.10", "12"),
            ("BH-1", "4.50", "21"),
            ("BH-3", "1.50", "5"),
        ]);
        let left = without(text, &table).reading.samples;
        let left: Vec<&str> = left.iter().map(|l| &l.from[..]).collect();
        assert_eq!(left, ["3.10", "4.50", "1.50"]);
    }
}
