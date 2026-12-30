// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a house is made of, asked in the conversation (`quantities.get`) and released as files
//! (`export.all`, PR 5.5): with the bars of a design and without them, with the numbers of the
//! owner, alone and beside the model; and the bars nobody is to buy.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Project};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};
use tempfile::TempDir;

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn call(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("a test".into());
    c.llm = Some("off".into());
    dispatch(&c, &Env::new(Actor::User, Channel::Cli))
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = call(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The refusal of a call: its code, the word for the reason and all it says.
fn refused(op: &str, args: Value, project: &Path) -> (Value, Value) {
    let v: Value = serde_json::from_str(&call(op, args, project).to_json()).unwrap();
    assert_eq!(v["error"]["code"], "op-failed", "{v}");
    (v["error"]["data"]["reason"].clone(), v["error"].clone())
}

/// `house-a` as a project of its own.
fn house() -> TempDir {
    house_with(|_| ())
}

/// The same, changed.
fn house_with(change: impl Fn(&mut Project)) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(tests_dir().join("fixtures/house-a/project.json")).unwrap();
    let mut model = from_json_str(&text).unwrap();
    change(&mut model);
    Store::create(dir.path(), &model).unwrap();
    dir
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let there = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy(&e.path(), &there);
        } else {
            fs::copy(e.path(), there).unwrap();
        }
    }
}

/// The same with its loads, its analysis and its bars: made once, a copy for each test.
fn with_bars() -> TempDir {
    static MADE: OnceLock<TempDir> = OnceLock::new();
    let made = MADE.get_or_init(|| {
        let dir = house();
        for op in ["loads.build", "solve.run", "design.run"] {
            ok(op, json!({}), dir.path());
        }
        dir
    });
    let dir = tempfile::tempdir().unwrap();
    copy(made.path(), dir.path());
    dir
}

/// A file of the design of a project, changed.
fn spoil(root: &Path, file: &str, change: impl Fn(&mut Value)) {
    let runs = fs::read_dir(root.join("runs")).unwrap();
    let run = runs.map(|e| e.unwrap().path());
    let run = run.filter(|p| {
        p.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("design-")
    });
    let run = run.last().unwrap();
    let path = run.join(file);
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    change(&mut v);
    fs::write(path, v.to_string()).unwrap();
    // As if it had been so from the beginning: a run of an earlier version has no hashes.
    let made = run.join("made.json");
    let mut v: Value = serde_json::from_str(&fs::read_to_string(&made).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("files");
    fs::write(made, v.to_string()).unwrap();
}

/// Every file under `dir` with its bytes.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(d) = open.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                open.push(p);
            } else {
                let name = p.strip_prefix(dir).unwrap().to_string_lossy().to_string();
                out.insert(name, fs::read(&p).unwrap());
            }
        }
    }
    out
}

fn paths(manifest: &Value) -> Vec<&str> {
    let all = manifest["files"].as_array().unwrap().iter();
    all.map(|f| f["path"].as_str().unwrap()).collect()
}

/// The schedules of `house-a` without those of its bars.
const PLAIN: [&str; 10] = [
    "schedules/buy.csv",
    "schedules/pours.csv",
    "schedules/concrete.csv",
    "schedules/formwork.csv",
    "schedules/piles.csv",
    "schedules/walls.csv",
    "schedules/openings.csv",
    "schedules/roof.csv",
    "schedules/areas.csv",
    "schedules/rooms.csv",
];
const OF_BARS: [&str; 7] = [
    "schedules/order.csv",
    "schedules/rebar.csv",
    "schedules/rebar_pours.csv",
    "schedules/rebar_steel.csv",
    "schedules/rebar_shapes.csv",
    "schedules/cutlist.csv",
    "schedules/rebar.abs",
];

#[test]
fn a_question_gets_the_quantities() {
    let dir = house();
    let root = dir.path();
    // Before there are bars: everything but them, and it is said.
    let a = ok("quantities.get", json!({}), root);
    assert_eq!(
        (&a["design"], &a["concrete_m3"]),
        (&Value::Null, &json!(39.87))
    );
    assert_eq!(a["pours"].as_array().unwrap().len(), 7);
    assert!(a.get("steel_kg").is_none() && a["pours"][0].get("steel_kg").is_none());
    assert!(a["note"].as_str().unwrap().contains("design.run"), "{a}");
    assert_eq!(a["buy"][0]["what"], "concrete");
    assert_eq!(a["buy"][0]["order"], 43.5);
    for part in ["order", "rebar", "rebar_steel", "rebar_shapes", "cutlist"] {
        let (why, _) = refused("quantities.get", json!({"part": part}), root);
        assert_eq!(why, "schedules-no-bars", "{part}");
    }
    let a = ok("quantities.get", json!({"part": "areas"}), root);
    assert_eq!(a["areas"][0]["gfa_m2"], 72.52);
    let r = call("quantities.get", json!({"part": "beams"}), root);
    assert_eq!(r.error.unwrap().code.as_str(), "bad-args");

    // With them: what they weigh, and which to tie before each pour.
    let dir = with_bars();
    let root = dir.path();
    let a = ok("quantities.get", json!({}), root);
    assert!(a["design"].as_str().unwrap().starts_with("design-"));
    assert_eq!((&a["steel_kg"], a.get("note")), (&json!(3173.1), None));
    let kg = |a: &Value| -> f64 {
        let all = a["pours"].as_array().unwrap().iter();
        all.map(|p| p["steel_kg"].as_f64().unwrap()).sum()
    };
    assert!((kg(&a) - 3173.1).abs() < 0.5, "{a}");
    let a = ok("quantities.get", json!({"part": "pours"}), root);
    let tie = a["tie"].as_object().unwrap();
    assert_eq!(
        tie.keys().collect::<Vec<_>>(),
        ["1", "2", "3", "4", "5", "6", "7"]
    );
    let bars = ok("quantities.get", json!({"part": "rebar"}), root);
    let of = |rows: &Value, pos: u64| -> u64 {
        let all = rows.as_array().unwrap().iter().filter(|r| r["pos"] == pos);
        all.map(|r| r["count"].as_u64().unwrap()).sum()
    };
    // Position 1, the long bars of the baskets, goes in before the first pour alone.
    assert_eq!(tie["1"][0], json!([1, of(&bars["rebar"], 1)]));
}

/// The numbers only the owner knows: asked for once each, with the file for them; taken from it
/// with where they are from; a file nobody can read is named.
#[test]
fn the_owner_tells_the_rest() {
    let dir = house();
    let root = dir.path();
    let more = || ok("quantities.get", json!({"part": "more"}), root);
    let a = more();
    assert_eq!(a["more"], json!([]));
    let open = a["open"].as_array().unwrap();
    let names: Vec<&str> = open.iter().map(|o| o["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "bed_m",
            "blinding_m",
            "blocks_in_m2",
            "blocks_lost_part",
            "dig_side_m",
            "mortar_m3_in_m2",
            "swell_part",
            "wire_part"
        ]
    );
    assert!(open
        .iter()
        .all(|o| !o["for"].as_array().unwrap().is_empty()));
    assert_eq!(a["file"]["path"], "inputs/local/th-quantities.json");

    // The form it gives is the one it reads.
    let mut file = a["file"]["is"].clone();
    for (name, v) in [("blocks_in_m2", 8.33), ("blocks_lost_part", 0.05)] {
        file["values"][name] = json!({"v": v, "source": "the maker"});
    }
    let values = file["values"].as_object_mut().unwrap();
    values.retain(|name, _| name.starts_with("blocks"));
    let path = root.join("inputs/local/th-quantities.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, file.to_string()).unwrap();
    let a = more();
    let blocks = &a["more"][0];
    // 239.91 m2 of walls, by 8.33 and a twentieth more.
    assert_eq!(blocks["amount"], (239.91f64 * 8.33 * 1.05).ceil());
    assert!(
        blocks["source"].as_str().unwrap().contains("the maker"),
        "{a}"
    );
    assert_eq!(a["open"].as_array().unwrap().len(), 6);
    let m = ok("export.all", json!({"only": "schedules"}), root);
    assert!(paths(&m).contains(&"schedules/more.csv"));

    for text in [
        "{",
        r#"{"values": {"bed_m": {"v": -1, "source": "me"}}}"#,
        r#"{"values": {"bed_m": {"v": 1, "source": " "}}}"#,
        r#"{"values": {"bed": {"v": 1, "source": "me"}}}"#,
    ] {
        fs::write(&path, text).unwrap();
        let (why, e) = refused("quantities.get", json!({}), root);
        assert_eq!(why, "struct-local-file");
        assert!(
            e["message"]
                .as_str()
                .unwrap()
                .contains("th-quantities.json"),
            "{e}"
        );
    }

    // Where nobody knows the country the file it asks for is the one it reads, too.
    let dir = house_with(|p| {
        p.site.utm_origin = None;
        p.geology = Default::default();
    });
    let root = dir.path();
    let more = || ok("quantities.get", json!({"part": "more"}), root);
    let path = more()["file"]["path"].as_str().unwrap().to_string();
    assert_eq!(path, "inputs/local/xx-quantities.json");
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = r#"{"values": {"bed_m": {"v": 0.05, "source": "me"}}}"#;
    fs::write(&path, text).unwrap();
    assert_eq!(more()["more"].as_array().unwrap().len(), 1);
}

/// A release of the schedules alone: these and nothing else, twice the same to the last byte; it
/// reads back, and it is not of the house any more once the bars have changed.
#[test]
fn export_only_schedules_twice_the_same() {
    let dir = with_bars();
    let root = dir.path();
    let m = ok("export.all", json!({"only": "schedules"}), root);
    let mut want: Vec<&str> = PLAIN.into_iter().chain(OF_BARS).collect();
    want.push("schedules/quantities.xlsx");
    want.sort_unstable();
    let mut got = paths(&m);
    got.sort_unstable();
    assert_eq!(got, want);
    assert_eq!(
        (&m["options"]["only"], &m["left_out"]),
        (&json!("schedules"), &json!([]))
    );
    assert_eq!(m["quantities"]["steel_kg"], 3173.1);
    let first = tree(&root.join("out"));
    assert_eq!(first.len(), want.len() + 1);
    ok("export.all", json!({"only": "schedules"}), root);
    assert_eq!(tree(&root.join("out")), first);

    // A CSV file opens as a table: with a mark of its letters, by the signs of its language.
    let text = String::from_utf8(first["schedules/concrete.csv"].clone()).unwrap();
    assert!(text.starts_with("\u{feff}mark;kind;grade;"), "{text}");
    assert!(text.contains(";39,870;"), "{text}");

    let v = ok("verify.all", json!({"scope": "export"}), root);
    assert_eq!(v["checks_run"], json!(["schema", "export"]));
    assert_eq!(v["issues"], json!([]));
    let fresh = || ok("out.list", json!({}), root)["fresh"].clone();
    assert_eq!(fresh(), true);
    // The rafters push the beams: other bars are due.
    ok("roof.run", json!({}), root);
    assert_eq!(fresh(), false);
    ok("design.run", json!({}), root);
    assert_eq!(fresh(), false);
    let m = ok("export.all", json!({"only": "schedules"}), root);
    assert_eq!(fresh(), true);
    // The schedule of the rafters is one of them; their sheets are not.
    assert!(paths(&m).contains(&"schedules/rafters.csv"));
    assert!(paths(&m).iter().all(|p| p.starts_with("schedules/")));
}

/// The whole release: the model with the quantities of its elements, the schedules beside it, and
/// in the manifest what they sum up to, the runs it is made of and the checks of the bars; and
/// the model alone.
#[test]
fn a_release_has_the_schedules() {
    let dir = with_bars();
    let root = dir.path();
    let m = ok("export.all", json!({}), root);
    let all = paths(&m);
    assert_eq!(all[0], "model.ifc");
    for p in PLAIN.iter().chain(&OF_BARS) {
        assert!(all.contains(p), "{p}");
    }
    assert!(m["runs"]["design"].as_str().unwrap().starts_with("design-"));
    assert_eq!(m["runs"]["roof"], Value::Null);
    let ran = m["verify"]["checks_run"].as_array().unwrap();
    assert!(
        ran.contains(&json!("design")) && ran.contains(&json!("bars")),
        "{m}"
    );
    let ifc = fs::read_to_string(root.join("out/model.ifc")).unwrap();
    for set in [
        "Qto_BeamBaseQuantities",
        "Qto_WallBaseQuantities",
        "Qto_SpaceBaseQuantities",
    ] {
        assert!(ifc.contains(set), "{set}");
    }

    let m = ok("export.all", json!({"only": "ifc"}), root);
    assert!(paths(&m).iter().all(|p| !p.contains('/')), "{m}");
    // Its bars are in the model of the building.
    assert_eq!(m.get("quantities"), None);
    assert!(m["runs"]["design"].is_string());
    assert_eq!(ok("out.list", json!({}), root)["fresh"], true);

    // Without a design the schedules of the bars are left out, each with the reason.
    let dir = house();
    let m = ok("export.all", json!({}), dir.path());
    let all = paths(&m);
    assert!(PLAIN.iter().all(|p| all.contains(p)) && !OF_BARS.iter().any(|p| all.contains(p)));
    let left = m["left_out"].as_array().unwrap();
    let mut names: Vec<&str> = left.iter().map(|l| l["path"].as_str().unwrap()).collect();
    names.sort_unstable();
    // The model of the building is there, but for its bars.
    let mut want = [&["model.ifc"], &OF_BARS[..]].concat();
    want.sort_unstable();
    assert_eq!(names, want);
    assert!(left.iter().all(|l| l["code"] == "no-design"), "{m}");
}

/// A house with a terrace on the roof of each wing (PR 5.7): the schedules have what lies there, and
/// the parapets among the concrete of the storey they stand on, with marks and bars of their own
/// (PR 5.6).
#[test]
fn terraces_have_their_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let text = fs::read_to_string(tests_dir().join("rafters/b33.project.json")).unwrap();
    Store::create(root, &from_json_str(&text).unwrap()).unwrap();
    for op in ["loads.build", "solve.run", "design.run"] {
        ok(op, json!({}), root);
    }
    let a = ok("quantities.get", json!({}), root);
    let pours = a["pours"].as_array().unwrap();
    assert!(pours.iter().any(|p| p["pour"] == "floor_parapets"), "{a}");
    assert_eq!(a.get("note"), None);
    let a = ok("quantities.get", json!({"part": "rebar"}), root);
    let bars = a["rebar"].as_array().unwrap().iter();
    let bars: Vec<&Value> = bars.filter(|r| r["kind"] == "parapet").collect();
    let kg: f64 = bars.iter().map(|r| r["mass_kg"].as_f64().unwrap()).sum();
    assert!(kg > 200.0, "{kg}");
    let marks: BTreeSet<&str> = bars.iter().map(|r| r["mark"].as_str().unwrap()).collect();
    assert_eq!(marks, BTreeSet::from(["PW1", "PW2"]));
    let a = ok("quantities.get", json!({"part": "terraces"}), root);
    assert_eq!(a["terraces"].as_array().unwrap().len(), 18);
    assert_eq!(a.get("note"), None);

    let m = ok("export.all", json!({"only": "schedules"}), root);
    assert!(paths(&m).contains(&"schedules/terraces.csv"));
    assert_eq!(m["left_out"], json!([]));
    let v = ok("verify.all", json!({"scope": "export"}), root);
    assert_eq!(v["issues"], json!([]));
    // A house without terraces has no such schedule.
    let m = ok("export.all", json!({"only": "schedules"}), house().path());
    assert!(!paths(&m).contains(&"schedules/terraces.csv"));
}

/// No bar is longer than those the shops have: else there is no cutting list, and no schedules;
/// the model alone goes out all the same.
#[test]
fn bar_over_stock() {
    let dir = with_bars();
    let root = dir.path();
    spoil(root, "rebar.json", |v| {
        v["positions"][0]["length_mm"] = json!(12_050)
    });
    let (why, e) = refused("export.all", json!({}), root);
    assert_eq!(
        (why, &e["data"]["pos"]),
        (json!("bar-over-stock"), &json!(1))
    );
    let words = e["message"].as_str().unwrap();
    assert!(
        words.contains("12050") && words.contains("12000"),
        "{words}"
    );
    assert!(!root.join("out").exists());
    let (why, _) = refused("quantities.get", json!({"part": "cutlist"}), root);
    assert_eq!(why, "bar-over-stock");
    ok("export.all", json!({"only": "ifc"}), root);
}

/// Bars that a separate check finds too weak are in no schedule: nobody is to buy them.
#[test]
fn weak_bars_are_not_bought() {
    let dir = with_bars();
    let root = dir.path();
    spoil(root, "design.json", |v| {
        for c in v["columns"].as_array_mut().unwrap() {
            c["bars"]["d_mm"] = json!(6);
        }
    });
    let m = ok("export.all", json!({}), root);
    let left = m["left_out"].as_array().unwrap();
    // The schedules of the bars, and the bars of the model of the building.
    assert_eq!(left.len(), OF_BARS.len() + 1, "{m}");
    let last = &left[OF_BARS.len()];
    assert_eq!(
        (&last["path"], &last["part"]),
        (&json!("model.ifc"), &json!("rebar"))
    );
    let code = left[0]["code"].as_str().unwrap();
    assert!(
        ["util-over", "detailing-violation"].contains(&code),
        "{code}"
    );
    assert!(m["quantities"].get("steel_kg").is_none());
    let (why, e) = refused("quantities.get", json!({"part": "order"}), root);
    assert_eq!(
        (why, &e["issues"][0]["code"]),
        (json!("schedules-bars-wrong"), &json!(code))
    );
    let a = ok("quantities.get", json!({}), root);
    assert_eq!(a["design"], Value::Null);
    assert!(
        a["note"].as_str().unwrap().contains("design.iterate"),
        "{a}"
    );
}
