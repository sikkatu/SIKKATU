// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services through `dispatch` (PR 8.2): `mep.set` writes down what the user
//! says of them, `mep.explain` tells what an element is.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::mep::{basis, FixtureKind};
use sikkatu_model::{from_json_str, Project, Source, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000082").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-03-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = run(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The code of a refusal, its reason and the field it is about.
fn refused(op: &str, args: Value, project: &Path) -> [String; 3] {
    let e = run(op, args, project).error.expect("a refusal");
    let of = |key: &str| e.data[key].as_str().unwrap_or("").to_string();
    [e.code.as_str().to_string(), of("reason"), of("path")]
}

/// A sample of the repository as a project of its own.
fn project(from: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(repo().join(from)).unwrap();
    Store::create(dir.path(), &from_json_str(&text).unwrap()).unwrap();
    dir
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

const HOUSE: &str = "tests/fixtures/house-a/project.json";
const SERVED: &str = "tests/mep/ifc/project.json";

#[test]
fn mep_set_keeps_the_words_of_the_user() {
    let d = project(HOUSE);
    let p = d.path();
    assert!(model(p).mep.is_empty());
    let room = model(p).arch.spaces[0].id.clone();
    let words = "  the tank at 65, water from the north with 3 bar  ";
    let r = run(
        "mep.set",
        json!({
            "dhw": {"t_tank_c": 65},
            "water_inlet": {"side": "N", "pressure_kpa": 300},
            "fixtures": [{"room": room, "kinds": ["wc", "washbasin"]}],
            "quote": words,
        }),
        p,
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(serde_json::to_value(r.effect).unwrap(), "additive");
    let seq = r.seq.unwrap();
    // The answer has the values alone, all there are; nothing about them is unusual.
    assert_eq!(
        r.result.unwrap(),
        json!({"inputs": {
            "dhw": {"t_tank_c": 65.0},
            "fixtures": [{"room": room, "kinds": ["wc", "washbasin"]}],
            "water_inlet": {"side": "N", "pressure_kpa": 300.0},
        }})
    );
    let said = model(p).mep.inputs;
    let source = Source::User {
        op: seq.try_into().unwrap(),
        quote: words.trim().to_string(),
    };
    let inlet = said.water_inlet.unwrap();
    assert_eq!(inlet.pressure_kpa.unwrap().source, source);
    assert_eq!(inlet.side.unwrap().source, source);
    let kinds = &said.fixtures[0].kinds;
    assert_eq!(kinds.value, [FixtureKind::Wc, FixtureKind::Washbasin]);
    assert_eq!(kinds.source, source);

    // Said otherwise later: the new value with the new words; an unusual one is told.
    let a = ok(
        "mep.set",
        json!({"water_inlet": {"pressure_kpa": 700}, "quote": "no, 7 bar"}),
        p,
    );
    assert_eq!(
        a["inputs"]["water_inlet"],
        json!({"side": "N", "pressure_kpa": 700.0})
    );
    assert_eq!(a["unusual"].as_array().unwrap().len(), 1, "{a}");
    // Taking back what was said keeps a snapshot, as every step that removes does.
    let r = run(
        "mep.set",
        json!({"forget": ["water_inlet"], "quote": "not yet"}),
        p,
    );
    assert_eq!(serde_json::to_value(r.effect).unwrap(), "destructive");
    assert!(r.result.unwrap()["inputs"].get("water_inlet").is_none());
}

#[test]
fn mep_set_refuses_what_is_wrong() {
    let d = project(HOUSE);
    let p = d.path();
    // The first call finds a project nobody has worked on yet and gives it its journal.
    ok(
        "mep.set",
        json!({"install_t_c": 30, "quote": "30 degrees"}),
        p,
    );
    let before = fs::read(p.join("project.json")).unwrap();
    let bad = |args: Value, reason: &str, path: &str| {
        let got = refused("mep.set", args.clone(), p);
        assert_eq!(got, ["bad-args", reason, path], "{args}");
    };
    let tank = json!({"t_tank_c": 65});
    bad(json!({"dhw": tank}), "arg-missing", "/quote");
    bad(json!({"dhw": tank, "quote": "  "}), "arg-missing", "/quote");
    bad(
        json!({"heating": 20, "quote": "so"}),
        "arg-unknown",
        "/heating",
    );
    bad(
        json!({"dhw": {"tank": 65}, "quote": "so"}),
        "arg-unknown",
        "/dhw/tank",
    );
    bad(
        json!({"dhw": {"t_tank_c": "hot"}, "quote": "so"}),
        "arg-type",
        "/dhw/t_tank_c",
    );
    bad(json!({"quote": "so"}), "arg-missing", "/indoor");
    let bar = json!({"water_inlet": {"pressure_kpa": 3}, "quote": "3 bar"});
    bad(bar.clone(), "mep-impossible", "/water_inlet/pressure_kpa");
    // The words say what is wrong with the number: the unit is another one.
    let e = run("mep.set", bar, p).error.unwrap();
    assert!(
        e.message.contains("50") && e.message.contains("1600"),
        "{e:?}"
    );
    let room = json!({"cool_rooms": [{"room": "spc-999", "cool": true}], "quote": "so"});
    bad(room, "id-unknown", "/cool_rooms/0/room");
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
}

/// Before there is a plan the rooms are those of the brief.
#[test]
fn mep_set_works_before_there_is_a_plan() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    ok("project.new", json!({"title": "t"}), &p);
    let a = ok(
        "mep.set",
        json!({"indoor": {"t_c": 24}, "quote": "24 degrees"}),
        &p,
    );
    assert_eq!(a["inputs"], json!({"indoor": {"t_c": 24.0}}));
}

/// Services designed by other inputs are out of date from the moment the inputs change, and
/// no release is made of them.
#[test]
fn mep_set_makes_what_was_designed_stale() {
    let d = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(repo().join(SERVED)).unwrap();
    let mut p = from_json_str(&text).unwrap();
    p.mep.derived_from = Some(basis(&p).unwrap());
    Store::create(d.path(), &p).unwrap();
    // The same value in other words changes nothing they were designed by.
    let same = json!({"indoor": {"t_c": 25}, "quote": "25 it is"});
    let a = ok("mep.set", same, d.path());
    assert!(a.get("stale").is_none(), "{a}");
    let a = ok(
        "mep.set",
        json!({"indoor": {"t_c": 23}, "quote": "23 rather"}),
        d.path(),
    );
    assert_eq!(a["stale"], json!(["inputs"]));
    assert!(!a["note"].as_str().unwrap().is_empty());
    let status = ok("project.status", json!({}), d.path());
    assert_eq!(status["stale"], json!(["stale-mep"]));
    let e = run("export.all", json!({}), d.path()).error.unwrap();
    let codes: Vec<&str> = e.issues.iter().map(|i| i.code.as_str()).collect();
    assert!(codes.contains(&"stale-mep"), "{codes:?}");
}

#[test]
fn mep_explain_tells_what_an_element_is() {
    let d = project(SERVED);
    let p = d.path();
    let a = ok("mep.explain", json!({"id": "eqp-8"}), p);
    assert_eq!(a["id"], "eqp-8");
    let lines = a["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 7, "{a}");
    assert!(lines[0].as_str().unwrap().contains("P-15 (eqp-8)"), "{a}");
    for id in ["eqp-99", "wal-1", ""] {
        let got = refused("mep.explain", json!({"id": id}), p);
        assert_eq!(got, ["bad-args", "id-unknown", "/id"], "{id}");
    }
    assert_eq!(refused("mep.explain", json!({}), p)[1], "arg-missing");
    // The elements are found and counted as all the others are.
    let e = ok("model.get", json!({"id": "eqp-8"}), p);
    assert_eq!(e["pointer"], "/mep/equipment/7");
    assert_eq!(
        ok("model.list", json!({"kind": "seg", "limit": 3}), p)["total"],
        78
    );
    assert_eq!(ok("model.summary", json!({}), p)["counts"]["mop"], 25);
}
