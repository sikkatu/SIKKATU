// SPDX-License-Identifier: AGPL-3.0-or-later
//! With the cargo feature `cad-lib` the core of SikkatuCAD (crate `cadbridge`, built
//! without JNI) is linked into this process and answers through its library entry
//! `cadbridge::api_global::call`, the entry of `CadLib`, the core of SikkatuCAD for the
//! check `mesh`. `health` and `guide` need no file; `mesh_report` and the pictures (PR 6.10)
//! are made of the IFC files of the samples, written by the test into a temporary directory.
#![cfg(feature = "cad-lib")]

use std::sync::Mutex;

use serde_json::{json, Value};
use sikkatu_verify::cad::{ask, draw};

/// One test at a time: `health` counts the open sessions of the core, which the test of
/// `mesh_report` opens and closes.
static ONE: Mutex<()> = Mutex::new(());

fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn cad_lib_health() {
    let _one = one();
    let (status, body) = cadbridge::api_global::call(r#"{"op":"health"}"#, false);
    assert_eq!(status, 200, "{body}");
    let v: Value = serde_json::from_str(&body).expect("the answer is JSON");
    assert_eq!(v["ok"], true, "{body}");
    assert!(v["data"]["version"].is_string(), "{body}");
    assert!(v["data"]["api"].is_number(), "{body}");
    assert_eq!(v["data"]["sessions"], 0, "{body}");
    assert!(
        v["data"]["max_sessions"].as_u64().unwrap_or(0) > 0,
        "{body}"
    );

    // An unknown operation is refused, not a crash.
    let (status, body) = cadbridge::api_global::call(r#"{"op":"no_such_op"}"#, false);
    assert_eq!(status, 400, "{body}");
    let v: Value = serde_json::from_str(&body).expect("the answer is JSON");
    assert_eq!(v["ok"], false, "{body}");
    assert_eq!(v["error"]["code"], "bad_args", "{body}");
}

/// `guide` hands an agent the rules of the API (`docs/AGENT.md` of SikkatuCAD) without a
/// file or a session; the agent of Sikkatu reads it before it drives SikkatuCAD.
#[test]
fn cad_lib_guide() {
    let _one = one();
    let (status, body) = cadbridge::api_global::call(r#"{"op":"guide"}"#, false);
    assert_eq!(status, 200, "{body}");
    let v: Value = serde_json::from_str(&body).expect("the answer is JSON");
    assert_eq!(v["data"]["format"], "markdown", "{body}");
    let text = v["data"]["text"].as_str().unwrap_or("");
    assert!(
        text.len() > 1000,
        "a whole guide, not a stub: {} bytes",
        text.len()
    );
    assert!(
        text.contains("reason"),
        "the guide explains refusals by reason"
    );
}

/// `mesh_report` through the core in the process says of the IFC files of the samples
/// what `cadtool` said (the records of `tests/cad/`): every product built, the same
/// counts and triangles, no verdict.
#[test]
fn cad_lib_mesh_report_equals_the_records() {
    let _one = one();
    let view = sikkatu_verify::cad_lib().expect("the build has cad-lib");
    assert_eq!(view.kind(), "lib");
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let d = tempfile::tempdir().unwrap();
    for name in ["house-a", "house-b"] {
        let text =
            std::fs::read_to_string(tests.join(format!("fixtures/{name}/project.json"))).unwrap();
        let model = sikkatu_model::from_json_str(&text).unwrap();
        let file = d.path().join(format!("{name}.ifc"));
        std::fs::write(
            &file,
            sikkatu_ifc::export(&model, &Default::default()).unwrap(),
        )
        .unwrap();
        let got = view.mesh_report(&file).expect("the core answers");
        let rec: Value = serde_json::from_str(
            &std::fs::read_to_string(tests.join(format!("cad/{name}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(got["totals"], rec["totals"], "{name}");
        assert_eq!(got["totals"]["failed"], 0, "{name}");
        assert!(got.get("verdict").is_none(), "{name}: {}", got["verdict"]);
        let (issues, _) = sikkatu_verify::mesh_findings(view.as_ref(), &file, Some(&model));
        assert_eq!(issues, [], "{name}");
    }
    // A file the core cannot read is a finding, not a crash.
    let bad = d.path().join("bad.ifc");
    std::fs::write(&bad, b"not a step file").unwrap();
    let (issues, report) = sikkatu_verify::mesh_findings(view.as_ref(), &bad, None);
    assert!(report.is_none());
    assert_eq!(issues[0].data.as_ref().unwrap()["reason"], "cad-error");
}

/// Slopes that meet at a ridge and along the hips (PR 5.7): the core builds them as they are
/// meant, swept straight up and not across their planes. The box round the house ends at the
/// eaves and, above, at the ridge with the thickness of the roof measured across a slope.
#[test]
fn cad_lib_slopes_meet() {
    let _one = one();
    let view = sikkatu_verify::cad_lib().expect("the build has cad-lib");
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let read = |rel: &str| std::fs::read_to_string(tests.join(rel)).unwrap();
    let d = tempfile::tempdir().unwrap();
    for name in ["b01", "b11"] {
        let mut p = sikkatu_model::from_json_str(&read("fixtures/empty/project.json")).unwrap();
        let run: Value = serde_json::from_str(&read(&format!("plans/{name}.seed1.json"))).unwrap();
        let c = &run["candidates"][0];
        p.levels = serde_json::from_value(c["levels"].clone()).unwrap();
        p.grid = serde_json::from_value(c["grid"].clone()).unwrap();
        p.lib.materials = serde_json::from_value(c["lib"]["materials"].clone()).unwrap();
        p.lib.wall_types = serde_json::from_value(c["lib"]["wall_types"].clone()).unwrap();
        p.lib.opening_types = serde_json::from_value(c["lib"]["opening_types"].clone()).unwrap();
        p.arch = serde_json::from_value(c["arch"].clone()).unwrap();
        let file = d.path().join(format!("{name}.ifc"));
        std::fs::write(&file, sikkatu_ifc::export(&p, &Default::default()).unwrap()).unwrap();
        let got = view.mesh_report(&file).expect("the core answers");
        assert_eq!(got["totals"]["failed"], 0, "{name}");
        let roof = &p.arch.roofs[0];
        let slopes = sikkatu_model::roof::slopes_of(roof);
        assert!(slopes.len() > 1, "{name}");
        let up = roof.thickness_or_default().0 as f64 * slopes[0].long();
        let ends = |k: usize| {
            let all = || {
                slopes
                    .iter()
                    .flat_map(|s| s.ring().iter().map(move |q| q[k]))
            };
            let (lo, hi) = (all().reduce(f64::min), all().reduce(f64::max));
            (lo.unwrap() / 1000.0, hi.unwrap() / 1000.0)
        };
        let near = |end: &str, k: usize, want: f64| {
            let have = got["bbox_m"][end][k].as_f64().unwrap();
            assert!(
                (have - want).abs() < 0.001,
                "{name} {end} {k}: {have} for {want}"
            );
        };
        for k in 0..2 {
            near("min", k, ends(k).0);
            near("max", k, ends(k).1);
        }
        near("max", 2, ends(2).1 + up / 1000.0);
    }
}

/// The building services of the sample (PR 8.2) as the core sees them: every device and pipe
/// builds, what the model joins is joined there and nothing else, each passage of a wall or a
/// slab has its opening with the run it is for, and no pipe goes through another one.
#[test]
fn cad_lib_reads_the_services() {
    let _one = one();
    let view = sikkatu_verify::cad_lib().expect("the build has cad-lib");
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let text = std::fs::read_to_string(tests.join("mep/ifc/project.json")).unwrap();
    let model = sikkatu_model::from_json_str(&text).unwrap();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("services.ifc");
    std::fs::write(
        &file,
        sikkatu_ifc::export(&model, &Default::default()).unwrap(),
    )
    .unwrap();
    let (issues, _) = sikkatu_verify::mesh_findings(view.as_ref(), &file, Some(&model));
    assert_eq!(issues, []);

    let said = |op: &str| ask(&file, json!({"op": op})).unwrap();
    // Open are the ends of the house: the two drains, the inlet, the top of the stack and the
    // two ducts. A port without a size is one of a device or of a control line.
    let nets = said("mep_check");
    assert_eq!(
        (&nets["errors"], &nets["warnings"]),
        (&json!(0), &json!(6)),
        "{nets}"
    );
    let found = nets["findings"].as_array().unwrap();
    let kinds = ["open_port", "port_size_unknown"];
    let known = |f: &Value| kinds.iter().any(|k| f["kind"] == *k);
    assert!(found.iter().all(known), "{nets}");

    let passages = said("penetrations");
    assert_eq!(passages["total"], 28);
    assert_eq!(passages["without_opening"], 0, "{passages}");
    let table = said("penetration_table");
    let rows = table["rows"].as_array().unwrap();
    assert_eq!((rows.len(), &table["without_opening"]), (23, &json!(0)));
    let row = rows.iter().find(|r| r["host_name"] == "wal-5").unwrap();
    let expected = json!([400, 40, 1300, "water", true]);
    let read = ["axis_z_mm", "d_mm", "offset_mm", "kind", "sleeve"].map(|k| row[k].clone());
    assert_eq!(json!(read), expected, "{row}");

    let clash = said("clash");
    assert_eq!(clash["total"], 0, "{clash}");
    let _ = cadbridge::api_global::call(r#"{"op":"close_all"}"#, true);
}

/// The core draws a house and says from where, keeps the file open for the next picture, and
/// tells what is at a pixel; a request it does not take is refused in its words.
#[test]
fn cad_lib_draws_a_house() {
    let _one = one();
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let text = std::fs::read_to_string(tests.join("fixtures/house-a/project.json")).unwrap();
    let model = sikkatu_model::from_json_str(&text).unwrap();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("house-a.ifc");
    let ifc = sikkatu_ifc::export(&model, &Default::default()).unwrap();
    std::fs::write(&file, ifc).unwrap();

    let request = json!({"size": [200, 150], "camera": {"azimuth": 35, "elevation": 24}});
    let drawn = draw(&file, request.clone()).unwrap();
    assert!(drawn.png.starts_with(b"\x89PNG"));
    let side = |at: usize| u32::from_be_bytes(drawn.png[at..at + 4].try_into().unwrap());
    assert_eq!((side(16), side(20)), (200, 150));
    assert_eq!(drawn.said["camera"]["eye"].as_array().unwrap().len(), 3);
    assert_eq!(draw(&file, request.clone()).unwrap().png, drawn.png);

    let mut at = request;
    at["op"] = "pick".into();
    at["at"] = json!([100, 75]);
    let known = sikkatu_ifc::planned(&model);
    let hit = ask(&file, at).unwrap()["hit"]["guid"].take();
    assert!(known.iter().any(|p| hit == p.guid.as_str()), "{hit}");
    let e = draw(&file, json!({"size": "large"})).err().unwrap();
    assert!(e.starts_with("cad-lib: bad_args"), "{e}");
    let _ = cadbridge::api_global::call(r#"{"op":"close_all"}"#, true);
}
