// SPDX-License-Identifier: AGPL-3.0-or-later
//! A rule as data (HarnessBIM `verify/code.py` 40-112, `rules/catalog.py` 25-86): the
//! threshold of a norm lives in `data/rules/<package>.json`, not in the code of a check,
//! with its source and its RASE description (applicability, selection, requirement,
//! exception).
//!
//! A pack loads whole or not at all: a rule without `source.doc`, `source.edition` or
//! `source.clause` gives `rule-source-missing`, a rule with an unknown `code`, without
//! `severity`, without `rase` or with a field the format does not know gives
//! `rule-invalid`, and the pack is refused with every such finding.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde::Serialize;
use serde_json::{Map, Value};
use sikkatu_model::{sha256_hex, sort_issues, to_canonical_line, Code, Issue, Severity, Sha256Hex};

/// Where a number of a rule comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub doc: String,
    pub edition: String,
    pub clause: String,
}

/// What a rule applies to, what it selects, what it requires and its exception.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rase {
    pub applicability: String,
    pub selection: String,
    pub requirement: String,
    pub exception: Option<String>,
}

/// One rule of a pack.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rule {
    pub id: String,
    pub code: Code,
    pub severity: Severity,
    pub source: Source,
    pub rase: Rase,
    pub params: Map<String, Value>,
}

/// The rules of one norm package.
#[derive(Clone, Debug, PartialEq)]
pub struct RulePack {
    pub package: String,
    pub rules: Vec<Rule>,
    hash: Sha256Hex,
}

/// A pack as loaded: the pack, or every finding that keeps it out.
pub type Loaded = Result<RulePack, Vec<Issue>>;

/// The packs built into the program.
const BUILT_IN: [(&str, &str); 1] = [("sp-ru", include_str!("../../data/rules/sp-ru.json"))];

fn invalid(detail: &str) -> Issue {
    Issue::new(
        Code::RuleInvalid,
        Vec::new(),
        &[("detail", detail.to_string())],
    )
    .with_data("rule", Value::from(detail))
}

fn text_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn severity_of(v: &Value) -> Option<Severity> {
    match v.as_str()? {
        "error" => Some(Severity::Error),
        "warning" => Some(Severity::Warning),
        "info" => Some(Severity::Info),
        _ => None,
    }
}

const RULE_KEYS: [&str; 6] = ["id", "code", "severity", "source", "rase", "params"];
const RASE_KEYS: [&str; 4] = ["applicability", "selection", "requirement", "exception"];

/// One rule, or the findings that keep it out.
fn rule_of(v: &Value, index: usize) -> Result<Rule, Vec<Issue>> {
    let id = match text_field(v, "id") {
        Some(id) => id.to_string(),
        None => return Err(vec![invalid(&format!("#{}", index + 1))]),
    };
    let mut found = Vec::new();
    let obj = v.as_object().into_iter().flatten();
    if obj.clone().any(|(k, _)| !RULE_KEYS.contains(&k.as_str())) {
        found.push(invalid(&id));
    }
    let source = v.get("source");
    let source = match (
        source.and_then(|s| text_field(s, "doc")),
        source.and_then(|s| text_field(s, "edition")),
        source.and_then(|s| text_field(s, "clause")),
    ) {
        (Some(doc), Some(edition), Some(clause)) => Some(Source {
            doc: doc.into(),
            edition: edition.into(),
            clause: clause.into(),
        }),
        _ => {
            found.push(
                Issue::new(
                    Code::RuleSourceMissing,
                    Vec::new(),
                    &[("detail", id.clone())],
                )
                .with_data("rule", Value::from(id.as_str())),
            );
            None
        }
    };
    let code = v.get("code").and_then(Value::as_str).and_then(Code::parse);
    let severity = v.get("severity").and_then(severity_of);
    let rase = v.get("rase").and_then(|r| {
        let keys_ok = r
            .as_object()?
            .keys()
            .all(|k| RASE_KEYS.contains(&k.as_str()));
        let exception = match r.get("exception") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return None,
        };
        keys_ok.then_some(())?;
        Some(Rase {
            applicability: text_field(r, "applicability")?.into(),
            selection: text_field(r, "selection")?.into(),
            requirement: text_field(r, "requirement")?.into(),
            exception,
        })
    });
    let params = match v.get("params") {
        None => Some(Map::new()),
        Some(Value::Object(m)) => Some(m.clone()),
        Some(_) => None,
    };
    if code.is_none() || severity.is_none() || rase.is_none() || params.is_none() {
        found.push(invalid(&id));
    }
    match (found.is_empty(), code, severity, source, rase, params) {
        (true, Some(code), Some(severity), Some(source), Some(rase), Some(params)) => Ok(Rule {
            id,
            code,
            severity,
            source,
            rase,
            params,
        }),
        _ => Err(found),
    }
}

impl RulePack {
    /// Reads a pack; every rule must hold, or the pack is refused with all the findings.
    pub fn from_json(text: &str) -> Result<RulePack, Vec<Issue>> {
        let v: Value = serde_json::from_str(text).map_err(|_| vec![invalid("pack")])?;
        let package = match text_field(&v, "package") {
            Some(p) => p.to_string(),
            None => return Err(vec![invalid("package")]),
        };
        let Some(list) = v.get("rules").and_then(Value::as_array) else {
            return Err(vec![invalid("rules")]);
        };
        if v.as_object()
            .into_iter()
            .flatten()
            .any(|(k, _)| !["package", "note", "rules"].contains(&k.as_str()))
        {
            return Err(vec![invalid("pack")]);
        }
        let mut rules = Vec::new();
        let mut issues = Vec::new();
        let mut ids = BTreeSet::new();
        for (i, r) in list.iter().enumerate() {
            match rule_of(r, i) {
                Ok(rule) if ids.insert(rule.id.clone()) => rules.push(rule),
                Ok(rule) => issues.push(invalid(&rule.id)),
                Err(mut e) => issues.append(&mut e),
            }
        }
        if !issues.is_empty() {
            sort_issues(&mut issues);
            return Err(issues);
        }
        let hash = sha256_hex(
            to_canonical_line(&v)
                .map_err(|_| vec![invalid("pack")])?
                .as_bytes(),
        );
        Ok(RulePack {
            package,
            rules,
            hash,
        })
    }

    /// The pack of the norm package `id` built into the program.
    pub fn built_in(id: &str) -> Option<&'static Loaded> {
        static PACKS: OnceLock<Vec<(&str, Loaded)>> = OnceLock::new();
        PACKS
            .get_or_init(|| {
                BUILT_IN
                    .iter()
                    .map(|(id, text)| (*id, RulePack::from_json(text)))
                    .collect()
            })
            .iter()
            .find(|(p, _)| *p == id)
            .map(|(_, r)| r)
    }

    /// The SHA-256 of the pack in canonical form: it goes into every report.
    pub fn hash(&self) -> &Sha256Hex {
        &self.hash
    }

    pub fn get(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule() -> Value {
        json!({
            "id": "pile-spacing-min",
            "code": "pile-spacing",
            "severity": "error",
            "source": {"doc": "SP 24.13330", "edition": "2021", "clause": "7.1"},
            "rase": {"applicability": "a", "selection": "s", "requirement": "r", "exception": null},
            "params": {"k": 3.0}
        })
    }

    fn pack(rules: Vec<Value>) -> String {
        json!({"package": "test", "rules": rules}).to_string()
    }

    fn codes(r: Result<RulePack, Vec<Issue>>) -> Vec<&'static str> {
        r.unwrap_err().iter().map(|i| i.code.as_str()).collect()
    }

    #[test]
    fn a_whole_pack_loads() {
        let p = RulePack::from_json(&pack(vec![rule()])).unwrap();
        assert_eq!(p.rules.len(), 1);
        let r = p.get("pile-spacing-min").unwrap();
        assert_eq!((r.code, r.severity), (Code::PileSpacing, Severity::Error));
        assert_eq!(r.params["k"], 3.0);
        assert_eq!(p.hash().as_str().len(), 64);
        // Key order does not change the hash.
        let mut other = rule();
        let m = other.as_object_mut().unwrap();
        let params = m.remove("params").unwrap();
        m.insert("params".into(), params);
        assert_eq!(
            RulePack::from_json(&pack(vec![other])).unwrap().hash(),
            p.hash()
        );
    }

    #[test]
    fn a_rule_without_its_source_keeps_the_pack_out() {
        for field in ["doc", "edition", "clause"] {
            let mut r = rule();
            r["source"][field] = json!(" ");
            assert_eq!(
                codes(RulePack::from_json(&pack(vec![rule(), r]))),
                ["rule-source-missing"]
            );
        }
        let mut r = rule();
        r.as_object_mut().unwrap().remove("source");
        assert_eq!(
            codes(RulePack::from_json(&pack(vec![r]))),
            ["rule-source-missing"]
        );
    }

    #[test]
    fn an_invalid_rule_keeps_the_pack_out() {
        type Edit = Box<dyn Fn(&mut Value)>;
        let edits: Vec<Edit> = vec![
            Box::new(|r| r["code"] = json!("no-such-code")),
            Box::new(|r| {
                r.as_object_mut().unwrap().remove("severity");
            }),
            Box::new(|r| r["severity"] = json!("fatal")),
            Box::new(|r| {
                r.as_object_mut().unwrap().remove("rase");
            }),
            Box::new(|r| r["rase"]["requirement"] = json!("")),
            Box::new(|r| r["rase"]["extra"] = json!("x")),
            Box::new(|r| r["params"] = json!([1])),
            Box::new(|r| r["threshold"] = json!(1)),
            Box::new(|r| r["id"] = json!("")),
        ];
        for edit in edits {
            let mut r = rule();
            edit(&mut r);
            assert_eq!(
                codes(RulePack::from_json(&pack(vec![r.clone()]))),
                ["rule-invalid"],
                "{r}"
            );
        }
        assert_eq!(
            codes(RulePack::from_json(&pack(vec![rule(), rule()]))),
            ["rule-invalid"]
        );
        for text in [
            "{",
            r#"{"rules": []}"#,
            r#"{"package": "x"}"#,
            r#"{"package": "x", "rules": [], "extra": 1}"#,
        ] {
            assert_eq!(codes(RulePack::from_json(text)), ["rule-invalid"], "{text}");
        }
    }

    #[test]
    fn sp_ru_loads_and_every_rule_names_its_source() {
        let p = RulePack::built_in("sp-ru").unwrap().as_ref().unwrap();
        assert_eq!(p.package, "sp-ru");
        for r in &p.rules {
            assert!(
                !r.source.doc.is_empty()
                    && !r.source.edition.is_empty()
                    && !r.source.clause.is_empty()
            );
        }
        assert!(RulePack::built_in("eurocode").is_none());
    }
}
