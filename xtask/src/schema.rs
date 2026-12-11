// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask schema [--check]` - builds `schema/project.schema.json`
//! from the project model types (`schemars` in `sikkatu-model`);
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
                println!("schema: schema/project.schema.json matches");
                0
            }
            Ok(_) => {
                eprintln!("schema: schema/project.schema.json differs from generated");
                1
            }
            Err(_) => {
                eprintln!("schema: no file schema/project.schema.json");
                1
            }
        }
    } else {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&path, &generated) {
            Ok(()) => {
                println!("schema: wrote schema/project.schema.json");
                0
            }
            Err(e) => {
                eprintln!("schema: cannot write file: {e}");
                1
            }
        }
    }
}

/// Schema text — the canonical byte-for-byte form checked into the repo, built from
/// the model types.
pub fn generate() -> String {
    sikkatu_model::schema::project_schema_text()
}
