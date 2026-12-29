// SPDX-License-Identifier: AGPL-3.0-or-later
//! The building services in the model (PR 8.2), on `house-a` with an outdoor and an indoor
//! unit, a net with its runs and a branch, an appliance and three openings: the block loads and
//! saves byte for byte, a house without one has none in its file, every reference and every
//! number that cannot be is found, the journal records what comes and goes element by element,
//! and the hashes of what the services were designed from tell what has changed.
//!
//! `tests/mep/ifc/project.json` is a small house with at least one of everything;
//! `SIKKATU_MODEL_WRITE=1` rewrites it in the canonical form after a change of the schema.

use std::path::PathBuf;

use serde_json::{json, Value};
use sikkatu_model::mep::basis;
use sikkatu_model::*;

fn house_a() -> Project {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/house-a/project.json");
    from_json_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn said(value: Value, quote: &str) -> Value {
    json!({"value": value, "source": {"kind": "user", "op": 2, "quote": quote}})
}

fn services() -> Value {
    let o = json!({"op": 2, "rule": "vrf.route"});
    json!({
        "inputs": {
            "indoor": {"t_c": said(json!(25), "25 degrees"), "rh_pct": said(json!(55), "55 %")},
            "dhw": {"t_tank_c": {"value": 60, "source": {"kind": "default", "rule": "mep.dhw"}}},
            "cool_rooms": [{"room": "spc-4", "cool": said(json!(false), "not the bath")}],
            "fixtures": [{"room": "spc-9", "kinds": said(json!(["shower", "wc"]), "no bath")}],
            "water_inlet": {"side": said(json!("S"), "from the south"),
                            "pressure_kpa": said(json!(300), "3 bar")},
            "sewer_outlet": {"pos_mm": said(json!([12800, 9000, -600]), "here")},
            "plant": {"pad": said(json!([[13500, 4500], [15500, 4500], [15500, 6500]]), "here")},
            "packs": [{"pack": "maker-1", "sha256": "0".repeat(64)}],
        },
        "equipment": [
            {"id": "eqp-1", "kind": "odu", "pack": "maker-1", "model": "OU-14",
             "pos_mm": [14000, 5000, 0], "size_mm": [990, 790, 1635], "net": "net-1",
             "chosen": {"index": 252, "need_w": 9100, "gives_w": 12200, "inside_c": 25,
                        "wet_c": 18.7,
                        "of_system": {"outside_c": 34.5, "ratio_pct": 56, "units": 1,
                                      "table_w": 12600, "keeps": 0.97, "equal_m": 21.5,
                                      "up_m": -2.6}},
             "ports": {"liquid": [13505, 5000, 300]}, "origin": o},
            {"id": "eqp-2", "kind": "idu", "room": "spc-3", "pos_mm": [11000, 5800, 2550],
             "rot_deg": 90, "size_mm": [570, 570, 260], "ports": {"liquid": [11285, 5800, 2700]},
             "form": "cassette", "net": "net-1",
             "chosen": {"index": 22, "need_w": 1500, "need_sensible_w": 1100, "gives_w": 2100,
                        "gives_sensible_w": 1600, "inside_c": 25, "wet_c": 18.7},
             "locked": true, "origin": o},
        ],
        "by_loads": {"made_from": "1".repeat(64), "preliminary": true},
        "nets": [{"id": "net-1", "kind": "refrigerant", "system": "VRF-1", "pack": "maker-1",
                  "charge_kg": {"r1": 4.9, "r2": 1.0, "r3": 7.2}, "origin": o}],
        "segments": [
            {"id": "seg-1", "net": "net-1", "pipe": "liquid", "d_mm": 9.53, "wall_mm": 0.8,
             "material": "copper", "insulation_mm": 20, "level": "ceiling_void",
             "path": [[13505, 5000, 300], [13505, 5000, 2700], [12000, 5000, 2700]], "origin": o},
            {"id": "seg-2", "net": "net-1", "pipe": "liquid", "d_mm": 6.35, "material": "copper",
             "path": [[12000, 5000, 2700], [12000, 5800, 2700], [11285, 5800, 2700]], "origin": o},
        ],
        "fittings": [{"id": "fit-1", "net": "net-1", "kind": "branch_joint", "model": "FQ-01",
                      "pos_mm": [12000, 5000, 2700], "origin": o}],
        "fixtures": [{"id": "fxt-1", "kind": "wc", "room": "spc-4", "pos_mm": [12300, 9000, 0],
                      "size_mm": [360, 680, 780],
                      "ports": {"cold": [12500, 8800, 250], "waste": [12500, 9000, 180]},
                      "origin": o}],
        "openings": [
            {"id": "mop-1", "host": "wal-4", "kind": "refrig", "shape": {"d_mm": 110},
             "offset_mm": 1000, "axis_z_mm": 2700,
             "sleeve": {"od_mm": 110, "wall_mm": 3.2, "length_mm": 200, "material": "pvc",
                        "set": "PVC-U SN4"},
             "for": ["seg-1"], "locked": true, "origin": o},
            {"id": "mop-2", "host": "slb-6", "kind": "riser",
             "shape": {"w_mm": 300, "h_mm": 200}, "x_mm": 12000, "y_mm": 10800, "for": [],
             "origin": o},
            {"id": "mop-3", "host": "ftg-20", "kind": "sewer", "shape": {"d_mm": 160},
             "offset_mm": 1400, "axis_z_mm": -300, "for": ["eqp-1"], "origin": o},
        ],
    })
}

/// A value as the canonical file has it: `60` for `60.0`.
fn as_saved(v: &Value) -> Value {
    serde_json::from_str(&to_canonical(v).unwrap()).unwrap()
}

fn with(services: Value) -> Project {
    let mut p = house_a();
    let mut v = serde_json::to_value(&p).unwrap();
    v["mep"] = services;
    for prefix in ["eqp", "net", "seg", "fit", "fxt", "mop"] {
        v["meta"]["next_id"][prefix] = json!(10);
    }
    p = from_value(&v).unwrap_or_else(|i| panic!("{} {:?}", i.message, i.data));
    p.normalize();
    p
}

/// Sets the field at `at`, or takes it away.
fn set(v: &mut Value, at: &str, value: Value) {
    match v.pointer_mut(at) {
        Some(_) if value.is_null() => drop(patch::remove(v, at).unwrap()),
        Some(x) => *x = value,
        None => patch::add(v, at, value).unwrap(),
    }
}

/// The findings of a block changed at `at`.
fn findings(at: &str, value: Value) -> Vec<(String, Value)> {
    let mut m = services();
    set(&mut m, at, value);
    let issues = validate(&with(m));
    let place = |i: &Issue| {
        let path = i.data.as_ref().and_then(|d| d.get("path")).cloned();
        path.unwrap_or_else(|| json!(i.message))
    };
    issues
        .iter()
        .map(|i| (i.code.as_str().into(), place(i)))
        .collect()
}

#[test]
fn the_block_loads_and_saves_byte_for_byte() {
    let p = with(services());
    let issues = validate(&p);
    assert!(issues.is_empty(), "{issues:#?}");
    let text = p.to_canonical_json().unwrap();
    assert_eq!(
        from_json_str(&text).unwrap().to_canonical_json().unwrap(),
        text
    );
    // As it was written, with nothing added.
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["mep"], as_saved(&services()));
    assert_eq!(p.element_count(), house_a().element_count() + 10);
}

#[test]
fn a_house_without_services_has_no_block() {
    let mut p = with(services());
    assert!(p.mep.clear_designed());
    assert!(!p.mep.clear_designed(), "nothing is left to take away");
    let v = as_saved(&serde_json::to_value(&p.mep).unwrap());
    let said = as_saved(&services()["inputs"]);
    assert_eq!(v["inputs"], said, "what was said stays");
    assert_eq!(v["equipment"], json!([]));
    p.mep.inputs = Default::default();
    p.meta.next_id = house_a().meta.next_id;
    assert_eq!(
        p.to_canonical_json().unwrap(),
        house_a().to_canonical_json().unwrap()
    );
}

#[test]
fn every_reference_is_followed() {
    for (at, there_is_none, place) in [
        ("/equipment/1/room", "spc-99", "eqp-2.room"),
        ("/equipment/0/net", "net-9", "eqp-1.net"),
        ("/equipment/1/port", "eqp-9:2", "eqp-2.port"),
        ("/segments/0/net", "net-9", "seg-1.net"),
        ("/fittings/0/net", "net-9", "fit-1.net"),
        ("/fixtures/0/room", "spc-99", "fxt-1.room"),
        ("/openings/0/host", "wal-99", "mop-1.host"),
        ("/openings/1/host", "slb-99", "mop-2.host"),
        ("/openings/2/host", "ftg-99", "mop-3.host"),
        ("/openings/0/for/0", "seg-9", "mop-1.for"),
        ("/openings/0/for/0", "eqp-9", "mop-1.for"),
    ] {
        let mut m = services();
        set(&mut m, at, json!(there_is_none));
        let issues = validate(&with(m));
        let missing = there_is_none.split(':').next().unwrap();
        assert_eq!(issues.len(), 1, "{at}: {issues:#?}");
        assert_eq!(issues[0].code, Code::RefMissing, "{at}");
        assert!(issues[0].message.contains(place), "{}", issues[0].message);
        assert!(issues[0].message.contains(missing), "{}", issues[0].message);
    }
    // A room the user spoke of may leave the program; the words are still theirs.
    assert_eq!(findings("/inputs/cool_rooms/0/room", json!("spc-99")), []);
}

#[test]
fn what_cannot_be_is_found() {
    let schema = |at: &str| vec![("schema-invalid".to_string(), json!(format!("/mep{at}")))];
    let run = "/segments/0";
    for (at, value, found) in [
        (
            "/inputs/indoor/rh_pct/value",
            json!(101),
            "/inputs/indoor/rh_pct/value",
        ),
        (
            "/inputs/indoor/t_c/value",
            json!(200),
            "/inputs/indoor/t_c/value",
        ),
        (
            "/inputs/water_inlet/pressure_kpa/value",
            json!(0),
            "/inputs/water_inlet/pressure_kpa/value",
        ),
        (
            "/inputs/plant/pad/value",
            json!([[0, 0], [1, 1]]),
            "/inputs/plant/pad/value",
        ),
        (
            "/inputs/packs/1",
            json!({"pack": "maker-1", "sha256": "1".repeat(64)}),
            "/inputs/packs",
        ),
        ("/equipment/0/valve", json!("check"), "/equipment/0/valve"),
        ("/equipment/0/port", json!("eqp-2:1"), "/equipment/0/port"),
        ("/equipment/0/form", json!("wall"), "/equipment/0/form"),
        (
            "/equipment/0/chosen/of_system",
            Value::Null,
            "/equipment/0/chosen/of_system",
        ),
        (
            "/equipment/1/chosen/gives_w",
            json!(0),
            "/equipment/1/chosen",
        ),
        ("/nets/0/charge_kg/r1", json!(-1), "/nets/0/charge_kg"),
        ("/segments/0/path", json!([[0, 0, 0]]), "/segments/0/path"),
        (
            "/segments/0/path/1",
            json!([13505, 5000, 300]),
            "/segments/0/path",
        ),
        ("/segments/0/pipe", Value::Null, "/segments/0/pipe"),
        ("/segments/0/d_mm", Value::Null, run),
        ("/segments/0/w_mm", json!(200), run),
        ("/segments/0/wall_mm", json!(5), "/segments/0/wall_mm"),
        ("/openings/0/x_mm", json!(5), "/openings/0"),
        ("/openings/1/y_mm", Value::Null, "/openings/1"),
        ("/openings/2/axis_z_mm", Value::Null, "/openings/2"),
        ("/openings/0/shape/d_mm", json!(109), "/openings/0/sleeve"),
        (
            "/openings/0/sleeve/wall_mm",
            json!(55),
            "/openings/0/sleeve",
        ),
    ] {
        assert_eq!(findings(at, value), schema(found), "{at}");
    }
    // Only a duct is flat, and only a control line may go without a size.
    let water = |kind: &str, size: Value| {
        let mut m = services();
        m["nets"] = json!([{"id": "net-1", "kind": kind, "origin": {"op": 2, "rule": "user"}}]);
        for s in m["segments"].as_array_mut().unwrap() {
            let o = s.as_object_mut().unwrap();
            o.retain(|k, _| ["id", "net", "path", "origin"].contains(&k.as_str()));
            o.extend(size.as_object().unwrap().clone());
        }
        validate(&with(m)).len()
    };
    let flat = json!({"w_mm": 200, "h_mm": 100});
    assert_eq!(water("exhaust_duct", flat.clone()), 0);
    assert_eq!(water("cold_water", flat), 2);
    assert_eq!(water("control", json!({})), 0);
    assert_eq!(water("sewer", json!({})), 2);
    for (at, value) in [
        ("/equipment/0/size_mm/2", json!(0)),
        ("/segments/0/insulation_mm", json!(-1)),
        ("/openings/1/shape/w_mm", json!(0)),
        ("/openings/0/sleeve/length_mm", json!(0)),
    ] {
        let at_all = findings(at, value);
        assert_eq!(at_all[0].0, "size-not-positive", "{at}: {at_all:?}");
    }
}

/// The heat a wall lets through, the sun a window lets in, the air under a door.
#[test]
fn what_the_heat_goes_through_is_of_the_types() {
    let types = |at: &str, value: f64| {
        let mut v = serde_json::to_value(house_a()).unwrap();
        let fact = json!({"value": value, "source": {"kind": "default", "rule": "walls"}});
        patch::add(&mut v, at, fact).unwrap();
        validate(&from_value(&v).unwrap()).len()
    };
    let (door, window) = ("/lib/opening_types/0", "/lib/opening_types/2");
    assert_eq!(types("/lib/wall_types/0/u_w_m2k", 0.6), 0);
    assert_eq!(types("/lib/wall_types/0/u_w_m2k", 0.0), 1);
    assert_eq!(types(&format!("{window}/shgc"), 0.4), 0);
    assert_eq!(types(&format!("{window}/shgc"), 1.4), 1);
    assert_eq!(types(&format!("{door}/shgc"), 0.4), 1);
    assert_eq!(types(&format!("{door}/transfer_cm2"), 200.0), 0);
    assert_eq!(types(&format!("{window}/transfer_cm2"), 200.0), 1);
}

#[test]
fn how_many_live_there_is_a_number_of_people() {
    let people = |n: u8| {
        let mut p = house_a();
        let source = Source::User {
            op: 1.try_into().unwrap(),
            quote: "we are four".into(),
        };
        p.brief.occupants = Some(Fact::new(n, source));
        validate(&p).len()
    };
    assert_eq!([people(0), people(1), people(20), people(21)], [1, 0, 0, 1]);
}

/// The journal: the first element and the first words come each as an entry of its own, and
/// the way back leaves a house without the block.
#[test]
fn the_journal_records_the_services_element_by_element() {
    let (old, new) = (house_a(), with(services()));
    let d = delta(&old, &new).unwrap();
    let mut back = revert_delta(&new, &d).unwrap();
    back.meta = old.meta.clone();
    assert_eq!(
        back.to_canonical_json().unwrap(),
        old.to_canonical_json().unwrap()
    );
    let mut there = apply_delta(&old, &d).unwrap();
    there.meta = new.meta.clone();
    assert_eq!(
        there.to_canonical_json().unwrap(),
        new.to_canonical_json().unwrap()
    );
    let ids: Vec<&str> = d
        .iter()
        .map(|e| e.id.as_str())
        .filter(|i| !i.is_empty())
        .collect();
    assert_eq!(ids.len(), 10, "{ids:?}");
    assert!(d
        .iter()
        .any(|e| e.id.is_empty() && e.path == "/mep/inputs/indoor"));
    assert!(!d.iter().any(|e| e.path == "/mep"));
    let mut moved = new.clone();
    moved.mep.equipment[0].pos_mm = Xyz::new(14100, 5000, 0);
    let d = delta(&new, &moved).unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].id.as_str(), d[0].path.as_str()), ("eqp-1", "/pos_mm"));
}

#[test]
fn the_basis_tells_what_has_changed() {
    let p = with(services());
    let was = basis(&p).unwrap();
    let differs = |change: &dyn Fn(&mut Project)| -> Vec<&'static str> {
        let mut q = p.clone();
        change(&mut q);
        was.differing(&basis(&q).unwrap())
    };
    let none: Vec<&str> = Vec::new();
    assert_eq!(differs(&|p| p.arch.walls[0].height_mm = Mm(3000)), ["arch"]);
    assert_eq!(differs(&|p| p.grid[0].pos_mm = Mm(2900)), ["arch"]);
    assert_eq!(
        differs(&|p| p.structure.slabs[0].thickness_mm = Mm(150)),
        ["struct"]
    );
    assert_eq!(
        differs(&|p| p.lib.wall_types[0].thickness_mm = Mm(150)),
        ["lib"]
    );
    assert_eq!(
        differs(&|p| p.mep.inputs.packs[0].sha256 = sha256_hex(b"x")),
        ["packs"]
    );
    let rh = |p: &mut Project, v: f64, words: &str| {
        let source = Source::User {
            op: 9.try_into().unwrap(),
            quote: words.into(),
        };
        p.mep.inputs.indoor.as_mut().unwrap().rh_pct = Some(Fact::new(Real(v), source));
    };
    assert_eq!(differs(&|p| rh(p, 50.0, "50 %")), ["inputs"]);
    assert_eq!(
        differs(&|p| rh(p, 55.0, "as I said, 55")),
        none,
        "the same said again"
    );
    let four = |p: &mut Project| {
        let source = Source::Assumption {
            reason: "two bedrooms".into(),
        };
        p.brief.occupants = Some(Fact::new(4, source));
    };
    assert_eq!(differs(&four), ["inputs"]);
    // What is designed, who made it and what is locked are not what it was designed from.
    assert_eq!(differs(&|p| p.mep.equipment.clear()), none);
    assert_eq!(differs(&|p| p.for_each_origin_mut(|o| *o = None)), none);
    assert_eq!(differs(&|p| p.mep.derived_from = Some(was.clone())), none);
}

/// The house with one of everything: valid, in the canonical form, and joined up. What is open
/// is where the house ends: the water comes, the waste, the condensate and the air leave.
#[test]
fn the_sample_has_one_of_everything_and_is_joined() {
    use sikkatu_model::joints::meetings;
    use sikkatu_model::mep::NetKind;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = dir.join("../tests/mep/ifc/project.json");
    let text = std::fs::read_to_string(&path).unwrap();
    let p = from_json_str(&text).unwrap_or_else(|i| panic!("{} {:?}", i.message, i.data));
    let made = p.to_canonical_json().unwrap();
    if std::env::var("SIKKATU_MODEL_WRITE").as_deref() == Ok("1") {
        std::fs::write(&path, &made).unwrap();
    } else {
        assert!(
            made == text,
            "tests/mep/ifc/project.json is not in canonical form"
        );
    }
    let issues = validate(&p);
    assert!(issues.is_empty(), "{issues:#?}");
    let words = |all: Vec<Value>| -> std::collections::BTreeSet<String> {
        all.iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    };
    let kinds = |list: Value| -> Vec<Value> {
        let items = list.as_array().unwrap().iter();
        items.map(|x| x["kind"].clone()).collect()
    };
    let mep = serde_json::to_value(&p.mep).unwrap();
    let counts = ["equipment", "nets", "fittings", "fixtures", "openings"]
        .map(|k| words(kinds(mep[k].clone())).len());
    // Every device, net, fitting and appliance there is; openings but for a cable's.
    assert_eq!(counts, [12, 9, 8, 10, 8]);
    let mut valves = p
        .mep
        .equipment
        .iter()
        .filter_map(|e| e.valve)
        .collect::<Vec<_>>();
    valves.sort();
    valves.dedup();
    assert_eq!(valves.len(), 7);
    let open: Vec<(NetKind, usize)> = meetings(&p)
        .iter()
        .filter(|m| m.joints().is_empty())
        .map(|m| (m.kind, m.ends.len()))
        .collect();
    assert_eq!(
        open,
        [
            (NetKind::Condensate, 1),
            (NetKind::ColdWater, 1),
            (NetKind::Sewer, 1),
            (NetKind::Sewer, 1),
            (NetKind::ExhaustDuct, 1),
            (NetKind::ExhaustDuct, 1),
        ]
    );
}
