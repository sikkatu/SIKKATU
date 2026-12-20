// SPDX-License-Identifier: AGPL-3.0-or-later
//! `stale-plan` (PR 3.5): a plan made from the brief (`arch.derived_from`, the hash
//! `plan.apply` wrote) goes stale when what it is made from changes after it, and the
//! gate of `export.all` stops on it; a plan drawn by hand (no `derived_from`) never does.
//! Since PR 3.15 the hash is of the inputs of the plan alone (`plan_inputs_hash`): a late
//! note, a feature or the same words said again leave the plan current, a change of the
//! program or of the north does not; a plan made before, by the hash of the whole brief,
//! stays current while the brief does.

use std::fs;
use std::path::PathBuf;

use sikkatu_model::{
    content_hash, from_json_str, plan_inputs_hash, Deg, Fact, Project, Severity, Source,
};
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
    let made = plan_inputs_hash(&p).unwrap();
    p.arch.derived_from = Some(made.clone());
    assert!(stale(&p).is_empty());
    // What the plan is not made from changes: a note, a feature. Still current.
    let user = Source::User {
        op: std::num::NonZeroU64::new(9).unwrap(),
        quote: "solar panels on the roof".into(),
    };
    p.brief
        .notes
        .push(Fact::new("solar panels".to_string(), user.clone()));
    p.brief.features.push(Fact::new("garden".to_string(), user));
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
        data["inputs"],
        plan_inputs_hash(&p).unwrap().as_str(),
        "the hash of the inputs now"
    );
    // The same inputs once more: current again; the north turned: stale.
    p.arch.derived_from = Some(plan_inputs_hash(&p).unwrap());
    assert!(stale(&p).is_empty());
    let north = Source::Default {
        rule: "north".into(),
    };
    p.site.north_angle_deg = Some(Fact::new(Deg(30.0), north));
    assert_eq!(stale(&p).len(), 1);
    // A plan made before PR 3.15, by the hash of the whole brief: current while the
    // brief stays.
    p.arch.derived_from = Some(content_hash(&p.brief).unwrap());
    assert!(stale(&p).is_empty());
}
