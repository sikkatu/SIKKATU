// SPDX-License-Identifier: AGPL-3.0-or-later
//! The IFC of the samples: the same bytes twice, the products and `GlobalId`s of the
//! model read back, the ids in `SKT_Element`, Russian names through the STEP encoding,
//! and no error from the schema validation of `openbim-ifc` and from the rules IFC4 sets
//! for geometry. The axes of the walls meet at their nodes, and the axes of the building
//! are in the file (PR 3.19).

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use ifc::Value;
use sikkatu_ifc::{
    build, expected, expected_with, export, guid, planned, read_census, IfcOptions, Quantity,
    QuantityOf, Rebar,
};
use sikkatu_model::facade::skins;
use sikkatu_model::rafters::{bodies, PartKind, RoofFrame};
use sikkatu_model::solid::Solid;
use sikkatu_model::walls::{
    lay, made, CoreSaid, Facing, FacingSaid, Insulation, InsulationSaid, LayerOf, WallsSaid,
};
use sikkatu_model::{from_json_str, Masonry, Mm, OpeningKind, Origin, Project, Source};

fn sample(name: &str) -> Project {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures")
        .join(name)
        .join("project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

const SAMPLES: [&str; 2] = ["house-a", "house-b"];

#[test]
fn the_same_model_gives_the_same_bytes() {
    for name in SAMPLES {
        let p = sample(name);
        let a = export(&p, &IfcOptions::default()).unwrap();
        let b = export(&p, &IfcOptions::default()).unwrap();
        assert_eq!(a, b, "{name}");
        // Bars arrive with phase 5: until then the value of `rebar` changes nothing.
        for rebar in [Rebar::Main, Rebar::None] {
            let c = export(
                &p,
                &IfcOptions {
                    rebar,
                    ..IfcOptions::default()
                },
            )
            .unwrap();
            assert_eq!(a, c, "{name} {rebar:?}");
        }
        let text = String::from_utf8(a).unwrap();
        assert!(text.starts_with("ISO-10303-21;"), "{name}");
        assert!(
            text.contains(&format!(
                "'{}'",
                p.meta.updated_at.as_str().trim_end_matches('Z')
            )),
            "the header carries the time of the model"
        );
    }
}

#[test]
fn read_back_gives_the_products_of_the_model() {
    for name in SAMPLES {
        let p = sample(name);
        let bytes = export(&p, &IfcOptions::default()).unwrap();
        let found = read_census(&bytes).unwrap();
        let want = expected(&p);
        assert_eq!(found, want, "{name}");
        assert_eq!(found.repeated, 0, "{name}: every GlobalId once");
        // One product per element of the model, keyed by its id.
        let elements = p.levels.len()
            + p.arch.spaces.len()
            + p.arch.walls.len()
            + p.arch.openings.len()
            + p.arch.stairs.len()
            + p.arch.roofs.len()
            + p.structure.slabs.len()
            + p.structure.columns.len()
            + p.structure.beams.len()
            + p.structure.footings.len()
            + p.structure.piles.len();
        let with_id: Vec<_> = planned(&p).into_iter().filter(|x| x.id.is_some()).collect();
        assert_eq!(with_id.len(), elements, "{name}");
        for x in &with_id {
            let id = x.id.as_deref().unwrap();
            assert_eq!(x.guid, guid(p.meta.uuid.as_str(), &[id]), "{name} {id}");
            assert!(found.guids.contains(&x.guid), "{name} {id}");
        }
        // A broken file is not a census.
        assert!(read_census(b"ISO-10303-21;\nDATA;\n#1=IFCWALL(").is_err());
    }
}

/// The text of a typed value (`IFCIDENTIFIER('wal-1')`).
fn inner_text(v: &Value) -> Option<&str> {
    match v {
        Value::Text(s) => Some(s),
        Value::Typed { value, .. } => inner_text(value),
        _ => None,
    }
}

#[test]
fn skt_element_carries_the_ids_and_names_stay_russian() {
    let p = sample("house-a");
    let bytes = export(&p, &IfcOptions::default()).unwrap();
    let m = ifc::from_step_bytes(&bytes).unwrap();
    let mut ids = BTreeSet::new();
    let mut origins = 0;
    let mut long_names = BTreeSet::new();
    for (_, e) in m.iter() {
        match &*e.type_name {
            "IFCPROPERTYSINGLEVALUE" if e.text(0) == Some("id") => {
                ids.insert(e.attribute(2).and_then(inner_text).unwrap().to_string());
            }
            "IFCPROPERTYSINGLEVALUE" if e.text(0) == Some("origin") => origins += 1,
            "IFCSPACE" => {
                long_names.insert(e.text(7).unwrap_or_default().to_string());
            }
            _ => {}
        }
    }
    let want: BTreeSet<String> = planned(&p).into_iter().filter_map(|x| x.id).collect();
    assert_eq!(ids, want);
    assert_eq!(
        origins,
        want.len(),
        "the samples give every element its origin"
    );
    let names: BTreeSet<String> = p.arch.spaces.iter().map(|s| s.name.clone()).collect();
    assert_eq!(long_names, names);
    assert!(
        names.iter().any(|n| !n.is_ascii()),
        "the sample has Russian names"
    );
}

/// What the schema and its rules, those of geometry too (PR 3.19), have against a file.
fn faults(m: &ifc::Model) -> Vec<String> {
    use ifc::validate::Severity::{Error, EvaluationError};
    let report = ifc::validate::validate(m, sikkatu_ifc::schema());
    let schema = report
        .findings()
        .iter()
        .filter(|f| matches!(f.severity, Error | EvaluationError))
        .map(|f| format!("{}: {}", f.rule, f.message));
    let geometry = ifc::geometry::rules::validate_model(m);
    let geometry = geometry
        .iter()
        .map(|v| format!("{} {}: {}", v.type_name, v.rule, v.detail));
    schema.chain(geometry).collect()
}

#[test]
fn the_file_passes_the_schema_validation() {
    for name in SAMPLES {
        let m = build(&sample(name), &IfcOptions::default()).unwrap();
        let errors = faults(&m);
        assert!(errors.is_empty(), "{name}:\n{}", errors.join("\n"));
    }
}

/// The rules of geometry do speak: a direction of no length is found by them and not by
/// the schema alone (PR 3.19).
#[test]
fn a_broken_direction_is_found() {
    let bytes = export(&sample("house-a"), &IfcOptions::default()).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let broken = text.replacen("IFCDIRECTION((1.,0.,0.))", "IFCDIRECTION((0.,0.,0.))", 1);
    assert_ne!(text, broken);
    let m = ifc::from_step_bytes(broken.as_bytes()).unwrap();
    assert!(
        faults(&m).iter().any(|f| f.starts_with("IFCDIRECTION")),
        "{:?}",
        faults(&m)
    );
}

/// The points of a polyline of a file.
fn polyline(m: &ifc::Model, id: ifc::EntityId) -> Vec<Vec<f64>> {
    let e = m.get(id).unwrap();
    assert_eq!(&*e.type_name, "IFCPOLYLINE");
    let Some(Value::List(points)) = e.attribute(0) else {
        panic!("{e:?}")
    };
    let coordinates = |p: &Value| match p {
        Value::Ref(p) => match m.get(*p).unwrap().attribute(0) {
            Some(Value::List(c)) => c
                .iter()
                .map(|x| match x {
                    Value::Real(x) => *x,
                    other => panic!("{other:?}"),
                })
                .collect(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    points.iter().map(coordinates).collect()
}

fn refs_of(v: Option<&Value>) -> Vec<ifc::EntityId> {
    match v {
        Some(Value::Ref(id)) => vec![*id],
        Some(Value::List(l)) => l.iter().flat_map(|x| refs_of(Some(x))).collect(),
        _ => Vec::new(),
    }
}

/// The axis of a wall in the file runs from node to node, though its body stops at the
/// columns: the axes of neighbouring walls meet, and another program closes the rooms by
/// them (PR 3.19).
#[test]
fn the_axes_of_the_walls_meet_at_their_nodes() {
    for name in SAMPLES {
        let p = sample(name);
        let m = build(&p, &IfcOptions::default()).unwrap();
        let mut seen = 0;
        for (_, e) in m.iter().filter(|(_, e)| &*e.type_name == "IFCWALL") {
            let id = e.text(2).unwrap();
            let w = p.arch.walls.iter().find(|w| w.id.as_str() == id).unwrap();
            let shape = m.get(refs_of(e.attribute(6))[0]).unwrap();
            let axis = refs_of(shape.attribute(2))
                .into_iter()
                .map(|r| m.get(r).unwrap())
                .find(|r| r.text(1) == Some("Axis"))
                .unwrap();
            let points = polyline(&m, refs_of(axis.attribute(3))[0]);
            let (dx, dy) = (w.b.0 .0 - w.a.0 .0, w.b.1 .0 - w.a.1 .0);
            let len = ((dx * dx + dy * dy) as f64).sqrt();
            assert_eq!(points, vec![vec![0.0, 0.0], vec![len, 0.0]], "{name} {id}");
            seen += 1;
        }
        assert_eq!(seen, p.arch.walls.len(), "{name}");
    }
}

/// The axes of the building: one `IfcGrid` in the lowest storey, a line for each axis of
/// the model with its mark, where the model has it (PR 3.19).
#[test]
fn the_axes_of_the_building_are_in_the_file() {
    for name in SAMPLES {
        let p = sample(name);
        let m = build(&p, &IfcOptions::default()).unwrap();
        let grids: Vec<_> = m
            .iter()
            .filter(|(_, e)| &*e.type_name == "IFCGRID")
            .collect();
        assert_eq!(grids.len(), 1, "{name}");
        let (id, grid) = grids[0];
        let mut found = BTreeSet::new();
        for (dir, k) in [("y", 7), ("x", 8)] {
            for a in refs_of(grid.attribute(k)) {
                let a = m.get(a).unwrap();
                let line = polyline(&m, refs_of(a.attribute(1))[0]);
                found.insert(format!("{dir} {} {line:?}", a.text(0).unwrap()));
            }
        }
        let want: BTreeSet<String> = p
            .grid
            .iter()
            .map(|a| {
                let (at, from, to) = (a.pos_mm.0 as f64, a.from_mm.0 as f64, a.to_mm.0 as f64);
                match a.dir {
                    sikkatu_model::GridDir::X => {
                        format!("x {} {:?}", a.label, [[at, from], [at, to]])
                    }
                    sikkatu_model::GridDir::Y => {
                        format!("y {} {:?}", a.label, [[from, at], [to, at]])
                    }
                }
            })
            .collect();
        assert_eq!(found, want, "{name}");
        // In the lowest storey, and on it.
        let lowest = p.levels.iter().min_by_key(|l| l.elevation_mm.0).unwrap();
        let storey = m
            .iter()
            .filter(|(_, e)| &*e.type_name == "IFCRELCONTAINEDINSPATIALSTRUCTURE")
            .find(|(_, e)| refs_of(e.attribute(4)).contains(&id))
            .map(|(_, e)| m.get(refs_of(e.attribute(5))[0]).unwrap())
            .unwrap();
        assert_eq!(storey.text(2), Some(lowest.name.as_str()), "{name}");
    }
    // A model without axes has no grid, and its census expects none.
    let mut p = sample("house-a");
    p.grid.clear();
    p.structure = Default::default();
    let bytes = export(&p, &IfcOptions::default()).unwrap();
    let found = read_census(&bytes).unwrap();
    assert_eq!(found.products.get("IFCGRID"), None);
    assert_eq!(found, expected(&p));
}

#[test]
fn a_model_that_does_not_resolve_is_refused() {
    let mut p = sample("house-a");
    p.lib.sections.clear();
    let e = export(&p, &IfcOptions::default()).unwrap_err();
    assert!(e.0.contains("section"), "{e}");
}

/// The first variant of the plan of reference of b02 (two storeys under a shed roof)
/// as a model.
fn generated() -> Project {
    variant("b02", 0)
}

/// Variant `k` of the plan of reference `name` as a model.
fn variant(name: &str, k: usize) -> Project {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../tests/plans/{name}.seed1.json"));
    let run: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let c = &run["candidates"][k];
    let mut p = sample("empty");
    let de = |v: &serde_json::Value| v.clone();
    p.levels = serde_json::from_value(de(&c["levels"])).unwrap();
    p.grid = serde_json::from_value(de(&c["grid"])).unwrap();
    p.lib.materials = serde_json::from_value(de(&c["lib"]["materials"])).unwrap();
    p.lib.wall_types = serde_json::from_value(de(&c["lib"]["wall_types"])).unwrap();
    p.lib.opening_types = serde_json::from_value(de(&c["lib"]["opening_types"])).unwrap();
    p.arch = serde_json::from_value(de(&c["arch"])).unwrap();
    p
}

#[test]
fn a_generated_plan_carries_its_types_sizes_and_sloping_walls() {
    let p = generated();
    assert!(
        p.arch.walls.iter().any(|w| w.height_b_mm.is_some()),
        "walls under the slope"
    );
    let m = build(&p, &IfcOptions::default()).unwrap();
    let errors = faults(&m);
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    let count = |class: &str| m.iter().filter(|(_, e)| &*e.type_name == class).count();
    // One type per opening type and way of opening, each tied to its doors or windows.
    assert!(count("IFCDOORTYPE") >= 1 && count("IFCWINDOWTYPE") >= 1);
    assert_eq!(
        count("IFCRELDEFINESBYTYPE"),
        count("IFCDOORTYPE") + count("IFCWINDOWTYPE")
    );
    assert!(count("IFCDOORPANELPROPERTIES") >= count("IFCDOORTYPE"));
    // Every door and window has the size of its opening.
    let widths: BTreeSet<String> = p
        .arch
        .openings
        .iter()
        .map(|o| format!("{} {}", o.id.as_str(), o.width_mm.0))
        .collect();
    let mut found = BTreeSet::new();
    for (_, e) in m.iter() {
        if matches!(&*e.type_name, "IFCDOOR" | "IFCWINDOW") {
            let name = e.text(2).unwrap().to_string();
            let width = match e.attribute(9) {
                Some(Value::Real(w)) => *w,
                other => panic!("{name}: OverallWidth {other:?}"),
            };
            assert!(
                matches!(e.attribute(8), Some(Value::Real(h)) if *h > 0.0),
                "{name}"
            );
            found.insert(format!("{name} {}", width as i64));
        }
    }
    assert_eq!(found, widths);
}

/// The real numbers of a list or of an entity whose first attribute is one.
fn numbers(m: &ifc::Model, v: Option<&Value>) -> Vec<f64> {
    match v {
        Some(Value::Ref(id)) => numbers(m, m.get(*id).unwrap().attribute(0)),
        Some(Value::List(l)) => l.iter().flat_map(|x| numbers(m, Some(x))).collect(),
        Some(Value::Real(x)) => vec![*x],
        _ => Vec::new(),
    }
}

/// The solids of the body of an element.
fn solids<'m>(m: &'m ifc::Model, e: &ifc::Entity) -> Vec<&'m ifc::Entity> {
    let shape = m.get(refs_of(e.attribute(6))[0]).unwrap();
    let reps = refs_of(shape.attribute(2)).into_iter();
    let body = reps
        .map(|r| m.get(r).unwrap())
        .find(|r| r.text(1) == Some("Body"));
    let items = refs_of(body.unwrap().attribute(3)).into_iter();
    items.map(|r| m.get(r).unwrap()).collect()
}

/// A gable, a hip roof and one with two slopes (PR 5.7), the first variants of b09, b11 and
/// b12: the wall of a gable is one body with its peak under the ridge, and slopes that meet
/// are swept straight up by the thickness of the roof across them, of the steeper where there
/// are two, so that they meet above as they do below.
#[test]
fn slopes_meet_and_a_gable_is_one_body() {
    for (name, kind, slopes) in [
        ("b09", "GABLE_ROOF", 2),
        ("b11", "HIP_ROOF", 4),
        ("b12", "HIP_ROOF", 8),
    ] {
        let p = variant(name, 0);
        let m = build(&p, &IfcOptions::default()).unwrap();
        let errors = faults(&m);
        assert!(errors.is_empty(), "{name}: {}", errors.join("\n"));
        let of = |class: &'static str| m.iter().filter(move |(_, e)| &*e.type_name == class);
        let is = |e: &ifc::Entity, k: usize, what: &str| matches!(e.attribute(k), Some(Value::Enum(x)) if &**x == what);
        assert!(of("IFCROOF").all(|(_, e)| is(e, 8, kind)), "{name}");
        let roof = &p.arch.roofs[0];
        let mut seen = 0;
        for (_, slab) in of("IFCSLAB").filter(|(_, e)| is(e, 8, "ROOF")) {
            let [solid] = solids(&m, slab)[..] else {
                panic!("{name}: one body for a slope")
            };
            // The axes of the slope: its normal, the way of its first side.
            let place = m.get(refs_of(slab.attribute(5))[0]).unwrap();
            let axes = m.get(refs_of(place.attribute(1))[0]).unwrap();
            let unit = |v: Vec<f64>| {
                let len = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                [v[0] / len, v[1] / len, v[2] / len]
            };
            let (n, u) = (
                unit(numbers(&m, axes.attribute(1))),
                unit(numbers(&m, axes.attribute(2))),
            );
            let v = [
                n[1] * u[2] - n[2] * u[1],
                n[2] * u[0] - n[0] * u[2],
                n[0] * u[1] - n[1] * u[0],
            ];
            let way = unit(numbers(&m, solid.attribute(2)));
            let up = [0, 1, 2].map(|k| way[0] * u[k] + way[1] * v[k] + way[2] * n[k]);
            assert!(
                up[0].abs() < 1e-6 && up[1].abs() < 1e-6 && up[2] > 0.999_999,
                "{up:?}"
            );
            let depth = numbers(&m, solid.attribute(3))[0];
            let thick = roof.thickness_or_default().0 as f64;
            let (have, want) = match sikkatu_model::roof::upright_mm(roof) {
                Some(high) => (depth, high),
                None => (depth * n[2], thick),
            };
            assert!((have - want).abs() < 1e-3, "{name}: {have} for {want}");
            seen += 1;
        }
        assert_eq!((seen, roof.planes.len()), (slopes, slopes), "{name}");
        // The walls that bend: the peak is a corner of their one body.
        let mut bent = 0;
        for (_, e) in of("IFCWALL") {
            let id = e.text(2).unwrap();
            let w = p.arch.walls.iter().find(|w| w.id.as_str() == id).unwrap();
            if w.bends.is_empty() {
                continue;
            }
            let profiles = solids(&m, e)
                .into_iter()
                .map(|s| refs_of(s.attribute(0))[0]);
            let outlines =
                profiles.map(|q| polyline(&m, refs_of(m.get(q).unwrap().attribute(2))[0]));
            let peak = [w.bends[0].at_mm.0 as f64, w.bends[0].height_mm.0 as f64];
            let with_peak = outlines.filter(|o| o.iter().any(|q| q[..] == peak));
            let corners: Vec<usize> = with_peak.map(|o| o.len()).collect();
            // Five corners, and the first of them once more: the line is closed.
            assert_eq!(corners, [6], "{name} {id}");
            bent += 1;
        }
        assert_eq!(bent > 0, kind == "GABLE_ROOF", "{name}");
    }
}

/// A body told by its flat sides: its points, and the corners of each side by their numbers.
fn face_set(m: &ifc::Model, set: &ifc::Entity) -> (Vec<Vec<f64>>, Vec<Vec<usize>>) {
    assert_eq!(&*set.type_name, "IFCPOLYGONALFACESET");
    let Some(Value::List(points)) = m.get(refs_of(set.attribute(0))[0]).unwrap().attribute(0)
    else {
        panic!("{set:?}")
    };
    let points = points.iter().map(|p| numbers(m, Some(p))).collect();
    let side = |id| {
        let Some(Value::List(at)) = m.get(id).unwrap().attribute(0) else {
            panic!("a side without corners")
        };
        let one = |v: &Value| match v {
            Value::Integer(n) => *n as usize - 1,
            other => panic!("{other:?}"),
        };
        at.iter().map(one).collect()
    };
    (
        points,
        refs_of(set.attribute(2)).into_iter().map(side).collect(),
    )
}

/// The frame of the roof of the sample (PR 5.7), of steel and of timber: every member is a
/// product of its own with its mark, a closed body cut as it is sawn, and so is every strap;
/// the covering lies on the rafters.
#[test]
fn the_members_of_a_roof_are_in_the_file() {
    let p = sample("house-a");
    for material in ["steel", "timber"] {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../tests/rafters/house-a.{material}.json"));
        let f: RoofFrame = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        let options = IfcOptions {
            rafters: Some(f.clone()),
            ..IfcOptions::default()
        };
        let bytes = export(&p, &options).unwrap();
        assert_eq!(bytes, export(&p, &options).unwrap());
        assert_eq!(read_census(&bytes).unwrap(), expected_with(&p, Some(&f)));
        assert_ne!(read_census(&bytes).unwrap(), expected(&p));
        let m = ifc::from_step_bytes(&bytes).unwrap();
        let errors = faults(&m);
        assert!(errors.is_empty(), "{material}: {}", errors.join("\n"));

        let products: Vec<_> = m
            .iter()
            .filter(|(_, e)| &*e.type_name == "IFCMEMBER")
            .map(|(_, e)| e)
            .collect();
        assert!(!f.braces.is_empty(), "a shed has straps");
        assert_eq!(products.len(), f.members.len() + f.braces.len());
        let storey = p.levels.iter().map(|l| l.elevation_mm.0).max().unwrap();
        let start = |e: &ifc::Entity| -> Vec<f64> {
            let place = m.get(refs_of(e.attribute(5))[0]).unwrap();
            let axes = m.get(refs_of(place.attribute(1))[0]).unwrap();
            let at = m.get(refs_of(axes.attribute(0))[0]).unwrap();
            numbers(&m, at.attribute(0))
        };
        // Its room, mm3, where all its sides close it.
        let room = |e: &ifc::Entity| -> f64 {
            let [body] = solids(&m, e)[..] else {
                panic!("{:?}: one body", e.text(2))
            };
            let (points, sides) = face_set(&m, body);
            let mut edges = std::collections::BTreeMap::new();
            let mut sum = 0.0;
            for side in &sides {
                for (i, a) in side.iter().enumerate() {
                    let b = &side[(i + 1) % side.len()];
                    let (times, way) = edges.entry((a.min(b), a.max(b))).or_insert((0, 0));
                    *times += 1;
                    *way += if a < b { 1 } else { -1 };
                    let [o, u, v] = [side[0], *a, *b].map(|n| &points[n]);
                    sum += o[0] * (u[1] * v[2] - u[2] * v[1])
                        + o[1] * (u[2] * v[0] - u[0] * v[2])
                        + o[2] * (u[0] * v[1] - u[1] * v[0]);
                }
            }
            let open = edges.values().filter(|e| **e != (2, 0)).count();
            assert_eq!(open, 0, "{:?}: edges of one side alone", e.text(2));
            sum / 6.0
        };
        let kind = |e: &ifc::Entity| match e.attribute(8) {
            Some(Value::Enum(x)) => x.to_string(),
            other => panic!("{other:?}"),
        };
        let mut over = 0.0f64;
        // The profile by its name in the shops, of steel alone (PR 5.4).
        let profiles: std::collections::BTreeSet<_> = products.iter().map(|e| e.text(4)).collect();
        let two = Some("2 x C100x50x20x2.3");
        let want = match material {
            "steel" => vec![
                two,
                Some("40x3"),
                Some("C100x50x20x2.3"),
                Some("C100x50x20x3.2"),
            ],
            _ => vec![None, Some("40x2")],
        };
        assert_eq!(profiles.into_iter().collect::<Vec<_>>(), want, "{material}");
        for (e, member) in products.iter().zip(&f.members) {
            assert_eq!(e.text(2), Some(member.mark.as_str()), "{material}");
            let part = f.parts.iter().find(|x| x.mark == member.mark).unwrap();
            let name = part.made.name.as_ref();
            assert!(name.is_none_or(|n| e.text(4).unwrap().ends_with(n.as_str())));
            let d = [0, 1, 2].map(|k| (member.b[k] - member.a[k]) as f64);
            let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
            let long = (flat * flat + d[2] * d[2]).sqrt();
            if matches!(part.kind, PartKind::Rafter | PartKind::Edge) {
                over = over.max(part.made.h_mm * long / flat);
            }
            let want: f64 = bodies(member, &part.made).iter().map(Solid::volume).sum();
            let have = room(e);
            assert!(
                (have - want).abs() < 1e-3 * want,
                "{}: {have} mm3 for {want}",
                member.mark
            );
            let [x, y, z] = member.a;
            assert_eq!(
                start(e),
                [x, y, z - storey].map(|v| v as f64),
                "{}",
                member.mark
            );
            let kind = kind(e);
            assert!(
                ["RAFTER", "PURLIN", "POST", "PLATE"].contains(&kind.as_str()),
                "{}: {kind}",
                member.mark
            );
        }
        for (e, strap) in products[f.members.len()..].iter().zip(&f.braces) {
            assert_eq!(
                (e.text(2), kind(e).as_str()),
                (Some(strap.mark.as_str()), "BRACE")
            );
            let part = f.parts.iter().find(|x| x.mark == strap.mark).unwrap();
            let d = [0, 1, 2].map(|k| (strap.b[k] - strap.a[k]) as f64);
            let long = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let want = long * part.made.b_mm * part.made.h_mm * f64::from(part.made.n);
            // Its corners are told to a hundredth of a millimetre, and it is thin.
            assert!((room(e) - want).abs() < 0.01 * want, "{}", strap.mark);
        }
        // The covering: no thinner than its battens, from the backs of the rafters up.
        let roof = &p.arch.roofs[0];
        let slope = &sikkatu_model::roof::slopes_of(roof)[0];
        let whole = roof.thickness_or_default().0 as f64 * slope.long();
        let over = over + f.lift_mm as f64;
        let slab = m.iter().find(|(_, e)| {
            let roof = matches!(e.attribute(8), Some(Value::Enum(x)) if &**x == "ROOF");
            &*e.type_name == "IFCSLAB" && roof
        });
        let [solid] = solids(&m, slab.unwrap().1)[..] else {
            panic!("one body for a slope")
        };
        let depth = numbers(&m, solid.attribute(3))[0];
        assert!(
            (depth - (whole - over).max(60.0)).abs() < 0.5,
            "{material}: {depth}"
        );
    }
}

/// The bodies of the walls of the plans of reference: no two of one storey cover each
/// other, every corner where a wall along X meets one along Y is filled, and the free
/// floor of each room has the net area of the model (PR 3.16); so it is with the parapets of the
/// terraces of a U (PR 5.7).
#[test]
fn walls_fill_each_corner_once_and_rooms_have_their_net_area() {
    use sikkatu_geom::ortho::Rect;
    for name in [
        "b01", "b02", "b03", "b04", "b05", "b06", "b09", "b11", "b12", "b32", "b33",
    ] {
        for k in 0..3 {
            let p = variant(name, k);
            for l in &p.levels {
                let walls: Vec<_> = p.arch.walls.iter().filter(|w| w.level == l.id).collect();
                // Thicknesses and places are even: every face lies on a whole millimetre.
                let body = |w: &sikkatu_model::Wall| -> Rect {
                    let t = p.lib.wall_types.iter().find(|t| t.id == w.wall_type);
                    // On the left of its axis the face in the rooms: a parapet stands over the
                    // outer side of its beam (PR 5.7).
                    let [left, right] = t.unwrap().faces().map(|f| f as i64);
                    let v = sikkatu_model::extent::wall_pieces(&p, w);
                    let (from, to) = (v[0].from_mm as i64, v[v.len() - 1].to_mm as i64);
                    let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
                    let s = (b.0 - a.0 + b.1 - a.1).signum();
                    let (u, v) = (s * from, s * to);
                    let on = |up: bool| {
                        if (s > 0) == up {
                            [left, right]
                        } else {
                            [right, left]
                        }
                    };
                    if a.1 == b.1 {
                        let [over, under] = on(true);
                        Rect::new(a.0 + u.min(v), a.1 - under, a.0 + u.max(v), a.1 + over)
                    } else {
                        let [over, under] = on(false);
                        Rect::new(a.0 - under, a.1 + u.min(v), a.0 + over, a.1 + u.max(v))
                    }
                };
                let bodies: Vec<Rect> = walls.iter().map(|w| body(w)).collect();
                for (i, a) in bodies.iter().enumerate() {
                    for (j, b) in bodies.iter().enumerate().skip(i + 1) {
                        let (x, y) = (&walls[i].id, &walls[j].id);
                        assert_eq!(a.overlap(b), 0, "{name} c{}: {x} and {y}", k + 1);
                    }
                }
                for w in &walls {
                    for v in &walls {
                        let across = (w.a.1 == w.b.1) && (v.a.0 == v.b.0);
                        let at = [w.a, w.b].into_iter().find(|e| *e == v.a || *e == v.b);
                        let (true, Some(at)) = (across, at) else {
                            continue;
                        };
                        let (x, y) = (at.0 .0, at.1 .0);
                        let (bv, bw) = (body(v), body(w));
                        let core = Rect::new(bv.x0, bw.y0, bv.x1, bw.y1);
                        let filled: i128 = bodies.iter().map(|b| b.overlap(&core)).sum();
                        assert_eq!(filled, core.area(), "{name} c{}: {x}, {y}", k + 1);
                    }
                }
            }
            for s in &p.arch.spaces {
                let area: i128 = sikkatu_model::extent::free_floor(&p, s)
                    .iter()
                    .map(|(outer, holes)| {
                        let of = |r: &Vec<(i64, i64)>| {
                            let c = r.iter().map(|&(x, y)| sikkatu_geom::Pt::new(x, y));
                            sikkatu_geom::Poly::new(c.collect()).area()
                        };
                        of(outer) - holes.iter().map(of).sum::<i128>()
                    })
                    .sum();
                let have = area as f64 / 1e6;
                let want = s.net_area_m2.0;
                // The model measures by the faces of the walls between their nodes; a
                // corner filled past a side of the room without a wall takes 100 cm².
                assert!(
                    (have - want).abs() < 0.026,
                    "{name} c{} {}: {have} m2, the model says {want}",
                    k + 1,
                    s.id
                );
            }
        }
    }
}

/// North and the place on the map (PR 3.16): the direction of true north against the Y
/// axis, the origin in metres of its zone of UTM; a project that knows neither says
/// neither, and the net area of each room goes with it.
#[test]
fn north_the_map_and_the_net_areas_are_in_the_file() {
    use sikkatu_model::{Deg, Fact, Hemisphere, Source, UtmOrigin};
    let mut p = sample("house-a");
    let source = || Source::Assumption {
        reason: "a test".into(),
    };
    p.site.north_angle_deg = Some(Fact::new(Deg(30.0), source()));
    p.site.utm_origin = Some(Fact::new(
        UtmOrigin {
            zone: 19,
            hemisphere: Hemisphere::S,
            east_mm: 344_210_000,
            north_mm: 6_301_455_000,
            grid_angle_deg: Default::default(),
        },
        source(),
    ));
    let text = |p: &Project| String::from_utf8(export(p, &IfcOptions::default()).unwrap()).unwrap();
    let m = build(&p, &IfcOptions::default()).unwrap();
    let one = |class: &str| {
        let v: Vec<_> = m.iter().filter(|(_, e)| &*e.type_name == class).collect();
        assert_eq!(v.len(), 1, "{class}");
        v[0].1.clone()
    };
    let real = |v: Option<&Value>| match v {
        Some(Value::Real(x)) => *x,
        other => panic!("{other:?}"),
    };
    let ctx = one("IFCGEOMETRICREPRESENTATIONCONTEXT");
    let Some(Value::Ref(north)) = ctx.attribute(5) else {
        panic!("{ctx:?}")
    };
    let Some(Value::List(d)) = m.get(*north).unwrap().attribute(0) else {
        panic!("no direction")
    };
    // 30 degrees anticlockwise from Y: to the upper left.
    assert_eq!((real(d.first()), real(d.get(1))), (-0.5, 0.866025403784));
    let map = one("IFCMAPCONVERSION");
    assert_eq!(real(map.attribute(2)), 344_210.0);
    assert_eq!(real(map.attribute(3)), 6_301_455.0);
    assert_eq!((real(map.attribute(5)), real(map.attribute(6))), (1.0, 0.0));
    assert_eq!(real(map.attribute(7)), 0.001);
    let crs = one("IFCPROJECTEDCRS");
    assert_eq!(crs.text(0), Some("EPSG:32719"));
    assert_eq!(crs.text(5), Some("19S"));
    let areas: Vec<f64> = m
        .iter()
        .filter(|(_, e)| &*e.type_name == "IFCQUANTITYAREA")
        .map(|(_, e)| real(e.attribute(3)))
        .collect();
    let want: Vec<f64> = p.arch.spaces.iter().map(|s| s.net_area_m2.0).collect();
    assert_eq!(areas, want);
    // The latitude and the longitude of the origin by PROJ 9.8.1, in degrees, minutes, seconds
    // and millionths, all of their sign.
    let whole = |v: Option<&Value>| -> Vec<i64> {
        let Some(Value::List(v)) = v else {
            panic!("{v:?}")
        };
        let one = |x: &Value| match x {
            Value::Integer(n) => *n,
            other => panic!("{other:?}"),
        };
        v.iter().map(one).collect()
    };
    let site = one("IFCSITE");
    assert_eq!(whole(site.attribute(9)), [-33, -24, -53, -840000]);
    assert_eq!(whole(site.attribute(10)), [-70, -40, -31, -790000]);
    // The axes of a plot from a map are turned (PR 4.8): the file puts a point of the
    // project where the model has it on the grid.
    let mut turned = p.clone();
    let o = &mut turned.site.utm_origin.as_mut().unwrap().value;
    o.grid_angle_deg = Deg(-17.25);
    let o = o.clone();
    let m = build(&turned, &IfcOptions::default()).unwrap();
    assert_eq!(faults(&m), Vec::<String>::new());
    let map = m
        .iter()
        .find(|(_, e)| &*e.type_name == "IFCMAPCONVERSION")
        .unwrap()
        .1;
    let of = |i: usize| real(map.attribute(i));
    let (x, y) = (12_000.0, 7_500.0);
    let east = of(2) + of(7) * (x * of(5) - y * of(6));
    let north = of(3) + of(7) * (x * of(6) + y * of(5));
    let want = o.on_grid(sikkatu_model::Xy::new(12_000, 7_500));
    assert!((east - want.0).abs() < 1e-6 && (north - want.1).abs() < 1e-6);
    // Nothing known, nothing said.
    p.site.north_angle_deg = None;
    p.site.utm_origin = None;
    let bare = text(&p);
    assert!(!bare.contains("IFCMAPCONVERSION") && !bare.contains("IFCPROJECTEDCRS"));
    let m = build(&p, &IfcOptions::default()).unwrap();
    let ctx = m
        .iter()
        .find(|(_, e)| &*e.type_name == "IFCGEOMETRICREPRESENTATIONCONTEXT")
        .unwrap();
    assert!(!matches!(ctx.1.attribute(5), Some(Value::Ref(_))));
}

/// The heavy things of the user (PR 4.8) stand in the file as boxes of their size where the
/// loads have them: a tank in a room upstairs, a piano downstairs. Panels over the roof have no
/// body of their own.
#[test]
fn heavy_things_stand_where_they_load_the_house() {
    use sikkatu_model::{Mm, Real, Source, SpcId, ThgId, Thing, ThingKind};
    let mut p = sample("house-a");
    let thing = |n: u64, kind, room: Option<u64>, size: [i64; 3]| Thing {
        id: ThgId::new(n),
        kind,
        name: (n == 1).then(|| "the tank".to_string()),
        mass_kg: room.map(|_| Real(1000.0)),
        kg_m2: None,
        size_mm: room.map(|_| size.map(Mm)),
        on_roof: room.is_none(),
        room: room.map(SpcId::new),
        at: None,
        source: Source::Assumption {
            reason: "a test".into(),
        },
    };
    p.design_settings.things = Some(vec![
        thing(1, ThingKind::WaterTank, Some(9), [1100, 1100, 1400]),
        thing(2, ThingKind::Piano, Some(1), [1530, 650, 1310]),
        thing(3, ThingKind::SolarPanels, None, [0; 3]),
    ]);
    let m = build(&p, &IfcOptions::default()).unwrap();
    let errors = faults(&m);
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    let of = |class: &str| -> Vec<_> {
        let all = m.iter().filter(|(_, e)| &*e.type_name == class);
        all.map(|(_, e)| e.clone()).collect()
    };
    let (tanks, furniture) = (of("IFCTANK"), of("IFCFURNITURE"));
    assert_eq!((tanks.len(), furniture.len()), (1, 1));
    assert_eq!(tanks[0].text(2), Some("thg-1"));
    assert_eq!(tanks[0].text(3), Some("the tank"));
    assert_eq!(furniture[0].text(4), Some("PIANO"));
    let bytes = export(&p, &IfcOptions::default()).unwrap();
    assert_eq!(read_census(&bytes).unwrap(), expected(&p));
    let text = String::from_utf8(bytes).unwrap();
    // The middle of the bathroom upstairs, on its floor.
    assert!(text.contains("(11100.,9400.,0.)"), "no such place");
}

/// The area of a profile whose outline and holes are polylines, mm².
fn area(m: &ifc::Model, profile: ifc::EntityId) -> f64 {
    let one = |id: ifc::EntityId| -> f64 {
        let p = polyline(m, id);
        let turn = |w: &[Vec<f64>]| w[0][0] * w[1][1] - w[1][0] * w[0][1];
        (p.windows(2).map(turn).sum::<f64>() / 2.0).abs()
    };
    let e = m.get(profile).unwrap();
    let holes = refs_of(e.attribute(3)).into_iter().map(one).sum::<f64>();
    one(refs_of(e.attribute(2))[0]) - holes
}

/// Walls of panels with stone wool and facing bricks (PR 4.9): every layer of every outside wall is
/// a body of its own that covers its wall, of its material and as thick as it is; the bricks have
/// the volume by which they are weighed, and the wool less, for columns and beams come into it; the
/// wall says how much heat it lets through; and the file breaks no rule.
#[test]
fn the_layers_of_a_wall_are_bodies_of_their_own() {
    let mut p = sample("house-b");
    p.design_settings.wall_layers = Some(WallsSaid {
        outer: Some(CoreSaid {
            of: Masonry::RcPanel,
            thickness_mm: Some(Mm(100)),
        }),
        inner: None,
        insulation: Some(InsulationSaid {
            of: Insulation::StoneWool,
            thickness_mm: Some(Mm(100)),
            taken_mm: None,
            product: None,
            density_kg_m3: None,
            lambda_w_mk: None,
        }),
        gap_mm: None,
        facing: Some(FacingSaid {
            of: Facing::Brick,
            thickness_mm: None,
            kg_m2: None,
            frame: None,
        }),
        source: Source::Assumption {
            reason: "test".into(),
        },
    });
    let walls = made(&p);
    lay(&mut p, &walls, &Origin::new(1, "walls.set"));
    let bytes = export(&p, &IfcOptions::default()).unwrap();
    assert_eq!(read_census(&bytes).unwrap(), expected(&p));
    let m = ifc::from_step_bytes(&bytes).unwrap();
    let errors = faults(&m);
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    let of = |name: &str| -> Vec<&ifc::Entity> {
        m.iter()
            .map(|e| e.1)
            .filter(|e| &*e.type_name == name)
            .collect()
    };
    let outer = p.arch.walls.iter().filter(|w| w.external).count();
    let all = of("IFCCOVERING");
    assert_eq!(all.len(), 2 * outer);
    let covered: Vec<_> = of("IFCRELCOVERSBLDGELEMENTS");
    assert_eq!(covered.len(), outer);
    assert!(covered.iter().all(|r| refs_of(r.attribute(5)).len() == 2));
    // The volumes, in m³: of an extrusion its profile and how far it goes.
    let volume = |kind: &str| -> f64 {
        let own = all
            .iter()
            .filter(|e| matches!(e.attribute(8), Some(Value::Enum(k)) if &**k == kind));
        own.flat_map(|e| solids(&m, e))
            .map(|s| area(&m, refs_of(s.attribute(0))[0]) * numbers(&m, s.attribute(3))[0] * 1e-9)
            .sum()
    };
    let hand = |of: LayerOf| -> f64 {
        let own = skins(&p);
        let own = own.iter().filter(|s| s.layer.of == of);
        own.map(|s| s.area() * s.layer.thickness_mm.0 as f64 * 1e-9)
            .sum()
    };
    let (bricks, wool) = (volume("CLADDING"), volume("INSULATION"));
    let by_hand = hand(LayerOf::Facing);
    assert!(
        by_hand > 10.0 && (bricks - by_hand).abs() < 1e-3 * by_hand,
        "{bricks} {by_hand}"
    );
    let most = hand(LayerOf::Insulation);
    assert!(
        (0.75 * most..0.98 * most).contains(&wool),
        "{wool} of {most}"
    );
    // Each kind has one set of its own layer, 100 and 120 mm thick.
    let mut thick: Vec<f64> = of("IFCMATERIALLAYER")
        .iter()
        .flat_map(|l| numbers(&m, l.attribute(1)))
        .collect();
    thick.sort_by(f64::total_cmp);
    let hand = [100.0, 100.0, 100.0, 120.0];
    assert_eq!(
        thick, hand,
        "the partitions, the panels, the wool and the bricks"
    );
    let heat = |e: &&&ifc::Entity| e.text(0) == Some("ThermalTransmittance");
    let single = of("IFCPROPERTYSINGLEVALUE");
    let heat: Vec<_> = single.iter().filter(heat).collect();
    assert_eq!(heat.len(), 1);
    let u = match heat[0].attribute(2) {
        Some(Value::Typed { value, .. }) => match &**value {
            Value::Real(x) => *x,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    assert!((u - walls.u_w_m2k()).abs() < 0.006, "{u}");
}

/// The quantities of the elements (PR 5.5) stand in the sets IFC has for their kinds, lengths in the
/// unit of the file: of the product whose id they were given for, and of no other; the file breaks
/// no rule and has the same products as without them.
#[test]
fn quantities_stand_in_the_sets_of_ifc() {
    let p = sample("house-a");
    let opening = |kind: OpeningKind| {
        let of = p.arch.openings.iter().find(|o| o.kind == kind).unwrap();
        of.id.to_string()
    };
    let (door, window) = (opening(OpeningKind::Door), opening(OpeningKind::Window));
    let sets = [
        ("lvl-2", "Qto_BuildingStoreyBaseQuantities"),
        ("wal-3", "Qto_WallBaseQuantities"),
        (&door, "Qto_DoorBaseQuantities"),
        (&window, "Qto_WindowBaseQuantities"),
        ("rof-1", "Qto_RoofBaseQuantities"),
        ("slb-1", "Qto_SlabBaseQuantities"),
        ("ftg-1", "Qto_FootingBaseQuantities"),
        ("col-1", "Qto_ColumnBaseQuantities"),
        ("bem-1", "Qto_BeamBaseQuantities"),
        ("pil-1", "Qto_PileBaseQuantities"),
        ("str-1", "SKT_Quantities"),
    ];
    let one = |name, value, of| Quantity { name, value, of };
    let given = |i: usize| {
        let v = 1.0 + i as f64 / 8.0;
        vec![
            one("Length", v, QuantityOf::Length),
            one("GrossArea", 2.0 * v, QuantityOf::Area),
            one("NetVolume", 3.0 * v, QuantityOf::Volume),
        ]
    };
    let all = sets.iter().enumerate();
    let options = IfcOptions {
        quantities: all.map(|(i, (id, _))| (id.to_string(), given(i))).collect(),
        ..IfcOptions::default()
    };
    let bytes = export(&p, &options).unwrap();
    assert_eq!(read_census(&bytes).unwrap(), expected(&p));
    let m = ifc::from_step_bytes(&bytes).unwrap();
    let errors = faults(&m);
    assert!(errors.is_empty(), "{}", errors.join("\n"));

    let uuid = p.meta.uuid.as_str();
    let mut seen = 0;
    for (_, rel) in m
        .iter()
        .filter(|e| &*e.1.type_name == "IFCRELDEFINESBYPROPERTIES")
    {
        let set = m.get(refs_of(rel.attribute(5))[0]).unwrap();
        if &*set.type_name != "IFCELEMENTQUANTITY" || set.text(2) == Some("Qto_SpaceBaseQuantities")
        {
            continue;
        }
        let of = refs_of(rel.attribute(4));
        assert_eq!(of.len(), 1);
        let product = m.get(of[0]).unwrap().text(0).unwrap();
        let own = |(id, _): &(&str, &str)| product == guid(uuid, &[id]);
        let i = sets
            .iter()
            .position(own)
            .unwrap_or_else(|| panic!("{product}"));
        assert_eq!(set.text(2), Some(sets[i].1), "{}", sets[i].0);
        let values: Vec<f64> = refs_of(set.attribute(5))
            .into_iter()
            .flat_map(|q| numbers(&m, m.get(q).unwrap().attribute(3)))
            .collect();
        let v = 1.0 + i as f64 / 8.0;
        assert_eq!(values, [1000.0 * v, 2.0 * v, 3.0 * v], "{}", sets[i].0);
        seen += 1;
    }
    assert_eq!(seen, sets.len());
}

/// A stair is of the concrete of the floor it leads to (PR 5.4): without a material a program
/// that counts the concrete of the file does not know that the stair is of any.
#[test]
fn a_stair_is_of_the_concrete_of_its_floor() {
    for (name, floor) in [("house-a", "slb-1"), ("house-b", "slb-1")] {
        let p = sample(name);
        let m = build(&p, &IfcOptions::default()).unwrap();
        let of = |tag: &str| {
            let named = |e: &(ifc::EntityId, &ifc::Entity)| e.1.text(2) == Some(tag);
            let own = m.iter().find(named).unwrap().0;
            let mut all = m.iter().map(|e| e.1);
            let tied = all.find(|e| {
                &*e.type_name == "IFCRELASSOCIATESMATERIAL"
                    && refs_of(e.attribute(4)).contains(&own)
            });
            let material = refs_of(tied.unwrap().attribute(5))[0];
            let e = m.get(material).unwrap();
            assert_eq!(&*e.type_name, "IFCMATERIAL", "{name} {tag}");
            (material, e.text(2).map(str::to_string))
        };
        assert_eq!(of("str-1"), of(floor), "{name}");
        assert_eq!(of("str-1").1.as_deref(), Some("concrete"), "{name}");
    }
}

/// The landing of the stair of `house-a` with outside walls of panels stands on two posts (PR
/// 5.4): they are bodies of the stair, from the top of the grade beam under the wall, 100 mm under
/// the floor, up to under the landing. The ledges under them are bodies of the beam, as deep as it.
#[test]
fn posts_under_a_landing_and_their_ledges_are_bodies() {
    let mut p = sample("house-a");
    let of = p
        .lib
        .materials
        .iter_mut()
        .find(|m| m.id.as_str() == "mat-3");
    of.unwrap().kind = sikkatu_model::MaterialKind::Panel;
    let m = build(&p, &IfcOptions::default()).unwrap();
    let errors = faults(&m);
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    // Bodies on a rectangle: where the middle of that is, its two sides, and how high it goes.
    let bodies = |tag: &str, class: &str| -> Vec<(Vec<f64>, Vec<f64>, [f64; 3])> {
        let mut all = m.iter().map(|e| e.1);
        let e = all.find(|e| &*e.type_name == class && e.text(2) == Some(tag));
        let all = solids(&m, e.unwrap());
        let all = all
            .iter()
            .filter(|s| &*s.type_name == "IFCEXTRUDEDAREASOLID");
        let one = |s: &&&ifc::Entity| {
            let profile = m.get(refs_of(s.attribute(0))[0]).unwrap();
            if &*profile.type_name != "IFCRECTANGLEPROFILEDEF" {
                return None;
            }
            let side = |i: usize| numbers(&m, profile.attribute(i))[0];
            let up = numbers(&m, s.attribute(3))[0];
            let at = numbers(&m, s.attribute(1));
            let middle = numbers(&m, profile.attribute(2));
            Some((at, middle, [side(3), side(4), up]))
        };
        all.filter_map(|s| one(&s)).collect()
    };
    let high = 3100.0 / 17.0 * 9.0 - 200.0 + 100.0;
    let posts: Vec<_> = bodies("str-1", "IFCSTAIR")
        .into_iter()
        .filter(|b| b.2[0] == 200.0 && b.2[1] == 200.0)
        .collect();
    assert_eq!(posts.len(), 2, "{posts:?}");
    for ((at, _, [.., up]), x) in posts.iter().zip([6950.0, 8650.0]) {
        assert_eq!(at[..3], [x, 11_000.0, -100.0]);
        assert!((up - high).abs() < 1e-6, "{up}, {high}");
    }
    // The beam goes along X from 6000 at y = 11200; the ledges are to the right of it.
    let ledges: Vec<_> = bodies("ftg-28", "IFCFOOTING")
        .into_iter()
        .filter(|b| b.2 == [300.0, 225.0, 400.0])
        .collect();
    assert_eq!(ledges.len(), 2, "{:?}", bodies("ftg-28", "IFCFOOTING"));
    for ((_, middle, _), u) in ledges.iter().zip([950.0, 2650.0]) {
        assert_eq!(middle[..2], [u, -237.5]);
    }
}
