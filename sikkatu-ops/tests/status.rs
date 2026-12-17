// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where a project stands, and its journal repeated (PR 3.6): `project.status` along
//! the way of b01 (read without a model, confirmed, planned, a variant applied, the
//! brief changed after it), `project.list` of a directory, and `ops.replay` of that
//! journal from its start, with `until` and after a hand edit. From PR 3.11 the variants
//! of the status come in the order of the lines that made them.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Reply};

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000036").map_err(|e| e.to_string())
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

fn ok(r: Reply) -> Value {
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

fn status(dir: &Path) -> Value {
    ok(dispatch(&off("project.status", json!({}), dir), &user()))
}

fn b01(dir: &Path) {
    ok(dispatch(
        &off("project.new", json!({"title": "b01"}), dir),
        &user(),
    ));
    let text = fs::read_to_string(format!(
        "{}/../tests/briefs/b01.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    ok(dispatch(
        &off("brief.parse", json!({"text": text.trim()}), dir),
        &user(),
    ));
}

fn confirm(dir: &Path) {
    let s = ok(dispatch(&off("brief.summary", json!({}), dir), &user()));
    ok(dispatch(
        &off(
            "brief.confirm",
            json!({"summary_hash": s["summary_hash"], "owner_reply": "yes"}),
            dir,
        ),
        &user(),
    ));
}

fn names(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn status_follows_the_project() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    ok(dispatch(
        &off("project.new", json!({"title": "b01"}), &p),
        &user(),
    ));
    // An empty brief: three questions, plan.generate closed by the gate of the brief.
    let s = status(&p);
    assert_eq!(s["stage"], "input");
    assert_eq!(s["brief"]["questions"].as_array().unwrap().len(), 3);
    assert!(!s["brief"]["blocking"].as_array().unwrap().is_empty());
    let closed = &s["gates"]["closed"];
    assert_eq!(closed[0]["op"], "plan.generate", "{closed}");
    assert!(names(&closed[0]["codes"]).contains(&"brief-missing-blocking".to_string()));
    assert!(!names(&s["gates"]["open"]).contains(&"plan.generate".to_string()));
    assert_eq!(closed[1]["op"], "plan.from_sketch", "{closed}");
    for never in [
        "project.delete",
        "snapshots.purge",
        "ops.replay",
        "project.list",
    ] {
        assert!(
            !names(&s["gates"]["open"]).contains(&never.to_string()),
            "{never}"
        );
    }

    // The words of b01: a whole brief, not confirmed.
    let text = fs::read_to_string(format!(
        "{}/../tests/briefs/b01.txt",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    ok(dispatch(
        &off("brief.parse", json!({"text": text.trim()}), &p),
        &user(),
    ));
    let s = status(&p);
    assert_eq!(s["stage"], "summary");
    assert_eq!(s["brief"]["confirmed"], false);
    assert!(names(&s["gates"]["open"]).contains(&"plan.generate".to_string()));

    // Confirmed: the plan is next; then the variants of the run, by the brief as it is.
    confirm(&p);
    let s = status(&p);
    assert_eq!(
        (&s["stage"], &s["brief"]["confirmed"]),
        (&json!("plan"), &json!(true))
    );
    assert_eq!(s["plan_runs"], json!([]));
    let g = ok(dispatch(&off("plan.generate", json!({}), &p), &user()));
    let s = status(&p);
    let runs = s["plan_runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["run"], g["run"]);
    assert_eq!(runs[0]["seed"], 1);
    let ids: Vec<&Value> = runs[0]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["id"])
        .collect();
    assert_eq!(ids, [&json!("c1"), &json!("c2"), &json!("c3")]);
    assert_eq!(
        runs[0]["candidates"][0]["explain"],
        g["candidates"][0]["explain"]
    );

    // Applied: the plan is edited; no error.
    let mut c = off(
        "plan.apply",
        json!({"run": g["run"], "candidate": "c1"}),
        &p,
    );
    c.reason = None;
    ok(dispatch(&c, &user()));
    let s = status(&p);
    assert_eq!(s["stage"], "edit");
    assert_eq!(s["issues"]["errors"], 0);
    assert_eq!(s["stale"], json!([]));

    // The brief changes: the summary is no longer the confirmed one, the plan is stale and
    // its runs are not offered any more.
    ok(dispatch(
        &off(
            "brief.parse",
            json!({"text": "\u{414}\u{432}\u{430} \u{44d}\u{442}\u{430}\u{436}\u{430}."}),
            &p,
        ),
        &user(),
    ));
    let s = status(&p);
    assert_eq!(s["stage"], "summary");
    assert_eq!(s["stale"], json!(["stale-plan"]));
    assert_eq!(s["plan_runs"], json!([]));
}

/// The runs of b01 for `seeds`, made in that order in a new project at `dir`.
fn runs_of(dir: &Path, seeds: &[u64]) -> Vec<String> {
    b01(dir);
    confirm(dir);
    seeds
        .iter()
        .map(|seed| {
            let v = ok(dispatch(
                &off("plan.generate", json!({"seed": seed}), dir),
                &user(),
            ));
            v["run"].as_str().unwrap().to_string()
        })
        .collect()
}

/// The newest run is the one the latest line made, not the last by name: the status
/// lists the runs in the order of the lines that made them (PR 3.11).
#[test]
fn plan_runs_follow_the_lines_that_made_them() {
    let d = tempfile::tempdir().unwrap();
    // The names are hashes of the runs: made the other way round, the later run comes
    // first by name.
    let names = runs_of(&d.path().join("a"), &[1, 2]);
    let seeds = if names[0] > names[1] { [1, 2] } else { [2, 1] };
    let made = runs_of(&d.path().join("b"), &seeds);
    assert!(made[0] > made[1], "{made:?}");
    let listed: Vec<String> = status(&d.path().join("b"))["plan_runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["run"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(listed, made);
}

#[test]
fn list_names_the_projects_of_a_directory() {
    let d = tempfile::tempdir().unwrap();
    b01(&d.path().join("b01"));
    ok(dispatch(
        &off(
            "project.new",
            json!({"title": "empty"}),
            &d.path().join("a"),
        ),
        &user(),
    ));
    fs::create_dir_all(d.path().join("bad")).unwrap();
    fs::write(d.path().join("bad/project.json"), "{").unwrap();
    fs::create_dir_all(d.path().join("not-a-project")).unwrap();
    let mut c = Call::new("project.list");
    c.args = json!({"dir": d.path().display().to_string()});
    let r = dispatch(&c, &user());
    assert_eq!(r.seq, None);
    let v = ok(r);
    assert_eq!(
        v["projects"],
        json!([
            {"name": "a", "title": "empty", "updated_at": "2026-03-01T00:00:00Z", "stage": "input"},
            {"name": "b01", "title": "b01", "updated_at": "2026-03-01T00:00:00Z", "stage": "summary"},
            {"name": "bad", "error": "project-json-invalid"},
        ])
    );
    // Nothing was journaled by the listing.
    assert_eq!(Journal::new(&d.path().join("a")).lines().unwrap().len(), 0);

    // A server lists its own directory and takes no other.
    let mut server = Env::new(Actor::Agent, Channel::Http);
    server.projects_dir = Some(PathBuf::from(d.path()));
    let v = ok(dispatch(&Call::new("project.list"), &server));
    assert_eq!(v["projects"].as_array().unwrap().len(), 3);
    let r = dispatch(&c, &server);
    let e = r.error.unwrap();
    assert_eq!(
        (e.code.as_str(), &e.data["reason"]),
        ("bad-args", &json!("list-dir-fixed"))
    );
    c.args = json!({"dir": d.path().join("none").display().to_string()});
    let e = dispatch(&c, &user()).error.unwrap();
    assert_eq!(
        (e.code.as_str(), &e.data["reason"]),
        ("op-failed", &json!("list-dir-missing"))
    );
}

#[test]
fn replay_repeats_the_journal() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    b01(&p);
    confirm(&p);
    let g = ok(dispatch(&off("plan.generate", json!({}), &p), &user()));
    ok(dispatch(
        &off(
            "plan.apply",
            json!({"run": g["run"], "candidate": "c2"}),
            &p,
        ),
        &user(),
    ));
    let mut c = off(
        "plan.apply",
        json!({"run": g["run"], "candidate": "c3"}),
        &p,
    );
    c.reason = Some("the third".into());
    ok(dispatch(&c, &user()));
    let last = Journal::new(&p).lines().unwrap().last().unwrap().clone();
    let r = ok(dispatch(
        &Call {
            project: Some(p.display().to_string()),
            ..Call::new("ops.replay")
        },
        &user(),
    ));
    // brief.parse, brief.confirm, two plan.apply changed the model.
    assert_eq!(r["repeated"], 4, "{r}");
    assert_eq!(r["after"], json!(last.after));
    assert_eq!(r["stopped"], Value::Null);

    // `until` stops where it is told.
    let mut c = Call::new("ops.replay");
    c.project = Some(p.display().to_string());
    c.args = json!({"until": 2});
    let r = ok(dispatch(&c, &user()));
    assert_eq!((&r["lines"], &r["last"]), (&json!(2), &json!(2)));

    // The agent does not repeat journals.
    let mut agent = user();
    agent.actor = Actor::Agent;
    let e = dispatch(&c, &agent).error.unwrap();
    assert_eq!(e.code.as_str(), "gate-blocked");

    // A hand edit cannot be repeated: the replay stops there and says so.
    let mut v: Value =
        serde_json::from_str(&fs::read_to_string(p.join("project.json")).unwrap()).unwrap();
    v["levels"][0]["height_mm"] = json!(3300);
    fs::write(p.join("project.json"), v.to_string()).unwrap();
    c.args = json!({});
    let r = ok(dispatch(&c, &user()));
    assert_eq!(r["stopped"]["reason"], "external-edit");
}
