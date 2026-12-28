// SPDX-License-Identifier: AGPL-3.0-or-later
//! `roof.run` on a whole project (PR 5.7): the files of the run and its name, what the user has
//! said of the rafters, the check `rafters` in `verify.all`, a frame that has gone stale, its
//! sheets, schedule and members in the release, steel where timber is too weak, a ridge higher
//! than the user would have it, and roofs there is no frame for.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::rafters::RoofFrame;
use sikkatu_model::{
    from_json_str, sha256_hex, Fact, Mm, Project, Real, RoofKind, RoofWish, RoofWishKind, Snow,
    Source, Timestamp, Uuid,
};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn call(op: &str, args: Value, project: &Path, dry_run: bool) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    c.dry_run = dry_run;
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000917").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project, false);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The word for the reason of a refusal, or its code where it has none.
fn refused(args: Value, project: &Path) -> String {
    let r = call("roof.run", args, project, false);
    let v: Value = serde_json::from_str(&r.to_json()).unwrap();
    let e = &v["error"];
    let word = e["data"]["reason"].as_str().or(e["code"].as_str());
    word.unwrap_or_default().to_string()
}

/// `house-a`, two storeys under a shed, as a project of its own, changed before it is stored.
fn project(change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = tests_dir().join("fixtures/house-a/project.json");
    let mut p = from_json_str(&fs::read_to_string(path).unwrap()).unwrap();
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    dir
}

fn model(root: &Path) -> Project {
    from_json_str(&fs::read_to_string(root.join("project.json")).unwrap()).unwrap()
}

fn codes(issues: &Value) -> Vec<&str> {
    let all = issues.as_array().into_iter().flatten();
    all.filter_map(|i| i["code"].as_str()).collect()
}

#[test]
fn a_roof_gets_its_rafters() {
    let dir = project(|_| {});
    let root = dir.path();
    let before = model(root);
    let dry = call("roof.run", json!({}), root, true);
    assert!(dry.ok, "{}", dry.to_json());
    let runs = || ok("runs.list", json!({}), root)["runs"].clone();
    assert_eq!(runs(), json!([]), "a dry run leaves no run behind");

    // In Thailand of steel; the program says that nobody has said so.
    let a = ok("roof.run", json!({}), root);
    assert_eq!(a, dry.result.unwrap());
    assert_eq!(
        (&a["material"], &a["issues"]),
        (&json!("steel"), &json!([]))
    );
    assert!(
        a["note"].as_str().is_some_and(|n| n.contains("roof.run")),
        "{a}"
    );
    let run = a["run"].as_str().unwrap().to_string();
    let read = |key: &str| fs::read(root.join(a[key].as_str().unwrap())).unwrap();
    let text = String::from_utf8(read("file")).unwrap();
    assert_eq!(
        run,
        format!("roof-{}", &sha256_hex(text.as_bytes()).as_str()[..12])
    );
    let f: RoofFrame = serde_json::from_str(&text).unwrap();
    // The frame of the reference, where the user has said steel, but for what it was made for.
    let golden = tests_dir().join("rafters/house-a.steel.json");
    let mut golden: RoofFrame = serde_json::from_str(&fs::read_to_string(golden).unwrap()).unwrap();
    assert_ne!(golden.made_for, f.made_for);
    golden.made_for = f.made_for.clone();
    assert_eq!(f, golden);
    assert_eq!(a["summary"], serde_json::to_value(&f.summary).unwrap());
    let schedule = String::from_utf8(read("schedule")).unwrap();
    for p in &f.parts {
        assert!(schedule.contains(&format!("\n{};", p.mark)), "{}", p.mark);
    }
    // The sheets one after another, every one of them there.
    let sheets: Vec<&str> = a["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    for (i, sheet) in sheets.iter().enumerate() {
        assert!(
            sheet.starts_with(&format!("runs/{run}/R-{:02}_", i + 1)),
            "{sheet}"
        );
        assert!(!fs::read(root.join(sheet)).unwrap().is_empty(), "{sheet}");
    }
    assert!(sheets.len() > 6, "{sheets:?}");
    // The model stays as it is but for its date: nobody has said anything.
    let mut after = model(root);
    after.meta.updated_at = before.meta.updated_at.clone();
    assert_eq!(after, before);

    let s = ok("project.status", json!({}), root);
    assert_eq!(s["roof"], json!({"run": run, "fresh": true}));
    assert_eq!(
        runs()[0],
        json!({"run": run, "kind": "roof", "fresh": true})
    );
    let v = ok("verify.all", json!({"scope": "design"}), root);
    assert!(
        v["checks_run"]
            .as_array()
            .unwrap()
            .contains(&json!("rafters")),
        "{v}"
    );
    assert_eq!(v["issues"], json!([]));

    // The whole frame in short, and the members asked for by their marks.
    let whole = ok("runs.get", json!({"part": "roof"}), root);
    assert_eq!(whole["summary"], a["summary"]);
    assert_eq!(whole["joints"].as_array().unwrap().len(), f.joints.len());
    let mark = &f.parts[0].mark;
    let one = ok("runs.get", json!({"run": run, "ids": [mark]}), root);
    assert_eq!(one["parts"].as_array().unwrap().len(), 1);
    assert_eq!(one["parts"][0]["mark"], mark.as_str());
}

/// What the user says stays for the next call, `auto` lets the program choose again; another
/// wind or material makes the frame before it stale.
#[test]
fn what_the_user_says_stays() {
    let dir = project(|_| {});
    let root = dir.path();
    let steel = ok("roof.run", json!({}), root);
    let said = json!({"material": "timber", "spacing_mm": 500, "wind_kpa": 0.4});
    let timber = ok("roof.run", said, root);
    assert_eq!(
        (
            &timber["material"],
            &timber["spacing_mm"],
            &timber["given"]["wind_kpa"]
        ),
        (&json!("timber"), &json!(500), &json!(0.4))
    );
    assert_eq!(timber["note"], Value::Null, "all has been said");
    let runs = ok("runs.list", json!({}), root)["runs"].clone();
    let fresh = |run: &Value| {
        let all = runs.as_array().unwrap();
        all.iter().find(|r| r["run"] == *run).unwrap()["fresh"].clone()
    };
    assert_eq!(
        (fresh(&steel["run"]), fresh(&timber["run"])),
        (json!(false), json!(true))
    );
    // Said once, it is taken again.
    assert_eq!(ok("roof.run", json!({}), root)["run"], timber["run"]);
    let again = ok("roof.run", json!({"material": "auto"}), root);
    assert_eq!(
        (&again["material"], &again["spacing_mm"]),
        (&json!("steel"), &json!(500))
    );
    let wish = model(root).design_settings.rafters.unwrap();
    assert_eq!(
        (wish.material, wish.spacing_mm.map(|v| v.0)),
        (None, Some(500))
    );
    // Of timber after all: the frame before is that of the roof again.
    let back = ok("roof.run", json!({"material": "timber"}), root);
    assert_eq!(back["run"], timber["run"]);
    let status = ok("project.status", json!({}), root);
    assert_eq!(status["roof"], json!({"run": timber["run"], "fresh": true}));
    for bad in [
        json!({"spacing_mm": 200}),
        json!({"wind_kpa": 9.0}),
        json!({"material": "straw"}),
    ] {
        let r = call("roof.run", bad, root, false);
        assert!(
            r.to_json().contains("\"code\":\"bad-args\""),
            "{}",
            r.to_json()
        );
    }
}

/// The frame goes out with the house while it is that of the roof as it stands.
#[test]
fn the_release_has_the_rafters() {
    let dir = project(|_| {});
    let root = dir.path();
    let files = |a: &Value| -> Vec<String> {
        let all = a["files"].as_array().unwrap().iter();
        all.map(|f| f["path"].as_str().unwrap().to_string())
            .collect()
    };
    let of_roof = |a: &Value| -> Vec<String> {
        let own = |f: &String| f.contains("/R-") || f.contains("rafters");
        files(a).into_iter().filter(own).collect()
    };
    let bare = ok("export.all", json!({}), root);
    assert!(of_roof(&bare).is_empty(), "{bare}");
    let a = ok("roof.run", json!({}), root);
    let out = ok("export.all", json!({}), root);
    // The sheets go into `drawings/`, the schedule into `schedules/`, as the run has them.
    let run = a["run"].as_str().unwrap();
    let sheets = a["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s, "drawings"));
    let all = sheets.chain([(&a["schedule"], "schedules")]);
    let mut want = Vec::new();
    for (path, of) in all {
        let name = path
            .as_str()
            .unwrap()
            .strip_prefix(&format!("runs/{run}/"))
            .unwrap();
        let made = fs::read(root.join(path.as_str().unwrap())).unwrap();
        let there = format!("{of}/{name}");
        assert_eq!(
            fs::read(root.join("out").join(&there)).unwrap(),
            made,
            "{there}"
        );
        want.push(there);
    }
    let mut have = of_roof(&out);
    want.sort();
    have.sort();
    assert_eq!(have, want);
    let count = &out["counts"]["ifc"]["products"]["IFCMEMBER"];
    let f: RoofFrame =
        serde_json::from_str(&fs::read_to_string(root.join(a["file"].as_str().unwrap())).unwrap())
            .unwrap();
    assert_eq!(*count, json!(f.members.len() + f.braces.len()));
    // More snow: the frame is of another roof, the check says so, and it stays at home.
    let snow = json!({"snow": {"kpa": 1.5}, "quote": "one and a half"});
    ok("site.set", snow, root);
    let v = ok("verify.all", json!({}), root);
    assert!(
        codes(&v["issues"]).contains(&"stale-roof"),
        "{}",
        v["issues"]
    );
    let status = ok("project.status", json!({}), root);
    assert_eq!(status["roof"]["fresh"], json!(false));
    let out = ok("export.all", json!({}), root);
    assert!(of_roof(&out).is_empty(), "{out}");
    let snowed = ok("roof.run", json!({}), root);
    assert_eq!(snowed["loads"]["snow_kpa"], json!(1.5));
    let v = ok("verify.all", json!({}), root);
    assert!(
        !codes(&v["issues"]).contains(&"stale-roof"),
        "{}",
        v["issues"]
    );
}

/// `p` in a country where rafters are of timber, with so much snow, kPa.
fn snowed_in(p: &mut Project, kpa: f64) {
    let snow = Snow {
        ground_kpa: Real(kpa),
        region: None,
    };
    let file = "inputs/snow.json".into();
    let pointer = "/ground_kpa".into();
    p.site.snow = Some(Fact::new(snow, Source::File { file, pointer }));
}

/// Timber nobody has asked for gives way to steel where it does not hold the roof, and the
/// answer says so; timber the user wants does not.
#[test]
fn steel_where_timber_is_too_weak() {
    let dir = project(|p| {
        p.design_settings.country = Some("ru".into());
        snowed_in(p, 12.0);
    });
    let root = dir.path();
    let a = ok("roof.run", json!({}), root);
    assert_eq!(
        (&a["material"], &a["instead"]),
        (&json!("steel"), &json!("timber"))
    );
    let note = a["note"].as_str().unwrap();
    assert!(
        note.contains("\u{434}\u{435}\u{440}\u{435}\u{432}\u{43e}") && !note.contains('{'),
        "{note}"
    );
    // It is the frame of the roof as it stands.
    let status = ok("project.status", json!({}), root);
    assert_eq!(status["roof"], json!({"run": a["run"], "fresh": true}));
    let whole = ok("runs.get", json!({"part": "roof"}), root);
    assert_eq!(whole["instead"], json!("timber"));
    assert_eq!(
        refused(json!({"material": "timber"}), root),
        "roof-too-weak"
    );
    let steel = ok("roof.run", json!({"material": "steel"}), root);
    assert_eq!(
        (&steel["material"], &steel["instead"]),
        (&json!("steel"), &Value::Null)
    );
}

/// The top of the frame against the most the user has asked for.
#[test]
fn a_ridge_higher_than_the_user_would_have_it() {
    let top = |most: Option<i64>| {
        let dir = project(move |p| {
            let mut wish = RoofWish::of(RoofWishKind::Shed);
            wish.top_mm = most.map(Mm);
            let (file, pointer) = ("inputs/brief.json".into(), "/roof".into());
            p.brief.roof = Some(Fact::new(wish, Source::File { file, pointer }));
        });
        ok(
            "roof.run",
            json!({"material": "steel", "wind_kpa": 0.4}),
            dir.path(),
        )
    };
    let bare = top(None);
    assert_eq!(bare["note"], Value::Null, "{bare}");
    // Told by the zero of the house, the floor of whose first storey is at nought.
    let own = bare["summary"]["top_mm"].as_i64().unwrap();
    assert_eq!(top(Some(own))["note"], Value::Null);
    let low = top(Some(own - 1_000));
    let note = low["note"].as_str().unwrap();
    let m = |mm: i64| format!("{:.2}", mm as f64 / 1000.0).replace('.', ",");
    assert!(
        note.contains(&m(own)) && note.contains(&m(own - 1_000)),
        "{note}"
    );
}

#[test]
fn some_roofs_get_none() {
    let kg = |v: &Value| v["summary"]["kg"].as_f64().unwrap();
    // Flat, without a frame under it, where nobody knows of the snow, two at once.
    let flat = project(|p| p.arch.roofs[0].kind = RoofKind::Flat);
    assert_eq!(refused(json!({}), flat.path()), "roof-flat");
    let bare = project(|p| p.structure = Default::default());
    assert_eq!(refused(json!({}), bare.path()), "loads-no-frame");
    let unknown = project(|p| {
        p.site.snow = None;
        p.design_settings.country = Some("ru".into());
    });
    assert_eq!(refused(json!({}), unknown.path()), "loads-no-snow");
    let two = project(|p| {
        let mut other = p.arch.roofs[0].clone();
        other.id = sikkatu_model::RofId::new(2);
        p.arch.roofs.push(other);
        p.meta.next_id.insert("rof".into(), 3);
    });
    assert_eq!(refused(json!({}), two.path()), "roof-shape");
    let none = project(|_| {});
    let r = call("runs.get", json!({"part": "roof"}), none.path(), false);
    assert!(r.to_json().contains("runs-no-roof"), "{}", r.to_json());

    // Snow no rafter holds; and what one does.
    let under = |kpa: f64| project(move |p| snowed_in(p, kpa));
    assert_eq!(refused(json!({}), under(60.0).path()), "roof-too-weak");
    let every = json!({"spacing_mm": 600});
    assert_eq!(refused(every, under(60.0).path()), "roof-too-weak-fixed");
    let [little, much] = [0.5, 2.5].map(|kpa| {
        let dir = under(kpa);
        kg(&ok("roof.run", json!({"material": "timber"}), dir.path()))
    });
    assert!(little < much, "{little} {much}");
}
