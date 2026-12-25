// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Model Context Protocol (PR 6.8): the operations of Sikkatu for any program that speaks
//! it. Here is what the messages mean; how they come is the business of [`crate::stdio`]
//! (`sikkatu mcp`) and of [`crate::http`] (`POST /mcp`).
//!
//! What a client finds is made of what Sikkatu has already:
//!
//! | The protocol | Sikkatu |
//! | --- | --- |
//! | a tool | an operation open to the agent ([`tools`]) |
//! | a resource | what is read of a project ([`READINGS`]): `sikkatu://PROJECT/status` |
//! | a prompt, a skill | a skill ([`skills`]) |
//!
//! All of it goes through `dispatch`, so a call by a tool has the gates, the journal and the
//! reply of every other call.
//!
//! Two ages of clients. Since [`MODERN`] every request stands by itself and says its revision
//! in `params._meta`; the clients before it begin with `initialize` ([`BEFORE`]). A request
//! tells which of the two it is, and the server remembers nothing of a client between them.
//!
//! A long call. A client waits for a tool as long as [`crate::Limits::tool`], then it is given
//! a job: as a task of the protocol, which it follows by itself, when it can do that
//! ([`TASKS`]), and else by its name, for the tool `job_get`. The job is written down
//! ([`crate::shelf`]), so the next server answers for it when the client has started another
//! one meanwhile.

mod skills;
pub mod tools;

use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Map, Value};
use sikkatu_ops::lang::{self, ByLang, Lang, TextFile};
use sikkatu_ops::{
    base64, lock, op_description, project_dir, utc_now, Call, CallCode, CallError, Channel, Reply,
};

use crate::calls::{About, Calls};
use crate::jobs::Waited;
use crate::shelf::{self, Kept};
use crate::wire::{escape, unescape, with_field};
use tools::Tool;

/// The revision whose requests stand by themselves.
const MODERN: &str = "2026-07-28";

/// The revisions before it, the newest first.
const BEFORE: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// What a request of today says of itself in `_meta`.
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";

/// The extension of the protocol for long calls.
const TASKS: &str = "io.modelcontextprotocol/tasks";

/// How often a client asks for a task, milliseconds.
const TASK_EVERY: u64 = 3000;

/// How long at least a client waits for a resource: there is no job to give it instead.
const READING: Duration = Duration::from_secs(45);

/// The addresses of the resources begin with it.
const SCHEME: &str = "sikkatu://";

/// What can be read of a project: how its address goes on, and the operation that reads it.
const READINGS: [(&str, &str); 6] = [
    ("status", "project.status"),
    ("summary", "model.summary"),
    ("brief", "brief.summary"),
    ("issues", "verify.all"),
    ("out/manifest", "out.list"),
    (ELEMENT, "model.get"),
];

/// The one that needs an id, so no list of a project has it.
const ELEMENT: &str = "model/{id}";

/// The texts of the server (`data/messages_ru.json`, object `mcp`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Texts {
    instructions: String,
    project: String,
    project_new: String,
    reason: String,
    dry_run: String,
    effect_read: String,
    effect_additive: String,
    effect_destructive: String,
    effect_by_state: String,
    llm_optional: String,
    llm_required: String,
    gate_none: String,
    gate_checks: String,
    gate_everything: String,
    gate_but: String,
    gate_clean: String,
    gate_now: String,
    retry: String,
    job_get: String,
    job_get_job: String,
    running: String,
    progress: String,
    skill_get: String,
    skill_get_name: String,
    skill_first: String,
    skill_stages: String,
}

fn texts() -> &'static Texts {
    static T: ByLang<Texts> = ByLang::new();
    lang::object(TextFile::Messages, "mcp", &T)
}

fn fill(text: &str, params: &[(&str, &str)]) -> String {
    let mut out = text.to_string();
    for (name, value) in params {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

// ---------------------------------------------------------------- the errors

const NOT_JSON: i32 = -32700;
const NOT_REQUEST: i32 = -32600;
const NO_METHOD: i32 = -32601;
const BAD_PARAMS: i32 = -32602;
const FAILED: i32 = -32603;
const NO_RESOURCE_BEFORE: i32 = -32002;
const HEADERS_DIFFER: i32 = -32020;
const CLIENT_CANNOT: i32 = -32021;
const NO_SUCH_VERSION: i32 = -32022;

/// An error of the protocol. What an operation refuses is none: it is a reply.
#[derive(Debug)]
struct Fault {
    code: i32,
    message: String,
    data: Option<Value>,
    /// Its status over HTTP. A client before [`MODERN`] gets 200 with an error of a request
    /// that reads as one: some of them take another status for a broken connection.
    status: u16,
}

impl Fault {
    /// An error in the answer to a request that was understood.
    fn new(code: i32, message: impl Into<String>) -> Fault {
        Fault {
            code,
            message: message.into(),
            data: None,
            status: 200,
        }
    }

    /// An error of the request itself.
    fn of_request(code: i32, message: impl Into<String>) -> Fault {
        Fault {
            status: 400,
            ..Fault::new(code, message)
        }
    }

    fn with(mut self, data: Value) -> Fault {
        self.data = Some(data);
        self
    }

    /// The answer to the request `id`.
    fn answer(&self, id: &Value) -> String {
        let mut error = json!({"code": self.code, "message": self.message});
        if let Some(data) = &self.data {
            error["data"] = data.clone();
        }
        json!({"jsonrpc": "2.0", "id": id, "error": error}).to_string()
    }
}

/// Why a request gets no result.
enum Stop {
    Fault(Fault),
    /// Its client has cancelled it, or has gone.
    Left,
}

impl From<Fault> for Stop {
    fn from(f: Fault) -> Stop {
        Stop::Fault(f)
    }
}

// ---------------------------------------------------------------- the messages

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Age {
    /// [`MODERN`].
    Now,
    /// [`BEFORE`].
    Before,
}

/// What a request over HTTP says of its message in headers.
#[derive(Default)]
pub(crate) struct Headers<'a> {
    /// `MCP-Protocol-Version`.
    pub version: Option<&'a str>,
    /// `Mcp-Method`.
    pub method: Option<&'a str>,
    /// `Mcp-Name`.
    pub name: Option<&'a str>,
}

/// A request to answer.
pub(crate) struct Request {
    id: Value,
    age: Age,
    method: String,
    params: Map<String, Value>,
    cancelled: Arc<AtomicBool>,
}

impl Request {
    fn text(&self, name: &str) -> Result<&str, Fault> {
        let given = self.params.get(name).and_then(Value::as_str);
        given.ok_or_else(|| Fault::new(BAD_PARAMS, format!("params.{name} must be a string")))
    }

    fn meta(&self, name: &str) -> Option<&Value> {
        self.params.get("_meta")?.get(name)
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    /// Whether its client follows a long call by itself.
    fn takes_tasks(&self) -> bool {
        let can = self.meta(CAPABILITIES).map(|c| &c["extensions"][TASKS]);
        self.age == Age::Now && can.is_some_and(Value::is_object)
    }
}

/// What came from a client.
pub(crate) enum Message {
    Request(Request),
    /// Its error, with the status over HTTP.
    Wrong(u16, String),
    /// A notification, or an answer to a server that asks nothing.
    Notice,
    /// Several at once, as a client of 2025-03-26 may send them.
    Several(Vec<Message>),
}

impl Message {
    /// Whether it makes a call: then its answer may take time.
    pub fn calls(&self) -> bool {
        match self {
            Message::Request(r) => matches!(r.method.as_str(), "tools/call" | "resources/read"),
            Message::Several(all) => all.iter().any(Message::calls),
            _ => false,
        }
    }

    fn wrong(fault: &Fault, id: &Value) -> Message {
        Message::Wrong(fault.status, fault.answer(id))
    }
}

/// The client that waits for an answer.
pub(crate) trait Client {
    /// Tells it something ahead of the answer; one that cannot take it hears nothing.
    fn tell(&mut self, notice: &str);
    /// Whether it has gone.
    fn is_left(&self) -> bool;
}

/// What a client is answered.
#[derive(Default)]
pub(crate) struct Answered {
    pub status: u16,
    /// None when there is nothing to say: to a notification, or to a client that left.
    pub text: Option<String>,
    /// The method, or the operation that was called.
    pub about: About,
    /// Whether a call that may change a project was made for it.
    pub changes: bool,
}

/// The age of a request; an error when it does not say clearly.
fn age_of(method: &str, params: &Map<String, Value>, sent: &Headers) -> Result<Age, Fault> {
    let unsupported = |requested: &str, supported: &[&str]| {
        Fault::of_request(NO_SUCH_VERSION, "Unsupported protocol version")
            .with(json!({"supported": supported, "requested": requested}))
    };
    let missing = |name: &str| {
        let message = format!("params._meta must have \"{name}\"");
        Fault::of_request(BAD_PARAMS, message)
    };
    let meta = params.get("_meta").and_then(Value::as_object);
    let Some(version) = meta.and_then(|m| m.get(VERSION)) else {
        return match sent.version {
            // The revisions are dates.
            Some(v) if v >= MODERN => Err(missing(VERSION)),
            Some(v) if !BEFORE.contains(&v) => Err(unsupported(v, &BEFORE)),
            _ if method == "server/discover" => Err(missing(VERSION)),
            _ => Ok(Age::Before),
        };
    };
    let version = version.as_str().ok_or_else(|| missing(VERSION))?;
    if sent.version.is_some_and(|v| v != version) {
        return Err(differ("MCP-Protocol-Version", version));
    }
    if version != MODERN {
        return Err(unsupported(version, &[MODERN]));
    }
    if !meta.is_some_and(|m| m.get(CAPABILITIES).is_some_and(Value::is_object)) {
        return Err(missing(CAPABILITIES));
    }
    Ok(Age::Now)
}

fn differ(header: &str, body: &str) -> Fault {
    let message = format!("The header {header} must say the same as the message: {body}");
    Fault::of_request(HEADERS_DIFFER, message)
}

/// Holds the headers of a request of today against it.
fn same_in_headers(method: &str, params: &Map<String, Value>, sent: &Headers) -> Result<(), Fault> {
    if sent.version != Some(MODERN) {
        return Err(differ("MCP-Protocol-Version", MODERN));
    }
    if sent.method != Some(method) {
        return Err(differ("Mcp-Method", method));
    }
    let named = match method {
        "tools/call" | "prompts/get" => "name",
        "resources/read" => "uri",
        "tasks/get" | "tasks/update" | "tasks/cancel" => "taskId",
        _ => return Ok(()),
    };
    let Some(name) = params.get(named).and_then(Value::as_str) else {
        return Ok(());
    };
    // A name that does not fit in a header comes encoded.
    let same = |h: &str| h == name || h == format!("=?base64?{}?=", base64(name.as_bytes()));
    if sent.name.is_some_and(same) {
        Ok(())
    } else {
        Err(differ("Mcp-Name", name))
    }
}

// ---------------------------------------------------------------- the server

/// The server of the protocol over the calls of `calls`.
pub(crate) struct Mcp {
    pub calls: Arc<Calls>,
    /// The tools as `tools/list` gives them, and those that are operations by their names.
    tools: String,
    ops: BTreeMap<String, Tool>,
    /// The requests that are being answered, by their ids as they came.
    open: Mutex<Vec<(String, Weak<AtomicBool>)>>,
}

impl Mcp {
    pub fn new(calls: Arc<Calls>) -> Mcp {
        // An agent reads its tools in one language, whatever the user speaks: what the user
        // is shown is in theirs (PR 3.17).
        let secs = calls.settings.limits.tool.as_secs();
        let registry = calls.settings.registry;
        let (tools, ops) = lang::with(Lang::Ru, || tools::offered(registry, secs));
        Mcp {
            calls,
            tools,
            ops,
            open: Mutex::default(),
        }
    }

    /// Reads what came from a client; `sent` are the headers it came with over HTTP.
    pub fn read(&self, bytes: &[u8], sent: Option<&Headers>) -> Message {
        match serde_json::from_slice(bytes) {
            Ok(Value::Array(all)) if !all.is_empty() => {
                Message::Several(all.into_iter().map(|m| self.message(m, sent)).collect())
            }
            Ok(one) => self.message(one, sent),
            Err(e) => {
                let fault = Fault::of_request(NOT_JSON, format!("Parse error: {e}"));
                Message::wrong(&fault, &Value::Null)
            }
        }
    }

    fn message(&self, message: Value, sent: Option<&Headers>) -> Message {
        let not = |id: &Value, why: &str| {
            let fault = Fault::of_request(NOT_REQUEST, format!("Invalid request: {why}"));
            Message::wrong(&fault, id)
        };
        let Value::Object(mut m) = message else {
            return not(&Value::Null, "not an object");
        };
        let id = m.remove("id");
        let Some(method) = m.get("method") else {
            // The server asks its clients nothing, so an answer of one has nowhere to go.
            return match m.contains_key("result") || m.contains_key("error") {
                true => Message::Notice,
                false => not(&id.unwrap_or_default(), "no method"),
            };
        };
        let method = method.as_str().unwrap_or("").to_string();
        let params = match m.remove("params") {
            None => Map::new(),
            Some(Value::Object(p)) => p,
            Some(_) => return not(&id.unwrap_or_default(), "params are not an object"),
        };
        let Some(id) = id else {
            if method == "notifications/cancelled" {
                self.cancel(params.get("requestId"));
            }
            return Message::Notice;
        };
        if !(id.is_string() || id.is_number()) {
            return not(&Value::Null, "the id is neither a string nor a number");
        }
        if method.is_empty() || m.get("jsonrpc").is_none_or(|v| v != "2.0") {
            return not(&id, "not of JSON-RPC 2.0");
        }
        let nothing = Headers::default();
        let age = age_of(&method, &params, sent.unwrap_or(&nothing)).and_then(|age| {
            if let (Age::Now, Some(sent)) = (age, sent) {
                same_in_headers(&method, &params, sent)?;
            }
            Ok(age)
        });
        match age {
            Ok(age) => Message::Request(Request {
                cancelled: self.opened(&id),
                id,
                age,
                method,
                params,
            }),
            Err(fault) => Message::wrong(&fault, &id),
        }
    }

    /// Remembers the request `id` for as long as somebody holds the mark it gives back.
    fn opened(&self, id: &Value) -> Arc<AtomicBool> {
        let mark = Arc::new(AtomicBool::new(false));
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.retain(|(_, m)| m.strong_count() > 0);
        open.push((id.to_string(), Arc::downgrade(&mark)));
        mark
    }

    /// Marks the request `id` as cancelled. Over HTTP an id may be of two clients at once;
    /// then it is of neither.
    fn cancel(&self, id: Option<&Value>) {
        let id = id.map(Value::to_string).unwrap_or_default();
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let same = open.iter().filter(|(i, _)| *i == id);
        let mut same = same.filter_map(|(_, m)| m.upgrade());
        if let (Some(mark), None) = (same.next(), same.next()) {
            mark.store(true, Ordering::Relaxed);
        }
    }

    /// Answers `message`, for which `client` waits.
    pub fn answer(&self, message: &Message, client: &mut dyn Client) -> Answered {
        match message {
            Message::Notice => Answered {
                status: 202,
                ..Answered::default()
            },
            Message::Wrong(status, text) => Answered {
                status: *status,
                text: Some(text.clone()),
                ..Answered::default()
            },
            Message::Several(all) => {
                let mut out = Answered::default();
                let mut texts = Vec::new();
                for m in all {
                    let one = self.answer(m, client);
                    texts.extend(one.text);
                    out.about = one.about;
                    out.changes |= one.changes;
                }
                out.status = if texts.is_empty() { 202 } else { 200 };
                out.text = (!texts.is_empty()).then(|| format!("[{}]", texts.join(",")));
                out
            }
            Message::Request(r) => self.request(r, client),
        }
    }

    fn request(&self, r: &Request, client: &mut dyn Client) -> Answered {
        let mut out = Answered {
            status: 200,
            about: About {
                op: r.method.clone(),
                project: String::new(),
            },
            ..Answered::default()
        };
        out.text = match self.result(r, client, &mut out) {
            Ok(result) => {
                let answer = json!({"jsonrpc": "2.0", "id": r.id}).to_string();
                Some(with_field(answer, "result", &of_age(r, result)))
            }
            Err(Stop::Fault(fault)) => {
                if r.age == Age::Now {
                    out.status = fault.status;
                }
                Some(fault.answer(&r.id))
            }
            Err(Stop::Left) => {
                out.status = 202;
                None
            }
        };
        out
    }

    /// The result of a request, the JSON of an object.
    fn result(
        &self,
        r: &Request,
        client: &mut dyn Client,
        out: &mut Answered,
    ) -> Result<String, Stop> {
        let list = |name: &str, items: &str| {
            if r.params.get("cursor").is_some_and(|c| !c.is_null()) {
                return Err(Fault::new(BAD_PARAMS, "There is no such cursor"));
            }
            Ok(with_field("{}".to_string(), name, items))
        };
        Ok(match (r.age, r.method.as_str()) {
            (Age::Now, "server/discover") => hello(json!({
                "supportedVersions": [MODERN],
                "_meta": {"io.modelcontextprotocol/serverInfo": this_server()},
                "capabilities": {"extensions": {(TASKS): {}}},
            })),
            (Age::Before, "initialize") => {
                let asked = r.params.get("protocolVersion").and_then(Value::as_str);
                let version = BEFORE.iter().find(|v| asked == Some(**v));
                hello(json!({
                    "protocolVersion": version.unwrap_or(&BEFORE[0]),
                    "serverInfo": this_server(),
                }))
            }
            (Age::Before, "ping") => "{}".to_string(),
            (_, "tools/list") => list("tools", &self.tools)?,
            (_, "tools/call") => self.tool(r, client, out)?,
            (Age::Now, "tasks/get") => task(&self.known(r)?),
            // No operation asks its caller anything while it is at work.
            (Age::Now, "tasks/update") => self.known(r).map(|_| "{}".to_string())?,
            (Age::Now, "tasks/cancel") => {
                self.known(r)?;
                if let Some(n) = self.calls.jobs.number(r.text("taskId")?) {
                    self.calls.jobs.stop(n);
                }
                "{}".to_string()
            }
            (_, "resources/list") => list("resources", &self.resources())?,
            (_, "resources/templates/list") => list("resourceTemplates", &templates())?,
            (_, "resources/read") => self.resource(r, client, out)?,
            (_, "prompts/list") => list("prompts", &skills::prompts())?,
            (_, "prompts/get") => skills::prompt(r.text("name")?)?,
            (_, "skills/list") => list("skills", &skills::entries())?,
            (_, "skills/get") => skills::got(r.text("uri")?)?,
            (_, method) => {
                let fault = Fault::new(NO_METHOD, format!("Method not found: {method}"));
                return Err(Stop::Fault(Fault {
                    status: 404,
                    ..fault
                }));
            }
        })
    }

    // ------------------------------------------------------------ the calls

    /// `tools/call`.
    fn tool(
        &self,
        r: &Request,
        client: &mut dyn Client,
        out: &mut Answered,
    ) -> Result<String, Stop> {
        let name = r.text("name")?;
        let args = match r.params.get("arguments") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(args)) => args.clone(),
            Some(_) => {
                let message = "params.arguments must be an object";
                return Err(Fault::new(BAD_PARAMS, message).into());
            }
        };
        if let tools::JOB_GET | skills::TOOL = name {
            out.about.op = name.to_string();
        }
        match name {
            tools::JOB_GET => {
                let name = args.get("job").and_then(Value::as_str).unwrap_or("").trim();
                let mut patience = Patience::new(self, r, client, name);
                let said = self.job(name, &mut patience)?;
                return Ok(said.map_or_else(|| no_job(name), |said| result_of_job(&said)));
            }
            skills::TOOL => return Ok(skills::told(&args)),
            _ => {}
        }
        let Some(tool) = self.ops.get(name) else {
            let e = CallError::new(CallCode::UnknownOp, &[("op", name.to_string())]);
            let data = json!({"code": e.code.as_str()});
            return Err(Fault::new(BAD_PARAMS, e.message).with(data).into());
        };
        let op = tool.op;
        out.about.op = op.to_string();
        let refused = |e: CallError| Ok(result_of_tool(&Reply::failure(op, e).to_json(), true));
        let call = match tool.call(args) {
            Ok(call) => call,
            Err(e) => return refused(e),
        };
        out.about = self.calls.about(&call);
        let begun = match self.calls.begin(call, Channel::Mcp, None, None) {
            Ok(begun) => begun,
            Err(e) => return refused(e.into_error().1),
        };
        out.changes = begun.changes;
        let jobs = &self.calls.jobs;
        match Patience::new(self, r, client, op).wait(self, begun.n) {
            Waited::Reply(status, json) => {
                jobs.told(begun.n);
                Ok(result_of_tool(&json, status != 200))
            }
            Waited::Nothing => {
                // One that cannot be written down is asked for at this server all the same.
                let _ = jobs.write_down(begun.n, &self.calls.settings.projects);
                let said = jobs.describe(begun.n, None).unwrap_or_default();
                Ok(match r.takes_tasks() {
                    true => with_field(task(&said), "resultType", "\"task\""),
                    false => result_of_job(&said),
                })
            }
            Waited::Left => {
                // To hang up is to cancel only since `MODERN`.
                if r.age == Age::Now || r.is_cancelled() {
                    jobs.stop(begun.n);
                }
                Err(Stop::Left)
            }
        }
    }

    /// What there is to say of the job `name`, as JSON, once it is over or `patience` is at its
    /// end; none when nobody knows it.
    fn job(&self, name: &str, patience: &mut Patience) -> Result<Option<String>, Stop> {
        let jobs = &self.calls.jobs;
        let mut here = None;
        if let Some(n) = jobs.number(name) {
            if matches!(patience.wait(self, n), Waited::Left) {
                return Err(Stop::Left);
            }
            here = jobs.describe(n, None);
            if here.as_ref().is_some_and(|said| is_whole(said)) {
                return Ok(here);
            }
        }
        // It is of another server of these projects, or this one does not hold the reply any
        // more.
        loop {
            match shelf::look(&self.calls.settings.projects, name) {
                None => return Ok(here),
                Some(Kept::Done(said)) => return Ok(Some(said)),
                Some(Kept::Running(said)) if Instant::now() >= patience.until => {
                    return Ok(Some(said));
                }
                Some(Kept::Running(_)) => {}
            }
            if !patience.is_waiting() {
                return Err(Stop::Left);
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// The job a request about a task is for, as it stands now.
    fn known(&self, r: &Request) -> Result<String, Stop> {
        if !r.takes_tasks() {
            let needs = json!({"requiredCapabilities": {"extensions": {(TASKS): {}}}});
            let message = "The client has not said that it takes tasks";
            return Err(Fault::of_request(CLIENT_CANNOT, message).with(needs).into());
        }
        let name = r.text("taskId")?;
        let mut nobody = Nobody;
        let mut patience = Patience::new(self, r, &mut nobody, name);
        patience.until = Instant::now();
        let unknown = || Fault::new(BAD_PARAMS, format!("There is no task {name}")).into();
        self.job(name, &mut patience)?.ok_or_else(unknown)
    }

    // ------------------------------------------------------------ the resources

    /// What can be read of every project, by name.
    fn resources(&self) -> String {
        let projects = &self.calls.settings.projects;
        let mut names: Vec<String> = fs::read_dir(projects)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| project_dir(projects, n).is_ok_and(|p| lock::is_project(&p)))
            .collect();
        names.sort();
        let of = |name: &String| {
            let readings = READINGS.iter().filter(|(rest, _)| *rest != ELEMENT);
            let one = readings.map(|(rest, _)| {
                json!({
                    "uri": format!("{SCHEME}{}/{rest}", escape(name)),
                    "name": format!("{name}/{rest}"),
                    "mimeType": "application/json",
                })
            });
            one.collect::<Vec<Value>>()
        };
        Value::from(names.iter().flat_map(of).collect::<Vec<Value>>()).to_string()
    }

    /// `resources/read`: the reply of the operation that reads it, or the file of a skill.
    fn resource(
        &self,
        r: &Request,
        client: &mut dyn Client,
        out: &mut Answered,
    ) -> Result<String, Stop> {
        let uri = r.text("uri")?;
        if let Some(file) = skills::read(uri) {
            return Ok(file);
        }
        let not_there = || {
            let code = match r.age {
                Age::Now => BAD_PARAMS,
                Age::Before => NO_RESOURCE_BEFORE,
            };
            Fault::new(code, "Resource not found").with(json!({"uri": uri}))
        };
        let failed = |message: &str, code: &str| {
            Stop::Fault(Fault::new(FAILED, message).with(json!({"uri": uri, "code": code})))
        };
        let call = reading(uri).ok_or_else(not_there)?;
        let op = call.op.clone();
        out.about = self.calls.about(&call);
        let begun = self
            .calls
            .begin(call, Channel::Mcp, None, None)
            .map_err(|e| {
                let e = e.into_error().1;
                failed(&e.message, e.code.as_str())
            })?;
        let jobs = &self.calls.jobs;
        let mut patience = Patience::new(self, r, client, &op);
        patience.until = patience.until.max(patience.began + READING);
        let (status, text) = match patience.wait(self, begun.n) {
            Waited::Reply(status, json) => (status, json),
            Waited::Nothing => {
                return Err(failed("Not ready yet: read it again later", "running"));
            }
            Waited::Left => {
                jobs.stop(begun.n);
                return Err(Stop::Left);
            }
        };
        jobs.told(begun.n);
        if status != 200 {
            let reply: Value = serde_json::from_str(&text).unwrap_or_default();
            let word = |name: &str| reply["error"][name].as_str().unwrap_or("").to_string();
            // There is no such project, element or name.
            let absent = ["project-not-found", "bad-args", "bad-request"];
            return Err(match absent.contains(&word("code").as_str()) {
                true => not_there().into(),
                false => failed(&word("message"), &word("code")),
            });
        }
        let contents = json!([{"uri": uri, "mimeType": "application/json", "text": &*text}]);
        Ok(json!({ "contents": contents }).to_string())
    }
}

/// A client that is not made to wait.
struct Nobody;

impl Client for Nobody {
    fn tell(&mut self, _: &str) {}

    fn is_left(&self) -> bool {
        false
    }
}

/// How long a client waits for a call, and what it hears meanwhile.
struct Patience<'a> {
    r: &'a Request,
    client: &'a mut dyn Client,
    /// What is at work.
    op: &'a str,
    began: Instant,
    until: Instant,
    every: Duration,
    /// When the client hears of it next.
    next: Instant,
}

impl<'a> Patience<'a> {
    /// As long as a tool is waited for.
    fn new(mcp: &Mcp, r: &'a Request, client: &'a mut dyn Client, op: &'a str) -> Patience<'a> {
        let limits = &mcp.calls.settings.limits;
        let began = Instant::now();
        Patience {
            r,
            client,
            op,
            began,
            until: began + limits.tool,
            every: limits.notice,
            next: began + limits.notice,
        }
    }

    /// Waits for the job `n`.
    fn wait(&mut self, mcp: &Mcp, n: u64) -> Waited {
        let until = Some(self.until);
        mcp.calls.jobs.wait(n, until, None, || !self.is_waiting())
    }

    /// Whether the client waits still. One that gave its request a token for that is told
    /// every now and then that the call goes on.
    fn is_waiting(&mut self) -> bool {
        if self.r.is_cancelled() || self.client.is_left() {
            return false;
        }
        let token = self.r.meta("progressToken");
        if let Some(token) = token.filter(|_| Instant::now() >= self.next) {
            self.next += self.every;
            let secs = self.began.elapsed().as_secs();
            let notice = json!({
                "jsonrpc": "2.0",
                "method": "notifications/progress",
                "params": {
                    "progressToken": token,
                    "progress": secs,
                    "message": going_on(self.op, secs),
                },
            });
            self.client.tell(&notice.to_string());
        }
        true
    }
}

fn going_on(op: &str, secs: u64) -> String {
    fill(
        &texts().progress,
        &[("op", op), ("secs", &secs.to_string())],
    )
}

// ---------------------------------------------------------------- the results

fn this_server() -> Value {
    json!({"name": "sikkatu", "title": "Sikkatu", "version": env!("CARGO_PKG_VERSION")})
}

/// The answer to the first question of a client, with `more` of its age.
fn hello(mut more: Value) -> String {
    let can = &mut more["capabilities"];
    for what in ["tools", "resources", "prompts"] {
        can[what] = json!({});
    }
    can["extensions"][skills::EXTENSION] = json!({});
    more["instructions"] = texts().instructions.as_str().into();
    more.to_string()
}

/// The result `result` as a client of the age of `r` takes it: since [`MODERN`] it says of
/// itself that it is whole, and one that could be kept says that it is not to be: a project
/// changes with every operation.
fn of_age(r: &Request, result: String) -> String {
    if r.age == Age::Before || result.ends_with("\"resultType\":\"task\"}") {
        return result;
    }
    let result = with_field(result, "resultType", "\"complete\"");
    let kept = r.method.ends_with("/list")
        || matches!(
            r.method.as_str(),
            "server/discover" | "resources/read" | "skills/get"
        );
    if !kept {
        return result;
    }
    with_field(
        with_field(result, "ttlMs", "0"),
        "cacheScope",
        "\"private\"",
    )
}

/// The result of a tool: `json`, an object, both as the text every client reads and as data.
fn result_of_tool(json: &str, is_error: bool) -> String {
    let content = json!([{"type": "text", "text": json}]);
    let result = json!({"content": content, "isError": is_error}).to_string();
    with_field(result, "structuredContent", json)
}

/// The result of a tool that says how a job stands; to one at work it adds what to do.
fn result_of_job(said: &str) -> String {
    let v: Value = serde_json::from_str(said).unwrap_or_default();
    if v["state"] == "done" {
        return result_of_tool(said, v["ok"] == false);
    }
    let what = Value::from(texts().running.as_str()).to_string();
    result_of_tool(&with_field(said.to_string(), "message", &what), false)
}

/// The result of `job_get` for a job nobody knows.
fn no_job(name: &str) -> String {
    let params = [("job", name.to_string())];
    let e = CallError::with_reason(CallCode::BadRequest, "job-unknown", &params);
    result_of_tool(&Reply::failure(tools::JOB_GET, e).to_json(), true)
}

/// Where the reply begins in what is said of a job. The fields before it are names and
/// numbers: a quotation mark in a name is written `\"`.
const REPLY: &str = ",\"reply\":";

/// Whether what is said of a job is all there will be.
fn is_whole(said: &str) -> bool {
    said.contains(REPLY) || said.contains("\"state\":\"running\"")
}

/// A job as a task of the protocol: `said` is what there is to say of it.
fn task(said: &str) -> String {
    let v: Value = serde_json::from_str(said).unwrap_or_default();
    let ended = v["ended_at"].as_str().map(str::to_string);
    let mut task = json!({
        "taskId": v["job"],
        "createdAt": v["asked_at"],
        "lastUpdatedAt": ended.unwrap_or_else(|| utc_now().as_str().to_string()),
        "ttlMs": shelf::KEPT_FOR.as_millis() as u64,
        "pollIntervalMs": TASK_EVERY,
    });
    if v["state"] != "done" {
        let secs = v["elapsed_ms"].as_u64().unwrap_or(0) / 1000;
        task["status"] = "working".into();
        task["statusMessage"] = going_on(v["op"].as_str().unwrap_or(""), secs).into();
        return task.to_string();
    }
    let Some((_, reply)) = said.split_once(REPLY) else {
        task["status"] = "failed".into();
        task["error"] = json!({"code": FAILED, "message": "The reply is not kept any more"});
        return task.to_string();
    };
    task["status"] = "completed".into();
    let reply = reply.strip_suffix('}').unwrap_or(reply);
    let result = result_of_tool(reply, v["ok"] == false);
    let result = with_field(result, "resultType", "\"complete\"");
    with_field(task.to_string(), "result", &result)
}

// ---------------------------------------------------------------- the resources

/// The call that reads the resource `uri`.
fn reading(uri: &str) -> Option<Call> {
    let (project, rest) = uri.strip_prefix(SCHEME)?.split_once('/')?;
    let whole = READINGS.iter().find(|(r, _)| *r == rest && *r != ELEMENT);
    let mut call = match whole {
        Some((_, op)) => Call::new(op),
        None => {
            let id = unescape(rest.strip_prefix("model/")?)?;
            let mut call = Call::new("model.get");
            call.args = json!({ "id": id });
            call
        }
    };
    call.project = Some(unescape(project)?);
    Some(call)
}

/// What `resources/templates/list` gives.
fn templates() -> String {
    let one = |(rest, op): &(&str, &str)| {
        json!({
            "uriTemplate": format!("{SCHEME}{{project}}/{rest}"),
            "name": op,
            "description": lang::with(Lang::Ru, || op_description(op)),
            "mimeType": "application/json",
        })
    };
    Value::from(READINGS.iter().map(one).collect::<Vec<_>>()).to_string()
}
