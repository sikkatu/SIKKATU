// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask cad-record --cadtool PATH --version TEXT` — records what the core of
//! SikkatuCAD says of the IFC file of each sample: the reply of
//! `cadtool call <sample>.ifc '{"op":"mesh_report","detail":"problems"}'` goes to
//! `tests/cad/<sample>.json` with three keys beside it: `recorded` (`true`), `source`
//! (the command and the version of SikkatuCAD given by `--version`) and `ifc_sha256` (the
//! file the reply is about, the line of `tests/ifc/<sample>.sha256`).
//!
//! The records answer the check `mesh` in tests and CI without SikkatuCAD
//! (`CadRecorded`); `cargo test -p sikkatu-verify cad_view` holds `ifc_sha256` against
//! `tests/ifc/`, so a changed IFC file asks for a new record. The record edited by hand
//! (`house-a-failed.json`, `recorded: false`) is not written here. The command does not
//! run in CI (`CI` set): a record is a live run, and its output goes into the PR.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_verify::{CadTool, CadView, MESH_REQUEST};

/// The houses with a record in `tests/cad/`.
const SAMPLES: [&str; 2] = ["house-a", "house-b"];

/// The record of `name` made with the `cadtool` at `program`.
pub fn record(root: &Path, name: &str, program: &Path, version: &str) -> Result<Value, String> {
    let path = root.join(format!("tests/fixtures/{name}/project.json"));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let model =
        sikkatu_model::from_json_str(&text).map_err(|i| format!("{name}: {}", i.message))?;
    let bytes = sikkatu_ifc::export(&model, &sikkatu_ifc::IfcOptions::default())
        .map_err(|e| format!("{name}: {e}"))?;
    let dir = root.join("target/cad-record");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = dir.join(format!("{name}.ifc"));
    std::fs::write(&file, &bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut reply = CadTool::new(program.to_path_buf()).mesh_report(&file)?;
    let Some(obj) = reply.as_object_mut() else {
        return Err(format!("{name}: the reply is not an object"));
    };
    obj.insert("recorded".into(), json!(true));
    obj.insert(
        "source".into(),
        json!(format!(
            "cadtool call {name}.ifc '{MESH_REQUEST}', SikkatuCAD {version}"
        )),
    );
    obj.insert(
        "ifc_sha256".into(),
        json!(sikkatu_model::sha256_hex(&bytes).as_str()),
    );
    Ok(reply)
}

pub fn run(args: &[String]) -> i32 {
    let (program, version) = match args {
        [a, p, b, v] if a == "--cadtool" && b == "--version" => (PathBuf::from(p), v.clone()),
        _ => {
            eprintln!("usage: cargo xtask cad-record --cadtool PATH --version TEXT");
            return 2;
        }
    };
    if std::env::var_os("CI").is_some() {
        eprintln!("cad-record: does not run in CI");
        return 2;
    }
    let root = crate::workspace_root();
    for name in SAMPLES {
        let written = record(&root, name, &program, &version).and_then(|v| {
            let text = sikkatu_model::to_canonical(&v).map_err(|e| e.to_string())?;
            let file = root.join(format!("tests/cad/{name}.json"));
            std::fs::create_dir_all(root.join("tests/cad"))
                .and_then(|()| std::fs::write(&file, text))
                .map_err(|e| format!("{}: {e}", file.display()))?;
            Ok(v)
        });
        match written {
            Ok(v) => println!(
                "cad-record: wrote tests/cad/{name}.json, totals {}",
                v["totals"]
            ),
            Err(e) => {
                eprintln!("cad-record: {e}");
                return 1;
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cad_record_refuses_other_arguments() {
        assert_eq!(run(&[]), 2);
        assert_eq!(run(&["--cadtool".to_string(), "x".to_string()]), 2);
    }
}
