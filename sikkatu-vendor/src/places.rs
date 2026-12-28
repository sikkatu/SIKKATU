// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where on its page a value stands (PR 8.3): whoever checks a pack is shown the page of the
//! document with the value marked on it, and need not look for it.
//!
//! A value keeps the table it is from and the words that say it: the name of its row or of its
//! column and the text of its cell ([`crate::take`]). So its cell is found again on the page
//! alone, in the time one page takes, by the same tables the value was read from.

use sikkatu_brief::grids::{around, line_area, Area, Cell, Grid};
use sikkatu_brief::pdf::Page;

use crate::charts::signs;
use crate::printed::clean;
use crate::sheet::Sheet;
use crate::take::called;

/// A value that is looked for.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// Where it is from: `d1:25:2-1.3`.
    pub src: &'a str,
    /// What says so.
    pub q: &'a str,
    /// The name of its record, which stands over it or beside it: a model, or `8,130`.
    pub key: &'a str,
}

/// A sentence goes over no more lines than this.
const LINES: usize = 5;

/// Whether `text` is what a quote says, which may be cut short.
fn same(text: &str, quote: &str) -> bool {
    match quote.strip_suffix('\u{2026}') {
        Some(begins) => text.starts_with(begins),
        None => text == quote,
    }
}

/// The parts of the name of a record: of `8,130` the two.
fn parts(key: &str) -> Vec<&str> {
    key.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

/// How many of `all` one of the cells is, or begins with as a number with its unit does.
fn has<'a>(cells: impl Iterator<Item = &'a Cell>, all: &[&str]) -> usize {
    let texts: Vec<String> = cells.map(|c| clean(&c.text)).collect();
    let is = |p: &&&str| {
        texts.iter().any(|t| {
            let rest = t.strip_prefix(**p);
            rest.is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_digit() || ".,".contains(c)))
        })
    };
    all.iter().filter(is).count()
}

/// The cell of a table that a quote is of.
fn cell<'a>(sheet: &Sheet<'a>, names: &str, text: &str, key: &[&str]) -> Option<(usize, &'a Cell)> {
    let grid = sheet.grid;
    let one = |c: &'a Cell| {
        let (r, k) = (c.rows.0, c.columns.0);
        let row = || clean(&sheet.row_name(r));
        let column = || clean(&sheet.column_name(k));
        let first = || format!("{} | {}", column(), clean(grid.text(r, 0)));
        let named = same(&row(), names) || same(&column(), names) || same(&first(), names);
        // Its record is named in its own column, or in its row.
        let beside = grid.cells.iter().filter(|o| {
            let within = |a: (usize, usize), b: (usize, usize)| a.0 <= b.1 && b.0 <= a.1;
            within(o.rows, c.rows) || within(o.columns, c.columns)
        });
        (usize::from(named) * 100 + has(beside, key), c)
    };
    let all = grid
        .cells
        .iter()
        .filter(|c| same(&clean(&c.text), text))
        .map(one);
    // The first of those that are alike.
    all.rev().max_by_key(|(n, _)| *n)
}

/// The rows of a table that are of the record: those beside the cell with its name, else all.
fn rows_of(sheet: &Sheet, key: &[&str]) -> Vec<usize> {
    let grid = sheet.grid;
    // The name of several rows reaches over them; a number like it may stand in any other cell.
    let tall = |c: &&Cell| c.rows.0 >= sheet.top && c.rows.1 > c.rows.0;
    let named = has(grid.cells.iter().filter(tall), key) > 0;
    let score = |r: usize| {
        let own = (0..grid.columns).filter_map(|c| grid.at(r, c));
        has(
            own.filter(|c| if named { tall(c) } else { c.columns.0 == 0 }),
            key,
        )
    };
    let all: Vec<(usize, usize)> = (sheet.top..grid.rows).map(|r| (r, score(r))).collect();
    let most = all.iter().map(|(_, n)| *n).max().unwrap_or(0);
    all.into_iter()
        .filter(|(_, n)| *n == most)
        .map(|(r, _)| r)
        .collect()
}

/// The piece of the page with the cells of `rows` in the columns `from` to `to`.
fn piece(grid: &Grid, rows: &[usize], (from, to): (usize, usize)) -> Option<Area> {
    let of = |c: &&Cell| {
        c.columns.0 >= from
            && c.columns.1 <= to
            && rows.iter().any(|r| c.rows.0 <= *r && *r <= c.rows.1)
    };
    around(grid.cells.iter().filter(of).map(|c| c.area))
}

/// The line of the title of a table.
fn title_of(page: &Page, grid: &Grid) -> Option<Area> {
    let title = &grid.title;
    let over = (0..grid.lines.0).rev().take(LINES);
    let line = over
        .into_iter()
        .find(|i| page.lines[*i].contains(&title[..]))?;
    line_area(page, line)
}

/// The lines of the page that say `text`, whole or cut short, wherever its spaces are.
fn lines(page: &Page, text: &str) -> Option<Area> {
    let bare = |t: &str| t.split_whitespace().collect::<String>();
    let text = bare(text);
    let text = text.trim_end_matches('\u{2026}');
    if text.is_empty() {
        return None;
    }
    let own: Vec<String> = page.lines.iter().map(|l| bare(l)).collect();
    let says = |(from, n): &(usize, usize)| own[*from..from + n].concat().contains(text);
    let all =
        (1..=LINES).flat_map(|n| (0..(own.len() + 1).saturating_sub(n)).map(move |from| (from, n)));
    let (from, n) = all.into_iter().find(says)?;
    around((from..from + n).filter_map(|i| line_area(page, i)))
}

/// Where on `page`, whose tables are `grids`, what is wanted stands; nothing where the page does
/// not say it.
pub fn places(page: &Page, grids: &[Grid], of: &Wanted) -> Vec<Area> {
    let table = of.src.splitn(3, ':').nth(2).unwrap_or("");
    let key = parts(of.key);
    let quote = of.q.rsplit_once(" | ");
    if let (true, Some((title, rate))) = (table.starts_with("figure"), quote) {
        return rate
            .parse()
            .map(|r| signs(page, title, r))
            .unwrap_or_default();
    }
    let own: Vec<Sheet> = grids
        .iter()
        .filter(|g| called(g) == table)
        .map(Sheet::of)
        .collect();
    let titled = |s: &Sheet, title: &str| same(&clean(&s.grid.title), title);
    let of_title = quote.is_some_and(|(title, _)| own.iter().any(|s| titled(s, title)));
    if let (false, Some((names, text))) = (of_title, quote) {
        let all = own.iter().filter_map(|s| cell(s, names, text, &key));
        if let Some((_, c)) = all.reduce(|a, b| if b.0 > a.0 { b } else { a }) {
            return vec![c.area];
        }
    }
    let title = quote.map_or(of.q, |(names, _)| names);
    for s in &own {
        let rows = rows_of(s, &key);
        let titled = titled(s, title);
        // The values of a table of capacities are all of its cells, those of an axis a column.
        if titled && quote.is_some() {
            return piece(s.grid, &rows, (0, s.grid.columns))
                .into_iter()
                .collect();
        }
        if titled {
            return title_of(page, s.grid).into_iter().collect();
        }
        let column = (0..s.grid.columns).find(|c| same(&clean(&s.column_name(*c)), of.q));
        if let Some(c) = column {
            return piece(s.grid, &rows, (c, c)).into_iter().collect();
        }
    }
    lines(page, of.q).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use sikkatu_brief::{grids, pdf};

    use super::*;
    use crate::pack::Pack;
    use crate::take::key_of;

    /// Every value of the packs of `tests/vendor/` is found on its page, and what stands there is
    /// what its quote says.
    #[test]
    fn every_value_is_found_where_it_is_printed() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/vendor");
        let read = |path: &str| std::fs::read(dir.join(path)).unwrap();
        let bare =
            |t: &str| -> String { clean(t).chars().filter(|c| !c.is_whitespace()).collect() };
        let mut found = 0;
        for case in [
            "vi01", "vi02", "vi03", "vi04", "vi05", "vi06", "vi07", "vi08",
        ] {
            let text = String::from_utf8(read(&format!("{case}/expected.pack.json"))).unwrap();
            let pack = Pack::read(&text).unwrap();
            for source in &pack.sources {
                let file = source.file.rsplit('/').next().unwrap();
                let doc = pdf::open(&read(&format!("{case}/{file}"))).unwrap();
                for index in 0..doc.page_count() {
                    let page = doc.marked(index).unwrap();
                    let sheet = page.sheet.unwrap();
                    let tables = grids::find(&page);
                    let here = format!("{}:{}:", source.id, index + 1);
                    for (name, records) in &pack.parts {
                        let part = pack.kind.spec().parts.get(name).unwrap();
                        for (r, field, v) in records
                            .iter()
                            .flat_map(|r| r.iter().map(move |(f, v)| (r, f, v)))
                        {
                            if !v.src.starts_with(&here) {
                                continue;
                            }
                            let key = key_of(part, r);
                            let of = Wanted {
                                src: &v.src,
                                q: &v.q,
                                key: &key,
                            };
                            let all = places(&page, &tables, &of);
                            assert!(!all.is_empty(), "{case} {name}/{key}/{field}: {}", v.q);
                            let inside = |a: &Area| {
                                a[0] >= sheet.left
                                    && a[1] >= sheet.top
                                    && a[2] <= sheet.right
                                    && a[3] <= sheet.bottom
                            };
                            assert!(
                                all.iter().all(inside),
                                "{case} {name}/{key}/{field}: {all:?} {sheet:?}"
                            );
                            found += 1;
                            // A cell says its value; a table of capacities and a chart are marked whole.
                            let Some((_, text)) = v.q.rsplit_once(" | ") else {
                                continue;
                            };
                            if v.src.contains(":figure")
                                || v.v.is_object()
                                || part.matrix && v.v.is_array()
                            {
                                continue;
                            }
                            let [left, top, right, bottom] = all[0];
                            let words = page.places.iter().filter(|p| top <= p.y && p.y <= bottom);
                            let words = words.flat_map(|p| &p.words).filter(|w| {
                                let middle = (w.from + w.to) / 2;
                                left <= middle && middle <= right
                            });
                            let says: String = words.map(|w| bare(&w.text)).collect();
                            assert!(
                                says.contains(&bare(text)),
                                "{case} {name}/{key}/{field}: {text} in {says}"
                            );
                        }
                    }
                }
            }
        }
        assert!(found > 150, "{found}");
    }
}
