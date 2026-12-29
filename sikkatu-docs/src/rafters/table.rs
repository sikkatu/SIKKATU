// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tables on the sheets of a roof: lines and texts, as drawings have them.

use crate::paper::{lines, longest, style, wide, Ink, Paper, Stand, P2};

/// A table: its name over it, its columns with their widths in millimetres of paper, its rows.
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<String>>,
    /// The first of its columns names sheets.
    pub of_sheets: bool,
    /// Over and under the words of a row together.
    pad: f64,
}

pub struct Column {
    pub head: String,
    pub wide: f64,
    /// Numbers stand to the right, words to the left.
    pub number: bool,
}

/// Between the lines of a row, and from the letters to the lines of the table.
const LINE: f64 = 3.9;
const GAP: f64 = 1.0;
const NAME: f64 = 6.5;
/// What there is over and under the words of a row, and how much less there may be where that
/// saves a sheet.
const PADS: [f64; 4] = [1.6, 1.3, 1.0, 0.7];

impl Table {
    pub fn new(name: String, columns: &[(String, f64, bool)]) -> Table {
        let one = |(head, wide, number): &(String, f64, bool)| Column {
            head: head.clone(),
            wide: *wide,
            number: *number,
        };
        Table {
            name,
            columns: columns.iter().map(one).collect(),
            rows: Vec::new(),
            of_sheets: false,
            pad: PADS[0],
        }
    }

    /// Without the columns nothing stands in, each as wide as it has to be ([`Table::fitted`]).
    pub fn trimmed(mut self) -> Table {
        let some = |i: usize| self.rows.iter().any(|r| !r[i].is_empty());
        let keep: Vec<bool> = (0..self.columns.len()).map(some).collect();
        let mut own = keep.iter();
        self.columns.retain(|_| own.next() == Some(&true));
        for r in &mut self.rows {
            let mut own = keep.iter();
            r.retain(|_| own.next() == Some(&true));
        }
        self.fitted()
    }

    /// With no column narrower than the longest word in it: what one needs more is taken from the
    /// columns that have the most to spare, and where these have too little the table grows.
    pub fn fitted(mut self) -> Table {
        let high = style().letters_mm.usual;
        let need = |(i, c): (usize, &Column)| {
            let cells = self.rows.iter().map(|r| r[i].as_str());
            let all = cells.chain([c.head.as_str()]).map(longest);
            all.fold(0.0, f64::max) * high + 2.0 * GAP
        };
        let need: Vec<f64> = self.columns.iter().enumerate().map(need).collect();
        const LEAST: f64 = 1e-6;
        for i in 0..need.len() {
            let mut more = (need[i] - self.columns[i].wide).max(0.0);
            self.columns[i].wide += more;
            while more > LEAST {
                let spare = |k: usize| self.columns[k].wide - need[k];
                let most = (0..need.len()).max_by(|a, b| spare(*a).total_cmp(&spare(*b)));
                let Some((k, room)) = most.map(|k| (k, spare(k))).filter(|s| s.1 > LEAST) else {
                    break;
                };
                self.columns[k].wide -= room.min(more);
                more -= room.min(more);
            }
        }
        self
    }

    pub fn wide(&self) -> f64 {
        self.columns.iter().map(|c| c.wide).sum()
    }

    /// The cells of a row in lines.
    fn cells(&self, row: &[String]) -> Vec<Vec<String>> {
        let high = style().letters_mm.usual;
        let of = |(c, t): (&Column, &String)| lines(t, (c.wide - 2.0 * GAP) / high);
        self.columns.iter().zip(row).map(of).collect()
    }

    fn high_of(&self, cells: &[Vec<String>]) -> f64 {
        let most = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
        most as f64 * LINE + self.pad
    }

    fn head(&self) -> Vec<Vec<String>> {
        let heads: Vec<String> = self.columns.iter().map(|c| c.head.clone()).collect();
        self.cells(&heads)
    }

    /// How high its name and its head are.
    fn top(&self) -> f64 {
        NAME + self.high_of(&self.head())
    }

    pub fn high(&self) -> f64 {
        let rows = self.rows.iter().map(|r| self.high_of(&self.cells(r)));
        self.top() + rows.sum::<f64>()
    }

    /// Cut into parts no higher than `room`, each with the name and the head; a few rows too
    /// many stand closer rather than on a sheet of their own.
    pub fn parts(mut self, room: f64) -> Vec<Table> {
        let mut out = self.cut(room);
        for pad in &PADS[1..] {
            self.pad = *pad;
            let closer = self.cut(room);
            if closer.len() < out.len() {
                out = closer;
                break;
            }
        }
        out
    }

    fn cut(&self, room: f64) -> Vec<Table> {
        let mut out: Vec<Table> = Vec::new();
        let top = self.top();
        let mut high = f64::MAX;
        for row in &self.rows {
            let h = self.high_of(&self.cells(row));
            if high + h > room {
                let columns = self.columns.iter().map(|c| Column {
                    head: c.head.clone(),
                    ..*c
                });
                out.push(Table {
                    name: self.name.clone(),
                    columns: columns.collect(),
                    rows: Vec::new(),
                    of_sheets: self.of_sheets,
                    pad: self.pad,
                });
                high = top;
            }
            high += h;
            if let Some(t) = out.last_mut() {
                t.rows.push(row.clone());
            }
        }
        out
    }

    /// Draws it, its upper left corner at `at`.
    pub fn draw(&self, p: &mut Paper, at: P2) {
        let k = p.scale;
        let l = &style().letters_mm;
        let full = self.wide();
        let on = |x: f64, y: f64| [at[0] + x * k, at[1] - y * k];
        p.text(&self.name, on(0.0, NAME - 2.0), l.head, Stand::Left, "TEXT");
        let mut y = NAME;
        p.line(on(0.0, y), on(full, y), "TITLE", Ink::Seen);
        let head = self.head();
        let all = std::iter::once((head, true));
        let rows = self.rows.iter().map(|r| (self.cells(r), false));
        for (cells, is_head) in all.chain(rows) {
            let high = self.high_of(&cells);
            let mut x = 0.0;
            for (n, (c, text)) in self.columns.iter().zip(&cells).enumerate() {
                // In the middle of its cell.
                let up = (high - text.len() as f64 * LINE) / 2.0;
                for (i, t) in text.iter().enumerate() {
                    let foot = y + up + (i as f64 + 0.5) * LINE + l.usual / 2.0;
                    let (from, stand) = match (is_head, c.number) {
                        (true, _) => (x + c.wide / 2.0, Stand::Middle),
                        (_, true) => (x + c.wide - GAP, Stand::Right),
                        _ => (x + GAP, Stand::Left),
                    };
                    if self.of_sheets && n == 0 && !is_head {
                        p.sheet(t, on(from, foot), l.usual, stand);
                    } else {
                        p.text(t, on(from, foot), l.usual, stand, "TEXT");
                    }
                }
                x += c.wide;
            }
            y += high;
            let ink = if is_head { Ink::Seen } else { Ink::Thin };
            p.line(on(0.0, y), on(full, y), "TITLE", ink);
        }
        let mut x = 0.0;
        p.line(on(x, NAME), on(x, y), "TITLE", Ink::Seen);
        for c in &self.columns {
            x += c.wide;
            p.line(on(x, NAME), on(x, y), "TITLE", Ink::Seen);
        }
        p.line(on(0.0, y), on(full, y), "TITLE", Ink::Seen);
    }
}

/// Numbered notes in a column `room` millimetres wide, their upper left corner at `at`; how
/// high they are.
pub fn notes(p: &mut Paper, name: &str, all: &[String], at: P2, room: f64) -> f64 {
    let k = p.scale;
    let l = &style().letters_mm;
    let mut y = NAME - 2.0;
    p.text(name, [at[0], at[1] - y * k], l.head, Stand::Left, "TEXT");
    y += 5.0;
    for (i, note) in all.iter().enumerate() {
        let number = format!("{}.", i + 1);
        p.text(
            &number,
            [at[0], at[1] - y * k],
            l.usual,
            Stand::Left,
            "TEXT",
        );
        for row in lines(note, (room - 7.0) / l.usual) {
            p.text(
                &row,
                [at[0] + 7.0 * k, at[1] - y * k],
                l.usual,
                Stand::Left,
                "TEXT",
            );
            y += LINE + 0.3;
        }
        y += 1.2;
    }
    y
}

/// How high such notes are, millimetres of paper.
pub fn notes_high(all: &[String], room: f64) -> f64 {
    let rows = |t: &String| lines(t, (room - 7.0) / style().letters_mm.usual).len() as f64;
    let each = all.iter().map(|t| rows(t) * (LINE + 0.3) + 1.2);
    NAME + 3.0 + each.sum::<f64>()
}

/// As wide as the longest of the cells of a column, with its gaps.
pub fn fits<'a>(cells: impl Iterator<Item = &'a String>, least: f64) -> f64 {
    let high = style().letters_mm.usual;
    let most = cells.map(|t| wide(t) * high + 2.0 * GAP + 0.6);
    most.fold(least, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column takes the room its longest word needs from the others, first from the one with the
    /// most to spare; where these have too little, the table grows.
    #[test]
    fn a_column_is_as_wide_as_its_longest_word() {
        let words = ["reinforcement of a slab", "a gusset", "c"];
        let of = |sizes: [f64; 3]| {
            let mut t = Table::new("a".into(), &sizes.map(|w| ("n".into(), w, false)));
            t.rows = vec![words.map(String::from).to_vec()];
            let wide = |t: &Table| t.columns.iter().map(|c| c.wide).collect::<Vec<f64>>();
            wide(&t.fitted())
        };
        let need = ["reinforcement", "gusset", "n"];
        let need = need.map(|w| wide(w) * style().letters_mm.usual + 2.0 * GAP);
        assert_eq!(of([40.0, 30.0, 20.0]), [40.0, 30.0, 20.0]);
        let [a, b, c] = of([10.0, 20.0, 20.0])[..] else {
            panic!("three columns")
        };
        assert_eq!(a, need[0]);
        assert!((c - need[2]).abs() < 1e-6 && b > need[1] && b < 20.0);
        assert!((a + b + c - 50.0).abs() < 1e-6);
        let all = of([10.0, 5.0, 5.0]);
        assert!(all.iter().zip(need).all(|(a, b)| (a - b).abs() < 1e-6));
    }
}
