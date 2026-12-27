// SPDX-License-Identifier: AGPL-3.0-or-later
//! The canonical file and the hashes. Canonical `project.json`: fields in the order of
//! the structures, element arrays sorted by `id`, numbers in their shortest form (an
//! integral real without `.0`, `-0` as `0`), two-space indent, LF, no BOM, one final
//! newline. `model_hash` is the SHA-256 of these bytes; every hash is written as 64
//! lowercase hex digits.
//!
//! `content_hash` is the freshness hash: SHA-256 of the content projection of a block,
//! that is its record without the provenance fields `origin`, `derived_from`,
//! `built_from`, `locked` and, for a whole project, without `meta`. The operation that
//! writes a freshness hash and the check that compares it both call this one function.

use std::io;

use serde::Serialize;
use serde_json::ser::{Formatter, PrettyFormatter};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::ids::{cmp_ids, Sha256Hex};
use crate::issue::{Code, Issue};
use crate::model::Project;

/// Fields left out of the content projection.
pub const PROVENANCE_FIELDS: [&str; 5] = [
    "origin",
    "derived_from",
    "rooms_from",
    "built_from",
    "locked",
];

/// Strings that stand for a number that is not finite where a number belongs.
pub const NON_FINITE_MARKERS: [&str; 6] = ["NaN", "Infinity", "-Infinity", "inf", "-inf", "nan"];

/// The shortest text of a finite real: integral values below 1e16 without a fraction,
/// `0` for both zeros, otherwise the shortest round-trip form.
pub fn canonical_f64(x: f64) -> String {
    if x == 0.0 {
        "0".to_string()
    } else if x.fract() == 0.0 && x.abs() < 1e16 {
        format!("{}", x as i64)
    } else {
        ryu::Buffer::new().format_finite(x).to_string()
    }
}

struct Canonical {
    pretty: PrettyFormatter<'static>,
}

impl Formatter for Canonical {
    fn begin_array<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        self.pretty.begin_array(w)
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        self.pretty.end_array(w)
    }

    fn begin_array_value<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.pretty.begin_array_value(w, first)
    }

    fn end_array_value<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        self.pretty.end_array_value(w)
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        self.pretty.begin_object(w)
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        self.pretty.end_object(w)
    }

    fn begin_object_key<W: ?Sized + io::Write>(
        &mut self,
        w: &mut W,
        first: bool,
    ) -> io::Result<()> {
        self.pretty.begin_object_key(w, first)
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        self.pretty.begin_object_value(w)
    }

    fn end_object_value<W: ?Sized + io::Write>(&mut self, w: &mut W) -> io::Result<()> {
        self.pretty.end_object_value(w)
    }

    fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f64) -> io::Result<()> {
        w.write_all(canonical_f64(value).as_bytes())
    }

    fn write_f32<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f32) -> io::Result<()> {
        w.write_all(canonical_f64(f64::from(value)).as_bytes())
    }
}

/// Writes any value in the canonical text form (the value's own field order).
/// A real that is not finite makes it fail.
pub fn to_canonical<T: Serialize + ?Sized>(value: &T) -> Result<String, serde_json::Error> {
    let mut out = Vec::new();
    let fmt = Canonical {
        pretty: PrettyFormatter::with_indent(b"  "),
    };
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    value.serialize(&mut ser)?;
    out.push(b'\n');
    Ok(String::from_utf8(out).expect("serde_json writes UTF-8"))
}

/// Writes any value as one canonical line: no spaces, no newline, numbers as in the
/// canonical file. A journal line and the hash over it use this form.
pub fn to_canonical_line<T: Serialize + ?Sized>(value: &T) -> Result<String, serde_json::Error> {
    struct Line;
    impl Formatter for Line {
        fn write_f64<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f64) -> io::Result<()> {
            w.write_all(canonical_f64(value).as_bytes())
        }

        fn write_f32<W: ?Sized + io::Write>(&mut self, w: &mut W, value: f32) -> io::Result<()> {
            w.write_all(canonical_f64(f64::from(value)).as_bytes())
        }
    }
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut out, Line);
    value.serialize(&mut ser)?;
    Ok(String::from_utf8(out).expect("serde_json writes UTF-8"))
}

/// SHA-256 of bytes as 64 lowercase hex digits.
pub fn sha256_hex(bytes: &[u8]) -> Sha256Hex {
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in digest.iter() {
        s.push_str(&format!("{b:02x}"));
    }
    Sha256Hex::parse(&s).expect("64 hex digits")
}

impl Project {
    /// The canonical `project.json`.
    pub fn to_canonical_json(&self) -> Result<String, serde_json::Error> {
        let mut p = self.clone();
        p.normalize();
        to_canonical(&p)
    }

    /// SHA-256 of the canonical file.
    pub fn model_hash(&self) -> Result<Sha256Hex, serde_json::Error> {
        Ok(sha256_hex(self.to_canonical_json()?.as_bytes()))
    }
}

/// Sorts arrays whose items all carry a string `id` (and arrays of ids) into id order,
/// and drops the provenance fields, all the way down.
fn project_content(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for k in PROVENANCE_FIELDS {
                map.remove(k);
            }
            for item in map.values_mut() {
                project_content(item);
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                project_content(item);
            }
            sort_by_id(items);
        }
        _ => {}
    }
}

/// The id of an array item: its `id` field, or the item itself when it is an id.
fn item_id(v: &Value) -> Option<&str> {
    match v {
        Value::Object(m) => m.get("id").and_then(Value::as_str),
        Value::String(s) if crate::ids::split_id(s).is_some() => Some(s),
        _ => None,
    }
}

/// Sorts an array into id order when every item has an id.
pub(crate) fn sort_by_id(items: &mut [Value]) {
    if !items.is_empty() && items.iter().all(|i| item_id(i).is_some()) {
        items.sort_by(|a, b| cmp_ids(item_id(a).unwrap_or(""), item_id(b).unwrap_or("")));
    }
}

/// The freshness hash of a block (or of a whole project, then without `meta`).
pub fn content_hash<T: Serialize + ?Sized>(block: &T) -> Result<Sha256Hex, serde_json::Error> {
    let mut v = serde_json::to_value(block)?;
    if let Value::Object(map) = &mut v {
        if map.contains_key("meta") && map.contains_key("arch") {
            map.remove("meta");
        }
    }
    project_content(&mut v);
    Ok(sha256_hex(to_canonical(&v)?.as_bytes()))
}

/// The hash of what a plan is made from (PR 3.15): of the brief, the storeys, the
/// entrance, the area, the program, the footprint, the roof and the storey height; of
/// the site, the boundary, the road, the setbacks and the north. Of each fact its value
/// and the kind of its source (what the user said, a default, an assumption), not the
/// words: a note, a feature, the budget, an answer to another question or the user
/// saying the same again leaves a plan current.
pub fn plan_inputs_hash(p: &crate::Project) -> Result<Sha256Hex, serde_json::Error> {
    Ok(sha256_hex(to_canonical(&plan_inputs(p))?.as_bytes()))
}

/// The hash of what the rooms of a plan are made from (schema 1.13): that of
/// [`plan_inputs_hash`] without the roof. While it holds, another wish for the roof needs no
/// other plan, only another roof over this one.
pub fn rooms_inputs_hash(p: &crate::Project) -> Result<Sha256Hex, serde_json::Error> {
    let mut v = plan_inputs(p);
    if let Value::Object(map) = &mut v {
        map.remove("roof");
    }
    Ok(sha256_hex(to_canonical(&v)?.as_bytes()))
}

/// What a plan is made from: of each fact its value and the kind of its source.
fn plan_inputs(p: &crate::Project) -> Value {
    let b = &p.brief;
    let s = &p.site;
    let mut v = serde_json::json!({
        "levels_count": b.levels_count,
        "entry_side": b.entry_side,
        "total_area_m2": b.total_area_m2,
        "program": b.program,
        "footprint": b.footprint,
        "roof": b.roof,
        "storey_height_mm": b.storey_height_mm,
        "boundary": s.boundary,
        "road_edge": s.road_edge,
        "setbacks": s.setbacks,
        "north_angle_deg": s.north_angle_deg,
    });
    kinds_only(&mut v);
    v
}

/// Of every fact in `v` leaves its value and the kind of its source, not the words.
pub(crate) fn kinds_only(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if let Some(src) = map.get_mut("source") {
                let kind = src.get("kind").cloned().unwrap_or(Value::Null);
                *src = kind;
            }
            for (_, x) in map.iter_mut() {
                kinds_only(x);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(kinds_only),
        _ => {}
    }
}

/// The hash of what the frame and its loads take from the user besides the plan (PR 4.3):
/// the values of the snow and of the ground level of the site, not the words they were said
/// with, and the heavy things in the house (PR 4.8), if there are any, with the solar
/// panels of the brief, the sizes and the concrete a person has fixed (PR 5.3), and the layers
/// of the walls (PR 4.9).
pub fn site_loads_hash(p: &crate::Project) -> Result<Sha256Hex, serde_json::Error> {
    let mut v = serde_json::json!({
        "snow": p.site.snow.as_ref().map(|s| &s.value),
        "ground_z_mm": p.site.ground_z_mm.as_ref().map(|z| z.value),
    });
    let things = p.design_settings.things();
    if !things.is_empty() {
        let mut things = serde_json::to_value(things)?;
        for t in things.as_array_mut().into_iter().flatten() {
            t.as_object_mut().map(|t| t.remove("source"));
        }
        v["things"] = things;
    }
    if crate::things::wished(p).is_some() {
        v["solar_panels"] = Value::Bool(true);
    }
    // The sizes and the concrete a person has fixed (PR 5.3).
    let settings = &p.design_settings;
    let bare = |v: Value| match v {
        Value::Object(mut o) => {
            o.remove("source");
            Value::Object(o)
        }
        other => other,
    };
    if !settings.sizes.is_empty() {
        let all = settings.sizes.iter().map(serde_json::to_value);
        let all: Result<Vec<Value>, _> = all.map(|v| v.map(bare)).collect();
        v["sizes"] = Value::Array(all?);
    }
    if let Some(c) = &settings.concrete {
        v["concrete"] = bare(serde_json::to_value(c)?);
    }
    // The layers of the walls: a facing of bricks needs a flank of the grade beam under it (PR 4.9).
    if let Some(w) = &settings.wall_layers {
        v["walls"] = bare(serde_json::to_value(w)?);
    }
    Ok(sha256_hex(to_canonical(&v)?.as_bytes()))
}

/// The hash of what the loads of the frame take from the library (PR 4.3): all of it but the
/// heat and the air that walls, windows and doors let through (PR 8.2), which weigh nothing.
pub fn lib_loads_hash(p: &crate::Project) -> Result<Sha256Hex, serde_json::Error> {
    let mut lib = p.lib.clone();
    for t in &mut lib.wall_types {
        t.u_w_m2k = None;
    }
    for t in &mut lib.opening_types {
        (t.u_w_m2k, t.shgc, t.transfer_cm2) = (None, None, None);
    }
    content_hash(&lib)
}

/// Reads `project.json`. A file that is not JSON, or does not fit the types, gives one
/// finding: `coord-not-finite` when the cause is a number that is not finite (a number
/// beyond the range of a real, `NaN`, `Infinity`, or such a word where a number
/// belongs), `schema-invalid` otherwise. `data.path` is a JSON Pointer to the place, or
/// `data.line` and `data.column` for text that is not JSON.
pub fn from_json_str(text: &str) -> Result<Project, Issue> {
    match serde_json::from_str::<Value>(text) {
        Ok(v) => from_value(&v),
        Err(e) => Err(syntax_issue(text, &e)),
    }
}

/// Reads a project from a JSON value; see [`from_json_str`].
pub fn from_value(value: &Value) -> Result<Project, Issue> {
    match serde_path_to_error::deserialize::<_, Project>(value) {
        Ok(p) => Ok(p),
        Err(e) => {
            let pointer = to_pointer(e.path());
            let reason = e.inner().to_string();
            let found = value.pointer(&pointer);
            let ids = owner_ids(value, &pointer);
            let non_finite =
                matches!(found, Some(Value::String(s)) if NON_FINITE_MARKERS.contains(&s.as_str()));
            // A fact of `site` or `brief` without its source has a code of its own.
            let no_source = reason.starts_with("missing field `source`")
                && (pointer.starts_with("/site") || pointer.starts_with("/brief"));
            let code = if non_finite {
                Code::CoordNotFinite
            } else if no_source {
                Code::SchemaMissingSource
            } else {
                Code::SchemaInvalid
            };
            Err(
                Issue::new(code, ids, &[("where", pointer.clone()), ("reason", reason)])
                    .with_data("path", Value::String(pointer)),
            )
        }
    }
}

fn syntax_issue(text: &str, e: &serde_json::Error) -> Issue {
    let (line, column) = (e.line(), e.column());
    let reason = e.to_string();
    let near = text
        .lines()
        .nth(line.saturating_sub(1))
        .and_then(|l| l.get(column.saturating_sub(2).min(l.len())..))
        .unwrap_or("");
    let near = near.get(..near.len().min(12)).unwrap_or(near);
    let non_finite = reason.contains("number out of range")
        || ["NaN", "Infinity"].iter().any(|w| near.contains(w));
    let code = if non_finite {
        Code::CoordNotFinite
    } else {
        Code::SchemaInvalid
    };
    Issue::new(
        code,
        Vec::new(),
        &[("where", format!("{line}:{column}")), ("reason", reason)],
    )
    .with_data("line", Value::from(line))
    .with_data("column", Value::from(column))
}

/// A JSON Pointer from a deserialization path.
fn to_pointer(path: &serde_path_to_error::Path) -> String {
    use serde_path_to_error::Segment;
    let mut s = String::new();
    for seg in path.iter() {
        match seg {
            Segment::Seq { index } => s.push_str(&format!("/{index}")),
            Segment::Map { key } => {
                s.push('/');
                s.push_str(&key.replace('~', "~0").replace('/', "~1"));
            }
            Segment::Enum { .. } | Segment::Unknown => {}
        }
    }
    s
}

/// The id of the innermost element on the way to `pointer`, if any.
pub(crate) fn owner_ids(root: &Value, pointer: &str) -> Vec<String> {
    let mut cur = root;
    let mut id = None;
    for part in pointer.split('/').skip(1) {
        if let Some(s) = cur.get("id").and_then(Value::as_str) {
            id = Some(s.to_string());
        }
        let key = part.replace("~1", "/").replace("~0", "~");
        let next = match cur {
            Value::Object(m) => m.get(&key),
            Value::Array(a) => key.parse::<usize>().ok().and_then(|i| a.get(i)),
            _ => None,
        };
        match next {
            Some(n) => cur = n,
            None => break,
        }
    }
    if let Some(s) = cur.get("id").and_then(Value::as_str) {
        id = Some(s.to_string());
    }
    id.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortest_numbers() {
        assert_eq!(canonical_f64(12.0), "12");
        assert_eq!(canonical_f64(-0.0), "0");
        assert_eq!(canonical_f64(0.1), "0.1");
        assert_eq!(canonical_f64(-2.5), "-2.5");
        assert_eq!(canonical_f64(1e16), "1e16");
        assert_eq!(canonical_f64(1.5e-7), "1.5e-7");
        assert_eq!(canonical_f64(9_999_999_999_999_998.0), "9999999999999998");
    }

    #[test]
    fn canonical_text_layout() {
        #[derive(Serialize)]
        struct T {
            b: f64,
            a: Vec<i32>,
            c: Vec<i32>,
        }
        let t = T {
            b: 3.0,
            a: vec![1, 2],
            c: vec![],
        };
        assert_eq!(
            to_canonical(&t).unwrap(),
            "{\n  \"b\": 3,\n  \"a\": [\n    1,\n    2\n  ],\n  \"c\": []\n}\n"
        );
        assert!(to_canonical(&crate::units::Real(f64::NAN)).is_err());
        assert_eq!(
            to_canonical_line(&t).unwrap(),
            "{\"b\":3,\"a\":[1,2],\"c\":[]}"
        );
    }

    #[test]
    fn content_hash_sorts_and_drops_provenance() {
        let a: Value = serde_json::from_str(
            r#"{"walls":[{"id":"wal-2","h":1,"origin":{"op":1,"rule":"user"}},{"id":"wal-10","h":2}],"derived_from":"x"}"#,
        )
        .unwrap();
        let b: Value = serde_json::from_str(
            r#"{"walls":[{"id":"wal-10","h":2,"locked":true},{"h":1,"id":"wal-2"}]}"#,
        )
        .unwrap();
        assert_eq!(content_hash(&a).unwrap(), content_hash(&b).unwrap());
        let c: Value =
            serde_json::from_str(r#"{"walls":[{"id":"wal-10","h":3},{"h":1,"id":"wal-2"}]}"#)
                .unwrap();
        assert_ne!(content_hash(&a).unwrap(), content_hash(&c).unwrap());
    }

    #[test]
    fn non_json_numbers_are_not_finite() {
        for text in [
            "{\"meta\": 1e999}",
            "{\"meta\": NaN}",
            "{\"meta\": -Infinity}",
        ] {
            let i = from_json_str(text).unwrap_err();
            assert_eq!(i.code, Code::CoordNotFinite, "{text}");
        }
        assert_eq!(
            from_json_str("{\"meta\": }").unwrap_err().code,
            Code::SchemaInvalid
        );
        assert_eq!(
            from_json_str("\u{feff}{}").unwrap_err().code,
            Code::SchemaInvalid
        );
    }
}
