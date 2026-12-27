// SPDX-License-Identifier: AGPL-3.0-or-later
//! The house in three dimensions for a screen (PR 6.10), drawn by the core of SikkatuCAD: it is
//! seen from where the eye is, a storey is looked into, a variant is the house it would be, and
//! a touch tells what is there. The core is in a build with the feature `cad-lib` only:
//! `cargo test -p sikkatu-ops --features cad-lib --locked --test solid`.
#![cfg(feature = "cad-lib")]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::{from_json_str, Mm, Project};
use sikkatu_ops::exchange::{parcel, Look, PUBLISHED};
use sikkatu_ops::screen::house;
use sikkatu_ops::solid::{Asked, Solids};
use sikkatu_ops::{dispatch, edits, sha256_hex, Actor, Call, Channel, Env, Store};
use sikkatu_verify::cad;

fn tests_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("a test".into());
    c.llm = Some("off".into());
    let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

fn model(p: &Path) -> Project {
    from_json_str(&fs::read_to_string(p.join("project.json")).unwrap()).unwrap()
}

/// house-a as a project of its own.
fn house_a(p: &Path) {
    let file = tests_dir().join("fixtures/house-a/project.json");
    let model: Project = from_json_str(&fs::read_to_string(file).unwrap()).unwrap();
    Store::create(p, &model).unwrap();
}

fn asked(look: Look) -> Asked {
    Asked {
        variant: None,
        look,
        storey: None,
        ids: Vec::new(),
        camera: None,
        size: (320, 240),
        plain: false,
    }
}

/// From the south and from above at the point `at` of the model, metres, which stands in the
/// middle of the picture.
fn at(storey: &str, at: [f64; 3]) -> Asked {
    let eye = [at[0], at[1] - 2.0, at[2] + 14.0];
    Asked {
        storey: Some(storey.to_string()),
        camera: Some(json!({"eye": eye, "target": at, "fov": 30.0})),
        ..asked(Look::House)
    }
}

const MIDDLE: (u32, u32) = (160, 120);

fn files(root: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(dir).unwrap().map(Result::unwrap) {
            match e.path().is_dir() {
                true => dirs.push(e.path()),
                false => drop(out.insert(e.path())),
            }
        }
    }
    out
}

#[test]
fn cad_solid_is_seen_from_where_the_eye_is() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    house_a(p);
    let before = files(p);
    let solids = Solids::default();
    let draw = |a: &Asked| solids.draw(p, a).unwrap();
    let first = draw(&asked(Look::House));
    assert!(first.png.starts_with(b"\x89PNG"));
    assert_eq!(first.said["fit"]["bbox"].as_array().unwrap().len(), 6);

    // From the same place it is the same picture, from another one another.
    let camera = &first.said["camera"];
    let of = |fov: f64| Asked {
        camera: Some(json!({"eye": camera["eye"], "target": camera["target"], "fov": fov})),
        ..asked(Look::House)
    };
    assert!(draw(&of(27.0)).png == first.png);
    assert!(draw(&of(40.0)).png != first.png);
    // An element that is meant stands out.
    let wall = Asked {
        ids: vec![model(p).arch.walls[0].id.to_string()],
        ..asked(Look::House)
    };
    assert!(draw(&wall).png != first.png);

    // What the house does not have yet is refused as `out.publish` refuses it.
    let refused = |look| {
        let e = solids.draw(p, &asked(look)).err().unwrap();
        assert_eq!(e.data["reason"], "publish-no-look");
        e.message
    };
    assert!(refused(Look::Way).contains("loads.build"));
    assert_eq!(files(p), before, "whoever looks changes nothing");
    ok("loads.build", json!({}), p);
    assert!(draw(&asked(Look::Way)).said["loads"]["sums"].is_array());
    assert!(refused(Look::Used).contains("solve.run"));
    ok("solve.run", json!({}), p);
    let used = draw(&asked(Look::Used));
    let steps = used.said["legend"].as_array().unwrap();
    assert!(steps.iter().any(|s| s["count"].as_u64() > Some(0)));
    // What stays unsaid over the picture is said beside it.
    assert_eq!(used.said["results"]["notes"], json!([]));
    let said = sikkatu_ops::screen::house(p).unwrap();
    assert!(!said["analysis"]["notes"].as_array().unwrap().is_empty());
}

#[test]
fn cad_solid_tells_what_is_touched() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    house_a(p);
    ok("loads.build", json!({}), p);
    ok("solve.run", json!({}), p);
    let m = model(p);
    let solids = Solids::default();
    let touched = |a: &Asked, at| solids.touched(p, a, at).unwrap();
    let metres = |mm: i64| mm as f64 / 1000.0;
    for level in &m.levels {
        let floor = metres(level.elevation_mm.0);
        let mut rooms = 0;
        for room in m.arch.spaces.iter().filter(|s| s.level == level.id) {
            // Near a corner of the room, where nothing stands.
            let (a, c) = (room.contour[0], room.contour[2]);
            let near = |a: Mm, c: Mm| metres(a.0 + (c.0 - a.0).signum() * 900);
            let spot = [near(a.0, c.0), near(a.1, c.1), floor];
            let got = touched(&at(level.id.as_str(), spot), MIDDLE);
            assert_eq!(got["id"], room.id.as_str(), "{got}");
            assert_eq!(got["room"], json!(room.name));
            rooms += 1;
        }
        assert!(rooms > 1);
    }
    // A column says what it carries, a pile what the analysis found of it.
    let level = m.levels[0].id.as_str();
    let floor = metres(m.levels[0].elevation_mm.0);
    let col = &m.structure.columns[0];
    let axis = |id| metres(m.grid.iter().find(|g| g.id == id).unwrap().pos_mm.0);
    let (x, y) = (axis(col.node.x.clone()), axis(col.node.y.clone()));
    let spot = [x, y, floor + 1.4];
    let got = touched(&at(level, spot), MIDDLE);
    assert_eq!(
        (&got["id"], &got["class"]),
        (&json!(col.id), &json!("IfcColumn"))
    );
    assert!(got["kn"].as_f64() > Some(0.0), "{got}");
    // Beside the house there is nothing.
    let far = at(level, [500.0, 500.0, floor]);
    assert_eq!(touched(&far, MIDDLE), Value::Null);

    // From above it is the roof, whichever of its slopes: it says what roof it is, and stands
    // out as a whole.
    let roof = &m.arch.roofs[0];
    let q = &roof.planes[0].points;
    let middle =
        |of: &dyn Fn(usize) -> i64| metres((0..q.len()).map(of).sum::<i64>() / q.len() as i64);
    let spot = [
        middle(&|i| q[i].0 .0),
        middle(&|i| q[i].1 .0),
        middle(&|i| q[i].2 .0),
    ];
    let above = Asked {
        storey: None,
        ..at(level, spot)
    };
    let got = touched(&above, MIDDLE);
    assert_eq!(
        (&got["id"], &got["class"]),
        (&json!(roof.id), &json!("IfcRoof"))
    );
    assert!(got["said"].as_str().is_some_and(|s| !s.is_empty()));
    let marked = Asked {
        ids: vec![roof.id.to_string()],
        ..above.clone()
    };
    assert!(solids.draw(p, &marked).unwrap().png != solids.draw(p, &above).unwrap().png);
}

/// The rafters under the covering: each in the colour of how much of its strength it uses, and a
/// finger finds them and nothing else.
#[test]
fn cad_solid_shows_the_rafters() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    house_a(p);
    let solids = Solids::default();
    let e = solids.draw(p, &asked(Look::Roof)).err().unwrap();
    assert!(e.message.contains("roof.run"), "{}", e.message);
    let made = ok("roof.run", json!({}), p);
    let frame = fs::read_to_string(p.join(made["file"].as_str().unwrap())).unwrap();
    let frame: Value = serde_json::from_str(&frame).unwrap();
    let drawn = solids.draw(p, &asked(Look::Roof)).unwrap();
    let steps = drawn.said["legend"].as_array().unwrap();
    let ends: Vec<_> = steps.iter().filter(|s| s["none"] != true).collect();
    assert_eq!(ends.len(), 5, "{steps:?}");
    assert_eq!(
        (&ends[0]["to"], &ends[4]["from"]),
        (&json!(50.0), &json!(100.0))
    );
    let seen: u64 = ends.iter().filter_map(|s| s["count"].as_u64()).sum();
    let count = |of: &str| frame[of].as_array().map_or(0, Vec::len) as u64;
    assert_eq!(seen, count("members") + count("braces"));

    // In the middle of a rafter, seen from above.
    let rafter = frame["members"].as_array().unwrap();
    let rafter = rafter.iter().find(|m| m["mark"] == "RA1").unwrap();
    let metres = |i: usize| {
        let end = |of: &str| rafter[of][i].as_f64().unwrap();
        (end("a") + end("b")) / 2000.0
    };
    let above = Asked {
        storey: None,
        look: Look::Roof,
        ..at("", [metres(0), metres(1), metres(2)])
    };
    let got = solids.touched(p, &above, MIDDLE).unwrap();
    assert_eq!(got, json!({"id": "RA1", "class": "IfcMember"}));
    // Under it is the house, which is only a shadow here.
    let beside = [metres(0) + 0.5, metres(1), metres(2) - 3.0];
    let beside = Asked {
        storey: None,
        look: Look::Roof,
        ..at("", beside)
    };
    let got = solids.touched(p, &beside, MIDDLE).unwrap();
    assert!(got.is_null() || got["class"] == "IfcMember", "{got}");
    let marked = Asked {
        ids: vec!["RA1".into()],
        ..above.clone()
    };
    assert!(solids.draw(p, &marked).unwrap().png != solids.draw(p, &above).unwrap().png);
}

/// The sheets on paper: one, or all of them in one file, each page as large as its sheet.
#[test]
fn cad_solid_prints_the_sheets() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    house_a(p);
    let solids = Solids::default();
    assert_eq!(solids.print(p, None).unwrap(), None);
    let sheets = ok("roof.run", json!({}), p)["sheets"].clone();
    let before = files(p);
    let pages = |number: Option<&str>| {
        let pdf = solids.print(p, number).unwrap().unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        let doc = pdf_oxide::PdfDocument::from_bytes(pdf).unwrap();
        doc.page_count().unwrap()
    };
    assert_eq!(pages(None), sheets.as_array().unwrap().len());
    assert_eq!(pages(Some("R-03")), 1);
    assert_eq!(solids.print(p, Some("R-99")).unwrap(), None);
    assert_eq!(files(p), before, "nothing stays beside the sheets");
}

/// The letters of Chinese come from the device. One that has none is told so: a sheet full of
/// question marks is of no use to a builder.
#[test]
fn cad_solid_prints_no_letters_it_has_not() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    house_a(p);
    ok("brief.lang", json!({"lang": "zh-CN"}), p);
    ok("roof.run", json!({}), p);
    let has = "\u{603b}\u{8bf4}\u{660e}".chars().all(cad::has_letter);
    assert_eq!(house(p).unwrap()["sheets"]["prints"], has);
    match Solids::default().print(p, Some("R-01")) {
        Ok(pdf) => {
            let doc = pdf_oxide::PdfDocument::from_bytes(pdf.unwrap()).unwrap();
            let text = doc.extract_text(0).unwrap();
            assert!(has && text.contains("\u{603b}\u{8bf4}\u{660e}"), "{text}");
            assert!(!text.contains('?'), "{text}");
        }
        Err(e) => {
            assert!(!has);
            assert_eq!(e.data["reason"], "print-no-letters");
        }
    }
}

/// Snow that may lie in several ways: over the house it lies once, and a column carries it once,
/// though the core of SikkatuCAD that draws them adds up the cases it is given.
#[test]
fn cad_solid_has_the_snow_once() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let file = tests_dir().join("fixtures/house-b/project.json");
    let m: Project = from_json_str(&fs::read_to_string(file).unwrap()).unwrap();
    Store::create(p, &m).unwrap();
    let snow = json!({"snow": {"kpa": 2.0}, "quote": "two kilopascals of snow"});
    ok("site.set", snow, p);
    ok("struct.derive", json!({}), p);
    let a = ok("loads.build", json!({}), p);
    let cases = a["cases"].as_array().unwrap();
    let together = |c: &&Value| c["instead_of"].is_null();
    let own = cases.iter().filter(together).count();
    assert!(own == 5 && cases.len() > 6, "{a}");
    let kn = |c: &Value| c["total_kn"].as_f64().unwrap();
    let all: f64 = cases.iter().filter(together).map(kn).sum();

    let solids = Solids::default();
    for look in [Look::Loads, Look::Way] {
        let said = solids.draw(p, &asked(look)).unwrap().said;
        let sums = said["loads"]["sums"].as_array().unwrap();
        let sum: f64 = sums.iter().map(|s| s.as_f64().unwrap()).sum();
        assert_eq!(sums.len(), cases.len());
        assert!((sum - all).abs() < 1.0, "{sum} for {all}");
    }
    // Of the columns that stand free of the walls, what each of them carries.
    let m = model(p);
    let level = &m.levels[0];
    let sent = parcel("out.publish", &m, p).unwrap();
    let file: Value = serde_json::from_slice(sent.file("model.loads.json").unwrap()).unwrap();
    assert_eq!(file["version"], 2);
    let metres = |mm: i64| mm as f64 / 1000.0;
    let axis = |id| metres(m.grid.iter().find(|g| &g.id == id).unwrap().pos_mm.0);
    let mut seen = 0;
    for col in &m.structure.columns {
        let over = metres(level.elevation_mm.0) + 1.4;
        let spot = [axis(&col.node.x), axis(&col.node.y), over];
        let got = solids.touched(p, &at(level.id.as_str(), spot), MIDDLE);
        let got = got.unwrap();
        if got["id"] != json!(col.id) {
            continue;
        }
        let guid = sikkatu_ifc::guid(m.meta.uuid.as_str(), &[col.id.as_str()]);
        let by_case = file["elements"][guid.as_str()]["kn"].as_array().unwrap();
        let once: f64 = by_case[..5].iter().map(|k| k.as_f64().unwrap()).sum();
        assert!((got["kn"].as_f64().unwrap() - once).abs() < 0.1, "{got}");
        seen += 1;
    }
    assert!(seen > 0, "no column is to be touched");
    // The analysis over the house as well.
    ok("solve.run", json!({}), p);
    for look in [
        Look::Used,
        Look::Sag,
        Look::Moments,
        Look::Slabs,
        Look::Piles,
        Look::Columns,
    ] {
        assert!(solids.draw(p, &asked(look)).is_ok(), "{look:?}");
    }
}

#[test]
fn cad_solid_of_a_variant_is_the_house_it_would_be() {
    let d = tempfile::tempdir().unwrap();
    let p = &d.path().join("b01");
    ok("project.new", json!({"title": "b01"}), p);
    let text = fs::read_to_string(tests_dir().join("briefs/b01.txt")).unwrap();
    ok("brief.parse", json!({"text": text.trim()}), p);
    let s = ok("brief.summary", json!({}), p);
    let yes = json!({"summary_hash": s["summary_hash"], "owner_reply": "yes"});
    ok("brief.confirm", yes, p);
    let g = ok("plan.generate", json!({"variants": 2}), p);
    let run = g["run"].as_str().unwrap().to_string();

    let solids = Solids::default();
    let e = solids.draw(p, &asked(Look::House)).err().unwrap();
    assert_eq!(e.data["reason"], "publish-no-look", "there is no house yet");
    let of = |id: &str| Asked {
        variant: Some((run.clone(), id.to_string())),
        ..asked(Look::House)
    };
    let (one, two) = (of("c1"), of("c2"));
    let (first, second) = (solids.draw(p, &one).unwrap(), solids.draw(p, &two).unwrap());
    assert!(first.png != second.png);
    assert!(solids.draw(p, &of("c9")).is_err());
    assert!(model(p).arch.walls.is_empty(), "nobody has taken it");
    // The storeys of a variant go by its own numbers.
    let candidate = &g["candidates"][0];
    let told = sikkatu_ops::screen::house(p).unwrap();
    let storeys = told["variants"]["of"][0]["storeys"].clone();
    assert_eq!(told["variants"]["of"][0]["id"], candidate["id"]);
    for storey in storeys.as_array().unwrap() {
        let into = Asked {
            storey: Some(storey["id"].as_str().unwrap().to_string()),
            ..of("c1")
        };
        assert!(solids.draw(p, &into).unwrap().png != first.png, "{storey}");
    }

    ok("plan.apply", json!({"run": run, "candidate": "c1"}), p);
    let house = solids.draw(p, &asked(Look::House)).unwrap();
    assert!(house.png == first.png, "it is the house that was looked at");
}

/// The user moves a wall in SikkatuCAD to its left: the call that repeats it takes the wall the
/// same way. The core says itself which way that is.
#[test]
fn cad_walls_go_the_same_way_here_and_there() {
    let d = tempfile::tempdir().unwrap();
    let p = &d.path().join("house");
    house_a(p);
    let model = model(p);
    let sent = parcel("out.publish", &model, p).unwrap();
    let ifc = sent.file("model.ifc").unwrap();
    let file = d.path().join("model.ifc");
    fs::write(&file, ifc).unwrap();
    // It went to SikkatuCAD once.
    let hash = sha256_hex(ifc);
    let copy = p.join("runs").join(PUBLISHED).join(&hash.as_str()[..12]);
    fs::create_dir_all(&copy).unwrap();
    let manifest = json!({"model_hash": sent.model_hash});
    fs::write(copy.join("manifest.json"), manifest.to_string()).unwrap();
    fs::create_dir_all(p.join("edited")).unwrap();
    let mut ways = BTreeSet::new();
    for w in model
        .arch
        .walls
        .iter()
        .filter(|w| w.level.as_str() == "lvl-1")
    {
        let guid = sikkatu_ifc::guid(model.meta.uuid.as_str(), &[w.id.as_str()]);
        let step = json!({"action": "move_normal", "target": guid, "params": {"by": 0.5}});
        let mut request = step.clone();
        request["op"] = "edit".into();
        request["dry_run"] = true.into();
        request["validate"] = false.into();
        let said = cad::ask(&file, request).unwrap();
        let normal = |i: usize| said["normal"][i].as_f64().unwrap();
        let mm = ((normal(0) + normal(1)) * 500.0) as i64;
        let passport = json!({"source": {"sha256": hash}, "journal": [step]});
        fs::write(p.join("edited/model.json"), passport.to_string()).unwrap();
        let repeat = edits::changes(p, &model).repeat;
        assert_eq!(repeat[0]["args"], json!({"id": w.id, "offset_mm": mm}));
        ways.insert((normal(0) as i64, normal(1) as i64));
    }
    assert_eq!(ways.len(), 4, "walls run every way");
}
