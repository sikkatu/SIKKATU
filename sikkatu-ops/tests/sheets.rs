// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a screen shows of a roof (PR 6.9): the members of its frame, the sheets they are on, and
//! the same findings as `project.status`, from no rafters at all over those of a run and of the
//! release to those of a roof that is there no more.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Mm, Project, RoofKind, Xyz};
use sikkatu_ops::screen::house;
use sikkatu_ops::sheets::picture;
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Store};

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("a test".into());
    c.llm = Some("off".into());
    let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// `house-a`, two storeys under a shed, as a project of its own.
fn project(change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let text = fs::read_to_string(tests.join("fixtures/house-a/project.json")).unwrap();
    let mut p = from_json_str(&text).unwrap();
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    dir
}

/// The house for a screen; its findings are those `project.status` counts.
fn seen(root: &Path) -> Value {
    let v = house(root).unwrap();
    let status = ok("project.status", json!({}), root);
    for of in ["errors", "warnings"] {
        assert_eq!(v["findings"][of], status["issues"][of], "{of}");
    }
    assert_eq!(v["stage"], status["stage"]);
    v
}

fn list<'a>(v: &'a Value, field: &str) -> Vec<&'a str> {
    let all = v["of"].as_array().unwrap().iter();
    all.map(|o| o[field].as_str().unwrap()).collect()
}

fn told(v: &Value, code: &str) -> bool {
    list(&v["findings"], "code").contains(&code)
}

#[test]
fn a_screen_shows_the_rafters_and_their_sheets() {
    let dir = project(|_| {});
    let root = dir.path();
    // A pitched roof without rafters: the user can have them.
    let v = seen(root);
    let none = json!({"fresh": false, "of": [], "refused": null});
    assert_eq!(v["roof"], none);
    assert_eq!(v["sheets"], Value::Null);

    let run = ok("roof.run", json!({}), root)["run"].clone();
    let run = format!("runs/{}", run.as_str().unwrap());
    let v = seen(root);
    let (roof, sheets) = (&v["roof"], &v["sheets"]);
    assert_eq!(
        (&roof["fresh"], &sheets["fresh"]),
        (&json!(true), &json!(true))
    );
    assert!(roof["title"].as_str().unwrap().contains("1000"), "{roof}");
    let numbers = list(sheets, "number");
    let mut paths = list(sheets, "path").into_iter();
    assert!(paths.all(|p| p.starts_with(&run) && p.ends_with(".dxf")));
    assert_eq!(numbers[..3], ["R-01", "R-02", "R-03"]);
    assert!(list(sheets, "title").iter().all(|t| !t.is_empty()));
    assert!(list(sheets, "format")
        .iter()
        .all(|f| ["A3", "A2"].contains(f)));

    // A rafter is cut by one sheet and stands on another; what is bought by the metre is on the
    // list alone, and has no place of its own.
    let sheet = |number: &str| {
        let at = numbers.iter().position(|n| *n == number).unwrap();
        sheets["of"][at]["path"].as_str().unwrap().to_string()
    };
    let part = |mark: &str| {
        let at = list(roof, "mark").iter().position(|m| *m == mark).unwrap();
        roof["of"][at].clone()
    };
    let rafter = part("RA1");
    let kinds: Vec<String> = rafter["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| sheet(n.as_str().unwrap()))
        .collect();
    assert!(
        kinds[0].contains("_parts") && kinds[1].contains("_rafters"),
        "{kinds:?}"
    );
    assert_eq!(rafter["placed"], true);
    let batten = part("RL1");
    assert_eq!(batten["placed"], false);
    let lists = batten["sheets"].as_array().unwrap();
    assert!(lists
        .iter()
        .all(|n| sheet(n.as_str().unwrap()).contains("_schedule")));

    // A sheet is seen, and leads to the members and the sheets it names, but not to itself.
    let plan = picture(root, &kinds[1]).unwrap().unwrap();
    assert!(plan.contains("data-part=\"RA1\""));
    let first = picture(root, &sheet("R-01")).unwrap().unwrap();
    assert!(first.contains("data-sheet=\"R-03\"") && !first.contains("data-sheet=\"R-01\""));
    for none in [
        "../project.json",
        "project.json",
        "drawings/R-01_notes.dxf",
        "",
    ] {
        assert_eq!(picture(root, none).unwrap(), None, "{none}");
    }

    // The release has them too, and then they are its; those of the house itself come first.
    let made = ok("export.all", json!({}), root);
    let v = seen(root);
    assert_eq!(v["files"]["fresh"], true);
    let numbers = list(&v["sheets"], "number");
    assert_eq!(numbers[..2], ["A-01", "A-02"]);
    assert!(numbers.contains(&"R-01"));
    let paths: Vec<PathBuf> = list(&v["sheets"], "path").iter().map(Into::into).collect();
    assert!(paths.iter().all(|p| p.starts_with("drawings")), "{paths:?}");
    let released = made["files"].as_array().unwrap().iter();
    let released: Vec<&str> = released.map(|f| f["path"].as_str().unwrap()).collect();
    let sheets = released.iter().filter(|p| p.starts_with("drawings/"));
    assert_eq!(sheets.count(), paths.len());
    assert!(released.contains(&"schedules/rafters.csv"));

    // Another frame over the same house: the files are of the one before.
    ok("roof.run", json!({"spacing_mm": 600}), root);
    let v = seen(root);
    assert_eq!(v["files"]["fresh"], false);
    assert_eq!(v["sheets"]["fresh"], true);
    assert!(list(&v["sheets"], "path")
        .iter()
        .all(|p| p.starts_with("runs/roof-")));
    assert!(!told(&v, "stale-roof"));

    // The roof has changed since: its rafters are told of, and are those of the roof before.
    let file = root.join("project.json");
    let mut p: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let eaves = p["arch"]["roofs"][0]["overhang_mm"].as_i64().unwrap();
    p["arch"]["roofs"][0]["overhang_mm"] = (eaves + 50).into();
    fs::write(&file, p.to_string()).unwrap();
    let v = seen(root);
    assert!(told(&v, "stale-roof"), "{}", v["findings"]);
    assert_eq!(
        (&v["roof"]["fresh"], &v["sheets"]["fresh"]),
        (&json!(false), &json!(false))
    );
    let old = list(&v["sheets"], "path")[0].to_string();
    // Nobody knows the members of a frame that is there no more.
    let old = picture(root, &old).unwrap().unwrap();
    assert!(old.contains("data-sheet") && !old.contains("data-part"));
}

/// A release that was made before the rafters has the drawings of the house without them: it is not
/// the house as it stands, though its model has not changed.
#[test]
fn a_release_without_the_rafters_is_an_old_one() {
    let dir = project(|_| {});
    let root = dir.path();
    ok("export.all", json!({}), root);
    let v = seen(root);
    assert_eq!(
        (&v["files"]["fresh"], &v["sheets"]["fresh"]),
        (&json!(true), &json!(true))
    );
    let numbers = list(&v["sheets"], "number");
    assert!(numbers.iter().all(|n| n.starts_with("A-")), "{numbers:?}");
    ok("roof.run", json!({}), root);
    assert_eq!(seen(root)["files"]["fresh"], false);
    ok("export.all", json!({}), root);
    assert_eq!(seen(root)["files"]["fresh"], true);
    // One of the schedules alone has the list of the rafters without their sheets: those of the
    // run are shown.
    ok("export.all", json!({"only": "schedules"}), root);
    let v = seen(root);
    assert_eq!(
        (&v["files"]["fresh"], &v["sheets"]["fresh"]),
        (&json!(true), &json!(true))
    );
    assert!(list(&v["sheets"], "path")
        .iter()
        .all(|p| p.starts_with("runs/roof-")));
}

#[test]
fn a_flat_roof_has_no_rafters_to_offer() {
    let dir = project(|p| p.arch.roofs[0].kind = RoofKind::Flat);
    assert_eq!(seen(dir.path())["roof"], Value::Null);
}

/// Nobody is offered rafters that `roof.run` refuses to work out: those of a shed over an L.
#[test]
fn a_shed_over_an_l_has_no_rafters_to_offer() {
    let half = |a: Xyz, b: Xyz| {
        let of = |a: Mm, b: Mm| Mm((a.0 + b.0) / 2);
        Xyz(of(a.0, b.0), of(a.1, b.1), of(a.2, b.2))
    };
    // The shed goes over all of the house but a quarter.
    let dir = project(|p| {
        let points = &mut p.arch.roofs[0].planes[0].points;
        let &[a, b, c, d] = points.as_slice() else {
            panic!("{points:?}");
        };
        let (side, end) = (half(b, c), half(c, d));
        *points = vec![a, b, side, half(side, half(a, d)), end, d];
    });
    let root = dir.path();
    assert_eq!(seen(root)["roof"], Value::Null);
    let mut c = Call::new("roof.run");
    c.project = Some(root.display().to_string());
    c.reason = Some("a test".into());
    let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
    assert_eq!(r.error.unwrap().data["reason"], "roof-shape");
}
