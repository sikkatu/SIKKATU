// SPDX-License-Identifier: AGPL-3.0-or-later
//! A stand-in for a language model that knows a report of `tests/geology/pdf/` by heart (PR 6.9):
//! to a question about some pages of it, about a piece of one or about the columns of its
//! tables, it says what the answers written by hand say of them. The records of the reports are
//! made with it, and the tests of the operations, of the server and of the package of Operit
//! read reports with it.
//!
//! What it knows is `NAME.hand.json`, a list of four: all that the first reading and the second
//! take from the report, and what each of them says of the columns of its tables. There a kind
//! of tables is called by the name of one of them (`"kind": "1.2"`), as the questions number the
//! kinds themselves.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{json, Value};

/// What only a question of the second reading has in its words: "Write out" at the end of one
/// about pages, "What" at the end of one about tables.
pub const SECOND: [&str; 3] = [
    "\u{412}\u{44b}\u{43f}\u{438}\u{448}\u{438} \u{441}\u{442}",
    "\u{412}\u{44b}\u{43f}\u{438}\u{448}\u{438} \u{441}\u{432}",
    "\u{427}\u{442}\u{43e} \u{432} \u{441}\u{442}\u{43e}\u{43b}\u{431}\u{446}\u{430}\u{445} \u{43a}",
];

/// Whether the words of a question are those of the second reading.
pub fn is_second(asked: &str) -> bool {
    SECOND.iter().any(|w| asked.contains(w))
}

/// A file of `tests/geology/pdf/`.
pub fn report(file: &str) -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.join("../tests/geology/pdf").join(file)
}

/// The blocks of the report in a question whose names begin with `kind`: their names and texts.
fn blocks<'a>(asked: &'a str, kind: &str) -> Vec<(&'a str, &'a str)> {
    let open = format!("<data source=\"report\" id=\"{kind}");
    let of = |block: &'a str| {
        let (name, rest) = block.split_once('"').unwrap();
        let text = rest.split_once('>').unwrap().1;
        (name, text.split_once("</data>").unwrap().0)
    };
    asked.split(&open[..]).skip(1).map(of).collect()
}

fn plain(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub struct ByHeart {
    /// The answers of the first reading and of the second.
    pub knows: [Value; 2],
    /// What they say of the columns of the tables.
    pub names: [Value; 2],
    /// It breaks off in the middle of an answer of more lines, whatever it was told.
    pub rows: usize,
    /// The first reading and the second pass over the lines with these words, unless they are
    /// asked for one line by itself.
    pub blind: [Vec<String>; 2],
}

impl ByHeart {
    pub fn of(name: &str) -> ByHeart {
        let text = std::fs::read_to_string(report(&format!("{name}.hand.json"))).unwrap();
        ByHeart::knowing(&serde_json::from_str(&text).unwrap())
    }

    /// One that knows what `hand` says.
    pub fn knowing(hand: &Value) -> ByHeart {
        ByHeart {
            knows: [hand[0].clone(), hand[1].clone()],
            names: [hand[2].clone(), hand[3].clone()],
            rows: usize::MAX,
            blind: Default::default(),
        }
    }

    /// One that cannot tell the columns of a table: every row is to be written out.
    pub fn by_rows(mut self) -> ByHeart {
        for names in &mut self.names {
            for kind in names["kinds"].as_array_mut().into_iter().flatten() {
                *kind = json!({"kind": kind["kind"], "section": "rows"});
            }
        }
        self
    }

    /// What it says to the words `asked` of a request.
    pub fn says(&self, asked: &str) -> String {
        let which = usize::from(is_second(asked));
        if !blocks(asked, "K").is_empty() {
            return self.says_of_tables(asked, which);
        }
        let pages: BTreeMap<u64, &str> = blocks(asked, "p")
            .into_iter()
            .map(|(n, text)| (n.parse().unwrap(), text))
            .collect();
        assert!(!pages.is_empty(), "no request of a reading: {asked}");
        // The lines of a question about the text have numbers.
        let numbered = pages
            .values()
            .any(|t| t.trim_start().starts_with(|c: char| c.is_ascii_digit()))
            && pages.values().all(|t| t.lines().any(|l| l.contains("| ")));
        let mut out = self.knows[which].clone();
        let mut rows = 0;
        for lines in out.as_object_mut().unwrap().values_mut() {
            if let Value::Array(all) = lines {
                let own = all.iter().filter_map(|l| match numbered {
                    true => self.of_text(l, &pages, which),
                    false => self.is_wanted(l, &pages, which).then(|| l.clone()),
                });
                *all = own.collect();
                rows += all.len();
            }
        }
        let text = out.to_string();
        match rows > self.rows {
            true => text.chars().take(text.chars().count() / 2).collect(),
            false => text,
        }
    }

    fn passes_over(&self, quote: &str, which: usize) -> bool {
        self.blind[which].iter().any(|w| quote.contains(w))
    }

    /// Whether the line `l` is of a page in the question; of a page in pieces only what is
    /// between the marks is wanted.
    fn is_wanted(&self, l: &Value, pages: &BTreeMap<u64, &str>, which: usize) -> bool {
        let Some(text) = pages.get(&l["page"].as_u64().unwrap()) else {
            return false;
        };
        let quote = plain(l["quote"].as_str().or(l["text"].as_str()).unwrap());
        let pieces = text.split("[[from here]]").skip(1);
        let lines = pieces.flat_map(|p| p.split("[[to here]]").next().unwrap().lines());
        let lines: Vec<String> = lines.map(plain).filter(|l| !l.is_empty()).collect();
        match &lines[..] {
            [] => !self.passes_over(&quote, which),
            [one] => one.contains(&quote),
            all => all.iter().any(|l| l.contains(&quote)) && !self.passes_over(&quote, which),
        }
    }

    /// The line `l` as an answer about text has it: with the numbers of the lines it is in.
    fn of_text(&self, l: &Value, pages: &BTreeMap<u64, &str>, which: usize) -> Option<Value> {
        let page = l["page"].as_u64()?;
        let quote = plain(l["quote"].as_str().or(l["text"].as_str())?);
        let of = pages.get(&page)?.lines().filter_map(|l| l.split_once("| "));
        let lines: Vec<(&str, String)> = of.map(|(n, text)| (n, plain(text))).collect();
        // The fewest lines one after another that have it all.
        let has = |from: usize, len: usize| {
            let all: Vec<&str> = lines
                .get(from..from + len)?
                .iter()
                .map(|(_, t)| &t[..])
                .collect();
            all.join(" ")
                .contains(&quote)
                .then_some((from, from + len - 1))
        };
        let tries = (1..=lines.len()).flat_map(|len| (0..lines.len()).map(move |from| (from, len)));
        let (from, to) = tries.into_iter().find_map(|(from, len)| has(from, len))?;
        if self.passes_over(&quote, which) {
            return None;
        }
        let mut out = l.clone();
        let fields = out.as_object_mut().unwrap();
        fields.remove("page");
        fields.remove("quote");
        let at = match from == to {
            true => format!("{page}:{}", lines[from].0),
            false => format!("{page}:{}-{}", lines[from].0, lines[to].0),
        };
        fields.insert("at".into(), at.into());
        Some(out)
    }

    fn says_of_tables(&self, asked: &str, which: usize) -> String {
        // The kinds of the question by the names of their tables.
        let mut kinds: BTreeMap<String, String> = BTreeMap::new();
        for (n, text) in blocks(asked, "K") {
            let tables = text.lines().rev().find_map(|l| l.strip_prefix("tables: "));
            for t in tables.unwrap().split(", ") {
                kinds.insert(t.to_string(), format!("K{n}"));
            }
        }
        let knows = &self.names[which];
        let of = |l: &Value| -> Option<Value> {
            let mut l = l.clone();
            l["kind"] = kinds.get(l["kind"].as_str().unwrap())?.clone().into();
            Some(l)
        };
        let all = |f: &str| knows[f].as_array().cloned().unwrap_or_default();
        let told: Vec<Value> = all("kinds").iter().filter_map(of).collect();
        let whose = |t: &Value| {
            let mut t = t.clone();
            t["tables"]
                .as_array_mut()
                .unwrap()
                .retain(|n| kinds.contains_key(n.as_str().unwrap()));
            Some(t).filter(|t| t["tables"] != json!([]))
        };
        let tables: Vec<Value> = all("tables").iter().filter_map(whose).collect();
        json!({"kinds": told, "tables": tables}).to_string()
    }
}
