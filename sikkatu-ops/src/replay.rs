// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ops.replay {until?}` (PR 3.6): the journal repeated from the start in memory, each
//! line held against what it recorded.
//!
//! The model starts as `project.new` made it (the id, title, time of creation and norm
//! package of the project, the current schema), which must be the `before` of the first
//! line. Then every line in order: its `before` must be the model so far; a refusal or a
//! read leaves the model; a change runs again through the registry with the arguments,
//! the number and the time of the line, the language model answering only from the
//! project's `llm.jsonl` by the keys of the line, and no file outside the model touched;
//! the model must then be the `after` of the line. `project.restore` takes its snapshot
//! from the states the replay went through, so a snapshot purged since does not matter;
//! one that is no state of this journal is read from `snapshots/`.
//!
//! The first line that differs is `ops-replay-mismatch` with its `seq` and what differed
//! (`data.reason`: `replay-genesis`, `replay-before`, `replay-after`,
//! `replay-op-failed`, `replay-not-a-write`, `replay-snapshot-missing`). A hand edit of
//! `project.json` (`project.external_edit`) cannot be repeated: the replay stops there
//! and says so. Nothing of the project is written but the line of the call itself.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Sha256Hex};

use crate::call::{CallCode, CallError};
use crate::journal::{Journal, Line};
use crate::llm::ModelCalls;
use crate::ops::restore_into;
use crate::registry::{typed, Args, ArgsError, Kind, OpCtx, Registry};
use crate::store::EXTERNAL_EDIT;

/// `ops.replay {until?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplayArgs {
    /// The last line to repeat; all of them when not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub until: Option<u64>,
}

impl Args for ReplayArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.until == Some(0) {
            return Err(ArgsError::new("/until", "arg-range"));
        }
        Ok(())
    }
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

fn mismatch(seq: u64, reason: &str, detail: &str) -> CallError {
    let mut e = CallError::new(CallCode::OpsReplayMismatch, &[("seq", seq.to_string())])
        .data("seq", Value::from(seq))
        .data("reason", Value::from(reason));
    if !detail.is_empty() {
        e = e.data("detail", Value::from(detail));
    }
    e
}

fn hash(p: &Project) -> Result<Sha256Hex, CallError> {
    p.model_hash().map_err(internal)
}

/// The model as `project.new` made this project.
pub fn genesis(model: &Project) -> Project {
    let mut p = Project::new(
        model.meta.uuid.clone(),
        model.meta.title.clone(),
        model.meta.created_at.clone(),
    );
    p.meta.norm_package = model.meta.norm_package.clone();
    p
}

/// Repeats one line that changed the model.
fn repeat(
    registry: &Registry,
    line: &Line,
    model: &mut Project,
    kept: &BTreeMap<u64, Project>,
    ctx: &OpCtx,
) -> Result<(), CallError> {
    if line.op == "project.restore" {
        let seq = line.args["seq"].as_u64().unwrap_or(0);
        let snap = match kept.get(&seq) {
            Some(p) => p.clone(),
            None => {
                let path = ctx.root.join("snapshots").join(format!("{seq}.json"));
                let text = fs::read_to_string(&path)
                    .map_err(|_| mismatch(line.seq, "replay-snapshot-missing", ""))?;
                from_json_str(&text)
                    .map_err(|_| mismatch(line.seq, "replay-snapshot-missing", ""))?
            }
        };
        restore_into(model, snap);
        return Ok(());
    }
    let op = registry
        .get(&line.op)
        .ok_or_else(|| mismatch(line.seq, "replay-not-a-write", &line.op))?;
    let Kind::Write(f) = op.kind else {
        return Err(mismatch(line.seq, "replay-not-a-write", &line.op));
    };
    let calls = ModelCalls::for_replay(&line.llm, ctx.root, line.seq);
    let octx = OpCtx {
        root: ctx.root,
        seq: line.seq,
        ts: line.ts.clone(),
        dry_run: false,
        replay: true,
        llm: &calls,
        trace: None,
        suanpan: None,
        cad: None,
    };
    // The texts of the line in the language the project had before it (PR 3.17).
    let l = crate::lang::of_project(model);
    crate::lang::with(l, || f(model, &line.args, &octx))
        .map(|_| ())
        .map_err(|e| mismatch(line.seq, "replay-op-failed", &e.message))
}

/// `ops.replay {until?}`.
pub fn ops_replay(model: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: ReplayArgs = typed(args)?;
    let journal = Journal::new(ctx.root);
    journal.verify()?;
    let lines = journal.lines()?;
    let registry = Registry::standard();
    // The states the restores of this journal go back to.
    let targets: BTreeSet<u64> = lines
        .iter()
        .filter(|l| l.op == "project.restore" && l.result == "ok")
        .filter_map(|l| l.args["seq"].as_u64())
        .collect();
    let mut kept: BTreeMap<u64, Project> = BTreeMap::new();
    let mut m = genesis(model);
    let (mut checked, mut repeated) = (0u64, 0u64);
    let mut stopped = Value::Null;
    for line in lines.iter().filter(|l| a.until.is_none_or(|u| l.seq <= u)) {
        if line.op == EXTERNAL_EDIT {
            stopped = json!({"seq": line.seq, "reason": "external-edit"});
            break;
        }
        // A restore of a broken project (PR 3.10): what `project.json` held before it
        // is not known, so the replay cannot go through it.
        if line.op == "project.restore" && line.delta.is_none() {
            stopped = json!({"seq": line.seq, "reason": "broken-restore"});
            break;
        }
        let before = hash(&m)?;
        if before != line.before {
            let reason = if checked == 0 {
                "replay-genesis"
            } else {
                "replay-before"
            };
            return Err(mismatch(line.seq, reason, ""));
        }
        if targets.contains(&line.seq) {
            kept.insert(line.seq, m.clone());
        }
        if line.result == "ok" && line.before != line.after {
            repeat(registry, line, &mut m, &kept, ctx)?;
            if hash(&m)? != before {
                m.meta.updated_at = line.ts.clone();
            }
            repeated += 1;
        }
        if hash(&m)? != line.after {
            return Err(mismatch(line.seq, "replay-after", ""));
        }
        checked += 1;
    }
    Ok(json!({
        "lines": checked,
        "repeated": repeated,
        "last": lines
            .iter()
            .filter(|l| a.until.is_none_or(|u| l.seq <= u))
            .take(checked as usize)
            .last()
            .map(|l| l.seq),
        "after": hash(&m)?.as_str(),
        "stopped": stopped,
    }))
}
