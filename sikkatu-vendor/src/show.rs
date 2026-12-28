// SPDX-License-Identifier: AGPL-3.0-or-later
//! A pack as a person reads it: every value in words, with its unit, the document and the page it
//! stands on and the line that says so, and what is to be looked at first.

use serde_json::{json, Value as Json};
use sikkatu_model::lang::{current, list_sep};

use crate::issues::path_words;
use crate::kinds::{Field, Part, Type};
use crate::names::names;
use crate::pack::{about, at, At, Pack, OWNER, SUBS};
use crate::read::{path_of, Candidate, Item, ONCE};
use crate::review::Review;
use crate::take::{as_text, key_of, Record, Value};

/// How many records one answer has, and of a table of capacities.
const RECORDS: usize = 12;
const TABLES: usize = 2;
/// How many names of a part are told.
const NAMES: usize = 40;

/// A number with the decimal mark of the language.
fn number(v: &Json) -> String {
    let t = as_text(v);
    match current().decimal_comma() {
        true => t.replace('.', ","),
        false => t,
    }
}

/// `50 to 130`.
fn between(v: &Json, low: &[&str], high: &[&str]) -> String {
    let of = |names: &[&str]| names.iter().find_map(|n| v.get(*n)).map(number);
    match (of(low), of(high)) {
        (Some(a), Some(b)) if a == b => a,
        (Some(a), Some(b)) => format!("{a}\u{2013}{b}"),
        (Some(a), None) => format!("\u{2265} {a}"),
        (None, Some(b)) => format!("\u{2264} {b}"),
        (None, None) => String::new(),
    }
}

/// A row of numbers by its ends: `-5 ... 52 (29)`.
fn row(v: &Json) -> String {
    let all = v.as_array().map(Vec::as_slice).unwrap_or_default();
    match all {
        [] => String::new(),
        [one] => number(one),
        [a, .., b] => format!("{} \u{2026} {} ({})", number(a), number(b), all.len()),
    }
}

/// A value in words, with its unit.
pub fn in_words(f: &Field, v: &Json) -> String {
    let n = names();
    let sep = if current().decimal_comma() {
        "; "
    } else {
        ", "
    };
    let text = match f.kind {
        Type::Choice => return n.choice(&as_text(v)).to_string(),
        Type::Model | Type::Text => return as_text(v),
        Type::List | Type::Modules => {
            let all = v.as_array().into_iter().flatten().map(number);
            all.collect::<Vec<_>>().join(sep)
        }
        Type::Span => between(v, &["from", "above"], &["to", "below"]),
        Type::Ranges => {
            let one = |r: &Json| {
                let when = r
                    .get("when")
                    .map(|t| format!(" ({})", as_text(t)))
                    .unwrap_or_default();
                format!("{}{when}", between(r, &["min"], &["max"]))
            };
            v.as_array()
                .into_iter()
                .flatten()
                .map(one)
                .collect::<Vec<_>>()
                .join(sep)
        }
        Type::Axis => row(v),
        Type::Air => {
            let one = |(k, v): (&String, &Json)| match &k[..] {
                "t" => row(v),
                k => format!("{} {}", k.to_uppercase(), row(v)),
            };
            v.as_object()
                .into_iter()
                .flatten()
                .map(one)
                .collect::<Vec<_>>()
                .join(list_sep())
        }
        Type::Points => {
            let point = |p: &Json| {
                let all = p.as_array().into_iter().flatten().map(number);
                all.collect::<Vec<_>>().join(sep)
            };
            let all = v
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| format!("({})", point(p)));
            all.collect::<Vec<_>>().join(" \u{2192} ")
        }
        Type::Cells => {
            let rows = v.as_array().map_or(0, Vec::len);
            let columns = v.get(0).and_then(Json::as_array).map_or(0, Vec::len);
            format!("{rows} \u{d7} {columns}")
        }
        _ => number(v),
    };
    match n.unit(f) {
        "" => text,
        unit => format!("{text} {unit}"),
    }
}

/// Where a value is from: `{doc: d1, page: 25, table: 2-1.3}`; nothing for one a person gave.
fn place(src: &str) -> Json {
    let mut words = src.splitn(3, ':');
    let (doc, page, table) = (words.next(), words.next(), words.next());
    match page.and_then(|p| p.parse::<u32>().ok()) {
        Some(page) if src != OWNER => json!({"doc": doc, "page": page, "table": table}),
        _ => json!({"owner": true}),
    }
}

fn field_of<'a>(part: &'a Part, field: &str) -> Option<&'a Field> {
    part.fields.get(field.split('.').next().unwrap_or(field))
}

/// A value with its place and its line.
fn told(field: &str, f: &Field, v: &Value) -> Json {
    let mut out = json!({
        "field": field.replace('.', "/"),
        "name": label(field),
        "text": in_words(f, &v.v),
        "from": place(&v.src),
    });
    if !v.q.is_empty() {
        out["q"] = json!(v.q);
    }
    if let Some(w) = &v.when {
        out["when"] = json!(w);
    }
    if !v.also.is_empty() {
        out["also"] = json!(v.also.iter().map(|s| place(s)).collect::<Vec<_>>());
    }
    out
}

/// The name of a field with the end or the side it is of.
pub fn label(field: &str) -> String {
    let n = names();
    match field.split_once('.') {
        Some((_, sub)) => format!("{}, {}", n.field(field), n.sub(sub)),
        None => n.field(field).to_string(),
    }
}

/// The parts of a pack and the names of their records.
pub fn parts(pack: &Pack) -> Vec<Json> {
    let spec = pack.kind.spec();
    let one = |(name, records): &(String, Vec<Record>)| {
        let part = spec.parts.get(name)?;
        let all: Vec<String> = records
            .iter()
            .map(|r| key_of(part, r))
            .filter(|k| !k.is_empty())
            .collect();
        let mut out = json!({
            "part": name,
            "name": names().part(pack.kind, name),
            "records": records.len(),
            "names": all.iter().take(NAMES).collect::<Vec<_>>(),
        });
        if records.is_empty() && part.need {
            out["needed"] = json!(true);
        }
        Some(out)
    };
    pack.parts.iter().filter_map(one).collect()
}

/// What is to be looked at: what it is, what is wrong, what was read.
pub fn items(pack: &Pack, all: &[Item], most: usize) -> Vec<Json> {
    all.iter().take(most).map(|i| item(pack, i)).collect()
}

fn item(pack: &Pack, i: &Item) -> Json {
    let spec = pack.kind.spec();
    let at = at(spec, &i.path);
    let field = at
        .as_ref()
        .and_then(|a| Some((a, field_of(spec.parts.get(&a.part)?, &a.field)?)));
    let one = |c: &Candidate| {
        let text = field.map_or_else(|| as_text(&c.v), |(_, f)| in_words(f, &c.v));
        let mut out = json!({"v": c.v, "text": text, "from": place(&c.src)});
        if !c.q.is_empty() {
            out["q"] = json!(c.q);
        }
        out
    };
    let mut out = json!({
        "path": i.path,
        "code": i.code,
        "why": names().code(&i.code),
        "values": i.values.iter().map(one).collect::<Vec<_>>(),
    });
    if let Some((a, _)) = field {
        out["part"] = json!(names().part(pack.kind, &a.part));
        out["record"] = json!(a.name);
        out["name"] = json!(label(&a.field));
        out["of"] = json!(record_of(pack, a));
    }
    out
}

/// The path of the record a value is of, by which a person takes out the whole of it: what was
/// read as a thing may be none.
fn record_of(pack: &Pack, a: &At) -> Option<String> {
    let part = pack.kind.spec().parts.get(&a.part)?;
    (!part.one).then(|| format!("{}/{}", a.part, a.name))
}

/// A record with its values in the order of its part; `more` adds to what is told of each.
fn record_told(
    review: &Review,
    name: &str,
    part: &Part,
    r: &Record,
    more: &dyn Fn(&mut Json, &str, &Value),
) -> Json {
    let key = key_of(part, r);
    let flagged = |path: &str| {
        let of = |i: &&Item| i.path == path && i.code != ONCE;
        review.look.iter().find(of).map(|i| i.code.clone())
    };
    let value = |(field, v): (&String, &Value)| {
        let path = path_of(name, &key, field);
        let mut out = told(field, field_of(part, field)?, v);
        if let Some(code) = flagged(&path) {
            out["why"] = json!(names().code(&code));
            out["code"] = json!(code);
        }
        more(&mut out, &path, v);
        Some(out)
    };
    // From the least to the greatest, and the width before the height.
    let order = |f: &str| {
        let (name, sub) = f.split_once('.').unwrap_or((f, ""));
        (
            part.fields.names().position(|n| n == name),
            SUBS.iter().position(|s| *s == sub),
        )
    };
    let mut all: Vec<(&String, &Value)> = r.iter().collect();
    all.sort_by_key(|(f, _)| order(f));
    json!({"record": key, "values": all.into_iter().filter_map(value).collect::<Vec<_>>()})
}

/// How a person gives a value of a field, put into `out`: he chooses one of its `choices`, or
/// writes it, in its `unit`; a table of numbers he cannot write (`fixed`).
fn given(out: &mut Json, f: &Field) {
    let n = names();
    let unit = n.unit(f);
    if !unit.is_empty() {
        out["unit"] = json!(unit);
    }
    match f.kind {
        Type::Choice => {
            let all = f.choices.iter().map(|(c, _)| json!([c, n.choice(c)]));
            out["choices"] = all.collect();
        }
        Type::Axis | Type::Air | Type::Cells | Type::Points => out["fixed"] = json!(true),
        _ => {}
    }
}

/// Everything a screen shows of a pack: what a person has to settle, what he may look at, what is
/// not in its documents, and all of its values, each with the path it is put right by.
pub fn whole(pack: &Pack, review: &Review) -> Json {
    let spec = pack.kind.spec();
    let field = |path: &str| {
        let a = about(spec, path)?;
        Some((field_of(spec.parts.get(&a.part)?, &a.field)?, a))
    };
    let open = |i: &Item| {
        let mut out = item(pack, i);
        if let Some((f, _)) = field(&i.path) {
            given(&mut out, f);
        }
        out
    };
    // Of what is missing another value of the same thing tells the page.
    let must = |path: &String| {
        let mut out = json!({"path": path, "values": []});
        if let Some((f, a)) = field(path) {
            let part = spec.parts.get(&a.part)?;
            let own = pack
                .records(&a.part)
                .iter()
                .find(|r| part.one || key_of(part, r) == a.name);
            let page = own
                .into_iter()
                .flatten()
                .map(|(_, v)| place(&v.src))
                .find(|p| p["page"].is_u64());
            out["part"] = json!(names().part(pack.kind, &a.part));
            out["record"] = json!(a.name);
            out["name"] = json!(label(&a.field));
            out["from"] = json!(page);
            out["of"] = json!(record_of(pack, &a));
            given(&mut out, f);
        }
        Some(out)
    };
    let part = |(name, records): &(String, Vec<Record>)| {
        let part = spec.parts.get(name).filter(|_| !records.is_empty())?;
        let more = |out: &mut Json, path: &str, _: &Value| {
            out["path"] = json!(path);
            if let Some((f, _)) = field(path) {
                given(out, f);
            }
        };
        let all: Vec<Json> = records
            .iter()
            .map(|r| record_told(review, name, part, r, &more))
            .collect();
        Some(json!({"part": name, "name": names().part(pack.kind, name), "records": all}))
    };
    let look = review.look.iter().filter(|i| i.code != ONCE);
    let mut need: Vec<String> = Vec::new();
    for p in &review.need {
        let words = path_words(pack.kind, p);
        if !need.contains(&words) {
            need.push(words);
        }
    }
    // What a document only draws is looked at on its page.
    let drawn = |c: &Candidate| {
        let curve = c.v.as_str().unwrap_or_default();
        json!({"name": names().curve(curve), "from": place(&c.src), "q": c.q})
    };
    json!({
        "pack": pack.pack,
        "what": names().kind(pack.kind),
        "maker": pack.maker,
        "series": pack.series,
        "status": pack.status,
        "sha256": pack.sha256(),
        "values": pack.count(),
        "sources": pack.sources,
        "todo": review.open.iter().map(open).chain(review.must.iter().filter_map(must)).collect::<Vec<_>>(),
        "look": look.map(open).collect::<Vec<_>>(),
        "need": need,
        "curves": review.curves.iter().map(drawn).collect::<Vec<_>>(),
        "unread": review.unread,
        "parts": pack.parts.iter().filter_map(part).collect::<Vec<_>>(),
    })
}

/// The records of a part with their values, from the one `from`, or the one of that name.
pub fn part(
    pack: &Pack,
    review: &Review,
    name: &str,
    record: Option<&str>,
    from: usize,
) -> Option<Json> {
    let part = pack.kind.spec().parts.get(name)?;
    let records = pack.records(name);
    let own: Vec<&Record> = match record {
        Some(r) => records.iter().filter(|x| key_of(part, x) == r).collect(),
        None => records.iter().collect(),
    };
    if own.is_empty() && record.is_some() {
        return None;
    }
    let most = if part.matrix { TABLES } else { RECORDS };
    // One table of capacities is told whole.
    let more = |out: &mut Json, _: &str, v: &Value| {
        if part.matrix && record.is_some() {
            out["v"] = v.v.clone();
        }
    };
    let one = |r: &&Record| record_told(review, name, part, r, &more);
    let shown: Vec<Json> = own.iter().skip(from).take(most).map(one).collect();
    let mut out = json!({
        "pack": pack.pack,
        "part": name,
        "name": names().part(pack.kind, name),
        "of": own.len(),
        "records": shown,
        "sources": pack.sources,
    });
    if from + most < own.len() {
        out["next"] = json!(from + most);
    }
    Some(out)
}
