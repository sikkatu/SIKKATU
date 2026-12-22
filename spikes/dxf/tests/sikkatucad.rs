// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sheet as SikkatuCAD reads it. The core of SikkatuCAD (`cadbridge`, the
//! commit sikkatu-verify takes, built without JNI) opens the written file in this process
//! through `cadbridge::api_global::call` and answers `info` and `scene`: the same reader
//! and the same picture the app shows. What the tablet still adds is the screen itself
//! (fonts of the device, dash patterns, a tap on an element).
use s_dxf_probe::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One call of the core at a time. A request that names a file opens a session of the
/// global API by itself (at most 4; the least recently used one is dropped to make room)
/// and runs the operation after taking the session table a second time; a call of another
/// test in between can drop that session, and the request answers `no_session` (finding 10
/// of `RESULT.md`). The tests write six files, so the tests share this lock.
static CORE: Mutex<()> = Mutex::new(());

/// Writes the sheet to its own file (tests run in parallel).
fn written(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("s-dxf-cad-{tag}-{}.dxf", std::process::id()));
    acadrust::DxfWriter::new(&build_probe_doc())
        .write_to_file(&path)
        .expect("write");
    path
}

/// One operation of SikkatuCAD on the file; the `data` of the answer.
fn cad(op: &str, path: &Path) -> Value {
    let request = json!({"op": op, "path": path.to_str().expect("utf-8 path")});
    let (status, body) = {
        let _one = CORE.lock().unwrap_or_else(|e| e.into_inner());
        cadbridge::api_global::call(&request.to_string(), true)
    };
    assert_eq!(status, 200, "{op}: {body}");
    let v: Value = serde_json::from_str(&body).expect("JSON answer");
    v["data"].clone()
}

fn prims(scene: &Value) -> &Vec<Value> {
    scene["prims"].as_array().expect("prims")
}

fn texts_of(scene: &Value, ty: &str) -> Vec<(String, f64)> {
    prims(scene)
        .iter()
        .filter(|p| p["k"] == "TEXT" && p["ty"] == ty)
        .map(|p| {
            (
                p["s"].as_str().unwrap_or("").to_string(),
                p["ht"].as_f64().unwrap_or(0.0),
            )
        })
        .collect()
}

#[test]
fn sikkatucad_reads_every_entity() {
    let path = written("info");
    let info = cad("info", &path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(info["unsupported"], json!([]), "{info}");
    assert_eq!(info["warnings"], json!([]), "{info}");
    assert_eq!(info["units"], "Millimeters");
    assert_eq!(info["dwg_version"], "AC1027");
    let classes: Vec<(String, u64)> = info["classes"]
        .as_array()
        .expect("classes")
        .iter()
        .map(|c| {
            (
                c["class"].as_str().unwrap().to_string(),
                c["count"].as_u64().unwrap(),
            )
        })
        .collect();
    let mut classes = classes;
    classes.sort();
    let want: Vec<(String, u64)> = [
        ("ARC", 1),
        ("CIRCLE", 1),
        ("DIMENSION", 1),
        ("HATCH", 2),
        ("INSERT", 2),
        ("LINE", 2),
        ("LWPOLYLINE", 2),
        ("MTEXT", 1),
        ("TABLE", 1),
        ("TEXT", 3),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), *v))
    .collect();
    assert_eq!(classes, want);
    let axis = info["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == LAYER_AXIS)
        .expect("layer AXIS");
    assert_eq!(axis["type"], LINETYPE_AXIS);
}

#[test]
fn sikkatucad_shows_the_measured_dimension() {
    let path = written("dim");
    let scene = cad("scene", &path);
    let _ = std::fs::remove_file(&path);
    // Drawn from the style: whole millimetres, 2.5 mm text times the scale.
    assert_eq!(
        texts_of(&scene, "DIMENSION"),
        [((DIM_TO.0 - DIM_FROM.0).to_string(), 2.5 * SCALE)]
    );
}

#[test]
fn sikkatucad_draws_hatches_and_the_axis_pattern() {
    let path = written("hatch");
    let scene = cad("scene", &path);
    let _ = std::fs::remove_file(&path);
    let p = prims(&scene);
    let fills = p
        .iter()
        .filter(|x| x["ty"] == "HATCH" && x["k"] == "FILL")
        .count();
    let pattern_lines = p
        .iter()
        .filter(|x| x["ty"] == "HATCH" && x["k"] == "LINE")
        .count();
    assert!(fills >= 1, "the solid hatch is a fill");
    assert!(
        pattern_lines > 20,
        "ANSI31 over a 5.8 m wall: {pattern_lines} lines"
    );
    let axis = p
        .iter()
        .find(|x| x["l"] == LAYER_AXIS)
        .expect("the axis line");
    assert_eq!(axis["lt"], json!(LINETYPE_AXIS_PATTERN), "{axis}");
}

#[test]
fn sikkatucad_reads_cyrillic_thai_and_the_link_to_the_model() {
    let path = written("text");
    let scene = cad("scene", &path);
    let _ = std::fs::remove_file(&path);
    let all: Vec<String> = prims(&scene)
        .iter()
        .filter(|x| x["k"] == "TEXT")
        .map(|x| x["s"].as_str().unwrap_or("").to_string())
        .collect();
    for want in [TEXT_COLUMN, TEXT_BEDROOM, TEXT_SHEET_TITLE, TEXT_THAI] {
        assert!(all.iter().any(|s| s == want), "{want} on the screen");
    }
    for row in TABLE_CELLS {
        for cell in row {
            assert!(all.iter().any(|s| s == cell), "table cell {cell}");
        }
    }
    let linked: Vec<&Value> = prims(&scene).iter().filter(|x| !x["g"].is_null()).collect();
    assert_eq!(linked.len(), 1);
    assert_eq!(
        linked[0]["g"],
        WALL_GUID.trim_start_matches("guid:"),
        "{}",
        linked[0]
    );
}

#[test]
fn sikkatucad_shows_model_space_only() {
    let path = written("paper");
    let scene = cad("scene", &path);
    let _ = std::fs::remove_file(&path);
    let on_paper = prims(&scene)
        .iter()
        .filter(|x| x["s"] == TEXT_PAPER)
        .count();
    assert_eq!(
        on_paper, 0,
        "paper layouts are not shown: rule 2 keeps sheets in model space"
    );
}

/// Records the limitation that makes schedules lines and TEXT: `acadrust` writes no text
/// height into TABLE cells, so they come back at the heights of the table style, 0.25 mm in
/// the title and the header and 0.18 mm in the rows (up to 0.5.5 at 0.18 mm everywhere). When
/// this fails, the writer or the reader has changed and the rule can be looked at again.
#[test]
fn table_cells_come_back_tiny() {
    let path = written("table");
    let scene = cad("scene", &path);
    let _ = std::fs::remove_file(&path);
    let heights: Vec<f64> = texts_of(&scene, "TABLE")
        .into_iter()
        .map(|(_, h)| h)
        .collect();
    assert_eq!(heights.len(), 9);
    assert!(heights.iter().all(|h| *h <= 0.25), "{heights:?}");
}
