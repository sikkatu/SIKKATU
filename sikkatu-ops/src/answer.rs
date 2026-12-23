// SPDX-License-Identifier: AGPL-3.0-or-later
//! `answer.read {file?, data?, blob?}` (PR 3.18): what the user answered on the sheet of
//! the variants in SikkatuCAD. The user opens `variants.dxf` of a run there, gives the
//! variants marks from 1 to 5, chooses one and writes remarks, also at places of the plan;
//! SikkatuCAD writes that beside the sheet as `variants.answer.json` (`sikkatucad-answer`,
//! version 1, `docs/API.md` of SikkatuCAD).
//!
//! The model does not change: the answer becomes a blob the journal line names, so the
//! marks and the remarks stay in the project, and the operation tells what to do with
//! them. `apply` has the arguments of `plan.apply` for the variant chosen, while the run
//! is still made for the brief as it stands (else `stale`). `notes` name the storey and
//! the room each remark stands in and its point in the plan, `words` are the user's own
//! words line by line, for `brief.parse` when no variant is chosen.
//!
//! The name of a run is a hash of its variants, so the choice holds whatever became of the
//! file of the sheet: a sheet changed since (`sheet` is `other`) only leaves the remarks
//! without a point, with the storey and the room SikkatuCAD named. A file that is no
//! answer, one of another version, or to a sheet this project does not have is
//! `op-failed` (`answer-invalid`, `answer-version`, `answer-run-missing`). Fields that are
//! not known are passed over.

use std::fs;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sikkatu_docs::sheet;
use sikkatu_model::{sha256_hex, Project, Sha256Hex};

use crate::call::{CallCode, CallError};
use crate::inputs::{input_path, load, put_blob, read_input};
use crate::journal::Effect;
use crate::ops::op_failed;
use crate::plan::{run_name_ok, PlanMadeFrom, SHEET_FILE};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};

const OP: &str = "answer.read";
/// The largest file of an answer, bytes.
pub const ANSWER_MAX: u64 = 256 * 1024;
/// The most bytes of `words`: what `brief.parse` takes in one call.
pub const WORDS_MAX: usize = crate::brief::TEXT_MAX;
/// What an answer calls itself, and the version this program reads.
pub const FORMAT: &str = "sikkatucad-answer";
pub const VERSION: u64 = 1;

/// `answer.read {file?, data?, blob?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnswerReadArgs {
    /// The file inside `inputs/`, usually `inputs/variants.answer.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The answer itself, when an agent took it from SikkatuCAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Map<String, Value>>,
    /// The bytes of an answer read before (`inputs/blobs/`), or sent to the server before
    /// the call (`POST /blobs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
}

impl Args for AnswerReadArgs {
    fn check(&self) -> Result<(), ArgsError> {
        match (&self.file, &self.data, &self.blob) {
            (None, None, None) => Err(ArgsError::new("/file", "arg-missing")),
            (Some(f), _, _) => input_path(f).map(|_| ()),
            _ => Ok(()),
        }
    }
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// `file` or `data` becomes a blob named in the arguments.
fn prepare(args: &Value, root: &std::path::Path) -> Result<Value, CallError> {
    let mut a: AnswerReadArgs = typed(args)?;
    if let Some(sha) = &a.blob {
        crate::staging::adopt(OP, root, sha, ANSWER_MAX)?;
    } else {
        let bytes = match (&a.file, a.data.take()) {
            (_, Some(d)) => serde_json::to_vec_pretty(&d).map_err(internal)?,
            (Some(f), None) => read_input(OP, root, f, ANSWER_MAX)?,
            (None, None) => return serde_json::to_value(a).map_err(internal),
        };
        a.blob = Some(put_blob(root, &bytes)?);
    }
    a.data = None;
    serde_json::to_value(a).map_err(internal)
}

/// The file as SikkatuCAD writes it; what is not here is passed over.
#[derive(Deserialize)]
struct File {
    sheet: SheetOf,
    run: String,
    choice: Option<String>,
    variants: Vec<Mark>,
    #[serde(default)]
    notes: Vec<Note>,
    #[serde(default)]
    language: String,
    #[serde(default)]
    time: String,
}

#[derive(Deserialize)]
struct SheetOf {
    #[serde(default)]
    sha256: String,
}

#[derive(Deserialize)]
struct Mark {
    id: String,
    score: Option<i64>,
    remark: Option<String>,
}

#[derive(Deserialize)]
struct Note {
    variant: String,
    storey: Option<i64>,
    near: Option<String>,
    at: Option<[f64; 2]>,
    text: String,
}

fn invalid(detail: impl std::fmt::Display) -> CallError {
    op_failed(OP, "answer-invalid", &[("detail", detail.to_string())])
}

fn parse(bytes: &[u8]) -> Result<File, CallError> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let v: Value = serde_json::from_slice(bytes).map_err(invalid)?;
    if v["format"] != FORMAT {
        return Err(invalid(format!("/format: {}", v["format"])));
    }
    if v["version"] != VERSION {
        return Err(op_failed(
            OP,
            "answer-version",
            &[
                ("version", v["version"].to_string()),
                ("known", VERSION.to_string()),
            ],
        ));
    }
    let f: File = serde_path_to_error::deserialize(v)
        .map_err(|e| invalid(format!("{}: {}", e.path(), e.inner())))?;
    if !run_name_ok(&f.run) {
        return Err(invalid(format!("/run: {}", f.run)));
    }
    if let Some(m) = f
        .variants
        .iter()
        .find(|m| m.score.is_some_and(|s| !(1..=5).contains(&s)))
    {
        return Err(invalid(format!("/variants/{}/score", m.id)));
    }
    Ok(f)
}

/// The first number in the name of a storey, as SikkatuCAD reads it off the sheet.
fn number_in(name: &str) -> Option<i64> {
    let from = name.find(|c: char| c.is_ascii_digit())?;
    let digits: String = name[from..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn said(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn answer_read(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: AnswerReadArgs = typed(args)?;
    let bytes = match (&a.blob, &a.data) {
        // A dry run keeps no blob.
        (None, Some(d)) => serde_json::to_vec_pretty(d).map_err(internal)?,
        _ => load(OP, ctx, a.file.as_deref(), a.blob.as_ref(), ANSWER_MAX)?,
    };
    let f = parse(&bytes)?;
    let dir = ctx.root.join("runs").join(&f.run);
    let missing = || op_failed(OP, "answer-run-missing", &[("run", f.run.clone())]);
    let text = fs::read_to_string(dir.join("candidates.json")).map_err(|_| missing())?;
    let run: Value = serde_json::from_str(&text).map_err(|_| missing())?;
    let has = |id: &str| {
        run["candidates"]
            .as_array()
            .is_some_and(|c| c.iter().any(|c| c["id"] == id))
    };
    let named = f
        .variants
        .iter()
        .map(|m| &m.id)
        .chain(&f.choice)
        .chain(f.notes.iter().map(|n| &n.variant));
    for id in named {
        if !has(id) {
            return Err(invalid(format!("{}: {id}", f.run)));
        }
    }
    // The places are points of the sheet as this program draws it: they are read only off
    // the sheet it wrote.
    let same =
        fs::read(dir.join(SHEET_FILE)).is_ok_and(|b| sha256_hex(&b).as_str() == f.sheet.sha256);
    let program = &model.brief.program;
    let notes: Vec<Value> = f
        .notes
        .iter()
        .filter(|n| !n.text.trim().is_empty())
        .map(|n| {
            let mut v = json!({
                "variant": n.variant,
                "storey": n.storey,
                "near": said(&n.near),
                "text": n.text.trim(),
            });
            let place =
                n.at.filter(|_| same)
                    .and_then(|at| sheet::place(&run, at))
                    .filter(|p| {
                        // SikkatuCAD names the storey by the number in its caption.
                        let storey = number_in(&p.level_name);
                        p.variant == n.variant
                            && (storey.is_none() || n.storey.is_none_or(|s| Some(s) == storey))
                    });
            if let Some(p) = place {
                v["level"] = json!(p.level_name);
                v["at_mm"] = json!([p.x, p.y]);
                if let Some((id, name)) = p.room {
                    v["room"] = json!(name);
                    // The rooms of the program keep their ids in the plan; the others
                    // take new ones when the variant is applied.
                    if program.iter().any(|r| r.id.as_str() == id) {
                        v["room_id"] = json!(id);
                    }
                }
            }
            v
        })
        .collect();
    let marks: Vec<Value> = f
        .variants
        .iter()
        .map(|m| json!({"id": m.id, "score": m.score, "remark": said(&m.remark)}))
        .collect();
    // The user's own words: of the variant chosen, or of all of them.
    let ours = |id: &str| f.choice.as_deref().is_none_or(|c| c == id);
    let lines = f
        .variants
        .iter()
        .filter(|m| ours(&m.id))
        .filter_map(|m| said(&m.remark).map(str::to_string))
        .chain(
            notes
                .iter()
                .filter(|n| ours(n["variant"].as_str().unwrap_or("")))
                .map(|n| {
                    let text = n["text"].as_str().unwrap_or("");
                    match n["room"].as_str().or(n["near"].as_str()) {
                        Some(room) => format!("{room}: {text}"),
                        None => text.to_string(),
                    }
                }),
        );
    let (mut words, mut left) = (String::new(), 0usize);
    for l in lines {
        if words.len() + l.len() + 1 > WORDS_MAX {
            left += 1;
            continue;
        }
        if !words.is_empty() {
            words.push('\n');
        }
        words.push_str(&l);
    }
    let stale = !PlanMadeFrom::of(model)?.fits(&run);
    let mut out = json!({
        "file": a.file,
        "sha256": sha256_hex(&bytes).as_str(),
        "run": f.run,
        "sheet": if same { "same" } else { "other" },
        "stale": stale,
        "choice": f.choice,
        "variants": marks,
        "notes": notes,
        "words": words,
        "language": f.language,
        "time": f.time,
    });
    if left > 0 {
        out["words_left"] = json!(left);
    }
    if let Some(c) = f.choice.as_ref().filter(|_| !stale) {
        out["apply"] = json!({"run": f.run, "candidate": c});
    }
    Ok(out)
}

/// The operation, for the catalog.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Additive),
        llm: LlmUse::None,
        agent: true,
        phase: 3,
        kind: Kind::Write(answer_read),
        args: parse_args::<AnswerReadArgs>,
        schema: schema_of::<AnswerReadArgs>,
        prepare: Some(prepare),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_of_a_storey() {
        assert_eq!(number_in("Storey 2"), Some(2));
        assert_eq!(number_in("12-13"), Some(12));
        assert_eq!(number_in("Attic"), None);
    }
}
