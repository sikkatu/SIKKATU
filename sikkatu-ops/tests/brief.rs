// SPDX-License-Identifier: AGPL-3.0-or-later
//! The operations of the brief and the site (PR 3.2) through `dispatch`: the reading
//! without a model, the summary and its confirmation, a contradiction, the facts of an
//! outside agent, `site.set`, and a live reading through a stand-in profile on this
//! machine: its keys on the journal line, its answer in `llm.jsonl`, the line repeated
//! from that answer after a crash, and no coordinate of the plot in anything sent
//! (`egress_whitelist`). From PR 3.11: the project is free while the model answers, and a
//! wrong answer is asked again while each line repeats with its own answers. From PR 4.7:
//! the token limit of the project, the answers a call did not take, and what the trace says
//! of a request while it runs.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Lang, Project, Timestamp, Uuid};
use sikkatu_ops::trace::{Event, Origin};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Reply};

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string())
}

fn user() -> Env<'static> {
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c
}

fn off(op: &str, args: Value, project: &Path) -> Call {
    let mut c = call(op, args, project);
    c.llm = Some("off".into());
    c
}

fn code(r: &Reply) -> &'static str {
    r.error.as_ref().map_or("ok", |e| e.code.as_str())
}

fn reason(r: &Reply) -> Value {
    r.error.as_ref().map_or(Value::Null, |e| {
        e.data.get("reason").cloned().unwrap_or(Value::Null)
    })
}

fn new_project(dir: &Path) {
    let r = dispatch(&call("project.new", json!({"title": "t"}), dir), &user());
    assert!(r.ok, "{}", r.to_json());
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

const BRIEF: &str = "A two-storey house of about 150 m2 on a plot 20 by 30 m, entrance \
                     from the south. Three bedrooms, a living room and a kitchen.";

#[test]
fn reading_without_a_model_then_summary_and_confirmation() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let r = dispatch(&off("brief.parse", json!({"text": BRIEF}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.clone().unwrap();
    assert_eq!(v["read_by"], "fallback");
    // Nothing the design cannot do without is missing; what is left is the roof he would like.
    let asked = v["questions"].as_array().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["field"], "roof");
    let blob = v["text_blob"].as_str().unwrap();
    assert_eq!(
        fs::read_to_string(p.join("inputs/blobs").join(blob)).unwrap(),
        BRIEF
    );
    let m = model(&p);
    assert_eq!(m.brief.levels_count.as_ref().unwrap().value, 2);
    assert_eq!(m.site.boundary.as_ref().unwrap().value.len(), 4);
    // Three bedrooms bring two bathrooms and the plot its setbacks, both assumed.
    assert_eq!(m.brief.program.len(), 7);
    assert_eq!(m.brief.assumptions.len(), 2);
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert!(line.llm.is_empty(), "the fallback asks no model");

    let missing = dispatch(&call("brief.missing", json!({}), &p), &user());
    assert_eq!(missing.result.unwrap()["blocking"], json!([]));
    let s = dispatch(&call("brief.summary", json!({}), &p), &user());
    let s = s.result.unwrap();
    let text = s["text"].as_str().unwrap();
    assert!(text.lines().count() <= 15, "{text}");
    let hash = s["summary_hash"].as_str().unwrap().to_string();

    let confirm = |h: &str| {
        dispatch(
            &call(
                "brief.confirm",
                json!({"summary_hash": h, "owner_reply": "ok"}),
                &p,
            ),
            &user(),
        )
    };
    let wrong = confirm(&"0".repeat(64));
    assert_eq!(code(&wrong), "summary-stale");
    assert_eq!(wrong.error.unwrap().data["summary_hash"], json!(hash));
    let ok = confirm(&hash);
    assert!(ok.ok, "{}", ok.to_json());
    let c = model(&p).brief.confirmed.unwrap();
    assert_eq!(c.summary_hash.as_str(), hash);
    // A change of the brief after the confirmation makes that summary stale.
    let r = dispatch(
        &off("brief.parse", json!({"text": "Gable roof."}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(code(&confirm(&hash)), "summary-stale");
}

/// The brief speaks the language of its first words (PR 3.17): English words make an
/// English brief whose texts stay English when the user goes on in Russian, and Russian
/// words a Russian one; a contradiction is named in the language of the words, a summary
/// confirmed stays confirmed, and the journal repeats each line in its language.
#[test]
fn the_brief_speaks_the_language_of_its_first_words() {
    let cyrillic = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    let summary = |p: &Path| {
        let r = dispatch(&call("brief.summary", json!({}), p), &user());
        r.result.unwrap()
    };
    let d = tempfile::tempdir().unwrap();
    let en = d.path().join("en");
    new_project(&en);
    // A contradiction in English words: nothing is written, the message is English.
    let r = dispatch(
        &off(
            "brief.parse",
            json!({"text": "A two-storey house. Better make it 3 floors."}),
            &en,
        ),
        &user(),
    );
    let e = r.error.unwrap();
    assert!(!cyrillic(&e.message), "{}", e.message);
    assert_eq!(model(&en).brief.lang, None);
    let r = dispatch(&off("brief.parse", json!({"text": BRIEF}), &en), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(model(&en).brief.lang, Some(Lang::En));
    let s = summary(&en);
    let text = s["text"].as_str().unwrap();
    assert!(!cyrillic(text), "{text}");
    assert!(text.contains("Living room"), "{text}");
    let hash = s["summary_hash"].as_str().unwrap().to_string();
    // "Gable roof." in Russian: the brief keeps its language.
    let gable = "\u{414}\u{432}\u{443}\u{441}\u{43a}\u{430}\u{442}\u{43d}\u{430}\u{44f} \
                 \u{43a}\u{440}\u{44b}\u{448}\u{430}.";
    let r = dispatch(&off("brief.parse", json!({"text": gable}), &en), &user());
    assert!(r.ok, "{}", r.to_json());
    let m = model(&en);
    assert_eq!(m.brief.lang, Some(Lang::En));
    assert!(m.brief.roof.is_some());
    let text = summary(&en)["text"].as_str().unwrap().to_string();
    assert!(!cyrillic(&text), "{text}");
    assert_ne!(summary(&en)["summary_hash"].as_str().unwrap(), hash);
    // The journal repeats from the project alone, each line in its language.
    let r = dispatch(&call("ops.replay", json!({}), &en), &user());
    let v = r.result.unwrap();
    let last = Journal::new(&en).lines().unwrap().pop().unwrap();
    assert_eq!(v["stopped"], Value::Null);
    assert_eq!(v["after"].as_str(), Some(last.after.as_str()));

    // Russian words: a Russian brief.
    let ru = d.path().join("ru");
    new_project(&ru);
    let house = "\u{414}\u{43e}\u{43c} 150 \u{43c}2, \u{442}\u{440}\u{438} \
                 \u{441}\u{43f}\u{430}\u{43b}\u{44c}\u{43d}\u{438}.";
    let r = dispatch(&off("brief.parse", json!({"text": house}), &ru), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(model(&ru).brief.lang, Some(Lang::Ru));
    let text = summary(&ru)["text"].as_str().unwrap().to_string();
    assert!(cyrillic(&text), "{text}");
}

/// The project speaks another language when the user asks (PR 3.17): the rooms named
/// by their kind and the assumptions are written in it, the summary stays confirmed, and
/// the journal repeats the change.
#[test]
fn the_project_speaks_another_language_when_asked() {
    let cyrillic = |s: &str| s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let r = dispatch(&off("brief.parse", json!({"text": BRIEF}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    let s = dispatch(&call("brief.summary", json!({}), &p), &user());
    let hash = s.result.unwrap()["summary_hash"]
        .as_str()
        .unwrap()
        .to_string();
    let ok = dispatch(
        &call(
            "brief.confirm",
            json!({"summary_hash": hash, "owner_reply": "yes"}),
            &p,
        ),
        &user(),
    );
    assert!(ok.ok, "{}", ok.to_json());
    let r = dispatch(&call("brief.lang", json!({"lang": "ru"}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(
        (v["lang"].as_str(), v["was"].as_str()),
        (Some("ru"), Some("en"))
    );
    let m = model(&p);
    assert_eq!(m.brief.lang, Some(Lang::Ru));
    assert!(
        m.brief.program.iter().all(|r| cyrillic(&r.name)),
        "{:?}",
        m.brief.program
    );
    assert!(m.brief.assumptions.iter().all(|a| cyrillic(&a.text)));
    let status = dispatch(&call("project.status", json!({}), &p), &user());
    let status = status.result.unwrap();
    assert_eq!(status["brief"]["lang"], "ru");
    assert_eq!(status["brief"]["confirmed"], true, "{status}");
    let s = dispatch(&call("brief.summary", json!({}), &p), &user());
    let text = s.result.unwrap()["text"].as_str().unwrap().to_string();
    assert!(cyrillic(&text), "{text}");
    let r = dispatch(&call("brief.lang", json!({"lang": "fr"}), &p), &user());
    assert_eq!(code(&r), "bad-args");
    let r = dispatch(&call("ops.replay", json!({}), &p), &user());
    let v = r.result.unwrap();
    let last = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(v["after"].as_str(), Some(last.after.as_str()));
}

#[test]
fn an_incomplete_brief_is_not_confirmed() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let r = dispatch(
        &off("brief.parse", json!({"text": "Two bedrooms."}), &p),
        &user(),
    );
    let q = &r.result.unwrap()["questions"];
    assert_eq!(
        q.as_array().unwrap().len(),
        3,
        "at most three questions: {q}"
    );
    assert_eq!(q[0]["field"], "levels_count");
    let s = dispatch(&call("brief.summary", json!({}), &p), &user())
        .result
        .unwrap();
    let r = dispatch(
        &call(
            "brief.confirm",
            json!({"summary_hash": s["summary_hash"], "owner_reply": "ok"}),
            &p,
        ),
        &user(),
    );
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("brief-incomplete"))
    );
    let codes: Vec<&str> = r
        .error
        .as_ref()
        .unwrap()
        .issues
        .iter()
        .map(|i| i.code.as_str())
        .collect();
    assert_eq!(codes, ["brief-missing-blocking"; 4]);
    // An explicit "no" is no confirmation, before anything else (PR 3.12); "no
    // objections" is not a "no".
    for (reply, no) in [
        ("No, the kitchen is wrong", Some("no")),
        (
            "\u{041d}\u{0435}\u{0442}, \u{043d}\u{0435} \u{0442}\u{0430}\u{043a}",
            Some("\u{043d}\u{0435}\u{0442}"),
        ),
        (
            "Everything is fine except that it is not right",
            Some("not right"),
        ),
        (
            "\u{4e0d}\u{5bf9}\u{ff0c}\u{53a8}\u{623f}\u{8981}\u{5927}\u{4e00}\u{70b9}",
            Some("\u{4e0d}"),
        ),
        ("Yes, no objections", None),
        ("Yes, all right", None),
    ] {
        let r = dispatch(
            &call(
                "brief.confirm",
                json!({"summary_hash": s["summary_hash"], "owner_reply": reply}),
                &p,
            ),
            &user(),
        );
        match no {
            Some(w) => {
                assert_eq!(reason(&r), json!("brief-reply-no"), "{reply}");
                assert!(r.to_json().contains(w), "{reply}: {}", r.to_json());
            }
            None => assert_eq!(reason(&r), json!("brief-incomplete"), "{reply}"),
        }
    }
}

#[test]
fn a_contradiction_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let before = fs::read(p.join("project.json")).unwrap();
    let text = "A two-storey house. Better make it 3 floors.";
    let r = dispatch(&off("brief.parse", json!({"text": text}), &p), &user());
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("brief-conflict"))
    );
    let e = r.error.unwrap();
    assert_eq!(e.issues[0].code.as_str(), "brief-conflict");
    assert!(
        e.message.contains("two-storey") && e.message.contains("3 floors"),
        "{}",
        e.message
    );
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.result, "op-failed");
}

#[test]
fn facts_of_an_outside_agent_are_checked_against_the_words() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let text = "We need a single-storey house.";
    let facts = |quote: &str| json!({"levels_count": [{"value": 1, "source": {"kind": "user", "quote": quote}}]});
    let mut c = call(
        "brief.parse",
        json!({"text": text, "facts": facts("two storeys")}),
        &p,
    );
    // The mode does not matter: the model of Sikkatu is not asked.
    c.llm = Some("live".into());
    let r = dispatch(&c, &user());
    assert_eq!(
        (code(&r), reason(&r)),
        ("op-failed", json!("brief-facts-invalid"))
    );
    assert_eq!(
        r.error.unwrap().data["problems"][0]["pointer"],
        "/levels_count/0/source/quote"
    );
    c.args = json!({"text": text, "facts": facts("SINGLE-storey   house")});
    let r = dispatch(&c, &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.unwrap()["read_by"], "agent");
    assert!(!p.join("llm.jsonl").exists());
}

/// Words that say again what the brief says (a "yes" to its summary read with the
/// summary as the question, PR 3.11) leave the brief as it was, sources and all, so the
/// summary the user saw stays the one they confirm; words that change a value change it.
#[test]
fn words_said_again_leave_the_brief_as_it_was() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    // The question the words answer holds the numbers the facts restate (PR 3.12: a
    // number stands in its quote or in the question).
    let asked = "About 160 m2 on a plot 20 x 30 m?";
    let parse = |text: &str, facts: Value| {
        let r = dispatch(
            &call(
                "brief.parse",
                json!({"text": text, "facts": facts, "asked": asked}),
                &p,
            ),
            &user(),
        );
        assert!(r.ok, "{}", r.to_json());
        r.result.unwrap()
    };
    let said = |levels: u8, quote: &str, bedrooms: u8| {
        json!({
            "levels_count": [{"value": levels, "source": {"kind": "user", "quote": quote}}],
            "total_area_m2": [{"value": 160, "source": {"kind": "user", "quote": quote}}],
            "entry_side": [{"value": "S", "source": {"kind": "user", "quote": quote}}],
            "plot": [{"value": {"width_m": 20, "depth_m": 30},
                      "source": {"kind": "user", "quote": quote}}],
            "rooms": [{"kind": "bedroom", "count": bedrooms,
                       "source": {"kind": "user", "quote": quote}},
                      {"kind": "living", "count": 1,
                       "source": {"kind": "user", "quote": quote}}],
            "links": [{"a": "living", "b": "bedroom", "rel": "prefer",
                       "source": {"kind": "user", "quote": quote}}]
        })
    };
    let first = parse(
        "Two storeys, three bedrooms and a living room near them.",
        said(2, "Two storeys", 3),
    );
    assert!(!first["facts_added"].as_array().unwrap().is_empty());
    let summary = |p: &Path| {
        let r = dispatch(&call("brief.summary", json!({}), p), &user());
        r.result.unwrap()["summary_hash"].clone()
    };
    let shown = summary(&p);
    let before = model(&p).brief;
    // "Yes, that is right": the same values with other words.
    let again = parse("Yes, that is right.", said(2, "Yes", 3));
    assert_eq!(again["said_again"], true, "{again}");
    assert_eq!(again["facts_added"], json!([]));
    assert_eq!(again["summary_changed"], false);
    assert_eq!(summary(&p), shown);
    assert_eq!(model(&p).brief, before);
    let r = dispatch(
        &call(
            "brief.confirm",
            json!({"summary_hash": shown, "owner_reply": "Yes, that is right."}),
            &p,
        ),
        &user(),
    );
    assert_eq!(code(&r), "ok", "{}", r.to_json());
    // A value that changes is taken.
    let changed = parse("Three storeys.", said(3, "Three storeys", 3));
    assert!(changed.get("said_again").is_none(), "{changed}");
    assert_eq!(changed["summary_changed"], true);
    assert_eq!(model(&p).brief.levels_count.unwrap().value, 3);
}

/// A quote with the user's typo corrected (the owner's "sanzel", 18 December, here in
/// English) is found, and the brief keeps the user's own words (PR 3.12); a quote with
/// another number is still refused.
#[test]
fn a_typo_corrected_in_the_quote_is_the_users_words() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let text = "The bathrom on the first floor has no windows.";
    let facts = |quote: &str| {
        json!({
            "rooms": [{"kind": "bathroom", "floor": 1, "daylight": false,
                       "source": {"kind": "user", "quote": quote}}]
        })
    };
    let r = dispatch(
        &call(
            "brief.parse",
            json!({"text": text, "facts": facts("bathroom on the first floor has no windows")}),
            &p,
        ),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let room = &model(&p).brief.program[0];
    assert!(!room.daylight.as_ref().unwrap().value);
    let quote = match &room.daylight.as_ref().unwrap().source {
        sikkatu_model::Source::User { quote, .. } => quote.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(quote, "bathrom on the first floor has no windows");
    let r = dispatch(
        &call(
            "brief.parse",
            json!({"text": "A house of 150 m2.",
                   "facts": {"total_area_m2": [{"value": 160,
                       "source": {"kind": "user", "quote": "A house of 160 m2"}}]}}),
            &p,
        ),
        &user(),
    );
    assert_eq!(reason(&r), "brief-facts-invalid", "{}", r.to_json());
}

/// Words no statement stands on are named, whoever read them (PR 3.12); a greeting and
/// an agreement are no such words.
#[test]
fn unread_words_are_named() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let text = "Hello! Two storeys. We want a lift and a wine cellar. Yes, fine.";
    let facts =
        json!({"levels_count": [{"value": 2, "source": {"kind": "user", "quote": "Two storeys"}}]});
    let r = dispatch(
        &call("brief.parse", json!({"text": text, "facts": facts}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let unread = &r.result.unwrap()["unread"];
    assert_eq!(unread, &json!(["We want a lift", "a wine cellar"]));
}

#[test]
fn site_set_checks_its_values_and_keeps_setbacks_in_step() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let set = |args: Value| dispatch(&call("site.set", args, &p), &user());
    let bad = [
        (json!({"quote": "q"}), "", "site-nothing-given"),
        (
            json!({"boundary": [[0, 0], [10000, 10000], [10000, 0], [0, 10000]], "quote": "q"}),
            "/boundary",
            "site-boundary-invalid",
        ),
        (
            json!({"setbacks": 2000, "quote": "q"}),
            "/setbacks",
            "site-no-boundary-yet",
        ),
        (
            json!({"entry_side": "S", "quote": " "}),
            "/quote",
            "arg-missing",
        ),
    ];
    for (args, path, why) in bad {
        let r = set(args.clone());
        assert_eq!((code(&r), reason(&r)), ("bad-args", json!(why)), "{args}");
        assert_eq!(r.error.unwrap().data["path"], path, "{args}");
    }
    let r = set(
        json!({"boundary": {"width_mm": 20000, "depth_mm": 30000}, "road_edge": 0,
                       "quote": "a plot 20 by 30, road on the south"}),
    );
    assert!(r.ok, "{}", r.to_json());
    let m = model(&p);
    assert_eq!(m.site.setbacks.as_ref().unwrap().value.len(), 4);
    assert_eq!(m.brief.assumptions.len(), 1);
    let r = set(json!({"road_edge": 4, "quote": "q"}));
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-args", json!("site-no-such-side"))
    );
    let r = set(json!({"setbacks": [1000, 2000, 3000], "quote": "q"}));
    assert_eq!(
        (code(&r), reason(&r)),
        ("bad-args", json!("site-setbacks-count"))
    );
    let r = set(json!({"setbacks": 3000, "quote": "three metres from every side"}));
    assert!(r.ok, "{}", r.to_json());
    let m = model(&p);
    assert!(
        m.brief.assumptions.is_empty(),
        "the user named the setbacks"
    );
    // A contour of five points: the equal setbacks spread to its sides, the road edge
    // stays, the entry needs no word of its own.
    let r = set(
        json!({"boundary": [[0, 0], [20000, 0], [20000, 30000], [8000, 30000], [0, 20000]],
                       "quote": "the plot has a cut corner"}),
    );
    assert!(r.ok, "{}", r.to_json());
    let m = model(&p);
    assert_eq!(m.site.setbacks.unwrap().value.len(), 5);
    assert_eq!(m.site.road_edge.unwrap().value, 0);
}

/// A stand-in profile of the `openai-compatible` format: answers in order, keeps every
/// request body and, given a project, whether nobody held it while the request came.
struct StandIn {
    port: u16,
    bodies: Arc<Mutex<Vec<String>>>,
    free: Arc<Mutex<Vec<bool>>>,
}

fn stand_in(answers: Vec<String>) -> StandIn {
    stand_in_full(answers.into_iter().map(|a| (200, a)).collect(), None)
}

/// Whether the project lock of `dir` can be taken alone now (a lock of the file is held
/// by its open file, so this process can test it as any other).
fn project_free(dir: &Path) -> bool {
    let f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(".lock"))
        .unwrap();
    f.try_lock().is_ok()
}

fn stand_in_full(answers: Vec<(u16, String)>, project: Option<PathBuf>) -> StandIn {
    let free = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&free);
    let mut s = stand_in_during(answers, move |_| {
        if let Some(p) = &project {
            seen.lock().unwrap().push(project_free(p));
        }
    });
    s.free = free;
    s
}

/// The stand-in that does `during` with the number of each request (from 0) before it
/// answers it.
fn stand_in_during(
    answers: Vec<(u16, String)>,
    during: impl Fn(usize) + Send + 'static,
) -> StandIn {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&bodies);
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().enumerate() {
            let mut s = stream.unwrap();
            let mut reader = BufReader::new(s.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let l = line.trim_end().to_ascii_lowercase();
                if l.is_empty() {
                    break;
                }
                if let Some(v) = l.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            kept.lock().unwrap().push(String::from_utf8(body).unwrap());
            during(n);
            let (status, content) = answers
                .get(n)
                .or(answers.last())
                .cloned()
                .unwrap_or((200, String::new()));
            let reply = if status == 200 {
                json!({"choices": [{"message": {"content": content}}],
                       "usage": {"prompt_tokens": 10, "completion_tokens": 5}})
                .to_string()
            } else {
                content
            };
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                reply.len()
            );
            s.write_all(head.as_bytes()).unwrap();
            s.write_all(reply.as_bytes()).unwrap();
        }
    });
    StandIn {
        port,
        bodies,
        free: Arc::default(),
    }
}

/// `inputs/local/llm.json` of `p` with one profile at the stand-in `s`.
fn live_profile(p: &Path, s: &StandIn, more: Value) {
    let mut profile = json!({"format": "openai-compatible",
        "url": format!("http://127.0.0.1:{}", s.port), "model": "stand-in"});
    for (k, v) in more.as_object().unwrap() {
        profile[k] = v.clone();
    }
    fs::create_dir_all(p.join("inputs/local")).unwrap();
    fs::write(
        p.join("inputs/local/llm.json"),
        json!({"profiles": {"api": profile}}).to_string(),
    )
    .unwrap();
}

/// A reading of `text` stated by the words `quote`.
fn levels(quote: &str) -> String {
    json!({"levels_count": [{"value": 2, "source": {"kind": "user", "quote": quote}}]}).to_string()
}

/// A live reading asks the model before it takes the project (PR 3.11): while the model
/// answers, nobody holds the project; the line takes the answer asked ahead, with no second
/// request, and keeps it with its number. When the profile cannot be reached, the call
/// does not ask it again while it holds the project.
#[test]
fn the_project_is_free_while_the_model_answers() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let s = stand_in_full(vec![(200, levels("two storeys"))], Some(p.clone()));
    live_profile(&p, &s, json!({}));
    let r = dispatch(
        &call("brief.parse", json!({"text": "two storeys"}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(*s.free.lock().unwrap(), [true], "the project was held");
    assert_eq!(s.bodies.lock().unwrap().len(), 1, "one request");
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.llm.len(), 1);
    let rec: Value =
        serde_json::from_str(fs::read_to_string(p.join("llm.jsonl")).unwrap().trim()).unwrap();
    assert_eq!(
        (rec["key"].clone(), rec["seq"].clone()),
        (json!(line.llm[0]), json!(line.seq))
    );
    // A profile that does not answer: asked once, ahead, and not again under the lock;
    // the words are not lost: the fallback reads them and the answer says why (PR 3.12).
    let s = stand_in_full(vec![(503, "{}".into())], Some(p.clone()));
    live_profile(&p, &s, json!({"retries": 0}));
    let r = dispatch(
        &call("brief.parse", json!({"text": "three storeys"}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(s.bodies.lock().unwrap().len(), 1, "asked once");
    let v = r.result.unwrap();
    assert_eq!(v["read_by"], "fallback");
    assert_eq!(v["facts_added"], json!(["brief.levels_count"]));
    // The reason is the profile's, said once.
    let message = v["model_failed"].as_str().unwrap();
    assert!(message.contains("503"), "{message}");
    assert_eq!(
        message.matches("the profile answered").count(),
        1,
        "{message}"
    );
}

/// The records of `llm.jsonl` of `p`.
fn records(p: &Path) -> Vec<Value> {
    fs::read_to_string(p.join("llm.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// Once the project has spent its token limit (PR 4.7) the model is asked nothing more: a
/// reading that needs it is refused, the words are not read in its place (the limit is the
/// user's), and the refusal has its line. Everything else goes on, and so does the reading
/// as soon as the file has a higher limit.
#[test]
fn a_spent_limit_stops_the_model_and_nothing_else() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let s = stand_in(vec![levels("two storeys"), levels("two floors")]);
    // An answer of the stand-in costs 15 tokens.
    let limit = |tokens: u64| {
        live_profile(&p, &s, json!({}));
        let file = p.join("inputs/local/llm.json");
        let mut v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        v["budget"] = json!({"tokens_per_project": tokens});
        fs::write(&file, v.to_string()).unwrap();
    };
    let parse = |text: &str| dispatch(&call("brief.parse", json!({"text": text}), &p), &user());
    limit(15);
    let r = parse("two storeys");
    assert!(r.ok, "{}", r.to_json());
    let before = fs::read(p.join("project.json")).unwrap();
    let r = parse("two floors");
    assert_eq!(code(&r), "llm-budget-exhausted", "{}", r.to_json());
    let e = r.error.as_ref().unwrap();
    assert_eq!(
        (&e.data["spent"], &e.data["limit"]),
        (&json!(15), &json!(15))
    );
    assert!(e.message.contains("budget.tokens_per_project"), "{e}");
    assert_eq!(s.bodies.lock().unwrap().len(), 1, "nobody was asked");
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(
        (r.seq, line.result.as_str(), line.llm.len()),
        (Some(line.seq), "llm-budget-exhausted", 0)
    );
    // Without the model the project goes on.
    assert!(dispatch(&call("model.summary", json!({}), &p), &user()).ok);
    let r = dispatch(
        &off("brief.parse", json!({"text": "two floors"}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    limit(100);
    let r = parse("two floors");
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(s.bodies.lock().unwrap().len(), 2);
}

/// An answer asked ahead that the call does not take was paid for (PR 4.7): it stays in
/// `llm.jsonl` without a line. Here the project changes while the model answers, so the
/// call asks again, with the brief as it is then.
#[test]
fn an_answer_the_call_did_not_take_stays_on_record() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let other = p.clone();
    let s = stand_in_during(vec![(200, levels("two storeys"))], move |n| {
        if n == 0 {
            let r = dispatch(
                &off("brief.parse", json!({"text": "Three bedrooms."}), &other),
                &user(),
            );
            assert!(r.ok, "{}", r.to_json());
        }
    });
    live_profile(&p, &s, json!({}));
    let r = dispatch(
        &call("brief.parse", json!({"text": "two storeys"}), &p),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(s.bodies.lock().unwrap().len(), 2);
    let all = records(&p);
    let seqs: Vec<&Value> = all.iter().map(|r| &r["seq"]).collect();
    assert_eq!(seqs, [&json!(r.seq), &Value::Null], "{all:?}");
    assert_ne!(all[0]["key"], all[1]["key"]);
    // The journal still repeats: the line has its own answer.
    let r = dispatch(&call("ops.replay", json!({}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
}

/// The answers asked ahead are on the disk while their operation still asks (PR 4.7), so a
/// program killed then loses none; once the line has them the file is empty. A project that
/// holds it, or a cut line set aside, is still deleted.
#[test]
fn answers_asked_ahead_are_held_on_the_disk() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let held = Arc::new(Mutex::new(Vec::new()));
    let (seen, root) = (Arc::clone(&held), p.clone());
    let answers = vec![(200, levels("four storeys")), (200, levels("two storeys"))];
    let s = stand_in_during(answers, move |_| {
        let file = fs::read_to_string(root.join(".llm-ahead.jsonl")).unwrap();
        let there = (file.lines().count(), root.join("llm.jsonl").exists());
        seen.lock().unwrap().push(there);
    });
    live_profile(&p, &s, json!({}));
    let c = call("brief.parse", json!({"text": "two storeys"}), &p);
    let r = dispatch(&c, &user());
    assert!(r.ok, "{}", r.to_json());
    // A wrong answer, then the one after its repair.
    assert_eq!(*held.lock().unwrap(), [(0, false), (1, false)]);
    assert_eq!(fs::read(p.join(".llm-ahead.jsonl")).unwrap(), b"");
    let seqs: Vec<Value> = records(&p).iter().map(|r| r["seq"].clone()).collect();
    assert_eq!(seqs, [json!(r.seq), json!(r.seq)]);
    fs::write(p.join("llm.jsonl.torn"), "{\n").unwrap();
    let (_, foreign) = sikkatu_ops::ops::project_entries(&p).unwrap();
    assert_eq!(foreign, [""; 0]);
}

/// The trace says that a request left before its answer is there, so a program that hangs on
/// the model shows it (PR 4.7); then the answer with its tokens, once, though the operation
/// takes it after it was asked ahead; and how much of the call was the wait for it. No words
/// are in it. The same request served from the record costs nothing.
#[test]
fn the_trace_tells_of_a_request_while_it_runs() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let during = Arc::new(Mutex::new(Vec::new()));
    let (seen, root) = (Arc::clone(&during), p.clone());
    let s = stand_in_during(vec![(200, levels("two storeys"))], move |_| {
        *seen.lock().unwrap() = events(&root);
        std::thread::sleep(std::time::Duration::from_millis(30));
    });
    live_profile(&p, &s, json!({}));
    let mut env = user();
    env.trace = Some("t".into());
    let c = call("brief.parse", json!({"text": "two storeys"}), &p);
    let r = dispatch(&c, &env);
    assert!(r.ok, "{}", r.to_json());
    let key = Journal::new(&p).lines().unwrap().pop().unwrap().llm[0].clone();
    match during.lock().unwrap().as_slice() {
        [Event::Start { op, .. }, Event::Ask {
            key: k,
            task,
            profile,
            model,
        }] => assert_eq!(
            [op, k, task, profile, model],
            ["brief.parse", &key, "extract", "api", "stand-in"]
        ),
        other => panic!("{other:?}"),
    }
    let after = events(&p);
    assert_eq!(after.len(), 4, "{after:?}");
    match &after[2] {
        Event::Llm {
            key: k,
            from,
            input_tokens,
            output_tokens,
            result,
            ms,
            ..
        } => {
            assert_eq!((k, *from, result.as_str()), (&key, Origin::Profile, "ok"));
            assert_eq!((*input_tokens, *output_tokens), (10, 5));
            assert!(*ms >= 30.0, "{ms}");
        }
        other => panic!("{other:?}"),
    }
    match &after[3] {
        Event::Op {
            seq,
            result,
            ms,
            llm_ms,
            ..
        } => {
            assert_eq!((*seq, result.as_str()), (r.seq, "ok"));
            assert!(*llm_ms >= 30.0 && ms >= llm_ms, "{ms} {llm_ms}");
        }
        other => panic!("{other:?}"),
    }
    let file = fs::read_to_string(p.join("trace/t.jsonl")).unwrap();
    assert!(!file.contains("storeys"), "{file}");
    // The same project and the same words again: served from the record.
    fs::remove_dir_all(p.join("trace")).unwrap();
    let r = dispatch(
        &{
            let mut c = c.clone();
            c.llm = Some(format!("replay:{}", p.join("llm.jsonl").display()));
            c
        },
        &env,
    );
    // The brief has changed since, so its request is another one: the trace names the miss.
    assert_eq!(code(&r), "llm-replay-miss");
    match events(&p).as_slice() {
        [Event::Start { .. }, Event::Llm { from, result, .. }, Event::Op { llm_ms, .. }] => {
            assert_eq!((*from, result.as_str()), (Origin::Nobody, "replay-miss"));
            assert!(*llm_ms < 30.0);
        }
        other => panic!("{other:?}"),
    }
}

/// The key of the profile is in no file of the project (PR 4.7: the trace and the answers
/// held on the disk among them), also when the profile refuses it and says it back.
#[test]
fn the_key_is_in_no_file_of_the_project() {
    use std::os::unix::fs::PermissionsExt;
    const KEY: &str = "sk-test-0a1b2c3d4e5f60718293a4b5c6d7e8f9";
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let key_file = d.path().join("key");
    fs::write(&key_file, KEY).unwrap();
    fs::set_permissions(&key_file, fs::Permissions::from_mode(0o600)).unwrap();
    let refusal = json!({"error": format!("invalid key {KEY}")}).to_string();
    let s = stand_in_full(vec![(200, levels("two storeys")), (401, refusal)], None);
    live_profile(&p, &s, json!({"key_file": key_file, "retries": 0}));
    let mut env = user();
    env.trace = Some("t".into());
    for text in ["two storeys", "three storeys"] {
        let r = dispatch(&call("brief.parse", json!({"text": text}), &p), &env);
        assert!(r.ok && !r.to_json().contains(KEY), "{}", r.to_json());
    }
    assert!(events(&p)
        .iter()
        .any(|e| matches!(e, Event::Llm { result, .. } if result == "no-answer")));
    let (mut dirs, mut files) = (vec![p.clone()], 0);
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            files += 1;
            let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
            assert!(!text.contains(KEY), "{}", path.display());
        }
    }
    assert!(files > 6, "{files}");
}

/// The events of the trace `t` of `p`.
fn events(p: &Path) -> Vec<Event> {
    sikkatu_ops::trace::read(p, "t")
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|t| t.event)
        .collect()
}

/// A wrong answer stays in `llm.jsonl` but is not served again (PR 3.11): the same words
/// after `llm-invalid-output` ask the model anew, and `ops.replay` repeats each line with
/// the answers kept with it. An answer that stays wrong after its repair does not lose
/// the words (PR 3.14): the fallback reads them and the answer says why.
#[test]
fn a_wrong_answer_is_asked_again() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let s = stand_in(vec![
        levels("three storeys"),
        levels("four storeys"),
        levels("two storeys"),
    ]);
    live_profile(&p, &s, json!({}));
    let words = json!({"text": "A house of two storeys."});
    let r = dispatch(&call("brief.parse", words.clone(), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(s.bodies.lock().unwrap().len(), 2);
    let v = r.result.as_ref().unwrap();
    assert_eq!(v["read_by"], "fallback");
    assert_eq!(v["facts_added"], json!(["brief.levels_count"]));
    assert!(!v["model_failed"].as_str().unwrap().is_empty());
    assert_eq!(model(&p).brief.levels_count.unwrap().value, 2);
    let r = dispatch(&call("brief.parse", words, &p), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(
        s.bodies.lock().unwrap().len(),
        3,
        "the wrong answer was not served"
    );
    let lines = Journal::new(&p).lines().unwrap();
    let r = dispatch(&call("ops.replay", json!({}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(
        r.result.unwrap()["after"],
        json!(lines.last().unwrap().after)
    );
}

#[test]
fn egress_whitelist() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    // A plot with control coordinates that appear nowhere else.
    let r = dispatch(
        &call(
            "site.set",
            json!({"boundary": [[0, 0], [23457, 0], [23457, 31239], [11113, 31239], [0, 19871]],
                   "quote": "the plot from the survey"}),
            &p,
        ),
        &user(),
    );
    assert!(r.ok, "{}", r.to_json());
    let text = "A two-storey house with three bedrooms.";
    let answer = json!({
        "levels_count": [{"value": 2, "source": {"kind": "user", "quote": "two-storey house"}}],
        "rooms": [{"kind": "bedroom", "count": 3,
                   "source": {"kind": "user", "quote": "three bedrooms"}}]
    })
    .to_string();
    let s = stand_in(vec![answer]);
    let cfg = json!({"profiles": {"api": {"format": "openai-compatible",
        "url": format!("http://127.0.0.1:{}", s.port), "model": "stand-in"}}});
    fs::create_dir_all(p.join("inputs/local")).unwrap();
    fs::write(p.join("inputs/local/llm.json"), cfg.to_string()).unwrap();
    let before = fs::read(p.join("project.json")).unwrap();

    // The mode comes from inputs/local/llm.json: live.
    let r = dispatch(&call("brief.parse", json!({"text": text}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.as_ref().unwrap()["read_by"], "model");
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.llm.len(), 1, "one call, one key");
    let records = fs::read_to_string(p.join("llm.jsonl")).unwrap();
    assert!(records.contains(&line.llm[0]));
    let sent = s.bodies.lock().unwrap().join("\n");
    for control in ["23457", "31239", "11113", "19871", "uuid", "project.json"] {
        assert!(!records.contains(control), "{control} in llm.jsonl");
        assert!(!sent.contains(control), "{control} sent to the model");
    }
    assert!(sent.contains("three bedrooms"), "the words of the user go");

    // A crash after the journal line and before project.json (the commit mark still
    // names the line): the next call repeats the line from the recorded answer, without
    // the network.
    let after = fs::read(p.join("project.json")).unwrap();
    fs::write(p.join("project.json"), &before).unwrap();
    fs::write(p.join(".commit"), line.seq.to_string()).unwrap();
    fs::remove_file(p.join("inputs/local/llm.json")).unwrap();
    let r = dispatch(&call("model.summary", json!({}), &p), &user());
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(fs::read(p.join("project.json")).unwrap(), after);
    assert_eq!(s.bodies.lock().unwrap().len(), 1, "the repeat asked nobody");
}
