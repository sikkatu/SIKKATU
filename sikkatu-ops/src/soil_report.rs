// SPDX-License-Identifier: AGPL-3.0-or-later
//! `geology.read` (PR 3.9): the PDF of a site investigation report read by the language model
//! into a draft of the transfer, `inputs/geology.draft.json`, and what to ask the user of it.
//! What a request says and what its answers come to is `sikkatu-brief`'s (`geology_ask`,
//! `geology_read`); here is how the reading goes (parted from `inputs` in PR 6.9).
//!
//! * The tables of the text the program reads itself: it knows where their words stand, and a
//!   model that writes out four hundred numbers is slow and takes a cell for its neighbour now
//!   and then. The model is asked what the columns are (`geology_tables`), about all tables with
//!   the same heading at once, and what the text between the tables says (`geology_text`).
//! * Both are asked twice, in other words and from the other end, all of it at once. Where the
//!   two do not name a table alike they are asked once more, each other's answer before them,
//!   and the most of the answers count for each thing by itself; what no two of five answers
//!   say alike is written out row by row.
//! * So are the tables whose columns do not tell what is in them, and the pages that are
//!   pictures: these the model reads itself, twice as well (`geology_ask`); a picture on which
//!   the first reading finds nothing, a photo or a map, is not looked at again. Every row
//!   between those it has taken that it passed over it is asked for once more.
//! * Reports are not alike. Where nothing has been learnt of what a borehole went through, its
//!   log is drawn in a way the program does not understand, or put in as a picture: these pages
//!   the model reads itself, and in a report that has said all in its text nobody waits for it.
//! * An answer that had no room or was no answer in the form asked for is asked for again in
//!   two halves, one that did not come once more. What is not read even so is told to the user
//!   with its pages, and the rest goes on without it; when more is lost than read, the call is
//!   refused.
//! * A model that thinks before it writes may use up its limit before the first word. Asking it
//!   less at a time does not help much: when that happens to half of the questions, the call is
//!   refused at once, and the user is told what limit it needs.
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
use sikkatu_brief::geology_tables::{self as tables, Named, Tables};
use sikkatu_brief::geology_text::{self as text, Text};
use sikkatu_brief::pdf::{self, Page, Pdf};
use sikkatu_llm::{Ask, Image, LlmError, Problem, Request};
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
/// A draft longer than this, bytes, stays in its file: the answer tells what is in it.
const DRAFT_SHOWN: usize = 12_000;
/// A page that is a picture has no more lines of its own than this: its number, a title.
const FOOT: usize = 3;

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

/// A question about a report.
#[derive(Clone, Debug)]
enum Want {
    /// Rows of a page, or a page that is a picture, to be written out.
    Rows(Which, Part),
    /// What the text says.
    Words(Which, Text),
    /// What the columns of some kinds of tables are.
    Columns(Which, Vec<usize>),
    /// The same of kinds that two answers have named otherwise than one another.
    Again(Vec<usize>, Box<[Named; 2]>),
}

/// What a question brought.
enum Got {
    Read(Which, Box<Answer>),
    Named(Option<Which>, Named),
    /// Nothing came of it, even in halves.
    Lost(Want),
}

/// A report being read.
struct Reader<'a> {
    ctx: &'a OpCtx<'a>,
    doc: &'a Pdf,
    /// The SHA-256 of the PDF: its pictures are named by it.
    sha: String,
    shown: &'a [PageText],
    tables: &'a Tables,
    /// The requests made so far, and how many there will be as it looks now.
    requests: usize,
    expected: usize,
    /// Why the last of the lost pages were lost, and whether for any the model had no room to
    /// write a word.
    why: Option<LlmError>,
    wordless: Option<LlmError>,
}

impl Reader<'_> {
    /// The pages a question is about.
    fn pages(&self, want: &Want) -> BTreeSet<u32> {
        match want {
            Want::Rows(_, part) => part.pages.iter().copied().collect(),
            Want::Words(_, text) => text.numbers().into_iter().collect(),
            Want::Columns(_, kinds) | Want::Again(kinds, _) => self.tables.pages(kinds),
        }
    }

    /// The question in two halves; none when there is nothing to part.
    fn halves(&self, want: &Want) -> Option<[Want; 2]> {
        let kinds = |all: &[usize]| {
            let (a, b) = all.split_at(all.len().div_ceil(2));
            (!b.is_empty()).then(|| [a.to_vec(), b.to_vec()])
        };
        match want {
            Want::Rows(which, part) => {
                let two = ask::halves(part, self.shown)?;
                Some(two.map(|p| Want::Rows(*which, p)))
            }
            Want::Words(which, text) => Some(text.halves()?.map(|t| Want::Words(*which, t))),
            Want::Columns(which, all) => Some(kinds(all)?.map(|k| Want::Columns(*which, k))),
            Want::Again(all, said) => Some(kinds(all)?.map(|k| Want::Again(k, said.clone()))),
        }
    }

    /// How many things the question is about: one cannot be parted by them.
    fn several(want: &Want) -> bool {
        match want {
            Want::Rows(_, part) => part.pages.len() > 1,
            Want::Words(_, text) => text.pages.len() > 1,
            Want::Columns(_, kinds) | Want::Again(kinds, _) => kinds.len() > 1,
        }
    }

    /// What `wants` bring. When the model goes away in the middle, the call is refused, unless
    /// it can do without them (`dispensable`).
    fn all(&mut self, wants: Vec<Want>, dispensable: bool) -> Result<Vec<Got>, CallError> {
        let mut out: Vec<Got> = Vec::new();
        // The questions to ask, those behind `fresh` for the second time.
        let (mut waiting, mut fresh) = (wants, usize::MAX);
        while !waiting.is_empty() {
            let (mut cut, mut again) = (Vec::new(), Vec::new());
            let (mut wrong, mut unsent, mut wordless, mut good) = (0, 0, 0, 0);
            let asked = waiting.len();
            let got = self.ask(&waiting, dispensable)?;
            for (i, (want, answer)) in waiting.into_iter().zip(got).enumerate() {
                let e = match answer.and_then(|v| self.understood(&want, v)) {
                    Ok(one) => {
                        good += 1;
                        out.push(one);
                        continue;
                    }
                    Err(e) => self.why.insert(e),
                };
                let halves = match e {
                    LlmError::NoAnswer { .. } if i < fresh => {
                        again.push(want);
                        continue;
                    }
                    LlmError::Truncated { .. } | LlmError::NoRoom { .. } => {
                        if matches!(e, LlmError::NoRoom { .. }) {
                            wordless += 1;
                            self.wordless = Some(e.clone());
                        }
                        match self.halves(&want) {
                            // It may have broken off for a reason of its own.
                            None if i < fresh => {
                                again.push(want);
                                continue;
                            }
                            halves => halves,
                        }
                    }
                    // What is wrong with the answer to one page is wrong with it in pieces too.
                    LlmError::InvalidOutput { .. } | LlmError::Refused { .. } => {
                        wrong += 1;
                        Reader::several(&want).then(|| self.halves(&want)).flatten()
                    }
                    LlmError::Unsent { .. } => {
                        unsent += 1;
                        None
                    }
                    _ => None,
                };
                match halves {
                    Some(two) => cut.extend(two),
                    None => out.push(Got::Lost(want)),
                }
            }
            // Not one answer came, or not one in the form asked for: a model out of reach is
            // not there the next moment either, and the form is not learnt by being asked. One
            // that has no room to answer in has none for less either.
            let gone = good == 0 && (again.len() + unsent == asked || wrong == asked);
            if gone || wordless * 2 >= asked.max(2) {
                out.extend(cut.drain(..).chain(again.drain(..)).map(Got::Lost));
            }
            fresh = cut.len();
            self.expected += cut.len() + again.len();
            waiting = cut;
            waiting.append(&mut again);
        }
        Ok(out)
    }

    /// The answer `v` to `want` as what it is.
    fn understood(&self, want: &Want, v: Value) -> Result<Got, LlmError> {
        let bad = |e: serde_json::Error| LlmError::InvalidOutput {
            problems: vec![Problem::new("", e.to_string())],
            attempts: 1,
        };
        let read = |v: Value| serde_json::from_value::<Reading>(v).map_err(bad);
        let named = |v: Value| serde_json::from_value::<Named>(v).map_err(bad);
        Ok(match want {
            Want::Rows(which, part) => {
                let part = part.clone();
                let reading = read(v)?;
                Got::Read(*which, Box::new(Answer { part, reading }))
            }
            Want::Words(which, text) => {
                let part = Part::text(text.numbers());
                let reading = read(v)?;
                Got::Read(*which, Box::new(Answer { part, reading }))
            }
            Want::Columns(which, kinds) => {
                Got::Named(Some(*which), named(v)?.only(kinds, self.tables))
            }
            Want::Again(kinds, _) => Got::Named(None, named(v)?.only(kinds, self.tables)),
        })
    }

    fn request(&self, want: &Want) -> Result<Request, LlmError> {
        match want {
            Want::Rows(which, part) => {
                // The picture is made when the request goes: a record names it by the PDF and
                // the page.
                let picture = |page: &u32| Image {
                    media_type: "image/jpeg".to_string(),
                    id: ask::image_id(&self.sha, *page),
                    bytes: Vec::new(),
                };
                let picture = part.pages.first().filter(|_| part.scan).map(picture);
                ask::request(*which, part, self.shown, picture)
            }
            Want::Words(which, text) => text::request(*which, text, self.tables, self.shown),
            Want::Columns(which, kinds) => self.tables.request(*which, kinds, None),
            Want::Again(kinds, said) => {
                let own = said.each_ref().map(|n| n.only(kinds, self.tables));
                let [a, b] = own.each_ref();
                self.tables.request(Which::A, kinds, Some([a, b]))
            }
        }
    }

    /// Asks the questions `wants` and tells how much there is to do.
    fn ask(
        &mut self,
        wants: &[Want],
        dispensable: bool,
    ) -> Result<Vec<Result<Value, LlmError>>, CallError> {
        let (doc, shown, tables) = (self.doc, self.shown, self.tables);
        let requests = wants.iter().map(|w| self.request(w));
        let requests = requests.collect::<Result<Vec<_>, _>>();
        let requests = requests.map_err(|e| call_error(OP, e))?;
        let of: Vec<_> = wants
            .iter()
            .map(|want| {
                let page = match want {
                    Want::Rows(_, part) => part.pages[0] as usize - 1,
                    _ => 0,
                };
                (
                    move |_: &str| doc.image(page).map_err(|e| e.0),
                    move |v: &mut Value| match want {
                        Want::Rows(_, part) => ask::mend(v, part, shown),
                        Want::Words(_, of) => text::mend(v, of, shown),
                        Want::Columns(..) | Want::Again(..) => tables::mend_named(v),
                    },
                    move |v: &Value| match want {
                        Want::Rows(_, part) => ask::answer_problems(v, part),
                        Want::Words(_, of) => ask::answer_problems(v, &Part::text(of.numbers())),
                        Want::Columns(_, kinds) | Want::Again(kinds, _) => {
                            tables::problems(v, tables, kinds)
                        }
                    },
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
        let got = llm.structured_all::<Value>(OP, &asks, dispensable)?;
        self.requests += got.len();
        Ok(got.into_iter().map(|r| r.map(|s| s.value)).collect())
    }

    /// What `rows` bring, and the pictures of the pages `sheets`: these the first reading looks at
    /// first, and the second at those on which it has found something, or that it has lost.
    fn sheets(&mut self, rows: Vec<Want>, sheets: &[u32]) -> Result<Vec<Got>, CallError> {
        let scan = |which: Which| move |n: &u32| Want::Rows(which, Part::scan(*n));
        let first: Vec<Want> = rows
            .into_iter()
            .chain(sheets.iter().map(scan(Which::A)))
            .collect();
        let mut out = self.all(first, true)?;
        let again = |got: &Got| match got {
            Got::Read(Which::A, a) if a.part.scan && ask::has_data(a) => {
                a.part.pages.first().copied()
            }
            Got::Lost(Want::Rows(Which::A, part)) if part.scan => part.pages.first().copied(),
            _ => None,
        };
        let again: Vec<u32> = out.iter().filter_map(again).collect();
        let again: Vec<Want> = again.iter().map(scan(Which::B)).collect();
        // A model that has looked at none looks at none the second time.
        let seen = |got: &Got| matches!(got, Got::Read(_, a) if a.part.scan);
        if !out.iter().any(seen) {
            out.extend(again.into_iter().map(Got::Lost));
            return Ok(out);
        }
        self.expected += again.len();
        out.extend(self.all(again, true)?);
        Ok(out)
    }

    /// The names of the columns by both readings (`said`, with what of the questions about them
    /// is lost): what they agree on, or most of the answers do when they were asked again, and
    /// the kinds that are to be read row by row.
    fn names(&mut self, said: [Named; 2]) -> Result<(Named, BTreeSet<usize>), CallError> {
        let tables = self.tables;
        let [a, b] = &said;
        let untold = [a, b].map(|n| tables::untold(n, tables));
        // What one of them has not told is as the other has it.
        let known = |n: &Named, other: &Named, lacks: &[usize]| n.with(other, lacks, tables);
        let a = known(a, b, &untold[0]);
        let b = known(b, &a, &untold[1]);
        let mut rows: BTreeSet<usize> = tables::untold(&a, tables).into_iter().collect();
        let differ: Vec<usize> = tables::differ(&a, &b, tables);
        // Both may be wrong about whose a table is: then the line over it is the other answer.
        let own = a.by_titles(tables);
        let mut doubt = tables::differ(&a, &own, tables);
        doubt.retain(|k| !differ.contains(k));
        let own = own.only(&doubt, tables);
        let mut open: Vec<usize> = differ.iter().chain(&doubt).copied().collect();
        let mut named = a.clone();
        let mut all = vec![a.clone(), b.clone(), own.clone()];
        let again = |kinds: &[usize], one: &Named, other: &Named| {
            let both = || Box::new([one.clone(), other.clone()]);
            (!kinds.is_empty()).then(|| Want::Again(kinds.to_vec(), both()))
        };
        let mut wants: Vec<Want> = [again(&differ, &a, &b), again(&doubt, &a, &own)]
            .into_iter()
            .flatten()
            .collect();
        // One more question settles most of what they do not agree on. Two more, about what it
        // does not, are few beside the rows of all those tables.
        for round in 0..2 {
            if open.is_empty() {
                break;
            }
            self.expected += wants.len();
            let mut last = Named::default();
            for one in self.all(std::mem::take(&mut wants), true)? {
                if let Got::Named(_, n) = one {
                    last.kinds.extend(n.kinds.iter().cloned());
                    last.tables.extend(n.tables.iter().cloned());
                    all.push(n);
                }
            }
            let said: Vec<&Named> = all.iter().collect();
            let (most, left) = tables::most(&said, &open, tables);
            open.retain(|k| !left.contains(k));
            named = named.with(&most, &open, tables);
            open = left;
            if round == 0 {
                // The last answer may be lost, or a part of it.
                let lost = tables::untold(&last, tables);
                let (lost, told): (Vec<usize>, Vec<usize>) =
                    open.iter().partition(|k| lost.contains(k));
                let of = [
                    again(&told, &a, &last),
                    again(&told, &last, &b),
                    again(&lost, &b, &a),
                ];
                wants = of.into_iter().flatten().collect();
            }
        }
        named = named.with(&Named::default(), &open, tables);
        rows.extend(open);
        rows.extend(named.by_rows(tables));
        Ok((named, rows))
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
    let bad = |e: pdf::PdfError| match &e.0[..] {
        pdf::LOCKED => op_failed(OP, "pdf-locked", &[]),
        _ => op_failed(OP, "pdf-invalid", &[("detail", e.0)]),
    };
    let doc = pdf::open(&bytes).map_err(bad)?;
    if doc.page_count() > PAGES_MAX {
        let (pages, max) = (doc.page_count().to_string(), PAGES_MAX.to_string());
        let of = [("pages", pages), ("max", max)];
        return Err(op_failed(OP, "pdf-too-long", &of));
    }
    let mut pages = doc.pages().map_err(bad)?;
    let sees = ctx.llm.sees()?;
    // The figures of a text that a scanner has recognized may be wrong: a model that sees
    // pictures reads the sheets with tables itself.
    let mut recognized: BTreeSet<u32> = BTreeSet::new();
    for p in pages
        .iter_mut()
        .filter(|p| p.recognized && ask::rows_of(&p.lines) > 1)
    {
        match sees {
            true => *p = Page::of_lines(p.number, Vec::new()),
            false => drop(recognized.insert(p.number)),
        }
    }
    let scans: BTreeSet<u32> = pages
        .iter()
        .filter(|p| p.scan())
        .map(|p| p.number)
        .collect();
    let pictures = if sees { BTreeSet::new() } else { scans.clone() };
    if pictures.len() == pages.len() {
        return Err(op_failed(OP, "pdf-pictures", &[]));
    }
    let (shown, flags) = read::shown_pages(&pages);
    let room = Room::of(ctx.llm.room(ask::TASK, ask::MAX_TOKENS)?);
    let sha = sha256_hex(&bytes);
    let often = text::often(&pages);
    let found = Tables::of(&pages, &shown, &often);
    let mut reader = Reader {
        ctx,
        doc: &doc,
        sha: sha.as_str().to_string(),
        shown: &shown,
        tables: &found,
        requests: 0,
        expected: 0,
        why: None,
        wordless: None,
    };
    let given: Vec<&Page> = pages
        .iter()
        .filter(|p| !pictures.contains(&p.number))
        .collect();
    // The text first: a report without its pictures is one still.
    let words = |which| text::parts(&pages, &found, &often, which).into_iter();
    let columns = |which| found.parts(which).into_iter();
    let both = [Which::A, Which::B];
    let of_text: Vec<Want> = both
        .iter()
        .flat_map(|w| {
            let words = words(*w).map(|t| Want::Words(*w, t));
            words.chain(columns(*w).map(|k| Want::Columns(*w, k)))
        })
        .collect();
    let of_scans: Vec<u32> = if sees {
        scans.iter().copied().collect()
    } else {
        Vec::new()
    };
    reader.expected = of_text.len() + of_scans.len();
    let mut answers: [Vec<Answer>; 2] = Default::default();
    let mut lost: [BTreeSet<u32>; 2] = Default::default();
    let mut said: [Named; 2] = Default::default();
    // The kinds of tables an answer about which is lost are asked of the other reading alone.
    let of = |which: Which| usize::from(which == Which::B);
    let first = reader.all(of_text, false)?;
    let text_pages: BTreeSet<u32> = given
        .iter()
        .filter(|p| !p.scan())
        .map(|p| p.number)
        .collect();
    for one in first {
        match one {
            Got::Read(which, answer) => answers[of(which)].push(*answer),
            Got::Named(which, n) => {
                let own = &mut said[of(which.unwrap_or(Which::A))];
                own.kinds.extend(n.kinds);
                own.tables.extend(n.tables);
            }
            Got::Lost(want) => match &want {
                Want::Words(which, _) => lost[of(*which)].extend(reader.pages(&want)),
                Want::Columns(which, _) => lost[of(*which)].extend(reader.pages(&want)),
                Want::Rows(..) | Want::Again(..) => {}
            },
        }
    }
    let refused = |reader: &mut Reader| {
        let e = reader.wordless.take().or(reader.why.take());
        call_error(OP, e.expect("the pages were lost to something"))
    };
    let gone = text_pages
        .iter()
        .filter(|n| lost.iter().all(|l| l.contains(n)));
    let gone = gone.count();
    // What a larger limit would bring is not given up for lost.
    if gone * 2 > text_pages.len() || (gone > 0 && reader.wordless.is_some()) {
        return Err(refused(&mut reader));
    }
    let (named, by_rows) = reader.names(said)?;
    let unused = found.unused(&named, &by_rows);
    let told = tables::readings(&named, &found, &shown);
    // What the program has read itself both readings have.
    for of in &mut answers {
        let own = told.answers.iter().cloned();
        let text = std::mem::take(of);
        *of = own.collect();
        of.extend(text.into_iter().map(|a| text::without(a, &told.answers)));
    }
    let kinds: Vec<usize> = by_rows.into_iter().collect();
    let rows = found.rows(&kinds);
    let rows: Vec<Part> = rows
        .iter()
        .flat_map(|p| ask::in_pieces(p, &shown, room))
        .collect();
    let rows = both
        .iter()
        .flat_map(|w| rows.iter().map(|p| Want::Rows(*w, p.clone())));
    let rows: Vec<Want> = rows.collect();
    reader.expected += rows.len();
    let take = |got: Vec<Got>, answers: &mut [Vec<Answer>; 2], lost: &mut [BTreeSet<u32>; 2]| {
        for one in got {
            match one {
                Got::Read(which, answer) => answers[of(which)].push(*answer),
                Got::Lost(Want::Rows(which, part)) => lost[of(which)].extend(part.pages),
                _ => {}
            }
        }
    };
    let got = reader.sheets(rows, &of_scans)?;
    take(got, &mut answers, &mut lost);
    let gone = of_scans
        .iter()
        .filter(|n| lost.iter().all(|l| l.contains(n)))
        .count();
    if text_pages.is_empty() && gone * 2 > of_scans.len() {
        return Err(refused(&mut reader));
    }
    // What the text and the tables have not told: the sheets of the boreholes they leave out.
    let often_only = |p: &&Page| p.lines.iter().filter(|l| !often.contains(*l)).count() <= FOOT;
    let sheets: BTreeSet<u32> = pages
        .iter()
        .filter(|p| p.picture && !p.scan())
        .filter(often_only)
        .map(|p| p.number)
        .collect();
    let mut aside = sheets.clone();
    let unread = ask::unread(&shown, [&answers[0], &answers[1]]);
    if let Some(unread) = unread {
        let logs = || {
            pages
                .iter()
                .filter(|p| unread.contains(&p.number) && !sheets.contains(&p.number))
        };
        let logs = both.iter().flat_map(|w| {
            let of = ask::parts(logs(), *w, room);
            of.into_iter().map(|p| Want::Rows(*w, p))
        });
        let logs: Vec<Want> = logs.collect();
        let seen: Vec<u32> = if sees {
            sheets.iter().copied().collect()
        } else {
            Vec::new()
        };
        reader.expected += logs.len() + seen.len();
        let got = reader.sheets(logs, &seen)?;
        take(got, &mut answers, &mut lost);
        aside.retain(|n| !seen.contains(n));
    }
    let names = text::labels(&shown, &answers[0]);
    for of in &mut answers {
        of.extend(names.iter().cloned());
        of.sort_by_key(|a| (a.part.pages.iter().min().copied(), a.part.lines.clone()));
    }
    let [mut first, mut second] = answers;
    let [first_lost, second_lost] = lost;
    // Rows between those that were taken are looked at once more by themselves, so that these
    // too are read twice; pages that could not be read have had their second time.
    let missed = |own: &[Answer], other: &[Answer], lost: &BTreeSet<u32>| {
        let all = ask::missed(&shown, own, other, &told.done).into_iter();
        let read = all.filter(|p| !lost.contains(&p.pages[0]));
        read.take(ask::MISSED_MAX).collect::<Vec<Part>>()
    };
    let of_first = missed(&first, &second, &first_lost);
    let of_second = missed(&second, &first, &second_lost);
    reader.expected += of_first.len() + of_second.len();
    let of_first = of_first.into_iter().map(|p| Want::Rows(Which::A, p));
    let of_second = of_second.into_iter().map(|p| Want::Rows(Which::B, p));
    for one in reader.all(of_first.chain(of_second).collect(), true)? {
        match one {
            Got::Read(Which::A, answer) => first.push(*answer),
            Got::Read(Which::B, answer) => second.push(*answer),
            _ => {}
        }
    }
    let lost = Lost {
        first: first_lost,
        second: second_lost,
        pictures,
        aside,
        recognized,
        by_scale: told.by_scale,
        once: ask::read_once(&shown, [&first, &second], &told.done),
        rows: ask::rows_left(&shown, [&first, &second], &told.done),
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
    if !unused.is_empty() {
        out["unused"] = json!(unused);
    }
    // Instructions found in the report reached the model only flagged; the user is told.
    if !flags.is_empty() {
        out["flagged"] = json!(flags);
    }
    Ok(out)
}
