// SPDX-License-Identifier: AGPL-3.0-or-later
//! The dialogues of `tests/chat/` (PR 3.6): `cargo xtask chat-golden`.
//!
//! A dialogue is `cNN.in`: the replies of a user, separated by a line `---`. It runs in a
//! new project named `cNN`, with the time and the id of the project fixed, the model and
//! the operations answering from `cNN.replay.json`. What comes out is compared byte for
//! byte with `cNN.transcript.txt` (what the user reads) and `cNN.expected.jsonl` (the
//! journal: `seq`, `op`, `actor`, `result`, `after` of every line); then `ops.replay`
//! repeats the journal of the project and must give the `after` of its last line.
//!
//! `cNN.answerK.json` (PR 3.18) is what the user answers in SikkatuCAD before their reply
//! K on the sheet of the variants made last: it goes into `inputs/variants.answer.json`
//! with the run and the hash of that sheet, which SikkatuCAD writes too.
//! `cNN.inputsK.json` (PR 4.2) is what they put into `inputs/` before their reply K: the
//! names there and the files of `tests/` they come from.
//!
//! * `chat-golden [cNN] [--update]`: compares, or with `--update` writes both files anew
//!   (not in CI).
//! * `chat-golden --hand [cNN]`: records `cNN.replay.json` anew from `cNN.hand.json`, the
//!   answers of the model written by hand in the order they are asked for (the readings
//!   of `brief.parse` and the steps of the dialogue), through a stand-in profile on this
//!   machine (`model` = `hand`): the requests and keys are those of the current templates,
//!   so a changed template is recorded again without a key. Not in CI.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, LlmMode};

use crate::brief::{pretty, StandIn, TempDir};

/// The dialogues.
pub const DIALOGUES: [&str; 9] = [
    "c01", "c02", "c03", "c04", "c05", "c06", "c07", "c08", "c09",
];

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").expect("a time")
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-0000000000c1").map_err(|e| e.to_string())
}

fn chat_dir(root: &Path) -> PathBuf {
    root.join("tests/chat")
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What a dialogue gives: the transcript and the journal lines.
pub struct Run {
    pub transcript: String,
    pub journal: String,
}

/// Puts the answer `from` into `inputs/variants.answer.json` of the project, to the sheet
/// of the variants made last.
fn answer_sheet(project: &Path, from: &Path) -> Result<(), String> {
    let mut answer: Value =
        serde_json::from_str(&read(from)?).map_err(|e| format!("{}: {e}", from.display()))?;
    let mut c = Call::new("project.status");
    c.project = Some(project.display().to_string());
    let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
    let run = r
        .result
        .as_ref()
        .and_then(|v| v["plan_runs"].as_array()?.last()?["run"].as_str())
        .ok_or_else(|| format!("{}: no variants to answer", from.display()))?
        .to_string();
    let sheet = project.join("runs").join(&run).join("variants.dxf");
    let bytes = fs::read(&sheet).map_err(|e| format!("{}: {e}", sheet.display()))?;
    answer["run"] = json!(run);
    answer["sheet"] = json!({"name": "variants.dxf",
                             "sha256": sikkatu_model::sha256_hex(&bytes).as_str()});
    let to = project.join("inputs");
    fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    fs::write(to.join("variants.answer.json"), pretty(&answer)).map_err(|e| e.to_string())
}

/// Copies the files `from` names into `inputs/` of the project.
fn put_inputs(root: &Path, project: &Path, from: &Path) -> Result<(), String> {
    let names: std::collections::BTreeMap<String, String> =
        serde_json::from_str(&read(from)?).map_err(|e| format!("{}: {e}", from.display()))?;
    let to = project.join("inputs");
    fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    for (name, file) in names {
        let file = root.join("tests").join(file);
        fs::copy(&file, to.join(name)).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(())
}

/// Runs the dialogue `name` in `dir` in `mode`, then repeats its journal.
pub fn run_in(root: &Path, dir: &Path, name: &str, mode: &LlmMode) -> Result<Run, String> {
    let project = dir.join(name);
    let words = sikkatu_agent::replies(&read(&chat_dir(root).join(format!("{name}.in")))?);
    // The replies up to what the user puts into the project, then those after it.
    let mut parts = Vec::new();
    let mut from = 0;
    for k in 0..=words.len() {
        let before = |what: &str| chat_dir(root).join(format!("{name}.{what}{}.json", k + 1));
        let (answer, inputs) = (before("answer"), before("inputs"));
        if k < words.len() && !answer.is_file() && !inputs.is_file() {
            continue;
        }
        if k > from {
            parts.push(
                sikkatu_agent::run_dialogue(&project, &words[from..k], mode, clock, uuid)
                    .map_err(|e| format!("{name}: {e}"))?,
            );
            from = k;
        }
        if k < words.len() && answer.is_file() {
            answer_sheet(&project, &answer)?;
        }
        if k < words.len() && inputs.is_file() {
            put_inputs(root, &project, &inputs)?;
        }
    }
    let transcript = parts.join("\n");
    let journal = sikkatu_agent::journal_lines(&project)?;
    // The journal repeats from the project alone.
    let mut c = Call::new("ops.replay");
    c.project = Some(project.display().to_string());
    let mut env = Env::new(Actor::User, Channel::Cli);
    env.clock = clock;
    env.uuid = uuid;
    let r = dispatch(&c, &env);
    let last = journal
        .lines()
        .next_back()
        .and_then(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| v["after"].clone())
        .unwrap_or(Value::Null);
    match &r.result {
        Some(v) if r.ok && v["after"] == last && v["stopped"].is_null() => {}
        _ => return Err(format!("{name}: ops.replay: {}", r.to_json())),
    }
    Ok(Run {
        transcript,
        journal,
    })
}

/// The dialogue `name` from its records.
pub fn golden(root: &Path, name: &str) -> Result<Run, String> {
    let dir = TempDir::new(name)?;
    let replay = chat_dir(root).join(format!("{name}.replay.json"));
    run_in(
        root,
        dir.path(),
        name,
        &LlmMode::Replay(replay.display().to_string()),
    )
}

/// Records `cNN.replay.json` from `cNN.hand.json`.
fn record_hand(root: &Path, name: &str) -> Result<(), String> {
    let hand_path = chat_dir(root).join(format!("{name}.hand.json"));
    let hand: Vec<Value> = serde_json::from_str(&read(&hand_path)?)
        .map_err(|e| format!("{}: {e}", hand_path.display()))?;
    let answers: Vec<String> = hand.iter().map(Value::to_string).collect();
    let n = answers.len();
    let stand = StandIn::start(answers)?;
    let dir = TempDir::new(name)?;
    let project = dir.path().join(name);
    let local = project.join("inputs/local");
    fs::create_dir_all(&local).map_err(|e| e.to_string())?;
    let cfg = json!({"mode": "live", "profile": "hand", "profiles": {"hand": {
        "format": "openai-compatible",
        "url": format!("http://127.0.0.1:{}", stand.port),
        "model": "hand",
    }}});
    fs::write(local.join("llm.json"), pretty(&cfg)).map_err(|e| e.to_string())?;
    let outcome = run_in(root, dir.path(), name, &LlmMode::Live);
    if let Err(e) = &outcome {
        // What the dialogue said before it stopped helps to write the next answer.
        let words = sikkatu_agent::replies(&read(&chat_dir(root).join(format!("{name}.in")))?);
        eprintln!(
            "chat-golden: {e}; {} of {n} answers asked for",
            stand.served()
        );
        if let Ok(text) = fs::read_to_string(project.join("sessions/main.jsonl")) {
            for line in text.lines() {
                let v: Value = serde_json::from_str(line).unwrap_or(Value::Null);
                if let Some(t) = v["text"].as_str() {
                    eprintln!("{}: {t}", v["role"].as_str().unwrap_or(""));
                }
            }
        }
        if let Ok(t) = fs::read_to_string(project.join("llm.jsonl")) {
            if let Some(last) = t.lines().last() {
                let v: Value = serde_json::from_str(last).unwrap_or(Value::Null);
                eprintln!("the last request:\n{}", pretty(&v["request"]));
            }
        }
        let _ = words;
        return Err(e.clone());
    }
    if stand.served() != n {
        return Err(format!(
            "{name}: {n} answers written, {} asked for (an answer was repaired or one is left over)",
            stand.served()
        ));
    }
    let text = fs::read_to_string(project.join("llm.jsonl")).unwrap_or_default();
    let mut all = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        all.push(serde_json::from_str::<Value>(line).map_err(|e| e.to_string())?);
    }
    let out = chat_dir(root).join(format!("{name}.replay.json"));
    fs::write(&out, pretty(&Value::Array(all))).map_err(|e| e.to_string())?;
    println!("chat-golden: recorded tests/chat/{name}.replay.json from {name}.hand.json");
    Ok(())
}

fn compare(path: &Path, got: &str) -> Result<(), String> {
    let want = read(path)?;
    if want == got {
        return Ok(());
    }
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    let at = w
        .iter()
        .zip(&g)
        .position(|(a, b)| a != b)
        .unwrap_or(w.len().min(g.len()));
    Err(format!(
        "{} differs at line {}:\n  want: {}\n  got:  {}",
        path.display(),
        at + 1,
        w.get(at).unwrap_or(&""),
        g.get(at).unwrap_or(&"")
    ))
}

pub fn run(args: &[String]) -> i32 {
    let (mut update, mut hand, mut only) = (false, false, None);
    for a in args {
        match a.as_str() {
            "--update" => update = true,
            "--hand" => hand = true,
            c if DIALOGUES.contains(&c) => only = Some(c.to_string()),
            _ => {
                eprintln!("usage: cargo xtask chat-golden [cNN] [--update] [--hand]");
                return 2;
            }
        }
    }
    let root = crate::workspace_root();
    if (update || hand) && std::env::var_os("CI").is_some() {
        eprintln!("chat-golden: --update and --hand do not run in CI");
        return 2;
    }
    let mut failed = 0;
    for name in DIALOGUES
        .iter()
        .filter(|c| only.as_deref().is_none_or(|o| o == **c))
    {
        if hand {
            if let Err(e) = record_hand(&root, name) {
                eprintln!("chat-golden: {e}");
                failed += 1;
                continue;
            }
        }
        let run = match golden(&root, name) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("chat-golden: {e}");
                failed += 1;
                continue;
            }
        };
        let dir = chat_dir(&root);
        let files = [
            (dir.join(format!("{name}.transcript.txt")), run.transcript),
            (dir.join(format!("{name}.expected.jsonl")), run.journal),
        ];
        for (path, got) in files {
            if update || hand {
                if let Err(e) = fs::write(&path, &got) {
                    eprintln!("chat-golden: {}: {e}", path.display());
                    failed += 1;
                }
            } else if let Err(e) = compare(&path, &got) {
                eprintln!("chat-golden: {e}");
                failed += 1;
            }
        }
        if failed == 0 {
            let lines = fs::read_to_string(dir.join(format!("{name}.expected.jsonl")))
                .map(|t| t.lines().count())
                .unwrap_or(0);
            println!(
                "chat-golden: {name} matches ({} replies, {lines} journal lines, ops.replay gives the same after)",
                sikkatu_agent::replies(&fs::read_to_string(dir.join(format!("{name}.in"))).unwrap_or_default()).len()
            );
        }
    }
    i32::from(failed > 0)
}
