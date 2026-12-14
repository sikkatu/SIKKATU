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
