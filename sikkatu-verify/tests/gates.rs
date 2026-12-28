// SPDX-License-Identifier: AGPL-3.0-or-later
//! The gate of `schema` and the gates before operations, on a suite with probe checks
//! of the later scopes (the standard suite holds only `schema` until phase 3).

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use sikkatu_model::{from_json_str, Code, Issue, Project};
use sikkatu_verify::{
    blocking, gate, gate_findings, Check, CheckCtx, CheckReport, Input, RulePack, SchemaCheck,
    Scope, Suite, BLOCKED_BY_SCHEMA, GATES,
};

/// A check that gives a fixed list of codes.
struct Probe {
    id: &'static str,
    scope: Scope,
    gives: Vec<Code>,
}

impl Check for Probe {
    fn id(&self) -> &'static str {
        self.id
    }
    fn scope(&self) -> Scope {
        self.scope
    }
    fn codes(&self) -> Vec<Code> {
        self.gives.clone()
    }
    fn run(&self, ctx: &CheckCtx) -> CheckReport {
        CheckReport {
            check: self.id,
            scope: self.scope,
            model_hash: ctx.model.model_hash().ok(),
            issues: self
                .gives
                .iter()
                .map(|c| Issue::new(*c, vec![], &[]))
                .collect(),
            stats: BTreeMap::new(),
        }
    }
}

fn probe(id: &'static str, scope: Scope, gives: &[Code]) -> Box<dyn Check> {
    Box::new(Probe {
        id,
        scope,
        gives: gives.to_vec(),
    })
}

fn house_a_text() -> String {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/house-a/project.json");
    fs::read_to_string(p).unwrap()
}

fn rules() -> &'static RulePack {
    RulePack::built_in("sp-ru").unwrap().as_ref().unwrap()
}

fn suite(extra: Vec<Box<dyn Check>>) -> Suite {
    let mut all: Vec<Box<dyn Check>> = extra;
    all.push(Box::new(SchemaCheck));
    Suite::new(all)
}

fn probes() -> Vec<Box<dyn Check>> {
    vec![
        probe("export-probe", Scope::Export, &[]),
        probe("plan-probe", Scope::Plan, &[Code::RoomAreaOffTarget]),
        probe("input", Scope::Input, &[]),
        probe("results", Scope::Results, &[Code::StaleResults]),
    ]
}

#[test]
fn the_suite_runs_in_the_order_of_the_scopes_with_schema_first() {
    let s = suite(probes());
    let ids: Vec<&str> = s.checks().iter().map(|c| c.id()).collect();
    assert_eq!(
        ids,
        ["schema", "input", "plan-probe", "results", "export-probe"]
    );
    let model = from_json_str(&house_a_text()).unwrap();
    let run = s.run(Input::Model(&model), rules(), None);
    let ran: Vec<&str> = run.reports.iter().map(|r| r.check).collect();
    assert_eq!(ran, ids);
    assert!(run.skipped.is_empty());
    // One scope: that scope and the schema.
    let run = s.run(Input::Model(&model), rules(), Some(Scope::Plan));
    let ran: Vec<&str> = run.reports.iter().map(|r| r.check).collect();
    assert_eq!(ran, ["schema", "plan-probe"]);
}

#[test]
fn schema_invalid_skips_every_other_check() {
    let s = suite(probes());
    let broken = house_a_text().replacen("\"schema_version\"", "\"schema_versio\"", 1);
    let issue = from_json_str(&broken).unwrap_err();
    let run = s.run(Input::Unreadable(issue), rules(), None);
    let report = run.into_report(rules(), Some("sp-ru"));
    assert_eq!(report.checks_run, ["schema"]);
    let skipped: Vec<(&str, &str)> = report
        .checks_skipped
        .iter()
        .map(|k| (k.check.as_str(), k.reason.as_str()))
        .collect();
    assert_eq!(
        skipped,
        [
            ("input", BLOCKED_BY_SCHEMA),
            ("plan-probe", BLOCKED_BY_SCHEMA),
            ("results", BLOCKED_BY_SCHEMA),
            ("export-probe", BLOCKED_BY_SCHEMA),
        ]
    );
    // An error the schema finds in a model that parses stops them too.
    let model: Project = from_json_str(&house_a_text()).unwrap();
    let mut v = serde_json::to_value(&model).unwrap();
    v["arch"]["walls"][0]["level"] = serde_json::json!("lvl-99");
    let model = sikkatu_model::from_value(&v).unwrap();
    let run = s.run(Input::Model(&model), rules(), None);
    assert_eq!(run.reports.len(), 1);
    assert_eq!(run.skipped.len(), 4);
    assert!(run.issues().iter().any(|i| i.code == Code::RefMissing));
}

#[test]
fn gates_block_operations_with_the_findings_that_stop_them() {
    let model = from_json_str(&house_a_text()).unwrap();
    // Clean: nothing blocks plan.generate; the stale results block design.run though they are
    // a warning, and not export.all, which releases nothing made from them; a warning of the
    // plan blocks nothing.
    let s = suite(probes());
    let run = s.run(Input::Model(&model), rules(), None);
    assert!(blocking("plan.generate", &run).is_empty());
    assert!(blocking("struct.derive", &run).is_empty());
    let codes = |v: Vec<Issue>| v.iter().map(|i| i.code.as_str()).collect::<Vec<_>>();
    assert_eq!(codes(blocking("design.run", &run)), ["stale-results"]);
    assert!(blocking("export.all", &run).is_empty());
    assert!(
        blocking("ops.log", &run).is_empty(),
        "no gate, nothing blocks"
    );
    // An error of a needed check blocks; of another check it does not.
    let s = suite(vec![
        probe("input", Scope::Input, &[Code::SiteNoBoundary]),
        probe("plan", Scope::Plan, &[Code::PlanGap]),
    ]);
    let run = s.run(Input::Model(&model), rules(), None);
    assert_eq!(codes(blocking("plan.generate", &run)), ["site-no-boundary"]);
    // The plan of a sketch waits for the same checks as the variants of a brief.
    assert_eq!(
        codes(blocking("plan.from_sketch", &run)),
        ["site-no-boundary"]
    );
    assert_eq!(
        codes(blocking("struct.derive", &run)),
        ["plan-gap", "site-no-boundary"]
    );
    assert_eq!(
        codes(blocking("export.all", &run)),
        ["plan-gap", "site-no-boundary"]
    );
    // A frame without a report of the ground is not analysed, but its loads are gathered
    // and its model goes out.
    let s = suite(vec![probe("piles", Scope::Struct, &[Code::GeologyMissing])]);
    let run = s.run(Input::Model(&model), rules(), None);
    assert_eq!(codes(blocking("solve.run", &run)), ["geology-missing"]);
    assert!(blocking("loads.build", &run).is_empty());
    assert!(blocking("export.all", &run).is_empty());
    // Loads need a frame that carries, and one of the plan as it stands; the analysis needs
    // fresh loads too, though a stale block is only a warning.
    let s = suite(vec![probe(
        "load-path",
        Scope::Struct,
        &[Code::LoadPathBroken],
    )]);
    let run = s.run(Input::Model(&model), rules(), None);
    assert_eq!(codes(blocking("loads.build", &run)), ["load-path-broken"]);
    let s = suite(vec![probe(
        "stale-struct",
        Scope::Struct,
        &[Code::StalePlan],
    )]);
    let run = s.run(Input::Model(&model), rules(), None);
    assert_eq!(codes(blocking("loads.build", &run)), ["stale-plan"]);
    assert!(blocking("struct.derive", &run).is_empty());
    let s = suite(vec![probe(
        "stale-loads",
        Scope::Struct,
        &[Code::StalePlan],
    )]);
    let run = s.run(Input::Model(&model), rules(), None);
    assert_eq!(codes(blocking("solve.run", &run)), ["stale-plan"]);
    assert!(blocking("loads.build", &run).is_empty());
    // Parts of the frame that do not lie on each other stop it as well (PR 5.4), and what the
    // model says wrong of them, which is a warning, does not.
    for (check, gives, stops) in [
        ("floating", Code::ElementFloating, true),
        ("bearing", Code::BearingMissing, true),
        ("overlap", Code::ElementOverlap, true),
        ("relations", Code::RelationMismatch, false),
    ] {
        let s = suite(vec![probe(check, Scope::Struct, &[gives])]);
        let run = s.run(Input::Model(&model), rules(), None);
        let found = blocking("solve.run", &run);
        assert_eq!(!found.is_empty(), stops, "{check}");
        assert!(blocking("loads.build", &run).is_empty(), "{check}");
    }
    // The cycle of design makes the frame, the loads and the analysis by itself: only an error of
    // the plan or of its input stops it, nothing that is out of date or missing after them (PR
    // 5.3).
    for (probed, gives, stops) in [
        (("stale-loads", Scope::Struct), Code::StalePlan, false),
        (("load-path", Scope::Struct), Code::LoadPathBroken, false),
        (("piles", Scope::Struct), Code::GeologyMissing, false),
        (("results", Scope::Results), Code::StaleResults, false),
        (("results", Scope::Results), Code::PileOverload, false),
        (("plan", Scope::Plan), Code::PlanGap, true),
    ] {
        let s = suite(vec![probe(probed.0, probed.1, &[gives])]);
        let run = s.run(Input::Model(&model), rules(), None);
        let found = blocking("design.iterate", &run);
        assert_eq!(!found.is_empty(), stops, "{}", gives.as_str());
    }
    // Every row names its operation once, and every gate includes the schema.
    for g in GATES {
        assert_eq!(gate(g.op), Some(g));
    }
    let broken = sikkatu_model::from_json_str(&house_a_text().replacen(
        "\"schema_version\"",
        "\"schema_versio\"",
        1,
    ))
    .unwrap_err();
    let run = s.run(Input::Unreadable(broken), rules(), None);
    for g in GATES {
        assert_eq!(codes(blocking(g.op, &run)), ["schema-invalid"], "{}", g.op);
    }
}

/// PR 4.1: the analysis does not start on a concrete the norm package does not know, and the
/// answer names it; the frame may still be derived.
#[test]
fn the_analysis_waits_for_its_norms() {
    let mut p: Project = from_json_str(&house_a_text()).unwrap();
    assert_eq!(gate_findings("solve.run", &p).unwrap(), []);
    p.lib.materials[0].norm_class = "B27".into();
    let found = gate_findings("solve.run", &p).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, Code::NormDataMissing);
    assert_eq!(
        found[0].data.as_ref().unwrap()["missing"],
        serde_json::json!(["B27"])
    );
    assert!(
        found[0].message.contains("B27 (mat-1)"),
        "{}",
        found[0].message
    );
    assert_eq!(gate_findings("struct.derive", &p).unwrap(), []);
}
