// SPDX-License-Identifier: AGPL-3.0-or-later
//! The plans of the briefs (PR 3.5): `cargo xtask plan-golden` and
//! `cargo xtask plan-sheet`.
//!
//! * `plan-golden [bNN] [--update]`: for b01-b06, b08, b09, b11, b12, b32 and b33 (an L on a
//!   plot that is one, a gable over two storeys, a hip roof, one with two slopes and two houses
//!   of a U with terraces on the roofs of its wings, PR 5.7), reads the brief in a new project with `--llm replay:tests/briefs/bNN.replay.json` and the drawing
//!   that came with it, `tests/briefs/bNN.dxf`; an incomplete brief (b04-b06) then gets
//!   the reply of the client to its questions, `tests/plans/bNN.answer.txt`, read with
//!   `--llm off`. The summary is confirmed, `plan.generate {seed: 1}` runs, and
//!   `runs/plan-<hash>/candidates.json` is compared with `tests/plans/bNN.seed1.json`
//!   byte for byte. `--update` writes the files anew (not in CI).
//! * `plan-sheet bNN | --sketch pNN | --candidates FILE [--out FILE]`: the variants of
//!   the brief `bNN` (made as above), the plan of the sketch `pNN` (made as
//!   `sketch-golden` makes it, the sketch drawn over each storey in red dashes and the
//!   list of changes under the column) or of a `candidates.json` as the sheet of
//!   `sikkatu_docs::sheet`, the one `plan.generate` writes as `variants.dxf` (PR 3.12).
//!   By default the file goes to `target/plan-sheet/<name>.dxf`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_ops::dispatch;

use crate::brief::{read_brief, replies, TempDir};

/// The briefs with a plan of reference.
pub const PLANS: [&str; 12] = [
    "b01", "b02", "b03", "b04", "b05", "b06", "b08", "b09", "b11", "b12", "b32", "b33",
];

/// The seed of the plans of reference.
pub const SEED: u64 = 1;

fn call(op: &str, args: Value, project: &Path, llm: Option<&str>) -> sikkatu_ops::Call {
    let mut c = sikkatu_ops::Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = llm.map(str::to_string);
    c
}

fn must(r: sikkatu_ops::Reply, what: &str) -> Result<Value, String> {
    match (r.ok, r.result.clone()) {
        (true, Some(v)) => Ok(v),
        _ => Err(format!("{what}: {}", r.to_json())),
    }
}

/// The bytes of `candidates.json` of the brief `name`: read in a new project under
/// `dir`, answered, confirmed and planned with seed 1.
pub fn plan_bytes(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let root = crate::workspace_root();
    let briefs = root.join("tests/briefs");
    let text = fs::read_to_string(briefs.join(format!("{name}.txt")))
        .map_err(|e| format!("{name}.txt: {e}"))?;
    let replay = briefs.join(format!("{name}.replay.json"));
    read_brief(dir, name, &text, &format!("replay:{}", replay.display()))?;
    let p = dir.join(name);
    let e = crate::brief::env();
    let drawing = briefs.join(format!("{name}.dxf"));
    if drawing.exists() {
        let inputs = p.join("inputs");
        fs::create_dir_all(&inputs)
            .and_then(|()| fs::copy(&drawing, inputs.join("sketch.dxf")))
            .map_err(|e| format!("{name}.dxf: {e}"))?;
        let c = call(
            "sketch.read",
            json!({"file": "inputs/sketch.dxf"}),
            &p,
            Some("off"),
        );
        must(dispatch(&c, &e), &format!("{name}: sketch.read"))?;
    }
    let answer = root.join(format!("tests/plans/{name}.answer.txt"));
    if answer.exists() {
        let text = fs::read_to_string(&answer).map_err(|e| format!("{name}: {e}"))?;
        for reply in replies(&text) {
            let c = call("brief.parse", json!({"text": reply}), &p, Some("off"));
            must(
                dispatch(&c, &e),
                &format!("{name}: brief.parse of the answer"),
            )?;
        }
    }
    let s = must(
        dispatch(&call("brief.summary", json!({}), &p, None), &e),
        &format!("{name}: brief.summary"),
    )?;
    let hash = s["summary_hash"].as_str().unwrap_or_default().to_string();
    let confirm = json!({"summary_hash": hash, "owner_reply": "yes"});
    must(
        dispatch(&call("brief.confirm", confirm, &p, None), &e),
        &format!("{name}: brief.confirm"),
    )?;
    let r = must(
        dispatch(
            &call("plan.generate", json!({"seed": SEED}), &p, Some("off")),
            &e,
        ),
        &format!("{name}: plan.generate"),
    )?;
    let run = r["run"].as_str().unwrap_or_default();
    fs::read(p.join(format!("runs/{run}/candidates.json"))).map_err(|e| format!("{name}: {e}"))
}

fn names(args: &[String]) -> Result<Vec<&'static str>, String> {
    let asked: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    if asked.is_empty() {
        return Ok(PLANS.to_vec());
    }
    asked
        .iter()
        .map(|a| {
            PLANS
                .iter()
                .copied()
                .find(|b| b == a)
                .ok_or_else(|| format!("no plan of reference for {a}: {}", PLANS.join(", ")))
        })
        .collect()
}

/// `cargo xtask plan-golden [bNN] [--update]`.
pub fn golden(args: &[String]) -> i32 {
    let update = args.iter().any(|a| a == "--update");
    let list = match names(args) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("plan-golden: {e}");
            return 2;
        }
    };
    let dir = crate::workspace_root().join("tests/plans");
    let mut failed = 0;
    for name in list {
        let tmp = match TempDir::new("plan") {
            Ok(t) => t,
            Err(e) => {
                eprintln!("plan-golden: {e}");
                return 1;
            }
        };
        let bytes = match plan_bytes(tmp.path(), name) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("plan-golden: {e}");
                failed += 1;
                continue;
            }
        };
        let sha = sikkatu_model::sha256_hex(&bytes);
        let count = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v["candidates"].as_array().map(Vec::len))
            .unwrap_or(0);
        let path = dir.join(format!("{name}.seed1.json"));
        if update {
            let wrote = fs::create_dir_all(&dir).and_then(|_| fs::write(&path, &bytes));
            match wrote {
                Ok(()) => println!(
                    "plan-golden: wrote tests/plans/{name}.seed1.json, {count} variants, sha256 {}",
                    sha.as_str()
                ),
                Err(e) => {
                    eprintln!("plan-golden: {}: {e}", path.display());
                    failed += 1;
                }
            }
            continue;
        }
        match fs::read(&path) {
            Ok(want) if want == bytes => println!(
                "plan-golden: {name} matches, {count} variants, sha256 {}",
                sha.as_str()
            ),
            Ok(want) => {
                let line = String::from_utf8_lossy(&want)
                    .lines()
                    .zip(String::from_utf8_lossy(&bytes).lines())
                    .position(|(a, b)| a != b)
                    .map_or(0, |n| n + 1);
                eprintln!(
                    "plan-golden: {name} differs from tests/plans/{name}.seed1.json from line {line} (sha256 {} here, {} there)",
                    sha.as_str(),
                    sikkatu_model::sha256_hex(&want).as_str()
                );
                failed += 1;
            }
            Err(e) => {
                eprintln!("plan-golden: {}: {e}", path.display());
                failed += 1;
            }
        }
    }
    i32::from(failed > 0)
}

/// `cargo xtask plan-sheet bNN | --candidates FILE [--out FILE]`.
pub fn sheet(args: &[String]) -> i32 {
    let mut out: Option<PathBuf> = None;
    let mut file: Option<PathBuf> = None;
    let mut name: Option<String> = None;
    let mut sketch: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "--candidates" if i + 1 < args.len() => {
                let v = PathBuf::from(&args[i + 1]);
                if args[i] == "--out" {
                    out = Some(v);
                } else {
                    file = Some(v);
                }
                i += 1;
            }
            "--sketch" if i + 1 < args.len() => {
                sketch = Some(args[i + 1].clone());
                i += 1;
            }
            a if !a.starts_with("--") && name.is_none() => name = Some(a.to_string()),
            a => {
                eprintln!("plan-sheet: unexpected {a:?}");
                eprintln!(
                    "usage: cargo xtask plan-sheet bNN | --sketch pNN | --candidates FILE [--out FILE]"
                );
                return 2;
            }
        }
        i += 1;
    }
    let mut drawn: Option<sikkatu_docs::sheet::Overlay> = None;
    let (label, bytes) = match (&name, &file, &sketch) {
        (None, None, Some(n)) => {
            let tmp = match TempDir::new("sheet") {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            };
            let path = crate::workspace_root().join(format!("tests/sketch/{n}.dxf"));
            match fs::read(&path)
                .map_err(|e| format!("{}: {e}", path.display()))
                .and_then(|b| sikkatu_brief::sketch::read(&b).map_err(|e| e.0))
            {
                Ok(s) => drawn = Some(sikkatu_ops::plan::overlay(&s)),
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            }
            match crate::sketch::plan_bytes(tmp.path(), n) {
                Ok(b) => (n.clone(), b),
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            }
        }
        (Some(n), None, None) => {
            let tmp = match TempDir::new("sheet") {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            };
            match plan_bytes(tmp.path(), n) {
                Ok(b) => (n.clone(), b),
                Err(e) => {
                    eprintln!("plan-sheet: {e}");
                    return 1;
                }
            }
        }
        (None, Some(f), None) => match fs::read(f) {
            Ok(b) => ("candidates".to_string(), b),
            Err(e) => {
                eprintln!("plan-sheet: {}: {e}", f.display());
                return 1;
            }
        },
        _ => {
            eprintln!(
                "usage: cargo xtask plan-sheet bNN | --sketch pNN | --candidates FILE [--out FILE]"
            );
            return 2;
        }
    };
    let run: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("plan-sheet: {e}");
            return 1;
        }
    };
    let bytes = match sikkatu_docs::sheet::dxf(&run, &label, drawn.as_ref()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("plan-sheet: {e}");
            return 1;
        }
    };
    let path = out.unwrap_or_else(|| {
        crate::workspace_root()
            .join("target/plan-sheet")
            .join(format!("{label}.dxf"))
    });
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::write(&path, bytes) {
        Ok(()) => {
            let n = run["candidates"].as_array().map_or(0, Vec::len);
            if drawn.is_some() {
                let changes = run["candidates"][0]["changes"]
                    .as_array()
                    .map_or(0, Vec::len);
                println!(
                    "plan-sheet: wrote {} (the plan over its sketch, {changes} changes)",
                    path.display()
                );
            } else {
                println!("plan-sheet: wrote {} ({n} variants)", path.display());
            }
            0
        }
        Err(e) => {
            eprintln!("plan-sheet: {}: {e}", path.display());
            1
        }
    }
}
