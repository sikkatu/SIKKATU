// SPDX-License-Identifier: AGPL-3.0-or-later
//! `stale-plan` (PR 3.5): a plan made from the brief (`arch.derived_from`, the hash of
//! the brief `plan.apply` wrote) goes stale when the brief changes after it, and the
//! gate of `export.all` stops on it; a plan drawn by hand (no `derived_from`) never does.

use std::fs;
use std::path::PathBuf;

use sikkatu_model::{content_hash, from_json_str, Fact, Project, Severity, Source};
use sikkatu_verify::gate_findings;

fn house_a() -> Project {
    let p =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/house-a/project.json");
    from_json_str(&fs::read_to_string(p).unwrap()).unwrap()
}

fn stale(p: &Project) -> Vec<sikkatu_model::Issue> {
    gate_findings("export.all", p)
        .unwrap()
        .into_iter()
        .filter(|i| i.code.as_str() == "stale-plan")
        .collect()
}

#[test]
fn stale_plan_after_a_change_of_the_brief_blocks_export() {
    let mut p = house_a();
    // A plan drawn by hand: nothing to be stale against.
    assert!(p.arch.derived_from.is_none());
    assert!(stale(&p).is_empty());
    // Made from the brief as it stands: current.
    let made = content_hash(&p.brief).unwrap();
    p.arch.derived_from = Some(made.clone());
    assert!(stale(&p).is_empty());
    // The brief changes after the plan: one more storey is asked for.
    let source = Source::Default {
        rule: "levels_count".into(),
    };
    p.brief.levels_count = Some(Fact::new(3, source));
    let found = stale(&p);
    assert_eq!(found.len(), 1, "{found:?}");
    let i = &found[0];
    assert_eq!(i.severity, Severity::Warning);
    let data = serde_json::to_value(i).unwrap()["data"].clone();
    assert_eq!(data["block"], "arch");
    assert_eq!(data["derived_from"], made.as_str());
    assert_eq!(
        data["brief"],
        content_hash(&p.brief).unwrap().as_str(),
        "the hash of the brief now"
    );
    // The same brief once more: current again.
    p.arch.derived_from = Some(content_hash(&p.brief).unwrap());
    assert!(stale(&p).is_empty());
}
