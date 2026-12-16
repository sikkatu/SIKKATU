// SPDX-License-Identifier: AGPL-3.0-or-later
//! `plan.from_sketch` (PR 3.7) through `dispatch`: it waits at the gate of the checks
//! `schema` and `input` as `plan.generate` does; without a sketch read it is `bad-args`,
//! before the brief is confirmed `brief-not-confirmed`; the plan of `p01` goes to a run
//! and leaves `project.json` as it was, `plan.apply` writes it and the check `plan` finds
//! no error in it; `p04` is refused with `sketch-shift-over` and its ways out, `p05` with
//! `stair-geometry` and the sizes the stair needs; a tolerance out of its range is
//! refused before anything is read.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Severity, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string())
}

fn agent() -> Env<'static> {
    let mut e = Env::new(Actor::Agent, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    dispatch(&c, &agent())
}

fn reason(r: &Reply) -> Value {
    r.error.as_ref().map_or(Value::Null, |e| {
        e.data.get("reason").cloned().unwrap_or(Value::Null)
    })
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

/// A new project with the sketch `name` read; confirmed when `confirm`.
fn read(dir: &Path, name: &str, confirm: bool) {
    let r = run("project.new", json!({"title": name}), dir);
    assert!(r.ok, "{}", r.to_json());
    fs::create_dir_all(dir.join("inputs")).unwrap();
    fs::copy(
        repo().join(format!("tests/sketch/{name}.dxf")),
        dir.join("inputs/sketch.dxf"),
    )
    .unwrap();
    let r = run("sketch.read", json!({"file": "inputs/sketch.dxf"}), dir);
    assert!(r.ok, "{}", r.to_json());
    if confirm {
        let s = run("brief.summary", json!({}), dir);
        let hash = s.result.unwrap()["summary_hash"].clone();
        let r = run(
            "brief.confirm",
            json!({"summary_hash": hash, "owner_reply": "yes"}),
            dir,
        );
        assert!(r.ok, "{}", r.to_json());
    }
}

#[test]
fn the_plan_of_a_sketch_is_a_run_that_plan_apply_writes() {
    let d = tempfile::tempdir().unwrap();
    // An empty brief waits at the gate, as for plan.generate.
    let p = d.path().join("empty");
    let r = run("project.new", json!({"title": "empty"}), &p);
    assert!(r.ok);
    let r = run("plan.from_sketch", json!({}), &p);
    assert_eq!(r.error.as_ref().unwrap().code.as_str(), "checks-blocked");
    // A whole project without a sketch.
    let p = d.path().join("none");
    let house = from_json_str(
        &fs::read_to_string(repo().join("tests/fixtures/house-a/project.json")).unwrap(),
    )
    .unwrap();
    Store::create(&p, &house).unwrap();
    let r = run("plan.from_sketch", json!({}), &p);
    assert_eq!(r.error.as_ref().unwrap().code.as_str(), "bad-args");
    assert_eq!(reason(&r), "sketch-none");
    // Read, not confirmed.
    let p = d.path().join("p01");
    read(&p, "p01", false);
    let r = run("plan.from_sketch", json!({}), &p);
    assert_eq!(reason(&r), "brief-not-confirmed");
    // Confirmed: a run, the model as it was.
    let p = d.path().join("p01c");
    read(&p, "p01", true);
    let before = fs::read(p.join("project.json")).unwrap();
    let r = run("plan.from_sketch", json!({}), &p);
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["tolerance_mm"], 200);
    assert!(v["max_shift_mm"].as_i64().unwrap() <= 200);
    let c = &v["candidates"][0];
    assert_eq!(c["id"], "c1");
    assert!(!c["changes"].as_array().unwrap().is_empty());
    assert_eq!(c["areas"].as_array().unwrap().len(), 12);
    let run_id = v["run"].as_str().unwrap().to_string();
    let file = p.join(format!("runs/{run_id}/candidates.json"));
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(
        text,
        fs::read_to_string(repo().join("tests/sketch/p01.plan.json")).unwrap()
    );
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
    // The status names the run and its sketch.
    let s = run("project.status", json!({}), &p).result.unwrap();
    assert_eq!(s["plan_runs"][0]["run"], run_id.as_str());
    assert_eq!(s["plan_runs"][0]["sketch"], "inputs/sketch.dxf");
    // Written.
    let r = run("plan.apply", json!({"run": run_id, "candidate": "c1"}), &p);
    assert!(r.ok, "{}", r.to_json());
    let m = model(&p);
    assert_eq!((m.levels.len(), m.arch.spaces.len()), (2, 12));
    assert_eq!(m.arch.stairs.len(), 1);
    assert!(m.arch.derived_from.is_some());
    let (issues, _) = sikkatu_verify::plan_issues(&m);
    assert!(
        issues.iter().all(|i| i.severity != Severity::Error),
        "{issues:?}"
    );
    // The rooms keep the ids the brief gave them from the sketch.
    for r in &m.brief.program {
        assert!(m.arch.spaces.iter().any(|s| s.id == r.id), "{}", r.id);
    }
}

#[test]
fn sketches_beyond_the_tolerance_are_refused_with_their_ways_out() {
    let d = tempfile::tempdir().unwrap();
    for (name, want, code) in [
        ("p04", "sketch-shift-over", "sketch-shift-over"),
        ("p05", "stair-geometry", "stair-geometry"),
    ] {
        let p = d.path().join(name);
        read(&p, name, true);
        let before = fs::read(p.join("project.json")).unwrap();
        let r = run("plan.from_sketch", json!({}), &p);
        assert_eq!(reason(&r), want, "{}", r.to_json());
        let e = r.error.unwrap();
        let i = &e.issues[0];
        assert_eq!(i.code.as_str(), code);
        assert!(!p.join("runs").exists(), "{name}");
        assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
        let data = i.data.as_ref().unwrap();
        if name == "p04" {
            // Three ways out, the last a tolerance that takes this line.
            assert_eq!(data["reason"], "line");
            assert_eq!(i.hint.matches("; ").count(), 2, "{}", i.hint);
            let wider = data["tolerance_ok_mm"].as_i64().unwrap();
            assert!(i.hint.contains(&wider.to_string()), "{}", i.hint);
            let r = run("plan.from_sketch", json!({"tolerance_mm": wider}), &p);
            assert!(r.ok, "{}", r.to_json());
        } else {
            // The sizes in the message, the ways out in the hint.
            assert_eq!(data["reason"], "short");
            assert!(i.message.contains("2400 \u{d7} 1900"), "{}", i.message);
            assert!(i.hint.contains("2900"), "{}", i.hint);
        }
    }
    // A tolerance out of its range.
    let p = d.path().join("p01");
    read(&p, "p01", true);
    let r = run("plan.from_sketch", json!({"tolerance_mm": 5000}), &p);
    assert_eq!(r.error.unwrap().data["path"], "/tolerance_mm");
}
