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
    assert_eq!(
        manifest["counts"]["ifc"],
        sikkatu_ifc::expected(&model).to_json()
    );
    assert_eq!(manifest["verify"]["errors"], 0);
    assert_eq!(manifest["options"], json!({"rebar": "full"}));
    // The file is the one the manifest names, and the manifest is on disk as answered,
    // keys sorted.
    let ifc = fs::read(dir.join("out/model.ifc")).unwrap();
    assert_eq!(
        manifest["files"],
        json!([{"path": "model.ifc", "bytes": ifc.len(), "sha256": sha256_hex(&ifc), "phase": 2}])
    );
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
        2,
        "model.ifc and manifest.json"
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
    assert_eq!(v["checks_run"], json!(["schema", "export"]));
    assert_eq!(v["issues"], json!([]));
    assert!(v["stats"]["ifc_products"].as_f64().unwrap() > 100.0);
    // A second release of the same model is the same bytes.
    let before = tree(&dir.join("out"));
    assert!(export(&dir).ok);
    assert_eq!(tree(&dir.join("out")), before);
    // The parts without a writer are refused by name.
    for part in ["schedules", "dxf", "report", "pdf"] {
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
        assert_eq!(files.as_array().unwrap().len(), 1);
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
