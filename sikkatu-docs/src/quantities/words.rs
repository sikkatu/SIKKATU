// SPDX-License-Identifier: AGPL-3.0-or-later
//! The words of the schedules in the current language: `data/texts_*.json`, object
//! `quantities`, and the letters of the marks, object `marks`.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::lang::{object, ByLang, TextFile};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Words {
    /// The sheets by their keys: a short name, and what is in it.
    tables: BTreeMap<String, [String; 2]>,
    columns: BTreeMap<String, String>,
    /// Kinds of words by their keys: `sorts`, `pours`, `shapes`.
    words: BTreeMap<String, BTreeMap<String, String>>,
}

pub fn words() -> &'static Words {
    static W: ByLang<Words> = ByLang::new();
    object(TextFile::Texts, "quantities", &W)
}

fn letters() -> &'static BTreeMap<String, String> {
    static L: ByLang<BTreeMap<String, String>> = ByLang::new();
    object(TextFile::Texts, "marks", &L)
}

impl Words {
    /// The name of a sheet, and what is in it.
    pub fn table(&self, key: &str) -> [&str; 2] {
        match self.tables.get(key) {
            Some([name, about]) => [name, about],
            None => {
                debug_assert!(false, "no name of the sheet {key}");
                ["?", ""]
            }
        }
    }

    pub fn column(&self, key: &str) -> String {
        self.columns
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }

    /// A word by its kind and its key; what has none is itself.
    pub fn word(&self, kind: &str, key: &str) -> String {
        let of = self.words.get(kind).and_then(|w| w.get(key));
        of.cloned().unwrap_or_else(|| key.to_string())
    }

    pub fn has(&self, kind: &str, key: &str) -> bool {
        self.words.get(kind).is_some_and(|w| w.contains_key(key))
    }

    pub fn has_column(&self, key: &str) -> bool {
        self.columns.contains_key(key)
    }

    pub fn has_table(&self, key: &str) -> bool {
        self.tables.contains_key(key)
    }
}

/// A mark: the letters of its sort of part and its number.
pub fn mark(sort: &str, n: u32) -> String {
    let of = letters().get(sort).map_or("", String::as_str);
    format!("{of}{n}")
}
