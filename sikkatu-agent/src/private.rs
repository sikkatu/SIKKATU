// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the plot is stays with the user (PR 3.11): before the answers of operations go
//! to the model, the location is taken out of them. The model gets the size of the plot
//! from `model.summary` and the brief; it never needs to know where the plot lies.
//!
//! Taken out, wherever they stand: the contour of the plot (`boundary`), the project
//! origin on the map (`utm_origin`), the latitude and longitude of boreholes (`lat`,
//! `lon`) and the words of a report about the site (`site_text`, an address as a rule).
//! A value reached by a JSON Pointer through one of them (`model.get` of
//! `/site/boundary`, a change of `/site/boundary/value` in `ops.log`) is taken out too.

use serde_json::{Map, Value};

/// What stands in place of a value taken out.
pub const HIDDEN: &str = "[hidden: location]";

/// The keys whose values say where the plot is.
pub const PRIVATE: [&str; 5] = ["boundary", "utm_origin", "lat", "lon", "site_text"];

/// The keys of an object that hold what its pointer reaches: `model.get` (`pointer`,
/// `value`), a change of the journal (`path`, `before`, `after`).
const REACHED: [&str; 3] = ["value", "before", "after"];

/// Whether the JSON Pointer `p` goes through a private key.
fn private_pointer(p: &str) -> bool {
    p.split('/').any(|seg| PRIVATE.contains(&seg))
}

/// `v` without the location of the plot.
pub fn without_location(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let through = ["pointer", "path"]
                .iter()
                .filter_map(|k| map.get(*k).and_then(Value::as_str))
                .any(private_pointer);
            let mut out = Map::new();
            for (k, x) in map {
                let hide = PRIVATE.contains(&k.as_str())
                    || (through && REACHED.contains(&k.as_str()) && !x.is_null());
                let value = if hide {
                    Value::String(HIDDEN.to_string())
                } else {
                    without_location(x)
                };
                out.insert(k.clone(), value);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(without_location).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_location_is_taken_out() {
        let v = json!({
            "site": {"boundary": {"value": [[0, 0], [23457, 0]]},
                     "utm_origin": {"value": {"zone": 47, "east_mm": 473215}},
                     "setbacks": {"value": [2000]}},
            "geology": {"report": {"site_text": "Lot 12, Moo 4", "lab": "X"},
                        "boreholes": [{"id": "bh-1", "lat": 8.607165, "lon": 98.045912,
                                       "x_mm": 12000}]},
            "lines": [{"delta": [{"id": "", "path": "/site/boundary/value",
                                  "before": null, "after": [[0, 0], [23457, 0]]},
                                 {"id": "", "path": "/brief/levels_count/value",
                                  "before": null, "after": 2}]}],
            "got": {"pointer": "/geology/boreholes/0/lat", "value": 8.607165}
        });
        let out = without_location(&v).to_string();
        for gone in ["23457", "473215", "Lot 12", "8.607165", "98.045912"] {
            assert!(!out.contains(gone), "{gone} in {out}");
        }
        // What is not the location stays: setbacks, the lab, the place of a borehole in
        // the project, a change of the brief, a value that was not there.
        for kept in ["2000", "\"X\"", "12000", "\"after\":2", "\"before\":null"] {
            assert!(out.contains(kept), "{kept} not in {out}");
        }
        assert_eq!(without_location(&json!("plain")), json!("plain"));
    }
}
