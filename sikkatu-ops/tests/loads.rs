// SPDX-License-Identifier: AGPL-3.0-or-later
//! `loads.build` on whole projects (PR 4.3): the answer, snow and walls the user has to
//! name, the gate of a stale frame, the short form of a case and the file for a program that
//! draws the loads.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::loads_file::{LoadShape, LoadsFile};
use sikkatu_model::{from_json_str, Load, LoadWhat, Project, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Reply, Store};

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
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000043").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-02-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = run(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// A sample as a project of its own, changed before it is stored.
fn project(name: &str, change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(fixtures().join(format!("{name}/project.json"))).unwrap();
    let mut p = from_json_str(&text).unwrap();
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    dir
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

/// Nobody can say where the house stands but by its country.
fn somewhere_in_russia(p: &mut Project) {
    p.site.utm_origin = None;
    p.geology.piles.clear();
    for b in &mut p.geology.boreholes {
        (b.lat, b.lon) = (None, None);
    }
    p.design_settings.country = Some("ru".into());
}

#[test]
fn the_answer_gives_the_weight_of_the_house() {
    let dir = project("house-a", |_| {});
    let a = ok("loads.build", json!({}), dir.path());
    let cases = a["cases"].as_array().unwrap();
    let kn: Vec<f64> = cases
        .iter()
        .map(|c| c["total_kn"].as_f64().unwrap())
        .collect();
    assert_eq!(kn, [758.6, 394.6, 66.1, 108.0, 63.5]);
    assert_eq!(cases[0]["id"], "lc-1");
    assert_eq!(a["house_t"], 124.3);
    assert_eq!(a["concrete_m3"], 30.9);
    assert_eq!(a["on_ground_t"], 0.8);
    // Six combinations of two short cases a state and a duration, and the weight alone.
    assert_eq!(a["combinations"], 18);
    // Thailand has no snow, and the blocks came with the plan: nothing to ask.
    assert_eq!(a["snow"], json!({"ground_kpa": 0.0}));
    let walls = json!({"of": [{"material": "AAC block G2", "density_kg_m3": 600.0}]});
    assert_eq!(a["walls"], walls);
    let p = model(dir.path());
    assert_eq!(p.loads.cases.len(), 5);
    assert_eq!(json!(p.loads.heaviest), a["heaviest"]);
    // The pile nearest to its limit: what comes to it beside what it may carry.
    let h = p.loads.heaviest.as_ref().unwrap();
    let (gets, may) = (h.pile_t.unwrap().0, h.pile_allow_t.unwrap().0);
    assert!(gets > 0.0 && gets < may, "{a}");
    // What each column brings to the foundation, by its axes.
    let columns = a["columns"].as_array().unwrap();
    assert_eq!(columns.len(), p.structure.columns.len());
    assert_eq!(columns[0]["axes"], "1/\u{410}");
    let t = |c: &Value| c["t"].as_f64().unwrap();
    let most = columns.iter().map(t).fold(0.0, f64::max);
    assert_eq!(a["heaviest"]["column_t"], most);
    for c in columns {
        let id = c["id"].as_str().unwrap();
        let at = json!({"pointer": format!("/loads/at_foot/{id}")});
        assert_eq!(ok("model.get", at, dir.path())["value"], c["t"]);
    }
    let by = p.loads.cases[0].origin.as_ref().unwrap();
    assert_eq!((by.op.get(), by.rule.as_str()), (2, "loads.build"));
    let v = ok("verify.all", json!({}), dir.path());
    assert_eq!(v["issues"], json!([]), "{v}");
    let ran = v["checks_run"].as_array().unwrap();
    assert!(ran.contains(&json!("stale-loads")), "{v}");
    // The same call gives the same loads, but for the line that made them.
    ok("loads.build", json!({}), dir.path());
    let bare = |p: &Project| {
        let mut l = p.loads.clone();
        l.cases.iter_mut().for_each(|c| c.origin = None);
        l
    };
    assert_eq!(bare(&model(dir.path())), bare(&p));
}

/// A case by its id comes without its hundreds of loads; the pointer gives them.
#[test]
fn a_case_in_short() {
    let dir = project("house-a", |_| {});
    ok("loads.build", json!({}), dir.path());
    let p = model(dir.path());
    let v = ok("model.get", json!({"id": "lc-2"}), dir.path());
    assert_eq!(v["pointer"], "/loads/cases/1");
    assert_eq!(v["value"]["total_t"], 40.2);
    let short = &v["value"]["loads"];
    assert_eq!(short["count"], p.loads.cases[1].loads.len());
    let sum: f64 = short["kn"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((sum - 394.6).abs() < 0.3, "{short}");
    let of = |w: LoadWhat| -> f64 {
        let all = p.loads.cases[1].loads.iter().filter(|l| l.what() == w);
        (all.map(Load::kn).sum::<f64>() * 10.0).round() / 10.0
    };
    assert_eq!(short["kn"]["wall"], of(LoadWhat::Wall));
    assert!(
        v.to_string().len() < 4000,
        "a tool answer the model reads whole"
    );
    let all = ok(
        "model.get",
        json!({"pointer": "/loads/cases/1/loads"}),
        dir.path(),
    );
    assert_eq!(
        all["value"].as_array().unwrap().len(),
        p.loads.cases[1].loads.len()
    );
}

/// Where snow may fall the user has to say how much: the frame comes with a note, the loads
/// wait; the answer makes the frame stale, and the next one bears the snow.
#[test]
fn snow_the_user_has_to_name() {
    let dir = project("house-a", somewhere_in_russia);
    let d = dir.path();
    let a = ok("struct.derive", json!({}), d);
    let note = a["snow"]["note"].as_str().unwrap();
    assert!(note.contains("site.set") && note.contains("snow"), "{a}");
    let e = run("loads.build", json!({}), d).error.unwrap();
    assert_eq!(
        (e.code.as_str(), &e.data["reason"]),
        ("op-failed", &json!("loads-no-snow"))
    );
    assert_eq!(e.issues[0].code.as_str(), "norm-data-missing");
    let e = run(
        "site.set",
        json!({"snow": {"region": 9}, "quote": "nine"}),
        d,
    );
    assert_eq!(e.error.unwrap().data["path"], "/snow/region");
    let args = json!({"snow": {"region": 3}, "quote": "third snow region"});
    assert_eq!(ok("site.set", args, d)["facts_added"], json!(["site.snow"]));
    // The frame was made without snow.
    let e = run("loads.build", json!({}), d).error.unwrap();
    assert_eq!(e.code.as_str(), "checks-blocked");
    assert_eq!(
        e.issues[0].data.as_ref().unwrap()["changed"],
        json!(["site"])
    );
    let a = ok("struct.derive", json!({}), d);
    let snow = json!({"ground_kpa": 1.5, "region": 3});
    assert_eq!(a["snow"], snow);
    let a = ok("loads.build", json!({}), d);
    assert_eq!(a["snow"], snow);
    assert_eq!(a["cases"][4]["gamma_f"], 1.4);
    // None falls there: said, not guessed.
    ok(
        "site.set",
        json!({"snow": {"kpa": 0}, "quote": "it never snows"}),
        d,
    );
    ok("struct.derive", json!({}), d);
    let a = ok("loads.build", json!({}), d);
    assert_eq!(a["snow"], json!({"ground_kpa": 0.0, "region": null}));
    assert_eq!(a["cases"][4]["gamma_f"], 1.3);
}

/// Two gables in the fourth snow region: the snow has a case for each way it lies, and each but
/// the first says whose place it takes. The house goes the whole way to the file for a drawing
/// program, which a reader of its first version refuses rather than add the snow up.
#[test]
fn snow_lies_one_way_at_a_time() {
    let dir = project("house-b", somewhere_in_russia);
    let d = dir.path();
    let args = json!({"snow": {"region": 4}, "quote": "fourth snow region"});
    ok("site.set", args, d);
    ok("struct.derive", json!({}), d);
    let a = ok("loads.build", json!({}), d);
    let cases = a["cases"].as_array().unwrap();
    assert!(cases.len() > 6, "{a}");
    for (i, c) in cases.iter().enumerate() {
        let stands = if i > 4 { json!("lc-5") } else { Value::Null };
        assert_eq!(
            (&c["id"], &c["instead_of"]),
            (&json!(format!("lc-{}", i + 1)), &stands)
        );
    }
    // The same snow, carried from slope to slope: on slopes alike the sums are alike.
    let kn = |i: usize| cases[i]["total_kn"].as_f64().unwrap();
    assert!(
        (5..cases.len()).all(|i| kn(i) > 0.7 * kn(4) && kn(i) < 1.3 * kn(4)),
        "{a}"
    );
    // A column of the way down to the ground counts it once.
    let feet: f64 = a["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["t"].as_f64().unwrap())
        .sum();
    let all: f64 = (0..4).map(kn).sum::<f64>() + 1.25 * kn(4);
    assert!(feet * 9.81 < all, "{feet} t of {all} kN");
    let p = model(d);
    assert_eq!(p.meta.next_id["lc"], cases.len() as u64 + 1);
    ok("solve.run", json!({}), d);
    let r = ok("design.run", json!({}), d);
    assert_eq!(r["issues"], json!([]), "{r}");
    let v = ok("verify.all", json!({}), d);
    let bad = v["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["severity"] == "error");
    assert_eq!(bad.count(), 0, "{v}");
    ok("export.all", json!({}), d);
    for file in ["model.loads.json", "model.results.json"] {
        let text = fs::read_to_string(d.join("out").join(file)).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["version"], 2, "{file}");
        let said = v["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["instead_of"] == "lc-5");
        assert_eq!(said.count(), cases.len() - 5, "{file}");
        let factors = v["combinations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| &c["factors"]);
        for f in factors {
            let snow = f.as_array().unwrap()[4..]
                .iter()
                .filter(|f| f.as_f64() != Some(0.0));
            assert!(snow.count() <= 1, "{file}: {f}");
        }
    }
    // No snow there after all: the other ways go, and the file is the plain one again.
    let args = json!({"snow": {"kpa": 0}, "quote": "it never snows"});
    ok("site.set", args, d);
    ok("struct.derive", json!({}), d);
    let a = ok("loads.build", json!({}), d);
    assert_eq!(a["cases"].as_array().unwrap().len(), 5);
}

/// What the walls are built of stays for the next call; loads built before go with the old
/// frame, and brick makes a heavier house on more piles or longer ones.
#[test]
fn walls_the_user_names() {
    let dir = project("house-a", |p| {
        sikkatu_struct::build_walls(p, sikkatu_model::Masonry::HollowBlock, 1);
        p.design_settings.walls = None;
    });
    let d = dir.path();
    let a = ok("struct.derive", json!({}), d);
    let note = a["walls"]["note"].as_str().unwrap();
    assert!(note.contains("aac") && note.contains("brick"), "{a}");
    let light = ok("loads.build", json!({}), d);
    assert_eq!(light["walls"]["note"], json!(note));
    let a = ok("struct.derive", json!({"walls": "brick"}), d);
    assert_eq!(a["loads_removed"], true);
    assert!(a["walls"].get("note").is_none(), "{a}");
    assert_eq!(a["walls"]["of"][0]["density_kg_m3"], 1800.0);
    let heavy = ok("loads.build", json!({}), d);
    assert!(heavy["house_t"].as_f64() > light["house_t"].as_f64());
    assert_eq!(heavy["house_t"], heavy["house_t_if"]["brick"]);
    let a = ok("struct.derive", json!({}), d);
    assert_eq!(a["walls"]["of"][0]["density_kg_m3"], 1800.0, "it stays");
    let r = run("struct.derive", json!({"walls": "straw"}), d);
    assert_eq!(r.error.unwrap().code.as_str(), "bad-args");
}

/// Without a report of the ground there is no foundation, and still the loads say what the
/// columns bring down: whoever drills asks for it first.
#[test]
fn loads_before_the_boreholes() {
    let dir = project("house-a", |p| {
        p.geology.boreholes.clear();
        p.geology.piles.clear();
        p.geology.shallow.clear();
        p.structure = Default::default();
        p.lib.sections.clear();
    });
    let d = dir.path();
    assert_eq!(ok("struct.derive", json!({}), d)["geology_missing"], true);
    let a = ok("loads.build", json!({}), d);
    assert!(a["heaviest"]["column_t"].as_f64().unwrap() > 5.0, "{a}");
    assert!(a["heaviest"].get("pile").is_none(), "{a}");
    let columns = a["columns"].as_array().unwrap();
    assert_eq!(columns.len(), model(d).structure.columns.len());
    assert!(
        a["on_ground_t"].as_f64().unwrap() > 5.0,
        "the walls downstairs: {a}"
    );
}

#[test]
fn no_loads_without_a_frame() {
    let dir = project("house-a", |p| {
        p.structure = Default::default();
        p.lib.sections.clear();
    });
    let e = run("loads.build", json!({}), dir.path()).error.unwrap();
    assert_eq!(
        (e.code.as_str(), &e.data["reason"]),
        ("op-failed", &json!("loads-no-frame"))
    );
}

/// `model.loads.json` beside `model.ifc`: it reads back, belongs to the bytes of that model,
/// every `GlobalId` in it is a product of the model, every load names the numbers it is made
/// with, and its sums are those of the cases.
#[test]
fn the_file_for_a_program_that_draws() {
    for name in ["house-a", "house-b"] {
        let dir = project(name, |_| {});
        let d = dir.path();
        ok("loads.build", json!({}), d);
        let m = ok("export.all", json!({}), d);
        let files: Vec<&str> = m["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap())
            .filter(|f| !f.starts_with("schedules/"))
            .collect();
        let mut want = vec!["model.ifc", "model.loads.json"];
        if model(d).site.utm_origin.is_some() {
            want.push("model.kml");
        }
        assert_eq!(files, want, "{name}");
        let text = fs::read_to_string(d.join("out/model.loads.json")).unwrap();
        let f: LoadsFile = serde_json::from_str(&text).unwrap();
        assert_eq!(f.to_text().unwrap(), text, "{name}");
        assert_eq!((f.format.as_str(), f.version), ("sikkatu-loads", 1));
        let ifc = fs::read(d.join("out/model.ifc")).unwrap();
        assert_eq!(f.model.sha256, sikkatu_model::sha256_hex(&ifc), "{name}");
        assert_eq!(m["counts"]["loads"]["loads"], f.loads.len(), "{name}");

        let guids: BTreeSet<String> = sikkatu_ifc::read_census(&ifc)
            .unwrap()
            .guids
            .into_iter()
            .collect();
        let mut named: Vec<&String> = f.elements.keys().collect();
        named.extend(f.loads.iter().map(|l| &l.on));
        named.extend(f.loads.iter().filter_map(|l| l.from.as_ref()));
        named.extend(f.surfaces.iter().map(|s| &s.on));
        named.extend(f.passes.iter().flat_map(|x| [&x.from, &x.to]));
        for g in named {
            assert!(guids.contains(g), "{name}: {g} is not in model.ifc");
        }

        let p = model(d);
        for (i, c) in f.cases.iter().enumerate() {
            let of = f.loads.iter().filter(|l| l.case == c.id);
            let sum: f64 = of.map(|l| l.kn.0).sum();
            let n = p.loads.cases[i].loads.len() as f64;
            assert!(
                (sum - c.total_kn.0).abs() < 0.05 + 0.005 * n,
                "{name} {}",
                c.id
            );
            // All of it comes to the piles.
            let piles = f.elements.values().filter(|e| e.id.starts_with("pil-"));
            let down: f64 = piles.map(|e| e.kn[i].0).sum();
            assert!((down - c.total_kn.0).abs() < 0.5, "{name} {}: {down}", c.id);
            assert!(!f.names.is_empty() && !c.name.is_empty());
        }
        // What lies on the roof is what its beams get.
        let sum = |case: &str, what: LoadWhat| -> (f64, f64) {
            let lies = f
                .surfaces
                .iter()
                .filter(|s| s.case.as_str() == case && s.what == what);
            let gets = f
                .loads
                .iter()
                .filter(|l| l.case.as_str() == case && l.what == what);
            (lies.map(|s| s.kn.0).sum(), gets.map(|l| l.kn.0).sum())
        };
        for (case, what) in [("lc-3", LoadWhat::Roof), ("lc-5", LoadWhat::Repair)] {
            let (lies, gets) = sum(case, what);
            assert!(
                lies > 0.0 && (lies - gets).abs() < 1.0,
                "{name}: {lies} {gets}"
            );
        }
        // Every load says what it is made of; an even one stands there as it is.
        let values = |case: &str| {
            &f.cases
                .iter()
                .find(|c| c.id.as_str() == case)
                .unwrap()
                .values
        };
        for l in &f.loads {
            let of: Vec<_> = l
                .values
                .iter()
                .map(|i| &values(l.case.as_str())[*i])
                .collect();
            assert!(!of.is_empty(), "{name}: {l:?}");
            assert!(of.iter().all(|v| v.what == l.what), "{name}: {l:?}");
            let even = [LoadWhat::Floor, LoadWhat::Ceiling, LoadWhat::People];
            if l.kind == LoadShape::Area && even.contains(&l.what) {
                let kpa: Vec<f64> = of.iter().map(|v| v.value.0).collect();
                assert_eq!(kpa, [l.kpa.unwrap().0], "{name}: {l:?}");
            }
        }
        for s in &f.surfaces {
            assert!(!s.values.is_empty(), "{name}: {s:?}");
        }
        // Every part says where it is, a pile what it may carry: more than comes to it.
        for e in f.elements.values() {
            let kn: f64 = e.kn.iter().map(|v| v.0).sum();
            assert!(e.axes.is_some() && !e.storey.is_empty(), "{name}: {e:?}");
            match e.allow_kn {
                Some(may) => assert!(kn > 0.0 && kn < may.0, "{name}: {e:?}"),
                None => assert!(!e.id.starts_with("pil-"), "{name}: {e:?}"),
            }
        }
        let kinds: BTreeSet<LoadShape> = f.loads.iter().map(|l| l.kind).collect();
        assert!(kinds.contains(&LoadShape::Height), "{name}");
        for l in &f.loads {
            let points = match l.kind {
                LoadShape::Area => 3..,
                LoadShape::Line | LoadShape::Height => 2..,
                LoadShape::Point => 1..,
            };
            assert!(points.contains(&l.points.len()), "{name}: {l:?}");
        }
        // The combinations are the cases times their factors.
        let c = f
            .combinations
            .iter()
            .max_by(|a, b| a.total_kn.0.total_cmp(&b.total_kn.0));
        let c = c.unwrap();
        assert_eq!((c.state.as_str(), c.duration.as_str()), ("ULS", "full"));
        let sum: f64 = c
            .factors
            .iter()
            .zip(&f.cases)
            .map(|(k, x)| k.0 * x.total_kn.0)
            .sum();
        assert!((sum - c.total_kn.0).abs() < 0.06, "{name}");
    }
    // Without loads the model goes out without them.
    let dir = project("house-a", |_| {});
    let m = ok("export.all", json!({}), dir.path());
    let files = m["files"].as_array().unwrap().iter();
    let files = files.filter_map(|f| f["path"].as_str());
    let files: Vec<&str> = files.filter(|f| !f.starts_with("schedules/")).collect();
    assert_eq!(files, ["model.ifc", "model.kml"]);
}
