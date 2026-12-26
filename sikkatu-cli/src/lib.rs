// SPDX-License-Identifier: AGPL-3.0-or-later
//! The command line of Sikkatu. Every command becomes one `Call` handed to
//! `sikkatu_ops::dispatch`; the command line only reads its input, sets `actor` and
//! `channel` from its environment and shows the `Reply`.
//!
//! ```text
//! sikkatu call OP [--project DIR] [--args JSON|@FILE|-] [--reason TEXT] [--llm MODE]
//!                 [--dry-run] [--json] [--as-agent]
//! sikkatu GROUP ACTION [--field-name VALUE ...] [the same flags]
//! sikkatu verify | export | fork DIR        (verify.all, export.all, project.fork)
//! sikkatu chat [--project DIR] [--llm MODE] [--input FILE] [--session NAME]
//! sikkatu trace summary [--project DIR] [--session NAME]
//! sikkatu serve [--http ADDRESS] --token-file FILE --projects-dir DIR [--llm MODE]
//! sikkatu mcp [--projects-dir DIR] [--llm MODE] [--wait SECONDS]
//! sikkatu token new FILE
//! ```
//!
//! * `chat` is the dialogue of `sikkatu-agent` (PR 3.6): the replies of the user from the
//!   terminal, or from a file with `--input` (separated by a line `---`); a call the
//!   gates hold for confirmation asks the terminal, and with `--input` nothing confirms.
//!
//! * `trace summary` adds up the trace of a session (PR 4.7): what was done, how long it took
//!   and the tokens spent. The calls of the command line go to the session `cli`, those of
//!   a dialogue to its own. It is no operation: it reads one file and writes no line.
//!
//! * `serve` is the HTTP server of `sikkatu-api` (PR 6.7): it says where it answers on stdout
//!   and writes a line about every request to stderr, until it is stopped. `token new` makes
//!   the file with its token, which nothing here prints.
//!
//! * `mcp` is the server of the Model Context Protocol (PR 6.8), which a client starts for
//!   itself and speaks to through stdin and stdout; everything else it has to say, a refusal
//!   to start too, goes to stderr. The server itself works in a process of its own
//!   (`--worker`), so that a call at work is ended when the client stops the program.
//!
//! * A short command `GROUP ACTION` is the operation `GROUP.ACTION` (a dash in the action
//!   is an underscore). Its flags come from the JSON Schema of the arguments: every
//!   top-level field of a scalar type is `--field-name` (underscores become dashes);
//!   objects and arrays go through `--args`. A value that starts with `@` is read from that
//!   file; `@@` stands for a literal `@`.
//! * The project is `--project`, else the current directory when it holds
//!   `project.json`, else `SIKKATU_PROJECT`.
//! * `actor` is `user` only when stdin and stdout are terminals; `--as-agent` and
//!   `SIKKATU_AS_AGENT=1` lower it, nothing raises it. Only a `user` call gets the terminal
//!   (`/dev/tty`) for a confirmation phrase.
//! * Output: in a terminal the reply in Russian (texts of `data/messages_ru.json`, object
//!   `cli`; the answer of `brief.parse` in words since PR 3.12, and the sheet of a plan);
//!   otherwise, or with `--json`, one line of JSON. A call longer than 5 s prints a
//!   line every 5 s to stderr. The exit code is the reply's.

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use sikkatu_agent::chat::{model_code, model_for, replies, Chat, ChatError, ChatSetup};
use sikkatu_api::{client, new_token, stdio, Server, Settings, Token, ADDRESS};
use sikkatu_ops::{
    dispatch, op_description, random_uuid, utc_now, Actor, Call, CallCode, CallError, Effect, Env,
    LlmMode, OpDef, Registry, Reply, Terminal,
};

/// How often a running call shows that it is still running.
pub const PROGRESS_EVERY: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------- texts

/// The texts of the command line in the language of the call (`data/messages_<lang>.json`,
/// object `cli`, PR 3.17).
fn texts() -> &'static Map<String, Value> {
    sikkatu_ops::lang::TextFile::Messages.value()["cli"]
        .as_object()
        .expect("data/messages_*.json has the object cli")
}

/// The text `key` of the command line with `{name}` parameters filled in.
pub fn text(key: &str, params: &[(&str, &str)]) -> String {
    let mut s = texts()
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(key)
        .to_string();
    for (k, v) in params {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

// ---------------------------------------------------------------- flags from the schema

/// The type of a value given on the command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    Text,
    Integer,
    Number,
    Flag,
}

impl Scalar {
    fn text_key(self) -> &'static str {
        match self {
            Scalar::Text => "kind_string",
            Scalar::Integer => "kind_integer",
            Scalar::Number => "kind_number",
            Scalar::Flag => "kind_boolean",
        }
    }
}

fn kind_of_type(t: &str) -> Option<Scalar> {
    match t {
        "string" => Some(Scalar::Text),
        "integer" => Some(Scalar::Integer),
        "number" => Some(Scalar::Number),
        "boolean" => Some(Scalar::Flag),
        _ => None,
    }
}

fn is_null(s: &Value) -> bool {
    s.get("type").and_then(Value::as_str) == Some("null")
}

/// The scalar type of the schema `s` (inside the schema `root`), or none for an
/// object, an array or anything unclear.
fn scalar_of(root: &Value, s: &Value, depth: u32) -> Option<Scalar> {
    if depth > 8 {
        return None;
    }
    if let Some(r) = s.get("$ref").and_then(Value::as_str) {
        let name = r.strip_prefix("#/$defs/")?;
        return scalar_of(root, root.get("$defs")?.get(name)?, depth + 1);
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(list) = s.get(key).and_then(Value::as_array) {
            let kinds: Vec<Option<Scalar>> = list
                .iter()
                .filter(|b| !is_null(b))
                .map(|b| scalar_of(root, b, depth + 1))
                .collect();
            let first = *kinds.first()?;
            return if kinds.iter().all(|k| *k == first) {
                first
            } else {
                None
            };
        }
    }
    if let Some(values) = s.get("enum").and_then(Value::as_array) {
        if values.iter().all(Value::is_string) {
            return Some(Scalar::Text);
        }
    }
    if s.get("const").is_some_and(Value::is_string) {
        return Some(Scalar::Text);
    }
    match s.get("type") {
        Some(Value::String(t)) => kind_of_type(t),
        Some(Value::Array(ts)) => {
            let ts: Vec<&str> = ts
                .iter()
                .filter_map(Value::as_str)
                .filter(|t| *t != "null")
                .collect();
            match ts.as_slice() {
                [one] => kind_of_type(one),
                _ => None,
            }
        }
        _ => None,
    }
}

/// One flag of a short command.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldFlag {
    /// `--` and the field name with dashes.
    pub flag: String,
    /// The field of the arguments.
    pub field: String,
    pub kind: Scalar,
    pub required: bool,
    pub default: Option<Value>,
}

/// The flags of an operation, and the fields that only `--args` can give.
pub fn flags_of(op: &OpDef) -> (Vec<FieldFlag>, Vec<String>) {
    let schema = (op.schema)();
    let required: Vec<&str> = schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut flags = Vec::new();
    let mut objects = Vec::new();
    for (name, prop) in schema["properties"].as_object().into_iter().flatten() {
        match scalar_of(&schema, prop, 0) {
            Some(kind) => flags.push(FieldFlag {
                flag: format!("--{}", name.replace('_', "-")),
                field: name.clone(),
                kind,
                required: required.contains(&name.as_str()),
                default: prop.get("default").cloned(),
            }),
            None => objects.push(name.clone()),
        }
    }
    (flags, objects)
}

// ---------------------------------------------------------------- help

/// The short command of an operation: `ops.log` is `ops log`; `verify.all` and
/// `export.all` are the shortcuts `verify` and `export`.
pub fn short_command(op: &str) -> String {
    match op {
        "verify.all" => "verify".to_string(),
        "export.all" => "export".to_string(),
        _ => op.replacen('.', " ", 1),
    }
}

fn effect_text(op: &OpDef) -> String {
    op.effect.catalog_text()
}

/// The help of the whole program: how to call it and every operation.
pub fn general_help(registry: &Registry) -> String {
    let mut out = text("usage", &[]);
    out.push('\n');
    for op in registry.ops() {
        out.push_str(&text(
            "command_line",
            &[
                ("command", &short_command(op.name)),
                ("description", op_description(op.name).unwrap_or("")),
            ],
        ));
        out.push('\n');
    }
    out
}

/// The help of one operation: its description, effect and flags.
pub fn op_help(op: &OpDef) -> String {
    let mut out = text(
        "op_header",
        &[
            ("command", &short_command(op.name)),
            ("op", op.name),
            ("description", op_description(op.name).unwrap_or("")),
        ],
    );
    out.push('\n');
    let agent = text(if op.agent { "agent_yes" } else { "agent_no" }, &[]);
    out.push_str(&text(
        "op_effect",
        &[("effect", &effect_text(op)), ("agent", &agent)],
    ));
    out.push('\n');
    let (flags, objects) = flags_of(op);
    out.push_str(&text("flags", &[]));
    out.push('\n');
    if flags.is_empty() {
        out.push_str(&text("no_flags", &[]));
        out.push('\n');
    }
    for f in &flags {
        let note = if f.required {
            text("note_required", &[])
        } else if let Some(d) = &f.default {
            text("note_default", &[("value", &d.to_string())])
        } else {
            String::new()
        };
        out.push_str(&format!(
            "  {} {}{}\n",
            f.flag,
            text(f.kind.text_key(), &[]),
            note
        ));
    }
    if !objects.is_empty() {
        out.push_str(&text(
            "object_fields",
            &[("fields", &objects.join(sikkatu_ops::lang::list_sep()))],
        ));
        out.push('\n');
    }
    out.push_str(&text("common", &[]));
    out.push('\n');
    out
}

// ---------------------------------------------------------------- parsing

/// A command ready to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub call: Call,
    /// `--json`: print the reply as JSON even in a terminal.
    pub json: bool,
    /// `--as-agent`.
    pub as_agent: bool,
}

/// A dialogue to start.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatRequest {
    pub project: String,
    /// `--llm`, as given.
    pub llm: Option<String>,
    /// `--input`: the file of the replies.
    pub input: Option<String>,
    pub session: String,
}

/// The summary of a trace to print (PR 4.7).
#[derive(Clone, Debug, PartialEq)]
pub struct TraceRequest {
    pub project: String,
    pub session: String,
}

/// A server to start (PR 6.7).
#[derive(Clone, Debug, PartialEq)]
pub struct ServeRequest {
    /// `--http`: where it listens.
    pub address: String,
    pub token_file: String,
    pub projects: String,
    /// `--llm`, as given.
    pub llm: Option<String>,
    /// `--detach`: it works in a process of its own, and its log is this file (PR 6.9).
    pub apart: Option<String>,
}

/// A server of MCP to start (PR 6.8).
#[derive(Clone, Debug, PartialEq)]
pub struct McpRequest {
    pub projects: String,
    /// `--llm`, as given.
    pub llm: Option<String>,
    /// `--wait`: how long a tool is waited for.
    pub wait: Option<Duration>,
    /// `--worker`: this process is the server, started by the one the client started.
    pub worker: bool,
}

/// What the command line asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Help(String),
    Run(Request),
    Chat(ChatRequest),
    Trace(TraceRequest),
    Serve(ServeRequest),
    /// `serve --stop`: the address of a server and the file of its token (PR 6.9).
    Stop(String, String),
    Mcp(McpRequest),
    /// The file of a new token.
    NewToken(String),
}

/// What parsing reads besides the arguments.
pub struct Context<'a> {
    pub cwd: PathBuf,
    /// `SIKKATU_PROJECT`.
    pub env_project: Option<String>,
    pub stdin: &'a mut dyn Read,
}

/// A command line that is not understood: the operation, when known, and a
/// `bad-request` (or `unknown-op`).
pub type ParseError = (String, CallError);

fn usage(op: &str, reason: &str, params: &[(&str, String)]) -> ParseError {
    (
        op.to_string(),
        CallError::with_reason(CallCode::BadRequest, reason, params),
    )
}

fn read_file(op: &str, path: &str) -> Result<String, ParseError> {
    std::fs::read_to_string(path).map_err(|_| usage(op, "cli-file", &[("file", path.into())]))
}

/// A value of `kind` from the command line: `@FILE` is read from the file, `@@` stands for
/// a literal `@`. A value that does not parse as its type stays text, and `dispatch`
/// answers `bad-args` naming the field.
fn value_of(op: &str, raw: &str, kind: Scalar) -> Result<Value, ParseError> {
    let text = if let Some(rest) = raw.strip_prefix("@@") {
        format!("@{rest}")
    } else if let Some(path) = raw.strip_prefix('@') {
        read_file(op, path)?
    } else {
        raw.to_string()
    };
    let t = text.trim();
    Ok(match kind {
        Scalar::Text => Value::String(text),
        Scalar::Integer => t
            .parse::<i64>()
            .map(Value::from)
            .or_else(|_| t.parse::<u64>().map(Value::from))
            .unwrap_or(Value::String(text)),
        Scalar::Number => t
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::String(text)),
        Scalar::Flag => match t {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => Value::String(text),
        },
    })
}

/// Parses the arguments of the program (without its name).
pub fn parse(
    args: &[String],
    registry: &Registry,
    ctx: &mut Context,
) -> Result<Command, ParseError> {
    let first = args.first().map(String::as_str);
    if matches!(first, None | Some("-h" | "--help" | "help")) {
        return Ok(Command::Help(general_help(registry)));
    }
    let first = first.unwrap_or_default();
    if first == "chat" {
        return parse_chat(&args[1..], ctx);
    }
    if first == "trace" {
        return parse_trace(&args[1..], ctx);
    }
    if first == "serve" {
        return parse_serve(&args[1..]);
    }
    if first == "mcp" {
        return parse_mcp(&args[1..]);
    }
    if first == "token" {
        return parse_token(&args[1..]);
    }
    // The operation, the rest of the arguments, whether field flags are taken, and the
    // arguments a shortcut gives itself.
    let (op_name, rest, short, mut args_obj) = match first {
        "call" => {
            let op = args
                .get(1)
                .filter(|a| !a.starts_with('-'))
                .ok_or_else(|| usage("", "cli-op-missing", &[]))?;
            (op.clone(), &args[2..], false, Map::new())
        }
        "verify" => ("verify.all".to_string(), &args[1..], true, Map::new()),
        "export" => ("export.all".to_string(), &args[1..], true, Map::new()),
        "fork" => {
            let dir = args
                .get(1)
                .filter(|a| !a.starts_with('-'))
                .ok_or_else(|| usage("project.fork", "cli-fork-dir", &[]))?;
            let mut m = Map::new();
            m.insert("to".into(), Value::String(dir.clone()));
            ("project.fork".to_string(), &args[2..], true, m)
        }
        group => {
            let action = args
                .get(1)
                .filter(|a| !a.starts_with('-'))
                .ok_or_else(|| usage("", "cli-command-unknown", &[("command", group.into())]))?;
            let op = format!("{group}.{}", action.replace('-', "_"));
            (op, &args[2..], true, Map::new())
        }
    };
    let op_def = registry.get(&op_name);
    if short && op_def.is_none() {
        return Err((
            op_name.clone(),
            CallError::new(CallCode::UnknownOp, &[("op", op_name)]),
        ));
    }
    let (fields, _) = op_def.map(flags_of).unwrap_or_default();

    let mut call = Call::new(&op_name);
    let mut json = false;
    let mut as_agent = false;
    let mut given_args: Option<Value> = None;
    let mut i = 0;
    while i < rest.len() {
        let flag = rest[i].as_str();
        let value = |i: usize| {
            rest.get(i + 1)
                .cloned()
                .ok_or_else(|| usage(&op_name, "cli-flag-value", &[("flag", flag.into())]))
        };
        match flag {
            "-h" | "--help" => {
                return match op_def {
                    Some(op) => Ok(Command::Help(op_help(op))),
                    None => Err((
                        op_name.clone(),
                        CallError::new(CallCode::UnknownOp, &[("op", op_name.clone())]),
                    )),
                }
            }
            "--json" => json = true,
            "--as-agent" => as_agent = true,
            "--dry-run" => call.dry_run = true,
            "--project" => {
                call.project = Some(value(i)?);
                i += 1;
            }
            "--reason" => {
                call.reason = Some(value(i)?);
                i += 1;
            }
            "--llm" => {
                call.llm = Some(value(i)?);
                i += 1;
            }
            "--args" => {
                let raw = value(i)?;
                let text = if raw == "-" {
                    let mut s = String::new();
                    ctx.stdin
                        .read_to_string(&mut s)
                        .map_err(|_| usage(&op_name, "cli-stdin", &[]))?;
                    s
                } else if let Some(path) = raw.strip_prefix('@') {
                    read_file(&op_name, path)?
                } else {
                    raw
                };
                let v: Value = serde_json::from_str(&text)
                    .map_err(|_| usage(&op_name, "cli-args-json", &[]))?;
                given_args = Some(v);
                i += 1;
            }
            _ => {
                let field = if short {
                    fields.iter().find(|f| f.flag == flag)
                } else {
                    None
                };
                let Some(f) = field else {
                    return Err(usage(
                        &op_name,
                        "cli-flag-unknown",
                        &[("flag", flag.into())],
                    ));
                };
                let next = rest.get(i + 1).map(String::as_str);
                if f.kind == Scalar::Flag && next.is_none_or(|n| n.starts_with("--")) {
                    args_obj.insert(f.field.clone(), Value::Bool(true));
                } else {
                    let raw = value(i)?;
                    args_obj.insert(f.field.clone(), value_of(&op_name, &raw, f.kind)?);
                    i += 1;
                }
            }
        }
        i += 1;
    }

    // A field named `reason` (operations whose arguments keep the reason) takes the
    // reason of the call unless it was given itself.
    if let (Some(r), true) = (&call.reason, fields.iter().any(|f| f.field == "reason")) {
        args_obj
            .entry("reason".to_string())
            .or_insert_with(|| Value::String(r.clone()));
    }
    call.args = match given_args {
        Some(Value::Object(mut m)) => {
            m.extend(args_obj);
            Value::Object(m)
        }
        Some(other) if args_obj.is_empty() => other,
        Some(_) => return Err(usage(&op_name, "args-not-object", &[])),
        None => Value::Object(args_obj),
    };
    if call.project.is_none() {
        call.project = if ctx.cwd.join("project.json").is_file() {
            Some(ctx.cwd.display().to_string())
        } else {
            ctx.env_project.clone().filter(|p| !p.is_empty())
        };
    }
    Ok(Command::Run(Request {
        call,
        json,
        as_agent,
    }))
}

/// The session of a dialogue that names none.
const MAIN_SESSION: &str = "main";

/// The project of a command that is no operation: the one `given`, else the current
/// directory when it holds `project.json`, else `SIKKATU_PROJECT`.
fn project_of(given: Option<String>, ctx: &Context) -> Option<String> {
    given
        .or_else(|| {
            ctx.cwd
                .join("project.json")
                .is_file()
                .then(|| ctx.cwd.display().to_string())
        })
        .or_else(|| ctx.env_project.clone().filter(|p| !p.is_empty()))
}

/// `sikkatu trace summary` and its flags (PR 4.7).
fn parse_trace(rest: &[String], ctx: &mut Context) -> Result<Command, ParseError> {
    let help = || Ok(Command::Help(format!("{}\n", text("trace_help", &[]))));
    match rest.first().map(String::as_str) {
        Some("summary") => {}
        Some("-h" | "--help") => return help(),
        action => {
            let command = action.map_or("trace".to_string(), |a| format!("trace {a}"));
            return Err(usage(
                "trace",
                "cli-command-unknown",
                &[("command", command)],
            ));
        }
    }
    let mut project = None;
    let mut session = MAIN_SESSION.to_string();
    let mut i = 1;
    while i < rest.len() {
        let flag = rest[i].as_str();
        let value = |i: usize| {
            rest.get(i + 1)
                .cloned()
                .ok_or_else(|| usage("trace", "cli-flag-value", &[("flag", flag.into())]))
        };
        match flag {
            "-h" | "--help" => return help(),
            "--project" => project = Some(value(i)?),
            "--session" => session = value(i)?,
            _ => return Err(usage("trace", "cli-flag-unknown", &[("flag", flag.into())])),
        }
        i += 2;
    }
    let project =
        project_of(project, ctx).ok_or_else(|| usage("trace", "project-required", &[]))?;
    Ok(Command::Trace(TraceRequest { project, session }))
}

/// The flags of `sikkatu chat`.
fn parse_chat(rest: &[String], ctx: &mut Context) -> Result<Command, ParseError> {
    let (mut project, mut llm, mut input) = (None, None, None);
    let mut session = MAIN_SESSION.to_string();
    let mut i = 0;
    while i < rest.len() {
        let flag = rest[i].as_str();
        let value = |i: usize| {
            rest.get(i + 1)
                .cloned()
                .ok_or_else(|| usage("chat", "cli-flag-value", &[("flag", flag.into())]))
        };
        match flag {
            "-h" | "--help" => return Ok(Command::Help(format!("{}\n", text("chat_help", &[])))),
            "--project" => project = Some(value(i)?),
            "--llm" => llm = Some(value(i)?),
            "--input" => input = Some(value(i)?),
            "--session" => session = value(i)?,
            _ => return Err(usage("chat", "cli-flag-unknown", &[("flag", flag.into())])),
        }
        i += 2;
    }
    let project = project_of(project, ctx).ok_or_else(|| usage("chat", "cli-chat-project", &[]))?;
    Ok(Command::Chat(ChatRequest {
        project,
        llm,
        input,
        session,
    }))
}

/// The flags of `sikkatu serve` (PR 6.7).
fn parse_serve(rest: &[String]) -> Result<Command, ParseError> {
    let mut address = ADDRESS.to_string();
    let (mut token_file, mut projects, mut llm, mut apart) = (None, None, None, None);
    let mut stop = false;
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        let of = [("flag", flag.clone())];
        let mut value = || {
            let given = rest.next().cloned();
            given.ok_or_else(|| usage("serve", "cli-flag-value", &of))
        };
        match flag.as_str() {
            "-h" | "--help" => return Ok(Command::Help(format!("{}\n", text("serve_help", &[])))),
            "--http" => address = value()?,
            "--token-file" => token_file = Some(value()?),
            "--projects-dir" => projects = Some(value()?),
            "--llm" => llm = Some(value()?),
            "--detach" => apart = Some(value()?),
            "--stop" => stop = true,
            _ => return Err(usage("serve", "cli-flag-unknown", &of)),
        }
    }
    let need = |given: Option<String>, flag: &str| {
        given.ok_or_else(|| usage("serve", "cli-flag-missing", &[("flag", flag.into())]))
    };
    let token_file = need(token_file, "--token-file")?;
    if stop {
        return Ok(Command::Stop(address, token_file));
    }
    Ok(Command::Serve(ServeRequest {
        address,
        token_file,
        projects: need(projects, "--projects-dir")?,
        llm,
        apart,
    }))
}

/// The flags of `sikkatu mcp` (PR 6.8).
fn parse_mcp(rest: &[String]) -> Result<Command, ParseError> {
    let mut m = McpRequest {
        projects: ".".to_string(),
        llm: None,
        wait: None,
        worker: false,
    };
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        let of = [("flag", flag.clone())];
        let mut value = || {
            let given = rest.next().cloned();
            given.ok_or_else(|| usage("mcp", "cli-flag-value", &of))
        };
        match flag.as_str() {
            "-h" | "--help" => return Ok(Command::Help(format!("{}\n", text("mcp_help", &[])))),
            "--projects-dir" => m.projects = value()?,
            "--llm" => m.llm = Some(value()?),
            "--wait" => {
                let secs = value()?.parse::<u32>();
                let secs = secs.map_err(|_| usage("mcp", "cli-flag-number", &of))?;
                m.wait = Some(Duration::from_secs(secs.into()));
            }
            "--worker" => m.worker = true,
            _ => return Err(usage("mcp", "cli-flag-unknown", &of)),
        }
    }
    Ok(Command::Mcp(m))
}

/// `sikkatu token new FILE` (PR 6.7).
fn parse_token(rest: &[String]) -> Result<Command, ParseError> {
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    let unknown = |command: String| {
        let command = [("command", command)];
        Err(usage("token", "cli-command-unknown", &command))
    };
    match words.as_slice() {
        ["-h" | "--help"] | ["new", "-h" | "--help"] => {
            Ok(Command::Help(format!("{}\n", text("token_help", &[]))))
        }
        ["new", flag, ..] if flag.starts_with('-') => Err(usage(
            "token",
            "cli-flag-unknown",
            &[("flag", (*flag).into())],
        )),
        ["new", file] => Ok(Command::NewToken((*file).to_string())),
        ["new", ..] => Err(usage("token", "cli-token-file", &[])),
        [] => unknown("token".to_string()),
        [other, ..] => unknown(format!("token {other}")),
    }
}

// ---------------------------------------------------------------- output

fn severity_word(s: &str) -> String {
    text(&format!("severity_{s}"), &[])
}

fn render_issues(issues: &[Value], out: &mut String) {
    if issues.is_empty() {
        return;
    }
    let count = |s: &str| issues.iter().filter(|i| i["severity"] == s).count();
    out.push_str(&text(
        "issues",
        &[
            ("errors", &count("error").to_string()),
            ("warnings", &count("warning").to_string()),
        ],
    ));
    out.push('\n');
    for i in issues {
        out.push_str(&format!(
            "  {} {}: {}\n",
            severity_word(i["severity"].as_str().unwrap_or("")),
            i["code"].as_str().unwrap_or(""),
            i["message"].as_str().unwrap_or("")
        ));
        if let Some(h) = i["hint"].as_str().filter(|h| !h.is_empty()) {
            out.push_str(&format!("    {h}\n"));
        }
    }
}

/// The answer of `verify.all`: the checks that ran, those that did not and why, and what
/// was not verified; the findings follow as in every reply.
fn render_verify(result: &Value, out: &mut String) {
    let list = |key: &str| result[key].as_array().map_or(&[][..], Vec::as_slice);
    let run: Vec<&str> = list("checks_run")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    out.push_str(&text(
        "verify_run",
        &[("checks", &run.join(sikkatu_ops::lang::list_sep()))],
    ));
    out.push('\n');
    let skipped: Vec<String> = list("checks_skipped")
        .iter()
        .map(|s| {
            format!(
                "{} ({})",
                s["check"].as_str().unwrap_or(""),
                s["reason"].as_str().unwrap_or("")
            )
        })
        .collect();
    if !skipped.is_empty() {
        out.push_str(&text(
            "verify_skipped",
            &[("checks", &skipped.join(sikkatu_ops::lang::list_sep()))],
        ));
        out.push('\n');
    }
    let not_verified = list("not_verified");
    if !not_verified.is_empty() {
        out.push_str(&text("verify_not_verified", &[]));
        out.push('\n');
        for line in not_verified.iter().filter_map(Value::as_str) {
            out.push_str(&format!("  - {line}\n"));
        }
    }
    if list("issues").is_empty() {
        out.push_str(&text("verify_clean", &[]));
        out.push('\n');
    }
}

/// The answer of `export.all` (its manifest): the files of the release, the checks at
/// the time of the release and whether the core of SikkatuCAD built the IFC file.
fn render_export(result: &Value, out: &mut String) {
    out.push_str(&text("export_head", &[]));
    out.push('\n');
    for f in result["files"].as_array().into_iter().flatten() {
        out.push_str(&text(
            "export_file",
            &[
                ("path", f["path"].as_str().unwrap_or("")),
                ("bytes", &f["bytes"].to_string()),
            ],
        ));
        out.push('\n');
    }
    let v = &result["verify"];
    out.push_str(&text(
        "export_verify",
        &[
            ("errors", &v["errors"].to_string()),
            ("warnings", &v["warnings"].to_string()),
            ("not_verified", &v["not_verified"].to_string()),
        ],
    ));
    out.push('\n');
    let ran = v["checks_run"]
        .as_array()
        .is_some_and(|a| a.iter().any(|c| c == "mesh"));
    let skipped = v["checks_skipped"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["check"] == "mesh"))
        .and_then(|s| s["reason"].as_str());
    if ran {
        out.push_str(&text("export_mesh_ran", &[]));
        out.push('\n');
    } else if skipped == Some("no-cad-view") {
        out.push_str(&text("export_mesh_skipped", &[]));
        out.push('\n');
    }
}

/// The summary of the brief as its lines, and what the brief lacks as words with the
/// questions to ask.
fn render_brief(op: &str, result: &Value, out: &mut String) {
    if op == "brief.summary" {
        out.push_str(result["text"].as_str().unwrap_or(""));
        out.push('\n');
        let hash = result["summary_hash"].as_str().unwrap_or("");
        out.push_str(&text("brief_hash", &[("hash", hash)]));
        out.push('\n');
        return;
    }
    let labels: Vec<&str> = result["blocking"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["label"].as_str())
        .collect();
    if labels.is_empty() {
        out.push_str(&text("brief_complete", &[]));
    } else {
        out.push_str(&text(
            "brief_blocking",
            &[("list", &labels.join(sikkatu_ops::lang::list_sep()))],
        ));
    }
    out.push('\n');
    for q in result["questions"].as_array().into_iter().flatten() {
        out.push_str(&question(q));
        out.push('\n');
    }
    render_issues(result["issues"].as_array().map_or(&[], Vec::as_slice), out);
}

/// The label of a field of the brief (`brief.program`, `site.boundary`), or the field
/// itself when it has none.
fn field_label(path: &str) -> String {
    let key = format!("field_{path}");
    let t = text(&key, &[]);
    if t == key {
        path.to_string()
    } else {
        t
    }
}

/// The field of the brief a field of the answer of the model fills (`missed_by_model`).
fn answer_field(field: &str) -> String {
    match field {
        "plot" => "site.boundary".to_string(),
        "setback_m" => "site.setbacks".to_string(),
        "storey_height_m" => "brief.storey_height_mm".to_string(),
        f => format!("brief.{f}"),
    }
}

/// The answer of `brief.parse` in words (PR 3.12): who read the words, what went into
/// the brief, what the architect proposes, what was not taken, not placed or read into
/// nothing, what the fallback read and the model left out, and the questions.
fn render_parse(result: &Value, out: &mut String) {
    let mut line = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    let list = |key: &str| result[key].as_array().map_or(&[][..], Vec::as_slice);
    if let Some(by) = result["read_by"].as_str() {
        line(text(&format!("parse_by_{by}"), &[]));
    }
    if let Some(why) = result["model_failed"].as_str() {
        line(text("parse_model_failed", &[("reason", why)]));
    }
    let added: Vec<String> = list("facts_added")
        .iter()
        .filter_map(Value::as_str)
        .map(field_label)
        .collect();
    if result["said_again"] == true {
        line(text("parse_said_again", &[]));
    } else if added.is_empty() {
        line(text("parse_nothing", &[]));
    } else {
        line(text(
            "parse_added",
            &[("list", &added.join(sikkatu_ops::lang::list_sep()))],
        ));
    }
    if !list("assumptions").is_empty() {
        line(text("parse_assumptions", &[]));
        for a in list("assumptions") {
            line(text(
                "parse_line",
                &[("text", a["text"].as_str().unwrap_or(""))],
            ));
        }
    }
    if !list("not_taken").is_empty() {
        line(text("parse_not_taken", &[]));
        for n in list("not_taken") {
            line(text(
                "parse_not_taken_line",
                &[
                    ("quote", n["quote"].as_str().unwrap_or("")),
                    ("problem", n["problem"].as_str().unwrap_or("")),
                ],
            ));
        }
    }
    if !list("not_placed").is_empty() {
        line(text("parse_not_placed", &[]));
        for n in list("not_placed").iter().filter_map(Value::as_str) {
            // "link a-b: «words»", "setback_m: «words»", "plot: «words»", "ensuite spc-N: ...".
            let quote = n
                .split_once('\u{00ab}')
                .and_then(|(_, q)| q.rsplit_once('\u{00bb}'))
                .map_or("", |(q, _)| q);
            let s = if n.starts_with("link ") {
                text("parse_not_placed_link", &[("quote", quote)])
            } else if n.starts_with("setback_m:") {
                text("parse_not_placed_setback", &[("quote", quote)])
            } else if n.starts_with("plot:") {
                text("parse_not_placed_plot", &[("quote", quote)])
            } else if let Some(rest) = n.strip_prefix("ensuite ") {
                let id = rest.split(':').next().unwrap_or("");
                text("parse_not_placed_ensuite", &[("id", id)])
            } else {
                text("parse_line", &[("text", n)])
            };
            line(s);
        }
    }
    let unread: Vec<String> = list("unread")
        .iter()
        .filter_map(Value::as_str)
        .map(|u| format!("\u{00ab}{u}\u{00bb}"))
        .collect();
    if !unread.is_empty() {
        line(text(
            "parse_unread",
            &[("list", &unread.join(sikkatu_ops::lang::list_sep()))],
        ));
    }
    let things: Vec<String> = list("things")
        .iter()
        .filter_map(|t| t["quote"].as_str())
        .map(|q| format!("\u{00ab}{q}\u{00bb}"))
        .collect();
    if !things.is_empty() {
        line(text(
            "parse_things",
            &[("list", &things.join(sikkatu_ops::lang::list_sep()))],
        ));
    }
    if !list("missed_by_model").is_empty() {
        line(text("parse_missed", &[]));
        for m in list("missed_by_model") {
            let field = m["field"].as_str().unwrap_or("");
            let label = if field.starts_with("rooms.") {
                text("field_room", &[])
            } else {
                field_label(&answer_field(field))
            };
            line(text(
                "parse_missed_line",
                &[
                    ("label", &label),
                    ("quote", m["quote"].as_str().unwrap_or("")),
                ],
            ));
        }
    }
    if !list("flagged").is_empty() {
        line(text("parse_flagged", &[]));
        for f in list("flagged") {
            line(text(
                "parse_flagged_line",
                &[("text", f["text"].as_str().unwrap_or(""))],
            ));
        }
    }
    if !list("questions").is_empty() {
        line(text("parse_questions", &[]));
        for q in list("questions") {
            line(question(q));
        }
    }
}

/// A question of the brief with its options and the one taken by default.
fn question(q: &Value) -> String {
    let options: Vec<&str> = q["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o["label"].as_str())
        .collect();
    let default = q["default"]
        .as_u64()
        .and_then(|i| options.get(i as usize).copied())
        .unwrap_or("");
    text(
        "brief_question",
        &[
            ("text", q["text"].as_str().unwrap_or("")),
            ("options", &options.join(sikkatu_ops::lang::list_sep())),
            ("default", default),
        ],
    )
}

/// The variants of a plan: the file of the run and one line of each.
fn render_plan(result: &Value, out: &mut String) {
    out.push_str(&text(
        "plan_run",
        &[("file", result["file"].as_str().unwrap_or(""))],
    ));
    out.push('\n');
    for c in result["candidates"].as_array().into_iter().flatten() {
        out.push_str(&text(
            "plan_line",
            &[
                ("id", c["id"].as_str().unwrap_or("")),
                ("explain", c["explain"].as_str().unwrap_or("")),
            ],
        ));
        out.push('\n');
        render_issues(c["issues"].as_array().map_or(&[], Vec::as_slice), out);
    }
    render_sheet(result, out);
}

/// The sheet of a run, to open in SikkatuCAD (PR 3.12).
fn render_sheet(result: &Value, out: &mut String) {
    if let Some(path) = result["sheet"].as_str() {
        out.push_str(&text("plan_sheet", &[("path", path)]));
        out.push('\n');
    }
}

/// The answer of the user to a sheet of variants (PR 3.18): the choice, the marks, the
/// remarks with their places, and the command that builds the variant chosen.
fn render_answer(result: &Value, out: &mut String) {
    let word = |v: &Value| v.as_str().unwrap_or("").to_string();
    let run = word(&result["run"]);
    let choice = match result["choice"].as_str() {
        Some(id) => text("answer_choice", &[("id", id)]),
        None => text("answer_none", &[]),
    };
    let mut lines = vec![format!(
        "{} {choice}",
        text("answer_head", &[("run", &run)])
    )];
    for v in result["variants"].as_array().into_iter().flatten() {
        let score = v["score"]
            .as_i64()
            .map_or_else(|| text("answer_noscore", &[]), |s| s.to_string());
        let remark = v["remark"]
            .as_str()
            .map_or_else(String::new, |r| format!(" — {r}"));
        lines.push(text(
            "answer_line",
            &[
                ("id", &word(&v["id"])),
                ("score", &score),
                ("remark", &remark),
            ],
        ));
    }
    for n in result["notes"].as_array().into_iter().flatten() {
        let level = n["level"]
            .as_str()
            .map(str::to_string)
            .or_else(|| n["storey"].as_i64().map(|s| s.to_string()));
        let room = n["room"]
            .as_str()
            .or(n["near"].as_str())
            .map(str::to_string);
        let place: Vec<String> = level.into_iter().chain(room).collect();
        lines.push(text(
            "answer_note",
            &[
                ("id", &word(&n["variant"])),
                ("place", &place.join(sikkatu_ops::lang::list_sep())),
                ("text", &word(&n["text"])),
            ],
        ));
    }
    if result["stale"] == true {
        lines.push(text("answer_stale", &[]));
    }
    if let Some(id) = result["apply"]["candidate"].as_str() {
        lines.push(text("answer_next", &[("run", &run), ("id", id)]));
    }
    out.push_str(&lines.join("\n"));
    out.push('\n');
}

/// The plan from a sketch: the file of the run, its line, every change in words and the
/// areas as drawn and in the plan.
fn render_sketch_plan(result: &Value, out: &mut String) {
    out.push_str(&text(
        "sketch_run",
        &[("file", result["file"].as_str().unwrap_or(""))],
    ));
    out.push('\n');
    // Square metres as the texts write them: whole without a fraction, else with a comma.
    let num = |v: &Value| {
        let x = v.as_f64().unwrap_or(0.0);
        let mut t = format!("{:.2}", (x * 100.0).round() / 100.0);
        while t.contains('.') && (t.ends_with('0') || t.ends_with('.')) {
            t.pop();
        }
        t.replace('.', ",")
    };
    for c in result["candidates"].as_array().into_iter().flatten() {
        out.push_str(&text(
            "plan_line",
            &[
                ("id", c["id"].as_str().unwrap_or("")),
                ("explain", c["explain"].as_str().unwrap_or("")),
            ],
        ));
        out.push('\n');
        let changes = c["changes"].as_array().map_or(&[][..], Vec::as_slice);
        if !changes.is_empty() {
            out.push_str(&text(
                "sketch_changes",
                &[("n", &changes.len().to_string())],
            ));
            out.push('\n');
            for ch in changes {
                out.push_str(&text(
                    "sketch_change",
                    &[("text", ch["text"].as_str().unwrap_or(""))],
                ));
                out.push('\n');
            }
        }
        let areas = c["areas"].as_array().map_or(&[][..], Vec::as_slice);
        if !areas.is_empty() {
            out.push_str(&text("sketch_areas", &[]));
            out.push('\n');
            for a in areas {
                let name = a["name"].as_str().unwrap_or("").to_string();
                let name = if name.is_empty() {
                    a["id"].as_str().unwrap_or("").to_string()
                } else {
                    name
                };
                out.push_str(&text(
                    "sketch_area",
                    &[
                        ("name", &name),
                        ("storey", &a["storey"].to_string()),
                        ("sketch", &num(&a["sketch_m2"])),
                        ("model", &num(&a["model_m2"])),
                        ("net", &num(&a["net_m2"])),
                    ],
                ));
                out.push('\n');
            }
        }
        render_issues(c["issues"].as_array().map_or(&[], Vec::as_slice), out);
    }
    render_sheet(result, out);
}

fn names(v: &Value) -> String {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(sikkatu_ops::lang::list_sep())
}

fn stage_word(stage: &str) -> String {
    sikkatu_ops::lang::TextFile::Messages.value()["stages"]
        .get(stage)
        .and_then(Value::as_str)
        .unwrap_or(stage)
        .to_string()
}

/// Where the project stands: the stage, the checks, what is stale, the runs of the plan
/// and the gates.
fn render_status(result: &Value, out: &mut String) {
    let stage = stage_word(result["stage"].as_str().unwrap_or(""));
    out.push_str(&text("status_stage", &[("stage", &stage)]));
    out.push('\n');
    // A broken project (PR 3.10): why, and the snapshots to go back to.
    if result["stage"] == "broken" {
        let snaps: Vec<String> = result["snapshots"]
            .as_array()
            .into_iter()
            .flatten()
            .map(Value::to_string)
            .collect();
        out.push_str(&text(
            "status_broken",
            &[
                (
                    "message",
                    result["broken"]["message"].as_str().unwrap_or(""),
                ),
                ("list", &snaps.join(sikkatu_ops::lang::list_sep())),
            ],
        ));
        out.push('\n');
        return;
    }
    let i = &result["issues"];
    out.push_str(&text(
        "status_issues",
        &[
            ("errors", &i["errors"].to_string()),
            ("warnings", &i["warnings"].to_string()),
        ],
    ));
    out.push('\n');
    if result["stale"].as_array().is_some_and(|a| !a.is_empty()) {
        out.push_str(&text("status_stale", &[("list", &names(&result["stale"]))]));
        out.push('\n');
    }
    let runs: Vec<String> = result["plan_runs"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| r["run"].as_str().unwrap_or("").to_string())
        .collect();
    if !runs.is_empty() {
        out.push_str(&text(
            "status_runs",
            &[("list", &runs.join(sikkatu_ops::lang::list_sep()))],
        ));
        out.push('\n');
    }
    if result["geology_draft"].as_bool() == Some(true) {
        out.push_str(&text("status_geology_draft", &[]));
        out.push('\n');
    }
    for q in result["brief"]["questions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        out.push_str(&format!("\u{2014} {}\n", q["text"].as_str().unwrap_or("")));
    }
    out.push_str(&text(
        "status_open",
        &[("list", &names(&result["gates"]["open"]))],
    ));
    out.push('\n');
    for c in result["gates"]["closed"].as_array().into_iter().flatten() {
        out.push_str(&text(
            "status_closed",
            &[
                ("op", c["op"].as_str().unwrap_or("")),
                ("codes", &names(&c["codes"])),
            ],
        ));
        out.push('\n');
    }
}

/// A report read from its PDF: the pages, the draft and every discrepancy in its words.
fn render_geology_read(result: &Value, out: &mut String) {
    let d = &result["draft"];
    let count = |v: &Value| v.as_array().map_or(0, Vec::len).to_string();
    let samples: usize = d["boreholes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| b["samples"].as_array().map_or(0, Vec::len))
        .sum();
    let draft_file = result["draft_file"].as_str().unwrap_or("");
    out.push_str(&text(
        "geology_read",
        &[
            ("file", result["file"].as_str().unwrap_or("")),
            ("pages", &result["pages"].to_string()),
            ("scans", &count(&result["scans"])),
            ("requests", &result["requests"].to_string()),
            ("draft_file", draft_file),
            ("boreholes", &count(&d["boreholes"])),
            ("samples", &samples.to_string()),
            ("layers", &count(&d["layers"])),
        ],
    ));
    out.push('\n');
    let list = result["discrepancies"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if list.is_empty() {
        out.push_str(&text("geology_read_none", &[("draft_file", draft_file)]));
        out.push('\n');
        return;
    }
    out.push_str(&text(
        "geology_read_head",
        &[("n", &list.len().to_string())],
    ));
    out.push('\n');
    for x in &list {
        out.push_str(&text(
            "geology_read_line",
            &[("text", x["text"].as_str().unwrap_or(""))],
        ));
        out.push('\n');
    }
}

/// The projects of a directory, one a line.
fn render_list(result: &Value, out: &mut String) {
    let all = result["projects"].as_array().cloned().unwrap_or_default();
    if all.is_empty() {
        out.push_str(&text(
            "list_empty",
            &[("dir", result["dir"].as_str().unwrap_or(""))],
        ));
        out.push('\n');
    }
    for p in all {
        let name = p["name"].as_str().unwrap_or("");
        let line = if p.get("error").is_some() {
            text("list_bad", &[("name", name)])
        } else {
            text(
                "list_line",
                &[
                    ("name", name),
                    ("title", p["title"].as_str().unwrap_or("")),
                    ("stage", &stage_word(p["stage"].as_str().unwrap_or(""))),
                    ("updated_at", p["updated_at"].as_str().unwrap_or("")),
                ],
            )
        };
        out.push_str(&line);
        out.push('\n');
    }
}

/// The replay of the journal: how far it went and whether it stopped at a hand edit.
fn render_replay(result: &Value, out: &mut String) {
    out.push_str(&text(
        "replay_done",
        &[
            ("lines", &result["lines"].to_string()),
            ("repeated", &result["repeated"].to_string()),
        ],
    ));
    out.push('\n');
    if let Some(seq) = result["stopped"]["seq"].as_u64() {
        out.push_str(&text("replay_stopped", &[("seq", &seq.to_string())]));
        out.push('\n');
    }
}

/// The reply in Russian, as a terminal shows it.
pub fn render(reply: &Reply) -> String {
    let v = serde_json::to_value(reply).expect("a reply is JSON");
    let op = v["op"].as_str().unwrap_or("");
    let mut out = String::new();
    if reply.ok {
        let head = if reply.dry_run == Some(true) {
            text("dry_run", &[("op", op)])
        } else if let Some(seq) = reply.seq {
            text("ok", &[("op", op), ("seq", &seq.to_string())])
        } else {
            text("ok_no_seq", &[("op", op)])
        };
        out.push_str(&head);
        out.push('\n');
        let result = &v["result"];
        if op == "ops.catalog" {
            for o in result["ops"].as_array().into_iter().flatten() {
                out.push_str(&text(
                    "catalog_line",
                    &[
                        ("op", o["op"].as_str().unwrap_or("")),
                        ("description", o["description"].as_str().unwrap_or("")),
                        ("effect", o["effect"].as_str().unwrap_or("")),
                    ],
                ));
                out.push('\n');
            }
        } else if op == "verify.all" {
            render_verify(result, &mut out);
        } else if op == "export.all" {
            render_export(result, &mut out);
        } else if op == "brief.summary" || op == "brief.missing" {
            render_brief(op, result, &mut out);
        } else if op == "brief.parse" {
            render_parse(result, &mut out);
        } else if op == "plan.generate" {
            render_plan(result, &mut out);
        } else if op == "plan.from_sketch" {
            render_sketch_plan(result, &mut out);
        } else if op == "answer.read" {
            render_answer(result, &mut out);
        } else if op == "project.status" {
            render_status(result, &mut out);
        } else if op == "geology.read" {
            render_geology_read(result, &mut out);
        } else if op == "project.list" {
            render_list(result, &mut out);
        } else if op == "ops.replay" {
            render_replay(result, &mut out);
        } else if op == "mep.explain" {
            let lines = result["lines"].as_array().into_iter().flatten();
            for l in lines.filter_map(Value::as_str) {
                out.push_str(l);
                out.push('\n');
            }
        } else if !result.is_null() {
            out.push_str(&serde_json::to_string_pretty(result).unwrap_or_default());
            out.push('\n');
        }
        render_issues(v["issues"].as_array().map_or(&[], Vec::as_slice), &mut out);
    } else {
        let e = &v["error"];
        out.push_str(&text(
            "failed",
            &[("op", op), ("message", e["message"].as_str().unwrap_or(""))],
        ));
        out.push('\n');
        render_issues(e["issues"].as_array().map_or(&[], Vec::as_slice), &mut out);
    }
    out
}

/// Runs `f`, telling `sink` every `every` that `op` is still running.
pub fn with_progress<T>(
    op: &str,
    every: Duration,
    mut sink: impl FnMut(String) + Send + 'static,
    f: impl FnOnce() -> T,
) -> T {
    let (tx, rx) = mpsc::channel::<()>();
    let op = op.to_string();
    let start = Instant::now();
    let ticker = thread::spawn(move || {
        while let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(every) {
            let secs = start.elapsed().as_secs().to_string();
            sink(text("progress", &[("op", &op), ("secs", &secs)]));
        }
    });
    let out = f();
    drop(tx);
    let _ = ticker.join();
    out
}

// ---------------------------------------------------------------- the terminal

/// The terminal of a `user` call: the confirmation phrase is read from `/dev/tty`.
pub struct Tty {
    file: File,
}

impl Tty {
    /// `/dev/tty`, when this process has one.
    pub fn open() -> Option<Tty> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty")
            .ok()
            .map(|file| Tty { file })
    }
}

/// The name of the project directory, as the confirmation phrase uses it.
pub fn project_name(project: &Path) -> String {
    let p = project
        .canonicalize()
        .unwrap_or_else(|_| project.to_path_buf());
    p.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| p.display().to_string())
}

/// The phrase that confirms a call with `effect` on `project`.
pub fn confirm_phrase(effect: Effect, project: &Path) -> String {
    let key = if effect == Effect::Irreversible {
        "phrase_irreversible"
    } else {
        "phrase_destructive"
    };
    text(key, &[("name", &project_name(project))])
}

impl Terminal for Tty {
    fn confirm(&self, op: &str, effect: Effect, project: &Path) -> bool {
        let phrase = confirm_phrase(effect, project);
        let what_key = if effect == Effect::Irreversible {
            "confirm_irreversible"
        } else {
            "confirm_destructive"
        };
        let what = text(
            what_key,
            &[
                ("op", op),
                ("description", op_description(op).unwrap_or("")),
                ("project", &project.display().to_string()),
            ],
        );
        let ask = text("confirm_ask", &[("phrase", &phrase)]);
        let mut w = &self.file;
        if writeln!(w, "{what}\n{ask}").is_err() {
            return false;
        }
        let mut line = String::new();
        if BufReader::new(&self.file).read_line(&mut line).is_err() {
            return false;
        }
        line.trim_end_matches(['\n', '\r']) == phrase
    }
}

// ---------------------------------------------------------------- the dialogue

fn chat_text(key: &str, params: &[(&str, &str)]) -> String {
    sikkatu_agent::texts::text(key, params)
}

fn chat_exit(e: &ChatError) -> i32 {
    match e {
        ChatError::Model(m) => model_code(m).exit_code(),
        ChatError::Budget(_) => CallCode::LlmBudgetExhausted.exit_code(),
        ChatError::Call(_) => CallCode::OpFailed.exit_code(),
        ChatError::Session(_) => CallCode::Internal.exit_code(),
    }
}

/// The language of the project at `dir` (PR 3.17); Russian without one that reads.
fn project_lang(dir: Option<&str>) -> sikkatu_ops::lang::Lang {
    dir.and_then(|d| std::fs::read_to_string(Path::new(d).join("project.json")).ok())
        .and_then(|t| project_text_lang(&t))
        .unwrap_or(sikkatu_ops::lang::Lang::Ru)
}

/// The language of a project file's text, read without the whole model: `brief.lang`, or
/// the language of the names of its rooms.
fn project_text_lang(text: &str) -> Option<sikkatu_ops::lang::Lang> {
    let v: Value = serde_json::from_str(text).ok()?;
    if let Some(l) = v["brief"]["lang"]
        .as_str()
        .and_then(sikkatu_ops::lang::Lang::parse)
    {
        return Some(l);
    }
    let names: String = v["brief"]["program"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["name"].as_str())
        .collect();
    Some(if names.chars().any(char::is_alphabetic) {
        sikkatu_ops::lang::Lang::of(&names)
    } else {
        sikkatu_ops::lang::Lang::Ru
    })
}

/// Prints the summary of the trace of a session (PR 4.7); without such a trace says which
/// sessions have one.
pub fn run_trace(t: &TraceRequest) -> i32 {
    let root = PathBuf::from(&t.project);
    let _lang = sikkatu_ops::lang::Scope::enter(project_lang(Some(&t.project)));
    let (out, code) = if sikkatu_ops::lock::is_project(&root) {
        match sikkatu_agent::trace::of_project(&root, &t.session) {
            Ok(summary) => (summary, 0),
            Err(why) => (format!("{why}\n"), CallCode::BadRequest.exit_code()),
        }
    } else {
        let e = CallError::new(CallCode::ProjectNotFound, &[("project", t.project.clone())]);
        (format!("{}\n", e.message), e.code.exit_code())
    };
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    code
}

/// Runs a dialogue: the replies of `--input`, or lines of the terminal until an empty
/// one. The transcript of `--input` is what `sikkatu_agent::run_dialogue` gives.
pub fn run_chat(c: &ChatRequest) -> i32 {
    let root = PathBuf::from(&c.project);
    let _lang = sikkatu_ops::lang::Scope::enter(project_lang(Some(&c.project)));
    let mode = match &c.llm {
        Some(s) => match LlmMode::parse(s) {
            Some(m) => m,
            None => {
                let e = CallError::with_reason(CallCode::BadRequest, "llm-invalid", &[]);
                println!("{}", e.message);
                return e.code.exit_code();
            }
        },
        // A broken inputs/local/llm.json says what is wrong with it (PR 3.10), not
        // that the dialogue has no model.
        None => match sikkatu_ops::llm::resolve_mode(None, &root) {
            Ok(m) => m,
            Err(e) => {
                println!("{}", e.message);
                return e.code.exit_code();
            }
        },
    };
    let interactive = c.input.is_none() && io::stdin().is_terminal() && io::stdout().is_terminal();
    let tty = if interactive { Tty::open() } else { None };
    let client = match model_for(&mode, &root, utc_now) {
        Ok(m) => m,
        Err(e) => {
            println!("{e}");
            return chat_exit(&e);
        }
    };
    let setup = ChatSetup {
        root: root.clone(),
        session: c.session.clone(),
        llm: Some(mode),
        clock: utc_now,
        uuid: random_uuid,
        terminal: tty.as_ref().map(|t| t as &dyn Terminal),
        suanpan: sikkatu_ops::second::installed(),
        cad: sikkatu_ops::exchange::home_link(),
    };
    let mut chat = match Chat::open(setup, client) {
        Ok(ch) => ch,
        Err(e) => {
            println!("{e}");
            return chat_exit(&e);
        }
    };
    let mut stdout = io::stdout();
    let say = |lines: &[String], out: &mut io::Stdout| {
        for l in lines {
            let _ = writeln!(out, "{l}");
        }
        let _ = out.flush();
    };
    // A turn cut off last time is closed first (PR 3.11).
    if !chat.recovered().is_empty() {
        say(chat.recovered(), &mut stdout);
        let _ = writeln!(stdout);
    }
    match &c.input {
        Some(file) => {
            let words = match std::fs::read_to_string(file) {
                Ok(t) => replies(&t),
                Err(_) => {
                    let e = CallError::with_reason(
                        CallCode::BadRequest,
                        "cli-file",
                        &[("file", file.clone())],
                    );
                    println!("{}", e.message);
                    return e.code.exit_code();
                }
            };
            for (i, w) in words.iter().enumerate() {
                if i > 0 {
                    let _ = writeln!(stdout);
                }
                // Each turn speaks the language of its words to the project (PR 3.17).
                let _turn = sikkatu_ops::lang::Scope::enter(chat.lang_for(w));
                let _ = writeln!(stdout, "{}", chat_text("you", &[("text", w)]));
                match chat.turn(w) {
                    Ok(lines) => say(&lines, &mut stdout),
                    Err(e) => {
                        let _ = writeln!(stdout, "{e}");
                        return chat_exit(&e);
                    }
                }
            }
        }
        None => {
            if interactive {
                let stage = chat.stage().unwrap_or_default();
                let _ = writeln!(
                    stdout,
                    "{}",
                    chat_text(
                        "hello",
                        &[
                            ("project", &root.display().to_string()),
                            ("stage", &sikkatu_agent::texts::stage_name(&stage)),
                        ],
                    )
                );
            }
            let stdin = io::stdin();
            loop {
                let _now = sikkatu_ops::lang::Scope::enter(project_lang(Some(&c.project)));
                if interactive {
                    let _ = write!(stdout, "{}", chat_text("prompt", &[]));
                    let _ = stdout.flush();
                }
                let mut line = String::new();
                if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                let _turn = sikkatu_ops::lang::Scope::enter(chat.lang_for(line.trim()));
                // A model on the user's server may take minutes: the user is told it
                // works (PR 3.11).
                if interactive {
                    let _ = writeln!(stdout, "{}", chat_text("waiting", &[]));
                    let _ = stdout.flush();
                }
                match chat.turn(line.trim()) {
                    Ok(lines) => say(&lines, &mut stdout),
                    Err(e) => {
                        let _ = writeln!(stdout, "{e}");
                        if !interactive {
                            return chat_exit(&e);
                        }
                    }
                }
            }
        }
    }
    0
}

// ---------------------------------------------------------------- the servers

/// How many lines of the log may wait to be written.
const LOG_LINES: usize = 1000;

/// What a server of the projects in the directory `projects` is started with, `--llm` as
/// given. Its log goes to stderr; what comes back beside is closed once that is written to the
/// end.
fn settings(
    projects: &str,
    llm: Option<&str>,
) -> Result<(Settings, mpsc::Receiver<()>), CallError> {
    let mut settings = Settings::new(projects);
    settings.cad = sikkatu_ops::exchange::home_link();
    if let Some(mode) = llm {
        let mode = LlmMode::parse(mode)
            .ok_or_else(|| CallError::with_reason(CallCode::BadRequest, "llm-invalid", &[]))?;
        settings.llm = Some(mode);
    }
    // The log is written apart: one that nobody reads (a pipe left by the program that
    // started the server) fills up and loses lines, and holds no call.
    let (lines, written) = mpsc::sync_channel::<String>(LOG_LINES);
    let (writes, logged) = mpsc::channel();
    thread::spawn(move || {
        for line in written {
            let _ = writeln!(io::stderr(), "{line}");
        }
        drop(writes);
    });
    settings.log = Box::new(move |line| {
        let _ = lines.try_send(line.to_string());
    });
    Ok((settings, logged))
}

/// The server `s` asks for, listening already (PR 6.7).
fn listen(s: &ServeRequest) -> Result<Server, CallError> {
    let token = Token::read(Path::new(&s.token_file))?;
    let (mut settings, _) = settings(&s.projects, s.llm.as_deref())?;
    settings.leave = Box::new(|| process::exit(0));
    // What the package of Operit calls the program it brought.
    settings.package = std::env::var("SIKKATU_PACKAGE").ok();
    Server::bind(&s.address, token, settings)
}

/// The largest log a server that works by itself goes on with, bytes: a larger one is put
/// aside as `FILE.old`.
const LOG_MAX: u64 = 1024 * 1024;

/// Starts the server `s` asks for in a process of its own, with the log `log`, and waits until
/// it answers (PR 6.9). One that answers there already is as good: whoever needs a server
/// need not know whether there is one. Gives back where it answers.
///
/// The process is of another group than this one, so it outlives the shell that this one was
/// started from.
fn serve_apart(s: &ServeRequest, log: &str) -> Result<String, CallError> {
    let token = Token::read(Path::new(&s.token_file))?;
    if let Some(url) = answers_already(s, &token)? {
        return Ok(url);
    }
    let failed = |path: &str, e: &io::Error| {
        let params = [("path", path.to_string()), ("detail", e.to_string())];
        CallError::with_reason(CallCode::BadRequest, "cannot-write", &params)
    };
    if std::fs::metadata(log).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::rename(log, format!("{log}.old"));
    }
    let to = OpenOptions::new().create(true).append(true).open(log);
    let to = to.map_err(|e| failed(log, &e))?;
    let mut server = std::env::current_exe()
        .map(process::Command::new)
        .map_err(|e| failed("sikkatu", &e))?;
    server
        .args(["serve", "--http", &s.address])
        .args(["--token-file", &s.token_file])
        .args(["--projects-dir", &s.projects])
        .args(s.llm.iter().flat_map(|mode| ["--llm", mode]))
        .stdin(process::Stdio::null())
        .stdout(process::Stdio::piped())
        .stderr(to)
        .process_group(0);
    let mut server = server.spawn().map_err(|e| failed("sikkatu", &e))?;
    let mut ready = String::new();
    let said = server.stdout.take().expect("a pipe");
    let _ = BufReader::new(said).read_line(&mut ready);
    if let Some(at) = ready.find("http://") {
        let of = |c: char| c.is_ascii_hexdigit() || ":/[].thp".contains(c);
        let url: String = ready[at..].chars().take_while(|c| of(*c)).collect();
        return Ok(url.trim_end_matches('.').to_string());
    }
    // It ended instead. Another may have been started meanwhile; else what was in its way is
    // in ours too.
    let _ = server.wait();
    if let Some(url) = answers_already(s, &token)? {
        return Ok(url);
    }
    listen(s)?;
    Err(CallError::new(
        CallCode::Internal,
        &[("reason", "the server ended at once".to_string())],
    ))
}

/// Where the server of `s` answers, if there is one already.
fn answers_already(s: &ServeRequest, token: &Token) -> Result<Option<String>, CallError> {
    let Ok((200, reply)) = client::ask(&s.address, token, "GET", "/projects") else {
        return Ok(None);
    };
    let theirs = reply["result"]["dir"].as_str().unwrap_or("");
    let whole = |dir: &str| std::fs::canonicalize(dir).ok();
    if whole(theirs) == whole(&s.projects) {
        return Ok(Some(format!("http://{}", s.address)));
    }
    let params = [("address", s.address.clone()), ("dir", theirs.to_string())];
    Err(CallError::with_reason(
        CallCode::BadRequest,
        "serve-other",
        &params,
    ))
}

/// Ends the server at `address` whose token is in `file` (PR 6.9), and waits until it is gone:
/// the next one may be started at once.
fn stop_server(address: &str, file: &str) -> Result<(), CallError> {
    let token = Token::read(Path::new(file))?;
    match client::ask(address, &token, "POST", "/stop") {
        Ok((200, _)) => {
            for _ in 0..100 {
                if client::ask(address, &token, "GET", "/health").is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Ok(())
        }
        // It is at work.
        Ok((409, reply)) => {
            let op = reply["error"]["data"]["op"].as_str().unwrap_or("");
            let op = [("op", op.to_string())];
            Err(CallError::with_reason(
                CallCode::BadRequest,
                "serve-busy",
                &op,
            ))
        }
        _ => {
            let address = [("address", address.to_string())];
            Err(CallError::with_reason(
                CallCode::BadRequest,
                "serve-none",
                &address,
            ))
        }
    }
}

/// Serves the client that started this program as `sikkatu ARGS` (PR 6.8); gives back the
/// exit code.
fn run_mcp(m: &McpRequest, args: &[String]) -> i32 {
    let typed = io::stdin().is_terminal();
    // A person at a terminal has one process to stop, and is told what this is.
    if typed {
        let _ = writeln!(io::stderr(), "{}", text("mcp_terminal", &[]));
    } else if !m.worker {
        let apart = std::env::current_exe().and_then(|program| {
            let mut server = process::Command::new(program);
            stdio::apart(server.args(args).arg("--worker"))
        });
        if let Ok(code) = apart {
            return code;
        }
        // Without a process for it the server works here.
    }
    let served = settings(&m.projects, m.llm.as_deref()).and_then(|(mut settings, logged)| {
        if let Some(wait) = m.wait {
            settings.limits.tool = wait;
        }
        let served = stdio::serve(settings, io::stdin().lock(), io::stdout());
        // The log is written beside the answers, so its last lines may still be on their way.
        let _ = logged.recv_timeout(stdio::LOG_ENDS);
        served
    });
    served.map_or_else(|e| refuse_mcp(&e), |()| 0)
}

/// Says on stderr why there is no server of MCP: stdout is of the protocol alone.
fn refuse_mcp(e: &CallError) -> i32 {
    let _ = writeln!(io::stderr(), "{}", e.message);
    e.code.exit_code()
}

fn say(line: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}

// ---------------------------------------------------------------- the program

/// Runs the program with `args` (without its name); returns the exit code.
pub fn main_with(args: &[String]) -> i32 {
    let json_out = args.iter().any(|a| a == "--json") || !io::stdout().is_terminal();
    let mut stdin = io::stdin();
    let mut ctx = Context {
        cwd: std::env::current_dir().unwrap_or_default(),
        env_project: std::env::var("SIKKATU_PROJECT").ok(),
        stdin: &mut stdin,
    };
    let mut project: Option<String> = None;
    let reply = match parse(args, Registry::standard(), &mut ctx) {
        Ok(Command::Help(h)) => {
            print!("{h}");
            return 0;
        }
        Ok(Command::Chat(c)) => return run_chat(&c),
        Ok(Command::Trace(t)) => return run_trace(&t),
        Ok(Command::Serve(s)) if s.apart.is_some() => {
            let log = s.apart.as_deref().unwrap_or_default();
            match serve_apart(&s, log) {
                Ok(url) => {
                    let stop = format!(
                        "sikkatu serve --stop --http {} --token-file {}",
                        url.trim_start_matches("http://"),
                        s.token_file
                    );
                    let with = [("url", url), ("dir", s.projects), ("stop", stop)];
                    let with = with.each_ref().map(|(k, v)| (*k, v.as_str()));
                    say(&text("serve_apart", &with));
                    return 0;
                }
                Err(e) => Reply::failure("serve", e),
            }
        }
        Ok(Command::Stop(address, file)) => match stop_server(&address, &file) {
            Ok(()) => {
                say(&text("serve_stopped", &[]));
                return 0;
            }
            Err(e) => Reply::failure("serve", e),
        },
        Ok(Command::Serve(s)) => match listen(&s) {
            Ok(server) => {
                let ready = [("url", server.url()), ("dir", s.projects)];
                let ready = ready.each_ref().map(|(k, v)| (*k, v.as_str()));
                say(&text("serve_ready", &ready));
                server.run()
            }
            Err(e) => Reply::failure("serve", e),
        },
        Ok(Command::Mcp(m)) => return run_mcp(&m, args),
        Ok(Command::NewToken(file)) => match new_token(Path::new(&file)) {
            Ok(()) => {
                say(&text("token_done", &[("file", &file)]));
                return 0;
            }
            Err(e) => Reply::failure("token", e),
        },
        Ok(Command::Run(r)) => {
            project.clone_from(&r.call.project);
            let mut env = Env::cli(r.as_agent);
            let tty = if env.actor == Actor::User {
                Tty::open()
            } else {
                None
            };
            env.terminal = tty.as_ref().map(|t| t as &dyn Terminal);
            with_progress(
                &r.call.op,
                PROGRESS_EVERY,
                |line| eprintln!("{line}"),
                || dispatch(&r.call, &env),
            )
        }
        Err((op, e)) if op == "mcp" => return refuse_mcp(&e),
        Err((op, e)) => Reply::failure(&op, e),
    };
    // The answer is written in the language of the project as the call left it (PR 3.17).
    let _lang = sikkatu_ops::lang::Scope::enter(project_lang(project.as_deref()));
    let out = if json_out {
        format!("{}\n", reply.to_json())
    } else {
        render(&reply)
    };
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    reply.exit_code()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str]) -> Result<Command, ParseError> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut stdin = io::empty();
        let mut ctx = Context {
            cwd: PathBuf::from("/nonexistent"),
            env_project: Some("/env/project".into()),
            stdin: &mut stdin,
        };
        parse(&args, Registry::standard(), &mut ctx)
    }

    fn call_of(args: &[&str]) -> Call {
        match parse_args(args).unwrap() {
            Command::Run(r) => r.call,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn chat_takes_its_own_flags() {
        let c = parse_args(&["chat", "--llm", "off", "--input", "c01.in"]).unwrap();
        assert_eq!(
            c,
            Command::Chat(ChatRequest {
                project: "/env/project".into(),
                llm: Some("off".into()),
                input: Some("c01.in".into()),
                session: "main".into(),
            })
        );
        let (op, e) = parse_args(&["chat", "--as-agent"]).unwrap_err();
        assert_eq!(
            (op.as_str(), &e.data["reason"]),
            ("chat", &serde_json::json!("cli-flag-unknown"))
        );
        assert!(matches!(
            parse_args(&["chat", "--help"]).unwrap(),
            Command::Help(_)
        ));
    }

    #[test]
    fn trace_summary_takes_its_own_flags() {
        let of = |project: &str, session: &str| {
            Command::Trace(TraceRequest {
                project: project.into(),
                session: session.into(),
            })
        };
        assert_eq!(
            parse_args(&["trace", "summary"]).unwrap(),
            of("/env/project", "main")
        );
        assert_eq!(
            parse_args(&["trace", "summary", "--session", "cli", "--project", "p"]).unwrap(),
            of("p", "cli")
        );
        for args in [
            vec!["trace", "--help"],
            vec!["trace", "summary", "--session", "cli", "-h"],
        ] {
            assert_eq!(
                parse_args(&args).unwrap(),
                Command::Help(format!("{}\n", text("trace_help", &[])))
            );
        }
        for (args, reason) in [
            (vec!["trace"], "cli-command-unknown"),
            (vec!["trace", "show"], "cli-command-unknown"),
            (vec!["trace", "summary", "--session"], "cli-flag-value"),
            (vec!["trace", "summary", "--llm", "off"], "cli-flag-unknown"),
        ] {
            let (op, e) = parse_args(&args).unwrap_err();
            assert_eq!(
                (op.as_str(), &e.data["reason"]),
                ("trace", &serde_json::json!(reason)),
                "{args:?}"
            );
        }
    }

    #[test]
    fn serve_and_token_take_their_own_flags() {
        let of = |address: &str, llm: Option<&str>| {
            Command::Serve(ServeRequest {
                address: address.into(),
                token_file: "t".into(),
                projects: "p".into(),
                llm: llm.map(str::to_string),
                apart: None,
            })
        };
        let must = ["serve", "--token-file", "t", "--projects-dir", "p"];
        assert_eq!(parse_args(&must).unwrap(), of("127.0.0.1:8790", None));
        let more = [&must[..], &["--http", "[::1]:1", "--llm", "off"]].concat();
        assert_eq!(parse_args(&more).unwrap(), of("[::1]:1", Some("off")));
        let apart = parse_args(&[&must[..], &["--detach", "l"]].concat());
        let Command::Serve(apart) = apart.unwrap() else {
            panic!("a server")
        };
        assert_eq!(apart.apart.as_deref(), Some("l"));
        assert_eq!(
            parse_args(&["serve", "--stop", "--token-file", "t"]).unwrap(),
            Command::Stop("127.0.0.1:8790".into(), "t".into())
        );
        assert_eq!(
            parse_args(&["token", "new", "t"]).unwrap(),
            Command::NewToken("t".into())
        );
        for (args, key) in [
            (vec!["serve", "--help"], "serve_help"),
            (vec!["token", "-h"], "token_help"),
            (vec!["token", "new", "--help"], "token_help"),
        ] {
            let help = Command::Help(format!("{}\n", text(key, &[])));
            assert_eq!(parse_args(&args).unwrap(), help, "{args:?}");
        }
        for (args, reason) in [
            (vec!["serve"], "cli-flag-missing"),
            (vec!["serve", "--token-file", "t"], "cli-flag-missing"),
            (vec!["serve", "--projects-dir", "p"], "cli-flag-missing"),
            (vec!["serve", "--http"], "cli-flag-value"),
            (vec!["serve", "--detach"], "cli-flag-value"),
            (vec!["serve", "--stop"], "cli-flag-missing"),
            (vec!["serve", "--project", "p"], "cli-flag-unknown"),
            (vec!["token"], "cli-command-unknown"),
            (vec!["token", "show"], "cli-command-unknown"),
            (vec!["token", "new"], "cli-token-file"),
            (vec!["token", "new", "a", "b"], "cli-token-file"),
            (vec!["token", "new", "--force"], "cli-flag-unknown"),
        ] {
            let (op, e) = parse_args(&args).unwrap_err();
            assert_eq!((op.as_str(), e.code), (args[0], CallCode::BadRequest));
            assert_eq!(e.data["reason"], reason, "{args:?}");
            assert!(!e.message.contains('{'), "{}", e.message);
        }
    }

    #[test]
    fn mcp_takes_its_own_flags() {
        let of = |projects: &str, llm: Option<&str>, wait: Option<u64>, worker: bool| {
            Command::Mcp(McpRequest {
                projects: projects.into(),
                llm: llm.map(str::to_string),
                wait: wait.map(Duration::from_secs),
                worker,
            })
        };
        assert_eq!(parse_args(&["mcp"]).unwrap(), of(".", None, None, false));
        let all = "mcp --projects-dir p --llm off --wait 0 --worker";
        let all: Vec<&str> = all.split(' ').collect();
        assert_eq!(
            parse_args(&all).unwrap(),
            of("p", Some("off"), Some(0), true)
        );
        let help = Command::Help(format!("{}\n", text("mcp_help", &[])));
        assert_eq!(parse_args(&["mcp", "--help"]).unwrap(), help);
        for (args, reason) in [
            (vec!["mcp", "--wait"], "cli-flag-value"),
            (vec!["mcp", "--wait", "soon"], "cli-flag-number"),
            (vec!["mcp", "--wait", "-1"], "cli-flag-number"),
            (vec!["mcp", "--token-file", "t"], "cli-flag-unknown"),
            (vec!["mcp", "p"], "cli-flag-unknown"),
        ] {
            let (op, e) = parse_args(&args).unwrap_err();
            assert_eq!((op.as_str(), e.code), ("mcp", CallCode::BadRequest));
            assert_eq!(e.data["reason"], reason, "{args:?}");
            assert!(!e.message.contains('{'), "{}", e.message);
        }
    }

    #[test]
    fn short_commands_take_typed_flags() {
        let c = call_of(&["ops", "log", "--limit", "5", "--from", "2"]);
        assert_eq!(c.op, "ops.log");
        assert_eq!(c.args, serde_json::json!({"limit": 5, "from": 2}));
        assert_eq!(c.project.as_deref(), Some("/env/project"));
        let c = call_of(&[
            "model",
            "list",
            "--kind",
            "wal",
            "--level",
            "lvl-1",
            "--project",
            "p",
        ]);
        assert_eq!(c.args, serde_json::json!({"kind": "wal", "level": "lvl-1"}));
        assert_eq!(c.project.as_deref(), Some("p"));
        // A value that is not a number stays text, for dispatch to refuse with its field.
        let c = call_of(&["ops", "log", "--limit", "many"]);
        assert_eq!(c.args, serde_json::json!({"limit": "many"}));
        let c = call_of(&["call", "ops.log", "--args", r#"{"limit": 3}"#, "--dry-run"]);
        assert_eq!(
            (c.args.clone(), c.dry_run),
            (serde_json::json!({"limit": 3}), true)
        );
        let c = call_of(&["model", "get", "--pointer", "@@x"]);
        assert_eq!(c.args, serde_json::json!({"pointer": "@x"}));
    }

    #[test]
    fn what_is_not_understood_is_a_bad_request() {
        for (args, reason) in [
            (vec!["call"], "cli-op-missing"),
            (vec!["ops"], "cli-command-unknown"),
            (vec!["ops", "log", "--limit"], "cli-flag-value"),
            (vec!["ops", "log", "--actor", "user"], "cli-flag-unknown"),
            (vec!["call", "ops.log", "--limit", "5"], "cli-flag-unknown"),
            (vec!["call", "ops.log", "--args", "{"], "cli-args-json"),
            (vec!["fork"], "cli-fork-dir"),
        ] {
            let (_, e) = parse_args(&args).unwrap_err();
            assert_eq!(e.code, CallCode::BadRequest, "{args:?}");
            assert_eq!(e.data["reason"], reason, "{args:?}");
            assert!(!e.message.contains('{'), "{}", e.message);
        }
        let (op, e) = parse_args(&["no", "such"]).unwrap_err();
        assert_eq!((op.as_str(), e.code), ("no.such", CallCode::UnknownOp));
        assert!(matches!(parse_args(&[]).unwrap(), Command::Help(_)));
        assert!(matches!(
            parse_args(&["ops", "log", "--help"]).unwrap(),
            Command::Help(_)
        ));
    }

    /// The call ends once it has seen three ticks: the test waits for the ticker, not for
    /// a sleep that a busy machine outruns (110 ms gave two ticks of 20 ms on CI).
    #[test]
    fn progress_ticks_while_the_call_runs() {
        let (tx, rx) = mpsc::channel();
        let (tick, ticked) = mpsc::channel();
        let n = with_progress(
            "ops.log",
            Duration::from_millis(20),
            move |l| {
                tx.send(l).unwrap();
                let _ = tick.send(());
            },
            || {
                for _ in 0..3 {
                    ticked
                        .recv_timeout(Duration::from_secs(60))
                        .expect("a tick within 60 s");
                }
                7
            },
        );
        assert_eq!(n, 7);
        let lines: Vec<String> = rx.try_iter().collect();
        assert!(lines.len() >= 3, "{lines:?}");
        assert!(lines.iter().all(|l| l.contains("ops.log")), "{lines:?}");
    }

    #[test]
    fn a_plan_of_a_sketch_is_told_with_its_changes_and_areas() {
        let mut out = String::new();
        render_sketch_plan(
            &serde_json::json!({
                "file": "runs/plan-000000000001/candidates.json",
                "candidates": [{
                    "id": "c1",
                    "explain": "E",
                    "changes": [{"text": "T1"}, {"text": "T2"}],
                    "areas": [
                        {"id": "spc-1", "name": "", "storey": 1,
                         "sketch_m2": 27.29, "model_m2": 27, "net_m2": 25.456},
                    ],
                    "issues": [],
                }],
            }),
            &mut out,
        );
        assert!(
            out.contains("runs/plan-000000000001/candidates.json"),
            "{out}"
        );
        assert!(
            out.contains("(2)") && out.contains("    T1\n    T2\n"),
            "{out}"
        );
        // A room without a name goes by its id, a fraction with a comma.
        assert!(out.contains("    spc-1 ("), "{out}");
        assert!(
            out.ends_with(": 27,29 \u{2192} 27 \u{2192} 25,46\n"),
            "{out}"
        );
        // The sheet of the run, when it was drawn (PR 3.12).
        let mut out = String::new();
        render_plan(
            &serde_json::json!({
                "file": "runs/plan-000000000002/candidates.json",
                "sheet": "runs/plan-000000000002/variants.dxf",
                "candidates": [],
            }),
            &mut out,
        );
        assert!(
            out.ends_with(&format!(
                "{}\n",
                text(
                    "plan_sheet",
                    &[("path", "runs/plan-000000000002/variants.dxf")]
                )
            )),
            "{out}"
        );
    }

    /// The answer of brief.parse in words (PR 3.12): every part of it a text of
    /// `data/messages_ru.json`, not JSON; the user's words in their quotes.
    #[test]
    fn the_answer_of_brief_parse_is_told_in_words() {
        let mut out = String::new();
        render_parse(
            &serde_json::json!({
                "read_by": "model",
                "facts_added": ["brief.levels_count", "brief.program", "brief.new_field"],
                "assumptions": [{"id": "as-1", "text": "A1", "impact": "high"}],
                "not_taken": [{"quote": "Q1", "pointer": "/plot/0", "problem": "P1"}],
                "not_placed": [
                    "link kitchen-corridor: \u{00ab}Q2\u{00bb}",
                    "setback_m: \u{00ab}Q3\u{00bb}",
                    "ensuite spc-4: no bedroom without one",
                ],
                "unread": ["U1", "U2"],
                "missed_by_model": [
                    {"field": "levels_count", "quote": "Q4"},
                    {"field": "plot", "quote": "Q5"},
                    {"field": "rooms.kitchen", "quote": "Q6"},
                ],
                "flagged": [{"rule": "r", "category": "c", "at": 0, "text": "F1"}],
                "questions": [{"text": "T?", "options": [{"label": "o1"}, {"label": "o2"}],
                               "default": 1}],
            }),
            &mut out,
        );
        let want = [
            text("parse_by_model", &[]),
            text(
                "parse_added",
                &[(
                    "list",
                    &format!(
                        "{}, {}, brief.new_field",
                        text("field_brief.levels_count", &[]),
                        text("field_brief.program", &[])
                    ),
                )],
            ),
            text("parse_assumptions", &[]),
            text("parse_line", &[("text", "A1")]),
            text("parse_not_taken", &[]),
            text(
                "parse_not_taken_line",
                &[("quote", "Q1"), ("problem", "P1")],
            ),
            text("parse_not_placed", &[]),
            text("parse_not_placed_link", &[("quote", "Q2")]),
            text("parse_not_placed_setback", &[("quote", "Q3")]),
            text("parse_not_placed_ensuite", &[("id", "spc-4")]),
            text(
                "parse_unread",
                &[("list", "\u{00ab}U1\u{00bb}, \u{00ab}U2\u{00bb}")],
            ),
            text("parse_missed", &[]),
            text(
                "parse_missed_line",
                &[
                    ("label", &text("field_brief.levels_count", &[])),
                    ("quote", "Q4"),
                ],
            ),
            text(
                "parse_missed_line",
                &[
                    ("label", &text("field_site.boundary", &[])),
                    ("quote", "Q5"),
                ],
            ),
            text(
                "parse_missed_line",
                &[("label", &text("field_room", &[])), ("quote", "Q6")],
            ),
            text("parse_flagged", &[]),
            text("parse_flagged_line", &[("text", "F1")]),
            text("parse_questions", &[]),
            text(
                "brief_question",
                &[("text", "T?"), ("options", "o1, o2"), ("default", "o2")],
            ),
        ];
        assert_eq!(out, format!("{}\n", want.join("\n")));
        // Every text is there: none falls back to its key.
        for key in [
            "parse_by_model",
            "parse_by_fallback",
            "parse_by_agent",
            "parse_said_again",
            "parse_nothing",
            "field_room",
        ] {
            assert_ne!(text(key, &[]), key);
        }
        // Words said again, and words that gave nothing.
        let mut out = String::new();
        render_parse(
            &serde_json::json!({"read_by": "fallback", "facts_added": [], "said_again": true}),
            &mut out,
        );
        assert_eq!(
            out,
            format!(
                "{}\n{}\n",
                text("parse_by_fallback", &[]),
                text("parse_said_again", &[])
            )
        );
        // A model that did not answer: the fallback read the words, and why is said.
        let mut out = String::new();
        render_parse(
            &serde_json::json!({"read_by": "fallback", "model_failed": "R1",
                                "facts_added": ["brief.levels_count"]}),
            &mut out,
        );
        assert!(
            out.starts_with(&format!(
                "{}\n{}\n",
                text("parse_by_fallback", &[]),
                text("parse_model_failed", &[("reason", "R1")])
            )),
            "{out}"
        );
        let mut out = String::new();
        render_parse(
            &serde_json::json!({"read_by": "agent", "facts_added": []}),
            &mut out,
        );
        assert!(out.ends_with(&format!("{}\n", text("parse_nothing", &[]))));
    }
}
