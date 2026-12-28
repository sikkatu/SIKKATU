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
use std::f64::consts::PI;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

use crate::charts::Isoline;
use crate::check::figure;
use crate::doc::Doc;
use crate::kinds::{KindSpec, Part, Type};
use crate::pack::{at, Pack, OWNER};
use crate::review::Review;
use crate::sheet::Reading;
use crate::take::{key_of, take, value, Record, Remark, Taken, Value, HOLE, ORDER, RANGE, UNIT};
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
                .iter()
                .map(|(r, _)| key_of(part, r))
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
    /// The rows of which their reader has not told what they are of.
    waiting: Vec<Waiting>,
    /// What each reader has made of a table it has taken for a part.
    tables: BTreeMap<(usize, usize, String, Reader), Rows>,
    /// The records that are called by the series of a document: the part, the document, the name.
    series: BTreeSet<(String, usize, String)>,
    /// The name of a thing of which only the text speaks, as the document tells it.
    covers: BTreeMap<String, Value>,
}

/// A row without the name of what it is of.
#[derive(Clone, Debug)]
struct Waiting {
    part: String,
    d: usize,
    by: Reader,
    row: Row,
}

/// The rows of a table, or its columns, that are records of a part: those with a name, and those
/// of which nobody can tell what they are of.
#[derive(Clone, Copy, Debug, Default)]
struct Rows {
    named: usize,
    nameless: usize,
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
        Book {
            parts,
            ..Book::default()
        }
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

    /// Puts down all that a row says.
    fn row(&mut self, part: &Part, name: &str, d: usize, by: Reader, row: Row) {
        let key = key_of(part, &row.record);
        let one = |value: Value, flag| Claim {
            value,
            by: BTreeSet::from([by]),
            at: (d, Some(row.grid)),
            flag,
        };
        for r in &row.remarks {
            self.claim(name, &key, &r.field, one(r.value.clone(), Some(r.code)));
        }
        for (field, v) in row.record {
            let told = |r: &Remark| r.field == field && r.value.v == v.v;
            if !row.remarks.iter().any(told) {
                self.claim(name, &key, &field, one(v, None));
            }
        }
        let of = (d, row.grid, name.to_string(), by);
        self.tables.entry(of).or_default().named += 1;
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
            for row in rows(part, doc, taken) {
                if row.series {
                    let own = (name.to_string(), d, key_of(part, &row.record));
                    self.series.insert(own);
                }
                match part.unnamed(|k| row.record.contains_key(k)).is_empty() {
                    true => self.row(part, name, d, by, row),
                    false => self.waiting.push(Waiting {
                        part: name.to_string(),
                        d,
                        by,
                        row,
                    }),
                }
            }
            for s in said.iter().filter(|s| s.part == name) {
                // What the text says is of the one thing the document is about.
                let key = match (part.one, called(part, doc)) {
                    (true, _) => String::new(),
                    (false, Some((model, cover))) => {
                        if doc.model.is_none() {
                            self.series.insert((name.to_string(), d, model.clone()));
                        }
                        self.covers.entry(model.clone()).or_insert(cover);
                        model
                    }
                    (false, None) => continue,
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

    /// Finds what the rows without a name are of, once all readers are through: a table that says
    /// the size alone means the one model of that size. Numbers of which nobody can tell what
    /// they are of are none.
    pub fn join(&mut self, spec: &KindSpec) {
        for mut w in std::mem::take(&mut self.waiting) {
            let part = spec.parts.get(&w.part).expect("a part of the kind");
            let of = |alias: &String| {
                let own = &w.row.record.get(alias)?.v;
                let has = |e: &&Entry| {
                    let all = e.fields.get(alias).into_iter().flatten();
                    all.into_iter().any(|c| c.value.v == *own)
                };
                let (_, all) = self.parts.iter().find(|(n, _)| *n == w.part)?;
                let mut all = all.iter().filter(has);
                let one = all.next().filter(|_| all.next().is_none())?;
                one.fields
                    .get(part.named()?)?
                    .first()
                    .map(|c| c.value.clone())
            };
            let alias = part.alias.as_ref();
            // A size of which there is no model is of something else: a system of several units.
            let sized = |alias: &String| {
                let own = self.parts.iter().filter(|(n, _)| *n == w.part);
                let mut all = own.flat_map(|(_, all)| all);
                w.row.record.contains_key(alias) && all.any(|e| e.fields.contains_key(alias))
            };
            match (alias.and_then(of), part.named()) {
                (Some(model), Some(field)) => {
                    w.row.record.insert(field.to_string(), model);
                    self.row(part, &w.part, w.d, w.by, w.row);
                }
                _ if alias.is_some_and(sized) => {}
                _ => {
                    let of = (w.d, w.row.grid, w.part, w.by);
                    self.tables.entry(of).or_default().nameless += 1;
                }
            }
        }
        for (part, d, name) in std::mem::take(&mut self.series) {
            self.part_series(&part, d, &name);
        }
    }

    /// The series is none of its units: where the document gives them names of their own, what a
    /// table says of the series is of nobody knows which of them, and what the text says is of
    /// them all.
    fn part_series(&mut self, part: &str, d: usize, name: &str) {
        let all = self.entries(part);
        let of = |e: &Entry| e.fields.values().flatten().map(|c| c.at.0).collect();
        let docs: Vec<BTreeSet<usize>> = all.iter().map(of).collect();
        let own = all.iter().position(|e| same_name(&e.name, name));
        let Some(own) = own.filter(|i| docs[*i] == [d].into()) else {
            return;
        };
        let units: Vec<usize> = (0..all.len())
            .filter(|i| *i != own && docs[*i].contains(&d))
            .collect();
        if units.is_empty() {
            return;
        }
        let series = std::mem::take(&mut all[own].fields);
        let mut lost: BTreeSet<(usize, Reader)> = BTreeSet::new();
        for (field, claims) in series {
            for c in claims {
                match c.at.1 {
                    Some(grid) => lost.extend(c.by.iter().map(|by| (grid, *by))),
                    None => units.iter().for_each(|i| {
                        all[*i]
                            .fields
                            .entry(field.clone())
                            .or_default()
                            .push(c.clone());
                    }),
                }
            }
        }
        all.remove(own);
        for (grid, by) in lost {
            let of = (d, grid, part.to_string(), by);
            let rows = self.tables.entry(of).or_default();
            rows.named = rows.named.saturating_sub(1);
            rows.nameless += 1;
        }
    }

    /// The tables of the document `d` that somebody has taken for a part, and of most of whose
    /// rows nobody could tell what they are of.
    pub fn nameless(&self, d: usize) -> BTreeSet<usize> {
        let own = || self.tables.iter().filter(|((of, ..), _)| *of == d);
        let read = own().filter(|(_, r)| r.named > 0 && r.named >= r.nameless);
        let read: BTreeSet<usize> = read.map(|((_, grid, ..), _)| *grid).collect();
        let all = own().map(|((_, grid, ..), _)| *grid);
        all.filter(|grid| !read.contains(grid)).collect()
    }

    /// The tables with a value only one reader has seen, or that two have read otherwise, or whose
    /// rows nobody has named: these are looked at once more.
    pub fn doubtful(&self) -> BTreeSet<(At, String)> {
        let mut named: BTreeMap<(At, String), usize> = BTreeMap::new();
        for ((d, grid, part, _), rows) in &self.tables {
            *named.entry(((*d, Some(*grid)), part.clone())).or_default() += rows.named;
        }
        let nameless = named.into_iter().filter(|(_, n)| *n == 0);
        let mut out: BTreeSet<(At, String)> = nameless.map(|(at, _)| at).collect();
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
        for (name, entries) in self.parts {
            let part = spec.parts.get(&name).expect("a part of the kind");
            let ident = |field: &str| part.ident().any(|i| i == field);
            let kind = |field: &str| part.fields.get(field).map(|f| f.kind);
            let mut records = Vec::new();
            for e in entries {
                let mut record = Record::new();
                let size = |k: &str| Some((k.to_string(), e.fields.get(k)?[0].value.v.as_f64()?));
                let known: BTreeMap<String, f64> = part.ident().filter_map(size).collect();
                let mut fields = e.fields;
                let mut shown = false;
                for (field, claims) in &mut fields {
                    shown |= fit(part, &known, field, claims);
                }
                if shown {
                    // The size itself is in its unit then.
                    let size = |k: &String| part.key.contains(k) && known.contains_key(k);
                    let own = fields
                        .iter_mut()
                        .filter(|(k, _)| size(k))
                        .flat_map(|(_, all)| all);
                    own.for_each(|c| c.flag = c.flag.filter(|f| *f != UNIT));
                }
                fields.retain(|_, all| !all.is_empty());
                for (field, claims) in fields {
                    let path = path_of(&name, &e.name, &field);
                    // It is this record by its name: a space more in another table is no other.
                    let known = ident(&field).then(|| claims[0].value.clone());
                    let (taken, open, mut look) = settled(&path, claims, kind(&field));
                    let taken = match known {
                        Some(name) => {
                            look.retain(|i| ![CONFLICT, READINGS].contains(&&i.code[..]));
                            Some(taken.filter(|v| v.v == name.v).unwrap_or(name))
                        }
                        None => {
                            out.open.extend(open);
                            taken
                        }
                    };
                    out.look.extend(look);
                    record.extend(taken.map(|v| (field, v)));
                }
                // What only the text speaks of has its name from the cover.
                let named = part.named().filter(|n| !record.contains_key(*n));
                if let (Some(field), Some(v)) = (named, self.covers.get(&e.name)) {
                    record.insert(field.to_string(), v.clone());
                }
                if !record.is_empty() {
                    records.push(record);
                }
            }
            out.parts.push((name, records));
        }
        out.look
            .retain(|i| i.code != UNIT || !told_by_items(&out.parts, &i.path));
        out
    }
}

/// Weighs anew what nobody has settled in a draft: a program that knows more of what is one value
/// than the one that has read the document asks less.
pub fn settle_again(pack: &mut Pack, review: &mut Review) {
    let spec = pack.kind.spec();
    let mut left: Vec<Item> = Vec::new();
    for i in std::mem::take(&mut review.open) {
        let Some(place) = at(spec, &i.path) else {
            continue;
        };
        let part = spec.parts.get(&place.part).expect("it was found by it");
        let flag = [RANGE, ONCE].into_iter().find(|f| i.code == *f);
        let claim = |c: &Candidate| Claim {
            value: value(c.v.clone(), &c.src, &c.q, None),
            by: c.by.iter().copied().collect(),
            at: (0, None),
            flag,
        };
        let mut claims: Vec<Claim> = i.values.iter().map(claim).collect();
        fit(part, &pack.known(&place), &place.field, &mut claims);
        if claims.is_empty() {
            continue;
        }
        let kind = part.fields.get(&place.field).map(|f| f.kind);
        let (taken, open, look) = settled(&i.path, claims, kind);
        match taken {
            Some(v) if part.ident().any(|k| k == place.field) => drop(v),
            Some(v) => match pack.put(&place, v) {
                true => review.look.extend(look),
                false => left.push(i),
            },
            None => left.extend(open.map(|open| Item {
                code: i.code,
                ..open
            })),
        }
    }
    review.open = left;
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

/// The one thing a document is about as the name of a record of the part, when records are told
/// by such.
fn called(part: &Part, doc: &Doc) -> Option<(String, Value)> {
    let (model, page) = doc.called().filter(|_| part.named().is_some())?;
    let src = format!("{}:{page}:cover", doc.id);
    Some((model.to_string(), value(json!(model), &src, model, None)))
}

/// A record of a table with what is wrong in it.
#[derive(Clone, Debug)]
struct Row {
    grid: usize,
    record: Record,
    remarks: Vec<Remark>,
    /// It has no name of its own, and the document names only a series.
    series: bool,
}

/// Whether rows without a name can all be of one thing: none says of it what another says
/// otherwise.
fn agree(part: &Part, taken: &Taken) -> bool {
    let mut all: BTreeMap<(String, &str), &Json> = BTreeMap::new();
    let bare = |r: &&(Record, Vec<Remark>)| !part.key.iter().any(|k| r.0.contains_key(k));
    taken.iter().filter(bare).all(|(record, _)| {
        let group = key_of(part, record);
        let mut own = record.iter();
        own.all(|(field, v)| *all.entry((group.clone(), field)).or_insert(&v.v) == &v.v)
    })
}

/// The rows of the tables of a part.
fn rows(part: &Part, doc: &Doc, taken: Vec<(usize, Taken)>) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for (grid, taken) in taken {
        // A sheet of the one thing a document is about does not name it. A table that gives a
        // number for each of several is not of one.
        let cover = called(part, doc).filter(|_| agree(part, &taken));
        let cover = cover.map(|(_, v)| v);
        for (mut record, remarks) in taken {
            let known = part.key.iter().any(|k| record.contains_key(k));
            let field = part.named().filter(|_| !known);
            let cover = field.zip(cover.as_ref());
            if let Some((field, cover)) = cover {
                record.insert(field.to_string(), cover.clone());
            }
            let series = cover.is_some() && doc.model.is_none();
            if part.matrix {
                // A table that goes on over the page.
                let own = key_of(part, &record);
                let same = |r: &&mut Row| key_of(part, &r.record) == own;
                if let Some(r) = out.iter_mut().rev().find(same) {
                    if let Some(whole) = matrix::joined(part, &r.record, &record) {
                        r.record = whole;
                        r.remarks.extend(remarks);
                        continue;
                    }
                }
            }
            out.push(Row {
                grid,
                record,
                remarks,
                series,
            });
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

/// So much of a number, and no more, one printing of it may be from another: a maker rounds the
/// weight of one tube to 0.308 in a table and to 0.309 in the next.
const HAIR: f64 = 0.0061;

/// Whether two printed values are one.
fn alike(kind: Option<Type>, a: &Json, b: &Json) -> bool {
    match (a, b) {
        _ if a == b => true,
        _ if kind == Some(Type::Points) => alike_drawn(a, b),
        // `220-240` of a column of volts and `1 phase, 220-240V, 50Hz`.
        (Json::String(a), Json::String(b)) if kind == Some(Type::Text) => {
            let dash = |c: char| {
                if "~\u{2010}\u{2011}\u{2013}\u{2014}\u{2212}".contains(c) {
                    '-'
                } else {
                    c
                }
            };
            let bare = |t: &str| -> String {
                let all = t.chars().filter(|c| !c.is_whitespace());
                all.map(dash).collect::<String>().to_lowercase()
            };
            let (a, b) = (bare(a), bare(b));
            a.contains(&b) || b.contains(&a)
        }
        // The number of one speed of a fan and those of all of them.
        (Json::Array(a), Json::Array(b)) if kind == Some(Type::List) => {
            let (few, all) = if a.len() < b.len() { (a, b) } else { (b, a) };
            let mut all = all.iter();
            few.iter().all(|x| all.any(|y| x == y))
        }
        _ => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) => (a - b).abs() <= HAIR * a.abs().max(b.abs()),
            _ => false,
        },
    }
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

/// Whether `a` says more than `b`, which is alike: the number with more figures is the one that
/// was rounded elsewhere.
fn fuller(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::String(a), Json::String(b)) => a.len() > b.len(),
        (Json::Array(a), Json::Array(b)) => a.len() > b.len(),
        _ => figures(a) > figures(b),
    }
}

/// What a metre of a tube weighs, kg, or holds, litres, by its size: what is printed is no more
/// than a little beside it.
fn by_size(part: &Part, of: &dyn Fn(&str) -> Option<f64>, field: &str) -> Option<[f64; 2]> {
    let (mm, wall) = (of("mm")?, of("wall_mm")?);
    let inner = mm - 2.0 * wall;
    let v = match field {
        "l_m" => PI / 4.0 * inner * inner / 1000.0,
        "kg_m" => PI * (mm - wall) * wall * part.metal? / 1e6,
        _ => return None,
    };
    Some([0.88 * v, 1.12 * v])
}

/// Leaves of a tube what can be of one of its size: anything else is a misprint, or a number of
/// another column, and nobody has to be asked about it. What fits is in its unit, whether a
/// heading says so or not. Whether anything has shown that.
fn fit(part: &Part, known: &BTreeMap<String, f64>, field: &str, claims: &mut Vec<Claim>) -> bool {
    let Some([least, most]) = by_size(part, &|k| known.get(k).copied(), field) else {
        return false;
    };
    let fits = |c: &Claim| {
        c.value
            .v
            .as_f64()
            .is_some_and(|v| (least..=most).contains(&v))
    };
    claims.retain(|c| fits(c) || c.value.src == OWNER);
    for c in claims.iter_mut() {
        c.flag = c.flag.filter(|f| *f != UNIT);
    }
    !claims.is_empty()
}

/// One field of a record: its value when it has one, what is open, what to look at.
fn settled(
    path: &str,
    mut claims: Vec<Claim>,
    kind: Option<Type>,
) -> (Option<Value>, Option<Item>, Vec<Item>) {
    // In the order of the documents, whichever of them was read last.
    claims.sort_by_key(|c| c.at.0);
    let bad = |flag: Option<&'static str>| [RANGE, ONCE].into_iter().find(|f| flag == Some(*f));
    let mut groups: Vec<(Json, Vec<Claim>)> = Vec::new();
    for c in claims {
        let same = |(v, all): &&mut (Json, Vec<Claim>)| {
            alike(kind, v, &c.value.v) && bad(all[0].flag) == bad(c.flag)
        };
        match groups.iter_mut().find(same) {
            Some((v, all)) if fuller(&c.value.v, v) => {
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
    // The unit one place does not tell another does.
    if let Some(code) = all[0].flag.filter(|_| all.iter().all(|c| c.flag.is_some())) {
        look.push(item(code, &good));
    }
    let same = |v: &Json| good.iter().any(|(g, _)| alike(kind, g, v));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::Kind;

    fn claim(v: Json, by: &[Reader], at: At, flag: Option<&'static str>) -> Claim {
        Claim {
            value: value(v, &format!("d1:{}:#1", at.1.unwrap_or(0) + 1), "", None),
            by: by.iter().copied().collect(),
            at,
            flag,
        }
    }

    const TWO: [Reader; 2] = [Reader::Model, Reader::Again];

    #[test]
    fn one_value_told_twice_is_no_conflict() {
        let of = |kind: Type, all: [Json; 2], flag| {
            let [a, b] = all;
            let claims = vec![
                claim(a, &TWO, (0, Some(1)), None),
                claim(b, &TWO, (0, Some(2)), flag),
            ];
            let (v, open, look) = settled("x", claims, Some(kind));
            assert_eq!((v.is_none(), look.len()), (open.is_some(), 0));
            v.map(|v| v.v)
        };
        let n = Type::Number;
        // The second table does not say in what unit it is.
        assert_eq!(
            of(n, [json!(22.4), json!(22.4)], Some(UNIT)),
            Some(json!(22.4))
        );
        // Rounded otherwise, and a hair beside.
        assert_eq!(of(n, [json!(1.41), json!(1.405)], None), Some(json!(1.405)));
        assert_eq!(
            of(n, [json!(0.308), json!(0.309)], None),
            Some(json!(0.308))
        );
        assert_eq!(of(n, [json!(63), json!(58)], None), None);
        // The volts alone, and all of the supply.
        let all = "1 phase, 220-240V, 50Hz";
        assert_eq!(
            of(Type::Text, [json!("220~240"), json!(all)], None),
            Some(json!(all))
        );
        assert_eq!(
            of(Type::Choice, [json!("wall"), json!("wall_low")], None),
            None
        );
        // One speed of a fan, and all of them.
        let speeds = json!([31, 30, 29]);
        assert_eq!(
            of(Type::List, [json!([31]), speeds.clone()], None),
            Some(speeds.clone())
        );
        assert_eq!(of(Type::List, [json!([32, 30]), speeds], None), None);
    }

    #[test]
    fn a_tube_is_told_by_its_size() {
        let tubes = Kind::Copper.spec().parts.get("tubes").unwrap();
        let known: BTreeMap<String, f64> = [("mm".into(), 12.0), ("wall_mm".into(), 1.0)].into();
        let left = |field: &str, all: &[f64]| -> (bool, Vec<Json>) {
            let one = |v: &f64| claim(json!(v), &TWO, (0, None), Some(UNIT));
            let mut all: Vec<Claim> = all.iter().map(one).collect();
            let shown = fit(tubes, &known, field, &mut all);
            assert_eq!(all.iter().any(|c| c.flag.is_some()), field == "bar");
            (shown, all.into_iter().map(|c| c.value.v).collect())
        };
        // A metre of it holds 0.079 litres; 12.73 metres hold one.
        assert_eq!(left("l_m", &[0.079, 12.73]), (true, vec![json!(0.079)]));
        assert_eq!(left("kg_m", &[0.252]), (false, vec![]));
        assert_eq!(left("bar", &[104.0]), (false, vec![json!(104.0)]));
        // What a person has said stands.
        let mut own = vec![claim(json!(12.73), &[], (0, None), None)];
        own[0].value.src = OWNER.to_string();
        assert!(fit(tubes, &known, "l_m", &mut own));
    }
}
