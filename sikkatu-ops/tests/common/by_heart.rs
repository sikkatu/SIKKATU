// SPDX-License-Identifier: AGPL-3.0-or-later
//! A stand-in for a language model that knows a report of `tests/geology/pdf/` by heart (PR 6.9):
//! to a request for some pages, or for a piece of one, it says what the answers written by hand
//! say of them. The tests of the operations, of the server and of the package of Operit read
//! reports with it.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;

/// What only a request of the second reading has in its words: "Write out the pages".
pub const SECOND: &str = "\u{412}\u{44b}\u{43f}\u{438}\u{448}\u{438} \u{441}\u{442}";

/// A file of `tests/geology/pdf/`.
pub fn report(file: &str) -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.join("../tests/geology/pdf").join(file)
}

pub struct ByHeart {
    /// The answers of the first reading and of the second.
    pub knows: [Value; 2],
    /// It breaks off in the middle of an answer of more lines, whatever it was told.
    pub rows: usize,
    /// The first reading and the second pass over the lines with these words, unless they are
    /// what is asked for by marks.
    pub blind: [Vec<String>; 2],
}

impl ByHeart {
    pub fn of(name: &str) -> ByHeart {
        let text = std::fs::read_to_string(report(&format!("{name}.hand.json"))).unwrap();
        let hand: Value = serde_json::from_str(&text).unwrap();
        ByHeart {
            knows: [hand[0].clone(), hand[1].clone()],
            rows: usize::MAX,
            blind: Default::default(),
        }
    }

    /// What it says to the words `asked` of a request.
    pub fn says(&self, asked: &str) -> String {
        let mut pages: BTreeMap<u64, &str> = BTreeMap::new();
        for block in asked.split("<data source=\"report\" id=\"p").skip(1) {
            let (number, rest) = block.split_once('"').unwrap();
            let (text, _) = rest.split_once("</data>").unwrap();
            pages.insert(number.parse().unwrap(), text);
        }
        assert!(!pages.is_empty(), "no request of a reading: {asked}");
        let which = usize::from(asked.contains(SECOND));
        let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        // Of a page in pieces only what is between the marks is wanted.
        let wanted = |line: &Value| {
            let Some(text) = pages.get(&line["page"].as_u64().unwrap()) else {
                return false;
            };
            let quote = plain(line["quote"].as_str().or(line["text"].as_str()).unwrap());
            let mut pieces = text.split("[[from here]]").skip(1).peekable();
            if pieces.peek().is_none() {
                return !self.blind[which].iter().any(|w| quote.contains(w));
            }
            let lines = pieces.flat_map(|p| p.split("[[to here]]").next().unwrap().lines());
            lines.into_iter().any(|l| plain(l).contains(&quote))
        };
        let mut out = self.knows[which].clone();
        let mut rows = 0;
        for lines in out.as_object_mut().unwrap().values_mut() {
            if let Value::Array(all) = lines {
                all.retain(wanted);
                rows += all.len();
            }
        }
        let text = out.to_string();
        match rows > self.rows {
            true => text.chars().take(text.chars().count() / 2).collect(),
            false => text,
        }
    }
}
