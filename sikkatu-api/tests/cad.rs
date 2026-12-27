// SPDX-License-Identifier: AGPL-3.0-or-later
//! The server and SikkatuCAD of the same device (PR 6.10), against a stand-in of it: the user
//! links it once, the token goes nowhere else, a house is shown when SikkatuCAD comes to the
//! screen, and the server keeps the two at one while somebody looks. And the house in three
//! dimensions on the page itself.

#[path = "../../sikkatu-verify/tests/common/cad.rs"]
mod cad;
mod common;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use cad::{Cad, READS};
use common::*;
use serde_json::{json, Value};
use sikkatu_api::{Limits, Server, Settings, Token};
use sikkatu_ops::exchange::write_link;
use sikkatu_ops::{solid, Store};

/// A server with house-a as the project `house`, and SikkatuCAD that nobody has linked yet.
struct Both {
    s: Running,
    cad: Cad,
    key: String,
}

impl Both {
    fn new() -> Both {
        let dir = tempfile::tempdir().unwrap();
        Store::create(&dir.path().join("projects/house"), &house_a()).unwrap();
        let mut settings = Settings::new(dir.path().join("projects"));
        settings.limits = Limits::default();
        settings.cad = Some(dir.path().join("home/cad.json"));
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = std::sync::Arc::clone(&log);
        settings.log = Box::new(move |line| kept.lock().unwrap().push(line.to_string()));
        let token = Token::read(&token_file(dir.path(), TOKEN)).unwrap();
        let server = Server::bind("127.0.0.1:0", token, settings).unwrap();
        let at = server.url()["http://".len()..].parse().unwrap();
        thread::spawn(move || server.run());
        let s = Running { dir, at, log };
        let key = s.get("/view/key").json()["key"]
            .as_str()
            .unwrap()
            .to_string();
        Both {
            s,
            cad: Cad::start(),
            key,
        }
    }

    fn file(&self) -> PathBuf {
        self.s.dir.path().join("home/cad.json")
    }

    fn link(&self) {
        write_link(&self.file(), self.cad.port, cad::TOKEN).unwrap();
    }

    /// What the page asks for with its key.
    fn page(&self, line: &str, body: &str) -> Got {
        let length = match line.starts_with("GET") {
            true => String::new(),
            false => format!("Content-Length: {}|", body.len()),
        };
        let given = format!("Authorization: Bearer {}|", self.key);
        let head = format!("{line} HTTP/1.1|Host: {}|{given}{length}|", self.s.at);
        answer(raw(self.s.at, &head, body.as_bytes())).unwrap()
    }

    fn put(&self, token: &str) -> Value {
        let body = json!({"token": token, "port": self.cad.port}).to_string();
        let r = self.page("PUT /cad", &body);
        assert_eq!(r.status, 200);
        r.json()
    }

    fn house(&self) -> Value {
        self.page("GET /view/house/house", "").json()["house"].take()
    }
}

/// The page links SikkatuCAD with what the user has copied there: the token is tried first, is
/// kept for its owner only, and is told to nobody.
#[test]
fn cad_api_is_linked_on_the_page() {
    let b = Both::new();
    assert_eq!(b.page("GET /cad", "").json(), json!({"linked": false}));
    assert_eq!(b.house()["linked"], false);
    let mut told = Vec::new();
    for wrong in ["another", READS] {
        let state = b.put(wrong);
        assert_eq!(state["linked"], false);
        told.push(state["told"].as_str().unwrap().to_string());
        assert!(!b.file().exists());
    }
    assert_ne!(told[0], told[1], "each says what is in the way");
    let whole = json!({"linked": true, "ok": true, "version": "1.5.0"});
    assert_eq!(b.put(&format!(" {}\n", cad::TOKEN)), whole);
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(b.file()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(b.page("GET /cad", "").json(), whole);
    assert_eq!(b.house()["linked"], true);
    b.cad.state().busy = usize::MAX;
    let state = b.page("GET /cad", "").json();
    assert_eq!(
        (&state["linked"], &state["ok"]),
        (&json!(true), &json!(false))
    );
    assert!(!state["told"].as_str().unwrap().is_empty());
    b.cad.state().busy = 0;
    assert_eq!(b.page("DELETE /cad", "").json(), json!({"linked": false}));
    assert!(!b.file().exists());

    for wrong in [
        "",
        "[]",
        r#"{"token": 5}"#,
        r#"{"token": "a", "host": "b"}"#,
    ] {
        let r = b.page("PUT /cad", wrong);
        assert_eq!(r.no(), bad(400, "call-not-json"), "{wrong}");
    }
    assert_eq!(
        b.page("POST /cad", "{}").status,
        401,
        "the page has no such way"
    );
    let r = answer(ask(b.s.at, "POST /cad", "", b"{}")).unwrap();
    assert_eq!(r.no(), bad(405, "http-method"));
    let log = b.s.log.lock().unwrap().join("\n");
    assert!(!log.contains(cad::TOKEN) && !log.contains(READS), "{log}");
}

/// SikkatuCAD opens nothing while it is out of sight: the server waits for it to come.
#[test]
fn cad_api_show_waits_for_the_screen() {
    let b = Both::new();
    let r = b.page("POST /cad/show/house", "{}").json();
    assert_eq!(r["skipped"], "no-cad-api");
    b.link();
    let r = b
        .page("POST /cad/show/house", r#"{"show": "house"}"#)
        .json();
    assert_eq!(r["shown"], false);
    assert!(!r["how"].as_str().unwrap().is_empty());

    let began = Instant::now();
    let r = thread::scope(|t| {
        let page = t.spawn(|| b.page("POST /cad/show/house?wait=50", r#"{"show": "house"}"#));
        thread::sleep(Duration::from_millis(700));
        b.cad.state().seen = true;
        page.join().unwrap().json()
    });
    assert_eq!(r["shown"], true, "{r}");
    assert_eq!(r["how"], Value::Null);
    assert!(began.elapsed() < Duration::from_secs(40));
    let shown = b.cad.state().shown.clone();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["file"], "house/model.ifc");

    // What the house does not have is refused in words, as the operation does.
    for not_there in [
        r#"{"show": "way"}"#,
        r#"{"show": "roof"}"#,
        r#"{"sheet": "R-03"}"#,
    ] {
        let r = b.page("POST /cad/show/house", not_there);
        assert_eq!(r.no().2, "publish-no-look", "{not_there}");
    }
    let r = b.page("POST /cad/show/house", r#"{"show": "rafters"}"#);
    assert_eq!(r.no(), bad(400, "call-not-json"));
    let r = b.page("POST /cad/show/none", "{}");
    assert_eq!(r.no(), no(404, "project-not-found", ""));
    // Whoever only looks leaves no line.
    assert_eq!(b.s.lines("house").len(), 0);
}

/// While it is linked and somebody looks at the house, what changes here goes there, and what
/// the user makes there comes here, by itself.
#[test]
fn cad_api_is_kept_at_one_with_the_house() {
    let b = Both::new();
    b.link();
    b.house();
    let model = |b: &Both| b.cad.state().files.get("house/model.ifc").cloned();
    let first = until(|| {
        let whole = b.cad.names().contains(&"house/folder.json".to_string());
        model(&b).filter(|_| whole)
    });
    assert_eq!(
        b.s.lines("house").len(),
        0,
        "sending is no change of the project"
    );
    let mut moved: Value = serde_json::from_str(&body(
        "arch.move_wall",
        json!({"id": "wal-2", "offset_mm": 100}),
    ))
    .unwrap();
    moved["reason"] = "a larger room".into();
    let r = b.s.post("/call", "", moved.to_string().as_bytes());
    assert_eq!(r.status, 200, "{}", r.json());
    until(|| model(&b).filter(|now| *now != first));

    let sketch = b"0\nSECTION\n".to_vec();
    b.cad
        .state()
        .files
        .insert("house/sketch.dxf".into(), sketch.clone());
    b.cad.note("house/model.ifc", "n-1", "Higher", &[]);
    let came = |h: &Value| h["unread"][0].is_object() && h["notes"][0].is_object();
    let house = until(|| Some(b.house()).filter(came));
    assert_eq!(house["unread"][0]["what"], "sketch");
    assert_eq!(house["notes"][0]["text"], "Higher");
    let here = b.s.projects().join("house/inputs/sketch.dxf");
    assert_eq!(fs::read(here).unwrap(), sketch);
    // The line of the call is written when it is done.
    let line = until(|| {
        let line = serde_json::to_value(b.s.lines("house").pop()?).unwrap();
        (line["op"] == "edits.fetch").then_some(line)
    });
    assert!(!line["reason"].as_str().unwrap().is_empty());
    // It came once, however often somebody looks.
    let lines = b.s.lines("house").len();
    b.house();
    thread::sleep(Duration::from_secs(4));
    assert_eq!(b.s.lines("house").len(), lines);
}

/// The program that carries the core of SikkatuCAD draws the house on the page and tells what
/// was touched; one without it says so to the page, and why to whoever asks all the same.
#[test]
fn view_solid_is_drawn_where_it_can_be() {
    let b = Both::new();
    assert_eq!(b.house()["solid"], solid::can());
    for wrong in ["look=rafters", "size=1,1", "eye=1", "variant=c1"] {
        let r = b.page(&format!("GET /view/solid/house?{wrong}"), "");
        assert_eq!(r.no(), bad(400, "http-query"), "{wrong}");
    }
    let r = b.page("GET /view/solid/none", "");
    assert_eq!(r.no(), no(404, "project-not-found", ""));
    let r = b.page("GET /view/solid/house?look=used", "");
    assert_eq!(r.no().2, "publish-no-look");
    let r = b.page("GET /view/solid/house?size=300,200", "");
    if !solid::can() {
        assert_eq!(r.no(), no(500, "internal", ""));
        assert!(r.json()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("cad-lib"));
        return;
    }
    assert_eq!(r.headers["content-type"], "image/png");
    assert!(r.body.starts_with(b"\x89PNG"));
    let camera: Value = serde_json::from_str(&r.headers["sikkatu-camera"]).unwrap();
    assert_eq!(camera["box"].as_array().unwrap().len(), 6);
    let three = |of: &Value| {
        let all = of.as_array().unwrap().iter().map(|n| n.to_string());
        all.collect::<Vec<_>>().join(",")
    };
    // From the same place, at its middle.
    let from = format!(
        "eye={}&target={}&fov={}&size=300,200",
        three(&camera["eye"]),
        three(&camera["target"]),
        camera["fov"]
    );
    let again = b.page(&format!("GET /view/solid/house?{from}"), "");
    assert_eq!(again.body, r.body);
    let r = b.page(&format!("GET /view/touch/house?{from}&at=150,100"), "");
    assert!(r.json()["id"].is_string(), "{}", r.json());
    assert_eq!(b.s.lines("house").len(), 0);

    // The rafters, once they are worked out: the page says itself what their colours mean.
    let r = b.page("GET /view/solid/house?look=roof", "");
    assert_eq!(r.no().2, "publish-no-look");
    let r =
        b.s.post("/call?wait=60", "", body("roof.run", json!({})).as_bytes());
    assert_eq!(r.status, 200, "{}", r.json());
    let r = b.page("GET /view/solid/house?look=roof&plain=1", "");
    assert!(r.body.starts_with(b"\x89PNG"));
    let camera: Value = serde_json::from_str(&r.headers["sikkatu-camera"]).unwrap();
    let steps = camera["legend"].as_array().unwrap();
    assert!(steps.len() > 2 && steps.iter().all(|s| s[0].is_string()));
    // Its sheets on paper are made for whoever asks.
    for name in ["drawings", "R-03"] {
        let r = b.page(&format!("GET /files/house/print/{name}.pdf"), "");
        assert_eq!(r.headers["content-type"], "application/pdf");
        assert!(r.body.starts_with(b"%PDF-"));
    }
    for name in ["R-99.pdf", "drawings"] {
        let r = b.page(&format!("GET /files/house/print/{name}"), "");
        assert_eq!(r.no(), bad(404, "http-path"), "{name}");
    }
}
