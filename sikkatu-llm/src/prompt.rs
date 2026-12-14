// SPDX-License-Identifier: AGPL-3.0-or-later
//! A template of a request (`data/prompts/<id>.md`): a header between two `---` lines with
//! `id`, `version` and, for a structured answer, `schema` (the name of its type), then the
//! text with `{name}` places.

use crate::error::LlmError;

/// The repair note that goes with the second attempt (`data/prompts/repair.md`).
pub(crate) const REPAIR: &str = include_str!("../../data/prompts/repair.md");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub id: String,
    pub version: u32,
    pub schema: Option<String>,
    pub body: String,
}

impl Prompt {
    /// Reads a template from its text.
    pub fn parse(text: &str) -> Result<Prompt, LlmError> {
        let bad = |why: &str| LlmError::unavailable(format!("prompt template: {why}"));
        let rest = text.strip_prefix("---\n").ok_or_else(|| bad("no header"))?;
        let (head, body) = rest
            .split_once("\n---\n")
            .ok_or_else(|| bad("the header is not closed"))?;
        let (mut id, mut version, mut schema) = (None, None, None);
        for line in head.lines() {
            let (k, v) = line
                .split_once(':')
                .ok_or_else(|| bad("a header line without ':'"))?;
            let v = v.trim();
            match k.trim() {
                "id" => id = Some(v.to_string()),
                "version" => version = Some(v.parse::<u32>().map_err(|_| bad("version"))?),
                "schema" => schema = Some(v.to_string()),
                other => return Err(bad(&format!("unknown header key {other}"))),
            }
        }
        Ok(Prompt {
            id: id.ok_or_else(|| bad("no id"))?,
            version: version.ok_or_else(|| bad("no version"))?,
            schema,
            body: body.trim_start_matches('\n').to_string(),
        })
    }

    /// The text with every `{name}` of `vars` filled in; places not named stay as they are.
    pub fn render(&self, vars: &[(&str, &str)]) -> String {
        let mut out = self.body.clone();
        for (k, v) in vars {
            out = out.replace(&format!("{{{k}}}"), v);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_have_a_header() {
        let p = Prompt::parse(
            "---\nid: brief-parse\nversion: 3\nschema: BriefAnswer\n---\nText {who}.\n",
        )
        .unwrap();
        assert_eq!(p.id, "brief-parse");
        assert_eq!(p.version, 3);
        assert_eq!(p.schema.as_deref(), Some("BriefAnswer"));
        assert_eq!(p.render(&[("who", "x")]), "Text x.\n");
        for bad in [
            "no header",
            "---\nid: a\n",
            "---\nid: a\nversion: x\n---\n",
            "---\nversion: 1\n---\n",
        ] {
            assert!(Prompt::parse(bad).is_err(), "{bad}");
        }
        let repair = Prompt::parse(REPAIR).unwrap();
        assert_eq!(repair.id, "repair");
        assert!(repair.body.contains("{problems}"));
    }
}
