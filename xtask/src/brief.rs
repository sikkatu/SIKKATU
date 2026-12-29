// SPDX-License-Identifier: AGPL-3.0-or-later
//! The briefs of `tests/briefs/` (PR 3.2): `cargo xtask brief-golden` and
//! `cargo xtask llm-eval`.
//!
//! A brief is `bNN.txt`: the words of a client, or several replies of a dialogue
//! separated by a line `---`. Each reply goes through `brief.parse` in a new project;
//! then `brief.missing` and `brief.summary`. What comes out (`site`, `brief`, the answers
//! of the calls) is `bNN.brief.json`, pretty JSON with sorted keys.
//!
//! * `brief-golden [bNN] [--update]` reads with `--llm replay:tests/briefs/bNN.replay.json`
//!   and compares with `bNN.brief.json` byte for byte; for b01-b03 it also reads with
//!   `--llm off` and checks that the fallback gives the same facts (values and kinds of
//!   sources; the quotes may differ). `--update` writes the files anew (not in CI).
//! * `brief-golden --hand [bNN]` records `bNN.replay.json` anew from `bNN.hand.json`,
//!   answers written by hand (one per reply), through a stand-in profile on this machine
//!   (`model` = `hand`): the requests and keys are those of the current template, so a
//!   changed template is recorded again without a key. Not in CI.
//! * `llm-eval --config FILE --profile NAME [--runs N] [--compare FILE] [--record]` reads
//!   every brief with the live profile (`FILE` is an `llm.json`; the key stays where it
//!   names it) `N` times (3 by default) and measures: the share of replies whose answer
//!   was taken (after the repair), the share of facts equal to `bNN.brief.json`, the
//!   share of blocking gaps equal to it, for each brief, each language of the briefs
//!   (PR 3.17) and in all, and the tokens spent by each class of tasks (PR 4.7). Without
//!   `--compare` it writes `tests/eval/<NAME>.json`; with it, it fails below the
//!   thresholds (in all and in each language) or more than 0.05 below the earlier run on
//!   the briefs both runs read. `--record` also writes `bNN.replay.json` from the first
//!   run.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};
use sikkatu_llm::{Spent, TaskClass};
use sikkatu_model::{Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply};

/// The briefs: b11 asks for a hip roof and b12, in three replies, for one that is gentler
/// along its edges, with short eaves and no higher than 7 m (PR 5.7); b20 is the description of the owner of 18
/// December (PR 3.12); b21-b31 are in English, Chinese, Thai and Spanish (Mexico) (PR 3.17);
/// b32 and b33 ask for a U with terraces on the roofs of its wings, in Russian and in Thai (PR 5.7).
pub const BRIEFS: [&str; 26] = [
    "b01", "b02", "b03", "b04", "b05", "b06", "b07", "b08", "b09", "b10", "b11", "b12", "b20",
    "b21", "b22", "b23", "b24", "b25", "b26", "b27", "b28", "b29", "b30", "b31", "b32", "b33",
];

/// The briefs the fallback reads as the model does.
pub const FALLBACK: [&str; 3] = ["b01", "b02", "b03"];

/// The thresholds of `llm-eval` (proposed): every answer taken, facts and gaps alike.
pub const MIN_ACCEPTED: f64 = 1.0;
pub const MIN_FACTS: f64 = 0.9;
pub const MIN_MISSING: f64 = 0.8;
pub const MAX_REGRESSION: f64 = 0.05;
/// The thresholds of each language of the briefs (PR 3.17): every answer taken, facts as
/// in the totals.
pub const MIN_LANG_ACCEPTED: f64 = 1.0;
pub const MIN_LANG_FACTS: f64 = 0.9;

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").expect("a time")
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000032").map_err(|e| e.to_string())
}

pub fn env() -> Env<'static> {
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e
}

/// A directory of its own under the temporary directory, removed when dropped.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Result<TempDir, String> {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let p =
            std::env::temp_dir().join(format!("sikkatu-xtask-{tag}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok(TempDir(p))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The replies of a brief text.
pub fn replies(text: &str) -> Vec<String> {
    text.split("\n---\n")
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty())
        .collect()
}

pub(crate) fn call(op: &str, args: Value, project: &Path, llm: Option<&str>) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = llm.map(str::to_string);
    c
}

/// What a reply answers: its result, or its error (code, reason and the codes of its
/// findings), without the time.
fn outcome(r: &Reply) -> Value {
    match (&r.result, &r.error) {
        (Some(v), _) if r.ok => v.clone(),
        (_, Some(e)) => {
            let codes: Vec<&str> = e.issues.iter().map(|i| i.code.as_str()).collect();
            json!({"error": e.code.as_str(), "reason": e.data.get("reason"), "issues": codes})
        }
        _ => Value::Null,
    }
}

/// Reads `text` in a new project under `dir` with the model mode `llm` and gives what
/// comes out, as `bNN.brief.json` holds it.
pub fn read_brief(dir: &Path, name: &str, text: &str, llm: &str) -> Result<Value, String> {
    let p = dir.join(name);
    let e = env();
    let r = dispatch(&call("project.new", json!({"title": name}), &p, None), &e);
    if !r.ok {
        return Err(format!("{name}: project.new: {}", r.to_json()));
    }
    if let Some(cfg) = dir.join("llm.json").exists().then(|| dir.join("llm.json")) {
        let local = p.join("inputs/local");
        fs::create_dir_all(&local).map_err(|e| e.to_string())?;
        fs::copy(&cfg, local.join("llm.json")).map_err(|e| e.to_string())?;
    }
    let mut answers = Vec::new();
    for reply in replies(text) {
        let c = call("brief.parse", json!({"text": reply}), &p, Some(llm));
        let r = dispatch(&c, &e);
        if let Some(err) = &r.error {
            let code = err.code.as_str();
            if code.starts_with("llm-") || code == "internal" {
                return Err(format!("{name}: brief.parse: {}", r.to_json()));
            }
        }
        answers.push(outcome(&r));
    }
    let missing = dispatch(&call("brief.missing", json!({}), &p, None), &e);
    let summary = dispatch(&call("brief.summary", json!({}), &p, None), &e);
    let text = fs::read_to_string(p.join("project.json")).map_err(|e| e.to_string())?;
    let model: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(json!({
        "site": model["site"],
        "brief": model["brief"],
        "replies": answers,
        "missing": outcome(&missing),
        "summary": outcome(&summary),
    }))
}

/// Pretty JSON with sorted keys and a final newline.
pub fn pretty(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(v).expect("JSON");
    s.push('\n');
    s
}

/// `site` and `brief` with each source reduced to its kind and the confirmation left
/// out: the facts, whoever read them. The notes of the brief (PR 3.12) are left out too:
/// a wish without a field of its own is free words, not a value two readers can agree on.
/// The rooms stand in an order of their facts and the links as pairs ([`canon_rooms`]).
pub fn facts_only(golden: &Value) -> Value {
    fn walk(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut out = Map::new();
                for (k, x) in m {
                    if k == "source" {
                        out.insert(k.clone(), json!(x.get("kind")));
                    } else if k != "confirmed" {
                        out.insert(k.clone(), walk(x));
                    }
                }
                Value::Object(out)
            }
            Value::Array(a) => Value::Array(a.iter().map(walk).collect()),
            other => other.clone(),
        }
    }
    let mut brief = walk(&golden["brief"]);
    if let Some(m) = brief.as_object_mut() {
        m.remove("notes");
    }
    canon_rooms(&mut brief);
    json!({"site": walk(&golden["site"]), "brief": brief})
}

/// The rooms of `brief` (sources already reduced) in the order of their facts, numbered
/// anew, and their links as pairs of rooms in `links` (PR 3.12): the id a reader gave a
/// room and which of two rooms it wrote their link on are no facts of the user.
fn canon_rooms(brief: &mut Value) {
    let Some(rooms) = brief.get("program").and_then(Value::as_array).cloned() else {
        return;
    };
    let bare = |r: &Value| {
        let mut r = r.clone();
        if let Some(m) = r.as_object_mut() {
            for k in ["id", "adjacent", "ensuite_of"] {
                m.remove(k);
            }
        }
        r.to_string()
    };
    let mut order: Vec<usize> = (0..rooms.len()).collect();
    order.sort_by_key(|&i| bare(&rooms[i]));
    let id_of = |r: &Value| r["id"].as_str().unwrap_or_default().to_string();
    let renamed: Map<String, Value> = order
        .iter()
        .enumerate()
        .map(|(n, &i)| (id_of(&rooms[i]), json!(format!("spc-{}", n + 1))))
        .collect();
    let new = |id: &Value| -> Value {
        id.as_str()
            .and_then(|s| renamed.get(s))
            .cloned()
            .unwrap_or_else(|| id.clone())
    };
    let mut links: Vec<Value> = Vec::new();
    let mut program: Vec<Value> = Vec::new();
    for &i in &order {
        let r = &rooms[i];
        let me = new(&r["id"]);
        for a in r["adjacent"].as_array().into_iter().flatten() {
            let to = new(&a["to"]);
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            let mut ends = [text(&me), text(&to)];
            ends.sort();
            links.push(json!({"a": ends[0], "b": ends[1], "rel": a["rel"], "source": a["source"]}));
        }
        let mut r = r.clone();
        if let Some(m) = r.as_object_mut() {
            m.remove("adjacent");
            m.insert("id".into(), me);
            if let Some(e) = m.get("ensuite_of").cloned() {
                m.insert("ensuite_of".into(), new(&e));
            }
        }
        program.push(r);
    }
    links.sort_by_key(Value::to_string);
    brief["program"] = Value::Array(program);
    brief["links"] = Value::Array(links);
}

fn leaves(v: &Value, path: String, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                leaves(x, format!("{path}/{k}"), out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                leaves(x, format!("{path}/{i}"), out);
            }
        }
        other => out.push((path, other.clone())),
    }
}

/// The share of the values of two fact sets that agree: equal leaves over all leaves.
pub fn agreement(a: &Value, b: &Value) -> f64 {
    let (mut la, mut lb) = (Vec::new(), Vec::new());
    leaves(&facts_only(a), String::new(), &mut la);
    leaves(&facts_only(b), String::new(), &mut lb);
    let mut paths: Vec<&String> = la.iter().chain(lb.iter()).map(|(p, _)| p).collect();
    paths.sort();
    paths.dedup();
    if paths.is_empty() {
        return 1.0;
    }
    let same = paths
        .iter()
        .filter(|p| {
            let x = la.iter().find(|(q, _)| q == **p).map(|(_, v)| v);
            let y = lb.iter().find(|(q, _)| q == **p).map(|(_, v)| v);
            x.is_some() && x == y
        })
        .count();
    same as f64 / paths.len() as f64
}

/// The share of the blocking gaps both lists name, over the gaps either names.
pub fn missing_agreement(a: &Value, b: &Value) -> f64 {
    let fields = |v: &Value| -> Vec<String> {
        v["missing"]["blocking"]
            .as_array()
            .map(|x| {
                x.iter()
                    .filter_map(|f| f["field"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (fa, fb) = (fields(a), fields(b));
    let mut all: Vec<&String> = fa.iter().chain(fb.iter()).collect();
    all.sort();
    all.dedup();
    if all.is_empty() {
        return 1.0;
    }
    let both = all
        .iter()
        .filter(|f| fa.contains(f) && fb.contains(f))
        .count();
    both as f64 / all.len() as f64
}

/// A stand-in profile on 127.0.0.1 in the `openai-compatible` format: it answers each
/// request with the next of `answers` and with 500 once they run out.
pub struct StandIn {
    pub port: u16,
    served: Arc<Mutex<usize>>,
}

impl StandIn {
    /// One that gives `answers` in their order, and nothing after the last.
    pub fn start(answers: Vec<String>) -> Result<StandIn, String> {
        let mut answers = answers.into_iter();
        StandIn::answering(move |_| answers.next())
    }

    /// One that answers the body of a request with the words `says` has for it.
    pub fn answering(
        mut says: impl FnMut(&Value) -> Option<String> + Send + 'static,
    ) -> Result<StandIn, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let served = Arc::new(Mutex::new(0usize));
        let count = Arc::clone(&served);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut reader = BufReader::new(match s.try_clone() {
                    Ok(c) => c,
                    Err(_) => continue,
                });
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    let l = line.trim_end();
                    if l.is_empty() {
                        break;
                    }
                    if let Some(v) = l
                        .to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().to_string())
                    {
                        length = v.parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                let mut n = count.lock().expect("one lock");
                let asked: Value = serde_json::from_slice(&body).unwrap_or_default();
                let (status, text) = match says(&asked) {
                    Some(a) => {
                        let reply = json!({
                            "choices": [{"message": {"role": "assistant", "content": a}}],
                            "usage": {"prompt_tokens": 0, "completion_tokens": 0},
                        });
                        ("200 OK", reply.to_string())
                    }
                    None => ("500 Internal Server Error", "{}".to_string()),
                };
                *n += 1;
                let head = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    text.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(text.as_bytes());
            }
        });
        Ok(StandIn { port, served })
    }

    /// How many requests were answered.
    pub fn served(&self) -> usize {
        *self.served.lock().expect("one lock")
    }
}

/// The records of a project's `llm.jsonl` as a pretty JSON array.
pub(crate) fn records_of(project: &Path) -> Result<String, String> {
    let text = fs::read_to_string(project.join("llm.jsonl")).unwrap_or_default();
    let mut all = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        all.push(serde_json::from_str::<Value>(line).map_err(|e| e.to_string())?);
    }
    Ok(pretty(&Value::Array(all)))
}

fn briefs_dir(root: &Path) -> PathBuf {
    root.join("tests/briefs")
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The answer of `name` read from its replay file.
pub fn golden(root: &Path, name: &str) -> Result<Value, String> {
    let dir = TempDir::new(name)?;
    let text = read(&briefs_dir(root).join(format!("{name}.txt")))?;
    let replay = briefs_dir(root).join(format!("{name}.replay.json"));
    read_brief(
        dir.path(),
        name,
        &text,
        &format!("replay:{}", replay.display()),
    )
}

/// The answer of `name` with the fallback reading.
pub fn fallback(root: &Path, name: &str) -> Result<Value, String> {
    let dir = TempDir::new(name)?;
    let text = read(&briefs_dir(root).join(format!("{name}.txt")))?;
    read_brief(dir.path(), name, &text, "off")
}

/// Records `bNN.replay.json` from `bNN.hand.json`.
fn record_hand(root: &Path, name: &str) -> Result<(), String> {
    let hand_path = briefs_dir(root).join(format!("{name}.hand.json"));
    let hand: Vec<Value> = serde_json::from_str(&read(&hand_path)?)
        .map_err(|e| format!("{}: {e}", hand_path.display()))?;
    let answers: Vec<String> = hand.iter().map(Value::to_string).collect();
    let n = answers.len();
    let stand = StandIn::start(answers)?;
    let dir = TempDir::new(name)?;
    let cfg = json!({"mode": "live", "profile": "hand", "profiles": {"hand": {
        "format": "openai-compatible",
        "url": format!("http://127.0.0.1:{}", stand.port),
        "model": "hand",
    }}});
    fs::write(dir.path().join("llm.json"), pretty(&cfg)).map_err(|e| e.to_string())?;
    let text = read(&briefs_dir(root).join(format!("{name}.txt")))?;
    read_brief(dir.path(), name, &text, "live")?;
    if stand.served() != n {
        return Err(format!(
            "{name}: {} answers written, {} asked for (a reply was repaired or one is missing)",
            n,
            stand.served()
        ));
    }
    let out = briefs_dir(root).join(format!("{name}.replay.json"));
    fs::write(&out, records_of(&dir.path().join(name))?).map_err(|e| e.to_string())?;
    println!("brief-golden: recorded tests/briefs/{name}.replay.json from {name}.hand.json");
    Ok(())
}

pub fn run(args: &[String]) -> i32 {
    let (mut update, mut hand, mut only) = (false, false, None);
    for a in args {
        match a.as_str() {
            "--update" => update = true,
            "--hand" => hand = true,
            b if BRIEFS.contains(&b) => only = Some(b.to_string()),
            _ => {
                eprintln!("usage: cargo xtask brief-golden [bNN] [--update] [--hand]");
                return 2;
            }
        }
    }
    let root = crate::workspace_root();
    if (update || hand) && std::env::var_os("CI").is_some() {
        eprintln!("brief-golden: --update and --hand do not run in CI");
        return 2;
    }
    let names: Vec<&str> = BRIEFS
        .iter()
        .copied()
        .filter(|b| only.as_deref().is_none_or(|o| o == *b))
        .collect();
    let mut failed = 0;
    for name in names {
        if hand {
            if let Err(e) = record_hand(&root, name) {
                eprintln!("brief-golden: {e}");
                failed += 1;
                continue;
            }
        }
        let g = match golden(&root, name) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("brief-golden: {e}");
                failed += 1;
                continue;
            }
        };
        let file = briefs_dir(&root).join(format!("{name}.brief.json"));
        let text = pretty(&g);
        if update || hand {
            if let Err(e) = fs::write(&file, &text) {
                eprintln!("brief-golden: {}: {e}", file.display());
                failed += 1;
                continue;
            }
            println!("brief-golden: wrote tests/briefs/{name}.brief.json");
        } else if fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            eprintln!("brief-golden: {name} differs from tests/briefs/{name}.brief.json");
            failed += 1;
            continue;
        }
        if FALLBACK.contains(&name) {
            match fallback(&root, name) {
                Ok(f) if facts_only(&f) == facts_only(&g) => {}
                Ok(f) => {
                    eprintln!(
                        "brief-golden: {name}: the fallback reads other facts than the model:\n{}",
                        pretty(&facts_only(&f))
                    );
                    failed += 1;
                }
                Err(e) => {
                    eprintln!("brief-golden: {e}");
                    failed += 1;
                }
            }
        }
    }
    if failed > 0 {
        return 1;
    }
    if !update && !hand {
        println!("brief-golden: tests/briefs/ matches the briefs read from their records");
    }
    0
}

/// `cargo xtask llm-eval`.
pub fn eval(args: &[String]) -> i32 {
    let usage = "usage: cargo xtask llm-eval --config FILE --profile NAME [--runs N] \
                 [--compare FILE] [--record]";
    let (mut config, mut profile, mut runs, mut compare, mut record) =
        (None, None, 3usize, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => config = it.next().cloned(),
            "--profile" => profile = it.next().cloned(),
            "--runs" => match it.next().and_then(|n| n.parse().ok()) {
                Some(n) if n > 0 => runs = n,
                _ => {
                    eprintln!("{usage}");
                    return 2;
                }
            },
            "--compare" => compare = it.next().cloned(),
            "--record" => record = true,
            _ => {
                eprintln!("{usage}");
                return 2;
            }
        }
    }
    let (Some(config), Some(profile)) = (config, profile) else {
        eprintln!("{usage}");
        return 2;
    };
    match evaluate(&config, &profile, runs, compare.as_deref(), record) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("llm-eval: {e}");
            1
        }
    }
}

/// The settings of `config` (an `llm.json`) with `profile` for every task, live: what is
/// measured is that profile. The rows of `route` and the limit of `budget` are those of a
/// project and are left out (PR 4.7); a page without text needs a profile that reads
/// pictures, so the row of `vision` stays.
pub(crate) fn measured(config: &str, profile: &str) -> Result<Value, String> {
    let mut cfg: Value =
        serde_json::from_str(&read(Path::new(config))?).map_err(|e| format!("{config}: {e}"))?;
    let all = cfg
        .as_object_mut()
        .ok_or_else(|| format!("{config}: not an object"))?;
    all.insert("profile".to_string(), json!(profile));
    all.insert("mode".to_string(), json!("live"));
    all.remove("budget");
    if let Some(rows) = all.get_mut("route").and_then(Value::as_object_mut) {
        rows.retain(|class, _| class == TaskClass::Vision.as_str());
    }
    Ok(cfg)
}

/// The tokens spent, a line for each class of tasks.
fn token_lines(spent: &std::collections::BTreeMap<String, Spent>) -> Vec<String> {
    spent
        .iter()
        .map(|(class, s)| {
            format!(
                "llm-eval: tokens of {class}: {} in, {} out in {} requests",
                s.input_tokens, s.output_tokens, s.requests
            )
        })
        .collect()
}

fn evaluate(
    config: &str,
    profile: &str,
    runs: usize,
    compare: Option<&str>,
    record: bool,
) -> Result<bool, String> {
    let root = crate::workspace_root();
    let cfg = measured(config, profile)?;
    let model = cfg["profiles"][profile]["model"]
        .as_str()
        .ok_or_else(|| format!("{config} has no profile {profile} with a model"))?
        .to_string();
    let mut per = Map::new();
    let mut tokens: std::collections::BTreeMap<String, Spent> = Default::default();
    let (mut acc, mut facts, mut gaps) = (0.0, 0.0, 0.0);
    // Per language: the sums of accepted, facts and gaps, and the number of briefs.
    let mut langs: std::collections::BTreeMap<String, [f64; 4]> = Default::default();
    for name in BRIEFS {
        let expected: Value = serde_json::from_str(&read(
            &briefs_dir(&root).join(format!("{name}.brief.json")),
        )?)
        .map_err(|e| format!("{name}.brief.json: {e}"))?;
        let text = read(&briefs_dir(&root).join(format!("{name}.txt")))?;
        let (mut a, mut f, mut g) = (0.0, 0.0, 0.0);
        for n in 0..runs {
            let dir = TempDir::new(name)?;
            fs::write(dir.path().join("llm.json"), pretty(&cfg)).map_err(|e| e.to_string())?;
            let got = read_brief(dir.path(), name, &text, "live")?;
            for (class, s) in sikkatu_llm::spent(&dir.path().join(name)) {
                tokens.entry(class).or_default().join(s);
            }
            // A reply the model did not read is not the model's reading: an answer that
            // stayed wrong after the repair, was cut off or declined, or no answer at all,
            // is read by the fallback and says why in `model_failed` (PR 3.12, PR 3.14);
            // an older journal has llm-invalid-output. The run is not taken.
            let refused = got["replies"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|r| r["reason"] == "llm-invalid-output" || r["model_failed"].is_string());
            if refused {
                println!("llm-eval: {name} run {}: an answer was not taken", n + 1);
                continue;
            }
            a += 1.0;
            f += agreement(&got, &expected);
            g += missing_agreement(&got, &expected);
            if record && n == 0 {
                let out = briefs_dir(&root).join(format!("{name}.replay.json"));
                fs::write(&out, records_of(&dir.path().join(name))?).map_err(|e| e.to_string())?;
            }
        }
        let r = runs as f64;
        let row = json!({"accepted": a / r, "facts": f / r, "missing": g / r});
        println!("llm-eval: {name} {row}");
        per.insert(name.to_string(), row);
        acc += a / r;
        facts += f / r;
        gaps += g / r;
        let lang = expected["brief"]["lang"]
            .as_str()
            .unwrap_or("ru")
            .to_string();
        let sums = langs.entry(lang).or_default();
        sums[0] += a / r;
        sums[1] += f / r;
        sums[2] += g / r;
        sums[3] += 1.0;
    }
    let k = BRIEFS.len() as f64;
    let totals = json!({"accepted": acc / k, "facts": facts / k, "missing": gaps / k});
    let mut by_lang = Map::new();
    let mut ok = totals["accepted"].as_f64().unwrap_or(0.0) >= MIN_ACCEPTED
        && totals["facts"].as_f64().unwrap_or(0.0) >= MIN_FACTS
        && totals["missing"].as_f64().unwrap_or(0.0) >= MIN_MISSING;
    for (lang, [a, f, g, n]) in &langs {
        let row = json!({"accepted": a / n, "facts": f / n, "missing": g / n, "briefs": n});
        println!("llm-eval: language {lang} {row}");
        if a / n < MIN_LANG_ACCEPTED || f / n < MIN_LANG_FACTS {
            println!(
                "llm-eval: language {lang} is below its thresholds (accepted \
                 {MIN_LANG_ACCEPTED}, facts {MIN_LANG_FACTS})"
            );
            ok = false;
        }
        by_lang.insert(lang.clone(), row);
    }
    let report = json!({"profile": profile, "model": model, "runs": runs, "briefs": per,
                        "languages": by_lang, "totals": totals, "tokens": tokens});
    println!("llm-eval: totals {totals}");
    for line in token_lines(&tokens) {
        println!("{line}");
    }
    match compare {
        Some(file) => {
            let before: Value = serde_json::from_str(&read(Path::new(file))?)
                .map_err(|e| format!("{file}: {e}"))?;
            // On the briefs both runs read: a brief added since is no regression.
            let both: Vec<&String> = per
                .keys()
                .filter(|b| before["briefs"].get(b.as_str()).is_some())
                .collect();
            let mean = |v: &Value, key: &str| {
                let sum: f64 = both
                    .iter()
                    .map(|b| v[b.as_str()][key].as_f64().unwrap_or(0.0))
                    .sum();
                sum / both.len().max(1) as f64
            };
            let now_rows = Value::Object(per.clone());
            for key in ["accepted", "facts", "missing"] {
                let was = mean(&before["briefs"], key);
                let now = mean(&now_rows, key);
                if now + MAX_REGRESSION < was {
                    println!(
                        "llm-eval: {key} fell from {was} to {now} on the briefs of the last run"
                    );
                    ok = false;
                }
            }
        }
        None => {
            let out = root.join(format!("tests/eval/{profile}.json"));
            fs::create_dir_all(root.join("tests/eval")).map_err(|e| e.to_string())?;
            fs::write(&out, pretty(&report)).map_err(|e| e.to_string())?;
            println!("llm-eval: wrote tests/eval/{profile}.json");
        }
    }
    if !ok {
        println!(
            "llm-eval: below the thresholds (accepted {MIN_ACCEPTED}, facts {MIN_FACTS}, \
             missing {MIN_MISSING}, regression {MAX_REGRESSION})"
        );
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `--profile` measures that profile (PR 4.7): neither the rows of `route` nor the limit
    /// of the project the settings come from change it; pages without text keep theirs.
    #[test]
    fn the_profile_named_is_the_one_measured() {
        let d = TempDir::new("measured").unwrap();
        let file = d.path().join("llm.json");
        let profile = |url: &str| json!({"format": "openai-compatible", "url": url, "model": "m"});
        let all = json!({
            "mode": "off", "profile": "a",
            "profiles": {"a": profile("https://a"), "b": profile("https://b"),
                         "c": profile("https://c")},
            "route": {"extract": "a", "chat": {"profile": "a", "temperature": 0.2}, "vision": "c"},
            "budget": {"tokens_per_project": 1},
        });
        fs::write(&file, all.to_string()).unwrap();
        let cfg = measured(&file.display().to_string(), "b").unwrap();
        assert_eq!(
            (&cfg["mode"], &cfg["profile"], &cfg["route"]),
            (&json!("live"), &json!("b"), &json!({"vision": "c"}))
        );
        assert!(cfg.get("budget").is_none());
        let read = sikkatu_llm::Config::from_json(&cfg.to_string()).unwrap();
        assert_eq!(read.for_task(TaskClass::Extract).unwrap().name, "b");
        fs::write(&file, "[]").unwrap();
        assert!(measured(&file.display().to_string(), "b").is_err());
    }

    #[test]
    fn the_tokens_are_told_by_class() {
        let spent = |requests, input_tokens, output_tokens| Spent {
            requests,
            input_tokens,
            output_tokens,
        };
        let all = [
            ("vision".to_string(), spent(1, 7, 8)),
            ("extract".to_string(), spent(22, 1200, 340)),
        ];
        assert_eq!(
            token_lines(&all.into()),
            [
                "llm-eval: tokens of extract: 1200 in, 340 out in 22 requests",
                "llm-eval: tokens of vision: 7 in, 8 out in 1 requests"
            ]
        );
    }
}
