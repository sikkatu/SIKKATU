// SPDX-License-Identifier: AGPL-3.0-or-later
//! `plan.generate` through `dispatch` (PR 3.4): the briefs b01-b03 read without a model
//! (`--llm off`), confirmed and planned by the fallback zoning; the variants lie in
//! `runs/plan-<hash>/candidates.json` and `project.json` does not change; the same call
//! gives the same run; a dry run writes nothing; an unconfirmed brief, a stale
//! confirmation, an infeasible brief (b07), a zoning with an unknown room and a wrong
//! number of variants are refused with their codes.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Severity, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply};
use sikkatu_verify::plan_issues;

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string())
}

fn user() -> Env<'static> {
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e
}

fn off(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = Some("off".into());
    c
}

fn code(r: &Reply) -> &'static str {
    r.error.as_ref().map_or("ok", |e| e.code.as_str())
}

fn reason(r: &Reply) -> Value {
    r.error.as_ref().map_or(Value::Null, |e| {
        e.data.get("reason").cloned().unwrap_or(Value::Null)
    })
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

/// A project with the brief `name` read without a model, every reply in turn.
fn briefed(dir: &Path, name: &str) {
    let r = dispatch(&off("project.new", json!({"title": name}), dir), &user());
    assert!(r.ok, "{}", r.to_json());
    let text = fs::read_to_string(format!(
        "{}/../tests/briefs/{name}.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    for reply in text.split("\n---\n") {
        let r = dispatch(
            &off("brief.parse", json!({"text": reply.trim()}), dir),
            &user(),
        );
        assert!(r.ok, "{name}: {}", r.to_json());
    }
}

/// Confirms the summary as it stands.
fn confirm(dir: &Path) {
    let s = dispatch(&off("brief.summary", json!({}), dir), &user());
    let hash = s.result.unwrap()["summary_hash"]
        .as_str()
        .unwrap()
        .to_string();
    let r = dispatch(
        &off(
            "brief.confirm",
            json!({"summary_hash": hash, "owner_reply": "yes"}),
            dir,
        ),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
}

#[test]
fn fallback_zoning_gives_variants_for_b01_to_b03() {
    for name in ["b01", "b02", "b03"] {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(name);
        briefed(&p, name);
        confirm(&p);
        let before = fs::read(p.join("project.json")).unwrap();
        let r = dispatch(&off("plan.generate", json!({}), &p), &user());
        assert!(r.ok, "{name}: {}", r.to_json());
        let v = r.result.clone().unwrap();
        assert_eq!(v["zoned_by"], "rules");
        let cands = v["candidates"].as_array().unwrap();
        assert!((1..=3).contains(&cands.len()), "{name}");
        assert_eq!(fs::read(p.join("project.json")).unwrap(), before, "{name}");
        // The run holds the variants, named by their hash.
        let run = v["run"].as_str().unwrap();
        assert!(run.starts_with("plan-") && run.len() == 17, "{run}");
        let text = fs::read_to_string(p.join(format!("runs/{run}/candidates.json"))).unwrap();
        let sha = sikkatu_model::sha256_hex(text.as_bytes());
        assert_eq!(v["sha256"], json!(sha.as_str()));
        assert_eq!(&sha.as_str()[..12], &run[5..]);
        let file: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(file["seed"], 1);
        // Every variant passes the check plan on the model it would make.
        let m = model(&p);
        for c in file["candidates"].as_array().unwrap() {
            let mut q = m.clone();
            q.levels = serde_json::from_value(c["levels"].clone()).unwrap();
            q.grid = serde_json::from_value(c["grid"].clone()).unwrap();
            q.lib
                .wall_types
                .extend(serde_json::from_value::<Vec<_>>(c["lib"]["wall_types"].clone()).unwrap());
            q.lib
                .materials
                .extend(serde_json::from_value::<Vec<_>>(c["lib"]["materials"].clone()).unwrap());
            q.arch = serde_json::from_value(c["arch"].clone()).unwrap();
            let (issues, _) = plan_issues(&q);
            assert!(
                issues.iter().all(|i| i.severity != Severity::Error),
                "{name}: {issues:?}"
            );
        }
        // The same call gives the same run; a dry run gives it and writes nothing.
        let again = dispatch(&off("plan.generate", json!({}), &p), &user());
        assert_eq!(again.result.unwrap()["run"], v["run"]);
        fs::remove_dir_all(p.join("runs")).unwrap();
        let mut dry = off("plan.generate", json!({}), &p);
        dry.dry_run = true;
        let r = dispatch(&dry, &user());
        assert!(r.ok, "{}", r.to_json());
        assert_eq!(r.result.unwrap()["run"], v["run"]);
        assert!(!p.join("runs").exists());
    }
}

#[test]
fn refusals() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    briefed(&p, "b01");
    // Not confirmed yet.
    let r = dispatch(&off("plan.generate", json!({}), &p), &user());
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("brief-not-confirmed"))
    );
    let hash = r.error.unwrap().data["summary_hash"].clone();
    assert!(hash.is_string());
    confirm(&p);
    // Arguments.
    for (args, path) in [
        (json!({"variants": 0}), "/variants"),
        (json!({"variants": 6}), "/variants"),
    ] {
        let r = dispatch(&off("plan.generate", args, &p), &user());
        assert_eq!(code(&r), "bad-args");
        assert_eq!(r.error.unwrap().data["path"], json!(path));
    }
    let r = dispatch(
        &off(
            "plan.generate",
            json!({"zoning": {"rooms": [{"id": "spc-99", "level": 0}]}}),
            &p,
        ),
        &user(),
    );
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-args", json!("zoning-room-unknown"))
    );
    // One variant with another seed.
    let r = dispatch(
        &off("plan.generate", json!({"variants": 1, "seed": 7}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.unwrap()["candidates"].as_array().unwrap().len(), 1);
    // A change of the brief after the confirmation makes it stale again.
    let r = dispatch(
        &off(
            "brief.parse",
            json!({"text": "\u{41d}\u{443}\u{436}\u{435}\u{43d} \u{435}\u{449}\u{451} \u{43a}\u{430}\u{431}\u{438}\u{43d}\u{435}\u{442}."}),
            &p,
        ),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let r = dispatch(&off("plan.generate", json!({}), &p), &user());
    assert_eq!(reason(&r), json!("brief-not-confirmed"));
}

/// b07 cannot be planned: its rooms need more than the plot holds. The gate of the
/// checks stops it before the generator (`brief-infeasible` of the check input); the
/// generator itself answers `plan-no-candidate` (the test of `sikkatu-plan`).
#[test]
fn an_infeasible_brief_is_stopped_by_the_gate() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b07");
    briefed(&p, "b07");
    let r = dispatch(&off("plan.generate", json!({}), &p), &user());
    assert_eq!(code(&r), "checks-blocked", "{}", r.to_json());
    let codes: Vec<&str> = r
        .error
        .as_ref()
        .unwrap()
        .issues
        .iter()
        .map(|i| i.code.as_str())
        .collect();
    assert!(codes.contains(&"brief-infeasible"), "{codes:?}");
}
