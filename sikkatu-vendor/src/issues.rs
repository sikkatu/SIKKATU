// SPDX-License-Identifier: AGPL-3.0-or-later
//! The findings about a pack, in the codes of the program: `vendor-conflict` for what is printed
//! or read otherwise in two places, `vendor-incomplete` for what is not there, and
//! `vendor-unconfirmed` for a pack a house is designed by and nobody has confirmed as it is.

use serde_json::json;
use sikkatu_model::lang::list_sep;
use sikkatu_model::mep::PackRef;
use sikkatu_model::{Code, Issue, Project};

use crate::kinds::Kind;
use crate::names::names;
use crate::pack::{about, at, Pack, Status};
use crate::read::Item;
use crate::review::Review;
use crate::show::{in_words, label};
use crate::take::RANGE;

/// How many missing things a sentence names.
const NAMED: usize = 5;

/// A path in words: `MV6-R252WV2RN1: Gas pipe`.
pub fn path_words(kind: Kind, path: &str) -> String {
    let n = names();
    if let Some(curve) = path.strip_prefix("curves/") {
        return n.curve(curve).to_string();
    }
    match about(kind.spec(), path) {
        Some(a) if a.name.is_empty() => format!("{}: {}", n.part(kind, &a.part), label(&a.field)),
        Some(a) => format!("{}: {}", a.name, label(&a.field)),
        None => n.part(kind, path).to_string(),
    }
}

fn conflict(pack: &Pack, i: &Item) -> Issue {
    let spec = pack.kind.spec();
    let field = at(spec, &i.path).and_then(|a| {
        let name = a.field.split('.').next().unwrap_or_default().to_string();
        spec.parts.get(&a.part)?.fields.get(&name)
    });
    let n = names();
    let value = |c: &crate::read::Candidate| {
        let text = field.map_or_else(|| c.v.to_string(), |f| in_words(f, &c.v));
        let page = c.src.split(':').nth(1).unwrap_or_default();
        n.on_page.replace("{text}", &text).replace("{page}", page)
    };
    let values: Vec<String> = i.values.iter().map(value).collect();
    let (what, all) = (path_words(pack.kind, &i.path), values.join(list_sep()));
    let detail = format!("{}, {what}: {} \u{2014} {all}", pack.pack, n.code(&i.code));
    let code = if i.code == RANGE {
        Code::VendorIncomplete
    } else {
        Code::VendorConflict
    };
    let src: Vec<&String> = i.values.iter().map(|c| &c.src).collect();
    let v: Vec<_> = i.values.iter().map(|c| &c.v).collect();
    Issue::new(code, Vec::new(), &[("detail", detail)])
        .with_data("pack", json!(pack.pack))
        .with_data("path", json!(i.path))
        .with_data("why", json!(i.code))
        .with_data("values", json!(v))
        .with_data("src", json!(src))
}

/// What keeps a pack from being confirmed, and what it has not.
pub fn issues(pack: &Pack, review: &Review) -> Vec<Issue> {
    let mut out: Vec<Issue> = review.open.iter().map(|i| conflict(pack, i)).collect();
    let missing: Vec<&String> = review.must.iter().chain(&review.need).collect();
    if !missing.is_empty() {
        let mut words: Vec<String> = Vec::new();
        for p in &missing {
            let w = path_words(pack.kind, p);
            if !words.contains(&w) {
                words.push(w);
            }
        }
        let more = if words.len() > NAMED { "\u{2026}" } else { "" };
        words.truncate(NAMED);
        let detail = format!("{}: {}{more}", pack.pack, words.join(list_sep()));
        out.push(
            Issue::new(Code::VendorIncomplete, Vec::new(), &[("detail", detail)])
                .with_data("pack", json!(pack.pack))
                .with_data("missing", json!(missing)),
        );
    }
    out
}

/// What is wrong with the packs a house refers to; `read` gives a pack by its name with what a
/// person has to look at in it, and none when it is not there or cannot be read.
pub fn of_house(model: &Project, read: impl Fn(&str) -> Option<(Pack, Review)>) -> Vec<Issue> {
    let mut out = Vec::new();
    for reference in &model.mep.inputs.packs {
        let pack = read(&reference.pack);
        out.extend(unconfirmed(reference, pack.as_ref().map(|(p, _)| p)));
        if let Some((pack, mut review)) = pack {
            review.need.retain(|path| asked(model, &pack, path));
            out.extend(issues(&pack, &review));
        }
    }
    out
}

/// Whether the house needs what is missing at `path` of a pack: of the machines the papers list
/// only those that stand in it, and nothing of papers nothing is from (PR 8.5). A manual tells
/// more of some sizes than of others, and it is no fault of a house that has none of them.
fn asked(model: &Project, pack: &Pack, path: &str) -> bool {
    let name = Some(&pack.pack);
    let mut own = model
        .mep
        .equipment
        .iter()
        .filter(|e| e.pack.as_ref() == name);
    match about(pack.kind.spec(), path) {
        Some(a) if a.part == "items" && !a.name.is_empty() => {
            own.any(|e| e.model.as_ref() == Some(&a.name))
        }
        _ => own.next().is_some() || model.mep.nets.iter().any(|n| n.pack.as_ref() == name),
    }
}

/// The finding about a pack a house refers to, when it is not there, or is not what was
/// confirmed.
pub fn unconfirmed(reference: &PackRef, pack: Option<&Pack>) -> Option<Issue> {
    let n = names();
    let why = match pack {
        None => &n.gone,
        Some(p) if p.sha256() != reference.sha256 => &n.changed,
        Some(p) if p.status != Status::Confirmed => &n.draft,
        Some(_) => return None,
    };
    let detail = format!("{}, {why}", reference.pack);
    let issue = Issue::new(Code::VendorUnconfirmed, Vec::new(), &[("detail", detail)]);
    Some(issue.with_data("pack", json!(reference.pack)))
}
