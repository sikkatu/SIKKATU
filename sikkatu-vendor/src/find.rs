// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where the documents of makers are (`data/mep/vendor_docs.json`): those the program knows, with
//! their addresses, the words to look for others by, and the sites of the makers themselves. It
//! works without a network and fetches nothing: who has a browser does that and gives the file to
//! `vendor.ingest`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use sikkatu_model::Sha256Hex;

use crate::kinds::Kind;

/// The free ground a document draws round an outdoor unit, mm, and the page it is drawn on: the
/// tables of a document do not say it, so it was read by eye.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawn {
    pub page: u32,
    pub front_mm: u32,
    pub back_mm: u32,
    pub side_mm: u32,
    pub between_mm: u32,
}

/// A document the program knows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Known {
    pub maker: String,
    pub series: String,
    pub title: String,
    pub kinds: Vec<Kind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    /// The language it is in.
    pub lang: String,
    pub pages: u32,
    /// Of the file it was read from; none for one that its site makes anew every time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<Sha256Hex>,
    pub url: String,
    /// The set of things that work together it is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suits: Option<String>,
    /// The room round an outdoor unit, where it is only drawn.
    #[serde(default, skip_serializing)]
    pub drawn: Option<Drawn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Data {
    #[allow(dead_code)]
    note: String,
    docs: Vec<Known>,
    search: BTreeMap<Kind, BTreeMap<String, String>>,
    sites: BTreeMap<String, Vec<String>>,
}

fn data() -> &'static Data {
    static D: OnceLock<Data> = OnceLock::new();
    D.get_or_init(|| {
        serde_json::from_str(include_str!("../../data/mep/vendor_docs.json"))
            .unwrap_or_else(|e| panic!("data/mep/vendor_docs.json: {e}"))
    })
}

/// The documents the program knows.
pub fn known() -> &'static [Known] {
    &data().docs
}

/// What there is about something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FoundDocs {
    pub docs: Vec<Known>,
    /// What to type into a search engine.
    pub search: Vec<String>,
    /// The sites to believe first.
    pub sites: Vec<String>,
}

/// The words of a text, in small letters.
fn words(text: &str) -> Vec<String> {
    let of = |c: char| !(c.is_alphanumeric() || "+-".contains(c));
    text.to_lowercase()
        .split(of)
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Looks for documents of a kind (any, without it) by words: a maker, a series, a model.
pub fn find(kind: Option<Kind>, query: &str) -> FoundDocs {
    let asked = words(query);
    let of_kind = |d: &&Known| kind.is_none_or(|k| d.kinds.contains(&k));
    let hits = |d: &Known| {
        let own = words(&format!("{} {} {}", d.maker, d.series, d.title)).join(" ");
        asked.iter().filter(|w| own.contains(w.as_str())).count()
    };
    let mut docs: Vec<(usize, &Known)> = known()
        .iter()
        .filter(of_kind)
        .map(|d| (hits(d), d))
        .collect();
    let most = docs.iter().map(|(n, _)| *n).max().unwrap_or(0);
    docs.retain(|(n, _)| asked.is_empty() || (*n > 0 && *n == most));
    let docs: Vec<Known> = docs.into_iter().map(|(_, d)| d.clone()).collect();
    // The words of the user in the place of the maker and the series.
    let filled = |t: &String| {
        let t = t.replace("{maker} {series}", query.trim());
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let kinds: Vec<Kind> = kind.map_or_else(|| Kind::ALL.to_vec(), |k| vec![k]);
    let all = kinds.iter().filter(|_| kind.is_some() || !asked.is_empty());
    let search = all
        .filter_map(|k| data().search.get(k))
        .flat_map(|by| by.values().map(filled))
        .collect();
    let maker = |name: &String| asked.is_empty() || words(name).iter().all(|w| asked.contains(w));
    let mut sites: Vec<String> = data()
        .sites
        .iter()
        .filter(|(m, _)| maker(m))
        .flat_map(|(_, s)| s.clone())
        .collect();
    if sites.is_empty() {
        sites = data().sites.values().flatten().cloned().collect();
    }
    FoundDocs {
        docs,
        search,
        sites,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_is_found_by_its_kind_and_its_words() {
        let of = |k: Option<Kind>, q: &str| {
            find(k, q)
                .docs
                .into_iter()
                .map(|d| d.series)
                .collect::<Vec<_>>()
        };
        assert_eq!(of(Some(Kind::VrfHydro), ""), ["SMK-D140HHN1-3"]);
        assert_eq!(of(None, "midea v6r"), ["V6R", "SMK-D140HHN1-3"]);
        assert_eq!(of(Some(Kind::VrfIndoor), "midea wall"), ["MI2-G"]);
        assert!(of(Some(Kind::Tank), "bosch").is_empty());
        let f = find(Some(Kind::Tank), "Bosch");
        assert_eq!(
            f.search[0],
            "Bosch hot water cylinder heat pump coil surface data sheet pdf"
        );
        assert_eq!(find(Some(Kind::Drain), "wavin").sites, ["wavin.com"]);
    }

    #[test]
    fn the_list_holds_together() {
        for d in known() {
            assert!(
                d.url.starts_with("https://") && d.url.contains(".pdf"),
                "{}",
                d.url
            );
            assert!(!d.kinds.is_empty() && d.pages > 0, "{}", d.title);
        }
        for kind in Kind::ALL {
            assert!(data().search.contains_key(&kind), "{kind}: no words");
            assert!(
                kind == Kind::VrfJoints || known().iter().any(|d| d.kinds.contains(&kind)),
                "{kind}"
            );
        }
    }
}
