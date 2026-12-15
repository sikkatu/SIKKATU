// SPDX-License-Identifier: AGPL-3.0-or-later
//! The loop "check → fix" (HarnessBIM `agents/coordinator.py` 113-152): check, rework,
//! check again; the best state is remembered; the loop stops when it converges, at the
//! limit of iterations, or when the set of findings repeats. Taken whole, with four
//! changes:
//!
//! 1. states are compared by the pair `(errors, warnings)`, not by the count of blocking
//!    findings;
//! 2. the signature of a set of findings is the sorted list of `(code, severity, ids)`;
//! 3. the rework is calls of operations: a [`Propose`] gives them (a rule by the `hint`
//!    of a finding, the model, or a person asked in the dialogue);
//! 4. the code decides when to stop, by the checks, never by the words "done" of a model.
//!
//! The stops: `converged` (no `error` left and nothing more proposed), `no-proposal`
//! (errors are left and nobody proposes a fix: a person decides), `loop-detected`,
//! `iteration-limit`. At the end the best state comes back by `project.restore` from the
//! snapshot taken before the first change after it; the journal keeps every attempt.
//! An automatic loop goes back to the best by the pair; the dialogue goes back only to
//! fewer errors, so that a change the user asked for is never undone for a warning.

use serde::Serialize;
use serde_json::{json, Value};
use sikkatu_model::{Issue, Severity};
use sikkatu_ops::{dispatch_with, Call, Effect, Env, Registry};

/// The default limit of iterations.
pub const LIMIT: usize = 5;

/// Why the loop stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Stop {
    Converged,
    NoProposal,
    LoopDetected,
    IterationLimit,
}

impl Stop {
    pub fn as_str(self) -> &'static str {
        match self {
            Stop::Converged => "converged",
            Stop::NoProposal => "no-proposal",
            Stop::LoopDetected => "loop-detected",
            Stop::IterationLimit => "iteration-limit",
        }
    }
}

/// The pair states are compared by: fewer errors first, then fewer warnings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Score {
    pub errors: usize,
    pub warnings: usize,
}

/// The score of a set of findings.
pub fn score(issues: &[Issue]) -> Score {
    let n = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
    Score {
        errors: n(Severity::Error),
        warnings: n(Severity::Warning),
    }
}

/// The signature of a set of findings: `(code, severity, ids)`, sorted.
pub fn signature(issues: &[Issue]) -> Vec<(String, String, Vec<String>)> {
    let mut s: Vec<(String, String, Vec<String>)> = issues
        .iter()
        .map(|i| {
            let sev = serde_json::to_value(i.severity)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            let mut ids = i.ids.clone();
            ids.sort();
            (i.code.as_str().to_string(), sev, ids)
        })
        .collect();
    s.sort();
    s
}

/// Which state the loop goes back to at its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// The best by the pair `(errors, warnings)`.
    ByScore,
    /// The best only when the last has more errors (the dialogue).
    ByErrors,
}

struct State {
    score: Score,
    signature: Vec<(String, String, Vec<String>)>,
    /// The line of the first change after this state: its snapshot holds the state.
    snapshot: Option<u64>,
}

/// The bookkeeping of the loop: the states it went through, the best, the stops.
pub struct Refiner {
    limit: usize,
    states: Vec<State>,
}

/// What a loop came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub stop: Stop,
    /// Iterations made (checks after a change).
    pub iterations: usize,
    pub best: Score,
    pub last: Score,
    /// The line whose snapshot is the best state, when the loop goes back to it.
    pub restore: Option<u64>,
}

impl Refiner {
    pub fn new(limit: usize) -> Refiner {
        Refiner {
            limit,
            states: Vec::new(),
        }
    }

    /// The findings of a check: the first is the state before any change, every later one
    /// the state after an iteration. A stop when the loop must end here.
    pub fn observe(&mut self, issues: &[Issue]) -> Option<Stop> {
        let sig = signature(issues);
        let repeated = self.states.iter().any(|s| s.signature == sig);
        self.states.push(State {
            score: score(issues),
            signature: sig,
            snapshot: None,
        });
        if self.states.len() > 1 && repeated {
            return Some(Stop::LoopDetected);
        }
        if self.iterations() >= self.limit {
            return Some(Stop::IterationLimit);
        }
        None
    }

    /// A destructive change was made by line `seq`: its snapshot holds the state observed
    /// last (the first such line after it counts).
    pub fn changed(&mut self, seq: u64) {
        if let Some(s) = self.states.last_mut() {
            s.snapshot.get_or_insert(seq);
        }
    }

    pub fn iterations(&self) -> usize {
        self.states.len().saturating_sub(1)
    }

    /// The score of the state observed last.
    pub fn last(&self) -> Score {
        self.states.last().map(|s| s.score).unwrap_or_default()
    }

    fn best_index(&self) -> usize {
        let mut best = 0;
        for (i, s) in self.states.iter().enumerate() {
            if s.score < self.states[best].score {
                best = i;
            }
        }
        best
    }

    /// The outcome of the loop that stopped with `stop`.
    pub fn finish(&self, stop: Stop, back: Back) -> Outcome {
        let best = self.best_index();
        let last = self.states.len().saturating_sub(1);
        let (b, l) = (
            self.states.get(best).map(|s| s.score).unwrap_or_default(),
            self.last(),
        );
        let worse = match back {
            Back::ByScore => b < l,
            Back::ByErrors => b.errors < l.errors,
        };
        let restore = if best != last && worse {
            self.states[best].snapshot
        } else {
            None
        };
        Outcome {
            stop,
            iterations: self.iterations(),
            best: b,
            last: l,
            restore,
        }
    }
}

/// One proposed call.
#[derive(Clone, Debug, PartialEq)]
pub struct OpCall {
    pub op: String,
    pub args: Value,
    pub reason: String,
}

/// Who proposes the rework.
pub trait Propose {
    /// The calls that may fix `issues`; none when there is nothing to propose.
    fn propose(&mut self, issues: &[Issue]) -> Vec<OpCall>;
}

/// What the loop works on.
pub trait Plant {
    /// The findings now.
    fn check(&mut self) -> Result<Vec<Issue>, String>;
    /// Makes a call; the number of its journal line when it was a destructive change
    /// (its snapshot holds the state before it).
    fn run(&mut self, call: &OpCall) -> Result<Option<u64>, String>;
    /// Brings back the state before line `seq`.
    fn restore(&mut self, seq: u64) -> Result<(), String>;
}

/// A project worked on through `dispatch`: the check is `verify.all` of one scope.
pub struct ProjectPlant<'a> {
    pub registry: &'a Registry,
    pub env: &'a Env<'a>,
    pub project: String,
    /// The scope of `verify.all` (`plan`), or the whole suite.
    pub scope: Option<String>,
    /// The words of the reason of the restore.
    pub restore_reason: String,
}

impl ProjectPlant<'_> {
    fn call(&self, op: &str, args: Value, reason: Option<String>) -> Call {
        let mut c = Call::new(op);
        c.args = args;
        c.project = Some(self.project.clone());
        c.reason = reason;
        c
    }
}

impl Plant for ProjectPlant<'_> {
    fn check(&mut self) -> Result<Vec<Issue>, String> {
        let args = match &self.scope {
            Some(s) => json!({"scope": s}),
            None => json!({}),
        };
        let r = dispatch_with(
            self.registry,
            &self.call("verify.all", args, None),
            self.env,
        );
        match (r.ok, r.issues) {
            (true, Some(issues)) => Ok(issues),
            _ => Err(r.error.map(|e| e.message).unwrap_or_default()),
        }
    }

    fn run(&mut self, call: &OpCall) -> Result<Option<u64>, String> {
        let c = self.call(&call.op, call.args.clone(), Some(call.reason.clone()));
        let r = dispatch_with(self.registry, &c, self.env);
        if let Some(e) = &r.error {
            if e.code.as_str() == "internal" {
                return Err(e.message.clone());
            }
        }
        Ok(r.seq
            .filter(|_| r.ok && r.effect == Some(Effect::Destructive)))
    }

    fn restore(&mut self, seq: u64) -> Result<(), String> {
        let c = self.call(
            "project.restore",
            json!({"seq": seq}),
            Some(self.restore_reason.clone()),
        );
        let r = dispatch_with(self.registry, &c, self.env);
        if r.ok {
            Ok(())
        } else {
            Err(r.error.map(|e| e.message).unwrap_or_default())
        }
    }
}

/// The loop: check, propose, make the calls, check again, until a stop; then the best
/// state back (by the pair).
pub fn refine(
    plant: &mut dyn Plant,
    proposer: &mut dyn Propose,
    limit: usize,
) -> Result<Outcome, String> {
    let mut r = Refiner::new(limit);
    let mut issues = plant.check()?;
    r.observe(&issues);
    let stop = loop {
        let calls = proposer.propose(&issues);
        if calls.is_empty() {
            break if score(&issues).errors == 0 {
                Stop::Converged
            } else {
                Stop::NoProposal
            };
        }
        for c in &calls {
            if let Some(seq) = plant.run(c)? {
                r.changed(seq);
            }
        }
        issues = plant.check()?;
        if let Some(stop) = r.observe(&issues) {
            break stop;
        }
    };
    let out = r.finish(stop, Back::ByScore);
    if let Some(seq) = out.restore {
        plant.restore(seq)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::{Code, Project, Timestamp, Uuid};
    use sikkatu_ops::registry::{EffectRule, Kind, LlmUse, OpCtx, OpDef};
    use sikkatu_ops::{Actor, CallError, Channel};
    use std::path::Path;

    /// The findings a state stands for: `e2w1` is two errors and a warning.
    fn findings(title: &str) -> Vec<Issue> {
        let mut out = Vec::new();
        let mut chars = title.chars().peekable();
        while let Some(c) = chars.next() {
            let n = chars.next().and_then(|d| d.to_digit(10)).unwrap_or(0);
            for k in 0..n {
                let (code, sev) = match c {
                    'e' => (Code::RoomAreaLow, Severity::Error),
                    _ => (Code::RoomAreaOffTarget, Severity::Warning),
                };
                out.push(
                    Issue::new(code, vec![format!("spc-{k}")], &[("detail", String::new())])
                        .with_severity(sev),
                );
            }
        }
        out
    }

    /// The state of the probe lies in a free field of the model that a restore brings
    /// back (the title is the identity of the project and stays).
    fn set_state(m: &mut Project, args: &Value, _: &OpCtx) -> Result<Value, CallError> {
        m.meta.solver_version = args["state"].as_str().map(str::to_string);
        Ok(Value::Null)
    }

    fn any_args(v: &Value) -> Result<Value, sikkatu_ops::ArgsError> {
        Ok(v.clone())
    }

    fn any_schema() -> Value {
        json!({"type": "object"})
    }

    fn registry() -> Registry {
        Registry::standard_with(vec![OpDef {
            name: "probe.state",
            effect: EffectRule::Fixed(Effect::Destructive),
            llm: LlmUse::None,
            agent: true,
            phase: 3,
            kind: Kind::Write(set_state),
            args: any_args,
            schema: any_schema,
            prepare: None,
        }])
    }

    fn clock() -> Timestamp {
        Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
    }

    fn uuid() -> Result<Uuid, String> {
        Uuid::parse("00000000-0000-4000-8000-000000000066").map_err(|e| e.to_string())
    }

    /// A project whose findings are its state; the calls, the snapshots and the restore
    /// are those of `dispatch`.
    struct TitlePlant<'a> {
        inner: ProjectPlant<'a>,
        root: &'a Path,
    }

    impl Plant for TitlePlant<'_> {
        fn check(&mut self) -> Result<Vec<Issue>, String> {
            let text = std::fs::read_to_string(self.root.join("project.json")).unwrap();
            let m = sikkatu_model::from_json_str(&text).unwrap();
            Ok(findings(m.meta.solver_version.as_deref().unwrap_or("")))
        }
        fn run(&mut self, call: &OpCall) -> Result<Option<u64>, String> {
            self.inner.run(call)
        }
        fn restore(&mut self, seq: u64) -> Result<(), String> {
            self.inner.restore(seq)
        }
    }

    /// Proposes the states of a list in turn, one a call, while there are errors.
    struct Titles(Vec<&'static str>);

    impl Propose for Titles {
        fn propose(&mut self, issues: &[Issue]) -> Vec<OpCall> {
            if score(issues).errors == 0 || self.0.is_empty() {
                return Vec::new();
            }
            let t = self.0.remove(0);
            vec![OpCall {
                op: "probe.state".into(),
                args: json!({"state": t}),
                reason: "fix".into(),
            }]
        }
    }

    fn run_loop(
        start: &str,
        titles: Vec<&'static str>,
    ) -> (Outcome, String, Vec<sikkatu_ops::Line>) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("p");
        let reg = registry();
        let mut env = Env::new(Actor::Agent, Channel::Chat);
        env.clock = clock;
        env.uuid = uuid;
        let mut c = Call::new("project.new");
        c.args = json!({"title": "refine"});
        c.project = Some(root.display().to_string());
        assert!(dispatch_with(&reg, &c, &env).ok);
        let mut c = Call::new("probe.state");
        c.args = json!({"state": start});
        c.project = Some(root.display().to_string());
        c.reason = Some("start".into());
        assert!(dispatch_with(&reg, &c, &env).ok);
        let mut plant = TitlePlant {
            inner: ProjectPlant {
                registry: &reg,
                env: &env,
                project: root.display().to_string(),
                scope: None,
                restore_reason: "best".into(),
            },
            root: &root,
        };
        let out = refine(&mut plant, &mut Titles(titles), LIMIT).unwrap();
        let text = std::fs::read_to_string(root.join("project.json")).unwrap();
        let title = sikkatu_model::from_json_str(&text)
            .unwrap()
            .meta
            .solver_version
            .unwrap_or_default();
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        (out, title, lines)
    }

    #[test]
    fn refine_loop_converges_in_two_iterations() {
        let (out, title, _) = run_loop("e2w1", vec!["e1w1", "w1", "e9"]);
        assert_eq!((out.stop, out.iterations), (Stop::Converged, 2));
        assert_eq!(
            out.last,
            Score {
                errors: 0,
                warnings: 1
            }
        );
        assert_eq!((out.restore, title.as_str()), (None, "w1"));
    }

    #[test]
    fn refine_loop_stops_on_a_repeated_set() {
        let (out, title, _) = run_loop("e2", vec!["e1", "e2", "e1"]);
        assert_eq!((out.stop, out.iterations), (Stop::LoopDetected, 2));
        // The best, one error, comes back from the snapshot before the change after it.
        assert_eq!(
            out.best,
            Score {
                errors: 1,
                warnings: 0
            }
        );
        assert!(out.restore.is_some());
        assert_eq!(title, "e1");
    }

    #[test]
    fn refine_loop_at_its_limit_gives_back_the_best() {
        let (out, title, lines) = run_loop("e5", vec!["e3", "e4", "e6", "e7", "e8", "e9", "e1"]);
        assert_eq!((out.stop, out.iterations), (Stop::IterationLimit, LIMIT));
        assert_eq!(
            out.best,
            Score {
                errors: 3,
                warnings: 0
            }
        );
        assert_eq!(title, "e3");
        // Every attempt is in the journal, the restore last.
        let ops: Vec<&str> = lines.iter().map(|l| l.op.as_str()).collect();
        assert_eq!(
            ops.iter().filter(|o| **o == "probe.state").count(),
            LIMIT + 1
        );
        assert_eq!(ops.last(), Some(&"project.restore"));
        assert_eq!(lines.last().unwrap().reason.as_deref(), Some("best"));
    }

    #[test]
    fn refine_loop_without_a_proposal_leaves_it_to_a_person() {
        let (out, _, _) = run_loop("e1", vec![]);
        assert_eq!((out.stop, out.iterations), (Stop::NoProposal, 0));
        let (out, _, _) = run_loop("w2", vec![]);
        assert_eq!(out.stop, Stop::Converged);
    }

    #[test]
    fn refine_loop_in_a_dialogue_keeps_a_wanted_change() {
        // One more warning after a change the user asked for is not undone; one more error is.
        let mut r = Refiner::new(LIMIT);
        r.observe(&findings("w1"));
        r.changed(7);
        r.observe(&findings("w2"));
        assert_eq!(r.finish(Stop::Converged, Back::ByErrors).restore, None);
        assert_eq!(r.finish(Stop::Converged, Back::ByScore).restore, Some(7));
        r.changed(9);
        r.observe(&findings("e1w2"));
        assert_eq!(r.finish(Stop::NoProposal, Back::ByErrors).restore, Some(7));
        assert_eq!(signature(&findings("e1w2")).len(), 3);
    }
}
