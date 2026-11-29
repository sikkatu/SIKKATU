// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo test -p xtask layering` — dependency rules of section 3.
//! The table is an upper bound: a crate may depend on fewer `sikkatu-*` crates
//! from its row, never on more. Cycles are forbidden. Special rules:
//! `sikkatu-geom` and `sikkatu-llm` depend on no other `sikkatu-*` crate;
//! `sikkatu-agent`, `sikkatu-api`, `sikkatu-cli` depend on no subject crate
//! (brief, plan, struct, norms, solve, design, verify, ifc, docs);
//! `sikkatu-verify` never depends on solve, design, plan, struct, docs;
//! `sikkatu-ifc` and `sikkatu-docs` do not depend on each other;
//! `xtask` may depend on any crate, the reverse is forbidden.

/// Upper bound of allowed direct dependencies among workspace crates
/// (section 3 table, "Зависит от").
pub fn allowed_deps(crate_name: &str) -> &'static [&'static str] {
    match crate_name {
        "sikkatu-geom" => &[],
        "sikkatu-model" => &["sikkatu-geom"],
        "sikkatu-llm" => &[],
        "sikkatu-norms" => &["sikkatu-model"],
        "sikkatu-verify" => &[
            "sikkatu-model",
            "sikkatu-geom",
            "sikkatu-norms",
            "sikkatu-ifc",
        ],
        "sikkatu-ifc" => &["sikkatu-model", "sikkatu-geom"],
        "sikkatu-brief" => &["sikkatu-model", "sikkatu-geom", "sikkatu-llm"],
        "sikkatu-struct" => &["sikkatu-model", "sikkatu-geom", "sikkatu-norms"],
        "sikkatu-plan" => &[
            "sikkatu-model",
            "sikkatu-geom",
            "sikkatu-llm",
            "sikkatu-struct",
            "sikkatu-verify",
        ],
        "sikkatu-solve" => &["sikkatu-model", "sikkatu-geom", "sikkatu-norms"],
        "sikkatu-design" => &["sikkatu-model", "sikkatu-geom", "sikkatu-norms"],
        "sikkatu-docs" => &["sikkatu-model", "sikkatu-geom", "sikkatu-llm"],
        "sikkatu-ops" => &[
            "sikkatu-geom",
            "sikkatu-model",
            "sikkatu-llm",
            "sikkatu-norms",
            "sikkatu-verify",
            "sikkatu-ifc",
            "sikkatu-brief",
            "sikkatu-struct",
            "sikkatu-plan",
            "sikkatu-solve",
            "sikkatu-design",
            "sikkatu-docs",
        ],
        "sikkatu-agent" => &["sikkatu-model", "sikkatu-llm", "sikkatu-ops"],
        "sikkatu-api" => &["sikkatu-ops"],
        "sikkatu-cli" => &["sikkatu-ops", "sikkatu-agent", "sikkatu-api"],
        _ => &[],
    }
}

/// Names of workspace crates that count for layering (prefix `sikkatu-`).
fn is_workspace_dep(name: &str) -> bool {
    name.starts_with("sikkatu-")
}

/// Parses `[dependencies]` section names of a crate manifest that are
/// workspace crates (`sikkatu-*`).
pub fn declared_sikkatu_deps(manifest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_deps = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_deps = line == "[dependencies]";
            continue;
        }
        if in_deps && !line.is_empty() && !line.starts_with('#') {
            if let Some(name) = line.split('=').next() {
                let name = name.trim();
                let name = name.split(".").next().unwrap_or("");
                if is_workspace_dep(name) {
                    out.push(name.to_string());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Validates the layering rules over the declared dependencies of every crate
/// in the workspace. Returns problem messages (empty = pass).
pub fn layering_problems(root: &std::path::Path) -> Vec<String> {
    let names = all_crate_names(root);
    let mut problems = Vec::new();
    for name in &names {
        let manifest_path = root.join(name).join("Cargo.toml");
        let manifest = match std::fs::read_to_string(&manifest_path) {
            Ok(m) => m,
            Err(e) => {
                problems.push(format!("{name}: нет Cargo.toml: {e}"));
                continue;
            }
        };
        let deps = declared_sikkatu_deps(&manifest);
        let allowed = allowed_deps(name);
        for d in &deps {
            if d == "xtask" {
                problems.push(format!("[{name}] зависимость от xtask запрещена"));
            } else if name == "xtask" {
                // xtask may depend on any crate; nothing to check.
            } else if !allowed.contains(&d.as_str()) {
                problems.push(format!(
                    "[{name}] зависимость {d} запрещена правилами раздела 3 (разрешённые: {})",
                    if allowed.is_empty() {
                        "—".to_string()
                    } else {
                        allowed.join(", ")
                    }
                ));
            }
        }
    }
    problems
}

fn all_crate_names(root: &std::path::Path) -> Vec<String> {
    let mut names = Vec::new();
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("sikkatu-") || n == "xtask" {
                names.push(n);
            }
        }
    }
    names.sort();
    names
}
