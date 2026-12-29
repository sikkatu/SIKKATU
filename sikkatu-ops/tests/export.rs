// SPDX-License-Identifier: AGPL-3.0-or-later
//! `export.all`: the release of the IFC file in `out/` with its `manifest.json`, the
//! gates of the checks before it, `edited/` left alone, and the swap of `out/` that a
//! crash cannot leave half done.
//!
//! The crash runs this test binary again as a child process (the ignored test
//! `child_export`) with `SIKKATU_FAILPOINT=during-out-swap`; every call of
//! `export_swap_crash` goes through a child, so the parent never reaches the crash point
//! even when the variable is set for the whole run.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, sha256_hex, to_canonical, Project, Timestamp};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Effect, Env, Journal, Reply, Store};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixed_clock() -> Timestamp {
    Timestamp::parse("2026-02-01T00:00:00Z").unwrap()
}

fn user() -> Env<'static> {
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = fixed_clock;
    e
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c
}

fn house_a() -> Project {
    let p = repo().join("tests/fixtures/house-a/project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

fn code(r: &Reply) -> &'static str {
    r.error.as_ref().map_or("ok", |e| e.code.as_str())
}

/// Every file under `dir` with its bytes.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for e in entries {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.insert(
                    p.strip_prefix(dir).unwrap().to_path_buf(),
                    fs::read(&p).unwrap(),
                );
            }
        }
    }
    out
}

fn export(dir: &Path) -> Reply {
    dispatch(&call("export.all", json!({}), dir), &user())
}

#[test]
fn export_writes_the_release() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    let r = export(&dir);
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.effect, Some(Effect::Additive));
    assert!(r.seq.is_some());
    let manifest = r.result.clone().unwrap();
    let model = Store::new(&dir, &NoReplay).load().unwrap();
    assert_eq!(manifest["model_hash"], model.model_hash().unwrap().as_str());
    assert_eq!(manifest["generated_from"], model.meta.updated_at.as_str());
    // With the floor on the ground, that is no element of the model (PR 5.6).
    let house = sikkatu_ifc::IfcOptions {
        ground_mm: 120,
        ..Default::default()
    };
    assert_eq!(
        manifest["counts"]["ifc"],
        sikkatu_ifc::expected_with(&model, &house).to_json()
    );
    assert_eq!(manifest["verify"]["errors"], 0);
    assert_eq!(manifest["options"], json!({"rebar": "full"}));
    // The norms the release was judged by: the package, its edition and its data (PR 4.1).
    let norms = sikkatu_norms::package("sp-ru").unwrap();
    assert_eq!(
        manifest["norm_package"],
        json!({"id": "sp-ru", "edition": norms.edition(), "hash": norms.hash().as_str()})
    );
    // The files are those the manifest names, and the manifest is on disk as answered,
    // keys sorted. The plot of the sample has a place on the map (PR 4.8). What the house is made
    // of stands in a directory of its own (PR 5.5, `tests/quantities.rs`), and so do its drawings
    // (PR 6.4, `tests/drawings.rs`).
    let ifc = fs::read(dir.join("out/model.ifc")).unwrap();
    let kml = fs::read(dir.join("out/model.kml")).unwrap();
    let files = manifest["files"].as_array().unwrap();
    assert_eq!(
        files[..2],
        [
            json!({"path": "model.ifc", "bytes": ifc.len(), "sha256": sha256_hex(&ifc), "phase": 2}),
            json!({"path": "model.kml", "bytes": kml.len(), "sha256": sha256_hex(&kml), "phase": 4}),
        ]
    );
    for f in &files[2..] {
        let path = f["path"].as_str().unwrap();
        let phase = if path.starts_with("schedules/") { 5 } else { 6 };
        let known = phase == 5 || path.starts_with("drawings/A-") || path == "setout.csv";
        assert!(known && f["phase"] == phase, "{f}");
        let bytes = fs::read(dir.join("out").join(path)).unwrap();
        assert_eq!(f["sha256"], sha256_hex(&bytes).as_str());
    }
    let text = fs::read_to_string(dir.join("out/manifest.json")).unwrap();
    let on_disk: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(on_disk, manifest);
    assert_eq!(
        text,
        to_canonical(&on_disk).unwrap(),
        "canonical, keys sorted"
    );
    assert_eq!(
        fs::read_dir(dir.join("out")).unwrap().count(),
        6,
        "model.ifc, model.kml, drawings/, setout.csv, schedules/ and manifest.json"
    );
    // The release is fresh, and the check of the release now runs and passes.
    let r = dispatch(&call("out.list", json!({}), &dir), &user());
    let o = r.result.unwrap();
    assert_eq!(
        (o["fresh"].clone(), o["files"][0]["state"].clone()),
        (json!(true), json!("ok"))
    );
    let r = dispatch(&call("verify.all", json!({}), &dir), &user());
    let v = r.result.unwrap();
    assert_eq!(
        v["checks_run"],
        json!([
            "schema",
            "input",
            "plan",
            "stale-plan",
            "brief",
            "norm-data",
            "stale-struct",
            "load-path",
            "lateral",
            "continuity",
            "piles",
            "floating",
            "bearing",
            "overlap",
            "relations",
            "export"
        ])
    );
    assert_eq!(v["issues"], json!([]));
    assert!(v["stats"]["ifc_products"].as_f64().unwrap() > 100.0);
    // A second release of the same model is the same bytes.
    let before = tree(&dir.join("out"));
    assert!(export(&dir).ok);
    assert_eq!(tree(&dir.join("out")), before);
    // The parts without a writer are refused by name.
    for part in ["report", "pdf"] {
        let r = dispatch(&call("export.all", json!({"only": part}), &dir), &user());
        assert_eq!(code(&r), "bad-args", "{part}");
        let e = r.error.unwrap();
        assert_eq!(
            (e.data["path"].clone(), e.data["reason"].clone()),
            (json!("/only"), json!("export-no-writer"))
        );
    }
    let r = dispatch(
        &call("export.all", json!({"only": "ifc", "rebar": "none"}), &dir),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
}

struct NoReplay;
impl sikkatu_ops::Replay for NoReplay {
    fn replay(&self, _: &sikkatu_ops::Line, _: &mut Project) -> Result<(), String> {
        Err("no replay".into())
    }
}

#[test]
fn export_keeps_edited_file() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    fs::create_dir_all(dir.join("edited")).unwrap();
    fs::write(dir.join("edited/model.ifc"), b"the user's edited copy").unwrap();
    let edited = tree(&dir.join("edited"));
    for _ in 0..2 {
        let r = export(&dir);
        assert!(r.ok, "{}", r.to_json());
        let files = r.result.unwrap()["files"].clone();
        assert_eq!(files[0]["path"], "model.ifc");
        assert_eq!(tree(&dir.join("edited")), edited);
    }
}

#[test]
fn export_checks_blocked() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    let mut v = serde_json::to_value(house_a()).unwrap();
    v["arch"]["walls"][0]["level"] = json!("lvl-99");
    Store::create(&dir, &sikkatu_model::from_value(&v).unwrap()).unwrap();
    let r = export(&dir);
    assert_eq!(code(&r), "checks-blocked", "{}", r.to_json());
    let e = r.error.unwrap();
    assert_eq!(e.data["reason"], "checks-gate");
    let codes: Vec<&str> = e.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(codes.contains(&"ref-missing"), "{codes:?}");
    // The same findings as the gate of the suite gives, and nothing was released.
    let model = Store::new(&dir, &NoReplay).load().unwrap();
    assert_eq!(
        e.issues,
        sikkatu_verify::gate_findings("export.all", &model).unwrap()
    );
    assert!(!dir.join("out").exists() && !dir.join("out.tmp").exists());
    let last = Journal::new(&dir).lines().unwrap().pop().unwrap();
    assert_eq!(
        (last.op.as_str(), last.result.as_str()),
        ("export.all", "checks-blocked")
    );
}

// ------------------------------------------------------------------ crash in the swap

/// Runs `export.all` on the project named by `SIKKATU_TEST_EXPORT` and writes the reply
/// next to it; started by `export_swap_crash`.
#[test]
#[ignore = "started by export_swap_crash as a child process"]
fn child_export() {
    let Ok(dir) = std::env::var("SIKKATU_TEST_EXPORT") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let r = export(&dir);
    fs::write(dir.with_extension("reply.json"), r.to_json()).unwrap();
}

/// `export.all` in a child process, crashing at `failpoint` when given; the reply when
/// the child finished.
fn export_in_child(dir: &Path, failpoint: Option<&str>) -> Option<Value> {
    let reply = dir.with_extension("reply.json");
    let _ = fs::remove_file(&reply);
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args([
        "child_export",
        "--exact",
        "--ignored",
        "--test-threads",
        "1",
    ])
    .env("SIKKATU_TEST_EXPORT", dir);
    match failpoint {
        Some(f) => c.env("SIKKATU_FAILPOINT", f),
        None => c.env_remove("SIKKATU_FAILPOINT"),
    };
    let o = c.output().unwrap();
    match failpoint {
        Some(_) => {
            assert!(!o.status.success(), "the child was to crash");
            None
        }
        None => {
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            Some(serde_json::from_str(&fs::read_to_string(&reply).unwrap()).unwrap())
        }
    }
}

#[test]
fn export_swap_crash() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    let first = export_in_child(&dir, None).unwrap();
    assert_eq!(first["ok"], true, "{first}");
    let release = tree(&dir.join("out"));
    // A crash between the two renames: the old release waits in out.old/, whole; the new
    // one in out.tmp/; there is no out/ for that moment only.
    export_in_child(&dir, Some("during-out-swap"));
    assert!(!dir.join("out").exists());
    assert_eq!(tree(&dir.join("out.old")), release);
    assert!(dir.join("out.tmp/manifest.json").exists());
    // What a crash leaves is the project's own: project.delete would take it.
    let (_, foreign) = sikkatu_ops::ops::project_entries(&dir).unwrap();
    assert!(foreign.is_empty(), "{foreign:?}");
    // The next export.all puts things right and releases again.
    let again = export_in_child(&dir, None).unwrap();
    assert_eq!(again["ok"], true, "{again}");
    assert!(!dir.join("out.old").exists() && !dir.join("out.tmp").exists());
    assert_eq!(
        tree(&dir.join("out")),
        release,
        "the same model, the same release"
    );
}

// ------------------------------------------------------------------ the core of SikkatuCAD

/// Writes `inputs/local/tools.json` of the project with the mode `mode`.
fn tools_json(dir: &Path, value: &Value, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(sikkatu_ops::TOOLS_FILE);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, value.to_string()).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The stand-in for cadtool named `name` (`tests/stub/`).
fn stub(name: &str) -> String {
    repo()
        .join("tests/stub")
        .join(name)
        .canonicalize()
        .unwrap()
        .display()
        .to_string()
}

fn mesh_skip(manifest: &Value) -> Option<String> {
    manifest["verify"]["checks_skipped"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["check"] == "mesh")
        .map(|s| s["reason"].as_str().unwrap().to_string())
}

#[test]
fn export_mesh_checks_the_release_through_cadtool() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    // Without a cadtool (and in a build without cad-lib) the release is made, and the
    // manifest says the core of SikkatuCAD did not check it.
    let r = export(&dir);
    assert!(r.ok, "{}", r.to_json());
    let unchecked = r.result.unwrap();
    if !sikkatu_verify::LIB_BUILT {
        assert_eq!(mesh_skip(&unchecked).as_deref(), Some("no-cad-view"));
    }
    // With cadtool the check runs on the staged file and the release goes out.
    tools_json(&dir, &json!({"cadtool": stub("cadtool-ok")}), 0o600);
    let r = export(&dir);
    assert!(r.ok, "{}", r.to_json());
    let m = r.result.unwrap();
    assert!(m["verify"]["checks_run"]
        .as_array()
        .unwrap()
        .contains(&json!("mesh")));
    assert_eq!(mesh_skip(&m), None);
    if !sikkatu_verify::LIB_BUILT {
        assert_eq!(
            m["verify"]["not_verified"].as_u64().unwrap() + 1,
            unchecked["verify"]["not_verified"].as_u64().unwrap(),
            "the line of the core goes away"
        );
    }
    let r = dispatch(&call("verify.all", json!({}), &dir), &user());
    let v = r.result.unwrap();
    assert_eq!(
        v["checks_run"],
        json!([
            "schema",
            "input",
            "plan",
            "stale-plan",
            "brief",
            "norm-data",
            "stale-struct",
            "load-path",
            "lateral",
            "continuity",
            "piles",
            "floating",
            "bearing",
            "overlap",
            "relations",
            "export",
            "mesh"
        ])
    );
    assert_eq!(v["stats"]["mesh_products"], 197.0);
    assert!(!dir.join("out.tmp").exists());
}

#[test]
fn export_mesh_failed_keeps_out() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    tools_json(&dir, &json!({"cad": "off"}), 0o600);
    assert!(export(&dir).ok);
    let release = tree(&dir.join("out"));
    for (stub_name, reason) in [("cadtool-failed", "mesh"), ("cadtool-error", "cad-error")] {
        tools_json(
            &dir,
            &json!({"cad": "tool", "cadtool": stub(stub_name)}),
            0o600,
        );
        let r = export(&dir);
        assert_eq!(code(&r), "op-failed", "{}", r.to_json());
        let e = r.error.unwrap();
        assert_eq!(e.data["reason"], "ifc-mesh", "{stub_name}");
        assert_eq!(e.issues.len(), 1);
        assert_eq!(e.issues[0].code.as_str(), "ifc-mesh-failed");
        assert_eq!(e.issues[0].data.as_ref().unwrap()["reason"], reason);
        if reason == "mesh" {
            assert_eq!(e.issues[0].ids, ["wal-1"]);
        }
        // The release that was there stays, and nothing is left half done.
        assert_eq!(tree(&dir.join("out")), release, "{stub_name}");
        assert!(!dir.join("out.tmp").exists() && !dir.join("out.old").exists());
    }
    // verify.all on the release finds the same, and says it as a finding of `mesh`.
    tools_json(&dir, &json!({"cadtool": stub("cadtool-failed")}), 0o600);
    let r = dispatch(&call("verify.all", json!({}), &dir), &user());
    let v = r.result.unwrap();
    let codes: Vec<&str> = v["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["ifc-mesh-failed"]);
    // A scope without the release does not ask SikkatuCAD at all.
    let r = dispatch(
        &call("verify.all", json!({"scope": "struct"}), &dir),
        &user(),
    );
    assert_eq!(r.result.unwrap()["issues"], json!([]));
}

#[test]
fn export_tools_json_refusals() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    for (value, mode, reason) in [
        (json!({"cad": "off"}), 0o644, "tools-json-mode"),
        (json!({"cad": "sometimes"}), 0o600, "tools-json-invalid"),
        (json!({"cad": "tool"}), 0o600, "cad-view-missing"),
        (
            json!({"cad": "tool", "cadtool": "no/such/cadtool"}),
            0o600,
            "cad-view-missing",
        ),
    ] {
        tools_json(&dir, &value, mode);
        for op in ["export.all", "verify.all"] {
            let r = dispatch(&call(op, json!({}), &dir), &user());
            assert_eq!(code(&r), "op-failed", "{op} {value}");
            assert_eq!(r.error.unwrap().data["reason"], reason, "{op} {value}");
        }
        assert!(!dir.join("out").exists() && !dir.join("out.tmp").exists());
    }
}

/// The token of `cad_api` stays in `tools.json`: no reply, no line of the journal and no
/// file of the project holds it, whatever the file says and whatever is refused.
#[test]
fn secret_not_logged() {
    const SECRET: &str = "tok-5a1c9e0d7b3f4e21a8c6d0f9b2e4a7c1";
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    let mut replies = Vec::new();
    for (value, mode) in [
        (
            json!({"cadtool": stub("cadtool-ok"), "cad_api": {"port": 8765, "token": SECRET}}),
            0o600,
        ),
        (
            json!({"cadtool": stub("cadtool-failed"), "cad_api": {"port": 8765, "token": SECRET}}),
            0o600,
        ),
        (json!({"cad_api": {"port": 8765, "token": SECRET}}), 0o640),
        // The token where a table should be: the parser's own words would quote it.
        (json!({"cad_api": SECRET}), 0o600),
        (json!({"cad_api": {"port": SECRET, "token": SECRET}}), 0o600),
    ] {
        tools_json(&dir, &value, mode);
        for op in ["export.all", "verify.all"] {
            replies.push(dispatch(&call(op, json!({}), &dir), &user()).to_json());
        }
    }
    for r in &replies {
        assert!(!r.contains(SECRET), "{r}");
    }
    let tools = PathBuf::from(sikkatu_ops::TOOLS_FILE);
    for (path, bytes) in tree(&dir) {
        if path == tools {
            continue;
        }
        let found = bytes.windows(SECRET.len()).any(|w| w == SECRET.as_bytes());
        assert!(!found, "{} holds the token", path.display());
    }
}
