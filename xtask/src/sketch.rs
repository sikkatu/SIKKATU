// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plans from the sketches (PR 3.7): `cargo xtask sketch-golden [pNN] [--update]`.
//!
//! For each of `tests/sketch/p01.dxf`…`p03.dxf`: a new project (the clock and the uuid
//! of the briefs of reference), the sketch copied to `inputs/sketch.dxf` and read
//! (`sketch.read`), the summary confirmed, `plan.from_sketch` with the tolerance of
//! `data/sketch_plan.json`; `runs/plan-<hash>/candidates.json` is compared with
//! `tests/sketch/pNN.plan.json` byte for byte (`--update` writes it anew; not in CI);
//! no side moves beyond the tolerance, the largest shift is in `changes`, and the plan
//! applied by `plan.apply` passes the check `plan` without an `error` ([`holds`]).
//! `p04` must be refused with `sketch-shift-over` and `p05` with `stair-geometry`, each
//! with its ways out.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_ops::dispatch;

use crate::brief::{env, TempDir};

/// The sketches with a plan of reference.
pub const PLANS: [&str; 3] = ["p01", "p02", "p03"];

/// The sketches refused, with the reason of the refusal and the code of its finding.
pub const REFUSED: [(&str, &str, &str); 2] = [
    ("p04", "sketch-shift-over", "sketch-shift-over"),
    ("p05", "stair-geometry", "stair-geometry"),
];

fn call(op: &str, args: Value, project: &Path) -> sikkatu_ops::Call {
    let mut c = sikkatu_ops::Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c
}

fn must(r: sikkatu_ops::Reply, what: &str) -> Result<Value, String> {
    match (r.ok, r.result.clone()) {
        (true, Some(v)) => Ok(v),
        _ => Err(format!("{what}: {}", r.to_json())),
    }
}

/// The project of the sketch `name` under `dir`, read and confirmed; the reply of
/// `plan.from_sketch`.
pub fn plan_of(dir: &Path, name: &str) -> Result<(std::path::PathBuf, sikkatu_ops::Reply), String> {
    let root = crate::workspace_root();
    let p = dir.join(name);
    let e = env();
    must(
        dispatch(&call("project.new", json!({"title": name}), &p), &e),
        &format!("{name}: project.new"),
    )?;
    let inputs = p.join("inputs");
    fs::create_dir_all(&inputs).map_err(|e| e.to_string())?;
    fs::copy(
        root.join(format!("tests/sketch/{name}.dxf")),
        inputs.join("sketch.dxf"),
    )
    .map_err(|e| format!("{name}.dxf: {e}"))?;
    must(
        dispatch(
            &call("sketch.read", json!({"file": "inputs/sketch.dxf"}), &p),
            &e,
        ),
        &format!("{name}: sketch.read"),
    )?;
    let s = must(
        dispatch(&call("brief.summary", json!({}), &p), &e),
        &format!("{name}: brief.summary"),
    )?;
    let hash = s["summary_hash"].as_str().unwrap_or_default().to_string();
    must(
        dispatch(
            &call(
                "brief.confirm",
                json!({"summary_hash": hash, "owner_reply": "yes"}),
                &p,
            ),
            &e,
        ),
        &format!("{name}: brief.confirm"),
    )?;
    let r = dispatch(&call("plan.from_sketch", json!({}), &p), &e);
    Ok((p, r))
}

/// The bytes of `candidates.json` of the sketch `name`.
pub fn plan_bytes(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let (p, r) = plan_of(dir, name)?;
    let v = must(r, &format!("{name}: plan.from_sketch"))?;
    let run = v["run"].as_str().unwrap_or_default();
    fs::read(p.join(format!("runs/{run}/candidates.json"))).map_err(|e| format!("{name}: {e}"))
}

/// What every plan of a sketch must hold, on the reply `v` of `plan.from_sketch` in the
/// project `p`: no side moved beyond the tolerance and every nonzero shift listed (the
/// largest shift of the reply is one of `changes`); `plan.apply` of `c1` goes through
/// and the check `plan` (`verify.all` with the scope `plan`) finds no `error`. The words
/// of the line of the report.
pub fn holds(p: &Path, v: &Value) -> Result<String, String> {
    let tol = v["tolerance_mm"].as_i64().unwrap_or(0);
    let max = v["max_shift_mm"].as_i64().unwrap_or(0);
    let changes = v["candidates"][0]["changes"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let shifts: Vec<i64> = changes
        .iter()
        .filter_map(|c| c["shift_mm"].as_i64())
        .map(i64::abs)
        .collect();
    if max > tol || shifts.iter().any(|&s| s > tol) {
        return Err(format!(
            "a shift of {max} mm beyond the tolerance of {tol} mm"
        ));
    }
    if max > 0 && !shifts.contains(&max) {
        return Err(format!("the largest shift of {max} mm is not in changes"));
    }
    let run = v["run"].as_str().unwrap_or_default();
    let e = env();
    must(
        dispatch(
            &call("plan.apply", json!({"run": run, "candidate": "c1"}), p),
            &e,
        ),
        "plan.apply",
    )?;
    let r = dispatch(&call("verify.all", json!({"scope": "plan"}), p), &e);
    let errors: Vec<String> = r
        .issues
        .iter()
        .flatten()
        .filter(|i| i.severity == sikkatu_model::Severity::Error)
        .map(|i| format!("{} {}", i.code.as_str(), i.message))
        .collect();
    if !errors.is_empty() || r.result.is_none() {
        return Err(format!("verify plan: {}", errors.join("; ")));
    }
    Ok(format!("largest shift {max} mm, verify plan: no error"))
}

/// `cargo xtask sketch-golden [pNN] [--update]`.
pub fn golden(args: &[String]) -> i32 {
    let update = args.iter().any(|a| a == "--update");
    let asked: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let known = |n: &str| PLANS.contains(&n) || REFUSED.iter().any(|r| r.0 == n);
    if let Some(bad) = asked.iter().find(|a| !known(a)) {
        eprintln!("sketch-golden: no sketch {bad}: p01-p05");
        return 2;
    }
    let wanted = |n: &str| asked.is_empty() || asked.iter().any(|a| a.as_str() == n);
    let dir = crate::workspace_root().join("tests/sketch");
    let tmp = match TempDir::new("sketch") {
        Ok(t) => t,
        Err(e) => {
            eprintln!("sketch-golden: {e}");
            return 1;
        }
    };
    let mut failed = 0;
    for name in PLANS.iter().copied().filter(|n| wanted(n)) {
        let made = plan_of(tmp.path(), name).and_then(|(p, r)| {
            let v = must(r, &format!("{name}: plan.from_sketch"))?;
            let run = v["run"].as_str().unwrap_or_default();
            let bytes = fs::read(p.join(format!("runs/{run}/candidates.json")))
                .map_err(|e| format!("{name}: {e}"))?;
            let held = holds(&p, &v).map_err(|e| format!("{name}: {e}"))?;
            Ok((bytes, held))
        });
        let (bytes, held) = match made {
            Ok(b) => b,
            Err(e) => {
                eprintln!("sketch-golden: {e}");
                failed += 1;
                continue;
            }
        };
        let sha = sikkatu_model::sha256_hex(&bytes);
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let changes = v["candidates"][0]["changes"].as_array().map_or(0, Vec::len);
        let path = dir.join(format!("{name}.plan.json"));
        if update {
            match fs::write(&path, &bytes) {
                Ok(()) => println!(
                    "sketch-golden: wrote tests/sketch/{name}.plan.json, {changes} changes, {held}, sha256 {}",
                    sha.as_str()
                ),
                Err(e) => {
                    eprintln!("sketch-golden: {}: {e}", path.display());
                    failed += 1;
                }
            }
            continue;
        }
        match fs::read(&path) {
            Ok(want) if want == bytes => println!(
                "sketch-golden: {name} matches, {changes} changes, {held}, sha256 {}",
                sha.as_str()
            ),
            Ok(want) => {
                let line = String::from_utf8_lossy(&want)
                    .lines()
                    .zip(String::from_utf8_lossy(&bytes).lines())
                    .position(|(a, b)| a != b)
                    .map_or(0, |n| n + 1);
                eprintln!(
                    "sketch-golden: {name} differs from tests/sketch/{name}.plan.json from line {line} (sha256 {} here, {} there)",
                    sha.as_str(),
                    sikkatu_model::sha256_hex(&want).as_str()
                );
                failed += 1;
            }
            Err(e) => {
                eprintln!("sketch-golden: {}: {e}", path.display());
                failed += 1;
            }
        }
    }
    for (name, reason, code) in REFUSED.iter().copied().filter(|r| wanted(r.0)) {
        let r = match plan_of(tmp.path(), name) {
            Ok((_, r)) => r,
            Err(e) => {
                eprintln!("sketch-golden: {e}");
                failed += 1;
                continue;
            }
        };
        let got = r.error.as_ref().and_then(|e| {
            e.data
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
        let issue = r.error.as_ref().and_then(|e| e.issues.first().cloned());
        match (got.as_deref(), issue) {
            (Some(g), Some(i))
                if g == reason
                    && i.code.as_str() == code
                    && !i.ids.is_empty()
                    && !i.hint.is_empty() =>
            {
                println!(
                    "sketch-golden: {name} refused with {reason}: {} Ways out: {}.",
                    i.message, i.hint
                );
            }
            _ => {
                eprintln!(
                    "sketch-golden: {name} must be refused with {reason}: {}",
                    r.to_json()
                );
                failed += 1;
            }
        }
    }
    i32::from(failed > 0)
}
