// SPDX-License-Identifier: AGPL-3.0-or-later
//! `design.iterate` on whole projects (PR 5.3): a house that holds as it is, one whose beams have
//! to be larger, sizes a person has fixed that are too small, and what the call needs. How the
//! cycle goes from one try to the next has tests of its own in `sikkatu-design`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project, Timestamp, Uuid};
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
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000054").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project, false);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

fn refused(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project, false);
    assert!(!r.ok, "{}", r.to_json());
    serde_json::from_str::<Value>(&r.to_json()).unwrap()["error"].clone()
}

fn model(root: &Path) -> Project {
    from_json_str(&fs::read_to_string(root.join("project.json")).unwrap()).unwrap()
}

/// A sample as a project of its own.
fn sample(name: &str, change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = tests_dir().join(format!("fixtures/{name}/project.json"));
    let mut p = from_json_str(&fs::read_to_string(path).unwrap()).unwrap();
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    dir
}

/// The first variant of the plan of a brief on the soil of `tests/geology/th01`.
fn planned(dir: &Path, brief: &str) -> PathBuf {
    let root = dir.join(brief);
    ok("project.new", json!({"title": brief}), &root);
    let text = fs::read_to_string(tests_dir().join(format!("briefs/{brief}.txt"))).unwrap();
    // What the client answers when a brief leaves something out.
    let more = fs::read_to_string(tests_dir().join(format!("plans/{brief}.answer.txt")));
    let more = more.unwrap_or_default();
    let all = text.split("\n---\n").chain([more.as_str()]);
    for said in all.map(str::trim).filter(|s| !s.is_empty()) {
        ok("brief.parse", json!({"text": said}), &root);
    }
    let hash = ok("brief.summary", json!({}), &root)["summary_hash"].clone();
    let yes = json!({"summary_hash": hash, "owner_reply": "yes"});
    ok("brief.confirm", yes, &root);
    let run = ok("plan.generate", json!({}), &root)["run"].clone();
    ok("plan.apply", json!({"run": run, "candidate": "c1"}), &root);
    let inputs = root.join("inputs");
    fs::create_dir_all(&inputs).unwrap();
    let soil = tests_dir().join("geology/th01/geology.json");
    fs::copy(soil, inputs.join("geology.json")).unwrap();
    let place = json!({"borehole": "bh-1", "x_mm": 5000, "y_mm": 6000});
    let import = json!({"file": "inputs/geology.json", "place": place});
    ok("geology.import", import, &root);
    root
}

/// The house of the answer is the one of the project now, with its loads, its analysis and its
/// bars, and nothing is found in it.
fn holds(root: &Path, a: &Value) {
    assert_eq!(
        (&a["reason"], &a["issues"]),
        (&json!("converged"), &json!([]))
    );
    assert_eq!(a["best_run"], a["run"]);
    let now = ok("project.status", json!({}), root);
    assert_eq!(now["design"], json!({"run": a["run"], "fresh": true}));
    let found = ok("verify.all", json!({"scope": "design"}), root);
    assert_eq!(found["issues"], json!([]));
}

/// The table of the turns beside the bars, and what `runs.get` gives of it.
fn turns(root: &Path, run: &Value) -> Vec<Value> {
    let path = root
        .join("runs")
        .join(run.as_str().unwrap())
        .join("iterations.json");
    let v: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        (&v["format"], &v["version"]),
        (&json!("sikkatu-iterations"), &json!(1))
    );
    for args in [
        json!({"part": "iterations", "run": run}),
        json!({"part": "iterations"}),
    ] {
        let got = ok("runs.get", args, root);
        assert_eq!((&got["run"], &got["turns"]), (run, &v["turns"]));
        assert_eq!(got["reason"], v["reason"]);
        // The house of a cycle that ended well is the one of the project now.
        assert!(got["fresh"] == true || v["reason"] != "converged");
    }
    v["turns"].as_array().unwrap().clone()
}

/// Neither a fresh frame, nor its loads, nor an analysis are asked for: the cycle makes them. A
/// floor of 140 mm in the one sample; floors of 160 mm and stronger concrete in the other.
#[test]
fn iterate_leaves_a_house_that_holds() {
    let thick = |mm: i64| json!([{"of": "slabs", "thickness_mm": mm}]);
    for (name, mm, was, concrete) in [
        ("house-a", 140, 120, None),
        ("house-b", 160, 140, Some("fc' 280 ksc")),
    ] {
        let dir = sample(name, |_| {});
        let root = dir.path();
        let mut args = json!({"sizes": thick(mm), "quote": "thicker floors"});
        if let Some(c) = concrete {
            args["concrete"] = json!(c);
        }
        ok("design.set", args, root);
        // A dry run leaves the project as it was.
        let before = fs::read_to_string(root.join("project.json")).unwrap();
        if name == "house-a" {
            let dry = call("design.iterate", json!({}), root, true);
            assert!(dry.ok, "{}", dry.to_json());
            let after = fs::read_to_string(root.join("project.json")).unwrap();
            assert!(after == before && !root.join("runs").exists());
        }
        let a = ok("design.iterate", json!({}), root);
        holds(root, &a);
        assert_eq!(a["iterations"], 1);
        // The rafters of house-a are worked out with it (PR 5.4), those of an L are not yet.
        let roof = ok("project.status", json!({}), root)["roof"].clone();
        if name == "house-a" {
            assert_eq!(roof, json!({"run": a["roof"], "fresh": true}));
            assert_eq!(a.get("note"), None);
        } else {
            assert_eq!((roof, a.get("roof")), (Value::Null, None));
            assert!(a["note"].as_str().unwrap().contains("roof.run"));
        }
        let slabs: Vec<String> = model(root)
            .structure
            .slabs
            .iter()
            .map(|s| s.id.to_string())
            .collect();
        let changed = &a["changed"][0];
        assert_eq!(changed["ids"], json!(slabs), "{name}");
        assert_eq!(changed["was"], json!({"thickness_mm": was}));
        assert_eq!(changed["size"], json!({"thickness_mm": mm}));
        let all = turns(root, &a["run"]);
        assert_eq!((all.len(), &all[0]["wrong"]), (1, &json!([])));
    }
}

/// Under the snow of the eighth region of Russia a column of b05 has no room for its bars: what
/// is too small grows, and nothing that does not have to.
#[test]
fn iterate_makes_larger_what_is_too_small() {
    let dir = tempfile::tempdir().unwrap();
    let root = &planned(dir.path(), "b05");
    let snow = json!({"snow": {"region": 8}, "quote": "the eighth snow region"});
    ok("site.set", snow, root);
    ok(
        "struct.derive",
        json!({"country": "ru", "walls": "aac"}),
        root,
    );
    ok("loads.build", json!({}), root);
    ok("solve.run", json!({}), root);
    let e = refused("design.run", json!({}), root);
    assert_eq!(e["data"]["reason"], "design-too-weak");
    let weak: Vec<String> = serde_json::from_value(e["data"]["ids"].clone()).unwrap();
    assert!(!weak.is_empty(), "{e}");
    let before = model(root);
    let a = ok("design.iterate", json!({}), root);
    holds(root, &a);
    let changed = a["changed"].as_array().unwrap();
    assert!(!changed.is_empty(), "{a}");
    let area = |v: &Value| v["b_mm"].as_i64().unwrap() * v["h_mm"].as_i64().unwrap();
    for c in changed {
        assert!(area(&c["size"]) > area(&c["was"]), "{c}");
        assert!(c["used"].as_f64().unwrap() <= 1.0, "{c}");
    }
    let after = model(root);
    let grown: usize = changed
        .iter()
        .map(|c| c["ids"].as_array().unwrap().len())
        .sum();
    let sides = |p: &Project| -> Vec<(String, i64, i64)> {
        let size = |id: &sikkatu_model::SecId| {
            let q = p.lib.sections.iter().find(|q| &q.id == id).unwrap();
            (q.b_mm.0, q.h_mm.0)
        };
        let s = &p.structure;
        let columns = s
            .columns
            .iter()
            .map(|c| (c.id.to_string(), size(&c.section)));
        let beams = s.beams.iter().map(|b| (b.id.to_string(), size(&b.section)));
        columns
            .chain(beams)
            .map(|(id, (b, h))| (id, b, h))
            .collect()
    };
    let (was, now) = (sides(&before), sides(&after));
    let differ = was.iter().zip(&now).filter(|(a, b)| a != b).count();
    assert!((1..=grown).contains(&differ), "{a}");
    // The first turn says what was wrong, the last one that nothing is.
    let all = turns(root, &a["run"]);
    assert_eq!(Some(all.len() as u64), a["iterations"].as_u64());
    assert!(!all[0]["wrong"].as_array().unwrap().is_empty());
    assert_eq!(all[all.len() - 1]["wrong"], json!([]));
}

/// b09 with walls of panels and a facing of bricks, on a raft: a pile near its edge goes through it.
/// The edge goes farther out, inside the plot, and the raft grows no thicker for it. The same call
/// once more, with the loads of that house in the project, comes to the same house (PR 4.9).
#[test]
fn iterate_moves_the_edge_of_a_raft_out() {
    let dir = tempfile::tempdir().unwrap();
    let root = &planned(dir.path(), "b09");
    let walls = json!({
        "outer": {"of": "rc_panel", "thickness_mm": 100},
        "insulation": {"of": "stone_wool"},
        "facing": {"of": "brick"},
        "quote": "panels, stone wool, bricks",
    });
    ok("walls.set", walls, root);
    let frame = json!({"country": "th", "foundation": "raft"});
    ok("struct.derive", frame, root);
    ok("loads.build", json!({}), root);
    ok("solve.run", json!({}), root);
    let e = refused("design.run", json!({}), root);
    assert_eq!(e["data"]["reason"], "design-too-weak");
    // From where to where the raft goes, and how thick it is.
    let raft = |p: &Project| -> ([i64; 4], i64) {
        let is = |f: &&sikkatu_model::Footing| f.kind == sikkatu_model::FootingKind::Raft;
        let f = p.structure.footings.iter().find(is).unwrap();
        let all = f.contour.as_ref().unwrap();
        let (xs, ys) = (all.iter().map(|q| q.0 .0), all.iter().map(|q| q.1 .0));
        let ends = [xs.clone().min(), ys.clone().min(), xs.max(), ys.max()];
        (ends.map(Option::unwrap), f.thickness_mm.unwrap().0)
    };
    let (was, thick) = raft(&model(root));
    let a = ok("design.iterate", json!({}), root);
    holds(root, &a);
    let out = a["raft_out_mm"].as_i64().unwrap();
    assert!((100..=800).contains(&out) && out % 100 == 0, "{a}");
    let (now, same) = raft(&model(root));
    assert_eq!(
        now,
        [was[0] - out, was[1] - out, was[2] + out, was[3] + out]
    );
    assert_eq!((same, &a["changed"]), (thick, &json!([])));
    assert_eq!(turns(root, &a["run"])[1]["raft_out_mm"], json!(out));
    let again = ok("design.iterate", json!({}), root);
    holds(root, &again);
    assert_eq!(
        (&again["run"], raft(&model(root))),
        (&a["run"], (now, same))
    );
}

/// The beams of b02 fixed at 200 x 300: `design.run` names the slabs there is no room for bars in
/// and what a person has fixed; the cycle finds that it is the beams, and that 200 x 400 is
/// enough. The project stays as it was, and with that size the house holds.
#[test]
fn iterate_names_the_fixed_size_that_is_too_small() {
    let dir = tempfile::tempdir().unwrap();
    let root = &planned(dir.path(), "b02");
    let beams = |h: i64| {
        let of = json!([{"of": "beams", "b_mm": 200, "h_mm": h}]);
        json!({"sizes": of, "quote": "beams of this depth"})
    };
    ok(
        "struct.derive",
        json!({"country": "th", "walls": "aac"}),
        root,
    );
    ok("design.set", beams(300), root);
    ok("struct.derive", json!({}), root);
    ok("loads.build", json!({}), root);
    ok("solve.run", json!({}), root);
    let e = refused("design.run", json!({}), root);
    assert_eq!(e["data"]["reason"], "design-too-weak-fixed");
    let named = e["message"].as_str().unwrap();
    assert!(
        named.contains("beams") && named.contains("200\u{d7}300"),
        "{named}"
    );
    let before = fs::read_to_string(root.join("project.json")).unwrap();
    let e = refused("design.iterate", json!({}), root);
    assert_eq!(
        (&e["code"], &e["data"]["reason"]),
        (&json!("op-failed"), &json!("iterate-fixed-small"))
    );
    let sides = |h: i64| json!({"b_mm": 200, "h_mm": h});
    assert_eq!(
        e["data"]["fixed"],
        json!([{"of": "beams", "now": sides(300), "enough": sides(400)}])
    );
    assert_eq!(e["issues"][0]["code"], "design-not-converged");
    assert!(!turns(root, &e["data"]["best_run"]).is_empty());
    assert_eq!(
        fs::read_to_string(root.join("project.json")).unwrap(),
        before
    );
    ok("design.set", beams(400), root);
    let a = ok("design.iterate", json!({}), root);
    holds(root, &a);
}

/// Without a report of the ground there is no foundation to reckon with, and there are no more
/// than twenty turns.
#[test]
fn iterate_needs_the_ground() {
    let dir = sample("house-a", |p| {
        p.geology = Default::default();
        p.structure = Default::default();
    });
    let root = dir.path();
    let e = refused("design.iterate", json!({}), root);
    assert_eq!(e["code"], "checks-blocked");
    let codes = e["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["code"].as_str());
    assert!(codes.flatten().any(|c| c == "geology-missing"), "{e}");
    let e = refused("runs.get", json!({"part": "iterations"}), root);
    assert_eq!(e["data"]["reason"], "runs-no-iterations");
    for (n, right) in [(0, false), (21, false)] {
        let r = call("design.iterate", json!({"max_iter": n}), root, false);
        assert_eq!(r.ok, right);
        assert_eq!(r.error.unwrap().code.as_str(), "bad-args");
    }
}
