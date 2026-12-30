// SPDX-License-Identifier: AGPL-3.0-or-later
//! The check `mesh`: the core of SikkatuCAD on the IFC file of a release, through
//! `CadView`. The records of `tests/cad/` stand for SikkatuCAD (`CadRecorded`), the
//! scripts of `tests/stub/` for its `cadtool` (`CadTool`); the core in the process
//! (`CadLib`) has its own tests in `cad_lib.rs`.
//!
//! The tests never write into `tests/`: `cargo xtask cad-record` writes the records.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Severity};
use sikkatu_verify::{
    mesh_findings, skipped_lines, verify_in, Beside, CadRecorded, CadTool, CadView, MESH,
    NO_CAD_VIEW,
};

fn tests_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn model(name: &str) -> Project {
    let p = tests_dir().join(format!("fixtures/{name}/project.json"));
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

fn record(name: &str) -> CadRecorded {
    CadRecorded::load(&tests_dir().join(format!("cad/{name}.json"))).unwrap()
}

fn stub(name: &str) -> CadTool {
    CadTool::new(tests_dir().join(format!("stub/{name}")))
}

fn beside<'a>(release: Option<&'a Path>, cad: Option<&'a dyn CadView>) -> Beside<'a> {
    Beside {
        release,
        cad,
        ..Beside::default()
    }
}

/// A release of `model` in `dir`: its IFC file and the counts `export.all` writes.
fn release(model: &Project, dir: &Path) {
    let bytes = sikkatu_ifc::export(model, &Default::default()).unwrap();
    fs::write(dir.join("model.ifc"), bytes).unwrap();
    let manifest = json!({
        "files": [{"path": "model.ifc"}],
        "counts": {"ifc": sikkatu_ifc::expected(model).to_json()},
    });
    fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
}

#[test]
fn cad_view_a_failed_product_is_ifc_mesh_failed() {
    let house = model("house-a");
    let failed = record("house-a-failed");
    let d = tempfile::tempdir().unwrap();
    release(&house, d.path());
    let r = verify_in(&house, None, beside(Some(d.path()), Some(&failed))).unwrap();
    assert!(r.checks_run.iter().any(|c| c == MESH), "{:?}", r.checks_run);
    assert_eq!(r.issues.len(), 1, "{:?}", r.issues);
    let i = &r.issues[0];
    assert_eq!(i.code.as_str(), "ifc-mesh-failed");
    assert_eq!(i.severity, Severity::Error);
    assert_eq!(i.ids, ["wal-1"]);
    assert!(i.message.contains("failed 1/197"), "{}", i.message);
    let data = i.data.as_ref().unwrap();
    assert_eq!(data["view"], "recorded");
    assert_eq!(data["reason"], "mesh");
    assert_eq!(data["failed"][0]["class"], "IfcWall");
    assert_eq!(r.stats["mesh_failed"], 1.0);
    // Without a view the release passes: the check is skipped and the answer says so.
    let r = verify_in(&house, None, beside(Some(d.path()), None)).unwrap();
    assert_eq!(r.score().errors, 0, "{:?}", r.issues);
    assert!(r
        .checks_skipped
        .iter()
        .any(|s| s.check == MESH && s.reason == NO_CAD_VIEW));
    let line = &skipped_lines(&r.checks_skipped)[0];
    assert!(r.not_verified.contains(line));
}

#[test]
fn cad_view_clean_records_give_nothing() {
    for (name, products) in [("house-a", 197.0), ("house-b", 230.0)] {
        let house = model(name);
        let d = tempfile::tempdir().unwrap();
        release(&house, d.path());
        let r = verify_in(&house, None, beside(Some(d.path()), Some(&record(name)))).unwrap();
        assert_eq!(r.issues, [], "{name}");
        // The samples have no loads, no analysis, no bars and no rafters; every other check
        // runs.
        let skipped: Vec<&str> = r.checks_skipped.iter().map(|k| k.check.as_str()).collect();
        let want = [
            "stale-loads",
            "weights",
            "results",
            "design",
            "bars",
            "rafters",
        ];
        assert_eq!(skipped, want, "{name}");
        assert_eq!(r.stats["mesh_products"], products, "{name}");
        let lines = skipped_lines(&r.checks_skipped);
        assert_eq!(lines.len(), 2, "of the bars and of the rafters: {lines:?}");
    }
}

/// Where the check of the meshes stands among those that were skipped.
fn mesh_at(r: &sikkatu_verify::VerifyReport) -> usize {
    let mut all = r.checks_skipped.iter();
    all.position(|s| s.check == MESH).unwrap()
}

#[test]
fn cad_view_needs_a_release() {
    let house = model("house-a");
    for cad in [None, Some(&record("house-a") as &dyn CadView)] {
        let r = verify_in(&house, None, beside(None, cad)).unwrap();
        let mesh: Vec<_> = r
            .checks_skipped
            .iter()
            .filter(|s| s.check == MESH)
            .collect();
        assert_eq!(mesh.len(), 1);
        assert_eq!(mesh[0].reason, "no-release");
        assert!(skipped_lines(&r.checks_skipped[mesh_at(&r)..]).is_empty());
    }
}

#[test]
fn cad_view_a_verdict_alone_is_a_finding() {
    let mut data: Value =
        serde_json::from_str(&fs::read_to_string(tests_dir().join("cad/house-a.json")).unwrap())
            .unwrap();
    data["verdict"] = json!("suspect_units");
    let view = CadRecorded::new(data);
    let (issues, _) = mesh_findings(&view, Path::new("model.ifc"), None);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].data.as_ref().unwrap()["reason"], "verdict");
    assert!(issues[0].message.contains("verdict suspect_units"));
    assert!(issues[0].ids.is_empty());
}

#[test]
fn cad_view_through_cadtool() {
    let house = model("house-a");
    let d = tempfile::tempdir().unwrap();
    release(&house, d.path());
    let file = d.path().join("model.ifc");
    let (issues, report) = mesh_findings(&stub("cadtool-ok"), &file, Some(&house));
    assert_eq!(issues, []);
    assert_eq!(report.unwrap()["totals"]["products"], 197);
    let (issues, _) = mesh_findings(&stub("cadtool-failed"), &file, Some(&house));
    assert_eq!(issues[0].ids, ["wal-1"]);
    assert_eq!(issues[0].data.as_ref().unwrap()["view"], "tool");
    // A cadtool that fails, or that is not there, is a finding too: the file was not
    // checked, and a release is not made on a guess.
    for (view, said) in [
        (stub("cadtool-error"), "ERR:read"),
        (
            CadTool::new(tests_dir().join("stub/no-such-cadtool")),
            "cadtool:",
        ),
    ] {
        let (issues, report) = mesh_findings(&view, &file, Some(&house));
        assert!(report.is_none());
        assert_eq!(issues.len(), 1);
        let data = issues[0].data.as_ref().unwrap();
        assert_eq!(data["reason"], "cad-error");
        assert!(issues[0].message.contains(said), "{}", issues[0].message);
    }
}

#[test]
fn cad_view_finds_cadtool_by_path_and_name() {
    let base = tests_dir().join("..");
    assert!(CadTool::find("tests/stub/cadtool-ok", &base).is_some());
    assert!(CadTool::find("tests/stub/no-such-cadtool", &base).is_none());
    // A file that may not be run is not a cadtool.
    assert!(CadTool::find("tests/cad/house-a.json", &base).is_none());
    assert!(CadTool::find("sh", &base).is_some(), "sh is in PATH");
    assert!(CadTool::find("", &base).is_none());
}

/// A record is about one IFC file: when the writer changes the file of a sample, the
/// record of the sample is made again (`cargo xtask cad-record`).
#[test]
fn cad_view_records_follow_the_ifc() {
    for (name, of, live) in [
        ("house-a", "house-a", true),
        ("house-b", "house-b", true),
        ("house-a-failed", "house-a", false),
    ] {
        let rec: Value = serde_json::from_str(
            &fs::read_to_string(tests_dir().join(format!("cad/{name}.json"))).unwrap(),
        )
        .unwrap();
        let line = fs::read_to_string(tests_dir().join(format!("ifc/{of}.sha256"))).unwrap();
        let sha = line.split_whitespace().next().unwrap();
        assert_eq!(
            rec["ifc_sha256"], sha,
            "tests/cad/{name}.json is about another IFC file: cargo xtask cad-record"
        );
        assert_eq!(rec["recorded"], live, "{name}");
        assert!(rec["source"].as_str().is_some_and(|s| !s.is_empty()));
    }
}
