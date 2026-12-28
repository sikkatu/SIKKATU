// SPDX-License-Identifier: AGPL-3.0-or-later
//! The values of a table, taken from its cells as a reading says ([`crate::sheet::Reading`]): every
//! number is the one the page prints, with the document, the page, the table and its line.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value as Json};
use sikkatu_brief::grids::Grid;
use sikkatu_brief::pdf::Page;
use sikkatu_model::lang::current;

use crate::kinds::{Field, Part, Quantity, Type};
use crate::printed::{
    self, as_json, clean, ends, in_thousands, in_unit, is_absent, is_model, is_named, measured,
    numbers, sizes, span, unit_in, Found,
};
use crate::sheet::{is_value, table_number, By, Reading, Sheet};

/// The longest quote, letters.
pub const QUOTE_MAX: usize = 120;
/// The longest value that is words.
pub const WORDS_MAX: usize = 200;

/// A value of a record and where it is from.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub v: Json,
    /// `d1:23:2-1.1`: the document, the page of its file, the table.
    pub src: String,
    /// The line it stands in.
    pub q: String,
    /// The note it is given with.
    pub when: Option<String>,
    /// Other places that say the same.
    pub also: Vec<String>,
}

/// A record: its fields by their names, the ends of a range and the sides of a body as
/// `water_c.min`, `size_mm.h`.
pub type Record = BTreeMap<String, Value>;

/// What is wrong with a printed value of a record.
#[derive(Clone, Debug, PartialEq)]
pub struct Remark {
    pub code: &'static str,
    pub field: String,
    pub value: Value,
}

/// It cannot be what its name says: a slip, or another unit.
pub const RANGE: &str = "vendor-range";
/// Nothing tells its unit.
pub const UNIT: &str = "vendor-unit";
/// The order of the three sides is not told.
pub const ORDER: &str = "vendor-order";
/// Between the numbers of a table there is one the program cannot read.
pub const HOLE: &str = "vendor-hole";
/// In no unit can it be what its name says: it is of something else, and nobody is asked about it.
const OTHER: &str = "vendor-other";

/// The records a table gives, each with what is wrong in it.
pub type Taken = Vec<(Record, Vec<Remark>)>;

/// A table on its page of a document.
pub struct Place<'a> {
    pub doc: &'a str,
    pub page: &'a Page,
    pub grid: &'a Grid,
    /// The decimal mark of the document.
    pub mark: char,
    /// What its cover says: of which kind all of its units are, say.
    pub about: &'a str,
}

/// `text` no longer than `max` letters.
pub fn cut(text: &str, max: usize) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match t.char_indices().nth(max) {
        Some(_) => t.chars().take(max - 1).chain(['\u{2026}']).collect(),
        None => t,
    }
}

/// How a table is called on its page: the number in its title, else which of them it is.
pub(crate) fn called(grid: &Grid) -> String {
    table_number(&grid.title).unwrap_or_else(|| format!("#{}", grid.number))
}

impl Place<'_> {
    /// Where its values are from.
    pub fn src(&self) -> String {
        format!("{}:{}:{}", self.doc, self.page.number, called(self.grid))
    }

    /// The note the raised number at the end of `name` sends to.
    fn note(&self, name: &str) -> Option<String> {
        let digit = |c: char| {
            let all = "\u{2070}\u{b9}\u{b2}\u{b3}\u{2074}\u{2075}\u{2076}\u{2077}\u{2078}\u{2079}";
            all.chars().position(|r| r == c)
        };
        let mut before = ' ';
        for c in name.chars() {
            let raised = digit(c).filter(|_| !"m\u{43c}".contains(before));
            if let Some(n) = raised {
                let own = |i: &&usize| {
                    let line = &self.page.lines[**i];
                    [format!("{n}."), format!("{n})"), format!("{n} ")]
                        .iter()
                        .any(|b| line.starts_with(b.as_str()))
                };
                let line = self.grid.notes.iter().find(own)?;
                let text = &self.page.lines[*line];
                let text =
                    text.trim_start_matches(|c: char| c.is_ascii_digit() || ".) ".contains(c));
                return Some(cut(text, 160));
            }
            before = c;
        }
        None
    }
}

/// One value of a field: which part of it (`min`, `h`; none for all of it), and what it is.
struct One {
    sub: Option<String>,
    v: Json,
    remark: Option<&'static str>,
}

/// Whether a cell sums up several things: `232\u{d7}2`, `990\u{d7}1635\u{d7}790+1340\u{d7}1635\u{d7}825`. No number of
/// it is one of them all.
fn is_sum(f: &Field, text: &str) -> bool {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit() || ")".contains(c));
    let plus = text
        .match_indices('+')
        .any(|(i, _)| digit(text[..i].trim_end().chars().next_back()));
    let crossed =
        text.contains(['\u{d7}', '*']) && !["mm", "m"].contains(&f.of.as_deref().unwrap_or(""));
    [Type::Number, Type::Count, Type::Sizes].contains(&f.kind)
        && (plus || crossed && f.kind != Type::Sizes)
}

/// Reads the text of a cell as the field `f`. `name` is of its row or column, `table` what else
/// may tell its unit. An empty answer is a cell without a value.
fn read(
    f: &Field,
    cell: &str,
    name: &str,
    table: &str,
    nth: Option<usize>,
    mark: char,
) -> Vec<One> {
    let text = clean(cell);
    if (is_absent(&text) && f.kind != Type::Label) || is_sum(f, &text) {
        return Vec::new();
    }
    let whole = |v: Json| {
        vec![One {
            sub: None,
            v,
            remark: None,
        }]
    };
    let q = f.quantity();
    let told = q.and_then(|q| unit_in(q, name).or_else(|| unit_in(q, table)));
    let bare = std::cell::Cell::new(false);
    let beyond = std::cell::Cell::new(false);
    let other = std::cell::Cell::new(false);
    let one = |of: &str, n: &Found| -> Option<f64> {
        let v = match q {
            None => n.v,
            Some(q) => {
                let m = measured(q, of, n, told)?;
                bare.set(bare.get() || m.bare);
                // `1500` in a column of metres that says no unit is of millimetres.
                let small = || {
                    let fits = |v: &f64| f.takes(*v);
                    in_thousands(q, n.v).find(fits)
                };
                match m.bare && !f.takes(m.v) {
                    true => small().unwrap_or(m.v),
                    false => m.v,
                }
            }
        };
        if !f.takes(v) {
            let fits = |q: &Quantity| q.factors().any(|u| f.takes(in_unit(q, n.v, u)));
            beyond.set(true);
            other.set(other.get() || !q.is_some_and(fits));
        }
        Some(v)
    };
    let nth = nth.or(f.nth).unwrap_or(1);
    let plain = |of: &str| -> Option<f64> {
        let all = numbers(of, mark);
        one(of, all.get(nth.max(1) - 1)?)
    };
    let mut out = match f.kind {
        Type::Model => {
            // `L+M: FQZHW-03SB1` has the name of one among other words.
            let inside = || text.split([' ', ',', ':', ';']).find(|w| is_model(w));
            let name = if is_model(&text) {
                Some(&text[..])
            } else {
                inside()
            };
            name.map(|n| whole(json!(n))).unwrap_or_default()
        }
        Type::Text => whole(json!(cut(&text, WORDS_MAX))),
        Type::Number | Type::Plain => plain(&text).map(|v| whole(as_json(v))).unwrap_or_default(),
        Type::Count => {
            let v = plain(&text).filter(|v| v.fract() == 0.0);
            v.map(|v| whole(as_json(v))).unwrap_or_default()
        }
        Type::Label => {
            // The number that has its unit, whatever others stand before it.
            let all = numbers(&text, mark);
            let own = q.and_then(|q| {
                all.iter()
                    .find(|n| printed::has_unit(q, &text, n).is_some())
            });
            let v = own.and_then(|n| one(&text, n));
            v.map(|v| whole(as_json(v))).unwrap_or_default()
        }
        Type::Wall => {
            let all = numbers(&text, mark);
            let crossed = text.contains(['x', '\u{d7}', '\u{445}', 'X']) && all.len() > 1;
            let v = all.get(usize::from(crossed)).and_then(|n| one(&text, n));
            v.map(|v| whole(as_json(v))).unwrap_or_default()
        }
        Type::List => {
            let all = numbers(&text, mark);
            let all: Vec<f64> = all.iter().filter_map(|n| one(&text, n)).collect();
            match all.is_empty() {
                true => Vec::new(),
                false => whole(Json::Array(all.into_iter().map(as_json).collect())),
            }
        }
        Type::Range => {
            let e = ends(&text, name, mark, |n| one(&text, n)).unwrap_or_default();
            let of = [("min", e.min), ("nom", e.nom), ("max", e.max)];
            let part = |(sub, v): (&str, Option<f64>)| {
                Some(One {
                    sub: Some(sub.to_string()),
                    v: as_json(v?),
                    remark: None,
                })
            };
            of.into_iter().filter_map(part).collect()
        }
        Type::Ranges => {
            let v = printed::ranges(&text, mark, |n| one(&text, n));
            v.map(whole).unwrap_or_default()
        }
        Type::Span => span(&text, mark, |n| one(&text, n))
            .map(whole)
            .unwrap_or_default(),
        Type::Slope => {
            let v = printed::slope(&text, mark);
            beyond.set(v.is_some_and(|v| !f.takes(v)));
            v.map(|v| whole(as_json(v))).unwrap_or_default()
        }
        Type::Choice => {
            let one = crate::words::choice(f, &text);
            one.map(|n| whole(json!(n))).unwrap_or_default()
        }
        Type::Modules => {
            let all: Vec<f64> = numbers(&text, mark)
                .iter()
                .filter_map(|n| one(&text, n))
                .collect();
            match all.is_empty() {
                true => Vec::new(),
                false => whole(Json::Array(all.into_iter().map(as_json).collect())),
            }
        }
        Type::Sizes => match printed::side_of(name) {
            Some(side) if numbers(&text, mark).len() < 3 => {
                let one = plain(&text).map(|v| One {
                    sub: Some(side.to_string()),
                    v: as_json(v),
                    remark: None,
                });
                one.into_iter().collect()
            }
            _ => match sizes(&text, name, mark, |n| one(&text, n)) {
                Some((all, sure)) => all
                    .into_iter()
                    .map(|(side, v)| One {
                        sub: Some(side.to_string()),
                        v: as_json(v),
                        remark: (!sure).then_some(ORDER),
                    })
                    .collect(),
                None => Vec::new(),
            },
        },
        Type::Axis | Type::Group | Type::Air | Type::Cells | Type::Points => Vec::new(),
    };
    let wrong = [(&other, OTHER), (&beyond, RANGE), (&bare, UNIT)];
    if let Some((_, code)) = wrong.into_iter().find(|(is, _)| is.get()) {
        out.iter_mut().for_each(|o| o.remark = Some(code));
    }
    out
}

/// Why what a person writes is no value of a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unfit {
    /// There is no such value in it.
    Unread,
    /// None is so small or so large.
    Beyond([f64; 2]),
}

/// `text` with the thousands of its numbers together: `10 500` is one number.
fn together(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let digit = |i: usize| all.get(i).is_some_and(char::is_ascii_digit);
    let mut out = String::new();
    // How many digits stand before a sign without a break.
    let mut run = 0;
    for (i, c) in all.iter().enumerate() {
        let parts = c.is_whitespace() && (1..=3).contains(&run);
        if parts && (1..=3).all(|k| digit(i + k)) && !digit(i + 4) {
            run = 0;
            continue;
        }
        run = if c.is_ascii_digit() { run + 1 } else { 0 };
        out.push(*c);
    }
    out
}

/// What a person writes as the field `f`, or as its end or side `sub`, read as a cell of a table
/// is; a bare number is in the unit of the field. The ends of a range written as one, `5 \u{2026} 60`,
/// are two values.
pub fn typed(
    f: &Field,
    sub: Option<&str>,
    text: &str,
) -> Result<Vec<(Option<String>, Json)>, Unfit> {
    let comma = current().decimal_comma() && text.contains(',');
    let mark = if comma { ',' } else { '.' };
    let text = &together(text);
    let single = [
        Type::Number,
        Type::Plain,
        Type::Label,
        Type::Group,
        Type::Wall,
    ];
    if sub.is_some() || single.contains(&f.kind) {
        let text = clean(text);
        // The figure of `m3/h` is no number.
        let own = |n: &Found| !text[..n.from].ends_with(char::is_alphabetic);
        let all: Vec<Found> = numbers(&text, mark).into_iter().filter(own).collect();
        let [n] = &all[..] else {
            return Err(Unfit::Unread);
        };
        let v = match f.quantity() {
            None => n.v,
            Some(q) => measured(q, &text, n, None).ok_or(Unfit::Unread)?.v,
        };
        return match f.takes(v) {
            true => Ok(vec![(sub.map(str::to_string), as_json(v))]),
            false => Err(Unfit::Beyond(f.range.unwrap_or_default())),
        };
    }
    let all = read(f, text, "", "", None, mark);
    let beyond = |o: &One| [Some(RANGE), Some(OTHER)].contains(&o.remark);
    match all.iter().any(beyond) {
        _ if all.is_empty() => Err(Unfit::Unread),
        true => Err(Unfit::Beyond(f.range.unwrap_or_default())),
        false => Ok(all.into_iter().map(|o| (o.sub, o.v)).collect()),
    }
}

/// The name of a record among those of its part: `MV6-R252WV2RN1`, `main,168..224`, `8,130`.
pub fn key_of(part: &Part, record: &Record) -> String {
    let one = |k: &str| record.get(k).map(|v| name_of(&v.v));
    part.ident().filter_map(one).collect::<Vec<_>>().join(",")
}

/// A value as a part of a name: `8`, `168..224`, `..56`.
fn name_of(v: &Json) -> String {
    let Some(span) = v.as_object() else {
        return as_text(v);
    };
    let end = |names: &[&str]| {
        let v = names.iter().find_map(|n| span.get(*n));
        v.map(as_text).unwrap_or_default()
    };
    format!("{}..{}", end(&["from", "above"]), end(&["to", "below"]))
}

/// Takes the records a reading finds in a table.
pub fn take(part: &Part, reading: &Reading, at: &Place) -> Taken {
    match reading.by {
        By::Matrix => crate::matrix::take(part, reading, at),
        By::Columns | By::Rows => cells(part, reading, at),
    }
}

fn cells(part: &Part, reading: &Reading, at: &Place) -> Taken {
    let grid = at.grid;
    let columns = reading.by == By::Columns;
    let sheet = match columns {
        true => Sheet::of(grid),
        false => Sheet::of_rows(grid),
    };
    let title = clean(&grid.title);
    let src = at.src();
    // The columns of the values, or the rows under the heading.
    let last = if columns { grid.columns } else { grid.rows };
    let first = if columns { sheet.left } else { sheet.top };
    let mut out = Taken::default();
    // A column of formulas or of remarks beside the values is no record.
    let of_values = |c: usize| {
        let wordy = [Type::Text, Type::Choice, Type::Model];
        let own = reading.picks.iter().filter(|p| {
            let f = part.fields.get(p.field.split('.').next().unwrap_or(""));
            f.is_some_and(|f| !wordy.contains(&f.kind))
        });
        let cells = own.map(|p| grid.text(p.line, c)).filter(|t| !t.is_empty());
        let all: Vec<bool> = cells.map(is_value).collect();
        all.iter().filter(|v| **v).count() * 2 >= all.len()
    };
    for i in first..last {
        if columns && !of_values(i) {
            continue;
        }
        let mut record = Record::new();
        let mut remarks: Vec<Remark> = Vec::new();
        let mut seen: BTreeSet<(&str, usize, usize)> = BTreeSet::new();
        for p in &reading.picks {
            let (name, sub) = match p.field.split_once('.') {
                Some((n, s)) => (n, Some(s)),
                None => (&p.field[..], None),
            };
            let Some(f) = part.fields.get(name) else {
                continue;
            };
            let (r, c) = if columns { (p.line, i) } else { (i, p.line) };
            let label = if columns {
                sheet.row_name(p.line)
            } else {
                sheet.column_name(p.line)
            };
            let Some(cell) = grid.at(r, c) else {
                continue;
            };
            if columns && cell.columns.1 < sheet.left {
                continue;
            }
            // One cell can be under the heads of several columns.
            let new = seen.insert((name, cell.rows.0, cell.columns.0));
            // The name of the value, whose it is, the value.
            let quote = match columns || c == 0 {
                true => format!("{} | {}", clean(&label), clean(&cell.text)),
                false => format!(
                    "{} | {} | {}",
                    clean(&label),
                    clean(grid.text(r, 0)),
                    clean(&cell.text)
                ),
            };
            if f.kind == Type::Modules && !cell.text.contains(|c: char| c.is_ascii_digit()) {
                // Marks under the heads of several columns.
                if let Some(v) = marks(&sheet, at.mark, r, p.line) {
                    let v = value(v, &src, &quote, None);
                    record.insert(name.to_string(), v);
                }
                continue;
            }
            // The cell of a column that is of something else.
            if part.named() == Some(name) && !is_named(&clean(&cell.text)) {
                continue;
            }
            for one in read(f, &cell.text, &label, &title, p.nth, at.mark) {
                let field = match one.sub.as_deref().or(sub) {
                    // The model may know which end it is where the words do not tell.
                    Some(s) => format!(
                        "{name}.{}",
                        if one.sub.as_deref() == Some("nom") {
                            sub.unwrap_or(s)
                        } else {
                            s
                        }
                    ),
                    None => name.to_string(),
                };
                let v = value(
                    one.v,
                    &src,
                    &quote,
                    at.note(&label).or_else(|| at.note(&cell.text)),
                );
                let has = match one.remark {
                    None => record.get_mut(&field),
                    Some(code) => {
                        let same = |r: &&mut Remark| r.code == code && r.field == field;
                        remarks.iter_mut().find(same).map(|r| &mut r.value)
                    }
                };
                match (has, one.remark) {
                    // A number for every speed of a fan, each in a column of its own.
                    (Some(all), _) if f.kind == Type::List => {
                        if new {
                            all.q = quoted(&format!("{} | {}", all.q, clean(&cell.text)));
                            if let (Some(a), Json::Array(more)) = (all.v.as_array_mut(), v.v) {
                                a.extend(more);
                            }
                        }
                    }
                    (Some(_), None) => {}
                    (_, Some(code)) => remarks.push(Remark {
                        code,
                        field,
                        value: v,
                    }),
                    (None, None) => {
                        record.insert(field, v);
                    }
                }
            }
        }
        for (name, text) in &reading.all {
            let known = part.fields.get(name).is_some() && !record.contains_key(name);
            if known {
                let v = value(constant(text), &src, &title, None);
                record.insert(name.clone(), v);
            }
        }
        // Of a sheet whose rows are records, a row without its own name is something else.
        let label = part.fields.iter().find(|(_, f)| f.kind == Type::Label);
        if label.is_some_and(|(n, _)| !record.contains_key(n)) {
            continue;
        }
        // A row that is for something its part has not, a system smaller than the least, is of
        // another table.
        let beyond = |r: &Remark| [RANGE, OTHER].contains(&r.code);
        if remarks
            .iter()
            .any(|r| beyond(r) && part.ident().any(|i| i == r.field))
        {
            continue;
        }
        remarks.retain(|r| r.code != OTHER);
        // What has a unit nobody tells is taken all the same, and said.
        for r in remarks.iter().filter(|r| r.code != RANGE) {
            let v = || r.value.clone();
            record.entry(r.field.clone()).or_insert_with(v);
        }
        let own = |name: &String| !reading.all.iter().any(|(n, _)| n == name);
        // A system of several units is no unit.
        let of_others = part
            .fields
            .iter()
            .any(|(n, f)| f.drop && record.contains_key(n));
        if record.keys().any(own) && !of_others {
            out.push((record, remarks));
        }
    }
    out
}

/// A value as a word of a title is written: `330`, whether the file has 330 or 330.0.
pub fn as_text(v: &Json) -> String {
    match v.as_f64() {
        Some(n) => as_json(n).to_string(),
        None => v.as_str().map_or_else(|| v.to_string(), str::to_string),
    }
}

/// A word of a title as a value: a number where it is one.
fn constant(text: &str) -> Json {
    text.parse::<f64>().map_or_else(|_| json!(text), as_json)
}

/// A quote of no more letters than there is room for: what is said last, the value itself, stays,
/// and the names before it are cut short.
fn quoted(quote: &str) -> String {
    let whole = cut(quote, usize::MAX);
    match whole.rsplit_once(" | ") {
        Some((names, text)) if whole.chars().count() > QUOTE_MAX => {
            match (QUOTE_MAX - 3).checked_sub(text.chars().count()) {
                Some(left) if left > 20 => format!("{} | {text}", cut(names, left)),
                _ => cut(&whole, QUOTE_MAX),
            }
        }
        _ => cut(&whole, QUOTE_MAX),
    }
}

pub(crate) fn value(v: Json, src: &str, quote: &str, when: Option<String>) -> Value {
    Value {
        v,
        src: src.to_string(),
        q: quoted(quote),
        when,
        also: Vec::new(),
    }
}

/// What a row marks under the columns that have the same head as `c`: `10, 12` for a dot under
/// 10 and another under 12.
fn marks(sheet: &Sheet, mark: char, r: usize, c: usize) -> Option<Json> {
    let grid = sheet.grid;
    let head = grid.at(0, c)?;
    let mut out = Vec::new();
    for c in head.columns.0..=head.columns.1 {
        let n = grid
            .text(r, c)
            .chars()
            .filter(|c| "\u{25cf}\u{2022}\u{25cb}\u{2b24}xX\u{d7}".contains(*c))
            .count();
        let own = numbers(grid.text(sheet.top - 1, c), mark)
            .first()
            .map(|n| n.v);
        out.extend(std::iter::repeat_n(own, n).flatten());
    }
    (!out.is_empty()).then(|| Json::Array(out.into_iter().map(as_json).collect()))
}

/// The one model a document is about, when its cover or its headings name one.
pub fn model_of(lines: &[String]) -> Option<String> {
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for line in lines {
        // A cover may part a name: `SMK -D140HHN1-3`.
        let joined = line.replace(" -", "-").replace("- ", "-");
        for w in joined.split(|c: char| c.is_whitespace() || ",;:()/".contains(c)) {
            let long = w.chars().count() > 6;
            if long && is_model(w) && !w.contains("..") {
                *count
                    .entry(w.trim_matches(['.', '-']).to_string())
                    .or_default() += 1;
            }
        }
    }
    let best = count.iter().max_by_key(|(_, n)| **n)?;
    let alone = count.values().filter(|n| *n == best.1).count() == 1;
    alone.then(|| best.0.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::Kind;
    use sikkatu_model::lang::{with, Lang};

    #[test]
    fn what_a_person_writes_is_read_as_the_field() {
        let field = |kind: Kind, part: &str, name: &str| {
            kind.spec()
                .parts
                .get(part)
                .unwrap()
                .fields
                .get(name)
                .unwrap()
        };
        let unit = |name: &str| field(Kind::VrfOutdoor, "items", name);
        let one = |v: Json| Ok(vec![(None, v)]);
        with(Lang::Ru, || {
            assert_eq!(typed(unit("gas_low_mm"), None, " 9,53 "), one(json!(9.53)));
            assert_eq!(
                typed(unit("gas_low_mm"), None, "9.53 \u{43c}\u{43c}"),
                one(json!(9.53))
            );
            // The unit that is written counts, and a figure in it is no number.
            assert_eq!(
                typed(unit("airflow_m3h"), None, "10 500 m3/h"),
                one(json!(10500))
            );
            assert_eq!(typed(unit("cooling_kw"), None, "22400 W"), one(json!(22.4)));
            for odd in ["", "many", "10 12"] {
                assert_eq!(
                    typed(unit("cooling_kw"), None, odd),
                    Err(Unfit::Unread),
                    "{odd}"
                );
            }
            assert!(matches!(
                typed(unit("cooling_kw"), None, "10500000"),
                Err(Unfit::Beyond(_))
            ));
            assert_eq!(
                typed(unit("refrigerant"), None, "R410A"),
                one(json!("R410A"))
            );
            // The ends of a range are two values, an end by itself is one.
            let water = field(Kind::VrfHydro, "items", "water_c");
            let ends = vec![
                (Some("min".to_string()), json!(25)),
                (Some("max".to_string()), json!(80)),
            ];
            assert_eq!(typed(water, None, "25 ~ 80"), Ok(ends));
            assert_eq!(
                typed(water, Some("max"), "80 \u{b0}C"),
                Ok(vec![(Some("max".to_string()), json!(80))])
            );
        });
        with(Lang::En, || {
            assert_eq!(
                typed(unit("airflow_m3h"), None, "10,500"),
                one(json!(10500))
            )
        });
    }

    #[test]
    fn a_number_no_unit_explains_is_of_something_else() {
        let tank = Kind::Tank.spec().parts.get("items").unwrap();
        let of = |field: &str, cell: &str, name: &str| {
            let all = read(tank.fields.get(field).unwrap(), cell, name, "", None, '.');
            let [one] = &all[..] else {
                panic!("one value");
            };
            (one.v.clone(), one.remark)
        };
        // The number of an order beside the greatest temperature.
        let max = "Max. temperature, \u{b0}C";
        assert_eq!(of("max_c", "206187", max), (json!(206187), Some(OTHER)));
        // Of millibars, say, that could be one.
        let drop = "Pressure drop, bar";
        assert_eq!(of("coil_drop_bar", "153", drop), (json!(153), Some(RANGE)));
        let drop = "Pressure drop, hPa";
        assert_eq!(of("coil_drop_bar", "153", drop), (json!(0.153), None));
    }

    #[test]
    fn a_long_quote_keeps_the_value_it_ends_with() {
        let names = "Piping between the farthest indoor unit and the outdoor unit, actual length, "
            .repeat(3);
        let q = quoted(&format!("{names} | \u{2264} 135 m"));
        assert!(
            q.chars().count() <= QUOTE_MAX && q.ends_with("\u{2026} | \u{2264} 135 m"),
            "{q}"
        );
        assert_eq!(quoted("Capacity  kW | 22.4"), "Capacity kW | 22.4");
        assert!(quoted(&names).ends_with('\u{2026}'));
    }
}
