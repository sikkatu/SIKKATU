// SPDX-License-Identifier: AGPL-3.0-or-later
//! The reports of `tests/geology/pdf/` (PR 3.9): `cargo xtask geology-golden`.
//!
//! A report is `NAME.pdf`, made up for the tests (`make.js`). `geology.read` reads it in a
//! new project; what comes out (the result of the call: the pages, the draft of the
//! transfer, the discrepancies, the findings and the flags of the guard) is
//! `NAME.draft.json`, pretty JSON.
//!
//! * `geology-golden [NAME] [--update]` reads each report with
//!   `--llm replay:tests/geology/pdf/NAME.replay.json` and compares the result with
//!   `NAME.draft.json` byte for byte, then has `geology.import` take the draft with its
//!   boreholes placed. `--update` writes the files anew (not in CI).
//! * `geology-golden --hand [NAME]` records `NAME.replay.json` from `NAME.hand.json`, what a
//!   model would take from the report written down by hand (`tests/common/by_heart.rs` of
//!   `sikkatu-ops` says how), through a stand-in profile on this machine (`model` = `hand`),
//!   then writes `NAME.draft.json`. Not in CI.
//! * `geology-golden --lines NAME` prints the lines of each page as the reading sees them:
//!   what a hand answer quotes.
//! * `geology-golden --live --config FILE --profile P --pdf PATH [--compare REF]`: a report
//!   of the owner read by the live profile `P` of the `llm.json` `FILE` (the key stays
//!   where that file names it). The result goes to `target/geology-live/`; with
//!   `--compare` every value of the transfer `REF` (`tests/geology/th01/geology.json`)
//!   is looked up in the draft, and the mistakes the report is known to have (a pressure
//!   of 34.17 that its formula makes 34.13, a cohesion table under `BH-11`) are looked up
//!   in the discrepancies. The PDF stays where it is: nothing of it goes into the
//!   repository.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_ops::{dispatch, Reply};

use crate::brief::{call, env, measured, pretty, records_of, StandIn, TempDir};

#[path = "../../sikkatu-ops/tests/common/by_heart.rs"]
mod by_heart;
use by_heart::ByHeart;

/// The test reports.
pub const REPORTS: [&str; 13] = [
    "en", "ru", "zh", "th", "cpt", "scan", "us", "uk", "au", "de", "mx", "nl", "ru2",
];

fn dir(root: &Path) -> PathBuf {
    root.join("tests/geology/pdf")
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// A new project under `tmp` named `name` with the report at `inputs/geology/<name>.pdf`
/// and, when given, `inputs/local/llm.json`.
fn project(
    tmp: &Path,
    name: &str,
    pdf: &Path,
    llm_json: Option<&Value>,
) -> Result<PathBuf, String> {
    let p = tmp.join(name);
    let r = dispatch(
        &call("project.new", json!({"title": name}), &p, None),
        &env(),
    );
    if !r.ok {
        return Err(format!("{name}: project.new: {}", r.to_json()));
    }
    let inputs = p.join("inputs/geology");
    fs::create_dir_all(&inputs).map_err(|e| e.to_string())?;
    fs::copy(pdf, inputs.join(format!("{name}.pdf")))
        .map_err(|e| format!("{}: {e}", pdf.display()))?;
    if let Some(cfg) = llm_json {
        let local = p.join("inputs/local");
        fs::create_dir_all(&local).map_err(|e| e.to_string())?;
        fs::write(local.join("llm.json"), pretty(cfg)).map_err(|e| e.to_string())?;
    }
    Ok(p)
}

/// `geology.read` of the report in `p` with the model mode `llm`.
fn read_report(p: &Path, name: &str, llm: &str) -> Result<Reply, String> {
    let file = format!("inputs/geology/{name}.pdf");
    let r = dispatch(
        &call("geology.read", json!({"file": file}), p, Some(llm)),
        &env(),
    );
    if !r.ok {
        return Err(format!("{name}: geology.read: {}", r.to_json()));
    }
    Ok(r)
}

/// What `NAME.draft.json` holds: the result of the call. The draft it wrote is then
/// taken by `geology.import` as the user would take it, each borehole placed 10 m from
/// the last: a draft that the import refuses is an error here.
pub fn golden(root: &Path, name: &str) -> Result<Value, String> {
    let tmp = TempDir::new(name)?;
    let pdf = dir(root).join(format!("{name}.pdf"));
    let p = project(tmp.path(), name, &pdf, None)?;
    let replay = dir(root).join(format!("{name}.replay.json"));
    let r = read_report(&p, name, &format!("replay:{}", replay.display()))?;
    let result = r.result.unwrap_or(Value::Null);
    import_draft(&p, name)?;
    Ok(result)
}

/// `geology.import` of the draft `geology.read` left in `p`, its boreholes placed.
fn import_draft(p: &Path, name: &str) -> Result<(), String> {
    let path = p.join("inputs/geology.draft.json");
    let mut draft: Value =
        serde_json::from_str(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(boreholes) = draft["boreholes"].as_array_mut() {
        for (i, b) in boreholes.iter_mut().enumerate() {
            b["x_mm"] = json!(5_000 + 10_000 * i as i64);
            b["y_mm"] = json!(5_000);
        }
    }
    fs::write(&path, pretty(&draft)).map_err(|e| e.to_string())?;
    let r = dispatch(
        &call(
            "geology.import",
            json!({"file": "inputs/geology.draft.json"}),
            p,
            None,
        ),
        &env(),
    );
    if !r.ok {
        return Err(format!(
            "{name}: geology.import of the draft: {}",
            r.to_json()
        ));
    }
    Ok(())
}

/// Records `NAME.replay.json` from `NAME.hand.json`.
fn record_hand(root: &Path, name: &str) -> Result<(), String> {
    let hand_path = dir(root).join(format!("{name}.hand.json"));
    let hand: Value = serde_json::from_str(&read(&hand_path)?)
        .map_err(|e| format!("{}: {e}", hand_path.display()))?;
    let by_heart = ByHeart::knowing(&hand);
    let stand = StandIn::answering(move |asked| {
        let last = asked["messages"].as_array()?.last()?;
        let words = match &last["content"] {
            Value::Array(parts) => parts.iter().find_map(|p| p["text"].as_str()),
            one => one.as_str(),
        };
        Some(by_heart.says(words?))
    })?;
    let tmp = TempDir::new(name)?;
    let cfg = json!({"mode": "live", "profile": "hand", "profiles": {"hand": {
        "format": "openai-compatible",
        "url": format!("http://127.0.0.1:{}", stand.port),
        "model": "hand",
        "images": true,
    }}});
    let pdf = dir(root).join(format!("{name}.pdf"));
    let p = project(tmp.path(), name, &pdf, Some(&cfg))?;
    let r = read_report(&p, name, "live")?;
    let asked = r.result.as_ref().and_then(|v| v["requests"].as_u64());
    if asked != Some(stand.served() as u64) {
        return Err(format!(
            "{name}: {asked:?} requests and {} answers: one was repaired",
            stand.served()
        ));
    }
    let out = dir(root).join(format!("{name}.replay.json"));
    fs::write(&out, records_of(&p)?).map_err(|e| e.to_string())?;
    println!("geology-golden: recorded tests/geology/pdf/{name}.replay.json from {name}.hand.json");
    Ok(())
}

/// The lines of each page of `NAME.pdf` as the reading sees them.
fn lines(root: &Path, name: &str) -> Result<(), String> {
    let path = dir(root).join(format!("{name}.pdf"));
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let doc = sikkatu_brief::pdf::open(&bytes).map_err(|e| e.0)?;
    let pages = doc.pages().map_err(|e| e.0)?;
    let (shown, _) = sikkatu_brief::geology_read::shown_pages(&pages);
    for p in shown {
        println!(
            "--- page {}{}",
            p.number,
            if p.lines.is_empty() {
                " (no text: a scan)"
            } else {
                ""
            }
        );
        for l in p.shown {
            println!("{l}");
        }
    }
    Ok(())
}

/// A short summary of a result for the terminal.
fn summary(v: &Value) -> String {
    let d = &v["draft"];
    let n = |p: &str| d[p].as_array().map_or(0, Vec::len);
    let samples: usize = d["boreholes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| b["samples"].as_array().map_or(0, Vec::len))
        .sum();
    format!(
        "{} pages, {} requests, {} boreholes, {} samples, {} layers, {} piles, {} discrepancies",
        v["pages"],
        v["requests"],
        n("boreholes"),
        samples,
        n("layers"),
        n("piles") + n("pile_params"),
        v["discrepancies"].as_array().map_or(0, Vec::len)
    )
}

pub fn run(args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("--live") {
        return live(&args[1..]);
    }
    let (mut update, mut hand, mut show, mut only) = (false, false, false, None);
    for a in args {
        match a.as_str() {
            "--update" => update = true,
            "--hand" => hand = true,
            "--lines" => show = true,
            r if REPORTS.contains(&r) => only = Some(r.to_string()),
            _ => {
                eprintln!(
                    "usage: cargo xtask geology-golden [NAME] [--update] [--hand] [--lines NAME]"
                );
                eprintln!("       cargo xtask geology-golden --live --config FILE --profile P --pdf PATH [--compare REF]");
                return 2;
            }
        }
    }
    let root = crate::workspace_root();
    if show {
        let Some(name) = only else {
            eprintln!("geology-golden: --lines needs a report");
            return 2;
        };
        return match lines(&root, &name) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("geology-golden: {e}");
                1
            }
        };
    }
    if (update || hand) && std::env::var_os("CI").is_some() {
        eprintln!("geology-golden: --update and --hand do not run in CI");
        return 2;
    }
    let mut failed = 0;
    for name in REPORTS
        .iter()
        .filter(|r| only.as_deref().is_none_or(|o| o == **r))
    {
        if hand {
            if let Err(e) = record_hand(&root, name) {
                eprintln!("geology-golden: {e}");
                failed += 1;
                continue;
            }
        }
        let g = match golden(&root, name) {
            Ok(g) => g,
            Err(e) => {
                eprintln!("geology-golden: {e}");
                failed += 1;
                continue;
            }
        };
        let file = dir(&root).join(format!("{name}.draft.json"));
        let text = pretty(&g);
        if update || hand {
            if let Err(e) = fs::write(&file, &text) {
                eprintln!("geology-golden: {}: {e}", file.display());
                failed += 1;
                continue;
            }
            println!(
                "geology-golden: wrote tests/geology/pdf/{name}.draft.json ({})",
                summary(&g)
            );
        } else if fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            eprintln!("geology-golden: {name} differs from tests/geology/pdf/{name}.draft.json");
            failed += 1;
        } else {
            println!("geology-golden: {name} matches ({})", summary(&g));
        }
    }
    if failed > 0 {
        return 1;
    }
    0
}

// ---------------------------------------------------------------- a report of the owner

/// The leaves of a JSON value with their paths.
fn leaves(v: &Value, path: String, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                leaves(x, format!("{path}/{k}"), out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                leaves(x, format!("{path}/{i}"), out);
            }
        }
        other => out.push((path, other.clone())),
    }
}

/// Whether two values of a transfer are the same: numbers within a millionth, texts
/// without regard to spaces.
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-6 * x.abs().max(1.0),
        _ => match (a.as_str(), b.as_str()) {
            (Some(x), Some(y)) => x.split_whitespace().eq(y.split_whitespace()),
            _ => a == b,
        },
    }
}

/// Every value of the reference transfer looked up in the draft: the boreholes and
/// their samples, the layers, the soundings, the pile tables and parameters, the
/// pressures and the recommendations (quotes and origins are left: they only say how
/// the transfer was made).
pub fn compare(draft: &Value, reference: &Value) -> (usize, Vec<String>) {
    let mut total = 0;
    let mut differ = Vec::new();
    for part in [
        "boreholes",
        "layers",
        "cpt",
        "piles",
        "pile_params",
        "shallow",
        "recommendations",
    ] {
        if reference[part].is_null() {
            continue;
        }
        let mut want = Vec::new();
        leaves(&reference[part], format!("/{part}"), &mut want);
        for (path, v) in want {
            // Places are made by geology.import; a quote is how the transfer was made.
            if path.ends_with("/quote") || path.contains("/origin") {
                continue;
            }
            total += 1;
            match draft.pointer(&path) {
                Some(got) if same(got, &v) => {}
                Some(got) => differ.push(format!("{path}: {got} instead of {v}")),
                None => differ.push(format!("{path}: missing, {v} in the reference")),
            }
        }
    }
    (total, differ)
}

fn live(args: &[String]) -> i32 {
    let mut opts = std::collections::BTreeMap::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match (a.as_str(), it.next()) {
            (k @ ("--config" | "--profile" | "--pdf" | "--compare"), Some(v)) => {
                opts.insert(k.to_string(), v.clone());
            }
            _ => {
                eprintln!("usage: cargo xtask geology-golden --live --config FILE --profile P --pdf PATH [--compare REF]");
                return 2;
            }
        }
    }
    let (Some(config), Some(profile), Some(pdf)) = (
        opts.get("--config"),
        opts.get("--profile"),
        opts.get("--pdf"),
    ) else {
        eprintln!("geology-golden: --live needs --config, --profile and --pdf");
        return 2;
    };
    let run = || -> Result<i32, String> {
        let cfg = measured(config, profile)?;
        let root = crate::workspace_root();
        let out = root.join("target/geology-live");
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(out.join("report"));
        let p = project(&out, "report", Path::new(pdf), Some(&cfg))?;
        let r = read_report(&p, "report", "live")?;
        let mut v = r.result.unwrap_or(Value::Null);
        // A long draft stays in its file.
        if v["draft"].is_null() {
            let text = read(&p.join("inputs/geology.draft.json"))?;
            v["draft"] = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        }
        fs::write(out.join("result.json"), pretty(&v)).map_err(|e| e.to_string())?;
        println!(
            "geology-golden: {} -> target/geology-live/result.json ({})",
            pdf,
            summary(&v)
        );
        let Some(reference) = opts.get("--compare") else {
            return Ok(0);
        };
        let want: Value =
            serde_json::from_str(&read(&root.join(reference))?).map_err(|e| e.to_string())?;
        let (total, differ) = compare(&v["draft"], &want);
        for d in differ.iter().take(60) {
            println!("  {d}");
        }
        println!(
            "geology-golden: {} of {total} values of {reference} are in the draft",
            total - differ.len()
        );
        let texts: Vec<&str> = v["discrepancies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d["text"].as_str())
            .collect();
        let found = |needles: &[&str]| texts.iter().any(|t| needles.iter().all(|n| t.contains(n)));
        let pressure = found(&["34.17", "34.13"]) || found(&["34,17", "34,13"]);
        let bh11 = found(&["BH-11"]);
        println!("geology-golden: 34.17 against 34.13 found: {pressure}; BH-11 found: {bh11}");
        Ok(if differ.is_empty() && pressure && bh11 {
            0
        } else {
            1
        })
    };
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("geology-golden: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_is_compared_value_by_value() {
        let reference = json!({"boreholes": [{"id": "bh-1", "end_mm": 6000, "samples": [
            {"from_mm": 1000, "n": 50, "src": {"page": 52, "quote": "1.00 - 1.45 CL"}}]}],
            "piles": [], "shallow": [], "recommendations": [{"text": "Use  piles.", "page": 39}]});
        let mut draft = reference.clone();
        draft["boreholes"][0]["samples"][0]["src"]["quote"] = json!("other words");
        draft["recommendations"][0]["text"] = json!("Use piles.");
        assert_eq!(compare(&draft, &reference), (7, vec![]));
        draft["boreholes"][0]["end_mm"] = json!(6500);
        let (total, differ) = compare(&draft, &reference);
        assert_eq!(total, 7);
        assert_eq!(differ, ["/boreholes/0/end_mm: 6500 instead of 6000"]);
    }
}
