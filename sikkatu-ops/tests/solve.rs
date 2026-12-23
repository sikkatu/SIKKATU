// SPDX-License-Identifier: AGPL-3.0-or-later
//! `solve.run`, `runs.list` and `runs.get` on a whole project (PR 4.4): the files of a run,
//! its name, the check `results` in `verify.all`, the stage of the project, a run that has
//! gone stale and one that has come back.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::results::{Forces, Results};
use sikkatu_model::{from_json_str, sha256_hex, Project, Timestamp, Uuid};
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
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000044").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project, false);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The code of a refusal and the word for its reason.
fn refusal(r: &Reply) -> (String, Value) {
    let v: Value = serde_json::from_str(&r.to_json()).unwrap();
    let e = &v["error"];
    let code = e["code"].as_str().unwrap_or_default().to_string();
    (code, e["data"]["reason"].clone())
}

/// A sample as a project of its own, changed before it is stored.
fn project(name: &str, change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = tests_dir().join(format!("fixtures/{name}/project.json"));
    let mut p = from_json_str(&fs::read_to_string(path).unwrap()).unwrap();
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    dir
}

fn codes(issues: &Value) -> Vec<&str> {
    let all = issues.as_array().into_iter().flatten();
    all.filter_map(|i| i["code"].as_str()).collect()
}

#[test]
fn a_house_is_analysed() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    // The loads come first, and a dry run leaves no run behind.
    let r = call("solve.run", json!({}), root, false);
    assert_eq!(refusal(&r), ("op-failed".into(), json!("solve-no-loads")));
    ok("loads.build", json!({}), root);
    let dry = call("solve.run", json!({}), root, true);
    assert!(dry.ok && !root.join("runs").exists(), "{}", dry.to_json());

    let a = ok("solve.run", json!({}), root);
    let run = a["run"].as_str().unwrap().to_string();
    assert_eq!(a, dry.result.unwrap());
    assert_eq!(a["issues"], json!([]));
    let golden = fs::read_to_string(tests_dir().join("solve/house-a.results.json")).unwrap();
    let text = fs::read_to_string(root.join(a["file"].as_str().unwrap())).unwrap();
    assert_eq!(text, golden);
    assert_eq!(
        run,
        format!("solve-{}", &sha256_hex(text.as_bytes()).as_str()[..12])
    );
    let results: Results = serde_json::from_str(&text).unwrap();
    assert_eq!(
        a["summary"],
        serde_json::to_value(&results.summary).unwrap()
    );

    // The forces in every section stand beside, held by their hash. What a beam carries comes
    // to its ends: the shear at them is all of the load along it.
    let bytes = fs::read(root.join("runs").join(&run).join("forces.json")).unwrap();
    assert_eq!(sha256_hex(&bytes), results.forces_sha256);
    let forces: Forces = serde_json::from_slice(&bytes).unwrap();
    let p = from_json_str(&fs::read_to_string(root.join("project.json")).unwrap()).unwrap();
    let up: f64 = forces.piles.iter().map(|q| q.up[0].0).sum();
    let weight = p.loads.cases[0].total_kn.0;
    assert!((up - weight).abs() < 0.2, "{up} of {weight} kN");
    let places = forces
        .bars
        .iter()
        .all(|b| b.my.iter().all(|row| row.len() == b.at_mm.len()));
    assert!(places && forces.rows.len() == 7, "{:?}", forces.rows);

    // The same house is the same run.
    assert_eq!(ok("solve.run", json!({}), root)["run"], run.as_str());
    let list = ok("runs.list", json!({}), root);
    assert_eq!(
        list["runs"],
        json!([{"run": run, "kind": "solve", "fresh": true}])
    );
}

#[test]
fn the_numbers_of_an_analysis_are_at_hand() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    let r = call("runs.get", json!({}), root, false);
    assert_eq!(refusal(&r), ("op-failed".into(), json!("runs-no-analysis")));
    ok("loads.build", json!({}), root);
    let run = ok("solve.run", json!({}), root)["run"].clone();
    let whole = ok("runs.get", json!({}), root);
    assert_eq!((&whole["run"], &whole["fresh"]), (&run, &json!(true)));
    assert_eq!(whole["summary"]["piles"], 29);
    assert_eq!(whole["balance"][0]["case"], "lc-1");
    let two = json!({"part": "piles", "ids": ["pil-3", "pil-26"]});
    let piles = ok("runs.get", two, root)["piles"].clone();
    let ids: Vec<&Value> = piles.as_array().unwrap().iter().map(|q| &q["id"]).collect();
    assert_eq!(ids, ["pil-3", "pil-26"]);
    assert!(piles[1]["kn"].as_f64().unwrap() < piles[1]["allow_kn"].as_f64().unwrap());
    for part in ["columns", "beams", "slabs"] {
        let all = ok("runs.get", json!({ "part": part }), root);
        assert!(all[part].as_array().unwrap().len() > 5, "{part}: {all}");
    }
    let r = call(
        "runs.get",
        json!({"run": "solve-0", "part": "piles"}),
        root,
        false,
    );
    assert_eq!(refusal(&r).1, json!("runs-no-analysis"));
    let r = call("runs.get", json!({"part": "candidates"}), root, false);
    assert_eq!(refusal(&r).1, json!("runs-no-plan"));
    let r = call("runs.get", json!({"part": "forces"}), root, false);
    assert_eq!(refusal(&r).0, "bad-args");
}

/// An analysis is of one house: after the walls change it is stale, the checks and the status
/// say so and give nothing else of it; the model of before brings it back.
#[test]
fn an_analysis_goes_stale_with_the_house() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    let status = || ok("project.status", json!({}), root);
    let skipped = ok("verify.all", json!({"scope": "results"}), root)["checks_skipped"].clone();
    assert_eq!(
        skipped,
        json!([{"check": "results", "reason": "no-results"}])
    );
    ok("loads.build", json!({}), root);
    let s = status();
    assert_eq!(s["analysis"], Value::Null);
    let first = ok("solve.run", json!({}), root)["run"].clone();
    let s = status();
    assert_eq!(s["analysis"], json!({"run": first, "fresh": true}));
    let v = ok("verify.all", json!({"scope": "results"}), root);
    assert_eq!(
        (&v["issues"], &v["stats"]["solved_piles"]),
        (&json!([]), &json!(29.0))
    );

    ok("struct.derive", json!({"walls": "brick"}), root);
    ok("loads.build", json!({}), root);
    let s = status();
    assert_eq!(s["stale"], json!(["stale-results"]));
    assert_eq!(s["analysis"], json!({"run": first, "fresh": false}));
    let v = ok("verify.all", json!({"scope": "results"}), root);
    assert_eq!(codes(&v["issues"]), ["stale-results"]);
    // Nothing of a release is made from the analysis: it goes out all the same.
    let open = s["gates"]["open"].as_array().unwrap();
    assert!(open.contains(&json!("export.all")) && open.contains(&json!("solve.run")));

    let second = ok("solve.run", json!({}), root)["run"].clone();
    assert_ne!(first, second);
    let list = ok("runs.list", json!({}), root);
    let want = json!([
        {"run": second, "kind": "solve", "fresh": true},
        {"run": first, "kind": "solve", "fresh": false},
    ]);
    assert_eq!(list["runs"], want);
    // Before the walls became brick the first run was right, and it still is.
    let lines = ok("ops.log", json!({"limit": 20}), root);
    let of = |op: &str| {
        let all = lines["lines"].as_array().unwrap().iter();
        all.filter(|l| l["op"] == op)
            .map(|l| l["seq"].as_u64().unwrap())
            .max()
    };
    let derived = of("struct.derive").unwrap();
    ok("project.restore", json!({"seq": derived}), root);
    let s = status();
    assert_eq!(
        s["analysis"],
        json!({"run": first, "fresh": true}),
        "{lines}"
    );
}

/// A pile that may carry less than comes to it.
#[test]
fn what_is_wrong_is_said() {
    let dir = project("house-a", |p| {
        let pile = p
            .structure
            .piles
            .iter_mut()
            .find(|q| q.id.as_str() == "pil-26");
        pile.unwrap().allow_kn = Some(sikkatu_model::Real(60.0));
    });
    let root = dir.path();
    ok("loads.build", json!({}), root);
    let a = ok("solve.run", json!({}), root);
    assert_eq!(codes(&a["issues"]), ["pile-overload"]);
    assert_eq!(a["issues"][0]["ids"], json!(["pil-26"]));
    assert_eq!(a["issues"][0]["data"]["allow_kn"], 60.0);
    assert_eq!(a["summary"]["over"], json!(["pil-26"]));
    assert_eq!(a["summary"]["pile"]["id"], "pil-26");
}
