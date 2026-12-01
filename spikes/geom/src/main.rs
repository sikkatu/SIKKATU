// SPDX-License-Identifier: AGPL-3.0-or-later
// Проба S-GEOM (PR 0.2): печатает результаты случаев в stdout, времена — в out/geom.times.json.
use s_geom_probe::{compute, load_cases};
use serde_json::{json, Value};

fn main() {
    let cases = load_cases();
    let mut results: Vec<Value> = Vec::new();
    let mut times: Vec<Value> = Vec::new();
    for case in &cases {
        let t0 = std::time::Instant::now();
        let result = compute(case);
        times.push(json!({"id": case.id, "nanos": t0.elapsed().as_nanos() as u64}));
        results.push(json!({"id": case.id, "result": result}));
    }
    // stdout должен совпадать побайтно между x86_64 и aarch64 (времена вынесены отдельно).
    println!(
        "{}",
        serde_json::to_string(&json!({"crate": "i_overlay", "results": results})).unwrap()
    );
    std::fs::create_dir_all("out").ok();
    std::fs::write(
        "out/geom.times.json",
        serde_json::to_string(&json!(times)).unwrap(),
    )
    .unwrap();
}
