// SPDX-License-Identifier: AGPL-3.0-or-later
//! The registry of operations: every operation described once, with its effect (which may
//! depend on the model), whether it calls the language model, whether the agent may call
//! it, its phase, its kind of work and its arguments as a type (a JSON Schema comes from
//! the type through `schemars`). The Russian description is in `data/messages_ru.json`.
//!
//! HarnessBIM builds such a registry by looking at the signatures of `BimBackend`
//! (`tools/registry.py` 21-71); Rust has no such reflection, so the list is written out,
//! and the test `registry_matches_catalog` holds it against `tests/ops_catalog.tsv`.

use std::path::Path;
use std::sync::OnceLock;

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use sikkatu_model::{Issue, Project, Timestamp};

use crate::call::{op_description, CallCode, CallError};
use crate::journal::Effect;
use crate::ops;

/// Whether an operation calls the language model inside itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmUse {
    None,
    /// Calls it when it can and has a fallback without it.
    Optional,
    /// Cannot run without it (`llm-off` with `--llm off`).
    Required,
}

impl LlmUse {
    pub fn as_str(self) -> &'static str {
        match self {
            LlmUse::None => "none",
            LlmUse::Optional => "optional",
            LlmUse::Required => "required",
        }
    }
}

/// The effect of an operation: fixed, or decided by the model and the arguments
/// (`plan.apply` is additive on an empty architecture and destructive otherwise).
#[derive(Clone, Copy)]
pub enum EffectRule {
    Fixed(Effect),
    ByState {
        low: Effect,
        high: Effect,
        /// True when the call has the higher effect.
        raised: fn(&Project, &Value) -> bool,
    },
}

fn effect_name(e: Effect) -> &'static str {
    match e {
        Effect::Read => "read",
        Effect::Additive => "additive",
        Effect::Destructive => "destructive",
        Effect::Irreversible => "irreversible",
    }
}

impl EffectRule {
    /// The effect of a call on `model` with `args`.
    pub fn of(&self, model: &Project, args: &Value) -> Effect {
        match *self {
            EffectRule::Fixed(e) => e,
            EffectRule::ByState { low, high, raised } => {
                if raised(model, args) {
                    high
                } else {
                    low
                }
            }
        }
    }

    /// Every effect a call can have, mildest first.
    pub fn possible(&self) -> Vec<Effect> {
        match *self {
            EffectRule::Fixed(e) => vec![e],
            EffectRule::ByState { low, high, .. } => vec![low, high],
        }
    }

    /// The strictest effect a call can have: what a line refused before its effect is
    /// known records.
    pub fn strictest(&self) -> Effect {
        *self.possible().last().expect("an effect")
    }

    /// As the catalog writes it: `read`, or `additive/destructive` for an effect that
    /// depends on the model.
    pub fn catalog_text(&self) -> String {
        self.possible()
            .into_iter()
            .map(effect_name)
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// What an operation knows besides the model and its arguments.
pub struct OpCtx<'a> {
    /// The project directory.
    pub root: &'a Path,
    /// The number of the call's journal line (for a read, the next free number when the
    /// call started).
    pub seq: u64,
    /// The time of the call; operations have no clock of their own.
    pub ts: Timestamp,
    /// A dry run: no file may be written or removed.
    pub dry_run: bool,
    /// The line is being repeated after a crash: no file outside the model is touched.
    pub replay: bool,
    /// The language model of the call (`off` for an operation that does not call it).
    pub llm: &'a crate::llm::ModelCalls,
    /// The trace of the session of the call (PR 4.7): an operation that runs the checks
    /// notes their times there.
    pub trace: Option<&'a crate::trace::Tracer>,
    /// suanPan of this machine, for a second calculation (PR 4.5); a project may name its own
    /// ([`crate::second::program`]).
    pub suanpan: Option<&'a Path>,
    /// Where the link to SikkatuCAD of this machine stands (PR 6.10); a project may have its own
    /// ([`crate::exchange::cad_of`]).
    pub cad: Option<&'a Path>,
}

impl OpCtx<'_> {
    /// Whether the operation may write or remove files besides `project.json`.
    pub fn touches_files(&self) -> bool {
        !self.dry_run && !self.replay
    }

    /// Whether the caller asked the operation to stop (PR 6.7): one that works long by
    /// itself looks here between its steps.
    pub fn stopped(&self) -> bool {
        self.llm.stopped()
    }
}

/// Rewrites checked arguments with the project directory at hand (`OpDef::prepare`).
pub type PrepareFn = fn(&Value, &Path) -> Result<Value, CallError>;

/// Reads the model and the files of the project.
pub type ReadFn = fn(&Project, &Value, &OpCtx) -> Result<Value, CallError>;
/// Changes a copy of the model (and, for some operations, files of the project).
pub type WriteFn = fn(&mut Project, &Value, &OpCtx) -> Result<Value, CallError>;
/// Reads the model and gives its own findings: they become the `issues` of the reply,
/// in place of the model checks every read reports.
pub type CheckFn = fn(&Project, &Value, &OpCtx) -> Result<(Value, Vec<Issue>), CallError>;

/// How `dispatch` runs an operation.
#[derive(Clone, Copy)]
pub enum Kind {
    /// Without a project: `ops.catalog`.
    Catalog,
    /// Without a project, the projects of a directory: `project.list`.
    List,
    /// Creates a project: `project.new`.
    Create,
    /// Removes the project directory: `project.delete`.
    Delete,
    Read(ReadFn),
    /// A read whose findings are the reply's: `verify.all`.
    Check(CheckFn),
    Write(WriteFn),
}

/// Why the arguments are refused: the JSON pointer of the field, the reason key of
/// `data/messages_ru.json` and the parser's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArgsError {
    pub path: String,
    pub reason: &'static str,
    pub detail: String,
}

impl ArgsError {
    pub fn new(path: &str, reason: &'static str) -> ArgsError {
        ArgsError {
            path: path.to_string(),
            reason,
            detail: String::new(),
        }
    }

    /// The `bad-args` error of operation `op`.
    pub fn into_call_error(self, op: &str) -> CallError {
        let mut e = CallError::with_reason(
            CallCode::BadArgs,
            self.reason,
            &[("op", op.to_string()), ("path", self.path.clone())],
        )
        .data("path", Value::from(self.path));
        if !self.detail.is_empty() {
            e = e.data("detail", Value::from(self.detail));
        }
        e
    }
}

/// The arguments of an operation as a type: parsed from JSON, checked, and written back
/// in full form (defaults filled in) for the journal.
pub trait Args: DeserializeOwned + Serialize + JsonSchema {
    /// Checks the types cannot express; an error names the field.
    fn check(&self) -> Result<(), ArgsError> {
        Ok(())
    }
}

fn pointer_of(path: &serde_path_to_error::Path) -> String {
    use serde_path_to_error::Segment;
    let mut p = String::new();
    for seg in path.iter() {
        match seg {
            Segment::Seq { index } => p.push_str(&format!("/{index}")),
            Segment::Map { key } => p.push_str(&format!("/{}", escape(key))),
            Segment::Enum { variant } => p.push_str(&format!("/{}", escape(variant))),
            Segment::Unknown => {}
        }
    }
    p
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// The field named between backticks in a message of `serde` (`missing field `title``).
fn quoted_field(message: &str) -> Option<&str> {
    let start = message.find('`')? + 1;
    let len = message[start..].find('`')?;
    Some(&message[start..start + len])
}

/// `args` with the bare name of a file that came as a blob written as the path it would have in
/// the project (PR 6.9): a person who attaches `report.pdf` names no folder.
fn with_path(args: &Value) -> Option<Value> {
    let file = args["file"].as_str().filter(|_| args["blob"].is_string())?;
    if file.is_empty() || file.contains(['/', '\\']) {
        return None;
    }
    let mut args = args.clone();
    args["file"] = format!("inputs/{file}").into();
    Some(args)
}

/// Parses `args` as `A`, checks it and gives it back in full form.
pub fn parse_args<A: Args>(args: &Value) -> Result<Value, ArgsError> {
    let named = with_path(args);
    let args = named.as_ref().unwrap_or(args);
    let typed: A = serde_path_to_error::deserialize(args).map_err(|e| {
        let message = e.inner().to_string();
        let mut path = pointer_of(e.path());
        let reason = if message.starts_with("missing field") {
            if let Some(f) = quoted_field(&message) {
                path.push_str(&format!("/{}", escape(f)));
            }
            "arg-missing"
        } else if message.starts_with("unknown field") {
            if let Some(f) = quoted_field(&message) {
                if !path.ends_with(&format!("/{}", escape(f))) {
                    path.push_str(&format!("/{}", escape(f)));
                }
            }
            "arg-unknown"
        } else if message.starts_with("invalid type") {
            "arg-type"
        } else {
            "arg-invalid"
        };
        ArgsError {
            path,
            reason,
            detail: message,
        }
    })?;
    typed.check()?;
    serde_json::to_value(&typed).map_err(|e| ArgsError {
        path: String::new(),
        reason: "arg-invalid",
        detail: e.to_string(),
    })
}

/// The JSON Schema of `A`.
pub fn schema_of<A: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(A)).expect("a schema is plain JSON")
}

/// Reads arguments the registry already checked; a failure is a broken invariant.
pub fn typed<A: DeserializeOwned>(args: &Value) -> Result<A, CallError> {
    serde_json::from_value(args.clone())
        .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))
}

/// One operation.
#[derive(Clone, Copy)]
pub struct OpDef {
    pub name: &'static str,
    pub effect: EffectRule,
    pub llm: LlmUse,
    /// Open to the agent (the model, HTTP, MCP, a script without a terminal).
    pub agent: bool,
    /// The phase of the plan the operation belongs to.
    pub phase: u32,
    pub kind: Kind,
    /// Checks the arguments and fills in the defaults.
    pub args: fn(&Value) -> Result<Value, ArgsError>,
    /// The JSON Schema of the arguments.
    pub schema: fn() -> Value,
    /// Turns a file the arguments name into a blob of `inputs/blobs/` before the call
    /// is journaled, so the line names bytes that never change (not on a dry run).
    pub prepare: Option<PrepareFn>,
}

impl OpDef {
    /// Whether the operation works on an existing project.
    pub fn needs_project(&self) -> bool {
        !matches!(self.kind, Kind::Catalog | Kind::List | Kind::Create)
    }

    /// What `ops.catalog` lists for it.
    pub fn catalog_entry(&self) -> Value {
        json!({
            "op": self.name,
            "description": op_description(self.name).unwrap_or(""),
            "effect": self.effect.catalog_text(),
            "llm": self.llm.as_str(),
            "agent": self.agent,
            "phase": self.phase,
            "args": (self.schema)(),
        })
    }
}

/// A set of operations with unique names.
pub struct Registry {
    ops: Vec<OpDef>,
}

impl Registry {
    /// A registry of `ops`. Panics on a duplicate name or on a kind that does not fit the
    /// effect: a registry that does not hold together is never built.
    pub fn new(ops: Vec<OpDef>) -> Registry {
        for (i, op) in ops.iter().enumerate() {
            assert!(
                ops[..i].iter().all(|o| o.name != op.name),
                "operation {} is registered twice",
                op.name
            );
            let possible = op.effect.possible();
            let fits = match op.kind {
                Kind::Catalog | Kind::List | Kind::Read(_) | Kind::Check(_) => {
                    possible == [Effect::Read]
                }
                Kind::Create => possible == [Effect::Additive],
                Kind::Delete => possible == [Effect::Irreversible],
                Kind::Write(_) => !possible.contains(&Effect::Read),
            };
            assert!(
                fits,
                "operation {}: its kind does not fit its effect",
                op.name
            );
        }
        Registry { ops }
    }

    /// The operations of Sikkatu.
    pub fn standard() -> &'static Registry {
        static R: OnceLock<Registry> = OnceLock::new();
        R.get_or_init(|| Registry::new(ops::all()))
    }

    /// The standard operations followed by `extra` (tests add probe operations).
    pub fn standard_with(extra: Vec<OpDef>) -> Registry {
        let mut all = ops::all();
        all.extend(extra);
        Registry::new(all)
    }

    pub fn get(&self, name: &str) -> Option<&OpDef> {
        self.ops.iter().find(|o| o.name == name)
    }

    pub fn ops(&self) -> &[OpDef] {
        &self.ops
    }

    /// The result of `ops.catalog`.
    pub fn catalog(&self) -> Value {
        json!({"ops": self.ops.iter().map(OpDef::catalog_entry).collect::<Vec<_>>()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Probe {
        title: String,
        #[serde(default = "five")]
        n: u64,
        #[serde(default)]
        items: Vec<Item>,
    }

    #[derive(serde::Deserialize, Serialize, JsonSchema)]
    #[serde(deny_unknown_fields)]
    struct Item {
        x: u64,
    }

    fn five() -> u64 {
        5
    }

    impl Args for Probe {
        fn check(&self) -> Result<(), ArgsError> {
            if self.n > 10 {
                return Err(ArgsError::new("/n", "arg-range"));
            }
            Ok(())
        }
    }

    #[test]
    fn arguments_get_their_defaults_and_errors_name_the_field() {
        let full = parse_args::<Probe>(&json!({"title": "t"})).unwrap();
        assert_eq!(full, json!({"title": "t", "n": 5, "items": []}));
        let cases = [
            (json!({}), "/title", "arg-missing"),
            (json!({"title": "t", "z": 1}), "/z", "arg-unknown"),
            (json!({"title": 3}), "/title", "arg-type"),
            (
                json!({"title": "t", "items": [{"x": 1}, {"x": "a"}]}),
                "/items/1/x",
                "arg-type",
            ),
            (
                json!({"title": "t", "items": [{"y": 1}]}),
                "/items/0/y",
                "arg-unknown",
            ),
            (json!({"title": "t", "n": 11}), "/n", "arg-range"),
        ];
        for (args, path, reason) in cases {
            let e = parse_args::<Probe>(&args).unwrap_err();
            assert_eq!((e.path.as_str(), e.reason), (path, reason), "{args}: {e:?}");
        }
        let e = ArgsError::new("/n", "arg-range").into_call_error("probe.op");
        assert_eq!(e.code, CallCode::BadArgs);
        assert_eq!(e.data["path"], "/n");
        assert!(
            e.message.contains("probe.op") && e.message.contains("/n"),
            "{}",
            e.message
        );
    }
}
