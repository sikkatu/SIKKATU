// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every case in `cases.json` is computed by the probe code and compared
//! against the hand-computed answer.
use s_geom_probe::{compute, load_cases, matches_expected};

#[test]
fn at_least_20_cases() {
    assert!(load_cases().len() >= 20, "need at least 20 cases");
}

#[test]
fn every_case_matches_hand_answer() {
    let mut bad = Vec::new();
    for case in load_cases() {
        assert!(
            case.expected
                .as_object()
                .is_some_and(|o| o.keys().any(|k| k != "note")),
            "case {} has no numeric or boolean answer",
            case.id
        );
        let result = compute(&case);
        if !matches_expected(&result, &case.expected) {
            bad.push(format!(
                "{}: got {result}, expected {}",
                case.id, case.expected
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "mismatches against hand-computed answers:\n{}",
        bad.join("\n")
    );
}
