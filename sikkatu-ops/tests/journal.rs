// SPDX-License-Identifier: AGPL-3.0-or-later
//! The journal, the transaction and the project lock, driven by probe operations that
//! live only in this file. `lock_two_processes` goes through `dispatch`, the probe
//! operations added to the registry; the other tests drive the store directly.
//!
//! Tests that crash or race run this same test binary again as child processes: the
//! ignored test `child` reads its steps from the variable `SIKKATU_TEST_CHILD`. A child
//! that is meant to crash gets `SIKKATU_FAILPOINT`; every other child has it removed, and
//! the parent never appends a line itself in those tests, so the acceptance commands
//! (`SIKKATU_FAILPOINT=... cargo test -p sikkatu-ops crash_recovery`) crash only the
//! child they are meant for.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sikkatu_model::{from_value, Origin, Project, Timestamp, Title, Uuid};
use sikkatu_ops::util::timestamp_from_unix;
use sikkatu_ops::{
    dispatch_with, Actor, ArgsError, Call, CallCode, CallError, Channel, Ctx, Done, Effect,
    EffectRule, Env, Invocation, Journal, Kind, Line, LlmUse, OpCtx, OpDef, Registry, Replay,
    Store, Work, EXTERNAL_EDIT, LOCK_WAIT, SNAPSHOTS_KEPT,
};

// ------------------------------------------------------------------ probe operations

/// Applies a probe operation; the same code serves the call and its replay.
fn apply(op: &str, args: &Value, ctx: &Ctx, model: &mut Project, live: bool) -> Result<(), String> {
    match op {
        // Sets the title.
        "probe.title" => {
            model.meta.title = Title::parse(args["title"].as_str().unwrap_or(""))?;
            Ok(())
        }
        // Edits the model as JSON: `set` replaces values by pointer, `add` appends an
        // element to an array, gives it the origin of this line and moves `next_id`.
        "probe.edit" => {
            let mut v = serde_json::to_value(&*model).map_err(|e| e.to_string())?;
            for s in args["set"].as_array().into_iter().flatten() {
                let at = v
                    .pointer_mut(s[0].as_str().unwrap_or(""))
                    .ok_or_else(|| format!("no {}", s[0]))?;
                *at = s[1].clone();
            }
            for a in args["add"].as_array().into_iter().flatten() {
                let mut e = a[1].clone();
                e["origin"] = serde_json::to_value(Origin::new(ctx.seq, "user")).unwrap();
                let id = e["id"].as_str().unwrap_or("").to_string();
                let (prefix, n) = id.rsplit_once('-').ok_or("an id")?;
                let n: u64 = n.parse().map_err(|_| "an id number")?;
                let next = &mut v["meta"]["next_id"][prefix];
                if next.as_u64().unwrap_or(1) <= n {
                    *next = json!(n + 1);
                }
                v.pointer_mut(a[0].as_str().unwrap_or(""))
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| format!("no array {}", a[0]))?
                    .push(e);
            }
            *model = from_value(&v).map_err(|i| i.message)?;
            Ok(())
        }
        // Writes the number of the process into the title: an operation that reads
        // something besides its arguments, so its replay gives another model.
        "probe.stamp" => {
            model.meta.title = Title::parse(&format!("pid {}", std::process::id()))?;
            Ok(())
        }
        // Holds the project: marks that it runs, sleeps `ms` or until the file
        // `release` appears (30 s at most), then sets the title.
        "probe.hold" => {
            if live {
                if let Some(p) = args["held"].as_str() {
                    std::fs::write(p, b"").map_err(|e| e.to_string())?;
                }
                let start = Instant::now();
                let ms = args["ms"].as_u64().unwrap_or(30_000);
                let release = args["release"].as_str().map(PathBuf::from);
                while start.elapsed() < Duration::from_millis(ms)
                    && !release.as_ref().is_some_and(|r| r.exists())
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            model.meta.title = Title::parse(args["title"].as_str().unwrap_or(""))?;
            Ok(())
        }
        // Adds a material without an origin: an error of the checks.
        "probe.unorigined" => {
            let mut v = serde_json::to_value(&*model).map_err(|e| e.to_string())?;
            v["lib"]["materials"]
                .as_array_mut()
                .ok_or("materials")?
                .push(material("mat-90", 2500));
            *model = from_value(&v).map_err(|i| i.message)?;
            Ok(())
        }
        other => Err(format!("no probe {other}")),
    }
}

struct Probe;

impl Replay for Probe {
    fn replay(&self, line: &Line, model: &mut Project) -> Result<(), String> {
        let ctx = Ctx::new(line.seq, line.ts.clone());
        apply(&line.op, &line.args, &ctx, model, false)
    }
}

/// `probe.hold` and `probe.title` as operations of the registry, for `dispatch`.
fn as_op(name: &str, args: &Value, ctx: &OpCtx, model: &mut Project) -> Result<Value, CallError> {
    let c = Ctx::new(ctx.seq, ctx.ts.clone());
    apply(name, args, &c, model, !ctx.replay)
        .map(|_| Value::Null)
        .map_err(|e| CallError::new(CallCode::OpFailed, &[("op", name.into()), ("reason", e)]))
}

fn op_hold(m: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    as_op("probe.hold", args, ctx, m)
}

fn op_title(m: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    as_op("probe.title", args, ctx, m)
}

fn any_args(v: &Value) -> Result<Value, ArgsError> {
    Ok(v.clone())
}

fn any_schema() -> Value {
    json!({"type": "object"})
}

fn probe_registry() -> Registry {
    let probe = |name, f| OpDef {
        name,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 2,
        kind: Kind::Write(f),
        args: any_args,
        schema: any_schema,
        prepare: None,
    };
    Registry::standard_with(vec![
        probe("probe.hold", op_hold),
        probe("probe.title", op_title),
    ])
}

fn material(id: &str, density: u64) -> Value {
    json!({"id": id, "kind": "concrete", "grade": "probe", "norm_class": "B25", "density_kg_m3": density})
}

fn ts(n: u64) -> Timestamp {
    timestamp_from_unix(1_767_225_600 + n)
}

fn call(op: &str, args: Value, effect: Effect, at: Timestamp) -> Invocation {
    Invocation {
        op: op.into(),
        args,
        actor: Actor::User,
        channel: Channel::Cli,
        effect,
        ts: at,
        reason: None,
        llm: Vec::new(),
    }
}

/// Runs a probe call: `probe.read` reads, `probe.fail` fails, the rest change.
fn run(store: &Store, c: &Invocation) -> Result<Done, CallError> {
    match c.op.as_str() {
        "probe.read" => store.run(
            c,
            Work::Read(Box::new(|m, _| Ok(json!(m.meta.title.as_str())))),
        ),
        "probe.fail" => store.run(
            c,
            Work::Write(Box::new(|_, _| {
                Err(CallError::new(
                    CallCode::OpFailed,
                    &[("op", "probe.fail".into()), ("reason", "probe".into())],
                ))
            })),
        ),
        _ => store.run(
            c,
            Work::Write(Box::new(|m, ctx| {
                apply(&c.op, &c.args, ctx, m, true)
                    .map(|_| Value::Null)
                    .map_err(|e| {
                        CallError::new(CallCode::OpFailed, &[("op", c.op.clone()), ("reason", e)])
                    })
            })),
        ),
    }
}

fn empty_project() -> Project {
    Project::new(
        Uuid::parse("00000000-0000-4000-8000-0000000000e1").unwrap(),
        Title::parse("t").unwrap(),
        ts(0),
    )
}

fn house_a() -> Project {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/fixtures/house-a/project.json"
    );
    sikkatu_model::from_json_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn lines(dir: &Path) -> Vec<Line> {
    Journal::new(dir).lines().unwrap()
}

fn raw_lines(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("ops.jsonl"))
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

fn model_of(dir: &Path) -> Project {
    Store::new(dir, &Probe).load().unwrap()
}

// ------------------------------------------------------------------ child processes

/// Runs the steps of `SIKKATU_TEST_CHILD`: `create`, `call`, `reads` (through the store)
/// and `dispatch` (`n` times through `dispatch`); writes what happened to the file `out`
/// when there is one.
#[test]
#[ignore = "started by the tests below as a child process"]
fn child() {
    let Ok(spec) = std::env::var("SIKKATU_TEST_CHILD") else {
        return;
    };
    let spec: Value = serde_json::from_str(&spec).unwrap();
    let dir = PathBuf::from(spec["dir"].as_str().unwrap());
    let store = Store::new(&dir, &Probe);
    let mut report = Vec::new();
    for step in spec["steps"].as_array().unwrap() {
        let effect: Effect =
            serde_json::from_value(step["effect"].clone()).unwrap_or(Effect::Additive);
        let at = ts(step["ts"].as_u64().unwrap_or(1));
        match step["do"].as_str().unwrap() {
            "create" => Store::create(&dir, &empty_project()).unwrap(),
            "call" => {
                let start = Instant::now();
                let c = call(
                    step["op"].as_str().unwrap(),
                    step["args"].clone(),
                    effect,
                    at,
                );
                let r = run(&store, &c);
                let ms = start.elapsed().as_millis() as u64;
                report.push(match r {
                    Ok(d) => json!({"ok": true, "seq": d.seq, "ms": ms}),
                    Err(e) => {
                        json!({"ok": false, "code": e.code.as_str(), "data": e.data, "ms": ms})
                    }
                });
            }
            "reads" => {
                let (mut ok, mut errors) = (0, Vec::new());
                for _ in 0..step["n"].as_u64().unwrap() {
                    let c = call("probe.read", step["args"].clone(), Effect::Read, at.clone());
                    match run(&store, &c) {
                        Ok(_) => ok += 1,
                        Err(e) => errors.push(e.code.as_str().to_string()),
                    }
                }
                report.push(json!({"ok": ok, "errors": errors}));
            }
            "dispatch" => {
                let registry = probe_registry();
                let env = Env::new(Actor::User, Channel::Cli);
                let mut c = Call::new(step["op"].as_str().unwrap());
                if step["args"].is_object() {
                    c.args = step["args"].clone();
                }
                c.project = Some(dir.display().to_string());
                c.reason = step["reason"].as_str().map(str::to_string);
                let start = Instant::now();
                let (mut ok, mut errors, mut last) = (0, Vec::new(), Value::Null);
                for _ in 0..step["n"].as_u64().unwrap_or(1) {
                    let r = dispatch_with(&registry, &c, &env);
                    match &r.error {
                        None => ok += 1,
                        Some(e) => errors.push(e.code.as_str().to_string()),
                    }
                    last = serde_json::from_str(&r.to_json()).unwrap();
                }
                let ms = start.elapsed().as_millis() as u64;
                report.push(json!({"ok": ok, "errors": errors, "last": last, "ms": ms}));
            }
            other => panic!("unknown step {other}"),
        }
    }
    if let Some(out) = spec["out"].as_str() {
        std::fs::write(out, serde_json::to_vec(&report).unwrap()).unwrap();
    }
}

fn child_command(dir: &Path, steps: Value, out: Option<&Path>, failpoint: Option<&str>) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args([
        "child",
        "--exact",
        "--ignored",
        "--nocapture",
        "--test-threads",
        "1",
    ]);
    let spec = json!({"dir": dir, "steps": steps, "out": out});
    c.env("SIKKATU_TEST_CHILD", spec.to_string());
    match failpoint {
        Some(f) => c.env("SIKKATU_FAILPOINT", f),
        None => c.env_remove("SIKKATU_FAILPOINT"),
    };
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

fn spawn(dir: &Path, steps: Value, out: Option<&Path>) -> Child {
    child_command(dir, steps, out, None).spawn().unwrap()
}

fn finished(o: Output) {
    assert!(
        o.status.success(),
        "child failed: {}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}

/// Runs a child to its end and returns its report.
fn in_child(dir: &Path, steps: Value) -> Value {
    let out = dir.with_extension(format!("out-{}", rand_suffix()));
    finished(
        child_command(dir, steps, Some(&out), None)
            .output()
            .unwrap(),
    );
    let r = std::fs::read(&out).map_or(Value::Null, |b| serde_json::from_slice(&b).unwrap());
    let _ = std::fs::remove_file(&out);
    r
}

/// Runs a child that must crash at `failpoint`.
fn crash_in_child(dir: &Path, steps: Value, failpoint: &str) {
    let o = child_command(dir, steps, None, Some(failpoint))
        .output()
        .unwrap();
    assert!(!o.status.success(), "the child was to crash at {failpoint}");
}

fn rand_suffix() -> String {
    format!("{}-{:?}", std::process::id(), Instant::now())
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

fn read_report(out: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(out).unwrap()).unwrap()
}

// ------------------------------------------------------------------ oplog

#[test]
fn oplog_chain_of_1000_lines() {
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &empty_project()).unwrap();
    let s = Store::new(d.path(), &Probe);
    for i in 0..1000u64 {
        let c = if i % 10 == 0 {
            call(
                "probe.title",
                json!({"title": format!("t{i}")}),
                Effect::Additive,
                ts(i + 1),
            )
        } else {
            call("probe.read", json!({"i": i}), Effect::Read, ts(i + 1))
        };
        assert_eq!(run(&s, &c).unwrap().seq, Some(i + 1));
    }
    let all = lines(d.path());
    let (n, last) = s.verify().unwrap();
    assert_eq!((n, Some(last)), (1000, all[999].hash.clone()));
    assert_eq!(all[0].prev.as_str(), "0".repeat(64));
    for w in all.windows(2) {
        assert_eq!(Some(&w[1].prev), w[0].hash.as_ref());
        assert_eq!(w[1].before, w[0].after, "line {}", w[1].seq);
    }
    assert_eq!(all[999].after, model_of(d.path()).model_hash().unwrap());
}

#[test]
fn oplog_byte_change_breaks_the_chain() {
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &empty_project()).unwrap();
    let s = Store::new(d.path(), &Probe);
    for i in 1..=5 {
        run(
            &s,
            &call(
                "probe.title",
                json!({"title": format!("t{i}")}),
                Effect::Additive,
                ts(i),
            ),
        )
        .unwrap();
    }
    let path = d.path().join("ops.jsonl");
    let good = std::fs::read(&path).unwrap();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(
            good.iter()
                .enumerate()
                .filter(|(_, &b)| b == b'\n')
                .map(|(i, _)| i + 1),
        )
        .collect();
    // Every byte of line 3 except its newline.
    for at in starts[2]..starts[3] - 1 {
        let mut bad = good.clone();
        bad[at] ^= 0x01;
        std::fs::write(&path, &bad).unwrap();
        let e = s.verify().unwrap_err();
        assert_eq!(e.code, CallCode::OpsChainBroken, "byte {at}");
        assert_eq!(e.data["seq"], 3, "byte {at}: {}", e.message);
    }
    std::fs::write(&path, &good).unwrap();
    assert_eq!(s.verify().unwrap().0, 5);
}

#[test]
fn oplog_delta() {
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &house_a()).unwrap();
    let s = Store::new(d.path(), &Probe);
    let args = json!({
        "set": [
            ["/lib/materials/0/density_kg_m3", 2400],
            ["/lib/materials/2/density_kg_m3", 650],
            ["/site/ground_z_mm/value", -250],
        ],
        "add": [["/lib/materials", material("mat-9", 1800)]],
    });
    let done = run(&s, &call("probe.edit", args, Effect::Additive, ts(5))).unwrap();
    assert_eq!(
        done.seq,
        Some(2),
        "a journal-less project with elements gets its edit line first"
    );
    let raw = raw_lines(d.path());
    let all = lines(d.path());
    // The hand edit line: no delta field at all.
    assert_eq!(all[0].op, EXTERNAL_EDIT);
    assert_eq!(all[0].effect, Effect::Destructive);
    assert_eq!(all[0].before.as_str(), "0".repeat(64));
    assert!(all[0].delta.is_none());
    assert!(!raw[0].contains("\"delta\""), "{}", raw[0]);
    // The probe line: exactly the two changed elements, the new one and the block.
    let got: Vec<(&str, &str, bool, bool)> = all[1]
        .delta
        .as_ref()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e.id.as_str(),
                e.path.as_str(),
                e.before.is_null(),
                e.after.is_null(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("mat-1", "/density_kg_m3", false, false),
            ("mat-3", "/density_kg_m3", false, false),
            ("mat-9", "", true, false),
            ("", "/site/ground_z_mm/value", false, false),
        ]
    );
    let created = &all[1].delta.as_ref().unwrap()[2].after;
    assert_eq!(created["origin"], json!({"op": 2, "rule": "user"}));
    let model = model_of(d.path());
    assert_eq!(
        model.meta.updated_at,
        ts(5),
        "meta moved, but is not in the delta"
    );
    assert_eq!(model.meta.next_id["mat"], 10);
    assert_eq!(all[1].after, model.model_hash().unwrap());
    assert_eq!(all[1].before, all[0].after);
    assert_eq!(all[1].stats.elements, all[0].stats.elements + 1);
    // Editing the delta breaks the chain at that line.
    let path = d.path().join("ops.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("\"after\":2400").count(), 1);
    std::fs::write(&path, text.replace("\"after\":2400", "\"after\":2401")).unwrap();
    let e = s.verify().unwrap_err();
    assert_eq!(
        (e.code, e.data["seq"].clone()),
        (CallCode::OpsChainBroken, json!(2))
    );
}

// ------------------------------------------------------------------ crashes

fn setup_steps() -> Value {
    json!([
        {"do": "create"},
        {"do": "call", "op": "probe.edit", "ts": 1,
         "args": {"add": [["/lib/materials", material("mat-1", 2500)]]}},
    ])
}

#[test]
fn crash_recovery_completes_the_model() {
    let d = tempfile::tempdir().unwrap();
    in_child(d.path(), setup_steps());
    let before_crash = std::fs::read(d.path().join("project.json")).unwrap();
    crash_in_child(
        d.path(),
        json!([{"do": "call", "op": "probe.title", "ts": 2, "args": {"title": "after crash"}}]),
        "after-log-append",
    );
    // The line is in the journal, the model is the old one.
    let all = lines(d.path());
    assert_eq!(all.len(), 2);
    assert_eq!(
        std::fs::read(d.path().join("project.json")).unwrap(),
        before_crash
    );
    assert_eq!(model_of(d.path()).model_hash().unwrap(), all[1].before);
    // The next open repeats the line and writes the model.
    let s = Store::new(d.path(), &Probe);
    let r = s.recover().unwrap();
    assert_eq!(r.replayed, Some(2));
    let model = model_of(d.path());
    assert_eq!(model.model_hash().unwrap(), all[1].after);
    assert_eq!(model.meta.title.as_str(), "after crash");
    assert_eq!(model.meta.updated_at, ts(2));
    assert_eq!(s.verify().unwrap().0, 2);
    // A second open has nothing left to do.
    assert_eq!(s.recover().unwrap(), Default::default());
    assert_eq!(lines(d.path()).len(), 2, "recovery writes no line");
}

#[test]
fn crash_recovery_out_of_sync() {
    let d = tempfile::tempdir().unwrap();
    in_child(d.path(), setup_steps());
    let before_crash = std::fs::read(d.path().join("project.json")).unwrap();
    crash_in_child(
        d.path(),
        json!([{"do": "call", "op": "probe.stamp", "ts": 2, "args": {}}]),
        "after-log-append",
    );
    let s = Store::new(d.path(), &Probe);
    let e = s.recover().unwrap_err();
    assert_eq!(e.code, CallCode::ProjectOutOfSync);
    assert_eq!(e.data["seq"], 2);
    assert_eq!(e.data["reason"], "replay-mismatch");
    // Nothing was written over, and a call is refused the same way.
    assert_eq!(
        std::fs::read(d.path().join("project.json")).unwrap(),
        before_crash
    );
    let e = in_child(
        d.path(),
        json!([{"do": "call", "op": "probe.read", "effect": "read", "ts": 3, "args": {}}]),
    );
    assert_eq!(e[0]["code"], "project-out-of-sync");
    assert_eq!(lines(d.path()).len(), 2);
}

#[test]
fn torn_tail_goes_to_ops_jsonl_torn() {
    let d = tempfile::tempdir().unwrap();
    in_child(d.path(), setup_steps());
    let journal = std::fs::read(d.path().join("ops.jsonl")).unwrap();
    let model = std::fs::read(d.path().join("project.json")).unwrap();
    crash_in_child(
        d.path(),
        json!([{"do": "call", "op": "probe.title", "ts": 2, "args": {"title": "torn"}}]),
        "during-log-append",
    );
    let torn = std::fs::read(d.path().join("ops.jsonl")).unwrap();
    assert!(torn.len() > journal.len() && torn.starts_with(&journal));
    assert_ne!(torn.last(), Some(&b'\n'), "half a line, no newline");
    let half = torn[journal.len()..].to_vec();
    let s = Store::new(d.path(), &Probe);
    let r = s.recover().unwrap();
    assert_eq!(r.torn_bytes, half.len() as u64);
    assert_eq!(std::fs::read(d.path().join("ops.jsonl")).unwrap(), journal);
    assert_eq!(
        std::fs::read(d.path().join("ops.jsonl.torn")).unwrap(),
        [&half[..], b"\n"].concat()
    );
    assert_eq!(s.verify().unwrap().0, 1, "ops.verify passes");
    assert_eq!(std::fs::read(d.path().join("project.json")).unwrap(), model);
}

// ------------------------------------------------------------------ lock

fn wait_for(path: &Path) {
    let start = Instant::now();
    while !path.exists() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "{} never appeared",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn lock_two_processes() {
    // Every call goes through `dispatch`, as every interface does.
    let root = tempfile::tempdir().unwrap();

    // A second process waits 10 s and gets project-busy.
    let one = root.path().join("busy");
    std::fs::create_dir(&one).unwrap();
    in_child(&one, json!([{"do": "create"}]));
    let (held, release) = (root.path().join("held"), root.path().join("release"));
    let holder = spawn(
        &one,
        json!([{"do": "dispatch", "op": "probe.hold",
                "args": {"held": held, "release": release, "title": "a"}}]),
        None,
    );
    wait_for(&held);
    let r = in_child(
        &one,
        json!([{"do": "dispatch", "op": "probe.title", "args": {"title": "b"}}]),
    );
    std::fs::write(&release, b"").unwrap();
    finished(holder.wait_with_output().unwrap());
    assert_eq!(r[0]["errors"], json!(["project-busy"]), "{r}");
    let busy = &r[0]["last"];
    assert_eq!(busy["error"]["data"]["retry_after_s"], LOCK_WAIT.as_secs());
    assert_eq!(busy["seq"], Value::Null, "{r}");
    assert!(
        r[0]["ms"].as_u64().unwrap() >= LOCK_WAIT.as_millis() as u64,
        "{r}"
    );
    let all = lines(&one);
    assert_eq!(all.len(), 1, "a busy refusal is not journaled");
    assert_eq!(all[0].op, "probe.hold");

    // Two writers at once: two lines, one chained to the other.
    let two = root.path().join("writers");
    std::fs::create_dir(&two).unwrap();
    in_child(&two, json!([{"do": "create"}]));
    let writers: Vec<Child> = ["a", "b"]
        .iter()
        .map(|t| {
            spawn(
                &two,
                json!([{"do": "dispatch", "op": "probe.hold",
                        "args": {"ms": 300, "title": t}}]),
                None,
            )
        })
        .collect();
    for w in writers {
        finished(w.wait_with_output().unwrap());
    }
    let all = lines(&two);
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|l| l.result == "ok"));
    assert_eq!(Some(&all[1].prev), all[0].hash.as_ref());
    assert_eq!(all[1].before, all[0].after);
    assert_eq!(model_of(&two).model_hash().unwrap(), all[1].after);

    // Two readers of 100 calls of model.summary each: 200 lines, no number twice, an
    // unbroken chain.
    let three = root.path().join("readers");
    std::fs::create_dir(&three).unwrap();
    in_child(&three, json!([{"do": "create"}]));
    let outs: Vec<PathBuf> = ["a", "b"]
        .iter()
        .map(|t| root.path().join(format!("reads-{t}")))
        .collect();
    let readers: Vec<Child> = ["a", "b"]
        .iter()
        .zip(&outs)
        .map(|(t, out)| {
            spawn(
                &three,
                json!([{"do": "dispatch", "op": "model.summary", "n": 100,
                        "reason": format!("reader {t}")}]),
                Some(out),
            )
        })
        .collect();
    for r in readers {
        finished(r.wait_with_output().unwrap());
    }
    for out in &outs {
        let r = read_report(out);
        assert_eq!(r[0]["ok"], 100, "{r}");
    }
    assert_eq!(Store::new(&three, &Probe).verify().unwrap().0, 200);
    let all = lines(&three);
    let seqs: Vec<u64> = all.iter().map(|l| l.seq).collect();
    assert_eq!(seqs, (1..=200).collect::<Vec<_>>());
    for t in ["a", "b"] {
        let reason = format!("reader {t}");
        assert_eq!(
            all.iter()
                .filter(|l| l.reason.as_deref() == Some(reason.as_str()))
                .count(),
            100
        );
    }
    assert!(all
        .iter()
        .all(|l| l.op == "model.summary" && l.result == "ok"));
}

// ------------------------------------------------------------------ updated_at, snapshots, hand edits

#[test]
fn updated_at_moves_on_change_only() {
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &empty_project()).unwrap();
    let s = Store::new(d.path(), &Probe);
    let file = || std::fs::read(d.path().join("project.json")).unwrap();
    let start = file();

    run(&s, &call("probe.read", json!({}), Effect::Read, ts(1))).unwrap();
    run(
        &s,
        &call(
            "probe.title",
            json!({"title": "t"}),
            Effect::Additive,
            ts(2),
        ),
    )
    .unwrap();
    assert_eq!(
        file(),
        start,
        "a read and an edit to the same value write nothing"
    );
    assert_eq!(model_of(d.path()).meta.updated_at, ts(0));

    run(
        &s,
        &call(
            "probe.title",
            json!({"title": "u"}),
            Effect::Additive,
            ts(3),
        ),
    )
    .unwrap();
    assert_eq!(model_of(d.path()).meta.updated_at, ts(3));
    let add = json!({"add": [["/lib/materials", material("mat-1", 2500)]]});
    run(&s, &call("probe.edit", add, Effect::Additive, ts(4))).unwrap();
    let changed = file();

    let e = run(
        &s,
        &call("probe.unorigined", json!({}), Effect::Additive, ts(5)),
    )
    .unwrap_err();
    assert_eq!(e.code, CallCode::RolledBack);
    assert!(e.issues.iter().any(|i| i.code.as_str() == "origin-missing"));
    let e = run(&s, &call("probe.fail", json!({}), Effect::Additive, ts(6))).unwrap_err();
    assert_eq!((e.code, e.seq), (CallCode::OpFailed, Some(6)));
    run(&s, &call("probe.read", json!({}), Effect::Read, ts(7))).unwrap();
    assert_eq!(file(), changed, "refusals and reads leave the model");
    assert_eq!(model_of(d.path()).meta.updated_at, ts(4));

    let all = lines(d.path());
    let results: Vec<&str> = all.iter().map(|l| l.result.as_str()).collect();
    assert_eq!(
        results,
        ["ok", "ok", "ok", "ok", "rolled-back", "op-failed", "ok"]
    );
    let moved: Vec<u64> = all
        .iter()
        .filter(|l| l.before != l.after)
        .map(|l| l.seq)
        .collect();
    assert_eq!(moved, [3, 4], "only the lines that changed the model");
    assert_eq!(all[1].delta.as_deref(), Some(&[][..]));
    assert!(
        all[4].issues.error >= 1,
        "a rollback counts the findings of the copy"
    );
    assert_eq!(
        all[4].stats.elements, 1,
        "and the elements of the kept model"
    );
    assert_eq!(all[6].after, model_of(d.path()).model_hash().unwrap());
}

fn snapshot_seqs(dir: &Path) -> Vec<u64> {
    let mut kept: Vec<u64> = std::fs::read_dir(dir.join("snapshots"))
        .map(|d| {
            d.map(|e| {
                e.unwrap()
                    .file_name()
                    .to_str()
                    .unwrap()
                    .trim_end_matches(".json")
                    .parse()
                    .unwrap()
            })
            .collect()
        })
        .unwrap_or_default();
    kept.sort_unstable();
    kept
}

/// PR 3.10: every line that changes the model, of any effect, takes the snapshot of the
/// model it started from; a read, a refusal or a rolled-back change takes none, so
/// twenty failures do not push the good states out.
#[test]
fn snapshots_keep_the_last_20_changes() {
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &empty_project()).unwrap();
    let s = Store::new(d.path(), &Probe);
    for i in 0..25u64 {
        let effect = if i % 2 == 0 {
            Effect::Additive
        } else {
            Effect::Destructive
        };
        let c = call(
            "probe.title",
            json!({"title": format!("s{i}")}),
            effect,
            ts(i + 1),
        );
        run(&s, &c).unwrap();
    }
    let kept = snapshot_seqs(d.path());
    assert_eq!(kept.len(), SNAPSHOTS_KEPT);
    assert_eq!(kept, (6..=25).collect::<Vec<_>>());
    // Snapshot 25 is the model line 25 started from.
    let snap = std::fs::read_to_string(d.path().join("snapshots/25.json")).unwrap();
    let snap = sikkatu_model::from_json_str(&snap).unwrap();
    assert_eq!(snap.meta.title.as_str(), "s23");
    assert_eq!(snap.model_hash().unwrap(), lines(d.path())[24].before);
    // Thirty failures and reads later the same snapshots are there.
    for i in 0..30u64 {
        let c = if i % 3 == 0 {
            call("probe.read", json!({}), Effect::Read, ts(40 + i))
        } else {
            call("probe.fail", json!({}), Effect::Destructive, ts(40 + i))
        };
        let _ = run(&s, &c);
    }
    // A call that changes nothing takes none either.
    let same = call(
        "probe.title",
        json!({"title": "s24"}),
        Effect::Additive,
        ts(80),
    );
    run(&s, &same).unwrap();
    assert_eq!(snapshot_seqs(d.path()), kept);
}

#[test]
fn old_errors_do_not_block_a_change_that_adds_none() {
    let d = tempfile::tempdir().unwrap();
    let mut v = serde_json::to_value(empty_project()).unwrap();
    v["levels"] = json!([
        {"id": "lvl-1", "name": "1", "elevation_mm": 0, "height_mm": 3000, "origin": {"op": 1, "rule": "user"}},
        {"id": "lvl-2", "name": "2", "elevation_mm": 2000, "height_mm": 3000, "origin": {"op": 1, "rule": "user"}},
    ]);
    v["meta"]["next_id"] = json!({"lvl": 3});
    Store::create(d.path(), &from_value(&v).unwrap()).unwrap();
    let s = Store::new(d.path(), &Probe);
    // The levels overlap: an error the project already has.
    let done = run(
        &s,
        &call(
            "probe.title",
            json!({"title": "x"}),
            Effect::Additive,
            ts(1),
        ),
    )
    .unwrap();
    assert!(done.issues.iter().any(|i| i.code.as_str() == "level-order"));
    assert_eq!(model_of(d.path()).meta.title.as_str(), "x");
    // A new error still rolls back, and the refusal lists every finding.
    let e = run(
        &s,
        &call("probe.unorigined", json!({}), Effect::Additive, ts(2)),
    )
    .unwrap_err();
    assert_eq!(e.code, CallCode::RolledBack);
    let codes: Vec<&str> = e.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(
        codes.contains(&"level-order") && codes.contains(&"origin-missing"),
        "{codes:?}"
    );
    let all = lines(d.path());
    assert_eq!(all[0].op, EXTERNAL_EDIT);
    assert_eq!(all[1].issues.error, 1);
    assert_eq!(all[2].result, "rolled-back");
}

#[test]
fn a_hand_edit_is_recorded_once() {
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &empty_project()).unwrap();
    let s = Store::new(d.path(), &Probe);
    let add = json!({"add": [["/lib/materials", material("mat-1", 2500)]]});
    run(&s, &call("probe.edit", add, Effect::Additive, ts(1))).unwrap();
    let path = d.path().join("project.json");

    // Written again in another layout: not an edit.
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    std::fs::write(&path, serde_json::to_string(&v).unwrap()).unwrap();
    run(&s, &call("probe.read", json!({}), Effect::Read, ts(2))).unwrap();
    assert_eq!(lines(d.path()).len(), 2);

    // A changed value and a new element without an origin: an edit.
    let mut v = v;
    v["lib"]["materials"][0]["density_kg_m3"] = json!(2300);
    v["lib"]["materials"]
        .as_array_mut()
        .unwrap()
        .push(material("mat-2", 600));
    v["meta"]["next_id"] = json!({"mat": 3});
    std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    run(&s, &call("probe.read", json!({}), Effect::Read, ts(3))).unwrap();
    run(&s, &call("probe.read", json!({}), Effect::Read, ts(4))).unwrap();
    let all = lines(d.path());
    let ops: Vec<&str> = all.iter().map(|l| l.op.as_str()).collect();
    assert_eq!(
        ops,
        [
            "probe.edit",
            "probe.read",
            EXTERNAL_EDIT,
            "probe.read",
            "probe.read"
        ]
    );
    let edit = &all[2];
    assert_eq!(edit.before, all[1].after);
    assert_ne!(edit.after, edit.before);
    // PR 3.10: nobody known made the edit.
    assert_eq!((edit.actor, edit.channel), (Actor::External, Channel::File));
    let model = model_of(d.path());
    assert_eq!(model.model_hash().unwrap(), edit.after);
    assert_eq!(model.meta.updated_at, ts(3));
    let origins: Vec<Value> = model
        .lib
        .materials
        .iter()
        .map(|m| serde_json::to_value(&m.origin).unwrap())
        .collect();
    assert_eq!(
        origins,
        [
            json!({"op": 1, "rule": "user"}),
            json!({"op": 3, "rule": "external"})
        ]
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        model.to_canonical_json().unwrap(),
        "the model is written back in canonical form"
    );
}

/// PR 3.10: a change whose model, written out, would not open again (a plot with a
/// corner 20 km away: coordinates are within 10 km) rolls back with `model-unreadable`;
/// `project.json` stays the model that opens, and no snapshot is taken.
#[test]
fn a_model_that_would_not_open_is_not_written() {
    use sikkatu_model::{Fact, Source, Xy};
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &empty_project()).unwrap();
    let s = Store::new(d.path(), &Probe);
    let before = std::fs::read(d.path().join("project.json")).unwrap();
    let c = call("probe.far", json!({}), Effect::Additive, ts(1));
    let e = s
        .run(
            &c,
            Work::Write(Box::new(|m, ctx| {
                let corners = vec![
                    Xy::new(0, 0),
                    Xy::new(20_000_000, 0),
                    Xy::new(20_000_000, 30_000_000),
                    Xy::new(0, 30_000_000),
                ];
                let source = Source::User {
                    op: std::num::NonZeroU64::new(ctx.seq).unwrap(),
                    quote: "20000 by 30000".into(),
                };
                m.site.boundary = Some(Fact::new(corners, source));
                Ok(Value::Null)
            })),
        )
        .unwrap_err();
    assert_eq!(e.code, CallCode::RolledBack);
    assert_eq!(e.data["reason"], "model-unreadable");
    assert!(
        e.issues[0].message.contains("10000000"),
        "{}",
        e.issues[0].message
    );
    assert_eq!(
        std::fs::read(d.path().join("project.json")).unwrap(),
        before
    );
    let all = lines(d.path());
    assert_eq!(
        (all[0].result.as_str(), &all[0].after),
        ("rolled-back", &all[0].before)
    );
    assert!(!d.path().join("snapshots").exists());
    run(&s, &call("probe.read", json!({}), Effect::Read, ts(2))).unwrap();
}

/// PR 3.10: a snapshot copied back by hand over `project.json` is a hand edit, not a
/// crash: the last line is not repeated over it. Only a commit mark that names the last
/// line (left by a crash between the line and `project.json`) makes it a crash.
#[test]
fn a_snapshot_copied_back_by_hand_stays() {
    let d = tempfile::tempdir().unwrap();
    Store::create(d.path(), &empty_project()).unwrap();
    let s = Store::new(d.path(), &Probe);
    run(
        &s,
        &call(
            "probe.title",
            json!({"title": "a"}),
            Effect::Additive,
            ts(1),
        ),
    )
    .unwrap();
    let done = run(
        &s,
        &call(
            "probe.title",
            json!({"title": "b"}),
            Effect::Additive,
            ts(2),
        ),
    )
    .unwrap();
    assert!(
        !d.path().join(".commit").exists(),
        "the mark goes once committed"
    );
    let snap = d
        .path()
        .join(format!("snapshots/{}.json", done.seq.unwrap()));
    std::fs::copy(&snap, d.path().join("project.json")).unwrap();
    run(&s, &call("probe.read", json!({}), Effect::Read, ts(3))).unwrap();
    assert_eq!(
        model_of(d.path()).meta.title.as_str(),
        "a",
        "the hand copy stays"
    );
    let all = lines(d.path());
    assert_eq!(all[2].op, EXTERNAL_EDIT);
    // The same file with the mark of the last line is a crash: the line is repeated.
    let d2 = tempfile::tempdir().unwrap();
    Store::create(d2.path(), &empty_project()).unwrap();
    let s2 = Store::new(d2.path(), &Probe);
    run(
        &s2,
        &call(
            "probe.title",
            json!({"title": "a"}),
            Effect::Additive,
            ts(1),
        ),
    )
    .unwrap();
    let done = run(
        &s2,
        &call(
            "probe.title",
            json!({"title": "b"}),
            Effect::Additive,
            ts(2),
        ),
    )
    .unwrap();
    let snap = d2
        .path()
        .join(format!("snapshots/{}.json", done.seq.unwrap()));
    std::fs::copy(&snap, d2.path().join("project.json")).unwrap();
    std::fs::write(d2.path().join(".commit"), done.seq.unwrap().to_string()).unwrap();
    run(&s2, &call("probe.read", json!({}), Effect::Read, ts(3))).unwrap();
    assert_eq!(
        model_of(d2.path()).meta.title.as_str(),
        "b",
        "the line is repeated"
    );
    assert!(!d2.path().join(".commit").exists());
}
