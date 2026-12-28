// SPDX-License-Identifier: AGPL-3.0-or-later
//! The makers' data on the screen beside the conversation (PR 8.3): the packs of a house, all that
//! one of them says, the pages of its documents with every value marked where it stands, and what
//! a person writes there as arguments of `vendor.set`. Like the rest of the screen
//! ([`crate::screen`]) it only reads.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use serde_json::{json, Value};
use sikkatu_brief::grids::{self, Area};
use sikkatu_brief::pdf::{self, Pdf, PdfError, Sheet};
use sikkatu_llm::base64;
use sikkatu_model::{Project, Sha256Hex};
use sikkatu_vendor::names::names;
use sikkatu_vendor::pack::{about, Pack};
use sikkatu_vendor::places::{places, Wanted};
use sikkatu_vendor::read::path_of;
use sikkatu_vendor::review::Review;
use sikkatu_vendor::show;
use sikkatu_vendor::take::{key_of, typed, Unfit};

use crate::call::{reason_text, CallError};
use crate::inputs::blob_path;
use crate::lang::{of_project, Scope};
use crate::ops::{bad_arg, op_failed};
use crate::screen::model_of;
use crate::vendor::{listed, pack_names, read_pack, SET, SHOW};

/// The packs of a house, each in a few words.
pub fn packs(root: &Path, model: &Project) -> Value {
    json!(pack_names(root)
        .into_iter()
        .map(|n| listed(root, model, n))
        .collect::<Vec<_>>())
}

/// All that the pack `name` says ([`show::whole`]); none when there is no such pack.
pub fn pack(root: &Path, name: &str) -> Result<Option<Value>, CallError> {
    let _lang = Scope::enter(of_project(&model_of(root)?));
    Ok(read_pack(root, name)
        .ok()
        .map(|(pack, review)| show::whole(&pack, &review)))
}

/// What a person has written as the value at `path` of a pack: the places and the values
/// `vendor.set` takes, two of them for the ends of a range; or why it is no value, in words.
pub fn written(
    root: &Path,
    name: &str,
    path: &str,
    text: &str,
) -> Result<Result<Vec<(String, Value)>, String>, CallError> {
    let _lang = Scope::enter(of_project(&model_of(root)?));
    let none = || bad_arg(SET, "/path", "vendor-path", &[("detail", path.to_string())]);
    let (pack, _) = read_pack(root, name).map_err(|_| none())?;
    let place = about(pack.kind.spec(), path).ok_or_else(none)?;
    let (field, sub) = match place.field.split_once('.') {
        Some((f, sub)) => (f, Some(sub)),
        None => (&place.field[..], None),
    };
    let part = pack.kind.spec().parts.get(&place.part).ok_or_else(none)?;
    let f = part.fields.get(field).ok_or_else(none)?;
    let whole = |end: Option<String>| match end.filter(|_| sub.is_none()) {
        Some(end) => format!("{path}/{end}"),
        None => path.to_string(),
    };
    let why = match typed(f, sub, text) {
        Ok(all) => {
            return Ok(Ok(all
                .into_iter()
                .map(|(end, v)| (whole(end), v))
                .collect()))
        }
        Err(why) => why,
    };
    let (name, unit) = (show::label(&place.field), names().unit(f));
    let name = if unit.is_empty() {
        name
    } else {
        format!("{name}, {unit}")
    };
    let (reason, [from, to]) = match why {
        Unfit::Unread => ("vendor-written", [0.0, 0.0]),
        Unfit::Beyond(range) => ("vendor-beyond", range),
    };
    let told = reason_text(reason)
        .replace("{from}", &from.to_string())
        .replace("{to}", &to.to_string());
    Ok(Err(told
        .replace("{name}", &name)
        .replace("{text}", text.trim())))
}

/// The document that was looked at last, kept open: with its first page its fonts are read, which
/// takes longer than all the rest of a page.
#[derive(Default)]
pub struct Leaves(Mutex<Option<(Sha256Hex, Pdf)>>);

impl Leaves {
    /// Lets go of the document.
    pub fn clear(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// The page `number` of the document `doc` of the pack `name`, SVG in hundredths of a
    /// millimetre: a picture of the page, over it what was read from it (`read`), and a mark for
    /// every value (`marks`), named by the path of the value; that of something read in one of
    /// several ways also by which of them it is, `items/M10/gas_mm#1`. None when there is no such
    /// page.
    pub fn page(
        &self,
        root: &Path,
        name: &str,
        doc: &str,
        number: u32,
    ) -> Result<Option<String>, CallError> {
        let _lang = Scope::enter(of_project(&model_of(root)?));
        let Ok((pack, review)) = read_pack(root, name) else {
            return Ok(None);
        };
        let Some(source) = pack
            .sources
            .iter()
            .find(|s| s.id == doc && (1..=s.pages).contains(&number))
        else {
            return Ok(None);
        };
        let bad = |e: PdfError| op_failed(SHOW, "pdf-invalid", &[("detail", e.0)]);
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if open.as_ref().is_none_or(|(sha, _)| *sha != source.sha256) {
            // Of a pack that came finished the project has no document.
            let bytes = fs::read(blob_path(root, &source.sha256)).map_err(|_| {
                op_failed(SHOW, "vendor-no-document", &[("file", source.file.clone())])
            })?;
            *open = None;
            *open = Some((source.sha256.clone(), pdf::open(&bytes).map_err(bad)?));
        }
        let (_, pdf) = open.as_ref().expect("it was opened");
        let index = number as usize - 1;
        let page = pdf.marked(index).map_err(bad)?;
        let picture = pdf.leaf(index).map_err(bad)?;
        let sheet = page
            .sheet
            .ok_or_else(|| bad(PdfError(format!("page {number}"))))?;
        let grids = grids::find(&page);
        let of = |(src, q, key): (&str, &str, &str)| places(&page, &grids, &Wanted { src, q, key });
        let marks: Vec<(String, Vec<Area>)> = values_on(&pack, &review, doc, number)
            .into_iter()
            .map(|(id, src, q, key)| (id, of((&src, &q, &key))))
            .collect();
        Ok(Some(drawn(sheet, &picture, &marks)))
    }
}

/// The values from a page: what each is called, where it is from, what says so and the name of its
/// record.
fn values_on(
    pack: &Pack,
    review: &Review,
    doc: &str,
    number: u32,
) -> Vec<(String, String, String, String)> {
    let here = format!("{doc}:{number}:");
    let spec = pack.kind.spec();
    let mut out = Vec::new();
    for (name, records) in &pack.parts {
        let part = spec.parts.get(name).expect("a part of its kind");
        for r in records {
            let key = key_of(part, r);
            for (field, v) in r.iter().filter(|(_, v)| v.src.starts_with(&here)) {
                out.push((
                    path_of(name, &key, field),
                    v.src.clone(),
                    v.q.clone(),
                    key.clone(),
                ));
            }
        }
    }
    for i in review.open.iter().chain(&review.look) {
        let key = about(spec, &i.path).map(|a| a.name).unwrap_or_default();
        for (n, c) in i
            .values
            .iter()
            .enumerate()
            .filter(|(_, c)| c.src.starts_with(&here))
        {
            out.push((
                format!("{}#{n}", i.path),
                c.src.clone(),
                c.q.clone(),
                key.clone(),
            ));
        }
    }
    out
}

/// `text` as an attribute has it.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn drawn(sheet: Sheet, picture: &[u8], marks: &[(String, Vec<Area>)]) -> String {
    let scale = f64::from(sheet.width) / f64::from(sheet.right - sheet.left);
    let long = |v: i32| (f64::from(v) * scale).round() as i32;
    let (w, h) = (sheet.width, long(sheet.bottom - sheet.top));
    // The picture is of the page as it is shown; to be read, it may have to be turned.
    let (turn, shown) = match sheet.turn {
        90 => (
            format!(" transform=\"translate({w} 0) rotate(90)\""),
            (h, w),
        ),
        180 => (
            format!(" transform=\"translate({w} {h}) rotate(180)\""),
            (w, h),
        ),
        270 => (
            format!(" transform=\"translate(0 {h}) rotate(270)\""),
            (h, w),
        ),
        _ => (String::new(), (w, h)),
    };
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"leaf\" viewBox=\"0 0 {w} {h}\">\
         <image{turn} width=\"{}\" height=\"{}\" href=\"data:image/jpeg;base64,{}\"/>",
        shown.0,
        shown.1,
        base64(picture)
    );
    let piece = |[left, top, right, bottom]: &Area| {
        let (x, y) = (long(left - sheet.left), long(top - sheet.top));
        let (across, down) = (long(right - left), long(bottom - top));
        format!("M{x} {y}h{across}v{down}h-{across}z")
    };
    // A cell that is of several values is tinted once.
    let read: BTreeSet<&Area> = marks.iter().flat_map(|(_, areas)| areas).collect();
    let read: String = read.into_iter().map(piece).collect();
    let _ = write!(
        out,
        "<path class=\"read\" d=\"{read}\"/><g class=\"marks\">"
    );
    for (id, areas) in marks {
        for area in areas {
            let _ = write!(
                out,
                "<path data-id=\"{}\" d=\"{}\"/>",
                escaped(id),
                piece(area)
            );
        }
    }
    out.push_str("</g></svg>");
    out
}
