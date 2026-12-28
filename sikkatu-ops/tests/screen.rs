// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a screen shows of a project (PR 6.9): along the way of b01 from an empty brief to a
//! plan that was taken and taken back, and of house-a once it is analysed and released. To
//! look leaves nothing behind, and what is shown is what the operations say.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Fact, Project, Real, Snow, Source, Timestamp, Uuid};
use sikkatu_ops::lang::{self, Lang};
use sikkatu_ops::screen::{house, picture, stamp, words, Shown};
use sikkatu_ops::{
    dispatch, Actor, Call, Channel, Effect, EffectRule, Env, Registry, Reply, Store, EXTERNAL_EDIT,
};

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn call(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("the reason".into());
    c.llm = Some("off".into());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000069").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

fn names<'a>(all: &'a Value, field: &str) -> Vec<&'a str> {
    let all = all.as_array().unwrap().iter();
    all.map(|v| v[field].as_str().unwrap()).collect()
}

/// The files of the project with their sizes and times.
fn files(root: &Path) -> BTreeSet<(PathBuf, u64, std::time::SystemTime)> {
    let mut out = BTreeSet::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let m = e.metadata().unwrap();
            if m.is_dir() {
                dirs.push(e.path());
            } else {
                out.insert((e.path(), m.len(), m.modified().unwrap()));
            }
        }
    }
    out
}

/// Every operation that changes something has its words in every language, and no other.
#[test]
fn screen_has_words_for_every_change() {
    let changes = |r: &EffectRule| !matches!(r, EffectRule::Fixed(Effect::Read));
    let ops = Registry::standard().ops().iter();
    let mut known: BTreeSet<&str> = ops.filter(|o| changes(&o.effect)).map(|o| o.name).collect();
    known.insert(EXTERNAL_EDIT);
    for l in Lang::ALL {
        let said = lang::with(l, || words()["ops"].as_object().unwrap());
        let said: BTreeSet<&str> = said.keys().map(String::as_str).collect();
        assert_eq!(said, known, "{l}");
    }
}

#[test]
fn screen_follows_a_brief_to_its_plan() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    ok("project.new", json!({"title": "b01"}), &p);
    let h = house(&p).unwrap();
    assert_eq!((&h["stage"], &h["title"]), (&json!("input"), &json!("b01")));
    assert_eq!(h["brief"]["questions"].as_array().unwrap().len(), 3);
    assert_eq!((&h["storeys"], &h["variants"]), (&json!([]), &Value::Null));
    assert_eq!((&h["analysis"], &h["files"]), (&Value::Null, &Value::Null));
    assert_eq!(h["changes"], json!([]));
    assert_eq!((&h["plot"], &h["things"]), (&Value::Null, &json!([])));
    assert_eq!(picture(&p, Shown::Plot).unwrap(), None);
    assert_eq!(h["brief"]["words"], Value::Null);

    let text = fs::read_to_string(tests_dir().join("briefs/b01.txt")).unwrap();
    let before = stamp(&p);
    ok("brief.parse", json!({"text": text.trim()}), &p);
    assert_ne!(stamp(&p), before);
    let s = ok("brief.summary", json!({}), &p);
    let h = house(&p).unwrap();
    assert_eq!(h["stage"], "summary");
    assert_eq!(names(&h["changes"], "op"), ["brief.parse"]);
    assert_eq!(h["brief"]["words"], text.trim());
    assert_eq!(
        (&h["brief"]["text"], &h["brief"]["confirmed"]),
        (&s["text"], &json!(false))
    );
    let yes = json!({"summary_hash": s["summary_hash"], "owner_reply": "yes"});
    ok("brief.confirm", yes, &p);

    let g = ok("plan.generate", json!({}), &p);
    let (seen, at) = (files(&p), stamp(&p));
    let h = house(&p).unwrap();
    assert_eq!(
        (&h["stage"], &h["brief"]["confirmed"]),
        (&json!("plan"), &json!(true))
    );
    // The first words of the user, whatever has been called since.
    assert_eq!(h["brief"]["words"], text.trim());
    let v = &h["variants"];
    assert_eq!((&v["run"], &v["sketch"]), (&g["run"], &json!(false)));
    let run = v["run"].as_str().unwrap();
    assert_eq!(names(&v["of"], "id"), names(&g["candidates"], "id"));
    assert_eq!(
        names(&v["of"], "explain"),
        names(&g["candidates"], "explain")
    );
    for c in v["of"].as_array().unwrap() {
        let candidate = c["id"].as_str().unwrap();
        for level in names(&c["storeys"], "id") {
            let shown = Shown::Variant {
                run,
                candidate,
                level,
            };
            assert!(picture(&p, shown).unwrap().unwrap().starts_with("<svg "));
        }
    }
    for odd in ["", "..", "plan-0", "solve-000000000000"] {
        let shown = Shown::Variant {
            run: odd,
            candidate: "c1",
            level: "lvl-1",
        };
        assert_eq!(picture(&p, shown).unwrap(), None, "{odd}");
    }
    // To look is no call: nothing was written, locked or journaled.
    assert_eq!((files(&p), stamp(&p)), (seen, at));

    let taken = v["of"][1].clone();
    ok("plan.apply", json!({"run": run, "candidate": "c2"}), &p);
    let h = house(&p).unwrap();
    assert_eq!((&h["stage"], &h["frame"]), (&json!("edit"), &json!(false)));
    assert_eq!(
        (&h["storeys"], &h["area_m2"]),
        (&taken["storeys"], &taken["area_m2"])
    );
    let last = &h["changes"][0];
    assert_eq!(
        (&last["op"], &last["why"]),
        (&json!("plan.apply"), &json!("the reason"))
    );
    assert_eq!(
        (&last["actor"], &last["back"]),
        (&json!("user"), &json!(true))
    );
    // The number of a change is what brings back the house before it.
    ok("project.restore", json!({"seq": last["seq"]}), &p);
    let h = house(&p).unwrap();
    assert_eq!((&h["stage"], &h["storeys"]), (&json!("plan"), &json!([])));
}

#[test]
fn screen_says_what_the_analysis_and_the_release_say() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let text = fs::read_to_string(tests_dir().join("fixtures/house-a/project.json")).unwrap();
    let model: Project = from_json_str(&text).unwrap();
    Store::create(p, &model).unwrap();
    let h = house(p).unwrap();
    assert_eq!(
        (&h["frame"], &h["foundation"]),
        (&json!(true), &json!(true))
    );
    let levels = names(&h["storeys"], "id");
    for level in &levels {
        assert!(picture(p, Shown::Storey(level)).unwrap().is_some());
    }
    assert_eq!(picture(p, Shown::Storey("lvl-9")).unwrap(), None);
    assert!(picture(p, Shown::Foundation).unwrap().is_some());

    // The plot, with the numbers `site.set` takes for its sides; and what the user brings in.
    let sides = h["plot"]["sides"].as_array().unwrap();
    assert_eq!((sides.len(), &h["plot"]["road"]), (4, &json!(0)));
    let plot = picture(p, Shown::Plot).unwrap().unwrap();
    for side in sides {
        assert!(plot.contains(&format!("data-id=\"edge-{}\"", side["edge"])));
    }
    ok("site.set", json!({"road_edge": 2, "quote": "the road"}), p);
    assert_eq!(house(p).unwrap()["plot"]["road"], 2);
    let tank = json!({"kind": "water_tank", "room": "spc-1", "litres": 500});
    let said = ok("loads.extra", json!({"add": [tank], "quote": "a tank"}), p);
    let h = house(p).unwrap();
    assert_eq!(h["things"], said["things"]);
    let ground = picture(p, Shown::Storey(levels[0])).unwrap().unwrap();
    assert!(ground.contains("data-id=\"thg-1\""));
    ok("struct.derive", json!({"country": "th"}), p);
    let text = fs::read_to_string(p.join("project.json")).unwrap();
    let model: Project = from_json_str(&text).unwrap();

    let loads = ok("loads.build", json!({}), p);
    ok("solve.run", json!({}), p);
    let m = ok("export.all", json!({}), p);
    let h = house(p).unwrap();
    assert_eq!(h["loads"]["house_t"], loads["house_t"]);
    assert_eq!(
        (&h["analysis"]["fresh"], &h["files"]["fresh"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(names(&h["files"]["of"], "path"), names(&m["files"], "path"));
    let file = fs::read_to_string(p.join("out/model.results.json")).unwrap();
    let file: Value = serde_json::from_str(&file).unwrap();
    let said = &h["analysis"]["said"];
    assert_eq!(names(said, "text"), names(&file["summary"], "text"));
    assert_eq!(h["analysis"]["notes"], file["notes"]);
    let piles = &h["analysis"]["piles"];
    assert_eq!(names(piles, "id").len(), model.structure.piles.len());
    // The sentence of a pile leads to it in the picture.
    let on = said
        .as_array()
        .unwrap()
        .iter()
        .find_map(|s| s["on"].as_str());
    let foundation = picture(p, Shown::Foundation).unwrap().unwrap();
    assert!(foundation.contains(&format!("data-id=\"{}\"", on.unwrap())));

    // The house has moved on: neither the numbers nor the files are its own any more.
    let kitchen = model
        .arch
        .spaces
        .iter()
        .find(|s| s.net_area_m2.0 > 15.0)
        .unwrap();
    let a = json!({"id": kitchen.id, "width_mm": 3200});
    let mut c = Call::new("arch.resize_room");
    (c.args, c.reason) = (a, Some("wider".into()));
    c.project = Some(p.display().to_string());
    if !dispatch(&c, &Env::new(Actor::User, Channel::Cli)).ok {
        ok("brief.lang", json!({"lang": "en"}), p);
    }
    let h = house(p).unwrap();
    assert_eq!(h["files"]["fresh"], false);
}

/// Of what the last call had no rafters the screen knows, as long as the house is the same one.
#[test]
fn a_roof_that_was_refused_is_told() {
    let text = fs::read_to_string(tests_dir().join("fixtures/house-a/project.json")).unwrap();
    let under = |kpa: f64| {
        let d = tempfile::tempdir().unwrap();
        let mut model: Project = from_json_str(&text).unwrap();
        let snow = Snow {
            ground_kpa: Real(kpa),
            region: None,
        };
        let (file, pointer) = ("inputs/snow.json".into(), "/ground_kpa".into());
        model.site.snow = Some(Fact::new(snow, Source::File { file, pointer }));
        Store::create(d.path(), &model).unwrap();
        d
    };
    let refused = |args: Value, p: &Path, why: &str| {
        let r = call("roof.run", args, p).to_json();
        assert!(r.contains(why), "{r}");
    };
    let roof = |p: &Path| house(p).unwrap()["roof"].clone();
    let none = |of: Value| json!({"fresh": false, "of": [], "refused": of});
    let d = under(12.0);
    let p = d.path();
    let timber = || json!({"material": "timber"});
    refused(timber(), p, "roof-too-weak");
    assert_eq!(roof(p), none(json!("timber")));
    // A call that is wrong in itself says nothing of the roof.
    refused(json!({"spacing_mm": 1}), p, "arg-invalid");
    assert_eq!(roof(p), none(json!("timber")));
    // The house is another one now.
    ok("site.set", json!({"road_edge": 2, "quote": "the road"}), p);
    assert_eq!(roof(p), none(Value::Null));
    refused(timber(), p, "roof-too-weak");
    ok("roof.run", json!({"material": "steel"}), p);
    let r = roof(p);
    assert_eq!((&r["fresh"], &r["refused"]), (&json!(true), &Value::Null));
    // Where nobody has said of what, the program was to choose.
    let d = under(60.0);
    refused(json!({}), d.path(), "roof-too-weak");
    assert_eq!(roof(d.path()), none(json!("auto")));
}

/// A project that does not read says so, and one that is not there is not there.
#[test]
fn screen_of_no_project() {
    let d = tempfile::tempdir().unwrap();
    let e = house(d.path()).unwrap_err();
    assert_eq!(e.code.as_str(), "project-not-found");
    fs::write(d.path().join("project.json"), "{").unwrap();
    let e = house(d.path()).unwrap_err();
    assert_eq!((e.code.as_str(), e.issues.len()), ("op-failed", 1));
}

/// How much cooling a house needs stands on the screen once it is reckoned (PR 8.4): the house and
/// every room in kilowatts, and the words for the user. When the house changes only that stands
/// there that it was of another one.
#[test]
fn screen_shows_how_much_cooling_a_house_needs() {
    let own = tests_dir().join("mep/loads");
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let text = fs::read_to_string(own.join("ld04/project.json")).unwrap();
    Store::create(p, &from_json_str(&text).unwrap()).unwrap();
    assert_eq!(house(p).unwrap()["cooling"], Value::Null);
    fs::copy(own.join("plain.ddy"), p.join("inputs/plain.ddy")).unwrap();
    ok("mep.climate", json!({"file": "inputs/plain.ddy"}), p);
    let told = ok("mep.loads", json!({}), p)["told"].clone();
    let c = house(p).unwrap()["cooling"].clone();
    assert_eq!((&c["fresh"], &c["kw"]), (&json!(true), &json!(2.1)));
    assert_eq!(c["rooms"], json!({"spc-1": 1.5, "spc-3": 0.9}));
    let lines: Vec<&str> = c["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    // The rooms have their numbers beside them, so the words do not say them again.
    let told: Vec<&str> = told.as_str().unwrap().lines().collect();
    assert_eq!(told.len(), lines.len() + 1);
    assert!(lines.iter().all(|l| told.contains(l)), "{lines:?}");
    let warm = json!({"indoor": {"t_c": 27}, "quote": "27 is enough"});
    ok("mep.set", warm, p);
    assert_eq!(house(p).unwrap()["cooling"]["fresh"], false);
}
