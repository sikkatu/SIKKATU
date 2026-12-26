// SPDX-License-Identifier: AGPL-3.0-or-later
//! What is said of the building services of the sample `tests/mep/ifc/project.json`, which
//! has something of every kind.

use std::collections::BTreeSet;

use schemars::{schema_for, JsonSchema};
use serde_json::Value;
use sikkatu_mep::explain::explain;
use sikkatu_model::lang::{with, Lang};
use sikkatu_model::mep::{
    EquipmentKind, FittingKind, FixtureKind, Line, NetKind, OpeningFor, PipeMaterial, PortKind,
    RunLevel, ValveKind,
};
use sikkatu_model::{from_json_str, Origin, Project};

fn read(rel: &str) -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    std::fs::read_to_string(format!("{path}/{rel}")).unwrap()
}

fn sample() -> Project {
    from_json_str(&read("tests/mep/ifc/project.json")).unwrap()
}

fn said(p: &Project, id: &str) -> Vec<String> {
    with(Lang::En, || explain(p, id)).unwrap_or_else(|| panic!("nothing of {id}"))
}

/// Nothing is left without a word, a place of a value or a room without its name.
#[test]
fn every_element_is_explained_in_every_language() {
    let p = sample();
    let m = serde_json::to_value(&p.mep).unwrap();
    let mut seen = 0;
    for array in [
        "equipment",
        "nets",
        "segments",
        "fittings",
        "fixtures",
        "openings",
    ] {
        for e in m[array].as_array().unwrap() {
            let id = e["id"].as_str().unwrap();
            for lang in Lang::ALL {
                let lines = with(lang, || explain(&p, id)).unwrap();
                assert!(lines.len() >= 3, "{lang:?} {id}: {lines:?}");
                for l in &lines {
                    let (label, text) = l.split_once([':', '\u{ff1a}']).unwrap();
                    assert!(!label.trim().is_empty() && !text.trim().is_empty(), "{l}");
                    assert!(!l.contains(['{', '}']) && !l.contains("()"), "{l}");
                }
            }
            seen += 1;
        }
    }
    assert_eq!(seen, 171);
}

#[test]
fn a_device_tells_where_it_is_and_what_its_ports_join() {
    let p = sample();
    assert_eq!(
        said(&p, "eqp-8"),
        [
            "What it is: pump P-15 (eqp-8)",
            "Room: Utility (spc-1)",
            "Underside at: +0.725 m",
            "Size: 180 \u{d7} 150 \u{d7} 150 mm",
            "Joined: hot water return \u{2014} hot water return (seg-77)",
            "Joined: hot water return 2 \u{2014} hot water return (seg-78)",
            "Made by: the file was edited by hand, line 1 of the journal",
        ]
    );
    // A valve is called by what it does; the outdoor unit has the package it came from.
    assert_eq!(
        said(&p, "eqp-10")[0],
        "What it is: pressure reducing valve (eqp-10)"
    );
    let odu = said(&p, "eqp-1");
    assert!(
        odu.contains(&"Data of the maker: maker-vrf".to_string()),
        "{odu:?}"
    );
    // One that is locked says so, and so does what an operation has made.
    let idu = said(&p, "eqp-3");
    assert!(
        idu.contains(&"Locked: no operation moves it".to_string()),
        "{idu:?}"
    );
    let mut p = p;
    p.mep.equipment[7].origin = Some(Origin::new(57, "hydro.set"));
    let made = said(&p, "eqp-8").pop().unwrap();
    assert_eq!(made, "Made by: rule hydro.set, line 57 of the journal");
    p.mep.equipment[7].origin = Some(Origin::new(3, "user"));
    let made = said(&p, "eqp-8").pop().unwrap();
    assert_eq!(
        made,
        "Made by: asked for by the user, line 3 of the journal"
    );
    // A pump whose pipe is a millimetre away is joined to nothing there.
    p.mep.equipment[7].ports.values_mut().next().unwrap().0 .0 += 1;
    let open = said(&p, "eqp-8");
    assert!(
        open.contains(&"Joined to nothing: hot water return".to_string()),
        "{open:?}"
    );
}

#[test]
fn a_run_tells_its_size_its_fall_and_its_ends() {
    let p = sample();
    let outlet = said(&p, "seg-74");
    assert_eq!(
        outlet[..5],
        [
            "What it is: sewer (seg-74)",
            "Net: K1, sewer (net-7)",
            "Size: \u{2300}110 mm, wall 3.2 mm, PVC",
            "Length: 3.101 m, under the floor slab",
            "Fall: at least 20 mm by the metre",
        ]
    );
    assert!(
        outlet[5].starts_with("From: ") && outlet[5].contains("(fit-"),
        "{outlet:?}"
    );
    assert_eq!(outlet[6], "To: joined to nothing");
    // One under pressure has no fall to tell; a duct has two sides, refrigerant its line.
    let duct = said(&p, "seg-76");
    assert_eq!(duct[2], "Size: 220 \u{d7} 90 mm, galvanized steel");
    assert!(duct.iter().all(|l| !l.starts_with("Fall")), "{duct:?}");
    let gas = said(&p, "seg-2");
    assert_eq!(
        gas[0],
        "What it is: refrigerant pipe, low pressure gas (seg-2)"
    );
    assert_eq!(
        gas[2],
        "Size: \u{2300}19.05 mm, wall 1 mm, copper, insulation 20 mm"
    );
}

#[test]
fn an_opening_tells_its_host_and_what_passes() {
    let p = sample();
    assert_eq!(
        said(&p, "mop-4")[..6],
        [
            "What it is: opening for water pipes (mop-4)",
            "Where: in the wall wal-5",
            "Size: \u{2300}40 mm",
            "Its middle: 1.3 m from the start of the wall, 0.4 m over the floor",
            "For: cold water (seg-23)",
            "Sleeve: \u{2300}40 mm, wall 1.8 mm, 200 mm long, PVC",
        ]
    );
    let slab = said(&p, "mop-7");
    assert_eq!(slab[1], "Where: in the slab slb-2");
    assert_eq!(slab[3], "Its middle: x 2.12 m, y 4.4 m of the plan");
}

#[test]
fn a_net_tells_what_it_is_made_of() {
    let p = sample();
    let vrf = said(&p, "net-1");
    assert_eq!(vrf[0], "What it is: refrigerant VRF-1 (net-1)");
    assert_eq!(vrf[1], "Made of: 9 runs, 2 fittings, 28.2 m in all");
    assert_eq!(vrf[2], "Refrigerant to add: 8 kg");
    // The numbers of Russian have a comma.
    let ru = with(Lang::Ru, || explain(&p, "seg-74")).unwrap();
    assert!(ru[2].contains("3,2 ") && ru[3].contains("3,101 "), "{ru:?}");
}

#[test]
fn what_is_not_there_is_not_explained() {
    let p = sample();
    for id in ["eqp-99", "wal-1", "", "eqp-1 "] {
        assert_eq!(explain(&p, id), None, "{id}");
    }
}

/// The values an enumeration may have, by its schema.
fn values<T: JsonSchema>() -> BTreeSet<String> {
    fn walk(v: &Value, out: &mut BTreeSet<String>) {
        out.extend(v["const"].as_str().map(String::from));
        let listed = v["enum"].as_array().into_iter().flatten();
        out.extend(listed.filter_map(Value::as_str).map(String::from));
        for one in v["oneOf"].as_array().into_iter().flatten() {
            walk(one, out);
        }
    }
    let mut out = BTreeSet::new();
    walk(&serde_json::to_value(schema_for!(T)).unwrap(), &mut out);
    out
}

#[test]
fn every_kind_has_its_word() {
    let kinds = [
        ("equipment", values::<EquipmentKind>()),
        ("valve", values::<ValveKind>()),
        ("net", values::<NetKind>()),
        ("run", values::<Line>()),
        ("fitting", values::<FittingKind>()),
        ("fixture", values::<FixtureKind>()),
        ("opening", values::<OpeningFor>()),
        ("port", values::<PortKind>()),
        ("material", values::<PipeMaterial>()),
        ("level", values::<RunLevel>()),
    ];
    for lang in Lang::ALL {
        let file = format!("data/texts_{}.json", lang.tag());
        let texts: Value = serde_json::from_str(&read(&file)).unwrap();
        for (group, kinds) in &kinds {
            let words = texts["mep"][group].as_object().unwrap();
            let have: BTreeSet<String> = words.keys().cloned().collect();
            assert_eq!(&have, kinds, "{file} {group}");
        }
    }
}
