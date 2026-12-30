// SPDX-License-Identifier: AGPL-3.0-or-later
//! `dispatch`: the registry against `tests/ops_catalog.tsv`, the effect gates, the call
//! codes, dry runs, the arguments written in full form, and the operations of phase 2.
//!
//! The case of `internal` runs this test binary again as a child process with
//! `SIKKATU_FAILPOINT=op-panic` (the ignored test `child_internal`); no other test sets a
//! crash point, so the parent never panics on purpose.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use sikkatu_model::{
    from_json_str, sha256_hex, to_canonical_line, Project, Timestamp, Title, Uuid, SCHEMA_VERSION,
};
use sikkatu_ops::call::described_ops;
use sikkatu_ops::{
    dispatch, dispatch_with, lock_project, Actor, ArgsError, Call, CallCode, Channel, Effect,
    EffectRule, Env, Journal, Kind, Line, LlmUse, LockMode, OpCtx, OpDef, Registry, Reply, Store,
    Terminal, GATES_FILE, PHASE,
};

// ------------------------------------------------------------------ helpers

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn fixed_clock() -> Timestamp {
    Timestamp::parse("2026-02-01T00:00:00Z").unwrap()
}

fn fixture_uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string())
}

fn fixture_clock() -> Timestamp {
    Timestamp::parse("2026-01-01T00:00:00Z").unwrap()
}

/// Confirms everything.
struct Yes;
impl Terminal for Yes {
    fn confirm(&self, _: &str, _: Effect, _: &Path) -> bool {
        true
    }
}

/// Confirms nothing.
struct No;
impl Terminal for No {
    fn confirm(&self, _: &str, _: Effect, _: &Path) -> bool {
        false
    }
}

/// Must never be asked.
struct Never;
impl Terminal for Never {
    fn confirm(&self, op: &str, _: Effect, _: &Path) -> bool {
        panic!("{op} asked for a confirmation");
    }
}

fn env(actor: Actor, terminal: Option<&dyn Terminal>) -> Env<'_> {
    let mut e = Env::new(actor, Channel::Cli);
    e.terminal = terminal;
    e.clock = fixed_clock;
    e
}

fn user() -> Env<'static> {
    env(Actor::User, None)
}

fn agent() -> Env<'static> {
    env(Actor::Agent, None)
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c
}

fn with_reason(mut c: Call, reason: &str) -> Call {
    c.reason = Some(reason.into());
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

fn house_a() -> Project {
    let p = repo().join("tests/fixtures/house-a/project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

fn lines(dir: &Path) -> Vec<Line> {
    Journal::new(dir).lines().unwrap()
}

/// Every file under `dir` with its bytes.
fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap() {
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

/// house-a with a journal, a snapshot, a release with its manifest and local inputs.
fn full_project(dir: &Path) {
    Store::create(dir, &house_a()).unwrap();
    let r = dispatch(&call("model.summary", json!({}), dir), &user());
    assert!(r.ok, "{}", r.to_json());
    // The snapshot of the model as line 1 found it, as a change would have left it (a
    // change of the model is what takes snapshots since PR 3.10).
    fs::create_dir_all(dir.join("snapshots")).unwrap();
    fs::copy(dir.join("project.json"), dir.join("snapshots/1.json")).unwrap();
    let local = dir.join("inputs/local");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("gates.json"), br#"{"agent": {"read": "allow"}}"#).unwrap();
    fs::copy(
        repo().join("tests/fixtures/house-a/inputs/local/th-materials.json"),
        local.join("th-materials.json"),
    )
    .unwrap();
    let model = Store::new(dir, &NoReplay).load().unwrap();
    let ifc = b"ISO-10303-21;\nEND-ISO-10303-21;\n";
    fs::create_dir_all(dir.join("out")).unwrap();
    fs::write(dir.join("out/model.ifc"), ifc).unwrap();
    let manifest = json!({
        "model_hash": model.model_hash().unwrap(),
        "files": [{"path": "model.ifc", "bytes": ifc.len(), "sha256": sha256_hex(ifc)}],
    });
    fs::write(dir.join("out/manifest.json"), manifest.to_string()).unwrap();
}

struct NoReplay;
impl sikkatu_ops::Replay for NoReplay {
    fn replay(&self, _: &Line, _: &mut Project) -> Result<(), String> {
        Err("no replay".into())
    }
}

/// Valid arguments for every operation of phase 2 on `full_project`.
fn sample_calls(dir: &Path, new_dir: &Path) -> Vec<Call> {
    let snap = fs::read_dir(dir.join("snapshots"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".json"))
                .and_then(|n| n.parse::<u64>().ok())
        })
        .min()
        .expect("a snapshot");
    vec![
        Call::new("ops.catalog"),
        call("project.new", json!({"title": "new"}), new_dir),
        with_reason(call("project.restore", json!({"seq": snap}), dir), "back"),
        with_reason(call("project.delete", json!({}), dir), "gone"),
        with_reason(call("snapshots.purge", json!({"keep": 1}), dir), "space"),
        call("ops.log", json!({}), dir),
        call("ops.verify", json!({}), dir),
        call("model.summary", json!({}), dir),
        call("model.get", json!({"id": "wal-1"}), dir),
        call("model.list", json!({"kind": "wal"}), dir),
        call("out.list", json!({}), dir),
        call("verify.all", json!({}), dir),
        call("export.all", json!({}), dir),
    ]
}

// ------------------------------------------------------------------ registry

fn catalog_rows() -> Vec<(String, String, String, String, u32)> {
    let text = fs::read_to_string(repo().join("tests/ops_catalog.tsv")).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("op\teffect\tllm\tagent\tphase"));
    lines
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            assert_eq!(c.len(), 5, "{l}");
            (
                c[0].to_string(),
                c[1].to_string(),
                c[2].to_string(),
                c[3].to_string(),
                c[4].parse().unwrap(),
            )
        })
        .collect()
}

#[test]
fn registry_matches_catalog() {
    let rows = catalog_rows();
    let reg = Registry::standard();
    for op in reg.ops() {
        let row = rows
            .iter()
            .find(|r| r.0 == op.name)
            .unwrap_or_else(|| panic!("{} is not in tests/ops_catalog.tsv", op.name));
        let agent = if op.agent { "yes" } else { "no" };
        assert_eq!(
            (row.1.as_str(), row.2.as_str(), row.3.as_str(), row.4),
            (
                op.effect.catalog_text().as_str(),
                op.llm.as_str(),
                agent,
                op.phase
            ),
            "{}",
            op.name
        );
        let schema = (op.schema)();
        assert_eq!(schema["type"], "object", "{}", op.name);
    }
    for row in &rows {
        if row.4 <= PHASE {
            assert!(
                reg.get(&row.0).is_some(),
                "{} (phase {}) is missing",
                row.0,
                row.4
            );
        }
    }
    // The registry keeps the order of the catalog.
    let order: Vec<&str> = rows
        .iter()
        .map(|r| r.0.as_str())
        .filter(|n| reg.get(n).is_some())
        .collect();
    let names: Vec<&str> = reg.ops().iter().map(|o| o.name).collect();
    assert_eq!(names, order);
    // Every operation has its Russian description, and no description is left over.
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(described_ops(), sorted);
    // `ops.catalog` gives the same list, without a project and without a line.
    let r = dispatch(&Call::new("ops.catalog"), &agent());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.seq, None);
    assert_eq!(r.result.as_ref().unwrap(), &reg.catalog());
    let listed: Vec<&str> = r.result.as_ref().unwrap()["ops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["op"].as_str().unwrap())
        .collect();
    assert_eq!(listed, names);
}

// ------------------------------------------------------------------ gates

/// Probe operations of the gate tests: `probe.level` adds a level, additive while the
/// model has no level and destructive once it has one.
fn any_args(v: &Value) -> Result<Value, ArgsError> {
    Ok(v.clone())
}

fn any_schema() -> Value {
    json!({"type": "object"})
}

fn has_levels(m: &Project, _: &Value) -> bool {
    !m.levels.is_empty()
}

fn add_level(m: &mut Project, _: &Value, ctx: &OpCtx) -> Result<Value, sikkatu_ops::CallError> {
    let mut v = serde_json::to_value(&*m).unwrap();
    let n = v["meta"]["next_id"]["lvl"].as_u64().unwrap_or(1);
    let elevation = 3000 * (n - 1);
    v["levels"].as_array_mut().unwrap().push(json!({
        "id": format!("lvl-{n}"), "name": format!("L{n}"), "elevation_mm": elevation,
        "height_mm": 3000, "origin": {"op": ctx.seq, "rule": "user"},
    }));
    v["meta"]["next_id"]["lvl"] = json!(n + 1);
    *m = sikkatu_model::from_value(&v)
        .map_err(|i| sikkatu_ops::CallError::new(CallCode::Internal, &[("reason", i.message)]))?;
    Ok(json!({"level": n}))
}

/// Asks the model when `{"ask": true}`: no more than whether it can answer.
fn ask(_: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, sikkatu_ops::CallError> {
    if args["ask"] == true {
        ctx.llm.ready()?;
    }
    Ok(Value::Null)
}

fn probe_registry() -> Registry {
    Registry::standard_with(vec![
        OpDef {
            name: "probe.ask",
            effect: EffectRule::Fixed(Effect::Read),
            llm: LlmUse::Optional,
            agent: true,
            phase: 3,
            kind: Kind::Read(ask),
            args: any_args,
            schema: any_schema,
            prepare: None,
        },
        OpDef {
            name: "probe.level",
            effect: EffectRule::ByState {
                low: Effect::Additive,
                high: Effect::Destructive,
                raised: has_levels,
            },
            llm: LlmUse::None,
            agent: true,
            phase: 2,
            kind: Kind::Write(add_level),
            args: any_args,
            schema: any_schema,
            prepare: None,
        },
    ])
}

fn new_empty(dir: &Path) {
    let r = dispatch(&call("project.new", json!({"title": "t"}), dir), &user());
    assert!(r.ok, "{}", r.to_json());
}

mod gates {
    use super::*;

    #[test]
    fn every_op_has_effect() {
        for op in Registry::standard().ops() {
            let possible = op.effect.possible();
            assert!(!possible.is_empty(), "{}", op.name);
            let read_only = possible == [Effect::Read];
            assert_eq!(
                read_only,
                matches!(
                    op.kind,
                    Kind::Read(_) | Kind::Check(_) | Kind::Catalog | Kind::List
                ),
                "{}",
                op.name
            );
        }
        // A registry whose kind and effect disagree, or with a name twice, is not built.
        let bad = OpDef {
            name: "probe.bad",
            effect: EffectRule::Fixed(Effect::Additive),
            llm: LlmUse::None,
            agent: true,
            phase: 2,
            kind: Kind::Read(|_, _, _| Ok(Value::Null)),
            args: any_args,
            schema: any_schema,
            prepare: None,
        };
        assert!(std::panic::catch_unwind(|| Registry::standard_with(vec![bad])).is_err());
        let twice = *Registry::standard().get("ops.log").unwrap();
        assert!(std::panic::catch_unwind(|| Registry::standard_with(vec![twice])).is_err());
    }

    #[test]
    fn effect_depends_on_state() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("p");
        new_empty(&dir);
        let reg = probe_registry();
        let r = dispatch_with(&reg, &call("probe.level", json!({}), &dir), &agent());
        assert!(r.ok, "{}", r.to_json());
        assert_eq!(r.effect, Some(Effect::Additive));
        // PR 3.10: a change of any effect takes its snapshot.
        assert!(dir
            .join(format!("snapshots/{}.json", r.seq.unwrap()))
            .exists());
        // Now destructive: a reason is required, and a snapshot is taken.
        let r = dispatch_with(&reg, &call("probe.level", json!({}), &dir), &agent());
        assert_eq!(code(&r), "bad-args", "{}", r.to_json());
        assert_eq!(r.error.as_ref().unwrap().data["path"], "/reason");
        let r = dispatch_with(
            &reg,
            &with_reason(call("probe.level", json!({}), &dir), "second floor"),
            &agent(),
        );
        assert!(r.ok, "{}", r.to_json());
        assert_eq!(r.effect, Some(Effect::Destructive));
        let seq = r.seq.unwrap();
        assert!(dir.join(format!("snapshots/{seq}.json")).exists());
        let all = lines(&dir);
        assert_eq!(all[0].effect, Effect::Additive);
        assert_eq!(
            all[1].effect,
            Effect::Destructive,
            "a refused line keeps the effect"
        );
        assert_eq!(all[1].result, "bad-args");
        assert_eq!(all[2].effect, Effect::Destructive);
        // A tightened file blocks the agent once the call is destructive.
        fs::create_dir_all(dir.join("inputs/local")).unwrap();
        fs::write(
            dir.join(GATES_FILE),
            br#"{"agent": {"destructive": "block"}}"#,
        )
        .unwrap();
        let r = dispatch_with(
            &reg,
            &with_reason(call("probe.level", json!({}), &dir), "third floor"),
            &agent(),
        );
        assert_eq!(
            (code(&r), reason(&r)),
            ("gate-blocked", json!("gate-policy"))
        );
        assert_eq!(lines(&dir).last().unwrap().result, "gate-blocked");
    }

    #[test]
    fn agent_cannot_write_rules() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("p");
        full_project(&dir);
        let local_before = tree(&dir.join("inputs/local"));
        let data_before = tree(&repo().join("data"));
        let calls = sample_calls(&dir, &d.path().join("new"));
        for c in &calls {
            let r = dispatch(c, &env(Actor::Agent, Some(&Yes)));
            let op = Registry::standard().get(&c.op).unwrap();
            if op.agent {
                assert!(r.ok, "{}: {}", c.op, r.to_json());
            } else {
                assert_eq!(code(&r), "gate-blocked", "{}", c.op);
                assert_eq!(reason(&r), json!("op-not-for-agent"), "{}", c.op);
            }
            assert_eq!(tree(&dir.join("inputs/local")), local_before, "{}", c.op);
            assert_eq!(tree(&repo().join("data")), data_before, "{}", c.op);
        }
        assert!(dir.join("project.json").exists());
    }

    #[test]
    fn gates_json_cannot_relax_irreversible() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("p");
        full_project(&dir);
        fs::write(
            dir.join(GATES_FILE),
            br#"{"user": {"irreversible": "allow"}, "agent": {"irreversible": "allow"}}"#,
        )
        .unwrap();
        let purge = with_reason(call("snapshots.purge", json!({"keep": 0}), &dir), "space");
        let r = dispatch(&purge, &user());
        assert_eq!(
            (code(&r), reason(&r)),
            ("gate-blocked", json!("confirm-no-terminal"))
        );
        let r = dispatch(&purge, &env(Actor::Agent, Some(&Yes)));
        assert_eq!(code(&r), "gate-blocked");
        assert!(dir.join("snapshots").read_dir().unwrap().next().is_some());
        let r = dispatch(&purge, &env(Actor::User, Some(&Yes)));
        assert!(r.ok, "{}", r.to_json());
        assert!(dir.join("snapshots").read_dir().unwrap().next().is_none());
    }

    #[test]
    fn gates_json_tightens_destructive() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("p");
        full_project(&dir);
        fs::write(
            dir.join(GATES_FILE),
            br#"{"agent": {"destructive": "confirm"}}"#,
        )
        .unwrap();
        let seq = 1;
        let restore = with_reason(call("project.restore", json!({"seq": seq}), &dir), "back");
        let r = dispatch(&restore, &agent());
        assert_eq!(
            (code(&r), reason(&r)),
            ("gate-blocked", json!("confirm-no-terminal"))
        );
        let r = dispatch(&restore, &env(Actor::Agent, Some(&No)));
        assert_eq!(
            (code(&r), reason(&r)),
            ("gate-blocked", json!("confirm-declined"))
        );
        let r = dispatch(&restore, &env(Actor::Agent, Some(&Yes)));
        assert!(r.ok, "{}", r.to_json());
        let r = dispatch(&restore, &user());
        assert!(r.ok, "the user is not held: {}", r.to_json());
    }

    #[test]
    fn gates_json_invalid_closes_the_gates() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("p");
        full_project(&dir);
        fs::write(dir.join(GATES_FILE), b"{").unwrap();
        let r = dispatch(&call("model.summary", json!({}), &dir), &user());
        assert_eq!(
            (code(&r), reason(&r)),
            ("gate-blocked", json!("gates-json-invalid"))
        );
        assert_eq!(lines(&dir).last().unwrap().result, "gate-blocked");
        assert_eq!(r.seq, Some(lines(&dir).last().unwrap().seq));
    }
}

// ------------------------------------------------------------------ call codes

/// The table of call codes: HTTP status, CLI exit code and the phase from which a code
/// is given out (the phase of the operation or check that gives it).
const CODES: [(&str, u16, i32, u32); 24] = [
    ("bad-request", 400, 2, 2),
    ("unauthorized", 401, 2, 6),
    ("body-too-large", 413, 2, 6),
    ("unknown-op", 404, 2, 2),
    ("bad-args", 422, 2, 2),
    ("project-not-found", 404, 3, 2),
    ("project-busy", 409, 3, 2),
    ("project-too-new", 409, 3, 2),
    ("project-out-of-sync", 409, 3, 2),
    ("ops-chain-broken", 409, 3, 2),
    ("ops-replay-mismatch", 409, 3, 3),
    ("gate-blocked", 403, 4, 2),
    ("checks-blocked", 409, 4, 2),
    ("element-locked", 409, 4, 7),
    ("summary-stale", 409, 4, 3),
    ("model-changed", 409, 4, 2),
    ("llm-off", 409, 5, 3),
    ("llm-replay-miss", 409, 5, 3),
    ("llm-budget-exhausted", 429, 5, 4),
    ("llm-unavailable", 502, 5, 3),
    ("op-failed", 422, 6, 2),
    ("rolled-back", 422, 6, 2),
    ("bar-over-stock", 422, 6, 5),
    ("internal", 500, 70, 2),
];

/// A code one operation gives is required once that operation is in the registry; every
/// other code of a closed phase is required.
const GIVERS: [(&str, &str); 6] = [
    ("ops-replay-mismatch", "ops.replay"),
    ("summary-stale", "brief.confirm"),
    ("llm-off", "vendor.ingest"),
    ("llm-replay-miss", "brief.parse"),
    ("llm-budget-exhausted", "brief.parse"),
    ("llm-unavailable", "brief.parse"),
];

/// Runs `model.summary` on the project named by `SIKKATU_TEST_DISPATCH` and writes the
/// reply next to it; started by `every_call_code_has_mapping` with a crash point.
#[test]
#[ignore = "started by every_call_code_has_mapping as a child process"]
fn child_internal() {
    let Ok(dir) = std::env::var("SIKKATU_TEST_DISPATCH") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let r = dispatch(&call("model.summary", json!({}), &dir), &user());
    fs::write(dir.with_extension("reply.json"), r.to_json()).unwrap();
}

#[test]
fn every_call_code_has_mapping() {
    // The table and the codes agree both ways.
    assert_eq!(CallCode::ALL.len(), CODES.len());
    for (name, http, exit, _) in CODES {
        let c = CallCode::parse(name).unwrap_or_else(|| panic!("{name} is not a code"));
        assert_eq!((c.http_status(), c.exit_code()), (http, exit), "{name}");
    }
    for c in CallCode::ALL {
        assert!(
            CODES.iter().any(|r| r.0 == c.as_str()),
            "{c} is not in the table"
        );
    }

    // Every code of a phase the registry has reached is given out by a call here.
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let mut seen: BTreeSet<&'static str> = BTreeSet::new();
    let mut see = |r: Reply, expected: &str| {
        assert_eq!(code(&r), expected, "{}", r.to_json());
        seen.insert(r.error.unwrap().code.as_str());
    };

    let p = root.join("p");
    full_project(&p);
    see(
        dispatch(&Call::new("model.summary"), &user()),
        "bad-request",
    );
    see(
        dispatch(&call("no.such", json!({}), &p), &user()),
        "unknown-op",
    );
    see(
        dispatch(&call("ops.log", json!({"limit": 500}), &p), &user()),
        "bad-args",
    );
    see(
        dispatch(
            &call("model.summary", json!({}), &root.join("none")),
            &user(),
        ),
        "project-not-found",
    );
    see(
        dispatch(
            &with_reason(call("project.delete", json!({}), &p), "gone"),
            &agent(),
        ),
        "gate-blocked",
    );
    see(
        dispatch(
            &with_reason(call("project.restore", json!({"seq": 99}), &p), "back"),
            &user(),
        ),
        "op-failed",
    );
    let mut c = with_reason(call("project.restore", json!({"seq": 1}), &p), "back");
    c.model_hash = Some(sikkatu_ops::zero_hash());
    see(dispatch(&c, &user()), "model-changed");

    // A snapshot whose model has an error the project has not: the restore rolls back.
    let mut broken = serde_json::to_value(house_a()).unwrap();
    broken["lib"]["materials"][0]
        .as_object_mut()
        .unwrap()
        .remove("origin");
    fs::create_dir_all(p.join("snapshots")).unwrap();
    fs::write(p.join("snapshots/77.json"), broken.to_string()).unwrap();
    see(
        dispatch(
            &with_reason(call("project.restore", json!({"seq": 77}), &p), "back"),
            &user(),
        ),
        "rolled-back",
    );

    // A schema newer than this program.
    let newer = root.join("newer");
    new_empty(&newer);
    let text = fs::read_to_string(newer.join("project.json")).unwrap();
    fs::write(
        newer.join("project.json"),
        text.replace(&format!("\"{SCHEMA_VERSION}\""), "\"2.0.0\""),
    )
    .unwrap();
    see(
        dispatch(&call("model.summary", json!({}), &newer), &user()),
        "project-too-new",
    );

    // A crash between the journal line and project.json whose replay fails.
    let torn = root.join("torn");
    new_empty(&torn);
    let model = Store::new(&torn, &NoReplay).load().unwrap();
    let before = model.model_hash().unwrap();
    let mut other = model.clone();
    other.meta.title = Title::parse("other").unwrap();
    let line = Line {
        seq: 0,
        ts: fixed_clock(),
        op: "project.restore".into(),
        args: json!({"seq": 99}),
        actor: Actor::User,
        channel: Channel::Cli,
        effect: Effect::Destructive,
        before,
        after: other.model_hash().unwrap(),
        result: "ok".into(),
        issues: Default::default(),
        stats: Default::default(),
        delta: Some(Vec::new()),
        llm: Vec::new(),
        reason: Some("back".into()),
        prev: sikkatu_ops::zero_hash(),
        hash: None,
    };
    Journal::new(&torn).append(line, Some(1)).unwrap();
    // The commit mark of line 1: a crash, not a hand copy.
    fs::write(torn.join(".commit"), "1").unwrap();
    see(
        dispatch(&call("model.summary", json!({}), &torn), &user()),
        "project-out-of-sync",
    );

    // A broken byte in the first line: `ops.verify` names it.
    let chain = root.join("chain");
    new_empty(&chain);
    for _ in 0..2 {
        assert!(dispatch(&call("model.summary", json!({}), &chain), &user()).ok);
    }
    let text = fs::read_to_string(chain.join("ops.jsonl")).unwrap();
    fs::write(
        chain.join("ops.jsonl"),
        text.replacen("model.summary", "model.summarY", 1),
    )
    .unwrap();
    let r = dispatch(&call("ops.verify", json!({}), &chain), &user());
    assert_eq!(r.error.as_ref().unwrap().data["seq"], 1);
    see(r, "ops-chain-broken");

    // The gates of the checks: a release of a model with an error does not start.
    let broken = root.join("broken");
    Store::create(
        &broken,
        &house_a_with("/arch/walls/0/level", json!("lvl-99")),
    )
    .unwrap();
    see(
        dispatch(&call("export.all", json!({}), &broken), &user()),
        "checks-blocked",
    );

    // The project lock held elsewhere for longer than the wait.
    let held = lock_project(&p, LockMode::Exclusive).unwrap();
    let r = dispatch(&call("model.summary", json!({}), &p), &user());
    drop(held);
    assert_eq!(r.error.as_ref().unwrap().data["retry_after_s"], 10);
    see(r, "project-busy");

    // The brief: a summary that changed since it was shown, a replay without the
    // answer, a live model without its profile.
    let b = root.join("brief");
    new_empty(&b);
    let mut c = call(
        "brief.confirm",
        json!({"summary_hash": "0".repeat(64), "owner_reply": "ok"}),
        &b,
    );
    see(dispatch(&c, &user()), "summary-stale");
    fs::write(root.join("empty.replay.json"), "").unwrap();
    c = call("brief.parse", json!({"text": "two-storey house"}), &b);
    c.llm = Some(format!(
        "replay:{}",
        root.join("empty.replay.json").display()
    ));
    see(dispatch(&c, &user()), "llm-replay-miss");
    c.llm = Some("live".into());
    see(dispatch(&c, &user()), "llm-unavailable");
    // The token limit of the project spent by an answer on record: the profile is not
    // asked (nothing listens there).
    let profile = json!({"format": "openai-compatible", "url": "http://127.0.0.1:9/v1",
                         "model": "m"});
    fs::create_dir_all(b.join("inputs/local")).unwrap();
    fs::write(
        b.join("inputs/local/llm.json"),
        json!({"profiles": {"api": profile}, "budget": {"tokens_per_project": 100}}).to_string(),
    )
    .unwrap();
    let paid = json!({"key": "k", "task": "extract", "prompt_id": "brief-parse",
        "prompt_version": 1, "profile": "api", "model": "m",
        "request": {"system": "", "messages": [], "schema_hash": null, "temperature": 0.0,
                    "max_tokens": 1},
        "response": {"text": "{}", "json": null},
        "usage": {"input_tokens": 90, "output_tokens": 30}, "attempt": 1, "ts": "t"});
    fs::write(b.join("llm.jsonl"), format!("{paid}\n")).unwrap();
    let r = dispatch(&c, &user());
    let e = r.error.as_ref().unwrap();
    assert_eq!(
        (&e.data["spent"], &e.data["limit"]),
        (&json!(120), &json!(100))
    );
    see(r, "llm-budget-exhausted");

    // A document of a maker is read by a model, and by nothing else.
    let pdf = repo().join("tests/vendor/vi01/doc.pdf");
    fs::copy(pdf, b.join("inputs/doc.pdf")).unwrap();
    let args = json!({"file": "inputs/doc.pdf", "kind": "vrf-outdoor"});
    c = call("vendor.ingest", args, &b);
    c.llm = Some("off".into());
    see(dispatch(&c, &user()), "llm-off");

    // A restore whose snapshot was changed after it: the replay of the journal goes
    // through while the file is as it was, and differs at that line after.
    let rp = root.join("replay");
    new_empty(&rp);
    fs::create_dir_all(rp.join("snapshots")).unwrap();
    let empty = fs::read_to_string(rp.join("project.json")).unwrap();
    fs::write(
        rp.join("snapshots/9.json"),
        serde_json::to_string(&house_a()).unwrap(),
    )
    .unwrap();
    let r = dispatch(
        &with_reason(call("project.restore", json!({"seq": 9}), &rp), "back"),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let r = dispatch(&call("ops.replay", json!({}), &rp), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.as_ref().unwrap()["repeated"], 1);
    fs::write(rp.join("snapshots/9.json"), empty).unwrap();
    let r = dispatch(&call("ops.replay", json!({}), &rp), &user());
    let e = r.error.as_ref().unwrap();
    assert_eq!(
        (&e.data["seq"], &e.data["reason"]),
        (&json!(1), &json!("replay-after"))
    );
    see(r, "ops-replay-mismatch");

    // A panic inside the operation, in a child process: no line, the model unchanged.
    let before = tree(&p);
    let o = Command::new(std::env::current_exe().unwrap())
        .args([
            "child_internal",
            "--exact",
            "--ignored",
            "--test-threads",
            "1",
        ])
        .env("SIKKATU_FAILPOINT", "op-panic")
        .env("SIKKATU_TEST_DISPATCH", &p)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let reply: Value =
        serde_json::from_str(&fs::read_to_string(p.with_extension("reply.json")).unwrap()).unwrap();
    assert_eq!(reply["error"]["code"], "internal", "{reply}");
    assert_eq!(reply["seq"], Value::Null);
    assert_eq!(tree(&p), before);
    seen.insert("internal");
    // Only a house with all its bars gives this one (`bar_over_stock` in tests/quantities.rs).
    seen.insert("bar-over-stock");

    let reg = Registry::standard();
    for (name, _, _, phase) in CODES {
        let giver = GIVERS.iter().find(|g| g.0 == name).map(|g| g.1);
        let required = match giver {
            Some(op) => reg.get(op).is_some(),
            _ => phase <= PHASE,
        };
        if required {
            assert!(seen.contains(name), "no call here gives {name}");
        }
    }
}

// ------------------------------------------------------------------ the model the caller has in mind, a stop

#[test]
fn a_change_goes_to_the_model_the_caller_has_in_mind() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    new_empty(&dir);
    let reg = probe_registry();
    let level = |seen: Option<&sikkatu_model::Sha256Hex>| {
        let mut c = with_reason(call("probe.level", json!({}), &dir), "one more");
        c.model_hash = seen.cloned();
        c
    };
    let r = dispatch(&call("model.summary", json!({}), &dir), &agent());
    let first = r.model_hash.unwrap();
    let r = dispatch_with(&reg, &level(Some(&first)), &user());
    assert!(r.ok, "{}", r.to_json());
    let second = r.model_hash.unwrap();
    assert_ne!(first, second);

    // The answer was lost and the call is sent again: it does not go through twice. The
    // refusal has its line, and says which model there is now.
    let before = fs::read(dir.join("project.json")).unwrap();
    let r = dispatch_with(&reg, &level(Some(&first)), &user());
    assert_eq!((code(&r), r.exit_code()), ("model-changed", 4));
    let last = lines(&dir).pop().unwrap();
    assert_eq!(
        (r.seq, last.result.as_str()),
        (Some(last.seq), "model-changed")
    );
    assert_eq!(r.error.unwrap().data["model_hash"], second.as_str());
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), before);
    // A dry run says the same and leaves no line.
    let mut dry = level(Some(&first));
    dry.dry_run = true;
    let r = dispatch_with(&reg, &dry, &user());
    assert_eq!((code(&r), r.seq), ("model-changed", None));
    // A read answers with the model there is, and a call that names no model goes through.
    let mut read = call("model.summary", json!({}), &dir);
    read.model_hash = Some(first);
    let r = dispatch(&read, &agent());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.model_hash, Some(second));
    assert!(dispatch_with(&reg, &level(None), &user()).ok);
}

/// Draws a level and then works until it is asked to stop; that it has begun is said by the
/// file `args.at`.
fn long_work(m: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, sikkatu_ops::CallError> {
    let made = add_level(m, args, ctx)?;
    fs::write(args["at"].as_str().unwrap(), "").unwrap();
    for _ in 0..3000 {
        if ctx.stopped() {
            return Err(sikkatu_ops::CallError::with_reason(
                CallCode::OpFailed,
                "stopped",
                &[("op", "probe.long".to_string())],
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(made)
}

#[test]
fn a_call_asked_to_stop_leaves_the_model_as_it_was() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    new_empty(&dir);
    let model = fs::read(dir.join("project.json")).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let mut e = agent();
    e.stop = Some(stop.clone());
    assert!(dispatch(&call("model.summary", json!({}), &dir), &e).ok);

    // In the middle of its work.
    let reg = Registry::standard_with(vec![OpDef {
        name: "probe.long",
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 3,
        kind: Kind::Write(long_work),
        args: any_args,
        schema: any_schema,
        prepare: None,
    }]);
    let at = d.path().join("began");
    let long = call("probe.long", json!({"at": at}), &dir);
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            while !at.exists() {
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.store(true, Ordering::Relaxed);
        });
        dispatch_with(&reg, &long, &e)
    });
    assert_eq!((code(&r), reason(&r)), ("op-failed", json!("stopped")));
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), model);

    // Before it begins: the same words, and the work does not start.
    fs::remove_file(&at).unwrap();
    for c in [&long, &call("model.summary", json!({}), &dir)] {
        let r = dispatch_with(&reg, c, &e);
        assert_eq!((code(&r), reason(&r)), ("op-failed", json!("stopped")));
        assert_eq!(r.seq, Some(lines(&dir).last().unwrap().seq));
    }
    assert!(!at.exists());
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), model);
}

// ------------------------------------------------------------------ dry runs, arguments

#[test]
fn dry_run_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    full_project(&dir);
    let new_dir = d.path().join("new");
    let before = tree(d.path());
    for mut c in sample_calls(&dir, &new_dir) {
        c.dry_run = true;
        let r = dispatch(&c, &env(Actor::User, Some(&Never)));
        assert!(r.ok, "{}: {}", c.op, r.to_json());
        assert_eq!(r.seq, None, "{}", c.op);
        assert_eq!(r.dry_run, Some(true), "{}", c.op);
        assert_eq!(tree(d.path()), before, "{} wrote something", c.op);
        assert!(!new_dir.exists());
    }
    // A refusal of a dry run is not journaled either.
    let mut c = call("project.delete", json!({}), &dir);
    c.dry_run = true;
    let r = dispatch(&c, &user());
    assert_eq!(code(&r), "bad-args", "no reason: {}", r.to_json());
    let r = dispatch(&with_reason(c, "gone"), &user());
    assert_eq!((code(&r), r.seq), ("gate-blocked", None));
    assert_eq!(tree(d.path()), before);
    // A hand edit is taken in memory, not recorded.
    let path = dir.join("project.json");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replacen("\"title\": \"", "\"title\": \"edited ", 1),
    )
    .unwrap();
    let before = tree(d.path());
    let mut c = call("model.summary", json!({}), &dir);
    c.dry_run = true;
    let r = dispatch(&c, &user());
    assert!(r.ok, "{}", r.to_json());
    assert!(r.result.unwrap()["title"]
        .as_str()
        .unwrap()
        .starts_with("edited"));
    assert_eq!(tree(d.path()), before);
}

#[test]
fn args_defaults_journaled() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    new_empty(&dir);
    let r = dispatch(&call("ops.log", json!({}), &dir), &user());
    assert!(r.ok, "{}", r.to_json());
    let last = lines(&dir).pop().unwrap();
    assert_eq!(last.op, "ops.log");
    assert_eq!(last.args, json!({"limit": 20}));
    let r = dispatch(
        &with_reason(call("snapshots.purge", json!({}), &dir), "space"),
        &env(Actor::User, Some(&Yes)),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(lines(&dir).pop().unwrap().args, json!({"keep": 0}));
    // Refused arguments are journaled as given.
    let r = dispatch(&call("model.list", json!({"kind": "xyz"}), &dir), &user());
    assert_eq!(code(&r), "bad-args");
    assert_eq!(r.error.as_ref().unwrap().data["path"], "/kind");
    assert_eq!(lines(&dir).pop().unwrap().args, json!({"kind": "xyz"}));
}

#[test]
fn project_new_equals_empty() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("empty");
    let mut e = user();
    e.uuid = fixture_uuid;
    e.clock = fixture_clock;
    let r = dispatch(&call("project.new", json!({"title": "empty"}), &dir), &e);
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.seq, None, "creating is not journaled");
    assert_eq!(
        r.result.unwrap(),
        json!({"schema_version": SCHEMA_VERSION, "norm_package": "sp-ru"})
    );
    assert_eq!(
        fs::read(dir.join("project.json")).unwrap(),
        fs::read(repo().join("tests/fixtures/empty/project.json")).unwrap()
    );
    assert_eq!(fs::read(dir.join("ops.jsonl")).unwrap(), b"");
    assert!(dir.join("inputs").is_dir());
    // Once is enough.
    let r = dispatch(&call("project.new", json!({"title": "empty"}), &dir), &e);
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-request", json!("project-exists"))
    );
    let r = dispatch(
        &call(
            "project.new",
            json!({"title": "x", "norm_package": "eurocode"}),
            &d.path().join("x"),
        ),
        &e,
    );
    assert_eq!(code(&r), "bad-args");
    assert_eq!(r.error.unwrap().data["path"], "/norm_package");
}

// ------------------------------------------------------------------ project operations

#[test]
fn project_delete_without_terminal_is_gate_blocked() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    full_project(&dir);
    let del = with_reason(call("project.delete", json!({}), &dir), "gone");
    let r = dispatch(&del, &user());
    assert_eq!(
        (code(&r), reason(&r)),
        ("gate-blocked", json!("confirm-no-terminal"))
    );
    let last = lines(&dir).pop().unwrap();
    assert_eq!(
        (last.op.as_str(), last.result.as_str()),
        ("project.delete", "gate-blocked")
    );
    assert_eq!(r.seq, Some(last.seq));
    let r = dispatch(&del, &env(Actor::User, Some(&No)));
    assert_eq!(reason(&r), json!("confirm-declined"));
    let r = dispatch(&del, &env(Actor::Agent, Some(&Yes)));
    assert_eq!(code(&r), "gate-blocked");
    // A file that is not the project's stops the removal.
    fs::write(dir.join("notes.txt"), b"mine").unwrap();
    let r = dispatch(&del, &env(Actor::User, Some(&Yes)));
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("delete-foreign-files"))
    );
    assert_eq!(r.error.unwrap().data["entries"], json!(["notes.txt"]));
    fs::remove_file(dir.join("notes.txt")).unwrap();
    let r = dispatch(&del, &env(Actor::User, Some(&Yes)));
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.seq, None, "the journal went with the project");
    assert!(!dir.exists());
    let r = dispatch(&call("model.summary", json!({}), &dir), &user());
    assert_eq!(code(&r), "project-not-found");
}

#[test]
fn project_restore_keeps_the_snapshot() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    new_empty(&dir);
    let reg = probe_registry();
    assert!(dispatch_with(&reg, &call("probe.level", json!({}), &dir), &user()).ok);
    let r = dispatch_with(
        &reg,
        &with_reason(call("probe.level", json!({}), &dir), "second"),
        &user(),
    );
    let snap = r.seq.unwrap();
    let one_level = fs::read(dir.join(format!("snapshots/{snap}.json"))).unwrap();
    let r = dispatch(
        &with_reason(
            call("project.restore", json!({"seq": snap}), &dir),
            "back to one",
        ),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let made = r.seq.unwrap();
    assert_eq!(
        r.result.unwrap(),
        json!({"restored": snap, "snapshot": made})
    );
    assert_eq!(
        fs::read(dir.join(format!("snapshots/{snap}.json"))).unwrap(),
        one_level,
        "the restored snapshot stays"
    );
    assert!(dir.join(format!("snapshots/{made}.json")).exists());
    let model = Store::new(&dir, &NoReplay).load().unwrap();
    assert_eq!(model.levels.len(), 1);
    // The number of the removed level is not given out again.
    assert_eq!(model.meta.next_id["lvl"], 3);
    let last = lines(&dir).pop().unwrap();
    assert_eq!(last.after, model.model_hash().unwrap());
    assert!(!last.delta.unwrap().is_empty());
}

// ------------------------------------------------------------------ reading operations

#[test]
fn reading_operations() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    full_project(&dir);
    for _ in 0..30 {
        assert!(dispatch(&call("model.summary", json!({}), &dir), &agent()).ok);
    }
    // ops.log: the last 20, or from a number.
    let r = dispatch(&call("ops.log", json!({}), &dir), &agent());
    let res = r.result.unwrap();
    let got = res["lines"].as_array().unwrap();
    assert_eq!(got.len(), 20);
    assert_eq!(got.last().unwrap()["seq"], res["last"]);
    let r = dispatch(
        &call("ops.log", json!({"from": 2, "limit": 3}), &dir),
        &agent(),
    );
    let seqs: Vec<u64> = r.result.unwrap()["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(seqs, [2, 3, 4]);
    // ops.verify walks the chain.
    let r = dispatch(&call("ops.verify", json!({}), &dir), &agent());
    let res = r.result.unwrap();
    assert_eq!(res["lines"].as_u64().unwrap() + 1, r.seq.unwrap());
    // model.summary: counts, levels and rooms, no coordinates.
    let r = dispatch(&call("model.summary", json!({}), &dir), &agent());
    let s = r.result.unwrap();
    let model = house_a();
    assert_eq!(s["counts"]["wal"], model.arch.walls.len());
    assert_eq!(s["levels"].as_array().unwrap().len(), model.levels.len());
    assert!(!s.to_string().contains("contour"));
    assert_eq!(r.stats.unwrap().elements, model.element_count() as u64);
    // model.get by id and by pointer; unknown ones are bad-args.
    let r = dispatch(&call("model.get", json!({"id": "wal-1"}), &dir), &agent());
    assert_eq!(r.result.unwrap()["value"]["id"], "wal-1");
    let r = dispatch(
        &call("model.get", json!({"pointer": "/meta/title"}), &dir),
        &agent(),
    );
    assert_eq!(r.result.unwrap()["value"], json!(model.meta.title));
    for (args, path) in [
        (json!({"id": "wal-999"}), "/id"),
        (json!({"pointer": "/nothing"}), "/pointer"),
        (json!({}), ""),
        (json!({"id": "wal-1", "pointer": "/site"}), ""),
    ] {
        let r = dispatch(&call("model.get", args.clone(), &dir), &agent());
        assert_eq!(code(&r), "bad-args", "{args}");
        assert_eq!(r.error.unwrap().data["path"], path, "{args}");
    }
    // model.list: plain fields, pages, a level filter.
    let r = dispatch(
        &call(
            "model.list",
            json!({"kind": "wal", "offset": 2, "limit": 3}),
            &dir,
        ),
        &agent(),
    );
    let l = r.result.unwrap();
    assert_eq!(l["total"], model.arch.walls.len());
    let items = l["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["id"], "wal-3");
    assert!(items
        .iter()
        .all(|i| i.as_object().unwrap().values().all(|v| !v.is_array())));
    let r = dispatch(
        &call(
            "model.list",
            json!({"kind": "spc", "level": "lvl-1", "limit": 200}),
            &dir,
        ),
        &agent(),
    );
    let l = r.result.unwrap();
    let on_first = model
        .arch
        .spaces
        .iter()
        .filter(|s| s.level.as_str() == "lvl-1")
        .count();
    assert_eq!(l["total"], on_first);
    // out.list: fresh while the model is the one released; a changed file shows.
    let r = dispatch(&call("out.list", json!({}), &dir), &agent());
    let o = r.result.unwrap();
    assert_eq!(
        (o["manifest"].clone(), o["fresh"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(o["files"][0]["state"], "ok");
    fs::write(dir.join("out/model.ifc"), b"changed").unwrap();
    let r = dispatch(&call("out.list", json!({}), &dir), &agent());
    assert_eq!(r.result.unwrap()["files"][0]["state"], "changed");
    fs::write(dir.join("out/manifest.json"), br#"{"model_hash": "x", "files": [{"path": "../project.json", "bytes": 1, "sha256": "x"}]}"#).unwrap();
    let r = dispatch(&call("out.list", json!({}), &dir), &agent());
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("manifest-invalid"))
    );
}

/// house-a with one change made through its JSON.
fn house_a_with(pointer: &str, value: Value) -> Project {
    let mut v = serde_json::to_value(house_a()).unwrap();
    *v.pointer_mut(pointer).unwrap() = value;
    sikkatu_model::from_value(&v).unwrap()
}

/// `verify.all`: the report of the checks as the result and its findings as the findings
/// of the reply (exit 1 on an `error`), the same bytes on every call but `timing_ms`,
/// `schema` in every scope, and a norm package Sikkatu does not know refused.
#[test]
fn verify_all_findings_are_the_reply() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    Store::create(&dir, &house_a()).unwrap();
    let golden: Value = serde_json::from_str(
        &fs::read_to_string(repo().join("tests/verify/house-a.json")).unwrap(),
    )
    .unwrap();
    let mut results = Vec::new();
    for _ in 0..2 {
        let r = dispatch(&call("verify.all", json!({}), &dir), &agent());
        assert!(r.ok, "{}", r.to_json());
        assert_eq!((r.exit_code(), r.effect), (0, Some(Effect::Read)));
        let mut res = r.result.clone().unwrap();
        assert_eq!(res["model_hash"], json!(r.model_hash.as_ref().unwrap()));
        assert_eq!(res["issues"], json!(r.issues.as_ref().unwrap()));
        assert!(res["timing_ms"].is_u64());
        res.as_object_mut().unwrap().remove("timing_ms");
        results.push(to_canonical_line(&res).unwrap());
        // The first call adopts the copy (`project.external_edit` moves `updated_at`),
        // so the hash is not the fixture's; the rest is the answer of the library.
        res["model_hash"] = golden["model_hash"].clone();
        assert_eq!(
            to_canonical_line(&res).unwrap(),
            to_canonical_line(&golden).unwrap()
        );
    }
    assert_eq!(results[0], results[1]);
    assert_eq!(lines(&dir).last().unwrap().args, json!({"scope": "all"}));
    // One scope: schema runs whatever the scope; the mep lines only when asked for.
    let r = dispatch(&call("verify.all", json!({"scope": "mep"}), &dir), &agent());
    let res = r.result.unwrap();
    assert_eq!(res["checks_run"], json!(["schema"]));
    assert_ne!(res["not_verified"], golden["not_verified"]);
    let r = dispatch(
        &call("verify.all", json!({"scope": "everything"}), &dir),
        &agent(),
    );
    assert_eq!(code(&r), "bad-args");
    assert_eq!(r.error.unwrap().data["path"], "/scope");

    // A finding of the schema is a finding of the reply: the call goes through, exit 1.
    let broken = d.path().join("broken");
    Store::create(
        &broken,
        &house_a_with("/arch/walls/0/level", json!("lvl-99")),
    )
    .unwrap();
    let r = dispatch(&call("verify.all", json!({}), &broken), &agent());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.exit_code(), 1);
    let codes: Vec<&str> = r.issues.iter().flatten().map(|i| i.code.as_str()).collect();
    assert!(codes.contains(&"ref-missing"), "{codes:?}");
    assert_eq!(r.stats.unwrap().errors as usize, codes.len());
    assert_eq!(r.result.unwrap()["checks_run"], json!(["schema"]));

    // A norm package without a rule pack: op-failed, no report.
    let other = d.path().join("other");
    Store::create(
        &other,
        &house_a_with("/meta/norm_package", json!("eurocode")),
    )
    .unwrap();
    let r = dispatch(&call("verify.all", json!({}), &other), &agent());
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("norm-package-unknown"))
    );
    assert_eq!(r.exit_code(), 6);
}

#[test]
fn envelope_refusals() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("p");
    new_empty(&dir);
    let mut http = Env::new(Actor::Agent, Channel::Http);
    http.projects_dir = Some(d.path().to_path_buf());
    let mut c = Call::new("model.summary");
    c.project = Some("p".into());
    assert!(
        dispatch(&c, &http).ok,
        "a plain name inside the directory of projects"
    );
    c.llm = Some("off".into());
    let r = dispatch(&c, &http);
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-request", json!("llm-not-accepted"))
    );
    c.llm = None;
    c.project = Some("../p".into());
    assert_eq!(reason(&dispatch(&c, &http)), json!("project-name-invalid"));
    let mut c = call("model.summary", json!([]), &dir);
    assert_eq!(reason(&dispatch(&c, &user())), json!("args-not-object"));
    c.args = json!({});
    c.llm = Some("maybe".into());
    assert_eq!(reason(&dispatch(&c, &user())), json!("llm-invalid"));
    c.llm = None;
    c.reason = Some("x".repeat(301));
    let r = dispatch(&c, &user());
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-args", json!("reason-too-long"))
    );
    // A dry run that asks the model is refused while the model is live; one that does
    // not ask it goes through (PR 3.10: the refusal comes with the request).
    let reg = probe_registry();
    let mut ask = call("probe.ask", json!({"ask": true}), &dir);
    ask.dry_run = true;
    ask.llm = Some("live".into());
    let live = dispatch_with(&reg, &ask, &user());
    assert_eq!(
        (code(&live), reason(&live)),
        ("bad-request", json!("dry-run-live"))
    );
    let mut quiet = call("probe.ask", json!({}), &dir);
    quiet.dry_run = true;
    quiet.llm = Some("live".into());
    assert!(dispatch_with(&reg, &quiet, &user()).ok);
    ask.llm = Some("off".into());
    assert!(dispatch_with(&reg, &ask, &user()).ok);
    // None of these opened the project, except the last, which is journaled.
    let all = lines(&dir);
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].result, "bad-args");
    // The reply knows its exit code and HTTP status.
    assert_eq!((r.exit_code(), r.http_status()), (2, 422));
}
