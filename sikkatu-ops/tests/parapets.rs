// SPDX-License-Identifier: AGPL-3.0-or-later
//! The parapets of the terraces on roofs with their bars (PR 5.6): a house shaped like a U in a
//! land without winter, whose water goes out through its parapets, from its loads to its release.
//! The check of the bars finds nothing in it, and finds each of the ways they can be laid wrong; the
//! model of the building has them in the parapets, and says that it is made of as much concrete and
//! steel as the bill does.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::design::Design;
use sikkatu_model::rebar::{BarSet, Rebar, Role};
use sikkatu_model::results_file::ResultsFile;
use sikkatu_model::terrace::{parapet_of, through};
use sikkatu_model::{from_json_str, Project, Real};
use sikkatu_ops::{dispatch, Actor, Call, Channel, Env, Store};
use sikkatu_verify::{verify_in, Beside, Scope};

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

/// What is wrong with the bars of a house: the part and the rule.
fn found(p: &Project, design: &Design, rebar: &Rebar) -> BTreeSet<(String, String)> {
    let beside = Beside {
        design: Some(design),
        rebar: Some(rebar),
        ..Beside::default()
    };
    let r = verify_in(p, Some(Scope::Design), beside).unwrap();
    let of = |i: &sikkatu_model::Issue| {
        let data = i.data.as_ref();
        let rule = data.and_then(|d| d.get("rule").or(d.get("check")));
        let part = i.ids[0].split(".b").next().unwrap().to_string();
        (
            part,
            rule.and_then(|v| v.as_str()).unwrap_or("").to_string(),
        )
    };
    r.issues.iter().map(of).collect()
}

#[test]
fn the_parapets_of_a_house_have_their_bars() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/rafters/b33.project.json");
    let house = from_json_str(&fs::read_to_string(file).unwrap()).unwrap();
    Store::create(root, &house).unwrap();
    for op in ["loads.build", "solve.run"] {
        ok(op, json!({}), root);
    }
    let made = ok("design.run", json!({}), root);
    assert_eq!(made["issues"], json!([]));
    let run = root.join("runs").join(made["run"].as_str().unwrap());
    let read = |name: &str| fs::read_to_string(run.join(name)).unwrap();
    let design: Design = serde_json::from_str(&read("design.json")).unwrap();
    let good: Rebar = serde_json::from_str(&read("rebar.json")).unwrap();
    let p = from_json_str(&fs::read_to_string(root.join("project.json")).unwrap()).unwrap();

    // Every parapet has its bars and its mark; the net is the one of the floors, straight down into
    // the beam, and no more of it is used than there is.
    let walls = p.arch.walls.iter().filter(|w| parapet_of(&p, w).is_some());
    let walls: Vec<_> = walls.collect();
    let told: BTreeSet<&str> = design.parapets.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(told, walls.iter().map(|w| w.id.as_str()).collect());
    for w in &design.parapets {
        assert_eq!(
            (w.thickness_mm, w.high_mm, w.nets, w.leg_mm),
            (120, 1390, 1, 0)
        );
        assert_eq!(w.net.d_mm, design.plates[0].d_mm);
        assert!(w.mark > 0 && w.kg.0 > 20.0 && w.into_mm >= 200, "{w:?}");
        assert!((0.3..=1.0).contains(&w.used.0) && w.crack.0 <= 1.0, "{w:?}");
        // 3.1416 kPa over 1390 mm with 1.4, and 0.45 kN/m at the top with 1.2.
        assert!((w.knm_m.0 - 5.0).abs() < 0.01, "{w:?}");
    }
    assert_eq!(found(&p, &design, &good), BTreeSet::new());

    // One along y that water goes through.
    let one = walls
        .iter()
        .find(|w| w.a.0 == w.b.0 && !through(&p, w).is_empty());
    let one = one.unwrap();
    let id = one.id.as_str();
    let of = |s: &BarSet, role: Role| s.role == role && s.part() == id;
    let spoilt = |change: &dyn Fn(&mut Rebar)| {
        let mut bad = good.clone();
        change(&mut bad);
        found(&p, &design, &bad)
    };
    let has = |found: &BTreeSet<(String, String)>, rule: &str| {
        let what = (id.to_string(), rule.to_string());
        assert!(found.contains(&what), "{rule}: {found:?}");
    };
    // No upright bars, or every third of them: too few, too far apart, too weak.
    has(
        &spoilt(&|r| r.sets.retain(|s| !of(s, Role::Parapet))),
        "missing",
    );
    let thin = |r: &mut Rebar| {
        for s in r.sets.iter_mut().filter(|s| of(s, Role::Parapet)) {
            let mut n = 0;
            s.places_mm.retain(|_| {
                n += 1;
                n % 3 == 1
            });
        }
    };
    let f = spoilt(&thin);
    has(&f, "far");
    has(&f, "strength");
    // All of them 30 mm nearer to one face: they take half as much, and lie too near to it.
    let aside = |r: &mut Rebar| {
        for s in r.sets.iter_mut().filter(|s| of(s, Role::Parapet)) {
            s.at_mm[0] = Real(s.at_mm[0].0 + 35.0);
        }
    };
    let f = spoilt(&aside);
    has(&f, "strength");
    has(&f, "outside");
    // Drawn up out of the beam by 180 mm the concrete does not hold them.
    let up = |r: &mut Rebar| {
        for s in r.sets.iter_mut().filter(|s| of(s, Role::Parapet)) {
            s.at_mm[2] = Real(s.at_mm[2].0 + 180.0);
        }
    };
    has(&spoilt(&up), "short");
    // One through the opening for the water.
    let hole = through(&p, one)[0];
    let into = |r: &mut Rebar| {
        let s = r.sets.iter_mut().find(|s| of(s, Role::Parapet)).unwrap();
        s.places_mm[0] = Real(s.places_mm[0].0 + hole.at as f64 - s.at_mm[1].0);
    };
    has(&spoilt(&into), "outside");
    // Every other of those along it away; and none that go round its corner.
    let along = |r: &mut Rebar| {
        for s in r.sets.iter_mut() {
            if s.role == Role::ParapetAlong {
                let mut n = 0;
                s.places_mm.retain(|_| {
                    n += 1;
                    n % 2 == 1
                });
            }
        }
    };
    has(&spoilt(&along), "far");
    let corner = |r: &mut Rebar| {
        for s in r.sets.iter_mut().filter(|s| s.role == Role::ParapetAlong) {
            if s.part() != id {
                // The parapet it meets: its bars end before the corner.
                s.at_mm[0] = Real(s.at_mm[0].0 + if one.a.0 .0 < 10_000 { 450.0 } else { -450.0 });
            }
        }
    };
    let f = spoilt(&corner);
    assert!(
        f.iter().any(|(_, rule)| rule == "missing" || rule == "lap"),
        "{f:?}"
    );

    // The release has them, and says the same of its concrete and its steel as the bill.
    let m = ok("export.all", json!({}), root);
    assert_eq!(m["left_out"], json!([]));
    let v = ok("verify.all", json!({"scope": "export"}), root);
    assert_eq!(v["issues"], json!([]));
    let out = root.join("out/model.ifc");
    let text = fs::read_to_string(&out).unwrap();
    let bars = good.sets.iter().map(|s| s.places_mm.len()).sum::<usize>();
    assert_eq!(text.matches("=IFCREINFORCINGBAR(").count(), bars);
    assert!(text.contains(&format!("'{id}.b1'")) && text.contains(",'PW1'"));
    // The file of results beside it tells of the same bars: the mark of every part, how much of its
    // strength is used, and the mistake that leaves the least of the house.
    let results = fs::read_to_string(root.join("out/model.results.json")).unwrap();
    let results: ResultsFile = serde_json::from_str(&results).unwrap();
    let of = results.design.unwrap();
    assert_eq!(of.run, made["run"].as_str().unwrap());
    let kg = m["quantities"]["steel_kg"].as_f64().unwrap();
    assert!((of.kg.0 - kg).abs() < 1.0, "{} {kg}", of.kg.0);
    let census = sikkatu_ifc::read_census(text.as_bytes()).unwrap();
    assert!(of.parts.keys().all(|g| census.guids.contains(g)));
    let marks: BTreeSet<&str> = of.parts.values().map(|q| q.mark.as_str()).collect();
    assert!(marks.contains("PW1") && !marks.contains(""), "{marks:?}");
    assert!(of.forgives.is_some_and(|w| w.carries.0 >= 1.0) && of.watch.is_empty());
    let checks = results.elements.values().flat_map(|e| &e.checks);
    let used: Vec<f64> = checks
        .filter(|c| c.what == "strength")
        .map(|c| c.value.0)
        .collect();
    let least = design.columns.len() + design.lines.iter().map(|l| l.spans.len()).sum::<usize>();
    assert!(used.len() >= least && used.iter().all(|v| *v > 0.0 && *v <= 100.0));

    // A beam that says it is of nine cubic metres more, and a position that weighs ninety times as
    // much or so.
    let beam = text.find("'Qto_BeamBaseQuantities'").unwrap();
    let volume = "'NetVolume',$,$,";
    let volume = text[..beam].rfind(volume).unwrap() + volume.len();
    let weight = "'Weight',$,$,";
    let weight = text.find(weight).unwrap() + weight.len();
    for (at, what) in [(volume, "model.ifc m3"), (weight, "model.ifc kg")] {
        let to = format!("{}9{}", &text[..at], &text[at..]);
        fs::write(&out, to).unwrap();
        let v = ok("verify.all", json!({"scope": "export"}), root);
        let issues = v["issues"].as_array().unwrap();
        let of = |i: &&Value| i["code"] == "quantity-mismatch";
        let i = issues
            .iter()
            .find(of)
            .unwrap_or_else(|| panic!("{what}: {v}"));
        assert!(i["message"].as_str().unwrap().contains(what), "{i}");
    }
}
