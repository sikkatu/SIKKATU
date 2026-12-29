// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a screen beside the conversation shows of a project (PR 6.9): the house as one object
//! ([`house`]) and its pictures ([`picture`]); its sheets are in [`crate::sheets`]. The page of
//! `sikkatu serve` is made of them.
//!
//! A screen asks many times a minute, and while a change holds the project. So this reads the
//! files of the project and nothing else: it takes no lock and leaves no line in the journal.
//! `project.json` and the files of a run are put in their places whole, so what is read is a
//! state the project was in; what is not whole yet is not there yet.
//!
//! Nothing is counted here: the numbers are those the operations give out.

use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde_json::{json, Map, Value};
use sikkatu_brief::plot::about;
use sikkatu_brief::{missing, summary, summary_hash};
use sikkatu_docs::picture as draw;
use sikkatu_model::loads_file::ModelFile;
use sikkatu_model::{from_json_str, sha256_hex, Issue, Project, RoomKind, Severity, Space};
use sikkatu_struct::results_file;
use sikkatu_verify::{rules_of, Input, Suite};

use crate::call::{CallCode, CallError};
use crate::exchange::{is_late, placed};
use crate::journal::{Effect, Line};
use crate::names::by_names;
use crate::ops::{op_failed, rules_error};
use crate::plan::run_name_ok;
use crate::rafters::{pitched, Framed};
use crate::release::OUT;
use crate::sheets::{has_bars, has_roof, Sheets};
use crate::solve::{released, Released};
use crate::status::{fresh_plan_runs, Worked};
use crate::store::snapshot_numbers;
use crate::things::things_answer;

/// How many findings and how many changes are told.
const FINDINGS: usize = 40;
const CHANGES: usize = 30;
/// So much of the end of the journal is read for them, bytes.
const JOURNAL_END: u64 = 512 * 1024;
/// So much of its beginning for the first words of the user.
const JOURNAL_BEGIN: u64 = 512 * 1024;

/// What a picture is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown<'a> {
    /// A storey of the house as it stands, by its id.
    Storey(&'a str),
    /// A storey of a variant of a run of `plan.generate` or `plan.from_sketch`.
    Variant {
        run: &'a str,
        candidate: &'a str,
        level: &'a str,
    },
    /// A storey of the house as it is with the air conditioners of a run of `vrf.select`, its
    /// first outdoor unit in the place of this number, from 1 (PR 8.5).
    Cooled {
        run: &'a str,
        candidate: &'a str,
        place: usize,
        level: &'a str,
    },
    /// What the house stands on.
    Foundation,
    /// The plot with the house in it.
    Plot,
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// The words of a screen, `data/messages_<lang>.json`, object `screen`.
pub fn words() -> &'static Map<String, Value> {
    let all = &sikkatu_model::lang::TextFile::Messages.value()["screen"];
    all.as_object().expect("messages: screen")
}

/// The model of the project in `root` as it is on the disk now.
pub(crate) fn model_of(root: &Path) -> Result<Project, CallError> {
    let text = fs::read_to_string(root.join("project.json")).map_err(|_| {
        let name = root.file_name().unwrap_or_default().to_string_lossy();
        CallError::new(CallCode::ProjectNotFound, &[("project", name.into())])
    })?;
    from_json_str(&text).map_err(|issue| {
        op_failed("project.status", "project-json-invalid", &[]).issues(vec![issue])
    })
}

/// The picture `shown` as SVG ([`sikkatu_docs::picture`]); none when there is no such thing to
/// draw.
pub fn picture(root: &Path, shown: Shown) -> Result<Option<String>, CallError> {
    let model = model_of(root)?;
    let _lang = crate::lang::Scope::enter(crate::lang::of_project(&model));
    match shown {
        Shown::Storey(level) => draw::storey(&draw::house(&model), level).map_err(internal),
        Shown::Foundation => Ok(draw::foundation(&model)),
        Shown::Plot => Ok(draw::plot(&model)),
        Shown::Variant {
            run,
            candidate,
            level,
        } => {
            let file = candidates(root, run);
            let all = file.as_ref().and_then(|f| f["candidates"].as_array());
            let one = all.and_then(|a| a.iter().find(|c| c["id"] == candidate));
            one.map_or(Ok(None), |c| draw::storey(c, level).map_err(internal))
        }
        Shown::Cooled {
            run,
            candidate,
            place,
            level,
        } => {
            let with = crate::vrf::as_if_applied(&model, root, run, candidate, place);
            with.map_or(Ok(None), |m| {
                draw::storey(&draw::house(&m), level).map_err(internal)
            })
        }
    }
}

/// The variants of `run`.
pub(crate) fn candidates(root: &Path, run: &str) -> Option<Value> {
    if !run_name_ok(run) {
        return None;
    }
    let file = root.join("runs").join(run).join("candidates.json");
    serde_json::from_str(&fs::read_to_string(file).ok()?).ok()
}

/// Whether a room is in the house: a terrace and a carport are beside it.
fn inside(kind: &Value) -> bool {
    let beside = [RoomKind::Terrace, RoomKind::Carport];
    !beside
        .iter()
        .any(|b| Some(kind) == serde_json::to_value(b).ok().as_ref())
}

/// The storeys of `levels` from the lowest up: the name, the rooms and their area.
fn storeys(levels: &Value, spaces: &Value) -> Vec<Value> {
    let empty = Vec::new();
    let spaces = spaces.as_array().unwrap_or(&empty);
    let mut levels: Vec<&Value> = levels.as_array().into_iter().flatten().collect();
    levels.sort_by_key(|l| l["elevation_mm"].as_i64());
    let of = |l: &Value| -> Value {
        let own: Vec<&Value> = spaces.iter().filter(|s| s["level"] == l["id"]).collect();
        json!({"id": l["id"], "name": l["name"], "rooms": own.len(), "area_m2": area(own)})
    };
    levels.into_iter().map(of).collect()
}

/// The area of the rooms of a house, m² to one digit.
fn area<'a>(spaces: impl IntoIterator<Item = &'a Value>) -> f64 {
    let rooms = spaces.into_iter().filter(|s| inside(&s["kind"]));
    let sum: f64 = rooms.filter_map(|s| s["net_area_m2"].as_f64()).sum();
    (sum * 10.0).round() / 10.0
}

/// The house of the project in `root` for a screen: where it stands and what is asked of the
/// user, its plot and its storeys, what the checks find, the variants of its plan, the heavy
/// things in it, its analysis, the frame of its roof, its drawings, how much cooling it needs, the
/// files of its release and the last changes. The texts are in the language of the project.
pub fn house(root: &Path) -> Result<Value, CallError> {
    let model = model_of(root)?;
    let _lang = crate::lang::Scope::enter(crate::lang::of_project(&model));
    let worked = Worked::of(root, &model);
    let rules = rules_of(&model).map_err(|e| rules_error("project.status", &model, e))?;
    let run = Suite::standard().run_with(Input::Model(&model), rules, None, worked.beside());
    let issues = run.issues();
    let roof = worked.roof.as_ref();
    let sheets = Sheets::of(root, &model, roof);

    let whole = |v: &[Space]| serde_json::to_value(v).map_err(internal);
    let spaces = whole(&model.arch.spaces)?;
    let levels = serde_json::to_value(&model.levels).map_err(internal)?;
    let drawn = !model.arch.walls.is_empty();
    let confirmed = model.brief.confirmed.as_ref().map(|c| &c.summary_hash);
    let foundation = draw::foundation(&model).is_some();
    let s = &model.structure;
    let frame = !(s.columns.is_empty() && s.beams.is_empty() && s.slabs.is_empty());
    Ok(json!({
        "title": model.meta.title,
        "lang": crate::lang::of_project(&model),
        "stage": worked.stage(&model).as_str(),
        "brief": {
            // What the user said first: whoever begins anew need not write it again.
            "words": first_words(root),
            "text": summary(&model),
            "confirmed": confirmed == Some(&summary_hash(&model)),
            "questions": missing(&model).questions,
        },
        "plot": plot(&model),
        "storeys": if drawn { storeys(&levels, &spaces) } else { Vec::new() },
        "area_m2": area(spaces.as_array().into_iter().flatten()),
        "frame": frame,
        "foundation": foundation,
        "findings": findings(&model, issues.iter()),
        "variants": variants(&model, root)?,
        "things": things_answer(&model)["of"],
        // Of the house as it stands, or of the one before.
        "loads": {"house_t": model.loads.house_t, "fresh": !issues.iter().any(is_late)},
        "analysis": said_of(&model, root)?,
        "roof": rafters(&model, roof, sheets.as_ref(), root),
        "sheets": sheets,
        // What the makers of equipment say, and what of it waits for the user (PR 8.3).
        "packs": crate::packs::packs(root, &model),
        // How much cooling the rooms need (PR 8.4).
        "cooling": worked.cooling.as_ref().map(|c| crate::cooling::shown_of(&model, c)),
        // The ways to cool it there are to choose from, and the machines it has (PR 8.5).
        "vrf": crate::vrf::house_of(root, &model),
        "files": files(root, &model, &worked)?,
        "changes": changes(root),
        // Whether a report on the soil is read and waits for what the user says to it.
        "report": root.join(crate::inputs::DRAFT_FILE).is_file(),
        // What came from SikkatuCAD, or was put there by hand, and nobody has read yet; what
        // the user has changed in the model there, and what he has written on it (PR 6.10).
        "unread": crate::edits::unread(root),
        "edits": crate::edits::changes(root, &model),
        "notes": crate::edits::notes(root),
    }))
}

/// The plot: its area, its sides and which of them the road is at; none while it is not known.
fn plot(model: &Project) -> Value {
    let mut told = about(&model.site);
    if !told.is_null() {
        told["road"] = json!(model.site.road_edge.as_ref().map(|r| r.value));
    }
    told
}

/// The errors, then the warnings, the first of them in words; how many of each there are. `text`
/// is for the user, `said` for the model, when he sends it into the conversation.
fn findings<'a>(model: &Project, issues: impl Iterator<Item = &'a Issue> + Clone) -> Value {
    let of = |s: Severity| issues.clone().filter(move |i| i.severity == s);
    let told: Vec<Value> = of(Severity::Error)
        .chain(of(Severity::Warning))
        .take(FINDINGS)
        .map(|i| {
            json!({
                "code": i.code,
                "severity": i.severity,
                "text": by_names(model, &i.message, false),
                "said": by_names(model, &i.message, true),
                "hint": i.hint,
                "ids": i.ids,
            })
        })
        .collect();
    json!({
        "errors": of(Severity::Error).count(),
        "warnings": of(Severity::Warning).count(),
        "of": told,
    })
}

/// What the analysis of the house says, in the sentences of `model.results.json`, each with
/// the element it is of, and what every pile carries; of one that is out of date only that.
fn said_of(model: &Project, root: &Path) -> Result<Value, CallError> {
    Ok(match released(model, root)? {
        Released::None => Value::Null,
        Released::LeftOut(why) => {
            json!({"fresh": false, "said": [{"text": why.message, "bad": true}], "piles": []})
        }
        Released::Run(r) => {
            // Those of the file for a program that draws have the ids of its model; these ours.
            let none = ModelFile {
                file: String::new(),
                sha256: sha256_hex(b""),
            };
            let file = results_file(model, r.of(), none, &|id| id.to_string())
                .ok_or_else(|| internal("another norm package"))?;
            let piles = r.analysis.results.piles.iter();
            let piles: Vec<Value> = piles
                .map(|q| json!({"id": q.id, "kn": q.kn, "allow_kn": q.allow_kn}))
                .collect();
            json!({"fresh": true, "said": file.summary, "piles": piles, "notes": file.notes})
        }
    })
}

/// The frame of the roof: of what it is, and its members by their marks, each with the numbers of
/// the sheets to look at for it. Null when the roof is flat or of a shape `roof.run` does not
/// take; `of` is empty until it has worked the frame out. `refused`: of what it could not make one
/// for the house as it stands.
fn rafters(model: &Project, roof: Option<&Framed>, sheets: Option<&Sheets>, root: &Path) -> Value {
    let Some(r) = pitched(model) else {
        return Value::Null;
    };
    let Some(f) = roof else {
        return match sikkatu_solve::roof::takes(model, r) {
            true => json!({"fresh": false, "of": [], "refused": refused(model, root)}),
            false => Value::Null,
        };
    };
    let words = sikkatu_docs::rafters::words();
    let placed = placed(&f.frame);
    let parts = f.frame.parts.iter().map(|p| {
        json!({
            "mark": p.mark,
            "name": words.part(p.kind, f.frame.material),
            "section": words.made(&p.made),
            "length_mm": p.length_mm,
            "count": p.count,
            "used": p.used,
            "why": words.why(p.why),
            // Battens and boards are bought by the metre: nobody sees each of them.
            "placed": placed.contains(p.mark.as_str()),
            "sheets": sheets.map_or_else(Vec::new, |s| s.of_part(&p.mark)),
        })
    });
    json!({
        "fresh": f.fresh,
        "refused": refused(model, root).filter(|_| !f.fresh),
        "title": words.title(&f.frame),
        "kg": f.frame.summary.kg,
        "of": parts.collect::<Vec<_>>(),
    })
}

/// Of what the rafters were to be when `roof.run` was last asked for them, and had none for the
/// house as it stands: `timber`, `steel`, or `auto` where the program was to choose. Why is in its
/// answer; the journal keeps no more than that it refused.
fn refused(model: &Project, root: &Path) -> Option<String> {
    let no = CallCode::OpFailed.as_str();
    // A call that was wrong in itself says nothing of the roof.
    let tried = |l: &Line| l.op == "roof.run" && (l.result == "ok" || l.result == no);
    let last = lines_back(&journal_end(root)).find(tried)?;
    let same = || model.model_hash().is_ok_and(|now| now == last.before);
    if last.result != no || !same() {
        return None;
    }
    let said = model.design_settings.rafters.as_ref();
    let said = said.and_then(|r| serde_json::to_value(r.material?).ok());
    let asked = last.args["material"].as_str();
    let of = asked.or(said.as_ref().and_then(Value::as_str));
    Some(of.unwrap_or("auto").to_string())
}

/// The variants of the plan for the brief as it stands, the newest run.
fn variants(model: &Project, root: &Path) -> Result<Value, CallError> {
    let Some(newest) = fresh_plan_runs(model, root)?.pop() else {
        return Ok(Value::Null);
    };
    let run = newest["run"].as_str().unwrap_or("");
    let file = candidates(root, run).unwrap_or_default();
    let of: Vec<Value> = file["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let spaces = &c["arch"]["spaces"];
            json!({
                "id": c["id"],
                "explain": c["explain"],
                "area_m2": area(spaces.as_array().into_iter().flatten()),
                "storeys": storeys(&c["levels"], spaces),
            })
        })
        .collect();
    let sketch = newest["sketch"].is_string();
    Ok(json!({"run": run, "sketch": sketch, "of": of}))
}

/// The files of the release, and whether they are of the house as it stands, with the frame of
/// its roof and its bars. What is in them is not read again: that is the business of `out.list`.
fn files(root: &Path, model: &Project, worked: &Worked) -> Result<Value, CallError> {
    let text = fs::read_to_string(root.join(OUT).join("manifest.json")).unwrap_or_default();
    let Ok(manifest) = serde_json::from_str::<Value>(&text) else {
        return Ok(Value::Null);
    };
    let now = model.model_hash().map_err(internal)?;
    let there = |f: &&Value| {
        let path = f["path"].as_str().unwrap_or("");
        !path.is_empty() && root.join(OUT).join(path).is_file()
    };
    let of: Vec<Value> = manifest["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(there)
        .map(|f| json!({"path": f["path"], "bytes": f["bytes"], "sha256": f["sha256"]}))
        .collect();
    let fresh = manifest["model_hash"] == now.as_str()
        && has_roof(&manifest, worked.roof.as_ref())
        && has_bars(&manifest, worked.design.as_ref());
    Ok(json!({"fresh": fresh, "of": of}))
}

/// The last changes of the journal, the newest first: what was done, why, by whom, and the
/// number to give `project.restore` to have the house as it was before.
fn changes(root: &Path) -> Vec<Value> {
    let kept = snapshot_numbers(&root.join("snapshots")).unwrap_or_default();
    let names = &words()["ops"];
    let mut out = Vec::new();
    for l in lines_back(&journal_end(root)) {
        if l.effect == Effect::Read || l.result != "ok" {
            continue;
        }
        let what = names[l.op.as_str()].as_str().unwrap_or(&l.op);
        let changed = l.before != l.after;
        out.push(json!({
            "seq": l.seq,
            "ts": l.ts,
            "op": l.op,
            "what": what,
            "why": l.reason,
            "actor": l.actor,
            "back": changed && kept.contains(&l.seq),
        }));
        if out.len() == CHANGES {
            break;
        }
    }
    out
}

/// The words the first call of `brief.parse` was given; none while there was no such call.
fn first_words(root: &Path) -> Option<String> {
    let journal = fs::File::open(root.join("ops.jsonl")).ok()?;
    let lines = BufReader::new(journal.take(JOURNAL_BEGIN)).lines();
    let told = |line: String| {
        let l: Line = serde_json::from_str(&line).ok()?;
        let words = l.args["text"].as_str()?.trim();
        (l.op == "brief.parse" && l.result == "ok").then(|| words.to_string())
    };
    lines.map_while(Result::ok).find_map(told)
}

/// The lines of the end of a journal, the last one first. The first line of that part may have
/// lost its beginning, the last may not be whole.
fn lines_back(end: &str) -> impl Iterator<Item = Line> + '_ {
    end.lines()
        .rev()
        .filter_map(|line| serde_json::from_str(line).ok())
}

/// The end of the journal of the project.
fn journal_end(root: &Path) -> String {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = fs::File::open(root.join("ops.jsonl"))?;
        let long = f.metadata()?.len();
        f.seek(SeekFrom::Start(long.saturating_sub(JOURNAL_END)))?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    String::from_utf8_lossy(&read().unwrap_or_default()).into_owned()
}

/// What tells that something [`house`] shows may have changed: the sizes and the times of the
/// files it reads. Cheap, so that a page may wait for a change.
pub fn stamp(root: &Path) -> String {
    let of = |name: &str| {
        let m = fs::metadata(root.join(name)).ok()?;
        let at = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        Some(format!("{}.{}", m.len(), at.as_nanos()))
    };
    ["project.json", "ops.jsonl", "runs", "out", "snapshots"]
        .map(|n| of(n).unwrap_or_default())
        .join("-")
}
