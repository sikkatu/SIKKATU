// SPDX-License-Identifier: AGPL-3.0-or-later
//! What several readers have read of the documents of a pack, put together.
//!
//! No reader writes a number: each says which table is of which part and what its rows and
//! columns are, and the program takes the values from the page ([`crate::take`]). The first reader
//! is the program with its words ([`crate::words`]), the second the language model
//! ([`crate::ask`]), asked once more in other words where the two do not say the same. A value two
//! readers have taken from one place, or that stands in two places alike, is taken; one that is
//! printed otherwise in two places, or that two readers have read otherwise, is not: a person
//! says which it is.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

use crate::charts::Isoline;
use crate::check::figure;
use crate::doc::Doc;
use crate::kinds::{KindSpec, Part, Type};
use crate::pack::{at, Pack, OWNER};
use crate::review::Review;
use crate::sheet::Reading;
use crate::take::{key_of, take, value, Record, Taken, Value, HOLE, ORDER, RANGE, UNIT};
use crate::{matrix, printed, words};

/// Two readers have read one place otherwise.
pub const READINGS: &str = "vendor-readings";
/// Two places print it otherwise.
pub const CONFLICT: &str = "vendor-conflict";
/// Only one reader has seen it.
pub const ONCE: &str = "vendor-once";

/// Who has read a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reader {
    /// The program, by the words of its data.
    Words,
    /// The language model, looking at the tables.
    Model,
    /// The same, asked again in other words.
    Again,
    /// The drawing of a chart: the factor of its line stands at both ends of it.
    Drawing,
}

/// A table of a document, read for a part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub grid: usize,
    pub reading: Reading,
}

/// A value the text says, outside of tables.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub part: String,
    pub field: String,
    pub value: Value,
    /// Another reader has looked at the text and has not found it.
    pub alone: bool,
}

/// Where a value was read: the document, and its table or none for the text.
pub type At = (usize, Option<usize>);

/// A value as one or more readers have read it at one place.
#[derive(Clone, Debug, PartialEq)]
pub struct Claim {
    pub value: Value,
    pub by: BTreeSet<Reader>,
    pub at: At,
    /// What is wrong with it.
    pub flag: Option<&'static str>,
}

/// A record as it is read: its name and all that was said of its fields.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub name: String,
    pub fields: BTreeMap<String, Vec<Claim>>,
}

/// A value nobody has settled, or one to look at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// `items/MV6-R252WV2RN1/gas_mm`.
    pub path: String,
    pub code: String,
    /// What was read, the likeliest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Candidate>,
}

/// One of the values of an [`Item`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub v: Json,
    pub src: String,
    pub q: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by: Vec<Reader>,
}

/// The records of every part, in the order of the kind.
pub type Parts = Vec<(String, Vec<Record>)>;

/// What the readers agree on, and what not.
#[derive(Clone, Debug, Default)]
pub struct Settled {
    pub parts: Parts,
    /// Not in the pack until a person says what it is.
    pub open: Vec<Item>,
    /// In the pack, for a person to look at.
    pub look: Vec<Item>,
}

/// The tables of the document the words of the data are in.
pub fn by_words(spec: &KindSpec, doc: &Doc) -> Vec<Use> {
    let mut out = Vec::new();
    for (name, part) in spec.parts.iter() {
        let mut full: Vec<Use> = Vec::new();
        let mut more: Vec<(Use, Vec<String>)> = Vec::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        for grid in 0..doc.grids.len() {
            let place = doc.place(grid);
            let Some((mut reading, _)) = words::read(part, &place) else {
                continue;
            };
            reading.part = name.to_string();
            let own: Vec<String> = take(part, &reading, &place)
                .records
                .iter()
                .map(|r| key_of(part, r))
                .collect();
            let adds = words::adds(part, &reading);
            let one = Use { grid, reading };
            match adds {
                true => more.push((one, own)),
                false => {
                    names.extend(own);
                    full.push(one);
                }
            }
        }
        // A table that lacks what a record cannot do without goes on from others about the same
        // things, or is of the one thing the document is about.
        let alone = names.is_empty();
        let single = part.named().is_some() && (doc.model.is_some() || alone);
        let of_them = |own: &Vec<String>| match own.iter().all(String::is_empty) {
            true => single && names.len() < 2,
            false => alone || own.iter().any(|n| names.contains(n)),
        };
        full.extend(
            more.into_iter()
                .filter(|(_, own)| of_them(own))
                .map(|(u, _)| u),
        );
        full.sort_by_key(|u| u.grid);
        out.extend(full);
    }
    out
}

/// What the text says by the words of the data.
pub fn said_by_words(spec: &KindSpec, doc: &Doc) -> Vec<Said> {
    let free = |page: u32, i: usize| !doc.in_table(page, i);
    let mut out = Vec::new();
    for (name, part) in spec.parts.iter() {
        for (field, value, _) in words::in_text(part, &doc.id, &doc.pages, &free, doc.mark) {
            out.push(Said {
                part: name.to_string(),
                field,
                value,
                alone: false,
            });
        }
    }
    out
}

/// All that was read, by parts and records.
#[derive(Clone, Debug, Default)]
pub struct Book {
    parts: Vec<(String, Vec<Entry>)>,
}

/// Whether two names are of one thing: a space or the size of a letter tells no difference.
fn same_name(a: &str, b: &str) -> bool {
    let bare = |t: &str| t.split_whitespace().collect::<String>().to_uppercase();
    bare(a) == bare(b)
}

impl Book {
    pub fn new(spec: &KindSpec) -> Book {
        let parts = spec
            .parts
            .names()
            .map(|n| (n.to_string(), Vec::new()))
            .collect();
        Book { parts }
    }

    /// What a pack says already, before another document is added to it: what was agreed on stands
    /// as read by two, what was read by one as read by one, what is open as it was read.
    pub fn of_pack(pack: &Pack, review: Option<&Review>) -> Book {
        let spec = pack.kind.spec();
        let mut book = Book::new(spec);
        let doc = |src: &str| {
            let id = src.split(':').next().unwrap_or_default();
            pack.sources
                .iter()
                .position(|s| s.id == id)
                .unwrap_or(usize::MAX)
        };
        let two = BTreeSet::from([Reader::Words, Reader::Model]);
        let (open, look) = review.map_or((&[][..], &[][..]), |r| (&r.open[..], &r.look[..]));
        let one = |value: &Value, by: BTreeSet<Reader>, flag| Claim {
            at: (doc(&value.src), None),
            value: value.clone(),
            by,
            flag,
        };
        for (name, records) in &pack.parts {
            let part = spec.parts.get(name).expect("a part of its kind");
            for r in records {
                let key = key_of(part, r);
                for (field, v) in r {
                    let path = path_of(name, &key, field);
                    let said = look.iter().find(|i| i.path == path && i.code == ONCE);
                    let by = said
                        .and_then(|i| i.values.first())
                        .map(|c| c.by.iter().copied().collect());
                    let flag = look
                        .iter()
                        .find(|i| i.path == path)
                        .and_then(|i| [UNIT, ORDER, HOLE].into_iter().find(|f| i.code == *f));
                    book.claim(
                        name,
                        &key,
                        field,
                        one(v, by.unwrap_or_else(|| two.clone()), flag),
                    );
                }
            }
        }
        for i in open {
            let Some(at) = at(spec, &i.path) else {
                continue;
            };
            let flag = [RANGE, ONCE].into_iter().find(|f| i.code == *f);
            for c in &i.values {
                let v = value(c.v.clone(), &c.src, &c.q, None);
                book.claim(
                    &at.part,
                    &at.name,
                    &at.field,
                    one(&v, c.by.iter().copied().collect(), flag),
                );
            }
        }
        book
    }

    fn entries(&mut self, part: &str) -> &mut Vec<Entry> {
        let i = self
            .parts
            .iter()
            .position(|(n, _)| n == part)
            .expect("a part of the kind");
        &mut self.parts[i].1
    }

    fn claim(&mut self, part: &str, name: &str, field: &str, one: Claim) {
        let all = self.entries(part);
        let i = all
            .iter()
            .position(|e| same_name(&e.name, name))
            .unwrap_or_else(|| {
                all.push(Entry {
                    name: name.to_string(),
                    fields: BTreeMap::new(),
                });
                all.len() - 1
            });
        let claims = all[i].fields.entry(field.to_string()).or_default();
        let same = claims.iter_mut().find(|c| {
            c.at == one.at && c.value.v == one.value.v && c.flag.is_some() == one.flag.is_some()
        });
        match same {
            Some(c) => {
                c.by.extend(one.by);
                c.value.when = c.value.when.take().or(one.value.when);
            }
            None => claims.push(one),
        }
    }

    /// What the reader `by` has read of the document `d`.
    pub fn add(
        &mut self,
        spec: &KindSpec,
        d: usize,
        doc: &Doc,
        by: Reader,
        uses: &[Use],
        said: &[Said],
    ) {
        for (name, part) in spec.parts.iter() {
            let own = uses.iter().filter(|u| u.reading.part == name);
            let taken: Vec<(usize, Taken)> = own
                .map(|u| (u.grid, take(part, &u.reading, &doc.place(u.grid))))
                .collect();
            for (grid, record, remarks) in records(part, doc, taken) {
                let key = key_of(part, &record);
                let one = |value: Value, flag| Claim {
                    value,
                    by: BTreeSet::from([by]),
                    at: (d, Some(grid)),
                    flag,
                };
                for (field, code, v) in &remarks {
                    self.claim(name, &key, field, one(v.clone(), Some(*code)));
                }
                for (field, v) in record {
                    if !remarks.iter().any(|(f, _, r)| *f == field && r.v == v.v) {
                        self.claim(name, &key, &field, one(v, None));
                    }
                }
            }
            for s in said.iter().filter(|s| s.part == name) {
                // What the text says is of the one thing the document is about.
                let key = match (part.one, doc.called()) {
                    (false, Some((model, _))) => model.to_string(),
                    _ => String::new(),
                };
                let one = Claim {
                    value: s.value.clone(),
                    by: BTreeSet::from([by]),
                    at: (d, None),
                    flag: s.alone.then_some(ONCE),
                };
                self.claim(name, &key, &s.field, one);
            }
        }
    }

    /// The lines of the charts of the document `d`.
    pub fn draw(&mut self, spec: &KindSpec, d: usize, doc: &Doc) {
        for (name, part) in spec.parts.iter().filter(|(_, p)| !p.chart.is_empty()) {
            for (page, chart) in &doc.charts {
                let title = chart.title.to_lowercase();
                if part.chart.found(&title).is_none() {
                    continue;
                }
                for l in &chart.lines {
                    let src = format!("{}:{page}:{}", doc.id, figure(&chart.title));
                    let Some(record) = line(part, l, &chart.title, &src) else {
                        continue;
                    };
                    let key = key_of(part, &record);
                    let by = BTreeSet::from([Reader::Words]);
                    let more = l.twice.then_some(Reader::Drawing);
                    for (field, value) in record {
                        let one = Claim {
                            value,
                            by: by.iter().copied().chain(more).collect(),
                            at: (d, None),
                            flag: None,
                        };
                        self.claim(name, &key, &field, one);
                    }
                }
            }
        }
    }

    /// The tables with a value only one reader has seen, or that two have read otherwise: these
    /// are looked at once more.
    pub fn doubtful(&self) -> BTreeSet<(At, String)> {
        let mut out = BTreeSet::new();
        for (part, entries) in &self.parts {
            for claims in entries.iter().flat_map(|e| e.fields.values()) {
                for c in claims.iter().filter(|c| c.by.len() < 2 && c.at.1.is_some()) {
                    out.insert((c.at, part.clone()));
                }
            }
        }
        out
    }

    /// What is agreed on.
    pub fn settle(self, spec: &KindSpec) -> Settled {
        let mut out = Settled::default();
        for (part, entries) in self.parts {
            let fields = spec.parts.get(&part).map(|p| &p.fields);
            let drawn = |field: &str| {
                fields
                    .and_then(|f| f.get(field))
                    .is_some_and(|f| f.kind == Type::Points)
            };
            let mut records = Vec::new();
            for e in entries {
                let mut record = Record::new();
                for (field, claims) in e.fields {
                    let path = path_of(&part, &e.name, &field);
                    let (taken, open, look) = settled(&path, claims, drawn(&field));
                    if let Some(v) = taken {
                        record.insert(field, v);
                    }
                    out.open.extend(open);
                    out.look.extend(look);
                }
                if !record.is_empty() {
                    records.push(record);
                }
            }
            out.parts.push((part, records));
        }
        out.look
            .retain(|i| i.code != UNIT || !told_by_items(&out.parts, &i.path));
        out
    }
}

/// `items/MS01/N1-D/size_mm/w`: the part, the name of the record, the field. A record of a part
/// that has only one has no name.
pub fn path_of(part: &str, name: &str, field: &str) -> String {
    let field = field.replace('.', "/");
    match name.is_empty() {
        true => format!("{part}/{field}"),
        false => format!("{part}/{name}/{field}"),
    }
}

/// Whether the unit of a table of capacities that prints none is told by the unit it is of: one of
/// its numbers is the capacity the specification gives in kilowatts.
fn told_by_items(parts: &Parts, path: &str) -> bool {
    let of = |name: &str| parts.iter().find(|(n, _)| n == name).map(|(_, r)| r);
    let all = |v: &Json| -> Vec<f64> {
        let rows = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Json::as_array);
        rows.flatten().filter_map(Json::as_f64).collect()
    };
    let same = |a: &Value, b: &Value| {
        a.v.as_str()
            .zip(b.v.as_str())
            .is_some_and(|(a, b)| same_name(a, b))
    };
    let mut own = parts
        .iter()
        .filter(|(n, _)| path.starts_with(&format!("{n}/")));
    let of_record = |(name, records): &(String, Vec<Record>)| {
        let model = |r: &&Record| {
            let m = r.get("model").and_then(|m| m.v.as_str());
            m.is_some_and(|m| path.starts_with(&format!("{name}/{m}/")))
        };
        let record = records.iter().find(model)?;
        let items = of("items")?;
        let item = items
            .iter()
            .find(|i| i.get("model").is_some_and(|m| same(m, &record["model"])))?;
        let kw = item.get("cooling_kw")?.v.as_f64()?;
        // The sensible part is told by the total one beside it.
        Some(record.get("tc_kw").is_some_and(|v| all(&v.v).contains(&kw)))
    };
    own.any(|p| of_record(p).unwrap_or(false))
}

/// A line of a chart as a record of the part.
fn line(part: &Part, l: &Isoline, title: &str, src: &str) -> Option<Record> {
    let mut out = Record::new();
    let quote = format!("{title} | {}", printed::as_json(l.rate));
    for (name, f) in part.fields.iter() {
        let v = match f.kind {
            Type::Choice => json!(words::choice(f, title)?),
            Type::Points => {
                let point = |p: &[f64; 2]| json!([printed::as_json(p[0]), printed::as_json(p[1])]);
                Json::Array(l.points.iter().map(point).collect())
            }
            _ => printed::as_json(l.rate),
        };
        out.insert(name.to_string(), value(v, src, &quote, None));
    }
    Some(out)
}

/// The records of the tables of a part, each with what is wrong in it.
type Read = (usize, Record, Vec<(String, &'static str, Value)>);

fn records(part: &Part, doc: &Doc, taken: Vec<(usize, Taken)>) -> Vec<Read> {
    let mut out: Vec<Read> = Vec::new();
    for (grid, t) in taken {
        let mut remarks = t.remarks;
        for mut record in t.records {
            // A sheet of the one thing a document is about does not name it.
            let known = part.key.iter().any(|k| record.contains_key(k));
            if let (Some(field), Some((model, page))) =
                (part.named().filter(|_| !known), doc.called())
            {
                if !record.contains_key(field) {
                    let src = format!("{}:{page}:cover", doc.id);
                    record.insert(field.to_string(), value(json!(model), &src, model, None));
                }
            }
            let bare = |r: &Record| {
                let mut r = r.clone();
                r.retain(|k, _| part.ident().any(|i| i == k));
                key_of(part, &r)
            };
            let own = bare(&record);
            // What is wrong is named by the record as it was before.
            let (mine, rest): (Vec<_>, Vec<_>) = remarks
                .into_iter()
                .partition(|r| r.record == own || r.record.is_empty());
            remarks = rest;
            let mine: Vec<(String, &'static str, Value)> = mine
                .into_iter()
                .map(|r| (r.field, r.code, r.value))
                .collect();
            if part.matrix {
                // A table that goes on over the page.
                let last = out.iter_mut().rev().find(|(_, r, _)| bare(r) == own);
                if let Some((_, r, m)) = last {
                    if let Some(whole) = matrix::joined(part, r, &record) {
                        *r = whole;
                        m.extend(mine);
                        continue;
                    }
                }
            }
            out.push((grid, record, mine));
        }
    }
    out
}

/// How many figures stand after the mark of a number.
fn figures(v: &Json) -> usize {
    let t = v.to_string();
    t.split_once('.')
        .filter(|_| v.is_number())
        .map_or(0, |(_, f)| f.len())
}

/// Whether two printed values are one: the same, or one the other rounded (`1.405` and `1.41`,
/// `9.52` and `9.53` of a tube of three eighths of an inch).
fn alike(a: &Json, b: &Json) -> bool {
    let (Some(x), Some(y)) = (a.as_f64(), b.as_f64()) else {
        return a == b;
    };
    let step = (0..figures(a).min(figures(b))).fold(1.0, |s, _| s / 10.0);
    let near = (x - y).abs();
    x == y
        || (near <= 0.0061 * x.abs().max(y.abs())
            && near <= 0.501 * step
            && figures(a) != figures(b))
        || (near < 0.0101 && x.min(y) > 6.0 && figures(a) == 2 && figures(b) == 2)
}

/// Whether two lines are one: the same chart is drawn anew in another edition, a hair beside.
fn alike_drawn(a: &Json, b: &Json) -> bool {
    let all = |v: &Json| -> Vec<f64> {
        let points = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Json::as_array);
        points.flatten().filter_map(Json::as_f64).collect()
    };
    let (a, b) = (all(a), all(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1.0)
}

/// One field of a record: its value when it has one, what is open, what to look at.
fn settled(
    path: &str,
    claims: Vec<Claim>,
    drawn: bool,
) -> (Option<Value>, Option<Item>, Vec<Item>) {
    let alike = if drawn { alike_drawn } else { alike };
    let mut groups: Vec<(Json, Vec<Claim>)> = Vec::new();
    for c in claims {
        match groups
            .iter_mut()
            .find(|(v, all)| alike(v, &c.value.v) && all[0].flag == c.flag)
        {
            // The number printed with more figures is the one that was rounded elsewhere.
            Some((v, all)) if figures(&c.value.v) > figures(v) => {
                *v = c.value.v.clone();
                all.insert(0, c);
            }
            Some((_, all)) => all.push(c),
            None => groups.push((c.value.v.clone(), vec![c])),
        }
    }
    let readers = |all: &[Claim]| all.iter().map(|c| c.by.len()).max().unwrap_or(0);
    // Read twice at one place, or printed alike at two.
    let strong = |all: &[Claim]| readers(all) > 1 || all.len() > 1;
    groups.sort_by_key(|(_, all)| std::cmp::Reverse((readers(all), all.len())));
    let candidate = |all: &Vec<Claim>| {
        let c = &all[0];
        let mut by: BTreeSet<Reader> = BTreeSet::new();
        all.iter().for_each(|c| by.extend(&c.by));
        Candidate {
            v: c.value.v.clone(),
            src: c.value.src.clone(),
            q: c.value.q.clone(),
            by: by.into_iter().collect(),
        }
    };
    let item = |code: &str, groups: &[(Json, Vec<Claim>)]| Item {
        path: path.to_string(),
        code: code.to_string(),
        values: groups.iter().map(|(_, all)| candidate(all)).collect(),
    };
    let bad = |flag: Option<&'static str>| [RANGE, ONCE].into_iter().find(|f| flag == Some(*f));
    let (wrong, good): (Vec<_>, Vec<_>) = groups
        .into_iter()
        .partition(|(_, all)| bad(all[0].flag).is_some());
    if good.is_empty() {
        let code = bad(wrong[0].1[0].flag).unwrap_or(RANGE);
        return (None, Some(item(code, &wrong)), Vec::new());
    }
    // What a person has given stands, whatever another document prints.
    if let Some((_, all)) = good
        .iter()
        .find(|(_, all)| all.iter().any(|c| c.value.src == OWNER))
    {
        let own = all
            .iter()
            .find(|c| c.value.src == OWNER)
            .map(|c| c.value.clone());
        let look = if good.len() > 1 {
            vec![item(CONFLICT, &good)]
        } else {
            Vec::new()
        };
        return (own, None, look);
    }
    let sure = good.iter().filter(|(_, all)| strong(all)).count();
    let place = good[0].1[0].at;
    let one_place = good.iter().flat_map(|(_, all)| all).all(|c| c.at == place);
    let code = if one_place { READINGS } else { CONFLICT };
    if good.len() > 1 && sure != 1 {
        return (None, Some(item(code, &good)), Vec::new());
    }
    let mut look = Vec::new();
    let all = &good[0].1;
    if good.len() > 1 {
        look.push(item(code, &good));
    } else if !strong(all) {
        look.push(item(ONCE, &good));
    }
    if let Some(code) = all[0].flag {
        look.push(item(code, &good));
    }
    let same = |v: &Json| good.iter().any(|(g, _)| alike(g, v));
    for (code, all) in [RANGE, ONCE].map(|code| {
        let of = wrong
            .iter()
            .filter(|(v, all)| all[0].flag == Some(code) && !same(v));
        (code, of.cloned().collect::<Vec<_>>())
    }) {
        if !all.is_empty() {
            look.push(item(code, &all));
        }
    }
    let mut v = all[0].value.clone();
    for c in &all[1..] {
        v.when = v.when.take().or(c.value.when.clone());
        let src = &c.value.src;
        if *src != v.src && !v.also.contains(src) {
            v.also.push(src.clone());
        }
    }
    (Some(v), None, look)
}
