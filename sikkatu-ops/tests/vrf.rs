// SPDX-License-Identifier: AGPL-3.0-or-later
//! The choice of the air conditioners through `dispatch` (PR 8.5): what is worked out and written
//! down, what is refused and why, what goes stale and what is frozen. The numbers themselves are
//! held against another program by `cargo xtask mep-check --only vrf`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::mep::{EquipmentKind, UnitForm};
use sikkatu_model::{from_json_str, Project, Timestamp, Uuid};
use sikkatu_ops::screen::{self, Shown};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    c
}

fn sent(c: &Call) -> Reply {
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000085").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-03-01T00:00:00Z").unwrap();
    dispatch(c, &e)
}

#[track_caller]
fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = sent(&call(op, args, project));
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// A refusal: its code, its reason, and the codes of the findings with it.
struct No {
    code: String,
    reason: String,
    found: Vec<String>,
    data: Value,
}

/// What a call is refused for; the model stays the same to a byte.
#[track_caller]
fn refused(op: &str, args: Value, project: &Path) -> No {
    let file = || fs::read(project.join("project.json")).unwrap();
    let before = file();
    let r = sent(&call(op, args, project));
    assert_eq!(file(), before);
    let e = r.error.unwrap_or_else(|| panic!("{:?}", r.result));
    assert!(!e.message.contains(['{', '}']), "{}", e.message);
    for i in &e.issues {
        assert!(!i.message.contains(['{', '}']), "{}", i.message);
    }
    No {
        code: e.code.as_str().to_string(),
        reason: json!(e.data)["reason"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        found: e.issues.iter().map(|i| i.code.to_string()).collect(),
        data: json!(e.data),
    }
}

const PACKS: [&str; 6] = [
    "midea-v6r-vrf-outdoor",
    "midea-v6r-vrf-ms",
    "midea-v6r-vrf-design",
    "midea-mi2-t2-vrf-indoor",
    "midea-mi2-q4c-vrf-indoor",
    "midea-mi2-g-vrf-indoor",
];

/// A pack goes into the project, changed or not, and a person confirms it.
fn give(p: &Path, name: &str, change: impl Fn(&mut Value)) {
    let at = repo().join(format!("tests/vendor/midea/{name}.pack.json"));
    let mut v: Value = serde_json::from_str(&fs::read_to_string(at).unwrap()).unwrap();
    change(&mut v);
    fs::write(p.join("inputs/pack.json"), v.to_string()).unwrap();
    ok("vendor.import", json!({"file": "inputs/pack.json"}), p);
    ok("vendor.confirm", json!({"pack": name}), p);
}

/// House B with its climate; `packs` are those of the makers.
fn house(packs: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("dom");
    fs::create_dir(&p).unwrap();
    let text = repo().join("tests/fixtures/house-b/project.json");
    let model = from_json_str(&fs::read_to_string(text).unwrap()).unwrap();
    Store::create(&p, &model).unwrap();
    let station = repo().join("tests/mep/loads/coast.ddy");
    fs::copy(station, p.join("inputs/coast.ddy")).unwrap();
    ok("mep.climate", json!({"file": "inputs/coast.ddy"}), &p);
    for name in packs {
        give(&p, name, |_| {});
    }
    (d, p)
}

fn model(p: &Path) -> Project {
    from_json_str(&fs::read_to_string(p.join("project.json")).unwrap()).unwrap()
}

/// The same with a change made by hand.
fn edited(p: &Path, change: impl Fn(&mut Project)) {
    let mut m = model(p);
    change(&mut m);
    fs::write(p.join("project.json"), m.to_canonical_json().unwrap()).unwrap();
}

/// What the checks of the services find.
fn found(p: &Path) -> Vec<String> {
    let r = ok("verify.all", json!({"scope": "mep"}), p);
    let all = r["issues"].as_array().unwrap().iter();
    all.map(|i| i["code"].as_str().unwrap().to_string())
        .collect()
}

/// The whole way: the loads, the ways to cool the house, the one the user takes, what every
/// machine is and why, and another one in its place.
#[test]
fn a_house_gets_its_air_conditioners() {
    let (_d, p) = house(&PACKS);
    ok("mep.loads", json!({}), &p);
    let file = || fs::read(p.join("project.json")).unwrap();
    let before = file();
    let v = ok("vrf.select", json!({}), &p);
    assert_eq!(file(), before);
    let run = v["run"].as_str().unwrap().to_string();
    let kept = fs::read(p.join(v["file"].as_str().unwrap())).unwrap();
    let all = v["candidates"].as_array().unwrap();
    assert!((2..=3).contains(&all.len()));
    // Nobody has said what the glass is: the loads are preliminary, and it is told.
    assert_eq!(v["preliminary"], true);
    // The whole of it in words for the user, and short enough for a model to read all of it.
    let told = v["told"].as_str().unwrap();
    assert!(!told.contains(['{', '}']), "{told}");
    assert!(
        v.to_string().chars().count() < 6000,
        "{}",
        v.to_string().chars().count()
    );
    for (i, c) in all.iter().enumerate() {
        assert_eq!(c["id"], format!("c{}", i + 1));
        assert_eq!(c["places"], 3);
        assert!(told.contains(c["title"].as_str().unwrap()));
    }
    let whole = ok("runs.get", json!({"run": run}), &p);
    let rows = whole["candidates"].as_array().unwrap();
    for c in rows {
        assert_eq!(c["rooms"].as_array().unwrap().len(), 7);
        assert_eq!(c["scores"]["errors"], 0);
        // The smallest unit of the series is too strong for the bedrooms alone, and that is told
        // of every way.
        let night = c["notes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["what"] == "night")
            .unwrap();
        assert_eq!(night["warns"], true);
        let low = night["numbers"]["low"].as_f64().unwrap();
        assert!(night["numbers"]["need"].as_f64().unwrap() < low && (low - 7.17).abs() < 1e-9);
        for line in c["lines"]
            .as_array()
            .unwrap()
            .iter()
            .chain(c["told"].as_array().unwrap())
        {
            assert!(told.contains(line.as_str().unwrap()), "{line}");
        }
    }
    // Both looks are there to choose between.
    let looks: Vec<&str> = rows.iter().map(|c| c["look"].as_str().unwrap()).collect();
    assert!(
        looks.contains(&"hidden") && looks.contains(&"wall"),
        "{looks:?}"
    );
    // Where the project stands names them, for whoever takes the talk up again.
    let status = ok("project.status", json!({}), &p);
    assert_eq!(status["vrf"]["run"], run.as_str());
    assert_eq!(
        status["vrf"]["candidates"].as_array().unwrap().len(),
        all.len()
    );
    // The second time it is the same to a byte.
    let again = ok("vrf.select", json!({}), &p);
    assert_eq!(again["run"], run.as_str());
    assert_eq!(
        fs::read(p.join(again["file"].as_str().unwrap())).unwrap(),
        kept
    );
    let runs = ok("runs.list", json!({}), &p);
    let own = runs["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["run"] == run.as_str());
    assert_eq!(own.unwrap()["kind"], "vrf");
    assert_eq!(own.unwrap()["fresh"], true);
    let one = ok("runs.get", json!({"part": "vrf", "ids": ["c2"]}), &p);
    assert_eq!(one["candidates"].as_array().unwrap().len(), 1);

    // The screen has the same, and draws the house with the machines of a way before anybody has
    // taken it.
    let shown = screen::house(&p).unwrap()["vrf"].take();
    assert_eq!(shown["ways"]["run"], run.as_str());
    assert_eq!(
        shown["ways"]["candidates"].as_array().unwrap().len(),
        all.len()
    );
    assert_eq!(shown["has"], Value::Null);
    let machines = |shown: Shown| -> usize {
        let svg = screen::picture(&p, shown).unwrap().unwrap();
        let own = svg.split("<g class=\"machine\"").nth(1);
        // What is not hollow is the body of a machine.
        let of = |g: &str| {
            g.split("<path")
                .filter(|x| x.contains('Z') && !x.contains("hollow"))
                .count()
        };
        own.map_or(0, |g| of(g.split("</g>").next().unwrap()))
    };
    let way = |place: usize, level: &'static str| Shown::Cooled {
        run: &run,
        candidate: "c1",
        place,
        level,
    };
    let count = |rows: &Value, what: &str| rows[what].as_array().unwrap().len();
    let c1 = &rows[0]["systems"][0];
    let both = machines(way(1, "lvl-1")) + machines(way(1, "lvl-2"));
    assert_eq!(both, 1 + count(c1, "boxes") + count(c1, "units"));
    let picture = |place| screen::picture(&p, way(place, "lvl-1")).unwrap();
    assert!(picture(1).is_some() && picture(1) != picture(2));
    // No such place, no such way.
    assert_eq!(picture(9), None);
    assert_eq!(machines(Shown::Storey("lvl-1")), 0);
    assert_eq!(file(), before);

    let done = ok("vrf.apply", json!({"run": run, "candidate": "c1"}), &p);
    let m = model(&p);
    let both = machines(Shown::Storey("lvl-1")) + machines(Shown::Storey("lvl-2"));
    assert_eq!(both, m.mep.equipment.len());
    let has = screen::house(&p).unwrap()["vrf"]["has"].take();
    assert_eq!(has["fresh"], true);
    assert_eq!(count(&has, "lines"), 1);
    assert_eq!(count(&has, "rooms"), 7);
    assert_eq!(
        has["each"].as_object().unwrap().len(),
        m.mep.equipment.len()
    );
    let kind = |k: EquipmentKind| m.mep.equipment.iter().filter(|e| e.kind == k).count();
    assert_eq!(kind(EquipmentKind::Odu), count(&done, "outdoor"));
    assert_eq!(kind(EquipmentKind::Ms), count(&done, "boxes"));
    assert!(kind(EquipmentKind::Idu) >= 7);
    assert!(m.mep.by_loads.as_ref().unwrap().preliminary);
    // Chosen by loads that are not final: that alone holds the release back.
    assert_eq!(found(&p), ["mep-loads-preliminary"]);
    let e = refused("export.all", json!({}), &p);
    assert_eq!(e.code, "checks-blocked");
    assert!(
        e.found.contains(&"mep-loads-preliminary".to_string()),
        "{:?}",
        e.found
    );

    // What an indoor unit is and why, with the numbers it was chosen by; the same of the outdoor
    // one.
    for id in [&done["indoor"][0], &done["outdoor"][0]] {
        let told = ok("mep.explain", json!({"id": id}), &p);
        let text = told["lines"].to_string();
        let unit = m
            .mep
            .equipment
            .iter()
            .find(|e| e.id.as_str() == id)
            .unwrap();
        assert!(text.contains(unit.model.as_ref().unwrap()), "{text}");
        assert!(text.contains(unit.pack.as_ref().unwrap()), "{text}");
        let c = unit.chosen.as_ref().unwrap();
        let kw = sikkatu_model::lang::num(c.gives_w as f64 / 1000.0);
        assert!(text.contains(&kw), "{kw}: {text}");
    }

    // The user thinks better of it: the first machines go.
    let next = ok(
        "vrf.apply",
        json!({"run": run, "candidate": "c2", "place": 2}),
        &p,
    );
    assert!(next["removed"].as_u64().unwrap() > 9);
    let ids: Vec<String> = model(&p)
        .mep
        .equipment
        .iter()
        .map(|e| e.id.to_string())
        .collect();
    assert!(!ids.contains(&done["indoor"][0].as_str().unwrap().to_string()));

    // One of them is frozen: nothing takes its place.
    edited(&p, |m| m.mep.equipment[0].locked = true);
    let e = refused("vrf.apply", json!({"run": run, "candidate": "c1"}), &p);
    assert_eq!(e.code, "element-locked");
    assert_eq!(e.data["ids"].as_array().unwrap().len(), 1);
    let none = refused(
        "vrf.apply",
        json!({"run": run, "candidate": "c3", "place": 9}),
        &p,
    );
    assert_eq!(none.code, "bad-args");
}

/// With all that matters said the loads are final, and nothing holds the house back but what is
/// not designed yet.
#[test]
fn loads_that_are_final_make_a_choice_that_is() {
    let (_d, p) = house(&PACKS);
    ok(
        "walls.set",
        json!({"outer": {"of": "aac", "thickness_mm": 200}, "quote": "aerated concrete"}),
        &p,
    );
    let said = json!({
        "indoor": {"t_c": 25, "rh_pct": 55},
        "shell": {"glass": "double_solar", "roof_insulation_mm": 200, "roof": "light", "walls": "light"},
        "quote": "25 degrees, good glass, white walls and roof"
    });
    ok("mep.set", said, &p);
    ok("struct.derive", json!({}), &p);
    let loads = ok("mep.loads", json!({}), &p);
    let taken = loads["taken"].as_array().unwrap();
    // How many live there is in the brief of a house, and this one has none.
    assert!(taken.iter().all(|t| t == "people"), "{taken:?}");
    let v = ok("vrf.select", json!({"variants": 1, "systems": "one"}), &p);
    assert_eq!(v["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(v["candidates"][0]["split"], "one");
}

/// Whoever wants another unit in a room says so: the loads stay as they are, for they do not
/// depend on it.
#[test]
fn a_room_gets_the_unit_the_user_wants() {
    let (_d, p) = house(&PACKS);
    ok("mep.loads", json!({}), &p);
    let words = "a unit on the wall in the living room, please";
    let wall = json!({"room": "spc-1", "cool": true, "unit": "wall"});
    ok("mep.set", json!({"cool_rooms": [wall], "quote": words}), &p);
    // The kitchen is kept warmer, and its unit has not been spoken of.
    let v = ok("vrf.select", json!({}), &p);
    ok("vrf.apply", json!({"run": v["run"], "candidate": "c1"}), &p);
    let m = model(&p);
    let of = |room: &str| {
        let own = m.mep.equipment.iter();
        let own = own.filter(|e| e.room.as_ref().is_some_and(|r| r.as_str() == room));
        own.filter_map(|e| e.form).collect::<Vec<UnitForm>>()
    };
    assert_eq!(of("spc-1"), [UnitForm::Wall]);
    assert_ne!(of("spc-2"), [UnitForm::Wall]);
    // To say how cool it is to be keeps the unit, and makes the loads old.
    let cooler = json!({"room": "spc-1", "cool": true, "t_c": 22});
    ok(
        "mep.set",
        json!({"cool_rooms": [cooler], "quote": "22 there"}),
        &p,
    );
    let said = &model(&p).mep.inputs.cool_rooms[0];
    assert_eq!(said.unit.as_ref().unwrap().value, UnitForm::Wall);
    assert_eq!(
        refused("vrf.select", json!({}), &p).reason,
        "vrf-loads-stale"
    );
}

/// What is not there is named, one thing after another.
#[test]
fn what_a_choice_cannot_be_made_without_is_named() {
    let (_d, p) = house(&[]);
    assert_eq!(refused("vrf.select", json!({}), &p).reason, "vrf-no-loads");
    ok("mep.loads", json!({}), &p);
    let e = refused("vrf.select", json!({}), &p);
    assert_eq!(e.reason, "vrf-no-papers");
    assert_eq!(e.data["missing"], json!(["vrf-outdoor", "vrf-indoor"]));
    // Read, but nobody has looked at it.
    let at = repo().join("tests/vendor/midea/midea-v6r-vrf-outdoor.pack.json");
    fs::copy(at, p.join("inputs/pack.json")).unwrap();
    ok("vendor.import", json!({"file": "inputs/pack.json"}), &p);
    let e = refused("vrf.select", json!({}), &p);
    assert_eq!(e.reason, "vrf-papers-draft");
    assert_eq!(e.found, ["vendor-unconfirmed"]);
    ok("vendor.confirm", json!({"pack": PACKS[0]}), &p);
    give(&p, PACKS[3], |_| {});
    // Three pipes, and nothing to switch the rooms by.
    let e = refused("vrf.select", json!({}), &p);
    assert_eq!(e.data["missing"], json!(["vrf-ms"]));
    give(&p, PACKS[1], |_| {});
    // Without the paper of the pipes there is a choice, and it is told what is not known.
    let v = ok("vrf.select", json!({}), &p);
    let notes = v["candidates"][0]["notes"].to_string();
    assert!(!notes.is_empty());
    // A house without a frame does not say how high its ceilings may be.
    edited(&p, |m| m.structure = Default::default());
    ok("mep.loads", json!({}), &p);
    assert_eq!(refused("vrf.select", json!({}), &p).reason, "vrf-no-frame");
    assert_eq!(
        refused("vrf.select", json!({"variants": 4}), &p).code,
        "bad-args"
    );
}

/// No number of a maker, no machine: a field the choice cannot do without is not guessed.
#[test]
fn no_number_no_design() {
    let (_d, p) = house(&PACKS[..1]);
    for name in &PACKS[1..] {
        give(&p, name, |_| {});
    }
    ok("mep.loads", json!({}), &p);
    ok("vrf.select", json!({}), &p);
    // The pack loses how many units may hang on the outdoor one and how loud it is, by hand.
    let file = p.join("inputs/vendor").join(PACKS[0]).join("pack.json");
    let whole = fs::read_to_string(&file).unwrap();
    let spoil = |at: &str| {
        let mut v: Value = serde_json::from_str(&whole).unwrap();
        for r in v[at].as_array_mut().unwrap() {
            r.as_object_mut().unwrap().remove("indoor_index");
        }
        // As if a person had confirmed it so.
        fs::write(&file, v.to_string()).unwrap();
        let sha = sikkatu_vendor::pack::Pack::read(&v.to_string())
            .unwrap()
            .sha256();
        edited(&p, |m| {
            let own = m.mep.inputs.packs.iter_mut().find(|r| r.pack == PACKS[0]);
            own.unwrap().sha256 = sha.clone();
        });
    };
    spoil("combinations");
    let e = refused("vrf.select", json!({}), &p);
    assert_eq!(e.reason, "vrf-papers-lack");
    assert_eq!(e.found, ["vendor-incomplete"]);
    let missing = e.data["missing"].to_string();
    assert!(missing.contains("indoor_index"), "{missing}");
}

/// A manual as a model reads it: sets of two units stand among the units without what they weigh,
/// a unit has no size, and the room round a unit is only drawn. A house that needs none of them
/// gets the same machines in the same places as by papers that say everything, and is not told
/// that they lack something; of a manual the program does not know it is told what was taken.
#[test]
fn papers_as_they_are_read_are_enough() {
    let read = |v: &mut Value| {
        v.as_object_mut().unwrap().remove("space");
        let items = v["items"].as_array_mut().unwrap();
        items[5].as_object_mut().unwrap().remove("size_mm");
        for (model, hp) in [("MV6-R560WV2RN1", 20), ("MV6-R735WV2RN1", 26)] {
            let mut set = items[1].clone();
            (set["model"]["v"], set["hp"]["v"]) = (json!(model), json!(hp));
            set.as_object_mut().unwrap().remove("weight_kg");
            items.push(set);
        }
    };
    let chosen = |change: &dyn Fn(&mut Value)| {
        let (d, p) = house(&PACKS[1..]);
        give(&p, PACKS[0], change);
        ok("mep.loads", json!({}), &p);
        let v = ok("vrf.select", json!({}), &p);
        (d, p, v)
    };
    let (_a, _, whole) = chosen(&|_| {});
    let (_b, p, thin) = chosen(&read);
    assert_eq!(thin["told"], whole["told"]);
    let take = json!({"run": thin["run"], "candidate": "c1"});
    ok("vrf.apply", take, &p);
    assert_eq!(found(&p), ["mep-loads-preliminary"]);
    // Another series, which no list of documents has.
    let (_c, _, other) = chosen(&|v| {
        read(v);
        v["series"] = json!("V6R-X");
        v["sources"][0]["sha256"] = json!("0".repeat(64));
    });
    let told = other["told"].as_str().unwrap();
    assert_ne!(other["told"], whole["told"]);
    let texts = fs::read_to_string(repo().join("data/texts_ru.json")).unwrap();
    let texts: Value = serde_json::from_str(&texts).unwrap();
    let note = texts["vrf"]["notes"]["free_usual"].as_str().unwrap();
    let begins = note.split('{').next().unwrap();
    assert_eq!(told.matches(begins.trim()).count(), 1, "{told}");
}

/// The house, the words of the user or the loads have changed since: the choice is of another
/// house.
#[test]
fn a_choice_for_the_house_as_it_was_is_not_taken() {
    let (_d, p) = house(&PACKS);
    ok("mep.loads", json!({}), &p);
    let v = ok("vrf.select", json!({"variants": 1}), &p);
    let take = json!({"run": v["run"], "candidate": "c1"});
    let whole = fs::read(p.join("project.json")).unwrap();
    let warmer = json!({"indoor": {"t_c": 26}, "quote": "26 will do"});
    ok("mep.set", warmer, &p);
    let e = refused("vrf.apply", take.clone(), &p);
    assert_eq!((&e.code[..], &e.reason[..]), ("op-failed", "vrf-run-stale"));
    assert_eq!(e.found, ["stale-mep"]);
    assert_eq!(e.data["changed"], json!(["inputs", "loads"]));
    // A frame of another plan does not say what is over the ceilings of this one.
    fs::write(p.join("project.json"), &whole).unwrap();
    edited(&p, |m| m.levels[1].height_mm.0 += 100);
    assert_eq!(
        refused("vrf.apply", take.clone(), &p).code,
        "checks-blocked"
    );
    fs::write(p.join("project.json"), &whole).unwrap();
    // The climate alone: the house is the same, its loads are not.
    let station = repo().join("tests/mep/loads/plain.ddy");
    fs::copy(station, p.join("inputs/plain.ddy")).unwrap();
    ok("mep.climate", json!({"file": "inputs/plain.ddy"}), &p);
    let e = refused("vrf.apply", take.clone(), &p);
    assert_eq!(e.data["changed"], json!(["loads"]));
    ok("mep.climate", json!({"file": "inputs/coast.ddy"}), &p);
    ok("vrf.apply", take, &p);
    let e = refused(
        "vrf.apply",
        json!({"run": "mep-0123456789ab", "candidate": "c1"}),
        &p,
    );
    assert_eq!(e.reason, "vrf-run-missing");
    // Loads reckoned anew by another climate: the machines were chosen by others.
    ok("mep.climate", json!({"file": "inputs/plain.ddy"}), &p);
    ok("mep.loads", json!({}), &p);
    assert!(found(&p).contains(&"mep-loads-preliminary".to_string()));
}

/// A room no unit goes into is named with the reason for every kind of unit.
#[test]
fn a_room_without_a_unit_is_named() {
    let (_d, p) = house(&[PACKS[0], PACKS[1], PACKS[2], PACKS[4]]);
    // Cassettes alone, and slabs so thick that the rooms under them are too low for one.
    edited(&p, |m| {
        let slabs = m.structure.slabs.iter_mut();
        slabs.for_each(|s| s.thickness_mm.0 = 420);
    });
    ok("mep.loads", json!({}), &p);
    let v = sent(&call("vrf.select", json!({}), &p));
    let (issues, whole) = match v.result {
        Some(r) => (r["candidates"][0]["issues"].clone(), Some(r)),
        None => (json!(v.error.unwrap().issues), None),
    };
    let one = &issues[0];
    assert_eq!(one["code"], "vrf-no-indoor", "{issues}");
    let reasons = one["data"]["reasons"].as_array().unwrap();
    let of = |kind: &str| reasons.iter().find(|r| r["kind"] == kind).unwrap()["why"].clone();
    assert_eq!(of("duct_medium"), "no-papers");
    assert_eq!(of("cassette4_compact"), "low");
    // A way that leaves a room out is not written into the house.
    if let Some(r) = whole {
        let e = refused("vrf.apply", json!({"run": r["run"], "candidate": "c1"}), &p);
        assert_eq!(e.reason, "vrf-not-whole");
        assert!(e.found.contains(&"vrf-no-indoor".to_string()));
    }
}
