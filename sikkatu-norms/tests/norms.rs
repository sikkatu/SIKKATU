// SPDX-License-Identifier: AGPL-3.0-or-later
//! The norm package against values written by hand from the texts of the codes
//! (`tests/norms/`, `tests/seismic/th/`) and the pile method against the report it repeats
//! (`tests/geology/th01/`), PR 4.1.

use std::fs;

use serde_json::Value;
use sikkatu_model::{from_json_str, BhId, Geology, PileInstall, Project};
use sikkatu_norms::report::{capacity, tips, PileShape};
use sikkatu_norms::seismic::{national, points_of, SiteClass, G};
use sikkatu_norms::sp_ru::sp_ru;
use sikkatu_norms::{package, Combination, Concrete, Rebar};

fn text(path: &str) -> String {
    let p = format!("{}/../tests/{path}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn json(path: &str) -> Value {
    serde_json::from_str(&text(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn material_resolve() {
    let p = package("sp-ru").unwrap();
    let given = json("norms/materials.in.json");
    let want = json("norms/materials.expected.json");
    let (given, want) = (given.as_array().unwrap(), want.as_array().unwrap());
    assert_eq!(given.len(), want.len());
    for (m, w) in given.iter().zip(want) {
        let class = m["norm_class"].as_str().unwrap();
        if m["kind"] == "concrete" {
            let w: Option<Concrete> = serde_json::from_value(w.clone()).unwrap();
            assert_eq!(p.concrete(class), w.as_ref(), "{class}");
        } else {
            let w: Option<Rebar> = serde_json::from_value(w.clone()).unwrap();
            assert_eq!(p.rebar(class), w.as_ref(), "{class}");
        }
    }
    assert!(package("eurocode").is_none());
}

#[test]
fn combinations_hand_case() {
    let p = package("sp-ru").unwrap();
    let want: Vec<Combination> =
        serde_json::from_value(json("norms/combinations.expected.json")).unwrap();
    let got = p.combinations(p.load_cases());
    for (g, w) in got.iter().zip(&want) {
        assert_eq!(g, w);
    }
    assert_eq!(got.len(), want.len());
    // Without a load on the roof: the weight, then the floors, long and full.
    let four = &p.load_cases()[..4];
    assert_eq!(p.combinations(four).len(), 6);
}

#[test]
fn seismic_th() {
    let n = national("th").unwrap();
    let scale = sp_ru().seismic_scale();
    let near = |a: f64, b: &Value, name: &Value| {
        let b = b.as_f64().unwrap();
        assert!((a - b).abs() <= 1e-3 * b, "{name}: {a} against {b}");
    };
    for c in json("seismic/th/cases.json")["cases"].as_array().unwrap() {
        let name = &c["name"];
        let points = match c["ss"].as_f64() {
            None => points_of(c["a_eq_mps2"].as_f64().unwrap(), scale),
            Some(ss) => {
                let class: SiteClass = serde_json::from_value(c["class"].clone()).unwrap();
                let s = n.seismicity(ss, c["s1"].as_f64().unwrap(), class, scale);
                near(s.sds_g, &c["sds_g"], name);
                near(s.a_eq_mps2, &c["a_eq_mps2"], name);
                s.points
            }
        };
        assert_eq!(u64::from(points), c["points"].as_u64().unwrap(), "{name}");
    }
}

/// A pile in a leader hole: 300 x 300 mm at BH-1 with its tip at 5 m, the hole to 4 m.
/// By hand: bored friction 14.96 + 17.36 / 1.5 = 26.533 t/m, driven below
/// (23.14 + 27.93) / 3 = 17.023, times 1.2 m = 52.268 t; the tip 419 * 0.09 = 37.71 t; the
/// weight 2.4 * 0.09 * 5 = 1.08 t; 88.898 t in all.
#[test]
fn a_leader_hole_weakens_the_friction_along_it() {
    let g: Geology = {
        let v = json("geology/th01/geology.json");
        let mut p: Value = serde_json::from_str(&text("fixtures/house-a/project.json")).unwrap();
        p["geology"]["piles"] = v["piles"].clone();
        // The tables name the boreholes of the report; house-a has three of its own.
        p["geology"]["piles"]
            .as_array_mut()
            .unwrap()
            .retain(|t| t["borehole"] != "bh-4");
        let p: Project = from_json_str(&p.to_string()).unwrap();
        p.geology
    };
    let bh = BhId::new(1);
    let shape = PileShape::Square { side_mm: 300 };
    let hole = capacity(&g, &bh, PileInstall::Prebored, shape, 5000).unwrap();
    assert!((hole.friction_t - 52.268).abs() < 1e-9, "{hole:?}");
    assert!((hole.ultimate_t - 88.898).abs() < 1e-9, "{hole:?}");
    let (fs, kn) = hole.allowable[1];
    assert_eq!(fs, 3.0);
    assert!((kn - 88.898 / 3.0 * G).abs() < 1e-9);
    let driven = capacity(&g, &bh, PileInstall::Driven, shape, 5000).unwrap();
    assert!(driven.ultimate_t > hole.ultimate_t);
    assert_eq!(driven.tip_t, hole.tip_t);
    // A tip between the depths of the report has no capacity.
    assert_eq!(tips(&g, &bh, PileInstall::Prebored), [4000, 5000]);
    for install in [PileInstall::Driven, PileInstall::Prebored] {
        assert!(capacity(&g, &bh, install, shape, 4500).is_none());
    }
    assert!(capacity(&g, &BhId::new(9), PileInstall::Driven, shape, 4000).is_none());
}

/// What the analysis of house-a needs is all in the package; a class it does not know is
/// named with its material.
#[test]
fn what_is_missing_is_named() {
    let n = package("sp-ru").unwrap();
    let mut p: Project = from_json_str(&text("fixtures/house-a/project.json")).unwrap();
    assert!(n.missing(&p).is_empty());
    p.lib.materials[0].norm_class = "B27".into();
    p.lib.materials[2].norm_class = "anything".into();
    let m = n.missing(&p);
    assert_eq!(m.len(), 1, "{m:?}");
    assert_eq!((m[0].id.as_str(), m[0].what.as_str()), ("mat-1", "B27"));
}
