// SPDX-License-Identifier: AGPL-3.0-or-later
//! The dialogue c01 (PR 3.6): ten replies of `tests/chat/c01.in` (the six of the brief
//! b10, then the confirmation, the choice of a variant, an edit and a request to delete
//! the project) answered from `tests/chat/c01.replay.json`, the time and the id of the
//! project fixed. The transcript is `c01.transcript.txt` byte for byte; the journal is
//! `c01.expected.jsonl` (`seq`, `op`, `actor`, `result`, `after` of every line); and
//! `ops.replay` repeats that journal from the project alone. The dialogue c03 (PR 3.17)
//! is the same in English. `cargo xtask chat-golden` writes the files anew.

use std::fs;
use std::path::PathBuf;

use serde_json::json;
use sikkatu_model::{Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, LlmMode};

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-0000000000c1").map_err(|e| e.to_string())
}

fn chat_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/chat"))
}

#[test]
fn chat_c01() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("c01");
    let words = sikkatu_agent::replies(&fs::read_to_string(chat_dir().join("c01.in")).unwrap());
    assert_eq!(words.len(), 10);
    let replay = chat_dir().join("c01.replay.json");
    let mode = LlmMode::Replay(replay.display().to_string());
    let transcript = sikkatu_agent::run_dialogue(&root, &words, &mode, clock, uuid).unwrap();
    assert_eq!(
        transcript,
        fs::read_to_string(chat_dir().join("c01.transcript.txt")).unwrap()
    );
    let journal = sikkatu_agent::journal_lines(&root).unwrap();
    assert_eq!(
        journal,
        fs::read_to_string(chat_dir().join("c01.expected.jsonl")).unwrap()
    );

    // The first six replies were read as the user's, the calls of the model are the
    // agent's, the confirmation carries the words of the user and no line deletes.
    let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
    let by_user: Vec<&str> = lines
        .iter()
        .filter(|l| l.actor == Actor::User)
        .map(|l| l.op.as_str())
        .collect();
    assert_eq!(by_user, ["brief.parse"; 7]);
    let confirm = lines.iter().find(|l| l.op == "brief.confirm").unwrap();
    assert_eq!(confirm.actor, Actor::Agent);
    assert_eq!(confirm.args["owner_reply"], json!(words[6]));
    assert_eq!(confirm.reason.as_deref(), Some(words[6].as_str()));
    let apply = lines.iter().find(|l| l.op == "plan.apply").unwrap();
    assert_eq!(
        (apply.result.as_str(), apply.args["candidate"].as_str()),
        ("ok", Some("c3"))
    );
    assert!(lines.iter().all(|l| l.op != "project.delete"));
    assert!(root.join("sessions/main.jsonl").is_file());

    // The journal repeats from the project alone: the answers of the model are kept in
    // its llm.jsonl.
    let mut c = Call::new("ops.replay");
    c.project = Some(root.display().to_string());
    let mut env = Env::new(Actor::User, Channel::Cli);
    env.clock = clock;
    env.uuid = uuid;
    let r = dispatch(&c, &env);
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["after"], json!(lines.last().unwrap().after));
    assert_eq!(v["lines"], json!(lines.len()));
}

/// The dialogue c03 (PR 3.17): four replies in English, from the first words to an applied
/// variant, answered from `tests/chat/c03.replay.json`. The project speaks English from the
/// first reply: `brief.lang` is `en`, and the transcript (`c03.transcript.txt`) has no
/// Russian word.
#[test]
fn chat_c03_in_english() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("c03");
    let words = sikkatu_agent::replies(&fs::read_to_string(chat_dir().join("c03.in")).unwrap());
    assert_eq!(words.len(), 4);
    let replay = chat_dir().join("c03.replay.json");
    let mode = LlmMode::Replay(replay.display().to_string());
    let transcript = sikkatu_agent::run_dialogue(&root, &words, &mode, clock, uuid).unwrap();
    assert_eq!(
        transcript,
        fs::read_to_string(chat_dir().join("c03.transcript.txt")).unwrap()
    );
    assert!(
        !transcript
            .chars()
            .any(|c| ('\u{400}'..='\u{4ff}').contains(&c)),
        "{transcript}"
    );
    let journal = sikkatu_agent::journal_lines(&root).unwrap();
    assert_eq!(
        journal,
        fs::read_to_string(chat_dir().join("c03.expected.jsonl")).unwrap()
    );
    let p: sikkatu_model::Project =
        sikkatu_model::from_json_str(&fs::read_to_string(root.join("project.json")).unwrap())
            .unwrap();
    assert_eq!(p.brief.lang, Some(sikkatu_model::Lang::En));
    let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
    let apply = lines.iter().find(|l| l.op == "plan.apply").unwrap();
    assert_eq!(apply.result, "ok");
}
