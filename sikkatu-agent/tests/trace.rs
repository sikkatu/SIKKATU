// SPDX-License-Identifier: AGPL-3.0-or-later
//! The trace of a dialogue (PR 4.7): its summary against `tests/trace/expected.txt`, and a
//! dialogue whose trace can go at any time.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_agent::trace::{of_project, summary, Total};
use sikkatu_agent::{replies, run_dialogue};
use sikkatu_model::lang::{with, Lang};
use sikkatu_model::{Timestamp, Uuid};
use sikkatu_ops::trace::{read, Event, Origin, Traced};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, LlmMode, Reply};

fn repo(path: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join(path)
}

fn text_of(path: &str) -> String {
    fs::read_to_string(repo(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000036").map_err(|e| e.to_string())
}

fn call(op: &str, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.project = Some(project.display().to_string());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = clock;
    dispatch(&c, &e)
}

/// The events of `tests/trace/events.jsonl` give the text of `expected.txt`
/// (`cargo xtask trace-golden --update` writes it). They are lines as the program writes
/// them: each reads as an event and is written the same.
#[test]
fn trace_summary() {
    let lines = text_of("tests/trace/events.jsonl");
    let events: Vec<Traced> = lines
        .lines()
        .map(|l| {
            let e: Traced = serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}"));
            assert_eq!(serde_json::to_string(&e).unwrap(), l);
            e
        })
        .collect();
    let ended = events
        .iter()
        .filter(|e| !matches!(e.event, Event::Start { .. } | Event::Ask { .. }));
    assert_eq!(ended.count(), 6);
    let total = Total {
        spent: 118_240,
        limit: Some(3_000_000),
    };
    let text = with(Lang::Ru, || summary("main", &events, total));
    assert_eq!(
        text,
        text_of("tests/trace/expected.txt"),
        "cargo xtask trace-golden --update writes it"
    );
}

/// A dialogue leaves its trace: the operations, the checks and the requests to the model of
/// `brief.parse` and of the dialogue itself, without a word of the user. The trace is no
/// part of the journal: without `trace/` the chain is whole, the journal repeats, and the
/// next call goes on.
#[test]
fn trace_not_in_chain() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("c04");
    let words = replies(&text_of("tests/chat/c04.in"));
    let mode = LlmMode::Replay(repo("tests/chat/c04.replay.json").display().to_string());
    run_dialogue(&root, &words, &mode, clock, uuid).unwrap();
    let events = read(&root, "main").unwrap().unwrap();
    let journal = sikkatu_ops::Journal::new(&root).lines().unwrap();
    // Every line of the journal has its event.
    let seqs: Vec<u64> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::Op { seq, .. } => *seq,
            _ => None,
        })
        .collect();
    let lines: Vec<u64> = journal.iter().map(|l| l.seq).collect();
    assert_eq!(seqs, lines);
    // The answers come from the record: nothing was spent, and both kinds of work are there.
    let records: Vec<Value> = fs::read_to_string(root.join("llm.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mut kept: Vec<(String, String)> = records
        .iter()
        .map(|r| {
            let text = |k: &str| r[k].as_str().unwrap().to_string();
            (text("task"), text("key"))
        })
        .collect();
    let mut told: Vec<(String, String)> = events
        .iter()
        .filter_map(|e| match &e.event {
            Event::Llm {
                key,
                task,
                from,
                input_tokens,
                output_tokens,
                ..
            } => {
                assert_eq!((*from, input_tokens + output_tokens), (Origin::Record, 0));
                Some((task.clone(), key.clone()))
            }
            _ => None,
        })
        .collect();
    kept.sort();
    told.sort();
    assert_eq!(told, kept);
    assert!(told.iter().any(|(t, _)| t == "chat") && told.iter().any(|(t, _)| t == "extract"));
    assert!(events
        .iter()
        .any(|e| matches!(&e.event, Event::Check { op, .. } if op == "project.status")));
    let file = fs::read_to_string(root.join("trace/main.jsonl")).unwrap();
    for w in &words {
        assert!(!file.contains(w.lines().next().unwrap()), "{w}");
    }
    let text = with(Lang::En, || of_project(&root, "main")).unwrap();
    assert!(text.contains("brief.parse"), "{text}");

    fs::remove_dir_all(root.join("trace")).unwrap();
    assert!(with(Lang::En, || of_project(&root, "main")).is_err());
    for op in ["ops.verify", "ops.replay", "model.summary"] {
        let r = call(op, &root);
        assert!(r.ok, "{op}: {}", r.to_json());
    }
    let r = call("ops.verify", &root);
    assert_eq!(
        r.result.unwrap()["lines"],
        json!(journal.len() + 3),
        "the calls after it have their lines"
    );
}

/// A session without a trace says so, with the sessions that have one.
#[test]
fn a_session_without_a_trace_names_the_others() {
    let d = tempfile::tempdir().unwrap();
    let why = with(Lang::En, || of_project(d.path(), "main")).unwrap_err();
    assert_eq!(why.lines().count(), 1, "{why}");
    fs::create_dir(d.path().join("trace")).unwrap();
    for name in ["cli", "evening"] {
        fs::write(d.path().join(format!("trace/{name}.jsonl")), "").unwrap();
    }
    let why = with(Lang::En, || of_project(d.path(), "main")).unwrap_err();
    assert!(
        why.contains("main") && why.contains("cli, evening"),
        "{why}"
    );
    let empty = with(Lang::En, || of_project(d.path(), "cli")).unwrap();
    assert_eq!(empty.lines().count(), 1, "{empty}");
}
