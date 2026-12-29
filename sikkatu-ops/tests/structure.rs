// SPDX-License-Identifier: AGPL-3.0-or-later
//! `struct.derive` on whole projects (PR 4.2): the answer, what stays in
//! `design_settings`, the files of the project before the catalogue of the program, the
//! journal, and the refusals in words.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, FoundationKind, Project, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Reply, Store};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures")
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000042").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = run(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The reason of a refusal and the codes of its findings.
fn refused(args: Value, project: &Path) -> (String, Vec<String>) {
    let r = run("struct.derive", args, project);
    let e = r.error.expect("a refusal");
    assert_eq!(e.code.as_str(), "op-failed", "{e:?}");
    (
        e.data["reason"].as_str().unwrap_or("").to_string(),
        e.issues.iter().map(|i| i.code.to_string()).collect(),
    )
}

fn sample(name: &str) -> Project {
    let text = fs::read_to_string(fixtures().join(format!("{name}/project.json"))).unwrap();
    from_json_str(&text).unwrap()
}

/// The plan of a sample before its frame, with its local files when `local`.
fn planned(name: &str, local: bool, change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut p = sample(name);
    p.structure = Default::default();
    p.lib.sections.clear();
    p.lib.materials.truncate(3);
    for prefix in ["bem", "col", "ftg", "mat", "pil", "sec", "slb"] {
        let next = if prefix == "mat" { 4 } else { 1 };
        p.meta.next_id.insert(prefix.into(), next);
    }
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    if local {
        let to = dir.path().join("inputs/local");
        fs::create_dir_all(&to).unwrap();
        for e in fs::read_dir(fixtures().join(name).join("inputs/local")).unwrap() {
            let e = e.unwrap();
            fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
    dir
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

/// The project of the brief b01 as far as its confirmed summary, by operations alone, so
/// that its journal repeats.
fn briefed(dir: &Path) {
    ok("project.new", json!({"title": "b01"}), dir);
    let text = fs::read_to_string(fixtures().join("../briefs/b01.txt")).unwrap();
    ok("brief.parse", json!({"text": text.trim()}), dir);
    let s = ok("brief.summary", json!({}), dir);
    let args = json!({"summary_hash": s["summary_hash"], "owner_reply": "yes"});
    ok("brief.confirm", args, dir);
}

/// The frame without who made it: the samples were made by journal line 1.
fn bare(p: &Project) -> Value {
    let mut v = serde_json::to_value(&p.structure).unwrap();
    let o = v.as_object_mut().unwrap();
    o.remove("derived_from");
    for list in ["columns", "beams", "slabs", "footings", "piles"] {
        for x in o[list].as_array_mut().unwrap() {
            x.as_object_mut().unwrap().remove("origin");
        }
    }
    v
}

#[test]
fn the_frame_of_house_a_with_its_own_files() {
    let dir = planned("house-a", true, |_| {});
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(a["columns"], 12);
    assert_eq!(a["beams"], 34);
    assert_eq!(a["slabs"], 6);
    assert_eq!((&a["kept"], &a["gone"]), (&json!(0), &json!(0)));
    assert_eq!(a["country"]["code"], "th");
    assert_eq!(a["country"]["by"], "coordinates");
    assert!(a["country"].get("note").is_none(), "{a}");
    let f = &a["foundation"];
    assert_eq!((&f["kind"], &f["rule"]), (&json!("pile_caps"), &json!(5)));
    assert_eq!((&f["caps"], &f["grade_beams"]), (&json!(12), &json!(17)));
    assert_eq!(f["pile"], "T-22", "the pile of inputs/local/th-piles.json");
    assert!(f["reason"].as_str().unwrap().contains("36,3"), "{f}");
    let p = model(dir.path());
    assert_eq!(bare(&p), bare(&sample("house-a")));
    // Its frame passes every check, and the journal gives the same model again.
    let v = ok("verify.all", json!({}), dir.path());
    assert_eq!(v["issues"], json!([]), "{v}");
    // The landing of its stair lies on the wall of blocks. A panel of a factory does not hold it:
    // it stands on two posts, and the answer says so (PR 5.4).
    assert_eq!(a.get("landings"), None);
    let a = ok("struct.derive", json!({"walls": "rc_panel"}), dir.path());
    let posts = json!([{"id": "str-1", "posts": 2, "side_mm": 200}]);
    assert_eq!(a["landings"], posts);
    let v = ok("verify.all", json!({"scope": "struct"}), dir.path());
    assert_eq!(v["issues"], json!([]), "{v}");
}

/// Made again on the same plan nothing changes; with other piles the columns and the beams
/// keep their numbers.
#[test]
fn the_same_plan_keeps_every_element() {
    let dir = planned("house-a", true, |_| {});
    ok("struct.derive", json!({}), dir.path());
    let first = model(dir.path());
    let a = ok("struct.derive", json!({}), dir.path());
    let all = 12 + 34 + 6 + 29 + first.structure.piles.len();
    assert_eq!(
        (&a["kept"], &a["made"], &a["gone"]),
        (&json!(all), &json!(0), &json!(0))
    );
    assert_eq!(model(dir.path()).structure, first.structure);
    // The catalogue of the program after the files are gone: other piles.
    fs::remove_dir_all(dir.path().join("inputs/local")).unwrap();
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(a["foundation"]["pile"], "S-18");
    let now = model(dir.path());
    let ids = |p: &Project| -> Vec<String> {
        let s = &p.structure;
        let columns = s.columns.iter().map(|c| c.id.to_string());
        columns
            .chain(s.beams.iter().map(|b| b.id.to_string()))
            .collect()
    };
    assert_eq!(ids(&now), ids(&first));
}

/// The project of a brief from its first words: no plan yet, then a frame with materials
/// guessed by the language and without a foundation, then the report of a real site in
/// Thailand and the files of the project. Those are blobs of its journal: it repeats the
/// frame after they are gone.
#[test]
fn a_project_from_its_brief_to_its_piles() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("b01");
    briefed(&p);
    assert_eq!(refused(json!({}), &p), ("struct-no-plan".into(), vec![]));
    let run = ok("plan.generate", json!({}), &p)["run"].clone();
    ok("plan.apply", json!({"run": run, "candidate": "c1"}), &p);
    let a = ok("struct.derive", json!({}), &p);
    assert_eq!(a["geology_missing"], true, "{a}");
    let c = &a["country"];
    assert_eq!((&c["code"], &c["by"]), (&json!("ru"), &json!("language")));
    let note = c["note"].as_str().unwrap();
    assert!(note.contains("RU") && note.contains("country"), "{note}");
    let tests = fixtures().join("..");
    fs::create_dir_all(p.join("inputs/local")).unwrap();
    for (from, to) in [
        ("geology/th01/geology.json", "geology.json"),
        (
            "fixtures/house-a/inputs/local/th-materials.json",
            "local/th-materials.json",
        ),
        (
            "fixtures/house-a/inputs/local/th-piles.json",
            "local/th-piles.json",
        ),
        (
            "fixtures/house-a/inputs/local/th-rebar.json",
            "local/th-rebar.json",
        ),
    ] {
        fs::copy(tests.join(from), p.join("inputs").join(to)).unwrap();
    }
    let place = json!({"borehole": "bh-1", "x_mm": 5000, "y_mm": 6000});
    ok(
        "geology.import",
        json!({"file": "inputs/geology.json", "place": place}),
        &p,
    );
    // The boreholes say where the house stands.
    let a = ok("struct.derive", json!({}), &p);
    assert_eq!(a["country"], json!({"code": "th", "by": "coordinates"}));
    assert_eq!(a["foundation"]["pile"], "T-22", "{a}");
    assert_eq!(
        a["gone"], 0,
        "the frame is the same, the foundation new: {a}"
    );
    // The report advises spread foundations, and the answer says so.
    let note = a["foundation"]["note"].as_str().unwrap();
    assert!(note.contains("39"), "{note}");
    // The loads of the house on that frame (PR 4.3) are of the journal too.
    let a = ok("loads.build", json!({}), &p);
    assert!(a["house_t"].as_f64().unwrap() > 80.0, "{a}");
    assert!(
        a["walls"]["note"].as_str().unwrap().contains("walls"),
        "{a}"
    );
    // So is the choice of its bars (PR 5.2), of those in the file of the project.
    let stage = || ok("project.status", json!({}), &p)["stage"].clone();
    assert_eq!(stage(), "structure");
    ok("solve.run", json!({}), &p);
    assert_eq!(stage(), "analysis");
    let a = ok("design.run", json!({}), &p);
    assert_eq!(a["steel"]["ties"]["d_mm"], 10, "{a}");
    assert_eq!((stage(), &a["issues"]), (json!("design"), &json!([])));
    fs::remove_dir_all(p.join("inputs/local")).unwrap();
    fs::remove_file(p.join("inputs/geology.json")).unwrap();
    let last = Journal::new(&p).lines().unwrap().last().unwrap().clone();
    let r = ok("ops.replay", json!({}), &p);
    assert_eq!(r["stopped"], Value::Null, "{r}");
    assert_eq!(r["after"], json!(last.after));
}

/// What the user asked for stays for the next call, until the choice goes back to the
/// program.
#[test]
fn the_wish_of_the_user_stays() {
    let dir = planned("house-a", false, |_| {});
    let a = ok("struct.derive", json!({"foundation": "raft"}), dir.path());
    let f = &a["foundation"];
    assert_eq!((&f["kind"], &f["rule"]), (&json!("raft"), &json!(1)));
    assert_eq!(
        model(dir.path()).design_settings.foundation,
        Some(FoundationKind::Raft)
    );
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(a["foundation"]["rule"], 1);
    let a = ok("struct.derive", json!({"foundation": "auto"}), dir.path());
    assert_eq!(a["foundation"]["rule"], 5);
    assert_eq!(model(dir.path()).design_settings.foundation, None);
    // Against the ground of house-b the caps come with a warning in words.
    let dir = planned("house-b", false, |_| {});
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(
        (&a["foundation"]["kind"], &a["foundation"]["rule"]),
        (&json!("raft"), &json!(2))
    );
    let a = ok(
        "struct.derive",
        json!({"foundation": "pile_caps"}),
        dir.path(),
    );
    let f = &a["foundation"];
    assert_eq!((&f["kind"], &f["rule"]), (&json!("pile_caps"), &json!(1)));
    // The words of a wish against the ground, not those of a wish alone.
    let path = fixtures().join("../../data/texts_ru.json");
    let texts: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let said = texts["struct"]["asked_weak"].as_str().unwrap();
    let (head, _) = said.split_once("{bh}").unwrap();
    let reason = f["reason"].as_str().unwrap();
    assert!(reason.starts_with(&format!("{head}bh-1")), "{reason}");
}

#[test]
fn a_house_whose_country_is_not_known() {
    // No coordinates, no tables of piles in tons in the report, no language: common piles,
    // and the answer asks.
    let dir = planned("house-a", false, |p| {
        p.site.utm_origin = None;
        p.geology.piles.clear();
    });
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(a["country"]["code"], Value::Null, "{a}");
    let note = a["country"]["note"].as_str().unwrap();
    assert!(note.contains("country"), "{note}");
    // Once named, it stays.
    let a = ok("struct.derive", json!({"country": "ru"}), dir.path());
    assert_eq!(a["country"], json!({"code": "ru", "by": "asked"}));
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(a["country"], json!({"code": "ru", "by": "asked"}));
    assert_eq!(
        model(dir.path()).design_settings.country.as_deref(),
        Some("ru")
    );
    let r = run("struct.derive", json!({"country": "Russia"}), dir.path());
    assert_eq!(r.error.unwrap().code.as_str(), "bad-args");
}

#[test]
fn a_frame_without_a_report_and_far_from_the_boreholes() {
    let dir = planned("house-a", false, |p| {
        p.geology.boreholes.clear();
        p.geology.piles.clear();
        p.geology.shallow.clear();
    });
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(a["geology_missing"], true);
    assert_eq!(a["columns"], 12);
    assert!(a.get("foundation").is_none(), "{a}");
    let v = ok("verify.all", json!({}), dir.path());
    let codes: Vec<&str> = v["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["geology-missing"]);
    // The frame may be looked at all the same: the release counts what is missing.
    let m = ok("export.all", json!({}), dir.path());
    assert_eq!(m["verify"]["errors"], 1);
    let count = |class: &str| m["counts"]["ifc"]["products"][class].as_u64().unwrap_or(0);
    assert_eq!((count("IFCCOLUMN"), count("IFCPILE")), (12, 0), "{m}");
    // What to order it says once there is a foundation.
    let paths = |of: &str| -> Vec<&str> {
        let all = m[of].as_array().unwrap().iter();
        all.map(|f| f["path"].as_str().unwrap()).collect()
    };
    for name in ["buy", "pours", "concrete", "formwork"] {
        let name = format!("schedules/{name}.csv");
        assert!(paths("left_out").contains(&name.as_str()), "{m}");
    }
    assert!(paths("files").contains(&"schedules/rooms.csv"), "{m}");
    assert_eq!(m["left_out"][0]["code"], "geology-missing");
    assert_eq!(m["quantities"].get("concrete_m3"), None);
    let a = ok("quantities.get", json!({}), dir.path());
    assert!(!a["pours"].as_array().unwrap().is_empty());
    assert!(
        a["note"].as_str().unwrap().contains("geology.import"),
        "{a}"
    );
    let dir = planned("house-a", false, |p| {
        for b in &mut p.geology.boreholes {
            b.x_mm.0 += 60_000;
        }
    });
    let a = ok("struct.derive", json!({}), dir.path());
    assert_eq!(a["borehole_far"].as_array().unwrap().len(), 12);
}

#[test]
fn what_cannot_be_framed_is_said() {
    // Piles too weak for any column, and piles no depth of the report holds.
    let dir = planned("house-a", false, |_| {});
    let local = dir.path().join("inputs/local");
    fs::create_dir_all(&local).unwrap();
    let piles = |row: Value| {
        fs::write(
            local.join("th-piles.json"),
            json!({"piles": [row]}).to_string(),
        )
        .unwrap();
    };
    piles(
        json!({"id": "tiny", "side_mm": 100, "from_mm": 4000, "to_mm": 8000, "class": "B35", "maker_t": 1}),
    );
    let (reason, codes) = refused(json!({}), dir.path());
    assert_eq!(
        (reason.as_str(), codes),
        ("struct-no-pile", vec!["pile-cap-too-big".to_string()])
    );
    piles(json!({"id": "long", "side_mm": 220, "from_mm": 20000, "to_mm": 21000, "class": "B35"}));
    let (reason, codes) = refused(json!({}), dir.path());
    assert_eq!(
        (reason.as_str(), codes),
        ("struct-no-pile", vec!["pile-no-capacity".to_string()])
    );
    // A file that does not read is named.
    fs::write(local.join("th-piles.json"), "{").unwrap();
    let r = run("struct.derive", json!({}), dir.path());
    let e = r.error.unwrap();
    assert_eq!(e.data["reason"], "struct-local-file");
    assert!(
        e.message.contains("inputs/local/th-piles.json"),
        "{}",
        e.message
    );
}
