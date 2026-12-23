// SPDX-License-Identifier: AGPL-3.0-or-later
//! The operations of the sketch and the boreholes (PR 3.3) through `dispatch`: a sketch
//! read from `inputs/` is kept as a blob that the journal line names; a sketch with an
//! error writes nothing; `sketch.add` draws a sketch and `sketch.render` draws it back;
//! `geology.import` places the boreholes of `th-geo-01` around one borehole, refuses a
//! file with an error and a borehole without a place; files outside `inputs/` (and
//! `inputs/local/`) are never read; `verify.all` gives the findings of the inputs;
//! `sketch.remove` and `sketch.replace` (PR 3.13) take a room away with its labels by its
//! name or handle and draw in its place.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, sha256_hex, Project, Source, Timestamp, Uuid};
use sikkatu_ops::{dispatch, staging, Actor, Call, Channel, Env, Journal, Reply};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn clock() -> Timestamp {
    Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
}

fn uuid() -> Result<Uuid, String> {
    Uuid::parse("00000000-0000-4000-8000-000000000001").map_err(|e| e.to_string())
}

fn agent() -> Env<'static> {
    let mut e = Env::new(Actor::Agent, Channel::Cli);
    e.clock = clock;
    e.uuid = uuid;
    e
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    dispatch(&call(op, args, project), &agent())
}

fn reason(r: &Reply) -> Value {
    r.error.as_ref().map_or(Value::Null, |e| {
        e.data.get("reason").cloned().unwrap_or(Value::Null)
    })
}

fn new_project(dir: &Path) {
    let r = run("project.new", json!({"title": "t"}), dir);
    assert!(r.ok, "{}", r.to_json());
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

fn put(dir: &Path, rel: &str, from: &str) {
    let to = dir.join(rel);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy(repo().join(from), to).unwrap();
}

#[test]
fn a_sketch_is_read_from_a_blob_the_line_names() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    put(&p, "inputs/sketch.dxf", "tests/sketch/s01.dxf");
    let bytes = fs::read(p.join("inputs/sketch.dxf")).unwrap();
    let sha = sha256_hex(&bytes);

    // A dry run reads the file and keeps nothing.
    let mut dry = call("sketch.read", json!({"file": "inputs/sketch.dxf"}), &p);
    dry.dry_run = true;
    let r = dispatch(&dry, &agent());
    assert!(r.ok, "{}", r.to_json());
    assert!(!p.join("inputs/blobs").exists());

    let r = run("sketch.read", json!({"file": "inputs/sketch.dxf"}), &p);
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["sha256"], sha.as_str());
    assert_eq!(v["neighbours"].as_array().unwrap().len(), 8);
    assert_eq!(v["findings"], json!([]));
    assert!(p.join("inputs/blobs").join(sha.as_str()).is_file());
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.args["blob"], sha.as_str());
    assert_eq!(line.args["file"], "inputs/sketch.dxf");

    let m = model(&p);
    let b = m.site.boundary.as_ref().unwrap();
    assert!(matches!(&b.source, Source::Sketch { file, .. } if file == "inputs/sketch.dxf"));
    assert_eq!(m.meta.sketch.as_ref().unwrap().sha256, sha);
    assert!(m.brief.entry_side.is_some() && m.site.north_angle_deg.is_some());

    // The file changes; the readback is drawn from the blob the model names.
    put(&p, "inputs/sketch.dxf", "tests/sketch/s05.dxf");
    let r = run("sketch.render", json!({}), &p);
    assert!(r.ok, "{}", r.to_json());
    let back = fs::read(p.join("inputs/sketch.readback.dxf")).unwrap();
    let s = sikkatu_brief::sketch::read(&back).unwrap();
    assert_eq!(s.rooms.len(), 7);
}

/// A file sent to the server (PR 6.7) waits beside the projects and comes into the one whose
/// call names it, before the line is written.
#[test]
fn a_file_sent_ahead_comes_into_the_project_that_names_it() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let bytes = fs::read(repo().join("tests/sketch/s01.dxf")).unwrap();
    let sha = staging::put(d.path(), &bytes).unwrap();
    let own = p.join("inputs/blobs").join(sha.as_str());
    // The name the file had is only a name.
    let args = json!({"file": "inputs/plan.dxf", "blob": sha});

    // A dry run reads it where it waits.
    let mut dry = call("sketch.read", args.clone(), &p);
    dry.dry_run = true;
    let r = dispatch(&dry, &agent());
    assert!(r.ok, "{}", r.to_json());
    assert!(!own.exists());

    let r = run("sketch.read", args.clone(), &p);
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(fs::read(&own).unwrap(), bytes);
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(
        (&line.args["blob"], &line.args["file"]),
        (&args["blob"], &args["file"])
    );
    assert!(matches!(&model(&p).site.boundary.as_ref().unwrap().source,
        Source::Sketch { file, .. } if file == "inputs/plan.dxf"));
    // From here on the project needs nothing beside it.
    fs::remove_dir_all(d.path().join(staging::STAGING)).unwrap();
    assert!(run("sketch.read", args.clone(), &p).ok);

    let q = d.path().join("q");
    new_project(&q);
    let r = run("sketch.read", args, &q);
    assert_eq!(reason(&r), "blob-missing", "{}", r.to_json());
    // Every operation that takes a file takes one sent ahead, and none takes one longer
    // than its own limit.
    let long = staging::put(d.path(), &vec![b' '; 20 * 1024 * 1024 + 1]).unwrap();
    for op in ["sketch.read", "geology.import"] {
        let r = run(op, json!({"blob": long}), &q);
        assert_eq!(reason(&r), "file-too-big", "{}", r.to_json());
    }
    let pdf = staging::put(d.path(), b"%PDF-1.4").unwrap();
    let r = run("geology.read", json!({"blob": pdf}), &q);
    assert_eq!(r.error.as_ref().unwrap().code.as_str(), "llm-off");
    let kept: Vec<_> = fs::read_dir(q.join("inputs/blobs"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(kept, [pdf.as_str()]);
}

#[test]
fn a_sketch_with_an_error_writes_nothing() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let before = fs::read(p.join("project.json")).unwrap();
    for (name, code) in [
        ("s02", "sketch-units-suspect"),
        ("s03", "sketch-open-contour"),
        ("s04", "sketch-self-intersect"),
    ] {
        put(&p, "inputs/sketch.dxf", &format!("tests/sketch/{name}.dxf"));
        let r = run("sketch.read", json!({"file": "inputs/sketch.dxf"}), &p);
        assert_eq!(reason(&r), "sketch-invalid", "{name}");
        let e = r.error.unwrap();
        assert!(e.issues.iter().any(|i| i.code.as_str() == code), "{name}");
        assert_eq!(fs::read(p.join("project.json")).unwrap(), before, "{name}");
    }
    // Warnings go with the facts.
    put(&p, "inputs/sketch.dxf", "tests/sketch/s06.dxf");
    let r = run("sketch.read", json!({"file": "inputs/sketch.dxf"}), &p);
    assert!(r.ok, "{}", r.to_json());
    let found = &r.result.unwrap()["findings"];
    assert_eq!(found[0]["code"], "sketch-label-unknown");
    // No sketch yet, nothing to draw back.
    let q = d.path().join("q");
    new_project(&q);
    assert_eq!(reason(&run("sketch.render", json!({}), &q)), "sketch-none");
}

#[test]
fn files_outside_inputs_are_not_read() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    fs::create_dir_all(p.join("inputs/local")).unwrap();
    fs::write(p.join("inputs/local/llm.json"), "{\"key\": \"secret\"}").unwrap();
    for file in [
        "inputs/local/llm.json",
        "project.json",
        "inputs/../project.json",
        "/etc/passwd",
    ] {
        let r = run("sketch.read", json!({ "file": file }), &p);
        assert_eq!(reason(&r), "file-path", "{file}");
        assert!(!r.to_json().contains("secret"));
        let r = run("geology.import", json!({ "file": file }), &p);
        assert_eq!(reason(&r), "file-path", "{file}");
    }
    let r = run("sketch.read", json!({"file": "inputs/none.dxf"}), &p);
    assert_eq!(reason(&r), "file-missing");
}

#[test]
fn sketch_add_draws_the_sketch_of_the_agent() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    let items = json!([
        {"layer": "SKT_PLOT", "points": [[0, 0], [15000, 0], [15000, 20000], [0, 20000]]},
        {"layer": "SKT_ROOM", "points": [[3000, 3000], [9000, 3000], [9000, 8000], [3000, 8000]]},
        {"layer": "SKT_LABEL", "points": [[4000, 5000]], "text": "Living room"},
        {"layer": "SKT_ENTRY", "points": [[6000, 0]]}
    ]);
    let r = run("sketch.add", json!({ "items": items }), &p);
    assert!(r.ok, "{}", r.to_json());
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.args["base"], json!({"blob": null}));
    let first = fs::read(p.join("inputs/sketch.dxf")).unwrap();
    // A second call draws on the first sketch.
    let more = json!([
        {"layer": "SKT_ROOM", "points": [[9000, 3000], [13000, 3000], [13000, 8000], [9000, 8000]]},
        {"layer": "SKT_LABEL", "points": [[10000, 5000]], "text": "Kitchen"}
    ]);
    let r = run("sketch.add", json!({ "items": more }), &p);
    assert!(r.ok, "{}", r.to_json());
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.args["base"]["blob"], sha256_hex(&first).as_str());
    let m = model(&p);
    let kinds: Vec<String> = m
        .brief
        .program
        .iter()
        .filter(|r| matches!(r.area_m2.source, Source::Sketch { .. }))
        .map(|r| format!("{:?} {}", r.kind, r.area_m2.value.target.0))
        .collect();
    // The areas inside the walls: a partition between the two rooms, outside walls round.
    assert_eq!(kinds, ["Living 28.1", "Kitchen 18.5"]);
    let living = &m.brief.program[0];
    assert_eq!(living.adjacent.len(), 1);
    // A door drawn on the wall between them; a layer the sketch does not have is refused.
    let door = json!([{"layer": "SKT_DOOR", "points": [[9000, 5000], [9000, 5900]]}]);
    let r = run("sketch.add", json!({ "items": door }), &p);
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.unwrap()["findings"], json!([]));
    let bad = json!([{"layer": "SKT_ROOF", "points": [[0, 0], [900, 0]]}]);
    let r = run("sketch.add", json!({ "items": bad }), &p);
    assert_eq!(r.error.unwrap().data["path"], "/items/0/layer");
}

/// A call of the agent with the words of the user as its reason.
fn run_why(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = call(op, args, project);
    c.reason = Some("the user asked".into());
    dispatch(&c, &agent())
}

fn program(dir: &Path) -> Vec<String> {
    model(dir)
        .brief
        .program
        .iter()
        .filter(|r| matches!(r.area_m2.source, Source::Sketch { .. }))
        .map(|r| format!("{:?} {}", r.kind, r.area_m2.value.target.0))
        .collect()
}

#[test]
fn sketch_remove_and_replace_correct_what_was_drawn() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    // Nothing to take away yet.
    let target = json!([{"room": "Kitchen"}]);
    let r = run_why("sketch.remove", json!({ "items": target }), &p);
    assert_eq!(reason(&r), "sketch-none");
    let items = json!([
        {"layer": "SKT_PLOT", "points": [[0, 0], [15000, 0], [15000, 20000], [0, 20000]]},
        {"layer": "SKT_ROOM", "points": [[3000, 3000], [9000, 3000], [9000, 8000], [3000, 8000]]},
        {"layer": "SKT_LABEL", "points": [[4000, 5000]], "text": "Living room"},
        {"layer": "SKT_ROOM", "points": [[9000, 3000], [13000, 3000], [13000, 8000], [9000, 8000]]},
        {"layer": "SKT_LABEL", "points": [[10000, 5000]], "text": "Kitchen"},
        {"layer": "SKT_ROOM", "points": [[3000, 8000], [7000, 8000], [7000, 12000], [3000, 12000]]},
        {"layer": "SKT_LABEL", "points": [[4000, 10000]], "text": "Bedroom"},
        {"layer": "SKT_ROOM", "points": [[7000, 8000], [11000, 8000], [11000, 12000], [7000, 12000]]},
        {"layer": "SKT_LABEL", "points": [[8000, 10000]], "text": "Bedroom"},
        {"layer": "SKT_ENTRY", "points": [[6000, 0]]}
    ]);
    let r = run("sketch.add", json!({ "items": items }), &p);
    assert!(r.ok, "{}", r.to_json());
    let rooms = r.result.unwrap()["rooms"].clone();
    let before = fs::read(p.join("inputs/sketch.dxf")).unwrap();
    assert_eq!(
        program(&p),
        [
            "Living 28.4",
            "Kitchen 18.6",
            "Bedroom 14.8",
            "Bedroom 14.8"
        ]
    );

    // A destructive call: the agent gives the words of the user as its reason.
    let r = run("sketch.remove", json!({ "items": target }), &p);
    assert_eq!(reason(&r), "reason-required");
    // Unknown and doubtful names change nothing.
    let r = run_why("sketch.remove", json!({"items": [{"room": "Sauna"}]}), &p);
    assert_eq!(reason(&r), "sketch-target-unknown");
    let r = run_why("sketch.remove", json!({"items": [{"room": "bedroom"}]}), &p);
    assert_eq!(reason(&r), "sketch-target-many");
    let e = r.error.unwrap();
    assert_eq!(
        e.data["handles"],
        json!([rooms[2]["handle"], rooms[3]["handle"]])
    );
    assert!(
        e.message.contains(rooms[3]["handle"].as_str().unwrap()),
        "{}",
        e.message
    );
    let r = run_why("sketch.remove", json!({"items": [{"handle": "FFFF"}]}), &p);
    assert_eq!(reason(&r), "sketch-target-unknown");
    assert_eq!(fs::read(p.join("inputs/sketch.dxf")).unwrap(), before);

    // The kitchen by its name, the second bedroom by its handle: each with its label.
    let second = rooms[3]["handle"].clone();
    let r = run_why(
        "sketch.remove",
        json!({"items": [{"room": " kitchen "}, {"handle": second}]}),
        &p,
    );
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["removed"].as_array().unwrap().len(), 4, "{v}");
    assert_eq!(v["removed"][0], rooms[1]["handle"]);
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert_eq!(line.args["base"]["blob"], sha256_hex(&before).as_str());
    assert_eq!(program(&p), ["Living 28", "Bedroom 14.6"]);
    // The objects left keep their handles.
    let left: Vec<&str> = v["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["handle"].as_str().unwrap())
        .collect();
    assert_eq!(
        left,
        [
            rooms[0]["handle"].as_str().unwrap(),
            rooms[2]["handle"].as_str().unwrap()
        ]
    );

    // The living room drawn larger in its place, in one call.
    let larger = json!([
        {"layer": "SKT_ROOM", "points": [[1000, 3000], [9000, 3000], [9000, 8000], [1000, 8000]]},
        {"layer": "SKT_LABEL", "points": [[4000, 5000]], "text": "Living room"}
    ]);
    let r = run_why(
        "sketch.replace",
        json!({"target": {"room": "Living room"}, "items": larger}),
        &p,
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.unwrap()["removed"].as_array().unwrap().len(), 2);
    assert_eq!(program(&p), ["Living 37.6", "Bedroom 14.6"]);
    let r = run_why(
        "sketch.replace",
        json!({"target": {"room": "Living room", "handle": "1F"}, "items": larger}),
        &p,
    );
    assert_eq!(r.error.unwrap().data["path"], "/target/room");
}

#[test]
fn geology_import_places_th01_and_verify_finds_its_suspect_sample() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    put(&p, "inputs/geology.json", "tests/geology/th01/geology.json");
    // Latitude and longitude without an origin or a place: no position.
    let r = run("geology.import", json!({"file": "inputs/geology.json"}), &p);
    assert_eq!(reason(&r), "geology-no-position");
    let place = json!({"borehole": "bh-1", "x_mm": 12000, "y_mm": 25000});
    let r = run(
        "geology.import",
        json!({"file": "inputs/geology.json", "place": place}),
        &p,
    );
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["boreholes"], 4);
    assert_eq!(v["piles"], 8);
    assert_eq!(v["placed_by"], "place");
    assert_eq!(v["findings"].as_array().unwrap().len(), 1);
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert!(line.args["blob"].is_string());
    let m = model(&p);
    assert_eq!(m.geology.boreholes.len(), 4);
    assert_eq!(m.geology.boreholes[0].x_mm.0, 12000);
    assert_eq!(
        m.geology.boreholes[0].origin.as_ref().unwrap().rule,
        "geology.import"
    );
    let r = run("verify.all", json!({"scope": "input"}), &p);
    let codes: Vec<&str> = r
        .issues
        .as_ref()
        .unwrap()
        .iter()
        .map(|i| i.code.as_str())
        .collect();
    assert!(codes.contains(&"geology-n-suspect"), "{codes:?}");
    assert!(codes.contains(&"site-no-boundary"), "{codes:?}");

    // A file with an error writes nothing; the data may come inline.
    let g02: Value =
        serde_json::from_str(&fs::read_to_string(repo().join("tests/geology/g02.json")).unwrap())
            .unwrap();
    let before = fs::read(p.join("project.json")).unwrap();
    let r = run("geology.import", json!({ "data": g02 }), &p);
    assert_eq!(reason(&r), "geology-invalid");
    assert_eq!(fs::read(p.join("project.json")).unwrap(), before);
    let g01: Value =
        serde_json::from_str(&fs::read_to_string(repo().join("tests/geology/g01.json")).unwrap())
            .unwrap();
    let r = run("geology.import", json!({ "data": g01 }), &p);
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.unwrap()["placed_by"], "file");
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    assert!(line.args.get("data").is_none(), "{}", line.args);
    assert_eq!(model(&p).geology.boreholes.len(), 1);
}

/// PR 3.9: `geology.read` reads the PDF of a report with the recorded answers of the model
/// (`tests/geology/pdf/en.replay.json`) into `inputs/geology.draft.json` and a list of
/// discrepancies; the model does not change, the line names the blob of the PDF and the
/// two requests; without a model it is `llm-off`, a dry run keeps nothing; the draft,
/// once the user has placed its boreholes, is what `geology.import` takes, and the draft
/// is gone after it.
#[test]
fn geology_read_writes_a_draft_that_geology_import_takes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    new_project(&p);
    put(&p, "inputs/geology/en.pdf", "tests/geology/pdf/en.pdf");
    let before = fs::read(p.join("project.json")).unwrap();
    let replay = repo().join("tests/geology/pdf/en.replay.json");
    let read = |llm: &str, dry: bool| {
        let mut c = call("geology.read", json!({"file": "inputs/geology/en.pdf"}), &p);
        c.llm = Some(llm.to_string());
        c.dry_run = dry;
        dispatch(&c, &agent())
    };
    let draft = p.join("inputs/geology.draft.json");
    let r = read(&format!("replay:{}", replay.display()), true);
    assert!(r.ok, "{}", r.to_json());
    assert!(!draft.exists() && !p.join("inputs/blobs").exists());
    let r = read("off", false);
    assert_eq!(r.error.as_ref().unwrap().code.as_str(), "llm-off");
    assert!(!draft.exists());

    let r = read(&format!("replay:{}", replay.display()), false);
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.clone().unwrap();
    assert_eq!(
        (v["pages"].clone(), v["requests"].clone()),
        (json!(3), json!(2))
    );
    let kinds: Vec<&str> = v["discrepancies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        ["pi-mismatch", "assumed-sample-end", "assumed-sample-end"]
    );
    assert_eq!(v["flagged"].as_array().unwrap().len(), 2);
    let text = fs::read_to_string(&draft).unwrap();
    assert_eq!(
        v["draft_sha256"],
        json!(sha256_hex(text.as_bytes()).as_str())
    );
    assert_eq!(
        fs::read(p.join("project.json")).unwrap(),
        before,
        "the model stays"
    );
    let line = Journal::new(&p).lines().unwrap().pop().unwrap();
    let pdf = sha256_hex(&fs::read(p.join("inputs/geology/en.pdf")).unwrap());
    assert_eq!(line.args["blob"], json!(pdf.as_str()));
    assert_eq!(line.llm.len(), 2);
    let status = run("project.status", json!({}), &p).result.unwrap();
    assert_eq!(status["geology_draft"], json!(true));

    // The user says where the boreholes are; the draft goes in, and is gone.
    let mut f: Value = serde_json::from_str(&text).unwrap();
    for (i, b) in f["boreholes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        b["x_mm"] = json!(5000 + 10_000 * i as i64);
        b["y_mm"] = json!(5000);
    }
    fs::write(&draft, serde_json::to_string_pretty(&f).unwrap()).unwrap();
    let r = run(
        "geology.import",
        json!({"file": "inputs/geology.draft.json"}),
        &p,
    );
    assert!(r.ok, "{}", r.to_json());
    assert_eq!(r.result.as_ref().unwrap()["samples"], json!(8));
    let m = model(&p);
    assert_eq!(m.geology.boreholes[0].label.as_deref(), Some("B-1"));
    assert_eq!(
        m.geology.boreholes[0].samples[3].pen_mm.map(|x| x.0),
        Some(102)
    );
    assert!(!draft.exists());
    let status = run("project.status", json!({}), &p).result.unwrap();
    assert_eq!(status["geology_draft"], json!(false));
}
