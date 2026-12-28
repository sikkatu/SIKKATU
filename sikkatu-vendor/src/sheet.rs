// SPDX-License-Identifier: AGPL-3.0-or-later
//! A table as names and values: which of its columns name the rows, which of its rows name the
//! columns, and what a reading of it says ([`Reading`]): of what part its records are, whether
//! they are its columns or its rows, and what each of the others is. The program makes such a
//! reading by its words ([`crate::words`]), the language model by looking at the table
//! ([`crate::ask`]); the numbers are taken by either in one way ([`crate::take`]).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sikkatu_brief::grids::{is_figure, is_title, Cell, Grid};

use crate::printed::{clean, is_absent, is_model, is_unit};

/// What the records of a table are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// Each column of values is one, and a row is a field.
    Columns,
    /// Each row is one, and a column is a field.
    Rows,
    /// Rows and columns are the two sides of a matrix.
    Matrix,
}

/// What a row or a column of a table is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pick {
    /// Its number, from 0.
    pub line: usize,
    pub field: String,
    /// Which of the numbers of its cells it is, from 1, where they have several.
    pub nth: Option<usize>,
}

/// What a table says of a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub part: String,
    pub by: By,
    pub picks: Vec<Pick>,
    /// What is the same in all of its records and stands in its title.
    pub all: Vec<(String, String)>,
}

/// A table with its names parted from its values.
pub struct Sheet<'a> {
    pub grid: &'a Grid,
    /// How many of its columns name the rows.
    pub left: usize,
    /// How many of its rows name the columns.
    pub top: usize,
}

/// The words a value may begin with: `\u{43e}\u{442} 40`, `\u{43d}\u{435} \u{43c}\u{435}\u{43d}\u{435}\u{435} 35`, `up to 60`.
const BEFORE: [&str; 10] = [
    "\u{43e}\u{442} ",
    "\u{434}\u{43e} ",
    "\u{43d}\u{435} \u{43c}\u{435}\u{43d}\u{435}\u{435} ",
    "\u{43d}\u{435} \u{431}\u{43e}\u{43b}\u{435}\u{435} ",
    "up to ",
    "from ",
    "max. ",
    "min. ",
    "max ",
    "min ",
];

/// Whether the text of a cell is a value: a number with its unit, a model, or the sign that there
/// is none.
pub fn is_value(text: &str) -> bool {
    let t = clean(text);
    let low = t.to_lowercase();
    let bare = BEFORE
        .iter()
        .find_map(|w| low.strip_prefix(w))
        .unwrap_or(&low);
    let sign = |c: char| {
        "<>=~+-(\u{b1}\u{2264}\u{2265}\u{2013}\u{2212}\u{424}\u{444}\u{3a6}\u{3c6}\u{d8}\u{f8}\u{2205} ".contains(c)
    };
    let number = bare
        .trim_start_matches(sign)
        .starts_with(|c: char| c.is_ascii_digit());
    // `168 \u{2264} A < 224` is a value and `A < 56` too.
    let letter = bare.len() > 2 && bare.as_bytes()[0].is_ascii_alphabetic();
    let compared = letter
        && bare[1..]
            .trim_start()
            .starts_with(['<', '>', '\u{2264}', '\u{2265}']);
    let words = bare
        .split_whitespace()
        .filter(|w| w.chars().all(char::is_alphabetic))
        .count();
    is_absent(&t) || is_model(&t) || compared || (number && words < 6)
}

impl<'a> Sheet<'a> {
    pub fn of(grid: &'a Grid) -> Sheet<'a> {
        let own = |r: usize, c: usize| -> Option<&Cell> {
            grid.at(r, c).filter(|x| x.rows.0 == r && x.columns.0 == c)
        };
        let count = |c: usize, is: &dyn Fn(&str) -> bool| {
            (0..grid.rows)
                .filter_map(|r| own(r, c))
                .filter(|x| is(&x.text))
                .count()
        };
        let left = (0..grid.columns).find(|c| {
            let (values, units) = (count(*c, &is_value), count(*c, &is_unit));
            let texts = count(*c, &|t| !is_value(t) && !is_unit(t));
            values > 0 && values + 1 >= texts && values > units
        });
        let left = left.unwrap_or(grid.columns.saturating_sub(1));
        // The first row whose own cells are values for the most part.
        let begins = |r: &usize| {
            let cells: Vec<&Cell> = (0..grid.columns).filter_map(|c| own(*r, c)).collect();
            let values = cells.iter().filter(|c| is_value(&c.text)).count();
            let first = grid.at(*r, 0).is_none_or(|c| c.rows.0 == *r);
            let wide =
                cells.len() == 1 && cells[0].columns.1 - cells[0].columns.0 + 1 == grid.columns;
            first && !wide && values * 2 >= cells.len() && values > 0
        };
        let top = (0..grid.rows).find(begins).unwrap_or(1).min(grid.rows - 1);
        Sheet { grid, left, top }
    }

    /// The same for taking its rows: one of units under the heading is of the heading, though
    /// there may be numbers beside them: `kW | HP | | 8 | 10 | 14`.
    pub fn of_rows(grid: &'a Grid) -> Sheet<'a> {
        let mut sheet = Sheet::of(grid);
        let (r, next) = (sheet.top, sheet.top + 1);
        let unit = |c: usize| is_unit(grid.text(r, c)) && is_value(grid.text(next, c));
        if next < grid.rows && (0..grid.columns).any(unit) {
            sheet.top = next;
        }
        sheet
    }

    /// The cells over one another in the column `c` of the first `rows` rows, or beside one
    /// another in a row: the texts, each once.
    fn joined(&self, cells: impl Iterator<Item = Option<&'a Cell>>) -> String {
        let mut last: Option<&Cell> = None;
        let mut out: Vec<&str> = Vec::new();
        for c in cells.flatten() {
            if last != Some(c) {
                out.push(&c.text);
            }
            last = Some(c);
        }
        out.join(" ")
    }

    /// The name of the row `r`: what stands before its values.
    pub fn row_name(&self, r: usize) -> String {
        self.joined((0..self.left).map(|c| self.grid.at(r, c)))
    }

    /// The name of the column `c`: what stands over its values.
    pub fn column_name(&self, c: usize) -> String {
        self.joined((0..self.top).map(|r| self.grid.at(r, c)))
    }

    /// The lowest of the names over the column `c`: what is said of it alone.
    pub fn column_own(&self, c: usize) -> &'a str {
        let alone = |cell: &&Cell| {
            cell.columns.0 == cell.columns.1 && cell.text.contains(char::is_alphabetic)
        };
        let over = (0..self.top).rev().filter_map(|r| self.grid.at(r, c));
        over.filter(alone)
            .find(|cell| !is_unit(&cell.text))
            .map_or("", |cell| &cell.text)
    }

    /// The row `r` as it is printed, its cells parted by bars.
    pub fn row_text(&self, r: usize) -> String {
        let mut last: Option<&Cell> = None;
        let mut out: Vec<&str> = Vec::new();
        for c in 0..self.grid.columns {
            let Some(cell) = self.grid.at(r, c) else {
                continue;
            };
            if last != Some(cell) {
                out.push(&cell.text);
            }
            last = Some(cell);
        }
        out.join(" | ")
    }
}

/// The number of a table in its title: `3-4.9` of `Table 3-4.9: Indoor unit main pipes`.
pub fn table_number(title: &str) -> Option<String> {
    if !is_title(title) || is_figure(title) {
        return None;
    }
    let word = title
        .split_whitespace()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()));
    // `\u{8868}3-1` has no space.
    let word = word.or_else(|| {
        let at = title.find(|c: char| c.is_ascii_digit())?;
        title[at..].split_whitespace().next()
    })?;
    let own = |c: char| c.is_ascii_alphanumeric() || "-.\u{2013}".contains(c);
    let number: String = word.chars().take_while(|c| own(*c)).collect();
    let number = number.trim_end_matches(['.', '-']).to_string();
    (!number.is_empty() && number.len() < 12).then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_told_from_names() {
        for v in [
            "22.4",
            "\u{3a6}9.53",
            "< 168",
            "168 \u{2264} A < 224",
            "A < 56",
            "\u{2264} 1000m",
            "/",
            "MV6-R252WV2RN1",
            "-15 ~ 52",
            "281 l",
            "50%~100%",
            "\u{43e}\u{442} 40",
            "\u{43d}\u{435} \u{43c}\u{435}\u{43d}\u{435}\u{435} 35",
            "8HP",
        ] {
            assert!(is_value(v), "{v}");
        }
        for v in [
            "Capacity",
            "DC inverter",
            "Outdoor Unit Capacity (HP)",
            "R410A",
            "L1+ 2 x \u{1a9}{L2 to L9}",
            "Soft start",
        ] {
            assert!(!is_value(v), "{v}");
        }
    }

    #[test]
    fn a_table_is_named_by_its_number() {
        let of = |t: &str| table_number(t).unwrap_or_default();
        assert_eq!(of("Table 3-4.9: Indoor unit main pipes"), "3-4.9");
        assert_eq!(of("\u{422}\u{430}\u{431}\u{43b}\u{438}\u{446}\u{430} 5. \u{420}\u{430}\u{437}\u{43c}\u{435}\u{440}\u{44b}"), "5");
        assert_eq!(of("\u{8868}3-1 \u{89c4}\u{683c}"), "3-1");
        assert_eq!(of("4 Specifications"), "");
    }
}
