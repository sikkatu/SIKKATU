// SPDX-License-Identifier: AGPL-3.0-or-later
//! The reading of the program itself: what a row or a column is, by the words of the data. It knows
//! the words makers usually print; what it does not know the language model tells
//! ([`crate::ask`]). Where both say the same, two readers who know nothing of one another have
//! read it.

use std::collections::BTreeMap;

use serde_json::Value as Json;
use sikkatu_brief::pdf::Page;

use crate::kinds::{find, Field, Part, Type};
use crate::matrix::titled;
use crate::printed::{clean, has_unit, is_absent, is_model, numbers, side_of, unit_in};
use crate::sheet::{is_value, By, Pick, Reading, Sheet};
use crate::take::{value, Place, Value};

/// Tables of examples: their numbers are those of a house nobody has.
const EXAMPLES: [&str; 10] = [
    "extract from",
    "example",
    "calculated by",
    "selected indoor",
    "required heat load",
    "sum of indoor unit",
    "\u{43f}\u{440}\u{438}\u{43c}\u{435}\u{440}",
    "\u{432}\u{44b}\u{434}\u{435}\u{440}\u{436}\u{43a}\u{430}",
    "\u{793a}\u{4f8b}",
    "ejemplo",
];

/// Whether a table is of an example.
pub fn is_example(title: &str) -> bool {
    let low = title.to_lowercase();
    EXAMPLES.iter().any(|w| low.contains(w))
}

/// Whether the field is of a kind a row of values can be.
fn plain(f: &Field) -> bool {
    !f.text
        && ![
            Type::Axis,
            Type::Group,
            Type::Air,
            Type::Cells,
            Type::Points,
        ]
        .contains(&f.kind)
}

/// The best field for the name of a row or a column, with how much of the name tells of it. Where
/// `own`, the lowest line of the name, tells of a field by itself, what is said over it of several
/// is not of this one: `Length of liquid and gas pipes` over `Gas pipe`.
fn best<'a>(
    part: &'a Part,
    name: &str,
    own: &str,
    fits: &dyn Fn(&str, &Field) -> bool,
) -> Option<(&'a str, usize)> {
    let low = clean(name).to_lowercase();
    let lowest = clean(own).to_lowercase();
    let of = |(n, f): (&'a str, &'a Field)| {
        // A second number of a cell goes with the first.
        let score = f
            .named(&low)
            .filter(|_| plain(f) && f.nth.is_none() && fits(n, f))?;
        // Of two rows with the same words the one in a unit of the field is meant: a charge in
        // kilograms, not in tonnes of something else.
        let unit = f.quantity().and_then(|q| unit_in(q, name));
        Some((n, 2 * score + usize::from(unit.is_some())))
    };
    let mut all: Vec<(&str, usize)> = part.fields.iter().filter_map(of).collect();
    let alone = |n: &str| {
        !own.is_empty()
            && part
                .fields
                .get(n)
                .is_some_and(|f| f.named(&lowest).is_some())
    };
    if all.iter().any(|(n, _)| alone(n)) {
        all.retain(|(n, _)| alone(n));
    }
    let most = all.iter().map(|(_, s)| *s).max()?;
    all.into_iter().find(|(_, s)| *s == most)
}

/// The choice the words of a text tell: the data has the narrower ones first.
pub fn choice(f: &Field, text: &str) -> Option<String> {
    let low = clean(text).to_lowercase();
    let mut own = f.choices.iter().filter(|(_, w)| w.found(&low).is_some());
    let first = own.next()?;
    (!f.only || own.next().is_none()).then(|| first.0.clone())
}

/// Two names of one row with a value of each: `Liquid/Gas pipe | \u{3a6}9.53/\u{3a6}15.9`. The fields in
/// their order.
fn paired(part: &Part, name: &str) -> Vec<String> {
    let low = clean(name).to_lowercase();
    let mut all: Vec<(usize, &str)> = part
        .fields
        .iter()
        .filter(|(_, f)| f.kind == Type::Number && f.named(&low).is_some())
        .filter_map(|(n, f)| Some((f.words.at(&low)?, n)))
        .collect();
    all.sort_unstable();
    let parted = all.windows(2).all(|w| low[w[0].0..w[1].0].contains('/'));
    let several = all.len() > 1 && parted && all.windows(2).all(|w| w[0].0 != w[1].0);
    if several {
        all.into_iter().map(|(_, n)| n.to_string()).collect()
    } else {
        Vec::new()
    }
}

/// How many letters the fields of a reading weigh: what a record cannot do without weighs most.
fn weight(part: &Part, picks: &[Pick], all: &[(String, String)]) -> usize {
    let mut names: Vec<&str> = picks
        .iter()
        .map(|p| p.field.split('.').next().unwrap_or(""))
        .collect();
    names.extend(all.iter().map(|(n, _)| &n[..]));
    names.sort_unstable();
    names.dedup();
    let of = |n: &str| match part.fields.get(n) {
        Some(f) if f.must => 4,
        Some(f) if f.need => 2,
        Some(_) => 1,
        None => 0,
    };
    names.into_iter().map(of).sum()
}

/// A reading of the table by words, when its words are those of the part, with its weight.
pub fn read(part: &Part, at: &Place) -> Option<(Reading, usize)> {
    let grid = at.grid;
    if !part.of_tables() || is_example(&grid.title) {
        return None;
    }
    let title = grid.title.to_lowercase();
    let titled = (part.title.is_empty() || part.title.found(&title).is_some())
        && part.not.found(&title).is_none();
    if part.matrix {
        return matrix(part, at).filter(|_| titled);
    }
    let sheet = Sheet::of(grid);
    let readings = match part.fields.iter().any(|(_, f)| f.kind == Type::Label) {
        true => [by_labels(part, &sheet), None],
        false => [by_rows(part, &sheet), by_columns(part, &sheet)],
    };
    let of = |r: Option<(By, Vec<Pick>)>| {
        let (by, picks) = r?;
        let all = constants(part, at, &picks);
        let weight = weight(part, &picks, &all);
        let reading = Reading {
            part: String::new(),
            by,
            picks,
            all,
        };
        Some((reading, weight))
    };
    let best = readings
        .into_iter()
        .filter_map(of)
        .max_by_key(|(_, w)| *w)?;
    (titled && fits(part, &best.0)).then_some(best)
}

/// Whether the records of a reading lack what they cannot do without: then it adds to those of
/// other tables, and is nothing by itself.
pub fn adds(part: &Part, r: &Reading) -> bool {
    let has = |n: &str| {
        r.all.iter().any(|(a, _)| a == n)
            || r.picks.iter().any(|p| p.field.split('.').next() == Some(n))
    };
    part.fields
        .iter()
        .any(|(n, f)| f.must && !f.text && !has(n))
}

/// Whether a reading has what its records cannot do without, or enough of the rest for a table
/// that goes on from another.
fn fits(part: &Part, r: &Reading) -> bool {
    let has = |n: &str| {
        r.all.iter().any(|(a, _)| a == n)
            || r.picks.iter().any(|p| p.field.split('.').next() == Some(n))
    };
    let musts = part.fields.iter().filter(|(_, f)| f.must && !f.text);
    let musts: Vec<&str> = musts.map(|(n, _)| n).collect();
    let missing = musts.iter().filter(|n| !has(n)).count();
    let own = r
        .picks
        .iter()
        .filter(|p| !part.key.contains(&p.field))
        .count();
    let single = part.key == ["model"];
    // A sheet of one model has its name on the cover, and may go on over several pages.
    own > 0 && (missing == 0 || (single && own >= 3))
}

/// What is the same in all records: the title says it, or the table by its other words, or the
/// cover of the document.
pub(crate) fn constants(part: &Part, at: &Place, picks: &[Pick]) -> Vec<(String, String)> {
    let all: Vec<&str> = at.grid.cells.iter().map(|c| &c.text[..]).collect();
    let texts = [at.grid.title.clone(), all.join(" "), at.about.to_string()];
    let mut out = Vec::new();
    for (name, f) in part.fields.iter().filter(|(_, f)| f.kind == Type::Choice) {
        if picks.iter().any(|p| p.field == name) {
            continue;
        }
        if let Some(c) = texts.iter().find_map(|t| choice(f, t)) {
            out.push((name.to_string(), c));
        }
    }
    out
}

/// The rows as fields, the columns as records.
fn by_rows(part: &Part, sheet: &Sheet) -> Option<(By, Vec<Pick>)> {
    if sheet.left == 0 {
        return None;
    }
    let grid = sheet.grid;
    let mut found: Vec<(Pick, usize)> = Vec::new();
    for r in 0..grid.rows {
        let name = sheet.row_name(r);
        let cells: Vec<&str> = (sheet.left..grid.columns)
            .map(|c| grid.text(r, c))
            .collect();
        if cells.iter().all(|t| t.is_empty()) {
            continue;
        }
        let several = paired(part, &name);
        let whole = |t: &&str| numbers(&clean(t), '.').len() == several.len();
        if several.len() > 1 && cells.iter().filter(|t| !is_absent(t)).all(whole) {
            for (k, field) in several.into_iter().enumerate() {
                let pick = Pick {
                    line: r,
                    field,
                    nth: Some(k + 1),
                };
                found.push((pick, 1000));
            }
            continue;
        }
        // A row of models names the columns, whatever is said before it.
        let models = cells.iter().filter(|t| is_model(t)).count();
        let of_models = |f: &Field| f.kind != Type::Model || models > 0;
        let of = best(part, &name, "", &|_, f| of_models(f)).or_else(|| {
            let bare = name.trim().is_empty() || name.to_lowercase().contains("specification");
            let model = part.fields.iter().find(|(_, f)| f.kind == Type::Model);
            model.filter(|_| bare && models > 0).map(|(n, _)| (n, 1))
        });
        if let Some((field, score)) = of {
            let of = part.fields.get(field).expect("it is one of them");
            let field = match (of.kind, side_of(&name)) {
                (Type::Sizes, Some(side)) if numbers(&clean(cells[0]), '.').len() < 3 => {
                    format!("{field}.{side}")
                }
                (Type::Range, _) => format!("{field}.{}", end_of(&name)),
                _ => field.to_string(),
            };
            let pick = Pick {
                line: r,
                field,
                nth: None,
            };
            found.push((pick, score));
            let low = clean(&name).to_lowercase();
            for (more, f) in part.fields.iter() {
                let nth = f.nth.filter(|_| f.named(&low).is_some());
                let there = |n: usize| cells.iter().any(|t| numbers(&clean(t), '.').len() >= n);
                if nth.is_some_and(there) {
                    let pick = Pick {
                        line: r,
                        field: more.to_string(),
                        nth,
                    };
                    found.push((pick, score));
                }
            }
        }
    }
    one_each(found).map(|p| (By::Columns, with_like(part, sheet, p)))
}

/// The picks with those of fields that are the same as another where nothing parts them: a level
/// difference of which nobody says whether the unit is above or below.
fn with_like(part: &Part, sheet: &Sheet, mut picks: Vec<Pick>) -> Vec<Pick> {
    let own = picks.clone();
    for (name, f) in part.fields.iter() {
        let Some(like) = f
            .like
            .as_ref()
            .filter(|_| !own.iter().any(|p| p.field == name))
        else {
            continue;
        };
        let of = own.iter().find(|p| p.field == *like);
        let of = of.filter(|p| {
            f.not
                .found(&clean(&sheet.row_name(p.line)).to_lowercase())
                .is_none()
        });
        picks.extend(of.map(|p| Pick {
            field: name.to_string(),
            ..p.clone()
        }));
    }
    picks.sort();
    picks
}

/// Which end of a range the name of a row is of.
fn end_of(name: &str) -> &'static str {
    let low = clean(name).to_lowercase();
    let is = |all: &[&str]| all.iter().any(|w| find(&low, w).is_some());
    match () {
        () if is(&["minimum", "min", "\u{43c}\u{438}\u{43d}\u{438}\u{43c}"])
            && !is(&["maximum", "max"]) =>
        {
            "min"
        }
        () if is(&["maximum", "max", "\u{43c}\u{430}\u{43a}\u{441}"])
            && !is(&["minimum", "min"]) =>
        {
            "max"
        }
        () => "nom",
    }
}

/// For every field the row that tells of it best; the first of several alike.
fn one_each(found: Vec<(Pick, usize)>) -> Option<Vec<Pick>> {
    let mut best: BTreeMap<String, (Pick, usize)> = BTreeMap::new();
    for (p, score) in found {
        let has = best.get(&p.field).is_some_and(|(_, s)| *s >= score);
        if !has {
            best.insert(p.field.clone(), (p, score));
        }
    }
    let mut out: Vec<Pick> = best.into_values().map(|(p, _)| p).collect();
    out.sort();
    (!out.is_empty()).then_some(out)
}

/// A sheet some of whose rows are records by themselves: `at 20 Pa | 60 m\u{b3}/h`.
fn by_labels(part: &Part, sheet: &Sheet) -> Option<(By, Vec<Pick>)> {
    let grid = sheet.grid;
    let of = |label: bool| {
        part.fields
            .iter()
            .find(|(_, f)| (f.kind == Type::Label) == label)
    };
    let ((label, l), (value, v)) = (of(true)?, of(false)?);
    let c = grid.columns.checked_sub(1).filter(|c| *c > 0)?;
    let is = |r: usize| {
        let name = clean(&sheet.row_name(r));
        let has = |q, t: &str| numbers(t, '.').iter().any(|n| has_unit(q, t, n).is_some());
        let own = l.quantity().is_some_and(|q| has(q, &name));
        own && v.named(&name.to_lowercase()).is_some() && is_value(grid.text(r, c))
    };
    let some = (0..grid.rows).filter(|r| is(*r)).count();
    let pick = |line: usize, field: &str| Pick {
        line,
        field: field.to_string(),
        nth: None,
    };
    (some > 0).then(|| (By::Rows, vec![pick(0, label), pick(c, value)]))
}

/// The columns as fields, the rows as records.
fn by_columns(part: &Part, sheet: &Sheet) -> Option<(By, Vec<Pick>)> {
    let grid = sheet.grid;
    if sheet.top == 0 || grid.rows <= sheet.top {
        return None;
    }
    let mut found: Vec<(Pick, usize)> = Vec::new();
    for c in 0..grid.columns {
        let name = sheet.column_name(c);
        let cells: Vec<&str> = (sheet.top..grid.rows).map(|r| grid.text(r, c)).collect();
        let values = cells
            .iter()
            .filter(|t| is_value(t) && !is_absent(t))
            .count();
        let models = cells.iter().filter(|t| is_model(t)).count();
        let of_values = |f: &Field| match f.kind {
            Type::Text | Type::Choice => cells.iter().any(|t| !t.is_empty()),
            Type::Model => models > 0,
            Type::Modules => true,
            _ => values > 0,
        };
        // One column can be of two fields: `15 x 1.0` of the diameter and of the wall.
        let crossed = cells
            .iter()
            .any(|t| numbers(&clean(t), '.').len() == 2 && t.contains(['x', '\u{d7}']));
        let lowest = sheet.column_own(c);
        if let Some((field, score)) = best(part, &name, lowest, &|_, f| {
            of_values(f) && f.kind != Type::Wall
        }) {
            let pick = Pick {
                line: c,
                field: field.to_string(),
                nth: None,
            };
            found.push((pick, score));
        }
        let wall = |f: &Field| of_values(f) && f.kind == Type::Wall;
        let own = clean(&name).to_lowercase();
        let of_wall = best(part, &name, lowest, &|_, f| wall(f));
        if let Some((field, score)) = of_wall.filter(|_| {
            crossed || own.contains("wall") || own.contains("\u{442}\u{43e}\u{43b}\u{449}")
        }) {
            let pick = Pick {
                line: c,
                field: field.to_string(),
                nth: None,
            };
            found.push((pick, score));
        }
    }
    one_each(found).map(|p| (By::Rows, p))
}

/// A table of capacities.
fn matrix(part: &Part, at: &Place) -> Option<(Reading, usize)> {
    let grid = at.grid;
    let sheet = Sheet::of(grid);
    let low = |t: &str| clean(t).to_lowercase();
    let of = |kinds: &[Type]| -> Vec<(&str, &Field)> {
        part.fields
            .iter()
            .filter(|(_, f)| kinds.contains(&f.kind))
            .collect()
    };
    if sheet.top < 2 || grid.columns < 3 {
        return None;
    }
    let mut picks: Vec<Pick> = Vec::new();
    let mut put = |line: usize, field: &str| {
        picks.push(Pick {
            line,
            field: field.to_string(),
            nth: None,
        });
    };
    // The columns beside the rows, from the left, as long as they are named as such.
    let mut first = 0;
    for c in 0..grid.columns.min(4) {
        let name = low(&sheet.column_name(c));
        let models = (sheet.top..grid.rows).any(|r| is_model(grid.text(r, c)));
        let mut sides = of(&[Type::Axis, Type::Group]);
        sides.extend(of(&[Type::Model]).into_iter().filter(|_| models));
        let named = sides
            .iter()
            .filter_map(|(n, f)| Some((f.named(&name)?, *n)));
        let Some((_, field)) = named.max_by_key(|(s, _)| *s) else {
            break;
        };
        put(c, field);
        first = c + 1;
    }
    let air = of(&[Type::Air]).first().map(|(n, _)| n.to_string())?;
    let air_words = &part.fields.get(&air)?.words;
    // The row over the numbers with a temperature over every column, or one cell over them all
    // that has as many.
    let row = (0..sheet.top).rev().find(|r| {
        let own = (first..grid.columns).map(|c| grid.text(*r, c));
        own.clone()
            .all(|t| t.contains(|c: char| c.is_ascii_digit()))
            && own.count() > 1
    })?;
    let one = grid
        .at(row, first)
        .filter(|c| c.columns.1 == grid.columns - 1);
    if let Some(cell) = one {
        // The names of the numbers under it: a line of broken digits may stand between.
        let texts = |r: usize| (first..grid.columns).map(move |c| grid.text(r, c));
        let named = |r: &usize| texts(*r).all(|t| t.contains(char::is_alphabetic));
        let under: Vec<&str> = (row + 1..sheet.top).find(named).map(texts)?.collect();
        let mut kinds = under.clone();
        kinds.sort_unstable();
        kinds.dedup();
        if !crate::matrix::said_of(&cell.text, under.len() / kinds.len().max(1), at.mark) {
            return None;
        }
    }
    let over: String = (0..=row)
        .map(|r| grid.text(r, first))
        .collect::<Vec<_>>()
        .join(" ");
    air_words.found(&low(&format!("{over} {}", grid.title)))?;
    put(row, &air);
    let cells = of(&[Type::Cells]);
    for c in first..grid.columns {
        let name: Vec<&str> = (row + 1..sheet.top).map(|r| grid.text(r, c)).collect();
        let name = low(&name.join(" "));
        let named = cells
            .iter()
            .filter_map(|(n, f)| Some((f.named(&name)?, *n)));
        match named.max_by_key(|(s, _)| *s) {
            Some((_, field)) => put(c, field),
            // A table of one number in every cell names it in the title.
            None if name.is_empty() && !cells.is_empty() => put(c, cells[0].0),
            None => {}
        }
    }
    let all = titled(part, &picks, &grid.title, at.mark);
    let has = |n: &str| picks.iter().any(|p| p.field == n);
    if !part.fields.iter().all(|(n, f)| !f.must || has(n)) {
        return None;
    }
    let weight = weight(part, &picks, &all);
    let reading = Reading {
        part: String::new(),
        by: By::Matrix,
        picks,
        all,
    };
    Some((reading, weight))
}

/// What a text says of the fields that stand in no table: for each the value with its place, and
/// how often it is said.
pub fn in_text(
    part: &Part,
    doc: &str,
    pages: &[Page],
    free: &dyn Fn(u32, usize) -> bool,
    mark: char,
) -> Vec<(String, Value, usize)> {
    let mut out = Vec::new();
    for (name, f) in part.fields.iter().filter(|(_, f)| f.text) {
        let mut said: Vec<(Value, usize)> = Vec::new();
        for page in pages {
            for i in 0..page.lines.len() {
                if !free(page.number, i) {
                    continue;
                }
                let Some((v, line)) = in_line(f, page, i, mark) else {
                    continue;
                };
                let src = format!("{doc}:{}:text", page.number);
                let v = value(v, &src, &page.lines[line], None);
                match said.iter_mut().find(|(o, _)| o.v == v.v) {
                    Some((o, n)) => {
                        *n += 1;
                        if o.src != v.src && !o.also.contains(&v.src) {
                            o.also.push(v.src);
                        }
                    }
                    None => said.push((v, 1)),
                }
            }
        }
        said.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        out.extend(said.into_iter().map(|(v, n)| (name.to_string(), v, n)));
    }
    out
}

/// The `nth` number of a line as the field, when it can be one.
pub fn told(f: &Field, text: &str, nth: usize, mark: char) -> Option<Json> {
    if f.kind == Type::Slope {
        let v = crate::printed::slope(text, mark).filter(|v| f.takes(*v))?;
        return Some(crate::printed::as_json(v));
    }
    let n = numbers(text, mark).into_iter().nth(nth.checked_sub(1)?)?;
    let v = match f.quantity() {
        Some(q) => crate::printed::in_unit(q, n.v, has_unit(q, text, &n)?),
        None => n.v,
    };
    f.takes(v).then(|| crate::printed::as_json(v))
}

/// The number the line `i` and the two after it say of the field: the first of its unit after the
/// last of its words, and the line it stands in.
fn in_line(f: &Field, page: &Page, i: usize, mark: char) -> Option<(Json, usize)> {
    let q = f.quantity();
    let own = clean(&page.lines[i]);
    let next = |k: usize| page.lines.get(i + k).map(|l| clean(l)).unwrap_or_default();
    let text = format!("{own} {} {}", next(1), next(2));
    let low = text.to_lowercase();
    if low.len() != text.len() || f.not.found(&low).is_some() {
        return None;
    }
    // Every part of a way, the last of them after the others, and one in the line itself.
    let ends = f.words.0.iter().filter_map(|way| {
        let (last, others) = way.split_last()?;
        let place = |part: &Vec<String>, from: usize| {
            let of = |w: &String| Some((from + find(&low[from..], w)?, w.len()));
            part.iter().filter_map(of).min()
        };
        let mut at = 0;
        let mut first = usize::MAX;
        for part in others {
            let (from, len) = place(part, 0)?;
            first = first.min(from);
            at = at.max(from + len);
        }
        let (from, len) = place(last, at)?;
        (first.min(from) < own.len()).then_some(from + len)
    });
    let at = ends.min()?;
    let rest = &text[at..];
    // What is said of it ends with its sentence.
    let stop = rest.find(". ").unwrap_or(rest.len());
    let rest = &rest[..stop];
    if !f.near.is_empty() && f.near.found(&low[..at + stop]).is_none() {
        return None;
    }
    if f.kind == Type::Slope {
        let v = crate::printed::slope(rest, mark).filter(|v| f.takes(*v))?;
        return Some((crate::printed::as_json(v), i));
    }
    let n = numbers(rest, mark).into_iter().find_map(|n| match q {
        Some(q) => {
            let unit = crate::printed::has_unit(q, rest, &n);
            let v = unit.map(|f| crate::printed::in_unit(q, n.v, f))?;
            f.takes(v).then_some((v, n))
        }
        None => Some((n.v, n)),
    })?;
    let place = at + n.1.from;
    let line = match place {
        p if p < own.len() => i,
        p if p < own.len() + 1 + next(1).len() => i + 1,
        _ => i + 2,
    };
    let v = match f.kind {
        Type::Text => Json::from(rest.trim()),
        _ => crate::printed::as_json(n.0),
    };
    Some((v, line))
}
