// SPDX-License-Identifier: AGPL-3.0-or-later
//! The JSON Schema of a pack of every kind, `schema/vendor-<kind>.schema.json`: what a pack that
//! another program or a person writes has to look like for `vendor.import` to take it. They are
//! made of the data the program reads by, so the two say the same.

use serde_json::{json, Map, Value as Json};
use sikkatu_model::lang::{with, Lang};

use crate::kinds::{Field, Kind, Part, Type};
use crate::names::names;
use crate::pack::{Pack, REASON_MAX};
use crate::take::QUOTE_MAX;

/// The number of a field with its bounds.
fn number(f: &Field, whole: bool) -> Json {
    let mut out = json!({"type": if whole { "integer" } else { "number" }});
    if let Some([a, b]) = f.range {
        let bound = |v: f64| {
            if whole {
                json!(v as i64)
            } else {
                crate::printed::as_json(v)
            }
        };
        out["minimum"] = bound(a);
        out["maximum"] = bound(b);
    }
    out
}

/// What `v` of a value is.
fn plain(f: &Field) -> Json {
    let numbers = |one: Json| json!({"type": "array", "items": one, "minItems": 1});
    let ends = |names: &[&str]| {
        let own: Map<String, Json> = names
            .iter()
            .map(|n| (n.to_string(), number(f, false)))
            .collect();
        json!({"type": "object", "properties": own, "additionalProperties": false, "minProperties": 1})
    };
    match f.kind {
        Type::Model | Type::Text => json!({"type": "string", "minLength": 1, "maxLength": 200}),
        Type::Choice => {
            let all: Vec<&String> = f.choices.iter().map(|(n, _)| n).collect();
            json!({"type": "string", "enum": all})
        }
        Type::Count => number(f, true),
        Type::List | Type::Modules | Type::Axis => numbers(number(f, false)),
        Type::Span => ends(&["from", "to", "above", "below"]),
        Type::Ranges => {
            let mut one = ends(&["min", "max"]);
            one["properties"]["when"] = json!({"type": "string"});
            numbers(one)
        }
        Type::Air => {
            let all = |n: &str| (n.to_string(), numbers(number(f, false)));
            let own: Map<String, Json> = ["db", "wb", "t"].map(all).into_iter().collect();
            json!({"type": "object", "properties": own, "additionalProperties": false, "minProperties": 1})
        }
        Type::Cells => {
            let mut one = number(f, false);
            one["type"] = json!(["number", "null"]);
            numbers(numbers(one))
        }
        Type::Points => {
            let pair =
                json!({"type": "array", "items": number(f, false), "minItems": 2, "maxItems": 2});
            json!({"type": "array", "items": pair, "minItems": 2, "maxItems": 60})
        }
        _ => number(f, false),
    }
}

/// A value: what it is, with the place it is from and the words that stand there.
fn value(f: &Field) -> Json {
    json!({"$ref": "#/$defs/value", "properties": {"v": plain(f)}})
}

fn field(name: &str, f: &Field) -> Json {
    let subs: &[&str] = match f.kind {
        Type::Range => &["min", "nom", "max"],
        Type::Sizes => &["w", "h", "d"],
        _ => &[],
    };
    let mut out = match subs {
        [] => value(f),
        subs => {
            let own: Map<String, Json> = subs.iter().map(|s| (s.to_string(), value(f))).collect();
            json!({"type": "object", "properties": own, "additionalProperties": false, "minProperties": 1})
        }
    };
    let n = names();
    let words = match n.unit(f) {
        "" => n.field(name).to_string(),
        unit => format!("{}, {unit}", n.field(name)),
    };
    out["description"] = json!(words);
    out
}

fn part(kind: Kind, name: &str, p: &Part) -> Json {
    let own: Map<String, Json> = p
        .fields
        .iter()
        .map(|(n, f)| (n.to_string(), field(n, f)))
        .collect();
    let mut record = json!({"type": "object", "properties": own, "additionalProperties": false});
    let words = json!(names().part(kind, name));
    // A record is known by one field of its key at least.
    let keyed: Vec<Json> = p.key.iter().map(|k| json!({"required": [k]})).collect();
    if !keyed.is_empty() {
        record["anyOf"] = json!(keyed);
    }
    match p.one {
        true => {
            record["description"] = words;
            record
        }
        false => json!({"type": "array", "items": record, "description": words}),
    }
}

/// The schema of a pack of the kind.
fn of(kind: Kind) -> Json {
    let word = json!({"type": "string", "minLength": 1});
    let sha = json!({"type": "string", "pattern": "^[0-9a-f]{64}$"});
    let mut own = Map::new();
    let mut put = |name: &str, v: Json| {
        own.insert(name.to_string(), v);
    };
    put(
        "pack",
        json!({"type": "string", "pattern": "^[a-z0-9]([a-z0-9-]{0,62}[a-z0-9])?$"}),
    );
    put("kind", json!({"const": kind.as_str()}));
    put("status", json!({"enum": ["draft", "confirmed"]}));
    put("maker", word.clone());
    put("series", word.clone());
    let source = json!({
        "type": "object",
        "properties": {
            "id": {"type": "string", "pattern": "^d[1-9][0-9]*$"},
            "file": word,
            "sha256": sha,
            "edition": {"type": "string"},
            "pages": {"type": "integer", "minimum": 1},
        },
        "required": ["id", "file", "sha256", "pages"],
        "additionalProperties": false,
    });
    put(
        "sources",
        json!({"type": "array", "items": source, "minItems": 1}),
    );
    for (name, p) in kind.spec().parts.iter() {
        put(name, part(kind, name, p));
    }
    let change = json!({
        "type": "object",
        "properties": {
            "path": {"type": "string"},
            "was": {"type": ["object", "null"]},
            "now": true,
            "reason": {"type": "string", "maxLength": REASON_MAX},
        },
        "required": ["path", "was", "now", "reason"],
        "additionalProperties": false,
    });
    put("history", json!({"type": "array", "items": change}));
    put(
        "confirmed",
        json!({
            "type": "object",
            "properties": {"by": {"type": "string"}, "sha256": sha},
            "required": ["by", "sha256"],
            "additionalProperties": false,
        }),
    );
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("https://github.com/sikkatu/SIKKATU/schema/vendor-{kind}.schema.json"),
        "title": format!("Sikkatu pack.json, {}", names().kind(kind)),
        "type": "object",
        "properties": own,
        "required": ["pack", "kind", "maker", "series", "sources"],
        "additionalProperties": false,
        "$defs": {
            "value": {
                "type": "object",
                "properties": {
                    "v": true,
                    "src": {"$ref": "#/$defs/src"},
                    "q": {"type": "string", "maxLength": QUOTE_MAX},
                    "when": {"type": "string"},
                    "also": {"type": "array", "items": {"$ref": "#/$defs/src"}},
                },
                "required": ["v", "src"],
                "additionalProperties": false,
            },
            "src": {
                "description": "document:page:table (d1:25:2-1.3), or owner for what a person gave",
                "type": "string",
                "pattern": "^(owner|d[1-9][0-9]*:[1-9][0-9]*(:.*)?)$",
            },
        },
    })
}

/// The files of `schema/` for the packs, and their texts.
pub fn files() -> Vec<(String, String)> {
    let one = |kind: Kind| {
        let text = serde_json::to_string_pretty(&with(Lang::En, || of(kind)));
        (
            format!("vendor-{kind}.schema.json"),
            text.expect("a schema is plain JSON") + "\n",
        )
    };
    Kind::ALL.into_iter().map(one).collect()
}

/// What in `pack` the schema of its kind does not take, by its path; for tests.
pub fn problems(pack: &Pack) -> Vec<String> {
    let schema = with(Lang::En, || of(pack.kind));
    let file: Json = serde_json::from_str(&pack.text()).expect("a pack is written as JSON");
    let mut out = Vec::new();
    walk(&schema, &schema, &file, "", &mut out);
    out
}

/// As much of JSON Schema as the schemas here use.
fn walk(root: &Json, s: &Json, v: &Json, at: &str, out: &mut Vec<String>) {
    if let Some(r) = s["$ref"].as_str() {
        let to = root
            .pointer(r.trim_start_matches('#'))
            .unwrap_or(&Json::Null);
        walk(root, to, v, at, out);
    }
    let mut say = |what: &str| out.push(format!("{at}: {what}"));
    let is = |t: &Json| match t.as_str() {
        Some("object") => v.is_object(),
        Some("array") => v.is_array(),
        Some("string") => v.is_string(),
        Some("number") => v.is_number(),
        Some("integer") => v.is_u64() || v.is_i64(),
        Some("null") => v.is_null(),
        _ => false,
    };
    let kinds = match &s["type"] {
        Json::Array(all) => all.iter().any(is),
        Json::Null => true,
        one => is(one),
    };
    if !kinds {
        return say("another type");
    }
    if s.get("const").is_some_and(|c| c != v)
        || s["enum"].as_array().is_some_and(|a| !a.contains(v))
    {
        say("none of the known");
    }
    if let (Some(n), Some(a)) = (v.as_f64(), s["minimum"].as_f64()) {
        if n < a || s["maximum"].as_f64().is_some_and(|b| n > b) {
            say("out of its bounds");
        }
    }
    if let Some(all) = v.as_array() {
        let (least, most) = (s["minItems"].as_u64(), s["maxItems"].as_u64());
        let n = all.len() as u64;
        if least.is_some_and(|m| n < m) || most.is_some_and(|m| n > m) {
            say("too few or too many");
        }
        for (i, one) in all.iter().enumerate() {
            walk(root, &s["items"], one, &format!("{at}/{i}"), out);
        }
    }
    if let Some(all) = v.as_object() {
        let has = |names: &Json| {
            let names = names.as_array().into_iter().flatten();
            names.filter_map(Json::as_str).all(|n| all.contains_key(n))
        };
        let any = s["anyOf"]
            .as_array()
            .is_none_or(|w| w.iter().any(|w| has(&w["required"])));
        if !has(&s["required"]) || !any {
            out.push(format!("{at}: something is missing"));
        }
        for (name, one) in all {
            match s["properties"].get(name) {
                Some(Json::Bool(_)) => {}
                Some(of) => walk(root, of, one, &format!("{at}/{name}"), out),
                None if s["additionalProperties"] == false => {
                    out.push(format!("{at}/{name}: not known"))
                }
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_a_schema_of_every_kind() {
        let all = files();
        assert_eq!(all.len(), 10);
        let hydro = all
            .iter()
            .find(|(n, _)| n == "vendor-vrf-hydro.schema.json")
            .unwrap();
        let v: Json = serde_json::from_str(&hydro.1).unwrap();
        let heat = &v["properties"]["items"]["items"]["properties"]["heat_kw"];
        assert_eq!(heat["properties"]["v"]["maximum"], 200);
        assert_eq!(heat["description"], "Heating capacity, kW");
        assert_eq!(v["properties"]["kind"]["const"], "vrf-hydro");
        // No words but English ones.
        for (name, text) in &all {
            assert!(
                !text.chars().any(|c| ('\u{400}'..'\u{500}').contains(&c)),
                "{name}"
            );
        }
    }
}
