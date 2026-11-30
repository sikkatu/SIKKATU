// SPDX-License-Identifier: AGPL-3.0-or-later
//! Каждый случай `cases.json` считается кодом пробы и сверяется с ручным ответом.
use s_geom_probe::{compute, load_cases, matches_expected};

#[test]
fn at_least_20_cases() {
    assert!(load_cases().len() >= 20, "нужно не менее 20 случаев");
}

#[test]
fn every_case_matches_hand_answer() {
    let mut bad = Vec::new();
    for case in load_cases() {
        assert!(
            case.expected
                .as_object()
                .is_some_and(|o| o.keys().any(|k| k != "note")),
            "у случая {} нет числового или логического ответа",
            case.id
        );
        let result = compute(&case);
        if !matches_expected(&result, &case.expected) {
            bad.push(format!(
                "{}: получено {result}, ожидалось {}",
                case.id, case.expected
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "расхождения с ручными ответами:\n{}",
        bad.join("\n")
    );
}
