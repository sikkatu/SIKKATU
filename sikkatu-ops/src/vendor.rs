// SPDX-License-Identifier: AGPL-3.0-or-later
//! The data of the makers of equipment (PR 8.3): their documents read into packs, the packs shown
//! with the pages their numbers are from, checked, confirmed and put right by a person.
//!
//! * `vendor.ingest` reads a PDF. The program takes every number from the page itself; the
//!   language model is asked only where things stand ([`sikkatu_vendor::ask`]). The program with
//!   its own words is the first reader and the model the second; the tables on which they are not
//!   of one mind, or that only one of them knows, the model is asked about once more in other
//!   words. What two readers have read alike goes into the pack, the rest to its review. Another
//!   document of the same thing joins a pack: what the two print otherwise is a conflict, and a
//!   person says which is right.
//! * `vendor.import` takes a finished pack through the same checks. It is a draft, whoever has
//!   confirmed it elsewhere.
//! * A pack is two files, `inputs/vendor/<pack>/pack.json` and `review.json`. The model of the
//!   project knows it by its name and hash, from the moment a person confirms it
//!   (`vendor.confirm`), and what was designed by it is out of date when it changes
//!   (`vendor.set`). Neither of the two can be called by an agent.
//! * `vendor.find` says where documents are, without a network.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::pdf::{self, PdfError};
use sikkatu_llm::{Ask, LlmError, Problem, Request};
use sikkatu_model::mep::PackRef;
use sikkatu_model::{sha256_hex, Issue, Project, Sha256Hex};
use sikkatu_vendor::ask::{self, Answers, Facts, Index, Named};
use sikkatu_vendor::check::curves;
use sikkatu_vendor::doc::Doc;
use sikkatu_vendor::find::{find, known};
use sikkatu_vendor::groups::{groups, Group};
use sikkatu_vendor::issues::{issues, of_house};
use sikkatu_vendor::kinds::Kind as DocKind;
use sikkatu_vendor::names::names;
use sikkatu_vendor::pack::{self, is_name, name_from, Confirmed, Pack, Source, Status};
use sikkatu_vendor::read::{
    by_words, said_by_words, settle_again, Book, Candidate, Item, Reader, Said, Settled, Use, ONCE,
};
use sikkatu_vendor::review::{Review, Unread, Why};
use sikkatu_vendor::show;
use sikkatu_vendor::take::RANGE;
use sikkatu_verify::Packs;

use crate::call::{reason_text, CallError, LlmMode};
use crate::inputs::{
    file_name, input_path, internal, load, put_blob, read_input, write_file, PAGES_MAX, PDF_MAX,
};
use crate::journal::Effect;
use crate::llm::call_error;
use crate::ops::{bad_arg, op_failed};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::staging::adopt;

const INGEST: &str = "vendor.ingest";
const IMPORT: &str = "vendor.import";
const LIST: &str = "vendor.list";
pub(crate) const SHOW: &str = "vendor.show";
const CHECK: &str = "vendor.check";
const CONFIRM: &str = "vendor.confirm";
pub(crate) const SET: &str = "vendor.set";
const FIND: &str = "vendor.find";

/// Where the packs of a project are.
pub const PACKS: &str = "inputs/vendor";
/// The largest file of a finished pack, bytes.
const PACK_MAX: u64 = 8 * 1024 * 1024;
/// How many things of a list an answer names.
const SHOWN: usize = 30;
/// Who confirms: the operation is not for an agent.
const USER: &str = "user";

// ---------------------------------------------------------------- the files

fn pack_file(name: &str) -> String {
    format!("{PACKS}/{name}/pack.json")
}

fn review_file(name: &str) -> String {
    format!("{PACKS}/{name}/review.json")
}

/// The names of the packs of a project, in their order.
pub fn pack_names(root: &Path) -> Vec<String> {
    let Ok(dir) = fs::read_dir(root.join(PACKS)) else {
        return Vec::new();
    };
    let name = |e: fs::DirEntry| {
        let name = e.file_name().to_str()?.to_string();
        let has = e.path().join("pack.json").is_file();
        (has && is_name(&name)).then_some(name)
    };
    let mut out: Vec<String> = dir.filter_map(|e| name(e.ok()?)).collect();
    out.sort();
    out
}

/// A pack of the project with its review; one without a review has a new one. What of its file
/// cannot stand in a pack is left out, and its pages are told.
pub fn read_pack(root: &Path, name: &str) -> Result<(Pack, Review), String> {
    let text = fs::read_to_string(root.join(pack_file(name))).map_err(|e| e.to_string())?;
    let (mut pack, lost) = Pack::open(&text).map_err(|faults| {
        let first = faults.first().map(|f| format!("{}: {}", f.path, f.what));
        first.unwrap_or_default()
    })?;
    if pack.pack != name {
        return Err(format!("pack: {}", pack.pack));
    }
    let review = fs::read_to_string(root.join(review_file(name))).ok();
    let review = review.and_then(|t| Review::read(&t).ok()).map(|mut r| {
        if pack.status == Status::Draft {
            settle_again(&mut pack, &mut r);
        }
        r.after(&pack, "")
    });
    let new = || Review::of(&pack, Settled::default(), Vec::new(), Vec::new());
    let review = review.unwrap_or_else(new).with_lost(&lost);
    Ok((pack, review))
}

/// The packs of the project in a directory, for the checks.
pub(crate) struct OnDisk(pub(crate) PathBuf);

impl Packs for OnDisk {
    fn issues(&self, model: &Project) -> Vec<Issue> {
        of_house(model, |name| {
            is_name(name).then(|| read_pack(&self.0, name).ok())?
        })
    }

    fn json(&self, model: &Project, name: &str) -> Option<Value> {
        let own = model.mep.inputs.packs.iter().find(|p| p.pack == name)?;
        let (pack, _) = is_name(name).then(|| read_pack(&self.0, name).ok())??;
        (pack.sha256() == own.sha256).then(|| serde_json::from_str(&pack.text()).ok())?
    }
}

fn pack_of(op: &str, ctx: &OpCtx, name: &str) -> Result<(Pack, Review), CallError> {
    if !is_name(name) || !ctx.root.join(pack_file(name)).is_file() {
        let all = pack_names(ctx.root).join(", ");
        let words = [("pack", name.to_string()), ("known", all)];
        return Err(bad_arg(op, "/pack", "vendor-pack-missing", &words));
    }
    let bad = |detail| {
        op_failed(
            op,
            "vendor-pack-broken",
            &[("pack", name.to_string()), ("detail", detail)],
        )
    };
    read_pack(ctx.root, name).map_err(bad)
}

fn keep(ctx: &OpCtx, pack: &Pack, review: &Review) -> Result<(), CallError> {
    if ctx.touches_files() {
        write_file(ctx.root, &pack_file(&pack.pack), pack.text().as_bytes())?;
        write_file(ctx.root, &review_file(&pack.pack), review.text().as_bytes())?;
    }
    Ok(())
}

/// The first of many things, and how many there are.
fn first<T: Clone + Serialize>(all: &[T]) -> Value {
    json!(all.iter().take(SHOWN).cloned().collect::<Vec<T>>())
}

/// What an answer says of a pack.
fn summary(pack: &Pack, review: &Review) -> Value {
    let part = |(name, records): &(String, Vec<_>)| (name.clone(), json!(records.len()));
    let once = review.look.iter().filter(|i| i.code == ONCE).count();
    let mut out = json!({
        "pack": pack.pack,
        "kind": pack.kind,
        "maker": pack.maker,
        "series": pack.series,
        "status": pack.status,
        "sha256": pack.sha256(),
        "file": pack_file(&pack.pack),
        "values": pack.count(),
        "records": pack.parts.iter().filter(|(_, r)| !r.is_empty()).map(part).collect::<BTreeMap<_, _>>(),
        "review": {
            "open": review.open.len(),
            "look": review.look.len() - once,
            "once": once,
            "must": first(&review.must),
            "need": first(&review.need),
        },
        "settled": review.is_settled(),
    });
    if !review.curves.is_empty() {
        out["curves"] = json!(review.curves);
    }
    if !review.unread.is_empty() {
        out["unread"] = json!(review.unread);
    }
    out
}

// ---------------------------------------------------------------- vendor.ingest

/// `vendor.ingest {file?, blob?, kind, pack?}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorIngestArgs {
    /// The PDF inside `inputs/` of the project (`inputs/vendor/midea/v6r.pdf`); with `blob`,
    /// what the file is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The PDF as a blob, sent to the server before the call (`POST /blobs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
    /// What to take from it.
    pub kind: DocKind,
    /// The pack another document of the same thing is added to; a new one without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
}

/// A file to read: a path of the project, or a blob with any name.
pub(crate) fn check_file(file: &Option<String>, blob: &Option<Sha256Hex>) -> Result<(), ArgsError> {
    match (file, blob) {
        (None, None) => Err(ArgsError::new("/file", "arg-missing")),
        (Some(f), None) => input_path(f).map(|_| ()),
        (Some(f), Some(_)) if f.chars().count() > 200 => {
            Err(ArgsError::new("/file", "arg-too-long"))
        }
        _ => Ok(()),
    }
}

impl Args for VendorIngestArgs {
    fn check(&self) -> Result<(), ArgsError> {
        check_file(&self.file, &self.blob)
    }
}

/// The bytes of a file become a blob named in the arguments.
pub(crate) fn as_blob(
    op: &str,
    root: &Path,
    file: &Option<String>,
    blob: &mut Option<Sha256Hex>,
    max: u64,
) -> Result<(), CallError> {
    match (&*blob, file) {
        (Some(sha), _) => adopt(op, root, sha, max),
        (None, Some(f)) => {
            let bytes = read_input(op, root, f, max)?;
            *blob = Some(put_blob(root, &bytes)?);
            Ok(())
        }
        (None, None) => Ok(()),
    }
}

fn prepare_ingest(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: VendorIngestArgs = typed(args)?;
    as_blob(INGEST, root, &a.file, &mut a.blob, PDF_MAX)?;
    serde_json::to_value(a).map_err(internal)
}

/// A question about a document.
#[derive(Clone)]
enum Want {
    Index,
    /// The rows and columns of some groups, by one of the two questions.
    Tables(Reader, Vec<usize>),
    Text,
}

/// A document being read.
struct Reading<'a> {
    ctx: &'a OpCtx<'a>,
    kind: DocKind,
    doc: Doc,
    groups: Vec<Group>,
    /// The parts each group may be of.
    parts: BTreeMap<usize, BTreeSet<String>>,
    lines: Vec<ask::Line>,
    requests: usize,
    /// Why the last of the lost questions was lost.
    why: Option<LlmError>,
}

/// What the questions about tables brought: what is said of them, and the groups of which
/// nothing is.
#[derive(Default)]
struct Told {
    answers: Answers,
    lost: BTreeSet<usize>,
}

impl Reading<'_> {
    fn of(&self, all: &[usize]) -> Vec<&Group> {
        all.iter().map(|i| &self.groups[*i]).collect()
    }

    fn request(&self, want: &Want) -> Result<Request, LlmError> {
        match want {
            Want::Index => ask::index_request(self.kind, &self.doc, &self.groups),
            Want::Tables(which, all) => {
                let parts = all
                    .iter()
                    .filter_map(|i| self.parts.get(i))
                    .flatten()
                    .cloned()
                    .collect();
                ask::tables_request(*which, self.kind, &self.doc, &self.of(all), &parts)
            }
            Want::Text => {
                let none = || LlmError::unavailable("no line to ask about".to_string());
                ask::text_request(self.kind, &self.doc, &self.lines)?.ok_or_else(none)
            }
        }
    }

    fn problems(&self, want: &Want, v: &Value) -> Vec<Problem> {
        match want {
            Want::Index => ask::index_problems(v, &self.groups),
            Want::Tables(_, all) => ask::tables_problems(v, &self.of(all)),
            Want::Text => Vec::new(),
        }
    }

    /// The answers to `wants`, each by itself.
    fn ask(
        &mut self,
        wants: &[Want],
        dispensable: bool,
    ) -> Result<Vec<Result<Value, LlmError>>, CallError> {
        let requests: Result<Vec<Request>, LlmError> =
            wants.iter().map(|w| self.request(w)).collect();
        let requests = requests.map_err(|e| call_error(INGEST, e))?;
        let this = &*self;
        let of: Vec<_> = wants
            .iter()
            .map(|w| {
                (
                    |_: &str| Err("no pictures".to_string()),
                    |v: &mut Value| ask::mend(v),
                    move |v: &Value| this.problems(w, v),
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
        let got = self
            .ctx
            .llm
            .structured_all::<Value>(INGEST, &asks, dispensable)?;
        let n = got.len();
        let out = got.into_iter().map(|r| r.map(|s| s.value)).collect();
        self.requests += n;
        Ok(out)
    }

    /// What the document is, and which of its tables are of which part. A question nobody has
    /// answered is asked once more.
    fn index(&mut self) -> Result<Index, CallError> {
        self.ctx.llm.to_make(3);
        let mut got = self.ask(&[Want::Index], false)?.remove(0);
        if matches!(got, Err(LlmError::NoAnswer { .. })) {
            self.ctx.llm.to_make(self.requests + 3);
            got = self.ask(&[Want::Index], false)?.remove(0);
        }
        let v = got.map_err(|e| call_error(INGEST, e))?;
        serde_json::from_value(v).map_err(internal)
    }

    /// What the rows and columns of the groups are, and with them what the text says. A question
    /// that had no room for its answer, or whose answer was none, is asked in two halves, one
    /// that nobody answered once more.
    fn tables(
        &mut self,
        which: Reader,
        all: &[usize],
        text: bool,
    ) -> Result<(Told, Option<Facts>), CallError> {
        let batches = ask::batches(&self.doc, &self.of(all));
        let of = |b: Vec<usize>| Want::Tables(which, b.into_iter().map(|i| all[i]).collect());
        let mut wants: Vec<Want> = batches.into_iter().map(of).collect();
        if text {
            wants.push(Want::Text);
        }
        let mut told = Told::default();
        let mut facts = None;
        let mut again = false;
        while !wants.is_empty() {
            self.ctx
                .llm
                .to_make(self.requests + wants.len() + usize::from(which == Reader::Model));
            let got = self.ask(&wants, true)?;
            let mut next: Vec<Want> = Vec::new();
            for (want, answer) in std::mem::take(&mut wants).into_iter().zip(got) {
                let e = match (&want, answer) {
                    (Want::Text, Ok(v)) => {
                        facts = serde_json::from_value(v).ok();
                        continue;
                    }
                    (Want::Tables(_, own), Ok(v)) => {
                        if let Ok(n) = serde_json::from_value::<Named>(v) {
                            told.answers.all.extend(n.groups);
                            told.answers
                                .asked
                                .extend(own.iter().map(|i| self.groups[*i].id.clone()));
                        }
                        continue;
                    }
                    (_, Ok(_)) => continue,
                    (_, Err(e)) => e,
                };
                let halves = match (&want, &e) {
                    (_, LlmError::Unsent { .. }) => None,
                    (_, LlmError::NoAnswer { .. }) => (!again).then(|| vec![want.clone()]),
                    (Want::Tables(_, own), _) if own.len() > 1 => {
                        let (a, b) = own.split_at(own.len().div_ceil(2));
                        Some(vec![
                            Want::Tables(which, a.to_vec()),
                            Want::Tables(which, b.to_vec()),
                        ])
                    }
                    _ => None,
                };
                self.why = Some(e);
                match (halves, want) {
                    (Some(two), _) => next.extend(two),
                    (None, Want::Tables(_, own)) => told.lost.extend(own),
                    (None, _) => {}
                }
            }
            again = true;
            wants = next;
        }
        Ok((told, facts))
    }

    /// The groups the tables of `uses` are in.
    fn groups_of(&self, uses: &[Use]) -> BTreeMap<usize, BTreeSet<String>> {
        let mut out: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
        for u in uses {
            if let Some(g) = self.groups.iter().position(|g| g.grids.contains(&u.grid)) {
                out.entry(g).or_default().insert(u.reading.part.clone());
            }
        }
        out
    }

    /// Reads the document, the number `d` of its pack: what three readers say, put together with
    /// what the pack has; the pages of the tables nobody has read, and of those whose rows nobody
    /// could name.
    fn read(
        &mut self,
        begun: Option<(&Pack, &Review)>,
        d: usize,
        index: &Index,
    ) -> Result<(Settled, [Vec<u32>; 2]), CallError> {
        let spec = self.kind.spec();
        let words = by_words(spec, &self.doc);
        let said = said_by_words(spec, &self.doc);
        self.parts = self.groups_of(&words);
        for (i, g) in self.groups.iter().enumerate() {
            let own = spec
                .parts
                .names()
                .filter(|p| index.has(p, &g.id))
                .map(str::to_string);
            let own: Vec<String> = own.collect();
            if !own.is_empty() {
                self.parts.entry(i).or_default().extend(own);
            }
        }
        self.lines = ask::lines(self.kind, &self.doc);
        let all: Vec<usize> = self.parts.keys().copied().collect();
        let (first, facts) = self.tables(Reader::Model, &all, !self.lines.is_empty())?;
        if !all.is_empty() && first.lost.len() == all.len() {
            let e = self
                .why
                .take()
                .expect("the questions were lost to something");
            return Err(call_error(INGEST, e));
        }
        let by_model = first.answers.uses(self.kind, &self.doc, &self.groups);
        let by_text = facts.map(|f| ask::said(self.kind, &self.doc, &self.lines, &f));
        // What the program has read in the text and the model, shown the same lines, has not, a
        // person looks at.
        let mut said = said;
        if let Some(own) = &by_text {
            for s in &mut said {
                s.alone = !own.iter().any(|o| o.part == s.part && o.field == s.field);
            }
        }
        let by_text = by_text.unwrap_or_default();
        let book = |doc: &Doc, readers: &[(Reader, &[Use], &[Said])]| {
            let mut book = match begun {
                Some((pack, review)) => Book::of_pack(pack, Some(review)),
                None => Book::new(spec),
            };
            for (by, uses, said) in readers {
                book.add(spec, d, doc, *by, uses, said);
            }
            book.draw(spec, d, doc);
            book.join(spec);
            book
        };
        let two = book(
            &self.doc,
            &[
                (Reader::Words, &words, &said),
                (Reader::Model, &by_model, &by_text),
            ],
        );
        // What the two do not both say is looked at once more, table by table.
        let doubt: Vec<Use> = two
            .doubtful()
            .into_iter()
            .filter(|((of, _), _)| *of == d)
            .filter_map(|((_, grid), part)| {
                let own = |u: &&Use| Some(u.grid) == grid && u.reading.part == part;
                words.iter().chain(&by_model).find(own).cloned()
            })
            .collect();
        let doubt: Vec<usize> = self.groups_of(&doubt).into_keys().collect();
        let (second, _) = match doubt.is_empty() {
            true => (Told::default(), None),
            false => self.tables(Reader::Again, &doubt, false)?,
        };
        let by_second = second.answers.uses(self.kind, &self.doc, &self.groups);
        // A table one reader has taken for a part and the others say is of none is not read.
        let denied = |u: &Use, by: &[&Answers]| {
            let group = self.groups.iter().find(|g| g.grids.contains(&u.grid));
            group.is_some_and(|g| by.iter().all(|a| a.denies(&u.reading.part, &g.id)))
        };
        let has = |all: &[Use], u: &Use| {
            all.iter()
                .any(|x| x.grid == u.grid && x.reading.part == u.reading.part)
        };
        let words: Vec<Use> = words
            .into_iter()
            .filter(|u| !denied(u, &[&first.answers, &second.answers]))
            .collect();
        let by_model: Vec<Use> = by_model
            .into_iter()
            .filter(|u| has(&words, u) || !denied(u, &[&second.answers]))
            .collect();
        let whole = book(
            &self.doc,
            &[
                (Reader::Words, &words, &said),
                (Reader::Model, &by_model, &by_text),
                (Reader::Again, &by_second, &[]),
            ],
        );
        // The pages of the tables nobody has read.
        let read = |i: &usize| {
            self.groups[*i]
                .grids
                .iter()
                .any(|g| words.iter().any(|u| u.grid == *g))
        };
        let lost = first
            .lost
            .iter()
            .filter(|i| !read(i))
            .flat_map(|i| self.groups[*i].grids.clone());
        let pages = |grids: BTreeSet<usize>| -> Vec<u32> {
            let of: BTreeSet<u32> = grids.iter().map(|g| self.doc.grids[*g].page).collect();
            of.into_iter().collect()
        };
        let unread = [pages(lost.collect()), pages(whole.nameless(d))];
        Ok((whole.settle(spec), unread))
    }
}

/// The name of a new pack.
fn new_name(root: &Path, words: &[&str]) -> String {
    let base = Some(name_from(words))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "pack".to_string());
    let free = |name: &String| !root.join(pack_file(name)).exists();
    let names = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}")));
    names.into_iter().find(free).expect("a number is free")
}

/// Whether the document `sha` is one of the pack, and nobody has confirmed that yet.
fn drafted(pack: &Pack, sha: &Sha256Hex) -> bool {
    pack.status == Status::Draft && pack.sources.iter().any(|s| s.sha256 == *sha)
}

/// The draft that has the document `sha` already.
fn draft_of(root: &Path, kind: DocKind, sha: &Sha256Hex) -> Option<(Pack, Review)> {
    let all = pack_names(root).into_iter();
    let mut all = all.filter_map(|name| read_pack(root, &name).ok());
    all.find(|(p, _)| p.kind == kind && drafted(p, sha))
}

fn vendor_ingest(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VendorIngestArgs = typed(args)?;
    if ctx.replay {
        return Ok(Value::Null);
    }
    if *ctx.llm.mode() == LlmMode::Off {
        return Err(call_error(INGEST, LlmError::Off));
    }
    ctx.llm.ready()?;
    let begun = a
        .pack
        .as_ref()
        .map(|name| pack_of(INGEST, ctx, name))
        .transpose()?;
    let bytes = load(INGEST, ctx, a.file.as_deref(), a.blob.as_ref(), PDF_MAX)?;
    let sha = sha256_hex(&bytes);
    if let Some((pack, _)) = &begun {
        if pack.kind != a.kind {
            let kind = [("pack", pack.pack.clone()), ("kind", pack.kind.to_string())];
            return Err(bad_arg(INGEST, "/kind", "vendor-pack-kind", &kind));
        }
        let has = pack.sources.iter().any(|s| s.sha256 == sha);
        if has && !drafted(pack, &sha) {
            return Err(bad_arg(
                INGEST,
                "/pack",
                "vendor-same-document",
                &[("pack", pack.pack.clone())],
            ));
        }
    }
    let bad = |e: PdfError| match &e.0[..] {
        pdf::LOCKED => op_failed(INGEST, "pdf-locked", &[]),
        _ => op_failed(INGEST, "pdf-invalid", &[("detail", e.0)]),
    };
    let pages = pdf::open(&bytes).map_err(bad)?.page_count();
    if pages > PAGES_MAX {
        let of = [("pages", pages.to_string()), ("max", PAGES_MAX.to_string())];
        return Err(op_failed(INGEST, "pdf-too-long", &of));
    }
    // A document a draft has already is read anew: the answers of the model are kept, and what a
    // person has said of it stands.
    let mut begun = begun.or_else(|| draft_of(ctx.root, a.kind, &sha));
    let sources = begun.as_ref().map_or(&[][..], |(p, _)| &p.sources[..]);
    let d = sources.iter().position(|s| s.sha256 == sha);
    let called = d
        .map(|d| sources[d].file.clone())
        .filter(|_| a.file.is_none());
    let d = d.unwrap_or(sources.len());
    let id = format!("d{}", d + 1);
    let before = begun.as_ref().map(|(p, _)| p.clone());
    if let Some((pack, review)) = &mut begun {
        *pack = pack.without(&id);
        *review = review.clone().without(&id);
    }
    let doc = Doc::open(&id, &bytes).map_err(bad)?;
    let pictures = doc.pictures();
    if pictures.len() == doc.pages.len() {
        return Err(op_failed(INGEST, "vendor-pictures", &[]));
    }
    let flagged = ask::flagged(&doc);
    let mut reading = Reading {
        ctx,
        kind: a.kind,
        groups: groups(&doc),
        doc,
        parts: BTreeMap::new(),
        lines: Vec::new(),
        requests: 0,
        why: None,
    };
    let index = reading.index()?;
    if let Some(model) = index.model(&reading.doc) {
        reading.doc.model.get_or_insert(model);
    }
    reading.doc.series = Some(index.series.trim().to_string());
    let (mut settled, [lost, nameless]) =
        reading.read(begun.as_ref().map(|(p, r)| (p, r)), d, &index)?;
    if settled.parts.iter().all(|(_, r)| r.is_empty()) && settled.open.is_empty() {
        let kind = names().kind(a.kind).to_string();
        return Err(op_failed(INGEST, "vendor-nothing", &[("kind", kind)]));
    }
    let source = Source {
        id: id.clone(),
        file: called.unwrap_or_else(|| file_name(a.file.as_deref(), a.blob.as_ref())),
        sha256: sha.clone(),
        edition: index.edition(&reading.doc),
        pages: u32::try_from(pages).unwrap_or(u32::MAX),
    };
    let mut unread: Vec<Unread> = Vec::new();
    let of = [
        (pictures, Why::Picture),
        (lost, Why::Model),
        (nameless, Why::Nameless),
    ];
    for (pages, why) in of {
        if !pages.is_empty() {
            unread.push(Unread {
                doc: id.clone(),
                pages,
                why,
            });
        }
    }
    let mut drawn = curves(a.kind, &reading.doc);
    let mut pack = match begun {
        Some((mut pack, review)) => {
            drawn.splice(0..0, review.curves);
            unread.splice(0..0, review.unread);
            match pack.sources.get_mut(d) {
                Some(s) => *s = source,
                None => pack.sources.push(source),
            }
            pack.parts = settled.parts.clone();
            pack.status = Status::Draft;
            pack.confirmed = None;
            pack
        }
        None => {
            let words = [index.maker.trim(), index.series.trim(), a.kind.as_str()];
            Pack {
                pack: new_name(ctx.root, &words),
                kind: a.kind,
                status: Status::Draft,
                maker: index.maker.trim().to_string(),
                series: index.series.trim().to_string(),
                sources: vec![source],
                parts: settled.parts.clone(),
                history: Vec::new(),
                confirmed: None,
            }
        }
    };
    if let Some(before) = &before {
        pack.as_ordered(before);
    }
    // What would keep the file from being read again waits for a person outside of it.
    for (path, v) in pack.mend() {
        let one = Candidate {
            v: v.v,
            src: v.src,
            q: v.q,
            by: Vec::new(),
        };
        settled.open.push(Item {
            path,
            code: RANGE.to_string(),
            values: vec![one],
        });
    }
    let review = Review::of(&pack, settled, drawn, unread);
    keep(ctx, &pack, &review)?;
    let mut out = summary(&pack, &review);
    out["pages"] = json!(pages);
    out["tables"] = json!(reading.doc.grids.len());
    out["requests"] = json!(reading.requests);
    out["note"] = json!(reason_text("vendor-draft"));
    if !flagged.is_empty() {
        out["flagged"] = first(&flagged);
    }
    Ok(out)
}

// ---------------------------------------------------------------- vendor.import

/// `vendor.import {file?, blob?}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorImportArgs {
    /// A finished `pack.json` inside `inputs/` of the project; with `blob`, what it is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The same as a blob, sent to the server before the call (`POST /blobs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Sha256Hex>,
}

impl Args for VendorImportArgs {
    fn check(&self) -> Result<(), ArgsError> {
        check_file(&self.file, &self.blob)
    }
}

fn prepare_import(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: VendorImportArgs = typed(args)?;
    as_blob(IMPORT, root, &a.file, &mut a.blob, PACK_MAX)?;
    serde_json::to_value(a).map_err(internal)
}

fn vendor_import(_: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VendorImportArgs = typed(args)?;
    if ctx.replay {
        return Ok(Value::Null);
    }
    let bytes = load(IMPORT, ctx, a.file.as_deref(), a.blob.as_ref(), PACK_MAX)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut pack = Pack::read(&text).map_err(|faults| {
        let words: Vec<String> = faults
            .iter()
            .take(SHOWN)
            .map(|f| format!("{}: {}", f.path, f.what))
            .collect();
        let detail = words.first().cloned().unwrap_or_default();
        op_failed(IMPORT, "vendor-pack-invalid", &[("detail", detail)]).data("faults", json!(words))
    })?;
    // Who has compared it with the documents elsewhere has not done so here.
    pack.status = Status::Draft;
    pack.confirmed = None;
    if ctx.root.join(pack_file(&pack.pack)).exists() {
        let plain = read_pack(ctx.root, &pack.pack).is_ok_and(|(p, _)| {
            p.status == Status::Draft
                && (p.history.is_empty() || pack.history.starts_with(&p.history))
        });
        if !plain {
            return Err(op_failed(
                IMPORT,
                "vendor-pack-exists",
                &[("pack", pack.pack.clone())],
            ));
        }
    }
    let review = Review::of(&pack, Settled::default(), Vec::new(), Vec::new());
    keep(ctx, &pack, &review)?;
    let mut out = summary(&pack, &review);
    out["note"] = json!(reason_text("vendor-draft"));
    Ok(out)
}

// ---------------------------------------------------------------- vendor.list, show, check

/// `vendor.list {}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorListArgs {}

impl Args for VendorListArgs {}

/// The pack `name` of a project in a few words.
pub(crate) fn listed(root: &Path, model: &Project, name: String) -> Value {
    let (pack, review) = match read_pack(root, &name) {
        Err(detail) => return json!({"pack": name, "broken": detail}),
        Ok(read) => read,
    };
    let used = model.mep.inputs.packs.iter().find(|p| p.pack == name);
    let mut out = json!({
        "pack": pack.pack,
        "kind": pack.kind,
        "what": names().kind(pack.kind),
        "maker": pack.maker,
        "series": pack.series,
        "status": pack.status,
        "sha256": pack.sha256(),
        "values": pack.count(),
        "documents": pack.sources.len(),
        "open": review.open.len() + review.must.len(),
        "in_project": used.is_some(),
    });
    if let Some(c) = &pack.confirmed {
        out["confirmed_by"] = json!(c.by);
    }
    if let Some(r) = used {
        out["same"] = json!(r.sha256 == pack.sha256());
    }
    out
}

fn vendor_list(model: &Project, _: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let one = |name: String| listed(ctx.root, model, name);
    let packs: Vec<Value> = pack_names(ctx.root).into_iter().map(one).collect();
    // One that the house was designed by and that is not there any more.
    let gone = model
        .mep
        .inputs
        .packs
        .iter()
        .filter(|p| !ctx.root.join(pack_file(&p.pack)).is_file());
    let gone: Vec<&String> = gone.map(|p| &p.pack).collect();
    let mut out = json!({"packs": packs});
    if !gone.is_empty() {
        out["missing"] = json!(gone);
    }
    if packs.is_empty() {
        out["note"] = json!(reason_text("vendor-none"));
    }
    Ok(out)
}

/// `vendor.show {pack, part?, record?, from?}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorShowArgs {
    pub pack: String,
    /// One part of it with its values (`items`, `pipes`); without it, what parts there are and
    /// what a person is to look at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// One record of the part by its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// The record to begin with, from 0: a long part is told in pieces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
}

impl Args for VendorShowArgs {}

fn vendor_show(_: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VendorShowArgs = typed(args)?;
    let (pack, review) = pack_of(SHOW, ctx, &a.pack)?;
    let Some(part) = &a.part else {
        let mut out = summary(&pack, &review);
        out["sources"] = json!(pack.sources);
        out["parts"] = json!(show::parts(&pack));
        out["open"] = json!(show::items(&pack, &review.open, SHOWN));
        let look: Vec<Item> = review
            .look
            .iter()
            .filter(|i| i.code != ONCE)
            .cloned()
            .collect();
        out["look"] = json!(show::items(&pack, &look, SHOWN));
        if !pack.history.is_empty() {
            out["history"] = first(&pack.history);
        }
        return Ok(out);
    };
    let known: Vec<&str> = pack.kind.spec().parts.names().collect();
    if !known.contains(&&part[..]) {
        return Err(bad_arg(
            SHOW,
            "/part",
            "vendor-part",
            &[("known", known.join(", "))],
        ));
    }
    let from = a.from.unwrap_or(0) as usize;
    match show::part(&pack, &review, part, a.record.as_deref(), from) {
        Some(v) => Ok(v),
        None => {
            let record = a.record.unwrap_or_default();
            Err(bad_arg(SHOW, "/record", "id-unknown", &[("id", record)]))
        }
    }
}

/// `vendor.check {pack}`, `vendor.confirm {pack}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorCheckArgs {
    pub pack: String,
}

impl Args for VendorCheckArgs {}

fn vendor_check(_: &Project, args: &Value, ctx: &OpCtx) -> Result<(Value, Vec<Issue>), CallError> {
    let a: VendorCheckArgs = typed(args)?;
    let (pack, review) = pack_of(CHECK, ctx, &a.pack)?;
    let found = issues(&pack, &review);
    let look: Vec<Item> = review
        .look
        .iter()
        .filter(|i| i.code != ONCE)
        .cloned()
        .collect();
    let out = json!({
        "pack": pack.pack,
        "status": pack.status,
        "sha256": pack.sha256(),
        "settled": review.is_settled(),
        "look": show::items(&pack, &look, SHOWN),
    });
    Ok((out, found))
}

// ---------------------------------------------------------------- vendor.confirm, vendor.set

/// `vendor.confirm {pack}`; `sha256` is what it says, which the program notes itself.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorConfirmArgs {
    pub pack: String,
    /// What the pack said when it was looked at: another hash is another pack.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256Hex>,
}

impl Args for VendorConfirmArgs {}

/// The hash of the pack goes into the journal with the call.
fn prepare_confirm(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: VendorConfirmArgs = typed(args)?;
    if let (None, Ok((pack, _))) = (&a.sha256, read_pack(root, &a.pack)) {
        a.sha256 = Some(pack.sha256());
    }
    serde_json::to_value(a).map_err(internal)
}

/// Puts the reference of a pack into the model.
fn refer(model: &mut Project, name: &str, sha: &Sha256Hex) {
    let packs = &mut model.mep.inputs.packs;
    packs.retain(|p| p.pack != name);
    packs.push(PackRef {
        pack: name.to_string(),
        sha256: sha.clone(),
    });
    packs.sort_by(|a, b| a.pack.cmp(&b.pack));
}

fn vendor_confirm(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VendorConfirmArgs = typed(args)?;
    if ctx.replay {
        if let Some(sha) = &a.sha256 {
            refer(model, &a.pack, sha);
        }
        return Ok(Value::Null);
    }
    let (mut pack, review) = pack_of(CONFIRM, ctx, &a.pack)?;
    let sha = pack.sha256();
    if a.sha256.as_ref().is_some_and(|s| *s != sha) {
        return Err(op_failed(
            CONFIRM,
            "vendor-changed",
            &[("pack", a.pack.clone())],
        ));
    }
    if !review.is_settled() {
        let n = review.open.len() + review.must.len();
        let words = [("pack", a.pack.clone()), ("n", n.to_string())];
        let paths: Vec<&String> = review
            .open
            .iter()
            .map(|i| &i.path)
            .chain(&review.must)
            .collect();
        let e = op_failed(CONFIRM, "vendor-unsettled", &words).data("paths", first(&paths));
        return Err(e.issues(issues(&pack, &review)));
    }
    pack.status = Status::Confirmed;
    pack.confirmed = Some(Confirmed {
        by: USER.to_string(),
        sha256: sha.clone(),
    });
    keep(ctx, &pack, &review)?;
    refer(model, &pack.pack, &sha);
    let mut out = json!({"pack": pack.pack, "sha256": sha});
    if !review.need.is_empty() {
        out["need"] = first(&review.need);
        out["note"] = json!(reason_text("vendor-need"));
    }
    Ok(out)
}

/// `vendor.set {pack, path, value, reason}`; the hashes are noted by the program itself.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorSetArgs {
    pub pack: String,
    /// The place of the value: `items/MV6-R252WV2RN1/gas_mm`, `items/SMK/water_c/max`.
    pub path: String,
    /// What it is; `null` takes it out.
    pub value: Value,
    /// Why, in the words of the person: the page that says so.
    pub reason: String,
    /// What the pack says before and after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Sha256Hex>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Sha256Hex>,
}

impl Args for VendorSetArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let words = self.reason.trim();
        if words.is_empty() {
            return Err(ArgsError::new("/reason", "arg-missing"));
        }
        if words.chars().count() > pack::REASON_MAX {
            return Err(ArgsError::new("/reason", "arg-too-long"));
        }
        Ok(())
    }
}

/// The hashes of the pack before and after go into the journal with the call.
fn prepare_set(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: VendorSetArgs = typed(args)?;
    if let Ok((mut pack, _)) = read_pack(root, &a.pack) {
        a.before = Some(pack.sha256());
        let done = pack.set(&a.path, &a.value, a.reason.trim());
        a.after = done.is_ok().then(|| pack.sha256());
    }
    serde_json::to_value(a).map_err(internal)
}

fn vendor_set(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VendorSetArgs = typed(args)?;
    let used = model.mep.inputs.packs.iter().any(|p| p.pack == a.pack);
    if ctx.replay {
        if let Some(sha) = a.after.as_ref().filter(|_| used) {
            refer(model, &a.pack, sha);
        }
        return Ok(Value::Null);
    }
    let (mut pack, review) = pack_of(SET, ctx, &a.pack)?;
    let reason = a.reason.trim();
    match a.value.is_null() && review.asks(&pack, &a.path) {
        true => pack.take_out(&a.path, reason),
        false => pack
            .set(&a.path, &a.value, reason)
            .map_err(|f| match &f.path[..] {
                "path" => bad_arg(SET, "/path", "vendor-path", &[("detail", f.what)]),
                _ => bad_arg(SET, "/value", "vendor-value", &[("detail", f.what)]),
            })?,
    }
    let review = review.after(&pack, &a.path);
    keep(ctx, &pack, &review)?;
    // What was designed by it is out of date from now on.
    if used {
        refer(model, &pack.pack, &pack.sha256());
    }
    let change = pack.history.last().cloned();
    let mut out = json!({
        "pack": pack.pack,
        "sha256": pack.sha256(),
        "change": change,
        "open": review.open.len() + review.must.len(),
        "settled": review.is_settled(),
    });
    if used {
        out["note"] = json!(reason_text("vendor-again"));
    }
    Ok(out)
}

// ---------------------------------------------------------------- vendor.find

/// `vendor.find {kind?, query?}`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VendorFindArgs {
    /// What is looked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<DocKind>,
    /// A maker, a series, a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
}

impl Args for VendorFindArgs {
    fn check(&self) -> Result<(), ArgsError> {
        match &self.query {
            Some(q) if q.chars().count() > 120 => Err(ArgsError::new("/query", "arg-too-long")),
            _ => Ok(()),
        }
    }
}

fn vendor_find(_: &Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: VendorFindArgs = typed(args)?;
    let found = find(a.kind, a.query.as_deref().unwrap_or_default());
    // What the project has already.
    let packs = pack_names(ctx.root)
        .into_iter()
        .filter_map(|n| read_pack(ctx.root, &n).ok());
    let have: Vec<(String, Sha256Hex)> = packs
        .flat_map(|(p, _)| {
            p.sources
                .into_iter()
                .map(move |s| (p.pack.clone(), s.sha256))
        })
        .collect();
    let doc = |d: &sikkatu_vendor::find::Known| {
        let mut v = json!(d);
        let of = |(_, sha): &&(String, Sha256Hex)| d.sha256.as_ref() == Some(sha);
        let packs: Vec<&String> = have.iter().filter(of).map(|(p, _)| p).collect();
        if !packs.is_empty() {
            v["packs"] = json!(packs);
        }
        v
    };
    let suits: BTreeSet<&String> = found.docs.iter().filter_map(|d| d.suits.as_ref()).collect();
    let words = names();
    let suits: Vec<&String> = suits
        .into_iter()
        .filter_map(|s| words.suits.get(s))
        .collect();
    let mut out = json!({
        "docs": found.docs.iter().map(doc).collect::<Vec<Value>>(),
        "known": known().len(),
        "search": found.search,
        "sites": found.sites,
        "kinds": DocKind::ALL.iter().map(|k| (k.to_string(), words.kind(*k))).collect::<BTreeMap<_, _>>(),
        "note": reason_text("vendor-find"),
    });
    if !suits.is_empty() {
        out["suits"] = json!(suits);
    }
    Ok(out)
}

/// The operations, in the order of the catalog.
pub fn ops() -> Vec<OpDef> {
    let op = |name, effect, llm, agent, kind, args, schema, prepare| OpDef {
        name,
        effect: EffectRule::Fixed(effect),
        llm,
        agent,
        phase: 8,
        kind,
        args,
        schema,
        prepare,
    };
    use Effect::{Additive, Destructive, Read};
    use LlmUse::{None as No, Required};
    vec![
        op(
            INGEST,
            Additive,
            Required,
            true,
            Kind::Write(vendor_ingest),
            parse_args::<VendorIngestArgs>,
            schema_of::<VendorIngestArgs>,
            Some(prepare_ingest),
        ),
        op(
            IMPORT,
            Additive,
            No,
            true,
            Kind::Write(vendor_import),
            parse_args::<VendorImportArgs>,
            schema_of::<VendorImportArgs>,
            Some(prepare_import),
        ),
        op(
            LIST,
            Read,
            No,
            true,
            Kind::Read(vendor_list),
            parse_args::<VendorListArgs>,
            schema_of::<VendorListArgs>,
            None,
        ),
        op(
            SHOW,
            Read,
            No,
            true,
            Kind::Read(vendor_show),
            parse_args::<VendorShowArgs>,
            schema_of::<VendorShowArgs>,
            None,
        ),
        op(
            CHECK,
            Read,
            No,
            true,
            Kind::Check(vendor_check),
            parse_args::<VendorCheckArgs>,
            schema_of::<VendorCheckArgs>,
            None,
        ),
        op(
            CONFIRM,
            Additive,
            No,
            false,
            Kind::Write(vendor_confirm),
            parse_args::<VendorConfirmArgs>,
            schema_of::<VendorConfirmArgs>,
            Some(prepare_confirm),
        ),
        op(
            SET,
            Destructive,
            No,
            false,
            Kind::Write(vendor_set),
            parse_args::<VendorSetArgs>,
            schema_of::<VendorSetArgs>,
            Some(prepare_set),
        ),
        op(
            FIND,
            Read,
            No,
            true,
            Kind::Read(vendor_find),
            parse_args::<VendorFindArgs>,
            schema_of::<VendorFindArgs>,
            None,
        ),
    ]
}
