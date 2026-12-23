// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask schema [--check]` - builds `schema/project.schema.json` and
//! `schema/loads.schema.json` from the types of the model (`schemars` in `sikkatu-model`);
//! `--check` compares the files in the repository with the generated ones.

/// Entry point used both by the CLI and by the acceptance tests.
pub fn run(args: &[String]) -> i32 {
    let check = args.iter().any(|a| a == "--check");
    let dir = crate::workspace_root().join("schema");
    if !check {
        let _ = std::fs::create_dir_all(&dir);
    }
    let mut code = 0;
    for (name, text) in sikkatu_model::schema::files() {
        let path = dir.join(name);
        if check {
            match std::fs::read_to_string(&path) {
                Ok(there) if there == text => println!("schema: schema/{name} matches"),
                Ok(_) => {
                    eprintln!("schema: schema/{name} differs from generated");
                    code = 1;
                }
                Err(_) => {
                    eprintln!("schema: no file schema/{name}");
                    code = 1;
                }
            }
        } else if let Err(e) = std::fs::write(&path, &text) {
            eprintln!("schema: cannot write schema/{name}: {e}");
            code = 1;
        } else {
            println!("schema: wrote schema/{name}");
        }
    }
    code
}
