// SPDX-License-Identifier: AGPL-3.0-or-later
//! Acceptance of the S-IFC probe: every required class is written, the
//! full variant carries at least 5000 bars, a second write gives the same
//! bytes, and reading back gives the same classes and the same GlobalIds.
use std::collections::{BTreeMap, BTreeSet};

use ifc::{EntityId, Model, Value};
use s_ifc_probe::{
    build, census, file_name, read, schema, write, Body, Rebar, REBAR_CLASSES, REQUIRED_CLASSES,
    VARIANTS,
};

/// Position of attribute `attr` in a record of `class` (inherited first).
fn slot(class: &str, attr: &str) -> usize {
    schema()
        .attribute_names(class)
        .iter()
        .position(|n| n.eq_ignore_ascii_case(attr))
        .unwrap_or_else(|| panic!("{class} has no attribute {attr}"))
}

fn enum_at(model: &Model, id: EntityId, class: &str, attr: &str) -> String {
    match model.get(id).and_then(|e| e.attribute(slot(class, attr))) {
        Some(Value::Enum(s)) => s.to_string(),
        other => panic!("{class}.{attr} of #{}: {other:?}", id.0),
    }
}

fn refs_at(model: &Model, id: EntityId, class: &str, attr: &str) -> Vec<EntityId> {
    match model.get(id).and_then(|e| e.attribute(slot(class, attr))) {
        Some(Value::List(items)) => items.iter().filter_map(Value::as_ref_id).collect(),
        Some(v) => v.as_ref_id().into_iter().collect(),
        None => Vec::new(),
    }
}

fn ids(model: &Model, class: &str) -> Vec<EntityId> {
    model.of_type(class).map(|(id, _)| id).collect()
}

fn class_of(model: &Model, id: EntityId) -> String {
    model
        .get(id)
        .map(|e| e.type_name.to_string())
        .unwrap_or_default()
}

#[test]
fn every_required_class_is_written() {
    for (rebar, body) in VARIANTS {
        let c = census(&build(rebar, body).model);
        let name = file_name(rebar, body);
        for class in REQUIRED_CLASSES {
            assert!(c.classes.contains_key(class), "{class} missing in {name}");
        }
        for class in REBAR_CLASSES {
            assert_eq!(
                c.classes.contains_key(class),
                rebar != Rebar::None,
                "{class} in {name}"
            );
        }
    }
}

#[test]
fn full_has_5000_bars_main_has_no_ligatures_none_has_no_bars() {
    let full = build(Rebar::Full, Body::Swept);
    assert!(full.bars >= 5000, "only {} bars", full.bars);
    assert_eq!(ids(&full.model, "IFCREINFORCINGBAR").len(), full.bars);

    let main = build(Rebar::Main, Body::Swept);
    assert!(main.bars > 0 && main.bars < full.bars);
    for id in ids(&main.model, "IFCREINFORCINGBAR") {
        assert_ne!(
            enum_at(&main.model, id, "IFCREINFORCINGBAR", "PredefinedType"),
            "LIGATURE"
        );
    }
    let full_ligatures = ids(&full.model, "IFCREINFORCINGBAR")
        .into_iter()
        .filter(|&id| enum_at(&full.model, id, "IFCREINFORCINGBAR", "PredefinedType") == "LIGATURE")
        .count();
    assert_eq!(main.bars + full_ligatures, full.bars);

    let none = build(Rebar::None, Body::Swept);
    assert_eq!(none.bars, 0);
    let c = census(&none.model);
    assert!(!c.classes.contains_key("IFCREINFORCINGBARTYPE"));
    assert_eq!(
        c.classes.get("IFCMATERIAL"),
        Some(&1),
        "no steel without bars"
    );
}

#[test]
fn second_write_is_byte_identical() {
    for (rebar, body) in VARIANTS {
        let a = write(&build(rebar, body).model);
        let b = write(&build(rebar, body).model);
        assert!(
            a == b,
            "{} differs between two writes",
            file_name(rebar, body)
        );
    }
}

#[test]
fn read_back_has_the_same_classes_and_global_ids() {
    for (rebar, body) in VARIANTS {
        let house = build(rebar, body);
        let written = census(&house.model);
        let back = census(&read(&write(&house.model)).expect("read back"));
        let name = file_name(rebar, body);
        assert_eq!(written.classes, back.classes, "classes of {name}");
        assert_eq!(written.products, back.products, "products of {name}");
        assert_eq!(written.guids, back.guids, "GlobalIds of {name}");
        assert_eq!(back.roots, back.guids.len(), "duplicate GlobalId in {name}");
    }
}

#[test]
fn elements_keep_their_global_ids_across_variants() {
    let none = census(&build(Rebar::None, Body::Swept).model).guids;
    for (rebar, body) in VARIANTS {
        let g = census(&build(rebar, body).model).guids;
        let missing: Vec<&String> = none.difference(&g).collect();
        assert!(
            missing.is_empty(),
            "{}: {missing:?}",
            file_name(rebar, body)
        );
    }
}

#[test]
fn bars_are_typed_aggregated_and_steel() {
    let house = build(Rebar::Full, Body::Swept);
    let m = &house.model;
    let bars: BTreeSet<EntityId> = ids(m, "IFCREINFORCINGBAR").into_iter().collect();

    let mut typed: BTreeMap<EntityId, EntityId> = BTreeMap::new();
    for rel in ids(m, "IFCRELDEFINESBYTYPE") {
        let ty = refs_at(m, rel, "IFCRELDEFINESBYTYPE", "RelatingType")[0];
        assert_eq!(class_of(m, ty), "IFCREINFORCINGBARTYPE");
        for bar in refs_at(m, rel, "IFCRELDEFINESBYTYPE", "RelatedObjects") {
            assert!(
                typed.insert(bar, ty).is_none(),
                "bar #{} typed twice",
                bar.0
            );
        }
    }
    assert_eq!(
        typed.keys().copied().collect::<BTreeSet<_>>(),
        bars,
        "every bar has one type"
    );

    let hosts = ["IFCFOOTING", "IFCSLAB", "IFCBEAM", "IFCCOLUMN", "IFCPILE"];
    let mut hosted = BTreeSet::new();
    for rel in ids(m, "IFCRELAGGREGATES") {
        let whole = refs_at(m, rel, "IFCRELAGGREGATES", "RelatingObject")[0];
        for part in refs_at(m, rel, "IFCRELAGGREGATES", "RelatedObjects") {
            if bars.contains(&part) {
                assert!(
                    hosts.contains(&class_of(m, whole).as_str()),
                    "host {}",
                    class_of(m, whole)
                );
                assert!(hosted.insert(part), "bar #{} in two hosts", part.0);
            }
        }
    }
    assert_eq!(hosted, bars, "every bar has one host");

    // Deprecated in IFC4 on the occurrence: their place is the type and the material.
    for &bar in &bars {
        for attr in [
            "SteelGrade",
            "NominalDiameter",
            "CrossSectionArea",
            "BarLength",
        ] {
            let v = m
                .get(bar)
                .and_then(|e| e.attribute(slot("IFCREINFORCINGBAR", attr)));
            assert_eq!(v, Some(&Value::Null), "bar #{} sets {attr}", bar.0);
        }
    }
    let types = ids(m, "IFCREINFORCINGBARTYPE");
    assert_eq!(types.len(), house.bar_types);
    for &ty in &types {
        for attr in [
            "NominalDiameter",
            "CrossSectionArea",
            "BarLength",
            "BarSurface",
        ] {
            let v = m
                .get(ty)
                .and_then(|e| e.attribute(slot("IFCREINFORCINGBARTYPE", attr)));
            assert!(
                !matches!(v, None | Some(Value::Null)),
                "type #{} lacks {attr}",
                ty.0
            );
        }
    }
    let steel_typed: BTreeSet<EntityId> = ids(m, "IFCRELASSOCIATESMATERIAL")
        .into_iter()
        .filter(|&rel| {
            let mat = refs_at(m, rel, "IFCRELASSOCIATESMATERIAL", "RelatingMaterial")[0];
            m.get(mat).and_then(|e| e.text(0)) == Some("Steel A500C")
        })
        .flat_map(|rel| refs_at(m, rel, "IFCRELASSOCIATESMATERIAL", "RelatedObjects"))
        .collect();
    assert_eq!(
        steel_typed,
        types.into_iter().collect(),
        "steel on every bar type"
    );
}

#[test]
fn swept_and_mapped_bodies_are_built_as_designed() {
    let swept = build(Rebar::Full, Body::Swept);
    let c = census(&swept.model);
    assert_eq!(c.classes.get("IFCSWEPTDISKSOLID"), Some(&swept.bars));
    assert_eq!(c.classes.get("IFCMAPPEDITEM"), None);

    let mapped = build(Rebar::Full, Body::Mapped);
    let c = census(&mapped.model);
    assert_eq!(c.classes.get("IFCMAPPEDITEM"), Some(&mapped.bars));
    assert_eq!(c.classes.get("IFCSWEPTDISKSOLID"), Some(&mapped.bar_types));
    assert_eq!(
        c.classes.get("IFCREPRESENTATIONMAP"),
        Some(&mapped.bar_types)
    );
}

#[test]
fn door_and_window_fill_two_openings_of_one_wall() {
    let m = build(Rebar::None, Body::Swept).model;
    let voids = ids(&m, "IFCRELVOIDSELEMENT");
    assert_eq!(voids.len(), 2);
    let walls: BTreeSet<EntityId> = voids
        .iter()
        .map(|&v| refs_at(&m, v, "IFCRELVOIDSELEMENT", "RelatingBuildingElement")[0])
        .collect();
    assert_eq!(walls.len(), 1);
    assert_eq!(class_of(&m, *walls.iter().next().unwrap()), "IFCWALL");
    let mut filled: Vec<String> = ids(&m, "IFCRELFILLSELEMENT")
        .into_iter()
        .map(|f| {
            class_of(
                &m,
                refs_at(&m, f, "IFCRELFILLSELEMENT", "RelatedBuildingElement")[0],
            )
        })
        .collect();
    filled.sort();
    assert_eq!(filled, ["IFCDOOR", "IFCWINDOW"]);
}

#[test]
fn foundation_roof_and_stair_use_the_intended_types() {
    let m = build(Rebar::None, Body::Swept).model;
    let mut footing: BTreeMap<String, usize> = BTreeMap::new();
    for id in ids(&m, "IFCFOOTING") {
        *footing
            .entry(enum_at(&m, id, "IFCFOOTING", "PredefinedType"))
            .or_default() += 1;
    }
    assert_eq!(footing.get("PILE_CAP"), Some(&2), "raft and separate cap");
    assert_eq!(footing.get("FOOTING_BEAM"), Some(&17), "grade beams");
    for id in ids(&m, "IFCPILE") {
        assert_eq!(enum_at(&m, id, "IFCPILE", "PredefinedType"), "DRIVEN");
    }
    let roof = ids(&m, "IFCROOF")[0];
    assert_eq!(enum_at(&m, roof, "IFCROOF", "PredefinedType"), "GABLE_ROOF");
    let parts: Vec<EntityId> = ids(&m, "IFCRELAGGREGATES")
        .into_iter()
        .filter(|&rel| refs_at(&m, rel, "IFCRELAGGREGATES", "RelatingObject") == [roof])
        .flat_map(|rel| refs_at(&m, rel, "IFCRELAGGREGATES", "RelatedObjects"))
        .collect();
    assert_eq!(parts.len(), 2);
    for p in parts {
        assert_eq!(enum_at(&m, p, "IFCSLAB", "PredefinedType"), "ROOF");
    }
    let stair = ids(&m, "IFCSTAIR")[0];
    assert_eq!(
        enum_at(&m, stair, "IFCSTAIR", "PredefinedType"),
        "STRAIGHT_RUN_STAIR"
    );
}

/// SikkatuCAD's own mesher meshes every product of both full variants, called
/// as `CadLib` does: `cadbridge::api_global::call` with `"path"`, then `close_all`.
#[cfg(feature = "cad-lib")]
#[test]
fn sikkatucad_meshes_every_product() {
    let dir = std::env::temp_dir().join(format!("s-ifc-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for body in [Body::Swept, Body::Mapped] {
        let path = dir.join(file_name(Rebar::Full, body));
        std::fs::write(&path, write(&build(Rebar::Full, body).model)).unwrap();
        let request = serde_json::json!({"op": "mesh_report", "path": path, "detail": "problems"});
        let (status, reply) = cadbridge::api_global::call(&request.to_string(), true);
        let _ = cadbridge::api_global::call(r#"{"op":"close_all"}"#, true);
        assert_eq!(status, 200, "{body:?}: {reply}");
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["ok"], true, "{body:?}: {reply}");
        let data = &reply["data"];
        let totals = &data["totals"];
        assert_eq!(totals["failed"], 0, "{body:?}: {data}");
        assert_eq!(totals["ok"], totals["products"], "{body:?}: {totals}");
        assert!(
            data.get("verdict").is_none(),
            "{body:?}: {}",
            data["verdict"]
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
