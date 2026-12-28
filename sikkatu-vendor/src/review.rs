// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a person has to look at before a pack is confirmed, `inputs/vendor/<pack>/review.json`:
//! what is not settled and so is not in the pack, what is in it and may be wrong, what is
//! missing, what the document only draws, and what nobody could read.

use serde::{Deserialize, Serialize};
use sikkatu_model::Sha256Hex;

use crate::check::{missing, odd, FALLS, GAP, INDEX, POWER, SIZE};
use crate::pack::Pack;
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

    /// The same of the pack as it is now; `settled` is the path a person has just settled.
    pub fn after(mut self, pack: &Pack, settled: &str) -> Review {
        self.open.retain(|i| i.path != settled);
        self.look.retain(|i| i.path != settled);
        self.renew(pack);
        self
    }

    fn renew(&mut self, pack: &Pack) {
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
