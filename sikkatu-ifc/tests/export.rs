// SPDX-License-Identifier: AGPL-3.0-or-later
//! The IFC of the samples: the same bytes twice, the products and `GlobalId`s of the
//! model read back, the ids in `SKT_Element`, Russian names through the STEP encoding,
//! and no error from the schema validation of `openbim-ifc`.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use ifc::Value;
use sikkatu_ifc::{build, expected, export, guid, planned, read_census, IfcOptions, Rebar};
use sikkatu_model::{from_json_str, Project};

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
            let c = export(&p, &IfcOptions { rebar }).unwrap();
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

#[test]
fn the_file_passes_the_schema_validation() {
    for name in SAMPLES {
        let p = sample(name);
        let m = build(&p, &IfcOptions::default()).unwrap();
        let report = ifc::validate::validate(&m, sikkatu_ifc::schema());
        let errors: Vec<String> = report
            .findings()
            .iter()
            .filter(|f| {
                matches!(
                    f.severity,
                    ifc::validate::Severity::Error | ifc::validate::Severity::EvaluationError
                )
            })
            .map(|f| format!("{}: {}", f.rule, f.message))
            .collect();
        assert!(errors.is_empty(), "{name}:\n{}", errors.join("\n"));
    }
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
    let report = ifc::validate::validate(&m, sikkatu_ifc::schema());
    let errors: Vec<String> = report
        .findings()
        .iter()
        .filter(|f| {
            matches!(
                f.severity,
                ifc::validate::Severity::Error | ifc::validate::Severity::EvaluationError
            )
        })
        .map(|f| format!("{}: {}", f.rule, f.message))
        .collect();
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

/// The bodies of the walls of the plans of reference: no two of one storey cover each
/// other, every corner where a wall along X meets one along Y is filled, and the free
/// floor of each room has the net area of the model (PR 3.16).
#[test]
fn walls_fill_each_corner_once_and_rooms_have_their_net_area() {
    use sikkatu_geom::ortho::Rect;
    for name in ["b01", "b02", "b03", "b04", "b05", "b06"] {
        for k in 0..3 {
            let p = variant(name, k);
            for l in &p.levels {
                let walls: Vec<_> = p.arch.walls.iter().filter(|w| w.level == l.id).collect();
                // Thicknesses and places are even: every face lies on a whole millimetre.
                let body = |w: &sikkatu_model::Wall| -> Rect {
                    let t = p.lib.wall_types.iter().find(|t| t.id == w.wall_type);
                    let h = t.unwrap().thickness_mm.0 / 2;
                    let v = sikkatu_model::extent::wall_pieces(&p, w);
                    let (from, to) = (v[0].from_mm as i64, v[v.len() - 1].to_mm as i64);
                    let (a, b) = ((w.a.0 .0, w.a.1 .0), (w.b.0 .0, w.b.1 .0));
                    let s = (b.0 - a.0 + b.1 - a.1).signum();
                    let (u, v) = (s * from, s * to);
                    if a.1 == b.1 {
                        Rect::new(a.0 + u.min(v), a.1 - h, a.0 + u.max(v), a.1 + h)
                    } else {
                        Rect::new(a.0 - h, a.1 + u.min(v), a.0 + h, a.1 + u.max(v))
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
                        let half = |b: &Rect| (b.width().min(b.height())) / 2;
                        let (hx, hy) = (half(&body(v)), half(&body(w)));
                        let (x, y) = (at.0 .0, at.1 .0);
                        let core = Rect::new(x - hx, y - hy, x + hx, y + hy);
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
