// SPDX-License-Identifier: AGPL-3.0-or-later
//! The client of the model against a stand-in of its API on this machine (`common`):
//! structured answers and their repair, quotes, replay, the cache of `live`, the key and
//! the addresses; from PR 3.11 the request of each profile, the repeats after 429, 5xx
//! and a broken connection, answers cut off or declined, wrong answers left out of the
//! cache, a torn `llm.jsonl` and answers asked ahead; from PR 4.7 a profile for each class
//! of tasks, the limit of tokens of a project and what a client tells of its requests; from
//! PR 6.9 the model of the caller and several requests at a time.

mod common;

use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{
    anthropic, anthropic_stopped, files, openai, project, status, write_mode, Reply, Server, DROP,
    SLOW,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_llm::{
    broke_off, keep_records, quote_problems, schema_of, spent, spent_total, Ask, Asked, Asking,
    Config, Failure, Going, Image, Lent, LlmClient, LlmError, Message, Mode, Problem, Record,
    Reply as Answered, Request, Source as From, Spent, TaskClass, Transport, Watch, LLM_AHEAD,
    LLM_JSONL, LLM_TORN,
};

#[derive(Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Answer {
    facts: Vec<Fact>,
}

#[derive(Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Fact {
    field: String,
    #[schemars(range(min = 1, max = 3))]
    value: u32,
    source: Source,
}

#[derive(Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Source {
    kind: String,
    quote: Option<String>,
}

const WORDS: &str = "We need a two-storey house, entry from the south.";

fn request(version: u32, words: &str) -> Request {
    Request {
        task: TaskClass::Extract,
        prompt_id: "brief-parse".into(),
        prompt_version: version,
        system: format!("Read the words of the user (template {version})."),
        messages: vec![Message::user(words)],
        schema: None,
        temperature: 0.0,
        max_tokens: 2000,
    }
}

fn good() -> String {
    json!({"facts": [{"field": "levels_count", "value": 2,
        "source": {"kind": "user", "quote": "two-storey house"}}]})
    .to_string()
}

/// The value is out of its bounds: the schema refuses it.
fn out_of_bounds() -> String {
    json!({"facts": [{"field": "levels_count", "value": 7,
        "source": {"kind": "user", "quote": "two-storey house"}}]})
    .to_string()
}

/// Valid by the schema, but the quote is not in the words.
fn bad_quote() -> String {
    json!({"facts": [{"field": "levels_count", "value": 2,
        "source": {"kind": "user", "quote": "three-storey house"}}]})
    .to_string()
}

fn quotes(v: &Value) -> Vec<Problem> {
    quote_problems(v, WORDS)
}

fn records(root: &Path) -> Vec<Record> {
    std::fs::read_to_string(root.join(LLM_JSONL))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// A project talking to `server` as profile `api` (`anthropic`), its key in a file
/// outside the project.
fn live(dir: &Path, server: &Server, model: &str) -> std::path::PathBuf {
    let key = dir.join("secrets/key");
    if !key.exists() {
        write_mode(&key, "test-key-0000", 0o600);
    }
    project(dir, "anthropic", &server.url(), model, Some(&key))
}

fn clock() -> String {
    "2026-12-15T10:00:00Z".to_string()
}

#[test]
fn structured_repair_ok() {
    let d = tempfile::tempdir().unwrap();
    // A fenced answer out of bounds, then a right one in prose.
    let server = Server::start(vec![
        anthropic(&format!("```json\n{}\n```", out_of_bounds())),
        anthropic(&format!("Here is the answer: {}", good())),
    ]);
    let root = live(d.path(), &server, "model-a");
    let mut c = LlmClient::new(Mode::Live, &root).unwrap().with_clock(clock);
    let got = c.structured::<Answer>(request(1, WORDS), &quotes).unwrap();
    assert_eq!(got.attempt, 2);
    assert_eq!(got.value.facts[0].value, 2);
    // The repair went with the first answer and its fault.
    let sent: Value = serde_json::from_str(&server.got()[1].body).unwrap();
    let msgs = sent["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[1]["role"], "assistant");
    assert!(msgs[2]["content"]
        .as_str()
        .unwrap()
        .contains("/facts/0/value"));
    let recs = records(&root);
    assert_eq!(recs.iter().map(|r| r.attempt).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(
        recs[1].response.json.as_ref().unwrap()["facts"][0]["value"],
        2
    );
    assert_eq!(recs[0].usage.input_tokens, 120);
    assert_eq!(recs[0].ts, clock());
    // The same from the record, without the network.
    let mut r = LlmClient::new(Mode::Replay(root.join(LLM_JSONL)), &root).unwrap();
    let again = r.structured::<Answer>(request(1, WORDS), &quotes).unwrap();
    assert_eq!((again.value, again.attempt), (got.value, 2));
    assert_eq!(server.count(), 2);
}

#[test]
fn structured_repair_fail() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![
        anthropic(&out_of_bounds()),
        anthropic("I do not know."),
    ]);
    let root = live(d.path(), &server, "model-a");
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    match c.structured::<Answer>(request(1, WORDS), &quotes) {
        Err(LlmError::InvalidOutput { problems, attempts }) => {
            assert_eq!(attempts, 2);
            assert_eq!(
                problems,
                [Problem::new("", "the answer holds no JSON object")]
            );
        }
        other => panic!("{other:?}"),
    }
    // Both answers are on record, nothing else happened.
    assert_eq!(records(&root).len(), 2);
    assert_eq!(server.count(), 2);
}

#[test]
fn quote_not_found_is_invalid() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&bad_quote())]);
    let root = live(d.path(), &server, "model-a");
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    match c.structured::<Answer>(request(1, WORDS), &quotes) {
        Err(LlmError::InvalidOutput { problems, .. }) => {
            assert_eq!(problems.len(), 1);
            assert_eq!(problems[0].pointer, "/facts/0/source/quote");
        }
        other => panic!("{other:?}"),
    }
    // The quote is compared without regard to white space and case.
    let server = Server::start(vec![anthropic(
        &good().replace("two-storey house", "TWO-STOREY   house"),
    )]);
    let root = live(&d.path().join("2"), &server, "model-a");
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    assert_eq!(
        c.structured::<Answer>(request(1, WORDS), &quotes)
            .unwrap()
            .attempt,
        1
    );
}

#[test]
fn replay_miss_reports_diff() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    let file = root.join(LLM_JSONL);
    // The template changed: its version and its text.
    let mut r = LlmClient::new(Mode::Replay(file.clone()), &root).unwrap();
    match r.structured::<Answer>(request(2, WORDS), &quotes) {
        Err(LlmError::ReplayMiss { key, nearest }) => {
            let n = nearest.unwrap();
            assert_ne!(key, n.key);
            assert_eq!((n.prompt_id.as_str(), n.prompt_version), ("brief-parse", 1));
            assert_eq!(n.diff, ["prompt_version 1 -> 2", "system"]);
        }
        other => panic!("{other:?}"),
    }
    // Other words: the message differs.
    let mut r = LlmClient::new(Mode::Replay(file.clone()), &root).unwrap();
    match r.structured::<Answer>(request(1, "A one-storey house."), &quotes) {
        Err(LlmError::ReplayMiss { nearest, .. }) => {
            assert_eq!(nearest.unwrap().diff, ["messages/0"])
        }
        other => panic!("{other:?}"),
    }
    // A replay never goes to the network, and a missing file is said plainly.
    assert_eq!(server.count(), 1);
    match LlmClient::new(Mode::Replay(d.path().join("none.json")), &root) {
        Err(LlmError::Unavailable { reason }) => assert!(reason.contains("none.json")),
        other => panic!("{other:?}"),
    }
    // Off asks nobody.
    let mut off = LlmClient::new(Mode::Off, &root).unwrap();
    assert_eq!(
        off.structured::<Answer>(request(1, WORDS), &quotes).err(),
        Some(LlmError::Off)
    );
}

#[test]
fn cache_hit_same_model_only() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![
        anthropic(&good()),
        anthropic(&good()),
        anthropic(&good()),
    ]);
    let root = live(d.path(), &server, "model-a");
    let first = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    assert_eq!(server.count(), 1);
    // The same model at temperature 0: from the record, no request.
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    assert_eq!(
        c.structured::<Answer>(request(1, WORDS), &quotes)
            .unwrap()
            .value,
        first.value
    );
    assert_eq!(server.count(), 1);
    // Another model: a request, and a record of that model.
    let root_b = project(
        d.path(),
        "anthropic",
        &server.url(),
        "model-b",
        Some(&d.path().join("secrets/key")),
    );
    assert_eq!(root_b, root);
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.structured::<Answer>(request(1, WORDS), &quotes).unwrap();
    assert_eq!(server.count(), 2);
    let models: Vec<String> = records(&root).into_iter().map(|r| r.model).collect();
    assert_eq!(models, ["model-a", "model-b"]);
    // Above temperature 0 nothing is taken from the record.
    let mut warm = request(1, WORDS);
    warm.temperature = 0.7;
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.structured::<Answer>(warm, &quotes).unwrap();
    assert_eq!(server.count(), 3);
}

#[test]
fn secret_not_logged() {
    const KEY: &str = "sk-test-7f3c2a9e5b1d4c6a8e0f2b4d6a8c0e1f";
    let d = tempfile::tempdir().unwrap();
    let key_file = d.path().join("secrets/key");
    write_mode(&key_file, KEY, 0o600);
    // The profile refuses, and its refusal repeats the key.
    let server = Server::start(vec![
        anthropic(&good()),
        Reply {
            status: 401,
            headers: Vec::new(),
            body: format!("{{\"error\": \"invalid x-api-key {KEY}\"}}"),
        },
    ]);
    let root = project(
        d.path(),
        "anthropic",
        &server.url(),
        "model-a",
        Some(&key_file),
    );
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.structured::<Answer>(request(1, WORDS), &quotes).unwrap();
    let mut other = request(1, WORDS);
    other.temperature = 0.5;
    let err = c.structured::<Answer>(other, &quotes).unwrap_err();
    let shown = format!("{err} {err:?}");
    assert!(shown.contains("401") && !shown.contains(KEY), "{shown}");
    // The key went to the profile in its header and nowhere else.
    let got = server.got();
    assert_eq!(got[0].headers["x-api-key"], KEY);
    assert!(!got[0].body.contains(KEY));
    for (path, bytes) in files(&root) {
        assert!(
            !bytes.windows(KEY.len()).any(|w| w == KEY.as_bytes()),
            "{} holds the key",
            path.display()
        );
    }
    // A key file inside the project or readable by others is refused, without the key.
    for (file, mode) in [
        (root.join("key"), 0o600),
        (d.path().join("open-key"), 0o644),
    ] {
        write_mode(&file, KEY, mode);
        let r = project(d.path(), "anthropic", &server.url(), "model-a", Some(&file));
        match LlmClient::new(Mode::Live, &r)
            .unwrap()
            .complete(&request(1, WORDS))
        {
            Err(LlmError::Unavailable { reason }) => assert!(!reason.contains(KEY), "{reason}"),
            other => panic!("{other:?}"),
        }
    }
    // A config that puts the key where it does not belong names no value.
    match Config::from_json(&format!(
        r#"{{"profiles": {{"api": {{"format": "anthropic", "url": "https://h", "model": "m", "key": "{KEY}"}}}}}}"#
    )) {
        Err(LlmError::Unavailable { reason }) => assert!(!reason.contains(KEY), "{reason}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn egress_whitelist() {
    let d = tempfile::tempdir().unwrap();
    // Plain http goes only to this machine; the file is refused before any request.
    for url in [
        "http://example.org",
        "http://192.168.1.20:8080/v1",
        "ftp://127.0.0.1",
    ] {
        let root = project(
            &d.path().join(url.replace(['/', ':', '.'], "_")),
            "openai-compatible",
            url,
            "m",
            None,
        );
        match LlmClient::new(Mode::Live, &root) {
            Err(LlmError::Unavailable { reason }) => {
                assert!(reason.contains("profile api"), "{reason}")
            }
            other => panic!("{url}: {other:?}"),
        }
    }
    // A profile that says private_http may speak plain http to an IP of a private network
    // (a server behind WireGuard), still not to a name.
    let private = |dir: &str, url: &str| {
        let root = d.path().join(dir);
        let llm = json!({"profiles": {"api": {"format": "openai-compatible", "url": url,
                                              "model": "m", "private_http": true}}});
        write_mode(&root.join("inputs/local/llm.json"), &llm.to_string(), 0o600);
        LlmClient::new(Mode::Live, &root)
    };
    assert!(private("vpn", "http://192.168.1.20:8080/v1").is_ok());
    match private("name", "http://gpu.lan:8080/v1") {
        Err(LlmError::Unavailable { reason }) => {
            assert!(reason.contains("private network"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    // A redirect to another host is not followed.
    let server = Server::start(vec![Reply {
        status: 302,
        headers: vec![("Location".into(), "http://example.org/v1/messages".into())],
        body: String::new(),
    }]);
    let root = live(d.path(), &server, "model-a");
    match LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
    {
        // The profile was asked: no answer, not wrong settings (PR 3.12).
        Err(LlmError::NoAnswer { reason }) => assert!(reason.contains("302"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(server.count(), 1);
    // What goes out is the request and nothing of the project: the body holds the words,
    // the system part and the model, and no file of the project.
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(&d.path().join("b"), &server, "model-a");
    std::fs::write(
        root.join("project.json"),
        r#"{"site": {"utm_origin": [473215.25, 962140.5]}}"#,
    )
    .unwrap();
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    let body: Value = serde_json::from_str(&server.got()[0].body).unwrap();
    let keys: Vec<&str> = body
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["max_tokens", "messages", "model", "system"]);
    assert!(!server.got()[0].body.contains("473215"));
}

#[test]
fn live_request_formats() {
    let d = tempfile::tempdir().unwrap();
    // openai-compatible on this machine, without a key, forcing the schema.
    let server = Server::start(vec![openai(&good())]);
    let root = d.path().join("p");
    write_mode(
        &root.join("inputs/local/llm.json"),
        &json!({"profile": "local", "profiles": {"local": {"format": "openai-compatible",
            "url": format!("{}/v1", server.url()), "model": "qwen", "constrained": true}}})
        .to_string(),
        0o600,
    );
    let got = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    assert_eq!(got.attempt, 1);
    let req = &server.got()[0];
    assert_eq!(req.line, "POST /v1/chat/completions HTTP/1.1");
    assert!(!req.headers.contains_key("authorization"));
    let body: Value = serde_json::from_str(&req.body).unwrap();
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["response_format"]["type"], "json_schema");
    assert_eq!(records(&root)[0].profile, "local");
    assert_eq!(records(&root)[0].usage.output_tokens, 20);
    // anthropic with a forced schema and the version that takes no temperature.
    let server = Server::start(vec![anthropic(&good())]);
    let key = d.path().join("k");
    write_mode(&key, "k-1", 0o600);
    let root = d.path().join("q");
    write_mode(
        &root.join("inputs/local/llm.json"),
        &json!({"profiles": {"api": {"format": "anthropic", "url": server.url(), "model": "m",
            "key_file": key, "constrained": true, "anthropic_version": "2026-10-21"}}})
        .to_string(),
        0o600,
    );
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    let req = &server.got()[0];
    assert_eq!(req.line, "POST /v1/messages HTTP/1.1");
    assert_eq!(req.headers["anthropic-version"], "2026-10-21");
    let body: Value = serde_json::from_str(&req.body).unwrap();
    assert!(body.get("temperature").is_none());
    let schema = &body["output_config"]["format"]["schema"];
    assert_eq!(schema["additionalProperties"], false);
    assert!(!schema.to_string().contains("\"minimum\""), "{schema}");
    // The bound is said in words instead.
    assert!(
        schema.to_string().contains("[minimum 1, maximum 3]"),
        "{schema}"
    );
}

/// A profile of `kind` at `url` with the extra fields `more`, its key in a file outside.
fn with_profile(dir: &Path, format: &str, url: &str, more: Value) -> std::path::PathBuf {
    let key = dir.join("k");
    write_mode(&key, "k-1", 0o600);
    let root = dir.join("p");
    let mut profile = json!({"format": format, "url": url, "model": "m", "key_file": key});
    for (k, v) in more.as_object().unwrap() {
        profile[k] = v.clone();
    }
    write_mode(
        &root.join("inputs/local/llm.json"),
        &json!({"profiles": {"api": profile}}).to_string(),
        0o600,
    );
    root
}

fn body_of(server: &Server, n: usize) -> Value {
    serde_json::from_str(&server.got()[n].body).unwrap()
}

/// The request follows the model of the profile, whatever the version of the API: the
/// Messages API gets no temperature unless the profile says so, a reasoning model of OpenAI neither and
/// its limit as `max_completion_tokens`; a schema the API cannot compile is not forced.
#[test]
fn live_bodies_follow_the_profile() {
    let d = tempfile::tempdir().unwrap();
    // The Messages API with the default version: no temperature, the limit as max_tokens.
    let server = Server::start(vec![anthropic(&good())]);
    let root = with_profile(&d.path().join("a"), "anthropic", &server.url(), json!({}));
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    let body = body_of(&server, 0);
    assert_eq!(server.got()[0].headers["anthropic-version"], "2023-06-01");
    assert!(body.get("temperature").is_none(), "{body}");
    assert_eq!(body["max_tokens"], 2000);
    // An older model that takes it, when the profile says so.
    let server = Server::start(vec![anthropic(&good())]);
    let root = with_profile(
        &d.path().join("b"),
        "anthropic",
        &server.url(),
        json!({"send_temperature": true}),
    );
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    assert_eq!(body_of(&server, 0)["temperature"], 0.0);
    // A reasoning model of OpenAI.
    let server = Server::start(vec![openai(&good())]);
    let root = with_profile(
        &d.path().join("c"),
        "openai-compatible",
        &format!("{}/v1", server.url()),
        json!({"send_temperature": false, "max_tokens_field": "max_completion_tokens",
               "constrained": true}),
    );
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    let body = body_of(&server, 0);
    assert!(
        body.get("temperature").is_none() && body.get("max_tokens").is_none(),
        "{body}"
    );
    assert_eq!(body["max_completion_tokens"], 2000);
    assert_eq!(body["response_format"]["type"], "json_schema");
    // A server on this machine: no temperature by default (a reasoning model decoding
    // greedily goes round in its thinking), the limit as max_tokens.
    let server = Server::start(vec![openai(&good())]);
    let root = with_profile(
        &d.path().join("e"),
        "openai-compatible",
        &format!("{}/v1", server.url()),
        json!({}),
    );
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    let body = body_of(&server, 0);
    assert!(body.get("temperature").is_none(), "{body}");
    assert_eq!(body["max_tokens"], 2000);
    // The temperature of the template when the profile asks for it.
    let server = Server::start(vec![openai(&good())]);
    let root = with_profile(
        &d.path().join("e2"),
        "openai-compatible",
        &format!("{}/v1", server.url()),
        json!({"send_temperature": true}),
    );
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    assert_eq!(body_of(&server, 0)["temperature"], 0.0);
    // What the profile adds: the sampling and the thinking of its model; a field the
    // program sets stays the program's.
    let server = Server::start(vec![openai(&good()), openai(&good())]);
    let extra = json!({"temperature": 1.0, "top_p": 0.95, "model": "other",
                       "max_tokens": 5, "messages": [],
                       "chat_template_kwargs": {"enable_thinking": false}});
    let root = with_profile(
        &d.path().join("e3"),
        "openai-compatible",
        &format!("{}/v1", server.url()),
        json!({"extra_body": extra}),
    );
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.complete(&request(1, WORDS)).unwrap();
    let body = body_of(&server, 0);
    assert_eq!(body["temperature"], 1.0);
    assert_eq!(body["top_p"], 0.95);
    assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
    assert_ne!(body["model"], "other");
    assert_eq!(body["max_tokens"], 2000);
    assert!(!body["messages"].as_array().unwrap().is_empty(), "{body}");
    // A temperature the program sends is the program's.
    let root2 = with_profile(
        &d.path().join("e4"),
        "openai-compatible",
        &format!("{}/v1", server.url()),
        json!({"extra_body": {"temperature": 1.0}, "send_temperature": true}),
    );
    LlmClient::new(Mode::Live, &root2)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    assert_eq!(body_of(&server, 1)["temperature"], 0.0);
    // The token limit of the profile in place of that of the request (PR 3.12), and an
    // answer cut off at it says that limit.
    let server = Server::start(vec![
        openai(&good()),
        anthropic_stopped(r#"{"facts": [{"field": "levels_count", "va"#, "max_tokens"),
    ]);
    let root = with_profile(
        &d.path().join("e5"),
        "openai-compatible",
        &format!("{}/v1", server.url()),
        json!({"max_tokens": 32000}),
    );
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    assert_eq!(body_of(&server, 0)["max_tokens"], 32000);
    let root = with_profile(
        &d.path().join("e6"),
        "anthropic",
        &server.url(),
        json!({"max_tokens": 32000}),
    );
    match LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
    {
        Err(LlmError::Truncated { max_tokens, .. }) => assert_eq!(max_tokens, 32000),
        other => panic!("{other:?}"),
    }
    assert_eq!(body_of(&server, 1)["max_tokens"], 32000);
    // A schema with a free object cannot be forced on anthropic: it goes without
    // output_config and the answer is checked all the same.
    #[derive(Debug, Deserialize, JsonSchema)]
    #[allow(dead_code)]
    struct Free {
        args: serde_json::Map<String, Value>,
    }
    let server = Server::start(vec![anthropic(r#"{"args": {"a": 1}}"#)]);
    let root = with_profile(
        &d.path().join("f"),
        "anthropic",
        &server.url(),
        json!({"constrained": true}),
    );
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Free>(request(1, WORDS), &|_| Vec::new())
        .unwrap();
    assert!(body_of(&server, 0).get("output_config").is_none());
}

/// A client of `root` that notes its pauses instead of sleeping.
fn pausing(root: &Path) -> (LlmClient, Arc<Mutex<Vec<Duration>>>) {
    let pauses = Arc::new(Mutex::new(Vec::new()));
    let p = Arc::clone(&pauses);
    let c = LlmClient::new(Mode::Live, root)
        .unwrap()
        .with_pause(move |d| p.lock().unwrap().push(d));
    (c, pauses)
}

/// 429, 5xx and a broken connection are asked again after a growing pause or the
/// `retry-after` of the profile, at most as often as the profile allows; a refusal of the
/// request, a long `retry-after` and a timeout are not.
#[test]
fn requests_go_again_after_a_pause() {
    let d = tempfile::tempdir().unwrap();
    let dir = |n: &str| d.path().join(n);
    // 429 with retry-after, then 503, then the answer.
    let server = Server::start(vec![
        status(429, &[("retry-after", "2")]),
        status(503, &[]),
        anthropic(&good()),
    ]);
    let root = with_profile(&dir("a"), "anthropic", &server.url(), json!({}));
    let (mut c, pauses) = pausing(&root);
    assert_eq!(
        c.structured::<Answer>(request(1, WORDS), &quotes)
            .unwrap()
            .attempt,
        1
    );
    assert_eq!(server.count(), 3);
    assert_eq!(
        *pauses.lock().unwrap(),
        [Duration::from_secs(2), Duration::from_secs(2)]
    );
    // Only the answer is on record.
    assert_eq!(records(&root).len(), 1);
    // 529 every time: three attempts by default, then the reason.
    let server = Server::start(vec![status(529, &[])]);
    let root = with_profile(&dir("b"), "anthropic", &server.url(), json!({}));
    let (mut c, pauses) = pausing(&root);
    match c.complete(&request(1, WORDS)) {
        Err(LlmError::NoAnswer { reason }) => {
            assert!(reason.contains("529 (attempt 3 of 3)"), "{reason}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(server.count(), 3);
    assert_eq!(
        *pauses.lock().unwrap(),
        [Duration::from_secs(1), Duration::from_secs(2)]
    );
    // The profile allows none: one attempt.
    let server = Server::start(vec![status(503, &[])]);
    let root = with_profile(&dir("c"), "anthropic", &server.url(), json!({"retries": 0}));
    assert!(pausing(&root).0.complete(&request(1, WORDS)).is_err());
    assert_eq!(server.count(), 1);
    // A broken connection, then the answer.
    let server = Server::start(vec![
        Reply {
            status: DROP,
            headers: Vec::new(),
            body: String::new(),
        },
        anthropic(&good()),
    ]);
    let root = with_profile(&dir("e"), "anthropic", &server.url(), json!({}));
    let (mut c, pauses) = pausing(&root);
    c.complete(&request(1, WORDS)).unwrap();
    assert_eq!((server.count(), pauses.lock().unwrap().len()), (2, 1));
    // Not again: a refused request, x-should-retry false, a retry-after over a minute.
    for (n, reply) in [
        status(400, &[]),
        status(500, &[("x-should-retry", "false")]),
        status(429, &[("retry-after", "3600")]),
    ]
    .into_iter()
    .enumerate()
    {
        let server = Server::start(vec![reply, anthropic(&good())]);
        let root = with_profile(
            &dir(&format!("f{n}")),
            "anthropic",
            &server.url(),
            json!({}),
        );
        let (mut c, pauses) = pausing(&root);
        match c.complete(&request(1, WORDS)) {
            Err(LlmError::NoAnswer { reason }) if n == 2 => {
                assert!(reason.contains("asks to wait 3600 s"), "{reason}")
            }
            Err(LlmError::NoAnswer { .. }) => {}
            other => panic!("{other:?}"),
        }
        assert_eq!((server.count(), pauses.lock().unwrap().len()), (1, 0));
    }
    // A timeout is not asked again: the profile had its time.
    let server = Server::start(vec![Reply {
        status: SLOW,
        headers: Vec::new(),
        body: serde_json::to_string(&json!({"content": [], "usage": {}})).unwrap(),
    }]);
    let root = with_profile(
        &dir("g"),
        "anthropic",
        &server.url(),
        json!({"timeout_s": 1}),
    );
    let (mut c, pauses) = pausing(&root);
    match c.complete(&request(1, WORDS)) {
        Err(LlmError::NoAnswer { reason }) => {
            assert_eq!(reason, "no answer in 1 s (timeout_s of the profile)")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(pauses.lock().unwrap().len(), 0);
}

/// An answer cut off at its token limit or declined is its own error, not an answer
/// without JSON; it is not repaired, its record says why it stopped, the cache does not
/// serve it and a replay gives the same error.
#[test]
fn answers_that_stop_short_have_their_own_errors() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![
        anthropic_stopped(r#"{"facts": [{"field": "levels_count", "va"#, "max_tokens"),
        anthropic_stopped("", "refusal"),
        anthropic(&good()),
    ]);
    let root = live(d.path(), &server, "model-a");
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    match c.structured::<Answer>(request(1, WORDS), &quotes) {
        Err(LlmError::Truncated {
            max_tokens,
            output_tokens,
        }) => assert_eq!((max_tokens, output_tokens), (2000, 2000)),
        other => panic!("{other:?}"),
    }
    assert_eq!(server.count(), 1, "a cut answer is not repaired");
    let e = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap_err();
    assert!(matches!(e, LlmError::Refused { .. }), "{e:?}");
    assert!(e.to_string().contains("declined"), "{e}");
    let stops: Vec<Option<String>> = records(&root).into_iter().map(|r| r.stop).collect();
    assert_eq!(
        stops,
        [Some("length".to_string()), Some("refusal".to_string())]
    );
    // Neither is served from the cache: the third client asks and gets the answer.
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    assert_eq!(server.count(), 3);
    // A replay of the first record gives the same error.
    let mut r = LlmClient::new(Mode::Replay(root.join(LLM_JSONL)), &root).unwrap();
    assert!(matches!(
        r.structured::<Answer>(request(1, WORDS), &quotes),
        Err(LlmError::Truncated { .. })
    ));
}

/// A wrong answer stays on record, but the cache of `live` does not serve it: the next
/// call asks the profile again. The answers of a journal line are kept with its number,
/// so a repeat of each line gets its own.
#[test]
fn wrong_answers_are_not_cached() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![
        anthropic(&out_of_bounds()),
        anthropic("I do not know."),
        anthropic(&good()),
    ]);
    let root = live(d.path(), &server, "model-a");
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.at_line(5);
    assert!(matches!(
        c.structured::<Answer>(request(1, WORDS), &quotes),
        Err(LlmError::InvalidOutput { .. })
    ));
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.at_line(6);
    assert_eq!(
        c.structured::<Answer>(request(1, WORDS), &quotes)
            .unwrap()
            .attempt,
        1
    );
    assert_eq!(server.count(), 3);
    // Now the good answer is cached.
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    assert_eq!(server.count(), 3);
    let seqs: Vec<Option<u64>> = records(&root).into_iter().map(|r| r.seq).collect();
    assert_eq!(seqs, [Some(5), Some(5), Some(6)]);
    // The repeat of line 6 takes its answer, the repeat of line 5 its wrong ones.
    let file = root.join(LLM_JSONL);
    let mut r = LlmClient::new(Mode::Replay(file.clone()), &root).unwrap();
    r.at_line(6);
    assert_eq!(
        r.structured::<Answer>(request(1, WORDS), &quotes)
            .unwrap()
            .attempt,
        1
    );
    let mut r = LlmClient::new(Mode::Replay(file), &root).unwrap();
    r.at_line(5);
    assert!(matches!(
        r.structured::<Answer>(request(1, WORDS), &quotes),
        Err(LlmError::InvalidOutput { .. })
    ));
}

/// A crash during an append leaves a torn last line in `llm.jsonl`: the client still
/// opens, and the next append sets the torn bytes aside into `llm.jsonl.torn`; a whole
/// last record without its newline gets one.
#[test]
fn a_torn_llm_jsonl_is_mended() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    let mut warm = request(1, WORDS);
    warm.temperature = 0.5;
    c.structured::<Answer>(warm.clone(), &quotes).unwrap();
    let file = root.join(LLM_JSONL);
    let whole = std::fs::read_to_string(&file).unwrap();
    let half = &whole[..whole.len() / 2];
    std::fs::write(&file, format!("{whole}{half}")).unwrap();
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.structured::<Answer>(warm.clone(), &quotes).unwrap();
    assert_eq!(records(&root).len(), 2);
    assert_eq!(
        std::fs::read_to_string(root.join(LLM_TORN)).unwrap(),
        format!("{half}\n")
    );
    // A whole record without its newline.
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.trim_end()).unwrap();
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(warm, &quotes)
        .unwrap();
    assert_eq!(records(&root).len(), 3);
    assert_eq!(
        std::fs::read_to_string(root.join(LLM_TORN))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

/// Answers asked ahead (outside the lock of the project) are written only when the
/// operation serves them, with its line; a client that may not ask answers what no record
/// answers with the reason it was given.
#[test]
fn answers_asked_ahead_are_written_when_served() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    let mut ahead = LlmClient::new(Mode::Live, &root).unwrap().keeping(false);
    ahead
        .structured::<Answer>(request(1, WORDS), &quotes)
        .unwrap();
    assert!(!root.join(LLM_JSONL).exists());
    let asked = ahead.fresh().to_vec();
    assert_eq!(asked.len(), 1);
    let mut c = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .with_prefetched(asked)
        .offline("the profile did not answer ahead");
    c.at_line(7);
    c.structured::<Answer>(request(1, WORDS), &quotes).unwrap();
    assert_eq!(server.count(), 1);
    assert_eq!(c.keys().len(), 1);
    let recs = records(&root);
    assert_eq!((recs.len(), recs[0].seq), (1, Some(7)));
    match c.complete(&request(2, WORDS)) {
        Err(LlmError::NoAnswer { reason }) => assert!(reason.contains("ahead"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(server.count(), 1);
}

/// A schema the caller gives goes with the request instead of the schema of the type.
#[test]
fn the_schema_of_the_request_is_kept() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    let mut schema = schema_of::<Answer>();
    schema["description"] = json!("given");
    let mut req = request(1, WORDS);
    req.schema = Some(schema.clone());
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .structured::<Answer>(req.clone(), &quotes)
        .unwrap();
    assert_eq!(
        records(&root)[0].request.schema_hash,
        req.schema_hash(),
        "the hash is of the schema given"
    );
}

// ------------------------------------------------------------------ PR 4.7

/// Writes `llm.json` of the project `root`.
fn settings(root: &Path, llm: &Value) {
    write_mode(&root.join("inputs/local/llm.json"), &llm.to_string(), 0o600);
}

/// A plain request of the class `task` with the words `words`.
fn of_class(task: TaskClass, words: &str) -> Request {
    let mut r = request(1, words);
    r.task = task;
    r
}

/// Each class of tasks goes to the profile of its row in `route`, with the temperature and
/// the token limit of the row; a class without one goes to `profile`. Two profiles of one
/// model do not answer for each other from the record, a replay needs no table, and the
/// file is read again at every request.
#[test]
fn router_picks_profile() {
    let d = tempfile::tempdir().unwrap();
    let think = Server::start(vec![openai(&good())]);
    let fast = Server::start(vec![openai(&good())]);
    let eyes = Server::start(vec![openai(&good())]);
    let root = d.path().join("p");
    let profile = |s: &Server, more: Value| {
        let mut p = json!({"format": "openai-compatible", "url": format!("{}/v1", s.url()),
                           "model": "m"});
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    let mut file = json!({
        "profile": "think",
        "profiles": {
            "think": profile(&think, json!({"max_tokens": 32000,
                                            "extra_body": {"temperature": 1.0, "top_p": 0.95}})),
            "fast": profile(&fast, json!({})),
            "eyes": profile(&eyes, json!({"images": true})),
        },
        "route": {
            "chat": {"profile": "fast", "temperature": 0.3, "max_tokens": 4096},
            "write": {"temperature": 0.7},
            "vision": "eyes",
        },
    });
    settings(&root, &file);
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    // The class, the server that must get it, its temperature and its token limit.
    let mut sent = [0usize; 3];
    for (n, (class, to, temperature, tokens)) in [
        (TaskClass::Extract, 0, 1.0, 32000),
        (TaskClass::Vision, 2, -1.0, 2000),
        (TaskClass::Zone, 0, 1.0, 32000),
        (TaskClass::Choose, 0, 1.0, 32000),
        (TaskClass::Write, 0, 0.7, 32000),
        (TaskClass::Chat, 1, 0.3, 4096),
    ]
    .into_iter()
    .enumerate()
    {
        let r = c.complete(&of_class(class, &format!("words {n}"))).unwrap();
        let server = [&think, &fast, &eyes][to];
        let body = body_of(server, sent[to]);
        sent[to] += 1;
        assert_eq!(body["max_tokens"], tokens, "{class}: {body}");
        // -1 stands for none: the profile sends no temperature and the row names none.
        assert_eq!(
            body.get("temperature")
                .and_then(Value::as_f64)
                .unwrap_or(-1.0),
            temperature,
            "{class}: {body}"
        );
        assert_eq!(r.profile, ["think", "fast", "eyes"][to], "{class}");
        assert_eq!(r.task, class.as_str());
        // The record keeps the request as its template made it.
        assert_eq!((r.request.temperature, r.request.max_tokens), (0.0, 2000));
    }
    assert_eq!([think.count(), fast.count(), eyes.count()], [4, 1, 1]);

    // The words of a class read by one profile are not served to another of its model.
    file["route"]["chat"] = json!("think");
    settings(&root, &file);
    let words = of_class(TaskClass::Chat, "words 5");
    let r = c.complete(&words).unwrap();
    assert_eq!((r.profile.as_str(), think.count()), ("think", 5));
    // Now both are on record, and each profile finds its own.
    for name in ["fast", "think"] {
        file["route"]["chat"] = json!(name);
        settings(&root, &file);
        let r = LlmClient::new(Mode::Live, &root)
            .unwrap()
            .complete(&words)
            .unwrap();
        assert_eq!(r.profile, name);
    }
    assert_eq!([think.count(), fast.count(), eyes.count()], [5, 1, 1]);
    // A replay reads no settings.
    std::fs::remove_file(root.join("inputs/local/llm.json")).unwrap();
    LlmClient::new(Mode::Replay(root.join(LLM_JSONL)), &root)
        .unwrap()
        .complete(&words)
        .unwrap();
}

/// Once the project has spent the tokens of `budget.tokens_per_project`, no request goes to
/// the network, while what is on record still answers; the sum is that of `llm.jsonl`, so
/// another client and another program see it at once; a limit raised in the file holds from
/// the next request, without opening the client anew.
#[test]
fn budget_refuses() {
    let d = tempfile::tempdir().unwrap();
    // An answer of the stand-in costs 150 tokens.
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    let file = std::fs::read_to_string(root.join("inputs/local/llm.json")).unwrap();
    let mut file: Value = serde_json::from_str(&file).unwrap();
    let limit = |file: &mut Value, n: u64| {
        file["budget"] = json!({"tokens_per_project": n});
        settings(&root, file);
    };
    let words = |n: u32| request(1, &format!("words {n}"));
    limit(&mut file, 300);
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.complete(&words(1)).unwrap();
    c.complete(&words(2)).unwrap();
    assert_eq!((server.count(), spent_total(&root)), (2, 300));
    // The limit is spent: this client asks nobody, and neither does a new one.
    let refused = Err(LlmError::BudgetExhausted {
        spent: 300,
        limit: 300,
    });
    assert_eq!(c.complete(&words(3)), refused);
    let mut other = LlmClient::new(Mode::Live, &root).unwrap();
    assert_eq!(other.complete(&words(3)), refused);
    assert_eq!(
        other
            .structured::<Answer>(words(4), &quotes)
            .map(|s| s.attempt),
        Err(LlmError::BudgetExhausted {
            spent: 300,
            limit: 300
        })
    );
    assert_eq!(server.count(), 2);
    // What is on record costs nothing and still answers.
    other.complete(&words(1)).unwrap();
    assert_eq!(server.count(), 2);
    // The key is not read either: no settings but the limit stand in the way.
    std::fs::remove_file(d.path().join("secrets/key")).unwrap();
    assert_eq!(other.complete(&words(3)), refused);
    write_mode(&d.path().join("secrets/key"), "test-key-0000", 0o600);
    // A higher limit: the client that is open goes on, and the request that crosses the
    // limit is answered.
    limit(&mut file, 301);
    c.complete(&words(3)).unwrap();
    assert_eq!((server.count(), spent_total(&root)), (3, 450));
    assert!(matches!(
        c.complete(&words(4)),
        Err(LlmError::BudgetExhausted {
            spent: 450,
            limit: 301
        })
    ));
    // No limit at all.
    file.as_object_mut().unwrap().remove("budget");
    settings(&root, &file);
    c.complete(&words(4)).unwrap();
    assert_eq!(server.count(), 4);
    let by_class = spent(&root);
    assert_eq!(by_class.len(), 1);
    assert_eq!(
        by_class["extract"],
        Spent {
            requests: 4,
            input_tokens: 480,
            output_tokens: 120
        }
    );
}

/// What an answer costs is all of it: the tokens `anthropic` wrote to its cache of prompts
/// and read from it, the thinking a server counts only in `total_tokens`; a server that
/// counts nothing is taken at a token for every four bytes, so a limit holds with it too.
#[test]
fn every_token_counts() {
    let d = tempfile::tempdir().unwrap();
    let cached = common::ok(json!({
        "content": [{"type": "text", "text": "{}"}],
        "usage": {"input_tokens": 20, "cache_creation_input_tokens": 300,
                  "cache_read_input_tokens": 4000, "output_tokens": 50}
    }));
    let choices = json!([{"message": {"role": "assistant", "content": "12345678"}}]);
    let thinking = common::ok(json!({
        "choices": choices,
        "usage": {"prompt_tokens": 15, "completion_tokens": 18, "total_tokens": 175}
    }));
    let plain = common::ok(json!({
        "choices": choices,
        "usage": {"prompt_tokens": 15, "completion_tokens": 18, "total_tokens": 33}
    }));
    let silent = common::ok(json!({"choices": choices}));
    let tokens = |dir: &str, format: &str, reply: Reply| {
        let server = Server::start(vec![reply]);
        let root = with_profile(&d.path().join(dir), format, &server.url(), json!({}));
        let mut c = LlmClient::new(Mode::Live, &root).unwrap();
        let r = c.complete(&request(1, WORDS)).unwrap();
        assert_eq!(spent_total(&root), r.tokens().total());
        (r.tokens().input_tokens, r.tokens().output_tokens)
    };
    assert_eq!(tokens("a", "anthropic", cached), (4320, 50));
    assert_eq!(tokens("b", "openai-compatible", thinking), (15, 160));
    assert_eq!(tokens("c", "openai-compatible", plain), (15, 18));
    let sent = (WORDS.len() + request(1, WORDS).system.len()).div_ceil(4) as u64;
    assert_eq!(tokens("e", "openai-compatible", silent), (sent, 2));
}

/// An answer that came into the project from a replay file is on record for its journal to
/// repeat, but the project did not pay for it: it is not in the sum.
#[test]
fn a_replayed_answer_costs_nothing() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let paid = live(d.path(), &server, "model-a");
    LlmClient::new(Mode::Live, &paid)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    let other = d.path().join("other");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("project.json"), "{}").unwrap();
    let mode = Mode::Replay(paid.join(LLM_JSONL));
    let r = LlmClient::new(mode, &other)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    assert_eq!((r.replayed, r.tokens().total()), (false, 150));
    let kept = records(&other);
    assert_eq!((kept.len(), kept[0].replayed), (1, true));
    assert_eq!((spent_total(&paid), spent_total(&other)), (150, 0));
    assert!(spent(&other).is_empty());
}

/// Keeps what a client tells.
#[derive(Default)]
struct Heard(Mutex<Vec<String>>);

impl Watch for Heard {
    fn asking(&self, a: &Asking) {
        self.0
            .lock()
            .unwrap()
            .push(format!("ask {} {} {}", a.task, a.profile, a.model));
    }
    fn asked(&self, a: &Asked) {
        let from = match a.from {
            From::Profile => "profile",
            From::Record => "record",
            From::Ahead => "ahead",
            From::Nobody => "nobody",
        };
        self.0.lock().unwrap().push(format!(
            "{from} {} {} {} {}",
            a.profile,
            a.result,
            a.tokens.input_tokens,
            a.key.len()
        ));
    }
}

/// Who listens hears a request go out before its answer comes, where each answer came from
/// and how a request ended, and tokens only for what the profile answered.
#[test]
fn a_client_tells_of_its_requests() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![
        anthropic(&good()),
        anthropic_stopped("{", "max_tokens"),
        status(400, &[]),
    ]);
    let root = live(d.path(), &server, "model-a");
    let heard = Arc::new(Heard::default());
    let mut c = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .watched(Some(heard.clone()));
    c.complete(&request(1, WORDS)).unwrap();
    // Said again to a new client: from the record.
    let mut again = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .watched(Some(heard.clone()));
    again.complete(&request(1, WORDS)).unwrap();
    assert!(c.complete(&request(1, "other words")).is_err());
    assert!(c.complete(&request(1, "words of a third kind")).is_err());
    let mut off = LlmClient::new(Mode::Off, &root)
        .unwrap()
        .watched(Some(heard.clone()));
    assert!(off.complete(&request(1, WORDS)).is_err());
    assert_eq!(
        *heard.0.lock().unwrap(),
        [
            "ask extract api model-a",
            "profile api ok 120 64",
            "record api ok 0 64",
            "ask extract api model-a",
            "profile api length 120 64",
            "ask extract api model-a",
            "profile api no-answer 0 64",
            "nobody  off 0 64",
        ]
    );
    // Asking ahead of an operation tells only what the profile was asked; the operation
    // tells of the rest, and what was asked ahead is marked so.
    heard.0.lock().unwrap().clear();
    let client = || {
        LlmClient::new(Mode::Live, &root)
            .unwrap()
            .watched(Some(heard.clone()))
    };
    let mut ahead = client().asking_ahead();
    ahead.complete(&request(1, WORDS)).unwrap();
    assert!(ahead
        .complete(&request(1, "words of a fourth kind"))
        .is_err());
    let mut taken = client()
        .with_prefetched(ahead.fresh().to_vec())
        .offline("unreachable");
    taken.complete(&request(1, WORDS)).unwrap();
    assert!(taken
        .complete(&request(1, "words of a fourth kind"))
        .is_err());
    assert_eq!(
        *heard.0.lock().unwrap(),
        [
            "ask extract api model-a",
            "profile api no-answer 0 64",
            "record api ok 0 64",
            "ahead api no-answer 0 64",
        ]
    );
}

/// Answers asked ahead that the operation did not take are kept without a line (they were
/// paid for): the limit counts them, and the same words asked again are served from there.
#[test]
fn an_answer_paid_for_is_kept() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    let mut ahead = LlmClient::new(Mode::Live, &root).unwrap().keeping(false);
    ahead.complete(&request(1, WORDS)).unwrap();
    assert_eq!(spent_total(&root), 0);
    let mut c = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .with_prefetched(ahead.fresh().to_vec());
    c.at_line(7);
    // The operation asked something else (the project had changed meanwhile).
    c.complete(&request(1, "other words")).unwrap();
    keep_records(&root, &c.take_unserved());
    keep_records(&root, &c.take_unserved());
    let seqs: Vec<Option<u64>> = records(&root).into_iter().map(|r| r.seq).collect();
    assert_eq!(seqs, [Some(7), None]);
    assert_eq!((server.count(), spent_total(&root)), (2, 300));
    LlmClient::new(Mode::Live, &root)
        .unwrap()
        .complete(&request(1, WORDS))
        .unwrap();
    assert_eq!(server.count(), 2);
}

/// A program can be killed while it asks ahead of an operation: a report of the ground takes
/// an hour of answers. Each is on the disk as soon as it is there, so the next live client
/// takes them in, once, and asks nobody for them again; while the first program still
/// runs, they are its own.
#[test]
fn answers_asked_ahead_survive_a_kill() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    let held = root.join(LLM_AHEAD);
    let open = || LlmClient::new(Mode::Live, &root).unwrap();
    let mut ahead = open().asking_ahead();
    ahead.complete(&request(1, "page 1")).unwrap();
    ahead.complete(&request(1, "page 2")).unwrap();
    assert!(!root.join(LLM_JSONL).exists());
    let bytes = std::fs::read(&held).unwrap();
    assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 2);
    assert_eq!(spent_total(&root), 300, "they are paid for");
    // Another program that starts meanwhile leaves them alone, and holds none of its own.
    let mut other = open().asking_ahead();
    assert!(!root.join(LLM_JSONL).exists() && other.take_held().is_none());
    assert_eq!(std::fs::read(&held).unwrap(), bytes);
    // The operation is over and took none of them: they are kept without a line.
    drop(ahead.take_held());
    assert_eq!((records(&root).len(), spent_total(&root)), (2, 300));
    assert_eq!(std::fs::read(&held).unwrap(), b"");
    // The same file as a killed program leaves it, its last line cut. While `llm.jsonl`
    // cannot be written (here a directory has its name) it stays as it is.
    let mut left = bytes.clone();
    left.extend_from_slice(&bytes[..40]);
    std::fs::write(&held, &left).unwrap();
    let own = root.join(LLM_JSONL);
    std::fs::remove_file(&own).unwrap();
    std::fs::create_dir(&own).unwrap();
    assert!(LlmClient::new(Mode::Live, &root).is_err());
    assert_eq!(std::fs::read(&held).unwrap(), left);
    std::fs::remove_dir(&own).unwrap();
    let mut c = open();
    for page in ["page 1", "page 2"] {
        c.complete(&request(1, page)).unwrap();
    }
    assert_eq!(server.count(), 2, "nobody was asked again");
    assert_eq!((records(&root).len(), spent_total(&root)), (2, 300));
    assert_eq!(std::fs::read(&held).unwrap(), b"");
    // Killed after its operation had taken them: they are not taken in twice.
    std::fs::write(&held, &bytes).unwrap();
    open();
    assert_eq!(records(&root).len(), 2);
    assert_eq!(std::fs::read(&held).unwrap(), b"");
}

/// A journal line that has no answer of its own was served from the record, which serves only
/// what passes its checks: its repeat takes that answer too, not a wrong one before it. A
/// line with an answer of its own repeats with it, wrong as it may be.
#[test]
fn a_line_served_from_the_record_repeats_from_it() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![
        anthropic(&out_of_bounds()),
        anthropic(&out_of_bounds()),
        anthropic(&good()),
    ]);
    let root = live(d.path(), &server, "model-a");
    let ask = |mode: Mode, line: u64| {
        let mut c = LlmClient::new(mode, &root).unwrap();
        c.at_line(line);
        c.structured::<Answer>(request(1, WORDS), &quotes)
            .map(|s| s.json.to_string())
    };
    assert!(matches!(
        ask(Mode::Live, 1),
        Err(LlmError::InvalidOutput { .. })
    ));
    assert_eq!(ask(Mode::Live, 2).unwrap(), good());
    assert_eq!(ask(Mode::Live, 3).unwrap(), good());
    assert_eq!(server.count(), 3, "line 3 was served from the record");
    let replay = |line| ask(Mode::Replay(root.join(LLM_JSONL)), line);
    assert!(matches!(replay(1), Err(LlmError::InvalidOutput { .. })));
    assert_eq!(replay(2).unwrap(), good());
    assert_eq!(replay(3).unwrap(), good());
}

/// Answers asked ahead count against the limit before they are written.
#[test]
fn answers_asked_ahead_count_against_the_limit() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    let file = std::fs::read_to_string(root.join("inputs/local/llm.json")).unwrap();
    let mut file: Value = serde_json::from_str(&file).unwrap();
    file["budget"] = json!({"tokens_per_project": 200});
    settings(&root, &file);
    let mut ahead = LlmClient::new(Mode::Live, &root).unwrap().keeping(false);
    ahead.complete(&request(1, "words 1")).unwrap();
    ahead.complete(&request(1, "words 2")).unwrap();
    let refused = LlmError::BudgetExhausted {
        spent: 300,
        limit: 200,
    };
    assert_eq!(ahead.complete(&request(1, "words 3")), Err(refused.clone()));
    // The call that takes them is refused at the same place.
    let mut c = LlmClient::new(Mode::Live, &root)
        .unwrap()
        .with_prefetched(ahead.fresh().to_vec());
    c.complete(&request(1, "words 1")).unwrap();
    c.complete(&request(1, "words 2")).unwrap();
    assert_eq!(c.complete(&request(1, "words 3")), Err(refused));
    assert_eq!((server.count(), records(&root).len()), (2, 2));
}

/// A crash can cut the last line in the middle of a letter of two bytes: the client still
/// opens, counts the whole lines, and the next append sets the torn bytes aside.
#[test]
fn a_line_torn_inside_a_letter_is_mended() {
    let d = tempfile::tempdir().unwrap();
    let server = Server::start(vec![anthropic(&good())]);
    let root = live(d.path(), &server, "model-a");
    // "A house", in Cyrillic.
    let words = "\u{414}\u{43e}\u{43c}";
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.complete(&request(1, words)).unwrap();
    let file = root.join(LLM_JSONL);
    let whole = std::fs::read(&file).unwrap();
    let at = whole.windows(2).position(|w| w == [0xd0, 0x94]).unwrap();
    let mut torn = whole.clone();
    torn.extend_from_slice(&whole[..=at]);
    std::fs::write(&file, &torn).unwrap();
    assert_eq!(spent_total(&root), 150);
    let mut c = LlmClient::new(Mode::Live, &root).unwrap();
    c.complete(&request(1, words)).unwrap();
    assert_eq!(server.count(), 1, "the whole line is still served");
    c.complete(&request(1, WORDS)).unwrap();
    assert_eq!(records(&root).len(), 2);
    let aside = std::fs::read(root.join(LLM_TORN)).unwrap();
    assert_eq!(aside[..aside.len() - 1], whole[..=at]);
    // The same damage before the last line is no cut: it is said, not passed over.
    let mut damaged = whole[..=at].to_vec();
    damaged.push(b'\n');
    damaged.extend_from_slice(&whole);
    std::fs::write(&file, damaged).unwrap();
    let e = LlmClient::new(Mode::Live, &root).unwrap_err();
    assert!(e.to_string().contains(LLM_JSONL), "{e}");
}

// ---------------------------------------------------------------- the model of the caller (PR 6.9)

/// What the model answers to the last words of a request, or why it does not.
type Answers = dyn Fn(&str) -> Result<String, String> + Send + Sync;

/// Who lends a model; it counts how many requests are with it at a time.
struct Lender {
    answers: Box<Answers>,
    asked: Mutex<Vec<String>>,
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Lender {
    fn new(
        answers: impl Fn(&str) -> Result<String, String> + Send + Sync + 'static,
    ) -> Arc<Lender> {
        Arc::new(Lender {
            answers: Box::new(answers),
            asked: Mutex::default(),
            now: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
        })
    }

    fn lends(self: &Arc<Self>, model: &str) -> Lent {
        Lent {
            model: model.into(),
            images: false,
            max_tokens: Some(4096),
            at_once: 3,
            by: Arc::clone(self) as Arc<dyn Transport>,
        }
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl Transport for Lender {
    fn post(
        &self,
        _: &str,
        headers: &[(String, String)],
        body: &str,
        _: u64,
    ) -> Result<Answered, Failure> {
        assert!(headers.iter().all(|(name, _)| name == "content-type"));
        let v: Value = serde_json::from_str(body).unwrap();
        assert_eq!(v["max_tokens"], 4096);
        let words = v["messages"].as_array().unwrap().last().unwrap()["content"].clone();
        // With a picture the words are one of its parts.
        let words = words.as_str().map_or(words.to_string(), str::to_string);
        let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(60));
        self.now.fetch_sub(1, Ordering::SeqCst);
        self.asked.lock().unwrap().push(words.clone());
        let text = (self.answers)(&words).map_err(Failure::broken)?;
        let stop = if broke_off(&text) { "length" } else { "stop" };
        let choice = json!({"message": {"content": text}, "finish_reason": stop});
        Ok(Answered::new(200, json!({"choices": [choice]}).to_string()))
    }
}

fn asks<'a>(words: &[&str]) -> Vec<Ask<'a>> {
    let one = |w: &&str| Ask {
        req: request(1, w),
        draw: &|id| Err(format!("{id} is torn")),
        mend: &|v| {
            // A list with one fact in it may as well be the fact.
            if v["facts"].is_object() {
                v["facts"] = json!([v["facts"].take()]);
            }
        },
        check: &quotes,
    };
    words.iter().map(one).collect()
}

/// A project without settings of a model is answered by the one its caller lends, several
/// requests at a time; what is wrong with one answer is its own. All of it is on record under
/// the name of the model, and serves again.
#[test]
fn a_lent_model_answers_several_at_a_time() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let bare = r#"{"facts": {"field": "levels_count", "value": 2,
        "source": {"kind": "user", "quote": "two-storey house"}}}"#;
    let lender = Lender::new(move |words| match words {
        "cut" => Ok(good()[..40].to_string()),
        "wrong" => Ok(out_of_bounds()),
        "lost" => Err("status 429".into()),
        "broken" => panic!("on purpose"),
        "bare" => Ok(bare.into()),
        // The repair of "wrong", and the rest.
        _ => Ok(good()),
    });
    let open = |model: &str| LlmClient::lent(lender.lends(model), root).unwrap();
    let words = [
        "one", "cut", "wrong", "bare", "lost", "two", "broken", "three",
    ];
    let mut c = open("model-a");
    assert_eq!((c.at_once(), c.sees()), (3, false));
    assert_eq!(c.room(TaskClass::Extract, 16_000), 4096);
    let done = Cell::new(0);
    let going = Going {
        at_once: 3,
        stop: &|| false,
        done: &|| done.set(done.get() + 1),
    };
    let out = c.structured_all::<Answer>(&asks(&words), &going);
    assert_eq!(done.get(), words.len(), "a repair is no other request");
    assert_eq!(lender.most.load(Ordering::SeqCst), 3);
    let attempts: Vec<_> = out
        .iter()
        .map(|r| r.as_ref().ok().map(|s| s.attempt))
        .collect();
    let well = Some(1);
    assert_eq!(
        attempts,
        [well, None, Some(2), well, None, well, None, well]
    );
    assert!(matches!(
        out[1],
        Err(LlmError::Truncated {
            max_tokens: 4096,
            ..
        })
    ));
    assert_eq!(out[4], Err(LlmError::no_answer("status 429")));
    let broken = LlmError::no_answer("the request broke off");
    assert_eq!(out[6], Err(broken), "nobody waits for it for ever");
    assert_eq!((lender.asked(), c.keys().len()), (9, 7));
    let kept = records(root);
    assert!(kept
        .iter()
        .all(|r| (r.profile.as_str(), r.model.as_str()) == ("lent", "model-a")));
    assert_eq!(kept.len(), 7);
    // The next call asks again only for what it has no whole and right answer to.
    let mut c = open("model-a");
    let again = c.structured_all::<Answer>(&asks(&words), &going);
    assert_eq!(again.iter().filter(|r| r.is_ok()).count(), 5);
    // "cut", "lost" and "broken", and "wrong" with its repair, which is on record.
    assert_eq!(lender.asked(), 13);
    // Another model reads for itself.
    let mut other = open("model-b");
    let one = other.structured::<Answer>(request(1, "one"), &quotes);
    assert!(one.is_ok() && lender.asked() == 14);
}

/// Nobody is asked any more once the model is out of reach or the caller wants no more.
#[test]
fn a_model_out_of_reach_is_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let words: Vec<String> = (0..9).map(|n| format!("page {n}")).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let run = |lender: &Arc<Lender>, at_once: usize, stop: &dyn Fn() -> bool| {
        let mut c = LlmClient::lent(lender.lends("m"), root)
            .unwrap()
            .keeping(false);
        let done = &|| {};
        let going = Going {
            at_once,
            stop,
            done,
        };
        c.structured_all::<Answer>(&asks(&words), &going)
    };
    let unsent = |out: &[Result<_, LlmError>]| {
        let is = |r: &&Result<_, LlmError>| matches!(r, Err(LlmError::Unsent { .. }));
        out.iter().filter(is).count()
    };
    // Nothing comes at all: those under way are the last.
    let dead = Lender::new(|_| Err("no key".into()));
    let out = run(&dead, 3, &|| false);
    assert_eq!((dead.asked(), unsent(&out)), (3, 6));
    assert_eq!(
        out[8].as_ref().unwrap_err().to_string(),
        "the language model is unavailable: no key"
    );
    // The first to come is a failure, and those under way tell that it is alone.
    let first = Lender::new(|w| match w {
        "page 1" => Err("status 500".into()),
        _ => {
            std::thread::sleep(Duration::from_millis(120));
            Ok(good())
        }
    });
    let out = run(&first, 3, &|| false);
    assert_eq!((first.asked(), unsent(&out)), (9, 0));
    // One that fails between others is its own trouble, two in a row are everybody's.
    let one = Lender::new(|w| match w {
        "page 2" => Err("refused".into()),
        _ => Ok(good()),
    });
    let out = run(&one, 1, &|| false);
    assert_eq!((one.asked(), unsent(&out)), (9, 0));
    let two = Lender::new(|w| match w {
        "page 2" | "page 3" => Err("gone".into()),
        _ => Ok(good()),
    });
    let out = run(&two, 1, &|| false);
    assert_eq!((two.asked(), unsent(&out)), (4, 5));
    // The caller wants no more.
    let slow = Lender::new(|_| Ok(good()));
    let out = run(&slow, 1, &|| slow.asked() == 2);
    assert_eq!((slow.asked(), unsent(&out)), (2, 7));
}

/// A picture is made only when its request goes to the model: what is on record needs none.
/// One that cannot be made is the trouble of its own request.
#[test]
fn a_picture_is_made_when_its_request_goes() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    let lender = Lender::new(|_| Ok(good()));
    let made = Cell::new(0);
    let draw = |id: &str| {
        made.set(made.get() + 1);
        match id {
            "p2" => Err("page 2 is torn".to_string()),
            _ => Ok(vec![1, 2, 3]),
        }
    };
    let look = || {
        let lent = Lent {
            images: true,
            ..lender.lends("m")
        };
        let mut c = LlmClient::lent(lent, root).unwrap();
        let page = |id: &&str| {
            let picture = Image {
                media_type: "image/jpeg".into(),
                id: id.to_string(),
                bytes: Vec::new(),
            };
            Ask {
                req: Request {
                    task: TaskClass::Vision,
                    messages: vec![Message::user_with(*id, vec![picture])],
                    ..request(1, "")
                },
                draw: &draw,
                mend: &|_| {},
                check: &|_| Vec::new(),
            }
        };
        let pages: Vec<Ask> = ["p1", "p2", "p3"].iter().map(page).collect();
        let going = Going {
            at_once: 2,
            stop: &|| false,
            done: &|| {},
        };
        let out = c.structured_all::<Answer>(&pages, &going);
        out.into_iter()
            .map(|r| r.map(|_| ()).map_err(|e| e.to_string()))
            .collect::<Vec<_>>()
    };
    let torn = Err("page 2 is torn".to_string());
    assert_eq!(look(), [Ok(()), torn.clone(), Ok(())]);
    assert_eq!((made.get(), lender.asked()), (3, 2));
    assert_eq!(look(), [Ok(()), torn, Ok(())]);
    assert_eq!((made.get(), lender.asked()), (4, 2));
}
