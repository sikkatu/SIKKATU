// SPDX-License-Identifier: AGPL-3.0-or-later
//! The tables of a report with text in it, found by the places of their words (PR 6.9).
//!
//! A language model that writes out a table row by row is slow, pays for every number twice and
//! now and then takes a cell for its neighbour. The program has the numbers already: what it
//! does not know is what they are. So it finds the tables itself, shows the model one of each
//! kind and is told which column is which ([`crate::geology_tables`]); the numbers are then
//! those the page prints, and no reader has touched them.
//!
//! * A row is a line with several numbers and not many words besides ([`is_data`]). The rows
//!   that follow one another are of one table for as long as their words stand in the same
//!   columns: between two columns there is a strip down the table where no row prints anything.
//! * A cell with nothing in it stays empty, whatever the columns beside it have, for a word is
//!   of the column it stands in and not of the one it would be by counting.
//! * A cell of several lines is joined: a line between two rows that has words in the columns
//!   of words alone is a part of the nearer row.
//!
//! What is no table in this sense stays among the lines of its page for the model to read.

use std::collections::BTreeMap;

use crate::geology_data::{self, is_dash, labels_in};
use crate::logs::{self, Log};
use crate::pdf::{Page, Place, Rule, Rules, Turned, Word};

/// How wide a strip between two columns is, hundredths of the size of the print: first one that
/// no space between the words of a cell has, then the narrower ones of a table printed close.
const STRIPS: [i32; 4] = [80, 60, 45, 35];
/// The space between two words of one cell is less than this.
const SPACE: i32 = 45;
/// What stands no further beside a column than this is over it.
const NEAR: i32 = 40;
/// The numbers of a column stand under one another as nearly as this.
const ALIGNED: i32 = 130;
/// The most lines over the first row that are looked at as its heading.
const HEAD_MAX: usize = 10;
/// The most words of a line of a heading that stands in one place.
const HEAD_WORDS: usize = 2;
/// The most lines between two rows that may be parts of their cells.
const BETWEEN_MAX: usize = 4;

/// A table of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub page: u32,
    /// Which table of its page it is, from 1.
    pub number: usize,
    /// The lines of the page its rows are printed in, by their numbers from 0.
    pub lines: Vec<usize>,
    /// The cells of each row, one for every column.
    pub rows: Vec<Vec<String>>,
    /// Where the columns stand, from and to.
    pub columns: Vec<(i32, i32)>,
    /// The lines of its heading, from the top.
    pub head: Vec<usize>,
    /// What they print over each column.
    pub heads: Vec<String>,
    /// The lines of the page from the first one that belongs to its rows to the last.
    pub first: usize,
    pub last: usize,
    /// The cells, by row and column, with nothing in the line of their row: what they say is
    /// printed over that line (`-1`) or under it (`1`), as the name of several rows is that
    /// stands in the middle of them.
    pub beside: BTreeMap<(usize, usize), i32>,
}

/// What a word is to a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sort {
    /// It begins as a number does: `18.9`, `>50.0`, `50/6''`, `1.50-3.00`.
    Number,
    /// It is a sign that stands for nothing or between two numbers.
    Mark,
    Word,
}

fn sort(text: &str) -> Sort {
    let sign = |c: char| {
        "<>=~+-(\u{b1}\u{2248}\u{2264}\u{2265}\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2212}"
            .contains(c)
    };
    let cross = ["x", "X", "\u{d7}", "\u{445}", ":", "\u{2026}", "..."];
    if is_dash(text) || cross.contains(&text) || text.chars().all(sign) {
        return Sort::Mark;
    }
    match text.trim_start_matches(sign).chars().next() {
        Some(c) if c.is_ascii_digit() => Sort::Number,
        _ => Sort::Word,
    }
}

/// The words of a line without the signs of a font of its own: a box or a bullet before a row.
pub(crate) fn read(words: &[Word]) -> impl Iterator<Item = &Word> {
    read_all(words.iter())
}

fn read_all<'a>(words: impl Iterator<Item = &'a Word>) -> impl Iterator<Item = &'a Word> {
    let own = |c: char| ('\u{e000}'..='\u{f8ff}').contains(&c);
    words.filter(move |w| !w.text.chars().all(own))
}

fn text_of(words: &[Word]) -> String {
    let all: Vec<&str> = read(words).map(|w| &w.text[..]).collect();
    all.join(" ")
}

fn count(words: &[Word], of: Sort) -> usize {
    read(words).filter(|w| sort(&w.text) == of).count()
}

/// Whether a word is what a column of numbers has: a number, or the dash of a value there is
/// none of.
pub(crate) fn is_value(w: &Word) -> bool {
    sort(&w.text) == Sort::Number || is_dash(&w.text)
}

/// Whether a line is a row by itself: several values, and not a sentence with numbers in it nor
/// a heading in which every number is the end of a name (`Layer 1  Layer 2`).
fn is_data(words: &[Word]) -> bool {
    let values = read(words).filter(|w| is_value(w)).count();
    let mut before: Option<&Word> = None;
    let mut alone = false;
    for w in read(words) {
        let after_a_word = |b: &Word| sort(&b.text) == Sort::Word && w.from - b.to < SPACE;
        alone |= is_value(w) && !before.is_some_and(after_a_word);
        before = Some(w);
    }
    values >= 2 && alone && count(words, Sort::Word) <= 2 * values + 1
}

/// The strips `words` take, those nearer than `gap` joined.
pub(crate) fn strips<'a>(words: impl IntoIterator<Item = &'a Word>, gap: i32) -> Vec<(i32, i32)> {
    let mut all: Vec<(i32, i32)> = words.into_iter().map(|w| (w.from, w.to)).collect();
    all.sort_unstable();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (from, to) in all {
        match out.last_mut() {
            Some((_, end)) if from - *end < gap => *end = (*end).max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

/// The words of a line that stand in the strip `column`.
fn within(words: &[Word], column: (i32, i32)) -> impl Iterator<Item = &Word> {
    let inside = move |w: &&Word| w.from >= column.0 && w.to <= column.1;
    read(words).filter(inside)
}

/// Whether the words of a cell are one value: a word or several, one number, or numbers with
/// a sign between them (`1.50 - 3.00`, `0.22 x 0.22`).
fn is_one(cell: &[&Word]) -> bool {
    let sorts: Vec<Sort> = cell.iter().map(|w| sort(&w.text)).collect();
    let numbers = sorts.iter().filter(|s| **s == Sort::Number).count();
    let joined = |w: &[Sort]| w[0] != Sort::Number || w[1] != Sort::Number;
    let marks = sorts.iter().filter(|s| **s == Sort::Mark).count();
    numbers < 2 || (marks + 1 >= numbers && sorts.windows(2).all(joined))
}

// ---------------------------------------------------------------- tables with drawn lines

/// Two lines nearer than this are one border.
const BORDER: i32 = 35;

/// The rows and the columns a cell reaches over, each from the first to the last.
pub(crate) type Reach = ((usize, usize), (usize, usize));

/// The boxes that drawn lines part a piece of a page into.
pub(crate) struct Boxes {
    /// Where the standing lines are, and the lying ones.
    pub(crate) xs: Vec<i32>,
    pub(crate) ys: Vec<i32>,
    /// The cell each box is of: several boxes between which there is no line are one.
    pub(crate) cells: Vec<Vec<usize>>,
}

/// The places of lines, those nearer than a border one.
fn distinct(mut all: Vec<i32>) -> Vec<i32> {
    all.sort_unstable();
    let mut out: Vec<i32> = Vec::new();
    for at in all {
        if out.last().is_none_or(|last| at - last > BORDER) {
            out.push(at);
        }
    }
    out
}

/// The number of the group of each of `n` things, those joined by `pairs` in one.
fn grouped(n: usize, pairs: impl IntoIterator<Item = (usize, usize)>) -> Vec<usize> {
    let mut of: Vec<usize> = (0..n).collect();
    fn root(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    for (a, b) in pairs {
        let (a, b) = (root(&mut of, a), root(&mut of, b));
        of[a.max(b)] = a.min(b);
    }
    (0..n).map(|i| root(&mut of, i)).collect()
}

impl Boxes {
    /// The boxes of every group of lines that cross one another.
    pub(crate) fn all(rules: &Rules) -> Vec<Boxes> {
        let (lying, standing) = (&rules.lying, &rules.standing);
        let meets = |at: i32, r: &Rule| at >= r.from - BORDER && at <= r.to + BORDER;
        let n = lying.len();
        let crossings = lying.iter().enumerate().flat_map(|(i, l)| {
            let own = standing.iter().enumerate();
            let own = own.filter(move |(_, s)| meets(s.at, l) && meets(l.at, s));
            own.map(move |(j, _)| (i, n + j))
        });
        let groups = grouped(n + standing.len(), crossings);
        let mut roots: Vec<usize> = groups[..n].to_vec();
        roots.sort_unstable();
        roots.dedup();
        let of = |root: usize| {
            let own = |all: &[Rule], from: usize| -> Vec<Rule> {
                let own = all
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| groups[from + i] == root);
                own.map(|(_, r)| *r).collect()
            };
            Boxes::of(&own(lying, 0), &own(standing, n))
        };
        roots.into_iter().filter_map(of).collect()
    }

    fn of(lying: &[Rule], standing: &[Rule]) -> Option<Boxes> {
        let xs = distinct(standing.iter().map(|r| r.at).collect());
        let ys = distinct(lying.iter().map(|r| r.at).collect());
        if xs.len() < 3 || ys.len() < 2 || xs.len() * ys.len() > BOXES_MAX {
            return None;
        }
        let (rows, columns) = (ys.len() - 1, xs.len() - 1);
        // Whether a line at `at` parts what is between `from` and `to`.
        let parts = |all: &[Rule], at: i32, from: i32, to: i32| {
            let near = all.iter().filter(|r| r.at >= at && r.at - at <= BORDER);
            let covers = |r: &Rule| (r.to.min(to) - r.from.max(from)).max(0);
            near.map(covers).sum::<i32>() * 5 >= (to - from) * 3
        };
        let number = |r: usize, c: usize| r * columns + c;
        let mut pairs = Vec::new();
        for r in 0..rows {
            for c in 0..columns {
                if c + 1 < columns && !parts(standing, xs[c + 1], ys[r], ys[r + 1]) {
                    pairs.push((number(r, c), number(r, c + 1)));
                }
                if r + 1 < rows && !parts(lying, ys[r + 1], xs[c], xs[c + 1]) {
                    pairs.push((number(r, c), number(r + 1, c)));
                }
            }
        }
        let of = grouped(rows * columns, pairs);
        let cells: Vec<Vec<usize>> = of.chunks(columns).map(<[usize]>::to_vec).collect();
        let boxes = Boxes { xs, ys, cells };
        // A cell that is no rectangle is a drawing.
        let whole = (0..rows * columns).all(|i| {
            let ((r0, r1), (c0, c1)) = boxes.reach(of[i]);
            (r0..=r1).all(|r| (c0..=c1).all(|c| boxes.cells[r][c] == of[i]))
        });
        whole.then_some(boxes)
    }

    pub(crate) fn reach(&self, cell: usize) -> Reach {
        let mut out = ((usize::MAX, 0), (usize::MAX, 0));
        for (r, row) in self.cells.iter().enumerate() {
            for c in (0..row.len()).filter(|c| row[*c] == cell) {
                out.0 = (out.0 .0.min(r), out.0 .1.max(r));
                out.1 = (out.1 .0.min(c), out.1 .1.max(c));
            }
        }
        out
    }

    /// The box a point is in.
    pub(crate) fn at(&self, x: i32, y: i32) -> Option<(usize, usize)> {
        let within = |all: &[i32], v: i32| {
            let i = all.partition_point(|a| *a <= v);
            (i > 0 && i < all.len()).then(|| i - 1)
        };
        Some((within(&self.ys, y)?, within(&self.xs, x)?))
    }
}

/// More boxes than this are a drawing.
const BOXES_MAX: usize = 20_000;

/// A word in a table with drawn lines: the line of the page it is in, none for one on its side.
pub(crate) type Put<'a> = (Option<usize>, &'a Word);

/// The words of a cell as its text: line by line, and those on their sides as they are read.
pub(crate) fn text_in(words: &[Put]) -> String {
    let mut all: Vec<&Put> = words.iter().collect();
    all.sort_by_key(|(line, w)| match w.turned {
        Turned::No => (*line, w.from),
        Turned::Up => (Some(usize::MAX), w.from),
        Turned::Down => (Some(usize::MAX), -w.from),
    });
    let own = read_all(all.into_iter().map(|(_, w)| *w));
    joined(own.map(|w| &w.text[..]))
}

/// The words of a cell as one text. The lines of a Chinese cell break within its words.
fn joined<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let close = |c: Option<char>| c.is_some_and(|c| ('\u{2e80}'..'\u{e000}').contains(&c));
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && !(close(out.chars().last()) && close(w.chars().next())) {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// Whether the text of a cell is a value and no words.
fn is_value_text(text: &str) -> bool {
    let mut words = text.split(' ').filter(|w| !w.is_empty());
    let first = words.clone().find(|w| sort(w) != Sort::Mark || is_dash(w));
    let of_words = words.clone().filter(|w| sort(w) == Sort::Word).count();
    first.is_some_and(|w| sort(w) == Sort::Number || is_dash(w))
        && of_words <= 2
        && words.nth(6).is_none()
}

/// A row of a table with drawn lines: its band, the line of the page it is quoted by, its cells.
struct Drawn {
    band: usize,
    line: usize,
    cells: Vec<String>,
}

/// The tables of a page whose lines it has drawn.
fn ruled(page: &Page) -> Vec<Table> {
    let boxes = Boxes::all(&page.rules);
    boxes.iter().flat_map(|b| ruled_in(page, b)).collect()
}

/// The tables in some boxes: one, or as many as lines through all of its columns part its rows
/// into (the name of a layer or of a borehole over the rows of it).
fn ruled_in(page: &Page, boxes: &Boxes) -> Vec<Table> {
    let (bands, columns) = (boxes.ys.len() - 1, boxes.xs.len() - 1);
    // The words of every box.
    let mut words: BTreeMap<(usize, usize), Vec<Put>> = BTreeMap::new();
    for (i, place) in page.places.iter().enumerate() {
        for w in place.words.iter().filter(|w| w.turned == Turned::No) {
            if let Some(at) = boxes.at((w.from + w.to) / 2, place.y) {
                words.entry(at).or_default().push((Some(i), w));
            }
        }
    }
    for s in &page.sides {
        let (x, y) = ((s.word.from + s.word.to) / 2, (s.top + s.bottom) / 2);
        if let Some(at) = boxes.at(x, y) {
            words.entry(at).or_default().push((None, &s.word));
        }
    }
    let mut of_cell: BTreeMap<usize, Vec<Put>> = BTreeMap::new();
    for ((r, c), own) in &words {
        of_cell.entry(boxes.cells[*r][*c]).or_default().extend(own);
    }
    let reach: BTreeMap<usize, Reach> = of_cell
        .keys()
        .map(|cell| (*cell, boxes.reach(*cell)))
        .collect();
    let text = |cell: usize| of_cell.get(&cell).map(|w| text_in(w)).unwrap_or_default();
    // The cells of a band that are of no other one, with something in them.
    let own = |r: usize| -> Vec<usize> {
        let mut all: Vec<usize> = boxes.cells[r].clone();
        all.dedup();
        all.retain(|cell| reach.get(cell).is_some_and(|((a, b), _)| a == b));
        all
    };
    let begins = |r: usize| {
        let all = boxes.cells[r].iter().filter_map(|cell| reach.get(cell));
        all.filter(move |((a, _), _)| *a == r)
            .map(|((_, b), _)| *b)
            .max()
    };
    let is_row = |r: usize| {
        let texts: Vec<String> = own(r).into_iter().map(text).collect();
        let values = texts.iter().filter(|t| is_value_text(t)).count();
        let numbers = texts
            .iter()
            .any(|t| is_value_text(t) && t.contains(char::is_numeric));
        // A row may have dashes alone.
        let dashes = texts.iter().filter(|t| is_dash(t) && !t.is_empty()).count();
        (numbers || dashes > 1) && values * 3 >= texts.len()
    };
    // A band of one cell along the table says what is under it, and names no column; nor does
    // one of a form (`Project: ...`).
    let width = |cell: &usize| {
        let (_, (a, b)) = reach[cell];
        b - a + 1
    };
    let is_title = |r: usize| {
        let all = own(r);
        let alone = |of: usize| {
            boxes.cells[r]
                .iter()
                .all(|c| *c == of || !reach.contains_key(c))
        };
        all.len() == 1 && width(&all[0]) * 2 > columns && alone(all[0])
    };
    let is_form = |r: usize| {
        let all = own(r);
        let of_form = |cell: &usize| text(*cell).contains([':', '\u{ff1a}']);
        all.iter().any(of_form) && all.iter().map(width).sum::<usize>() >= 2 * all.len()
    };
    let numbers_columns = |r: usize| {
        let row: Vec<String> = boxes.cells[r].iter().map(|cell| text(*cell)).collect();
        own(r).len() == columns && is_numbering(&row)
    };
    // The bands of a heading from `r` on: to the end of the cells that begin in it.
    let heading = |from: usize| -> usize {
        let mut to = from;
        while to < bands {
            if is_row(to) && !numbers_columns(to) {
                break;
            }
            let end = begins(to).unwrap_or(to) + 1;
            // A cell down to the last band is no heading of the bands beside it.
            to = if end >= bands { to + 1 } else { end };
        }
        to
    };
    let mut out: Vec<Table> = Vec::new();
    let mut r = 0;
    while r < bands {
        let from = heading(r);
        // A band after which there is no row is the last.
        if from >= bands {
            break;
        }
        let mut to = from;
        let mut pieces: Vec<(usize, usize)> = Vec::new();
        let mut start = from;
        while to < bands {
            let all = own(to);
            if is_row(to) || all.is_empty() {
                to += 1;
            } else if is_title(to) {
                pieces.push((start, to));
                to += 1;
                start = to;
            } else if all.len() * 2 > columns {
                // Another heading, and other rows under it.
                break;
            } else {
                to += 1;
            }
        }
        pieces.push((start, to));
        let heads: Vec<usize> = (r..from)
            .filter(|r| !is_title(*r) && !is_form(*r))
            .collect();
        // The numbers of the columns say nothing beside their names.
        let names = |r: &usize| !numbers_columns(*r) || heads.len() == 1;
        let names: Vec<usize> = heads.iter().copied().filter(names).collect();
        let rows = |(a, b): (usize, usize)| (a..b).filter(|b| is_row(*b)).collect::<Vec<_>>();
        let pieces: Vec<Vec<usize>> = pieces
            .into_iter()
            .map(rows)
            .filter(|p| !p.is_empty())
            .collect();
        out.extend(drawn(page, boxes, &words, &text, [&heads, &names], &pieces));
        r = to.max(r + 1);
    }
    out
}

/// The tables whose heading is in the bands `heads`, of which `names` name the columns, and
/// whose rows are in the bands of `pieces`.
fn drawn(
    page: &Page,
    boxes: &Boxes,
    words: &BTreeMap<(usize, usize), Vec<Put>>,
    text: &dyn Fn(usize) -> String,
    [heads, names]: [&[usize]; 2],
    pieces: &[Vec<usize>],
) -> Vec<Table> {
    let columns = boxes.xs.len() - 1;
    let none: Vec<Put> = Vec::new();
    let put = |r: usize, c: usize| words.get(&(r, c)).unwrap_or(&none);
    // Bands that are of one cell in a column are named once: by the text of that cell.
    let shared = |r: usize, c: usize| {
        let cell = boxes.cells[r][c];
        let above = r > 0 && boxes.cells[r - 1][c] == cell;
        above || boxes.cells.get(r + 1).is_some_and(|row| row[c] == cell)
    };
    let mut rows: Vec<Vec<Drawn>> = Vec::new();
    for piece in pieces {
        let mut own = Vec::new();
        for r in piece {
            let line_of = |line: usize| {
                (0..columns).filter(move |c| {
                    let own = put(*r, *c).iter().filter(|(l, _)| *l == Some(line));
                    !shared(*r, *c) && own.clone().any(|(_, w)| is_value(w))
                })
            };
            let mut lines: Vec<usize> = (0..columns)
                .flat_map(|c| put(*r, c))
                .filter_map(|p| p.0)
                .collect();
            lines.sort_unstable();
            lines.dedup();
            // Several lines with values in the same columns are so many rows.
            let several: Vec<usize> = lines
                .iter()
                .copied()
                .filter(|l| line_of(*l).count() >= 2)
                .collect();
            let list = several.windows(2).all(|w| {
                line_of(w[0])
                    .filter(|c| line_of(w[1]).any(|o| o == *c))
                    .count()
                    >= 2
            });
            let of: Vec<usize> = match several.len() {
                n if n > 1 && list => several,
                _ => lines
                    .iter()
                    .copied()
                    .max_by_key(|l| (line_of(*l).count(), std::cmp::Reverse(*l)))
                    .into_iter()
                    .collect(),
            };
            for line in &of {
                let y = |l: usize| page.places[l].y;
                let nearest =
                    |l: usize| of.iter().min_by_key(|o| (y(**o) - y(l)).abs()) == Some(line);
                let cell = |c: usize| match shared(*r, c) {
                    true => text(boxes.cells[*r][c]),
                    false => {
                        let own = put(*r, c).iter().filter(|(l, _)| l.is_none_or(nearest));
                        text_in(&own.copied().collect::<Vec<_>>())
                    }
                };
                own.push(Drawn {
                    band: *r,
                    line: *line,
                    cells: (0..columns).map(cell).collect(),
                });
            }
        }
        rows.push(own);
    }
    let all: Vec<&Drawn> = rows.iter().flatten().collect();
    if all.is_empty() {
        return Vec::new();
    }
    // Numbers in most rows of two columns at least: else it is a form, or a scale.
    let numbers = |c: &usize| {
        all.iter()
            .filter(|d| is_value_text(&d.cells[*c]) && d.cells[*c].contains(char::is_numeric))
            .count()
    };
    let full = (0..columns)
        .filter(|c| numbers(c) * 5 >= all.len() * 3)
        .count();
    if full == 0 || (full < 2 && all.len() < 3) {
        return Vec::new();
    }
    let says = |c: &usize| {
        let text = |d: &&Drawn| {
            d.cells[*c]
                .split(' ')
                .any(|w| !w.is_empty() && sort(w) != Sort::Mark)
        };
        all.iter().any(text)
    };
    let kept: Vec<usize> = (0..columns).filter(says).collect();
    let over = |c: &usize| {
        let mut own: Vec<usize> = names.iter().map(|r| boxes.cells[*r][*c]).collect();
        own.dedup();
        let texts = own.into_iter().map(text).filter(|t| !t.is_empty());
        texts.collect::<Vec<_>>().join(" ")
    };
    let named: Vec<String> = kept.iter().map(over).collect();
    let within = |from: usize, to: usize| {
        let (a, b) = (boxes.ys[from], boxes.ys[to]);
        let (l, r) = (boxes.xs[0], boxes.xs[columns]);
        let inside =
            move |p: &Place| p.y > a && p.y < b && p.words.iter().any(|w| w.from < r && w.to > l);
        (0..page.places.len()).filter(move |i| inside(&page.places[*i]))
    };
    let head: Vec<usize> = heads.iter().flat_map(|r| within(*r, r + 1)).collect();
    let mut out = Vec::new();
    for own in rows.iter().filter(|own| !own.is_empty()) {
        let bands = (own[0].band, own[own.len() - 1].band + 1);
        let lines: Vec<usize> = within(bands.0, bands.1).collect();
        let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
            continue;
        };
        out.push(Table {
            page: page.number,
            number: 0,
            lines: own.iter().map(|d| d.line).collect(),
            rows: own
                .iter()
                .map(|d| kept.iter().map(|c| d.cells[*c].clone()).collect())
                .collect(),
            columns: kept
                .iter()
                .map(|c| (boxes.xs[*c], boxes.xs[*c + 1]))
                .collect(),
            head: if out.is_empty() {
                head.clone()
            } else {
                Vec::new()
            },
            heads: named.clone(),
            first: *first,
            last: *last,
            beside: BTreeMap::new(),
        });
    }
    out
}

// ---------------------------------------------------------------- tables by their words

/// The rows of a table while it is being found.
struct Rows<'a> {
    places: &'a [Place],
    lines: Vec<usize>,
}

impl<'a> Rows<'a> {
    /// The columns the rows stand in: strips parted as widely as every cell of every row allows
    /// to be one value; none when no strips do.
    fn columns(&self) -> Option<Vec<(i32, i32)>> {
        let words = || self.lines.iter().flat_map(|i| read(&self.places[*i].words));
        let mut all = STRIPS.iter().map(|gap| strips(words(), *gap));
        all.find(|columns| self.is_whole(columns))
    }

    /// Whether every cell of every row is one value.
    fn is_whole(&self, columns: &[(i32, i32)]) -> bool {
        let one = |i: &usize| {
            let words = &self.places[*i].words;
            let cell = |c: &(i32, i32)| is_one(&within(words, *c).collect::<Vec<_>>());
            columns.iter().all(cell)
        };
        self.lines.iter().all(one)
    }

    /// Whether at least half of the values of the line `i` stand under values of the rows.
    fn is_under(&self, i: usize) -> bool {
        let values = |i: usize| read(&self.places[i].words).filter(|w| is_value(w));
        let over = |w: &&Word| {
            let mut all = self.lines.iter().flat_map(|l| values(*l));
            all.any(|o| o.from < w.to && o.to > w.from)
        };
        values(i).filter(over).count() * 2 >= values(i).count()
    }

    /// Takes the line `i` as one more row, when it stands in the same columns.
    fn take(&mut self, i: usize) -> bool {
        if !self.is_under(i) {
            return false;
        }
        self.lines.push(i);
        let fits = self.columns().is_some();
        if !fits {
            self.lines.pop();
        }
        fits
    }
}

/// The tables of a page, from its top: those it has drawn the lines of, and between them those
/// that only the places of the words make.
pub fn find(page: &Page) -> Vec<Table> {
    find_all(page).0
}

/// The same with the log of a borehole, when the page is one: what was found in it is a table
/// among the others.
pub fn find_all(page: &Page) -> (Vec<Table>, Option<Log>) {
    let log = logs::log(page);
    let mut out = ruled(page);
    if let Some(log) = &log {
        let from = log.head.first().copied().unwrap_or(log.first);
        out.retain(|t| t.last < from || t.first > log.last);
    }
    // The lines of a log are of nothing else, whether a table came of them or not.
    let of_log = log
        .as_ref()
        .map(|l| (l.head.first().map_or(l.first, |h| *h), l.last + 1));
    out.sort_by_key(|t| t.first);
    let of = |t: &Table| {
        (
            t.head.first().map_or(t.first, |h| (*h).min(t.first)),
            t.last + 1,
        )
    };
    let mut drawn: Vec<(usize, usize)> = out.iter().map(of).chain(of_log).collect();
    drawn.sort_unstable();
    drawn.push((page.places.len(), page.places.len()));
    let mut from = 0;
    for (to, next) in drawn {
        if from < to {
            out.extend(by_words(page, from, to));
        }
        from = from.max(next);
    }
    out.extend(log.as_ref().and_then(|l| l.table.clone()));
    out.sort_by_key(|t| (t.first, t.columns[0]));
    for (k, t) in out.iter_mut().enumerate() {
        t.number = k + 1;
    }
    (out, log)
}

/// The tables among the lines of a page from `start` to `end` by the places of their words.
pub(crate) fn by_words(page: &Page, start: usize, end: usize) -> Vec<Table> {
    let places = &page.places[..end];
    let mut out: Vec<Table> = Vec::new();
    let mut i = start;
    while i < places.len() {
        if !is_data(&places[i].words) {
            i += 1;
            continue;
        }
        let mut rows = Rows {
            places,
            lines: vec![i],
        };
        let mut next = i + 1;
        while let Some(j) = next_row(&rows, next) {
            if !rows.take(j) {
                break;
            }
            next = j + 1;
        }
        // Where the first line stands alone it may be one row more of the table over it, or the
        // one after it may begin a table.
        let floor = out.last().map_or(start, |t| t.last + 1);
        let alone = (rows.lines.len() < 2)
            .then(|| out.last().and_then(|t| one_row(page, i, t)))
            .flatten();
        match alone.or_else(|| table(page, rows, floor)) {
            Some(t) => {
                i = t.lines.last().map_or(i, |l| *l) + 1;
                out.push(t);
            }
            None => i += 1,
        }
    }
    out
}

/// The line `i` as a table of one row, when it stands in the columns of the table `before` it:
/// what is under a line that parts the rows of a table (the name of a layer, of a borehole).
fn one_row<'a>(page: &'a Page, i: usize, before: &Table) -> Option<Table> {
    let words = &page.places[i].words;
    let sort_of = |c: usize| -> Option<Sort> {
        let cells = before.rows.iter().map(|r| &r[c]).filter(|t| !t.is_empty());
        let sorts: Vec<Sort> = cells
            .filter_map(|t| t.split(' ').next())
            .map(sort)
            .collect();
        let of = |s: Sort| sorts.iter().filter(|o| **o == s).count() * 2 >= sorts.len();
        [Sort::Number, Sort::Word].into_iter().find(|s| of(*s))
    };
    let one = |place: &'a Place| {
        let mut cells: Vec<Vec<&Word>> = vec![Vec::new(); before.columns.len()];
        for w in read(&place.words) {
            cells[before.column_of(w.from, w.to)?].push(w);
        }
        Some(cells)
    };
    let cells = one(&page.places[i]).filter(|cells| cells.iter().all(|c| is_one(c)))?;
    let fits = |(c, cell): (usize, &Vec<&Word>)| {
        let Some(first) = cell.first().map(|w| sort(&w.text)) else {
            return true;
        };
        first == Sort::Mark || sort_of(c).is_none_or(|of| of == first)
    };
    let filled = cells.iter().filter(|c| !c.is_empty()).count();
    if !cells.iter().enumerate().all(fits) || filled * 2 < cells.len() || !is_data(words) {
        return None;
    }
    let text = |c: &Vec<&Word>| c.iter().map(|w| &w.text[..]).collect::<Vec<_>>().join(" ");
    let floor = before.last + 1;
    Some(Table {
        page: page.number,
        number: 0,
        lines: vec![i],
        first: i,
        rows: vec![cells.iter().map(text).collect()],
        columns: before.columns.clone(),
        head: head(&page.places, i, floor, &before.columns),
        heads: vec![String::new(); before.columns.len()],
        last: i,
        beside: BTreeMap::new(),
    })
}

/// The next row of a table: the line `from` or one after it, when what is between can be parts
/// of cells alone.
fn next_row(rows: &Rows, from: usize) -> Option<usize> {
    let places = rows.places;
    let columns = rows.columns()?;
    let to = (from + BETWEEN_MAX).min(places.len().saturating_sub(1));
    for j in from..=to {
        if places.get(j).is_some_and(|p| is_data(&p.words)) {
            return Some(j);
        }
        let place = places.get(j)?;
        if !is_part(rows, &columns, &place.words) {
            return None;
        }
    }
    None
}

/// Whether `words` can be a part of the cells of the rows beside them: all of them in columns
/// that have words, or in one with numbers a number.
fn is_part(rows: &Rows, columns: &[(i32, i32)], words: &[Word]) -> bool {
    let of_words = |c: (i32, i32)| {
        let has =
            |i: &&usize| within(&rows.places[**i].words, c).any(|w| sort(&w.text) == Sort::Word);
        rows.lines.iter().any(|i| has(&i))
    };
    // What is printed below a cell may be wider than what the rows have there.
    let near = |w: &Word| {
        let of = |c: &&(i32, i32)| w.from < c.1 && w.to > c.0;
        let mut all = columns.iter().filter(of);
        all.next().copied().filter(|_| all.next().is_none())
    };
    let mut words = read(words).peekable();
    words.peek().is_some() && words.all(|w| near(w).is_some_and(of_words))
}

/// Whether the numbers of a column stand under one another: by where they begin, where they end
/// or by their middles.
pub(crate) fn is_aligned(places: &[Place], lines: &[usize], column: (i32, i32)) -> bool {
    let first = |i: &usize| {
        let mut words = within(&places[*i].words, column);
        words.next().filter(|w| sort(&w.text) == Sort::Number)
    };
    let of: Vec<&Word> = lines.iter().filter_map(first).collect();
    let within = |at: &dyn Fn(&Word) -> i32| {
        let all = of.iter().map(|w| at(w));
        all.clone().max().unwrap_or(0) - all.min().unwrap_or(0) <= ALIGNED
    };
    of.len() < 3 || within(&|w| w.from) || within(&|w| w.to) || within(&|w| (w.from + w.to) / 2)
}

/// Whether the cells of a first row are a heading and no values: numbers one after another, as
/// the columns are numbered under their names (`1`, `2`, `3`, ...), or the layers and the years
/// after a word for them.
fn is_numbering(cells: &[String]) -> bool {
    let named = cells.iter().take_while(|t| sort(t) != Sort::Number).count();
    let number = |t: &String| t.trim_matches(['(', ')']).parse::<u32>().ok();
    let all: Option<Vec<u32>> = cells[named..].iter().map(number).collect();
    let Some(all) = all.filter(|all| all.windows(2).all(|w| w[1] == w[0] + 1)) else {
        return false;
    };
    let words = || cells[..named].join(" ").to_lowercase();
    let of_soil = || {
        let known = geology_data::words();
        let mut names = known.layers.iter().chain(&known.boreholes);
        names.any(|w| w.chars().count() > 1 && words().contains(w.as_str()))
    };
    match named {
        0 => all.len() > 2 && all[0] == 1,
        _ => (all.len() > 2 && !words().trim().is_empty()) || (all.len() == 2 && of_soil()),
    }
}

/// The rows as a table, when they are one: two rows at least, and most of its numbers under one
/// another. Its heading is not over the line `floor`.
fn table(page: &Page, rows: Rows, floor: usize) -> Option<Table> {
    if rows.lines.len() < 2 {
        return None;
    }
    let places = rows.places;
    let columns = rows.columns()?;
    let number = |i: usize, c: (i32, i32)| {
        within(&places[i].words, c).any(|w| sort(&w.text) == Sort::Number)
    };
    let filled = |c: &(i32, i32)| rows.lines.iter().filter(|i| number(**i, *c)).count();
    let of_numbers: Vec<usize> = columns.iter().map(filled).filter(|n| *n > 0).collect();
    let all = rows.lines.len();
    let full = of_numbers.iter().filter(|n| **n * 5 >= all * 3).count();
    let cells: usize = of_numbers.iter().sum();
    if full < 2 || cells * 5 < of_numbers.len() * all * 3 {
        return None;
    }
    // Numbers plotted over a scale stand where their values put them, and not under one another.
    let plotted = columns
        .iter()
        .filter(|c| !is_aligned(places, &rows.lines, **c))
        .count();
    if plotted * 4 > of_numbers.len() {
        return None;
    }
    let mut rows = rows;
    let (mut from, to) = (rows.lines[0], rows.lines[all - 1]);
    let mut head = head(places, from, floor, &columns);
    let own = |c: &(i32, i32)| -> String {
        let of: Vec<&str> = within(&places[from].words, *c)
            .map(|w| &w.text[..])
            .collect();
        of.join(" ")
    };
    if is_numbering(&columns.iter().map(own).collect::<Vec<_>>()) {
        head.push(from);
        rows.lines.remove(0);
        from += 1;
    } else {
        // A line nearer to the first row than to what is over it is the top of a cell of it.
        while let [.., over, line] = head[..] {
            let (up, down) = (
                places[over].y - places[line].y,
                places[line].y - places[line + 1].y,
            );
            let near = down.abs() * 5 < up.abs() * 4;
            if !near || !is_part(&rows, &columns, &places[line].words) {
                break;
            }
            head.pop();
            from = line;
        }
    }
    let all = rows.lines.len();
    let parts: Vec<usize> = (from..=to).filter(|i| !rows.lines.contains(i)).collect();
    let mut cells: Vec<Vec<Vec<(usize, String)>>> = vec![vec![Vec::new(); columns.len()]; all];
    for (r, i) in rows.lines.iter().enumerate() {
        for (c, column) in columns.iter().enumerate() {
            let text: Vec<&str> = within(&places[*i].words, *column)
                .map(|w| &w.text[..])
                .collect();
            if !text.is_empty() {
                cells[r][c].push((*i, text.join(" ")));
            }
        }
    }
    // The lines over the first row and under the last one that belong to them, and those between.
    let under = (to + 1..places.len().min(to + BETWEEN_MAX))
        .take_while(|i| !is_data(&places[*i].words) && is_part(&rows, &columns, &places[*i].words));
    let mut last = to;
    for i in parts.into_iter().chain(under) {
        last = last.max(i);
        let away = |r: &usize| (places[rows.lines[*r]].y - places[i].y).abs();
        let Some(r) = (0..all).min_by_key(away) else {
            continue;
        };
        for w in read(&places[i].words) {
            let gap = |c: &usize| (columns[*c].0 - w.to).max(w.from - columns[*c].1);
            let Some(c) = (0..columns.len()).min_by_key(gap) else {
                continue;
            };
            match cells[r][c].iter_mut().find(|(line, _)| *line == i) {
                Some((_, text)) => {
                    text.push(' ');
                    text.push_str(&w.text);
                }
                None => cells[r][c].push((i, w.text.clone())),
            }
        }
    }
    let mut beside = BTreeMap::new();
    for (r, row) in cells.iter().enumerate() {
        for (c, parts) in row.iter().enumerate() {
            let side = |(line, _): &(usize, String)| line.cmp(&rows.lines[r]) as i32;
            let sides: Vec<i32> = parts.iter().map(side).collect();
            if let Some(at) = sides
                .first()
                .filter(|s| **s != 0 && sides.iter().all(|o| o == *s))
            {
                beside.insert((r, c), *at);
            }
        }
    }
    let cell = |mut parts: Vec<(usize, String)>| {
        parts.sort_by_key(|(line, _)| *line);
        let texts: Vec<String> = parts.into_iter().map(|(_, t)| t).collect();
        texts.join(" ")
    };
    let cells: Vec<Vec<String>> = cells
        .into_iter()
        .map(|row| row.into_iter().map(cell).collect())
        .collect();
    // A column of signs alone parts the numbers beside it and says nothing.
    let says = |c: &usize| {
        let text = |row: &Vec<String>| row[*c].split(' ').any(|w| sort(w) != Sort::Mark);
        cells.iter().any(text)
    };
    let kept: Vec<usize> = (0..columns.len()).filter(says).collect();
    let mut table = Table {
        page: page.number,
        number: 0,
        lines: rows.lines,
        rows: cells
            .iter()
            .map(|row| kept.iter().map(|c| row[*c].clone()).collect())
            .collect(),
        columns: kept.iter().map(|c| columns[*c]).collect(),
        head,
        heads: Vec::new(),
        first: from,
        last,
        beside: beside
            .into_iter()
            .filter_map(|((r, c), at)| Some(((r, kept.iter().position(|k| *k == c)?), at)))
            .collect(),
    };
    table.heads = table.over(places);
    Some(table)
}

impl Table {
    /// The one column something stands in that reaches from `from` to `to`.
    fn column_of(&self, from: i32, to: i32) -> Option<usize> {
        let under = |near: i32| {
            let is = move |(_, (a, b)): &(usize, &(i32, i32))| from < b + near && to > a - near;
            let mut all = self.columns.iter().enumerate().filter(is).map(|(c, _)| c);
            all.next().filter(|_| all.next().is_none())
        };
        under(0).or_else(|| under(NEAR))
    }

    /// Whether the columns are those of `other` moved, or drawn to another scale: the measures
    /// of a page are the size of its own print.
    fn is_stretched(&self, other: &Table) -> bool {
        let ends = |t: &Table| (t.columns[0].0, t.columns[t.columns.len() - 1].1);
        let ((a, b), (c, d)) = (ends(self), ends(other));
        let there =
            |x: i32| c + (i64::from(x - a) * i64::from(d - c) / i64::from((b - a).max(1))) as i32;
        let over = |((from, to), (l, r)): (&(i32, i32), &(i32, i32))| {
            let shared = there(*to).min(*r) - there(*from).max(*l);
            shared * 2 > (r - l).min(there(*to) - there(*from))
        };
        self.columns.len() == other.columns.len()
            && self.columns.iter().zip(&other.columns).all(over)
    }

    /// The table in the columns of `other`, when each of its own is one of those: rows after a
    /// line that parts them, or on the next page, some columns of which have nothing in them.
    pub fn fitted(&self, other: &Table) -> Option<Table> {
        let own = || {
            self.columns
                .iter()
                .map(|(from, to)| other.column_of(*from, *to))
        };
        let to: Vec<usize> = match self.page != other.page && self.is_stretched(other) {
            true => (0..self.columns.len()).collect(),
            false => own().collect::<Option<_>>()?,
        };
        if to.len() * 2 < other.columns.len() || !to.windows(2).all(|w| w[0] < w[1]) {
            return None;
        }
        let row = |r: &Vec<String>| {
            let cell = |c| to.iter().position(|t| *t == c).map(|i| r[i].clone());
            (0..other.columns.len())
                .map(|c| cell(c).unwrap_or_default())
                .collect()
        };
        let beside = self.beside.iter().map(|((r, c), at)| ((*r, to[*c]), *at));
        Some(Table {
            rows: self.rows.iter().map(row).collect(),
            columns: other.columns.clone(),
            heads: other.heads.clone(),
            beside: beside.collect(),
            ..self.clone()
        })
    }

    /// The lines of the page from its first row to its end.
    pub fn span(&self) -> std::ops::RangeInclusive<usize> {
        self.first..=self.last
    }

    /// Whether its heading has words over half of the columns of numbers at least; the numbers
    /// of layers after a word for them are names as well.
    pub fn is_headed(&self) -> bool {
        let of_numbers = |c: &usize| {
            let cells = self.rows.iter().map(|r| &r[*c]);
            let has = |t: &String| t.split(' ').any(|w| sort(w) == Sort::Number);
            cells.filter(|t| has(t)).count() * 2 >= self.rows.len()
        };
        let last = |t: &String| t.split(' ').next_back().unwrap_or("").to_string();
        let numbered = is_numbering(&self.heads.iter().map(last).collect::<Vec<_>>());
        let numbered = numbered && self.heads.iter().any(|t| t.contains(char::is_alphabetic));
        let named = |c: &usize| {
            let t = &self.heads[*c];
            t.split(' ').any(|w| sort(w) == Sort::Word) || (numbered && !t.is_empty())
        };
        let all: Vec<usize> = (0..self.columns.len()).filter(of_numbers).collect();
        let with = all.iter().filter(|c| named(c)).count();
        with > 0 && with * 2 >= all.len()
    }

    /// What the lines `head` print over each column, from the top. A cell over several columns is
    /// of each of them; one with words of its own for several of them is parted.
    pub(crate) fn over(&self, places: &[Place]) -> Vec<String> {
        let mut out: Vec<Vec<&str>> = vec![Vec::new(); self.columns.len()];
        // The columns something stands over that reaches from `from` to `to`.
        let under = |from: i32, to: i32, near: i32| {
            let is = move |(_, (a, b)): &(usize, &(i32, i32))| from < b + near && to > a - near;
            let all = self.columns.iter().enumerate().filter(is);
            all.map(|(c, _)| c).collect::<Vec<usize>>()
        };
        for i in &self.head {
            let words = || read(&places[*i].words);
            for (from, to) in strips(words(), STRIPS[0]) {
                let of = words().filter(|w| w.from >= from && w.to <= to);
                let of: Vec<&Word> = of.filter(|w| sort(&w.text) != Sort::Mark).collect();
                let own: Vec<(usize, &str)> = of
                    .iter()
                    .filter_map(|w| match under(w.from, w.to, 0)[..] {
                        [one] => Some((one, &w.text[..])),
                        _ => None,
                    })
                    .collect();
                if own.windows(2).any(|w| w[0].0 != w[1].0) {
                    own.into_iter().for_each(|(c, text)| out[c].push(text));
                    continue;
                }
                for c in under(from, to, NEAR) {
                    out[c].extend(of.iter().map(|w| &w.text[..]));
                }
            }
        }
        out.into_iter().map(|t| t.join(" ")).collect()
    }
}

/// The lines over the row `first` that say what its columns are: up to the title of the table, a
/// line of a sentence or of a form (`Project: ...`), or the line `floor`.
fn head(places: &[Place], first: usize, floor: usize, columns: &[(i32, i32)]) -> Vec<usize> {
    let (from, to) = (columns[0].0, columns[columns.len() - 1].1);
    let is = |i: &usize| {
        let words = &places[*i].words;
        let form = read(words).any(|w| w.text.contains([':', '\u{ff1a}']));
        let over = read(words).any(|w| w.from < to && w.to > from);
        let cells = strips(read(words), STRIPS[0]).len();
        let several = cells > 1 || read(words).count() <= HEAD_WORDS;
        // The name of one borehole by itself is a title.
        let title = cells == 1 && labels_in(&text_of(words)).len() == 1;
        !form && !title && over && several && !is_data(words)
    };
    let up = (floor..first).rev().take(HEAD_MAX);
    let mut out: Vec<usize> = up.take_while(is).collect();
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tables of a page drawn in signs: the headings of each, and its rows.
    fn tables(art: &str) -> Vec<(String, Vec<String>)> {
        let row = |cells: &Vec<String>| cells.join(" | ");
        let of = |t: &Table| (row(&t.heads), t.rows.iter().map(row).collect());
        find(&Page::drawn(1, art)).iter().map(of).collect()
    }

    /// The same of one table, its heading first.
    fn table_in(art: &str) -> Vec<String> {
        let all = tables(art);
        let [(heads, rows)] = &all[..] else {
            panic!("{all:#?}");
        };
        [heads.clone()].into_iter().chain(rows.clone()).collect()
    }

    /// A cell with nothing in it stays empty, and one of two lines is joined.
    #[test]
    fn words_that_stand_in_columns_are_a_table() {
        let art = "
 Table 3 Results of the laboratory
 Depth     Soil          N     w     LL
  (m)                         (%)   (%)
 0.50   clay, stiff      9   18.2    34
 1.50   sand            16
        with gravel
 3.00   silt            27           29
 The water content was found at 105 degrees.";
        assert_eq!(
            table_in(art),
            [
                "Depth (m) | Soil | N | w (%) | LL (%)",
                "0.50 | clay, stiff | 9 | 18.2 | 34",
                "1.50 | sand with gravel | 16 |  | ",
                "3.00 | silt | 27 |  | 29",
            ]
        );
        // A range is one value, and a dash is a cell of its own.
        let art = "
 Depth (m)      Qs      Qb
 1.00 - 2.50   1.10    12.4
 2.50 - 4.00   2.35      -
 4.00 - 5.50   3.60    18.9";
        let rows = table_in(art);
        assert_eq!(rows[2], "2.50 - 4.00 | 2.35 | -");
    }

    #[test]
    fn a_sentence_and_a_graph_are_no_tables() {
        let words = "
 Two borings were drilled to 15.0 m on the 24 and 25 of February by an auger of 150 mm.
 At 2.50 m the soil is of 18.2 kN and at 5.00 m of 19.1 kN, as chapter 3.2 has it.";
        assert_eq!(tables(words), []);
        // Numbers over a scale stand where their values put them.
        let graph = "
 0.5      9
 1.0           16
 1.5                      27
 2.0   5
 2.5                31";
        assert_eq!(tables(graph), []);
    }

    /// Lines that are drawn part the cells whatever stands in them: a name is of all the rows its
    /// cell reaches over, a title of the columns under it, and nothing is asked of the spaces.
    #[test]
    fn drawn_lines_part_the_cells() {
        let art = "
 +--------+---------+-----------------+
 |Borehole|  Depth  |      Pile       |
 |        |         +--------+--------+
 |        |   (m)   | side   |  tip   |
 +--------+---------+--------+--------+
 |        |0.0 - 1.5|  1.2   |        |
 |        +---------+--------+--------+
 |  BH-1  |1.5 - 3.0|  2.4   |  180   |
 |        +---------+--------+--------+
 |        |3.0 - 4.5|  3.1   |  240   |
 +--------+---------+--------+--------+
 |  BH-2  |0.0 - 2.0|  0.9   |   95   |
 +--------+---------+--------+--------+";
        assert_eq!(
            table_in(art),
            [
                "Borehole | Depth (m) | Pile side | Pile tip",
                "BH-1 | 0.0 - 1.5 | 1.2 | ",
                "BH-1 | 1.5 - 3.0 | 2.4 | 180",
                "BH-1 | 3.0 - 4.5 | 3.1 | 240",
                "BH-2 | 0.0 - 2.0 | 0.9 | 95",
            ]
        );
        // Several rows in one box, and the name of a layer along the table between others.
        let art = "
 +------+-------+-------+
 |Depth |   N   |   w   |
 +------+-------+-------+
 | 1.0  |   5   | 22.1  |
 | 2.0  |   7   | 21.4  |
 +------+-------+-------+
 |Layer 2: sand         |
 +------+-------+-------+
 | 3.0  |  18   |  9.7  |
 | 4.0  |  22   |  8.8  |
 +------+-------+-------+";
        let all = tables(art);
        let rows: Vec<&Vec<String>> = all.iter().map(|(_, rows)| rows).collect();
        assert_eq!(
            rows,
            [
                &["1.0 | 5 | 22.1", "2.0 | 7 | 21.4"],
                &["3.0 | 18 | 9.7", "4.0 | 22 | 8.8"]
            ]
        );
        assert!(
            all.iter().all(|(heads, _)| heads == "Depth | N | w"),
            "{all:?}"
        );
    }

    /// Rows on the next page, or after a line that parts them, are of the columns of the first
    /// table, though some have nothing in them there.
    #[test]
    fn rows_go_on_in_the_columns_of_the_table_before() {
        let first = "
 Depth    N     w     LL
 1.00     5   22.1    41
 2.00     7   21.4    38";
        let next = "
 3.00    18           29
 4.00    22           31";
        let one = |n: u32, art: &str| find(&Page::drawn(n, art)).remove(0);
        let (first, next) = (one(1, first), one(2, next));
        assert!(first.is_headed() && !next.is_headed());
        assert_eq!(next.rows[0], ["3.00", "18", "29"]);
        let fitted = next.fitted(&first).unwrap();
        assert_eq!(fitted.rows[0], ["3.00", "18", "", "29"]);
        assert_eq!(fitted.heads, first.heads);
        // Of other columns they are another table.
        let other = one(2, "\n 3.00  5  18  29   7\n 4.00  6  22  31   8");
        assert_eq!(other.fitted(&first), None);
    }
}
