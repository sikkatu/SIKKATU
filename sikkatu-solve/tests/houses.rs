// SPDX-License-Identifier: AGPL-3.0-or-later
//! The analysis of the two sample houses, one on pile caps and one on a raft
//! (`tests/solve/<sample>.results.json`, held to what the program gives by `cargo xtask
//! solve-golden`), against the same numbers from a separate calculation
//! (`<sample>.expected.json`; `tests/solve/SOURCE.md` says how it was made).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde_json::Value;
use sikkatu_model::{from_json_str, Mm, Project, Real};
use sikkatu_norms::package;
use sikkatu_solve::{analyse, Unfit};

fn read(name: &str) -> Value {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/solve");
    let path = dir.join(name);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

/// Numbers of one kind: the element, the program's and the separate one.
#[derive(Default)]
struct Kinds(BTreeMap<&'static str, Vec<(String, f64, f64)>>);

impl Kinds {
    fn add(&mut self, kind: &'static str, id: &str, got: &Value, want: &Value) {
        let n = |v: &Value| v.as_f64().unwrap_or_else(|| panic!("{kind} of {id}: {v}"));
        let row = (id.to_string(), n(got), n(want));
        self.0.entry(kind).or_default().push(row);
    }

    /// Each number within `share` of the largest of its kind, or within what rounding hides.
    fn hold(&self, house: &str, share: impl Fn(&str) -> f64) {
        for (kind, rows) in &self.0 {
            let most = rows.iter().fold(0.0f64, |m, r| m.max(r.2.abs()));
            let hidden = if kind.ends_with("mm") { 0.051 } else { 0.006 };
            for (id, got, want) in rows {
                assert!(
                    (got - want).abs() <= (share(kind) * most).max(hidden),
                    "{house}, {kind} of {id}: {got}, separately {want}, the largest {most}"
                );
            }
        }
    }
}

#[test]
fn the_samples_agree_with_a_separate_calculation() {
    for (house, counts) in [("house-a", [29, 12, 51, 6]), ("house-b", [33, 13, 40, 8])] {
        let results = read(&format!("{house}.results.json"));
        let expected = read(&format!("{house}.expected.json"));
        let mut all = Kinds::default();
        let mut seen = [0; 4];
        let lists = ["piles", "columns", "beams", "slabs"];
        for (list, seen) in lists.into_iter().zip(&mut seen) {
            for got in results[list].as_array().unwrap() {
                let id = got["id"].as_str().unwrap();
                let want = &expected[list][id];
                *seen += 1;
                match list {
                    "piles" => {
                        all.add("pile, kN", id, &got["kn"], &want["kn"]);
                        all.add("pile, least kN", id, &got["least_kn"], &want["least_kn"]);
                        all.add("pile, design kN", id, &got["design_kn"], &want["design_kn"]);
                        all.add(
                            "settlement, mm",
                            id,
                            &got["settles_mm"],
                            &want["settles_mm"],
                        );
                    }
                    "columns" => {
                        for (kind, key) in [
                            ("column, foot kN", "foot_kn"),
                            ("column, press kN", "press_kn"),
                            ("column along X, kNm", "along_x_knm"),
                            ("column along Y, kNm", "along_y_knm"),
                        ] {
                            all.add(kind, id, &got[key], &want[key]);
                        }
                    }
                    "beams" => {
                        all.add(
                            "beam, bottom kNm",
                            id,
                            &got["bottom_knm"],
                            &want["bottom_knm"],
                        );
                        for k in 0..2 {
                            let (got, want) = (&got["top_knm"][k], &want["top_knm"][k]);
                            all.add("beam, top kNm", id, got, want);
                        }
                        all.add("beam, shear kN", id, &got["shear_kn"], &want["shear_kn"]);
                        all.add("beam, twist kNm", id, &got["twist_knm"], &want["twist_knm"]);
                        if !want["sag_mm"].is_null() {
                            let none = Value::from(0.0);
                            let mm = got.pointer("/sag/mm").unwrap_or(&none);
                            all.add("beam, sag mm", id, mm, &want["sag_mm"]);
                        }
                    }
                    _ => {
                        for (kind, way, key, of) in [
                            ("slab, bottom kNm/m", "x", "bottom_x", "bottom_knm_m"),
                            ("slab, bottom kNm/m", "y", "bottom_y", "bottom_knm_m"),
                            ("slab, top kNm/m", "x", "top_x", "top_knm_m"),
                            ("slab, top kNm/m", "y", "top_y", "top_knm_m"),
                        ] {
                            all.add(kind, id, &got[of][way], &want[key]);
                        }
                        if let Some(sag) = got.get("sag") {
                            all.add("slab, sag mm", id, &sag["mm"], &want["sag_mm"]);
                            all.add("slab, span mm", id, &sag["span_mm"], &want["span_mm"]);
                        }
                    }
                }
            }
            let named = expected[list].as_object().unwrap().len();
            assert_eq!(*seen, named, "{house}: {list}");
        }
        assert_eq!(seen, counts, "{house}");
        // The two differ in the small stiffness that keeps the corners of a slab from
        // spinning, and only the twist of beams feels it.
        all.hold(
            house,
            |kind| if kind.contains("twist") { 0.05 } else { 0.01 },
        );
    }
}

/// The piles give back what lies on the house, case by case, and nothing is over its limit.
#[test]
fn the_samples_stand() {
    for house in ["house-a", "house-b"] {
        let r = read(&format!("{house}.results.json"));
        for b in r["balance"].as_array().unwrap() {
            let (loads, piles) = (&b["loads_kn"], &b["piles_kn"]);
            assert_eq!(loads, piles, "{house}: {b}");
        }
        let s = &r["summary"];
        assert_eq!(
            (s["over"].to_string(), s["pulled"].to_string()),
            ("[]".into(), "[]".into())
        );
        assert!(s["pile"]["used_pct"].as_f64().unwrap() < 100.0, "{s}");
        for sag in [&s["slab"], &s["beam"]] {
            assert!(
                sag["mm"].as_f64().unwrap() < sag["limit_mm"].as_f64().unwrap(),
                "{sag}"
            );
        }
    }
}

/// The piles of `house-a` carry what its loads weigh when they are worked out apart from the
/// program (`tests/fixtures/house-a/expected/loads.json`), and where they lie: the frame, the
/// roof, people and those who mend the roof. Of the floors a part is on the ground under the
/// stair, and `sikkatu-struct` holds that case by its kinds.
#[test]
fn the_piles_answer_the_loads_worked_out_by_hand() {
    let r = read("house-a.results.json");
    let hand = read("../fixtures/house-a/expected/loads.json");
    let kn = |key: &str| hand[key].as_f64().unwrap();
    // But for the people on the half of a flight that stands on the ground.
    let people = kn("people_on_floors") + kn("people_on_stair") - 0.9 * 2.0 * 3.0 / 2.0;
    let cases = [
        (0, kn("frame")),
        (2, kn("roof")),
        (3, people),
        (4, kn("repair")),
    ];
    for (i, want) in cases {
        let got = r["balance"][i]["piles_kn"].as_f64().unwrap();
        assert!(
            (got - want).abs() <= 1e-3 * want,
            "case {i}: {got} for {want}"
        );
    }
    for house in ["house-a", "house-b"] {
        let r = read(&format!("{house}.results.json"));
        for b in r["balance"].as_array().unwrap() {
            assert_eq!(b["apart_mm"], 0, "{house}: {b}");
        }
    }
}

/// `house-a` with its loads, changed afterwards.
fn house_a(change: impl Fn(&mut Project)) -> Project {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/house-a");
    let text = fs::read_to_string(dir.join("project.json")).unwrap();
    let mut p = from_json_str(&text).unwrap();
    p.loads = sikkatu_struct::build_loads(&p, 1).unwrap().0;
    change(&mut p);
    p
}

/// A house that cannot be analysed is named with its fault: nothing is left out in silence.
#[test]
fn a_house_that_does_not_fit_says_why() {
    let norms = package("sp-ru").unwrap();
    let why = |change: &dyn Fn(&mut Project)| analyse(&house_a(change), norms).err();
    assert_eq!(why(&|_| {}), None);
    assert_eq!(why(&|p| p.structure.columns.clear()), Some(Unfit::NoFrame));
    assert_eq!(why(&|p| p.loads.cases.clear()), Some(Unfit::NoLoads));
    assert_eq!(why(&|p| p.structure.piles.clear()), Some(Unfit::NoPiles));
    let unknown = why(&|p| {
        p.lib
            .materials
            .iter_mut()
            .for_each(|m| m.norm_class = "B27".into())
    });
    assert!(matches!(unknown, Some(Unfit::NoConcrete(_))), "{unknown:?}");
    // A beam across both axes and a slab that is gone: their loads have nothing under them.
    let whole = house_a(|_| {}).structure;
    let lost = |id: String| Some(Unfit::Lost(vec![id]));
    let across = why(&|p| {
        let a = whole.beams[0].a.clone();
        let mut nodes = whole.columns.iter().map(|c| &c.node);
        let far = nodes.find(|n| n.x != a.x && n.y != a.y).unwrap();
        p.structure.beams[0].b = far.clone();
    });
    assert_eq!(across, lost(whole.beams[0].id.to_string()));
    let gone = why(&|p| drop(p.structure.slabs.remove(0)));
    assert_eq!(gone, lost(whole.slabs[0].id.to_string()));
    // A column cut off above its cap hangs from the beams.
    let hung = why(&|p| {
        let c = &mut p.structure.columns[0];
        c.bottom_z_mm = Mm(c.bottom_z_mm.0 + 1000);
    });
    assert_eq!(hung, Some(Unfit::Loose("col-1".into())));
    // Piles as soft as nothing let the house go.
    let soft = why(&|p| {
        for q in &mut p.structure.piles {
            (q.k_v_kn_per_mm.value, q.k_h_kn_per_mm.value) = (Real(0.0), Real(0.0));
        }
    });
    assert!(matches!(soft, Some(Unfit::Loose(_))), "{soft:?}");
}

/// What stands beside the axis of a beam turns it (PR 5.4): a post of 30 kN with its middle 200 mm
/// beside a grade beam along X, and one 150 mm beside a beam along Y, twist them by 6 and by
/// 4.5 kNm, and do all else that they would do on the axis.
#[test]
fn a_post_beside_the_axis_of_a_beam_turns_it() {
    let norms = package("sp-ru").unwrap();
    let with = |on: &str, at: [i64; 2]| {
        let p = house_a(|p| {
            p.loads.cases[0].loads.push(sikkatu_model::Load::Point {
                on: on.to_string(),
                what: sikkatu_model::LoadWhat::Stair,
                from: None,
                at: sikkatu_model::Xy(Mm(at[0]), Mm(at[1])),
                kn: Real(30.0),
            });
        });
        let forces = analyse(&p, norms).unwrap().forces;
        let case = &p.loads.cases[0].id;
        let row = forces.rows.iter().position(|r| &r.case == case).unwrap();
        let bar = forces.bars.into_iter().find(|b| b.id == on).unwrap();
        (bar, row)
    };
    for (on, axis, beside, turns, k) in [
        ("ftg-28", [7500, 11_200], [7500, 11_000], 6.0, 0),
        ("ftg-17", [9600, 5800], [9750, 5800], 4.5, 1),
    ] {
        let ((a, row), (b, _)) = (with(on, axis), with(on, beside));
        let apart = |x: &Vec<Vec<Real>>, y: &Vec<Vec<Real>>| -> Vec<f64> {
            x[row].iter().zip(&y[row]).map(|(x, y)| y.0 - x.0).collect()
        };
        let t = apart(&a.t, &b.t);
        let last = t.len() - 1;
        let jump = (t[last] - t[0]).abs();
        assert!((jump - turns).abs() < 0.02, "{on}: {t:?}");
        // Both ends hold a part of it, and it jumps only next to the post.
        assert!(t[0] * t[last] < 0.0, "{on}: {t:?}");
        let post = (axis[k] - [6000, 4000][k]) as f64;
        for (v, x) in t.iter().zip(&a.at_mm) {
            let end = if x.0 < post { t[0] } else { t[last] };
            let far = (x.0 - post).abs() > 600.0;
            assert!(!far || (v - end).abs() < 0.02, "{on}: {t:?}");
        }
        let bent = apart(&a.my, &b.my)
            .iter()
            .fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(bent < 0.1 * turns, "{on}: {bent}");
    }
}
