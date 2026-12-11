// SPDX-License-Identifier: AGPL-3.0-or-later
//! `schema/project.schema.json`, built from the types. `cargo xtask schema` writes it and
//! `cargo xtask schema --check` fails when the file in the repository differs.

use crate::model::Project;

/// The JSON Schema of `project.json` as the text of the file in the repository.
pub fn project_schema_text() -> String {
    let mut schema = schemars::schema_for!(Project);
    schema.insert(
        "$id".to_string(),
        "https://github.com/sikkatu/SIKKATU/schema/project.schema.json".into(),
    );
    schema.insert(
        "title".to_string(),
        format!(
            "Sikkatu project.json, schema {}",
            crate::model::SCHEMA_VERSION
        )
        .into(),
    );
    let mut text = serde_json::to_string_pretty(&schema).expect("a schema is plain JSON");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn schema_is_draft_2020_12_and_closed() {
        let text = super::project_schema_text();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["$schema"], "https://json-schema.org/draft/2020-12/schema");
        assert_eq!(v["additionalProperties"], false);
        assert!(v["$defs"]["Wall"]["properties"]["height_mm"].is_object());
    }
}
