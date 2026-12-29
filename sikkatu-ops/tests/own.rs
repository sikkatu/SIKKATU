// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the user brings (PR 4.8), through `dispatch`: the plot from a map (`site.import`)
//! and from its paper (`site.corners`), and the heavy things of the house (`loads.extra`).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, LoadWhat, Mm, Project, RoofKind, Source, Timestamp, Uuid};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Journal, Reply, Store};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    let mut e = Env::new(Actor::User, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000048").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-03-01T00:00:00Z").unwrap();
    dispatch(&c, &e)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = run(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The code of a refusal and its reason.
fn refused(op: &str, args: Value, project: &Path) -> (String, String) {
    let r = run(op, args, project);
    let e = r.error.unwrap_or_else(|| panic!("{op} went through"));
    let reason = e.data["reason"].as_str().unwrap_or("").to_string();
    (e.code.as_str().to_string(), reason)
}

fn failed(reason: &str) -> (String, String) {
    ("op-failed".into(), reason.into())
}

fn bad(reason: &str) -> (String, String) {
    ("bad-args".into(), reason.into())
}

/// A sample as a project of its own, changed before it is stored.
fn project(name: &str, change: impl Fn(&mut Project)) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let from = repo().join(format!("tests/fixtures/{name}/project.json"));
    let mut p = from_json_str(&fs::read_to_string(from).unwrap()).unwrap();
    change(&mut p);
    Store::create(dir.path(), &p).unwrap();
    dir
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

/// A file of `tests/site` in `inputs/` of a project.
fn put(dir: &Path, name: &str) -> String {
    let rel = format!("inputs/{name}");
    fs::create_dir_all(dir.join("inputs")).unwrap();
    fs::copy(repo().join("tests/site").join(name), dir.join(&rel)).unwrap();
    rel
}

/// Every key of an answer and every number in it.
fn numbers(v: &Value, out: &mut Vec<f64>) {
    match v {
        Value::Number(n) => out.extend(n.as_f64()),
        Value::Array(a) => a.iter().for_each(|x| numbers(x, out)),
        Value::Object(o) => o.values().for_each(|x| numbers(x, out)),
        _ => {}
    }
}

/// A plot from a map: the answer tells its area, its sides and what they look to, and has no
/// coordinate; the plan can be made on it, and the drawing of it is a sketch.
#[test]
fn a_plot_from_a_map() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("p");
    ok("project.new", json!({"title": "t"}), &p);
    let file = put(&p, "g01.geojson");
    let a = ok("site.import", json!({"file": file}), &p);
    assert_eq!(
        (&a["format"], &a["country"]),
        (&json!("geojson"), &json!("th"))
    );
    let plot = &a["plot"];
    assert!(
        (plot["area_m2"].as_f64().unwrap() - 1472.0).abs() < 3.0,
        "{a}"
    );
    assert_eq!(
        (&plot["zone"], &plot["corners"]),
        (&json!("47N"), &json!(5))
    );
    assert_eq!(a["corners_dropped"], 1);
    assert_eq!(plot["sides"].as_array().unwrap().len(), 5);
    let facts = json!(["site.boundary", "site.north_angle_deg", "site.utm_origin"]);
    assert_eq!(a["facts_added"], facts);
    let mut all = Vec::new();
    numbers(&a, &mut all);
    let secret = |v: &f64| {
        [100.54, 13.73, 666.67, 1518.4, 666_670.0, 1_518_450.0]
            .iter()
            .any(|s| (v - s).abs() < s * 1e-4)
    };
    assert!(!all.iter().any(secret), "{a}");
    // The setbacks are the usual ones, one for each side.
    let m = model(&p);
    assert_eq!(m.site.setbacks.as_ref().unwrap().value.len(), 5);
    let Source::File {
        file: from,
        pointer,
    } = &m.site.utm_origin.as_ref().unwrap().source
    else {
        panic!("not of a file");
    };
    assert_eq!(
        (from.as_str(), pointer.as_str()),
        (file.as_str(), "/features/0/geometry")
    );

    // The line of the journal reads the blob, whatever became of the file.
    fs::remove_file(p.join(&file)).unwrap();
    let last = Journal::new(&p).lines().unwrap().last().unwrap().clone();
    let r = ok("ops.replay", json!({}), &p);
    assert_eq!(
        (&r["stopped"], &r["after"]),
        (&Value::Null, &json!(last.after)),
        "{r}"
    );

    // Drawn back, it is a sketch of the same plot: read, it leaves the place on the map.
    let drawing = a["drawing"].as_str().unwrap();
    assert_eq!(drawing, "inputs/plot.readback.dxf");
    ok("sketch.read", json!({"file": drawing}), &p);
    let q = model(&p);
    assert_eq!(q.site.utm_origin, m.site.utm_origin);
    let corners = |m: &Project| m.site.boundary.as_ref().unwrap().value.clone();
    assert_eq!(corners(&q), corners(&m));
    let north = |m: &Project| m.site.north_angle_deg.as_ref().unwrap().value.0;
    assert!((north(&q) - north(&m)).abs() < 0.06);
}

/// The area by the papers: a hand on a map misses it by a little and hears of it; by much it
/// is another plot, and nothing is written.
#[test]
fn a_contour_is_checked_against_the_papers() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("p");
    ok("project.new", json!({"title": "t"}), &p);
    let file = put(&p, "g02.geojson");
    let import = |area: f64| json!({"file": file, "area_m2": area});
    assert_eq!(
        refused("site.import", import(600.0), &p),
        failed("plot-area-map")
    );
    assert!(model(&p).site.boundary.is_none());
    let a = ok("site.import", import(1010.0), &p);
    assert!(a.get("notes").is_none(), "{a}");
    let a = ok("site.import", import(1100.0), &p);
    let note = a["notes"][0].as_str().unwrap();
    assert!(
        note.contains("1100") && note.contains("site.corners"),
        "{note}"
    );
    // What cannot be a call at all.
    assert_eq!(refused("site.import", json!({}), &p), bad("arg-missing"));
    let local = json!({"file": "inputs/local/llm.json"});
    assert_eq!(refused("site.import", local, &p), bad("file-path"));
    assert_eq!(refused("site.import", import(0.0), &p), bad("arg-range"));
    // Two contours in one file.
    let file = put(&p, "g04.kmz");
    assert_eq!(
        refused("site.import", json!({"file": file}), &p),
        failed("plot-which")
    );
    let a = ok("site.import", json!({"file": file, "pick": "Terreno"}), &p);
    assert_eq!((&a["name"], &a["contours"]), (&json!("Terreno"), &json!(2)));
    assert_eq!(a["was"]["area_m2"], 999.9, "{a}");
    for name in ["bad-multi.geojson", "bad-hole.geojson"] {
        let before = model(&p).site;
        let file = put(&p, name);
        let (code, reason) = refused("site.import", json!({"file": file}), &p);
        assert!(
            code == "op-failed" && reason.starts_with("plot-"),
            "{reason}"
        );
        assert_eq!(model(&p).site, before, "{name}");
    }
}

/// The corners of a paper and a contour of a map: the paper has the shape, the map the place.
#[test]
fn a_plot_from_a_paper() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("p");
    ok("project.new", json!({"title": "t"}), &p);
    // The rectangle of g02 in a grid of its own.
    let corner = |x: f64, y: f64| {
        let (s, c) = (0.503_69, 0.863_89);
        json!({"n": 470_000.0 + y * c - x * s, "e": 2_190_000.0 + x * c + y * s})
    };
    let table = [
        corner(0.0, 0.0),
        corner(0.0, 40.0),
        corner(25.0, 40.0),
        corner(25.0, 0.0),
    ];
    let paper = json!({"corners": table, "area_m2": 1000, "quote": "the extract of the registry"});
    let a = ok("site.corners", paper.clone(), &p);
    assert_eq!(a["plot"]["size_m"], json!([25.0, 40.0]));
    assert!(
        a["plot"].get("zone").is_none() && a.get("country").is_none(),
        "{a}"
    );
    let notes = a["notes"].as_array().unwrap();
    assert!(
        notes.len() == 1 && notes[0].as_str().unwrap().contains("only_place"),
        "{a}"
    );
    let file = put(&p, "g02.geojson");
    let a = ok("site.import", json!({"file": file, "only_place": true}), &p);
    assert_eq!(a["plot"]["size_m"], json!([25.0, 40.0]));
    assert_eq!(
        (&a["plot"]["zone"], &a["country"]),
        (&json!("37N"), &json!("ru"))
    );
    assert!(a["shares"].as_f64().unwrap() > 0.99, "{a}");
    assert_eq!(
        a["facts_added"],
        json!(["site.north_angle_deg", "site.utm_origin"])
    );
    // The same table the other way round is a mirror: the answer asks.
    let mut turned = paper.clone();
    turned["corners"].as_array_mut().unwrap().reverse();
    let a = ok("site.corners", turned, &p);
    assert_eq!(a["notes"].as_array().unwrap().len(), 1, "{a}");
    assert_eq!(a["plot"]["zone"], "37N", "the place stays");

    // What a paper cannot say.
    let with = |key: &str, v: Value| {
        let mut args = paper.clone();
        args[key] = v;
        args
    };
    let refuse = |args: Value| refused("site.corners", args, &p);
    assert_eq!(refuse(with("area_m2", json!(1200))), failed("plot-area"));
    assert_eq!(refuse(with("zone", json!("37N"))), failed("plot-swapped"));
    assert_eq!(refuse(with("zone", json!("77"))), failed("plot-zone"));
    assert_eq!(refuse(with("sides", json!([]))), bad("plot-one-table"));
    assert_eq!(refuse(json!({"quote": "nothing"})), bad("plot-one-table"));
    assert_eq!(refuse(with("quote", json!(" "))), bad("arg-missing"));
    let sides = json!([
        {"bearing": "N 10 E", "length": 40}, {"bearing": "S 80 E", "length": 25},
        {"bearing": "S 10 W", "length": 40}, {"bearing": "N 80 W", "length": 25.04}
    ]);
    let a = ok(
        "site.corners",
        json!({"sides": sides, "quote": "the deed"}),
        &p,
    );
    assert_eq!(a["closing_gap_m"], 0.04);
}

/// Rooms drawn in the plot of a sketch keep their ground: a map gives them their place on the
/// Earth and no other contour.
#[test]
fn rooms_of_a_sketch_keep_their_plot() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("p");
    ok("project.new", json!({"title": "t"}), &p);
    let rect =
        |x: f64, y: f64, w: f64, d: f64| json!([[x, y], [x + w, y], [x + w, y + d], [x, y + d]]);
    let items = json!([
        {"layer": "SKT_PLOT", "points": rect(0.0, 0.0, 25_000.0, 40_000.0)},
        {"layer": "SKT_ROOM", "points": rect(5_000.0, 8_000.0, 6_000.0, 5_000.0)},
        {"layer": "SKT_LABEL", "points": [[8_000.0, 10_000.0]], "text": "Hall", "kind": "living"},
    ]);
    ok("sketch.add", json!({"items": items}), &p);
    let file = put(&p, "g02.geojson");
    let shape = json!({"file": file});
    assert_eq!(
        refused("site.import", shape, &p),
        failed("plot-over-sketch")
    );
    let corners =
        json!([{"n": 0, "e": 0}, {"n": 40, "e": 0}, {"n": 40, "e": 25}, {"n": 0, "e": 25}]);
    let paper = json!({"corners": corners, "quote": "the paper"});
    assert_eq!(
        refused("site.corners", paper, &p),
        failed("plot-over-sketch")
    );
    let a = ok("site.import", json!({"file": file, "only_place": true}), &p);
    assert_eq!(
        (&a["plot"]["zone"], &a["plot"]["size_m"]),
        (&json!("37N"), &json!([25.0, 40.0]))
    );
}

/// A tank of 1000 litres in a room upstairs: 10 kN more in `lc-2`, and on the piles too. Its
/// frame has to be made anew first: the piles were chosen without it.
#[test]
fn extra_loads_come_to_the_piles() {
    let dir = project("house-a", |_| {});
    let p = dir.path();
    ok("struct.derive", json!({}), p);
    let was = ok("loads.build", json!({}), p);
    let note = was["things"]["note"].as_str().unwrap();
    assert!(note.contains("loads.extra"), "{note}");
    let kn = |a: &Value| a["cases"][1]["total_kn"].as_f64().unwrap();
    let tank = json!({"kind": "water_tank", "litres": 1000, "room": "spc-9"});
    let add = json!({"add": [tank], "quote": "a tank of a ton in the bathroom upstairs"});
    let a = ok("loads.extra", add, p);
    assert_eq!(
        (&a["added"], &a["assumed"]),
        (&json!(["thg-1"]), &json!(["thg-1"]))
    );
    let t = &a["things"][0];
    assert_eq!(
        (&t["kg"], &t["room"]["id"]),
        (&json!(1030.0), &json!("spc-9"))
    );
    assert_eq!(t["presses_kg_m2"], 851.0);
    assert!(a["next"].as_str().unwrap().contains("struct.derive"), "{a}");
    // The loads wait for the frame.
    let r = run("loads.build", json!({}), p);
    assert_eq!(r.error.unwrap().code.as_str(), "checks-blocked");
    let a = ok("struct.derive", json!({}), p);
    assert_eq!(a["things"]["of"][0]["id"], "thg-1");
    assert!(a["things"].get("note").is_none(), "{a}");
    let a = ok("loads.build", json!({}), p);
    // The frame may be a little heavier itself, but that is `lc-1`.
    let more = kn(&a) - kn(&was);
    assert!((more - 10.1).abs() < 0.11, "{more}");
    let m = model(p);
    let things = m.loads.cases[1].loads.iter();
    let things: f64 = things
        .filter(|l| l.what() == LoadWhat::Thing)
        .map(|l| l.kn())
        .sum();
    assert!((things - 10.1043).abs() < 2e-3, "{things}");
    let v = ok("verify.all", json!({}), p);
    assert_eq!(v["issues"], json!([]), "{v}");
    ok("solve.run", json!({}), p);

    // It goes: the user has another one of two tons on the ground.
    let args = json!({"remove": ["thg-1"], "quote": "no tank upstairs"});
    let dry = {
        let mut c = Call::new("loads.extra");
        c.args = args.clone();
        c.project = Some(p.display().to_string());
        c.dry_run = true;
        c.reason = Some("test".into());
        dispatch(&c, &Env::new(Actor::User, Channel::Cli))
    };
    assert!(dry.ok, "{}", dry.to_json());
    let a = ok("loads.extra", args, p);
    assert_eq!(
        (&a["things"], &a["removed"]),
        (&json!([]), &json!(["thg-1"]))
    );
    let line = Journal::new(p).lines().unwrap().last().unwrap().clone();
    assert_eq!(serde_json::to_value(line.effect).unwrap(), "destructive");
    ok("struct.derive", json!({}), p);
    let a = ok("loads.build", json!({}), p);
    assert!((kn(&a) - kn(&was)).abs() < 0.11, "{a}");
    assert!(a["things"].get("note").is_none(), "the user was asked: {a}");
    // The number of a thing is not given out again.
    let add = json!({"add": [{"kind": "piano", "room": "spc-1"}], "quote": "a piano"});
    assert_eq!(ok("loads.extra", add, p)["added"], json!(["thg-2"]));
}

/// A thing nobody can place or weigh is refused, and nothing is written.
#[test]
fn extra_loads_that_are_not_taken() {
    let dir = project("house-a", |_| {});
    let p = dir.path();
    let before = model(p);
    let refuse = |t: Value| refused("loads.extra", json!({"add": [t], "quote": "said"}), p);
    assert_eq!(
        refuse(json!({"kind": "water_tank", "litres": 1000})),
        bad("thing-where")
    );
    let there = |mut t: Value| {
        t["room"] = json!("spc-9");
        t
    };
    assert_eq!(
        refuse(there(json!({"kind": "other"}))),
        failed("thing-mass")
    );
    assert_eq!(refuse(there(json!({"kind": "pool"}))), failed("thing-size"));
    let large = json!({"kind": "safe", "size_mm": [3500, 3500, 1000]});
    assert_eq!(refuse(there(large)), failed("things-no-place"));
    let gone = json!({"kind": "safe", "room": "spc-77"});
    assert_eq!(refuse(gone), failed("thing-no-such-room"));
    // The roof of the house is pitched: no tank on it, but panels.
    let up = json!({"kind": "water_tank", "on_roof": true});
    assert_eq!(refuse(up), failed("things-no-place"));
    assert_eq!(
        refuse(json!({"kind": "green_roof"})),
        failed("things-no-place")
    );
    let of_the_roof = json!({"kind": "solar_panels", "kg": 300});
    assert_eq!(refuse(of_the_roof), bad("arg-unknown"));
    let args = |v: Value| refused("loads.extra", v, p);
    assert_eq!(args(json!({"quote": "nothing"})), bad("arg-missing"));
    let both = json!({"none": true, "remove": ["thg-1"], "quote": "q"});
    assert_eq!(args(both), bad("arg-invalid"));
    let unknown = json!({"remove": ["thg-9"], "quote": "q"});
    assert_eq!(args(unknown), failed("thing-unknown"));
    // Only the time of the last call is new.
    let after = model(p);
    let block = |m: &Project| serde_json::to_value(m).unwrap();
    for (k, v) in block(&before).as_object().unwrap() {
        assert!(k == "meta" || v == &block(&after)[k], "{k} was written");
    }
    let a = ok(
        "loads.extra",
        json!({"add": [{"kind": "solar_panels"}], "quote": "panels"}),
        p,
    );
    assert_eq!(a["things"][0]["kg_m2"], 15.0, "{a}");
    // Nothing heavy: the user was asked, and nobody asks again.
    ok("loads.extra", json!({"none": true, "quote": "no"}), p);
    assert_eq!(model(p).design_settings.things, Some(Vec::new()));
    let a = ok("struct.derive", json!({}), p);
    assert_eq!(a["things"], json!({"of": []}));
}

/// Things are written down before there is a plan, in the rooms of the brief; the frame
/// refuses one whose room the plan has lost.
#[test]
fn extra_loads_before_the_plan() {
    let source = || Source::Assumption {
        reason: "test".into(),
    };
    let dir = project("house-a", |p| {
        let room = json!({
            "id": "spc-5", "kind": "bedroom", "name": "Bedroom 1", "level": "any",
            "area_m2": {"value": {"min": 9.0, "target": 12.0, "max": 16.0}, "source": source()},
            "adjacent": [],
        });
        p.brief.program = vec![serde_json::from_value(room).unwrap()];
        p.arch = Default::default();
        p.structure = Default::default();
        p.loads = Default::default();
    });
    let p = dir.path();
    let two = json!({"kind": "aquarium", "litres": 200, "room": "spc-5", "count": 2,
        "name": "a tank of fish"});
    let a = ok(
        "loads.extra",
        json!({"add": [two], "quote": "two tanks of fish"}),
        p,
    );
    assert_eq!(a["added"], json!(["thg-1", "thg-2"]));
    assert_eq!(a["things"][1]["name"], "a tank of fish");
    assert_eq!(a["things"][1]["room"]["name"], "Bedroom 1");
    assert!(a.get("next").is_none(), "there is no frame yet: {a}");
    // A plan without that room.
    let things = model(p).design_settings.things;
    let planned = project("house-a", |p| {
        let mut things = things.clone().unwrap();
        things[0].room = Some(sikkatu_model::SpcId::new(40));
        p.design_settings.things = Some(things);
        p.meta.next_id.insert("thg".into(), 3);
    });
    for op in ["struct.derive", "loads.build"] {
        let e = run(op, json!({}), planned.path()).error.unwrap();
        assert_eq!(e.data["reason"], "things-no-place", "{op}: {}", e.message);
        assert!(e.message.contains("thg-1") && e.message.contains("a tank of fish"));
    }
}

/// A tank on a flat roof stands over the largest room under it, and in the drawing.
#[test]
fn a_tank_on_the_flat_roof() {
    let dir = project("house-a", |p| {
        p.structure = Default::default();
        p.lib.sections.clear();
        p.loads = Default::default();
        let roof = &mut p.arch.roofs[0];
        roof.kind = RoofKind::Flat;
        for q in &mut roof.planes[0].points {
            q.2 = Mm(6200);
        }
    });
    let p = dir.path();
    let tank = json!({"kind": "water_tank", "litres": 2000, "on_roof": true});
    let grass = json!({"kind": "green_roof", "soil_mm": 100});
    let a = ok(
        "loads.extra",
        json!({"add": [tank, grass], "quote": "on the roof"}),
        p,
    );
    assert_eq!(a["things"][1]["kg_m2"], 210.0, "{a}");
    ok("struct.derive", json!({}), p);
    let a = ok("loads.build", json!({}), p);
    let of = a["things"]["of"].as_array().unwrap();
    assert_eq!(
        (&of[0]["on_roof"], &of[0]["kg"]),
        (&json!(true), &json!(2060.0))
    );
}

/// The house where it will stand (`out/model.kml`): its plot read back is the plot of the
/// project, the walls and the roof stand over it, and nothing goes below the ground; a facade
/// shows no joints of its walls. A house without a place on the map has no such file.
#[test]
fn the_house_on_the_earth() {
    use sikkatu_brief::plot::{file, take_map, Take};
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("p");
    ok("project.new", json!({"title": "t"}), &p);
    let from = put(&p, "g02.geojson");
    ok("site.import", json!({"file": from}), &p);
    // The plan of a sample on that plot. It is drawn for setbacks of 2 m; those of the country
    // the plot lies in are 3 m (PR 5.7).
    let mut plot = model(&p).site;
    for v in &mut plot.setbacks.as_mut().unwrap().value {
        assert_eq!(*v, Mm(3000));
        *v = Mm(2000);
    }
    let dir = project("house-a", |p| p.site = plot.clone());
    let p = dir.path();
    let m = ok("export.all", json!({}), p);
    let paths = |m: &Value| -> Vec<String> {
        let files = m["files"].as_array().unwrap().iter();
        files
            .map(|f| f["path"].as_str().unwrap().to_string())
            .filter(|f| !f.starts_with("schedules/"))
            .collect()
    };
    assert_eq!(paths(&m), ["model.ifc", "model.kml"]);
    let bytes = fs::read(p.join("out/model.kml")).unwrap();
    let (format, all) = file::read(&bytes).unwrap();
    assert_eq!(format, file::Format::Kml);
    let house = model(p);
    // The plot, two faces for each outside wall and each opening in one, both sides of the
    // planes of the roof and the edge round them (PR 5.7).
    let walls: Vec<&str> = {
        let outside = house.arch.walls.iter().filter(|w| w.external);
        outside.map(|w| w.id.as_str()).collect()
    };
    let host = |o: &&sikkatu_model::Opening| walls.contains(&o.host.as_str());
    let openings = house.arch.openings.iter().filter(host).count();
    use sikkatu_model::roof::{edges, slopes_of};
    let faces = |r: &sikkatu_model::Roof| {
        let slopes = slopes_of(r);
        let edge = edges(&slopes).into_iter().filter(|e| e.with.is_none());
        2 * slopes.len() + edge.count()
    };
    let roof: usize = house.arch.roofs.iter().map(faces).sum();
    assert_eq!(roof, 6);
    assert_eq!(all.len(), 1 + 2 * (walls.len() + openings) + roof);
    let mut again = house.clone();
    again.site = Default::default();
    let source = Source::Assumption {
        reason: "read back".into(),
    };
    take_map(&mut again, &all[0].ring, Take::Shape, source).unwrap();
    let corners = |p: &Project| p.site.boundary.as_ref().unwrap().value.clone();
    for (a, b) in corners(&again).iter().zip(corners(&house)) {
        assert!(
            (a.0 .0 - b.0 .0).abs() <= 2 && (a.1 .0 - b.1 .0).abs() <= 2,
            "{a:?} {b:?}"
        );
    }
    // Heights over the ground: from its line up to the ridge, some 7 m.
    let text = String::from_utf8(bytes).unwrap();
    let points = text.split("<coordinates>").skip(1);
    let points = points.flat_map(|c| c.split("</coordinates>").next().unwrap().split(' '));
    let up = points.map(|q| q.rsplit(',').next().unwrap().parse::<f64>().unwrap());
    let (lo, hi) = up.fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    assert!(lo == 0.0 && (6.5..8.5).contains(&hi), "{lo} {hi}");
    // The walls are drawn without the lines of their joints (PR 3.19).
    let wall = text.split("<Style id=\"wall\">").nth(1).unwrap();
    assert!(wall
        .split("</Style>")
        .next()
        .unwrap()
        .contains("<outline>0</outline>"));
    let dir = project("house-a", |p| p.site.utm_origin = None);
    assert_eq!(
        paths(&ok("export.all", json!({}), dir.path())),
        ["model.ifc"]
    );
}
