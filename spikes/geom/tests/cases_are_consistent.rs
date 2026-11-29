// SPDX-License-Identifier: AGPL-3.0-or-later
//! Простая сверка: каждый случай cases.json имеет ожидаемые поля.
#[test]
fn cases_have_expected() {
    let raw = std::fs::read_to_string("cases.json").expect("нет cases.json");
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert!(cases.len() >= 20, "нужно не менее 20 случаев");
    for c in cases {
        assert!(c["id"].is_string());
        assert!(c["op"].is_string());
        assert!(c["poly"].is_array());
        assert!(c["expected"].is_object(), "нет expected у {}", c["id"]);
    }
}
