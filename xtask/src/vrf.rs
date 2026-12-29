// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask mep-check --only vrf` (PR 8.5): the air conditioners of the houses `vs01` to `vs04`
//! of `tests/mep/vrf/`, chosen by the loads given there and the packs of `tests/vendor/midea/`,
//! against the same choice another program has made by itself (`SOURCE.md`).
//!
//! `vs01` is the example the maker of V6R works out in its own papers. The models, the indexes, how
//! the rooms are shared out between systems, the boxes and their outlets are the same; every power
//! and every ratio is within one per cent. The file of the choice is `vrf-candidates.json` byte for
//! byte, on every machine and at the second time.
//!
//! The first candidate of `vs01` is written into its house as well (`chosen.project.json`): the
//! checks of the machines are tried on it.
//!
//! `--update` writes `vrf-candidates.json` and that house anew (not in CI); nothing here writes
//! `expected.json`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_mep::vrf::select::{select, By, CANDIDATES};
use sikkatu_mep::vrf::write::write;
use sikkatu_model::cooling::CoolingLoads;
use sikkatu_model::vrf::{Candidate, Split, VrfChoice, VRF_CANDIDATES};
use sikkatu_model::{from_json_str, to_canonical, Project};
use sikkatu_vendor::pack::Pack;

/// The houses of `tests/mep/vrf/`.
pub const HOUSES: [&str; 4] = ["vs01", "vs02", "vs03", "vs04"];
/// The one that is kept with its machines, and the file of it.
const KEPT: (&str, &str) = ("vs01", "chosen.project.json");

/// How far a power or a ratio may be from the other program, of a hundred.
const PERCENT: f64 = 1.0;

/// `given.json`: what a choice is made by.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    /// The house, from the root of the repository; without it `project.json` beside this file.
    project: Option<String>,
    /// Of `tests/vendor/midea/`.
    packs: Vec<String>,
    loads: CoolingLoads,
    /// The way of the pipes where the example tells it, m: as if straight, and up.
    pipes: Option<[f64; 2]>,
    systems: Option<Split>,
}

fn dir(root: &Path) -> PathBuf {
    root.join("tests/mep/vrf")
}

fn text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The house of a set, and what is chosen for it.
pub fn choice_of(root: &Path, name: &str) -> Result<(Project, Vec<Pack>, VrfChoice), String> {
    let own = dir(root).join(name);
    let given = text(&own.join("given.json"))?;
    let given: Given = serde_json::from_str(&given).map_err(|e| format!("given.json: {e}"))?;
    let at = match &given.project {
        Some(p) => root.join(p),
        None => own.join("project.json"),
    };
    let p = from_json_str(&text(&at)?).map_err(|e| format!("{}: {e:?}", at.display()))?;
    let pack = |n: &String| {
        let at = root.join(format!("tests/vendor/midea/{n}.pack.json"));
        Pack::read(&text(&at)?).map_err(|e| format!("{n}: {e:?}"))
    };
    let packs = given
        .packs
        .iter()
        .map(pack)
        .collect::<Result<Vec<_>, _>>()?;
    let by = By {
        loads: &given.loads,
        run: "mep-000000000000",
        preliminary: false,
        pressure_pa: 101_325.0,
        pipes: given.pipes,
        split: given.systems,
        variants: CANDIDATES,
    };
    let choice = select(&p, &packs, &by).map_err(|e| format!("{e:?}"))?;
    Ok((p, packs, choice))
}

/// What of a candidate can be held against the other program: the rooms with their units, the
/// boxes with their outlets, the outdoor units.
fn plain(p: &Project, c: &Candidate) -> Value {
    let name = |id: &sikkatu_model::SpcId| {
        let s = p.arch.spaces.iter().find(|s| &s.id == id);
        s.map_or_else(|| id.to_string(), |s| s.name.clone())
    };
    let system = |s: &sikkatu_model::vrf::VrfSystem| {
        let o = &s.outdoor;
        let of = o.chosen.of_system.as_ref();
        let mut units: Vec<Value> = Vec::new();
        for u in &s.units {
            let room = name(&u.room);
            match units.iter_mut().find(|v| v["room"] == room.as_str()) {
                Some(v) => v["n"] = json!(v["n"].as_u64().unwrap_or(0) + 1),
                None => units.push(json!({
                    "room": room,
                    "model": u.model,
                    "n": 1,
                    "index": u.chosen.index,
                    "gives_w": u.chosen.gives_w,
                    "gives_sensible_w": u.chosen.gives_sensible_w,
                })),
            }
        }
        let boxes = s.boxes.iter().enumerate().map(|(i, b)| {
            let mine = s.units.iter().filter_map(|u| {
                let [n, port] = u.on_box?;
                (n as usize == i + 1).then(|| (port, name(&u.room)))
            });
            let mut mine: Vec<(u32, String)> = mine.collect();
            mine.sort();
            let level = p.levels.iter().position(|l| l.id == b.level);
            json!({"model": b.model, "storey": level.map(|l| l + 1), "outlets": mine})
        });
        json!({
            "outdoor": o.modules,
            "index": o.chosen.index,
            "ratio_pct": of.map(|x| x.ratio_pct),
            "table_w": of.map(|x| x.table_w),
            "keeps": of.map(|x| x.keeps),
            "gives_w": o.chosen.gives_w,
            "need_w": s.load_w,
            "units": units,
            "boxes": boxes.collect::<Vec<Value>>(),
        })
    };
    json!({
        "look": c.look,
        "split": c.split,
        "systems": c.systems.iter().map(system).collect::<Vec<Value>>(),
    })
}

/// What `ours` has otherwise than `theirs`: a power, a ratio or a part of a hundred by more than
/// one per cent, anything else at all.
fn differ(at: &str, ours: &Value, theirs: &Value, out: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, v) in b {
                let own = a.get(k).unwrap_or(&Value::Null);
                differ(&format!("{at}/{k}"), own, v, out);
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!("{at}: {} of them and not {}", a.len(), b.len()));
            }
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                differ(&format!("{at}/{i}"), x, y, out);
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            let near = ["_w", "_pct", "keeps"].iter().any(|k| at.ends_with(k));
            let (a, b) = (
                a.as_f64().unwrap_or_default(),
                b.as_f64().unwrap_or_default(),
            );
            let may = if near {
                b.abs() * PERCENT / 100.0
            } else {
                1e-9
            };
            if (a - b).abs() > may {
                out.push(format!("{at}: {a} and not {b}"));
            }
        }
        (a, b) if a == b => {}
        (a, b) => out.push(format!("{at}: {a} and not {b}")),
    }
}

/// What of a choice is not as the other program has it.
pub fn vrf_differs(p: &Project, ours: &VrfChoice, theirs: &Value) -> Vec<String> {
    let all: Vec<Value> = ours.candidates.iter().map(|c| plain(p, c)).collect();
    let mut out = Vec::new();
    let wanted = theirs["candidates"].as_array().cloned().unwrap_or_default();
    if wanted.is_empty() {
        out.push("the other program has nothing".to_string());
    }
    for t in &wanted {
        let same = |c: &&Value| c["look"] == t["look"] && c["split"] == t["split"];
        let at = format!("{}/{}", t["look"], t["split"]);
        match all.iter().find(same) {
            Some(own) => differ(&at, own, t, &mut out),
            None => out.push(format!("{at}: no such candidate")),
        }
    }
    let rules = |v: &Value| -> Vec<Value> {
        let all = v.as_array().into_iter().flatten();
        let all = all.map(|r| json!([r["look"], r["split"], r["rule"]]));
        all.collect()
    };
    let refused = serde_json::to_value(&ours.refused).unwrap_or_default();
    if rules(&refused) != rules(&theirs["refused"]) {
        out.push(format!("refused: {refused} and not {}", theirs["refused"]));
    }
    out
}

/// One house: a line for it, or what is wrong.
fn one(root: &Path, name: &str, update: bool) -> Result<String, String> {
    let own = dir(root).join(name);
    let (p, _, choice) = choice_of(root, name)?;
    let file = to_canonical(&choice).map_err(|e| e.to_string())?;
    let again = choice_of(root, name)?.2;
    if to_canonical(&again).map_err(|e| e.to_string())? != file {
        return Err("the second time is another one".into());
    }
    let mut files = vec![(VRF_CANDIDATES, file)];
    if name == KEPT.0 {
        let mut chosen = p.clone();
        write(&mut chosen, &choice, &choice.candidates[0], 1, 1).map_err(|e| format!("{e:?}"))?;
        files.push((
            KEPT.1,
            chosen.to_canonical_json().map_err(|e| e.to_string())?,
        ));
    }
    for (golden, file) in files {
        let at = own.join(golden);
        if update {
            fs::write(&at, &file).map_err(|e| e.to_string())?;
        } else if text(&at)? != file {
            return Err(format!("differs from {name}/{golden}"));
        }
    }
    let theirs = text(&own.join("expected.json"))?;
    let theirs: Value = serde_json::from_str(&theirs).map_err(|e| e.to_string())?;
    let wrong = vrf_differs(&p, &choice, &theirs);
    if !wrong.is_empty() {
        return Err(wrong.join("; "));
    }
    let first = &choice.candidates[0].systems[0].outdoor;
    let of = first.chosen.of_system.as_ref();
    Ok(format!(
        "{} candidates; {} at {} %, {} W",
        choice.candidates.len(),
        first.modules.join(" + "),
        of.map_or(0.0, |x| x.ratio_pct.0),
        first.chosen.gives_w,
    ))
}

/// `vs01` to `vs04`: how many of them are wrong.
pub fn vrf(root: &Path, update: bool) -> usize {
    let mut failed = 0;
    for name in HOUSES {
        match one(root, name, update) {
            Ok(line) => println!("mep-check: vrf {name}: {line}"),
            Err(e) => {
                eprintln!("mep-check: vrf {name}: {e}");
                failed += 1;
            }
        }
    }
    failed
}
