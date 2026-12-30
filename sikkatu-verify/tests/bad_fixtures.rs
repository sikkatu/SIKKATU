// SPDX-License-Identifier: AGPL-3.0-or-later
//! The suite on the samples: every spoiled sample of `tests/fixtures/bad/` (a JSON Patch
//! to `house-a`, to its analysis, to its bars or to its rafters, to the data of a maker or to the
//! cooling loads of a house, or a directory with a spoiled
//! release in `out/`) gives exactly its own code, every code a check of the suite can give has
//! its sample, the clean samples give no error, and the answer is the same bytes run after run
//! and machine after machine (`tests/verify/*.json`, without `timing_ms`).
//!
//! The test never writes into `tests/`: `cargo xtask verify-golden --update` writes the
//! answers of the samples anew.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use serde_json::{json, Value};
use sikkatu_model::cooling::CoolingLoads;
use sikkatu_model::design::Design;
use sikkatu_model::mep::{basis, PackRef};
use sikkatu_model::modal::Modal;
use sikkatu_model::patch::apply_patch;
use sikkatu_model::rafters::{RafterKind, RoofFrame, SetKind};
use sikkatu_model::rebar::Rebar;
use sikkatu_model::results::{Results, Second};
use sikkatu_model::{from_json_str, Code, Issue, Project, RafterWish, Severity, Sha256Hex};
use sikkatu_vendor::issues::of_house;
use sikkatu_vendor::pack::Pack;
use sikkatu_vendor::read::Settled;
use sikkatu_vendor::review::Review;
use sikkatu_verify::carpentry::{wrong, Kind, Wrong};
use sikkatu_verify::{
    verify_in, verify_text, Beside, CadRecorded, Packs, Scope, Suite, VerifyReport, BARS, DESIGN,
    LOADS, MEP_INPUT, NO_COOLING, NO_FRAME, NO_PACKS, RAFTERS, RESULTS, STALE_MEP, VENDOR, VRF,
    WEIGHTS,
};

/// Codes given by operations, not by checks; they have tests of their operations.
const RUNTIME: [&str; 26] = [
    "brief-conflict",
    "sketch-units-suspect",
    "sketch-open-contour",
    "sketch-self-intersect",
    "sketch-room-outside-plot",
    "sketch-room-overlap",
    "sketch-label-unknown",
    "sketch-label-missing",
    "sketch-label-many",
    "llm-invalid-output",
    "plan-no-candidate",
    "sketch-shift-over",
    "pile-no-capacity",
    "pile-cap-too-big",
    "solver-failed",
    "design-not-converged",
    "ifc-mesh-failed",
    "rule-source-missing",
    "rule-invalid",
    "edits-no-baseline",
    "edits-foreign-file",
    "cad-api-unreachable",
    "vrf-no-indoor",
    "vrf-no-candidate",
    "mep-no-route",
    "fixtures-no-room",
];

fn tests_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests")
}

fn read(rel: &str) -> String {
    let p = tests_dir().join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn report(text: &str) -> VerifyReport {
    verify_text(text, None).unwrap_or_else(|e| panic!("the rules do not load: {e:?}"))
}

/// The checks of a project with a frame and without a release, in their order.
const CHECKS: [&str; 15] = [
    "schema",
    "input",
    "plan",
    "stale-plan",
    "brief",
    "norm-data",
    "stale-struct",
    "load-path",
    "lateral",
    "continuity",
    "piles",
    "floating",
    "bearing",
    "overlap",
    "relations",
];

/// The longest code a name of `tests/fixtures/bad/` starts with.
fn code_of(name: &str) -> Option<Code> {
    Code::ALL
        .iter()
        .copied()
        .filter(|c| name.starts_with(c.as_str()))
        .max_by_key(|c| c.as_str().len())
}

#[test]
fn bad_fixtures() {
    let house_a: Value = serde_json::from_str(&read("fixtures/house-a/project.json")).unwrap();
    let mut seen = 0;
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".patch.json") else {
            continue;
        };
        let of_runs = [
            ".loads", ".results", ".modal", ".design", ".rebar", ".rafters", ".vendor", ".terrace",
            ".cooling", ".vrf",
        ];
        if of_runs.iter().any(|kind| stem.ends_with(kind)) {
            continue;
        }
        let code = code_of(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut doc = house_a.clone();
        apply_patch(&mut doc, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = report(&serde_json::to_string(&doc).unwrap());
        let codes: BTreeSet<&str> = r.issues.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, BTreeSet::from([code.as_str()]), "{name}");
        // An error of the schema stops every other check; a finding of another check
        // stops none. A sample without a frame has nothing for the checks of the frame.
        let after_schema = Suite::standard().checks()[1..]
            .iter()
            .any(|c| c.codes().contains(&code));
        let bare = r.checks_skipped.iter().any(|s| s.reason == NO_FRAME);
        let mut want = match (after_schema, bare) {
            (false, _) => CHECKS[..1].to_vec(),
            (_, false) => CHECKS.to_vec(),
            (_, true) => CHECKS[..6].to_vec(),
        };
        // The checks of the loads run where a sample has them.
        if doc["loads"]["cases"][0].is_object() {
            want.extend(["stale-loads", WEIGHTS]);
        }
        // So do those of the building services, once they are designed.
        if doc["mep"].is_object() {
            want.extend([MEP_INPUT, STALE_MEP]);
        }
        assert_eq!(r.checks_run, want, "{name}");
        seen += 1;
    }
    assert!(seen >= 49, "{seen} spoiled samples");
}

/// Spoiled loads: `<code>.loads.patch.json` is a JSON Patch to the loads of `house-a` as the
/// program builds them. The check `weights` counts them in its own way (PR 5.8): it finds nothing
/// in them as they are and exactly the code in the spoiled ones, with what is missing where.
#[test]
fn bad_loads_fixtures() {
    let mut model = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
    model.loads = sikkatu_struct::build_loads(&model, 1).unwrap().0;
    let next = model.loads.cases.len() as u64 + 1;
    model.meta.next_id.insert("lc".into(), next);
    let judged = |m: &Project| -> Vec<Issue> {
        let r = verify_in(m, Some(Scope::Struct), Beside::default()).unwrap();
        assert!(
            r.checks_run.iter().any(|c| c == WEIGHTS),
            "{:?}",
            r.checks_run
        );
        r.issues
    };
    assert_eq!(judged(&model), []);
    let name = "fixtures/bad/loads-differ.loads.patch.json";
    let mut spoiled = serde_json::to_value(&model.loads).unwrap();
    apply_patch(&mut spoiled, &serde_json::from_str(&read(name)).unwrap()).unwrap();
    model.loads = serde_json::from_value(spoiled).unwrap();
    // The wall is too light, and nothing lies on the beam where a part of it stands.
    let found = judged(&model);
    assert!(!found.is_empty());
    for i in &found {
        assert_eq!(i.code, Code::LoadsDiffer);
        let words = format!("{} {}", i.message, i.hint);
        assert!(
            words.contains("wal-1") && !words.contains(['{', '}']),
            "{words}"
        );
    }
}

/// A spoiled analysis: `<code>.results.patch.json` is a JSON Patch to the analysis of
/// `house-a` (`tests/solve/house-a.results.json`). The check `results` on the house with its
/// loads finds nothing in the analysis as it is and exactly the code in the spoiled one. So with
/// its modes: `<code>.modal.patch.json` is a JSON Patch to `tests/solve/house-a.modal.json`
/// (PR 6.1); and with what another program has found beside a good one: `<code>.second.json`
/// (PR 4.5).
#[test]
fn bad_results_fixtures() {
    let mut model = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
    model.loads = sikkatu_struct::build_loads(&model, 1).unwrap().0;
    let next = model.loads.cases.len() as u64 + 1;
    model.meta.next_id.insert("lc".into(), next);
    let sways: Value = serde_json::from_str(&read("solve/house-a.modal.json")).unwrap();
    let with = |results: &Value, modal: &Value, second: Option<&Second>| -> VerifyReport {
        let results: Results = serde_json::from_value(results.clone()).unwrap();
        let modal: Modal = serde_json::from_value(modal.clone()).unwrap();
        let beside = Beside {
            results: Some(&results),
            modal: Some(&modal),
            second,
            ..Beside::default()
        };
        verify_in(&model, Some(Scope::Results), beside).unwrap()
    };
    let judged = |results: &Value, second: Option<&Second>| with(results, &sways, second);
    let good: Value = serde_json::from_str(&read("solve/house-a.results.json")).unwrap();
    let r = judged(&good, None);
    assert_eq!(r.issues, []);
    assert_eq!(r.checks_run, ["schema", RESULTS]);
    let mut seen = BTreeSet::new();
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".results.patch.json") else {
            continue;
        };
        let code = Code::parse(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut spoiled = good.clone();
        apply_patch(&mut spoiled, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let found = judged(&spoiled, None).issues;
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, [code.as_str()], "{name}");
        let words = format!("{} {}", found[0].message, found[0].hint);
        assert!(!words.contains(['{', '}']), "{words}");
        seen.insert(code);
    }
    // The modes: too few of them, one that was not found, and those of another house.
    let patch = read("fixtures/bad/modal-mass-low.modal.patch.json");
    let mut few = sways.clone();
    apply_patch(&mut few, &serde_json::from_str(&patch).unwrap()).unwrap();
    let mut lost = sways.clone();
    lost["missed"] = 2.into();
    for (modal, says) in [(&few, " 71,3 %"), (&lost, ": 2.")] {
        let found = with(&good, modal, None).issues;
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, ["modal-mass-low"]);
        let words = format!("{} {}", found[0].message, found[0].hint);
        assert!(
            words.contains(says) && !words.contains(['{', '}']),
            "{words}"
        );
    }
    few["scheme_hash"] = format!("{:064}", 0).into();
    assert_eq!(with(&good, &few, None).issues, []);
    seen.insert(Code::ModalMassLow);
    // The loads of a case and the answer of the piles are as large, but not in one place.
    let mut aside = good.clone();
    aside["balance"][1]["apart_mm"] = 55.0.into();
    let found = judged(&aside, None).issues;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].code, Code::EquilibriumError);
    assert!(found[0].message.contains("55"), "{}", found[0].message);
    for code in [Code::SolversDiffer, Code::SecondSolverFailed] {
        let name = format!("fixtures/bad/{code}.second.json");
        let second: Second = serde_json::from_str(&read(&name)).unwrap();
        let found = judged(&good, Some(&second)).issues;
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, [code.as_str()], "{name}");
        let words = format!("{} {}", found[0].message, found[0].hint);
        assert!(!words.contains(['{', '}']), "{words}");
        seen.insert(code);
        // Of a house that has changed nothing is said but that.
        let patch = read("fixtures/bad/stale-results.results.patch.json");
        let mut stale = good.clone();
        apply_patch(&mut stale, &serde_json::from_str(&patch).unwrap()).unwrap();
        let found = judged(&stale, Some(&second)).issues;
        assert_eq!(found.len(), 1);
        // Without what differs the two agree.
        let agreed = Second {
            failed: None,
            compared: second
                .compared
                .iter()
                .filter(|c| c.agrees())
                .cloned()
                .collect(),
            ..second
        };
        assert_eq!(judged(&good, Some(&agreed)).issues, []);
    }
    let checks = Suite::standard().checks();
    let check = checks.iter().find(|c| c.id() == RESULTS).unwrap();
    assert_eq!(seen, check.codes().into_iter().collect());
}

/// Spoiled bars: `<code>.design.patch.json` is a JSON Patch to the bars of `house-a`
/// (`tests/design/house-a.design.json`). The check `design` on the house with its loads finds
/// nothing in the bars as they are and exactly the code in the spoiled ones, with the forces of
/// the analysis and by itself; what is said of a column too slender comes from its height when
/// there are forces, so that sample is judged without them.
#[test]
fn bad_design_fixtures() {
    let mut model = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
    model.loads = sikkatu_struct::build_loads(&model, 1).unwrap().0;
    let next = model.loads.cases.len() as u64 + 1;
    model.meta.next_id.insert("lc".into(), next);
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str()).unwrap();
    let forces = sikkatu_solve::analyse(&model, norms).unwrap().forces;
    let judged = |design: &Value, forced: bool| -> VerifyReport {
        let design: Design = serde_json::from_value(design.clone()).unwrap();
        let beside = Beside {
            design: Some(&design),
            forces: forced.then_some(&forces),
            ..Beside::default()
        };
        verify_in(&model, Some(Scope::Design), beside).unwrap()
    };
    let good: Value = serde_json::from_str(&read("design/house-a.design.json")).unwrap();
    for forced in [true, false] {
        let r = judged(&good, forced);
        assert_eq!(r.issues, []);
        assert_eq!(r.checks_run, ["schema", DESIGN]);
    }
    let mut seen = BTreeSet::new();
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".design.patch.json") else {
            continue;
        };
        let code = Code::parse(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut spoiled = good.clone();
        apply_patch(&mut spoiled, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut found = judged(&spoiled, code != Code::SlendernessOver).issues;
        // What is left of a spoilt part, or of those beside it, is not what the design says of
        // them any more (PR 5.8).
        let said = |i: &Issue| i.data.as_ref().is_some_and(|d| d["rule"] == "said");
        found.retain(|i| i.code == code || !said(i));
        let codes: BTreeSet<Code> = found.iter().map(|i| i.code).collect();
        assert_eq!(codes, BTreeSet::from([code]), "{name}");
        let words = format!("{} {}", found[0].message, found[0].hint);
        assert!(!words.contains(['{', '}']), "{words}");
        seen.insert(code);
    }
    let checks = Suite::standard().checks();
    let check = checks.iter().find(|c| c.id() == DESIGN).unwrap();
    assert_eq!(seen, check.codes().into_iter().collect());
}

/// Every bar of `house-a` with a fault: `<code>.rebar.patch.json` is a JSON Patch to its
/// `rebar.json` (`tests/design/house-a.rebar.json`): a column with a bar that ends over its
/// foundation, and the bars of another design. The check `bars` finds nothing in the file as it
/// is and exactly the code in the spoiled one; the other ways to spoil the bars are in
/// `xtask/tests/design_golden.rs`.
#[test]
fn bad_rebar_fixtures() {
    let mut model = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
    model.loads = sikkatu_struct::build_loads(&model, 1).unwrap().0;
    let next = model.loads.cases.len() as u64 + 1;
    model.meta.next_id.insert("lc".into(), next);
    let design: Design = serde_json::from_str(&read("design/house-a.design.json")).unwrap();
    let judged = |rebar: &Value| -> VerifyReport {
        let rebar: Rebar = serde_json::from_value(rebar.clone()).unwrap();
        let beside = Beside {
            design: Some(&design),
            rebar: Some(&rebar),
            ..Beside::default()
        };
        verify_in(&model, Some(Scope::Design), beside).unwrap()
    };
    let good: Value = serde_json::from_str(&read("design/house-a.rebar.json")).unwrap();
    let r = judged(&good);
    assert_eq!(r.issues, []);
    assert_eq!(r.checks_run, ["schema", DESIGN, BARS]);
    let mut seen = BTreeSet::new();
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".rebar.patch.json") else {
            continue;
        };
        let code = Code::parse(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut spoiled = good.clone();
        apply_patch(&mut spoiled, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let found = judged(&spoiled).issues;
        let codes: BTreeSet<Code> = found.iter().map(|i| i.code).collect();
        assert_eq!(codes, BTreeSet::from([code]), "{name}");
        for i in &found {
            let words = format!("{} {}", i.message, i.hint);
            assert!(!words.contains(['{', '}']), "{words}");
        }
        seen.insert(code);
    }
    let checks = Suite::standard().checks();
    let check = checks.iter().find(|c| c.id() == BARS).unwrap();
    assert_eq!(seen, check.codes().into_iter().collect());
}

/// Spoiled cooling loads: `<code>.cooling.patch.json` is a JSON Patch to the loads of `ld03` of
/// `tests/mep/loads/`, to its model and to whether its climate is there. The checks `mep-input` and
/// `loads` find nothing in them as they are and exactly the code in the spoiled ones, each its own.
#[test]
fn bad_cooling_fixtures() {
    let of = |name: &str| -> Value {
        serde_json::from_str(&read(&format!("mep/loads/ld03/{name}.json"))).unwrap()
    };
    let good = serde_json::json!({"loads": of("loads"), "model": of("project"), "climate": true});
    let judged = |v: &Value| -> VerifyReport {
        let model: Project = from_json_str(&v["model"].to_string()).unwrap();
        let loads: CoolingLoads = serde_json::from_value(v["loads"].clone()).unwrap();
        // What they would be reckoned from now has not changed.
        let now = serde_json::from_value(good["loads"]["made_from"].clone()).unwrap();
        let beside = Beside {
            cooling: Some(&loads),
            cooling_now: Some(&now),
            climate: v["climate"].as_bool(),
            ..Beside::default()
        };
        verify_in(&model, Some(Scope::Mep), beside).unwrap()
    };
    let r = judged(&good);
    assert_eq!(r.issues, []);
    assert_eq!(r.checks_run, ["schema", MEP_INPUT, LOADS, STALE_MEP]);
    let mut seen = BTreeSet::new();
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".cooling.patch.json") else {
            continue;
        };
        let code = Code::parse(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut spoiled = good.clone();
        apply_patch(&mut spoiled, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let found = judged(&spoiled).issues;
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, [code.as_str()], "{name}");
        let words = format!("{} {}", found[0].message, found[0].hint);
        assert!(!words.contains(['{', '}']), "{words}");
        seen.insert(code);
    }
    let checks = Suite::standard().checks().iter();
    let ours = checks.filter(|c| [MEP_INPUT, LOADS].contains(&c.id()));
    assert_eq!(seen, ours.flat_map(|c| c.codes()).collect());
    // Loads of another house, by a climate that has gone, by what nobody has said: each is told.
    let detail = |of: &str, v: Value| {
        let mut one = good.clone();
        one["loads"][of] = v;
        let found = judged(&one).issues;
        assert_eq!(found.len(), 1, "{of}");
        found[0].data.clone().unwrap()
    };
    let other = detail("made_from", "0".repeat(64).into());
    assert_eq!(
        (&other["stale"], &other["mode"]),
        (&true.into(), &"detailed".into())
    );
    let taken = detail("taken", serde_json::json!(["glass", "roof_tone"]));
    assert_eq!(
        (&taken["stale"], taken["taken"].as_array().unwrap().len()),
        (&false.into(), 2)
    );
    // A house nobody has reckoned: it is said that nobody has.
    let model: Project = from_json_str(&good["model"].to_string()).unwrap();
    let bare = verify_in(&model, Some(Scope::Mep), Beside::default()).unwrap();
    let skipped = bare
        .checks_skipped
        .iter()
        .map(|s| (s.check.as_str(), s.reason.as_str()));
    assert_eq!(skipped.collect::<Vec<_>>(), [(LOADS, NO_COOLING)]);
}

/// The packs of the choice of `tests/mep/vrf/`, as a project has them.
struct Papers(Vec<Pack>);

impl Papers {
    fn midea() -> Papers {
        let names = ["v6r-vrf-outdoor", "v6r-vrf-ms", "mi2-t2-vrf-indoor"];
        let one =
            |n: &str| Pack::read(&read(&format!("vendor/midea/midea-{n}.pack.json"))).unwrap();
        Papers(names.map(one).to_vec())
    }
}

impl Packs for Papers {
    fn issues(&self, _: &Project) -> Vec<Issue> {
        Vec::new()
    }

    fn json(&self, _: &Project, name: &str) -> Option<Value> {
        let own = self.0.iter().find(|p| p.pack == name)?;
        serde_json::from_str(&own.text()).ok()
    }
}

/// Spoiled air conditioners: `<code>.vrf.patch.json` is a JSON Patch to the house of the example of
/// the maker with the machines he chooses for it (`tests/mep/vrf/vs01/chosen.project.json`). The
/// check `vrf` finds nothing in it as it is and exactly the code in the spoiled one; and it finds
/// the other rule of the same code when more units hang there than the papers let.
#[test]
fn bad_vrf_fixtures() {
    let good: Value = serde_json::from_str(&read("mep/vrf/vs01/chosen.project.json")).unwrap();
    let papers = Papers::midea();
    let judged = |v: &Value, packs: &Papers| -> VerifyReport {
        let model: Project = from_json_str(&v.to_string()).unwrap();
        let beside = Beside {
            packs: Some(packs),
            climate: Some(true),
            ..Beside::default()
        };
        verify_in(&model, Some(Scope::Mep), beside).unwrap()
    };
    let r = judged(&good, &papers);
    assert_eq!(r.issues, []);
    assert!(r.checks_run.iter().any(|c| c == VRF), "{:?}", r.checks_run);
    let mut seen = BTreeSet::new();
    let only = |r: VerifyReport| -> Issue {
        let mut own: Vec<Issue> = r
            .issues
            .into_iter()
            .filter(|i| i.code != Code::StaleMep)
            .collect();
        assert_eq!(own.len(), 1, "{own:?}");
        let i = own.remove(0);
        let words = format!("{} {}", i.message, i.hint);
        assert!(!words.contains(['{', '}']), "{words}");
        i
    };
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".vrf.patch.json") else {
            continue;
        };
        let code = Code::parse(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut spoiled = good.clone();
        apply_patch(&mut spoiled, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let found = only(judged(&spoiled, &papers));
        assert_eq!(found.code, code, "{name}");
        assert_eq!(found.data.unwrap()["rule"], "combination");
        seen.insert(code);
    }
    let checks = Suite::standard().checks();
    let check = checks.iter().find(|c| c.id() == VRF).unwrap();
    assert_eq!(seen, check.codes().into_iter().collect());
    // The papers let five of them hang there, and there are six.
    let mut fewer = Papers::midea();
    for (name, records) in &mut fewer.0[0].parts {
        if name == "combinations" {
            for r in records.iter_mut() {
                r.get_mut("max_indoor").unwrap().v = 5.into();
            }
        }
    }
    let found = only(judged(&good, &fewer));
    let data = found.data.unwrap();
    assert_eq!(
        (&data["rule"], &data["value"]),
        (&"idu-count".into(), &6.into())
    );
    // Loads that were not final are told by the model alone.
    let mut early = good.clone();
    early["mep"]["by_loads"]["preliminary"] = true.into();
    let found = only(judged(&early, &papers));
    assert_eq!(found.code, Code::MepLoadsPreliminary);
}

/// The makers' data a house is designed by, as they are read from the disk.
struct OnePack(Pack, Review);

impl Packs for OnePack {
    fn issues(&self, model: &Project) -> Vec<Issue> {
        of_house(model, |name| {
            (name == self.0.pack).then(|| (self.0.clone(), self.1.clone()))
        })
    }

    fn json(&self, _: &Project, name: &str) -> Option<Value> {
        (name == self.0.pack).then(|| serde_json::from_str(&self.0.text()).ok())?
    }
}

/// Spoiled data of a maker: `<code>.vendor.patch.json` is a JSON Patch to a pack that a person
/// has confirmed and to what there is to look at in it. The check `vendor` finds nothing in the
/// pack as it is and exactly the code in the spoiled one. A pack that is not there, or that
/// says something else than the house refers to, is not confirmed either.
#[test]
fn bad_vendor_fixtures() {
    let good = Pack::read(&read(
        "vendor/midea/midea-smk-d140hhn1-3-vrf-hydro.pack.json",
    ))
    .unwrap();
    let whole = |pack: &Pack| Review::of(pack, Settled::default(), Vec::new(), Vec::new());
    let house = |sha: &Sha256Hex| {
        let mut model = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
        model.mep.inputs.packs = vec![PackRef {
            pack: good.pack.clone(),
            sha256: sha.clone(),
        }];
        let module = serde_json::json!({
            "id": "eqp-1", "kind": "hydro", "pack": good.pack, "model": "SMK-D140HHN1-3",
            "pos_mm": [2000, 2000, 0], "origin": {"op": 1, "rule": "hand"},
        });
        model.mep.equipment = vec![serde_json::from_value(module).unwrap()];
        model.meta.next_id.insert("eqp".into(), 2);
        model.mep.derived_from = Some(basis(&model).unwrap());
        model
    };
    let judged = |model: &Project, packs: &OnePack, scope: Option<Scope>| -> VerifyReport {
        let beside = Beside {
            packs: Some(packs),
            ..Beside::default()
        };
        verify_in(model, scope, beside).unwrap()
    };
    let (model, as_is) = (house(&good.sha256()), OnePack(good.clone(), whole(&good)));
    let r = judged(&model, &as_is, Some(Scope::Mep));
    assert_eq!(r.issues, []);
    assert_eq!(r.checks_run, ["schema", VENDOR, MEP_INPUT, STALE_MEP]);
    let mut seen = BTreeSet::new();
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".vendor.patch.json") else {
            continue;
        };
        let code = Code::parse(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut spoiled = serde_json::json!({
            "pack": serde_json::from_str::<Value>(&good.text()).unwrap(),
            "review": whole(&good),
        });
        apply_patch(&mut spoiled, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let pack = Pack::from_json(&spoiled["pack"]).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let review: Review = serde_json::from_value(spoiled["review"].clone()).unwrap();
        let model = house(&pack.sha256());
        let packs = OnePack(pack.clone(), review.after(&pack, ""));
        let found = judged(&model, &packs, Some(Scope::Mep)).issues;
        let codes: Vec<&str> = found.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, [code.as_str()], "{name}");
        let words = format!("{} {}", found[0].message, found[0].hint);
        assert!(!words.contains(['{', '}']), "{words}");
        seen.insert(code);
        // What is not there is missed where the machine stands, and nowhere else.
        let mut without = model.clone();
        without.mep.equipment.clear();
        let left = judged(&without, &packs, Some(Scope::Mep)).issues;
        assert_eq!(left.is_empty(), code == Code::VendorIncomplete, "{name}");
    }
    let checks = Suite::standard().checks();
    let check = checks.iter().find(|c| c.id() == VENDOR).unwrap();
    assert_eq!(seen, check.codes().into_iter().collect());
    // Another pack than the one the house was designed by, and none at all.
    let other = Sha256Hex::parse(&"0".repeat(64)).unwrap();
    let mut gone = house(&good.sha256());
    gone.mep.inputs.packs[0].pack = "midea-hydro".to_string();
    gone.mep.derived_from = Some(basis(&gone).unwrap());
    for model in [house(&other), gone] {
        let found = judged(&model, &as_is, Some(Scope::Mep)).issues;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, Code::VendorUnconfirmed);
    }
    // A house whose services nobody has designed is asked about its packs only when they are
    // asked for; a gate that has no files of the project says so.
    let mut waits = house(&other);
    waits.mep.derived_from = None;
    let all = judged(&waits, &as_is, None);
    assert!(
        !all.checks_run.iter().any(|c| c == VENDOR),
        "{:?}",
        all.checks_run
    );
    assert_eq!(judged(&waits, &as_is, Some(Scope::Mep)).issues.len(), 1);
    let bare = verify_in(&model, Some(Scope::Mep), Beside::default()).unwrap();
    assert_eq!(bare.checks_skipped[0].reason, NO_PACKS);
}

/// A terrace on a roof with a fault (PR 5.7): `<code>-<fault>.terrace.patch.json` is a JSON Patch to
/// the project of a house of a U with its frame (`tests/rafters/b33.project.json`). No check finds an
/// error in it as it is, and nothing but the code with that fault in the spoiled ones.
#[test]
fn bad_terrace_fixtures() {
    let good: Value = serde_json::from_str(&read("rafters/b33.project.json")).unwrap();
    let errors = |doc: &Value| -> Vec<(Code, Value, String)> {
        let all = report(&serde_json::to_string(doc).unwrap()).issues;
        let all = all.into_iter().filter(|i| i.severity == Severity::Error);
        all.map(|i| {
            let what = i.data.as_ref().and_then(|d| d.get("what")).cloned();
            let words = format!("{} {}", i.message, i.hint);
            (i.code, what.unwrap_or_default(), words)
        })
        .collect()
    };
    assert_eq!(errors(&good), []);
    let mut seen = BTreeSet::new();
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".terrace.patch.json") else {
            continue;
        };
        let code = code_of(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let fault = stem[code.as_str().len()..].trim_start_matches('-');
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut doc = good.clone();
        apply_patch(&mut doc, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let found = errors(&doc);
        assert!(!found.is_empty(), "{name}");
        for (of, what, words) in found {
            assert_eq!((of, what), (code, json!(fault)), "{name}");
            assert!(!words.contains(['{', '}']), "{words}");
        }
        seen.insert(fault.to_string());
    }
    let all = ["astray", "before", "drains", "eaves", "low", "overflow"];
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), all);
}

/// Spoiled rafters: `<code>.rafters.patch.json` is a JSON Patch to the frame of the roof of
/// `house-a` (`tests/rafters/house-a.timber.json`). The check `rafters` finds nothing in it as
/// it is and exactly the code in the spoiled ones.
#[test]
fn bad_rafters_fixtures() {
    let mut model = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
    // What the user has said is part of what the frame was made for.
    model.design_settings.rafters = Some(RafterWish {
        material: Some(RafterKind::Timber),
        ..RafterWish::default()
    });
    let judged = |frame: &Value| -> VerifyReport {
        let frame: RoofFrame = serde_json::from_value(frame.clone()).unwrap();
        let beside = Beside {
            rafters: Some(&frame),
            ..Beside::default()
        };
        verify_in(&model, Some(Scope::Design), beside).unwrap()
    };
    let good: Value = serde_json::from_str(&read("rafters/house-a.timber.json")).unwrap();
    let r = judged(&good);
    assert_eq!(r.issues, []);
    assert_eq!(r.checks_run, ["schema", RAFTERS]);
    let mut seen = BTreeSet::new();
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let name = e.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".rafters.patch.json") else {
            continue;
        };
        let code = Code::parse(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut spoiled = good.clone();
        apply_patch(&mut spoiled, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let found = judged(&spoiled).issues;
        let codes: BTreeSet<Code> = found.iter().map(|i| i.code).collect();
        assert_eq!(codes, BTreeSet::from([code]), "{name}");
        let words = format!("{} {}", found[0].message, found[0].hint);
        assert!(!words.contains(['{', '}']), "{words}");
        seen.insert(code);
    }
    let checks = Suite::standard().checks();
    let check = checks.iter().find(|c| c.id() == RAFTERS).unwrap();
    assert_eq!(seen, check.codes().into_iter().collect());
}

/// Two shoes at one place: one stud of the steel frame moved to 40 mm from another.
#[test]
fn two_studs_at_one_place() {
    let frame = read("rafters/house-a.steel.json");
    let mut frame: RoofFrame = serde_json::from_str(&frame).unwrap();
    assert_eq!(wrong(&frame), []);
    let studs = frame
        .sets
        .iter_mut()
        .filter(|s| s.kind == SetKind::Stud && s.size_mm == 12.0);
    let mut studs = studs.collect::<Vec<_>>().into_iter();
    let (one, other) = (studs.next().unwrap(), studs.next_back().unwrap());
    other.at = [one.at[0] + 40, one.at[1], one.at[2]];
    let found = wrong(&frame);
    let near = |w: &Wrong| {
        let far = w.far.unwrap_or_default();
        w.what == Kind::Studs && far[0] == 40.0 && (far[1] - 56.4).abs() < 0.01
    };
    assert!(found.iter().any(near), "{found:?}");
}

/// A spoiled release: `tests/fixtures/bad/<code>/out/` holds the release of `house-a`
/// with one fault; the suite on `house-a` with that release gives exactly the code. The
/// core of SikkatuCAD answers with its record of `house-a`, so every check runs.
#[test]
fn bad_release_fixtures() {
    let model = from_json_str(&read("fixtures/house-a/project.json")).unwrap();
    let cad = CadRecorded::load(&tests_dir().join("cad/house-a.json")).unwrap();
    let mut seen = 0;
    for e in fs::read_dir(tests_dir().join("fixtures/bad")).unwrap() {
        let e = e.unwrap();
        if !e.file_type().unwrap().is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let code = code_of(&name).unwrap_or_else(|| panic!("{name}: no code"));
        let out = e.path().join("out");
        assert!(
            out.join("manifest.json").exists(),
            "{name}: no out/manifest.json"
        );
        let beside = Beside {
            release: Some(&out),
            cad: Some(&cad),
            ..Beside::default()
        };
        let r = verify_in(&model, None, beside).unwrap();
        let codes: BTreeSet<&str> = r.issues.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, BTreeSet::from([code.as_str()]), "{name}");
        // The sample has no loads, no analysis, no bars and no rafters: their checks alone do
        // not run. A release of schedules alone has no model for the core either.
        let skipped: Vec<&str> = r.checks_skipped.iter().map(|k| k.check.as_str()).collect();
        let runs = [
            "stale-loads",
            WEIGHTS,
            "results",
            "design",
            "bars",
            "rafters",
            "mesh",
        ];
        let model = usize::from(out.join("model.ifc").exists());
        assert_eq!(skipped, runs[..runs.len() - model], "{name}");
        seen += 1;
    }
    assert!(seen >= 2, "{seen} spoiled releases");
}

#[test]
fn every_code_has_fixture() {
    let names: Vec<String> = fs::read_dir(tests_dir().join("fixtures/bad"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    for check in Suite::standard().checks() {
        for code in check.codes() {
            let has = names.iter().any(|n| {
                let stem = n.strip_suffix(".patch.json").unwrap_or(n);
                code_of(stem) == Some(code)
            });
            assert!(
                has || RUNTIME.contains(&code.as_str()),
                "check {}: no tests/fixtures/bad/ sample for {code}",
                check.id()
            );
        }
    }
    // sketch-shift-over joins the catalogue with the plan from the sketch (PR 3.7).
    for r in RUNTIME {
        assert!(Code::parse(r).is_some() || r == "sketch-shift-over", "{r}");
    }
}

#[test]
fn samples_verify_without_error_and_the_same_every_time() {
    for name in ["house-a", "house-b"] {
        let text = read(&format!("fixtures/{name}/project.json"));
        let first = report(&text);
        assert_eq!(first.score().errors, 0, "{name}: {:?}", first.issues);
        assert_eq!(first.checks_run, CHECKS);
        // Without loads, an analysis and a release their checks do not run.
        let skipped: Vec<(&str, &str)> = first
            .checks_skipped
            .iter()
            .map(|s| (s.check.as_str(), s.reason.as_str()))
            .collect();
        let want = [
            ("stale-loads", "no-loads"),
            (WEIGHTS, "no-loads"),
            ("results", "no-results"),
            ("design", "no-design"),
            ("bars", "no-design"),
            ("rafters", "no-rafters"),
            ("export", "no-release"),
            ("mesh", "no-release"),
        ];
        assert_eq!(skipped, want);
        assert!(first.model_hash.is_some());
        let again = report(&text);
        assert_eq!(first.steady_json(), again.steady_json(), "{name}");
        let golden = tests_dir().join(format!("verify/{name}.json"));
        assert_eq!(
            first.steady_json(),
            fs::read_to_string(&golden).unwrap_or_default(),
            "{name}: the answer differs from tests/verify/{name}.json"
        );
    }
}

#[test]
fn a_model_that_does_not_parse_is_schema_invalid() {
    let text = read("fixtures/house-a/project.json").replacen(
        "\"schema_version\"",
        "\"schema_versio\"",
        1,
    );
    let r = report(&text);
    assert_eq!(r.model_hash, None);
    assert_eq!(r.checks_run, ["schema"]);
    let codes: Vec<&str> = r.issues.iter().map(|i| i.code.as_str()).collect();
    assert_eq!(codes, ["schema-invalid"]);
    assert_eq!(r.stats["errors"], 1.0);
}
