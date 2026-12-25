// SPDX-License-Identifier: AGPL-3.0-or-later
//! `dispatch(Call) -> Reply`: the one entrance every interface goes through. The gates,
//! the journal, the project lock and the transaction live here and nowhere else, so an
//! operation added to the registry is at once in every interface and no interface can go
//! around the gates.
//!
//! The path of one call:
//!
//! 1. the operation is looked up (`unknown-op`); the envelope is checked (`bad-request`:
//!    `args` not an object, `llm` through HTTP or MCP, a dry run with a live model);
//!    `ops.catalog` and `project.list` answer here, without a project and a line;
//! 2. an operation on a project takes the project lock, reads `project.json` and holds it
//!    against the journal (`project-not-found`, `project-busy`, `project-too-new`,
//!    `project-out-of-sync`; a hand edit gets its line `project.external_edit`);
//!    refusals up to here are not journaled;
//! 3. the arguments are checked against the type of the operation (`bad-args` with the
//!    pointer of the field) and written back in full form, defaults filled in;
//! 4. the effect is worked out from the model; a destructive or irreversible call needs a
//!    `reason` (`bad-args`, `/reason`); a change made for another model than there is now is
//!    refused (`model-changed`, PR 6.7), and a call asked to stop does not begin;
//! 5. the effect gates (`gate-blocked`; a confirmation is asked of the terminal), then
//!    the gates of the checks for an operation in their table (`checks-blocked`);
//! 6. the work: a read journals its line, a change runs as a transaction (`op-failed`,
//!    `rolled-back`; a model that would not open again is `rolled-back` with
//!    `model-unreadable`) and, when it changes the model, takes the snapshot of the model
//!    it started from (PR 3.10, any effect); a check (`verify.all`) is a read whose
//!    findings are its own;
//! 7. the reply. A panic anywhere is `internal`: no line, the model unchanged.
//!
//! A dry run takes the same path on a copy: no line, no snapshot, no file; a refusal of a
//! dry run is not journaled either.
//!
//! A change that asks a live model asks it before step 2 (PR 3.11, [`ask_ahead`]): the
//! model of the project is read under the shared lock and let go, the operation runs as a
//! dry run on a copy, and the answers it got go with the call, which then takes the
//! project and is served those answers. So no client waits for the project while the
//! model thinks; only what changed meanwhile is asked again, under the lock. The answers
//! are paid for, so none is lost (PR 4.7): they are held on the disk until the call is over
//! ([`sikkatu_llm::Held`]), and one the call did not take stays on record without a line.
//!
//! The call leaves its events in the trace of its session (PR 4.7, [`crate::trace`]) when
//! the environment names one: its beginning and its end, the requests to the model, the
//! times of the checks and what a gate stopped.
//!
//! A broken project (its `project.json` does not read as a model, is gone, or the
//! journal cannot be brought back to it) still answers the operations of
//! [`WITHOUT_MODEL`] (PR 3.10): `project.status` says what is wrong and which snapshots
//! there are, `ops.log`, `ops.verify` and `ops.replay` read the journal,
//! `project.delete` removes the directory and `project.restore` makes a snapshot the
//! project, keeping the file that did not read as `project.json.broken`. Only the
//! restore writes a line; the others are not journaled, since the model they would
//! name is not known.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use sikkatu_llm::Lent;
use sikkatu_model::{validate, Issue, Project, Sha256Hex, Timestamp, Uuid};
use sikkatu_verify::{blocking, rules_of, Input, Suite};

use crate::call::{Call, CallCode, CallError, LlmMode, Reply, ReplyStats};
use crate::gates::{Decision, Policy};
use crate::journal::{Actor, Channel, Effect, Line};
use crate::llm::{has_settings, resolve_mode, stopped, ModelCalls, Progress};
use crate::lock::LockMode;
use crate::ops::{new_project, project_entries};
use crate::registry::{Kind, LlmUse, OpCtx, OpDef, Registry};
use crate::store::{is_broken, Done, Invocation, Opened, Replay, Store, Work};
use crate::trace::{ms, Event, GateKind, Tracer, Verdict, CLI_SESSION};
use crate::util::{failpoint, utc_now};

/// The longest name of a directory, in bytes.
const NAME_MAX: usize = 255;

/// The longest `reason`, in characters.
pub const REASON_MAX: usize = 300;

/// The terminal of the person who made the call: the only thing that can confirm a call
/// the gates hold for confirmation. Text from the language model never stands for it.
pub trait Terminal {
    /// Asks the person to confirm `op` with `effect` on `project`; true when confirmed.
    fn confirm(&self, op: &str, effect: Effect, project: &Path) -> bool;
}

/// What the interface knows about the call besides the call itself.
pub struct Env<'a> {
    /// Decided by the interface from its environment, never by the call.
    pub actor: Actor,
    pub channel: Channel,
    /// HTTP and MCP: the directory of projects; `project` is then one name inside it.
    /// CLI: none, and `project` is a path.
    pub projects_dir: Option<PathBuf>,
    /// The terminal that can confirm; none for a pipe, a script or a server.
    pub terminal: Option<&'a dyn Terminal>,
    /// The model mode given at launch (`--llm`).
    pub llm: Option<LlmMode>,
    /// The language model the caller has and lends for the call (PR 6.9): it answers where
    /// neither the call nor the launch nor the project says anything of a model.
    pub lent: Option<Lent>,
    /// Where a call that asks the model much says how far it is (PR 6.9).
    pub progress: Option<Arc<Progress>>,
    /// The session whose trace takes the events of the calls (`trace/<session>.jsonl`,
    /// PR 4.7); no trace without one.
    pub trace: Option<String>,
    /// Set while a call runs, it asks the call to stop (PR 6.7). A call that has not begun
    /// its work does not begin, an operation that asks the model asks nothing more, and one
    /// that works long by itself looks at [`OpCtx::stopped`]: it is refused then with the
    /// reason `stopped`, the model as it was. What is done by then is done.
    pub stop: Option<Arc<AtomicBool>>,
    /// suanPan of this machine for the second calculation of a house (PR 4.5), which the
    /// interface has looked for ([`crate::second::installed`]); a project may name its own in
    /// `inputs/local/tools.json`.
    pub suanpan: Option<PathBuf>,
    /// The file with the link of this machine to SikkatuCAD (PR 6.10), whether it is there or
    /// not ([`crate::exchange::home_link`]); a project may have its own in
    /// `inputs/local/tools.json`.
    pub cad: Option<PathBuf>,
    /// The time of a call.
    pub clock: fn() -> Timestamp,
    /// The `meta.uuid` of a new project.
    pub uuid: fn() -> Result<Uuid, String>,
}

impl<'a> Env<'a> {
    /// The environment of `actor` on `channel`: no terminal, the clock of the machine
    /// and random project ids.
    pub fn new(actor: Actor, channel: Channel) -> Env<'a> {
        Env {
            actor,
            channel,
            projects_dir: None,
            terminal: None,
            llm: None,
            lent: None,
            progress: None,
            trace: None,
            stop: None,
            suanpan: None,
            cad: None,
            clock: utc_now,
            uuid: random_uuid,
        }
    }
}

/// Who makes a call from the command line: `user` only when both stdin and stdout are a
/// terminal and the call was not lowered to `agent` by `--as-agent` or
/// `SIKKATU_AS_AGENT=1`. Nothing raises a call to `user`: a script, `cron`, `ssh`
/// without a terminal and a child process of another program are the agent.
pub fn cli_actor(
    stdin_tty: bool,
    stdout_tty: bool,
    as_agent_flag: bool,
    as_agent_var: Option<&str>,
) -> Actor {
    if stdin_tty && stdout_tty && !as_agent_flag && as_agent_var != Some("1") {
        Actor::User
    } else {
        Actor::Agent
    }
}

impl Env<'_> {
    /// The environment of the command line: the actor from the terminals of this process,
    /// `--as-agent` and `SIKKATU_AS_AGENT`; its calls are traced as the session
    /// [`CLI_SESSION`]; suanPan and the link to SikkatuCAD are those in the home of the user.
    pub fn cli(as_agent_flag: bool) -> Env<'static> {
        use std::io::IsTerminal;
        let var = std::env::var("SIKKATU_AS_AGENT").ok();
        let actor = cli_actor(
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
            as_agent_flag,
            var.as_deref(),
        );
        let mut env = Env::new(actor, Channel::Cli);
        env.trace = Some(CLI_SESSION.to_string());
        env.suanpan = crate::second::installed();
        env.cad = crate::exchange::home_link();
        env
    }
}

/// A version 4 UUID from `/dev/urandom`.
pub fn random_uuid() -> Result<Uuid, String> {
    let mut b = [0u8; 16];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|e| e.to_string())?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let text = format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    );
    Uuid::parse(&text).map_err(|e| e.to_string())
}

/// Repeats a journal line through the registry: the operation runs again with the
/// arguments, the number and the time the line keeps.
pub struct RegistryReplay<'r> {
    pub registry: &'r Registry,
    pub root: PathBuf,
}

impl Replay for RegistryReplay<'_> {
    fn replay(&self, line: &Line, model: &mut Project) -> Result<(), String> {
        let op = self
            .registry
            .get(&line.op)
            .ok_or_else(|| format!("{} is not in the registry", line.op))?;
        let Kind::Write(f) = op.kind else {
            return Err(format!("{} does not change the model", line.op));
        };
        // The model answers again from the records of its keys, never from the network.
        let calls = ModelCalls::for_replay(&line.llm, &self.root, line.seq);
        let ctx = OpCtx {
            root: &self.root,
            seq: line.seq,
            ts: line.ts.clone(),
            dry_run: false,
            replay: true,
            llm: &calls,
            trace: None,
            suanpan: None,
            cad: None,
        };
        f(model, &line.args, &ctx)
            .map(|_| ())
            .map_err(|e| e.message)
    }
}

/// A call that went through, before it becomes a reply.
struct Success {
    seq: Option<u64>,
    effect: Effect,
    value: Value,
    issues: Option<Vec<Issue>>,
    stats: Option<ReplyStats>,
    model_hash: Option<Sha256Hex>,
}

impl Success {
    fn of(done: Done, effect: Effect) -> Success {
        let stats = ReplyStats::of(done.elements, &done.issues);
        Success {
            seq: done.seq,
            effect,
            value: done.value,
            issues: Some(done.issues),
            stats: Some(stats),
            model_hash: Some(done.after),
        }
    }
}

/// Runs a call through the operations of Sikkatu.
pub fn dispatch(call: &Call, env: &Env) -> Reply {
    dispatch_with(Registry::standard(), call, env)
}

/// Runs a call through `registry` (tests add probe operations to the standard ones).
pub fn dispatch_with(registry: &Registry, call: &Call, env: &Env) -> Reply {
    let start = Instant::now();
    let trace = tracer(registry, call, env);
    if let Some(t) = &trace {
        t.note(Event::Start {
            op: call.op.clone(),
            actor: env.actor,
        });
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        run(registry, call, env, trace.as_ref())
    }));
    let outcome = outcome.unwrap_or_else(|_| {
        Err(CallError::new(
            CallCode::Internal,
            &[("reason", "panic".to_string())],
        ))
    });
    let reply = match outcome {
        Ok(s) => Reply {
            ok: true,
            op: call.op.clone(),
            seq: s.seq,
            dry_run: call.dry_run.then_some(true),
            effect: Some(s.effect),
            result: Some(s.value),
            issues: s.issues,
            stats: s.stats,
            model_hash: s.model_hash,
            error: None,
            timing_ms: Some(start.elapsed().as_millis() as u64),
        },
        Err(e) => {
            let mut r = Reply::failure(&call.op, e);
            r.dry_run = call.dry_run.then_some(true);
            r
        }
    };
    if let Some(t) = &trace {
        t.note(Event::Op {
            op: call.op.clone(),
            seq: reply.seq,
            actor: env.actor,
            result: reply
                .error
                .as_ref()
                .map_or("ok", |e| e.code.as_str())
                .to_string(),
            ms: ms(start.elapsed()),
            llm_ms: ms(t.waited()),
        });
    }
    reply
}

/// The trace that takes the events of `call` (PR 4.7): none when the environment names no
/// session, on a dry run (it writes no file) and for a call without a project.
fn tracer(registry: &Registry, call: &Call, env: &Env) -> Option<Arc<Tracer>> {
    let session = env.trace.as_deref()?;
    let op = registry.get(&call.op)?;
    if call.dry_run || matches!(op.kind, Kind::Catalog | Kind::List) {
        return None;
    }
    let root = project_root(call, env).ok()?;
    Tracer::new(&root, session, env.clock).map(Arc::new)
}

fn bad_request(reason: &str) -> CallError {
    CallError::with_reason(CallCode::BadRequest, reason, &[])
}

fn gate_blocked(op: &OpDef, effect: Effect, reason: &str) -> CallError {
    let name = serde_json::to_value(effect).expect("an effect");
    CallError::with_reason(
        CallCode::GateBlocked,
        reason,
        &[
            ("op", op.name.to_string()),
            ("effect", name.as_str().unwrap_or("").to_string()),
        ],
    )
    .data("effect", name)
}

/// The project directory of a call: a path for the CLI; one plain name inside the
/// directory of projects for HTTP and MCP ([`project_dir`]).
fn project_root(call: &Call, env: &Env) -> Result<PathBuf, CallError> {
    let given = call
        .project
        .as_deref()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| bad_request("project-required"))?;
    match &env.projects_dir {
        None => Ok(PathBuf::from(given)),
        Some(dir) => project_dir(dir, given),
    }
}

/// The directory of the project `name` inside `projects` for a caller who may give no path
/// (HTTP and MCP): one name, with no separator of any system and no dot before it, where
/// the server keeps its own ([`crate::staging`]).
pub fn project_dir(projects: &Path, name: &str) -> Result<PathBuf, CallError> {
    let plain = !name.is_empty()
        && name.len() <= NAME_MAX
        && !name.starts_with('.')
        && !name.contains(['/', '\\'])
        && !name.contains(char::is_control)
        && name.trim() == name;
    if plain {
        Ok(projects.join(name))
    } else {
        Err(bad_request("project-name-invalid"))
    }
}

/// A destructive or irreversible call needs its `reason`; no reason is longer than
/// [`REASON_MAX`] characters.
fn check_reason(op: &OpDef, call: &Call, effect: Effect) -> Result<(), CallError> {
    let reason = call.reason.as_deref().unwrap_or("");
    let path = ("path", "/reason".to_string());
    let err = |key| {
        CallError::with_reason(
            CallCode::BadArgs,
            key,
            &[("op", op.name.to_string()), path.clone()],
        )
        .data("path", Value::from("/reason"))
    };
    if reason.chars().count() > REASON_MAX {
        return Err(err("reason-too-long"));
    }
    if reason.trim().is_empty() && matches!(effect, Effect::Destructive | Effect::Irreversible) {
        return Err(err("reason-required"));
    }
    Ok(())
}

/// `model-changed` when the caller has another model in mind than `model` (`model_hash` of
/// the call, PR 6.7) and the call would change it.
fn same_model(call: &Call, effect: Effect, model: &Project) -> Result<(), CallError> {
    let Some(seen) = call.model_hash.as_ref().filter(|_| effect != Effect::Read) else {
        return Ok(());
    };
    let now = model
        .model_hash()
        .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
    if *seen == now {
        return Ok(());
    }
    Err(CallError::new(CallCode::ModelChanged, &[]).data("model_hash", Value::from(now.as_str())))
}

/// The effect gates for one call; `Ok` lets it through. What they stop or ask goes to
/// `trace`.
fn pass_gates(
    op: &OpDef,
    effect: Effect,
    policy: &Policy,
    env: &Env,
    root: &Path,
    dry_run: bool,
    trace: Option<&Arc<Tracer>>,
) -> Result<(), CallError> {
    let note = |verdict: Verdict, reason: &str| {
        if let Some(t) = trace {
            t.note(Event::Gate {
                op: op.name.to_string(),
                gate: GateKind::Effect,
                verdict,
                reason: reason.to_string(),
                codes: Vec::new(),
            });
        }
    };
    let stop = |verdict: Verdict, reason: &str| {
        note(verdict, reason);
        Err(gate_blocked(op, effect, reason))
    };
    match policy.decide(env.actor, effect, op.agent) {
        (Decision::Allow, _) => Ok(()),
        (Decision::Block, reason) => stop(Verdict::Blocked, reason),
        (Decision::Confirm, _) => match env.terminal {
            None => stop(Verdict::Blocked, "confirm-no-terminal"),
            // A dry run changes nothing, so it does not ask; it goes as far as a real
            // call would with a terminal.
            Some(_) if dry_run => Ok(()),
            Some(t) if t.confirm(op.name, effect, root) => {
                note(Verdict::Confirmed, "");
                Ok(())
            }
            Some(_) => stop(Verdict::Declined, "confirm-declined"),
        },
    }
}

fn run(
    registry: &Registry,
    call: &Call,
    env: &Env,
    trace: Option<&Arc<Tracer>>,
) -> Result<Success, CallError> {
    let op = registry
        .get(&call.op)
        .ok_or_else(|| CallError::new(CallCode::UnknownOp, &[("op", call.op.clone())]))?;
    if !call.args.is_object() {
        return Err(bad_request("args-not-object"));
    }
    if call.llm.is_some() && matches!(env.channel, Channel::Http | Channel::Mcp) {
        return Err(bad_request("llm-not-accepted"));
    }
    if let Some(s) = &call.llm {
        LlmMode::parse(s).ok_or_else(|| bad_request("llm-invalid"))?;
    }
    let ts = (env.clock)();
    match op.kind {
        Kind::Catalog => {
            (op.args)(&call.args).map_err(|e| e.into_call_error(op.name))?;
            check_reason(op, call, Effect::Read)?;
            Ok(Success {
                seq: None,
                effect: Effect::Read,
                value: registry.catalog(),
                issues: None,
                stats: None,
                model_hash: None,
            })
        }
        Kind::List => {
            let args = (op.args)(&call.args).map_err(|e| e.into_call_error(op.name))?;
            check_reason(op, call, Effect::Read)?;
            let dir = crate::status::list_dir(&args, env.projects_dir.as_deref())?;
            Ok(Success {
                seq: None,
                effect: Effect::Read,
                value: crate::status::list_projects(&dir)?,
                issues: None,
                stats: None,
                model_hash: None,
            })
        }
        Kind::Create => create(op, call, env, ts, trace),
        Kind::Read(_) | Kind::Check(_) | Kind::Write(_) | Kind::Delete => {
            on_project(registry, op, call, env, ts, trace)
        }
    }
}

/// The gates of the checks: an operation with a row in the gate table does not start
/// while the model has a finding of that row (`checks-blocked`, the findings in
/// `error.issues`). The times of the checks and what stopped the call go to `trace`.
fn pass_checks(op: &OpDef, model: &Project, trace: Option<&Arc<Tracer>>) -> Result<(), CallError> {
    if sikkatu_verify::gate(op.name).is_none() {
        return Ok(());
    }
    let rules = rules_of(model).map_err(|e| crate::ops::rules_error(op.name, model, e))?;
    let run = Suite::standard().run(Input::Model(model), rules, None);
    let issues = blocking(op.name, &run);
    if let Some(t) = trace {
        t.checks(op.name, &run);
    }
    if issues.is_empty() {
        return Ok(());
    }
    if let Some(t) = trace {
        let mut codes: Vec<String> = issues.iter().map(|i| i.code.to_string()).collect();
        codes.sort_unstable();
        codes.dedup();
        t.note(Event::Gate {
            op: op.name.to_string(),
            gate: GateKind::Checks,
            verdict: Verdict::Blocked,
            reason: "checks-gate".to_string(),
            codes,
        });
    }
    Err(CallError::with_reason(
        CallCode::ChecksBlocked,
        "checks-gate",
        &[("op", op.name.to_string())],
    )
    .issues(issues))
}

/// `project.new`: the directory gets `project.json`, an empty journal and `inputs/`.
/// Creating is not journaled; the journal starts empty.
fn create(
    op: &OpDef,
    call: &Call,
    env: &Env,
    ts: Timestamp,
    trace: Option<&Arc<Tracer>>,
) -> Result<Success, CallError> {
    let root = project_root(call, env)?;
    let args = (op.args)(&call.args).map_err(|e| e.into_call_error(op.name))?;
    check_reason(op, call, Effect::Additive)?;
    pass_gates(
        op,
        Effect::Additive,
        &Policy::default(),
        env,
        &root,
        call.dry_run,
        trace,
    )?;
    if crate::lock::is_project(&root) {
        return Err(CallError::with_reason(
            CallCode::BadRequest,
            "project-exists",
            &[],
        ));
    }
    let uuid = (env.uuid)().map_err(|e| CallError::new(CallCode::Internal, &[("reason", e)]))?;
    let (project, value) = new_project(&args, uuid, ts)?;
    if failpoint("op-panic") {
        panic!("failpoint op-panic");
    }
    if !call.dry_run {
        fs::create_dir_all(&root)
            .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
        let _held = crate::lock::lock_new_project(&root)?;
        Store::create(&root, &project)?;
    }
    let issues = validate(&project);
    let hash = project
        .model_hash()
        .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
    Ok(Success {
        seq: None,
        effect: Effect::Additive,
        value,
        stats: Some(ReplyStats::of(project.element_count() as u64, &issues)),
        issues: Some(issues),
        model_hash: Some(hash),
    })
}

/// Runs `f` with the texts in the language of the project `m` (PR 3.17).
fn in_lang_of<R>(m: &Project, f: impl FnOnce() -> R) -> R {
    crate::lang::with(crate::lang::of_project(m), f)
}

/// An operation on an existing project.
fn on_project(
    registry: &Registry,
    op: &OpDef,
    call: &Call,
    env: &Env,
    ts: Timestamp,
    trace: Option<&Arc<Tracer>>,
) -> Result<Success, CallError> {
    let root = project_root(call, env)?;
    let calls = model_calls(op, call, env, &root)?
        .traced(trace)
        .stopping(env.stop.clone());
    let reading = op.effect.possible() == [Effect::Read];
    let mode = if reading || call.dry_run {
        LockMode::Shared
    } else {
        LockMode::Exclusive
    };
    let replay = RegistryReplay {
        registry,
        root: root.clone(),
    };
    let store = Store::new(&root, &replay);
    let calls = if mode == LockMode::Exclusive && *calls.mode() == LlmMode::Live {
        ask_ahead(op, call, env, &store, calls, &ts)
    } else {
        calls
    };
    let opened = match store.open(mode, &ts, !call.dry_run) {
        Ok(o) => o,
        Err(e) if is_broken(&e) && WITHOUT_MODEL.contains(&op.name) => {
            return without_model(op, call, env, &store, e, ts, trace);
        }
        Err(e) => return Err(e),
    };

    // The texts of the call are in the language of the project from here on (PR 3.17).
    let _lang = crate::lang::Scope::enter(crate::lang::of_project(&opened.model));
    // From here on a refusal is journaled, unless this is a dry run.
    let mut inv = Invocation {
        op: op.name.to_string(),
        args: call.args.clone(),
        actor: env.actor,
        channel: env.channel,
        effect: op.effect.strictest(),
        ts: ts.clone(),
        reason: call.reason.clone(),
        llm: Vec::new(),
    };
    let refuse = |opened: Opened, inv: &Invocation, e: CallError| -> CallError {
        if call.dry_run {
            e
        } else {
            opened.refuse(inv, e)
        }
    };
    let args = match (op.args)(&call.args) {
        Ok(a) => a,
        Err(e) => return Err(refuse(opened, &inv, e.into_call_error(op.name))),
    };
    inv.args = args.clone();
    inv.effect = op.effect.of(&opened.model, &args);
    if let Err(e) = check_reason(op, call, inv.effect) {
        return Err(refuse(opened, &inv, e));
    }
    if let Err(e) = same_model(call, inv.effect, &opened.model) {
        return Err(refuse(opened, &inv, e));
    }
    if calls.stopped() {
        return Err(refuse(opened, &inv, stopped(op.name)));
    }
    let policy = match Policy::load(&root) {
        Ok(p) => p,
        Err(detail) => {
            let e = gate_blocked(op, inv.effect, "gates-json-invalid")
                .data("detail", Value::from(detail));
            return Err(refuse(opened, &inv, e));
        }
    };
    if let Err(e) = pass_gates(op, inv.effect, &policy, env, &root, call.dry_run, trace) {
        return Err(refuse(opened, &inv, e));
    }
    if let Err(e) = pass_checks(op, &opened.model, trace) {
        return Err(refuse(opened, &inv, e));
    }
    // A file the arguments name becomes a blob, and the line names the blob.
    let args = match op.prepare {
        Some(prepare) if !call.dry_run => match prepare(&args, &root) {
            Ok(a) => a,
            Err(e) => return Err(refuse(opened, &inv, e)),
        },
        _ => args,
    };
    inv.args = args.clone();

    let ctx = |seq: u64, ts: &Timestamp| OpCtx {
        root: &root,
        seq,
        ts: ts.clone(),
        dry_run: call.dry_run,
        replay: false,
        llm: &calls,
        trace: trace.map(Arc::as_ref),
        suanpan: env.suanpan.as_deref(),
        cad: env.cad.as_deref(),
    };
    let effect = inv.effect;
    match op.kind {
        Kind::Read(f) => {
            let work = Work::Read(Box::new(|m, c| {
                if failpoint("op-panic") {
                    panic!("failpoint op-panic");
                }
                calls.at_line(c.seq);
                let out = in_lang_of(m, || f(m, &args, &ctx(c.seq, &c.ts)));
                c.llm.borrow_mut().extend(calls.take_keys());
                out
            }));
            let done = opened.execute(&inv, work, call.dry_run)?;
            Ok(Success::of(done, effect))
        }
        Kind::Check(f) => {
            let found = RefCell::new(None);
            let work = Work::Read(Box::new(|m, c| {
                if failpoint("op-panic") {
                    panic!("failpoint op-panic");
                }
                calls.at_line(c.seq);
                let out = in_lang_of(m, || f(m, &args, &ctx(c.seq, &c.ts)));
                c.llm.borrow_mut().extend(calls.take_keys());
                let (value, issues) = out?;
                *found.borrow_mut() = Some(issues);
                Ok(value)
            }));
            let mut done = opened.execute(&inv, work, call.dry_run)?;
            if let Some(issues) = found.into_inner() {
                done.issues = issues;
            }
            Ok(Success::of(done, effect))
        }
        Kind::Write(f) => {
            let work = Work::Write(Box::new(|m, c| {
                if failpoint("op-panic") {
                    panic!("failpoint op-panic");
                }
                calls.at_line(c.seq);
                let l = crate::lang::of_project(m);
                let out = crate::lang::with(l, || f(m, &args, &ctx(c.seq, &c.ts)));
                c.llm.borrow_mut().extend(calls.take_keys());
                out
            }));
            let done = opened.execute(&inv, work, call.dry_run)?;
            Ok(Success::of(done, effect))
        }
        Kind::Delete => {
            let root = opened.root().to_path_buf();
            let held = RefCell::new(Some(opened));
            let refuse = |e: CallError| match held.borrow_mut().take() {
                Some(o) if !call.dry_run => o.refuse(&inv, e),
                _ => e,
            };
            let out = delete(&root, &inv, call.dry_run, refuse);
            drop(held);
            out
        }
        Kind::Catalog | Kind::List | Kind::Create => {
            unreachable!("not an operation on a project")
        }
    }
}

/// Asks the model ahead for a change of `call` that asks a live model (PR 3.11): the
/// model of the project is read under the shared lock, which is let go at once; the
/// operation runs on a copy as a dry run with a live client that writes nothing; the
/// answers it got go with `calls`, and when the profile could not be reached the call
/// does not try again while it holds the project. Nothing is asked when the call would
/// not run: its arguments, its reason, the model the caller has in mind, the effect gates
/// without a confirmation and the gates of the checks must let it through. Whatever goes
/// wrong here, the call goes on as before and says it itself.
fn ask_ahead(
    op: &OpDef,
    call: &Call,
    env: &Env,
    store: &Store,
    calls: ModelCalls,
    ts: &Timestamp,
) -> ModelCalls {
    if calls.ready().is_err() {
        return calls;
    }
    let Kind::Write(f) = op.kind else {
        return calls;
    };
    let (mut model, seq) = match store.open(LockMode::Shared, ts, false) {
        Ok(opened) => (opened.model.clone(), opened.next_seq()),
        Err(_) => return calls,
    };
    let Ok(args) = (op.args)(&call.args) else {
        return calls;
    };
    let effect = op.effect.of(&model, &args);
    let runs = check_reason(op, call, effect).is_ok()
        && same_model(call, effect, &model).is_ok()
        && Policy::load(&store.root)
            .is_ok_and(|p| p.decide(env.actor, effect, op.agent).0 == Decision::Allow)
        && pass_checks(op, &model, None).is_ok();
    if !runs {
        return calls;
    }
    let ahead = calls.asking_ahead();
    let ctx = OpCtx {
        root: &store.root,
        seq,
        ts: ts.clone(),
        dry_run: true,
        replay: false,
        llm: &ahead,
        // Of this rehearsal only the requests to the model are noted.
        trace: None,
        suanpan: None,
        cad: None,
    };
    let _ = f(&mut model, &args, &ctx);
    calls.after(&ahead)
}

/// The operations a broken project still answers.
pub const WITHOUT_MODEL: [&str; 6] = [
    "project.status",
    "project.restore",
    "project.delete",
    "ops.log",
    "ops.verify",
    "ops.replay",
];

/// An operation of [`WITHOUT_MODEL`] on a broken project; `broken` is why
/// [`Store::open`] refused it.
fn without_model(
    op: &OpDef,
    call: &Call,
    env: &Env,
    store: &Store,
    broken: CallError,
    ts: Timestamp,
    trace: Option<&Arc<Tracer>>,
) -> Result<Success, CallError> {
    let root = store.root.clone();
    let args = (op.args)(&call.args).map_err(|e| e.into_call_error(op.name))?;
    let effect = op.effect.strictest();
    check_reason(op, call, effect)?;
    let policy = Policy::load(&root).map_err(|d| {
        gate_blocked(op, effect, "gates-json-invalid").data("detail", Value::from(d))
    })?;
    pass_gates(op, effect, &policy, env, &root, call.dry_run, trace)?;
    let mode = if effect == Effect::Read || call.dry_run {
        LockMode::Shared
    } else {
        LockMode::Exclusive
    };
    let held = store.open_broken(mode)?;
    let snapshots = crate::store::snapshot_numbers(&root.join("snapshots"))?;
    let unread = |value: Value| Success {
        seq: None,
        effect,
        value,
        issues: Some(broken.issues.clone()),
        stats: None,
        model_hash: None,
    };
    match op.name {
        "project.status" => Ok(unread(json!({
            "stage": "broken",
            "broken": {
                "code": broken.code.as_str(),
                "reason": broken.data.get("reason"),
                "message": broken.message,
            },
            "snapshots": snapshots,
            "last_seq": held.last.as_ref().map(|l| l.seq),
        }))),
        "project.delete" => {
            let inv = invocation(op, call, env, &args, effect, &ts);
            delete(held.root(), &inv, call.dry_run, |e| e)
        }
        "project.restore" => {
            let seq = args["seq"].as_u64().unwrap_or(0);
            let snap = crate::ops::read_snapshot(&root, seq)?;
            let mut done = json!({"restored": seq, "snapshot": null,
                                  "kept": crate::store::BROKEN_FILE});
            if call.dry_run {
                let mut s = unread(done);
                s.model_hash = Some(snap.model_hash().map_err(|e| {
                    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
                })?);
                return Ok(s);
            }
            let inv = invocation(op, call, env, &args, effect, &ts);
            let kept = root.join("project.json").exists();
            if !kept {
                done["kept"] = Value::Null;
            }
            let line = held.restore(&inv, snap)?;
            Ok(Success {
                seq: Some(line.seq),
                effect,
                value: done,
                issues: None,
                stats: None,
                model_hash: Some(line.after),
            })
        }
        _ => {
            // The journal is read as it is; the identity of the project for `ops.replay`
            // comes from its newest snapshot that reads.
            let stand_in = snapshots
                .iter()
                .rev()
                .find_map(|s| crate::ops::read_snapshot(&root, *s).ok())
                .unwrap_or_else(|| {
                    Project::new(
                        Uuid::parse("00000000-0000-4000-8000-000000000000").expect("a uuid"),
                        sikkatu_model::Title::parse("").expect("a title"),
                        ts.clone(),
                    )
                });
            let Kind::Read(f) = op.kind else {
                unreachable!("ops.log, ops.verify and ops.replay read");
            };
            let calls = ModelCalls::off();
            let ctx = OpCtx {
                root: &root,
                seq: held.last.as_ref().map_or(1, |l| l.seq + 1),
                ts: ts.clone(),
                dry_run: true,
                replay: false,
                llm: &calls,
                trace: trace.map(Arc::as_ref),
                suanpan: None,
                cad: None,
            };
            Ok(unread(f(&stand_in, &args, &ctx)?))
        }
    }
}

/// The line of a call of `op` as the journal would record it.
fn invocation(
    op: &OpDef,
    call: &Call,
    env: &Env,
    args: &Value,
    effect: Effect,
    ts: &Timestamp,
) -> Invocation {
    Invocation {
        op: op.name.to_string(),
        args: args.clone(),
        actor: env.actor,
        channel: env.channel,
        effect,
        ts: ts.clone(),
        reason: call.reason.clone(),
        llm: Vec::new(),
    }
}

/// The model of a call of `op` on the project `root`: off for an operation that does
/// not call it; otherwise the mode of the call, of the launch, of
/// `inputs/local/llm.json`, or the model the caller lends (PR 6.9), or off. A dry run cannot
/// reach a live model (`dry-run-live`), and a broken `inputs/local/llm.json` reaches no model:
/// both are said when the operation asks the model (PR 3.10), so the facts of an agent or a
/// plan that asks nothing go through. A mode that does not parse is refused at once.
fn model_calls(op: &OpDef, call: &Call, env: &Env, root: &Path) -> Result<ModelCalls, CallError> {
    if op.llm == LlmUse::None {
        return Ok(ModelCalls::off());
    }
    let given = match &call.llm {
        Some(s) => Some(LlmMode::parse(s).ok_or_else(|| bad_request("llm-invalid"))?),
        None => env.llm.clone(),
    };
    // A dry run is over at once: it troubles nobody for his model.
    let silent = given.is_none() && !has_settings(root) && !call.dry_run;
    let lent = env.lent.as_ref().filter(|_| silent);
    let mode = match lent {
        Some(_) => Ok(LlmMode::Live),
        None => resolve_mode(given.as_ref(), root),
    };
    let calls = match mode {
        Ok(LlmMode::Live) if call.dry_run => {
            ModelCalls::refusing(LlmMode::Live, root, env.clock, bad_request("dry-run-live"))
        }
        Ok(mode) => ModelCalls::new(mode, root, env.clock),
        Err(e) => ModelCalls::refusing(LlmMode::Live, root, env.clock, e),
    };
    Ok(calls
        .lending(lent)
        .telling(env.progress.as_ref())
        .keeping(!call.dry_run))
}

/// `project.delete`: removes the project directory, journal included, while holding its
/// lock. A directory holding anything that is not the project's is refused
/// (`op-failed`): the files of the user are not removed by an operation.
/// `refuse` journals a refusal where the project can take a line.
fn delete(
    root: &Path,
    inv: &Invocation,
    dry_run: bool,
    refuse: impl FnOnce(CallError) -> CallError,
) -> Result<Success, CallError> {
    let root = root.to_path_buf();
    let (ours, foreign) = project_entries(&root)?;
    if !foreign.is_empty() {
        let e = crate::ops::op_failed(
            &inv.op,
            "delete-foreign-files",
            &[("entries", foreign.join(sikkatu_model::lang::list_sep()))],
        )
        .data("entries", json!(foreign));
        return Err(refuse(e));
    }
    if failpoint("op-panic") {
        panic!("failpoint op-panic");
    }
    if !dry_run {
        fs::remove_dir_all(&root)
            .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))?;
    }
    Ok(Success {
        seq: None,
        effect: Effect::Irreversible,
        value: json!({"removed": root.display().to_string(), "entries": ours}),
        issues: None,
        stats: None,
        model_hash: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_uuids_are_version_4_and_differ() {
        let a = random_uuid().unwrap();
        let b = random_uuid().unwrap();
        assert_ne!(a, b);
        let s = a.as_str();
        assert_eq!(&s[14..15], "4");
        assert!("89ab".contains(&s[19..20]), "{s}");
    }

    #[test]
    fn the_command_line_actor_comes_from_the_terminals() {
        use Actor::*;
        assert_eq!(cli_actor(true, true, false, None), User);
        for var in [None, Some("0"), Some(""), Some("1"), Some("user")] {
            for flag in [false, true] {
                // Without both terminals nothing makes the call a user's.
                assert_eq!(cli_actor(false, true, flag, var), Agent);
                assert_eq!(cli_actor(true, false, flag, var), Agent);
                assert_eq!(cli_actor(false, false, flag, var), Agent);
            }
        }
        assert_eq!(cli_actor(true, true, true, None), Agent);
        assert_eq!(cli_actor(true, true, false, Some("1")), Agent);
        assert_eq!(cli_actor(true, true, false, Some("0")), User);
        // The tests run without a terminal on stdout.
        assert_eq!(Env::cli(true).actor, Agent);
    }

    #[test]
    fn project_names_over_http_are_plain_names() {
        let mut env = Env::new(Actor::Agent, Channel::Http);
        env.projects_dir = Some(PathBuf::from("/srv/projects"));
        let mut c = Call::new("model.summary");
        let long = "a".repeat(NAME_MAX + 1);
        for bad in [
            "../x", "/etc", "a/b", "a/", "..", ".", "a\\b", ".staging", " a", "a\n", "a\0b", &long,
        ] {
            c.project = Some(bad.into());
            let e = project_root(&c, &env).unwrap_err();
            assert_eq!(e.data["reason"], "project-name-invalid", "{bad}");
        }
        // "A house", in Cyrillic.
        for good in ["house", "\u{414}\u{43e}\u{43c} 2", "a..b"] {
            c.project = Some(good.into());
            assert_eq!(
                project_root(&c, &env).unwrap(),
                Path::new("/srv/projects").join(good)
            );
        }
        c.project = None;
        assert_eq!(
            project_root(&c, &env).unwrap_err().data["reason"],
            "project-required"
        );
    }
}
