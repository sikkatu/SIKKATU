// SPDX-License-Identifier: AGPL-3.0-or-later
//! `schema/project.schema.json`, `schema/loads.schema.json` (PR 4.3) and
//! `schema/model-results.schema.json` (PR 4.6), built from the
//! types. `cargo xtask schema` writes them and `cargo xtask schema --check` fails when a file
//! in the repository differs.

use crate::loads_file::{LoadsFile, VERSION};
use crate::model::{Project, SCHEMA_VERSION};
use crate::results_file::{self, ResultsFile};

/// The files of `schema/` and their texts.
pub fn files() -> [(&'static str, String); 3] {
    [
        ("project.schema.json", project_schema_text()),
        ("loads.schema.json", loads_schema_text()),
        ("model-results.schema.json", results_schema_text()),
    ]
}

/// The JSON Schema of `project.json` as the text of the file in the repository.
pub fn project_schema_text() -> String {
    let title = format!("Sikkatu project.json, schema {SCHEMA_VERSION}");
    text(schemars::schema_for!(Project), "project", title)
}

/// The JSON Schema of `model.results.json`.
pub fn results_schema_text() -> String {
    let version = results_file::VERSION;
    let title = format!("Sikkatu model.results.json, version {version}");
    text(schemars::schema_for!(ResultsFile), "model-results", title)
}

/// The JSON Schema of `model.loads.json`.
pub fn loads_schema_text() -> String {
    let title = format!("Sikkatu model.loads.json, version {VERSION}");
    text(schemars::schema_for!(LoadsFile), "loads", title)
}

fn text(mut schema: schemars::Schema, name: &str, title: String) -> String {
    let id = format!("https://github.com/sikkatu/SIKKATU/schema/{name}.schema.json");
    schema.insert("$id".to_string(), id.into());
    schema.insert("title".to_string(), title.into());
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

    /// The file for other programs may gain fields within a version.
    #[test]
    fn the_schema_of_the_loads_is_open() {
        let v: serde_json::Value = serde_json::from_str(&super::loads_schema_text()).unwrap();
        assert!(v.get("additionalProperties").is_none());
        assert!(v["$defs"]["LoadOf"]["properties"]["points"].is_object());
    }
}
