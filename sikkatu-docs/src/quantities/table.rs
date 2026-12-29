// SPDX-License-Identifier: AGPL-3.0-or-later
//! A schedule: columns with a key each, rows of cells, sums under them. The same table becomes a
//! file for another program (CSV: keys, the marks the numbers of its language have), a sheet of a
//! workbook for people ([`super::xlsx`]: words and numbers of its language) and an answer (JSON).
//!
//! Numbers are reckoned as they are and rounded here alone, by what they measure
//! (`data/number_format.json`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_model::lang::{current, Lang};

use super::words::words;

/// The text of `data/number_format.json`.
const FORMAT: &str = include_str!("../../../data/number_format.json");

/// What a number measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    M3,
    /// Of what is ordered, that comes by halves.
    OrderM3,
    M2,
    M,
    Mm,
    Kg,
    Kn,
    Deg,
    /// A part of a whole.
    Share,
    Pct,
}

/// How numbers are written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NumberFormat {
    #[allow(dead_code)]
    note: String,
    /// The digits after the point.
    places: BTreeMap<Unit, usize>,
    /// By the language of the project.
    csv: BTreeMap<String, Marks>,
}

/// What parts the cells of a line of a CSV file, and the whole of a number from its fraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marks {
    pub separator: char,
    pub decimal: char,
}

fn format() -> &'static NumberFormat {
    static F: OnceLock<NumberFormat> = OnceLock::new();
    F.get_or_init(|| serde_json::from_str(FORMAT).expect("data/number_format.json"))
}

impl Unit {
    pub fn places(self) -> usize {
        format().places.get(&self).copied().unwrap_or(3)
    }

    /// A number as it is written, with a point.
    pub fn text(self, v: f64) -> String {
        let s = format!("{:.*}", self.places(), v);
        // Nothing is not less than nothing.
        match s.strip_prefix('-') {
            Some(rest) if rest.chars().all(|c| matches!(c, '0' | '.')) => rest.to_string(),
            _ => s,
        }
    }

    /// The same as a number.
    pub fn round(self, v: f64) -> f64 {
        self.text(v).parse().unwrap_or(v)
    }
}

impl Marks {
    /// Those of a language.
    pub fn of(l: Lang) -> Marks {
        let own = format().csv.get(l.tag()).copied();
        own.unwrap_or(Marks {
            separator: ',',
            decimal: '.',
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    None,
    /// A name, a mark, an id.
    Text(String),
    /// A word of ours by its kind and its key: the key in a file for a program.
    Word(&'static str, String),
    Whole(i64),
    Real(f64, Unit),
}

impl Cell {
    pub fn text(s: impl Into<String>) -> Cell {
        Cell::Text(s.into())
    }

    pub fn word(kind: &'static str, key: impl Into<String>) -> Cell {
        Cell::Word(kind, key.into())
    }

    pub fn whole(v: impl TryInto<i64>) -> Cell {
        v.try_into().map_or(Cell::None, Cell::Whole)
    }

    fn csv(&self, m: Marks) -> String {
        let quoted = |s: &str| {
            let odd = |c: char| c == m.separator || matches!(c, '"' | '\n' | '\r');
            if s.contains(odd) {
                format!("\"{}\"", s.replace('"', "\"\""))
            } else {
                s.to_string()
            }
        };
        match self {
            Cell::None => String::new(),
            Cell::Text(s) | Cell::Word(_, s) => quoted(s),
            Cell::Whole(v) => v.to_string(),
            Cell::Real(v, u) => quoted(&u.text(*v).replace('.', &m.decimal.to_string())),
        }
    }

    pub fn json(&self) -> Value {
        match self {
            Cell::None => Value::Null,
            Cell::Text(s) | Cell::Word(_, s) => json!(s),
            Cell::Whole(v) => json!(v),
            Cell::Real(v, u) => {
                let v = u.round(*v);
                // 12.0 is 12.
                if v.fract() == 0.0 && v.abs() < 1e15 {
                    json!(v as i64)
                } else {
                    json!(v)
                }
            }
        }
    }
}

/// A column: its key, and its name where that is not among the words.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub key: String,
    pub name: Option<String>,
}

impl From<&str> for Column {
    fn from(key: &str) -> Column {
        Column {
            key: key.to_string(),
            name: None,
        }
    }
}

impl Column {
    /// What people read over it.
    pub fn head(&self) -> String {
        let own = self.name.clone();
        own.unwrap_or_else(|| words().column(&self.key))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// The name of its file, and of its texts.
    pub key: &'static str,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
    /// The first cell of a sum says of what it is.
    pub sums: Vec<Vec<Cell>>,
}

impl Table {
    pub fn new(key: &'static str, columns: &[&str]) -> Table {
        Table {
            key,
            columns: columns.iter().map(|c| Column::from(*c)).collect(),
            rows: Vec::new(),
            sums: Vec::new(),
        }
    }

    pub fn put(&mut self, row: Vec<Cell>) {
        debug_assert_eq!(row.len(), self.columns.len(), "{}", self.key);
        self.rows.push(row);
    }

    /// A sum: what it is of, then cells by the keys of their columns.
    pub fn sum(&mut self, of: Cell, cells: &[(&str, Cell)]) {
        let mut row = vec![Cell::None; self.columns.len()];
        row[0] = of;
        for (key, cell) in cells {
            if let Some(k) = self.at(key) {
                row[k] = cell.clone();
            }
        }
        self.sums.push(row);
    }

    fn at(&self, key: &str) -> Option<usize> {
        self.columns.iter().position(|c| c.key == key)
    }

    /// The numbers of a column together.
    pub fn total(&self, key: &str) -> f64 {
        let Some(k) = self.at(key) else { return 0.0 };
        let of = self.rows.iter().map(|r| match &r[k] {
            Cell::Real(v, _) => *v,
            Cell::Whole(v) => *v as f64,
            _ => 0.0,
        });
        of.sum()
    }

    /// The file for another program: UTF-8 with the mark Excel tells it by, a line for every row.
    pub fn csv(&self) -> String {
        let m = Marks::of(current());
        let line = |cells: &mut dyn Iterator<Item = String>| {
            let cells: Vec<String> = cells.collect();
            format!("{}\r\n", cells.join(&m.separator.to_string()))
        };
        let mut out = String::from("\u{feff}");
        out.push_str(&line(&mut self.columns.iter().map(|c| c.key.clone())));
        for r in self.rows.iter().chain(&self.sums) {
            out.push_str(&line(&mut r.iter().map(|c| c.csv(m))));
        }
        out
    }

    /// The rows as objects, without what is empty.
    pub fn json(&self) -> Value {
        let row = |r: &Vec<Cell>| -> Value {
            let cells = self.columns.iter().zip(r);
            let full = cells.filter(|(_, c)| **c != Cell::None);
            full.map(|(c, v)| (c.key.clone(), v.json())).collect()
        };
        self.rows.iter().map(row).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::lang::with;

    fn table() -> Table {
        let mut t = Table::new("concrete", &["mark", "count", "volume_m3"]);
        t.put(vec![
            Cell::text("K; \"1\""),
            Cell::Whole(12),
            Cell::Real(7.2359, Unit::M3),
        ]);
        t.sum(
            Cell::word("sums", "all"),
            &[("volume_m3", Cell::Real(-0.0001, Unit::M3))],
        );
        t
    }

    /// Each language has the marks its spreadsheets read.
    #[test]
    fn a_file_has_the_marks_of_its_language() {
        let ru = with(Lang::Ru, || table().csv());
        assert_eq!(
            ru,
            "\u{feff}mark;count;volume_m3\r\n\"K; \"\"1\"\"\";12;7,236\r\nall;;0,000\r\n"
        );
        let th = with(Lang::Th, || table().csv());
        assert_eq!(
            th,
            "\u{feff}mark,count,volume_m3\r\n\"K; \"\"1\"\"\",12,7.236\r\nall,,0.000\r\n"
        );
        for l in Lang::ALL {
            let m = Marks::of(l);
            assert_ne!(m.separator, m.decimal, "{l}");
            assert_eq!(m.decimal == ',', l.decimal_comma(), "{l}");
        }
    }

    #[test]
    fn an_answer_has_no_empty_cells_and_rounds_as_the_file_does() {
        let t = table();
        assert_eq!(
            t.json(),
            json!([{"mark": "K; \"1\"", "count": 12, "volume_m3": 7.236}])
        );
        assert_eq!(Cell::Real(12.0, Unit::Kg).json(), json!(12));
        assert!((t.total("volume_m3") - 7.2359).abs() < 1e-12);
    }
}
