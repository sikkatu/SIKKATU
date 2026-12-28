// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo test -p xtask layering` — dependency rules among workspace crates.
//! The table is an upper bound: a crate may depend on fewer `sikkatu-*` crates
//! from its row, never on more. Cycles are forbidden. Special rules:
//! `sikkatu-geom` and `sikkatu-llm` depend on no other `sikkatu-*` crate;
//! `sikkatu-agent`, `sikkatu-api`, `sikkatu-cli` depend on no subject crate
//! (brief, plan, struct, norms, solve, design, verify, ifc, docs, mep, vendor);
//! `sikkatu-verify` never depends on solve, design, plan, struct, docs, mep, vendor;
//! `sikkatu-ifc` and `sikkatu-docs` do not depend on each other;
//! `xtask` may depend on any crate, the reverse is forbidden.

/// Upper bound of allowed direct dependencies among workspace crates
/// (dependency table of the architecture).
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
        // The tables of a PDF are read in one place, `sikkatu-brief`.
        "sikkatu-vendor" => &["sikkatu-model", "sikkatu-llm", "sikkatu-brief"],
        "sikkatu-mep" => &[
            "sikkatu-model",
            "sikkatu-geom",
            "sikkatu-norms",
            "sikkatu-vendor",
        ],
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
            "sikkatu-mep",
            "sikkatu-vendor",
        ],
        "sikkatu-agent" => &["sikkatu-model", "sikkatu-llm", "sikkatu-ops"],
        "sikkatu-api" => &["sikkatu-ops"],
        "sikkatu-cli" => &["sikkatu-ops", "sikkatu-agent", "sikkatu-api"],
        _ => &[],
    }
}

/// Workspace crates covered by the layering rules:
/// `sikkatu-*` and `xtask` (nobody may depend on `xtask`).
fn is_workspace_dep(name: &str) -> bool {
    name.starts_with("sikkatu-") || name == "xtask"
}

/// External packages allowed only in a listed set of crates.
/// `xtask` takes no part in this check.
pub fn external_allowed(pkg: &str) -> Option<&'static [&'static str]> {
    match pkg {
        "openbim-ifc" => Some(&["sikkatu-ifc"]),
        "ureq" => Some(&["sikkatu-llm"]),
        // The server reads its requests with it (PR 6.7), the client of SikkatuCAD the
        // answers (PR 6.10).
        "httparse" => Some(&["sikkatu-api", "sikkatu-verify"]),
        "acadrust" => Some(&["sikkatu-brief", "sikkatu-docs", "sikkatu-verify"]),
        "cadbridge" => Some(&["sikkatu-verify"]),
        // The reader of reports in PDF (PR 3.9); it makes one file of the sheets that were
        // printed, too (PR 6.9).
        "pdf_oxide" => Some(&["sikkatu-brief", "sikkatu-docs"]),
        _ => None,
    }
}

/// Direct crate dependencies from `[dependencies]` and `[target.*.dependencies]`:
/// package names (honouring `package = "..."`), de-duplicated, sorted.
/// Understands all three spellings: `name = "1"`, `name.workspace = true`,
/// `name = { ... }` and the per-dependency table `[dependencies.name]`.
pub fn declared_deps(manifest: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // 0 - outside dependencies, 1 - dependency list, 2 - single-dependency table
    let mut mode = 0;
    let mut table_name = String::new();
    let mut table_package: Option<String> = None;
    let flush = |mode: i32, name: &str, package: &Option<String>, out: &mut Vec<String>| {
        if mode == 2 {
            out.push(package.clone().unwrap_or_else(|| name.to_string()));
        }
    };
    for raw in manifest.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            flush(mode, &table_name, &table_package, &mut out);
            table_package = None;
            let header = line.trim_matches(|c| c == '[' || c == ']').trim();
            let parts: Vec<&str> = header.split('.').collect();
            let last_is_deps = parts.last() == Some(&"dependencies");
            let table_dep = parts.len() >= 2 && parts[parts.len() - 2] == "dependencies";
            if header == "dependencies" || (last_is_deps && parts[0] == "target") {
                mode = 1;
            } else if table_dep && (parts.len() == 2 || parts[0] == "target") {
                mode = 2;
                table_name = parts[parts.len() - 1].trim_matches('"').to_string();
            } else {
                mode = 0;
            }
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match mode {
            1 => {
                let key = line.split('=').next().unwrap_or("").trim();
                let name = key.split('.').next().unwrap_or("").trim().trim_matches('"');
                if name.is_empty() {
                    continue;
                }
                let package = inline_package(line).unwrap_or_else(|| name.to_string());
                out.push(package);
            }
            2 => {
                if let Some(rest) = line.strip_prefix("package") {
                    if let Some(v) = rest.trim().strip_prefix('=') {
                        table_package = Some(v.trim().trim_matches('"').to_string());
                    }
                }
            }
            _ => {}
        }
    }
    flush(mode, &table_name, &table_package, &mut out);
    out.sort();
    out.dedup();
    out
}

/// `package = "real-name"` inside a table row `name = { ... }`.
fn inline_package(line: &str) -> Option<String> {
    let at = line.find("package")?;
    let rest = line[at + "package".len()..]
        .trim_start()
        .strip_prefix('=')?;
    let rest = rest.trim_start().strip_prefix('"')?;
    Some(rest.split('"').next()?.to_string())
}

/// Crate dependencies among `sikkatu-*`.
pub fn declared_sikkatu_deps(manifest: &str) -> Vec<String> {
    declared_deps(manifest)
        .into_iter()
        .filter(|d| is_workspace_dep(d))
        .collect()
}

/// Layering-rule violations of one crate based on its `Cargo.toml` text.
pub fn manifest_problems(name: &str, manifest: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let allowed = allowed_deps(name);
    for d in declared_deps(manifest) {
        if is_workspace_dep(&d) {
            if d == "xtask" {
                problems.push(format!("[{name}] dependency on xtask is forbidden"));
            } else if name == "xtask" {
                // xtask may depend on any crate; nothing to check.
            } else if !allowed.contains(&d.as_str()) {
                problems.push(format!(
                    "[{name}] dependency {d} breaks the layering rules (allowed: {})",
                    if allowed.is_empty() {
                        "—".to_string()
                    } else {
                        allowed.join(", ")
                    }
                ));
            }
        } else if name != "xtask" {
            if let Some(owners) = external_allowed(&d) {
                if !owners.contains(&name) {
                    problems.push(format!(
                        "[{name}] external package {d} is only allowed in: {}",
                        owners.join(", ")
                    ));
                }
            }
        }
    }
    problems
}

/// Validates the layering rules over the declared dependencies of every crate
/// in the workspace. Returns problem messages (empty = pass).
pub fn layering_problems(root: &std::path::Path) -> Vec<String> {
    let mut problems = Vec::new();
    for name in &all_crate_names(root) {
        match std::fs::read_to_string(root.join(name).join("Cargo.toml")) {
            Ok(manifest) => problems.extend(manifest_problems(name, &manifest)),
            Err(e) => problems.push(format!("{name}: no Cargo.toml: {e}")),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(deps: &str) -> String {
        format!("[package]\nname = \"x\"\n\n{deps}")
    }

    #[test]
    fn agent_may_not_depend_on_subject_crate() {
        let ok = manifest("[dependencies]\nsikkatu-ops.workspace = true\n");
        assert!(manifest_problems("sikkatu-agent", &ok).is_empty());
        let bad = manifest("[dependencies]\nsikkatu-brief.workspace = true\n");
        assert_eq!(manifest_problems("sikkatu-agent", &bad).len(), 1);
    }

    #[test]
    fn table_form_rename_and_target_are_seen() {
        let table = manifest("[dependencies.sikkatu-plan]\npath = \"../sikkatu-plan\"\n");
        assert_eq!(manifest_problems("sikkatu-agent", &table).len(), 1);
        let renamed =
            manifest("[dependencies]\nplan = { package = \"sikkatu-plan\", path = \"x\" }\n");
        assert_eq!(manifest_problems("sikkatu-agent", &renamed).len(), 1);
        let target = manifest("[target.'cfg(unix)'.dependencies]\nsikkatu-plan.workspace = true\n");
        assert_eq!(manifest_problems("sikkatu-api", &target).len(), 1);
        let quoted =
            manifest("[target.\"cfg(unix)\".dependencies.sikkatu-plan]\nworkspace = true\n");
        assert_eq!(manifest_problems("sikkatu-api", &quoted).len(), 1);
    }

    #[test]
    fn dev_dependencies_section_is_not_dependencies() {
        let m = manifest("[dev-dependencies]\nsikkatu-brief.workspace = true\n");
        assert!(manifest_problems("sikkatu-agent", &m).is_empty());
    }

    #[test]
    fn geom_and_llm_depend_on_no_sikkatu_crate() {
        let m = manifest("[dependencies]\nsikkatu-model.workspace = true\n");
        assert_eq!(manifest_problems("sikkatu-geom", &m).len(), 1);
        assert_eq!(manifest_problems("sikkatu-llm", &m).len(), 1);
    }

    #[test]
    fn verify_does_not_depend_on_solve_or_plan() {
        for bad in [
            "sikkatu-solve",
            "sikkatu-design",
            "sikkatu-plan",
            "sikkatu-struct",
            "sikkatu-mep",
            "sikkatu-docs",
            "sikkatu-vendor",
        ] {
            let m = manifest(&format!("[dependencies]\n{bad}.workspace = true\n"));
            assert_eq!(manifest_problems("sikkatu-verify", &m).len(), 1, "{bad}");
        }
    }

    #[test]
    fn ifc_and_docs_are_independent() {
        let m = manifest("[dependencies]\nsikkatu-docs.workspace = true\n");
        assert_eq!(manifest_problems("sikkatu-ifc", &m).len(), 1);
        let m = manifest("[dependencies]\nsikkatu-ifc.workspace = true\n");
        assert_eq!(manifest_problems("sikkatu-docs", &m).len(), 1);
    }

    #[test]
    fn external_packages_stay_in_their_crates() {
        let ureq = manifest("[dependencies]\nureq = \"2\"\n");
        assert!(manifest_problems("sikkatu-llm", &ureq).is_empty());
        assert_eq!(manifest_problems("sikkatu-geom", &ureq).len(), 1);
        let http = manifest("[dependencies]\nhttparse = \"1.10\"\n");
        assert!(manifest_problems("sikkatu-api", &http).is_empty());
        assert_eq!(manifest_problems("sikkatu-cli", &http).len(), 1);
        let ifc = manifest("[dependencies]\nopenbim-ifc = \"0.42.0\"\n");
        assert!(manifest_problems("sikkatu-ifc", &ifc).is_empty());
        assert_eq!(manifest_problems("sikkatu-docs", &ifc).len(), 1);
        let dxf = manifest("[dependencies]\nacadrust = \"=0.6.9\"\n");
        for ok in ["sikkatu-brief", "sikkatu-docs", "sikkatu-verify"] {
            assert!(manifest_problems(ok, &dxf).is_empty(), "{ok}");
        }
        assert_eq!(manifest_problems("sikkatu-plan", &dxf).len(), 1);
        let pdf = manifest("[dependencies]\npdf_oxide = \"=0.3.78\"\n");
        for ok in ["sikkatu-brief", "sikkatu-docs"] {
            assert!(manifest_problems(ok, &pdf).is_empty(), "{ok}");
        }
        assert_eq!(manifest_problems("sikkatu-ops", &pdf).len(), 1);
    }

    #[test]
    fn nothing_depends_on_xtask() {
        let m = manifest("[dependencies]\nxtask.workspace = true\n");
        assert_eq!(manifest_problems("sikkatu-ops", &m).len(), 1);
        assert!(manifest_problems("sikkatu-ops", &m)[0].contains("xtask"));
    }
}
