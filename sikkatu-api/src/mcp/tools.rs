// SPDX-License-Identifier: AGPL-3.0-or-later
//! The tools a client of MCP is offered: every operation open to the agent, described once in
//! the registry, and two of the server itself.
//!
//! The name of a tool is that of its operation with `_` for the dot, since many programs take
//! no other sign in the name of a function. The way back is by the table alone: there are
//! operations with `_` in their own names.
//!
//! The clients and their models differ in how much of a schema they understand and in how they
//! write the arguments. So the schema of a tool is as plain as it can be made
//! ([`input_schema`]), and what a client sends is read as that schema means it ([`Tool::call`]).
//! What is right and what is not still says `dispatch`.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};
use sikkatu_ops::{
    gate, op_description, Call, CallError, Effect, EffectRule, Kind, LlmUse, Needs, OpDef, Registry,
};

use super::{fill, skills, texts};

/// The tool that says what became of a job.
pub const JOB_GET: &str = "job_get";

/// What a tool takes besides the arguments of its operation, as [`Call`] names it.
const ENVELOPE: [&str; 3] = ["project", "reason", "dry_run"];

/// The arguments a client is not asked for: Sikkatu puts them itself, and `project.list` takes
/// no other directory from a server.
const OWN: [(&str, &str); 6] = [
    ("plan.apply", "blob"),
    ("project.list", "dir"),
    ("sketch.add", "base"),
    ("sketch.remove", "base"),
    ("sketch.replace", "base"),
    ("struct.derive", "local"),
];

/// A tool, as its calls need it.
pub struct Tool {
    pub op: &'static str,
    /// Its input schema.
    schema: Value,
}

/// The tools as `tools/list` gives them, and those that are operations by their names. `secs`
/// is how long a tool is waited for.
pub fn offered(registry: &'static Registry, secs: u64) -> (String, BTreeMap<String, Tool>) {
    let t = texts();
    let job = json!({
        "name": JOB_GET,
        "description": fill(&t.job_get, &[("secs", &secs.to_string())]),
        "inputSchema": {
            "type": "object",
            "properties": {"job": {"type": "string", "description": t.job_get_job}},
            "required": ["job"],
            "additionalProperties": false,
        },
    });
    // Those of the server go first: some clients take only so many.
    let mut tools = vec![job, skills::tool()];
    for tool in &mut tools {
        tool["annotations"] = hints(&EffectRule::Fixed(Effect::Read), LlmUse::None);
    }
    let mut ops = BTreeMap::new();
    for op in registry.ops().iter().filter(|o| o.agent) {
        let name = op.name.replace('.', "_");
        let schema = input_schema(op);
        tools.push(json!({
            "name": name,
            "description": description(op),
            "inputSchema": schema,
            "annotations": hints(&op.effect, op.llm),
        }));
        let op = op.name;
        ops.insert(name, Tool { op, schema });
    }
    (Value::from(tools).to_string(), ops)
}

/// What a client may tell its user of an operation before it calls it. Of an effect that
/// depends on the project, the worst.
fn hints(effect: &EffectRule, llm: LlmUse) -> Value {
    let effect = effect.strictest();
    let reads = effect == Effect::Read;
    json!({
        "readOnlyHint": reads,
        "destructiveHint": !reads && effect != Effect::Additive,
        "idempotentHint": reads,
        "openWorldHint": !reads && llm != LlmUse::None,
    })
}

/// What the operation does, its effect and its gates, and for one that changes a project what
/// to do when its reply does not come.
fn description(op: &OpDef) -> String {
    let t = texts();
    let possible = op.effect.possible();
    let mut effect = match possible[..] {
        [Effect::Read] => t.effect_read.clone(),
        [Effect::Additive] => t.effect_additive.clone(),
        [_] => t.effect_destructive.clone(),
        _ => t.effect_by_state.clone(),
    };
    match op.llm {
        LlmUse::None => {}
        LlmUse::Optional => effect.push_str(&t.llm_optional),
        LlmUse::Required => effect.push_str(&t.llm_required),
    }
    let words = without_references(op_description(op.name).unwrap_or(""));
    let mut lines = vec![words, effect, gates_in_words(op.name)];
    if possible != [Effect::Read] {
        lines.push(t.retry.clone());
    }
    lines.join("\n")
}

/// `text` without the clauses about `{{ref:...}}`: only the dialogue of Sikkatu puts values in
/// their place, any other agent would show them to the user as they are.
fn without_references(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(at) = out.find("{{ref:") {
        let (before, after) = out.split_at(at);
        let from = before.rfind(". ").max(before.rfind("; ")).unwrap_or(0);
        let to = after.find(". ").or(after.rfind('.')).unwrap_or(after.len());
        out.replace_range(from..at + to, "");
    }
    out
}

/// The gate of the checks before `op`.
fn gates_in_words(op: &str) -> String {
    let t = texts();
    let Some(g) = gate(op) else {
        return t.gate_none.clone();
    };
    let mut out = match g.needs {
        Needs::Checks(checks) => fill(&t.gate_checks, &[("checks", &checks.join(", "))]),
        Needs::Everything => t.gate_everything.clone(),
    };
    let codes = |all: &[_]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
    if !g.but.is_empty() {
        out.push_str(&fill(&t.gate_but, &[("codes", &codes(g.but).join(", "))]));
    }
    let mut clean = codes(g.codes);
    clean.extend(g.clean.iter().map(ToString::to_string));
    if !clean.is_empty() {
        out.push_str(&fill(&t.gate_clean, &[("codes", &clean.join(", "))]));
    }
    out + &t.gate_now
}

// ---------------------------------------------------------------- the arguments

/// The arguments of the operation and what a call has besides them, as one object.
///
/// The fields are written out: each has its `type` and its description, and may be left out
/// when it is not required. Many clients read no more of a schema than that; what is inside a
/// field may still be told in `$defs`.
fn input_schema(op: &OpDef) -> Value {
    let t = texts();
    let mut schema = (op.schema)();
    plain(&mut schema);
    let none = Map::new();
    let defs = schema["$defs"].as_object().unwrap_or(&none);
    let mut fields = Map::new();
    for (name, field) in schema["properties"].as_object().unwrap_or(&none) {
        if !OWN.contains(&(op.name, name.as_str())) {
            fields.insert(name.clone(), written_out(field, defs));
        }
    }
    let required = schema["required"].as_array().into_iter().flatten();
    let mut required: Vec<&str> = required.filter_map(Value::as_str).collect();
    let mut add = |name: &str, kind: &str, words: &str| {
        let field = json!({"type": kind, "description": words});
        let had = fields.insert(name.to_string(), field);
        assert!(had.is_none(), "{} has an argument {name}", op.name);
    };
    let new = matches!(op.kind, Kind::Create);
    if new || op.needs_project() {
        let words = if new { &t.project_new } else { &t.project };
        add("project", "string", words);
        required.push("project");
    }
    add("reason", "string", &t.reason);
    if matches!(op.effect, EffectRule::Fixed(Effect::Destructive)) {
        required.push("reason");
    }
    add("dry_run", "boolean", &t.dry_run);

    let mut out = json!({
        "type": "object",
        "properties": fields,
        "required": required,
        "additionalProperties": false,
    });
    let named = named_in(&out, defs);
    if !named.is_empty() {
        out["$defs"] = named.into();
    }
    out
}

/// Makes `schema` plainer all through, for the clients that take one `type` of a field and
/// nothing else: what may be null may as well be left out; what is one of several of the same
/// type is of that type; and what may be anything is an object of some other format.
fn plain(schema: &mut Value) {
    if let Value::Array(all) = schema {
        all.iter_mut().for_each(plain);
    }
    let Value::Object(m) = schema else { return };
    if let Some(Value::Array(any)) = m.get_mut("anyOf") {
        any.retain(|v| v["type"] != "null");
        if let [Value::Object(one)] = &mut any[..] {
            let one = std::mem::take(one);
            m.remove("anyOf");
            for (name, value) in one {
                // What the field says itself goes first.
                m.entry(name).or_insert(value);
            }
        }
    }
    if let Some(Value::Array(types)) = m.get_mut("type") {
        types.retain(|t| t != "null");
        if let [one] = &mut types[..] {
            let one = one.take();
            m.insert("type".into(), one);
        }
    }
    if let Some(Value::Object(fields)) = m.get_mut("properties") {
        for field in fields.values_mut() {
            // `true` lets anything be there, and so does a description alone.
            if *field == true {
                *field = json!({});
            }
            let says_nothing = |f: &Map<_, _>| f.keys().all(|k| k == "description");
            if field.as_object().is_some_and(says_nothing) {
                field["type"] = "object".into();
            }
        }
    }
    m.values_mut().for_each(plain);
    if let (Some(all), None) = (one_of(m), m.get("type")) {
        let kind = all[0]["type"].clone();
        if kind.is_string() && all.iter().all(|v| v["type"] == kind) {
            m.insert("type".into(), kind);
        }
    }
}

/// What a schema may be one of.
fn one_of(schema: &Map<String, Value>) -> Option<&Vec<Value>> {
    let all = schema.get("oneOf").or_else(|| schema.get("anyOf"));
    all?.as_array().filter(|a| !a.is_empty())
}

/// The definition `schema` refers to, when it does.
fn referred<'a>(schema: &Value, defs: &'a Map<String, Value>) -> Option<&'a Value> {
    defs.get(schema["$ref"].as_str()?.strip_prefix("#/$defs/")?)
}

/// `field` with what it refers to in its place.
fn written_out(field: &Value, defs: &Map<String, Value>) -> Value {
    let mut out = field.clone();
    while let (Some(def), Value::Object(m)) = (referred(&out, defs), &mut out) {
        m.remove("$ref");
        for (name, value) in def.as_object().into_iter().flatten() {
            m.entry(name.clone()).or_insert_with(|| value.clone());
        }
    }
    out
}

/// The definitions of `defs` that `schema` refers to, and those they refer to themselves.
fn named_in(schema: &Value, defs: &Map<String, Value>) -> Map<String, Value> {
    fn walk(v: &Value, defs: &Map<String, Value>, out: &mut Map<String, Value>) {
        match v {
            Value::Object(m) => {
                let to = m.get("$ref").and_then(Value::as_str).unwrap_or("");
                let def = defs.get_key_value(to.trim_start_matches("#/$defs/"));
                if let Some((name, def)) = def.filter(|(name, _)| !out.contains_key(*name)) {
                    out.insert(name.clone(), def.clone());
                    walk(def, defs, out);
                }
                m.values().for_each(|v| walk(v, defs, out));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, defs, out)),
            _ => {}
        }
    }
    let mut out = Map::new();
    walk(schema, defs, &mut out);
    out
}

// ---------------------------------------------------------------- the call

impl Tool {
    /// The call a client asks for with the arguments `args`. A field that is null is one that
    /// was left out: some clients send all of them.
    pub fn call(&self, args: Map<String, Value>) -> Result<Call, CallError> {
        let mut args = Value::from(args);
        let none = Map::new();
        let defs = self.schema["$defs"].as_object().unwrap_or(&none);
        put_right(&mut args, &self.schema, defs);
        let mut call = json!({ "op": self.op });
        if let Value::Object(args) = &mut args {
            args.retain(|_, v| !v.is_null());
            for name in ENVELOPE {
                if let Some(given) = args.remove(name) {
                    call[name] = given;
                }
            }
        }
        call["args"] = args;
        Call::from_json(call)
    }
}

/// Puts `given` right where only the writing of it is not that of `schema`: a text of JSON
/// where no text can be is what it says, and a number where a text has to be is its digits.
/// Some clients send every argument as a text; others, Operit 1.12.2 among them, make a number
/// of every text that looks like one, and a `true` of `true`.
fn put_right(given: &mut Value, schema: &Value, defs: &Map<String, Value>) {
    let schema = referred(schema, defs).unwrap_or(schema);
    match given {
        Value::String(text) if !takes_text(schema, defs) => {
            if let Ok(read) = serde_json::from_str(text) {
                *given = read;
            }
        }
        Value::Number(_) | Value::Bool(_) if schema["type"] == "string" => {
            *given = given.to_string().into();
        }
        _ => {}
    }
    // Of several schemas it is held to that of its own kind.
    let of_kind = |kind: &str| {
        let all = schema.as_object().and_then(one_of).into_iter().flatten();
        let mut all = all.map(|v| referred(v, defs).unwrap_or(v));
        all.find(|v| v["type"] == kind).unwrap_or(schema)
    };
    match given {
        Value::Object(fields) => {
            let schema = of_kind("object");
            for (name, field) in fields {
                put_right(field, &schema["properties"][name], defs);
            }
        }
        Value::Array(items) => {
            let schema = of_kind("array");
            for item in items {
                put_right(item, &schema["items"], defs);
            }
        }
        _ => {}
    }
}

/// Whether there may be a text at `schema`; it may where nothing is said.
fn takes_text(schema: &Value, defs: &Map<String, Value>) -> bool {
    let schema = referred(schema, defs).unwrap_or(schema);
    match (&schema["type"], schema.as_object().and_then(one_of)) {
        (Value::String(kind), _) => kind == "string",
        (_, Some(all)) => all.iter().any(|v| takes_text(v, defs)),
        _ => true,
    }
}
