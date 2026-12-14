// SPDX-License-Identifier: AGPL-3.0-or-later
//! The client of the model against a stand-in of its API on this machine (`common`):
//! structured answers and their repair, quotes, replay, the cache of `live`, the key and
//! the addresses.

mod common;

use std::path::Path;

use common::{anthropic, files, openai, project, write_mode, Reply, Server};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_llm::{
    quote_problems, Config, LlmClient, LlmError, Message, Mode, Problem, Record, Request, LLM_JSONL,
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
        task: "extract".into(),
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
        Err(LlmError::Unavailable { reason }) => assert!(reason.contains("302"), "{reason}"),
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
    assert_eq!(
        keys,
        ["max_tokens", "messages", "model", "system", "temperature"]
    );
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
    assert!(!schema.to_string().contains("minimum"), "{schema}");
}
