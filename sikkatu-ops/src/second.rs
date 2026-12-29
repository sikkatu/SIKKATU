// SPDX-License-Identifier: AGPL-3.0-or-later
//! The second calculation of a house (PR 4.5): its scheme as a model of suanPan
//! ([`sikkatu_solve::deck`]), suanPan run on it within limits, and its numbers beside ours.
//!
//! suanPan is the program `suanpan` names in `inputs/local/tools.json` (`off`: none), else the
//! one `tools/suanpan-fetch.sh` has put into the home of the user ([`installed`]), which the
//! interface looks for ([`crate::dispatch::Env::suanpan`]). A machine without it has one
//! calculation, and the answer says so.
//!
//! In the directory of the run: `second.json` ([`Second`]), and in `suanpan/` the model
//! (`model.sp`), what the program printed (`log.txt`) and what it found, of its hundreds of
//! files one (`answers.txt`); then the same of the house pushed in the modes it sways in by itself
//! (`sways.sp`, PR 6.1). A run it could not finish takes nothing from the first
//! calculation: the reason stands in `second.json`, and the check `results` says it. A caller
//! who asks the call to stop (PR 6.7) stops suanPan too.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};
use sikkatu_model::results::{
    Compared, NoSecond, Second, What, Why, SECOND, SECOND_FORMAT, VERSION,
};
use sikkatu_solve::deck::{compare, Deck, NoAnswer};
use sikkatu_solve::Decks;
use sikkatu_verify::run::{find_program, run_in, runnable, Limits, Output, RunError};

use crate::call::CallError;
use crate::registry::OpCtx;
use crate::runs::{write_file, RUNS};

/// Where `tools/suanpan-fetch.sh` puts suanPan in the home of the user.
pub const INSTALLED: &str = ".sikkatu/suanpan/suanPan";
/// The value of `suanpan` in `tools.json` for no second calculation.
pub const OFF: &str = "off";
/// The name of the program, and its folder in the directory of a run.
const NAME: &str = "suanPan";
const DIR: &str = "suanpan";
/// Of the house under its loads, and of the house pushed in its modes: the model, what the
/// program printed, what it found.
const LOADS: [&str; 3] = ["model.sp", "log.txt", "answers.txt"];
const SWAYS: [&str; 3] = ["sways.sp", "sways.log.txt", "sways.answers.txt"];
/// What suanPan remembers for the one who types into it.
const HISTORY: &str = ".suanpan-history.sp";

/// What suanPan may take (proposed). A house takes it seconds, and the equations of the largest
/// one here a quarter of a gigabyte. The memory is counted as address space, of which its
/// libraries take much and use little, so that limit only stops a run that would never end.
pub const LIMITS: Limits = Limits {
    time: Duration::from_secs(300),
    memory: 32 << 30,
    file: 64 << 20,
    output: 16 << 20,
};

/// suanPan in the home of the user, for every project, when it is there.
pub fn installed() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("HOME")?).join(INSTALLED);
    runnable(&p).then_some(p)
}

/// The program that calculates the houses of this project once more: a name of `tools.json`
/// that leads nowhere is given as it stands, so that the run says it is not there.
pub fn program(op: &str, ctx: &OpCtx) -> Result<Option<PathBuf>, CallError> {
    let tools = crate::tools::tools_for(op, ctx.root)?;
    Ok(match tools.suanpan.as_deref() {
        Some(OFF) => None,
        Some(name) => Some(find_program(name, ctx.root).unwrap_or_else(|| PathBuf::from(name))),
        None => ctx.suanpan.map(Path::to_path_buf),
    })
}

/// The house of `decks` calculated by `program` for the run `run` of the project, by a call of
/// `op`.
pub fn of_run(
    op: &str,
    ctx: &OpCtx,
    run: &str,
    program: &Path,
    decks: &Decks,
) -> Result<Second, CallError> {
    let dir = ctx.root.join(RUNS).join(run);
    let second = calculate(program, &dir.join(DIR), decks, &LIMITS, &|| ctx.stopped())
        .ok_or_else(|| crate::llm::stopped(op))?;
    let text = serde_json::to_string_pretty(&second).map_err(crate::runs::internal)?;
    write_file(&dir, SECOND, (text + "\n").as_bytes())?;
    Ok(second)
}

/// The house of `decks` calculated by `program` in the folder `dir`, which is emptied first:
/// an answer of an earlier run must not be taken for one of this. `None` when `unwanted` has
/// stopped it.
pub fn calculate(
    program: &Path,
    dir: &Path,
    decks: &Decks,
    limits: &Limits,
    unwanted: &dyn Fn() -> bool,
) -> Option<Second> {
    let mut name = NAME.to_string();
    let mut both = || -> Result<Vec<Compared>, Option<NoSecond>> {
        if !runnable(program) {
            return Err(Some(no(Why::Start, program.display())));
        }
        empty(dir).map_err(|e| Some(no(Why::Start, e)))?;
        let mut all = Vec::new();
        for (deck, files) in [(&decks.loads, LOADS), (&decks.sways, SWAYS)] {
            if !deck.asked.is_empty() {
                all.extend(answers(
                    program, dir, deck, files, limits, unwanted, &mut name,
                )?);
            }
        }
        Ok(all)
    };
    let compared = both();
    let (failed, compared) = match compared {
        Ok(c) => (None, c),
        Err(None) => return None,
        Err(Some(e)) => (Some(e), Vec::new()),
    };
    Some(Second {
        format: SECOND_FORMAT.to_string(),
        version: VERSION,
        program: name,
        failed,
        compared,
    })
}

fn no(why: Why, detail: impl std::fmt::Display) -> NoSecond {
    NoSecond {
        why,
        detail: detail.to_string(),
    }
}

/// The folder with nothing in it.
fn empty(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => fs::create_dir_all(dir),
    }
}

/// The numbers of both; why there are none, or nothing when nobody waits for them any more.
fn answers(
    program: &Path,
    dir: &Path,
    deck: &Deck,
    files: [&str; 3],
    limits: &Limits,
    unwanted: &dyn Fn() -> bool,
    name: &mut String,
) -> Result<Vec<Compared>, Option<NoSecond>> {
    let [model, log, answers] = files;
    fs::write(dir.join(model), &deck.text).map_err(|e| Some(no(Why::Start, e)))?;
    // Neither a check for a new version nor colours; its warnings stay in the log.
    let args = ["-nu", "-nc", "-f", model].map(OsStr::new);
    let read = match run_in(dir, program, &args, limits, unwanted) {
        Ok(out) => written(dir, deck, [log, answers], &out, name).map_err(Some),
        Err(e) => Err(match e {
            RunError::Time(t) => Some(no(Why::Time, t.as_secs())),
            RunError::Output(_) => Some(no(Why::Output, "")),
            RunError::Start(e) | RunError::Limits(e) => Some(no(Why::Start, e)),
            RunError::Unwanted => None,
        }),
    };
    for file in deck.files().into_iter().chain([HISTORY]) {
        let _ = fs::remove_file(dir.join(file));
    }
    read
}

/// What a run that came to its end has written into `dir`; its log and its answers go into
/// `files`.
fn written(
    dir: &Path,
    deck: &Deck,
    files: [&str; 2],
    out: &Output,
    name: &mut String,
) -> Result<Vec<Compared>, NoSecond> {
    let log = log_of(out);
    // The log is for the one who looks for a mistake; without it nothing is lost.
    let _ = fs::write(dir.join(files[0]), &log);
    if let Some(v) = version(&log) {
        *name = format!("{NAME} {v}");
    }
    judge(out, &log)?;
    let missing = |e: NoAnswer| no(Why::Answer, e.file);
    let gathered = deck
        .gather(&mut |file| fs::read_to_string(dir.join(file)).ok())
        .map_err(missing)?;
    let _ = fs::write(dir.join(files[1]), &gathered);
    Ok(compare(&deck.answers(&gathered).map_err(missing)?))
}

fn log_of(out: &Output) -> String {
    let mut log = String::from_utf8_lossy(&out.stdout).to_string();
    log.push_str(&String::from_utf8_lossy(&out.stderr));
    log
}

/// Whether suanPan has done its work: it may leave with 0 after an error, so its words count.
fn judge(out: &Output, log: &str) -> Result<(), NoSecond> {
    let said = log
        .lines()
        .find(|l| l.starts_with("[ERROR]") || l.starts_with("[FATAL]"));
    if let Some(line) = said {
        // `[ERROR] file.cpp:12 ~> words`
        let words = line.split_once("~>").map_or(line, |(_, w)| w).trim();
        return Err(no(Why::Error, words.chars().take(200).collect::<String>()));
    }
    if out.status.success() {
        return Ok(());
    }
    let end = match out.status.code() {
        Some(code) => format!("exit {code}"),
        None => "signal".to_string(),
    };
    Err(no(Why::Error, end))
}

/// The version suanPan gives in the frame of its title: `(4.4.0)`.
fn version(log: &str) -> Option<&str> {
    let number = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    let version = |w: &&str| w.split('.').count() == 3 && w.split('.').all(number);
    let title = log.lines().take(20);
    title.flat_map(|l| l.split(['(', ')'])).find(version)
}

/// The second calculation of a run, if it has one.
pub fn read(root: &Path, run: &str) -> Option<Second> {
    let text = fs::read_to_string(root.join(RUNS).join(run).join(SECOND)).ok()?;
    serde_json::from_str(&text).ok()
}

/// How the second calculation came out, in a word: `agrees`, `differs`, `failed`.
pub fn word(s: &Second) -> &'static str {
    match s.agrees() {
        Some(true) => "agrees",
        Some(false) => "differs",
        None => "failed",
    }
}

/// The second calculation in few words for an answer: the program, how it came out, and how far
/// apart the two are at the most, in % of the largest number of the kind in the house.
pub fn said(s: Option<&Second>) -> Value {
    let Some(s) = s else {
        return Value::Null;
    };
    let mut out = json!({"program": s.program, "result": word(s)});
    if s.failed.is_none() {
        let mut apart = serde_json::Map::new();
        for c in &s.compared {
            let name = match c.what {
                What::Pile => "piles",
                What::Down => "down",
                What::Axial => "axial",
                What::Bend => "bending",
                What::Slab => "slabs",
                What::Sway => "sways",
            };
            let share = 100.0 * c.apart.0 / c.largest.0.abs().max(1e-9);
            apart.insert(name.to_string(), json!((share * 100.0).round() / 100.0));
        }
        out["apart_pct"] = Value::Object(apart);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_in_the_title() {
        let title = "+-----+\n|             ____             suanPan is an open source |\n\
                     |  / __| | | | |_) / _` | '_ \\             Deneb (4.4.0) |\n";
        assert_eq!(version(title), Some("4.4.0"));
        assert_eq!(version("FEM framework (64-bit) |\n"), None);
        assert_eq!(version(""), None);
    }
}
