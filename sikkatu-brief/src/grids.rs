// SPDX-License-Identifier: AGPL-3.0-or-later
//! The tables of a page as they are printed (PR 8.3): every cell with the rows and the columns it
//! reaches over, whatever is in it.
//!
//! The tables of a soil report ([`crate::tables`]) are rows of numbers under a heading. Those of
//! a maker's manual have the models for columns as often as for rows, the units in a column of
//! their own and one name for five rows. So here nothing is said of what a cell is: a table is
//! what its lines part, or, where none are drawn, what stands in columns.

use std::collections::{BTreeMap, BTreeSet};

use crate::pdf::{Page, Turned, Word};
use crate::tables::{by_words, is_value, read, strips, text_in, Boxes, Put, Reach, Table};

/// A cell of a table, with the first and the last of the rows and of the columns it is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub rows: (usize, usize),
    pub columns: (usize, usize),
    /// Where on the page it is, in the units of its words.
    pub area: Area,
}

/// A piece of a page: its left side, its top, its right side and its bottom.
pub type Area = [i32; 4];

/// How far above and below the middle of a line its words reach, about, hundredths of the print.
const HALF: i32 = 70;

/// The least piece of the page that has all of `areas`; none of none.
pub fn around(areas: impl IntoIterator<Item = Area>) -> Option<Area> {
    let one = |a: Area, b: Area| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    };
    areas.into_iter().reduce(one)
}

/// Where the words of the line `i` of a page stand.
pub fn line_area(page: &Page, i: usize) -> Option<Area> {
    let place = page.places.get(i)?;
    around(
        place
            .words
            .iter()
            .map(|w| [w.from, place.y - HALF, w.to, place.y + HALF]),
    )
}

/// A table of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub page: u32,
    /// Which table of its page it is, from 1.
    pub number: usize,
    /// What is printed over it: `Table 3-4.9: Indoor unit main pipes`.
    pub title: String,
    pub rows: usize,
    pub columns: usize,
    /// The cells with something in them, by their first rows and columns.
    pub cells: Vec<Cell>,
    /// The lines of the page it takes, the first and the last.
    pub lines: (usize, usize),
    /// The notes under it.
    pub notes: Vec<usize>,
    /// The cell at every row and column.
    at: Vec<Vec<Option<usize>>>,
}

/// The words a title of a table begins with, in the languages manuals are printed in.
const TITLES: [&str; 9] = [
    "table",
    "tab.",
    "\u{442}\u{430}\u{431}\u{43b}",
    "tabelle",
    "tabla",
    "tableau",
    "tabel",
    "\u{8868}",
    "\u{e15}\u{e32}\u{e23}\u{e32}\u{e07}",
];
/// The words of a figure, which has a title of its own.
const FIGURES: [&str; 7] = [
    "figure",
    "fig.",
    "\u{440}\u{438}\u{441}",
    "abbildung",
    "figura",
    "\u{56fe}",
    "\u{e23}\u{e39}\u{e1b}",
];
/// A title stands within so many lines over its table.
const OVER: usize = 4;
/// No more lines than this are notes under a table.
const NOTES_MAX: usize = 14;
/// Two parts of a line further apart than this stand in two columns, hundredths of the print.
const APART: i32 = 110;

/// Whether `text` begins as the title of a table does.
pub fn is_title(text: &str) -> bool {
    let low = text.trim_start().to_lowercase();
    TITLES.iter().any(|t| low.starts_with(t))
}

/// Whether it begins as that of a figure.
pub fn is_figure(text: &str) -> bool {
    let low = text.trim_start().to_lowercase();
    FIGURES.iter().any(|t| low.starts_with(t))
}

impl Grid {
    /// The cell at `row` and `column`, one that reaches over it from elsewhere as well.
    pub fn at(&self, row: usize, column: usize) -> Option<&Cell> {
        self.cells.get((*self.at.get(row)?.get(column)?)?)
    }

    /// What is printed there.
    pub fn text(&self, row: usize, column: usize) -> &str {
        self.at(row, column).map_or("", |c| &c.text)
    }

    /// The table of `cells`, where those nothing is in are left out.
    fn of(page: &Page, rows: usize, columns: usize, cells: Vec<Cell>) -> Grid {
        let mut cells: Vec<Cell> = cells.into_iter().filter(|c| !c.text.is_empty()).collect();
        cells.sort_by_key(|c| (c.rows.0, c.columns.0));
        let mut at = vec![vec![None; columns]; rows];
        for (i, c) in cells.iter().enumerate() {
            for row in &mut at[c.rows.0..=c.rows.1] {
                row[c.columns.0..=c.columns.1].fill(Some(i));
            }
        }
        Grid {
            page: page.number,
            number: 0,
            title: String::new(),
            rows,
            columns,
            cells,
            lines: (0, 0),
            notes: Vec::new(),
            at,
        }
    }

    /// The same without the rows and the columns in which nothing begins: a border drawn twice.
    fn tidy(self, page: &Page) -> Grid {
        let begins = |n: usize, of: &dyn Fn(&Cell) -> usize| -> Vec<usize> {
            let used: BTreeSet<usize> = self.cells.iter().map(of).collect();
            // What stands at `i` comes to stand at so many.
            (0..n)
                .map(|i| used.range(..=i).count().max(1) - 1)
                .collect()
        };
        let rows = begins(self.rows, &|c| c.rows.0);
        let columns = begins(self.columns, &|c| c.columns.0);
        let of = |c: &Cell| Cell {
            text: c.text.clone(),
            rows: (rows[c.rows.0], rows[c.rows.1]),
            columns: (columns[c.columns.0], columns[c.columns.1]),
            area: c.area,
        };
        let cells: Vec<Cell> = self.cells.iter().map(of).collect();
        let last = |all: &[usize]| all.last().map_or(0, |l| l + 1);
        Grid {
            lines: self.lines,
            ..Grid::of(page, last(&rows), last(&columns), cells)
        }
    }
}

/// The lines of a cell, each with its words.
type Lines<'a> = BTreeMap<usize, Vec<Put<'a>>>;

/// A column narrower than this, in which nothing stands by itself, is a border drawn twice.
const NARROW: i32 = 160;

/// The text of a cell. A list too long for it goes on within a number: `422/411/39` and `3/380`.
fn text_of(lines: &Lines, sides: Vec<Put>) -> String {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let mut out = String::new();
    for puts in lines.values() {
        let line = text_in(puts);
        let listed = |t: &str| t.matches('/').count() > 1;
        // `HR-` and `T224W3`: a name that a narrow cell has broken at its dash.
        let mut end = out.chars().rev();
        let dash = end.next() == Some('-') && end.next().is_some_and(char::is_alphanumeric);
        let whole = out.is_empty()
            || (dash && line.starts_with(char::is_alphanumeric))
            || (listed(&out)
                && digit(out.chars().next_back())
                && (digit(line.chars().next()) || line.starts_with('/')));
        if !whole && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push_str(&line);
    }
    let side = text_in(&sides);
    if !side.is_empty() {
        out = format!("{out} {side}").trim_start().to_string();
    }
    match lines
        .values()
        .all(|p| p.iter().all(|(_, w)| !is_close(&w.text)))
    {
        true => out,
        // The lines of a Chinese cell break within its words.
        false => text_in(&lines.values().flatten().copied().collect::<Vec<Put>>()),
    }
}

/// Whether a word is of signs between which there is no space.
fn is_close(word: &str) -> bool {
    word.chars().any(|c| ('\u{2e80}'..'\u{e000}').contains(&c))
}

/// Whether a cell of several lines is so many cells under one another, and no text that has been
/// broken: none of its lines goes on with a small letter.
fn is_list(lines: &Lines) -> bool {
    let begins = |l: &Vec<Put>| {
        let first = l.iter().min_by_key(|(_, w)| w.from);
        first.and_then(|(_, w)| w.text.chars().next())
    };
    let whole = |c: char| !c.is_lowercase() && !",.;:)]/\u{b7}&+-\u{2013}".contains(c);
    lines.values().all(|l| begins(l).is_some_and(whole))
}

/// The empty cells in a row of numbers over a cell with two of them, one on the other: with each
/// the row and the column of the cell that has both.
fn slipped(
    boxes: &Boxes,
    words: &BTreeMap<usize, Lines>,
    reach: &BTreeMap<usize, Reach>,
) -> Vec<(usize, usize, usize)> {
    let one = |l: &Vec<Put>| matches!(&l[..], [(_, w)] if is_value(w));
    // So near to one another that they are read as one line, which of them is the upper is not
    // known: the same number is.
    let twins = |l: &Vec<Put>| matches!(&l[..], [(_, a), (_, b)] if is_value(a) && a.text == b.text && a.from < b.to && b.from < a.to);
    let lines = |r: usize, c: usize| words.get(&boxes.cells[r][c]).map_or(0, BTreeMap::len);
    let columns = boxes.xs.len() - 1;
    let mut out = Vec::new();
    for r in 1..boxes.ys.len() - 1 {
        // Rows of one line each.
        let single =
            |r: usize| (0..columns).filter(|c| lines(r, *c) == 1).count() * 3 >= columns * 2;
        for c in 0..columns {
            let (over, own) = (boxes.cells[r - 1][c], boxes.cells[r][c]);
            let alone = reach[&over] == ((r - 1, r - 1), (c, c)) && reach[&own] == ((r, r), (c, c));
            let two = match lines(r, c) {
                1 => words[&own].values().all(twins),
                2 => words[&own].values().all(one),
                _ => false,
            };
            if alone && two && lines(r - 1, c) == 0 && single(r - 1) && single(r) {
                out.push((over, r, c));
            }
        }
    }
    out
}

/// The table in some boxes; none where nothing is parted.
fn in_boxes(page: &Page, boxes: &Boxes) -> Option<Grid> {
    let (bands, columns) = (boxes.ys.len() - 1, boxes.xs.len() - 1);
    let mut words: BTreeMap<usize, Lines> = BTreeMap::new();
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    for (i, place) in page.places.iter().enumerate() {
        for w in place.words.iter().filter(|w| w.turned == Turned::No) {
            if let Some((r, c)) = boxes.at((w.from + w.to) / 2, place.y) {
                let of = words.entry(boxes.cells[r][c]).or_default();
                of.entry(i).or_default().push((Some(i), w));
                taken.insert(i);
            }
        }
    }
    let mut on_side: BTreeMap<usize, Vec<Put>> = BTreeMap::new();
    for s in &page.sides {
        let at = boxes.at((s.word.from + s.word.to) / 2, (s.top + s.bottom) / 2);
        if let Some((r, c)) = at {
            on_side
                .entry(boxes.cells[r][c])
                .or_default()
                .push((None, &s.word));
        }
    }
    let cells: BTreeSet<usize> = boxes.cells.iter().flatten().copied().collect();
    let reach: BTreeMap<usize, _> = cells.iter().map(|c| (*c, boxes.reach(*c))).collect();
    // A number that has slipped onto the one under it goes back to its own empty cell.
    for (over, r, c) in slipped(boxes, &words, &reach) {
        let under = words.entry(boxes.cells[r][c]).or_default();
        let twin = under.iter_mut().next().filter(|(_, p)| p.len() > 1);
        let up = match twin {
            Some((line, puts)) => puts.pop().map(|p| (*line, vec![p])),
            None => under.pop_first(),
        };
        if let Some((line, puts)) = up {
            words.entry(over).or_default().insert(line, puts);
        }
    }
    // How the band `r` is parted by the lines of its cells: where the first of them and another
    // have as many, each with a value of its own, they are so many rows.
    let parted = |r: usize| -> Vec<usize> {
        let mut own: Vec<usize> = boxes.cells[r].clone();
        own.dedup();
        own.retain(|c| reach[c].0 == (r, r) && words.contains_key(c));
        let Some(first) = own.first().map(|c| &words[c]) else {
            return Vec::new();
        };
        let set = |l: &Lines| l.keys().copied().collect::<Vec<usize>>();
        let all = set(first);
        let values = |l: &Lines| {
            let of = |p: &Vec<Put>| p.iter().any(|(_, w)| is_value(w));
            set(l) == all && l.values().all(of)
        };
        let like = own[1..].iter().any(|c| values(&words[c]));
        let fits = own.iter().all(|c| {
            let l = set(&words[c]);
            l == all || l.len() == 1
        });
        if all.len() > 1 && is_list(first) && like && fits {
            all
        } else {
            Vec::new()
        }
    };
    let parts: Vec<Vec<usize>> = (0..bands).map(parted).collect();
    // The first row of each band.
    let mut from = vec![0];
    for p in &parts {
        from.push(from[from.len() - 1] + p.len().max(1));
    }
    let rows = from[bands];
    // The columns that are none: what reaches into one ends or begins beside it.
    let extra: Vec<bool> = (0..columns)
        .map(|c| {
            let own = |(cell, (_, of)): (&usize, &(_, (usize, usize)))| {
                *of == (c, c) && (words.contains_key(cell) || on_side.contains_key(cell))
            };
            boxes.xs[c + 1] - boxes.xs[c] < NARROW
                && c > 0
                && c + 1 < columns
                && !reach.iter().any(own)
        })
        .collect();
    let mut out: Vec<Cell> = Vec::new();
    for (cell, ((r0, r1), (c0, c1))) in &reach {
        let (mut c0, mut c1) = (*c0, *c1);
        while c0 < c1 && extra[c0] {
            c0 += 1;
        }
        while c1 > c0 && extra[c1] {
            c1 -= 1;
        }
        let reach_c = &(c0, c1);
        let none = Lines::new();
        let lines = words.get(cell).unwrap_or(&none);
        let sides = on_side.get(cell).cloned().unwrap_or_default();
        let text = |puts: Vec<Put>| text_in(&puts);
        let area = [
            boxes.xs[c0],
            boxes.ys[*r0],
            boxes.xs[c1 + 1],
            boxes.ys[r1 + 1],
        ];
        if r0 == r1 && !parts[*r0].is_empty() && lines.len() > 1 {
            for (k, line) in parts[*r0].iter().enumerate() {
                let y = page.places[*line].y;
                out.push(Cell {
                    text: text(lines.get(line).cloned().unwrap_or_default()),
                    rows: (from[*r0] + k, from[*r0] + k),
                    columns: *reach_c,
                    area: [area[0], y - HALF, area[2], y + HALF],
                });
            }
            continue;
        }
        out.push(Cell {
            text: text_of(lines, sides),
            rows: (from[*r0], from[r1 + 1] - 1),
            columns: *reach_c,
            area,
        });
    }
    let (first, last) = (*taken.first()?, *taken.last()?);
    let grid = Grid {
        lines: (first, last),
        ..Grid::of(page, rows, columns, out)
    };
    let grid = grid.tidy(page);
    (grid.rows > 1 && grid.columns > 1 && grid.cells.len() > 3).then_some(grid)
}

/// A table that only the places of its words make, its heading the first row.
fn of_table(page: &Page, t: &Table) -> Grid {
    let headed = t.heads.iter().any(|h| !h.is_empty());
    let rows = t.rows.len() + usize::from(headed);
    let all = headed.then_some(&t.heads).into_iter().chain(&t.rows);
    // How far down the first and the last line of each row are.
    let down = |i: &usize| page.places.get(*i).map(|p| p.y);
    let ys = |lines: &[usize]| -> (i32, i32) {
        let of = |i: Option<&usize>| i.and_then(down).unwrap_or(0);
        (of(lines.first()), of(lines.last()))
    };
    let lines: Vec<(i32, i32)> = match headed {
        true => std::iter::once(ys(&t.head))
            .chain(t.lines.iter().map(|l| ys(&[*l])))
            .collect(),
        false => t.lines.iter().map(|l| ys(&[*l])).collect(),
    };
    let one = |(r, row): (usize, &Vec<String>)| {
        let (from, to) = lines.get(r).copied().unwrap_or_default();
        let cell = move |(c, text): (usize, &String)| Cell {
            text: text.clone(),
            rows: (r, r),
            columns: (c, c),
            area: [t.columns[c].0, from - HALF, t.columns[c].1, to + HALF],
        };
        row.iter().enumerate().map(cell).collect::<Vec<Cell>>()
    };
    let cells = all.enumerate().flat_map(one).collect();
    let first = t.head.first().map_or(t.first, |h| (*h).min(t.first));
    Grid {
        lines: (first, t.last),
        ..Grid::of(page, rows, t.columns.len(), cells)
    }
}

/// A sheet of names with a value beside each, between the lines `from` and `to` of the page:
/// three of them at least, one under the other.
fn sheets(page: &Page, from: usize, to: usize) -> Vec<Grid> {
    let mut out = Vec::new();
    let parts = |i: usize| strips(read(&page.places[i].words), APART);
    let mut i = from;
    while i < to {
        let mut lines: Vec<usize> = Vec::new();
        let mut columns: Vec<(i32, i32)> = Vec::new();
        let mut j = i;
        while j < to && parts(j).len() > 1 {
            let words = lines
                .iter()
                .chain([&j])
                .flat_map(|l| read(&page.places[*l].words));
            let all = strips(words, APART / 2);
            // The names stand in one column, and nothing of one goes into the next.
            if all.len() < 2 || (!columns.is_empty() && all.len() > columns.len() + 1) {
                break;
            }
            columns = all;
            lines.push(j);
            j += 1;
        }
        let beside = |l: &&usize| {
            let words = read(&page.places[**l].words);
            let mut of = words.filter(|w| w.from > columns[0].1);
            of.any(|w| w.text.contains(|c: char| c.is_numeric()))
        };
        let named = |l: &&usize| {
            let mut words = read(&page.places[**l].words);
            words.any(|w| w.to <= columns[0].1 && w.text.contains(char::is_alphabetic))
        };
        let (valued, said) = (
            lines.iter().filter(beside).count(),
            lines.iter().filter(named).count(),
        );
        if lines.len() > 2 && valued * 2 >= lines.len() && said * 3 >= lines.len() * 2 {
            let mut cells = Vec::new();
            for (r, l) in lines.iter().enumerate() {
                for (c, (a, b)) in columns.iter().enumerate() {
                    let of = page.places[*l].words.iter();
                    let of: Vec<Put> = of
                        .filter(|w| w.from >= *a && w.to <= *b)
                        .map(|w: &Word| (Some(*l), w))
                        .collect();
                    let y = page.places[*l].y;
                    cells.push(Cell {
                        text: text_in(&of),
                        rows: (r, r),
                        columns: (c, c),
                        area: [*a, y - HALF, *b, y + HALF],
                    });
                }
            }
            out.push(Grid {
                lines: (lines[0], lines[lines.len() - 1]),
                ..Grid::of(page, lines.len(), columns.len(), cells)
            });
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// The boxes of a page that are tables and no frames round others or boxes of a drawing.
fn drawn(page: &Page) -> Vec<(Grid, (i32, i32))> {
    let all = Boxes::all(&page.rules);
    let of = |b: &Boxes| {
        let grid = in_boxes(page, b)?;
        Some((grid, (b.xs[0], b.xs[b.xs.len() - 1])))
    };
    all.iter().filter_map(of).collect()
}

/// The text of the line `i` between `from` and `to`, across the page.
fn within(page: &Page, i: usize, from: i32, to: i32) -> String {
    let words = page.places[i].words.iter();
    let near = 200;
    let words = words.filter(|w| w.to > from - near && w.from < to + near);
    let words: Vec<Put> = words.map(|w| (Some(i), w)).collect();
    text_in(&words)
}

/// The tables of a page, from its top.
pub fn find(page: &Page) -> Vec<Grid> {
    let mut all = drawn(page);
    all.sort_by_key(|(g, _)| g.lines);
    // The lines that are in none of them.
    let mut free: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    for (g, _) in &all {
        if g.lines.0 > from {
            free.push((from, g.lines.0));
        }
        from = from.max(g.lines.1 + 1);
    }
    if from < page.places.len() {
        free.push((from, page.places.len()));
    }
    let wide = |g: &Grid| {
        let words = (g.lines.0..=g.lines.1).flat_map(|i| &page.places[i].words);
        words.fold((i32::MAX, i32::MIN), |(a, b), w| {
            (a.min(w.from), b.max(w.to))
        })
    };
    for (a, b) in free {
        let of_words: Vec<Grid> = by_words(page, a, b)
            .iter()
            .map(|t| of_table(page, t))
            .collect();
        let mut at = a;
        let ends: Vec<(usize, usize)> = of_words.iter().map(|g| g.lines).collect();
        for (first, last) in ends.into_iter().chain([(b, b)]) {
            all.extend(sheets(page, at, first).into_iter().map(|g| {
                let w = wide(&g);
                (g, w)
            }));
            at = at.max(last + 1);
        }
        all.extend(of_words.into_iter().map(|g| {
            let w = wide(&g);
            (g, w)
        }));
    }
    all.sort_by_key(|(g, x)| (g.lines, x.0));
    // The lines of each, and how far it reaches along them.
    let taken: Vec<_> = all.iter().map(|(g, x)| (g.lines, *x)).collect();
    let mut out: Vec<Grid> = Vec::new();
    for (k, (mut g, x)) in all.into_iter().enumerate() {
        // What stands over it, up to another table.
        let is_of = |i: usize| {
            taken
                .iter()
                .enumerate()
                .any(|(k2, ((a, b), (l, r)))| k2 != k && *a <= i && i <= *b && *l < x.1 && *r > x.0)
        };
        let over = (g.lines.0.saturating_sub(OVER)..g.lines.0).rev();
        let over: Vec<String> = over
            .take_while(|i| !is_of(*i))
            .map(|i| within(page, i, x.0, x.1))
            .collect();
        let titled = over.iter().find_map(|t| {
            let low = t.to_lowercase();
            let at = TITLES.iter().filter_map(|w| low.find(w)).min()?;
            t.is_char_boundary(at).then(|| t[at..].to_string())
        });
        let near = || over.iter().find(|t| !t.is_empty()).cloned();
        g.title = titled.or_else(near).unwrap_or_default();
        g.title = g.title.chars().take(160).collect();
        g.notes = notes(page, g.lines.1 + 1, &is_of);
        g.number = out.len() + 1;
        out.push(g);
    }
    out
}

/// The notes from the line `from` on: numbered ones and those after a word for them.
fn notes(page: &Page, from: usize, is_of: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let mut out = Vec::new();
    let mut open = false;
    for i in from..page.lines.len().min(from + NOTES_MAX) {
        let line = &page.lines[i];
        let low = line.to_lowercase();
        let numbered = {
            let digits = low.chars().take_while(char::is_ascii_digit).count();
            (1..3).contains(&digits) && low[digits..].starts_with(['.', ')', ' '])
        };
        let word = [
            "note",
            "\u{43f}\u{440}\u{438}\u{43c}\u{435}\u{447}",
            "remark",
            "*",
            "\u{6ce8}",
            "nota",
        ];
        let named = word.iter().any(|w| low.starts_with(w));
        if is_of(i) || is_title(line) || is_figure(line) {
            break;
        }
        open |= named || numbered;
        if !open {
            break;
        }
        out.push(i);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(art: &str) -> Grid {
        let mut all = find(&Page::drawn(1, art));
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }

    #[test]
    fn a_table_has_its_cells_with_all_they_reach_over() {
        let art = "\
Table 2-1: Sizes
+--------+--------+--------+
| Model  | M10    | M12    |
+--------+--------+--------+
| Power  | 2.2    | 3.5    |
+--------+--------+--------+
| Pipe   | 9.53            |
+--------+-----------------+
1. Without the box";
        let g = one(art);
        assert_eq!(
            (g.title.as_str(), g.rows, g.columns),
            ("Table 2-1: Sizes", 3, 3)
        );
        assert_eq!(
            [g.text(1, 1), g.text(1, 2), g.text(2, 1), g.text(2, 2)],
            ["2.2", "3.5", "9.53", "9.53"]
        );
        let pipe = g.at(2, 2).unwrap();
        assert_eq!((pipe.rows, pipe.columns), ((2, 2), (1, 2)));
        assert_eq!(g.notes, [4]);
        // Every cell is where its words stand and nobody else's.
        let page = Page::drawn(1, art);
        for (i, place) in page
            .places
            .iter()
            .enumerate()
            .filter(|(i, _)| (1..4).contains(i))
        {
            for w in &place.words {
                let has = |c: &&Cell| {
                    let [left, top, right, bottom] = c.area;
                    left <= w.from && w.to <= right && top <= place.y && place.y <= bottom
                };
                let own: Vec<&Cell> = g.cells.iter().filter(has).collect();
                assert!(
                    own.len() == 1 && own[0].text.contains(&w.text),
                    "{i} {w:?} {own:?}"
                );
            }
        }
    }

    #[test]
    fn a_number_that_has_slipped_goes_back_to_its_cell() {
        let g = one("\
+--------+--------+--------+--------+
| Size   | 8      | 10     | 12     |
+--------+--------+--------+--------+
| Low    | 6.5    |        | 7.1    |
+--------+--------+--------+--------+
| High   | 8.0    | 6.8    | 8.8    |
|        |        | 8.4    |        |
+--------+--------+--------+--------+
| Most   | 9.0    | 9.1    | 9.2    |
+--------+--------+--------+--------+");
        assert_eq!([g.text(1, 2), g.text(2, 2)], ["6.8", "8.4"]);
        assert_eq!(
            [g.text(2, 1), g.text(2, 3), g.text(3, 2)],
            ["8.0", "8.8", "9.1"]
        );
    }

    #[test]
    fn rows_that_only_their_words_part_are_so_many() {
        let g = one("\
+--------+--------+
| Size   | Charge |
+--------+--------+
| 8HP    | 2      |
| 10HP   | 2.6    |
| 12HP   | 4.9    |
+--------+--------+");
        assert_eq!((g.rows, g.columns), (4, 2));
        assert_eq!(
            [g.text(1, 1), g.text(2, 1), g.text(3, 1)],
            ["2", "2.6", "4.9"]
        );
        let [_, top, _, bottom] = g.at(2, 1).unwrap().area;
        assert!(top < 480 && 480 < bottom && bottom - top < 240);
    }

    #[test]
    fn names_with_values_beside_them_are_a_table_without_lines() {
        let g = one("\
The inlet KIV-125

Airflow at 10 Pa            35 m3/h
Diameter of the hole        133 mm
Noise it takes away         42 dB
Length of the tube          500 mm

It is put into a wall.");
        assert_eq!((g.rows, g.columns), (4, 2));
        assert_eq!(
            [g.text(1, 0), g.text(1, 1)],
            ["Diameter of the hole", "133 mm"]
        );
        let [left, _, right, _] = g.at(1, 1).unwrap().area;
        assert!(left >= 28 * 40 && right <= 36 * 40, "{left} {right}");
    }
}
