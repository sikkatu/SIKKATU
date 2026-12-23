// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gates before the operations of the structure on real projects (PR 4.2): the frame
//! waits for a plan without errors, and a fault of the frame itself does not stop its
//! being made again.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::patch::apply_patch;
use sikkatu_model::{from_json_str, from_value, Project, Timestamp};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("the plan changed".into());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

/// `house-a` with a spoiled sample laid over it.
fn spoiled(sample: &str) -> Project {
    let read = |rel: &str| -> Value {
        let text = fs::read_to_string(tests().join("fixtures").join(rel)).unwrap();
        serde_json::from_str(&text).unwrap()
    };
    let mut doc = read("house-a/project.json");
    apply_patch(&mut doc, &read(&format!("bad/{sample}.patch.json"))).unwrap();
    from_value(&doc).unwrap()
}

#[test]
fn the_frame_waits_for_a_sound_plan() {
    for sample in ["plan-gap", "span-over-limit", "envelope-open"] {
        let dir = tempfile::tempdir().unwrap();
        let p = spoiled(sample);
        Store::create(dir.path(), &p).unwrap();
        let r = run("struct.derive", json!({}), dir.path());
        let e = r
            .error
            .as_ref()
            .unwrap_or_else(|| panic!("{sample} passed"));
        assert_eq!(e.code.as_str(), "checks-blocked", "{}", r.to_json());
        // The findings that stop it come with the answer.
        assert!(!e.issues.is_empty(), "{sample}");
        for i in &e.issues {
            assert_eq!(i.code.as_str(), sample);
        }
        let text = fs::read_to_string(dir.path().join("project.json")).unwrap();
        let kept = from_json_str(&text).unwrap();
        assert_eq!(kept.structure, p.structure, "{sample}");
    }
}

/// A fault of the old frame is what the operation mends.
#[test]
fn a_broken_frame_is_made_again() {
    for sample in ["load-path-broken", "column-gap", "pile-spacing"] {
        let dir = tempfile::tempdir().unwrap();
        Store::create(dir.path(), &spoiled(sample)).unwrap();
        let errors = || {
            let r = run("verify.all", json!({}), dir.path());
            r.result.as_ref().unwrap()["stats"]["errors"].clone()
        };
        assert_eq!(errors(), json!(1.0), "{sample}");
        let r = run("struct.derive", json!({}), dir.path());
        assert!(r.ok, "{sample}: {}", r.to_json());
        assert_eq!(errors(), json!(0.0), "{sample}");
    }
}
