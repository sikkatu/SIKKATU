// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask schema [--check]` — builds `schema/project.schema.json`
//! from the project model types (PR 1.3 provides the types via `schemars`).
//! Until then this is a placeholder that keeps the command surface stable;
//! `--check` compares the file in the repository with the generated one.

/// Entry point used both by the CLI and by the acceptance tests.
pub fn run(args: &[String]) -> i32 {
    let check = args.iter().any(|a| a == "--check");
    let root = crate::workspace_root();
    let path = root.join("schema").join("project.schema.json");
    let generated = generate();
    if check {
        match std::fs::read_to_string(&path) {
            Ok(existing) if existing == generated => {
                println!("schema: файл schema/project.schema.json совпадает");
                0
            }
            Ok(_) => {
                eprintln!("schema: schema/project.schema.json отличается от сгенерированного");
                1
            }
            Err(_) => {
                eprintln!("schema: нет файла schema/project.schema.json");
                1
            }
        }
    } else {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&path, &generated) {
            Ok(()) => {
                println!("schema: записан schema/project.schema.json");
                0
            }
            Err(e) => {
                eprintln!("schema: не удалось записать файл: {e}");
                1
            }
        }
    }
}

/// Schema text — the canonical byte-for-byte form checked into the repo.
/// PR 1.3 replaces this placeholder with `schemars` output from the model types.
pub fn generate() -> String {
    let mut s = String::new();
    s.push_str("{\n");
    s.push_str("  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",\n");
    s.push_str("  \"$id\": \"https://github.com/sikkatu/SIKKATU/schema/project.schema.json\",\n");
    s.push_str(
        "  \"title\": \"Sikkatu project.json (заглушка PR 1.1; типы появляются в PR 1.3)\",\n",
    );
    s.push_str("  \"type\": \"object\",\n");
    s.push_str("  \"properties\": {\n");
    s.push_str("    \"schema_version\": { \"type\": \"string\" },\n");
    s.push_str("    \"meta\": { \"type\": \"object\" },\n");
    s.push_str("    \"blocks\": { \"type\": \"object\" }\n");
    s.push_str("  },\n");
    s.push_str("  \"required\": [\"schema_version\", \"meta\"]\n");
    s.push_str("}\n");
    s
}
