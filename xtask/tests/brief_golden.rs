// SPDX-License-Identifier: AGPL-3.0-or-later
//! The briefs of `tests/briefs/` read from their records give their files, so that
//! `cargo test` alone finds a record made stale by a change of the template or of the
//! schema of the answer (the key of a request holds both). The test never writes into
//! `tests/`: `cargo xtask brief-golden --hand` records anew, `--update` rewrites.

use xtask::brief::{facts_only, fallback, golden, pretty, BRIEFS, FALLBACK};

#[test]
fn briefs_read_from_their_records_give_their_files() {
    let root = xtask::workspace_root();
    for name in BRIEFS {
        let g = golden(&root, name).unwrap_or_else(|e| panic!("{e}"));
        let file = root.join(format!("tests/briefs/{name}.brief.json"));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text == pretty(&g),
            "{name} differs from {}: cargo xtask brief-golden {name}",
            file.display()
        );
        if FALLBACK.contains(&name) {
            let f = fallback(&root, name).unwrap();
            assert_eq!(facts_only(&f), facts_only(&g), "{name}: the fallback");
        }
    }
}

/// The measure of `llm-eval` takes the facts, not the ids a reader gave the rooms nor the
/// room a link is written on (PR 3.12): the hand answer of b10 and the owner's model read
/// "three bedrooms, one of them a nursery" with the nursery first and last.
#[test]
fn the_measure_takes_facts_not_ids() {
    use serde_json::json;
    let room = |id: &str, name: &str, adjacent: serde_json::Value| {
        json!({"id": id, "kind": "bedroom", "name": name, "adjacent": adjacent,
               "area_m2": {"source": {"kind": "default"}, "value": {"target": 14}}})
    };
    let link =
        |to: &str| json!([{"to": to, "rel": "must", "source": {"kind": "user", "quote": "x"}}]);
    let one = json!({"site": {}, "brief": {"program": [
        room("spc-1", "Bedroom", link("spc-2")),
        room("spc-2", "Nursery", json!([]))]}});
    let two = json!({"site": {}, "brief": {"program": [
        room("spc-1", "Nursery", link("spc-2")),
        room("spc-2", "Bedroom", json!([]))]}});
    assert_eq!(facts_only(&one), facts_only(&two));
    let three = json!({"site": {}, "brief": {"program": [
        room("spc-1", "Nursery", json!([])),
        room("spc-2", "Bedroom", json!([]))]}});
    assert_ne!(facts_only(&one), facts_only(&three));
    assert_eq!(
        xtask::brief::agreement(&facts_only(&one), &facts_only(&two)),
        1.0
    );
}
