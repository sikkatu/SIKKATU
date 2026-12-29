// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask mep-check` as a test (PR 8.4), and that it sees what is wrong.

use serde_json::{json, Value};
use xtask::mep::{loads_differ, loads_of, run, LOADS};
use xtask::vrf::{choice_of, vrf_differs, HOUSES};

#[test]
fn the_loads_are_as_another_program_finds_them() {
    assert_eq!(run(&["--only".to_string(), "loads".to_string()]), 0);
    assert_eq!(run(&["--only".to_string(), "heating".to_string()]), 2);
}

#[test]
fn a_wrong_number_is_seen() {
    let root = xtask::workspace_root();
    let name = LOADS[3];
    let own = root
        .join("tests/mep/loads")
        .join(name)
        .join("expected.json");
    let theirs: Value = serde_json::from_str(&std::fs::read_to_string(own).unwrap()).unwrap();
    let ours: Value = serde_json::from_str(&loads_of(&root, name).unwrap()).unwrap();
    assert_eq!(loads_differ(&ours, &theirs).0, Vec::<String>::new());
    let spoiled = |at: &str, v: Value| {
        let mut o = ours.clone();
        *o.pointer_mut(at).unwrap() = v;
        loads_differ(&o, &theirs).0
    };
    let watts = |at: &str| ours.pointer(at).unwrap().as_i64().unwrap();
    // A part that is five per cent more, another hour, a room by another name, a warmer hall.
    let sun = "/house/parts/sun/sensible_w";
    assert_eq!(spoiled(sun, json!(watts(sun) * 105 / 100)).len(), 1);
    assert_eq!(spoiled("/house/when/hour", json!(3)).len(), 1);
    assert_eq!(spoiled("/rooms/0/name", json!("Attic")).len(), 1);
    assert_eq!(spoiled("/warm/0/most_c", json!(35)).len(), 1);
    // A part nobody has found.
    let none = spoiled("/house/parts/roof", json!({"sensible_w": 0, "latent_w": 0}));
    assert_eq!(none.len(), 1, "{none:?}");
}

#[test]
fn the_air_conditioners_are_as_another_program_chooses_them() {
    assert_eq!(run(&["--only".to_string(), "vrf".to_string()]), 0);
}

#[test]
fn another_machine_is_seen() {
    let root = xtask::workspace_root();
    let (p, _, ours) = choice_of(&root, HOUSES[0]).unwrap();
    let own = root
        .join("tests/mep/vrf")
        .join(HOUSES[0])
        .join("expected.json");
    let theirs: Value = serde_json::from_str(&std::fs::read_to_string(own).unwrap()).unwrap();
    assert_eq!(vrf_differs(&p, &ours, &theirs), Vec::<String>::new());
    let spoiled = |at: &str, v: Value| {
        let mut t = theirs.clone();
        *t.pointer_mut(at).unwrap() = v;
        vrf_differs(&p, &ours, &t).len()
    };
    let system = "/candidates/0/systems/0";
    // Another model, an index one off, a room on another outlet, five per cent of the power.
    let model = json!("MI2-71T2DHN1");
    assert_eq!(spoiled(&format!("{system}/units/1/model"), model), 1);
    assert_eq!(spoiled(&format!("{system}/index"), json!(401)), 1);
    assert_eq!(
        spoiled(&format!("{system}/boxes/0/outlets/2/0"), json!(4)),
        1
    );
    assert_eq!(spoiled(&format!("{system}/gives_w"), json!(39_400)), 1);
    // A power half a per cent off is not another machine; one more candidate is.
    assert_eq!(spoiled(&format!("{system}/gives_w"), json!(37_600)), 0);
    assert_eq!(spoiled("/candidates/0/look", json!("wall")), 1);
}
