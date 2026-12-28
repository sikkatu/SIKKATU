// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page of the server and what else came with the package of Operit (PR 6.9): the page is
//! open, what it shows needs a key that calls nothing; it is told when the house changes and
//! leaves no trace in a project; the user chooses, deletes and has back a house there; an
//! operation is called by the name of its tool; the server ends when it is asked and not at
//! work.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::*;
use serde_json::{json, Value};
use sikkatu_api::{tools, Limits, Server, Settings, Token};
use sikkatu_ops::{dispatch, sha256_hex, Actor, Call, Channel, Env, Registry, Store};

/// The key of the page of `s`.
fn key(s: &Running) -> String {
    let v = s.get("/view/key").json();
    let key = v["key"].as_str().unwrap().to_string();
    assert!(key.len() == 32 && !TOKEN.contains(&key));
    key
}

/// Asks `line` with `key` where the token would be.
fn with(s: &Running, key: &str, line: &str, body: &[u8]) -> Got {
    let length = match line.starts_with("POST") {
        true => format!("Content-Length: {}|", body.len()),
        false => String::new(),
    };
    let given = match key {
        "" => String::new(),
        key => format!("Authorization: Bearer {key}|"),
    };
    let head = format!("{line} HTTP/1.1|Host: {}|{given}{length}|", s.at);
    answer(raw(s.at, &head, body)).unwrap()
}

/// The files of the page are anybody's and say nothing; they take what they need from this
/// server only, and run nothing that came with a text.
#[test]
fn view_page_is_open_and_empty() {
    let s = server();
    for (path, kind) in [
        ("/view", "text/html; charset=utf-8"),
        ("/view/app.js", "text/javascript; charset=utf-8"),
        ("/view/solid.js", "text/javascript; charset=utf-8"),
        ("/view/sheets.js", "text/javascript; charset=utf-8"),
        ("/view/packs.js", "text/javascript; charset=utf-8"),
        ("/view/app.css", "text/css; charset=utf-8"),
    ] {
        let r = with(&s, "", &format!("GET {path}"), b"");
        assert_eq!((r.status, r.headers["content-type"].as_str()), (200, kind));
        let from = &r.headers["content-security-policy"];
        assert!(from.starts_with("default-src 'none'; script-src 'self';"));
        assert!(!from.contains("unsafe") && !from.contains("http"));
        let text = String::from_utf8(r.body).unwrap();
        assert!(text.contains("SPDX-License-Identifier: AGPL-3.0-or-later"));
        assert!(!text.contains("house-a") && !text.contains(TOKEN));
    }
    for (tag, lang) in [("ru-RU", "ru"), ("zh-Hans-CN", "zh-CN"), ("de", "en")] {
        let r = with(&s, "", &format!("GET /view/texts?lang={tag}"), b"");
        assert_eq!(r.json()["lang"], lang);
    }
    let words = with(&s, "", "GET /view/texts", b"").json();
    // Every word the scripts ask for is there: an unknown one would be `undefined` in them.
    let mut asked = 0;
    for name in ["app.js", "solid.js", "sheets.js", "packs.js"] {
        let script = with(&s, "", &format!("GET /view/{name}"), b"").body;
        let script = String::from_utf8(script).unwrap();
        for part in script.split("words.").skip(1) {
            let of = |c: char| c.is_ascii_alphanumeric() || "_.".contains(c);
            let path: String = part.chars().take_while(|c| of(*c)).collect();
            // What stands after a text, a list or a name that is only known then is no word.
            let mut found = &words;
            for (i, one) in path.split('.').enumerate() {
                if i > 0 && !found.is_object() {
                    break;
                }
                let Some(next) = found.get(one) else {
                    panic!("words.{path} of {name}");
                };
                found = next;
            }
            asked += 1;
        }
    }
    assert!(asked > 80, "{asked}");
    let r = with(&s, "", "POST /view", b"");
    assert_eq!(r.no(), bad(405, "http-method"));
    let r = with(&s, "", "GET /view/app.js?x=1", b"");
    assert_eq!(r.no(), bad(400, "http-query"));
}

/// The key of the page opens what the page shows, a file for the conversation and the end of
/// a call; nothing that changes a house, and not the next key.
#[test]
fn view_key_only_shows() {
    let s = server();
    let key = key(&s);
    for line in [
        "GET /view/houses",
        "GET /view/house",
        "GET /view/house/house",
        "GET /view/picture/house/storey/lvl-1",
        "GET /view/picture/house/foundation",
        "GET /view/picture/house/plot",
        "GET /jobs",
    ] {
        assert_eq!(with(&s, &key, line, b"").status, 200, "{line}");
        assert_eq!(with(&s, TOKEN, line, b"").status, 200, "{line}");
        for no_key in ["", "0", &key[1..]] {
            let r = with(&s, no_key, line, b"");
            assert_eq!(r.no(), no(401, "unauthorized", ""), "{line}");
        }
    }
    let sent = with(&s, &key, "POST /blobs", b"0\nSECTION").json();
    assert_eq!(sent["blob"], sha256_hex(b"0\nSECTION").as_str());
    let r = with(&s, &key, "DELETE /jobs/j-1", b"");
    assert_eq!(r.no(), bad(404, "job-unknown"));
    let call = body("model.summary", json!({}));
    for line in [
        "POST /call",
        "POST /tools/model_summary",
        "GET /tools",
        "POST /mcp",
        "POST /stop",
        "GET /ops",
        "GET /projects",
        "GET /skills",
        "GET /view/key",
    ] {
        let r = with(&s, &key, line, call.as_bytes());
        assert_eq!(r.no(), no(401, "unauthorized", ""), "{line}");
    }
    assert_eq!(s.lines("house").len(), 0);
    // Another server has another key, and the log has none.
    let other = server();
    let r = with(&other, &key, "GET /view/house", b"");
    assert_eq!(r.status, 401);
    let log = s.log.lock().unwrap().join("\n");
    assert!(!log.contains(&key) && !log.contains(TOKEN), "{log}");
}

/// The page has the house whole, in the language of its project, and waits until something
/// else is to be shown. Looking leaves no line in the journal.
#[test]
fn view_shows_a_house_and_waits_for_changes() {
    let s = server();
    let now = s.get("/view/house").json();
    let (tag, house) = (now["tag"].as_str().unwrap(), &now["house"]);
    assert_eq!(
        (&house["name"], &house["lang"]),
        (&json!("house"), &json!("ru"))
    );
    assert_eq!(house["storeys"].as_array().unwrap().len(), 2);
    assert_eq!(house["foundation"], true);
    assert_eq!(house["jobs"], json!([]));
    assert_eq!(s.get("/view/house/house").json(), now);
    for storey in house["storeys"].as_array().unwrap() {
        let id = storey["id"].as_str().unwrap();
        let r = s.get(&format!("/view/picture/house/storey/{id}"));
        assert_eq!(r.headers["content-type"], "image/svg+xml; charset=utf-8");
        let svg = String::from_utf8(r.body).unwrap();
        let rooms = svg.split("</g>").next().unwrap();
        assert_eq!(rooms.matches("<path ").count(), storey["rooms"]);
    }
    for path in ["storey/lvl-9", "storey", "plan-000000000000/c1/lvl-1"] {
        let r = s.get(&format!("/view/picture/house/{path}"));
        assert_eq!(r.no(), bad(404, "http-path"), "{path}");
    }
    let r = s.get("/view/house/none");
    assert_eq!(r.no(), no(404, "project-not-found", ""));
    // Nothing new, at once and after a while.
    let same = json!({"tag": tag, "same": true});
    let wait = |more: &str| s.get(&format!("/view/house?since={tag}{more}")).json();
    assert_eq!(wait(""), same);
    let began = Instant::now();
    assert_eq!(wait("&wait=1"), same);
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert_eq!(s.lines("house").len(), 0);

    // A call at work, then what came of it; long before the page would ask again.
    let gate = s.dir.path().join("gate");
    let at = s.at;
    let path = format!("/view/house?since={tag}&wait=60");
    let page = thread::spawn(move || answer(ask(at, &format!("GET {path}"), "", b"")).unwrap());
    let title = json!({"text": "\u{434}\u{432}\u{430} \u{44d}\u{442}\u{430}\u{436}\u{430}"});
    let r = s.post("/call?async=1", "", body("brief.parse", title).as_bytes());
    assert_eq!(r.status, 202);
    let next = page.join().unwrap().json();
    assert_ne!(next["tag"], tag);
    // It is asked for a call and is told when that is over, too.
    until(|| {
        let now = s.get("/view/house").json();
        (now["house"]["jobs"] == json!([])).then_some(())
    });
    // The probe that works until its gate opens is none of the operations a page knows.
    let until_gate = json!({"until": gate});
    let r = s.post(
        "/call?async=1",
        "",
        body("probe.change", until_gate).as_bytes(),
    );
    assert_eq!(r.status, 202);
    until(|| {
        let at_work = |j: &Value| j["op"] == "probe.change" && j["state"] == "running";
        s.jobs().iter().any(at_work).then_some(())
    });
    assert_eq!(s.get("/view/house").json()["house"]["jobs"], json!([]));
    std::fs::write(gate, "").unwrap();
}

/// The rafters of a roof have their sheets before the release has them: a page shows them and
/// hands them out, those that the house has and no other file of a run.
#[test]
fn view_shows_the_sheets_of_a_roof() {
    let s = server();
    let key = key(&s);
    let page = |path: &str| with(&s, &key, &format!("GET {path}"), b"");
    let r = s.post("/call?wait=60", "", body("roof.run", json!({})).as_bytes());
    let run = r.json()["result"]["run"].as_str().unwrap().to_string();
    let house = page("/view/house/house").json()["house"].take();
    assert_eq!(house["roof"]["fresh"], true);
    let sheets = house["sheets"]["of"].as_array().unwrap();
    for sheet in sheets {
        let path = sheet["path"].as_str().unwrap();
        let r = page(&format!("/view/sheet/house/{path}"));
        assert_eq!(r.headers["content-type"], "image/svg+xml; charset=utf-8");
        assert_eq!(r.headers["content-security-policy"], "default-src 'none'");
        let svg = String::from_utf8(r.body).unwrap();
        assert!(svg.contains(&format!(">{}</text>", sheet["number"].as_str().unwrap())));
        let r = page(&format!("/files/house/{path}"));
        assert_eq!(r.headers["content-type"], "text/plain; charset=utf-8");
        assert!(r.body.starts_with(b"  0"), "{path}");
    }
    for path in ["project.json", "drawings/R-01_notes.dxf", ""] {
        let r = page(&format!("/view/sheet/house/{path}"));
        assert_eq!(r.no(), bad(404, "http-path"), "{path}");
    }
    let r = page(&format!("/files/house/runs/{run}/roof.json"));
    assert_eq!(r.no(), bad(403, "file-not-served"));
    // Paper comes from the core of SikkatuCAD, which is not in this program.
    let r = page("/files/house/print/drawings.pdf");
    assert_eq!(r.no(), bad(404, "http-path"));
}

/// While a change is at work, the page says which and for how long.
#[test]
fn view_shows_a_call_at_work() {
    let s = server();
    // The lock of the project is held here, so the call waits and is at work.
    let lock = std::fs::File::open(s.projects().join("house/.lock"));
    let lock = lock
        .or_else(|_| std::fs::File::create(s.projects().join("house/.lock")))
        .unwrap();
    lock.lock().unwrap();
    let r = s.post(
        "/call?async=1",
        "",
        body("loads.build", json!({})).as_bytes(),
    );
    let job = r.json()["job"].clone();
    let seen = until(|| {
        let now = s.get("/view/house/house").json();
        now["house"]["jobs"].get(0).cloned()
    });
    assert_eq!((&seen["job"], &seen["op"]), (&job, &json!("loads.build")));
    assert_eq!(
        seen["what"],
        "\u{41d}\u{430}\u{433}\u{440}\u{443}\u{437}\u{43a}\u{438}"
    );
    assert_eq!(seen["stopping"], false);
    assert!(seen["since"].as_str().unwrap().ends_with('Z'));
    lock.unlock().unwrap();
    until(|| {
        let now = s.get("/view/house/house").json();
        (now["house"]["jobs"] == json!([])).then_some(())
    });
}

/// A house that does not come out of its brief: the page has the changes that were checked, to
/// be chosen by a touch, until something else is done (PR 6.10).
#[test]
fn view_has_the_ways_out_of_a_refused_plan() {
    let s = server();
    let call = |op: &str, args: Value| {
        let v = json!({"op": op, "args": args, "project": "narrow", "reason": "a test"});
        s.post("/call?wait=60", "", v.to_string().as_bytes())
    };
    let done = |op: &str, args: Value| {
        let r = call(op, args);
        assert_eq!(r.status, 200, "{op}: {}", r.json());
        r.json()["result"].take()
    };
    let house = || s.get("/view/house/narrow").json()["house"].take();
    done("project.new", json!({"title": "narrow"}));
    let text = "A one-storey house of 110 m2 with two bedrooms, a living room and a kitchen on \
                a plot of 9 by 24 metres, the road on the south side.";
    done("brief.parse", json!({"text": text}));
    let summary = done("brief.summary", json!({}));
    let yes = json!({"summary_hash": summary["summary_hash"], "owner_reply": "yes"});
    done("brief.confirm", yes);
    assert_eq!(house()["ways"], Value::Null);
    let r = call("plan.generate", json!({})).json();
    assert_eq!(r["error"]["code"], "op-failed", "{r}");
    let told = r["error"]["message"].as_str().unwrap();
    let ways = house()["ways"].take();
    let ways = ways.as_array().unwrap();
    assert!(!ways.is_empty());
    for way in ways {
        assert!(told.contains(way.as_str().unwrap()), "{way}: {told}");
    }
    // Other words have come since: they are no answer to it any more.
    done("brief.parse", json!({"text": "Three bedrooms."}));
    assert_eq!(house()["ways"], Value::Null);
}

/// A page that was not told which house to show follows the conversation.
#[test]
fn view_follows_the_last_call() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("projects")).unwrap();
    let (at, log) = begin(dir.path(), Limits::default());
    let s = Running { dir, at, log };
    assert_eq!(
        s.get("/view/house").json(),
        json!({"tag": "none", "house": null})
    );
    let v = s.get("/view/house?since=none&wait=1").json();
    assert_eq!(v, json!({"tag": "none", "same": true}));
    let page = thread::spawn(move || {
        answer(ask(at, "GET /view/house?since=none&wait=60", "", b"")).unwrap()
    });
    Store::create(&s.projects().join("one"), &house_a()).unwrap();
    let r = s.post("/tools/project_status", "", br#"{"project": "one"}"#);
    assert_eq!(r.status, 200);
    assert_eq!(page.join().unwrap().json()["house"]["name"], "one");
    Store::create(&s.projects().join("two"), &house_a()).unwrap();
    for name in ["two", "one", "two"] {
        thread::sleep(Duration::from_millis(20));
        let body = json!({"project": name}).to_string();
        let r = s.post("/tools/project_status", "", body.as_bytes());
        assert_eq!(r.status, 200);
        assert_eq!(s.get("/view/house").json()["house"]["name"], name);
        assert_eq!(s.get("/view/house/one").json()["house"]["name"], "one");
    }
}

/// The user looks at another house than the one that was called last, deletes one and has it
/// back, with the key of the page alone; nobody is told of it but the log.
#[test]
fn view_chooses_deletes_and_brings_back_a_house() {
    let s = server();
    for name in ["two", "three"] {
        thread::sleep(Duration::from_millis(20));
        Store::create(&s.projects().join(name), &house_a()).unwrap();
    }
    let key = key(&s);
    let page = |line: &str| with(&s, &key, line, b"");
    let done = |line: &str| {
        let r = page(line);
        assert_eq!(r.status, 200, "{line}");
        r.json()
    };
    let now = || done("GET /view/house")["house"].take();
    assert_eq!(
        (&now()["name"], &now()["alone"]),
        (&json!("three"), &json!(false))
    );
    // One that waits is told of the choice at once.
    let tag = done("GET /view/house")["tag"].as_str().unwrap().to_string();
    let (at, line) = (s.at, format!("GET /view/house?since={tag}&wait=60"));
    let waits = thread::spawn(move || answer(ask(at, &line, "", b"")).unwrap());
    assert_eq!(done("POST /view/house/house"), json!({"name": "house"}));
    assert_eq!(waits.join().unwrap().json()["house"]["name"], "house");
    // Until another one is called.
    thread::sleep(Duration::from_millis(20));
    let r = s.post("/tools/project_status", "", br#"{"project": "two"}"#);
    assert_eq!(r.status, 200);
    assert_eq!(now()["name"], "two");

    // What is deleted is no project any more, neither here nor for an agent.
    done("POST /view/house/house");
    done("DELETE /view/house/house");
    assert_eq!(now()["name"], "two");
    let r = page("GET /view/house/house");
    assert_eq!(r.no(), no(404, "project-not-found", ""));
    let names = |v: &Value| -> Vec<String> {
        let all = v["result"]["projects"].as_array().unwrap().iter();
        all.map(|p| p["name"].as_str().unwrap().to_string())
            .collect()
    };
    let all = done("GET /view/houses");
    assert_eq!(names(&all), ["three", "two"]);
    let title = &house_a().meta.title;
    assert_eq!(all["deleted"], json!({"name": "house", "title": title}));
    assert_eq!(names(&s.get("/projects").json()), ["three", "two"]);
    assert_eq!(s.get("/projects").json().get("deleted"), None);
    // It comes back and is looked at; another has its name by now.
    Store::create(&s.projects().join("house"), &house_a()).unwrap();
    assert_eq!(done("POST /view/deleted/house"), json!({"name": "house-2"}));
    assert_eq!(now()["name"], "house-2");
    assert_eq!(done("GET /view/houses")["deleted"], Value::Null);
    let r = page("POST /view/deleted/house");
    assert_eq!(r.no(), no(404, "project-not-found", ""));
    for name in ["house", "house-2", "three"] {
        done(&format!("DELETE /view/house/{name}"));
    }
    assert_eq!(
        (&now()["name"], &now()["alone"]),
        (&json!("two"), &json!(true))
    );
    done("DELETE /view/house/two");
    assert_eq!(now(), Value::Null);

    // Nobody but the page, not even who has the token: that is the agent. No other way, and a
    // line in the log for what was done.
    for line in [
        "DELETE /view/house/two",
        "POST /view/house/two",
        "POST /view/deleted/two",
    ] {
        for other in ["", TOKEN] {
            let r = with(&s, other, line, b"");
            assert_eq!(r.no(), no(401, "unauthorized", ""), "{line}");
        }
    }
    let r = page("PUT /view/house/two");
    assert_eq!(r.no(), bad(405, "http-method"));
    assert_eq!(r.headers["allow"], "GET, POST, DELETE");
    for line in ["DELETE /view/house", "DELETE /view/deleted/two"] {
        assert_eq!(page(line).no(), bad(405, "http-method"), "{line}");
    }
    s.logged(" DELETE /view/house/two - two 200 ");
}

/// What a document of a maker says is settled at the page and by nobody else: the page of the
/// document is beside its values, the user chooses one of two readings, writes another or says
/// that there is none, takes out what is no thing at all, and confirms what he has seen.
#[test]
fn view_packs_are_settled_by_the_user_alone() {
    let s = server();
    let house = s.projects().join("house");
    let own = repo().join("tests/vendor/vi03");
    std::fs::create_dir_all(house.join("inputs")).unwrap();
    std::fs::copy(own.join("doc.pdf"), house.join("inputs/doc.pdf")).unwrap();
    let mut read = Call::new("vendor.ingest");
    read.args = json!({"file": "inputs/doc.pdf", "kind": "copper"});
    read.project = Some(house.display().to_string());
    read.llm = Some(format!(
        "replay:{}",
        own.join("ingest.replay.json").display()
    ));
    let r = dispatch(&read, &Env::new(Actor::Agent, Channel::Cli));
    let name = r
        .result
        .as_ref()
        .unwrap_or_else(|| panic!("{}", r.to_json()))["pack"]
        .as_str();
    let name = name.unwrap().to_string();
    let key = key(&s);

    // The house says that it waits.
    let of_house = || with(&s, &key, "GET /view/house", b"").json()["house"]["packs"][0].take();
    let now = of_house();
    assert_eq!(
        (&now["pack"], &now["open"]),
        (&json!(name), &json!(3)),
        "{now}"
    );
    let at = format!("/view/pack/house/{name}");
    let show = || with(&s, &key, &format!("GET {at}"), b"").json();
    let pack = show();
    assert_eq!(pack["status"], "draft");
    let todo = pack["todo"].as_array().unwrap();
    let path = |n: usize| todo[n]["path"].as_str().unwrap();
    assert_eq!((todo.len(), path(0)), (3, "tubes/15,1,R250/bar"));
    assert_eq!(todo[0]["of"], "tubes/15,1,R250");

    // The page of the document is a picture and marks, and nothing of it runs or is fetched.
    let leaf = with(&s, &key, &format!("GET /view/page/house/{name}/d1/1"), b"");
    assert_eq!(leaf.headers["content-type"], "image/svg+xml; charset=utf-8");
    assert_eq!(
        leaf.headers["content-security-policy"],
        "default-src 'none'; img-src data:"
    );
    let svg = String::from_utf8(leaf.body).unwrap();
    for n in 0..2 {
        assert!(svg.contains(&format!("data-id=\"{}#{n}\"", path(0))), "{n}");
    }
    for line in [
        format!("GET /view/pack/house/{name}x"),
        format!("GET /view/page/house/{name}/d1/2"),
        format!("GET /view/page/house/{name}/d1/x"),
        format!("GET /view/page/house/{name}/d2/1"),
        format!("GET /view/page/house/{name}/d1"),
    ] {
        assert_eq!(
            with(&s, &key, &line, b"").no(),
            bad(404, "http-path"),
            "{line}"
        );
    }

    let post = format!("POST {at}");
    let say = |v: Value| with(&s, &key, &post, v.to_string().as_bytes());
    // Who has the token is the agent: it looks, and settles nothing.
    let first = json!({"path": path(0), "value": 58, "reason": "page 1"});
    assert_eq!(with(&s, TOKEN, &format!("GET {at}"), b"").json(), pack);
    for other in ["", TOKEN] {
        let r = with(&s, other, &post, first.to_string().as_bytes());
        assert_eq!(r.no(), no(401, "unauthorized", ""));
    }
    // Nothing is settled without saying where it is from, or confirmed while something waits.
    let r = say(json!({"path": path(0), "value": 58}));
    assert_eq!(r.no(), no(422, "bad-args", "arg-missing"));
    let r = say(json!({"confirm": pack["sha256"]}));
    assert_eq!(r.no(), no(422, "op-failed", "vendor-unsettled"));
    for odd in [
        json!({}),
        json!({"path": path(0)}),
        json!({"path": path(0), "value": 1, "text": "1"}),
        json!({"confirm": pack["sha256"], "path": path(0)}),
        json!({"confirm": "x"}),
        json!({"op": "vendor.set"}),
    ] {
        assert_eq!(say(odd.clone()).no(), bad(400, "call-not-json"), "{odd}");
    }
    assert_eq!(
        with(&s, &key, &post, b"value=58").no(),
        bad(400, "call-not-json")
    );
    // What is no pressure is told in words, and nothing changes.
    let r = say(json!({"path": path(0), "text": "\u{43c}\u{43d}\u{43e}\u{433}\u{43e}"})).json();
    let told = r["told"].as_str().unwrap();
    assert!(
        told.contains("\u{43c}\u{43d}\u{43e}\u{433}\u{43e}") && !told.contains('{'),
        "{told}"
    );
    assert_eq!(show(), pack);

    // One of the two, another one with its reason, none.
    let left = |v: &Value| v["todo"].as_array().unwrap().len();
    assert_eq!(left(&say(first).json()), 2);
    let own = json!({"path": path(1), "text": "37,5", "reason": "the label"});
    assert_eq!(left(&say(own).json()), 1);
    // Of what is no thing at all nothing is asked any more.
    let whole = todo[2]["of"].as_str().unwrap();
    let records = |v: &Value| v["parts"][0]["records"].as_array().unwrap().len();
    let one = say(json!({"path": whole, "none": true, "reason": "page 1"})).json();
    assert_eq!((left(&one), records(&one)), (0, 2));
    assert_eq!(of_house()["open"], json!(0));
    let now = say(json!({"path": path(1), "none": true, "reason": "page 1"})).json();
    let again = say(json!({"path": whole, "none": true, "reason": "page 1"}));
    assert_eq!(again.no(), no(422, "bad-args", "vendor-path"));
    let of = |name: &str| {
        let all = now["parts"][0]["records"].as_array().unwrap().iter();
        let one = all.clone().find(|r| r["record"] == name)?;
        let values = one["values"].as_array().unwrap().iter();
        let bar = values.clone().find(|v| v["field"] == "bar");
        let text = bar.map(|v| v["text"].as_str().unwrap().split(' ').next().unwrap());
        text.map(str::to_string)
    };
    let each = ["15,1,R250", "22,1,R250", "28,1.5,R250"].map(of);
    assert_eq!(each, [Some("58".to_string()), None, None]);
    // What he confirms is what he has seen, not what it was before.
    let r = say(json!({"confirm": pack["sha256"]}));
    assert_eq!(r.status, 422, "{}", r.json());
    let done = say(json!({"confirm": now["sha256"]})).json();
    assert_eq!(
        (&done["status"], &of_house()["status"]),
        (&json!("confirmed"), &json!("confirmed"))
    );
    // The journal says that it was the user.
    let mut lines = s.lines("house");
    lines.retain(|l| l.op != "vendor.ingest");
    assert!(lines.iter().all(|l| l.actor == Actor::User));
    lines.retain(|l| l.result == "ok");
    let ops: Vec<&str> = lines.iter().map(|l| &l.op[..]).collect();
    assert_eq!(ops, [&["vendor.set"; 4][..], &["vendor.confirm"]].concat());

    let r = with(&s, &key, &format!("DELETE {at}"), b"");
    assert_eq!(r.no(), bad(405, "http-method"));
    assert_eq!(r.headers["allow"], "GET, POST");
}

/// A house a call is at work in stays.
#[test]
fn view_deletes_no_house_at_work() {
    let s = server();
    let gate = s.dir.path().join("gate");
    let wait = json!({"until": gate});
    let r = s.post("/call?async=1", "", body("probe.change", wait).as_bytes());
    assert_eq!(r.status, 202);
    let key = key(&s);
    let delete = || with(&s, &key, "DELETE /view/house/house", b"");
    let began = Instant::now();
    assert_eq!(delete().no(), no(409, "project-busy", ""));
    assert!(began.elapsed() < Duration::from_secs(5));
    std::fs::write(gate, "").unwrap();
    until(|| (delete().status == 200).then_some(()));
    assert!(!s.projects().join("house").exists());
}

/// A tool is an operation: its arguments, the project and the reason stand in one object, and
/// are read as leniently as those of a client of MCP.
#[test]
fn tools_are_the_operations() {
    let s = server();
    let v = s.get("/tools").json();
    let all = v["tools"].as_array().unwrap();
    let names: Vec<&str> = all.iter().map(|t| t["name"].as_str().unwrap()).collect();
    let open = probes().ops().iter().filter(|o| o.agent);
    let known: Vec<String> = open.map(|o| o.name.replace('.', "_")).collect();
    assert_eq!(names, known);
    for t in all {
        assert_eq!(t["inputSchema"]["type"], "object");
        assert!(!t["description"].as_str().unwrap().is_empty());
    }
    let plain = s.call("model.list", json!({"kind": "wal", "limit": 2}));
    let sent = json!({"project": "house", "kind": "wal", "limit": "2"});
    let tool = s.post("/tools/model_list", "", sent.to_string().as_bytes());
    assert_eq!((plain.status, tool.status), (200, 200));
    assert_eq!(plain.json()["result"], tool.json()["result"]);
    let line = s.lines("house").pop().unwrap();
    let line = serde_json::to_value(line).unwrap();
    assert_eq!(
        (&line["actor"], &line["channel"]),
        (&json!("agent"), &json!("http"))
    );

    let post = |path: &str, more: &str, body: &str| s.post(path, more, body.as_bytes());
    let r = post("/tools/project_delete", "", "{}");
    assert_eq!(r.no(), no(404, "unknown-op", ""), "closed to the agent");
    assert_eq!(
        post("/tools/model.list", "", "{}").no(),
        no(404, "unknown-op", "")
    );
    assert_eq!(
        post("/tools/model_list", "", "[]").no(),
        bad(400, "call-not-json")
    );
    let r = post(
        "/tools/model_list",
        "",
        r#"{"project": "house", "kind": 5}"#,
    );
    assert_eq!((r.status, r.no().1), (422, "bad-args".to_string()));
    // One key is one call of one tool.
    let key = "Idempotency-Key: k-1|";
    let look = r#"{"project": "house", "words": "a"}"#;
    let one = post("/tools/probe_change", key, look).json();
    assert_eq!(post("/tools/probe_change", key, look).json(), one);
    let r = post("/tools/probe_look", key, look);
    assert_eq!(r.no(), bad(422, "request-key-reused"));
    let r = post("/tools/probe_look?async=1", "", look);
    assert_eq!(r.status, 202);

    // The mark of the tools goes with their names and arguments only.
    let mark = s.get("/health").json()["tools"].clone();
    assert_eq!(mark, tools::mark(probes()));
    assert_ne!(mark, tools::mark(Registry::standard()));
}

/// Asked to end, the server answers first; while a call is at work it does not.
#[test]
fn the_server_ends_when_it_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    Store::create(&dir.path().join("projects/house"), &house_a()).unwrap();
    let left = Arc::new(AtomicBool::new(false));
    let mut settings = Settings::new(dir.path().join("projects"));
    settings.registry = probes();
    let leaves = Arc::clone(&left);
    settings.leave = Box::new(move || leaves.store(true, Ordering::SeqCst));
    let token = Token::read(&token_file(dir.path(), TOKEN)).unwrap();
    let server = Server::bind("127.0.0.1:0", token, settings).unwrap();
    let at = server.url()["http://".len()..].parse().unwrap();
    thread::spawn(move || server.run());

    let gate = dir.path().join("gate");
    let post = |path: &str, body: &str| {
        answer(ask(at, &format!("POST {path}"), "", body.as_bytes())).unwrap()
    };
    let wait = json!({"project": "house", "until": gate}).to_string();
    assert_eq!(post("/tools/probe_look?async=1", &wait).status, 202);
    assert_eq!(post("/stop", "").no(), bad(409, "serve-busy"));
    assert!(!left.load(Ordering::SeqCst));
    std::fs::write(&gate, "").unwrap();
    let r = until(|| Some(post("/stop", "")).filter(|r| r.status == 200));
    assert_eq!(r.json(), json!({"ok": true}));
    until(|| left.load(Ordering::SeqCst).then_some(()));
    let r = answer(ask(at, "GET /stop", "", b"")).unwrap();
    assert_eq!(r.no(), bad(405, "http-method"));
}

/// Two runs of the server are told apart, so that a program knows when a call it lost its
/// answer to can only be found in the journal.
#[test]
fn health_tells_the_runs_apart() {
    let s = server();
    let run = |s: &Running| -> Value { s.get("/health").json()["run"].clone() };
    let one = run(&s);
    assert_eq!(run(&s), one);
    let r = s.post(
        "/call?async=1",
        "",
        body("model.summary", json!({})).as_bytes(),
    );
    let job = r.json()["job"].as_str().unwrap().to_string();
    assert!(job.starts_with(one.as_str().unwrap()), "{job} of {one}");
    let s = s.again();
    assert_ne!(run(&s), one);
}
