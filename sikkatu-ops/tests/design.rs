// SPDX-License-Identifier: AGPL-3.0-or-later
//! `design.run` on a whole project (PR 5.2): the file of the run, its name, the check `design`
//! in `verify.all`, the stage of the project, every bar with how to cut it (PR 5.3), bars that
//! have gone stale, the bars a builder can buy, and houses there are none for.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::brought::{Brought, BROUGHT};
use sikkatu_model::design::Design;
use sikkatu_model::rafters::RoofFrame;
use sikkatu_model::rebar::Rebar;
use sikkatu_model::{content_hash, from_json_str, sha256_hex, Project, RoofKind, Timestamp, Uuid};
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
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000052").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project, false);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The code of a refusal, the word for its reason and the codes of the findings with it.
fn refused(project: &Path) -> (String, Value, Vec<String>) {
    let r = call("design.run", json!({}), project, false);
    let v: Value = serde_json::from_str(&r.to_json()).unwrap();
    let e = &v["error"];
    let code = e["code"].as_str().unwrap_or_default().to_string();
    (code, e["data"]["reason"].clone(), codes(&e["issues"]))
}

fn codes(issues: &Value) -> Vec<String> {
    let all = issues.as_array().into_iter().flatten();
    all.filter_map(|i| Some(i["code"].as_str()?.to_string()))
        .collect()
}

/// A sample as a project of its own, changed before it is stored, with its loads.
fn project(name: &str, change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = tests_dir().join(format!("fixtures/{name}/project.json"));
    let mut p = from_json_str(&fs::read_to_string(path).unwrap()).unwrap();
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    ok("loads.build", json!({}), dir.path());
    dir
}

fn designed(root: &Path, answer: &Value) -> Design {
    let text = fs::read_to_string(root.join(answer["file"].as_str().unwrap())).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The file the builder of a house says in what bars he can buy.
fn local(root: &Path, text: &str) {
    let dir = root.join("inputs/local");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("th-rebar.json"), text).unwrap();
}

#[test]
fn a_house_gets_its_bars() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    // The analysis comes first, and a dry run leaves no run behind.
    let none = || ("op-failed".to_string(), json!("design-no-analysis"), vec![]);
    assert_eq!(refused(root), none());
    let analysis = ok("solve.run", json!({}), root)["run"].clone();
    let dry = call("design.run", json!({}), root, true);
    assert!(dry.ok, "{}", dry.to_json());
    let runs = || ok("runs.list", json!({}), root)["runs"].clone();
    assert_eq!(runs().as_array().unwrap().len(), 1);

    let a = ok("design.run", json!({}), root);
    assert_eq!(a, dry.result.unwrap());
    assert_eq!((&a["issues"], &a["analysis"]), (&json!([]), &analysis));
    let run = a["run"].as_str().unwrap().to_string();
    let text = fs::read_to_string(root.join(a["file"].as_str().unwrap())).unwrap();
    let golden = tests_dir().join("design/house-a.design.json");
    assert_eq!(text, fs::read_to_string(golden).unwrap());
    let hash = sha256_hex(text.as_bytes());
    assert_eq!(run, format!("design-{}", &hash.as_str()[..12]));
    let d = designed(root, &a);
    assert_eq!(a["summary"], serde_json::to_value(&d.summary).unwrap());
    assert_eq!(
        (d.columns.len(), d.analysis.as_str()),
        (12, analysis.as_str().unwrap())
    );

    // Where the house stands now, and what its checks say of the bars.
    let s = ok("project.status", json!({}), root);
    assert_eq!(s["design"], json!({"run": run, "fresh": true}));
    let v = ok("verify.all", json!({"scope": "design"}), root);
    assert!(v["checks_run"]
        .as_array()
        .unwrap()
        .contains(&json!("design")));
    // The rafters of the roof have not been chosen.
    let skipped = json!([{"check": "rafters", "reason": "no-rafters"}]);
    assert_eq!((&v["checks_skipped"], &v["issues"]), (&skipped, &json!([])));
    assert_eq!(
        runs()[0],
        json!({"run": run, "kind": "design", "fresh": true})
    );

    // The bars of the parts asked for; without them the steel and the summary.
    let whole = ok("runs.get", json!({"part": "design"}), root);
    assert_eq!(
        (&whole["steel"], &whole["summary"]),
        (&a["steel"], &a["summary"])
    );
    let asked = json!({"run": run, "ids": ["col-3", "bem-5"]});
    let two = ok("runs.get", asked, root);
    assert_eq!(
        (&two["columns"][0]["id"], &two["fresh"]),
        (&json!("col-3"), &json!(true))
    );
    assert_eq!(two["columns"].as_array().unwrap().len(), 1);
    let line = two["lines"][0]["spans"].as_array().unwrap();
    assert!(line.iter().any(|s| s["id"] == "bem-5"), "{two}");
    // A slab comes with the nets of its floor, a stair with its bars.
    let two = ok(
        "runs.get",
        json!({"run": run, "ids": ["slb-2", "str-1"]}),
        root,
    );
    assert_eq!(two["columns"], json!([]), "{two}");
    let [slab, flight] = [&two["slabs"][0], &two["flights"][0]];
    assert_eq!(
        (&slab["id"], &flight["id"]),
        (&json!("slb-2"), &json!("str-1"))
    );
    let net = &a["summary"]["nets"][0];
    for k in ["d_mm", "step_mm", "raft"] {
        assert_eq!(slab[k], net[k], "{two}");
    }
    assert_eq!(slab["bottom"].as_array().unwrap().len(), 2);
    assert_eq!(flight["net"]["step_mm"], net["step_mm"]);
    assert_eq!(two["slabs"].as_array().unwrap().len(), 1);
    // A cap comes with its bars, a pile with how it stands in the ground; every part has its
    // mark in letters and a number, the same for parts that are built alike.
    let asked = json!({"run": run, "ids": ["ftg-1", "ftg-2", "pil-3", "col-1", "col-2"]});
    let of = ok("runs.get", asked, root);
    let caps = of["caps"].as_array().unwrap();
    let ids: Vec<&Value> = caps.iter().map(|c| &c["id"]).collect();
    assert_eq!(ids, [&json!("ftg-1"), &json!("ftg-2")]);
    assert_eq!(
        (&caps[0]["piles"], &caps[0]["d_mm"]),
        (&json!(2), &caps[1]["d_mm"])
    );
    assert!(caps[0]["off_mm"].as_i64() >= a["summary"]["piles_off_mm"].as_i64());
    assert_eq!(caps[0]["name"], caps[1]["name"], "{of}");
    assert!(caps[0].get("mark").is_none());
    let pile = &of["piles"][0];
    assert_eq!(pile["id"], "pil-3");
    assert!(pile["used"].as_f64().unwrap() < 1.0 && pile["knm"].as_f64().unwrap() > 0.0);
    let names = [&caps[0]["name"], &pile["name"], &of["columns"][0]["name"]];
    let mut letters = names.map(|n| n.as_str().unwrap().trim_end_matches('1').to_string());
    letters.sort_unstable();
    assert!(letters.windows(2).all(|w| w[0] != w[1]) && !letters[0].is_empty());

    // The same house has the same bars.
    assert_eq!(ok("design.run", json!({}), root)["run"], run.as_str());

    // Numbers somebody has changed in a file of a run are of nobody's reckoning (PR 5.8): there is
    // no analysis until it is made once more.
    let file = root.join("runs").join(analysis.as_str().unwrap());
    let file = file.join("results.json");
    let text = fs::read_to_string(&file).unwrap();
    let other = text.replacen("\"kn\": ", "\"kn\": 1", 1);
    assert_ne!(other, text);
    fs::write(&file, other).unwrap();
    assert_eq!(refused(root), none());
    ok("solve.run", json!({}), root);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    assert_eq!(ok("design.run", json!({}), root)["run"], run.as_str());
}

/// Every bar of the house goes with the design: what to buy in the answer, how to cut and to bend
/// the bars of a part and the plan to cut in `runs.get`, and all of it in a file beside.
#[test]
fn every_bar_of_a_house() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    ok("solve.run", json!({}), root);
    let a = ok("design.run", json!({}), root);
    let text = fs::read_to_string(root.join(a["rebar"]["file"].as_str().unwrap())).unwrap();
    let golden = tests_dir().join("design/house-a.rebar.json");
    assert_eq!(text, fs::read_to_string(golden).unwrap());
    let mut said = a["rebar"].clone();
    said.as_object_mut().unwrap().remove("file");
    let whole: Rebar = serde_json::from_str(&text).unwrap();
    assert_eq!(said, serde_json::to_value(&whole.summary).unwrap());
    let v = ok("verify.all", json!({"scope": "design"}), root);
    let run = v["checks_run"].as_array().unwrap();
    assert!(run.contains(&json!("bars")), "{run:?}");

    // One beam: the bars that begin in it, with their positions and no others.
    let get = |args: Value| ok("runs.get", args, root);
    let one = get(json!({"run": a["run"], "part": "rebar", "ids": ["bem-4"]}));
    let sets = one["sets"].as_array().unwrap();
    let of = |k: &str| -> std::collections::BTreeSet<String> {
        one[k]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["pos"].to_string())
            .collect()
    };
    let part = |s: &Value| s["id"].as_str().unwrap().starts_with("bem-4.b");
    assert!(
        sets.iter().all(part) && of("sets") == of("positions"),
        "{one}"
    );
    let ties = sets.iter().filter(|s| s["role"] == "tie");
    let ties: u64 = ties.map(|s| s["n"].as_u64().unwrap()).sum();
    let line = &get(json!({"run": a["run"], "ids": ["bem-4"]}))["lines"][0];
    assert_eq!(
        ties,
        line["spans"][0]["ties"]["n"].as_u64().unwrap(),
        "{line}"
    );

    // All the positions with what to buy; and each bar of the shops cut into no more than it is.
    let all = get(json!({"part": "rebar"}));
    let positions = all["positions"].as_array().unwrap();
    assert_eq!(all["summary"], said);
    assert_eq!(positions.len() as u64, said["positions"].as_u64().unwrap());
    let long = |pos: &Value| -> i64 {
        let p = positions.iter().find(|p| p["pos"] == *pos).unwrap();
        p["length_mm"].as_i64().unwrap()
    };
    let cuts = get(json!({"part": "cuts"}));
    let mut bought = 0;
    for c in cuts["cuts"].as_array().unwrap() {
        let pieces = c["pieces"].as_array().unwrap().iter();
        let sum: i64 = pieces.map(|p| long(&p[0]) * p[1].as_i64().unwrap()).sum();
        let stock = c["stock_mm"].as_i64().unwrap();
        assert_eq!(sum + c["left_mm"].as_i64().unwrap(), stock, "{c}");
        bought += c["n"].as_i64().unwrap();
    }
    let buy = said["buy"].as_array().unwrap().iter();
    assert_eq!(buy.map(|b| b["n"].as_i64().unwrap()).sum::<i64>(), bought);
}

/// Bars are of one analysis: after the walls change they are stale, the checks and the status
/// say so and give nothing else of them, and new ones are chosen only for a new analysis.
#[test]
fn bars_go_stale_with_the_house() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    let skipped = |v: Value| v["checks_skipped"].clone();
    let v = ok("verify.all", json!({"scope": "design"}), root);
    assert_eq!(
        skipped(v),
        json!([
            {"check": "design", "reason": "no-design"},
            {"check": "bars", "reason": "no-design"},
            {"check": "rafters", "reason": "no-rafters"}
        ])
    );
    ok("solve.run", json!({}), root);
    let first = ok("design.run", json!({}), root)["run"].clone();

    ok("struct.derive", json!({"walls": "brick"}), root);
    ok("loads.build", json!({}), root);
    let s = ok("project.status", json!({}), root);
    assert_eq!(s["stale"], json!(["stale-design", "stale-results"]));
    assert_eq!(s["design"]["fresh"], false);
    let v = ok("verify.all", json!({"scope": "design"}), root);
    assert_eq!(codes(&v["issues"]), ["stale-design"]);
    let (code, _, found) = refused(root);
    assert_eq!(
        (code.as_str(), found),
        ("checks-blocked", vec!["stale-results".into()])
    );

    ok("solve.run", json!({}), root);
    let s = ok("project.status", json!({}), root);
    assert_eq!(s["stale"], json!(["stale-design"]));
    let a = ok("design.run", json!({}), root);
    assert_ne!(a["run"], first);
    assert_eq!(a["issues"], json!([]));
    assert_eq!(ok("project.status", json!({}), root)["stale"], json!([]));
}

/// The rafters push the beams they stand on, and the wind lifts the roof (PR 5.4). Bars that were
/// chosen without it say so, and go stale when it has been worked out; those that were chosen for
/// it keep what it does to the frame beside them, and go stale when it is made anew another way.
#[test]
fn bars_go_with_their_roof() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    ok("solve.run", json!({}), root);
    let design = || ok("design.run", json!({}), root);
    let roof = |material: &str| ok("roof.run", json!({"material": material}), root)["run"].clone();
    // What the status and the checks say of the bars.
    let stale = |run: &Value| -> bool {
        let s = ok("project.status", json!({}), root);
        assert_eq!(s["design"]["run"], *run);
        let v = ok("verify.all", json!({"scope": "design"}), root);
        let found = codes(&v["issues"]) == ["stale-design"];
        assert!(found || v["issues"] == json!([]), "{v}");
        assert_eq!(s["design"]["fresh"], json!(!found));
        found
    };
    let without = design();
    assert!(without["note"].as_str().unwrap().contains("roof.run"));
    assert_eq!(without.get("roof"), None);
    assert!(designed(root, &without).roof.is_none());
    assert!(!stale(&without["run"]));

    let steel = roof("steel");
    assert!(stale(&without["run"]));
    let under = design();
    assert_eq!((&under["roof"], under.get("note")), (&steel, None));
    assert_ne!(under["run"], without["run"]);
    assert_eq!(under["issues"], json!([]));
    assert!(!stale(&under["run"]));
    let read = |run: &Value, file: &str| {
        let path = root.join("runs").join(run.as_str().unwrap()).join(file);
        fs::read_to_string(path).unwrap()
    };
    let own = designed(root, &under).roof.unwrap();
    let brought: Brought = serde_json::from_str(&read(&under["run"], BROUGHT)).unwrap();
    assert_eq!(content_hash(&brought).unwrap(), own.brought);
    assert!(!brought.bars.is_empty());
    let frame: RoofFrame = serde_json::from_str(&read(&steel, "roof.json")).unwrap();
    assert_eq!(content_hash(&frame).unwrap(), own.frame);
    assert_eq!(brought.roof, own.frame);

    roof("timber");
    assert!(stale(&under["run"]));
    // Over a flat roof there are no rafters to speak of.
    let flat = project("house-a", |p| p.arch.roofs[0].kind = RoofKind::Flat);
    ok("solve.run", json!({}), flat.path());
    let a = ok("design.run", json!({}), flat.path());
    assert_eq!((a.get("roof"), a.get("note")), (None, None));
}

/// An analysis with an error in it has nothing to say of the bars.
#[test]
fn an_analysis_with_an_error_gives_no_bars() {
    let dir = project("house-a", |p| {
        let piles = &mut p.structure.piles;
        let pile = piles
            .iter_mut()
            .find(|q| q.id.as_str() == "pil-26")
            .unwrap();
        pile.allow_kn = Some(sikkatu_model::Real(50.0));
    });
    ok("solve.run", json!({}), dir.path());
    let (code, _, found) = refused(dir.path());
    assert_eq!(
        (code.as_str(), found),
        ("checks-blocked", vec!["pile-overload".into()])
    );
}

/// What the builder can buy goes before what the shops of the country have. The file is a blob
/// of the journal line; once it is gone the bars are stale: others would be chosen now.
#[test]
fn the_bars_a_builder_can_buy() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    ok("solve.run", json!({}), root);
    let shops = ok("design.run", json!({}), root);
    assert_eq!(shops["steel"]["ties"]["d_mm"], 9);
    let own = tests_dir().join("fixtures/house-a/inputs/local/th-rebar.json");
    local(root, &fs::read_to_string(own).unwrap());
    let codes_now = || codes(&ok("verify.all", json!({"scope": "design"}), root)["issues"]);
    assert_eq!(codes_now(), ["stale-design"]);

    let dry = call("design.run", json!({}), root, true).result;
    let a = ok("design.run", json!({}), root);
    assert_eq!(dry, Some(a.clone()), "a dry run reads the file itself");
    let d = designed(root, &a);
    assert!(d.steel.diameters_mm.iter().all(|d| [16, 20].contains(d)));
    assert_eq!(
        (d.steel.ties.d_mm, d.steel.ties.grade.as_str()),
        (10, "SD40")
    );
    assert_eq!((&a["issues"], codes_now()), (&json!([]), vec![]));
    let log = ok("ops.log", json!({"limit": 3}), root);
    let lines = log["lines"].as_array().unwrap().iter();
    let line = lines.rev().find(|l| l["op"] == "design.run").unwrap();
    assert!(line["args"]["local"]["th-rebar"].is_string(), "{line}");

    fs::remove_dir_all(root.join("inputs/local")).unwrap();
    // The bars of the shops were chosen by the numbers of now: they are the design again.
    assert_eq!(codes_now(), Vec::<String>::new());
    let s = ok("project.status", json!({}), root);
    assert_eq!(s["design"]["run"], shops["run"]);

    for bad in [
        "{",
        "{\"main_mm\": [], \"stirrups\": [], \"stock_mm\": [12000]}",
    ] {
        local(root, bad);
        assert_eq!(refused(root).1, json!("struct-local-file"), "{bad}");
    }
}

/// Where not even the most bars are enough the parts are named, and nothing is written.
#[test]
fn what_there_are_no_bars_for() {
    let dir = project("house-b", |p| {
        let thin = |s: &&mut sikkatu_model::Section| s.b_mm != s.h_mm;
        for s in p.lib.sections.iter_mut().filter(thin) {
            s.h_mm = sikkatu_model::Mm(250);
        }
    });
    let root = dir.path();
    ok("solve.run", json!({}), root);
    let r = call("design.run", json!({}), root, false);
    let v: Value = serde_json::from_str(&r.to_json()).unwrap();
    assert_eq!(v["error"]["data"]["reason"], "design-too-weak", "{v}");
    let ids = v["error"]["data"]["ids"].as_array().unwrap();
    let mut numbers: Vec<_> = ids
        .iter()
        .map(|i| sikkatu_model::split_id(i.as_str().unwrap()).unwrap())
        .collect();
    assert!(!numbers.is_empty(), "{v}");
    assert!(numbers.iter().all(|n| n.0 == "bem"), "{v}");
    numbers.sort();
    let named: Vec<String> = numbers.iter().map(|(p, n)| format!("{p}-{n}")).collect();
    let message = v["error"]["message"].as_str().unwrap();
    assert!(message.contains(&named.join(", ")), "{message}");
    let runs = ok("runs.list", json!({}), root)["runs"].clone();
    assert_eq!(
        (runs[0]["kind"].as_str(), runs.as_array().unwrap().len()),
        (Some("solve"), 1)
    );

    // One slab of a floor so thin that no net fits in it: it is named alone.
    let dir = project("house-a", |p| {
        p.structure.slabs[3].thickness_mm = sikkatu_model::Mm(60);
    });
    ok("solve.run", json!({}), dir.path());
    let r = call("design.run", json!({}), dir.path(), false);
    let v: Value = serde_json::from_str(&r.to_json()).unwrap();
    assert_eq!(v["error"]["data"]["ids"], json!(["slb-4"]), "{v}");

    let dir = project("house-a", |p| {
        let steel = sikkatu_model::MaterialKind::Rebar;
        p.lib.materials.retain(|m| m.kind != steel);
    });
    ok("solve.run", json!({}), dir.path());
    assert_eq!(refused(dir.path()).1, json!("design-no-steel"));
}
