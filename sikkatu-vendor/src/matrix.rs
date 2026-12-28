// SPDX-License-Identifier: AGPL-3.0-or-later
//! The tables of capacities: rows of outdoor air within groups of a combination ratio or of a size
//! of a unit, columns of indoor air, two or three numbers in each. A group is a record: what it is
//! for, the temperatures of its sides, and its numbers row by row.

use std::cell::Cell;
use std::collections::BTreeMap;

use serde_json::{json, Map, Value as Json};

use sikkatu_brief::grids::Grid;

use crate::kinds::{Part, Type};
use crate::printed::{as_json, clean, is_absent, is_model, measured, numbers, unit_in, Found};
use crate::sheet::{Pick, Reading, Sheet};
use crate::take::{as_text, key_of, value, Place, Record, Remark, Taken, HOLE, RANGE, UNIT};

/// The air over a column: dry and wet bulb, or a temperature of which nothing more is told.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Air {
    db: Option<f64>,
    wb: Option<f64>,
    t: Option<f64>,
}

/// What the head `text` of a column says of the air; `over` stands over it and may tell which
/// number is of which bulb.
fn air(text: &str, over: &str, mark: char) -> Option<Air> {
    let mut text = clean(text);
    let mut all = numbers(&text, mark);
    // `DB:23.3,WB:1 6`: a narrow column has broken the last number.
    if let [_, b, c] = &all[..] {
        if text[b.to..c.from].trim().is_empty() && b.from < b.to {
            text.replace_range(b.to..c.from, "");
            all = numbers(&text, mark);
        }
    }
    let (low, over) = (text.to_lowercase(), over.to_lowercase());
    let after = |word: &str| {
        let at = low.find(word)?;
        all.iter().find(|n| n.from >= at).map(|n| n.v)
    };
    let both = |t: &str| t.find("db").zip(t.find("wb"));
    match &all[..] {
        [a, b] => {
            // `DB:22,WB:15` names each before it, `27\u{b0}CDB/19\u{b0}CWB` after it.
            let named = both(&low).filter(|(d, w)| *d < a.from || *w < a.from);
            if named.is_some() {
                return Some(Air {
                    db: after("db"),
                    wb: after("wb"),
                    t: None,
                });
            }
            let dry_first = match both(&low).or_else(|| both(&over)) {
                Some((d, w)) => d < w,
                None => a.v > b.v,
            };
            let (d, w) = if dry_first { (a.v, b.v) } else { (b.v, a.v) };
            Some(Air {
                db: Some(d),
                wb: Some(w),
                t: None,
            })
        }
        [a] => {
            let is = |w: &str| low.contains(w) || (over.contains(w) && both(&over).is_none());
            Some(match (is("wb"), is("db")) {
                (true, false) => Air {
                    wb: Some(a.v),
                    ..Air::default()
                },
                (false, true) => Air {
                    db: Some(a.v),
                    ..Air::default()
                },
                _ => Air {
                    t: Some(a.v),
                    ..Air::default()
                },
            })
        }
        _ => None,
    }
}

/// The digits under the head of the column `c` that a narrow column has broken off it: `WB:1`, and
/// `6` on the next line.
fn tail(grid: &Grid, air_row: usize, top: usize, c: usize) -> String {
    let digits = |t: &&str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    (air_row + 1..top)
        .map(|r| grid.text(r, c))
        .take_while(digits)
        .collect()
}

/// The air of `n` columns that one cell says: `n` temperatures, or `n` pairs of them.
pub(crate) fn said_of(text: &str, n: usize, mark: char) -> bool {
    n > 1 && several_airs(text, n, mark, &|_| String::new()).is_some()
}

fn several_airs(
    text: &str,
    n: usize,
    mark: char,
    tail: &dyn Fn(usize) -> String,
) -> Option<Vec<Air>> {
    let text = clean(text);
    let all = numbers(&text, mark);
    let each = all.len() / n.max(1);
    if n < 2 || all.len() != each * n || !(1..=2).contains(&each) {
        return None;
    }
    let before = &text[..all[0].from];
    let part = |k: usize| {
        let own = &all[k * each..(k + 1) * each];
        // The words before the first number of it are its own: `DB:22,WB:15`.
        let from = match k {
            0 => before.rfind(' ').map_or(0, |i| i + 1),
            _ => all[k * each - 1].to,
        };
        air(
            &format!("{}{}", &text[from..own[each - 1].to], tail(k)),
            before,
            mark,
        )
    };
    (0..n).map(part).collect()
}

/// The temperatures of the columns as lists of each bulb.
fn airs(all: &[Air]) -> Json {
    let list = |of: &dyn Fn(&Air) -> Option<f64>| -> Option<Json> {
        let v: Option<Vec<Json>> = all.iter().map(|a| of(a).map(as_json)).collect();
        v.map(Json::Array)
    };
    let mut out = Map::new();
    for (name, v) in [
        ("db", list(&|a| a.db)),
        ("wb", list(&|a| a.wb)),
        ("t", list(&|a| a.t)),
    ] {
        v.map(|v| out.insert(name.to_string(), v));
    }
    Json::Object(out)
}

/// The number of a quantity in a title: 8 of `8HP cooling capacity`.
pub fn in_title(part: &Part, field: &str, title: &str, mark: char) -> Option<Json> {
    let f = part.fields.get(field)?;
    let title = clean(title);
    if f.kind == Type::Model {
        let words = title.split([' ', ',', '(', ')', ':']);
        return words.into_iter().find(|w| is_model(w)).map(|w| json!(w));
    }
    let q = f.quantity()?;
    let of = |n: &Found| {
        let m = measured(q, &title, n, None)?;
        // Only a number with its unit: a title has others.
        let rest = title[n.to..].trim_start().to_lowercase();
        let unit: String = rest.chars().take_while(|c| c.is_alphabetic()).collect();
        (q.factor(&unit).is_some() && f.takes(m.v)).then_some(m.v)
    };
    numbers(&title, mark).iter().find_map(of).map(as_json)
}

/// What the title of a table says of the key of its records, where its rows do not: of 8 HP, of
/// the unit `MVi-200WV2RN1`.
pub fn titled(part: &Part, picks: &[Pick], title: &str, mark: char) -> Vec<(String, String)> {
    if picks.iter().any(|p| part.key.contains(&p.field)) {
        return Vec::new();
    }
    let of = |name: &String| in_title(part, name, title, mark).map(|v| (name.clone(), as_text(&v)));
    part.key.iter().filter_map(of).collect()
}

/// Whether a number is missing between others, over one another or beside: what a table does not
/// give is at its edges, or has the sign that it is not given.
fn holes(rows: &[Vec<Json>], absent: &dyn Fn(usize, usize) -> bool) -> bool {
    let is = |i: usize, k: usize| {
        rows.get(i)
            .and_then(|r| r.get(k))
            .is_some_and(|v| !v.is_null())
    };
    let of = |i: usize, k: usize| {
        let over = i > 0 && is(i - 1, k) && is(i + 1, k);
        let beside = k > 0 && is(i, k - 1) && is(i, k + 1);
        !is(i, k) && (over || beside) && !absent(i, k)
    };
    (0..rows.len()).any(|i| (0..rows[i].len()).any(|k| of(i, k)))
}

/// Takes the records of a table of capacities.
pub fn take(part: &Part, reading: &Reading, at: &Place) -> Taken {
    let sheet = Sheet::of(at.grid);
    let grid = at.grid;
    let title = clean(&grid.title);
    let src = at.src();
    let of_kind = |kinds: &[Type]| -> Vec<(usize, &str)> {
        let own = reading.picks.iter().filter(|p| {
            part.fields
                .get(&p.field)
                .is_some_and(|f| kinds.contains(&f.kind))
        });
        own.map(|p| (p.line, &p.field[..])).collect()
    };
    let groups = of_kind(&[Type::Group, Type::Model]);
    let axis = of_kind(&[Type::Axis]);
    let rows = of_kind(&[Type::Air]);
    let values = of_kind(&[Type::Cells]);
    let mut out = Taken::default();
    let Some((air_row, air_field)) = rows.first().copied() else {
        return out;
    };
    // The columns of each field of numbers, in the order of the air over them.
    let mut columns: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (c, field) in &values {
        columns.entry(*field).or_default().push(*c);
    }
    let over = |c: usize| {
        let above: Vec<&str> = (0..air_row).map(|r| grid.text(r, c)).collect();
        format!("{} {title}", above.join(" "))
    };
    // A heading that no line parts has the air of all columns in one cell.
    let air_of = |(k, c): (usize, &usize), columns_of: &[usize]| {
        let all = columns_of.len();
        let cell = grid.at(air_row, *c)?;
        let broken = |k: usize| tail(grid, air_row, sheet.top, columns_of[k]);
        let several = values
            .iter()
            .filter(|(v, _)| (cell.columns.0..=cell.columns.1).contains(v));
        match several.count() > columns.len() {
            true => several_airs(&cell.text, all, at.mark, &broken)?
                .get(k)
                .copied(),
            false => air(&cell.text, &over(*c), at.mark),
        }
    };
    let mut heads: BTreeMap<&str, Vec<Air>> = BTreeMap::new();
    for (field, all) in &columns {
        let of: Option<Vec<Air>> = all.iter().enumerate().map(|c| air_of(c, all)).collect();
        let Some(of) = of else {
            return out;
        };
        heads.insert(*field, of);
    }
    let first = heads.values().next().cloned().unwrap_or_default();
    if first.is_empty() || heads.values().any(|h| *h != first) {
        return out;
    }
    // A number of a cell in the unit of its field.
    let bare = Cell::new(false);
    let number = |field: &str, text: &str, name: &str| -> Option<(f64, bool)> {
        let f = part.fields.get(field)?;
        let q = f.quantity()?;
        let text = clean(text);
        let told = unit_in(q, name).or_else(|| unit_in(q, &title));
        let all = numbers(&text, at.mark);
        // Two numbers in one cell are none, unless they are one printed twice.
        let n = all
            .first()
            .copied()
            .filter(|n| all.iter().all(|o| o.v == n.v))?;
        let m = measured(q, &text, &n, told)?;
        bare.set(m.bare);
        Some((m.v, f.takes(m.v)))
    };
    let mut from = sheet.top;
    while from < grid.rows {
        let key =
            |r: usize| -> Vec<&str> { groups.iter().map(|(c, _)| grid.text(r, *c)).collect() };
        let mut to = from + 1;
        while to < grid.rows && key(to) == key(from) {
            to += 1;
        }
        let mut record = Record::new();
        for (c, field) in &groups {
            let name = sheet.column_name(*c);
            let text = clean(grid.text(from, *c));
            let quote = format!("{} | {text}", clean(&name));
            let model = part
                .fields
                .get(field)
                .is_some_and(|f| f.kind == Type::Model);
            let v = match model {
                true => is_model(&text).then(|| json!(text)),
                false => number(field, &text, &name)
                    .filter(|v| v.1)
                    .map(|v| as_json(v.0)),
            };
            if let Some(v) = v {
                record.insert(field.to_string(), value(v, &src, &quote, None));
            }
        }
        for (field, text) in &reading.all {
            let v = text.parse::<f64>().map_or_else(|_| json!(text), as_json);
            record.insert(field.clone(), value(v, &src, &title, None));
        }
        let quote = format!("{title} | {}", clean(&sheet.column_name(values[0].0)));
        let mut lines: Vec<usize> = Vec::new();
        for (c, field) in &axis {
            let name = sheet.column_name(*c);
            let all: Vec<(usize, Option<(f64, bool)>)> = (from..to)
                .map(|r| (r, number(field, grid.text(r, *c), &name)))
                .collect();
            lines = all
                .iter()
                .filter(|(_, v)| v.is_some_and(|v| v.1))
                .map(|(r, _)| *r)
                .collect();
            let v: Vec<Json> = all
                .iter()
                .filter_map(|(_, v)| v.filter(|v| v.1))
                .map(|v| as_json(v.0))
                .collect();
            record.insert(
                field.to_string(),
                value(Json::Array(v), &src, &clean(&name), None),
            );
        }
        if axis.is_empty() {
            lines = (from..to).collect();
        }
        record.insert(
            air_field.to_string(),
            value(airs(&first), &src, &quote, None),
        );
        let mut some = false;
        for (field, all) in &columns {
            let mut untold = false;
            let mut whole: Vec<Vec<Json>> = Vec::new();
            for r in &lines {
                let mut row = Vec::new();
                for c in all {
                    let text = grid.text(*r, *c);
                    let v = number(field, text, &sheet.column_name(*c));
                    some |= v.is_some();
                    untold |= v.is_some() && bare.get();
                    if let Some((v, false)) = v {
                        out.remarks.push(Remark {
                            code: RANGE,
                            record: key_of(part, &record),
                            field: field.to_string(),
                            value: value(as_json(v), &src, &sheet.row_text(*r), None),
                        });
                    }
                    let absent = v.is_none() || is_absent(text);
                    row.push(
                        v.filter(|v| v.1 && !absent)
                            .map_or(Json::Null, |v| as_json(v.0)),
                    );
                }
                whole.push(row);
            }
            let hole = holes(&whole, &|i, k| is_absent(grid.text(lines[i], all[k])));
            let whole = whole.into_iter().map(Json::Array).collect();
            let v = value(Json::Array(whole), &src, &quote, None);
            if untold || hole {
                out.remarks.push(Remark {
                    code: if hole { HOLE } else { UNIT },
                    record: key_of(part, &record),
                    field: field.to_string(),
                    value: v.clone(),
                });
            }
            record.insert(field.to_string(), v);
        }
        if some && !lines.is_empty() {
            out.records.push(record);
        }
        from = to;
    }
    out
}

/// Adds the rows of `more` to `record` when both are of one table that a page has parted: the same
/// air over the columns, and other rows.
pub fn joined(part: &Part, record: &Record, more: &Record) -> Option<Record> {
    let of = |kind: Type| {
        part.fields
            .iter()
            .find(|(_, f)| f.kind == kind)
            .map(|(n, _)| n)
    };
    let (axis, air) = (of(Type::Axis)?, of(Type::Air)?);
    let list = |r: &Record, f: &str| r.get(f).and_then(|v| v.v.as_array().cloned());
    let (a, b) = (list(record, axis)?, list(more, axis)?);
    let same = record.get(air)?.v == more.get(air)?.v;
    if !same || b.iter().any(|t| a.contains(t)) {
        return None;
    }
    let mut out = record.clone();
    for (name, f) in part.fields.iter() {
        if ![Type::Axis, Type::Cells].contains(&f.kind) {
            continue;
        }
        let both = list(record, name).zip(list(more, name));
        if let (Some((x, y)), Some(v)) = (both, out.get_mut(name)) {
            v.v = Json::Array(x.into_iter().chain(y).collect());
            let other = &more[name].src;
            if *other != v.src && !v.also.contains(other) {
                v.also.push(other.clone());
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_air_of_a_column_is_of_the_bulb_it_says() {
        let of = |t: &str, over: &str| {
            let a = air(t, over, '.').unwrap();
            (a.db, a.wb, a.t)
        };
        assert_eq!(
            of("DB:22,WB:15", "Indoor temperature(\u{b0}C DB/WB)"),
            (Some(22.0), Some(15.0), None)
        );
        assert_eq!(
            of("14/20", "Indoor air temperature (\u{b0}C WB/DB)"),
            (Some(20.0), Some(14.0), None)
        );
        assert_eq!(of("27/19", ""), (Some(27.0), Some(19.0), None));
        assert_eq!(
            of("27\u{b0}CDB/19\u{b0}CWB", ""),
            (Some(27.0), Some(19.0), None)
        );
        assert_eq!(
            of("20.0", "Indoor temperature (\u{b0}C DB)"),
            (Some(20.0), None, None)
        );
        assert_eq!(of("45", "Leaving water"), (None, None, Some(45.0)));
        assert_eq!(of("DB:23.3,WB:1 6", ""), (Some(23.3), Some(16.0), None));
        let of = |t: &str, n: usize| {
            let all = several_airs(t, n, '.', &|_| String::new()).unwrap();
            airs(&all).to_string()
        };
        let one = "Indoor temperature(\u{b0}C DB/WB) DB:22,WB:15 DB:23.3,WB:16";
        assert_eq!(of(one, 2), r#"{"db":[22,23.3],"wb":[15,16]}"#);
        assert_eq!(
            of("Indoor air temp. \u{b0}C DB 16 18 20", 3),
            r#"{"db":[16,18,20]}"#
        );
        // A column too narrow for `WB:16` has the last digit on the next line.
        let tail = |k: usize| {
            if k == 1 {
                "6".to_string()
            } else {
                String::new()
            }
        };
        let all = several_airs("DB:22,WB:15 DB:23.3,WB:1", 2, '.', &tail).unwrap();
        assert_eq!(airs(&all).to_string(), r#"{"db":[22,23.3],"wb":[15,16]}"#);
    }
}
