// SPDX-License-Identifier: AGPL-3.0-or-later
//! A project directory and the way every call goes through it.
//!
//! [`Store::run`] takes the project lock (shared for reading, exclusive otherwise),
//! brings the directory to a consistent state, runs the work and journals the call,
//! refusals included. A change is a transaction (HarnessBIM `agents/transaction.py`
//! 35-123):
//!
//! 1. a copy of the model and its `model_hash`;
//! 2. the work on the copy;
//! 3. the checks;
//! 4. an `error` the model did not have before rolls back: the model stays, the
//!    journal gets a `rolled-back` line with the counts of the findings of the copy
//!    (errors already there, say after a hand edit, do not block a change that adds
//!    none); so does a copy that, written out, would not read back as a model
//!    (`model-unreadable`, PR 3.10): `project.json` never holds what cannot be opened;
//! 5. otherwise commit: the model as it was goes to `snapshots/<seq>.json`, then the
//!    mark [`COMMIT_MARK`] with the number of the line, the journal line (`sync_data`),
//!    `project.json` through a temporary file (`sync_all`, rename, `sync_all` of the
//!    directory), and the mark is taken away.
//!
//! `meta.updated_at` moves to the time of the call only on a line that changed the
//! model. Only such a line takes a snapshot, of any effect, and not when the model is
//! the same as the newest snapshot; the last [`SNAPSHOTS_KEPT`] are kept (PR 3.10: a
//! refused or rolled-back call takes none, so failures do not push good states out).
//!
//! Opening a directory repairs what a crash can leave:
//! * a torn last journal line goes to `ops.jsonl.torn`;
//! * a model equal to `before` of the last line while the mark names that line (a
//!   crash between the two writes of a commit): the line is repeated through
//!   [`Replay`], and when the result is the line's `after` the file is written;
//!   otherwise the project does not open (`project-out-of-sync` with `data.seq`);
//! * a model equal to neither, or equal to `before` without the mark (a hand edit, a
//!   snapshot copied back by hand, or a project that has elements but no journal):
//!   before the next call the line `project.external_edit` is written (actor
//!   `external`, channel `file`); it gives every element without `origin` its number
//!   and the rule `external`.
//!
//! A `project.json` that does not read as a model, or one the journal cannot be
//! brought back to, is a broken project: [`Store::open_broken`] holds it for the few
//! operations that work without the model (`dispatch`).
//!
//! [`Store::open`] does the locking and the repairs and hands back an [`Opened`]
//! project: `dispatch` validates the arguments, works out the effect from the model and
//! asks the gates on it, then either refuses ([`Opened::refuse`], a journal line with the
//! code) or runs the work ([`Opened::execute`]). A dry run takes the same path on a copy:
//! no journal line, no snapshot, no file written. [`Store::run`] is open and execute in
//! one step, for work given as a closure; recovery repeats a line through [`Replay`].

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use sikkatu_model::{
    content_hash, delta, from_json_str, validate, Issue, Origin, Project, SchemaVersion, Severity,
    Sha256Hex, Timestamp, Title, Uuid, SCHEMA_VERSION,
};

use crate::call::{CallCode, CallError};
use crate::journal::{zero_hash, Actor, Channel, Counts, Effect, Journal, Line, Stats};
use crate::lock::{lock_project, Held, LockMode};
use crate::util::write_durable;

/// How many snapshots are kept.
pub const SNAPSHOTS_KEPT: usize = 20;

/// The name of the line that records a hand edit.
pub const EXTERNAL_EDIT: &str = "project.external_edit";

/// The file that says a commit is under way: the number of its journal line. A crash
/// between the line and `project.json` leaves it behind; a hand copy of an older model
/// does not, so the two are told apart.
pub const COMMIT_MARK: &str = ".commit";

/// Where `project.restore` keeps a `project.json` that did not read as a model.
pub const BROKEN_FILE: &str = "project.json.broken";

/// A call as the journal records it: the operation with its arguments in full form, who
/// made it, how it came in, its effect and its time.
#[derive(Clone, Debug, PartialEq)]
pub struct Invocation {
    pub op: String,
    /// Arguments after the defaults of the schema are filled in.
    pub args: Value,
    pub actor: Actor,
    pub channel: Channel,
    pub effect: Effect,
    /// The time of the call; the only clock an operation sees.
    pub ts: Timestamp,
    pub reason: Option<String>,
    pub llm: Vec<String>,
}

/// What an operation knows about its own line: the number new elements take as their
/// `origin.op` and the time of the call. The operation adds the keys of the language
/// model calls it made to `llm`; the line records them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ctx {
    pub seq: u64,
    pub ts: Timestamp,
    pub llm: std::cell::RefCell<Vec<String>>,
}

impl Ctx {
    pub fn new(seq: u64, ts: Timestamp) -> Ctx {
        Ctx {
            seq,
            ts,
            llm: Default::default(),
        }
    }
}

/// `line` with the model keys of the call added.
fn with_keys(mut line: Line, ctx: &Ctx) -> Line {
    line.llm.extend(ctx.llm.borrow().iter().cloned());
    line
}

type ReadFn<'a> = Box<dyn FnOnce(&Project, &Ctx) -> Result<Value, CallError> + 'a>;
type WriteFn<'a> = Box<dyn FnOnce(&mut Project, &Ctx) -> Result<Value, CallError> + 'a>;

/// What a call does with the model.
pub enum Work<'a> {
    /// Reads the model; the call has the effect `read`.
    Read(ReadFn<'a>),
    /// Changes a copy of the model; the call has any other effect.
    Write(WriteFn<'a>),
}

/// Repeats a journal line on the model it started from.
pub trait Replay {
    fn replay(&self, line: &Line, model: &mut Project) -> Result<(), String>;
}

/// A call that went through. `seq` is its journal line; a dry run has none.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub seq: Option<u64>,
    pub value: Value,
    pub issues: Vec<Issue>,
    pub before: Sha256Hex,
    pub after: Sha256Hex,
    /// The number of elements after the call.
    pub elements: u64,
}

/// What opening a directory had to repair.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repairs {
    /// Bytes moved into `ops.jsonl.torn`.
    pub torn_bytes: u64,
    /// The journal line repeated after a crash between its two writes.
    pub replayed: Option<u64>,
}

/// A project directory.
pub struct Store<'a> {
    pub root: PathBuf,
    pub replay: &'a dyn Replay,
    /// The checks of a transaction: the model group until the gate checks arrive.
    pub checks: fn(&Project) -> Vec<Issue>,
}

/// The directory as found on disk.
enum State {
    Consistent { model: Project, last: Option<Line> },
    Torn,
    Crash { model: Project, line: Line },
    External { model: Project, last: Option<Line> },
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

fn io_error(e: io::Error) -> CallError {
    internal(e)
}

fn counts(issues: &[Issue]) -> Counts {
    let n = |s: Severity| issues.iter().filter(|i| i.severity == s).count() as u64;
    Counts {
        error: n(Severity::Error),
        warning: n(Severity::Warning),
    }
}

fn stats(p: &Project) -> Stats {
    Stats {
        elements: p.element_count() as u64,
        overlaps: 0,
    }
}

/// The errors of `after` that `before` did not have, by code and elements.
fn new_errors(before: &[Issue], after: &[Issue]) -> bool {
    let key = |i: &Issue| (i.code, i.ids.clone());
    let old: Vec<_> = before
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .map(key)
        .collect();
    after
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .any(|i| !old.contains(&key(i)))
}

fn hash(p: &Project) -> Result<Sha256Hex, CallError> {
    p.model_hash().map_err(internal)
}

fn out_of_sync(seq: u64, reason: &str) -> CallError {
    CallError::with_reason(
        CallCode::ProjectOutOfSync,
        reason,
        &[("seq", seq.to_string())],
    )
    .data("seq", Value::from(seq))
}

/// The content hash of a project with empty blocks; a project without a journal whose
/// content differs from it was filled by hand.
fn empty_content() -> Result<Sha256Hex, CallError> {
    let p = Project::new(
        Uuid::parse("00000000-0000-4000-8000-000000000000").map_err(internal)?,
        Title::parse("").map_err(internal)?,
        Timestamp::parse("2026-01-01T00:00:00Z").map_err(internal)?,
    );
    content_hash(&p).map_err(internal)
}

/// Sets `meta.updated_at` to `ts` when the model is no longer `before`. Returns whether
/// the model changed.
fn touch(model: &mut Project, before: &Sha256Hex, ts: &Timestamp) -> Result<bool, CallError> {
    if &hash(model)? == before {
        return Ok(false);
    }
    model.meta.updated_at = ts.clone();
    Ok(true)
}

/// The line of a call before the journal gives it `seq` and `prev`.
fn line_of(call: &Invocation, before: &Sha256Hex, after: &Sha256Hex, result: &str) -> Line {
    Line {
        seq: 0,
        ts: call.ts.clone(),
        op: call.op.clone(),
        args: call.args.clone(),
        actor: call.actor,
        channel: call.channel,
        effect: call.effect,
        before: before.clone(),
        after: after.clone(),
        result: result.to_string(),
        issues: Counts::default(),
        stats: Stats::default(),
        delta: Some(Vec::new()),
        llm: call.llm.clone(),
        reason: call.reason.clone(),
        prev: zero_hash(),
        hash: None,
    }
}

impl<'a> Store<'a> {
    /// A store whose checks are the model group (`sikkatu_model::validate`).
    pub fn new(root: &Path, replay: &'a dyn Replay) -> Store<'a> {
        Store {
            root: root.to_path_buf(),
            replay,
            checks: validate,
        }
    }

    fn journal(&self) -> Journal {
        Journal::new(&self.root)
    }

    fn project_path(&self) -> PathBuf {
        self.root.join("project.json")
    }

    /// Creates a project directory: `project.json` in canonical form, an empty
    /// `ops.jsonl` and `inputs/`. Creating is not journaled; a project that already has
    /// elements gets its `project.external_edit` line with the first call. A directory
    /// that already holds a project is refused (`bad-request`).
    pub fn create(root: &Path, project: &Project) -> Result<(), CallError> {
        if crate::lock::is_project(root) {
            return Err(CallError::with_reason(
                CallCode::BadRequest,
                "project-exists",
                &[],
            ));
        }
        fs::create_dir_all(root.join("inputs")).map_err(io_error)?;
        let text = project.to_canonical_json().map_err(internal)?;
        write_durable(&root.join("ops.jsonl"), b"").map_err(io_error)?;
        write_durable(&root.join("project.json"), text.as_bytes()).map_err(io_error)
    }

    /// Reads `project.json`: `project-not-found` when there is none, `project-too-new`
    /// for a newer major schema, `op-failed` with the finding for a file that does not
    /// load as a model.
    pub fn load(&self) -> Result<Project, CallError> {
        let text = match fs::read_to_string(self.project_path()) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(CallError::new(
                    CallCode::ProjectNotFound,
                    &[("project", self.root.display().to_string())],
                ))
            }
            Err(e) => return Err(io_error(e)),
        };
        let found = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v.pointer("/meta/schema_version")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .and_then(|s| SchemaVersion::parse(&s).ok());
        if let Some(found) = found {
            let known = SchemaVersion::parse(SCHEMA_VERSION).map_err(internal)?;
            if found.major() > known.major() {
                return Err(CallError::new(
                    CallCode::ProjectTooNew,
                    &[("found", found.to_string()), ("known", known.to_string())],
                ));
            }
        }
        from_json_str(&text).map_err(|issue| {
            CallError::with_reason(
                CallCode::OpFailed,
                "project-json-invalid",
                &[("op", "project.open".into())],
            )
            .issues(vec![issue])
        })
    }

    /// Looks at the journal tail and the model.
    fn inspect(&self) -> Result<State, CallError> {
        let j = self.journal();
        let tail = {
            let mut l = j.lock()?;
            j.tail(&mut l)?
        };
        if tail.torn.is_some() {
            return Ok(State::Torn);
        }
        let model = match (self.load(), &tail.last) {
            (Ok(m), _) => m,
            (Err(e), Some(last)) if e.code == CallCode::ProjectNotFound => {
                return Err(out_of_sync(last.seq, "project-json-missing"))
            }
            (Err(e), _) => return Err(e),
        };
        let h = hash(&model)?;
        Ok(match tail.last {
            Some(line) if line.after == h => State::Consistent {
                model,
                last: Some(line),
            },
            Some(line)
                if line.before == h
                    && line.before != line.after
                    && self.commit_mark() == Some(line.seq) =>
            {
                State::Crash { model, line }
            }
            Some(line) => State::External {
                model,
                last: Some(line),
            },
            None if content_hash(&model).map_err(internal)? == empty_content()? => {
                State::Consistent { model, last: None }
            }
            None => State::External { model, last: None },
        })
    }

    /// Cuts a torn tail and finishes a commit cut short by a crash; the caller holds
    /// the exclusive project lock. A hand edit is left for the next call to record.
    fn repair(&self, repairs: &mut Repairs) -> Result<(), CallError> {
        loop {
            match self.inspect()? {
                State::Torn => {
                    let j = self.journal();
                    let mut l = j.lock()?;
                    repairs.torn_bytes += j.cut_torn(&mut l)?;
                }
                State::Crash { mut model, line } => {
                    self.replay
                        .replay(&line, &mut model)
                        .map_err(|_| out_of_sync(line.seq, "replay-failed"))?;
                    touch(&mut model, &line.before, &line.ts)?;
                    if hash(&model)? != line.after {
                        return Err(out_of_sync(line.seq, "replay-mismatch"));
                    }
                    self.write_model(&model)?;
                    self.clear_commit()?;
                    repairs.replayed = Some(line.seq);
                }
                State::Consistent { .. } | State::External { .. } => return Ok(()),
            }
        }
    }

    /// Opens the directory under the exclusive lock and repairs it without writing a
    /// journal line.
    pub fn recover(&self) -> Result<Repairs, CallError> {
        let _held = lock_project(&self.root, LockMode::Exclusive)?;
        let mut r = Repairs::default();
        self.repair(&mut r)?;
        Ok(r)
    }

    /// Walks the chain of the journal: the number of lines and the last hash.
    pub fn verify(&self) -> Result<(u64, Sha256Hex), CallError> {
        self.journal().verify()
    }

    fn write_model(&self, model: &Project) -> Result<(), CallError> {
        let text = model.to_canonical_json().map_err(internal)?;
        self.write_text(&text)
    }

    fn write_text(&self, text: &str) -> Result<(), CallError> {
        write_durable(&self.project_path(), text.as_bytes()).map_err(io_error)
    }

    /// The number the commit mark names, if there is one.
    fn commit_mark(&self) -> Option<u64> {
        fs::read_to_string(self.root.join(COMMIT_MARK))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn mark_commit(&self, seq: u64) -> Result<(), CallError> {
        write_durable(&self.root.join(COMMIT_MARK), seq.to_string().as_bytes()).map_err(io_error)
    }

    fn clear_commit(&self) -> Result<(), CallError> {
        match fs::remove_file(self.root.join(COMMIT_MARK)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_error(e)),
        }
    }

    /// Copies the model (as `text`) into `snapshots/<seq>.json`, unless the newest
    /// snapshot holds the same, and drops all but the last [`SNAPSHOTS_KEPT`].
    fn snapshot(&self, text: &str, seq: u64) -> Result<(), CallError> {
        let dir = self.root.join("snapshots");
        fs::create_dir_all(&dir).map_err(io_error)?;
        let mut kept = snapshot_numbers(&dir)?;
        let newest = kept.last().map(|s| dir.join(format!("{s}.json")));
        if newest.is_some_and(|p| fs::read(p).is_ok_and(|b| b == text.as_bytes())) {
            return Ok(());
        }
        write_durable(&dir.join(format!("{seq}.json")), text.as_bytes()).map_err(io_error)?;
        if !kept.contains(&seq) {
            kept.push(seq);
            kept.sort_unstable();
        }
        let extra = kept.len().saturating_sub(SNAPSHOTS_KEPT);
        for s in &kept[..extra] {
            fs::remove_file(dir.join(format!("{s}.json"))).map_err(io_error)?;
        }
        Ok(())
    }

    /// Writes `project.external_edit` for a hand edit and the model in canonical form:
    /// elements without `origin` get the number of the line and the rule `external`.
    fn record_external_edit(
        &self,
        ts: &Timestamp,
        mut model: Project,
        last: Option<Line>,
    ) -> Result<(Project, Line), CallError> {
        let seq = last.as_ref().map_or(1, |l| l.seq + 1);
        let before = last.map_or_else(zero_hash, |l| l.after);
        adopt_external(&mut model, seq, ts);
        let after = hash(&model)?;
        let issues = (self.checks)(&model);
        let line = Line {
            seq: 0,
            ts: ts.clone(),
            op: EXTERNAL_EDIT.into(),
            args: Value::Object(Map::new()),
            actor: Actor::External,
            channel: Channel::File,
            effect: Effect::Destructive,
            before,
            after,
            result: "ok".into(),
            issues: counts(&issues),
            stats: stats(&model),
            delta: None,
            llm: Vec::new(),
            reason: None,
            prev: zero_hash(),
            hash: None,
        };
        let line = self.journal().append(line, Some(seq))?;
        self.write_model(&model)?;
        Ok((model, line))
    }

    /// Takes the project lock in `mode`, repairs what a crash left and reads the model.
    ///
    /// A hand edit is recorded with the line `project.external_edit` at `ts`; with
    /// `record` false (a dry run) nothing is written: the edit is taken into the model in
    /// memory only, and a directory that needs a repair is refused (`bad-request`).
    /// The lock is exclusive whenever something is to be written.
    pub fn open(
        &self,
        mode: LockMode,
        ts: &Timestamp,
        record: bool,
    ) -> Result<Opened<'_, 'a>, CallError> {
        let mut held = lock_project(&self.root, mode)?;
        let mut state = self.inspect()?;
        let writes = match state {
            State::Consistent { .. } => false,
            State::External { .. } => record,
            State::Torn | State::Crash { .. } => true,
        };
        if writes && !record {
            return Err(CallError::with_reason(
                CallCode::BadRequest,
                "dry-run-repair",
                &[],
            ));
        }
        if writes && held.mode == LockMode::Shared {
            // A repair or a recorded hand edit needs the directory alone: let go and
            // come back exclusive.
            drop(held);
            held = lock_project(&self.root, LockMode::Exclusive)?;
            state = self.inspect()?;
        }
        if matches!(state, State::Torn | State::Crash { .. }) {
            if !record {
                return Err(CallError::with_reason(
                    CallCode::BadRequest,
                    "dry-run-repair",
                    &[],
                ));
            }
            self.repair(&mut Repairs::default())?;
            state = self.inspect()?;
        }
        let (model, last) = match state {
            State::Consistent { model, last } => (model, last),
            State::External { model, last } if record => {
                let (model, line) = self.record_external_edit(ts, model, last)?;
                (model, Some(line))
            }
            State::External { mut model, last } => {
                adopt_external(&mut model, last.as_ref().map_or(1, |l| l.seq + 1), ts);
                (model, last)
            }
            State::Torn | State::Crash { .. } => return Err(internal("repair did not finish")),
        };
        if record && held.mode == LockMode::Exclusive {
            // No commit is under way while the project is held alone: a mark left by a
            // crash after `project.json` was written says nothing any more.
            self.clear_commit()?;
        }
        Ok(Opened {
            store: self,
            _held: held,
            model,
            last,
        })
    }

    /// Holds a broken project (one [`Store::open`] refused with `project-json-invalid`
    /// or `project-out-of-sync`) under its lock in `mode`, with the last journal line,
    /// for the operations that work without the model.
    pub fn open_broken(&self, mode: LockMode) -> Result<BrokenProject<'_, 'a>, CallError> {
        let held = lock_project(&self.root, mode)?;
        let j = self.journal();
        let tail = {
            let mut l = j.lock()?;
            j.tail(&mut l)?
        };
        Ok(BrokenProject {
            store: self,
            _held: held,
            last: tail.last,
        })
    }

    /// Runs one call: lock, repair, work, journal, commit.
    pub fn run(&self, call: &Invocation, work: Work<'_>) -> Result<Done, CallError> {
        let reading = matches!(work, Work::Read(_));
        if reading != (call.effect == Effect::Read) {
            return Err(CallError::with_reason(
                CallCode::Internal,
                "work-mismatch",
                &[],
            ));
        }
        let mode = if reading {
            LockMode::Shared
        } else {
            LockMode::Exclusive
        };
        self.open(mode, &call.ts, true)?.execute(call, work, false)
    }
}

/// The numbers of the snapshots in `dir`, in order.
pub fn snapshot_numbers(dir: &Path) -> Result<Vec<u64>, CallError> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_error(e)),
    };
    let mut kept: Vec<u64> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".json"))
                .and_then(|n| n.parse().ok())
        })
        .collect();
    kept.sort_unstable();
    Ok(kept)
}

/// Gives every element without `origin` the origin `external` of line `seq` and moves
/// `meta.updated_at`: what the line `project.external_edit` does to a hand-edited model.
fn adopt_external(model: &mut Project, seq: u64, ts: &Timestamp) {
    model.for_each_origin_mut(|o| {
        if o.is_none() {
            *o = Some(Origin::new(seq, "external"));
        }
    });
    model.meta.updated_at = ts.clone();
}

/// Whether `e`, the refusal of [`Store::open`], says the project is broken: its
/// `project.json` does not read as a model, or is missing, or the journal cannot be
/// brought back to it.
pub fn is_broken(e: &CallError) -> bool {
    e.code == CallCode::ProjectOutOfSync
        || (e.code == CallCode::OpFailed && e.data["reason"] == "project-json-invalid")
}

/// A broken project held under its lock: the last line of its journal, no model.
pub struct BrokenProject<'s, 'a> {
    store: &'s Store<'a>,
    _held: Held,
    /// The last line of the journal.
    pub last: Option<Line>,
}

impl BrokenProject<'_, '_> {
    /// The project directory.
    pub fn root(&self) -> &Path {
        &self.store.root
    }

    /// Makes `snapshot` the project: the file that did not read goes to [`BROKEN_FILE`],
    /// the line of `call` goes on from the last line of the journal (whatever was in
    /// `project.json` after it is not known, so the line has no `delta`), and the
    /// model is written. Returns the line.
    pub fn restore(&self, call: &Invocation, mut snapshot: Project) -> Result<Line, CallError> {
        let store = self.store;
        let path = store.project_path();
        if path.exists() {
            fs::rename(&path, store.root.join(BROKEN_FILE)).map_err(io_error)?;
        }
        let before = self
            .last
            .as_ref()
            .map_or_else(zero_hash, |l| l.after.clone());
        snapshot.meta.updated_at = call.ts.clone();
        let after = hash(&snapshot)?;
        let issues = (store.checks)(&snapshot);
        let seq = self.last.as_ref().map_or(1, |l| l.seq + 1);
        let mut line = line_of(call, &before, &after, "ok");
        line.issues = counts(&issues);
        line.stats = stats(&snapshot);
        line.delta = None;
        store.mark_commit(seq)?;
        let line = store.journal().append(line, Some(seq))?;
        store.write_model(&snapshot)?;
        store.clear_commit()?;
        Ok(line)
    }
}

/// A project opened under its lock, ready for one call.
pub struct Opened<'s, 'a> {
    store: &'s Store<'a>,
    _held: Held,
    /// The model as the call finds it.
    pub model: Project,
    last: Option<Line>,
}

impl Opened<'_, '_> {
    /// The project directory.
    pub fn root(&self) -> &Path {
        &self.store.root
    }

    /// The number the line of this call takes when the project is held alone.
    pub fn next_seq(&self) -> u64 {
        self.last.as_ref().map_or(1, |l| l.seq + 1)
    }

    /// Journals a refusal made before the work: a line with the code of `err` as its
    /// `result`, the model unchanged. Returns `err` with that line's number.
    pub fn refuse(self, call: &Invocation, mut err: CallError) -> CallError {
        let line = (|| {
            let before = hash(&self.model)?;
            let issues = (self.store.checks)(&self.model);
            let mut line = line_of(call, &before, &before, err.code.as_str());
            line.issues = counts(&issues);
            line.stats = stats(&self.model);
            self.store.journal().append(line, None)
        })();
        match line {
            Ok(l) => {
                err.seq = Some(l.seq);
                err
            }
            Err(e) => e,
        }
    }

    /// Runs the work: a read journals its line; a change is a transaction. With
    /// `dry_run` the same work runs on a copy and nothing is written.
    pub fn execute(
        self,
        call: &Invocation,
        work: Work<'_>,
        dry_run: bool,
    ) -> Result<Done, CallError> {
        let Opened {
            store, model, last, ..
        } = self;
        let before = hash(&model)?;
        let ctx = Ctx::new(last.as_ref().map_or(1, |l| l.seq + 1), call.ts.clone());
        let journal = store.journal();
        match work {
            Work::Read(f) => {
                // Readers share the project, so the number is taken at the append.
                let issues = (store.checks)(&model);
                let mut line = line_of(call, &before, &before, "ok");
                line.issues = counts(&issues);
                line.stats = stats(&model);
                let elements = line.stats.elements;
                let result = f(&model, &ctx);
                let mut line = with_keys(line, &ctx);
                match result {
                    Ok(value) => {
                        let seq = if dry_run {
                            None
                        } else {
                            Some(journal.append(line, None)?.seq)
                        };
                        Ok(Done {
                            seq,
                            value,
                            issues,
                            before: before.clone(),
                            after: before,
                            elements,
                        })
                    }
                    Err(mut e) => {
                        line.result = e.code.as_str().into();
                        if !dry_run {
                            e.seq = Some(journal.append(line, None)?.seq);
                        }
                        Err(e)
                    }
                }
            }
            Work::Write(f) => {
                let mut candidate = model.clone();
                let value = match f(&mut candidate, &ctx) {
                    Ok(v) => v,
                    Err(mut e) => {
                        if !dry_run {
                            let issues = (store.checks)(&model);
                            let mut line =
                                with_keys(line_of(call, &before, &before, e.code.as_str()), &ctx);
                            line.issues = counts(&issues);
                            line.stats = stats(&model);
                            e.seq = Some(journal.append(line, Some(ctx.seq))?.seq);
                        }
                        return Err(e);
                    }
                };
                let issues = (store.checks)(&candidate);
                if new_errors(&(store.checks)(&model), &issues) {
                    let code = CallCode::RolledBack;
                    let mut e =
                        CallError::with_reason(code, "checks-error", &[("op", call.op.clone())])
                            .issues(issues.clone());
                    if !dry_run {
                        let mut line =
                            with_keys(line_of(call, &before, &before, code.as_str()), &ctx);
                        line.issues = counts(&issues);
                        line.stats = stats(&model);
                        e.seq = Some(journal.append(line, Some(ctx.seq))?.seq);
                    }
                    return Err(e);
                }
                let changed = touch(&mut candidate, &before, &call.ts)?;
                let after = hash(&candidate)?;
                let elements = stats(&candidate).elements;
                // What is written must open again: the same reading as `load`.
                let text = candidate.to_canonical_json().map_err(internal)?;
                if let Err(issue) = from_json_str(&text) {
                    let code = CallCode::RolledBack;
                    let mut e = CallError::with_reason(
                        code,
                        "model-unreadable",
                        &[("op", call.op.clone())],
                    )
                    .issues(vec![issue]);
                    if !dry_run {
                        let mut line =
                            with_keys(line_of(call, &before, &before, code.as_str()), &ctx);
                        line.issues = counts(&(store.checks)(&model));
                        line.stats = stats(&model);
                        e.seq = Some(journal.append(line, Some(ctx.seq))?.seq);
                    }
                    return Err(e);
                }
                if dry_run {
                    return Ok(Done {
                        seq: None,
                        value,
                        issues,
                        before,
                        after,
                        elements,
                    });
                }
                let mut line = with_keys(line_of(call, &before, &after, "ok"), &ctx);
                line.issues = counts(&issues);
                line.stats = stats(&candidate);
                line.delta = Some(delta(&model, &candidate).map_err(internal)?);
                if changed {
                    let was = model.to_canonical_json().map_err(internal)?;
                    store.snapshot(&was, ctx.seq)?;
                    store.mark_commit(ctx.seq)?;
                }
                let l = journal.append(line, Some(ctx.seq))?;
                if changed {
                    store.write_text(&text)?;
                    store.clear_commit()?;
                }
                Ok(Done {
                    seq: Some(l.seq),
                    value,
                    issues,
                    before,
                    after,
                    elements,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::FAKE_LOCK_ERROR;

    struct NoReplay;

    impl Replay for NoReplay {
        fn replay(&self, _: &Line, _: &mut Project) -> Result<(), String> {
            Err("no operations".into())
        }
    }

    fn empty() -> Project {
        Project::new(
            Uuid::parse("00000000-0000-4000-8000-000000000001").unwrap(),
            Title::parse("t").unwrap(),
            Timestamp::parse("2026-01-01T00:00:00Z").unwrap(),
        )
    }

    fn call(op: &str, effect: Effect) -> Invocation {
        Invocation {
            op: op.into(),
            args: Value::Object(Map::new()),
            actor: Actor::User,
            channel: Channel::Cli,
            effect,
            ts: Timestamp::parse("2026-01-02T00:00:00Z").unwrap(),
            reason: None,
            llm: Vec::new(),
        }
    }

    fn read<'a>() -> Work<'a> {
        Work::Read(Box::new(|_, _| Ok(Value::Null)))
    }

    #[test]
    fn lock_unsupported_refused() {
        let d = tempfile::tempdir().unwrap();
        Store::create(d.path(), &empty()).unwrap();
        let s = Store::new(d.path(), &NoReplay);
        s.run(&call("probe.read", Effect::Read), read()).unwrap();
        let journal = fs::read(d.path().join("ops.jsonl")).unwrap();
        let model = fs::read(d.path().join("project.json")).unwrap();
        FAKE_LOCK_ERROR.with(|c| c.set(Some(io::ErrorKind::Unsupported)));
        let r = s.run(&call("probe.read", Effect::Read), read());
        let w = s.run(
            &call("probe.write", Effect::Additive),
            Work::Write(Box::new(|p, _| {
                p.meta.title = Title::parse("u").unwrap();
                Ok(Value::Null)
            })),
        );
        FAKE_LOCK_ERROR.with(|c| c.set(None));
        for e in [r.unwrap_err(), w.unwrap_err()] {
            assert_eq!(e.code, CallCode::BadRequest);
            assert_eq!(e.data["reason"], "lock-unsupported");
            assert!(e.message.contains("Linux Operit"), "{}", e.message);
            assert_eq!(e.seq, None, "a refused lock is not journaled");
        }
        assert_eq!(fs::read(d.path().join("ops.jsonl")).unwrap(), journal);
        assert_eq!(fs::read(d.path().join("project.json")).unwrap(), model);
    }

    #[test]
    fn work_and_effect_agree() {
        let d = tempfile::tempdir().unwrap();
        Store::create(d.path(), &empty()).unwrap();
        let s = Store::new(d.path(), &NoReplay);
        let e = s
            .run(&call("probe.read", Effect::Additive), read())
            .unwrap_err();
        assert_eq!(e.code, CallCode::Internal);
        assert_eq!(fs::read(d.path().join("ops.jsonl")).unwrap(), b"");
    }

    #[test]
    fn a_project_is_created_once() {
        let d = tempfile::tempdir().unwrap();
        Store::create(d.path(), &empty()).unwrap();
        let e = Store::create(d.path(), &empty()).unwrap_err();
        assert_eq!(e.code, CallCode::BadRequest);
        assert_eq!(e.data["reason"], "project-exists");
    }

    #[test]
    fn a_missing_project_and_a_newer_schema_are_refused() {
        let d = tempfile::tempdir().unwrap();
        let gone = d.path().join("gone");
        let e = Store::new(&gone, &NoReplay)
            .run(&call("probe.read", Effect::Read), read())
            .unwrap_err();
        assert_eq!(e.code, CallCode::ProjectNotFound);
        Store::create(d.path(), &empty()).unwrap();
        let path = d.path().join("project.json");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(
            &path,
            text.replace(&format!("\"{SCHEMA_VERSION}\""), "\"2.0.0\""),
        )
        .unwrap();
        let e = Store::new(d.path(), &NoReplay)
            .run(&call("probe.read", Effect::Read), read())
            .unwrap_err();
        assert_eq!(e.code, CallCode::ProjectTooNew);
        assert!(e.message.contains("2.0.0"), "{}", e.message);
        assert_eq!(fs::read(d.path().join("ops.jsonl")).unwrap(), b"");
    }
}
