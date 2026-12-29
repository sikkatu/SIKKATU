// SPDX-License-Identifier: AGPL-3.0-or-later
//! The drawings of a release (PR 6.4): which there are, that a line of them leads to the element of
//! `model.ifc` it shows, that `setout.csv` goes with them, and that a drawing somebody has spoiled
//! is found by `verify.all`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_docs::arch::{leaves, opening_marks};
use sikkatu_ifc::ifc_map::{door_operation, door_panels, window_partitioning};
use sikkatu_model::{from_json_str, OpeningKind, Operation, Project};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Store};

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

fn house_a() -> Project {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let text = fs::read_to_string(tests.join("fixtures/house-a/project.json")).unwrap();
    from_json_str(&text).unwrap()
}

/// `house-a` as a project of its own.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    Store::create(dir.path(), &house_a()).unwrap();
    dir
}

fn paths(manifest: &Value) -> Vec<&str> {
    let files = manifest["files"].as_array().unwrap().iter();
    files.map(|f| f["path"].as_str().unwrap()).collect()
}

/// The names a drawing gives after `of` in the XDATA of what it shows.
fn told<'a>(dxf: &'a str, of: &str) -> BTreeSet<&'a str> {
    dxf.lines().filter_map(|l| l.strip_prefix(of)).collect()
}

#[test]
fn a_release_has_the_drawings_of_the_house() {
    let dir = project();
    let root = dir.path();
    let m = ok("export.all", json!({"only": "dxf"}), root);
    assert_eq!(
        paths(&m),
        [
            "drawings/A-01_plan-lvl-1.dxf",
            "drawings/A-02_plan-lvl-2.dxf",
            "drawings/A-10_roof.dxf",
            "drawings/A-20_sides-1.dxf",
            "drawings/A-30_sections-1.dxf",
            "drawings/A-31_sections-2.dxf",
            "drawings/A-40_doors-windows-1.dxf",
            "drawings/A-50_plot.dxf",
            "drawings/A-51_axes.dxf",
            "setout.csv",
        ]
    );
    assert_eq!(
        (&m["options"]["only"], &m["quantities"]),
        (&json!("dxf"), &Value::Null)
    );
    // Every drawing is counted, what it has by its layers and kinds.
    let counts = m["counts"]["dxf"].as_object().unwrap();
    assert_eq!(counts.len(), 9);
    let plan = &counts["drawings/A-01_plan-lvl-1.dxf"];
    assert!(
        plan["layers"]["DIM"]["DIMENSION"].as_u64().unwrap() > 30,
        "{plan}"
    );
    assert_eq!(plan["layers"]["FRAME"]["LWPOLYLINE"], 1);
    assert_eq!(plan["texts"].as_str().unwrap().len(), 64);
    // They read back, and one can build by them.
    let v = ok("verify.all", json!({"scope": "export"}), root);
    assert_eq!(
        (&v["checks_run"], &v["issues"]),
        (&json!(["schema", "export"]), &json!([]))
    );
    // Once more, the same bytes.
    let read = |m: &Value| -> Vec<Vec<u8>> {
        paths(m)
            .iter()
            .map(|p| fs::read(root.join("out").join(p)).unwrap())
            .collect()
    };
    let before = read(&m);
    let again = ok("export.all", json!({"only": "dxf"}), root);
    assert_eq!(read(&again), before);
    // The other parts have none of them.
    for part in ["ifc", "schedules"] {
        let m = ok("export.all", json!({"only": part}), root);
        let drawn = |p: &&str| p.starts_with("drawings/") || *p == "setout.csv";
        assert!(!paths(&m).iter().any(drawn), "{part}: {:?}", paths(&m));
        assert_eq!(m["counts"]["dxf"], Value::Null, "{part}");
    }
}

/// A text as a file of the model has it: letters that are not ASCII by their numbers.
fn coded(text: &str) -> String {
    let all: Vec<char> = text.chars().collect();
    let runs = all.chunk_by(|a, b| a.is_ascii() == b.is_ascii());
    let one = |run: &[char]| match run[0].is_ascii() {
        true => run.iter().collect(),
        false => {
            let codes: String = run.iter().map(|c| format!("{:04X}", *c as u32)).collect();
            format!("\\X2\\{codes}\\X0\\")
        }
    };
    runs.map(one).collect()
}

/// A line of a drawing says which element it shows, by its name in `model.ifc`: there is one of
/// that name. Everything that stands on a storey is on its plan, and the piles and the columns on
/// the sheet the house is set out by.
#[test]
fn a_drawing_leads_to_the_elements_of_the_model() {
    let dir = project();
    let root = dir.path();
    let m = ok("export.all", json!({}), root);
    let ifc = fs::read_to_string(root.join("out/model.ifc")).unwrap();
    let sheet = |name: &str| fs::read_to_string(root.join("out/drawings").join(name)).unwrap();
    let sheets = paths(&m)
        .into_iter()
        .filter_map(|p| p.strip_prefix("drawings/"));
    for name in sheets {
        let text = sheet(name);
        for guid in told(&text, "guid:") {
            assert!(ifc.contains(&format!("'{guid}'")), "{name}: {guid}");
        }
    }
    let p = house_a();
    let guid = |id: &str| sikkatu_ifc::guid(p.meta.uuid.as_str(), &[id]);
    for (n, level) in p.levels.iter().enumerate() {
        let name = format!("A-{:02}_plan-{}.dxf", n + 1, level.id);
        let text = sheet(&name);
        let on = told(&text, "guid:");
        let walls = p.arch.walls.iter().filter(|w| w.level == level.id);
        let walls: Vec<&str> = walls.map(|w| w.id.as_str()).collect();
        let own = p
            .arch
            .openings
            .iter()
            .filter(|o| walls.contains(&o.host.as_str()));
        let rooms = p.arch.spaces.iter().filter(|s| s.level == level.id);
        let all = walls.iter().copied().chain(own.map(|o| o.id.as_str()));
        for id in all.chain(rooms.map(|s| s.id.as_str())) {
            assert!(on.contains(guid(id).as_str()), "{name}: {id}");
        }
    }
    // A door and a window have the mark of the drawings in the model too, in `Tag`.
    let marks = opening_marks(&p);
    assert_eq!(marks.len(), p.arch.openings.len());
    for (id, mark) in &marks {
        let own = |l: &&str| l.contains(&guid(id)) && !l.contains("=IFCOPENINGELEMENT(");
        let line = ifc.lines().find(own).unwrap();
        let tag = line.split(',').nth(7).unwrap();
        assert_eq!(tag, format!("'{}'", coded(mark)), "{line}");
    }
    let text = sheet("A-51_axes.dxf");
    let on = told(&text, "guid:");
    let s = &p.structure;
    let all = s
        .piles
        .iter()
        .map(|q| q.id.as_str())
        .chain(s.columns.iter().map(|c| c.id.as_str()));
    let mut n = 0;
    for id in all {
        assert!(on.contains(guid(id).as_str()), "{id}");
        n += 1;
    }
    assert!(n > 10, "{n}");
}

/// A window has as many sashes on a drawing as in `model.ifc`, and a door as many leaves.
#[test]
fn a_drawing_has_the_sashes_of_the_model() {
    let sashes = |op: Operation, wide: i64| match window_partitioning(op, wide) {
        ("SINGLE_PANEL", _) => 1,
        ("DOUBLE_PANEL_VERTICAL", _) => 2,
        ("TRIPLE_PANEL_VERTICAL", _) => 3,
        (_, Some("QUADRUPLE_PANEL_VERTICAL")) => 4,
        other => panic!("{other:?}"),
    };
    for op in [
        Operation::Fixed,
        Operation::Hinged,
        Operation::Sliding,
        Operation::LiftSlide,
    ] {
        for wide in (500..=6000).step_by(50) {
            let drawn = |kind| leaves(kind, op, wide);
            assert_eq!(
                drawn(OpeningKind::Window),
                sashes(op, wide),
                "{op:?} {wide}"
            );
            let door = door_panels(door_operation(op, wide, true)).len();
            assert_eq!(drawn(OpeningKind::Door), door, "{op:?} {wide}");
        }
    }
}

/// The findings of `verify.all` about the release after `spoil` has changed the plan of its first
/// storey: the code of each, and its rule or its detail.
fn found(root: &Path, spoil: &dyn Fn(&str) -> String) -> Vec<(String, String)> {
    let file = root.join("out/drawings/A-01_plan-lvl-1.dxf");
    let whole = fs::read_to_string(&file).unwrap();
    // Its lines end as those of DOS do.
    let text = whole.replace("\r\n", "\n");
    let spoiled = spoil(&text);
    assert_ne!(spoiled, text);
    fs::write(&file, spoiled).unwrap();
    let v = ok("verify.all", json!({"scope": "export"}), root);
    fs::write(&file, whole).unwrap();
    let one = |i: &Value| {
        let of = match i["data"]["rule"].as_str() {
            Some(rule) => rule.to_string(),
            None => i["data"]["differences"].to_string(),
        };
        (i["code"].as_str().unwrap().to_string(), of)
    };
    v["issues"].as_array().unwrap().iter().map(one).collect()
}

/// The text of the entity of the plan that has `mark` in it, from its kind to the next one.
fn entity<'a>(text: &'a str, mark: &str) -> &'a str {
    let at = text.find(mark).unwrap_or_else(|| panic!("no {mark}"));
    let from = text[..=at].rfind("\n  0\n").unwrap() + 1;
    let to = at + text[at..].find("\n  0\n").unwrap() + 1;
    &text[from..to]
}

#[test]
fn a_spoiled_drawing_is_found() {
    let dir = project();
    let root = dir.path();
    ok("export.all", json!({"only": "dxf"}), root);
    let p = house_a();
    let guid = |id: &str| format!("guid:{}", sikkatu_ifc::guid(p.meta.uuid.as_str(), &[id]));
    let mismatch = |spoil: &dyn Fn(&str) -> String, says: &str| {
        let all = found(root, spoil);
        let own = |f: &&(String, String)| f.0 == "dxf-roundtrip-mismatch" && f.1.contains(says);
        assert_eq!(all.iter().filter(own).count(), 1, "{says}: {all:?}");
    };
    let entities = |t: &str| t.find("\nENTITIES\n").unwrap();
    // A line less, or a letter that is another.
    mismatch(
        &|t| {
            let (head, body) = t.split_at(entities(t));
            let door = entity(body, "\nDOOR\n");
            format!("{head}{}", body.replacen(door, "", 1))
        },
        "A-01 DOOR",
    );
    mismatch(&|t| t.replacen("\nA-30\n", "\nA-3O\n", 1), "A-01 texts");
    // A dimension that says another length than it measures.
    mismatch(
        &|t| {
            let (head, body) = t.split_at(entities(t));
            let size = entity(body, "\nDIMENSION\n");
            let said = size
                .split("\n 42\n")
                .nth(1)
                .unwrap()
                .lines()
                .next()
                .unwrap();
            let other = size.replace(&format!("\n 42\n{said}\n"), "\n 42\n7777.0\n");
            format!("{head}{}", body.replacen(size, &other, 1))
        },
        "7777 \u{2260}",
    );
    // A layer nobody knows, and a file that ends in the middle.
    mismatch(&|t| t.replace("\nSTAIR\n", "\nSTAIRS\n"), "A-01 STAIRS?");
    mismatch(
        &|t| t[..t.len() / 2].to_string(),
        "drawings/A-01_plan-lvl-1.dxf ?",
    );
    // The file is whole, and yet one cannot build by it: the mark of a door is of no door, the
    // number of a room of no room, a section leads to a sheet there is not.
    let incomplete = |spoil: &dyn Fn(&str) -> String, rule: &str| {
        let all = found(root, spoil);
        assert_eq!(all, [("sheet-incomplete".to_string(), rule.to_string())]);
    };
    let door = p.arch.openings[0].id.as_str();
    let nobody = guid("wal-1");
    incomplete(
        &|t| {
            let texts = t.split("\n  0\n").map(|e| match e.starts_with("TEXT\n") {
                true => e.replace(&guid(door), &nobody),
                false => e.to_string(),
            });
            texts.collect::<Vec<_>>().join("\n  0\n")
        },
        "opening",
    );
    let room = p.arch.spaces[0].id.as_str();
    incomplete(&|t| t.replace(&guid(room), &nobody), "room");
    incomplete(&|t| t.replacen("sheet:A-30", "sheet:A-39", 1), "reference");
    // Two texts at one place.
    incomplete(
        &|t| {
            let (head, body) = t.split_at(entities(t));
            let level = |e: &&str| {
                let text = e.starts_with("TEXT\n") && e.contains("\n  8\nTEXT\n");
                text && !e.contains("\n 50\n") && !e.contains("\n 11\n")
            };
            let mut own = body.split("\n  0\n").filter(level);
            let (a, b) = (own.next().unwrap(), own.next().unwrap());
            let place = |e: &str| {
                let x = e
                    .split("\n 10\n")
                    .nth(1)
                    .unwrap()
                    .lines()
                    .next()
                    .unwrap()
                    .to_string();
                let y = e
                    .split("\n 20\n")
                    .nth(1)
                    .unwrap()
                    .lines()
                    .next()
                    .unwrap()
                    .to_string();
                format!("\n 10\n{x}\n 20\n{y}\n")
            };
            let moved = b.replace(&place(b), &place(a));
            assert_ne!(moved, b);
            format!("{head}{}", body.replacen(b, &moved, 1))
        },
        "overlap",
    );
}
