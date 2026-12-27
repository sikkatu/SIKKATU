// SPDX-License-Identifier: AGPL-3.0-or-later
//! `design.set {sizes?, concrete?, release?, quote?, from?}` (PR 5.3): the sizes of the frame and
//! its concrete that a person has fixed. The program takes them as they are and chooses the rest
//! round them.
//!
//! A size is of a part, `col-4`, or of all the parts of a kind, `columns`; a number goes before
//! a word, and a word holds for the parts of the next plan as well. What is built alike has one
//! size: the slabs of a floor, the beams of a line, all the pile caps. `release` gives a choice
//! back to the program; a word gives back every size of its kind. `quote` are the words of the
//! user; `from` is the place in a file a size came from, an edit of the drawing.
//!
//! The call only writes down (`design_settings.sizes`, `.concrete`): the frame gets the sizes
//! with `struct.derive`, and until then it is stale. But the frame is tried here already: a
//! size there is no room for, or with which nothing holds the house, is refused at once.
//! Sizes are multiples of 10 mm, no less than the norms let and no more than the program can
//! reinforce; the concrete is one the country sells, and one for the whole frame.

use std::collections::BTreeMap;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::site::QUOTE_MAX;
use sikkatu_model::lang::list_sep;
use sikkatu_model::{
    cmp_ids, FixedConcrete, FixedSize, Mm, Project, Sha256Hex, SizeOf, SizeWord, Source,
};
use sikkatu_norms::country::Country;
use sikkatu_struct::{
    derive, limits, mix, mix_name, mixes, part_of, place_of, size_of, size_step, struct_rules,
    Part, Refused, Report, Size, SizeRefused,
};

use crate::call::{reason_text, CallCode, CallError};
use crate::journal::Effect;
use crate::ops::{bad_arg, op_failed};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};
use crate::structure::{is_local, keep_local, local_bytes, refused, with_local};

const OP: &str = "design.set";
/// The word of `release` for the concrete.
const CONCRETE: &str = "concrete";
/// The local files a frame is derived with.
const LOCAL: [&str; 2] = ["materials", "piles"];
/// The most sizes of one call.
const SIZES_MAX: usize = 40;
/// The longest name of a concrete, of a file and of a place in it.
const NAME_MAX: usize = 200;

/// A size as the person has said it.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SizeSaid {
    /// What it is of: a part of the frame by its id, `col-4`, `bem-7`, `slb-2`, `ftg-1`, or all
    /// of a kind: `columns`, `beams` (of the floors and of the roof), `slabs`, `grade_beams`,
    /// `caps`, `raft`. A slab gives its size to the whole floor it is in, a beam to its line, a
    /// column to all its storeys, a pile cap to all of them.
    pub of: String,
    /// How thick a slab, the pile caps or the raft is, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<i64>,
    /// The side of a column along X of the plan; the width of a beam, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b_mm: Option<i64>,
    /// The side of a column along Y of the plan; the depth of a beam, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h_mm: Option<i64>,
}

/// A place in a file of the project.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileSaid {
    /// The path of the file in the project, `edited/...`.
    pub file: String,
    /// The JSON Pointer of the value in it.
    pub pointer: String,
}

/// `design.set {sizes?, concrete?, release?, quote?, from?}`.
#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DesignSetArgs {
    /// The sizes the person has named or changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sizes: Vec<SizeSaid>,
    /// The concrete of the frame: a grade the country sells (`fc' 280 ksc`) or its class
    /// (`B30`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concrete: Option<String>,
    /// What the program chooses again: ids and words as in `sizes`, and `concrete`; a word
    /// gives back every size of its kind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub release: Vec<String>,
    /// The words of the user; either this or `from`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// Where in a file of the project the change was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<FileSaid>,
    /// The files of the project with local materials and piles, kept as blobs before the line
    /// is journaled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<BTreeMap<String, Sha256Hex>>,
}

/// Whether the parts of a kind have two sides, or are only so thick; a footing may be either.
fn sides_of(of: &SizeOf) -> Option<bool> {
    match of {
        SizeOf::Word(SizeWord::Columns | SizeWord::Beams | SizeWord::GradeBeams) => Some(true),
        SizeOf::Word(SizeWord::Slabs | SizeWord::Caps | SizeWord::Raft) => Some(false),
        SizeOf::Part(_, "col" | "bem") => Some(true),
        SizeOf::Part(_, "slb") => Some(false),
        SizeOf::Part(..) => None,
    }
}

impl SizeSaid {
    fn size(&self) -> Option<Size> {
        match (self.thickness_mm, self.b_mm, self.h_mm) {
            (Some(t), None, None) => Some(Size::Thick(t)),
            (None, Some(b), Some(h)) => Some(Size::Sides([b, h])),
            _ => None,
        }
    }
}

impl Args for DesignSetArgs {
    fn check(&self) -> Result<(), ArgsError> {
        let fail = |path: &str, reason: &'static str| Err(ArgsError::new(path, reason));
        let long = |s: &str| s.trim().is_empty() || s.chars().count() > NAME_MAX;
        match (&self.quote, &self.from) {
            (Some(q), None) if q.trim().is_empty() => return fail("/quote", "arg-missing"),
            (Some(q), None) if q.trim().chars().count() > QUOTE_MAX => {
                return fail("/quote", "arg-too-long");
            }
            (Some(_), None) => {}
            (None, Some(f)) => {
                let up = f.file.split(['/', '\\']).any(|p| p == ".." || p.is_empty());
                if long(&f.file) || up {
                    return fail("/from/file", "arg-invalid");
                }
                if f.pointer.chars().count() > NAME_MAX
                    || !(f.pointer.is_empty() || f.pointer.starts_with('/'))
                {
                    return fail("/from/pointer", "arg-invalid");
                }
            }
            _ => return fail("/quote", "size-source"),
        }
        if self.sizes.is_empty() && self.concrete.is_none() && self.release.is_empty() {
            return fail("/sizes", "arg-missing");
        }
        if self.sizes.len() > SIZES_MAX {
            return fail("/sizes", "arg-too-long");
        }
        for (i, s) in self.sizes.iter().enumerate() {
            let Some(of) = SizeOf::parse(&s.of) else {
                return fail(&format!("/sizes/{i}/of"), "size-of");
            };
            let sides = s.size().map(|s| s.sides().is_some());
            let right = sides.is_some_and(|two| sides_of(&of).is_none_or(|own| own == two));
            if !right {
                return fail(&format!("/sizes/{i}"), "size-fields");
            }
            if self.sizes[..i].iter().any(|o| o.of == s.of) {
                return fail(&format!("/sizes/{i}/of"), "size-twice");
            }
        }
        if self.concrete.as_deref().is_some_and(long) {
            return fail("/concrete", "arg-invalid");
        }
        for (i, r) in self.release.iter().enumerate() {
            if r != CONCRETE && SizeOf::parse(r).is_none() {
                return fail(&format!("/release/{i}"), "size-of");
            }
        }
        let names = self.local.iter().flatten().map(|(n, _)| n);
        if names.into_iter().any(|n| !is_local(n, &LOCAL)) {
            return fail("/local", "arg-invalid");
        }
        Ok(())
    }
}

fn prepare(args: &Value, root: &Path) -> Result<Value, CallError> {
    let mut a: DesignSetArgs = typed(args)?;
    if a.local.is_none() {
        a.local = keep_local(root, &LOCAL)?;
    }
    serde_json::to_value(a)
        .map_err(|e| CallError::new(CallCode::Internal, &[("reason", e.to_string())]))
}

/// A size for an answer, as the arguments name it.
pub(crate) fn size_json(s: Size) -> Value {
    match s {
        Size::Thick(t) => json!({ "thickness_mm": t }),
        Size::Sides([b, h]) => json!({"b_mm": b, "h_mm": h}),
    }
}

/// A size in a sentence: `300×500`, `180`.
pub(crate) fn size_text(s: Size) -> String {
    match s {
        Size::Thick(t) => t.to_string(),
        Size::Sides([b, h]) => format!("{b}\u{d7}{h}"),
    }
}

/// The refusal of a size the plan has no room for.
pub(crate) fn no_room(op: &str, e: SizeRefused) -> CallError {
    let (reason, vars) = match &e {
        SizeRefused::Opening {
            of,
            at,
            h_mm,
            most_mm,
        } => (
            "size-over-opening",
            vec![
                ("of", of.clone()),
                ("at", at.clone()),
                ("has", h_mm.to_string()),
                ("most", most_mm.to_string()),
            ],
        ),
        SizeRefused::OnLess {
            of,
            at,
            h_mm,
            on_of,
            on,
            on_mm,
        } => (
            "size-on-lower",
            vec![
                ("of", of.clone()),
                ("at", at.clone()),
                ("has", h_mm.to_string()),
                ("on_of", on_of.clone()),
                ("on", on.clone()),
                ("least", on_mm.to_string()),
            ],
        ),
        SizeRefused::Column {
            of,
            at,
            sides_mm,
            most_mm,
        } => (
            "size-column-closes",
            vec![
                ("of", of.clone()),
                ("at", at.clone()),
                ("has", size_text(Size::Sides(*sides_mm))),
                ("most", size_text(Size::Sides(*most_mm))),
            ],
        ),
    };
    op_failed(op, reason, &vars).data("size", json!(e))
}

/// The refusal of a concrete the country does not sell.
pub(crate) fn no_grade(op: &str, said: &str, have: &[String]) -> CallError {
    let vars = [("said", said.to_string()), ("list", have.join(list_sep()))];
    op_failed(op, "concrete-not-sold", &vars).data("have", json!(have))
}

/// Parts of the frame `now` by the size they have in another one, `was`: each group with that
/// size under `key`, and of slabs how much lower the ceiling under them comes.
fn groups(ids: &[String], (now, was): (&Project, &Project), key: &str) -> Vec<Value> {
    let mut by: Vec<(Option<Size>, Vec<&String>)> = Vec::new();
    for id in ids {
        let own = size_of(was, id);
        match by.iter_mut().find(|g| g.0 == own) {
            Some(g) => g.1.push(id),
            None => by.push((own, vec![id])),
        }
    }
    let one = |(own, ids): (Option<Size>, Vec<&String>)| {
        let mut out = json!({ "ids": ids });
        let Some(own) = own else {
            return out;
        };
        out[key] = size_json(own);
        let slab = matches!(part_of(now, ids[0]), Some(Part::Deck(_)));
        let new = size_of(now, ids[0]).and_then(Size::thick);
        if let Some((new, old)) = new.zip(own.thick()).filter(|_| slab) {
            out["ceiling_lower_mm"] = json!(new - old);
        }
        out
    };
    by.into_iter().map(one).collect()
}

/// The frame the program would make of the same plan without what a person has fixed.
fn usual(model: &Project, country: &Country, seq: u64) -> Option<Project> {
    let mut free = model.clone();
    free.design_settings.sizes.clear();
    free.design_settings.concrete = None;
    derive(&free, country, seq).ok().map(|x| x.0)
}

/// Adds to the answer of `struct.derive` what the fixed sizes came to (`fixed`), what else is
/// larger or smaller because of them (`follows`), the concrete a person has chosen, and the
/// records whose part is there no longer (`released`).
pub(crate) fn fixed_answer(
    answer: &mut Value,
    before: &Project,
    country: &Country,
    (next, report): (&Project, &Report),
    seq: u64,
) {
    let set = &next.design_settings;
    if let Some(c) = &set.concrete {
        answer["concrete"] = json!({"grade": c.grade, "class": c.class});
    }
    if !report.dropped.is_empty() {
        let list = report.dropped.join(list_sep());
        let note = reason_text("size-part-gone").replace("{list}", &list);
        answer["released"] = json!({"of": report.dropped, "note": note});
    }
    if report.fixed.is_empty() && set.concrete.is_none() {
        return;
    }
    let Some(free) = usual(before, country, seq) else {
        return;
    };
    let size = |of: &str| set.sizes.iter().find(|s| s.of == of).and_then(Size::of);
    let fixed: Vec<Value> = report
        .fixed
        .iter()
        .filter_map(|f| {
            let on = groups(&f.on, (next, &free), "usual");
            Some(json!({"of": f.of, "size": size_json(size(&f.of)?), "on": on}))
        })
        .collect();
    if !fixed.is_empty() {
        answer["fixed"] = json!(fixed);
    }
    // What a person has not fixed and is not what it would be.
    let mine: Vec<&String> = report.fixed.iter().flat_map(|f| &f.on).collect();
    let mut by: Vec<([Size; 2], Vec<String>)> = Vec::new();
    for ids in sikkatu_struct::parts(next).into_values() {
        for id in ids.into_iter().filter(|id| !mine.contains(&id)) {
            let Some(pair) = size_of(&free, &id).zip(size_of(next, &id)) else {
                continue;
            };
            let pair = [pair.0, pair.1];
            if pair[0] == pair[1] {
                continue;
            }
            match by.iter_mut().find(|g| g.0 == pair) {
                Some(g) => g.1.push(id),
                None => by.push((pair, vec![id])),
            }
        }
    }
    for g in &mut by {
        g.1.sort_by(|a, b| cmp_ids(a, b));
    }
    by.sort_by(|a, b| cmp_ids(&a.1[0], &b.1[0]));
    let piles = [&free, next].map(|p| p.structure.piles.len());
    let mut follows = json!({});
    if !by.is_empty() {
        let one = |(pair, ids): ([Size; 2], Vec<String>)| {
            let [usual, size] = pair.map(size_json);
            json!({"ids": ids, "usual": usual, "size": size})
        };
        follows["sizes"] = json!(by.into_iter().map(one).collect::<Vec<Value>>());
    }
    if piles[0] != piles[1] {
        follows["piles"] = json!({"usual": piles[0], "now": piles[1]});
    }
    if follows != json!({}) {
        answer["follows"] = follows;
    }
}

/// What a person has fixed, for an answer: sizes, and the concrete.
pub(crate) fn fixed_list(model: &Project) -> Value {
    let set = &model.design_settings;
    let one = |s: &FixedSize| Some(json!({"of": s.of, "size": size_json(Size::of(s)?)}));
    let mut out = json!({ "sizes": set.sizes.iter().filter_map(one).collect::<Vec<Value>>() });
    if let Some(c) = &set.concrete {
        out["concrete"] = json!(c.grade);
    }
    out
}

/// The kind of what a record is of.
pub(crate) fn word_of(model: &Project, of: &str) -> Option<SizeWord> {
    match SizeOf::parse(of)? {
        SizeOf::Word(w) => Some(w),
        SizeOf::Part(_, "col") => Some(SizeWord::Columns),
        SizeOf::Part(_, "bem") => Some(SizeWord::Beams),
        SizeOf::Part(_, "slb") => Some(SizeWord::Slabs),
        SizeOf::Part(id, _) => part_of(model, id).map(Part::word),
    }
}

/// Gives a size back to the program.
fn release(model: &mut Project, i: usize, of: &str) -> Result<Vec<String>, CallError> {
    let path = format!("/release/{i}");
    let named = [("of", of.to_string())];
    let none = || bad_arg(OP, &path, "size-not-fixed", &named);
    if of == CONCRETE {
        return match model.design_settings.concrete.take() {
            Some(_) => Ok(vec![of.to_string()]),
            None => Err(none()),
        };
    }
    let goes = |s: &FixedSize| match SizeOf::parse(of) {
        Some(SizeOf::Word(w)) => word_of(model, &s.of) == Some(w),
        _ => {
            let same = part_of(model, of).is_some_and(|p| part_of(model, &s.of) == Some(p));
            s.of == of || same
        }
    };
    let sizes = &model.design_settings.sizes;
    let (out, stay): (Vec<FixedSize>, Vec<FixedSize>) = sizes.iter().cloned().partition(goes);
    if out.is_empty() {
        // Its size is that of all of its kind.
        let word = word_of(model, of);
        let all = stay
            .iter()
            .find(|s| matches!(SizeOf::parse(&s.of), Some(SizeOf::Word(w)) if Some(w) == word));
        return Err(match all {
            Some(all) => {
                let vars = [("of", of.to_string()), ("word", all.of.clone())];
                bad_arg(OP, &path, "size-by-word", &vars)
            }
            None => none(),
        });
    }
    model.design_settings.sizes = stay;
    Ok(out.into_iter().map(|s| s.of).collect())
}

/// Writes a size down in place of what the part had: the size as it is taken, a multiple of
/// 10 mm within what there may be.
fn fix(model: &mut Project, i: usize, s: &SizeSaid, source: Source) -> Result<Size, CallError> {
    let path = format!("/sizes/{i}");
    let of = [("of", s.of.clone())];
    let part = match SizeOf::parse(&s.of) {
        Some(SizeOf::Part(id, _)) => match part_of(model, id) {
            Some(part) => Some(part),
            None => return Err(bad_arg(OP, &format!("{path}/of"), "size-no-part", &of)),
        },
        _ => None,
    };
    let fields = || bad_arg(OP, &path, "size-fields", &[]);
    let said = s.size().ok_or_else(fields)?;
    let word = word_of(model, &s.of).ok_or_else(fields)?;
    let round = |v: i64| (v + size_step() - 1).div_euclid(size_step()) * size_step();
    let [least, most] = limits(word);
    let size = match (said, least, most) {
        (Size::Thick(t), Size::Thick(a), Size::Thick(z)) => {
            let t = round(t.clamp(0, i64::from(u32::MAX)));
            check_range(&path, &s.of, ("thickness_mm", t), [a, z])?;
            Size::Thick(t)
        }
        (Size::Sides(v), Size::Sides(a), Size::Sides(z)) => {
            let v = v.map(|v| round(v.clamp(0, i64::from(u32::MAX))));
            for (k, name) in ["b_mm", "h_mm"].into_iter().enumerate() {
                check_range(&path, &s.of, (name, v[k]), [a[k], z[k]])?;
            }
            Size::Sides(v)
        }
        _ => return Err(fields()),
    };
    let record = FixedSize {
        of: s.of.clone(),
        thickness_mm: size.thick().map(Mm),
        b_mm: size.sides().map(|v| Mm(v[0])),
        h_mm: size.sides().map(|v| Mm(v[1])),
        source,
    };
    let same = |o: &FixedSize| {
        o.of == s.of || part.is_some_and(|p| part_of(model, &o.of).is_some_and(|q| q == p))
    };
    let old = model.design_settings.sizes.iter().position(same);
    match old {
        Some(k) => model.design_settings.sizes[k] = record,
        None => model.design_settings.sizes.push(record),
    }
    Ok(size)
}

fn check_range(
    path: &str,
    of: &str,
    (name, has): (&str, i64),
    [least, most]: [i64; 2],
) -> Result<(), CallError> {
    let (reason, limit) = match has {
        v if v < least => ("size-small", least),
        v if v > most => ("size-large", most),
        _ => return Ok(()),
    };
    let vars = [
        ("of", of.to_string()),
        ("has", has.to_string()),
        ("limit", limit.to_string()),
    ];
    let e = bad_arg(OP, &format!("{path}/{name}"), reason, &vars);
    Err(e.data("limit_mm", json!(limit)))
}

/// The concrete a person has named: one of those the country sells, and no weaker than a frame
/// may have.
fn concrete(
    model: &Project,
    country: &Country,
    said: &str,
    source: Source,
) -> Result<FixedConcrete, CallError> {
    let package = model.meta.norm_package.as_str();
    let norms = sikkatu_norms::package(package).ok_or_else(|| {
        let package = [("package", package.to_string())];
        op_failed(OP, "norm-package-unknown", &package)
    })?;
    let strength = |class: &str| norms.concrete(class).map_or(0.0, |c| c.rb_mpa);
    let least = &struct_rules().concrete.class;
    let holds = |class: &str| strength(class) >= strength(least);
    let wrong = |reason: &'static str| {
        let all = mixes(country, norms).into_iter();
        let have: Vec<String> = all.filter(|g| holds(&g.1)).map(|g| mix_name(&g)).collect();
        let vars = [
            ("said", said.to_string()),
            ("least", least.clone()),
            ("list", have.join(list_sep())),
        ];
        bad_arg(OP, "/concrete", reason, &vars).data("have", json!(have))
    };
    let (grade, class) = mix(country, norms, said).ok_or_else(|| wrong("concrete-not-sold"))?;
    if !holds(&class) {
        return Err(wrong("concrete-weak"));
    }
    Ok(FixedConcrete {
        grade,
        class,
        source,
    })
}

/// `design.set`.
fn design_set(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: DesignSetArgs = typed(args)?;
    let source = || match (&a.quote, &a.from) {
        (_, Some(f)) => Source::File {
            file: f.file.clone(),
            pointer: f.pointer.clone(),
        },
        (q, None) => Source::User {
            op: std::num::NonZeroU64::new(ctx.seq).expect("journal lines start at 1"),
            quote: q.as_deref().unwrap_or_default().trim().to_string(),
        },
    };
    let place = place_of(model);
    let files = local_bytes(OP, ctx, a.local.as_ref(), &LOCAL)?;
    let (country, _) = with_local(OP, &place, &files)?;
    let before = model.clone();
    let mut released = Vec::new();
    for (i, of) in a.release.iter().enumerate() {
        released.extend(release(model, i, of)?);
    }
    let mut now = Vec::new();
    for (i, s) in a.sizes.iter().enumerate() {
        now.push((s, fix(model, i, s, source())?));
    }
    let mix = a.concrete.as_deref();
    let mix = mix.map(|said| concrete(model, &country, said, source()));
    let mix = mix.transpose()?;
    if mix.is_some() {
        model.design_settings.concrete = mix.clone();
    }
    // The frame as it will be; where there is no plan yet, or no frame can be made of it anyway,
    // nobody knows.
    let tried = match derive(model, &country, ctx.seq) {
        Ok((next, report)) => Some((next, report)),
        Err(Refused::NoPlan) => None,
        Err(e @ Refused::Size(_)) => return Err(refused(OP, model, e)),
        Err(e) => match derive(&before, &country, ctx.seq) {
            Ok(_) => return Err(refused(OP, model, e)),
            Err(_) => None,
        },
    };
    // What the parts had: in the frame there is, or in the one the program would make.
    let had = match before.structure.columns.is_empty() {
        true => usual(&before, &country, ctx.seq),
        false => Some(before.clone()),
    };
    let mut out = json!({});
    let sizes: Vec<Value> = now
        .iter()
        .map(|(s, size)| {
            let mut v = json!({"of": s.of, "size": size_json(*size)});
            if s.size() != Some(*size) {
                let said = s.size().map_or(String::new(), size_text);
                let note = reason_text("size-rounded");
                let note = note
                    .replace("{said}", &said)
                    .replace("{now}", &size_text(*size));
                v["note"] = json!(note);
            }
            let on = tried
                .as_ref()
                .and_then(|(_, r)| r.fixed.iter().find(|f| f.of == s.of));
            if let (Some(on), Some((next, _)), Some(had)) = (on, &tried, &had) {
                v["on"] = json!(groups(&on.on, (next, had), "was"));
            }
            v
        })
        .collect();
    if !sizes.is_empty() {
        out["fixed"] = json!(sizes);
    }
    if let Some(c) = &mix {
        out["concrete"] = json!({"grade": c.grade, "class": c.class});
    }
    if !released.is_empty() {
        out["released"] = json!(released);
    }
    // Parts that keep a size of their own beside the word for their kind.
    let own = |s: &&FixedSize| {
        let part = matches!(SizeOf::parse(&s.of), Some(SizeOf::Part(..)));
        let mut words = a.sizes.iter();
        let kind = word_of(model, &s.of);
        let word =
            words.any(|w| matches!(SizeOf::parse(&w.of), Some(SizeOf::Word(x)) if Some(x) == kind));
        part && word && !a.sizes.iter().any(|w| w.of == s.of)
    };
    let keep: Vec<Value> = model
        .design_settings
        .sizes
        .iter()
        .filter(own)
        .filter_map(|s| Some(json!({"of": s.of, "size": size_json(Size::of(s)?)})))
        .collect();
    if !keep.is_empty() {
        out["keep_their_own"] = json!(keep);
    }
    if !model.structure.columns.is_empty() {
        out["next"] = json!(reason_text("size-frame-stale"));
    }
    Ok(out)
}

/// The operation that fixes sizes.
pub fn ops() -> Vec<OpDef> {
    vec![OpDef {
        name: OP,
        effect: EffectRule::Fixed(Effect::Destructive),
        llm: LlmUse::None,
        agent: true,
        phase: 5,
        kind: Kind::Write(design_set),
        args: parse_args::<DesignSetArgs>,
        schema: schema_of::<DesignSetArgs>,
        prepare: Some(prepare),
    }]
}
