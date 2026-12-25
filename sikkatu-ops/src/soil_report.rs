// SPDX-License-Identifier: AGPL-3.0-or-later
//! `geology.read` (PR 3.9): the PDF of a site investigation report read by the language model
//! into a draft of the transfer, `inputs/geology.draft.json`, and what to ask the user of it.
//! What a request says and what its answers come to is `sikkatu-brief`'s (`geology_ask`,
//! `geology_read`); here is how the reading goes (parted from `inputs` in PR 6.9).
//!
//! * The report is read twice. The second reading passes over the pages of text on which the
//!   first found nothing and which have no table: there is nothing to compare there. What is on
//!   a picture nobody can know beforehand, so a scan is always read twice.
//! * So is every row of a table: those a reading passed over it is asked for once more, by
//!   themselves. Of what is read once all the same the user is told.
//! * An answer that had no room or was no answer in the form asked for is asked for again in
//!   two halves, one that did not come once more. What is not read even so is told to the user
//!   with its pages, and the rest goes on without it; when more is lost than read, the call is
//!   refused.
//! * All answers are kept in the project: the same call made again asks only for what is
//!   missing.
//! * The model of the project does not change, so a line repeated from the journal has nothing
//!   to do here.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::geology;
use sikkatu_brief::geology_ask::{self as ask, Part, Room};
use sikkatu_brief::geology_read::{self as read, Answer, Lost, PageText, Reading, Which};
use sikkatu_brief::pdf::{self, Page, Pdf};
use sikkatu_llm::{Ask, Image, LlmError};
use sikkatu_model::{sha256_hex, Project, Sha256Hex};

use crate::call::{CallError, LlmMode};
use crate::inputs::{
    file_name, input_path, internal, load, put_blob, read_input, write_file, DRAFT_FILE, PAGES_MAX,
    PDF_MAX,
};
use crate::llm::call_error;
use crate::ops::op_failed;
use crate::registry::{typed, Args, ArgsError, OpCtx};
use crate::staging::adopt;

const OP: &str = "geology.read";
/// So many rows make a table that the second reading looks at, whatever the first found.
const TABLE_ROWS: usize = 3;
/// A draft longer than this, bytes, stays in its file: the answer tells what is in it.
const DRAFT_SHOWN: usize = 12_000;

/// `geology.read {file?, blob?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeologyReadArgs {
    /// The PDF of the report inside `inputs/` of the project (`inputs/geology/report.pdf`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The PDF as a blob: of `inputs/blobs/`, or sent to the server before the call
    /// (`POST /blobs`). Sikkatu names the blob of `file` itself before the call is
    /// journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
}

impl Args for GeologyReadArgs {
    fn check(&self) -> Result<(), ArgsError> {
        match (&self.file, &self.blob) {
            (None, None) => Err(ArgsError::new("/file", "arg-missing")),
            (Some(f), _) => input_path(f).map(|_| ()),
            _ => Ok(()),
        }
    }
}

/// The bytes of the PDF become a blob named in the arguments.
pub(crate) fn prepare(args: &Value, root: &std::path::Path) -> Result<Value, CallError> {
    let mut a: GeologyReadArgs = typed(args)?;
    match (&a.blob, &a.file) {
        (Some(sha), _) => adopt(OP, root, sha, PDF_MAX)?,
        (None, Some(f)) => {
            let bytes = read_input(OP, root, f, PDF_MAX)?;
            a.blob = Some(put_blob(root, &bytes)?);
        }
        (None, None) => {}
    }
    serde_json::to_value(a).map_err(internal)
}

/// A report being read.
struct Reader<'a> {
    ctx: &'a OpCtx<'a>,
    doc: &'a Pdf,
    /// The SHA-256 of the PDF: its pictures are named by it.
    sha: String,
    shown: &'a [PageText],
    /// The requests made so far, and how many there will be as it looks now.
    requests: usize,
    expected: usize,
    /// Why the last of the lost pages were lost.
    why: Option<LlmError>,
}

impl Reader<'_> {
    /// The answers to `parts`, in the order of the pages, and the pages not all of which could
    /// be read. The pages of text come first: a report without its pictures is one still.
    fn read(
        &mut self,
        which: Which,
        parts: Vec<Part>,
    ) -> Result<(Vec<Answer>, BTreeSet<u32>), CallError> {
        let (scans, texts) = parts.into_iter().partition(|p: &Part| p.scan);
        let (mut answers, mut lost) = self.read_alike(which, texts, false)?;
        let (more, also) = self.read_alike(which, scans, true)?;
        answers.extend(more);
        lost.extend(also);
        answers.sort_by_key(|a| (a.part.pages.iter().min().copied(), a.part.lines.clone()));
        Ok((answers, lost))
    }

    /// The same of `parts` that are all text or all pictures, in no order. When the model goes
    /// away in the middle, the call is refused, unless it can do without them (`dispensable`).
    fn read_alike(
        &mut self,
        which: Which,
        parts: Vec<Part>,
        dispensable: bool,
    ) -> Result<(Vec<Answer>, BTreeSet<u32>), CallError> {
        let mut answers: Vec<Answer> = Vec::new();
        let mut lost = BTreeSet::new();
        // The parts to ask for, those behind `fresh` for the second time.
        let (mut waiting, mut fresh) = (parts, usize::MAX);
        while !waiting.is_empty() {
            let (mut cut, mut again) = (Vec::new(), Vec::new());
            let (mut wrong, mut unsent) = (0, 0);
            let asked = waiting.len();
            let got = self.ask(which, &waiting, dispensable)?;
            for (i, (part, answer)) in waiting.into_iter().zip(got).enumerate() {
                let e = match answer {
                    Ok(reading) => {
                        answers.push(Answer { part, reading });
                        continue;
                    }
                    Err(e) => self.why.insert(e),
                };
                let halves = match e {
                    LlmError::NoAnswer { .. } if i < fresh => {
                        again.push(part);
                        continue;
                    }
                    LlmError::Truncated { .. } => match ask::halves(&part, self.shown) {
                        // It may have broken off for a reason of its own.
                        None if i < fresh => {
                            again.push(part);
                            continue;
                        }
                        halves => halves,
                    },
                    // What is wrong with the answer to one page is wrong with it in pieces too.
                    LlmError::InvalidOutput { .. } | LlmError::Refused { .. } => {
                        wrong += 1;
                        let several = part.pages.len() > 1;
                        several.then(|| ask::halves(&part, self.shown)).flatten()
                    }
                    LlmError::Unsent { .. } => {
                        unsent += 1;
                        None
                    }
                    _ => None,
                };
                match halves {
                    Some(two) => cut.extend(two),
                    None => lost.extend(part.pages),
                }
            }
            // Not one answer came, or not one in the form asked for: a model out of reach is
            // not there the next moment either, and the form is not learnt by being asked.
            if answers.is_empty() && (again.len() + unsent == asked || wrong == asked) {
                let left = cut.drain(..).chain(again.drain(..));
                lost.extend(left.flat_map(|p: Part| p.pages));
            }
            fresh = cut.len();
            self.expected += cut.len() + again.len();
            waiting = cut;
            waiting.append(&mut again);
        }
        Ok((answers, lost))
    }

    /// Asks for `parts` and tells how much there is to do.
    fn ask(
        &mut self,
        which: Which,
        parts: &[Part],
        dispensable: bool,
    ) -> Result<Vec<Result<Reading, LlmError>>, CallError> {
        let (doc, shown) = (self.doc, self.shown);
        let request = |part: &Part| {
            // The picture is made when the request goes: a record names it by the PDF and page.
            let picture = |page: &u32| Image {
                media_type: "image/jpeg".to_string(),
                id: ask::image_id(&self.sha, *page),
                bytes: Vec::new(),
            };
            let picture = part.pages.first().filter(|_| part.scan).map(picture);
            ask::request(which, part, shown, picture).map_err(|e| call_error(OP, e))
        };
        let requests = parts.iter().map(request).collect::<Result<Vec<_>, _>>()?;
        let of: Vec<_> = parts
            .iter()
            .map(|part| {
                let page = part.pages[0] as usize - 1;
                (
                    move |_: &str| doc.image(page).map_err(|e| e.0),
                    move |v: &mut Value| ask::mend(v, part, shown),
                    move |v: &Value| ask::answer_problems(v, part),
                )
            })
            .collect();
        let asks: Vec<Ask> = requests
            .into_iter()
            .zip(&of)
            .map(|(req, (draw, mend, check))| Ask {
                req,
                draw,
                mend,
                check,
            })
            .collect();
        self.ctx.llm.to_make(self.expected);
        let llm = self.ctx.llm;
        let got = llm.structured_all::<Reading>(OP, &asks, dispensable)?;
        self.requests += got.len();
        Ok(got.into_iter().map(|r| r.map(|s| s.value)).collect())
    }
}

/// Reads the PDF of a report twice with the language model: the draft of the transfer goes to
/// `inputs/geology.draft.json`, the answer tells what is in it and what the user is to be
/// asked. The model of the project does not change.
pub(crate) fn geology_read(
    _model: &mut Project,
    args: &Value,
    ctx: &OpCtx,
) -> Result<Value, CallError> {
    let a: GeologyReadArgs = typed(args)?;
    if ctx.replay {
        return Ok(Value::Null);
    }
    if *ctx.llm.mode() == LlmMode::Off {
        return Err(call_error(OP, LlmError::Off));
    }
    // Why the model cannot answer (a live model in a dry run, a broken llm.json) is
    // said before the pages are read.
    ctx.llm.ready()?;
    let bytes = load(OP, ctx, a.file.as_deref(), a.blob.as_ref(), PDF_MAX)?;
    let file = file_name(a.file.as_deref(), a.blob.as_ref());
    let bad = |e: pdf::PdfError| op_failed(OP, "pdf-invalid", &[("detail", e.0)]);
    let doc = pdf::open(&bytes).map_err(bad)?;
    if doc.page_count() > PAGES_MAX {
        let (pages, max) = (doc.page_count().to_string(), PAGES_MAX.to_string());
        let of = [("pages", pages), ("max", max)];
        return Err(op_failed(OP, "pdf-too-long", &of));
    }
    let pages = doc.pages().map_err(bad)?;
    let scans: BTreeSet<u32> = pages
        .iter()
        .filter(|p| p.scan())
        .map(|p| p.number)
        .collect();
    let pictures = match ctx.llm.sees()? {
        true => BTreeSet::new(),
        false => scans.clone(),
    };
    if pictures.len() == pages.len() {
        return Err(op_failed(OP, "pdf-pictures", &[]));
    }
    let (shown, flags) = read::shown_pages(&pages);
    let room = Room::of(ctx.llm.room(ask::TASK, ask::MAX_TOKENS)?);
    let sha = sha256_hex(&bytes);
    let mut reader = Reader {
        ctx,
        doc: &doc,
        sha: sha.as_str().to_string(),
        shown: &shown,
        requests: 0,
        expected: 0,
        why: None,
    };
    let given: Vec<&Page> = pages
        .iter()
        .filter(|p| !pictures.contains(&p.number))
        .collect();
    let parts = |which, of: &[&Page]| ask::parts(of.iter().copied(), which, room);
    let once = parts(Which::A, &given);
    reader.expected = 2 * once.len();
    let (mut first, first_lost) = reader.read(Which::A, once)?;
    // Where there is text, that is what counts.
    let only_scans = given.iter().all(|p| p.scan());
    let counts: Vec<u32> = given
        .iter()
        .filter(|p| only_scans || !p.scan())
        .map(|p| p.number)
        .collect();
    let gone = counts.iter().filter(|n| first_lost.contains(n)).count();
    if gone * 2 > counts.len() {
        let e = reader.why.take().expect("the pages were lost to something");
        return Err(call_error(OP, e));
    }
    // Pictures of which not one could be looked at are not shown a second time.
    let dark: BTreeSet<u32> = match scans.is_subset(&first_lost) {
        true => scans.clone(),
        false => BTreeSet::new(),
    };
    let found = |n: u32| {
        let mut of = first.iter().filter(|a| a.part.pages.contains(&n));
        of.any(|a| ask::says_of(&a.reading, n))
    };
    let again: Vec<&Page> = given
        .into_iter()
        .filter(|p| !dark.contains(&p.number))
        .filter(|p| {
            let table = p.scan() || ask::rows_of(&p.lines) >= TABLE_ROWS;
            table || first_lost.contains(&p.number) || found(p.number)
        })
        .collect();
    let twice = parts(Which::B, &again);
    reader.expected = reader.requests + twice.len();
    let (mut second, mut second_lost) = reader.read(Which::B, twice)?;
    second_lost.extend(dark);
    // Rows between those that were taken are looked at once more by themselves, so that these
    // too are read twice; pages that could not be read have had their second time.
    let missed = |own: &[Answer], other: &[Answer], lost: &BTreeSet<u32>| {
        let all = ask::missed(&shown, own, other).into_iter();
        let read = all.filter(|p| !lost.contains(&p.pages[0]));
        read.take(ask::MISSED_MAX).collect::<Vec<Part>>()
    };
    let of_first = missed(&first, &second, &first_lost);
    let of_second = missed(&second, &first, &second_lost);
    reader.expected = reader.requests + of_first.len() + of_second.len();
    first.extend(reader.read_alike(Which::A, of_first, true)?.0);
    second.extend(reader.read_alike(Which::B, of_second, true)?.0);
    let lost = Lost {
        first: first_lost,
        second: second_lost,
        pictures,
        once: ask::read_once(&shown, [&first, &second]),
        rows: ask::rows_left(&shown, [&first, &second]),
    };
    let outcome = read::assemble(&file, &shown, &first, &second, &lost);
    let findings = geology::check(&outcome.draft);
    let text = serde_json::to_string_pretty(&outcome.draft).map_err(internal)? + "\n";
    if ctx.touches_files() {
        write_file(ctx.root, DRAFT_FILE, text.as_bytes())?;
    }
    let mut out = json!({
        "file": file,
        "sha256": sha.as_str(),
        "pages": pages.len(),
        "scans": scans,
        "requests": reader.requests,
        "settled": outcome.settled,
        "draft_file": DRAFT_FILE,
        "draft_sha256": sha256_hex(text.as_bytes()).as_str(),
        "summary": read::summary(&outcome.draft),
        "discrepancies": outcome.discrepancies,
        "findings": findings,
    });
    let short = serde_json::to_string(&outcome.draft).map_err(internal)?;
    if short.len() <= DRAFT_SHOWN {
        out["draft"] = json!(outcome.draft);
    }
    // Instructions found in the report reached the model only flagged; the user is told.
    if !flags.is_empty() {
        out["flagged"] = json!(flags);
    }
    Ok(out)
}
