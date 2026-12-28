// SPDX-License-Identifier: AGPL-3.0-or-later
//! The climate of the plot and the cooling loads through `dispatch` (PR 8.4): what is asked for
//! step by step, what is refused and why, what the checks say of the loads and when they are out
//! of date. The numbers themselves are held against another program by `cargo xtask mep-check`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, sha256_hex, Project, Timestamp, Uuid};
use sikkatu_ops::{dispatch, staging, Actor, Call, Channel, Env, Reply, Store};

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
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000084").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-03-01T00:00:00Z").unwrap();
    dispatch(c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = sent(&call(op, args, project));
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The code of a refusal, its reason and what it says is missing.
fn refused(op: &str, args: Value, project: &Path) -> (String, String, Value) {
    let e = sent(&call(op, args, project)).error.expect("a refusal");
    assert!(!e.message.contains(['{', '}']), "{}", e.message);
    let reason = e.data["reason"].as_str().unwrap_or_default().to_string();
    let missing = e.data.get("missing").cloned().unwrap_or_default();
    // The checks have a finding of the same.
    let codes: Vec<&str> = e.issues.iter().map(|i| i.code.as_str()).collect();
    let want: &[&str] = if missing.is_null() {
        &[]
    } else {
        &["mep-input-missing"]
    };
    assert_eq!(codes, want);
    (e.code.as_str().to_string(), reason, missing)
}

const CLIMATE: &str = "inputs/local/climate.json";

/// The directory of projects with a house of `tests/mep/loads/` in it, and the house.
fn house(name: &str) -> (tempfile::TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("dom");
    fs::create_dir(&p).unwrap();
    let own = repo().join("tests/mep/loads");
    let text = fs::read_to_string(own.join(name).join("project.json")).unwrap();
    Store::create(&p, &from_json_str(&text).unwrap()).unwrap();
    for station in ["coast.ddy", "plain.ddy"] {
        fs::copy(own.join(station), p.join("inputs").join(station)).unwrap();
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

/// What the checks of a scope find of the services: each code with what goes with it.
fn found(p: &Path, scope: Value) -> Vec<(String, Value)> {
    let args = match scope {
        Value::Null => json!({}),
        s => json!({"scope": s}),
    };
    let r = ok("verify.all", args, p);
    let all = r["issues"].as_array().unwrap().iter();
    let of = all.filter(|i| i["code"].as_str().unwrap().starts_with("mep-"));
    let one = |i: &Value| {
        let words = format!("{} {}", i["message"], i["hint"]);
        assert!(!words.contains(['{', '}']), "{words}");
        (i["code"].as_str().unwrap().to_string(), i["data"].clone())
    };
    of.map(one).collect()
}

/// The only finding of all the checks that speaks of the services.
#[track_caller]
fn one(p: &Path) -> (String, Value) {
    let mut all = found(p, Value::Null);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

/// A list of stations in the form of the site.
fn stations(all: &[(&str, f64, f64)]) -> String {
    let one = |(name, lat, lon): &(&str, f64, f64)| {
        format!(
            "<Placemark><name>{name}</name><description>\
             https://climate.onebuilding.org/W/{name}.zip</description>\
             <Point><coordinates>{lon},{lat},3</coordinates></Point></Placemark>"
        )
    };
    format!("<kml>{}</kml>", all.iter().map(one).collect::<String>())
}

/// The program does not go to the internet: it says what to fetch, one step after another.
#[test]
fn the_climate_is_asked_for_step_by_step() {
    let (d, p) = house("ld02");
    let none = refused("mep.climate", json!({}), &p);
    assert_eq!(none.0, "op-failed");
    assert_eq!(none.1, "climate-no-plot");
    // The user has named a town.
    let at = json!([8.0, 98.3]);
    let v = ok("mep.climate", json!({"at": at}), &p);
    let of = |v: &Value| {
        let url = v["next"]["url"].as_str().unwrap().to_string();
        (v["next"]["as"].as_str().unwrap().to_string(), url)
    };
    let (way, asia) = of(&v);
    assert_eq!(way, "lists");
    assert!(asia.contains("/sources/Region2_Asia_"), "{asia}");
    assert_eq!(v["stations"], json!([]));

    // The nearest one of the first list is far: the next list is asked for. The lists wait beside
    // the project, or are files in it.
    let first = staging::put(d.path(), stations(&[("FAR", 9.8, 98.6)]).as_bytes()).unwrap();
    let v = ok("mep.climate", json!({"at": at, "lists": [first]}), &p);
    let (way, second) = of(&v);
    assert_eq!((way.as_str(), second == asia), ("lists", false));
    assert_eq!(v["stations"][0]["km"], 202.8);
    let near = stations(&[("NEAR", 8.1, 98.3), ("OTHER", 7.6, 98.9)]);
    fs::write(p.join("inputs/list.kml"), near).unwrap();
    let lists = json!([first, "inputs/list.kml"]);
    let v = ok("mep.climate", json!({"at": at, "lists": lists}), &p);
    let file = "https://climate.onebuilding.org/W/NEAR.zip".to_string();
    assert_eq!(of(&v), ("blob".to_string(), file));
    let named = v["stations"].as_array().unwrap().iter();
    let named: Vec<&str> = named.map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(named, ["NEAR", "OTHER", "FAR"]);
    assert!(!v["note"].as_str().unwrap().is_empty());
    // The stations of half the world are not kept with a house.
    assert!(!p.join("inputs/blobs").exists());

    // Its file: a dry run looks into it and leaves nothing, the call puts it in its place.
    let ddy = fs::read(p.join("inputs/coast.ddy")).unwrap();
    let blob = staging::put(d.path(), &ddy).unwrap();
    let given = json!({"at": at, "blob": blob, "file": "NEAR.ddy"});
    let mut dry = call("mep.climate", given.clone(), &p);
    dry.dry_run = true;
    let r = sent(&dry);
    assert_eq!(r.result.expect("a dry run")["station"], "Coast");
    assert!(!p.join(CLIMATE).exists());
    let v = ok("mep.climate", given, &p);
    let told = (&v["station"], &v["km"], &v["file"]);
    assert_eq!(told, (&json!("Coast"), &json!(11.1), &json!(CLIMATE)));
    assert_eq!(v["hottest"], json!({"month": 4, "t_max_c": 35.0}));
    assert_eq!(v["from"]["edition"], "NEAR.ddy");
    assert_eq!(v["from"]["sha256"], sha256_hex(&ddy).as_str());
    assert!(v.get("note").is_none(), "{v}");
    assert!(p.join("inputs/blobs").join(blob.as_str()).is_file());
    // Asked again, the answer names the one that is there.
    let v = ok("mep.climate", json!({"at": at}), &p);
    assert_eq!(v["now"]["station"], "Coast");
    // A station far away is told of.
    let v = ok(
        "mep.climate",
        json!({"at": [13.7, 100.5], "file": "inputs/coast.ddy"}),
        &p,
    );
    let note = v["note"].as_str().unwrap();
    assert!(note.contains("Coast") && !note.contains('{'), "{note}");
}

#[test]
fn a_file_that_is_no_climate_is_refused() {
    let (d, p) = house("ld02");
    let whole = fs::read_to_string(p.join("inputs/coast.ddy")).unwrap();
    let spoiled = [
        ("climate-not-one", "a page of the internet".to_string()),
        // A month without its days.
        (
            "climate-no-days",
            whole.replace(", 7, 21, SummerDesignDay", ", 6, 21, SummerDesignDay"),
        ),
        // Fahrenheit for Celsius.
        (
            "climate-bad-number",
            whole.replace("SummerDesignDay, 35,", "SummerDesignDay, 95,"),
        ),
    ];
    for (why, text) in spoiled {
        fs::write(p.join("inputs/other.ddy"), text).unwrap();
        let e = refused("mep.climate", json!({"file": "inputs/other.ddy"}), &p);
        assert_eq!((e.0.as_str(), e.1.as_str()), ("op-failed", why));
    }
    assert!(!p.join(CLIMATE).exists());
    // A list that is none, a place that is none, a file beyond the project.
    let page = staging::put(d.path(), b"<html>").unwrap();
    let e = refused(
        "mep.climate",
        json!({"at": [8.0, 98.3], "lists": [page]}),
        &p,
    );
    assert_eq!(e.1, "climate-no-list");
    for args in [
        json!({"at": [98.3, 8.0]}),
        json!({"lists": ["/etc/passwd"]}),
        json!({"lists": ["a", "b", "c", "d"]}),
        json!({"file": "inputs/../../x.ddy"}),
    ] {
        assert_eq!(
            refused("mep.climate", args.clone(), &p).0,
            "bad-args",
            "{args}"
        );
    }
}

/// The answer has the few numbers to say first, the text for the user and what to ask him; the
/// file has all of it. The project stays as it was.
#[test]
fn the_loads_are_told_and_the_house_stays() {
    let (_d, p) = house("ld04");
    ok("mep.climate", json!({"file": "inputs/plain.ddy"}), &p);
    let before = fs::read(p.join("project.json")).unwrap();
    let mut dry = call("mep.loads", json!({}), &p);
    dry.dry_run = true;
    let tried = sent(&dry).result.unwrap();
    assert!(!p.join("runs").exists());
    let v = ok("mep.loads", json!({}), &p);
    assert_eq!(v, tried);
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);

    let golden = repo().join("tests/mep/loads/ld04/loads.json");
    let file = fs::read(p.join(v["file"].as_str().unwrap())).unwrap();
    assert_eq!(file, fs::read(golden).unwrap());
    let whole: Value = serde_json::from_slice(&file).unwrap();
    assert_eq!(v["house"]["total_w"], whole["house"]["total_w"]);
    let room = &v["rooms"][0];
    let sum = |v: &Value| {
        v["parts_w"]
            .as_object()
            .unwrap()
            .values()
            .map(|w| w.as_i64().unwrap())
            .sum::<i64>()
    };
    let total = room["total_w"].as_i64().unwrap();
    // Only what is too small to be told is left out.
    assert!((sum(room) - total).abs() < 60, "{room}");
    assert_eq!(v["taken"], json!([]));
    assert!(v.get("usual").is_none() && v.get("preliminary").is_none());
    let told = v["told"].as_str().unwrap();
    assert!(told.contains("2,1") && !told.contains('{'), "{told}");

    // The run is among the others, and gives back a room or the whole.
    let run = v["run"].as_str().unwrap();
    let runs = ok("runs.list", json!({}), &p);
    assert_eq!(
        runs["runs"],
        json!([{"run": run, "kind": "cooling", "fresh": true}])
    );
    let one = ok("runs.get", json!({"run": run, "ids": ["spc-1"]}), &p);
    let room = |v: &Value| -> sikkatu_model::cooling::RoomLoad {
        serde_json::from_value(v.clone()).unwrap()
    };
    assert_eq!(one["rooms"].as_array().unwrap().len(), 1);
    assert_eq!(room(&one["rooms"][0]), room(&whole["rooms"][0]));
    assert_eq!(one["windows"].as_array().unwrap().len(), 1);
    let all = ok("runs.get", json!({"part": "cooling"}), &p);
    assert_eq!(all["by_month_w"], whole["by_month_w"]);
    assert!(all.get("rooms").is_none());
    let state = ok("project.status", json!({}), &p);
    assert_eq!(
        state["cooling"],
        json!({"run": run, "mode": "detailed", "fresh": true})
    );
}

/// What is not there is named by its path, and nothing is reckoned by eye.
#[test]
fn what_is_missing_is_named() {
    let (_d, p) = house("ld02");
    let e = refused("mep.loads", json!({}), &p);
    let want =
        |reason: &str, missing: Value| ("op-failed".to_string(), reason.to_string(), missing);
    assert_eq!(e, want("cooling-no-climate", json!([CLIMATE])));
    ok("mep.climate", json!({"file": "inputs/coast.ddy"}), &p);
    edited(&p, |m| m.site.north_angle_deg = None);
    let e = refused("mep.loads", json!({}), &p);
    assert_eq!(
        e,
        want("cooling-no-north", json!(["/site/north_angle_deg"]))
    );
    // The scope of the services says the same before anybody reckons.
    let gone = |p: &Path| found(p, json!("mep"));
    assert_eq!(
        gone(&p),
        [(
            "mep-input-missing".to_string(),
            json!({"missing": ["/site/north_angle_deg"]})
        )]
    );
    fs::remove_file(p.join(CLIMATE)).unwrap();
    assert_eq!(
        gone(&p)[0].1["missing"],
        json!([CLIMATE, "/site/north_angle_deg"])
    );
    // The rest of the house is not held up by that.
    assert_eq!(found(&p, Value::Null), []);

    let warm = json!({"cool_rooms": [{"room": "spc-1", "cool": false}], "quote": "no cooling"});
    ok("mep.set", warm, &p);
    let e = refused("mep.loads", json!({"mode": "specific"}), &p);
    assert_eq!(e, want("cooling-none-cooled", Value::Null));
    // Before there is a plan, and by the numbers of no window.
    let (_d, p) = house("ld02");
    edited(&p, |m| {
        let t = m
            .lib
            .opening_types
            .iter_mut()
            .find(|t| t.u_w_m2k.is_some())
            .unwrap();
        t.u_w_m2k.as_mut().unwrap().value.0 = 26.0;
    });
    ok("mep.climate", json!({"file": "inputs/coast.ddy"}), &p);
    assert_eq!(refused("mep.loads", json!({}), &p).1, "cooling-bad-window");
    edited(&p, |m| {
        m.arch.spaces.clear();
        m.arch.openings.clear();
        m.arch.walls.clear();
        m.arch.roofs.clear();
        m.mep = Default::default();
    });
    assert_eq!(refused("mep.loads", json!({}), &p).1, "cooling-no-rooms");
}

/// A guess by the square metre says that it is one, and so do the checks; nothing that is drawn of
/// the house waits for it.
#[test]
fn a_guess_is_told_as_a_guess() {
    let (_d, p) = house("ld03");
    edited(&p, |m| m.site.north_angle_deg = None);
    let v = ok("mep.loads", json!({"mode": "specific"}), &p);
    assert_eq!(
        (&v["mode"], &v["preliminary"]),
        (&json!("specific"), &json!(true))
    );
    // 100 W of 100 in a place with snow would be too much: 70 and 70.
    let m2: f64 = model(&p)
        .arch
        .spaces
        .iter()
        .filter(|s| s.kind.habitable())
        .map(|s| s.net_area_m2.0)
        .sum();
    let w = v["house"]["total_w"].as_f64().unwrap();
    assert!((w / m2 - 70.0).abs() < 0.1, "{w} W for {m2} m2");
    let (code, data) = one(&p);
    assert_eq!(code, "mep-loads-preliminary");
    assert_eq!(
        (&data["mode"], &data["stale"]),
        (&json!("specific"), &json!(false))
    );
    assert_eq!(data["rooms"], json!(["spc-1", "spc-3"]));
    let state = ok("project.status", json!({}), &p);
    let held = state["gates"]["closed"].as_array().unwrap().iter();
    let held: Vec<&Value> = held
        .filter(|g| g["op"] == "export.all")
        .flat_map(|g| g["codes"].as_array().unwrap())
        .collect();
    assert!(!held.contains(&&json!("mep-loads-preliminary")), "{held:?}");

    // One by the climate is worth more, and a guess made after it does not hide it.
    edited(&p, |m| {
        m.site.north_angle_deg = Some(sikkatu_model::Fact::new(
            sikkatu_model::Deg(300.0),
            sikkatu_model::Source::Assumption {
                reason: "test".into(),
            },
        ))
    });
    ok("mep.climate", json!({"file": "inputs/plain.ddy"}), &p);
    let by_climate = ok("mep.loads", json!({}), &p)["run"].clone();
    ok("mep.loads", json!({"mode": "specific"}), &p);
    assert_eq!(
        ok("project.status", json!({}), &p)["cooling"]["run"],
        by_climate
    );
    assert_eq!(found(&p, Value::Null), []);

    // A window that has moved makes them those of another house.
    edited(&p, |m| m.arch.openings[0].offset_mm.0 += 300);
    let (code, data) = one(&p);
    assert_eq!(
        (code.as_str(), &data["stale"]),
        ("mep-loads-preliminary", &json!(true))
    );
    assert_eq!(
        ok("project.status", json!({}), &p)["cooling"]["fresh"],
        false
    );
    // So does another climate, and then the guess is all that is of this house; the same climate
    // again brings them back.
    edited(&p, |m| m.arch.openings[0].offset_mm.0 -= 300);
    assert_eq!(found(&p, Value::Null), []);
    ok("mep.climate", json!({"file": "inputs/coast.ddy"}), &p);
    let left = one(&p).1;
    assert_eq!(
        (&left["mode"], &left["stale"]),
        (&json!("specific"), &json!(false))
    );
    ok("mep.climate", json!({"file": "inputs/plain.ddy"}), &p);
    assert_eq!(found(&p, Value::Null), []);
}

/// What nobody has said is taken as usual and named. Who agrees writes it down with what the
/// answer gives for that, and the loads stay as they were.
#[test]
fn what_is_usual_is_named_and_can_be_agreed_to() {
    let (_d, p) = house("ld02");
    edited(&p, |m| {
        m.mep = Default::default();
        for t in &mut m.lib.opening_types {
            (t.u_w_m2k, t.shgc) = (None, None);
        }
    });
    ok("mep.climate", json!({"file": "inputs/coast.ddy"}), &p);
    let v = ok("mep.loads", json!({}), &p);
    let taken = [
        "indoor",
        "glass",
        "roof_insulation",
        "roof_tone",
        "walls_tone",
    ];
    assert_eq!(v["taken"], json!(taken));
    let usual = json!({
        "indoor": {"t_c": 24.0, "rh_pct": 55.0},
        "shell": {"glass": "single", "roof_insulation_mm": 75.0, "roof": "medium", "walls": "medium"},
    });
    assert_eq!(v["usual"], usual);
    let (_, data) = found(&p, json!("mep")).remove(0);
    assert_eq!(
        (&data["taken"], &data["stale"]),
        (&json!(taken), &json!(false))
    );

    let mut said = usual;
    said["quote"] = json!("yes, all as usual");
    ok("mep.set", said, &p);
    let again = ok("mep.loads", json!({}), &p);
    assert_eq!(again["house"], v["house"]);
    assert_eq!(again["rooms"], v["rooms"]);
    assert_eq!(again["taken"], json!([]));
    assert!(again.get("usual").is_none());
    assert_eq!(found(&p, json!("mep")), []);

    // Two panes by the sheet of their maker: less sun, less warmth; the glass that was agreed to
    // gives way to them and comes back when it is said anew.
    let sheet = json!({"shell": {"window_u": 1.4, "window_shgc": 0.3}, "quote": "1.4 and 0.3"});
    ok("mep.set", sheet, &p);
    let better = ok("mep.loads", json!({}), &p);
    let sun = |v: &Value| v["rooms"][0]["parts_w"]["sun"].as_i64().unwrap();
    assert!(
        sun(&better) < sun(&v) / 2,
        "{} of {}",
        sun(&better),
        sun(&v)
    );
    let glass = json!({"shell": {"glass": "single"}, "quote": "one pane after all"});
    ok("mep.set", glass, &p);
    assert_eq!(ok("mep.loads", json!({}), &p)["house"], v["house"]);
}
