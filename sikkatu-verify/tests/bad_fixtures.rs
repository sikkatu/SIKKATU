// SPDX-License-Identifier: AGPL-3.0-or-later
//! The suite on the samples: every spoiled sample of `tests/fixtures/bad/` (a JSON Patch
//! to `house-a`, or a directory with a spoiled release in `out/`) gives exactly its own
//! code, every code a check of the suite can give has its sample, the clean
//! samples give no error, and the answer is the same bytes run after run and machine
//! after machine (`tests/verify/*.json`, without `timing_ms`).
//!
//! The test never writes into `tests/`: `cargo xtask verify-golden --update` writes the
//! answers of the samples anew.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use serde_json::Value;
use sikkatu_model::patch::apply_patch;
use sikkatu_model::{from_json_str, Code};
use sikkatu_verify::{
    verify_in, verify_text, BriefCheck, CadRecorded, Check, InputCheck, NormDataCheck, PlanCheck,
    StalePlanCheck, Suite, VerifyReport,
};

/// Codes given by operations, not by checks; they have tests of their operations.
const RUNTIME: [&str; 28] = [
    "brief-conflict",
    "sketch-units-suspect",
    "sketch-open-contour",
    "sketch-self-intersect",
    "sketch-room-outside-plot",
    "sketch-room-overlap",
    "sketch-label-unknown",
    "sketch-label-missing",
    "sketch-label-many",
    "geology-missing",
    "llm-invalid-output",
    "plan-no-candidate",
    "sketch-shift-over",
    "pile-no-capacity",
    "pile-cap-too-big",
    "solver-failed",
    "solver-timeout",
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
        let code = code_of(stem).unwrap_or_else(|| panic!("{name}: no code"));
        let patch: Value = serde_json::from_str(&read(&format!("fixtures/bad/{name}"))).unwrap();
        let mut doc = house_a.clone();
        apply_patch(&mut doc, &patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = report(&serde_json::to_string(&doc).unwrap());
        let codes: BTreeSet<&str> = r.issues.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, BTreeSet::from([code.as_str()]), "{name}");
        // An error of the schema stops every other check; a finding of the inputs or of
        // the plan comes from the checks after it (no release, so no check of the
        // release).
        let by_schema = !InputCheck.codes().contains(&code)
            && !PlanCheck.codes().contains(&code)
            && !StalePlanCheck.codes().contains(&code)
            && !BriefCheck.codes().contains(&code)
            && !NormDataCheck.codes().contains(&code);
        let want: &[&str] = if by_schema {
            &["schema"]
        } else {
            &[
                "schema",
                "input",
                "plan",
                "stale-plan",
                "brief",
                "norm-data",
            ]
        };
        assert_eq!(r.checks_run, want, "{name}");
        seen += 1;
    }
    assert!(seen >= 35, "{seen} spoiled samples");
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
        let r = verify_in(&model, None, Some(&out), Some(&cad)).unwrap();
        let codes: BTreeSet<&str> = r.issues.iter().map(|i| i.code.as_str()).collect();
        assert_eq!(codes, BTreeSet::from([code.as_str()]), "{name}");
        assert!(
            r.checks_skipped.is_empty(),
            "{name}: {:?}",
            r.checks_skipped
        );
        seen += 1;
    }
    assert!(seen >= 1, "{seen} spoiled releases");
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
        assert_eq!(
            first.checks_run,
            [
                "schema",
                "input",
                "plan",
                "stale-plan",
                "brief",
                "norm-data"
            ]
        );
        // Without a release the checks of the release do not run.
        let skipped: Vec<(&str, &str)> = first
            .checks_skipped
            .iter()
            .map(|s| (s.check.as_str(), s.reason.as_str()))
            .collect();
        assert_eq!(skipped, [("export", "no-release"), ("mesh", "no-release")]);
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
