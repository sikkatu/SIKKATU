// SPDX-License-Identifier: AGPL-3.0-or-later
//! PR 3.10, the integrity of a project: a phrase cannot make it unreadable, a broken
//! `project.json` is still answered and brought back from a snapshot, a directory that
//! is no project is left as it was, dry runs and model settings that the call does not
//! need do not stop it, the facts of an outside agent are held to the limits, and old
//! runs can be removed.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Timestamp};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Effect, Env, Journal, Line, Reply, Terminal};

fn fixed_clock() -> Timestamp {
    Timestamp::parse("2026-02-01T00:00:00Z").unwrap()
}

struct Yes;
impl Terminal for Yes {
    fn confirm(&self, _: &str, _: Effect, _: &Path) -> bool {
        true
    }
}

fn user() -> Env<'static> {
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = fixed_clock;
    e
}

fn confirming() -> Env<'static> {
    let mut e = user();
    e.terminal = Some(&Yes);
    e
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = Some("off".into());
    c
}

fn because(mut c: Call, reason: &str) -> Call {
    c.reason = Some(reason.into());
    c
}

fn code(r: &Reply) -> &'static str {
    r.error.as_ref().map_or("ok", |e| e.code.as_str())
}

fn lines(dir: &Path) -> Vec<Line> {
    Journal::new(dir).lines().unwrap()
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    n.sort();
    n
}

/// A new project with three replies read without a model.
fn project(root: &Path) -> PathBuf {
    let p = root.join("p");
    let r = dispatch(&call("project.new", json!({"title": "p"}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    for text in [
        "Plot 20 by 30 m, entry from the south.",
        "Two storeys, three bedrooms.",
        "Setback 3 m.",
    ] {
        let r = dispatch(&call("brief.parse", json!({"text": text}), &p), &user());
        assert!(r.ok, "{}", r.to_json());
    }
    p
}

/// "Plot 20000 by 30000 mm, entry from the south." in Russian, in escapes.
const PLOT_IN_MM: &str = "\u{423}\u{447}\u{430}\u{441}\u{442}\u{43e}\u{43a} 20000 \u{43d}\u{430} 30000 \u{43c}\u{43c}, \u{432}\u{445}\u{43e}\u{434} \u{441} \u{44e}\u{433}\u{430}.";

/// The plot in millimetres is read as millimetres, and what
/// is beyond the limits of a reply is left out and named; the project keeps opening.
#[test]
fn a_phrase_cannot_make_the_project_unreadable() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    assert!(dispatch(&call("project.new", json!({"title": "p"}), &p), &user()).ok);
    let r = dispatch(
        &call("brief.parse", json!({"text": PLOT_IN_MM}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let corners = &model(&p).site.boundary.unwrap().value;
    let far = corners.iter().map(|c| c.0 .0.max(c.1 .0)).max().unwrap();
    assert_eq!(far, 30_000, "a plot of 20 by 30 m");
    let r = dispatch(
        &call(
            "brief.parse",
            json!({"text": "Plot 15000 by 10 m. Setback 15000 m."}),
            &p,
        ),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    let left: Vec<&str> = v["not_taken"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["quote"].as_str().unwrap())
        .collect();
    assert_eq!(left, ["Plot 15000 by 10 m", "Setback 15000 m"]);
    assert_eq!(v["facts_added"], json!([]));
    let r = dispatch(&call("project.status", json!({}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
}

/// The facts of an outside agent beyond the limits are refused with the problems;
/// nothing is written.
#[test]
fn facts_of_an_agent_beyond_the_limits_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    assert!(dispatch(&call("project.new", json!({"title": "p"}), &p), &user()).ok);
    let before = fs::read(p.join("project.json")).unwrap();
    let q = |s: &str| json!({"kind": "user", "quote": s});
    for (facts, at) in [
        (
            json!({"levels_count": [{"value": 9, "source": q("9 floors")}]}),
            "/levels_count/0/value",
        ),
        (
            json!({"rooms": [{"kind": "bedroom", "count": 10, "area_m2": 1000000.0,
                              "source": q("bedroom")}]}),
            "/rooms/0/area_m2",
        ),
        (
            json!({"plot": [{"value": {"width_m": -20.0, "depth_m": 30.0}, "source": q("plot")}]}),
            "/plot/0/value/width_m",
        ),
        (
            json!({"budget": [{"value": {"total": -1.0, "currency": "THB"}, "source": q("budget")}]}),
            "/budget/0/value/total",
        ),
        (
            json!({"roof": [{"value": {"type": "gable", "slope_deg": 500.0}, "source": q("roof")}]}),
            "/roof/0/value/slope_deg",
        ),
    ] {
        let text = "9 floors bedroom plot budget roof";
        let r = dispatch(
            &call("brief.parse", json!({"text": text, "facts": facts}), &p),
            &user(),
        );
        assert_eq!(code(&r), "op-failed", "{}", r.to_json());
        let e = r.error.unwrap();
        assert_eq!(e.data["reason"], "brief-facts-invalid");
        let pointers: Vec<&str> = e.data["problems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["pointer"].as_str().unwrap())
            .collect();
        assert!(pointers.contains(&at), "{at} in {pointers:?}");
    }
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
}

/// Every change takes the snapshot of the model it started from, the restore of the
/// oldest one works, and failures push nothing out.
#[test]
fn snapshots_follow_the_changes() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path());
    let changes: Vec<u64> = lines(&p)
        .iter()
        .filter(|l| l.before != l.after)
        .map(|l| l.seq)
        .collect();
    let snaps: Vec<u64> = names(&p.join("snapshots"))
        .iter()
        .map(|n| n.trim_end_matches(".json").parse().unwrap())
        .collect();
    let mut sorted = snaps.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, changes, "brief.parse takes its snapshots");
    for _ in 0..25 {
        let r = dispatch(
            &because(call("project.restore", json!({"seq": 999}), &p), "back"),
            &user(),
        );
        assert_eq!(code(&r), "op-failed");
    }
    let oldest = sorted[0];
    let r = dispatch(
        &because(call("project.restore", json!({"seq": oldest}), &p), "back"),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert!(
        model(&p).site.boundary.is_none(),
        "back to before the first reply"
    );
}

/// A `project.json` that does not read as a model is still answered: the status
/// says so and names the snapshots, the journal is read, and a snapshot becomes the
/// project again, the file that did not read kept beside it.
#[test]
fn a_broken_project_is_brought_back_from_a_snapshot() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path());
    let journal = fs::read(p.join("ops.jsonl")).unwrap();
    let mut v: Value =
        serde_json::from_str(&fs::read_to_string(p.join("project.json")).unwrap()).unwrap();
    v["site"]["boundary"]["value"][1][0] = json!(20_000_000);
    let broken = v.to_string();
    fs::write(p.join("project.json"), &broken).unwrap();

    let r = dispatch(&call("model.summary", json!({}), &p), &user());
    assert_eq!(code(&r), "op-failed");
    let r = dispatch(&call("project.status", json!({}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    let st = r.result.unwrap();
    assert_eq!(st["stage"], "broken");
    assert_eq!(st["broken"]["reason"], "project-json-invalid");
    let snaps = st["snapshots"].as_array().unwrap().clone();
    assert!(!snaps.is_empty());
    for op in ["ops.log", "ops.verify", "ops.replay"] {
        let r = dispatch(&call(op, json!({}), &p), &user());
        assert!(r.ok, "{op}: {}", r.to_json());
        assert_eq!(r.seq, None, "{op} is not journaled");
    }
    assert_eq!(fs::read(p.join("ops.jsonl")).unwrap(), journal);

    let newest = snaps.last().unwrap().as_u64().unwrap();
    let r = dispatch(
        &because(call("project.restore", json!({"seq": newest}), &p), "back"),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(
        fs::read_to_string(p.join("project.json.broken")).unwrap(),
        broken
    );
    let last = lines(&p).pop().unwrap();
    assert_eq!(
        (last.op.as_str(), last.delta.is_none()),
        ("project.restore", true)
    );
    assert_eq!(Some(last.after.clone()), r.model_hash);
    let r = dispatch(&call("model.summary", json!({}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    let r = dispatch(&call("ops.replay", json!({}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.unwrap()["stopped"]["reason"], "broken-restore");

    // A project whose `project.json` is gone is brought back the same way, and a
    // broken one can be deleted.
    fs::remove_file(p.join("project.json")).unwrap();
    let r = dispatch(&call("project.status", json!({}), &p), &user());
    assert_eq!(r.result.unwrap()["broken"]["code"], "project-out-of-sync");
    fs::write(p.join("project.json"), "{").unwrap();
    let r = dispatch(
        &because(call("project.delete", json!({}), &p), "gone"),
        &confirming(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert!(!p.exists());
}

/// A call on a directory that is no project leaves it as it was, and a directory
/// that an earlier version left `.lock` and an empty `ops.jsonl` in takes a new project.
#[test]
fn a_directory_that_is_no_project_is_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let mine = d.path().join("mine");
    fs::create_dir(&mine).unwrap();
    fs::write(mine.join("note.txt"), "hi").unwrap();
    for op in ["project.status", "model.summary", "ops.log"] {
        let r = dispatch(&call(op, json!({}), &mine), &user());
        assert_eq!(code(&r), "project-not-found", "{op}");
    }
    assert_eq!(names(&mine), ["note.txt"]);
    fs::write(mine.join(".lock"), "").unwrap();
    fs::write(mine.join("ops.jsonl"), "").unwrap();
    let r = dispatch(
        &call("project.new", json!({"title": "mine"}), &mine),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
}

/// A dry run of `plan.apply` reads the run itself; `brief.parse` with the facts of
/// an agent needs no model, so neither a live mode in a dry run nor a broken
/// `inputs/local/llm.json` stops it; a call that does need the model says why it cannot.
#[test]
fn what_a_call_does_not_need_does_not_stop_it() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    assert!(dispatch(&call("project.new", json!({"title": "p"}), &p), &user()).ok);
    let facts = json!({"levels_count": [{"value": 2, "source": {"kind": "user", "quote": "two"}}]});
    let mut c = call("brief.parse", json!({"text": "two", "facts": facts}), &p);
    c.llm = Some("live".into());
    c.dry_run = true;
    let r = dispatch(&c, &user());
    assert!(r.ok, "{}", r.to_json());
    fs::create_dir_all(p.join("inputs/local")).unwrap();
    fs::write(p.join("inputs/local/llm.json"), "{").unwrap();
    let mut c = call("brief.parse", json!({"text": "two", "facts": facts}), &p);
    c.llm = None;
    let r = dispatch(&c, &user());
    assert!(r.ok, "{}", r.to_json());
    let mut c = call("brief.parse", json!({"text": "two storeys"}), &p);
    c.llm = None;
    let r = dispatch(&c, &user());
    assert_eq!(code(&r), "llm-unavailable", "{}", r.to_json());
    let mut c = call("brief.parse", json!({"text": "two storeys"}), &p);
    c.llm = Some("live".into());
    c.dry_run = true;
    let r = dispatch(&c, &user());
    assert_eq!(code(&r), "bad-request", "{}", r.to_json());
    assert_eq!(r.error.unwrap().data["reason"], "dry-run-live");
}

/// `runs.purge` removes the runs but the newest, by the
/// line that made them (`made.json`; a run of an earlier version counts as oldest).
#[test]
fn old_runs_are_removed_by_the_line_that_made_them() {
    let d = tempfile::tempdir().unwrap();
    let p = project(d.path());
    let run = |name: &str, seq: Option<u64>| {
        let dir = p.join("runs").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("candidates.json"), "{}").unwrap();
        if let Some(s) = seq {
            fs::write(dir.join("made.json"), json!({"seq": s}).to_string()).unwrap();
        }
    };
    run("plan-ccc", Some(3));
    run("plan-aaa", None);
    run("plan-bbb", Some(5));
    let purge = because(call("runs.purge", json!({"keep": 1}), &p), "space");
    let r = dispatch(&purge, &user());
    assert_eq!(code(&r), "gate-blocked", "the user confirms it");
    let mut agent = Env::new(Actor::Agent, Channel::Cli);
    agent.terminal = Some(&Yes);
    let r = dispatch(&purge, &agent);
    assert_eq!(code(&r), "gate-blocked", "not the agent");
    let r = dispatch(&purge, &confirming());
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["removed"], json!(["plan-aaa", "plan-ccc"]));
    assert_eq!(v["kept"], json!(["plan-bbb"]));
    assert_eq!(names(&p.join("runs")), ["plan-bbb"]);
}
