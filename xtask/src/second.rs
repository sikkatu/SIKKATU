// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask second-check [NAME...] [--suanpan PATH] [--report DIR] [--record]` (PR 4.5):
//! houses calculated by sikkatu and by suanPan, and how far apart the two are.
//!
//! Every house goes the way of a house of the user, through the operations: the two samples
//! (`house-a` on pile caps, `house-b` on a raft), the first variant of the plans of `b01`-`b06`,
//! the plans of the sketches `p01`-`p03` and the first variant of the dialogue `c02`; the plans
//! get the soil of `tests/geology/th01`, a frame and its loads. Then `solve.run` calculates them
//! with suanPan at hand: the one of `--suanpan`, or that of the home of the user
//! (`tools/suanpan-fetch.sh`). It calculates each twice: under its loads, and pushed in the modes
//! it sways in by itself (PR 6.1).
//!
//! `b33`, whose terraces lie lower than its floors (PR 5.7), is on trial: it is calculated and in
//! the report, and what comes of it does not fail the run.
//!
//! The exit code is 1 when the two differ by more than they may in any other house, or when
//! suanPan gives no answer. `--report` leaves a folder to read afterwards: the table (`houses.md`), what
//! suanPan has found for `house-a`, and of every house where something is wrong its model, the
//! words of suanPan and its answers.
//!
//! `--record` keeps what suanPan has found for `house-a` in `tests/solve/house-a.suanpan.txt` and,
//! pushed in its modes, in `tests/solve/house-a.sways.txt`: the tests read it where suanPan is not
//! at hand.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::results::{Compared, Results, Second, What};
use sikkatu_ops::{dispatch, LlmMode, Reply, Store};

use crate::brief::TempDir;

/// The houses in the order of the report.
pub const HOUSES: [&str; 12] = [
    "house-a", "house-b", "b01", "b02", "b03", "b04", "b05", "b06", "p01", "p02", "p03", "c02",
];
/// Calculated and reported, but nobody has seen yet how far apart the two are there.
const ON_TRIAL: [&str; 1] = ["b33"];
/// The house whose answers are kept, and which of them where.
const KEPT: &str = "house-a";
const KEPT_IN: [(&str, &str); 2] = [
    ("answers.txt", "tests/solve/house-a.suanpan.txt"),
    ("sways.answers.txt", "tests/solve/house-a.sways.txt"),
];

pub fn call(op: &str, args: Value, project: &Path, suanpan: Option<&Path>) -> Reply {
    let mut c = sikkatu_ops::Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = Some("off".to_string());
    // One that changes what there is asks why.
    c.reason = Some("a trial house".to_string());
    let mut e = crate::brief::env();
    e.suanpan = suanpan.map(Path::to_path_buf);
    dispatch(&c, &e)
}

fn must(op: &str, args: Value, project: &Path) -> Result<Value, String> {
    let r = call(op, args, project, None);
    match (r.ok, r.result.clone()) {
        (true, Some(v)) => Ok(v),
        _ => Err(format!("{op}: {}", r.to_json())),
    }
}

/// The project of a house under `dir`, with its loads.
pub fn project(root: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = planned(root, dir, name)?;
    if !name.starts_with("house") {
        must("struct.derive", json!({"country": "th"}), &p)?;
    }
    must("loads.build", json!({}), &p)?;
    Ok(p)
}

/// The end of the name of a house that stands under snow (PR 5.7).
pub const UNDER_SNOW: &str = "-snow";

/// The ends of the names of houses with walls of layers (PR 4.9): under facing bricks, and under
/// solar panels.
pub const WITH_WALLS: &str = "-walls";
pub const WITH_SUN: &str = "-solar";

/// The walls of a house whose name ends so, as its owner says them, and the name without that.
fn walls_of(name: &str) -> Option<(&str, Value)> {
    if let Some(bare) = name.strip_suffix(WITH_WALLS) {
        let walls = json!({
            "outer": {"of": "rc_panel", "thickness_mm": 100},
            "insulation": {"of": "stone_wool", "product": "ROCKWOOL Thermalrock S80"},
            "facing": {"of": "brick"},
            "quote": "panels of 100 mm, Thermalrock S80 by Rockwool, a facing of solid brick",
        });
        return Some((bare, walls));
    }
    let bare = name.strip_suffix(WITH_SUN)?;
    let walls = json!({
        "outer": {"of": "rc_panel", "thickness_mm": 80},
        "insulation": {
            "of": "stone_wool",
            "thickness_mm": 100,
            "product": "ROCKWOOL Thermalrock S80",
        },
        "facing": {"of": "solar_panels", "thickness_mm": 20},
        "quote": "panels of 80 mm, 100 mm of wool, solar panels 20 mm thick on a frame of metal",
    });
    Some((bare, walls))
}

/// The project of a house under `dir` as it is before its frame: with its plan and its soil.
/// The two samples have their frames as well. `b11-snow` is `b11` in the fourth snow region,
/// `b09-walls` is `b09` with walls of panels, stone wool and facing bricks, `b08-solar` is `b08`
/// with thinner panels, the wool and solar panels on a frame. A house such walls have no room in
/// gets a new plan.
pub fn planned(root: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let p = dir.join(name);
    let bare = |bare: &str| -> Result<(), String> {
        let there = dir.join("bare");
        fs::create_dir_all(&there).map_err(|e| e.to_string())?;
        let from = planned(root, &there, bare)?;
        fs::rename(&from, &p).map_err(|e| format!("{}: {e}", from.display()))
    };
    if let Some(name) = name.strip_suffix(UNDER_SNOW) {
        bare(name)?;
        let snow = json!({"snow": {"region": 4}, "quote": "the fourth snow region"});
        must("site.set", snow, &p)?;
        return Ok(p);
    }
    if let Some((name, walls)) = walls_of(name) {
        bare(name)?;
        let set = must("walls.set", walls, &p)?;
        // Where its plan has no room for them it is made anew with these walls, as the answer says.
        let issues = set["issues"].as_array();
        if issues.is_some_and(|all| all.iter().any(|i| i["severity"] == "error")) {
            let run = must("plan.generate", json!({"seed": 1}), &p)?["run"].clone();
            must("plan.apply", json!({"run": run, "candidate": "c1"}), &p)?;
        }
        // The frame of a sample is one for other walls now; its foundation stays of its kind.
        let model = crate::chain::model_of(&p)?;
        let footings = model["struct"]["footings"].as_array().cloned();
        if let Some(all) = footings.filter(|f| !f.is_empty()) {
            let raft = all.iter().any(|f| f["kind"] == "raft");
            let kind = if raft { "raft" } else { "pile_caps" };
            must(
                "struct.derive",
                json!({"country": "th", "foundation": kind}),
                &p,
            )?;
        }
        return Ok(p);
    }
    if name.starts_with("house") {
        sample(&root.join("tests/fixtures").join(name), &p)?;
    } else {
        match name.as_bytes()[0] {
            b'b' => drop(crate::plan::plan_bytes(dir, name)?),
            b'p' => drop(crate::sketch::plan_bytes(dir, name)?),
            _ => {
                let replay = root.join(format!("tests/chat/{name}.replay.json"));
                let mode = LlmMode::Replay(replay.display().to_string());
                crate::chat::run_in(root, dir, name, &mode)?;
            }
        }
        let status = must("project.status", json!({}), &p)?;
        let run = status["plan_runs"]
            .as_array()
            .and_then(|a| a.last())
            .ok_or("no plan")?["run"]
            .clone();
        must("plan.apply", json!({"run": run, "candidate": "c1"}), &p)?;
        let inputs = p.join("inputs");
        fs::create_dir_all(&inputs).map_err(|e| e.to_string())?;
        fs::copy(
            root.join("tests/geology/th01/geology.json"),
            inputs.join("geology.json"),
        )
        .map_err(|e| format!("geology.json: {e}"))?;
        let place = json!({"borehole": "bh-1", "x_mm": 5000, "y_mm": 6000});
        let import = json!({"file": "inputs/geology.json", "place": place});
        must("geology.import", import, &p)?;
    }
    Ok(p)
}

/// A new project at `p` with the model of the directory `from`, without its loads.
pub fn sample(from: &Path, p: &Path) -> Result<(), String> {
    let file = from.join("project.json");
    let text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut m = sikkatu_model::from_json_str(&text).map_err(|i| i.message)?;
    m.loads = Default::default();
    fs::create_dir_all(p).map_err(|e| e.to_string())?;
    Store::create(p, &m).map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// A house calculated twice.
pub struct Twice {
    pub name: String,
    pub unknowns: u64,
    pub second: Second,
    /// The time suanPan says it took for the two of them, s.
    pub seconds: Option<f64>,
    run: PathBuf,
}

/// Calculates the house `name` with `suanpan`.
pub fn twice(root: &Path, dir: &Path, name: &str, suanpan: &Path) -> Result<Twice, String> {
    let p = project(root, dir, name)?;
    let r = call("solve.run", json!({}), &p, Some(suanpan));
    let run = match &r.result {
        Some(v) if r.ok => p.join("runs").join(v["run"].as_str().unwrap_or_default()),
        _ => return Err(format!("solve.run: {}", r.to_json())),
    };
    let read = |file: &str| {
        fs::read_to_string(run.join(file)).map_err(|e| format!("{}: {e}", run.join(file).display()))
    };
    let results: Results =
        serde_json::from_str(&read("results.json")?).map_err(|e| e.to_string())?;
    let second = serde_json::from_str(&read("second.json")?).map_err(|e| e.to_string())?;
    let took = |log: &str| -> Option<f64> {
        let log = read(log).ok()?;
        let (_, after) = log.split_once("Time Wasted:")?;
        after.split_whitespace().next()?.parse().ok()
    };
    let seconds = took("suanpan/log.txt").zip(took("suanpan/sways.log.txt"));
    let seconds = seconds.map(|(loads, sways)| loads + sways);
    Ok(Twice {
        name: name.to_string(),
        unknowns: results.scheme.unknowns,
        second,
        seconds,
        run,
    })
}

/// How far apart the two are for a kind, in % of the largest number of the kind.
fn share(c: &Compared) -> f64 {
    100.0 * c.apart.0 / c.largest.0.abs().max(1e-9)
}

fn row(t: &Twice) -> String {
    let of = |what: What| {
        let found = t.second.compared.iter().find(|c| c.what == what);
        found.map_or("-".to_string(), |c| {
            let over = if c.agrees() { "" } else { " **over**" };
            format!("{:.2} ({} of {}){over}", share(c), c.at, c.places)
        })
    };
    let kinds = What::ALL.map(of).join(" | ");
    let seconds = t.seconds.map_or("-".to_string(), |s| format!("{s:.1}"));
    let result = match (&t.second.failed, t.second.agrees()) {
        (Some(e), _) => format!("no answer: {:?} {}", e.why, e.detail),
        (None, Some(true)) => "agree".to_string(),
        (None, _) => "**differ**".to_string(),
    };
    let result = match ON_TRIAL.contains(&t.name.as_str()) {
        true => format!("{result} (on trial)"),
        false => result,
    };
    format!(
        "| {} | {} | {kinds} | {seconds} | {result} |",
        t.name, t.unknowns
    )
}

/// The table of the houses.
pub fn table(rows: &[Twice]) -> String {
    let program = rows
        .first()
        .map_or("suanPan", |t| t.second.program.as_str());
    let mut out = format!(
        "# Houses calculated twice: by sikkatu and by {program}\n\n\
         The largest difference of each kind in % of the largest number of the kind in the house, \
         where it is, and over how many places.\n\n\
         | house | unknowns | piles | goes down | along bars | bending of bars | bending of slabs | sways | {program}, s | the two |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n"
    );
    for t in rows {
        out.push_str(&row(t));
        out.push('\n');
    }
    out
}

/// The folder of `--report`.
pub fn report(dir: &Path, rows: &[Twice]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join("houses.md"), table(rows))?;
    for t in rows {
        let wrong = t.second.agrees() != Some(true);
        for (file, kept) in [
            ("answers.txt", wrong || t.name == KEPT),
            ("model.sp", wrong),
            ("log.txt", wrong),
            ("sways.answers.txt", wrong || t.name == KEPT),
            ("sways.sp", wrong),
            ("sways.log.txt", wrong),
        ] {
            let from = t.run.join("suanpan").join(file);
            if kept && from.is_file() {
                fs::copy(from, dir.join(format!("{}.{file}", t.name)))?;
            }
        }
    }
    Ok(())
}

struct Asked {
    names: Vec<String>,
    suanpan: PathBuf,
    report: Option<PathBuf>,
    record: bool,
}

fn every() -> impl Iterator<Item = &'static str> {
    HOUSES.into_iter().chain(ON_TRIAL)
}

fn asked(args: &[String]) -> Result<Asked, String> {
    let mut a = Asked {
        names: Vec::new(),
        suanpan: PathBuf::new(),
        report: None,
        record: false,
    };
    let mut it = args.iter();
    let mut suanpan = None;
    while let Some(w) = it.next() {
        let mut value = || it.next().ok_or(format!("{w}: a value is missing"));
        match w.as_str() {
            "--suanpan" => suanpan = Some(PathBuf::from(value()?)),
            "--report" => a.report = Some(PathBuf::from(value()?)),
            "--record" => a.record = true,
            name if every().any(|n| n == name) => a.names.push(name.to_string()),
            other => {
                let all: Vec<&str> = every().collect();
                return Err(format!("{other}: not one of {}", all.join(", ")));
            }
        }
    }
    if a.names.is_empty() {
        a.names = every().map(str::to_string).collect();
    }
    a.suanpan = suanpan.or_else(sikkatu_ops::second::installed).ok_or(
        "no suanPan: --suanpan PATH, or bash tools/suanpan-fetch.sh for the one of this repository",
    )?;
    Ok(a)
}

pub fn run(args: &[String]) -> i32 {
    let a = match asked(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("second-check: {e}");
            return 2;
        }
    };
    let root = crate::workspace_root();
    let work = match TempDir::new("second-check") {
        Ok(t) => t,
        Err(e) => {
            eprintln!("second-check: {e}");
            return 1;
        }
    };
    let mut rows = Vec::new();
    let mut whole = true;
    for name in &a.names {
        let sure = !ON_TRIAL.contains(&name.as_str());
        match twice(&root, work.path(), name, &a.suanpan) {
            Ok(t) => {
                println!("{}", row(&t));
                whole &= !sure || t.second.agrees() == Some(true);
                rows.push(t);
            }
            Err(e) => {
                eprintln!("second-check: {name}: {e}");
                whole &= !sure;
            }
        }
    }
    if let Some(dir) = &a.report {
        if let Err(e) = report(dir, &rows) {
            eprintln!("second-check: {}: {e}", dir.display());
            return 1;
        }
    }
    if a.record {
        let kept = rows.iter().find(|t| t.name == KEPT);
        for (file, to) in KEPT_IN {
            let from = kept.map(|t| t.run.join("suanpan").join(file));
            if from.is_none_or(|from| fs::copy(from, root.join(to)).is_err()) {
                eprintln!("second-check: no answers for {KEPT} to keep");
                return 1;
            }
            println!("second-check: wrote {to}");
        }
    }
    println!(
        "second-check: {}",
        match whole {
            true => "the two calculations agree in every house",
            false => "the two calculations do not agree everywhere, or one of them is missing",
        }
    );
    i32::from(!whole)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn the_command_takes_its_words() {
        let of = |words: &[&str]| asked(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        let a = of(&[
            "b01",
            "--suanpan",
            "/opt/suanPan",
            "--report",
            "r",
            "house-a",
        ])
        .unwrap();
        assert_eq!(a.names, ["b01", "house-a"]);
        assert_eq!(a.suanpan, Path::new("/opt/suanPan"));
        assert_eq!(a.report.as_deref(), Some(Path::new("r")));
        assert!(!a.record);
        let a = of(&["--suanpan", "s", "--record"]).unwrap();
        assert!(a.record && a.names[..HOUSES.len()] == HOUSES);
        assert_eq!(a.names[HOUSES.len()..], ON_TRIAL);
        for bad in [&["b99"][..], &["--suanpan"], &["--fast"]] {
            assert!(of(bad).is_err(), "{bad:?}");
        }
    }

    /// `tools/suanpan-fetch.sh` with a repository and a release of its own: it installs what is
    /// pinned, once, and nothing else.
    #[test]
    fn the_script_installs_what_is_pinned() {
        let work = TempDir::new("fetch").unwrap();
        let dir = work.path();
        let script = "tools/suanpan-fetch.sh";
        for d in ["repo/tools", "repo/third_party", "home"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        let root = crate::workspace_root();
        fs::copy(root.join(script), dir.join("repo").join(script)).unwrap();
        let rev = "0123456789abcdef0123456789abcdef01234567";
        fs::write(dir.join("repo/third_party/suanpan.rev"), format!("{rev}\n")).unwrap();
        // The archive of a release: a folder with a program that says its version.
        let sh = |line: &str| {
            let out = Command::new("bash")
                .args(["-c", line])
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(out.status.success(), "{line}: {out:?}");
            String::from_utf8(out.stdout).unwrap()
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => panic!("no build for {other}"),
        };
        let name = format!("suanPan-0123456-linux-{arch}");
        sh(&format!(
            "mkdir -p {name} releases/suanpan-0123456 && \
             printf '#!/bin/sh\\necho \"    The binary (4.4.0) is compiled\"\\n' > {name}/suanPan && \
             chmod +x {name}/suanPan && \
             tar -czf releases/suanpan-0123456/{name}.tar.gz {name}"
        ));
        let pin = |sum: &str| {
            let line = format!("{sum}  {name}.tar.gz\n");
            fs::write(dir.join("repo/third_party/suanpan.sha256"), line).unwrap();
        };
        let fetch = || {
            let out = Command::new("bash")
                .arg(dir.join("repo").join(script))
                .env("HOME", dir.join("home"))
                .env("SUANPAN_BASE", format!("file://{}/releases", dir.display()))
                .env_remove("SUANPAN_DIR")
                .output()
                .unwrap();
            let said = [out.stdout, out.stderr].concat();
            let said = String::from_utf8(said).unwrap();
            (out.status.success(), said)
        };
        let there = dir.join("home").join(sikkatu_ops::second::INSTALLED);

        fs::write(dir.join("repo/third_party/suanpan.sha256"), "").unwrap();
        let (ok, said) = fetch();
        assert!(!ok && said.contains("no sha256"), "{said}");
        pin(&"0".repeat(64));
        let (ok, said) = fetch();
        assert!(!ok && said.contains("not installed"), "{said}");
        assert!(!there.exists());

        let sum = sh(&format!("sha256sum releases/suanpan-0123456/{name}.tar.gz"));
        pin(sum.split(' ').next().unwrap());
        let (ok, said) = fetch();
        assert!(ok && said.contains("suanPan 4.4.0 is in"), "{said}");
        assert!(there.is_file());
        let (ok, said) = fetch();
        assert!(ok && said.contains("already"), "{said}");
        // Nothing is left beside it, and a folder of someone else stays as it is.
        assert_eq!(sh("ls -A home/.sikkatu"), "suanpan\n");
        sh(
            "rm -r home/.sikkatu/suanpan && mkdir home/.sikkatu/suanpan && \
            echo mine > home/.sikkatu/suanpan/notes",
        );
        let (ok, said) = fetch();
        assert!(!ok && said.contains("something else"), "{said}");
        assert_eq!(sh("cat home/.sikkatu/suanpan/notes"), "mine\n");
    }
}
