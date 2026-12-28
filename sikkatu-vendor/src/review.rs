// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a person has to look at before a pack is confirmed, `inputs/vendor/<pack>/review.json`:
//! what is not settled and so is not in the pack, what is in it and may be wrong, what is
//! missing, what the document only draws, and what nobody could read.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sikkatu_model::Sha256Hex;

use crate::check::{missing, odd, FALLS, GAP, INDEX, POWER, SIZE};
use crate::pack::{at, Lost, Pack};
use crate::read::{Candidate, Item, Settled};

/// Pages nothing was read from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unread {
    /// The document, `d1`.
    pub doc: String,
    pub pages: Vec<u32>,
    pub why: Why,
}

/// Why.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// They are pictures: no text to take a number from.
    Picture,
    /// The language model gave no answer about their tables.
    Model,
    /// Nobody could tell what the rows of their tables are of.
    Nameless,
}

/// The file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub pack: String,
    /// Of what the pack said then ([`Pack::sha256`]).
    pub sha256: Sha256Hex,
    /// Not in the pack until a person says what it is; a pack with these is not confirmed.
    pub open: Vec<Item>,
    /// In the pack; a person looks at the page before confirming.
    pub look: Vec<Item>,
    /// Fields without which their records say nothing; a pack without these is not confirmed.
    pub must: Vec<String>,
    /// What a system cannot be designed without.
    pub need: Vec<String>,
    /// Curves a document only draws.
    pub curves: Vec<Candidate>,
    pub unread: Vec<Unread>,
}

/// What the program finds by itself whenever it looks.
const OWN: [&str; 5] = [SIZE, GAP, FALLS, INDEX, POWER];

/// Whether an item is of the record `path`, `items/SMK-D140HHN1-3`.
fn is_of(pack: &Pack, i: &Item, path: &str) -> bool {
    at(pack.kind.spec(), &i.path).is_some_and(|a| format!("{}/{}", a.part, a.name) == path)
}

impl Review {
    /// Of a pack that was read (`settled`) or that came whole.
    pub fn of(
        pack: &Pack,
        settled: Settled,
        curves: Vec<Candidate>,
        unread: Vec<Unread>,
    ) -> Review {
        let mut out = Review {
            pack: pack.pack.clone(),
            sha256: pack.sha256(),
            open: settled.open,
            look: settled.look,
            must: Vec::new(),
            need: Vec::new(),
            curves,
            unread,
        };
        out.renew(pack);
        out
    }

    /// Whether something of the record `path` is still open.
    pub fn asks(&self, pack: &Pack, path: &str) -> bool {
        self.open.iter().any(|i| is_of(pack, i, path))
    }

    /// The same of the pack as it is now; `settled` is the path a person has just settled: of a
    /// value, or of a record he has taken out.
    pub fn after(mut self, pack: &Pack, settled: &str) -> Review {
        let other = |i: &Item| i.path != settled && !is_of(pack, i, settled);
        self.open.retain(other);
        self.look.retain(other);
        self.renew(pack);
        self
    }

    /// The same without what the document `doc` says, which is read anew.
    pub fn without(mut self, doc: &str) -> Review {
        let other = |src: &str| src.split(':').next() != Some(doc);
        for all in [&mut self.open, &mut self.look] {
            for i in all.iter_mut() {
                i.values.retain(|c| other(&c.src));
            }
            all.retain(|i| !i.values.is_empty());
        }
        self.curves.retain(|c| other(&c.src));
        self.unread.retain(|u| u.doc != doc);
        self
    }

    /// The same with the pages of what could not stand in the pack.
    pub fn with_lost(mut self, lost: &[Lost]) -> Review {
        let page = |src: &String| {
            let mut words = src.split(':');
            Some((
                words.next()?.to_string(),
                words.next()?.parse::<u32>().ok()?,
            ))
        };
        let of = lost.iter().flat_map(|l| &l.from).filter_map(page);
        let all: BTreeSet<(String, u32)> = of.collect();
        for (doc, page) in all {
            let mut own = self.unread.iter_mut().filter(|u| u.doc == doc);
            match own.find(|u| u.why == Why::Nameless) {
                Some(u) if u.pages.contains(&page) => {}
                Some(u) => {
                    u.pages.push(page);
                    u.pages.sort_unstable();
                }
                None => self.unread.push(Unread {
                    doc,
                    pages: vec![page],
                    why: Why::Nameless,
                }),
            }
        }
        self
    }

    fn renew(&mut self, pack: &Pack) {
        // What a person can say nothing about is not asked.
        self.open.retain(|i| pack.takes(&i.path));
        // A curve whose points are there is no picture any more.
        let spec = pack.kind.spec();
        self.curves.retain(|c| {
            let curve = c.v.as_str().and_then(|n| spec.curves.get(n));
            curve.is_none_or(|c| pack.records(&c.part).is_empty())
        });
        self.look.retain(|i| !OWN.contains(&&i.code[..]));
        self.look.extend(odd(pack));
        let missing = missing(pack);
        // What is open is not missing: it is there, and a person says which.
        let open = |p: &String| {
            self.open
                .iter()
                .any(|i| i.path == *p || i.path.starts_with(&format!("{p}/")))
        };
        self.must = missing.must.into_iter().filter(|p| !open(p)).collect();
        self.need = missing.need.into_iter().filter(|p| !open(p)).collect();
        self.sha256 = pack.sha256();
    }

    /// Whether the pack can be confirmed.
    pub fn is_settled(&self) -> bool {
        self.open.is_empty() && self.must.is_empty()
    }

    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).expect("a review is plain JSON") + "\n"
    }

    pub fn read(text: &str) -> Result<Review, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Fault;

    fn item(path: &str, from: &[&str]) -> Item {
        let one = |src: &&str| Candidate {
            v: 1.into(),
            src: src.to_string(),
            q: String::new(),
            by: Vec::new(),
        };
        Item {
            path: path.into(),
            code: "vendor-conflict".into(),
            values: from.iter().map(one).collect(),
        }
    }

    #[test]
    fn a_document_that_is_read_anew_asks_anew() {
        let unread = |doc: &str| Unread {
            doc: doc.into(),
            pages: vec![4],
            why: Why::Model,
        };
        let review = Review {
            pack: "pack".into(),
            sha256: sikkatu_model::sha256_hex(b"pack"),
            open: vec![item("a", &["d1:1:#1", "d2:1:#1"]), item("b", &["d1:2:#1"])],
            look: vec![item("c", &["d2:3:#1"]), item("d", &["d1:3:#1"])],
            must: Vec::new(),
            need: Vec::new(),
            curves: item("e", &["d1:5:cover", "d2:6:cover"]).values,
            unread: vec![unread("d1"), unread("d2")],
        };
        let left = review.without("d1");
        assert_eq!(left.open, [item("a", &["d2:1:#1"])]);
        assert_eq!(left.look, [item("c", &["d2:3:#1"])]);
        assert_eq!(left.curves, item("e", &["d2:6:cover"]).values);
        assert_eq!(left.unread, [unread("d2")]);
        // The pages of what was left out are named once, however often the pack is opened.
        let lost = |from: &[&str]| Lost {
            fault: Fault {
                path: String::new(),
                what: String::new(),
            },
            from: from.iter().map(|s| s.to_string()).collect(),
        };
        let all = [
            lost(&["d2:9:#1", "d2:4:1-1"]),
            lost(&["owner"]),
            lost(&["d2:9:#3"]),
        ];
        let told = left.with_lost(&all).with_lost(&all);
        let nameless = Unread {
            doc: "d2".into(),
            pages: vec![4, 9],
            why: Why::Nameless,
        };
        assert_eq!(told.unread, [unread("d2"), nameless]);
    }
}
