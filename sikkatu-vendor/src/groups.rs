// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tables of one shape. A manual prints the specification of its units on eight pages and the
//! capacity of each on five: these are asked about once, by one of them, and what is said of its
//! rows and columns holds for the others by their names.

use std::collections::BTreeSet;

use sikkatu_brief::grids::Grid;

use crate::doc::Doc;
use crate::printed::clean;
use crate::sheet::{is_value, By, Pick, Sheet};
use crate::take::cut;

/// The most rows and columns of a table that are shown, and of those that go on alike.
const ROWS: usize = 60;
const COLUMNS: usize = 22;
const ALIKE: usize = 4;
/// Letters of a cell and of a title that are shown.
const CELL: usize = 46;
const TITLE: usize = 90;

/// Tables of one shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// `g1`.
    pub id: String,
    /// The tables, as [`Doc::grids`] counts them.
    pub grids: Vec<usize>,
    /// The one that is shown: the one with the most rows.
    pub main: usize,
}

/// The name of a table in a question: `t12`.
pub fn table_id(grid: usize) -> String {
    format!("t{}", grid + 1)
}

/// A name without what differs from table to table: figures and the size of letters.
fn bare(text: &str) -> String {
    let t = clean(text).to_lowercase();
    let t: String = t.chars().filter(|c| !c.is_ascii_digit()).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The names of the rows and the columns of a table.
struct Shape {
    rows: Vec<String>,
    columns: Vec<String>,
}

impl Shape {
    fn of(grid: &Grid) -> Shape {
        let sheet = Sheet::of(grid);
        let row = |r: usize| {
            if sheet.left == 0 {
                String::new()
            } else {
                bare(&sheet.row_name(r))
            }
        };
        Shape {
            rows: (0..grid.rows).map(row).collect(),
            columns: (0..grid.columns)
                .map(|c| bare(&sheet.column_name(c)))
                .collect(),
        }
    }

    fn like(&self, other: &Shape) -> bool {
        let words = |all: &[String]| -> BTreeSet<String> {
            all.iter()
                .filter(|t| t.chars().any(char::is_alphabetic))
                .cloned()
                .collect()
        };
        // Nearly every name of either is in both: what one has alone nobody would be asked about.
        let (a, b) = (words(&self.rows), words(&other.rows));
        let most = a.len().max(b.len());
        match most > 4 {
            true => a.intersection(&b).count() * 20 >= most * 17,
            false => self.columns == other.columns && words(&self.columns).len() > 1,
        }
    }
}

/// The tables of a document by their shapes, those without a number left out.
pub fn groups(doc: &Doc) -> Vec<Group> {
    let mut all: Vec<(Vec<usize>, Shape)> = Vec::new();
    for (i, grid) in doc.grids.iter().enumerate() {
        let values = grid
            .cells
            .iter()
            .filter(|c| is_value(&c.text) && c.text.contains(|c: char| c.is_ascii_digit()));
        if values.count() < 2 {
            continue;
        }
        let shape = Shape::of(grid);
        match all.iter_mut().find(|(_, s)| s.like(&shape)) {
            Some((own, _)) => own.push(i),
            None => all.push((vec![i], shape)),
        }
    }
    let main = |grids: &[usize]| {
        let most = grids.iter().map(|g| doc.grids[*g].rows).max().unwrap_or(0);
        *grids
            .iter()
            .find(|g| doc.grids[**g].rows == most)
            .expect("a group has a table")
    };
    let group = |(i, (grids, _)): (usize, (Vec<usize>, Shape))| Group {
        id: format!("g{}", i + 1),
        main: main(&grids),
        grids,
    };
    all.into_iter().enumerate().map(group).collect()
}

impl Group {
    /// The line of the group in the list of all: its pages, its titles, its names.
    pub fn listed(&self, doc: &Doc) -> String {
        let grid = &doc.grids[self.main];
        let sheet = Sheet::of(grid);
        let some = |all: Vec<String>, n: usize| -> String {
            let mut out: Vec<String> = Vec::new();
            for t in all.into_iter().filter(|t| !t.is_empty()) {
                if !out.contains(&t) {
                    out.push(t);
                }
            }
            let more = if out.len() > n { "; \u{2026}" } else { "" };
            out.truncate(n);
            out.join("; ") + more
        };
        let titles = self
            .grids
            .iter()
            .map(|g| cut(&doc.grids[*g].title, TITLE))
            .collect();
        let rows = match sheet.left {
            0 => Vec::new(),
            _ => (0..grid.rows)
                .map(|r| cut(&clean(&sheet.row_name(r)), CELL))
                .collect(),
        };
        let columns = (0..grid.columns)
            .map(|c| cut(&clean(&sheet.column_name(c)), CELL))
            .collect();
        let pages: BTreeSet<u32> = self.grids.iter().map(|g| doc.grids[*g].page).collect();
        let pages: Vec<String> = pages.iter().take(12).map(u32::to_string).collect();
        format!(
            "{} | {} | {} | {} | rows: {} | columns: {}",
            self.id,
            self.grids.len(),
            pages.join(", "),
            some(titles, 3),
            some(rows, 14),
            some(columns, 8)
        )
    }

    /// The table that is shown, its rows and columns numbered, and the titles of the others.
    pub fn shown(&self, doc: &Doc) -> String {
        let grid = &doc.grids[self.main];
        let sheet = Sheet::of(grid);
        let mut out = vec![self.id.clone()];
        for g in &self.grids {
            let g = (*g, &doc.grids[*g]);
            let title = Some(cut(&g.1.title, TITLE)).filter(|t| !t.is_empty());
            let title = title.map(|t| format!(" | {t}")).unwrap_or_default();
            out.push(format!("{} | {}{title}", table_id(g.0), g.1.page));
        }
        // What the rows are called by is their fields, or what their columns are.
        let named = (0..grid.rows).filter(|r| {
            sheet.left > 0
                && !is_value(&sheet.row_name(*r))
                && sheet.row_name(*r).chars().any(char::is_alphabetic)
        });
        let named = named.count() * 2 >= grid.rows;
        let rows = match named || grid.rows <= sheet.top + ALIKE + 2 {
            true => grid.rows.min(ROWS),
            false => sheet.top + ALIKE,
        };
        let columns = match named && grid.columns > sheet.left + ALIKE + 1 {
            true => sheet.left + ALIKE,
            false => grid.columns.min(COLUMNS),
        };
        let more = if columns < grid.columns {
            " | \u{2026}"
        } else {
            ""
        };
        let head: Vec<String> = (0..columns).map(|c| format!("c{}", c + 1)).collect();
        out.push(format!("   | {}{more}", head.join(" | ")));
        for r in 0..rows {
            let cell = |c: usize| match grid.at(r, c) {
                None => String::new(),
                Some(x) if x.rows.0 < r => "^".to_string(),
                Some(x) if x.columns.0 < c => "<".to_string(),
                Some(x) => cut(&clean(&x.text), CELL),
            };
            let cells: Vec<String> = (0..columns).map(cell).collect();
            out.push(format!("r{} | {}{more}", r + 1, cells.join(" | ")));
        }
        if rows < grid.rows {
            out.push("\u{2026}".to_string());
        }
        out.join("\n")
    }

    /// What is said of the table that is shown, said of the table `grid`: a row or a column
    /// stands where its name does.
    pub fn moved(&self, doc: &Doc, grid: usize, by: By, picks: &[Pick]) -> Vec<Pick> {
        if grid == self.main {
            return picks.to_vec();
        }
        let (from, to) = (&doc.grids[self.main], &doc.grids[grid]);
        let (a, b) = (Shape::of(from), Shape::of(to));
        let same = |all: &[String], other: &[String], line: usize| -> Option<usize> {
            let name = all.get(line)?;
            let nth = all[..line].iter().filter(|n| *n == name).count();
            let found: Vec<usize> = (0..other.len()).filter(|i| other[*i] == *name).collect();
            // The same line where nothing names it.
            match name.is_empty() {
                true => (line < other.len()).then_some(line),
                false => found.get(nth).copied(),
            }
        };
        let of = |p: &Pick| {
            let line = match by {
                By::Columns => same(&a.rows, &b.rows, p.line),
                By::Rows => same(&a.columns, &b.columns, p.line),
                By::Matrix => Some(p.line),
            };
            line.map(|line| Pick { line, ..p.clone() })
        };
        picks.iter().filter_map(of).collect()
    }
}
