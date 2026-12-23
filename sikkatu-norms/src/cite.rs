// SPDX-License-Identifier: AGPL-3.0-or-later
//! Sources of the data files (PR 4.1): a file names each document once, with its edition,
//! and every number of it stands under a `source` that gives a document and a clause.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::Source;

/// A document the data quote.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Document {
    pub doc: String,
    pub edition: String,
}

/// A source as the data write it: the key of a document and the clause.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cite {
    pub doc: String,
    pub clause: String,
}

/// One number with its source.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Number {
    pub v: f64,
    #[allow(dead_code)]
    pub source: Cite,
}

pub(crate) type Documents = BTreeMap<String, Document>;

/// The source in full; an error when the document is not named or a word is missing.
pub(crate) fn whole(documents: &Documents, c: &Cite) -> Result<Source, String> {
    let doc = documents
        .get(&c.doc)
        .ok_or_else(|| format!("no document {}", c.doc))?;
    let source = Source {
        doc: doc.doc.trim().to_string(),
        edition: doc.edition.trim().to_string(),
        clause: c.clause.trim().to_string(),
    };
    if source.doc.is_empty() || source.edition.is_empty() || source.clause.is_empty() {
        return Err(format!(
            "a source without its words: {} {}",
            c.doc, c.clause
        ));
    }
    Ok(source)
}

/// Every number of `v` has a `source` in its own object or in one around it, and every
/// source is whole.
pub(crate) fn every_number_cited(
    documents: &Documents,
    name: &str,
    v: &Value,
) -> Result<(), String> {
    fn walk(d: &Documents, at: &str, v: &Value, cited: bool) -> Result<(), String> {
        match v {
            Value::Number(n) if !cited => Err(format!("{at}: {n} has no source")),
            Value::Array(a) => a
                .iter()
                .enumerate()
                .try_for_each(|(i, x)| walk(d, &format!("{at}[{i}]"), x, cited)),
            Value::Object(m) => {
                if let Some(s) = m.get("source") {
                    let c: Cite =
                        serde_json::from_value(s.clone()).map_err(|e| format!("{at}: {e}"))?;
                    whole(d, &c).map_err(|e| format!("{at}: {e}"))?;
                }
                let cited = cited || m.contains_key("source");
                m.iter()
                    .filter(|(k, _)| *k != "source")
                    .try_for_each(|(k, x)| walk(d, &format!("{at}.{k}"), x, cited))
            }
            _ => Ok(()),
        }
    }
    walk(documents, name, v, false)
}
