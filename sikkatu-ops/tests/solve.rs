// SPDX-License-Identifier: AGPL-3.0-or-later
//! `solve.run`, `runs.list` and `runs.get` on a whole project (PR 4.4): the files of a run,
//! its name, the check `results` in `verify.all`, the stage of the project, a run that has
//! gone stale and one that has come back. The second calculation of the house (PR 4.5) with
//! stand-ins for suanPan (`tests/stub/suanpan-*`).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::loads_file::LoadsFile;
use sikkatu_model::results::{Forces, Results, Second, Why};
use sikkatu_model::results_file::ResultsFile;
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

/// The files of the model in a release, but for the house on the map (PR 4.8), which has nothing of
/// the analysis.
fn released(manifest: &Value) -> Vec<&str> {
    let files = manifest["files"].as_array().unwrap().iter();
    files
        .map(|f| f["path"].as_str().unwrap())
        .filter(|f| *f != "model.kml" && f.starts_with("model."))
        .collect()
}

/// What it leaves out, but for the bars nobody has chosen: their schedules, and they themselves in
/// the model of the building.
fn left_out(manifest: &Value) -> Vec<&Value> {
    let all = manifest["left_out"].as_array().unwrap().iter();
    let bars =
        |l: &&Value| l["path"].as_str().unwrap().starts_with("schedules/") || l["part"] == "rebar";
    all.filter(|l| !bars(l)).collect()
}

/// The results file of the release of a project.
fn drawn(root: &Path) -> ResultsFile {
    let text = fs::read_to_string(root.join("out/model.results.json")).unwrap();
    let f: ResultsFile = serde_json::from_str(&text).unwrap();
    assert_eq!(f.to_text().unwrap(), text);
    f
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
    // So do the modes the house sways in by itself (PR 6.1).
    let modal = root.join("runs").join(&run).join("modal.json");
    let modal = fs::read_to_string(modal).unwrap();
    let golden = fs::read_to_string(tests_dir().join("solve/house-a.modal.json")).unwrap();
    assert_eq!(modal, golden);
    assert_eq!(results.modal_sha256, Some(sha256_hex(modal.as_bytes())));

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
    // Of a mode what one may say, and what it is all of.
    let sways = ok("runs.get", json!({"part": "modes"}), root);
    let first = &sways["modes"][0];
    let keys: Vec<&String> = first.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["f_hz", "mass_pct", "n", "period_s", "twist_pct"]);
    let said = &whole["summary"]["sways"];
    let of = |way: &str| {
        let n = said[way]["mode"].as_u64().unwrap() as usize;
        sways["modes"][n - 1]["period_s"].as_f64().unwrap()
    };
    for way in ["x", "y", "twist"] {
        let short = said[way]["period_s"].as_f64().unwrap();
        assert!((of(way) - short).abs() <= 0.005 + 1e-9, "{way}: {said}");
    }
    let least = sways["need_pct"].as_f64().unwrap();
    assert!(sways["moved_pct"]["x"].as_f64().unwrap() >= least);
    assert!(sways["total_mass_t"].as_f64().unwrap() > 100.0);
    assert_eq!(sways["levels"].as_array().unwrap().len(), 4);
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
    let standing = json!({"run": first, "fresh": true, "second": null});
    assert_eq!(s["analysis"], standing);
    let v = ok("verify.all", json!({"scope": "results"}), root);
    assert_eq!(
        (&v["issues"], &v["stats"]["solved_piles"]),
        (&json!([]), &json!(29.0))
    );

    ok("struct.derive", json!({"walls": "brick"}), root);
    ok("loads.build", json!({}), root);
    let s = status();
    assert_eq!(s["stale"], json!(["stale-results"]));
    assert_eq!(s["analysis"]["fresh"], false);
    let v = ok("verify.all", json!({"scope": "results"}), root);
    assert_eq!(codes(&v["issues"]), ["stale-results"]);
    // A release goes out all the same, without the numbers of the older house.
    let open = s["gates"]["open"].as_array().unwrap();
    assert!(open.contains(&json!("export.all")) && open.contains(&json!("solve.run")));
    let m = ok("export.all", json!({}), root);
    assert_eq!(released(&m), ["model.ifc", "model.loads.json"]);
    assert_eq!(m["left_out"][0]["path"], "model.results.json");
    assert_eq!(m["left_out"][0]["code"], "stale-results");
    assert!(!m["left_out"][0]["message"].as_str().unwrap().is_empty());
    assert_eq!((&m["run_id"], &m["solver"]), (&Value::Null, &Value::Null));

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
    assert_eq!(s["analysis"], standing, "{lines}");
}

/// An analysis of an earlier version (PR 6.1): it says nothing of how the house sways, and the
/// check asks for a new one. So it is with a `modal.json` that is not the one of the analysis.
#[test]
fn an_analysis_of_an_earlier_version() {
    let dir = project("house-a", |_| {});
    let root = dir.path();
    ok("loads.build", json!({}), root);
    let a = ok("solve.run", json!({}), root);
    let file = root.join(a["file"].as_str().unwrap());
    let sways = |root: &Path| ok("runs.get", json!({"part": "modes"}), root)["modes"].clone();
    let modal = file.with_file_name("modal.json");
    let text = fs::read_to_string(&modal).unwrap();
    fs::write(&modal, text.replace("\"missed\": 0", "\"missed\": 1")).unwrap();
    assert_eq!(sways(root), Value::Null);
    fs::write(&modal, &text).unwrap();
    assert!(sways(root).is_array());

    let text = fs::read_to_string(&file).unwrap();
    let mut old: Value = serde_json::from_str(&text).unwrap();
    old["solver"] = 2.into();
    old.as_object_mut().unwrap().remove("modal_sha256");
    old["summary"].as_object_mut().unwrap().remove("sways");
    fs::write(&file, old.to_string()).unwrap();
    fs::remove_file(&modal).unwrap();
    // Nor did it write the hashes of its files (PR 5.8).
    let made = file.with_file_name("made.json");
    let mut line: Value = serde_json::from_str(&fs::read_to_string(&made).unwrap()).unwrap();
    line.as_object_mut().unwrap().remove("files");
    fs::write(&made, line.to_string()).unwrap();
    assert_eq!(sways(root), Value::Null);
    let v = ok("verify.all", json!({"scope": "results"}), root);
    assert_eq!(codes(&v["issues"]), ["solver-version-mismatch"]);
    let words = v["issues"][0]["message"].as_str().unwrap();
    assert!(!words.contains(['{', '}']), "{words}");
    assert_eq!(ok("solve.run", json!({}), root), a);
    let v = ok("verify.all", json!({"scope": "results"}), root);
    assert_eq!(codes(&v["issues"]), Vec::<&str>::new());
}

/// `model.results.json` beside `model.ifc` (PR 4.6): it reads back, belongs to the bytes of
/// that model and to the run, and every `GlobalId` in it is a product of the model.
#[test]
fn the_results_for_a_program_that_draws() {
    for name in ["house-a", "house-b"] {
        let dir = project(name, |_| {});
        let root = dir.path();
        ok("loads.build", json!({}), root);
        let before = ok("export.all", json!({}), root);
        assert_eq!(released(&before), ["model.ifc", "model.loads.json"]);
        assert!(left_out(&before).is_empty(), "{name}: nothing to leave out");
        let run = ok("solve.run", json!({}), root)["run"].clone();
        let dry = call("export.all", json!({}), root, true).result.unwrap();
        let m = ok("export.all", json!({}), root);
        assert_eq!((&dry["files"], &dry["run_id"]), (&m["files"], &run));
        let files = ["model.ifc", "model.loads.json", "model.results.json"];
        assert_eq!(released(&m), files, "{name}");
        assert_eq!((&m["run_id"], left_out(&m).len()), (&run, 0));
        let solver = json!({
            "name": "sikkatu-solve",
            "version": sikkatu_model::results::SOLVER,
            "second": null,
        });
        assert_eq!(m["solver"], solver);
        // The checks of the release have looked at the analysis.
        let looked = m["verify"]["checks_run"].as_array().unwrap();
        assert!(looked.contains(&json!("results")), "{name}: {looked:?}");

        let f = drawn(root);
        assert_eq!(f.format, "sikkatu-model-results");
        assert_eq!((f.version, run.as_str()), (1, Some(f.run.as_str())));
        let ifc = fs::read(root.join("out/model.ifc")).unwrap();
        assert_eq!(f.model.sha256, sha256_hex(&ifc), "{name}");
        let count = json!({"bars": f.bars.len(), "slabs": f.slabs.len(), "piles": f.piles.len()});
        assert_eq!(m["counts"]["results"], count, "{name}");
        let census = sikkatu_ifc::read_census(&ifc).unwrap();
        let mut named: Vec<&String> = f.elements.keys().collect();
        named.extend(f.bars.iter().map(|b| &b.on));
        named.extend(f.slabs.iter().map(|s| &s.on));
        named.extend(f.piles.iter().map(|q| &q.on));
        named.extend(f.summary.iter().filter_map(|s| s.on.as_ref()));
        for g in named {
            assert!(census.guids.contains(g), "{name}: {g} is not in model.ifc");
        }
        assert!(f.summary.len() >= 6 && f.summary.iter().all(|s| !s.bad));
        // The piles of the loads are of the same run.
        let text = fs::read_to_string(root.join("out/model.loads.json")).unwrap();
        let loads: LoadsFile = serde_json::from_str(&text).unwrap();
        assert_eq!(loads.run.as_ref(), Some(&f.run), "{name}");
        for q in &f.piles {
            let up: Vec<_> = q.kn.iter().map(|v| v[2]).collect();
            assert_eq!(loads.elements[&q.on].kn, up, "{name}");
        }
    }
}

/// What cannot be believed is not drawn: files of a run that do not belong together, and an
/// analysis another program does not agree with.
#[test]
fn an_analysis_that_cannot_be_believed_stays_out() {
    let dir = with_suanpan("suanpan-answers");
    let root = dir.path();
    let run = ok("solve.run", json!({}), root)["run"].clone();
    let m = ok("export.all", json!({}), root);
    assert_eq!(m["solver"]["second"], "suanPan 4.4.0");
    let says = |f: &ResultsFile| f.summary.iter().any(|s| s.text.contains("suanPan 4.4.0"));
    assert!(says(&drawn(root)));

    let forces = root
        .join("runs")
        .join(run.as_str().unwrap())
        .join("forces.json");
    let good = fs::read_to_string(&forces).unwrap();
    fs::write(&forces, format!("{good} ")).unwrap();
    let m = ok("export.all", json!({}), root);
    assert_eq!(m["left_out"][0]["code"], "stale-results");
    assert!(!root.join("out/model.results.json").exists());
    fs::write(&forces, good).unwrap();
    assert_eq!(released(&ok("export.all", json!({}), root)).len(), 3);

    name_suanpan(root, "suanpan-wrong");
    ok("solve.run", json!({}), root);
    let m = ok("export.all", json!({}), root);
    assert_eq!(m["left_out"][0]["code"], "solvers-differ");
    assert_eq!(released(&m).len(), 2);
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

    // The house may be looked at all the same: the file says it first, and where.
    ok("export.all", json!({}), root);
    let f = drawn(root);
    let first = &f.summary[0];
    assert_eq!(first.text, a["issues"][0]["message"].as_str().unwrap());
    let pile = &f.elements[first.on.as_ref().unwrap()];
    assert!(first.bad && pile.id == "pil-26", "{first:?}");
    let check = &pile.checks[0];
    assert!(check.value.0 > check.limit.0, "{check:?}");
    assert!(f.summary[1..].iter().all(|s| !s.bad));
    assert_eq!(ok("export.all", json!({}), root)["verify"]["errors"], 1);
}

/// A house with its loads that asks the stand-in `suanpan` for a second calculation.
fn with_suanpan(suanpan: &str) -> tempfile::TempDir {
    let dir = project("house-a", |_| {});
    ok("loads.build", json!({}), dir.path());
    name_suanpan(dir.path(), suanpan);
    dir
}

/// Names `suanpan` in `inputs/local/tools.json`: a stand-in of `tests/stub/`, or as it is.
fn name_suanpan(root: &Path, suanpan: &str) {
    use std::os::unix::fs::PermissionsExt;
    let stub = tests_dir().join("stub").join(suanpan);
    let name = if stub.is_file() {
        stub.canonicalize().unwrap().display().to_string()
    } else {
        suanpan.to_string()
    };
    let file = root.join("inputs/local/tools.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, json!({ "suanpan": name }).to_string()).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn a_house_is_calculated_twice() {
    let dir = with_suanpan("suanpan-answers");
    let root = dir.path();
    let a = ok("solve.run", json!({}), root);
    let second = &a["second"];
    assert_eq!(second["program"], "suanPan 4.4.0");
    assert_eq!(second["result"], "agrees", "{second}");
    let apart = second["apart_pct"].as_object().unwrap();
    let kinds: Vec<&str> = apart.keys().map(String::as_str).collect();
    assert_eq!(
        kinds,
        ["axial", "bending", "down", "piles", "slabs", "sways"]
    );
    assert!(apart["piles"].as_f64().unwrap() < 0.1, "{second}");
    assert!(apart["sways"].as_f64().unwrap() < 0.1, "{second}");
    assert_eq!(a["issues"], json!([]));

    // It is no part of the run: the name and the files of the first calculation stay.
    let run = root.join("runs").join(a["run"].as_str().unwrap());
    let golden = fs::read_to_string(tests_dir().join("solve/house-a.results.json")).unwrap();
    assert_eq!(
        fs::read_to_string(run.join("results.json")).unwrap(),
        golden
    );
    // Its own folder holds the model, the words of the program and one file of its answers, and
    // the same of the house pushed in its modes.
    let mut left: Vec<String> = fs::read_dir(run.join("suanpan"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    let loads = ["answers.txt", "log.txt", "model.sp"];
    let sways = ["sways.answers.txt", "sways.log.txt", "sways.sp"];
    assert_eq!(left, [loads, sways].concat());
    for (kept, found) in [
        ("house-a.suanpan.txt", "answers.txt"),
        ("house-a.sways.txt", "sways.answers.txt"),
    ] {
        let kept = fs::read_to_string(tests_dir().join("solve").join(kept)).unwrap();
        assert_eq!(
            fs::read_to_string(run.join("suanpan").join(found)).unwrap(),
            kept
        );
    }

    // Both side by side, the word of it in the summary and in the status.
    let part = ok("runs.get", json!({"part": "second"}), root)["second"].clone();
    let whole: Second = serde_json::from_value(part).unwrap();
    assert_eq!(whole.agrees(), Some(true));
    assert_eq!(whole.compared.len(), 6);
    assert!(whole.compared.iter().all(|c| c.places > 20), "{whole:?}");
    assert_eq!(&ok("runs.get", json!({}), root)["second"], second);
    let status = ok("project.status", json!({}), root);
    assert_eq!(status["analysis"]["second"], "agrees");
    let v = ok("verify.all", json!({"scope": "results"}), root);
    assert_eq!(codes(&v["issues"]), Vec::<&str>::new());

    // A dry run starts no program; it finds what stands there.
    fs::remove_file(run.join("suanpan/log.txt")).unwrap();
    let dry = call("solve.run", json!({}), root, true);
    assert_eq!(&dry.result.unwrap()["second"], second);
    assert!(!run.join("suanpan/log.txt").exists());
}

/// Two programs that do not agree: one of them is wrong, and the user hears it.
#[test]
fn a_house_that_comes_out_otherwise() {
    let dir = with_suanpan("suanpan-wrong");
    let root = dir.path();
    let a = ok("solve.run", json!({}), root);
    assert_eq!(a["second"]["result"], "differs");
    assert_eq!(codes(&a["issues"]), ["solvers-differ"]);
    let issue = &a["issues"][0];
    assert_eq!(issue["severity"], "error");
    let kinds: Vec<&str> = issue["data"]["compared"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["what"].as_str())
        .collect();
    assert_eq!(kinds, ["pile", "down", "sway"]);
    let words = issue["message"].as_str().unwrap();
    assert!(words.contains("suanPan 4.4.0"), "{words}");
    assert!(!words.contains(['{', '}']), "{words}");
    let status = ok("project.status", json!({}), root);
    assert_eq!(status["analysis"]["second"], "differs");
}

/// A second program that is not there, stops on an error or gives another house takes nothing
/// from the first calculation.
#[test]
fn a_second_calculation_that_does_not_work_out() {
    let dir = with_suanpan("suanpan-error");
    let root = dir.path();
    let why = |suanpan: &str| -> (Value, Second) {
        name_suanpan(root, suanpan);
        let a = ok("solve.run", json!({}), root);
        assert_eq!(a["second"]["result"], "failed", "{a}");
        assert_eq!(codes(&a["issues"]), ["second-solver-failed"]);
        assert_eq!(a["issues"][0]["severity"], "warning");
        let part = ok("runs.get", json!({"part": "second"}), root)["second"].clone();
        (a, serde_json::from_value(part).unwrap())
    };
    let (a, s) = why("suanpan-error");
    let no = s.failed.unwrap();
    assert_eq!(no.why, Why::Error);
    assert!(no.detail.starts_with("Error code 7"), "{}", no.detail);
    assert_eq!(s.program, "suanPan 4.4.0");
    let (b, s) = why("no/such/suanPan");
    let no = s.failed.unwrap();
    assert_eq!(
        (no.why, no.detail.as_str()),
        (Why::Start, "no/such/suanPan")
    );
    assert_eq!((&a["run"], &a["summary"]), (&b["run"], &b["summary"]));

    // `off`: no second calculation; what an earlier one has left stays.
    let run = root.join("runs").join(a["run"].as_str().unwrap());
    fs::remove_file(run.join("second.json")).unwrap();
    name_suanpan(root, "off");
    let a = ok("solve.run", json!({}), root);
    assert_eq!((&a["second"], &a["issues"]), (&Value::Null, &json!([])));
    assert!(!run.join("second.json").exists());

    // Settings others may read are refused, as for an export.
    use std::os::unix::fs::PermissionsExt;
    let file = root.join("inputs/local/tools.json");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let r = call("solve.run", json!({}), root, false);
    assert_eq!(refusal(&r), ("op-failed".into(), json!("tools-json-mode")));
}

/// A caller who asks the call to stop stops suanPan as well (PR 6.7).
#[test]
fn a_second_calculation_stops_on_request() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let own = tempfile::tempdir().unwrap();
    let program = own.path().join("suanPan");
    fs::write(&program, "#!/bin/sh\ntouch \"$0.began\"\nsleep 60\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let dir = with_suanpan(&program.display().to_string());
    let root = dir.path();

    let stop = Arc::new(AtomicBool::new(false));
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.stop = Some(Arc::clone(&stop));
    let mut c = Call::new("solve.run");
    c.project = Some(root.display().to_string());
    let began = own.path().join("suanPan.began");
    let start = std::time::Instant::now();
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            while !began.exists() && start.elapsed().as_secs() < 50 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            stop.store(true, Ordering::Relaxed);
        });
        dispatch(&c, &e)
    });
    assert_eq!(refusal(&r), ("op-failed".into(), json!("stopped")));
    assert!(start.elapsed().as_secs() < 50, "it was waited for");
    // The first calculation is there all the same.
    let list = ok("runs.list", json!({}), root)["runs"].clone();
    assert_eq!(list[0]["fresh"], true);
    assert_eq!(ok("runs.get", json!({}), root)["second"], Value::Null);
}

/// A program that never ends is stopped, and answers of an earlier run are not taken for its
/// own.
#[test]
fn a_second_calculation_has_limits() {
    use sikkatu_ops::second::{calculate, LIMITS};
    use std::os::unix::fs::PermissionsExt;
    let model = from_json_str(
        &fs::read_to_string(tests_dir().join("fixtures/house-a/project.json")).unwrap(),
    );
    let mut model = model.unwrap();
    model.loads = sikkatu_struct::build_loads(&model, 1).unwrap().0;
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str()).unwrap();
    let deck = sikkatu_solve::analyse_twice(&model, norms).unwrap().1;
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let stub = |name: &str| tests_dir().join("stub").join(name);
    let no = || false;
    let good = calculate(&stub("suanpan-answers"), &work, &deck, &LIMITS, &no).unwrap();
    assert_eq!(good.agrees(), Some(true), "{good:?}");

    let program = |name: &str, body: &str| {
        let p = dir.path().join(name);
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let small = sikkatu_verify::run::Limits {
        time: std::time::Duration::from_secs(1),
        ..LIMITS
    };
    let of = |name: &str, body: &str| {
        let s = calculate(&program(name, body), &work, &deck, &small, &no).unwrap();
        assert!(s.compared.is_empty());
        s.failed.unwrap()
    };
    let no = of("hang", "sleep 60");
    assert_eq!((no.why, no.detail.as_str()), (Why::Time, "1"));
    // It says nothing and writes nothing: the first answer it owes is missing.
    let no = of("idle", "exit 0");
    assert_eq!(no.why, Why::Answer);
    assert!(no.detail.starts_with("R1-U"), "{}", no.detail);
    let no = of("crash", "kill -11 $$");
    assert_eq!((no.why, no.detail.as_str()), (Why::Error, "signal"));
    let no = of("leave", "exit 3");
    assert_eq!((no.why, no.detail.as_str()), (Why::Error, "exit 3"));
}
