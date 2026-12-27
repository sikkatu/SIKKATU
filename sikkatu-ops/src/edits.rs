// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the user makes in SikkatuCAD comes back (PR 6.10): `edits.fetch`, over the link of
//! [`crate::exchange`]. SikkatuCAD puts it into the folder of the project:
//!
//! | There | Here | What it is |
//! | --- | --- | --- |
//! | `sketch.dxf` | `inputs/sketch.dxf` | a plan he drew: `sketch.read` |
//! | `variants.answer.json` | `inputs/` | his answer to the variants: `answer.read` |
//! | `model.edited.ifc` and its passport | `edited/` | the model with his edits |
//! | `model.bcf` | `edited/notes.json` | his notes on the model, those that are open |
//!
//! Only what the project does not have is taken, and nothing goes there from its place. None of
//! it is read into the house here: that is the business of the operations named above, and of
//! whoever reads the notes and the changes of the model ([`changes`], as its passport has them,
//! with the calls that do the same here). When a note is done with, `out.publish` says so under
//! it and closes it ([`answer`]).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};
use sikkatu_model::program::plan_rules;
use sikkatu_model::{sha256_hex, Project, Sha256Hex, Wall};
use sikkatu_verify::cad_api::{fits, CadApi, CadFile, Trouble, FILE_MAX};
use sikkatu_verify::export::MODEL_IFC;
use sikkatu_verify::layout::{wall_line, WallLine};

use crate::answer::ANSWER_MAX;
use crate::call::{Call, CallError};
use crate::exchange::{
    cad_of, folder_of, ids_seen, not_linked, parsed, published, unreachable, words,
};
use crate::inputs::{blob_path, put_blob, write_file, DXF_MAX, SKETCH_FILE};
use crate::journal::Effect;
use crate::ops::NoArgs;
use crate::plan::BATCH_MAX;
use crate::rafters::as_it_stands;
use crate::registry::{parse_args, schema_of, EffectRule, Kind, LlmUse, OpCtx, OpDef};
use crate::screen::model_of;

const OP: &str = "edits.fetch";
/// Where the models go that the user has edited, and his notes.
const EDITED: &str = "edited";
const NOTES: &str = "edited/notes.json";
/// The digits of a hash that name an edited model.
const NAMED_BY: usize = 8;
/// The largest passport of an edit, bytes: it has up to ten thousand edits; so many of them are
/// told.
const PASSPORT_MAX: u64 = 16 << 20;
const CHANGES_MAX: usize = 50;
/// So many notes are told, and so many letters and elements of each: they come out of a file.
const NOTES_MAX: usize = 100;
const NOTE_MAX: usize = 1000;
const NOTE_IDS_MAX: usize = 50;
/// The operation that moves a wall, and the farthest anybody moves one, metres.
const MOVE_WALL: &str = "arch.move_wall";
const FAR: f64 = 100.0;

/// Whether the file `name` of a folder is one the user made there: nobody can make it again, so
/// nothing removes it.
pub(crate) fn is_users(name: &str) -> bool {
    let lower = name.to_lowercase();
    edited(&lower).is_some()
        || lower == "sketch.dxf"
        || lower.ends_with(".answer.json")
        || lower.ends_with(".bcf")
}

/// The file whose edits `name` holds, and its ending: `model.edited-2.ifc` has those of
/// `model`, `ifc`.
fn edited(name: &str) -> Option<(&str, &str)> {
    let (stem, ending) = name.rsplit_once('.')?;
    let (of, n) = stem.rsplit_once(".edited")?;
    let number = n
        .strip_prefix('-')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    (n.is_empty() || number).then_some((of, ending))
}

/// The name of a file without the folder, as the list of SikkatuCAD has it.
pub(crate) fn short(f: &CadFile) -> &str {
    f.name.rsplit('/').next().unwrap_or("")
}

/// The passports of the models in `edited/`: which model was edited, and how.
pub(crate) fn passports(root: &Path) -> impl Iterator<Item = Value> {
    let files = fs::read_dir(root.join(EDITED)).into_iter().flatten();
    let all = files.flatten().map(|e| e.path());
    all.filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| Some(parsed(&fs::read(p).ok()?)))
}

// ---------------------------------------------------------------- the files

/// What the user made in SikkatuCAD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Made {
    /// The answer to a sheet of variants: `answer.read` reads it.
    Answer,
    /// A plan he drew: `sketch.read` reads it.
    Sketch,
    /// The model with his edits.
    Edited,
}

/// A file of the user in the folder of the project, and where it goes.
struct Comes {
    what: Made,
    from: String,
    sha256: Sha256Hex,
    /// Its place in the project.
    to: String,
    most: u64,
}

/// The files of the user among `there`.
fn of_the_user(there: &[CadFile]) -> Vec<Comes> {
    let of = |f: &CadFile| {
        let name = short(f);
        let sha256 = Sha256Hex::parse(&f.sha256).ok()?;
        let (what, to, most) = if name == "sketch.dxf" {
            (Made::Sketch, SKETCH_FILE.to_string(), DXF_MAX)
        } else if name.ends_with(".answer.json") {
            (Made::Answer, format!("inputs/{name}"), ANSWER_MAX)
        } else {
            let (of, _) = edited(name).filter(|(_, ending)| *ending == "ifc")?;
            let by = &sha256.as_str()[..NAMED_BY];
            let to = format!("{EDITED}/{of}.edited-{by}.ifc");
            (Made::Edited, to, FILE_MAX)
        };
        fits(name).then(|| Comes {
            what,
            from: name.to_string(),
            sha256,
            to,
            most,
        })
    };
    there.iter().filter_map(of).collect()
}

impl Comes {
    /// Whether the project has it: the file itself, or its blob, which an operation makes when
    /// it reads the file.
    fn is_here(&self, root: &Path) -> bool {
        let same = |p: &Path| fs::read(p).is_ok_and(|b| sha256_hex(&b) == self.sha256);
        match self.what {
            // The name has the hash.
            Made::Edited => root.join(&self.to).is_file(),
            _ => blob_path(root, &self.sha256).is_file() || same(&root.join(&self.to)),
        }
    }

    /// Puts `bytes`, the file, into its place in the project `root`.
    fn put(&self, cad: &CadApi, folder: &str, bytes: &[u8], root: &Path) -> Put {
        match self.what {
            Made::Sketch => {
                // The sketch that lay there may be all the user has of it.
                if let Ok(old) = fs::read(root.join(&self.to)) {
                    put_blob(root, &old)?;
                }
            }
            Made::Edited => {
                // The passport is written first: a model that lies in `edited/` is taken for
                // fetched.
                let from = format!("{}.json", self.from.trim_end_matches(".ifc"));
                match cad.get(folder, &from, PASSPORT_MAX) {
                    Ok(passport) => {
                        let to = format!("{}.json", self.to.trim_end_matches(".ifc"));
                        write_file(root, &to, &passport)?;
                    }
                    // An edited model that somebody put there without one.
                    Err(Trouble::Other(404, _)) => {}
                    Err(t) => return Ok(Err(t)),
                }
            }
            Made::Answer => {}
        }
        write_file(root, &self.to, bytes)?;
        Ok(Ok(()))
    }
}

/// A step that the project may fail at, or SikkatuCAD.
type Put = Result<Result<(), Trouble>, CallError>;

/// What the user has changed in the model in SikkatuCAD.
#[derive(Debug, Default, Serialize)]
pub struct Changes {
    /// What he did with which element, in metres, one after another; with `op`, the operation
    /// that does the same here, when there is one.
    pub changes: Vec<Value>,
    /// How many more there are than are told.
    pub more_changes: usize,
    /// The calls that do it here, those with an `op`.
    pub repeat: Vec<Value>,
}

/// What the user has changed in the model in SikkatuCAD, when that was the house as it stands,
/// by the last file he saved. Once the house has changed, his edits are of another one, and
/// nobody is to repeat them.
pub fn changes(root: &Path, model: &Project) -> Changes {
    let now = model.model_hash().map(|h| h.as_str().to_string());
    let of_now = |p: &Value| {
        let went = published(root, p["source"]["sha256"].as_str().unwrap_or(""));
        now.as_ref()
            .is_ok_and(|now| went["model_hash"] == now.as_str())
    };
    let at = |p: &Value| p["saved"]["at"].as_str().unwrap_or("").to_string();
    let Some(newest) = passports(root).filter(of_now).max_by_key(at) else {
        return Changes::default();
    };
    let ids = ids_seen(model, as_it_stands(root, model).as_ref());
    let id = |j: &Value| ids.get(j["target"].as_str()?).cloned();
    let journal = newest["journal"].as_array().cloned().unwrap_or_default();
    let moves = moves(model, journal.iter().map(|j| (id(j), j)));
    let told = |j: &Value| {
        let id = id(j);
        let mut one = json!({"action": j["action"], "id": id, "params": j["params"]});
        let moved = matches!(j["action"].as_str(), Some("move" | "move_normal"));
        if moved && id.is_some_and(|id| moves.of.contains(&id)) {
            one["op"] = MOVE_WALL.into();
        }
        one
    };
    let calls = moves.calls.chunks(BATCH_MAX).map(|some| match some {
        [one] => one.clone(),
        // Together they are one change of the house, checked after the last.
        some => json!({"op": "arch.edit_batch", "args": {"edits": some}}),
    });
    Changes {
        changes: journal.iter().take(CHANGES_MAX).map(told).collect(),
        more_changes: journal.len().saturating_sub(CHANGES_MAX),
        repeat: calls.collect(),
    }
}

/// The walls that the user has moved, by their ids, and the calls that move them here.
struct Moves {
    of: Vec<String>,
    calls: Vec<Value>,
}

/// The moves of walls in the journal `steps` of an edited model. SikkatuCAD moves a wall any
/// distance and as often as the user likes, along x and y or to the left of the way it runs. A
/// wall of ours goes across alone, to larger x or y, and stands at a step of the lattice: so
/// the whole way of a wall counts, to the nearest step.
fn moves<'a>(model: &Project, steps: impl Iterator<Item = (Option<String>, &'a Value)>) -> Moves {
    let mut all: Vec<(&Wall, WallLine, f64)> = Vec::new();
    for (id, step) in steps {
        let mut walls = model.arch.walls.iter();
        let wall = walls.find(|w| id.as_deref() == Some(w.id.as_str()));
        let Some((wall, line)) = wall.and_then(|w| Some((w, wall_line(w)?))) else {
            continue;
        };
        let by = |name: &str| step["params"][name].as_f64().unwrap_or(0.0);
        let across = match step["action"].as_str().unwrap_or("") {
            // Up or down no wall goes by itself; a finger that slips is no wish.
            "move" if by("dz").abs() > 0.01 => f64::NAN,
            "move" if line.along_x => by("dy"),
            "move" => by("dx"),
            // To larger x it runs with larger y on its left, to larger y with smaller x.
            "move_normal" if line.along_x == line.a_low => by("by"),
            "move_normal" => -by("by"),
            // It stands no more where a move across can put it.
            "rotate" | "split_wall" | "delete" => f64::NAN,
            _ => continue,
        };
        match all.iter_mut().find(|(w, ..)| w.id == wall.id) {
            Some((.., far)) => *far += across,
            None => all.push((wall, line, across)),
        }
    }
    let lattice = plan_rules().lattice_mm;
    let mut made: Vec<(&Wall, WallLine, i64)> = Vec::new();
    let mut moves = Moves {
        of: Vec::new(),
        calls: Vec::new(),
    };
    for (wall, line, far) in all {
        let steps = (far * 1000.0 / lattice as f64).round();
        if steps == 0.0 || far.is_nan() || far.abs() > FAR {
            continue;
        }
        let mm = steps as i64 * lattice;
        // An outside wall goes with those over and under it: one call moves them all.
        let same = made.iter().find(|(w, l, _)| {
            let both = w.external && wall.external && w.level != wall.level;
            both && (l.along_x, l.pos) == (line.along_x, line.pos)
                && l.lo < line.hi
                && line.lo < l.hi
        });
        match same {
            None => {
                made.push((wall, line, mm));
                let args = json!({"id": wall.id, "offset_mm": mm});
                moves.calls.push(json!({"op": MOVE_WALL, "args": args}));
            }
            // Another way than the one under it: that does no call.
            Some((.., other)) if *other != mm => continue,
            Some(_) => {}
        }
        moves.of.push(wall.id.to_string());
    }
    moves
}

// ---------------------------------------------------------------- the notes

/// The models among `there` that have notes, and a hash that changes with any of the notes.
fn noted(there: &[CadFile]) -> (Vec<String>, String) {
    let mut models = Vec::new();
    let mut all = String::new();
    for f in there {
        let Some(of) = short(f).strip_suffix(".bcf") else {
            continue;
        };
        let model = format!("{of}.ifc");
        if there.iter().any(|f| short(f) == model) {
            all.push_str(&f.sha256);
            models.push(model);
        }
    }
    let hash = match models.len() {
        0 => String::new(),
        _ => sha256_hex(all.as_bytes()).as_str().to_string(),
    };
    (models, hash)
}

/// `edited/notes.json`: the notes as they were taken last, and of which files.
fn kept(root: &Path) -> Value {
    parsed(&fs::read(root.join(NOTES)).unwrap_or_default())
}

/// The open notes of the user on the house `model`, as they were taken last: what he wrote, on
/// which elements.
pub fn notes(root: &Path) -> Vec<Value> {
    kept(root)["notes"].as_array().cloned().unwrap_or_default()
}

/// The open notes on `models` in the folder `folder`; `ids` are those of the elements by the names
/// they are seen by.
fn read_notes(
    cad: &CadApi,
    folder: &str,
    models: &[String],
    ids: &BTreeMap<String, String>,
) -> Result<Vec<Value>, Trouble> {
    let id_of = |guid: &Value| ids.get(guid.as_str()?).cloned();
    let count = |v: &Value| v.as_array().map_or(0, Vec::len);
    let mut out = Vec::new();
    for of in models {
        let file = format!("{folder}/{of}");
        let read = cad.call(&json!({"op": "notes", "file": file, "status": "open"}))?;
        for n in read["notes"].as_array().into_iter().flatten() {
            let guids = n["guids"].as_array().into_iter().flatten();
            let text = [&n["text"], &n["title"]]
                .into_iter()
                .filter_map(Value::as_str);
            let text = text.map(str::trim).find(|t| !t.is_empty());
            out.push(json!({
                "note": n["guid"],
                "of": of,
                "text": text.map(|t| t.chars().take(NOTE_MAX).collect::<String>()),
                "ids": guids.filter_map(id_of).take(NOTE_IDS_MAX).collect::<Vec<_>>(),
                "at": n["date"],
                // Words that nobody has written down: only the user can say them.
                "photos": count(&n["photos"]),
                "voice": count(&n["voice"]),
            }));
        }
    }
    out.truncate(NOTES_MAX);
    Ok(out)
}

/// Writes `text` under the note `note` and closes it.
pub(crate) fn answer(
    cad: &CadApi,
    root: &Path,
    folder: &str,
    note: &str,
    text: &str,
) -> Result<(), Trouble> {
    let all = notes(root);
    let known = all.iter().find(|n| n["note"] == note);
    let of = known.and_then(|n| n["of"].as_str()).unwrap_or(MODEL_IFC);
    let mut ask = json!({
        "op": "edit_note",
        "file": format!("{folder}/{of}"),
        "guid": note,
        "status": "resolved",
        "comment": text,
        "author": "Sikkatu",
    });
    match cad.call(&ask) {
        // Before 1.5.0 a note could be closed, and not answered.
        Err(Trouble::Old) => {
            ask["op"] = "resolve_note".into();
            cad.call(&ask).map(|_| ())
        }
        // The user has taken it away meanwhile.
        Err(Trouble::Other(404, _)) => Ok(()),
        done => done.map(|_| ()),
    }
}

// ---------------------------------------------------------------- the operation

/// Whether SikkatuCAD has something for the project `root` that `edits.fetch` would bring; none
/// when it does not answer. `link` is the file of this machine.
pub fn has_news(root: &Path, link: Option<&Path>) -> Option<bool> {
    let cad = cad_of(OP, root, link).ok()??;
    let folder = folder_of(root, &model_of(root).ok()?);
    let there = cad.files(&folder).ok()?;
    let files = of_the_user(&there).iter().any(|c| !c.is_here(root));
    Some(files || kept(root)["of"].as_str().unwrap_or("") != noted(&there).1)
}

/// The call that brings it for the server, which has seen that it is there.
pub fn fetch(project: &str) -> Call {
    let mut call = Call::new(OP);
    call.project = Some(project.to_string());
    call.reason = Some(words("came", &[]));
    call
}

/// `edits.fetch`: what the user made in SikkatuCAD comes into the project.
fn edits_fetch(model: &mut Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    if ctx.replay {
        return Ok(json!({}));
    }
    let Some(cad) = cad_of(OP, ctx.root, ctx.cad)? else {
        return Ok(not_linked());
    };
    let folder = folder_of(ctx.root, model);
    let mut fetched = Vec::new();
    let mut already = 0;
    let mut open = notes(ctx.root);
    let mut bring = || -> Put {
        let there = match cad.files(&folder) {
            Ok(there) => there,
            Err(t) => return Ok(Err(t)),
        };
        for c in of_the_user(&there) {
            if c.is_here(ctx.root) {
                already += 1;
                continue;
            }
            let bytes = match cad.get(&folder, &c.from, c.most) {
                // The user has saved it again meanwhile: the next call brings it.
                Ok(bytes) if sha256_hex(&bytes) != c.sha256 => continue,
                Ok(bytes) => bytes,
                Err(t) => return Ok(Err(t)),
            };
            if ctx.touches_files() {
                if let Err(t) = c.put(&cad, &folder, &bytes, ctx.root)? {
                    return Ok(Err(t));
                }
            }
            fetched.push(json!({
                "what": c.what,
                "file": c.to,
                "from": c.from,
                "bytes": bytes.len(),
                "sha256": c.sha256,
            }));
        }
        let (models, of) = noted(&there);
        if kept(ctx.root)["of"].as_str().unwrap_or("") != of {
            let ids = ids_seen(model, as_it_stands(ctx.root, model).as_ref());
            open = match read_notes(&cad, &folder, &models, &ids) {
                Ok(notes) => notes,
                Err(t) => return Ok(Err(t)),
            };
            if ctx.touches_files() {
                let text = json!({"of": of, "notes": open}).to_string();
                write_file(ctx.root, NOTES, text.as_bytes())?;
            }
        }
        Ok(Ok(()))
    };
    let trouble = bring()?.err();
    let Changes {
        changes,
        more_changes,
        repeat,
    } = changes(ctx.root, model);
    let mut out = json!({
        "folder": folder,
        "fetched": fetched,
        "already": already,
        "changes": changes,
        "repeat": repeat,
        "notes": open,
        "findings": trouble.iter().map(|t| unreachable(&cad, t)).collect::<Vec<_>>(),
    });
    if more_changes > 0 {
        out["more_changes"] = more_changes.into();
    }
    Ok(out)
}

/// The files of the user in `inputs/` that nobody has read yet: the sketch and the answers, from
/// SikkatuCAD or put there by hand.
pub fn unread(root: &Path) -> Vec<Value> {
    let mut out = Vec::new();
    let all = fs::read_dir(root.join("inputs")).into_iter().flatten();
    let mut names: Vec<String> = all
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    for name in names {
        let what = match name.as_str() {
            "sketch.dxf" => Made::Sketch,
            n if n.ends_with(".answer.json") => Made::Answer,
            _ => continue,
        };
        let file = format!("inputs/{name}");
        let Ok(bytes) = fs::read(root.join(&file)) else {
            continue;
        };
        let sha256 = sha256_hex(&bytes);
        if blob_path(root, &sha256).is_file() {
            continue;
        }
        let mut one = json!({"what": what, "file": file, "sha256": sha256});
        if what == Made::Answer {
            let answer = parsed(&bytes);
            one["choice"] = answer["choice"].clone();
            one["notes"] = answer["notes"].as_array().map_or(0, Vec::len).into();
        }
        out.push(one);
    }
    out
}

/// The operation of this module.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 7,
        kind: Kind::Write(edits_fetch),
        args: parse_args::<NoArgs>,
        schema: schema_of::<NoArgs>,
        prepare: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_owns_what_he_made_there() {
        for his in [
            "model.edited.ifc",
            "model.edited-12.ifc",
            "model.edited.json",
            "a1.edited.dxf",
            "sketch.dxf",
            "variants.answer.json",
            "model.bcf",
        ] {
            assert!(is_users(his), "{his}");
        }
        for ours in [
            "model.ifc",
            "model.loads.json",
            "variants.dxf",
            "folder.json",
            "model.edited-x.ifc",
            "edited.ifc",
        ] {
            assert!(!is_users(ours), "{ours}");
        }
        assert_eq!(edited("model.edited-2.ifc"), Some(("model", "ifc")));
    }
}
