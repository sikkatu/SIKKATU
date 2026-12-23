// SPDX-License-Identifier: AGPL-3.0-or-later
//! The trace of a session (PR 4.7) through `dispatch`: the beginning and the end of every
//! call that has a project, what the gates and the checks said, and nothing where nothing
//! may be written. The requests to the model are in `tests/brief.rs`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Timestamp, Uuid};
use sikkatu_ops::trace::{read, sessions, Event, GateKind, Traced, Tracer, Verdict};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Effect, Env, Reply, Store, Terminal};

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000047").map_err(|e| e.to_string())
}

/// `actor` whose calls go to the trace `t`.
fn env(actor: Actor) -> Env<'static> {
    let mut e = Env::new(actor, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e.trace = Some("t".into());
    e
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("a test".into());
    c
}

fn code(r: &Reply) -> &'static str {
    r.error.as_ref().map_or("ok", |e| e.code.as_str())
}

/// The events of the trace `t` of `p` since the last look.
fn events(p: &Path) -> Vec<Event> {
    let all = read(p, "t").unwrap().unwrap_or_default();
    let _ = fs::remove_dir_all(p.join("trace"));
    all.into_iter()
        .map(|Traced { ts, event }| {
            assert_eq!(ts, clock());
            event
        })
        .collect()
}

fn started(e: &Event) -> (&str, Actor) {
    match e {
        Event::Start { op, actor } => (op, *actor),
        other => panic!("{other:?}"),
    }
}

fn ended(e: &Event) -> (&str, Option<u64>, Actor, &str) {
    match e {
        Event::Op {
            op,
            seq,
            actor,
            result,
            ms,
            llm_ms,
        } => {
            assert!(*ms >= 0.0 && *llm_ms == 0.0);
            (op, *seq, *actor, result)
        }
        other => panic!("{other:?}"),
    }
}

/// The house of the first specimen.
fn house_a() -> Value {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/house-a/project.json"
    );
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

fn store(dir: &Path, model: &Value) {
    let p: Project = from_json_str(&model.to_string()).unwrap();
    Store::create(dir, &p).unwrap();
}

/// A terminal whose person answers `.0`.
struct Says(bool);

impl Terminal for Says {
    fn confirm(&self, _: &str, _: Effect, _: &Path) -> bool {
        self.0
    }
}

/// Every call on a project leaves its beginning and its end with its line, a refused one
/// its code; a new project has no beginning (there was nowhere to write it), a deleted one
/// is not made again by the trace.
#[test]
fn a_call_leaves_its_beginning_and_its_end() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    let user = env(Actor::User);
    assert!(dispatch(&call("project.new", json!({"title": "t"}), &p), &user).ok);
    let e = events(&p);
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(ended(&e[0]), ("project.new", None, Actor::User, "ok"));

    assert!(dispatch(&call("model.summary", json!({}), &p), &env(Actor::Agent)).ok);
    let r = dispatch(&call("ops.log", json!({"limit": 500}), &p), &user);
    assert_eq!(code(&r), "bad-args");
    let e = events(&p);
    assert_eq!(e.len(), 4, "{e:?}");
    assert_eq!(started(&e[0]), ("model.summary", Actor::Agent));
    assert_eq!(ended(&e[1]), ("model.summary", Some(1), Actor::Agent, "ok"));
    assert_eq!(started(&e[2]), ("ops.log", Actor::User));
    assert_eq!(ended(&e[3]), ("ops.log", Some(2), Actor::User, "bad-args"));

    // A broken project still leaves them: the trace is where one looks then.
    let text = fs::read_to_string(p.join("project.json")).unwrap();
    fs::write(p.join("project.json"), "{").unwrap();
    let r = dispatch(&call("model.summary", json!({}), &p), &user);
    assert!(!r.ok);
    assert_eq!(ended(&events(&p)[1]).3, code(&r));
    fs::write(p.join("project.json"), text).unwrap();

    let yes = Says(true);
    let mut asked = env(Actor::User);
    asked.terminal = Some(&yes);
    assert!(dispatch(&call("project.delete", json!({}), &p), &asked).ok);
    assert!(!p.exists());
}

/// No trace: without a session, for a session that cannot name a file, on a dry run, for an
/// operation without a project or an unknown one, in a directory that holds no project.
#[test]
fn a_call_that_may_not_write_leaves_no_trace() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    let mut quiet = env(Actor::User);
    quiet.trace = None;
    assert!(dispatch(&call("project.new", json!({"title": "t"}), &p), &quiet).ok);
    assert!(dispatch(&call("model.summary", json!({}), &p), &quiet).ok);
    for name in ["", "../t", "a b", &"t".repeat(65)] {
        let mut e = env(Actor::User);
        e.trace = Some(name.into());
        assert!(dispatch(&call("model.summary", json!({}), &p), &e).ok);
        assert_eq!(read(&p, name).unwrap(), None);
        assert!(Tracer::new(&p, name, clock).is_none());
    }
    let user = env(Actor::User);
    let mut dry = call("model.summary", json!({}), &p);
    dry.dry_run = true;
    assert!(dispatch(&dry, &user).ok);
    assert!(dispatch(&call("ops.catalog", json!({}), &p), &user).ok);
    assert_eq!(
        code(&dispatch(&call("no.such", json!({}), &p), &user)),
        "unknown-op"
    );
    assert!(!p.join("trace").exists());
    assert_eq!(read(&p, "t").unwrap(), None);
    assert!(sessions(&p).is_empty());
    let nowhere = d.path().join("none");
    fs::create_dir(&nowhere).unwrap();
    assert_eq!(
        code(&dispatch(
            &call("model.summary", json!({}), &nowhere),
            &user
        )),
        "project-not-found"
    );
    assert_eq!(fs::read_dir(&nowhere).unwrap().count(), 0);
}

/// A gate leaves its event when it stops a call or asks the person, and none when it lets
/// the call through.
#[test]
fn a_gate_says_what_it_stopped_and_what_was_confirmed() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    assert!(
        dispatch(
            &call("project.new", json!({"title": "t"}), &p),
            &env(Actor::User)
        )
        .ok
    );
    events(&p);
    let (yes, no) = (Says(true), Says(false));
    let purge = call("snapshots.purge", json!({}), &p);
    for (actor, terminal, verdict, reason) in [
        (Actor::Agent, None, Verdict::Blocked, "op-not-for-agent"),
        (Actor::User, None, Verdict::Blocked, "confirm-no-terminal"),
        (
            Actor::User,
            Some(&no),
            Verdict::Declined,
            "confirm-declined",
        ),
        (Actor::User, Some(&yes), Verdict::Confirmed, ""),
    ] {
        let mut e = env(actor);
        e.terminal = terminal.map(|t| t as &dyn Terminal);
        let r = dispatch(&purge, &e);
        assert_eq!(r.ok, verdict == Verdict::Confirmed, "{}", r.to_json());
        let seen = events(&p);
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert_eq!(
            seen[1],
            Event::Gate {
                op: "snapshots.purge".into(),
                gate: GateKind::Effect,
                verdict,
                reason: reason.into(),
                codes: Vec::new(),
            }
        );
    }
}

/// The checks leave the time of each that ran, for the operation they ran for; what they
/// stop has the codes of the findings.
#[test]
fn the_checks_leave_their_times_and_their_codes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("house");
    store(&p, &house_a());
    let r = dispatch(&call("verify.all", json!({}), &p), &env(Actor::Agent));
    assert!(r.ok, "{}", r.to_json());
    let ran = r.result.unwrap()["checks_run"].clone();
    let checks = |e: &Event| match e {
        Event::Check { op, checks } => {
            assert!(checks.values().all(|ms| *ms >= 0.0));
            (op.clone(), checks.keys().cloned().collect::<Vec<String>>())
        }
        other => panic!("{other:?}"),
    };
    let sorted = |v: &Value| {
        let mut names: Vec<String> = serde_json::from_value(v.clone()).unwrap();
        names.sort();
        names
    };
    let e = events(&p);
    assert_eq!(e.len(), 3, "{e:?}");
    assert_eq!(checks(&e[1]), ("verify.all".into(), sorted(&ran)));
    // The state of the project is read with the checks too.
    assert!(dispatch(&call("project.status", json!({}), &p), &env(Actor::Agent)).ok);
    assert_eq!(checks(&events(&p)[1]).0, "project.status");

    let mut broken = house_a();
    broken["arch"]["walls"][0]["level"] = json!("lvl-99");
    let b = d.path().join("broken");
    store(&b, &broken);
    let r = dispatch(&call("export.all", json!({}), &b), &env(Actor::Agent));
    assert_eq!(code(&r), "checks-blocked");
    let mut codes: Vec<String> = r
        .error
        .unwrap()
        .issues
        .iter()
        .map(|i| i.code.to_string())
        .collect();
    codes.sort();
    codes.dedup();
    let e = events(&b);
    assert_eq!(e.len(), 4, "{e:?}");
    // An error of the schema stops the checks after it.
    assert_eq!(checks(&e[1]), ("export.all".into(), vec!["schema".into()]));
    assert_eq!(
        e[2],
        Event::Gate {
            op: "export.all".into(),
            gate: GateKind::Checks,
            verdict: Verdict::Blocked,
            reason: "checks-gate".into(),
            codes,
        }
    );
    assert_eq!(ended(&e[3]).3, "checks-blocked");
}

/// A trace is read past what does not read: a line cut by a crash, also in the middle of a
/// letter, and an event of a later version; the next event is a line of its own.
#[test]
fn a_trace_is_read_past_a_cut_line() {
    let d = tempfile::tempdir().unwrap();
    let p: PathBuf = d.path().join("p");
    assert!(
        dispatch(
            &call("project.new", json!({"title": "t"}), &p),
            &env(Actor::User)
        )
        .ok
    );
    let file = p.join("trace/t.jsonl");
    let mut bytes = fs::read(&file).unwrap();
    bytes.extend_from_slice(
        b"{\"ts\": \"2027-01-01T00:00:00Z\", \"event\": \"later\"}\n{\"ts\": \"\xd0",
    );
    fs::write(&file, bytes).unwrap();
    assert!(dispatch(&call("model.summary", json!({}), &p), &env(Actor::User)).ok);
    fs::write(p.join("trace/notes.txt"), "mine").unwrap();
    assert_eq!(sessions(&p), ["t"]);
    let ops: Vec<String> = events(&p)
        .iter()
        .map(|e| match e {
            Event::Start { op, .. } => format!("start {op}"),
            Event::Op { op, .. } => format!("op {op}"),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        ops,
        ["op project.new", "start model.summary", "op model.summary"]
    );
}
