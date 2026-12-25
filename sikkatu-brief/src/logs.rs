// SPDX-License-Identifier: AGPL-3.0-or-later
//! The logs of boreholes that a program has drawn (PR 6.9). In most countries the blows of the
//! penetration tests stand nowhere else: columns side by side down the sheet, a scale of depths
//! in one of them, and every sample and every layer beside its depth on that scale.
//!
//! Such a sheet is no table: its lines are where the depths are, and the depth of a sample may
//! be printed nowhere. A language model that sees the text alone has to guess it; the program
//! knows where the words are and reads it off the scale as people do.
//!
//! * [`scale`] finds the scale: numbers under one another whose distances on the sheet are those
//!   of their values, with something printed between them.
//! * The columns are those the sheet has drawn, or else the strips its words stand in.
//! * What was found at a depth is a row of a table like any other ([`crate::tables`]); where its
//!   depth is not printed, a column [`SCALE`] says it. The model names the columns once for all
//!   logs with the same heading.
//! * The layers are the pieces of the column of descriptions, parted by the lines drawn across
//!   it or by the gaps between them; what soil it is the dictionary tells.

use std::collections::BTreeMap;

use crate::geology_data::{
    factor, is_dash, labels_in, mark_in, number, numbers_as_printed, soil_of,
};
use crate::pdf::{Page, Place, Rule, Turned, Word};
use crate::tables::{is_aligned, strips, text_in, Put, Table};

/// What stands over a column of depths that are read off the scale.
pub const SCALE: &str = "[[scale]]";

/// The numbers of a scale stand under one another as nearly as this, hundredths of the print.
const UNDER: i32 = 60;
/// A number is where its value puts it as nearly as this.
const ON: f64 = 35.0;
/// The fewest numbers of a scale, and the shortest one.
const MARKS_MIN: usize = 4;
const LONG: i32 = 1_200;
/// Lines nearer than this are one sample printed in two.
const PITCH: i32 = 180;
/// So much of the depths of a sheet a line down it has to reach to part two columns.
const REACH: f64 = 0.8;

/// A number that may be of a scale.
#[derive(Clone, Copy, Debug)]
struct Mark {
    line: usize,
    word: usize,
    from: i32,
    to: i32,
    y: i32,
    v: f64,
    /// Whether it is a value by itself and no end of a range (`1.00 - 1.45`).
    alone: bool,
}

/// The scale of a log.
#[derive(Clone, Debug)]
struct Scale {
    marks: Vec<Mark>,
    /// Hundredths of the print for a unit of depth, and between two of its numbers.
    per: f64,
    step: f64,
    /// Whether it is one drawn for its own sake, and not the depths of the samples each where
    /// it is.
    regular: bool,
}

impl Scale {
    /// The depth at the height `y` of the sheet.
    fn depth(&self, y: i32) -> f64 {
        let first = self.marks[0];
        (first.v + f64::from(y - first.y) / self.per).max(0.0)
    }

    fn at(&self, depth: f64) -> i32 {
        let first = self.marks[0];
        first.y + ((depth - first.v) * self.per).round() as i32
    }

    fn last(&self) -> Mark {
        self.marks[self.marks.len() - 1]
    }

    /// Whether a word is one of its numbers and says nothing else.
    fn has(&self, line: usize, word: usize) -> bool {
        self.regular && self.marks.iter().any(|m| (m.line, m.word) == (line, word))
    }
}

/// A layer as a log has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stratum {
    pub top: f64,
    pub bottom: f64,
    /// What the log calls its soil, and the line of the page that does.
    pub name: String,
    pub line: usize,
}

/// The log of a borehole.
#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub page: u32,
    /// The lines of its heading, and those at the depths of its scale from the first to the last.
    pub head: Vec<usize>,
    pub first: usize,
    pub last: usize,
    /// What was found at its depths, when that makes a table.
    pub table: Option<Table>,
    /// Whether the depths of its rows are read off the scale.
    pub scaled: bool,
    pub strata: Vec<Stratum>,
    /// The borehole its sheet names, and the unit of its scale.
    pub borehole: Option<String>,
    pub unit: Option<String>,
    /// What of its lines is not in the table and not in the names of the layers, and may say
    /// something of the borehole: `Boring terminated at 20 feet`.
    pub besides: BTreeMap<usize, String>,
}

/// The numbers of a page that may be of a scale.
fn marks(page: &Page) -> Vec<Mark> {
    let mut out = Vec::new();
    // What stands so near to a number is a part of the same cell.
    const NEXT: i32 = 60;
    let joins = |a: Option<&Word>, b: Option<&Word>| {
        let value = |w: &Word| w.text.contains(|c: char| c.is_ascii_digit()) || is_dash(&w.text);
        let near = |(a, b): (&Word, &Word)| b.from - a.to < NEXT && value(a) && value(b);
        a.zip(b).is_some_and(near)
    };
    for (line, place) in page.places.iter().enumerate() {
        for (word, w) in place
            .words
            .iter()
            .enumerate()
            .filter(|(_, w)| w.turned == Turned::No)
        {
            // A scale may go down as levels do: `-1.0`, `-2.0`.
            let text = w.text.trim_start_matches(['-', '\u{2212}', '\u{2013}']);
            let text = text.trim_end_matches(['m', '\'', '-']);
            let plain = text.chars().all(|c| c.is_ascii_digit() || ".,".contains(c));
            let v = number(text, '.').filter(|_| plain && text.len() < 6);
            let before = word.checked_sub(1).and_then(|i| place.words.get(i));
            let after = place.words.get(word + 1);
            out.extend(v.map(|n| Mark {
                line,
                word,
                from: w.from,
                to: w.to,
                y: place.y,
                v: n.v,
                alone: !joins(before, Some(w)) && !joins(Some(w), after),
            }));
        }
    }
    out
}

/// The numbers `on` a line down the sheet as the scale they are, when they are one: their steps
/// are alike, or so many of them stand where their values put them that it is no accident. Those
/// of ranges are the depths of samples, however regular they are.
fn as_scale(mut on: Vec<Mark>) -> Option<Scale> {
    on.sort_by(|a, b| a.v.total_cmp(&b.v));
    let mut steps: Vec<f64> = on.windows(2).map(|w| w[1].v - w[0].v).collect();
    let least = steps.iter().copied().fold(f64::INFINITY, f64::min);
    let whole = |s: &f64| (s / least - (s / least).round()).abs() < 0.02;
    // One of its numbers may be under something else.
    let gaps = steps.iter().filter(|s| (*s / least).round() > 1.0).count();
    let alone = on.iter().filter(|m| m.alone).count() * 4 >= on.len() * 3;
    let regular = alone && steps.iter().all(whole) && gaps * 4 <= steps.len();
    let (first, last) = (*on.first()?, *on.last()?);
    let long = last.y - first.y;
    if on.len() < MARKS_MIN || least < 0.05 || long < LONG || !(regular || on.len() > MARKS_MIN + 1)
    {
        return None;
    }
    let step = if regular {
        least
    } else {
        steps.sort_by(f64::total_cmp);
        steps[steps.len() / 2]
    };
    Some(Scale {
        per: f64::from(long) / (last.v - first.v),
        marks: on,
        step,
        regular,
    })
}

/// The scale of depths of a page, when it has one.
fn scale(page: &Page) -> Option<Scale> {
    let all = marks(page);
    let edges: [fn(&Mark) -> i32; 3] = [|m| m.from, |m| m.to, |m| (m.from + m.to) / 2];
    // The best of either sort: drawn as a scale, and of the depths that are printed.
    let mut best: [Option<Scale>; 2] = [None, None];
    for edge in edges {
        for a in &all {
            let under = |m: &&Mark| (edge(m) - edge(a)).abs() <= UNDER && m.y >= a.y;
            let same: Vec<&Mark> = all.iter().filter(under).collect();
            let known = |s: &Scale| s.marks.iter().any(|m| (m.line, m.word) == (a.line, a.word));
            if same.len() < MARKS_MIN || best.iter().flatten().any(known) {
                continue;
            }
            for b in same.iter().filter(|b| b.y > a.y && b.v > a.v) {
                let per = f64::from(b.y - a.y) / (b.v - a.v);
                let on = |m: &&&Mark| (f64::from(m.y - a.y) - (m.v - a.v) * per).abs() <= ON;
                let on: Vec<Mark> = same.iter().filter(on).map(|m| **m).collect();
                let Some(s) = as_scale(on) else {
                    continue;
                };
                let best = &mut best[usize::from(!s.regular)];
                if best.as_ref().is_none_or(|b| b.marks.len() < s.marks.len()) {
                    *best = Some(s);
                }
            }
        }
    }
    let scale = match best {
        [Some(a), Some(b)] if a.marks.len() * 10 < b.marks.len() * 6 => b,
        [Some(one), _] | [None, Some(one)] => one,
        [None, None] => return None,
    };
    let (first, last) = (scale.marks[0], scale.last());
    let tall = page.places.last()?.y - page.places.first()?.y;
    if (last.y - first.y) * 10 < tall * 3 {
        return None;
    }
    // A column of depths is no scale: its numbers stand in the rows of their table.
    let between = |(i, p): &(usize, &Place)| {
        let away = scale.marks.iter().all(|m| (m.y - p.y).abs() > 40);
        let other = p.words.iter().enumerate().any(|(w, _)| !scale.has(*i, w));
        p.y > first.y && p.y < last.y && away && other
    };
    let between = page.places.iter().enumerate().filter(between).count();
    (between >= 2).then_some(scale)
}

/// The places of the lines `rules` that reach over at least `share` of what is between `from`
/// and `to`; those nearer to one another than a border are one.
fn reaching(rules: &[Rule], (from, to): (i32, i32), share: f64) -> Vec<i32> {
    const BORDER: i32 = 35;
    let mut own: Vec<(i32, i32)> = Vec::new();
    let mut sorted: Vec<&Rule> = rules.iter().collect();
    sorted.sort_by_key(|r| r.at);
    for r in sorted {
        let covers = (r.to.min(to) - r.from.max(from)).max(0);
        match own.last_mut().filter(|(at, _)| r.at - *at <= BORDER) {
            Some((_, sum)) => *sum += covers,
            None => own.push((r.at, covers)),
        }
    }
    let all = own
        .into_iter()
        .filter(|(_, sum)| f64::from(*sum) >= share * f64::from(to - from));
    all.map(|(at, _)| at).collect()
}

/// What stands in one column of a log.
#[derive(Clone, Debug, Default)]
struct Cell(Vec<Word>);

impl Cell {
    fn text(&self) -> String {
        let all: Vec<&str> = self.0.iter().map(|w| &w.text[..]).collect();
        all.join(" ")
    }

    fn has_digits(&self) -> bool {
        self.0
            .iter()
            .any(|w| w.text.contains(|c: char| c.is_ascii_digit()))
    }
}

/// How many words of a text there are that are no signs and no numbers.
fn words_in(text: &str) -> usize {
    let word = |w: &&str| w.chars().filter(|c| c.is_alphabetic()).count() > 2;
    text.split_whitespace().filter(word).count()
}

/// The log of a page that is one.
pub fn log(page: &Page) -> Option<Log> {
    let scale = scale(page)?;
    let (y0, y1) = (scale.marks[0].y, scale.last().y);
    let columns = reaching(&page.rules.standing, (y0, y1), REACH);
    let left = columns.first().copied();
    let width = left.zip(columns.last().copied()).filter(|(a, b)| b > a);
    // Where its depths begin: under the line that parts them from the heading.
    let above = (scale.marks[0].v - scale.step).max(0.0);
    let mut top = scale.at(above) - 60;
    let lying = |r: &&Rule| match width {
        Some((a, b)) => f64::from(r.to.min(b) - r.from.max(a)) >= 0.5 * f64::from(b - a),
        None => false,
    };
    let wide = || page.rules.lying.iter().filter(lying).map(|r| r.at);
    let border = wide().filter(|at| *at >= top - 150 && *at <= y0 + 60).max();
    top = border.unwrap_or(top);
    let end = wide().filter(|at| *at > y1 - 60).min();
    let end = end
        .map_or(i32::MAX, |at| at + 30)
        .min(scale.at(scale.last().v + scale.step) + 60);
    let inside = |i: &usize| (top..=end).contains(&page.places[*i].y);
    let body: Vec<usize> = (0..page.places.len()).filter(inside).collect();
    let (first, last) = (*body.first()?, *body.last()?);
    let words = |i: usize| {
        let own = page.places[i].words.iter().enumerate();
        own.filter(move |(_, w)| w.turned == Turned::No)
    };
    let others = |i: usize| {
        words(i)
            .filter(|(w, _)| !scale.has(i, *w))
            .map(|(_, w)| w)
            .collect()
    };
    let others: BTreeMap<usize, Vec<&Word>> = body.iter().map(|i| (*i, others(*i))).collect();
    // The columns, from and to.
    let columns: Vec<(i32, i32)> = match columns.len() {
        0..=2 => strips(others.values().flatten().copied(), 45),
        _ => {
            let mut all: Vec<(i32, i32)> = columns.windows(2).map(|w| (w[0], w[1])).collect();
            // What stands beside the drawn lines.
            let middle = |w: &&&Word| (w.from + w.to) / 2;
            let (a, b) = (columns[0], columns[columns.len() - 1]);
            let beside = |side: &dyn Fn(i32) -> bool| {
                let of: Vec<&Word> = others
                    .values()
                    .flatten()
                    .filter(|w| side(middle(w)))
                    .copied()
                    .collect();
                (of.len() > 2).then(|| strips(of, i32::MAX / 2)[0])
            };
            all.extend(beside(&|x| x < a));
            all.extend(beside(&|x| x > b));
            all.sort_unstable();
            all
        }
    };
    if columns.len() < 3 {
        return None;
    }
    let of_column = |w: &Word| {
        let middle = (w.from + w.to) / 2;
        let away = |(a, b): &(i32, i32)| (a - middle).max(middle - b).max(0);
        (0..columns.len())
            .min_by_key(|c| away(&columns[*c]))
            .unwrap_or(0)
    };
    let cells = |i: &usize| -> Vec<Cell> {
        let mut out = vec![Cell::default(); columns.len()];
        for w in &others[i] {
            out[of_column(w)].0.push((*w).clone());
        }
        out
    };
    let lines: BTreeMap<usize, Vec<Cell>> = body.iter().map(|i| (*i, cells(i))).collect();
    // The column that says what the ground is has the most words.
    let said = |c: usize| {
        lines
            .values()
            .map(|l| words_in(&l[c].text()))
            .sum::<usize>()
    };
    let says = (0..columns.len()).max_by_key(|c| (said(*c), std::cmp::Reverse(*c)))?;
    let says = Some(says).filter(|c| said(*c) > 2);
    // The heading: down to where the depths begin, from where the lines of the columns do.
    let reach = |r: &&Rule| r.from < y0 && r.to > y1 - 100 && r.to - r.from > (y1 - y0) / 2;
    let from = page.rules.standing.iter().filter(reach).map(|r| r.from);
    let mut from: Vec<i32> = from.filter(|at| *at < top - 80).collect();
    from.sort_unstable();
    // The sides of the sheet reach over the form above it as well.
    let from = from.get(from.len() / 2).copied();
    let over = wide()
        .filter(|at| *at < top - 80 && *at > top - 1_500)
        .max();
    let from = from.or(over).unwrap_or(top - 500);
    let of_head = |i: &usize| (from - 30..top).contains(&page.places[*i].y);
    let head: Vec<usize> = (0..first).filter(of_head).collect();
    let on: Vec<usize> = (0..head.first().copied().unwrap_or(first)).collect();
    let mut names = on.iter().rev().flat_map(|i| labels_in(&page.lines[*i]));
    let mut log = Log {
        page: page.number,
        head,
        first,
        last,
        table: None,
        scaled: false,
        strata: Vec::new(),
        borehole: names.next(),
        unit: None,
        besides: BTreeMap::new(),
    };
    log.unit = unit_of(page, &log.head, &scale, &columns);
    let (table, scaled) = found(page, &scale, &columns, says, &lines, &log).unzip();
    log.table = table;
    log.scaled = scaled.unwrap_or(false);
    if let Some(c) = says {
        log.strata = strata(page, &scale, columns[c], c, &lines, (top, end));
        let named: Vec<usize> = log.strata.iter().map(|s| s.line).collect();
        let more = |(i, l): (&usize, &Vec<Cell>)| {
            let text = l[c].text();
            let tells = !named.contains(i) && l[c].has_digits() && words_in(&text) > 1;
            tells.then_some((*i, text))
        };
        log.besides = lines.iter().filter_map(more).collect();
    }
    // Numbers may stand where their values put them by accident.
    let named = log.unit.is_some() || log.borehole.is_some();
    let read = log.table.is_some() || !log.strata.is_empty();
    (named && read).then_some(log)
}

/// The unit of the scale: what stands over it says so, or what stands over the other columns.
fn unit_of(page: &Page, head: &[usize], scale: &Scale, columns: &[(i32, i32)]) -> Option<String> {
    let (from, to) = (scale.marks[0].from, scale.last().to);
    let column = columns
        .iter()
        .find(|(a, b)| *a <= (from + to) / 2 && *b >= (from + to) / 2);
    let (from, to) = column.copied().unwrap_or((from - 200, to + 200));
    let known = |t: &&str| !t.is_empty() && factor("length", t).is_some_and(|(_, f)| f > 100.0);
    let words = || head.iter().flat_map(|i| &page.places[*i].words);
    let signs = |c: char| c.is_whitespace() || "()[],;:.\u{ff08}\u{ff09}/".contains(c);
    let unit = |w: &Word| w.text.split(signs).find(known).map(str::to_string);
    let mut over = words().filter(|w| w.from < to && w.to > from);
    over.find_map(unit).or_else(|| words().find_map(unit))
}

/// The rows of a log as a table, and whether their depths are read off the scale.
fn found(
    page: &Page,
    scale: &Scale,
    columns: &[(i32, i32)],
    says: Option<usize>,
    lines: &BTreeMap<usize, Vec<Cell>>,
    log: &Log,
) -> Option<(Table, bool)> {
    let y = |i: usize| page.places[i].y;
    let all: Vec<usize> = lines.keys().copied().collect();
    // The numbers of a graph stand where their values put them.
    let plotted = |c: usize| {
        let of: Vec<usize> = all
            .iter()
            .copied()
            .filter(|i| lines[i][c].has_digits())
            .collect();
        of.len() > 2 && !is_aligned(&page.places, &of, columns[c])
    };
    let of_graph = axes(page, log);
    let graph = |c: usize| {
        let middle = (columns[c].0 + columns[c].1) / 2;
        of_graph.iter().any(|(a, b)| (*a..=*b).contains(&middle))
    };
    let middle = (scale.marks[0].from + scale.last().to) / 2;
    let of_scale = |c: usize| scale.regular && (columns[c].0..=columns[c].1).contains(&middle);
    let is = |c: &usize| Some(*c) != says && !of_scale(*c) && !graph(*c) && !plotted(*c);
    let kept: Vec<usize> = (0..columns.len()).filter(is).collect();
    let row = |i: &usize| kept.iter().any(|c| lines[i][*c].has_digits());
    let mut rows: Vec<(usize, Vec<String>)> = Vec::new();
    for i in all.iter().copied().filter(row) {
        let cells: Vec<String> = kept.iter().map(|c| lines[&i][*c].text()).collect();
        let filled = |r: &[String]| r.iter().filter(|t| !t.is_empty()).count();
        // A sample may be printed in two lines: its N, and the blows under it.
        if let Some((at, before)) = rows.last_mut() {
            let part = y(i) - y(*at) <= PITCH && filled(&cells) * 2 <= filled(before);
            let in_it = |(own, over): (&String, &String)| own.is_empty() || !over.is_empty();
            if part && cells.iter().zip(before.iter()).all(in_it) {
                for (own, over) in cells.iter().zip(before.iter_mut()) {
                    // Of two readings of an instrument the first is taken.
                    let more = over.contains(char::is_alphabetic) || own.starts_with('(');
                    if !own.is_empty() && more {
                        over.push(' ');
                        over.push_str(own);
                    }
                }
                continue;
            }
        }
        rows.push((i, cells));
    }
    // Columns with something in them or over them, so that all logs of one form have the same;
    // and among them those with numbers.
    let bare = Table {
        page: page.number,
        number: 0,
        lines: Vec::new(),
        rows: Vec::new(),
        columns: kept.iter().map(|c| columns[*c]).collect(),
        head: log.head.clone(),
        heads: Vec::new(),
        first: log.first,
        last: log.last,
        beside: BTreeMap::new(),
    };
    let over = heads(page, &log.head, &bare);
    let has = |c: &usize| !over[*c].is_empty() || rows.iter().any(|(_, r)| !r[*c].is_empty());
    let filled: Vec<usize> = (0..kept.len()).filter(has).collect();
    let digits = |c: &usize| {
        rows.iter()
            .filter(|(_, r)| r[*c].contains(|c: char| c.is_ascii_digit()))
            .count()
    };
    let blows = |c: &usize| {
        let is = |t: &str| {
            let three = numbers_as_printed(&t.replace([',', '/'], "-")).len() > 2;
            three || t.contains("N=") || t.contains("N =")
        };
        rows.iter().filter(|(_, r)| is(&r[*c])).count() * 2 > digits(c).max(1)
    };
    // The numbers of the samples say nothing of the ground.
    let numbers = |c: &usize| {
        let all = rows
            .iter()
            .filter_map(|(_, r)| numbers_as_printed(&r[*c]).first().cloned());
        let all: Vec<f64> = all.filter_map(|n| number(&n, '.')).map(|n| n.v).collect();
        all.len() > 1 && all.windows(2).all(|w| (w[1] - w[0] - 1.0).abs() < 1e-9)
    };
    let of_numbers = filled
        .iter()
        .filter(|c| digits(c) > 1 && !numbers(c))
        .count();
    if rows.len() < 2 || !(of_numbers > 1 || filled.iter().any(blows)) {
        return None;
    }
    // Whether a column has the depths of the rows: most rows have one there, all of them near
    // where the scale has it, and something else besides.
    let near = scale.step.max(if scale.step < 1.0 { 1.0 } else { 0.0 }) * 0.6;
    let printed = |c: &usize| {
        let (own, rest): (Vec<_>, Vec<_>) = rows.iter().partition(|(_, r)| !r[*c].is_empty());
        let is = |(i, r): &&&(usize, Vec<String>)| {
            let of = numbers_as_printed(&r[*c]);
            let of = of.first().and_then(|n| number(n, '.'));
            of.is_some_and(|n| (n.v - scale.depth(y(*i))).abs() <= near)
        };
        let with = |o: &usize| {
            o != c && own.iter().filter(|(_, r)| !r[*o].is_empty()).count() * 2 > own.len()
        };
        let with: Vec<usize> = (0..kept.len()).filter(with).collect();
        // Rows that have the same and no depth.
        let without = rest
            .iter()
            .filter(|(_, r)| with.iter().any(|o| !r[*o].is_empty()))
            .count();
        let enough = own.len() > 1 && own.len() >= rest.len() && !with.is_empty();
        enough && without * 4 <= own.len() && own.iter().filter(is).count() * 5 >= own.len() * 4
    };
    let scaled = !filled.iter().any(printed);
    let mark = mark_in(&page.lines).unwrap_or('.');
    let depth = |i: usize| format!("{:.1}", scale.depth(y(i))).replace('.', &mark.to_string());
    let mut table = Table {
        lines: rows.iter().map(|(i, _)| *i).collect(),
        rows: rows
            .iter()
            .map(|(_, r)| filled.iter().map(|c| r[*c].clone()).collect())
            .collect(),
        columns: filled.iter().map(|c| columns[kept[*c]]).collect(),
        heads: filled.iter().map(|c| over[*c].clone()).collect(),
        ..bare
    };
    if scaled {
        let column = (scale.marks[0].from, scale.last().to);
        let place = table.columns.partition_point(|(a, _)| *a < column.0);
        let unit = log
            .unit
            .as_ref()
            .map(|u| format!("({u}) "))
            .unwrap_or_default();
        for (row, (i, _)) in table.rows.iter_mut().zip(&rows) {
            row.insert(place, depth(*i));
        }
        table.columns.insert(place, column);
        table.heads.insert(place, format!("{unit}{SCALE}"));
    }
    Some((table, scaled))
}

/// The strips of a log that are graphs: their heading has a scale of its own, numbers one after
/// another whose distances are those of their values (`0 20 40 60 80`).
fn axes(page: &Page, log: &Log) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    let near = |i: &usize| *i < log.first + 3;
    for i in log
        .head
        .iter()
        .copied()
        .chain((log.first..=log.last).filter(near))
    {
        let of = page.places[i]
            .words
            .iter()
            .filter(|w| w.turned == Turned::No);
        let of: Vec<(i32, f64)> = of
            .filter_map(|w| Some(((w.from + w.to) / 2, number(&w.text, '.')?.v)))
            .collect();
        let mut from = 0;
        while from + 3 < of.len() + 1 {
            let run = |to: usize| {
                let w = &of[from..=to];
                let (dx, dv) = (f64::from(w[1].0 - w[0].0), w[1].1 - w[0].1);
                let even = |p: &[(i32, f64)]| {
                    let (x, v) = (f64::from(p[1].0 - p[0].0), p[1].1 - p[0].1);
                    dv > 0.0 && (v - dv).abs() < dv * 0.02 && (x - dx).abs() < dx * 0.2
                };
                w.windows(2).all(even)
            };
            let to = (from + 1..of.len())
                .take_while(|to| run(*to))
                .last()
                .unwrap_or(from);
            if to >= from + 3 {
                let wide = (of[from + 1].0 - of[from].0) / 2;
                out.push((of[from].0 - wide, of[to].0 + wide));
            }
            from = to.max(from + 1);
        }
    }
    out
}

/// What stands over each column of a log. Its cells are those the lines between the columns
/// part its heading into: one of them may be over several.
fn heads(page: &Page, head: &[usize], table: &Table) -> Vec<String> {
    let edges = || table.columns.iter().flat_map(|(a, b)| [*a, *b]);
    let mut cells: Vec<Vec<Put>> = vec![Vec::new(); table.columns.len()];
    let mut parted = false;
    for i in head {
        let place = &page.places[*i];
        let stands = |at: &i32| {
            let mut near = page
                .rules
                .standing
                .iter()
                .filter(|r| (r.at - at).abs() <= 35);
            near.any(|r| r.from <= place.y && r.to >= place.y)
        };
        let mut bounds: Vec<i32> = edges().filter(stands).collect();
        bounds.sort_unstable();
        bounds.dedup();
        parted |= bounds.len() > 2;
        for w in &place.words {
            let middle = (w.from + w.to) / 2;
            let cell = bounds.windows(2).find(|b| (b[0]..=b[1]).contains(&middle));
            let Some(cell) = cell else {
                continue;
            };
            for (c, (a, b)) in table.columns.iter().enumerate() {
                if (cell[0]..=cell[1]).contains(&((a + b) / 2)) {
                    cells[c].push((Some(*i), w));
                }
            }
        }
    }
    match parted {
        true => cells.iter().map(|c| text_in(c)).collect(),
        false => table.over(&page.places),
    }
}

/// The layers of a log: the pieces of the column `at` between the lines drawn across it, or
/// where none are, between its gaps.
fn strata(
    page: &Page,
    scale: &Scale,
    at: (i32, i32),
    column: usize,
    lines: &BTreeMap<usize, Vec<Cell>>,
    (top, end): (i32, i32),
) -> Vec<Stratum> {
    let y = |i: usize| page.places[i].y;
    let own: Vec<usize> = lines
        .iter()
        .filter(|(_, l)| words_in(&l[column].text()) > 0)
        .map(|(i, _)| *i)
        .collect();
    let Some(first) = own.first().copied() else {
        return Vec::new();
    };
    let drawn = reaching(&page.rules.lying, at, 0.6);
    let mut borders: Vec<i32> = drawn
        .into_iter()
        .filter(|b| *b > y(first) && *b < end - 60)
        .collect();
    if borders.is_empty() {
        let gaps: Vec<i32> = own.windows(2).map(|w| y(w[1]) - y(w[0])).collect();
        let pitch = gaps.iter().copied().min().unwrap_or(0).max(90);
        let apart = |w: &&[usize]| y(w[1]) - y(w[0]) > pitch * 17 / 10;
        borders = own
            .windows(2)
            .filter(apart)
            .map(|w| y(w[1]) - pitch * 2 / 3)
            .collect();
    }
    let bottom = scale.at(scale.last().v).min(end);
    let from = [top].into_iter().chain(borders.iter().copied());
    let to = borders.iter().copied().chain([bottom]);
    let mut out: Vec<Stratum> = Vec::new();
    for (from, to) in from.zip(to) {
        let of: Vec<usize> = own
            .iter()
            .copied()
            .filter(|i| (from..to.max(from + 1)).contains(&y(*i)))
            .collect();
        let texts: Vec<String> = of.iter().map(|i| lines[i][column].text()).collect();
        let Some((name, line)) = soil_in(&texts) else {
            continue;
        };
        let (top, bottom) = (
            border(page, scale, lines, from),
            border(page, scale, lines, to),
        );
        if bottom > top {
            out.push(Stratum {
                top,
                bottom,
                name,
                line: of[line],
            });
        }
    }
    out
}

/// The depth of a border between two layers: as it is printed beside it, or by the scale.
fn border(page: &Page, scale: &Scale, lines: &BTreeMap<usize, Vec<Cell>>, y: i32) -> f64 {
    let by_scale = scale.depth(y);
    // Where the scale begins there is nothing over the layer.
    if by_scale < scale.step * 0.3 && by_scale < 0.5 {
        return 0.0;
    }
    let near = lines
        .keys()
        .filter(|i| (page.places[**i].y - y).abs() <= 130);
    let words = near.flat_map(|i| {
        page.places[*i]
            .words
            .iter()
            .filter(|w| w.turned == Turned::No)
    });
    let depths = words
        .filter_map(|w| number(&w.text, '.'))
        .filter(|n| n.decimals > 0);
    let away = |v: f64| (v - by_scale).abs();
    let printed = depths
        .map(|n| n.v)
        .filter(|v| away(*v) <= 0.04 * scale.step.max(5.0));
    let printed = printed.min_by(|a, b| away(*a).total_cmp(&away(*b)));
    printed.unwrap_or((by_scale * 10.0).round() / 10.0)
}

/// What the lines of a description call the soil, and which of them does.
fn soil_in(lines: &[String]) -> Option<(String, usize)> {
    let whole = lines.join(" ");
    let signs = [',', ';', ':', '.', '\u{ff0c}', '\u{3002}'];
    // `(SM) SILTY SAND`
    let plain = |t: &str| {
        let t = t.trim();
        let after = t
            .strip_prefix('(')
            .and_then(|r| r.split_once(')'))
            .map(|(_, r)| r.trim());
        after.filter(|r| !r.is_empty()).unwrap_or(t).to_string()
    };
    let parts = whole.split(signs).map(plain).filter(|p| !p.is_empty());
    let name = parts.into_iter().find(|p| soil_of(p).is_some())?;
    let first = name.split_whitespace().next()?.to_string();
    let line = lines.iter().position(|l| l.contains(&first)).unwrap_or(0);
    // As many of its words as a name has room for, the last ones: they name the soil.
    let mut words: Vec<&str> = name.split_whitespace().collect();
    while words.len() > 1 && words.join(" ").chars().count() > 60 {
        let without_first = words[1..].join(" ");
        if soil_of(&without_first) != soil_of(&name) {
            words.pop();
        } else {
            words.remove(0);
        }
    }
    Some((words.join(" "), line))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log_in(art: &str) -> Option<Log> {
        log(&Page::drawn(1, art))
    }

    /// A sheet with a scale of feet in it: nothing says at what depth a sample is but its place.
    /// The number of a sample under its kind is of the same sample; the numbers of the scale are
    /// no samples, and a graph beside them is none either.
    const SHEET: &str = "
 BORING NUMBER SB-1
 GROUND ELEVATION 812.0 ft
 +------+-------------------------------+---------+---------+------------------+
 |DEPTH | MATERIAL DESCRIPTION          | SAMPLE  | BLOWS   | 0   20   40   60 |
 | (ft) |                               |  TYPE   |         |                  |
 +------+-------------------------------+---------+---------+------------------+
 | 0    | FILL, silty sand, dark brown  |         |         |                  |
 |      |                               |  SS 1   |  4-3-3  |      x 25        |
 |      |                               |         |   (6)   |                  |
 |      |                               |         |         |                  |
 | 5    |                               |         |         |                  |
 |      |-------------------------------|         |         |                  |
 |      | (CL) SANDY LEAN CLAY, trace   |  SS 2   |  3-4-5  |   x 12           |
 |      | gravel, gray, stiff           |         |   (9)   |                  |
 | 10   |                               |         |         |                  |
 |      |                               |         |         |                  |
 |      |                               |  SS 3   |  4-6-7  |          x 44    |
 |      |                               |         |  (13)   |                  |
 | 15   |                               |         |         |                  |
 |      |                               |         |         |                  |
 |      |                               |         |         |                  |
 |      | Boring terminated at 20 feet  |         |         |                  |
 | 20   |                               |         |         |                  |
 +------+-------------------------------+---------+---------+------------------+";

    #[test]
    fn a_depth_is_read_off_the_scale() {
        let log = log_in(SHEET).unwrap();
        assert_eq!(log.borehole.as_deref(), Some("SB-1"));
        assert_eq!(log.unit.as_deref(), Some("ft"));
        assert!(log.scaled);
        let t = log.table.as_ref().unwrap();
        let at = t.heads.iter().position(|h| h.contains(SCALE)).unwrap();
        assert_eq!(t.heads[at], format!("(ft) {SCALE}"));
        let column = |name: &str| t.heads.iter().position(|h| h.contains(name)).unwrap();
        let rows: Vec<[&str; 3]> = t
            .rows
            .iter()
            .map(|r| [&r[at][..], &r[column("SAMPLE")], &r[column("BLOWS")]])
            .collect();
        let want = [
            ["1.2", "SS 1", "4-3-3 (6)"],
            ["7.5", "SS 2", "3-4-5 (9)"],
            ["12.5", "SS 3", "4-6-7 (13)"],
        ];
        assert_eq!(rows, want);
        // The graph is no column of the table.
        assert_eq!(t.columns.len(), 3, "{:?}", t.heads);
        let strata: Vec<(f64, f64, &str)> = log
            .strata
            .iter()
            .map(|s| (s.top, s.bottom, &s.name[..]))
            .collect();
        assert_eq!(strata[0], (0.0, 6.3, "FILL"));
        assert_eq!((strata[1].0, strata[1].2), (6.3, "SANDY LEAN CLAY"));
        // What it says in words besides is left for who reads the text.
        let left: Vec<&String> = log.besides.values().collect();
        assert_eq!(left, ["Boring terminated at 20 feet"]);
    }

    /// Where the depths of the samples are printed they are taken, and no column is made of the
    /// scale; the borders of the layers are the printed ones.
    #[test]
    fn a_printed_depth_goes_before_the_scale() {
        let art = "
 Borehole No. BH01   Level 100.00 m
 +-------------+--------+------------------+-------+---------------------------+------+
 |  Depth (m)  | Type   | Results          | Depth | Stratum Description       |      |
 +-------------+--------+------------------+-------+---------------------------+------+
 |             |        |                  | 0.45  | MADE GROUND: brown soil   |      |
 |             |        |                  |       |---------------------------|      |
 |             |        |                  |       |                           |      |
 | 1.00 - 1.45 | SPT(S) | N=9 (1,2/2,2,2,3)|       | Firm brown sandy CLAY     | 1    |
 |             |        |                  |       |                           |      |
 |             |        |                  |       |                           |      |
 |             |        |                  |       |                           |      |
 | 2.00 - 2.45 | SPT(S) | N=14(2,3/3,3,4,4)|       |                           | 2    |
 |             |        |                  | 2.35  |                           |      |
 |             |        |                  |       |---------------------------|      |
 |             |        |                  |       | Stiff grey fissured CLAY  |      |
 | 3.00 - 3.45 | U      | 40 blows         |       |                           | 3    |
 |             |        |                  |       |                           |      |
 |             |        |                  |       |                           |      |
 |             |        |                  |       |                           |      |
 | 4.00 - 4.45 | SPT(S) | N=24(4,5/5,6,6,7)|       |                           | 4    |
 |             |        |                  |       |                           |      |
 |             |        |                  | 4.45  |                           |      |
 +-------------+--------+------------------+-------+---------------------------+------+";
        let log = log_in(art).unwrap();
        assert_eq!((log.borehole.as_deref(), log.scaled), (Some("BH01"), false));
        let t = log.table.as_ref().unwrap();
        assert!(!t.heads.iter().any(|h| h.contains(SCALE)), "{:?}", t.heads);
        let first: Vec<&str> = t.rows.iter().map(|r| &r[0][..]).collect();
        let printed = ["1.00 - 1.45", "2.00 - 2.45", "3.00 - 3.45", "4.00 - 4.45"];
        assert!(printed.iter().all(|p| first.contains(p)), "{first:?}");
        let borders: Vec<(f64, f64)> = log.strata.iter().map(|s| (s.top, s.bottom)).collect();
        assert_eq!(borders[..2], [(0.0, 0.45), (0.45, 2.35)]);
    }

    /// Numbers in the rows of a table are no scale, and a page that says neither what borehole it
    /// is of nor in what unit is no log.
    #[test]
    fn a_table_is_no_log() {
        let art = "
 Depth (m)      N      w
 1.00           9   18.2
 2.00          11   17.5
 3.00          16   16.9
 4.00          21   15.2
 5.00          27   14.8
 6.00          33   13.0
 7.00          41   12.6
 8.00          45   12.1
 9.00          48   11.7
 10.00         50   11.2
 11.00         50   10.9";
        assert_eq!(log_in(art), None);
        let nameless = SHEET
            .replace("BORING NUMBER SB-1", "Sheet")
            .replace("ft", "  ");
        assert_eq!(log_in(&nameless), None);
        assert_eq!(log_in(""), None);
    }

    #[test]
    fn a_description_begins_with_its_soil_or_has_it_further_on() {
        let soil = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            soil_in(&lines)
        };
        let is = |name: &str, line: usize| Some((name.to_string(), line));
        assert_eq!(
            soil(&["(SM) SILTY SAND, fine,", "brown"]),
            is("SILTY SAND", 0)
        );
        assert_eq!(
            soil(&["Grey, wet, dense", "fine SAND."]),
            is("dense fine SAND", 0)
        );
        assert_eq!(soil(&["Boring terminated at 20 feet"]), None);
        // A long one keeps the words that name the soil.
        let long = "Firm becoming stiff brown mottled orange and grey slightly sandy silty CLAY";
        let (name, _) = soil(&[long]).unwrap();
        assert!(
            name.chars().count() <= 60 && name.ends_with("silty CLAY"),
            "{name}"
        );
    }
}
