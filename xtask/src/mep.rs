// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the building services are designed by, held against numbers found another way:
//! `cargo xtask mep-check [--only loads|vrf]` (PR 8.4; the rows after it add their kinds).
//!
//! * `loads`: the houses `ld01` to `ld04` of `tests/mep/loads/`, from a closed box to a flat with a
//!   wing, a kitchen on gas and a bedroom kept cooler than the rest, by two weather stations made
//!   up for the tests. `mep.climate` takes the file of the station, `mep.loads` reckons. The heat of
//!   the house and of every room, what warms the air and what damps it, each part of it, and what
//!   a room needs at night are within one per cent of `expected.json`, which another program has
//!   found another way (`SOURCE.md`); the worst hours are the same. The file of the loads is
//!   `loads.json` byte for byte, on every machine and at the second time; `project.json` stays as
//!   it was.
//!
//! * `vrf` (PR 8.5): [`crate::vrf`].
//!
//! `--update` writes `loads.json` anew (not in CI); nothing here writes `expected.json`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::cooling::{COOLING_LOADS, LOADS_PREFIX};
use sikkatu_ops::dispatch;

use crate::brief::{call, env, TempDir};

/// The houses of `tests/mep/loads/`.
pub const LOADS: [&str; 4] = ["ld01", "ld02", "ld03", "ld04"];

/// How far the program may be from the other one, of a hundred.
const PERCENT: f64 = 1.0;
/// Numbers are whole watts: a part of a few of them may be this far off, W.
const WATTS: f64 = 2.0;
/// The same of a room that is not cooled, K.
const KELVIN: f64 = 0.1;

fn dir(root: &Path) -> PathBuf {
    root.join("tests/mep/loads")
}

fn text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn json_of(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&text(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// The loads of a house as `mep.loads` leaves them in a new project.
pub fn loads_of(root: &Path, name: &str) -> Result<String, String> {
    let own = dir(root).join(name);
    let station = json_of(&own.join("expected.json"))?;
    let station = station["station"].as_str().unwrap_or_default().to_string();
    let tmp = TempDir::new(name)?;
    let p = tmp.path().join(name);
    let write = |to: PathBuf, from: PathBuf| {
        let bytes = fs::read(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        fs::write(&to, bytes).map_err(|e| format!("{}: {e}", to.display()))
    };
    fs::create_dir_all(p.join("inputs")).map_err(|e| e.to_string())?;
    write(p.join("project.json"), own.join("project.json"))?;
    write(p.join("inputs").join(&station), dir(root).join(&station))?;
    let steps = [
        ("mep.climate", json!({"file": format!("inputs/{station}")})),
        ("mep.loads", json!({})),
    ];
    let (mut run, mut before) = (String::new(), None);
    for (op, args) in steps {
        let r = dispatch(&call(op, args, &p, None), &env());
        match r.result.as_ref().filter(|_| r.ok) {
            Some(v) => run = v["run"].as_str().unwrap_or_default().to_string(),
            None => return Err(format!("{name}: {op}: {}", r.to_json())),
        }
        // The first call writes down the time at which it has met a house made by hand.
        let now = text(&p.join("project.json"))?;
        if before.as_ref().is_some_and(|b| *b != now) {
            return Err(format!("{name}: {op} has changed project.json"));
        }
        before = Some(now);
    }
    if !run.starts_with(LOADS_PREFIX) {
        return Err(format!("{name}: no run of the loads: {run:?}"));
    }
    text(&p.join("runs").join(&run).join(COOLING_LOADS))
}

/// How far two powers may be apart, W.
fn may(by_hand: f64) -> f64 {
    (by_hand.abs() * PERCENT / 100.0).max(WATTS)
}

/// What of a load is not as the other program has it.
fn load_differs(what: &str, ours: &Value, theirs: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if ours["when"] != theirs["when"] {
        out.push(format!(
            "{what}: {} and not {}",
            ours["when"], theirs["when"]
        ));
    }
    let mut one = |at: String, a: &Value, b: &Value| {
        let (a, b) = (
            a.as_f64().unwrap_or_default(),
            b.as_f64().unwrap_or_default(),
        );
        if (a - b).abs() > may(b) {
            out.push(format!("{what}: {at} {a} and not {b}"));
        }
    };
    for k in ["total_w", "sensible_w", "latent_w"] {
        one(k.to_string(), &ours[k], &theirs[k]);
    }
    let names = |v: &Value| -> Vec<String> {
        v["parts"]
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys().cloned())
            .collect()
    };
    let mut parts = [names(ours), names(theirs)].concat();
    parts.sort();
    parts.dedup();
    for p in parts {
        for k in ["sensible_w", "latent_w"] {
            one(
                format!("{p}.{k}"),
                &ours["parts"][&p][k],
                &theirs["parts"][&p][k],
            );
        }
    }
    out
}

/// What of the loads of a house is not as the other program has it, and how far the whole of it is
/// from there, per cent.
pub fn loads_differ(ours: &Value, theirs: &Value) -> (Vec<String>, f64) {
    let mut out = load_differs("the house", &ours["house"], &theirs["house"]);
    let empty = Vec::new();
    let list = |v: &Value, k: &str| v[k].as_array().unwrap_or(&empty).clone();
    let (rooms, warm) = (list(ours, "rooms"), list(ours, "warm"));
    let named = |of: &[Value], name: &Value| of.iter().find(|r| &r["name"] == name).cloned();
    for (k, have) in [("rooms", rooms.len()), ("warm", warm.len())] {
        let want = list(theirs, k).len();
        if have != want {
            out.push(format!("{have} in {k} and not {want}"));
        }
    }
    for r in list(theirs, "rooms") {
        let what = r["name"].as_str().unwrap_or_default().to_string();
        match named(&rooms, &r["name"]) {
            Some(own) => {
                out.extend(load_differs(&what, &own["load"], &r));
                let (nights, others) = (list(&own, "night_w"), list(&r, "night_w"));
                let watts = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
                let near = |(a, b): (&Value, &Value)| (watts(a) - watts(b)).abs() <= may(watts(b));
                if nights.len() != 12 || !nights.iter().zip(&others).all(near) {
                    out.push(format!("{what}: at night {nights:?} and not {others:?}"));
                }
            }
            None => out.push(format!("no room {what}")),
        }
    }
    for r in list(theirs, "warm") {
        let own = named(&warm, &r["name"]).and_then(|w| w["most_c"].as_f64());
        let want = r["most_c"].as_f64().unwrap_or_default();
        if own.is_none_or(|c| (c - want).abs() > KELVIN) {
            out.push(format!(
                "{} gets as warm as {own:?} and not {want}",
                r["name"]
            ));
        }
    }
    let of = |v: &Value| v["house"]["total_w"].as_f64().unwrap_or_default();
    (out, (of(ours) / of(theirs).max(1.0) - 1.0) * 100.0)
}

/// `ld01` to `ld04`: what is wrong with each, and a line for it.
fn loads(root: &Path, update: bool) -> Result<(), usize> {
    let mut failed = 0;
    for name in LOADS {
        let own = dir(root).join(name);
        let one = || -> Result<String, String> {
            let file = loads_of(root, name)?;
            if file != loads_of(root, name)? {
                return Err("the second time is another one".into());
            }
            let theirs = json_of(&own.join("expected.json"))?;
            let ours: Value = serde_json::from_str(&file).map_err(|e| e.to_string())?;
            let (wrong, apart) = loads_differ(&ours, &theirs);
            if !wrong.is_empty() {
                return Err(wrong.join("; "));
            }
            let golden = own.join(COOLING_LOADS);
            if update {
                fs::write(&golden, &file).map_err(|e| e.to_string())?;
            } else if text(&golden)? != file {
                return Err(format!("differs from {name}/{COOLING_LOADS}"));
            }
            let (a, b) = (&ours["house"]["total_w"], &theirs["house"]["total_w"]);
            Ok(format!("{a} W, the other way {b} W ({apart:+.2} %)"))
        };
        match one() {
            Ok(line) => println!("mep-check: loads {name}: {line}"),
            Err(e) => {
                eprintln!("mep-check: loads {name}: {e}");
                failed += 1;
            }
        }
    }
    match failed {
        0 => Ok(()),
        n => Err(n),
    }
}

/// The kinds there are, in the order they run.
const KINDS: [&str; 2] = ["loads", "vrf"];

pub fn run(args: &[String]) -> i32 {
    let mut only: Option<&str> = None;
    let mut update = false;
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        match a {
            "--update" => update = true,
            "--only" => match it.next().filter(|k| KINDS.contains(k)) {
                Some(k) => only = Some(k),
                None => return usage(),
            },
            _ => return usage(),
        }
    }
    let root = crate::workspace_root();
    let mut failed = 0;
    for kind in KINDS.iter().filter(|k| only.is_none_or(|o| o == **k)) {
        failed += match *kind {
            "loads" => loads(&root, update).err().unwrap_or_default(),
            "vrf" => crate::vrf::vrf(&root, update),
            _ => 0,
        };
    }
    i32::from(failed > 0)
}

fn usage() -> i32 {
    eprintln!(
        "usage: cargo xtask mep-check [--only {}] [--update]",
        KINDS.join("|")
    );
    2
}
