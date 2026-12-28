// SPDX-License-Identifier: AGPL-3.0-or-later
//! A pack: what was taken from the documents of a maker, `inputs/vendor/<pack>/pack.json`. Every
//! value stands with the document, the page and the table it is from; the documents are named by
//! their SHA-256. A pack is a draft until a person has compared it with them.
//!
//! Its hash ([`Pack::sha256`]) is of what it says and not of who has confirmed it: a design made
//! by a pack is out of date when a value has changed, and only then.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value as Json};
use sikkatu_model::{sha256_hex, Sha256Hex};

use crate::kinds::{Field, Kind, KindSpec, Part, Type};
use crate::printed::is_named;
use crate::read::{path_of, Parts};
use crate::take::{as_text, cut, key_of, Record, Value, QUOTE_MAX, WORDS_MAX};

/// Where a value is from that a person has given.
pub const OWNER: &str = "owner";
/// The longest reason of a change, letters.
pub const REASON_MAX: usize = 300;

/// Whether a person has compared a pack with its documents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Draft,
    Confirmed,
}

/// A document a pack is from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// `d1`, as the values name it.
    pub id: String,
    pub file: String,
    pub sha256: Sha256Hex,
    /// The edition it prints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    pub pages: u32,
}

/// A value a person has changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub path: String,
    /// What was there; none when nothing was.
    pub was: Json,
    /// What is there; none when it was taken out.
    pub now: Json,
    pub reason: String,
}

/// Who has compared a pack with its documents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmed {
    pub by: String,
    /// What it said then ([`Pack::sha256`]).
    pub sha256: Sha256Hex,
}

/// A pack.
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub pack: String,
    pub kind: Kind,
    pub status: Status,
    pub maker: String,
    pub series: String,
    pub sources: Vec<Source>,
    /// The records of every part of its kind, in the order of the kind.
    pub parts: Parts,
    pub history: Vec<Change>,
    pub confirmed: Option<Confirmed>,
}

/// What of a file cannot stand in a pack, and where it was from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub fault: Fault,
    /// `d1:16:1-5.2`: the places of the values that went with it.
    pub from: Vec<String>,
}

impl Lost {
    fn of(r: &Record, fault: Fault) -> Lost {
        let from: BTreeSet<&String> = r.values().map(|v| &v.src).collect();
        Lost {
            fault,
            from: from.into_iter().cloned().collect(),
        }
    }
}

/// What is wrong with a file that is to be a pack: where, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub path: String,
    pub what: String,
}

fn fault(path: impl Into<String>, what: impl Into<String>) -> Fault {
    Fault {
        path: path.into(),
        what: what.into(),
    }
}

/// The ends of a range and the sides of a body, in the order they are written.
pub(crate) const SUBS: [&str; 6] = ["min", "nom", "max", "w", "h", "d"];

/// Whether `name` can be the name of a pack: small Latin letters, figures and dashes.
pub fn is_name(name: &str) -> bool {
    let of = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    (1..=64).contains(&name.len())
        && name.chars().all(of)
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// A Russian letter in Latin ones, as makers write their names on their sites.
fn latin(c: char) -> Option<&'static str> {
    const LETTERS: [&str; 32] = [
        "a", "b", "v", "g", "d", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s",
        "t", "u", "f", "kh", "ts", "ch", "sh", "sch", "", "y", "", "e", "yu", "ya",
    ];
    if c == '\u{451}' {
        return Some("e");
    }
    let i = (c as u32).checked_sub(0x430)?;
    LETTERS.get(i as usize).copied()
}

/// A name of a pack out of words: `midea-v6r-vrf-design`.
pub fn name_from(words: &[&str]) -> String {
    let mut out = String::new();
    for c in words.join("-").to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            c if latin(c).is_some() => out.push_str(latin(c).unwrap_or_default()),
            _ if !out.ends_with('-') && !out.is_empty() => out.push('-'),
            _ => {}
        }
    }
    out.truncate(56);
    out.trim_matches('-').to_string()
}

/// A place in a pack: its part, its record and its field with the end or the side of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub part: String,
    /// The name of the record; empty in a part that is one record.
    pub name: String,
    /// `water_c.min`.
    pub field: String,
}

/// The place `path` names: `items/MS01/N1-D/size_mm/w`. The name of a record may have the same
/// strokes, so the field is looked for from the end.
pub fn at(spec: &KindSpec, path: &str) -> Option<At> {
    let (part, rest) = path.split_once('/')?;
    let p = spec.parts.get(part)?;
    let words: Vec<&str> = rest.split('/').collect();
    let named = |n: usize| -> Option<At> {
        let (name, field) = words.split_at(words.len().checked_sub(n)?);
        let f = p.fields.get(field[0])?;
        let sub = field.get(1);
        let ended = [Type::Range, Type::Sizes].contains(&f.kind);
        let known = match sub {
            None => !ended,
            Some(s) => ended && subs(f).contains(s),
        };
        (known && name.is_empty() == p.one).then(|| At {
            part: part.to_string(),
            name: name.join("/"),
            field: field.join("."),
        })
    };
    named(2).or_else(|| named(1))
}

/// The place `path` names, or that of a field without its end or its side: what is missing is named
/// so.
pub fn about(spec: &KindSpec, path: &str) -> Option<At> {
    at(spec, path).or_else(|| {
        let mut a = ["min", "w"]
            .iter()
            .find_map(|sub| at(spec, &format!("{path}/{sub}")))?;
        a.field = a.field.split('.').next().unwrap_or_default().to_string();
        Some(a)
    })
}

/// The ends or the sides of a field.
fn subs(f: &Field) -> &'static [&'static str] {
    match f.kind {
        Type::Range => &SUBS[..3],
        Type::Sizes => &SUBS[3..],
        _ => &[],
    }
}

/// What a field has: a value, or one for each of its ends or sides.
type Told<'a> = Vec<(Option<&'static str>, &'a Value)>;

/// The fields of a record in the order of the part.
fn fields<'a>(part: &'a Part, record: &'a Record) -> Vec<(&'a str, Told<'a>)> {
    let of = |(name, f): (&'a str, &'a Field)| {
        let whole = record.get(name).map(|v| (None, v));
        let ends = subs(f)
            .iter()
            .filter_map(|s| record.get(&format!("{name}.{s}")).map(|v| (Some(*s), v)));
        let all: Vec<_> = whole.into_iter().chain(ends).collect();
        (!all.is_empty()).then_some((name, all))
    };
    part.fields.iter().filter_map(of).collect()
}

/// A value as it is written.
fn value_json(v: &Value) -> Json {
    let mut out = Map::new();
    out.insert("v".to_string(), v.v.clone());
    out.insert("src".to_string(), json!(v.src));
    if !v.q.is_empty() {
        out.insert("q".to_string(), json!(v.q));
    }
    if let Some(w) = &v.when {
        out.insert("when".to_string(), json!(w));
    }
    if !v.also.is_empty() {
        out.insert("also".to_string(), json!(v.also));
    }
    Json::Object(out)
}

/// A value on one line with its number first.
fn value_line(v: &Value) -> String {
    let mut out = format!("{{\"v\": {}, \"src\": {}", v.v, json!(v.src));
    if !v.q.is_empty() {
        let _ = write!(out, ", \"q\": {}", json!(v.q));
    }
    if let Some(w) = &v.when {
        let _ = write!(out, ", \"when\": {}", json!(w));
    }
    if !v.also.is_empty() {
        let _ = write!(out, ", \"also\": {}", json!(v.also));
    }
    out.push('}');
    out
}

/// A list of things, each on its line.
fn lines(all: &[String], indent: &str) -> String {
    match all.is_empty() {
        true => "[]".to_string(),
        false => {
            let each: Vec<String> = all.iter().map(|l| format!("{indent}  {l}")).collect();
            format!("[\n{}\n{indent}]", each.join(",\n"))
        }
    }
}

impl Pack {
    fn spec(&self) -> &'static KindSpec {
        self.kind.spec()
    }

    /// The records of a part.
    pub fn records(&self, part: &str) -> &[Record] {
        self.parts
            .iter()
            .find(|(n, _)| n == part)
            .map_or(&[], |(_, r)| r)
    }

    /// The hash of what it says: the values and where they are from.
    pub fn sha256(&self) -> Sha256Hex {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "{} {} {} {}",
            self.pack,
            self.kind,
            json!(self.maker),
            json!(self.series)
        );
        for s in &self.sources {
            let _ = writeln!(out, "{} {}", s.id, s.sha256);
        }
        for (name, records) in &self.parts {
            let part = self.spec().parts.get(name).expect("a part of its kind");
            for r in records {
                let _ = writeln!(out, "{name} {}", json!(key_of(part, r)));
                for (field, v) in r {
                    let _ = writeln!(out, " {field} {}", value_line(v));
                }
            }
        }
        sha256_hex(out.as_bytes())
    }

    /// How many values it has.
    pub fn count(&self) -> usize {
        self.parts
            .iter()
            .flat_map(|(_, r)| r)
            .map(Record::len)
            .sum()
    }

    /// The file: a value on a line.
    pub fn text(&self) -> String {
        let mut out = String::from("{\n");
        let mut put = |name: &str, v: String| {
            let _ = writeln!(out, "  {}: {v},", json!(name));
        };
        put("pack", json!(self.pack).to_string());
        put("kind", json!(self.kind).to_string());
        put("status", json!(self.status).to_string());
        put("maker", json!(self.maker).to_string());
        put("series", json!(self.series).to_string());
        let source = |s: &Source| {
            let edition = s
                .edition
                .as_ref()
                .map(|e| format!(", \"edition\": {}", json!(e)));
            format!(
                "{{\"id\": {}, \"file\": {}, \"sha256\": {}{}, \"pages\": {}}}",
                json!(s.id),
                json!(s.file),
                json!(s.sha256),
                edition.unwrap_or_default(),
                s.pages
            )
        };
        put(
            "sources",
            lines(&self.sources.iter().map(source).collect::<Vec<_>>(), "  "),
        );
        for (name, records) in &self.parts {
            let part = self.spec().parts.get(name).expect("a part of its kind");
            let one = |r: &Record| {
                let field = |(name, all): (&str, Vec<(Option<&'static str>, &Value)>)| match all[..]
                {
                    [(None, v)] => format!("{}: {}", json!(name), value_line(v)),
                    _ => {
                        let ends = all.iter().filter_map(|(s, v)| {
                            s.map(|s| format!("{}: {}", json!(s), value_line(v)))
                        });
                        format!(
                            "{}: {{{}}}",
                            json!(name),
                            ends.collect::<Vec<_>>().join(", ")
                        )
                    }
                };
                let all: Vec<String> = fields(part, r).into_iter().map(field).collect();
                format!("{{\n      {}\n    }}", all.join(",\n      "))
            };
            let text = match (part.one, records.first()) {
                (true, None) => "{}".to_string(),
                (true, Some(r)) => one(r).replace("\n    ", "\n  "),
                (false, _) => lines(&records.iter().map(one).collect::<Vec<_>>(), "  "),
            };
            put(name, text);
        }
        let change = |c: &Change| {
            format!(
                "{{\"path\": {}, \"was\": {}, \"now\": {}, \"reason\": {}}}",
                json!(c.path),
                c.was,
                c.now,
                json!(c.reason)
            )
        };
        let history: Vec<String> = self.history.iter().map(change).collect();
        let _ = write!(out, "  \"history\": {}", lines(&history, "  "));
        if let Some(c) = &self.confirmed {
            let _ = write!(
                out,
                ",\n  \"confirmed\": {{\"by\": {}, \"sha256\": {}}}",
                json!(c.by),
                json!(c.sha256)
            );
        }
        out.push_str("\n}\n");
        out
    }

    /// The pack a file says, or everything that is wrong with it.
    pub fn read(text: &str) -> Result<Pack, Vec<Fault>> {
        whole(Pack::open(text)?)
    }

    /// The same of a file that is parsed already.
    pub fn from_json(file: &Json) -> Result<Pack, Vec<Fault>> {
        whole(Pack::opened(file)?)
    }

    /// The same of a file the program has written itself: a value or a record that cannot stand in
    /// a pack is left out and told, and does not keep the others from being used.
    pub fn open(text: &str) -> Result<(Pack, Vec<Lost>), Vec<Fault>> {
        let file: Json = serde_json::from_str(text).map_err(|e| vec![fault("", e.to_string())])?;
        Pack::opened(&file)
    }

    fn opened(file: &Json) -> Result<(Pack, Vec<Lost>), Vec<Fault>> {
        let mut faults = Vec::new();
        let mut lost = Vec::new();
        let Some(all) = file.as_object() else {
            return Err(vec![fault("", "not an object")]);
        };
        let kind = all
            .get("kind")
            .and_then(|k| serde_json::from_value::<Kind>(k.clone()).ok());
        let Some(kind) = kind else {
            let known: Vec<&str> = Kind::ALL.iter().map(|k| k.as_str()).collect();
            return Err(vec![fault("kind", format!("one of {}", known.join(", ")))]);
        };
        let spec = kind.spec();
        let text = |name: &str, faults: &mut Vec<Fault>| -> String {
            let v = all
                .get(name)
                .and_then(Json::as_str)
                .unwrap_or_default()
                .trim()
                .to_string();
            if v.is_empty() {
                faults.push(fault(name, "a word is missing"));
            }
            v
        };
        let pack = text("pack", &mut faults);
        if !pack.is_empty() && !is_name(&pack) {
            faults.push(fault(
                "pack",
                "small Latin letters, figures and dashes, up to 64",
            ));
        }
        let (maker, series) = (text("maker", &mut faults), text("series", &mut faults));
        fn part_of<T: for<'a> Deserialize<'a>>(
            all: &Map<String, Json>,
            name: &str,
            or: T,
            faults: &mut Vec<Fault>,
        ) -> T {
            let Some(v) = all.get(name) else {
                return or;
            };
            serde_json::from_value(v.clone()).unwrap_or_else(|e| {
                faults.push(fault(name, e.to_string()));
                or
            })
        }
        let status = part_of(all, "status", Status::Draft, &mut faults);
        let sources: Vec<Source> = part_of(all, "sources", Vec::new(), &mut faults);
        let history: Vec<Change> = part_of(all, "history", Vec::new(), &mut faults);
        let confirmed: Option<Confirmed> = part_of(all, "confirmed", None, &mut faults);
        if sources.is_empty() && !faults.iter().any(|f| f.path == "sources") {
            faults.push(fault("sources", "no document"));
        }
        let known = [
            "pack",
            "kind",
            "status",
            "maker",
            "series",
            "sources",
            "history",
            "confirmed",
        ];
        for name in all.keys() {
            if !known.contains(&&name[..]) && spec.parts.get(name).is_none() {
                faults.push(fault(name, format!("no part of {kind}")));
            }
        }
        let mut parts = Vec::new();
        for (name, part) in spec.parts.iter() {
            let records = match all.get(name) {
                None => Vec::new(),
                Some(v) if part.one => vec![record(part, name, v, &sources, &mut lost)],
                Some(Json::Array(rows)) => {
                    let one = |(i, r): (usize, &Json)| {
                        record(part, &format!("{name}/#{i}"), r, &sources, &mut lost)
                    };
                    rows.iter().enumerate().map(one).collect()
                }
                Some(_) => {
                    faults.push(fault(name, "not a list"));
                    Vec::new()
                }
            };
            let mut names: BTreeSet<String> = BTreeSet::new();
            let mut first = |r: &Record| {
                let key = key_of(part, r);
                let new = names.insert(key.clone());
                if !new {
                    lost.push(Lost::of(r, fault(format!("{name}/{key}"), "twice")));
                }
                new
            };
            let records = records.into_iter().filter(|r| !r.is_empty());
            let records: Vec<Record> = records.filter(|r| first(r)).collect();
            parts.push((name.to_string(), records));
        }
        if !faults.is_empty() {
            faults.extend(lost.into_iter().map(|l| l.fault));
            return Err(faults);
        }
        let pack = Pack {
            pack,
            kind,
            status,
            maker,
            series,
            sources,
            parts,
            history,
            confirmed,
        };
        Ok((pack, lost))
    }

    /// Leaves out what cannot stand in a pack, so that its file can be read: records nobody can
    /// tell what they are of, and values that are none of their field. The latter come back with
    /// their places: a person says what they are.
    pub fn mend(&mut self) -> Vec<(String, Value)> {
        let spec = self.spec();
        let mut out = Vec::new();
        for (name, records) in &mut self.parts {
            let part = spec.parts.get(name).expect("a part of its kind");
            for r in records.iter_mut() {
                let key = key_of(part, r);
                for (field, mut v) in std::mem::take(r) {
                    let (of, sub) = match field.split_once('.') {
                        Some((n, s)) => (n, Some(s)),
                        None => (&field[..], None),
                    };
                    let sound = part.fields.get(of).map(|f| as_field(f, sub, &v.v));
                    match sound {
                        Some(Ok(sound)) => {
                            v.v = sound;
                            r.insert(field, v);
                        }
                        _ => out.push((path_of(name, &key, &field), v)),
                    }
                }
            }
            let mut names: BTreeSet<String> = BTreeSet::new();
            records.retain(|r| {
                !r.is_empty()
                    && part.unnamed(|k| r.contains_key(k)).is_empty()
                    && names.insert(key_of(part, r))
            });
        }
        out
    }

    /// The value at a place.
    pub fn get(&self, at: &At) -> Option<&Value> {
        let part = self.spec().parts.get(&at.part)?;
        let record = self
            .records(&at.part)
            .iter()
            .find(|r| part.one || key_of(part, r) == at.name)?;
        record.get(&at.field)
    }

    /// The same without what the document `doc` says, which is read anew: what a person has given and
    /// what another document prints too stays, and what a record of that is known by.
    pub fn without(&self, doc: &str) -> Pack {
        let of = |src: &String| src.split(':').next() == Some(doc);
        let rest = |v: &Value| {
            let mut places = std::iter::once(&v.src).chain(&v.also).filter(|s| !of(s));
            let src = places.next()?.clone();
            let also = places.cloned().collect();
            Some(Value {
                src,
                also,
                ..v.clone()
            })
        };
        let mut out = self.clone();
        for (name, records) in &mut out.parts {
            let part = self.spec().parts.get(name).expect("a part of its kind");
            let ident = |k: &String| part.ident().any(|i| i == k);
            for r in records.iter_mut() {
                let own = std::mem::take(r);
                let left = own.iter().filter_map(|(k, v)| Some((k.clone(), rest(v)?)));
                let left: Record = left.collect();
                let own: Record = own.into_iter().filter(|(k, _)| ident(k)).collect();
                // Another document has it too: it says something of it, or names it at least.
                let named = own.keys().all(|k| left.contains_key(k));
                if named || left.keys().any(|k| !ident(k)) {
                    r.extend(own);
                    r.extend(left);
                }
            }
            records.retain(|r| !r.is_empty());
        }
        out
    }

    /// Puts the records in the order they had in `old`, the new ones last.
    pub fn as_ordered(&mut self, old: &Pack) {
        let spec = self.spec();
        for (name, records) in &mut self.parts {
            let part = spec.parts.get(name).expect("a part of its kind");
            let old: Vec<String> = old.records(name).iter().map(|r| key_of(part, r)).collect();
            let place = |r: &Record| old.iter().position(|k| *k == key_of(part, r));
            records.sort_by_cached_key(|r| place(r).unwrap_or(usize::MAX));
        }
    }

    /// The numbers a record is known by: those of its own, or of its name when it is not there yet.
    pub fn known(&self, place: &At) -> BTreeMap<String, f64> {
        let part = self
            .spec()
            .parts
            .get(&place.part)
            .expect("a part of its kind");
        let mut all = self.records(&place.part).iter();
        let own = all.find(|r| key_of(part, r) == place.name).cloned();
        let own = own
            .or_else(|| new_record(part, &place.name).ok())
            .unwrap_or_default();
        let number = |k: &str| Some((k.to_string(), own.get(k)?.v.as_f64()?));
        part.ident().filter_map(number).collect()
    }

    /// Puts a value that was read at its place, if it can stand there; a record that is not there
    /// yet begins with its name.
    pub fn put(&mut self, place: &At, v: Value) -> bool {
        let part = self
            .spec()
            .parts
            .get(&place.part)
            .expect("a part of its kind");
        let (name, sub) = match place.field.split_once('.') {
            Some((n, s)) => (n, Some(s)),
            None => (&place.field[..], None),
        };
        let sound = part
            .fields
            .get(name)
            .is_some_and(|f| as_field(f, sub, &v.v).is_ok());
        let i = self.parts.iter().position(|(n, _)| *n == place.part);
        let (Some(i), true) = (i, sound) else {
            return false;
        };
        let records = &mut self.parts[i].1;
        let own = records
            .iter()
            .position(|r| part.one || key_of(part, r) == place.name);
        let own = own.or_else(|| {
            let mut record = new_record(part, &place.name).ok()?;
            record.values_mut().for_each(|k| k.src.clone_from(&v.src));
            records.push(record);
            Some(records.len() - 1)
        });
        let Some(record) = own.map(|i| &mut records[i]) else {
            return false;
        };
        record.entry(place.field.clone()).or_insert(v);
        true
    }

    /// Whether a person can put a value at the place `path`: what a record is known by stays as it
    /// is, and one that is not there yet begins with its name.
    pub fn takes(&self, path: &str) -> bool {
        let Some(place) = at(self.spec(), path) else {
            return false;
        };
        let part = self
            .spec()
            .parts
            .get(&place.part)
            .expect("it was found by it");
        let mut all = self.records(&place.part).iter();
        let name = place.field.split('.').next().unwrap_or_default();
        match part.one || all.any(|r| key_of(part, r) == place.name) {
            true => !part.ident().any(|k| k == name),
            false => new_record(part, &place.name).is_ok(),
        }
    }

    /// The record a path names, `items/SMK-D140HHN1-3`: its part and its number there.
    fn record_at(&self, path: &str) -> Option<(usize, usize)> {
        let (name, key) = path.split_once('/')?;
        let part = self.spec().parts.get(name).filter(|p| !p.one)?;
        let i = self.parts.iter().position(|(n, _)| n == name)?;
        let mut all = self.parts[i].1.iter();
        Some((i, all.position(|r| key_of(part, r) == key)?))
    }

    /// Takes out the record a path names with all that is said of it: what was read as a thing may
    /// be none. Of one that is only asked about nothing may be there yet.
    pub fn take_out(&mut self, path: &str, reason: &str) {
        let was = self.record_at(path).map_or(Json::Null, |(i, own)| {
            let was = self.parts[i].1.remove(own);
            Json::Object(was.into_iter().map(|(f, v)| (f, value_json(&v))).collect())
        });
        self.changed(path.to_string(), was, Json::Null, reason);
    }

    /// Puts `v` at the place `path`, or takes out what is there; of a record it can only take out
    /// the whole. The pack is a draft again.
    pub fn set(&mut self, path: &str, v: &Json, reason: &str) -> Result<(), Fault> {
        let spec = self.spec();
        if v.is_null() && self.record_at(path).is_some() {
            self.take_out(path, reason);
            return Ok(());
        }
        let place = at(spec, path).ok_or_else(|| fault("path", "no such place"))?;
        let part = spec.parts.get(&place.part).expect("it was found by it");
        let (name, sub) = match place.field.split_once('.') {
            Some((n, s)) => (n, Some(s)),
            None => (&place.field[..], None),
        };
        let f = part.fields.get(name).expect("it was found by it");
        let now = match v {
            Json::Null => None,
            v => Some(as_field(f, sub, v)?),
        };
        let was = self.get(&place).map_or(Json::Null, value_json);
        let i = self
            .parts
            .iter()
            .position(|(n, _)| *n == place.part)
            .expect("every part is there");
        let records = &mut self.parts[i].1;
        let own = records
            .iter()
            .position(|r| part.one || key_of(part, r) == place.name);
        if part.ident().any(|k| k == name) && own.is_some() {
            // Its name is what the record is known by: another name is another record.
            return Err(fault("path", "the name of a record"));
        }
        let own = match own {
            Some(i) => i,
            // Nothing is taken out of a record that is not there.
            None if now.is_none() => usize::MAX,
            None => {
                records.push(new_record(part, &place.name)?);
                records.len() - 1
            }
        };
        match &now {
            Some(v) => {
                let given = Value {
                    v: v.clone(),
                    src: OWNER.to_string(),
                    q: cut(reason, QUOTE_MAX),
                    when: None,
                    also: Vec::new(),
                };
                records[own].insert(place.field.clone(), given);
            }
            None => {
                if let Some(r) = records.get_mut(own) {
                    r.remove(&place.field);
                }
            }
        }
        let path = path_of(&place.part, &place.name, &place.field);
        self.changed(path, was, now.unwrap_or(Json::Null), reason);
        Ok(())
    }

    fn changed(&mut self, path: String, was: Json, now: Json, reason: &str) {
        self.history.push(Change {
            path,
            was,
            now,
            reason: cut(reason, REASON_MAX),
        });
        self.status = Status::Draft;
        self.confirmed = None;
    }
}

/// A pack of which nothing was left out.
fn whole((pack, lost): (Pack, Vec<Lost>)) -> Result<Pack, Vec<Fault>> {
    match lost.is_empty() {
        true => Ok(pack),
        false => Err(lost.into_iter().map(|l| l.fault).collect()),
    }
}

/// A record that a person begins: its name is the value of its key.
fn new_record(part: &Part, name: &str) -> Result<Record, Fault> {
    let mut record = Record::new();
    if part.one {
        return Ok(record);
    }
    let none = || fault("path", "no such record");
    // A key of several fields has them parted by commas: `cooling,0.98`. One that nobody told is
    // not in the name: `15,1` of a tube without its temper.
    let mut words: VecDeque<&str> = match part.key.len() {
        1 => [name].into(),
        _ => name.split(',').collect(),
    };
    for key in &part.key {
        let f = part.fields.get(key).expect("a key is a field");
        let Some(word) = words.front() else {
            break;
        };
        let v = match word.parse::<f64>() {
            Ok(v) => crate::printed::as_json(v),
            Err(_) => json!(word),
        };
        let named = part.named() != Some(&key[..]) || is_named(word);
        let Ok(v) = as_field(f, None, &v).and_then(|v| match named {
            true => Ok(v),
            false => Err(none()),
        }) else {
            continue;
        };
        words.pop_front();
        let v = Value {
            v,
            src: OWNER.to_string(),
            q: String::new(),
            when: None,
            also: Vec::new(),
        };
        record.insert(key.clone(), v);
    }
    match words.is_empty() && part.unnamed(|k| record.contains_key(k)).is_empty() {
        true => Ok(record),
        false => Err(none()),
    }
}

/// `v` as a value of the field, or why it cannot be one.
pub fn as_field(f: &Field, sub: Option<&str>, v: &Json) -> Result<Json, Fault> {
    let unit = f.quantity().map(|q| q.unit.clone()).unwrap_or_default();
    let number = |v: &Json| -> Result<Json, Fault> {
        let Some(n) = v.as_f64() else {
            return Err(fault("value", format!("a number, {unit}")));
        };
        if !f.takes(n) {
            let [a, b] = f.range.unwrap_or_default();
            return Err(fault("value", format!("from {a} to {b} {unit}")));
        }
        Ok(crate::printed::as_json(n))
    };
    let list = |v: &Json| -> Result<Json, Fault> {
        let all = v.as_array().filter(|a| !a.is_empty());
        let all = all.ok_or_else(|| fault("value", format!("a list of numbers, {unit}")))?;
        Ok(Json::Array(
            all.iter().map(number).collect::<Result<_, _>>()?,
        ))
    };
    match f.kind {
        Type::Model | Type::Text => {
            let t = v
                .as_str()
                .map(str::trim)
                .filter(|t| !t.is_empty() && t.chars().count() <= WORDS_MAX);
            let t = t.ok_or_else(|| fault("value", "a word"))?;
            // Not every model has a number in its name.
            let named = t.chars().count() <= 80 && t.chars().any(char::is_alphanumeric);
            match f.kind == Type::Model && !named {
                true => Err(fault("value", "the name of a model")),
                false => Ok(json!(t)),
            }
        }
        Type::Choice => {
            let known = f.choices.iter().any(|(n, _)| v.as_str() == Some(n));
            let all: Vec<&str> = f.choices.iter().map(|(n, _)| &n[..]).collect();
            known
                .then(|| v.clone())
                .ok_or_else(|| fault("value", format!("one of {}", all.join(", "))))
        }
        Type::Count => {
            let whole = v.as_f64().is_some_and(|n| n.fract() == 0.0);
            match whole {
                true => number(v),
                false => Err(fault("value", "a whole number")),
            }
        }
        Type::Range | Type::Sizes if sub.is_none() => Err(fault("path", "an end of it")),
        Type::Number
        | Type::Slope
        | Type::Plain
        | Type::Range
        | Type::Sizes
        | Type::Wall
        | Type::Label
        | Type::Group => number(v),
        Type::List | Type::Modules => list(v),
        Type::Axis => list(v),
        Type::Span => {
            let ends = v.as_object().filter(|o| !o.is_empty());
            let known = |k: &String| ["from", "to", "above", "below"].contains(&&k[..]);
            let ends = ends.filter(|o| o.keys().all(known));
            let ends = ends.ok_or_else(|| fault("value", "{from, to} or {from, below}"))?;
            ends.values().try_for_each(|v| number(v).map(|_| ()))?;
            Ok(v.clone())
        }
        Type::Ranges => {
            let ok = |r: &Json| r.as_object().is_some_and(|o| !o.is_empty());
            let all = v.as_array().filter(|a| !a.is_empty() && a.iter().all(ok));
            all.map(|_| v.clone())
                .ok_or_else(|| fault("value", "a list of {min, max}"))
        }
        Type::Air => {
            let o = v.as_object().filter(|o| !o.is_empty());
            let o = o.ok_or_else(|| fault("value", "{db, wb}, or {t}"))?;
            o.values().try_for_each(|v| list(v).map(|_| ()))?;
            Ok(v.clone())
        }
        Type::Points => {
            let all = v.as_array().filter(|a| (2..=60).contains(&a.len()));
            let all = all.ok_or_else(|| fault("value", format!("[[a, b], [a, b]], {unit}")))?;
            let point = |p: &Json| match p.as_array().map(Vec::as_slice) {
                Some([a, b]) => Ok(json!([number(a)?, number(b)?])),
                _ => Err(fault("value", format!("[[a, b], [a, b]], {unit}"))),
            };
            Ok(Json::Array(
                all.iter().map(point).collect::<Result<_, _>>()?,
            ))
        }
        Type::Cells => {
            let rows = v.as_array().filter(|a| !a.is_empty());
            let rows = rows.ok_or_else(|| fault("value", "rows of numbers"))?;
            for row in rows {
                let row = row
                    .as_array()
                    .ok_or_else(|| fault("value", "rows of numbers"))?;
                row.iter()
                    .filter(|v| !v.is_null())
                    .try_for_each(|v| number(v).map(|_| ()))?;
            }
            Ok(v.clone())
        }
    }
}

/// A record out of a file, without what cannot stand in one; none where nobody can tell what it is
/// of.
fn record(part: &Part, place: &str, v: &Json, sources: &[Source], lost: &mut Vec<Lost>) -> Record {
    let mut out = Record::new();
    let mut faults: Vec<Fault> = Vec::new();
    let Some(all) = v.as_object() else {
        lost.push(Lost::of(&out, fault(place, "not an object")));
        return out;
    };
    for (name, v) in all {
        let path = format!("{place}/{name}");
        let Some(f) = part.fields.get(name) else {
            faults.push(fault(path, "no such field"));
            continue;
        };
        let ends = subs(f);
        if ends.is_empty() {
            let named =
                |v: &Value| part.named() != Some(name) || v.v.as_str().is_some_and(is_named);
            match value(f, None, v, sources) {
                Ok(v) if !named(&v) => faults.push(fault(path, "no name of a model")),
                Ok(v) => {
                    out.insert(name.clone(), v);
                }
                Err(e) => faults.push(fault(format!("{path}{}", e.path), e.what)),
            }
            continue;
        }
        let Some(o) = v.as_object() else {
            faults.push(fault(path, "not an object"));
            continue;
        };
        for (sub, v) in o {
            match ends.contains(&&sub[..]) {
                true => match value(f, Some(sub), v, sources) {
                    Ok(v) => {
                        out.insert(format!("{name}.{sub}"), v);
                    }
                    Err(e) => faults.push(fault(format!("{path}/{sub}{}", e.path), e.what)),
                },
                false => faults.push(fault(
                    format!("{path}/{sub}"),
                    format!("one of {}", ends.join(", ")),
                )),
            }
        }
    }
    let none = Record::new();
    lost.extend(faults.into_iter().map(|f| Lost::of(&none, f)));
    let missing = part.unnamed(|k| out.contains_key(k));
    if !out.is_empty() && !missing.is_empty() {
        let why = format!("a record without {}", missing.join(", "));
        lost.push(Lost::of(&out, fault(place, why)));
        return none;
    }
    out
}

/// A value out of a file.
fn value(f: &Field, sub: Option<&str>, v: &Json, sources: &[Source]) -> Result<Value, Fault> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        v: Json,
        src: String,
        #[serde(default)]
        q: String,
        #[serde(default)]
        when: Option<String>,
        #[serde(default)]
        also: Vec<String>,
    }
    let file: File = serde_json::from_value(v.clone()).map_err(|e| fault("", e.to_string()))?;
    let known = |src: &str| {
        src == OWNER
            || src
                .split(':')
                .next()
                .is_some_and(|d| sources.iter().any(|s| s.id == d))
    };
    if !known(&file.src) || !file.also.iter().all(|s| known(s)) {
        return Err(fault("/src", "of no document of the pack"));
    }
    if file.src != OWNER
        && file
            .src
            .split(':')
            .nth(1)
            .and_then(|p| p.parse::<u32>().ok())
            .is_none()
    {
        return Err(fault("/src", "document:page:table"));
    }
    if file.q.chars().count() > QUOTE_MAX {
        return Err(fault("/q", format!("longer than {QUOTE_MAX}")));
    }
    let v = as_field(f, sub, &file.v).map_err(|e| fault("/v", e.what))?;
    Ok(Value {
        v,
        src: file.src,
        q: file.q,
        when: file.when,
        also: file.also,
    })
}

/// A value as words: `9.53`, `-15..52`, `[422, 411]`.
pub fn shown(v: &Json) -> String {
    as_text(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(v: Json, src: &str) -> Value {
        Value {
            v,
            src: src.to_string(),
            q: "Heating capacity | 14".to_string(),
            when: None,
            also: Vec::new(),
        }
    }

    fn pack() -> Pack {
        let mut item = Record::new();
        item.insert("model".into(), some(json!("SMK-D140HHN1-3"), "d1:1:cover"));
        item.insert("heat_kw".into(), some(json!(14), "d1:7:#1"));
        item.insert("water_c.min".into(), some(json!(25), "d1:7:#1"));
        item.insert("water_c.max".into(), some(json!(80), "d1:7:#1"));
        Pack {
            pack: "midea-hydro".into(),
            kind: Kind::VrfHydro,
            status: Status::Confirmed,
            maker: "Midea".into(),
            series: "SMK".into(),
            sources: vec![Source {
                id: "d1".into(),
                file: "inputs/vendor/midea/hydro.pdf".into(),
                sha256: sha256_hex(b"pdf"),
                edition: Some("2020-11-25 V6".into()),
                pages: 53,
            }],
            parts: vec![("items".into(), vec![item]), ("heating".into(), Vec::new())],
            history: Vec::new(),
            confirmed: None,
        }
    }

    #[test]
    fn a_pack_is_written_and_read_alike() {
        let p = pack();
        let text = p.text();
        assert!(
            text.contains(r#""water_c": {"min": {"v": 25, "src": "d1:7:#1""#),
            "{text}"
        );
        let again = Pack::read(&text).unwrap();
        assert_eq!(again, p);
        assert_eq!(again.text(), text);
        assert_eq!(p.count(), 4);
    }

    #[test]
    fn a_place_is_found_by_its_path() {
        let hydro = Kind::VrfHydro.spec();
        let of = |s: &KindSpec, p: &str| at(s, p).map(|a| (a.name, a.field));
        let is = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(of(hydro, "items/SMK/water_c/min"), is("SMK", "water_c.min"));
        assert_eq!(of(hydro, "items/SMK/heat_kw"), is("SMK", "heat_kw"));
        assert_eq!(of(hydro, "items/SMK/water_c"), None);
        assert_eq!(of(hydro, "items/heat_kw"), None);
        let box_ = Kind::VrfMs.spec();
        assert_eq!(
            of(box_, "items/MS01/N1-D/size_mm/w"),
            is("MS01/N1-D", "size_mm.w")
        );
        let design = Kind::VrfDesign.spec();
        assert_eq!(of(design, "rules/joint_equiv_m"), is("", "joint_equiv_m"));
        assert_eq!(
            of(design, "pipes/main,168..224/liquid_mm"),
            is("main,168..224", "liquid_mm")
        );
    }

    #[test]
    fn a_change_is_kept_and_makes_a_draft() {
        let mut p = pack();
        let before = p.sha256();
        let path = "items/SMK-D140HHN1-3/heat_kw";
        p.set(path, &json!(14.5), "page 7 says 14.5").unwrap();
        assert_ne!(p.sha256(), before);
        assert_eq!(p.status, Status::Draft);
        assert_eq!(p.history[0].was["v"], 14);
        assert_eq!(p.get(&at(p.spec(), path).unwrap()).unwrap().src, OWNER);
        // Out of its bounds, another name, no such place.
        assert_eq!(p.set(path, &json!(9000), "x").unwrap_err().path, "value");
        assert_eq!(
            p.set("items/SMK-D140HHN1-3/model", &json!("A-1000"), "x")
                .unwrap_err()
                .path,
            "path"
        );
        assert_eq!(
            p.set("items/SMK-D140HHN1-3/colour", &json!(1), "x")
                .unwrap_err()
                .path,
            "path"
        );
        // Another record begins with its name.
        p.set("items/SMK-D280HHN1-3/heat_kw", &json!(28), "the leaflet")
            .unwrap();
        assert_eq!(p.records("items").len(), 2);
        p.set(path, &Json::Null, "not needed").unwrap();
        assert!(p.get(&at(p.spec(), path).unwrap()).is_none());
        assert_eq!(p.history.len(), 3);
        assert_eq!(Pack::read(&p.text()).unwrap(), p);
    }

    #[test]
    fn a_line_of_a_chart_is_put_in_by_its_points() {
        let mut p = pack();
        p.kind = Kind::VrfOutdoor;
        p.parts = Kind::VrfOutdoor
            .spec()
            .parts
            .names()
            .map(|n| (n.to_string(), Vec::new()))
            .collect();
        let line = json!([[17, 17], [20.7, -20.8]]);
        p.set("length/cooling,0.98/line", &line, "page 100, figure 2-9.1")
            .unwrap();
        assert_eq!(p.records("length")[0]["rate"].v, json!(0.98));
        assert_eq!(p.records("length")[0]["mode"].v, json!("cooling"));
        assert_eq!(Pack::read(&p.text()).unwrap(), p);
        // One point is no line, and a mode nobody knows no record.
        let one = p
            .set("length/cooling,0.96/line", &json!([[17, 17]]), "x")
            .unwrap_err();
        assert_eq!(one.path, "value");
        assert_eq!(
            p.set("length/drying,0.96/line", &line, "x")
                .unwrap_err()
                .path,
            "path"
        );
        assert_eq!(
            p.set("length/0.96/line", &line, "x").unwrap_err().path,
            "path"
        );
    }

    #[test]
    fn a_file_that_is_no_pack_says_why() {
        let text = pack().text();
        let of = |a: &str, b: &str| {
            Pack::read(&text.replacen(a, b, 1)).unwrap_err()[0]
                .path
                .clone()
        };
        assert_eq!(of("\"v\": 14", "\"v\": \"14\""), "items/#0/heat_kw/v");
        assert_eq!(of("\"v\": 14", "\"v\": 14000"), "items/#0/heat_kw/v");
        assert_eq!(of("d1:7:#1", "d2:7:#1"), "items/#0/heat_kw/src");
        assert_eq!(of("vrf-hydro", "vrf-hydra"), "kind");
        assert_eq!(of("\"heating\"", "\"heetings\""), "heetings");
        assert_eq!(of("midea-hydro", "../midea"), "pack");
    }

    fn record(src: &str, all: &[(&str, Json)]) -> Record {
        let one = |(k, v): &(&str, Json)| (k.to_string(), some(v.clone(), src));
        all.iter().map(one).collect()
    }

    #[test]
    fn a_damaged_file_is_opened_without_what_is_wrong_in_it() {
        let mut p = pack();
        let rows = [
            record("d1:9:#2", &[("heat_kw", json!(8)), ("sound_db", json!(40))]),
            record(
                "d1:11:#1",
                &[("model", json!("www.maker.com")), ("heat_kw", json!(8))],
            ),
            record(
                "d1:12:#1",
                &[("model", json!("SMK-D280")), ("heat_kw", json!(9000))],
            ),
            record(
                "d1:13:#1",
                &[("model", json!("SMK-D280")), ("heat_kw", json!(28))],
            ),
        ];
        p.parts[0].1.extend(rows);
        let text = p.text();
        let wrong = Pack::read(&text).unwrap_err();
        let paths: Vec<&str> = wrong.iter().map(|f| &f.path[..]).collect();
        let all = [
            "items/#1",
            "items/#2/model",
            "items/#2",
            "items/#3/heat_kw/v",
            "items/SMK-D280",
        ];
        assert_eq!(paths, all);
        let (opened, lost) = Pack::open(&text).unwrap();
        assert_eq!(opened.records("items").len(), 2);
        assert_eq!(opened.records("items")[0], pack().records("items")[0]);
        assert_eq!(opened.records("items")[1].len(), 1);
        let from: Vec<&String> = lost.iter().flat_map(|l| &l.from).collect();
        assert_eq!(from, ["d1:9:#2", "d1:11:#1", "d1:13:#1"]);
        assert_eq!(Pack::read(&opened.text()).unwrap(), opened);
        // What is wrong with the head of the file is wrong with all of it.
        assert!(Pack::open(&text.replace("midea-hydro", "../midea")).is_err());
    }

    #[test]
    fn what_cannot_stand_in_a_pack_is_not_written() {
        let mut p = pack();
        let rows = [
            record("d1:9:#2", &[("heat_kw", json!(8))]),
            record(
                "d1:9:#3",
                &[
                    ("model", json!("SMK-D280")),
                    ("heat_kw", json!("28")),
                    ("sound_db", json!(40)),
                ],
            ),
        ];
        p.parts[0].1.extend(rows);
        let out = p.mend();
        assert_eq!(out.len(), 1);
        assert_eq!(
            (&out[0].0[..], &out[0].1.v),
            ("items/SMK-D280/heat_kw", &json!("28"))
        );
        assert_eq!(p.records("items").len(), 2);
        assert_eq!(Pack::read(&p.text()).unwrap(), p);
    }

    #[test]
    fn a_record_is_taken_out_whole() {
        let mut p = pack();
        let path = "items/SMK-D140HHN1-3";
        assert_eq!(p.set(path, &json!(1), "x").unwrap_err().path, "path");
        p.set(path, &Json::Null, "there is no such thing").unwrap();
        assert_eq!(p.count(), 0);
        assert_eq!(p.history[0].was["heat_kw"]["v"], 14);
        assert_eq!(
            (&p.history[0].path[..], &p.history[0].now),
            (path, &Json::Null)
        );
        assert_eq!(p.set(path, &Json::Null, "x").unwrap_err().path, "path");
        assert_eq!(Pack::read(&p.text()).unwrap(), p);
    }

    #[test]
    fn a_name_leaves_out_what_nobody_told() {
        let tubes = Kind::Copper.spec().parts.get("tubes").unwrap();
        let of = |name: &str| new_record(tubes, name).map(|r| key_of(tubes, &r));
        for name in ["15,1", "15,1,R220"] {
            assert_eq!(of(name).unwrap(), name);
        }
        for name in ["15", "R220", "15,1,R220,2", "", "15,x"] {
            assert!(of(name).is_err(), "{name}");
        }
        let tank = Kind::Tank.spec().parts.get("items").unwrap();
        assert!(new_record(tank, "SBB 300 HP").is_ok());
        for name in ["595", "www.maker.co.uk", "sales@maker.com"] {
            assert!(new_record(tank, name).is_err(), "{name}");
        }
    }

    #[test]
    fn a_document_that_is_read_anew_leaves_the_rest() {
        let mut p = pack();
        let more = |id: &str| Source {
            id: id.into(),
            ..p.sources[0].clone()
        };
        let second = more("d2");
        p.sources.push(second);
        let r = &mut p.parts[0].1[0];
        r.get_mut("heat_kw").unwrap().also = vec!["d2:3:#1".into()];
        r.insert("sound_db".into(), some(json!(43), "d2:4:#1"));
        r.insert("weight_kg".into(), some(json!(63), OWNER));
        p.parts[0].1.push(record(
            "d1:8:#1",
            &[("model", json!("SMK-D280")), ("heat_kw", json!(28))],
        ));
        let mut named = record("d1:8:#1", &[("model", json!("SMK-D450"))]);
        named.get_mut("model").unwrap().also = vec!["d2:3:#1".into()];
        named.insert("heat_kw".into(), some(json!(45), "d1:8:#1"));
        p.parts[0].1.push(named);
        let left = p.without("d1");
        assert_eq!(left.records("items").len(), 2);
        let r = &left.records("items")[1];
        assert_eq!((r.len(), &r["model"].src[..]), (1, "d2:3:#1"));
        let r = &left.records("items")[0];
        let fields: Vec<&String> = r.keys().collect();
        assert_eq!(fields, ["heat_kw", "model", "sound_db", "weight_kg"]);
        assert_eq!(
            (&r["heat_kw"].src[..], r["heat_kw"].also.len()),
            ("d2:3:#1", 0)
        );
        // Nothing of the second is in the first.
        let left = p.without("d2");
        assert_eq!(left.records("items").len(), 3);
        assert!(!left.records("items")[0].contains_key("sound_db"));
        assert!(left.records("items")[0]["heat_kw"].also.is_empty());
    }

    #[test]
    fn a_name_is_made_of_words() {
        assert_eq!(
            name_from(&["Midea", "V6R (EU)", "vrf-design"]),
            "midea-v6r-eu-vrf-design"
        );
        let russian = "\u{412}\u{435}\u{442}\u{435}\u{440}\u{43e}\u{43a}";
        assert_eq!(
            name_from(&[russian, "\u{41a}\u{418}\u{412}-125", "vent"]),
            "veterok-kiv-125-vent"
        );
        assert!(is_name("midea-v6r-eu-vrf-design"));
        assert!(!is_name("Midea") && !is_name("a/b") && !is_name("-a"));
    }
}
