// SPDX-License-Identifier: AGPL-3.0-or-later
//! JSON Pointer (RFC 6901) and JSON Patch (RFC 6902): `add`, `remove`, `replace`,
//! `move`, `copy`, `test`. The broken fixtures are patches to `house-a`, and the checks
//! of later crates read the same files, so the patch code lives here.

use serde_json::Value;

/// The reference tokens of a pointer (`""` is the whole document).
pub fn tokens(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if !pointer.starts_with('/') {
        return Err(format!("pointer {pointer:?} does not start with /"));
    }
    Ok(pointer[1..]
        .split('/')
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect())
}

fn index(token: &str, len: usize, allow_end: bool) -> Result<usize, String> {
    if allow_end && token == "-" {
        return Ok(len);
    }
    let i: usize = token
        .parse()
        .map_err(|_| format!("{token:?} is not an array index"))?;
    let max = if allow_end {
        len
    } else {
        len.saturating_sub(1)
    };
    if (token.len() > 1 && token.starts_with('0')) || i > max || (!allow_end && len == 0) {
        return Err(format!("index {token} out of range"));
    }
    Ok(i)
}

/// The parent container of the target and the last token.
fn parent<'a>(doc: &'a mut Value, pointer: &str) -> Result<(&'a mut Value, String), String> {
    let mut t = tokens(pointer)?;
    let last = t.pop().ok_or("the whole document has no parent")?;
    let mut cur = doc;
    for tok in &t {
        cur = match cur {
            Value::Object(m) => m
                .get_mut(tok)
                .ok_or_else(|| format!("no {tok:?} in {pointer}"))?,
            Value::Array(a) => {
                let i = index(tok, a.len(), false)?;
                &mut a[i]
            }
            _ => return Err(format!("{pointer}: {tok:?} is inside a scalar")),
        };
    }
    Ok((cur, last))
}

/// Adds or replaces at `pointer` (the RFC `add`).
pub fn add(doc: &mut Value, pointer: &str, value: Value) -> Result<(), String> {
    if pointer.is_empty() {
        *doc = value;
        return Ok(());
    }
    let (p, last) = parent(doc, pointer)?;
    match p {
        Value::Object(m) => {
            m.insert(last, value);
            Ok(())
        }
        Value::Array(a) => {
            let i = index(&last, a.len(), true)?;
            a.insert(i, value);
            Ok(())
        }
        _ => Err(format!("{pointer}: parent is a scalar")),
    }
}

/// Removes the value at `pointer` and returns it.
pub fn remove(doc: &mut Value, pointer: &str) -> Result<Value, String> {
    let (p, last) = parent(doc, pointer)?;
    match p {
        Value::Object(m) => m
            .remove(&last)
            .ok_or_else(|| format!("no value at {pointer}")),
        Value::Array(a) => {
            let i = index(&last, a.len(), false)?;
            Ok(a.remove(i))
        }
        _ => Err(format!("{pointer}: parent is a scalar")),
    }
}

/// Replaces an existing value.
pub fn replace(doc: &mut Value, pointer: &str, value: Value) -> Result<(), String> {
    let target = doc
        .pointer_mut(pointer)
        .ok_or_else(|| format!("no value at {pointer}"))?;
    *target = value;
    Ok(())
}

/// Applies a JSON Patch document (an array of operations) in order.
pub fn apply_patch(doc: &mut Value, patch: &Value) -> Result<(), String> {
    let ops = patch
        .as_array()
        .ok_or("a patch is an array of operations")?;
    for op in ops {
        let get = |k: &str| op.get(k).and_then(Value::as_str);
        let path = get("path").ok_or("an operation needs path")?;
        let value = || op.get("value").cloned().ok_or("the operation needs value");
        match get("op") {
            Some("add") => add(doc, path, value()?)?,
            Some("remove") => {
                remove(doc, path)?;
            }
            Some("replace") => replace(doc, path, value()?)?,
            Some("move") => {
                let from = get("from").ok_or("move needs from")?;
                let v = remove(doc, from)?;
                add(doc, path, v)?;
            }
            Some("copy") => {
                let from = get("from").ok_or("copy needs from")?;
                let v = doc
                    .pointer(from)
                    .cloned()
                    .ok_or_else(|| format!("no value at {from}"))?;
                add(doc, path, v)?;
            }
            Some("test") => {
                if doc.pointer(path) != Some(&value()?) {
                    return Err(format!("test failed at {path}"));
                }
            }
            other => return Err(format!("unknown operation {other:?}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rfc_6902_operations() {
        let mut d = json!({"a": {"b": [1, 2]}, "c~d": 1, "e/f": 2});
        let patch = json!([
            {"op": "add", "path": "/a/b/-", "value": 3},
            {"op": "add", "path": "/a/b/0", "value": 0},
            {"op": "replace", "path": "/c~0d", "value": 5},
            {"op": "remove", "path": "/e~1f"},
            {"op": "copy", "from": "/a/b", "path": "/g"},
            {"op": "move", "from": "/g", "path": "/h"},
            {"op": "test", "path": "/h/3", "value": 3}
        ]);
        apply_patch(&mut d, &patch).unwrap();
        assert_eq!(
            d,
            json!({"a": {"b": [0, 1, 2, 3]}, "c~d": 5, "h": [0, 1, 2, 3]})
        );
        assert!(apply_patch(
            &mut d,
            &json!([{"op": "replace", "path": "/nope", "value": 1}])
        )
        .is_err());
        assert!(apply_patch(
            &mut d,
            &json!([{"op": "test", "path": "/c~0d", "value": 4}])
        )
        .is_err());
        assert!(apply_patch(&mut d, &json!([{"op": "remove", "path": "/a/b/9"}])).is_err());
    }
}
