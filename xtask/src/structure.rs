// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask struct-golden [--update]` (PR 4.2): the frames of the samples are those
//! `struct.derive` makes of their plans.
//!
//! The frame of a sample is made anew from its plan alone, without the old one and its
//! sections, with the materials and the piles of its `inputs/local/` where it has them.
//! `house-a` names no `derived_from`: every spoiled sample is a change of `house-a`, and
//! would say `stale-plan` too. Without `--update` every sample whose frame differs from its
//! file is named and the exit code is 1; `--update` writes the files, never in CI.

use std::path::Path;

use sikkatu_model::{from_json_str, Project};

/// The samples with a frame.
pub const SAMPLES: [&str; 2] = ["house-a", "house-b"];

/// The sample `name` with the frame of its plan.
pub fn framed(root: &Path, name: &str) -> Result<Project, String> {
    let dir = root.join(format!("tests/fixtures/{name}"));
    let path = dir.join("project.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut p = from_json_str(&text).map_err(|i| format!("{name}: {}", i.message))?;
    let known = p.structure.derived_from.is_some();
    p.structure = Default::default();
    p.lib.sections.clear();
    p.lib
        .materials
        .retain(|m| !m.origin.as_ref().is_some_and(|o| o.rule == "struct.derive"));
    for prefix in ["bem", "col", "ftg", "pil", "sec", "slb"] {
        p.meta.next_id.remove(prefix);
    }
    let last = p
        .lib
        .materials
        .iter()
        .filter_map(|m| sikkatu_model::split_id(m.id.as_str()).map(|(_, n)| n));
    let next = last.max().unwrap_or(0) + 1;
    p.meta.next_id.insert("mat".into(), next);
    let local = |what: &str| std::fs::read_to_string(dir.join(format!("inputs/local/{what}"))).ok();
    let place = sikkatu_struct::place_of(&p);
    let code = place.code.unwrap_or_default();
    let country = place.country.with_local(
        local(&format!("{code}-materials.json")).as_deref(),
        local(&format!("{code}-piles.json")).as_deref(),
    )?;
    let (mut q, _) =
        sikkatu_struct::derive(&p, &country, 1).map_err(|e| format!("{name}: {e:?}"))?;
    if !known {
        q.structure.derived_from = None;
    }
    Ok(q)
}

fn written(p: &Project) -> Result<String, String> {
    p.to_canonical_json().map_err(|e| e.to_string())
}

/// The samples whose frame differs from their file.
pub fn differing(root: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for name in SAMPLES {
        let file = root.join(format!("tests/fixtures/{name}/project.json"));
        if std::fs::read_to_string(&file).ok() != Some(written(&framed(root, name)?)?) {
            out.push(name.to_string());
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> i32 {
    let update = match args {
        [] => false,
        [a] if a == "--update" => true,
        _ => {
            eprintln!("usage: cargo xtask struct-golden [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    if update {
        if std::env::var_os("CI").is_some() {
            eprintln!("struct-golden: --update does not run in CI");
            return 2;
        }
        for name in SAMPLES {
            let file = root.join(format!("tests/fixtures/{name}/project.json"));
            let done = framed(&root, name)
                .and_then(|p| written(&p))
                .and_then(|text| std::fs::write(&file, text).map_err(|e| e.to_string()));
            if let Err(e) = done {
                eprintln!("struct-golden: {name}: {e}");
                return 1;
            }
            println!("struct-golden: wrote tests/fixtures/{name}/project.json");
        }
        return 0;
    }
    match differing(&root) {
        Ok(d) if d.is_empty() => {
            println!("struct-golden: the frames of the samples are those of their plans");
            0
        }
        Ok(d) => {
            for name in d {
                eprintln!("struct-golden: the frame of {name} differs from the one of its plan");
            }
            1
        }
        Err(e) => {
            eprintln!("struct-golden: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_samples_have_the_frames_of_their_plans() {
        let root = crate::workspace_root();
        assert_eq!(differing(&root), Ok(Vec::new()));
        assert_eq!(run(&["--force".to_string()]), 2);
        assert_eq!(run(&[]), 0);
    }
}
