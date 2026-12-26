// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `delta` of a journal line: what an operation changed in the model, as a list of
//! `{id, path, before, after}`.
//!
//! * An element (anything with an id: walls, piles, boreholes...) is addressed by `id`;
//!   `path` is a JSON Pointer inside the element. A created element is one entry with an
//!   empty `path` and `before` = `null`; a deleted one has `after` = `null`.
//! * Everything else (`site`, `brief`, `hazards`, `design_settings` and the fields of a
//!   block that are not elements, such as `arch.derived_from` or `geology.report`) has an
//!   empty `id`; its `path` starts at the block name: `/site/boundary/value`.
//! * Objects are compared field by field; arrays that are not element arrays and plain
//!   values are compared whole. `null` and an absent field are the same, and so are the block
//!   `mep` that is left out of the file and one with nothing in it.
//! * The `meta` block is not part of the delta.
//!
//! Applying a delta forward to the old model gives the new one, and backward to the new
//! one gives the old one, except for `meta`, which stays as it is.

use std::collections::BTreeMap;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::canonical::from_value;
use crate::ids::{cmp_ids, split_id};
use crate::model::Project;
use crate::patch;

/// One change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeltaEntry {
    pub id: String,
    pub path: String,
    pub before: Value,
    pub after: Value,
}

/// The element arrays of the model: pointer and id prefix.
pub const COLLECTIONS: [(&str, &str); 24] = [
    ("/geology/boreholes", "bh"),
    ("/levels", "lvl"),
    ("/grid", "grd"),
    ("/lib/materials", "mat"),
    ("/lib/sections", "sec"),
    ("/lib/wall_types", "wtp"),
    ("/lib/opening_types", "otp"),
    ("/arch/spaces", "spc"),
    ("/arch/walls", "wal"),
    ("/arch/openings", "opn"),
    ("/arch/stairs", "str"),
    ("/arch/roofs", "rof"),
    ("/struct/columns", "col"),
    ("/struct/beams", "bem"),
    ("/struct/slabs", "slb"),
    ("/struct/footings", "ftg"),
    ("/struct/piles", "pil"),
    ("/loads/cases", "lc"),
    ("/mep/equipment", "eqp"),
    ("/mep/nets", "net"),
    ("/mep/segments", "seg"),
    ("/mep/fittings", "fit"),
    ("/mep/fixtures", "fxt"),
    ("/mep/openings", "mop"),
];

/// Why a delta does not apply.
#[derive(Clone, Debug, PartialEq)]
pub enum DeltaError {
    /// The model or the delta could not be turned into JSON.
    Json(String),
    /// The value found is not the one the delta expects.
    Mismatch { id: String, path: String },
    /// No element with this id, or no element array for its prefix.
    NoElement(String),
    /// The result does not load as a model.
    Model(String),
}

impl fmt::Display for DeltaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DeltaError::Json(e) => write!(f, "json: {e}"),
            DeltaError::Mismatch { id, path } => {
                write!(f, "value at {id}{path} is not the expected one")
            }
            DeltaError::NoElement(id) => write!(f, "no element {id}"),
            DeltaError::Model(e) => write!(f, "result is not a model: {e}"),
        }
    }
}

impl std::error::Error for DeltaError {}

fn esc(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn model_value(p: &Project) -> Result<Value, DeltaError> {
    let mut q = p.clone();
    q.normalize();
    let mut v = with_services(&q)?;
    if let Value::Object(m) = &mut v {
        m.remove("meta");
    }
    Ok(v)
}

/// The model with the block of the building services even when it is empty, so that what
/// comes into it is recorded and applied as in any other block.
fn with_services(p: &Project) -> Result<Value, DeltaError> {
    let json = |e: serde_json::Error| DeltaError::Json(e.to_string());
    let mut v = serde_json::to_value(p).map_err(json)?;
    if let Value::Object(m) = &mut v {
        if !m.contains_key("mep") {
            m.insert("mep".into(), serde_json::to_value(&p.mep).map_err(json)?);
        }
    }
    Ok(v)
}

fn get<'a>(m: &'a Map<String, Value>, k: &str) -> &'a Value {
    m.get(k).unwrap_or(&Value::Null)
}

/// What changed from `old` to `new`; empty when the models are equal outside `meta`.
pub fn delta(old: &Project, new: &Project) -> Result<Vec<DeltaEntry>, DeltaError> {
    let (a, b) = (model_value(old)?, model_value(new)?);
    let mut out = Vec::new();
    walk(&a, &b, "", &mut out);
    Ok(out)
}

fn walk(a: &Value, b: &Value, at: &str, out: &mut Vec<DeltaEntry>) {
    if let Some((_, prefix)) = COLLECTIONS.iter().find(|(p, _)| *p == at) {
        collection(a, b, prefix, out);
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                walk(get(x, k), get(y, k), &format!("{at}/{}", esc(k)), out);
            }
        }
        _ if a != b => out.push(DeltaEntry {
            id: String::new(),
            path: at.to_string(),
            before: a.clone(),
            after: b.clone(),
        }),
        _ => {}
    }
}

fn by_id(v: &Value) -> BTreeMap<String, &Value> {
    let mut m = BTreeMap::new();
    for item in v.as_array().into_iter().flatten() {
        if let Some(id) = item.get("id").and_then(Value::as_str) {
            m.insert(id.to_string(), item);
        }
    }
    m
}

fn collection(a: &Value, b: &Value, _prefix: &str, out: &mut Vec<DeltaEntry>) {
    let (x, y) = (by_id(a), by_id(b));
    let mut ids: Vec<&String> = x.keys().chain(y.keys()).collect();
    ids.sort_by(|p, q| cmp_ids(p, q));
    ids.dedup();
    for id in ids {
        match (x.get(id), y.get(id)) {
            (Some(ea), Some(eb)) => element(ea, eb, id, "", out),
            (Some(ea), None) => out.push(DeltaEntry {
                id: id.clone(),
                path: String::new(),
                before: (*ea).clone(),
                after: Value::Null,
            }),
            (None, Some(eb)) => out.push(DeltaEntry {
                id: id.clone(),
                path: String::new(),
                before: Value::Null,
                after: (*eb).clone(),
            }),
            (None, None) => {}
        }
    }
}

fn element(a: &Value, b: &Value, id: &str, at: &str, out: &mut Vec<DeltaEntry>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                element(get(x, k), get(y, k), id, &format!("{at}/{}", esc(k)), out);
            }
        }
        _ if a != b => out.push(DeltaEntry {
            id: id.to_string(),
            path: at.to_string(),
            before: a.clone(),
            after: b.clone(),
        }),
        _ => {}
    }
}

/// The old model applied forward: the new one (with the `meta` of `model`).
pub fn apply_delta(model: &Project, delta: &[DeltaEntry]) -> Result<Project, DeltaError> {
    run(model, delta, true)
}

/// The new model applied backward: the old one (with the `meta` of `model`).
pub fn revert_delta(model: &Project, delta: &[DeltaEntry]) -> Result<Project, DeltaError> {
    run(model, delta, false)
}

fn run(model: &Project, delta: &[DeltaEntry], forward: bool) -> Result<Project, DeltaError> {
    let mut v = with_services(model)?;
    let steps: Box<dyn Iterator<Item = &DeltaEntry>> = if forward {
        Box::new(delta.iter())
    } else {
        Box::new(delta.iter().rev())
    };
    for e in steps {
        let (from, to) = if forward {
            (&e.before, &e.after)
        } else {
            (&e.after, &e.before)
        };
        step(&mut v, e, from, to)?;
    }
    let mut p = from_value(&v).map_err(|i| DeltaError::Model(i.message))?;
    p.normalize();
    Ok(p)
}

fn mismatch(e: &DeltaEntry) -> DeltaError {
    DeltaError::Mismatch {
        id: e.id.clone(),
        path: e.path.clone(),
    }
}

/// Sets `pointer` inside `root` to `to` after checking it holds `from` (absent = null).
fn set(
    root: &mut Value,
    pointer: &str,
    from: &Value,
    to: &Value,
    e: &DeltaEntry,
) -> Result<(), DeltaError> {
    let current = root.pointer(pointer).cloned().unwrap_or(Value::Null);
    if &current != from {
        return Err(mismatch(e));
    }
    if to.is_null() {
        let _ = patch::remove(root, pointer);
        Ok(())
    } else {
        patch::add(root, pointer, to.clone()).map_err(|_| mismatch(e))
    }
}

fn step(v: &mut Value, e: &DeltaEntry, from: &Value, to: &Value) -> Result<(), DeltaError> {
    if e.id.is_empty() {
        return set(v, &e.path, from, to, e);
    }
    let prefix = split_id(&e.id)
        .map(|(p, _)| p)
        .ok_or_else(|| DeltaError::NoElement(e.id.clone()))?;
    let (coll, _) = COLLECTIONS
        .iter()
        .find(|(_, p)| *p == prefix)
        .ok_or_else(|| DeltaError::NoElement(e.id.clone()))?;
    let arr = v
        .pointer_mut(coll)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| DeltaError::NoElement(e.id.clone()))?;
    let pos = arr
        .iter()
        .position(|x| x.get("id").and_then(Value::as_str) == Some(e.id.as_str()));
    if e.path.is_empty() {
        let current = pos.map_or(Value::Null, |i| arr[i].clone());
        if &current != from {
            return Err(mismatch(e));
        }
        match (pos, to.is_null()) {
            (Some(i), true) => {
                arr.remove(i);
            }
            (Some(i), false) => arr[i] = to.clone(),
            (None, false) => arr.push(to.clone()),
            (None, true) => {}
        }
        return Ok(());
    }
    let i = pos.ok_or_else(|| DeltaError::NoElement(e.id.clone()))?;
    set(&mut arr[i], &e.path, from, to, e)
}
