// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Model Context Protocol (PR 6.8) as its clients speak it: by the input and the output of
//! a program and over HTTP, with the revision of 2026-07-28 and with those before it.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{json, Value};
use sikkatu_api::{stdio, Limits, Settings};
use sikkatu_model::sha256_hex;
use sikkatu_ops::skills::skills;
use sikkatu_ops::{
    Actor, Channel, Effect, EffectRule, Journal, Kind, Line, LlmUse, OpDef, Registry, Store,
    EXTERNAL_EDIT,
};

const MODERN: &str = "2026-07-28";
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const TASKS: &str = "io.modelcontextprotocol/tasks";

/// Limits with a short wait for a tool.
fn waiting(tool: u64) -> Limits {
    Limits {
        tool: Duration::from_millis(tool),
        notice: Duration::from_millis(500),
        ..Limits::default()
    }
}

// ------------------------------------------------------------------ the clients

#[derive(Clone, Copy, Debug, PartialEq)]
enum Age {
    Now,
    Before,
}

enum Way {
    Pipes(PipeWriter, BufReader<PipeReader>),
    Http(SocketAddr),
}

struct Client {
    way: Way,
    age: Age,
    /// The extensions of the protocol it takes.
    takes: Value,
    last: u64,
    /// What it was told ahead of the answers.
    told: Vec<Value>,
    projects: PathBuf,
}

/// The directory of a test, with house-a as the project `house`.
fn a_house() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    Store::create(&dir.path().join("projects/house"), &house_a()).unwrap();
    dir
}

/// A server that a client has started for itself, and the client; the server ends when the
/// client is dropped.
fn started(dir: &Path, limits: Limits, age: Age) -> (Client, JoinHandle<()>) {
    let projects = dir.join("projects");
    let mut settings = Settings::new(&projects);
    settings.limits = limits;
    settings.registry = probes();
    let (input, to) = std::io::pipe().unwrap();
    let (from, output) = std::io::pipe().unwrap();
    let server = thread::spawn(move || {
        stdio::serve(settings, BufReader::new(input), output).unwrap();
    });
    let way = Way::Pipes(to, BufReader::new(from));
    (Client::new(way, age, projects), server)
}

/// Runs `test` for a client of each kind, each with a server and a project of its own.
fn each(limits: &Limits, test: impl Fn(&mut Client) + Sync) {
    let test = &test;
    thread::scope(|scope| {
        for age in [Age::Now, Age::Before] {
            scope.spawn(move || {
                let dir = a_house();
                let (mut client, server) = started(dir.path(), limits.clone(), age);
                test(&mut client);
                drop(client);
                server.join().unwrap();
            });
            scope.spawn(move || {
                let s = server_with(limits.clone());
                test(&mut Client::new(Way::Http(s.at), age, s.projects()));
            });
        }
    });
}

impl Client {
    fn new(way: Way, age: Age, projects: PathBuf) -> Client {
        Client {
            way,
            age,
            takes: json!({}),
            last: 0,
            told: Vec::new(),
            projects,
        }
    }

    /// A request, and the headers it has over HTTP.
    fn request(&mut self, method: &str, mut params: Value) -> (Value, String) {
        self.last += 1;
        let mut headers = String::new();
        if self.age == Age::Now {
            params["_meta"][VERSION] = MODERN.into();
            params["_meta"][CAPABILITIES] = json!({"extensions": self.takes});
            headers = format!("MCP-Protocol-Version: {MODERN}|Mcp-Method: {method}|");
            let name = ["name", "uri", "taskId"]
                .iter()
                .find_map(|n| params[n].as_str());
            if let Some(name) = name {
                headers.push_str(&format!("Mcp-Name: {name}|"));
            }
        }
        let request =
            json!({"jsonrpc": "2.0", "id": self.last, "method": method, "params": params});
        (request, headers)
    }

    fn send(&mut self, message: &Value) {
        let Way::Pipes(to, _) = &mut self.way else {
            panic!("over HTTP every message has its answer");
        };
        to.write_all(format!("{message}\n").as_bytes()).unwrap();
    }

    /// The next message of the server.
    fn next(&mut self) -> Value {
        let Way::Pipes(_, from) = &mut self.way else {
            panic!("over HTTP every message has its answer");
        };
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line}"))
    }

    /// The answer to a request.
    fn ask(&mut self, method: &str, params: Value) -> Value {
        let (request, headers) = self.request(method, params);
        let answer = match &self.way {
            Way::Pipes(..) => {
                self.send(&request);
                loop {
                    let v = self.next();
                    if v.get("id").is_some() {
                        break v;
                    }
                    self.told.push(v);
                }
            }
            Way::Http(at) => {
                let accept = "Accept: application/json, text/event-stream|";
                let mut all = events(&posted(*at, &format!("{headers}{accept}"), &request));
                let last = all.pop().unwrap();
                self.told.extend(all);
                last
            }
        };
        assert_eq!(
            (&answer["jsonrpc"], &answer["id"]),
            (&json!("2.0"), &request["id"])
        );
        answer
    }

    fn result(&mut self, method: &str, params: Value) -> Value {
        let mut answer = self.ask(method, params);
        assert_eq!(answer.get("error"), None, "{method}");
        let result = answer["result"].take();
        // Since 2026-07-28 a result says of itself whether it is whole.
        let says = result.get("resultType").is_some();
        assert_eq!(says, self.age == Age::Now, "{result}");
        result
    }

    /// The code and the data of an error of the protocol.
    fn fault(&mut self, method: &str, params: Value) -> (i64, Value) {
        let answer = self.ask(method, params);
        let error = &answer["error"];
        assert!(!error["message"].as_str().unwrap().is_empty(), "{answer}");
        (error["code"].as_i64().unwrap(), error["data"].clone())
    }

    /// The object a tool answers with, and whether it is a refusal.
    fn tool(&mut self, name: &str, arguments: Value) -> (Value, bool) {
        let result = self.result("tools/call", json!({"name": name, "arguments": arguments}));
        let content = result["content"].as_array().unwrap();
        assert_eq!((content.len(), &content[0]["type"]), (1, &json!("text")));
        let text = content[0]["text"].as_str().unwrap();
        let object: Value = serde_json::from_str(text).unwrap();
        assert_eq!(object, result["structuredContent"]);
        (object, result["isError"].as_bool().unwrap())
    }

    /// What `job_get` says of `job` once it is over.
    fn ended(&mut self, job: &Value) -> (Value, bool) {
        let name = json!({"job": job["job"]});
        until(|| Some(self.tool("job_get", name.clone())).filter(|(v, _)| v["state"] == "done"))
    }

    /// The name of a file that is not there: a probe told to wait for it is at work until the
    /// test makes it.
    fn gate(&self) -> PathBuf {
        self.projects.with_file_name(format!("gate-{}", self.last))
    }

    /// The calls in the journal of the project.
    fn lines(&self) -> Vec<Line> {
        let mut all = Journal::new(&self.projects.join("house")).lines().unwrap();
        all.retain(|l| l.op != EXTERNAL_EDIT);
        all
    }
}

/// The answer over HTTP to `message` with the headers `more`.
fn posted(at: SocketAddr, more: &str, message: &Value) -> Got {
    answer(ask(at, "POST /mcp", more, message.to_string().as_bytes())).unwrap()
}

/// The messages of an answer: one, or as many as there are events.
fn events(got: &Got) -> Vec<Value> {
    if got.headers["content-type"] != "text/event-stream" {
        return vec![got.json()];
    }
    assert_eq!(got.headers["x-accel-buffering"], "no");
    let text = String::from_utf8(got.body.clone()).unwrap();
    let events = text.strip_suffix("\n\n").unwrap().split("\n\n");
    let data = |e: &str| {
        let data = e.strip_prefix("event: message\ndata: ").unwrap();
        serde_json::from_str(data).unwrap()
    };
    events.map(data).collect()
}

/// `v` without what differs from call to call, and from project to project of the same house.
fn timeless(mut v: Value) -> Value {
    for name in ["timing_ms", "seq", "model_hash"] {
        v.as_object_mut().unwrap().remove(name);
    }
    v
}

// ------------------------------------------------------------------ the two ages

#[test]
fn mcp_two_eras() {
    let seen = std::sync::Mutex::new(Vec::new());
    each(&Limits::default(), |c| {
        // The server says who it is and what it can.
        let hello = match c.age {
            Age::Now => {
                let r = c.result("server/discover", json!({}));
                assert_eq!(r["supportedVersions"], json!([MODERN]));
                assert_eq!(r["capabilities"]["extensions"][TASKS], json!({}));
                let me = &r["_meta"]["io.modelcontextprotocol/serverInfo"];
                (me["name"].clone(), r["instructions"].clone())
            }
            Age::Before => {
                let mut version = |asked: &str| {
                    let r = c.result("initialize", json!({"protocolVersion": asked}));
                    assert_eq!(r["capabilities"]["tools"], json!({}));
                    assert_eq!(r["capabilities"]["extensions"].get(TASKS), None);
                    (r["protocolVersion"].clone(), r)
                };
                assert_eq!(version("2025-03-26").0, "2025-03-26");
                assert_eq!(version("2020-01-01").0, "2025-11-25");
                let (latest, r) = version("2025-11-25");
                assert_eq!(latest, "2025-11-25");
                let done = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
                match c.way {
                    Way::Pipes(..) => c.send(&done),
                    Way::Http(at) => {
                        let r = posted(at, "", &done);
                        assert_eq!((r.status, r.body.len()), (202, 0));
                        assert_eq!(r.headers.get("content-type"), None);
                    }
                }
                assert_eq!(c.result("ping", json!({})), json!({}));
                (r["serverInfo"]["name"].clone(), r["instructions"].clone())
            }
        };
        assert_eq!(hello.0, "sikkatu");
        let all = c.result("tools/list", json!({}))["tools"].take();
        let summary = c.tool("model_summary", json!({"project": "house"}));
        assert_eq!((&summary.0["ok"], summary.1), (&json!(true), false));
        // There are no loads on this frame yet, so it is not calculated.
        let refused = c.tool("solve_run", json!({"project": "house"}));
        assert_eq!(refused.0["error"]["code"], "op-failed");
        assert!(refused.1);
        // The arguments that are none are left out: some clients send every field there is.
        let nulls = json!({"project": "house", "id": "wal-1", "pointer": null, "reason": null,
            "dry_run": null});
        assert!(!c.tool("model_get", nulls).1);

        let lines = c.lines();
        let ops: Vec<&str> = lines.iter().map(|l| l.op.as_str()).collect();
        assert_eq!(ops, ["model.summary", "solve.run", "model.get"]);
        for l in &lines {
            assert_eq!((l.actor, l.channel), (Actor::Agent, Channel::Mcp));
        }
        let same = json!([hello.1, all, timeless(summary.0), timeless(refused.0)]);
        seen.lock().unwrap().push(same);
    });
    let seen = seen.into_inner().unwrap();
    assert_eq!(seen.len(), 4);
    for one in &seen {
        assert_eq!(*one, seen[0]);
    }
}

// ------------------------------------------------------------------ the tools

/// The operations that are tools, with their tools.
fn offered() -> Vec<(OpDef, Value)> {
    let dir = a_house();
    let mut settings = Settings::new(dir.path().join("projects"));
    settings.registry = Registry::standard();
    let (input, mut to) = std::io::pipe().unwrap();
    let (from, output) = std::io::pipe().unwrap();
    let server =
        thread::spawn(move || stdio::serve(settings, BufReader::new(input), output).unwrap());
    to.write_all(b"{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"tools/list\"}\n")
        .unwrap();
    drop(to);
    let mut answer: Value = serde_json::from_reader(from).unwrap();
    server.join().unwrap();
    let Value::Array(mut tools) = answer["result"]["tools"].take() else {
        panic!("no list");
    };
    // The two of the server itself go first.
    let own: Vec<Value> = tools.drain(..2).map(|mut t| t["name"].take()).collect();
    assert_eq!(own, ["job_get", "skill_get"]);
    let ops = Registry::standard().ops().iter().filter(|o| o.agent);
    let ops: Vec<OpDef> = ops.copied().collect();
    assert_eq!(ops.len(), tools.len());
    ops.into_iter().zip(tools).collect()
}

#[test]
fn mcp_tools_equal_registry() {
    // What Sikkatu sets itself, or a server does not take, is not asked for.
    let own = [
        "design.iterate.local",
        "design.run.local",
        "design.set.local",
        "plan.apply.blob",
        "project.list.dir",
        "sketch.add.base",
        "sketch.remove.base",
        "sketch.replace.base",
        "struct.derive.local",
        "vrf.apply.blob",
    ];
    let mut left_out = Vec::new();
    let mut many_types = Vec::new();
    for (op, tool) in offered() {
        let mut names: Vec<String> = Vec::new();
        for name in (op.schema)()["properties"]
            .as_object()
            .into_iter()
            .flatten()
        {
            let whole = format!("{}.{}", op.name, name.0);
            match own.contains(&whole.as_str()) {
                true => left_out.push(whole),
                false => names.push(name.0.clone()),
            }
        }
        let project = op.needs_project() || matches!(op.kind, Kind::Create);
        names.extend(project.then(|| "project".to_string()));
        names.extend(["reason".to_string(), "dry_run".to_string()]);
        names.sort();
        let schema = &tool["inputSchema"];
        let fields = schema["properties"].as_object().unwrap();
        assert_eq!(
            fields.keys().collect::<Vec<_>>(),
            names.iter().collect::<Vec<_>>()
        );
        assert!(!names.contains(&"llm".to_string()));
        assert_eq!(
            (&schema["type"], &schema["additionalProperties"]),
            (&json!("object"), &json!(false))
        );

        let mut must = (op.schema)()["required"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        must.extend(project.then(|| "project".into()));
        let destructive = matches!(op.effect, EffectRule::Fixed(Effect::Destructive));
        must.extend(destructive.then(|| "reason".into()));
        assert_eq!(schema["required"], Value::from(must), "{}", op.name);

        // A field says its type itself, whatever the registry refers to for it.
        for (name, field) in fields {
            if !field["type"].is_string() {
                many_types.push(format!("{}.{name}", op.name));
            }
            assert_eq!(field.get("$ref"), None, "{}.{name}", op.name);
        }
        // Inside of it no field may be null, and none may be anything.
        let text = schema.to_string();
        assert!(!text.contains("null"), "{text}");
        let defs = schema["$defs"].as_object().into_iter().flatten();
        for (name, def) in defs.chain(fields) {
            for (field, says) in def["properties"].as_object().into_iter().flatten() {
                let known = ["type", "$ref", "anyOf", "oneOf"];
                let is_known = known.iter().any(|k| says.get(k).is_some());
                assert!(is_known, "{}: {name}.{field}", op.name);
            }
        }
        // What is referred to is there, and nothing else is.
        for (name, _) in schema["$defs"].as_object().into_iter().flatten() {
            assert!(
                text.contains(&format!("\"#/$defs/{name}\"")),
                "{}: {name}",
                op.name
            );
        }
        for part in text.split("\"#/$defs/").skip(1) {
            let name = part.split('"').next().unwrap();
            assert!(schema["$defs"].get(name).is_some(), "{}: {name}", op.name);
        }
    }
    assert_eq!(left_out.len(), own.len(), "{left_out:?}");
    // Either of two things.
    assert_eq!(many_types, ["site.set.boundary", "site.set.setbacks",]);
}

#[test]
fn mcp_tool_names_unique() {
    let mut names: Vec<String> = Vec::new();
    for (op, tool) in offered() {
        let name = tool["name"].as_str().unwrap();
        assert!(
            name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "{name}"
        );
        assert!(name.len() <= 64, "{name}");
        assert_eq!(name, op.name.replace('.', "_"));
        names.push(name.to_string());
    }
    names.extend(["job_get".to_string(), "skill_get".to_string()]);
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all);
    // The name leads back to its operation, one with `_` of its own too.
    let dir = a_house();
    let (mut c, _) = started(dir.path(), Limits::default(), Age::Now);
    let (r, _) = c.tool(
        "arch_move_wall",
        json!({"project": "house", "dry_run": true}),
    );
    assert_eq!(r["op"], "arch.move_wall");
}

/// Some clients send every argument as a text, some make a number of a text that looks like
/// one, and some send a null for what is left out.
#[test]
fn mcp_arguments_are_read_by_their_schema() {
    each(&Limits::default(), |c| {
        for (name, mut sent, meant) in [
            (
                "model_list",
                json!({"kind": "wal", "level": "lvl-1", "limit": "5", "offset": null}),
                json!({"kind": "wal", "level": "lvl-1", "limit": 5}),
            ),
            (
                "site_set",
                json!({"boundary": r#"{"width_mm": "20000", "depth_mm": 30000}"#,
                    "setbacks": "[3000, 3000, 3000, 5000]", "quote": 20, "dry_run": "false"}),
                json!({"boundary": {"width_mm": 20000, "depth_mm": 30000},
                    "setbacks": [3000, 3000, 3000, 5000], "quote": "20"}),
            ),
            (
                "sketch_remove",
                json!({"items": [{"handle": 245}, "{\"room\": 2, \"storey\": \"1\"}"], "reason": true}),
                json!({"items": [{"handle": "245"}, {"room": "2", "storey": 1}]}),
            ),
        ] {
            sent["project"] = "house".into();
            let (reply, _) = c.tool(name, sent);
            assert_ne!(reply["error"]["code"], "bad-args", "{reply}");
            let line = c.lines().pop().unwrap();
            for (field, value) in meant.as_object().unwrap() {
                assert_eq!(&line.args[field], value, "{name}.{field}");
            }
        }
    });
}

#[test]
fn mcp_annotations_match_effect() {
    let mut kinds = Vec::new();
    for (op, tool) in offered() {
        let asks = op.llm != LlmUse::None;
        // Of an effect that depends on the project, the worst.
        let want = match op.effect.strictest() {
            Effect::Read => [true, false, true, false],
            Effect::Additive => [false, false, false, asks],
            Effect::Destructive => [false, true, false, asks],
            Effect::Irreversible => panic!("{} is not open to the agent", op.name),
        };
        let hints = &tool["annotations"];
        assert_eq!(hints.as_object().unwrap().len(), 4);
        let names = [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ];
        assert_eq!(
            names.map(|n| hints[n].as_bool().unwrap()),
            want,
            "{}",
            op.name
        );
        kinds.push((op.effect.catalog_text(), want));
    }
    for (effect, destroys) in [("additive/destructive", true), ("additive", false)] {
        assert!(kinds
            .iter()
            .any(|(e, want)| e == effect && want[1] == destroys));
    }
}

#[test]
fn mcp_retry_line() {
    // "Effect", "Gates" and "Repeating", in Russian.
    let heads = [
        "\n\u{42d}\u{444}\u{444}\u{435}\u{43a}\u{442}: ",
        "\n\u{412}\u{43e}\u{440}\u{43e}\u{442}\u{430}: ",
        "\n\u{41f}\u{43e}\u{432}\u{442}\u{43e}\u{440}: ",
    ];
    for (op, tool) in offered() {
        let text = tool["description"].as_str().unwrap();
        let reads = op.effect.possible() == [Effect::Read];
        let has = heads.map(|h| text.matches(h).count());
        assert_eq!(has, [1, 1, usize::from(!reads)], "{text}");
        // Only the dialogue of Sikkatu puts values in the place of references.
        assert!(!text.contains("{{"), "{text}");
        // The gate names what it looks at.
        let gate = text.split(heads[1]).nth(1).unwrap().lines().next().unwrap();
        assert_eq!(
            gate.contains("project_status"),
            sikkatu_ops::gate(op.name).is_some()
        );
        if op.name == "solve.run" {
            for part in ["piles", "norm-data", "stale-loads"] {
                assert!(gate.contains(part), "{gate}");
            }
            let words = text.lines().next().unwrap();
            assert!(
                words.contains("loads.build") && words.ends_with('.'),
                "{words}"
            );
        }
    }
}

// ------------------------------------------------------------------ what is read

#[test]
fn mcp_resources_via_dispatch() {
    // A reading is waited for however short a tool is: there is no job for it.
    each(&waiting(0), |c| {
        Store::create(&c.projects.join("\u{434}\u{43e}\u{43c} 2"), &house_a()).unwrap();
        fs::create_dir(c.projects.join("empty")).unwrap();
        let all = c.result("resources/list", json!({}))["resources"].take();
        let uris: Vec<&str> = all
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["uri"].as_str().unwrap())
            .collect();
        assert_eq!(uris.len(), 10);
        assert_eq!(uris[0], "sikkatu://house/status");
        assert_eq!(uris[5], "sikkatu://%D0%B4%D0%BE%D0%BC%202/status");

        let forms = c.result("resources/templates/list", json!({}))["resourceTemplates"].take();
        let mut read = Vec::new();
        for f in forms.as_array().unwrap() {
            assert!(f["description"].as_str().is_some_and(|d| !d.is_empty()));
            let uri = f["uriTemplate"].as_str().unwrap();
            let uri = uri.replace("{project}", "house").replace("{id}", "wal-1");
            let mut r = c.result("resources/read", json!({"uri": uri}));
            let one = r["contents"][0].take();
            assert_eq!(
                (&one["uri"], &one["mimeType"]),
                (&json!(uri), &json!("application/json"))
            );
            let reply: Value = serde_json::from_str(one["text"].as_str().unwrap()).unwrap();
            assert_eq!((&reply["ok"], &reply["op"]), (&json!(true), &f["name"]));
            read.push(reply["op"].as_str().unwrap().to_string());
        }
        assert_eq!(
            read,
            [
                "project.status",
                "model.summary",
                "brief.summary",
                "verify.all",
                "out.list",
                "model.get"
            ]
        );
        // Every one is a line of the journal like any other reading.
        let lines = c.lines();
        assert_eq!(
            lines.iter().map(|l| &l.op).collect::<Vec<_>>(),
            read.iter().collect::<Vec<_>>()
        );
        for l in &lines {
            assert_eq!(
                (l.channel, l.effect, l.actor),
                (Channel::Mcp, Effect::Read, Actor::Agent)
            );
        }
        // The name of a project comes as the list has it, or as it is.
        for uri in [uris[5], "sikkatu://\u{434}\u{43e}\u{43c} 2/status"] {
            if !(uri.is_ascii() || matches!(c.way, Way::Pipes(..))) {
                continue;
            }
            assert!(c
                .ask("resources/read", json!({"uri": uri}))
                .get("error")
                .is_none());
        }
        let absent = if c.age == Age::Now { -32602 } else { -32002 };
        for uri in [
            "sikkatu://none/status",
            "sikkatu://house/model/wal-999",
            "sikkatu://house/nothing",
            "sikkatu://house",
            "sikkatu://..%2Fhouse/status",
            "file:///etc/passwd",
        ] {
            let (code, data) = c.fault("resources/read", json!({"uri": uri}));
            assert_eq!((code, &data["uri"]), (absent, &json!(uri)));
        }
    });
}

#[test]
fn mcp_prompts_equal_skills() {
    each(&Limits::default(), |c| {
        let all = c.result("prompts/list", json!({}))["prompts"].take();
        let list = c.result("skills/list", json!({}))["skills"].take();
        assert_eq!(all.as_array().unwrap().len(), skills().len());
        assert_eq!(list.as_array().unwrap().len(), skills().len());
        for (i, s) in skills().iter().enumerate() {
            let file = fs::read_to_string(repo().join(format!("data/skills/{}.md", s.name)));
            let (head, body) = file.unwrap()[4..]
                .split_once("\n---\n")
                .map(|(h, b)| (h.to_string(), b.trim().to_string()))
                .unwrap();
            let when = head
                .lines()
                .find_map(|l| l.strip_prefix("when: "))
                .unwrap()
                .to_string();
            assert_eq!(
                (&all[i]["name"], &all[i]["description"]),
                (&json!(s.name), &json!(when))
            );
            let got = c.result("prompts/get", json!({"name": s.name}));
            assert_eq!(
                got["messages"],
                json!([{"role": "user", "content": {"type": "text", "text": body}}])
            );

            // The same for a client that shows its model no prompts.
            let r = c.result(
                "tools/call",
                json!({"name": "skill_get", "arguments": {"name": s.name}}),
            );
            assert_eq!(
                (&r["content"][0]["text"], &r["isError"]),
                (&json!(body), &json!(false))
            );

            // And as a skill of the protocol: the file is what the list says it is.
            let (uri, digest) = (&list[i]["uri"], &list[i]["resources"][0]["digest"]);
            assert_eq!(uri, &json!(format!("skill://sikkatu/{}/SKILL.md", s.name)));
            let mut r = c.result("resources/read", json!({"uri": uri}));
            let Value::String(file) = r["contents"][0]["text"].take() else {
                panic!("no text");
            };
            assert_eq!(
                digest,
                &json!(format!("sha256:{}", sha256_hex(file.as_bytes()).as_str()))
            );
            assert_eq!(list[i]["resources"][0]["size"], file.len());
            let (head, rest) = file
                .strip_prefix("---\n")
                .unwrap()
                .split_once("\n---\n")
                .unwrap();
            let words = &list[i]["frontmatter"];
            assert_eq!(
                head,
                format!("name: {}\ndescription: {}", s.name, words["description"])
            );
            assert_eq!(
                (&words["name"], rest.trim()),
                (&json!(s.name), body.as_str())
            );
            assert_eq!(
                c.result("skills/get", json!({"uri": uri}))["skill"],
                list[i]
            );
        }
        for (method, params) in [
            ("prompts/get", json!({"name": "none"})),
            (
                "skills/get",
                json!({"uri": "skill://sikkatu/none/SKILL.md"}),
            ),
        ] {
            assert_eq!(c.fault(method, params).0, -32602);
        }
        let (r, refused) = c.tool("skill_get", json!({"name": "none"}));
        assert_eq!(
            (&r["error"]["data"]["reason"], refused),
            (&json!("skill-unknown"), true)
        );
        // Reading the rules is no business of a project.
        assert_eq!(c.lines().len(), 0);
    });
}

// ------------------------------------------------------------------ calls that take time

#[test]
fn mcp_progress() {
    each(&waiting(20_000), |c| {
        // A string or a number.
        let token = match c.age {
            Age::Now => json!("t-1"),
            Age::Before => json!(7),
        };
        let mut params = json!({"name": "probe_look", "_meta": {"progressToken": token},
            "arguments": {"project": "house", "ms": 3500}});
        assert_eq!(c.result("tools/call", params.clone())["isError"], false);
        let told = std::mem::take(&mut c.told);
        assert!(told.len() >= 2, "{told:?}");
        let mut last = 0;
        for t in &told {
            assert_eq!(t["method"], "notifications/progress");
            let p = &t["params"];
            assert_eq!(p["progressToken"], token);
            assert!(p["message"].as_str().unwrap().contains("probe.look"), "{t}");
            assert!(p["progress"].as_u64().unwrap() > last, "{told:?}");
            last = p["progress"].as_u64().unwrap();
        }
        // One that did not ask for it hears nothing.
        params["_meta"] = json!({});
        params["arguments"]["ms"] = 1200.into();
        c.result("tools/call", params);
        assert!(c.told.is_empty());
    });
    // A client that takes no events gets the answer alone.
    let s = server_with(waiting(20_000));
    let r = posted(
        s.at,
        "Accept: application/json|",
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "probe_look", "arguments": {"project": "house", "ms": 1500},
            "_meta": {"progressToken": 1}}}),
    );
    assert_eq!(r.json()["result"]["isError"], false);
}

#[test]
fn mcp_a_long_call_is_a_job() {
    each(&waiting(300), |c| {
        let gate = c.gate();
        let long = json!({"project": "house", "until": gate, "words": "\",\"reply\":"});
        let (job, refused) = c.tool("probe_change", long.clone());
        assert_eq!(
            (&job["state"], &job["op"], refused),
            (&json!("running"), &json!("probe.change"), false)
        );
        assert!(job["message"].as_str().unwrap().contains("job_get"));
        let (still, _) = c.tool("job_get", json!({"job": job["job"]}));
        assert_eq!(
            (&still["state"], &still["asked_at"]),
            (&json!("running"), &job["asked_at"])
        );
        fs::write(gate, "").unwrap();
        let (done, refused) = c.ended(&job);
        assert_eq!((&done["job"], refused), (&job["job"], false));
        assert_eq!(done["reply"]["result"]["words"], long["words"]);
        // It may be asked again, and it was made once.
        assert_eq!(c.ended(&job), (done, false));
        assert_eq!(c.lines().len(), 1);

        // A refusal that took its time is one here as well.
        let gate = c.gate();
        let (job, _) = c.tool(
            "probe_look",
            json!({"project": "house", "until": gate, "fail": true}),
        );
        assert_eq!(job["state"], "running");
        fs::write(gate, "").unwrap();
        let (done, refused) = c.ended(&job);
        assert_eq!((&done["reply"]["ok"], refused), (&json!(false), true));
        for none in [json!({"job": "j-1"}), json!({"job": "../house"}), json!({})] {
            let (r, refused) = c.tool("job_get", none);
            assert_eq!(
                (&r["error"]["data"]["reason"], refused),
                (&json!("job-unknown"), true)
            );
        }
    });
}

#[test]
fn mcp_a_long_call_is_a_task() {
    let look = |c: &mut Client, more: Value| {
        let mut params = json!({"name": "probe_look", "arguments": more});
        params["arguments"]["project"] = "house".into();
        c.result("tools/call", params)
    };
    // One that is quick is answered as ever.
    let dir = a_house();
    let (mut c, _) = started(dir.path(), Limits::default(), Age::Now);
    c.takes = json!({TASKS: {}});
    assert_eq!(look(&mut c, json!({}))["resultType"], "complete");

    let dir = a_house();
    let s = server_with(waiting(300));
    let over_http = Client::new(Way::Http(s.at), Age::Now, s.projects());
    for mut c in [started(dir.path(), waiting(300), Age::Now).0, over_http] {
        c.takes = json!({TASKS: {}});
        let gate = c.gate();
        let task = look(&mut c, json!({"until": gate, "words": "w"}));
        assert_eq!(
            (&task["resultType"], &task["status"]),
            (&json!("task"), &json!("working"))
        );
        assert!(
            task["ttlMs"].as_u64().unwrap() > 0 && task["pollIntervalMs"].as_u64().unwrap() > 0
        );
        let id = json!({"taskId": task["taskId"]});
        let still = c.result("tasks/get", id.clone());
        assert_eq!(
            (&still["resultType"], &still["status"]),
            (&json!("complete"), &json!("working"))
        );
        fs::write(gate, "").unwrap();
        let ended = |c: &mut Client, id: &Value| {
            until(|| Some(c.result("tasks/get", id.clone())).filter(|r| r["status"] != "working"))
        };
        let done = ended(&mut c, &id);
        assert_eq!(
            (&done["status"], &done["createdAt"]),
            (&json!("completed"), &task["createdAt"])
        );
        assert_eq!(done["result"]["structuredContent"]["result"]["words"], "w");
        assert_eq!(done["result"]["isError"], false);
        assert_eq!(c.result("tasks/update", id.clone()).get("status"), None);

        // One that is asked to stop stops.
        let gate = c.gate();
        let task = look(&mut c, json!({"until": gate}));
        let id = json!({"taskId": task["taskId"]});
        c.result("tasks/cancel", id.clone());
        let done = ended(&mut c, &id);
        let error = &done["result"]["structuredContent"]["error"];
        assert_eq!(
            (&error["data"]["reason"], &done["result"]["isError"]),
            (&json!("stopped"), &json!(true))
        );

        assert_eq!(c.fault("tasks/get", json!({"taskId": "j-1"})).0, -32602);
        // A client that has not said it takes tasks gets none.
        c.takes = json!({});
        let (code, data) = c.fault("tasks/get", id);
        assert_eq!(code, -32021);
        assert_eq!(
            data,
            json!({"requiredCapabilities": {"extensions": {TASKS: {}}}})
        );
        let gate = c.gate();
        let job = look(&mut c, json!({"until": gate}));
        assert_eq!(
            (&job["resultType"], &job["structuredContent"]["state"]),
            (&json!("complete"), &json!("running"))
        );
        fs::write(gate, "").unwrap();
    }
}

#[test]
fn mcp_job_survives_its_server() {
    let dir = a_house();
    let (mut c, server) = started(dir.path(), waiting(0), Age::Before);
    let gate = c.gate();
    let (job, _) = c.tool(
        "probe_change",
        json!({"project": "house", "until": gate, "words": "w"}),
    );
    // The client goes, and the next one asks a server of its own.
    drop(c);
    let (mut c, _) = started(dir.path(), waiting(0), Age::Now);
    let (still, _) = c.tool("job_get", json!({"job": job["job"]}));
    assert_eq!(
        (&still["state"], &still["job"]),
        (&json!("running"), &job["job"])
    );
    // The first server ends what it has begun, and then itself.
    fs::write(gate, "").unwrap();
    server.join().unwrap();
    let (done, _) = c.tool("job_get", json!({"job": job["job"]}));
    assert_eq!(
        (&done["state"], &done["reply"]["result"]["words"]),
        (&json!("done"), &json!("w"))
    );
    // The server over HTTP knows it too: the projects are the same.
    let s = Running {
        at: begin(dir.path(), waiting(0)).0,
        log: Default::default(),
        dir,
    };
    let mut c = Client::new(Way::Http(s.at), Age::Before, s.projects());
    assert_eq!(c.ended(&job), (done, false));
    assert_eq!(s.lines("house").len(), 1);
}

#[test]
fn mcp_a_client_cancels() {
    let long = json!({"name": "probe_change", "arguments": {"project": "house", "ms": 60_000}});
    let stopped = |lines: &dyn Fn() -> Vec<Line>, n: usize| {
        let l = until(|| lines().get(n - 1).cloned());
        assert_eq!(
            (l.op.as_str(), l.result.as_str()),
            ("probe.change", "op-failed")
        );
    };
    for age in [Age::Now, Age::Before] {
        // By the input and the output: by its id, and nothing is answered to it.
        let dir = a_house();
        let (mut c, server) = started(dir.path(), Limits::default(), age);
        let (request, _) = c.request("tools/call", long.clone());
        c.send(&request);
        // Another request is answered meanwhile, and it is not the one that is cancelled.
        assert!(!c.tool("ops_catalog", json!({})).1);
        let cancel = |id: &Value| json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id}});
        c.send(&cancel(&json!(1000)));
        c.send(&cancel(&request["id"]));
        stopped(&|| c.lines(), 1);
        assert!(!c.tool("model_summary", json!({"project": "house"})).1);
        drop(c);
        server.join().unwrap();
    }

    // Over HTTP: since 2026-07-28 to hang up is to cancel.
    let s = server_with(waiting(60_000));
    let mut c = Client::new(Way::Http(s.at), Age::Now, s.projects());
    let (request, headers) = c.request("tools/call", long.clone());
    drop(ask(
        s.at,
        "POST /mcp",
        &headers,
        request.to_string().as_bytes(),
    ));
    stopped(&|| s.lines("house"), 1);
    // Before that a client says so, whether it has heard of the call meanwhile or not.
    let mut old = Client::new(Way::Http(s.at), Age::Before, s.projects());
    for hears in [false, true] {
        let mut params = long.clone();
        params["_meta"] = json!({"progressToken": 1});
        let (request, _) = old.request("tools/call", params);
        let accept = if hears {
            "Accept: text/event-stream|"
        } else {
            ""
        };
        let open = ask(s.at, "POST /mcp", accept, request.to_string().as_bytes());
        // The server has begun it.
        let calls = 2 + usize::from(hears);
        until(|| (s.jobs().len() == calls).then_some(()));
        if hears {
            open.peek(&mut [0]).unwrap();
        }
        let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": request["id"]}});
        assert_eq!(posted(s.at, "", &cancel).status, 202);
        let r = answer(open).unwrap();
        if hears {
            assert!(events(&r)
                .iter()
                .all(|e| e["method"] == "notifications/progress"));
        } else {
            assert_eq!((r.status, r.body.len()), (202, 0));
        }
        stopped(&|| s.lines("house"), calls);
    }
    // One that only hung up did not: its call goes on.
    let short = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "probe_change", "arguments": {"project": "house", "ms": 1500}}});
    drop(ask(s.at, "POST /mcp", "", short.to_string().as_bytes()));
    let l = until(|| s.lines("house").get(3).cloned());
    assert_eq!(l.result, "ok");
}

// ------------------------------------------------------------------ what is no request

#[test]
fn mcp_what_is_wrong_is_told() {
    each(&Limits::default(), |c| {
        assert_eq!(c.fault("no/such", json!({})).0, -32601);
        assert_eq!(c.fault("tools/list", json!({"cursor": "x"})).0, -32602);
        assert_eq!(c.fault("tools/call", json!({"name": 5})).0, -32602);
        let odd = json!({"name": "model_summary", "arguments": []});
        assert_eq!(c.fault("tools/call", odd).0, -32602);
        // An operation closed to the agent is no tool at all.
        for name in ["project_delete", "model.summary", "llm"] {
            let (code, data) = c.fault("tools/call", json!({"name": name}));
            assert_eq!((code, &data["code"]), (-32602, &json!("unknown-op")));
        }
        // What the arguments lack is told the model, which can mend it.
        for (args, path) in [
            (json!({"project": "house", "llm": "live"}), "/llm"),
            (json!({"project": "house", "id": ["wal-1"]}), "/id"),
        ] {
            let (r, refused) = c.tool("model_get", args);
            assert_eq!((&r["error"]["data"]["path"], refused), (&json!(path), true));
        }
        let (r, _) = c.tool("model_get", json!({"id": "wal-1"}));
        assert_eq!(r["error"]["data"]["reason"], "project-required");
        let (r, _) = c.tool("model_get", json!({"project": ["house"]}));
        assert_eq!(r["error"]["data"]["reason"], "call-invalid");
        // What only the other age knows.
        let other = match c.age {
            Age::Now => ["initialize", "ping"],
            Age::Before => ["tasks/get", "tasks/cancel"],
        };
        for method in other {
            assert_eq!(c.fault(method, json!({"taskId": "j"})).0, -32601);
        }
    });
    let dir = a_house();
    let (mut c, _) = started(dir.path(), Limits::default(), Age::Before);
    let Way::Pipes(to, _) = &mut c.way else {
        unreachable!()
    };
    let sent = [
        "nonsense",
        "",
        "5",
        "[]",
        r#"{"id": 1, "method": "ping"}"#,
        r#"{"jsonrpc": "2.0", "id": null, "method": "ping"}"#,
        r#"{"jsonrpc": "2.0", "id": 2}"#,
        r#"{"jsonrpc": "2.0", "id": 3, "method": "ping", "params": []}"#,
        r#"{"jsonrpc": "2.0", "id": 4, "result": {}}"#,
        r#"{"jsonrpc": "2.0", "id": 5, "method": "server/discover"}"#,
        r#"[{"jsonrpc": "2.0", "id": 6, "method": "ping"}, {"jsonrpc": "2.0", "method": "notifications/initialized"}, [], {"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "ops_verify", "arguments": {"project": "house"}}}]"#,
        r#"[{"jsonrpc": "2.0", "method": "notifications/initialized"}]"#,
        r#"{"jsonrpc": "2.0", "id": "last", "method": "ping"}"#,
    ];
    to.write_all((sent.join("\r\n") + "\n").as_bytes()).unwrap();
    let mut codes = Vec::new();
    // The several come when they are ready, the others one after another.
    let mut several = Vec::new();
    loop {
        let v = c.next();
        if v["id"] == "last" {
            break;
        }
        match v.as_array() {
            Some(all) => several = all.clone(),
            None => codes.push((v["id"].clone(), v["error"]["code"].as_i64().unwrap())),
        }
    }
    let no = Value::Null;
    let want = [
        (no.clone(), -32700),
        (no.clone(), -32600),
        (no.clone(), -32600),
        (json!(1), -32600),
        (no, -32600),
        (json!(2), -32600),
        (json!(3), -32600),
        (json!(5), -32602),
    ];
    assert_eq!(codes, want);
    if several.is_empty() {
        several = c.next().as_array().unwrap().clone();
    }
    let ids: Vec<&Value> = several.iter().map(|v| &v["id"]).collect();
    assert_eq!(ids, [&json!(6), &json!(null), &json!(7)]);
    assert_eq!(several[2]["result"]["isError"], false);
}

#[test]
fn mcp_headers_are_held_to_the_message() {
    let s = server();
    let meta = |version: &str| json!({"_meta": {VERSION: version, CAPABILITIES: {}}});
    let send = |headers: &str, method: &str, params: Value| {
        let v = json!({"jsonrpc": "2.0", "id": 9, "method": method, "params": params});
        let r = posted(s.at, headers, &v);
        let v = r.json();
        assert_eq!(v["id"], 9);
        (r.status, v["error"]["code"].as_i64().unwrap_or(0), v)
    };
    let list = "Mcp-Method: tools/list|";
    let today = "MCP-Protocol-Version: 2026-07-28|";
    let both = format!("{today}{list}");
    assert_eq!(send(&both, "tools/list", meta(MODERN)).0, 200);
    let named = |name: &str| format!("{today}Mcp-Method: resources/read|Mcp-Name: {name}|");
    let uri = "sikkatu://house/status";
    let mut reads = meta(MODERN);
    reads["uri"] = uri.into();
    for (headers, method, params, want) in [
        // The headers say the same as the message.
        (list.to_string(), "tools/list", meta(MODERN), (400, -32020)),
        (today.to_string(), "tools/list", meta(MODERN), (400, -32020)),
        (
            format!("{today}Mcp-Method: Tools/list|"),
            "tools/list",
            meta(MODERN),
            (400, -32020),
        ),
        (
            format!("MCP-Protocol-Version: 2025-11-25|{list}"),
            "tools/list",
            meta(MODERN),
            (400, -32020),
        ),
        (
            named("sikkatu://house/brief"),
            "resources/read",
            reads.clone(),
            (400, -32020),
        ),
        (
            named("=?base64?AAAA?="),
            "resources/read",
            reads.clone(),
            (400, -32020),
        ),
        (
            named(&format!(" {uri}  ")),
            "resources/read",
            reads.clone(),
            (200, 0),
        ),
        (
            named("=?base64?c2lra2F0dTovL2hvdXNlL3N0YXR1cw==?="),
            "resources/read",
            reads,
            (200, 0),
        ),
        // The message says what it is.
        (both.clone(), "tools/list", json!({}), (400, -32602)),
        (
            both.clone(),
            "tools/list",
            json!({"_meta": {VERSION: MODERN}}),
            (400, -32602),
        ),
        (
            format!("MCP-Protocol-Version: 2030-01-01|{list}"),
            "tools/list",
            meta("2030-01-01"),
            (400, -32022),
        ),
        (
            "MCP-Protocol-Version: 1999-01-01|".into(),
            "tools/list",
            json!({}),
            (400, -32022),
        ),
        (
            "MCP-Protocol-Version: 2025-06-18|".into(),
            "tools/list",
            json!({}),
            (200, 0),
        ),
        // Another status than 200 for a request that was understood is of today alone.
        (
            format!("{today}Mcp-Method: no/such|"),
            "no/such",
            meta(MODERN),
            (404, -32601),
        ),
        (String::new(), "no/such", json!({}), (200, -32601)),
    ] {
        let (status, code, v) = send(&headers, method, params);
        assert_eq!((status, code), want, "{headers} {v}");
        if code == -32022 {
            let data = &v["error"]["data"];
            assert!(headers.contains(data["requested"].as_str().unwrap()));
            assert!(!data["supported"].as_array().unwrap().is_empty());
        }
    }

    // There is no stream of the server. A client that asks for one is told so a second later:
    // the one in Operit does not outlive an answer that is quicker.
    let began = Instant::now();
    let r = s.get("/mcp");
    assert_eq!((r.status, r.headers["allow"].as_str()), (405, "POST"));
    assert!(began.elapsed() >= Duration::from_secs(1));
    // The rules of the server hold here as well.
    let head = format!("POST /mcp HTTP/1.1|Host: {}|Content-Length: 2||", s.at);
    assert_eq!(
        answer(raw(s.at, &head, b"{}")).unwrap().no(),
        no(401, "unauthorized", "")
    );
    let r = s.post("/mcp", "Origin: http://evil.example|", b"{}");
    assert_eq!(r.no(), bad(403, "http-origin"));
    let r = s.post("/mcp", "", json!({"id": TOKEN}).to_string().as_bytes());
    assert_eq!(r.no(), bad(400, "http-token-place"));
    // The log says which operation was called.
    let call = json!({"name": "model_summary", "arguments": {"project": "house"}});
    Client::new(Way::Http(s.at), Age::Before, s.projects()).result("tools/call", call);
    assert!(s
        .logged("model.summary")
        .contains("POST /mcp model.summary house 200"));
}
