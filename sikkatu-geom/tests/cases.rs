// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every case of `tests/geom/cases.json` against its hand-computed answer, and the full
//! results against `tests/geom/results.json` byte for byte: the same file on x86_64 and
//! on aarch64 means both compute the same bits. `SIKKATU_GEOM_WRITE=1` rewrites the file.

use serde_json::{json, Value};
use sikkatu_geom::{difference, intersection, is_closed, union, Location, Poly, Pt, Region};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn cases() -> Vec<Value> {
    let path = root().join("tests/geom/cases.json");
    let text = std::fs::read_to_string(&path).expect("tests/geom/cases.json");
    let v: Value = serde_json::from_str(&text).expect("cases.json is JSON");
    v["cases"].as_array().expect("cases").clone()
}

fn pts(v: &Value) -> Vec<Pt> {
    v.as_array()
        .expect("point list")
        .iter()
        .map(|p| Pt::new(p[0].as_i64().unwrap(), p[1].as_i64().unwrap()))
        .collect()
}

fn region_json(r: &Region) -> Value {
    let contour = |p: &Poly| -> Value { p.points().iter().map(|q| json!([q.x, q.y])).collect() };
    let shapes: Vec<Value> = r
        .shapes
        .iter()
        .map(|s| {
            let mut c = vec![contour(&s.outer)];
            c.extend(s.holes.iter().map(contour));
            Value::Array(c)
        })
        .collect();
    json!({"area_mm2": r.area() as i64, "shapes": shapes})
}

fn compute(case: &Value) -> Value {
    let raw = pts(&case["poly"]);
    let poly = Poly::new(raw.clone());
    let other = || Poly::new(pts(&case["other"]));
    let pt = || {
        let p = &case["pt"];
        Pt::new(p[0].as_i64().unwrap(), p[1].as_i64().unwrap())
    };
    match case["op"].as_str().unwrap() {
        "signed_area" => json!({"area_mm2": poly.signed_area() as i64}),
        "orientation" => json!({"ccw": poly.is_ccw()}),
        "closed" => json!({"closed": is_closed(&raw)}),
        "self_intersects" => json!({"self_intersects": poly.self_intersects()}),
        "point_in" => json!({"inside": poly.contains(pt())}),
        "locate" => {
            let location = match poly.locate(pt()) {
                Location::Inside => "inside",
                Location::Boundary => "boundary",
                Location::Outside => "outside",
            };
            json!({ "location": location })
        }
        "inset" => region_json(&poly.inset(case["offset_mm"].as_i64().unwrap()).unwrap()),
        "buildable" => {
            let offs: Vec<i64> = case["edge_offsets_mm"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d.as_i64().unwrap())
                .collect();
            region_json(&poly.buildable(&offs).unwrap())
        }
        "intersection" => region_json(&intersection(&poly, &other()).unwrap()),
        "union" => region_json(&union(&poly, &other()).unwrap()),
        "difference" => region_json(&difference(&poly, &other()).unwrap()),
        op => panic!("unknown op {op}"),
    }
}

/// Numbers exactly or within `tol_mm2`, everything else exactly; `note` is a comment.
fn matches(result: &Value, expected: &Value) -> bool {
    let tol = expected["tol_mm2"].as_i64().unwrap_or(0);
    expected.as_object().unwrap().iter().all(|(k, v)| {
        if k == "note" || k == "tol_mm2" || k == "bbox_mm" {
            return true;
        }
        match (result.get(k), v.as_i64()) {
            (Some(r), Some(e)) if r.is_i64() => (r.as_i64().unwrap() - e).abs() <= tol,
            (Some(r), _) => r == v,
            _ => false,
        }
    })
}

fn results_text() -> String {
    let results: Vec<Value> = cases()
        .iter()
        .map(|c| json!({"id": c["id"], "result": compute(c)}))
        .collect();
    let mut s = serde_json::to_string_pretty(&json!({ "results": results })).unwrap();
    s.push('\n');
    s
}

#[test]
fn at_least_20_cases_with_unique_ids() {
    let cases = cases();
    assert!(cases.len() >= 20, "need at least 20 cases");
    let mut ids: Vec<&str> = cases.iter().map(|c| c["id"].as_str().unwrap()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), cases.len(), "case ids repeat");
}

#[test]
fn every_case_matches_its_hand_answer() {
    let mut bad = Vec::new();
    for case in cases() {
        let expected = &case["expected"];
        assert!(
            expected
                .as_object()
                .is_some_and(|o| o.keys().any(|k| k != "note" && k != "tol_mm2")),
            "case {} has no answer",
            case["id"]
        );
        let result = compute(&case);
        if !matches(&result, expected) {
            bad.push(format!("{}: got {result}, expected {expected}", case["id"]));
        }
    }
    assert!(bad.is_empty(), "mismatches:\n{}", bad.join("\n"));
}

#[test]
fn results_file_is_byte_identical() {
    let text = results_text();
    let arch = std::env::consts::ARCH;
    let copy = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("geom-results.{arch}.json"));
    std::fs::write(&copy, &text).unwrap();
    let path = root().join("tests/geom/results.json");
    if std::env::var("SIKKATU_GEOM_WRITE").as_deref() == Ok("1") {
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).expect("tests/geom/results.json");
    assert!(
        committed == text,
        "results differ from tests/geom/results.json on {arch}; this run is in {}",
        copy.display()
    );
}
