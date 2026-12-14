// SPDX-License-Identifier: AGPL-3.0-or-later
//! With the cargo feature `cad-lib` the core of SikkatuCAD (crate `cadbridge`, built
//! without JNI) is linked into this process and answers through its library entry
//! `cadbridge::api_global::call`, the entry of `CadLib`, the core of SikkatuCAD for the
//! check `mesh`. `health` and `guide` need no file; `mesh_report` runs on the IFC files of
//! the samples, written by the test into a temporary directory.
#![cfg(feature = "cad-lib")]

use std::sync::Mutex;

use serde_json::Value;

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
