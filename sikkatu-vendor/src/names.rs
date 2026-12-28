// SPDX-License-Identifier: AGPL-3.0-or-later
//! The names of what a pack holds, as a person reads them (`data/texts_*.json`, object
//! `vendor`): `Refrigerant charge` for `charge_kg`.

use std::collections::BTreeMap;

use serde::Deserialize;
use sikkatu_model::lang::{object, ByLang, TextFile};

use crate::kinds::{Field, Kind};

/// The words of the current language.
#[derive(Debug, Deserialize)]
pub struct Names {
    pub kinds: BTreeMap<String, String>,
    pub parts: BTreeMap<String, String>,
    pub fields: BTreeMap<String, String>,
    pub choices: BTreeMap<String, String>,
    pub units: BTreeMap<String, String>,
    /// What works together with what.
    pub suits: BTreeMap<String, String>,
    /// The ends of a range and the sides of a body.
    pub subs: BTreeMap<String, String>,
    /// What is wrong with a value, by its code.
    pub codes: BTreeMap<String, String>,
    /// The curves a document draws.
    pub curves: BTreeMap<String, String>,
    /// A value and its page: `22.4 kW (page {page})`.
    pub on_page: String,
    /// A pack a house refers to that is gone, has changed, or is a draft.
    pub gone: String,
    pub changed: String,
    pub draft: String,
}

pub fn names() -> &'static Names {
    static N: ByLang<Names> = ByLang::new();
    object(TextFile::Texts, "vendor", &N)
}

fn of<'a>(all: &'a BTreeMap<String, String>, name: &'a str) -> &'a str {
    all.get(name).map_or(name, String::as_str)
}

impl Names {
    pub fn kind(&self, kind: Kind) -> &str {
        of(&self.kinds, kind.as_str())
    }

    pub fn part<'a>(&'a self, kind: Kind, part: &'a str) -> &'a str {
        self.parts
            .get(&format!("{kind}/{part}"))
            .map_or(part, String::as_str)
    }

    /// The name of a field: `size_mm` or `size_mm.w`.
    pub fn field<'a>(&'a self, field: &'a str) -> &'a str {
        of(&self.fields, field.split('.').next().unwrap_or(field))
    }

    pub fn choice<'a>(&'a self, choice: &'a str) -> &'a str {
        of(&self.choices, choice)
    }

    pub fn sub<'a>(&'a self, sub: &'a str) -> &'a str {
        of(&self.subs, sub)
    }

    pub fn code<'a>(&'a self, code: &'a str) -> &'a str {
        of(&self.codes, code)
    }

    pub fn curve<'a>(&'a self, curve: &'a str) -> &'a str {
        of(&self.curves, curve)
    }

    /// The unit of a field; empty for one without.
    pub fn unit(&self, f: &Field) -> &str {
        f.of.as_ref()
            .and_then(|q| self.units.get(q))
            .map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check, read, take};
    use sikkatu_model::lang::{with, Lang};

    const CODES: [&str; 12] = [
        read::READINGS,
        read::CONFLICT,
        read::ONCE,
        take::RANGE,
        take::UNIT,
        take::ORDER,
        take::HOLE,
        check::SIZE,
        check::GAP,
        check::FALLS,
        check::INDEX,
        check::POWER,
    ];

    #[test]
    fn everything_has_a_name_in_every_language() {
        for l in [Lang::Ru, Lang::En, Lang::ZhCn, Lang::Th, Lang::EsMx] {
            with(l, || {
                let n = names();
                for d in crate::find::known() {
                    assert!(
                        d.suits.as_ref().is_none_or(|s| n.suits.contains_key(s)),
                        "{l:?} {}",
                        d.title
                    );
                }
                for sub in ["min", "nom", "max", "w", "h", "d"] {
                    assert!(n.subs.contains_key(sub), "{l:?} {sub}");
                }
                for code in CODES {
                    assert!(n.codes.contains_key(code), "{l:?} {code}");
                }
                for kind in Kind::ALL {
                    for curve in kind.spec().curves.names() {
                        assert!(n.curves.contains_key(curve), "{l:?} {curve}");
                    }
                    assert!(n.kinds.contains_key(kind.as_str()), "{l:?} {kind}");
                    for (part, p) in kind.spec().parts.iter() {
                        assert!(
                            n.parts.contains_key(&format!("{kind}/{part}")),
                            "{l:?} {kind}/{part}"
                        );
                        for (field, f) in p.fields.iter() {
                            assert!(n.fields.contains_key(field), "{l:?} {field}");
                            let unit = f.of.as_ref().is_none_or(|q| n.units.contains_key(q));
                            assert!(unit, "{l:?} {field}: its unit");
                            for (c, _) in &f.choices {
                                assert!(n.choices.contains_key(c), "{l:?} {c}");
                            }
                        }
                    }
                }
            });
        }
    }
}
