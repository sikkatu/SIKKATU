// SPDX-License-Identifier: AGPL-3.0-or-later
//! The model of a client (PR 6.9): it says with its call that it has one, takes the questions of
//! the call to it, several at a time, and brings the answers. Whoever has not the token sees
//! nothing of them; a client that has left, a model that does not answer and a call that is to
//! stop leave nobody waiting.

#[path = "../../sikkatu-ops/tests/common/by_heart.rs"]
mod by_heart;
mod common;

use std::collections::BTreeMap;
use std::fs;
use std::time::{Duration, Instant};

use by_heart::{report, ByHeart};
use common::*;
use serde_json::{json, Value};
use sikkatu_api::Limits;

/// The arguments of `geology_read` for the report `name`, which is sent ahead.
fn args(s: &Running, name: &str) -> Vec<u8> {
    let sent = s.post(
        "/blobs?name=r.pdf",
        "",
        &fs::read(report(&format!("{name}.pdf"))).unwrap(),
    );
    let v = sent.json();
    assert_eq!(sent.status, 200, "{v}");
    json!({"project": "house", "blob": v["blob"]})
        .to_string()
        .into_bytes()
}

/// The words of a question.
fn words(question: &Value) -> &str {
    question["messages"][1]["content"].as_str().unwrap()
}

fn numbers(asks: &Value) -> Vec<u64> {
    let all = asks.as_array().unwrap().iter();
    all.map(|a| a["n"].as_u64().unwrap()).collect()
}

/// A report is read by the model of the client. The questions come as soon as they are there, so
/// many as it takes; one it has is not told again.
#[test]
fn lent_model_reads_a_report() {
    let s = server();
    let body = args(&s, "en");
    let r = s.post(
        "/tools/geology_read?wait=30&lends=by-heart&tokens=3000&take=2",
        "",
        &body,
    );
    let v = r.json();
    assert_eq!((r.status, &v["state"]), (202, &json!("running")), "{v}");
    let job = format!("/jobs/{}", v["job"].as_str().unwrap());
    // It is told at the first of them; the second is there a moment later.
    assert_eq!(numbers(&v["asks"])[0], 1);
    let v = until(|| {
        let v = s.get(&format!("{job}?take=2")).json();
        (numbers(&v["asks"]) == [1, 2]).then_some(v)
    });
    let first = &v["asks"][0];
    assert_eq!(first["max_tokens"], 3000);
    assert_eq!(first["messages"][0]["role"], "system");
    assert!(words(first).contains("<data source"));
    assert_eq!(
        v["progress"],
        json!({"over": 0, "all": v["progress"]["all"]})
    );
    // Nobody is told of them but who asks for them with the token.
    for path in ["/jobs", job.as_str()] {
        let said = s.get(path).json().to_string();
        assert!(
            said.contains("geology.read") && !said.contains("asks"),
            "{said}"
        );
    }
    let page = s.get("/view/key").json()["key"]
        .as_str()
        .unwrap()
        .to_string();
    let answers = format!("{job}/answers/1");
    for (line, body) in [
        (format!("GET {job}?take=2"), ""),
        (format!("POST {answers}"), r#"{"text": "{}"}"#),
    ] {
        let length = match body {
            "" => String::new(),
            b => format!("Content-Length: {}|", b.len()),
        };
        let head = format!(
            "{line} HTTP/1.1|Host: {}|Authorization: Bearer {page}|{length}|",
            s.at
        );
        let r = answer(raw(s.at, &head, body.as_bytes())).unwrap();
        assert_eq!(r.no(), no(401, "unauthorized", ""), "{line}");
    }
    // A client that has all it can take waits, and what is no answer changes nothing.
    let began = Instant::now();
    let v = s.get(&format!("{job}?take=2&have=1,2&wait=1")).json();
    assert!(began.elapsed() >= Duration::from_secs(1), "{v}");
    assert_eq!(numbers(&v["asks"]), [] as [u64; 0]);
    for bad_one in ["", "text", r#"{"words": "a"}"#, r#"{"text": 1}"#] {
        assert_eq!(
            s.post(&answers, "", bad_one.as_bytes()).no(),
            bad(400, "job-answer")
        );
    }
    let other = format!("{job}/answers/99");
    assert_eq!(
        s.post(&other, "", br#"{"text": "{}"}"#).no(),
        bad(404, "http-path")
    );
    assert_eq!(
        s.get(&format!("{job}?take=2&have=x")).no(),
        bad(400, "http-query")
    );

    // Now it works: each answer makes room for the next question.
    let model = ByHeart::of("en");
    let mut has: BTreeMap<u64, Value> = BTreeMap::new();
    let mut asked = 0;
    let asks = s.get(&format!("{job}?take=2")).json()["asks"].clone();
    has.extend(
        numbers(&asks)
            .into_iter()
            .zip(asks.as_array().unwrap().clone()),
    );
    let v = loop {
        let (n, question) = has
            .pop_first()
            .unwrap_or_else(|| panic!("nothing is asked"));
        asked += 1;
        let said = json!({"text": model.says(words(&question))}).to_string();
        let to = format!("{job}/answers/{n}");
        assert_eq!(s.post(&to, "", said.as_bytes()).json(), json!({"ok": true}));
        // Sent twice, for its answer was lost, it is heard once.
        assert_eq!(s.post(&to, "", br#"{"error": "late"}"#).status, 200);
        let have: Vec<String> = has.keys().map(u64::to_string).collect();
        // While it has some left there may be nothing new.
        let wait = if has.is_empty() { 30 } else { 0 };
        let v = s.get(&format!("{job}?wait={wait}&take=2&have={}", have.join(",")));
        let v = v.json();
        if v["state"] == "done" {
            break v;
        }
        let asks = v["asks"].as_array().unwrap().clone();
        assert!(asks.len() + has.len() <= 2, "{v}");
        assert!(!asks.is_empty() || !has.is_empty(), "{v}");
        has.extend(numbers(&v["asks"]).into_iter().zip(asks));
        assert!(v["progress"]["over"].as_u64() <= Some(asked as u64), "{v}");
    };
    assert!(v.get("progress").is_none() && v.get("asks").is_none());
    let reply = &v["reply"];
    assert_eq!(reply["ok"], true, "{reply}");
    let whole = fs::read(report("en.draft.json")).unwrap();
    let whole: Value = serde_json::from_slice(&whole).unwrap();
    assert_eq!(reply["result"]["requests"], json!(asked));
    assert!(asked > 2, "{asked}");
    for part in ["summary", "discrepancies"] {
        assert_eq!(reply["result"][part], whole[part], "{part}");
    }
    assert_eq!(s.lines("house").pop().unwrap().llm.len(), asked);
    // Called again it asks nothing: every answer is there.
    let r = s.post(
        "/tools/geology_read?wait=30&lends=by-heart&tokens=3000",
        "",
        &body,
    );
    assert_eq!((r.status, &r.json()["ok"]), (200, &json!(true)));
    // An operation that needs no model takes no notice, nor does one without any.
    let r = s.post(
        "/tools/project_status?lends=m",
        "",
        br#"{"project": "house"}"#,
    );
    assert_eq!(r.status, 200);
}

/// The call of `geology_read` with a model lent, begun: its job.
fn begun(s: &Running) -> String {
    let body = args(s, "en");
    let r = s.post(
        "/tools/geology_read?wait=30&lends=m&tokens=3000&take=3",
        "",
        &body,
    );
    assert_eq!(r.status, 202);
    format!("/jobs/{}", r.json()["job"].as_str().unwrap())
}

/// The refusal a job ended with: its code and message.
fn refusal(s: &Running, job: &str) -> (String, String) {
    let v = s.get(&format!("{job}?wait=30")).json();
    assert_eq!(
        (&v["state"], &v["ok"]),
        (&json!("done"), &json!(false)),
        "{v}"
    );
    let word = |name: &str| v["reply"]["error"][name].as_str().unwrap().to_string();
    (word("code"), word("message"))
}

#[test]
fn lent_model_that_does_not_come_back_ends_the_call() {
    // Nobody waits for a client that has left.
    let limits = Limits {
        lender: Duration::from_millis(1500),
        ..Limits::default()
    };
    let s = server_with(limits);
    let job = begun(&s);
    // One that asks without a word of questions has not left yet, but takes none.
    let (code, message) = refusal(&s, &job);
    assert_eq!(code, "llm-unavailable");
    assert!(message.contains("not heard of any more"), "{message}");

    // What went wrong at the client is told to whoever called.
    let s = server();
    let job = begun(&s);
    let why = "Error calling chat model: 401 no such key";
    let said = json!({"error": why}).to_string();
    until(|| {
        let v = s.get(&format!("{job}?take=3&wait=1")).json();
        for n in numbers(v.get("asks").unwrap_or(&json!([]))) {
            s.post(&format!("{job}/answers/{n}"), "", said.as_bytes());
        }
        (v["state"] == "done").then_some(())
    });
    let (code, message) = refusal(&s, &job);
    assert_eq!(code, "llm-unavailable");
    assert!(message.contains(why), "{message}");

    // Asked to stop it waits for no answer.
    let job = begun(&s);
    let r = answer(ask(s.at, &format!("DELETE {job}"), "", b"")).unwrap();
    assert_eq!(r.json()["stopping"], true);
    assert_eq!(refusal(&s, &job).0, "op-failed");

    // Without a model of its client, or of the project, there is none.
    let r = s.post("/tools/geology_read?wait=30", "", &args(&s, "en"));
    let (status, code, _) = r.no();
    assert_eq!((status, code.as_str()), (409, "llm-off"));
}

/// A page without text goes to a model that sees as a picture in the question itself.
#[test]
fn lent_model_that_sees_gets_the_picture() {
    let s = server();
    let body = args(&s, "scan");
    let to = "/tools/geology_read?wait=30&lends=m&take=1";
    let r = s.post(to, "", &body);
    assert_eq!(r.no().2, "pdf-pictures");
    let v = s.post(&format!("{to}&sees=1"), "", &body).json();
    let parts = v["asks"][0]["messages"][1]["content"]
        .as_array()
        .unwrap()
        .clone();
    let url = parts.iter().find_map(|p| p["image_url"]["url"].as_str());
    assert!(url.unwrap().starts_with("data:image/jpeg;base64,/9j/"));
    let job = v["job"].as_str().unwrap();
    answer(ask(s.at, &format!("DELETE /jobs/{job}"), "", b"")).unwrap();
}
