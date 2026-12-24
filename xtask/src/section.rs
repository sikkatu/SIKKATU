// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask section-check [--update]` (PR 5.1): the strength of the sections of
//! `tests/section`, beside what another program gives for them (`reference.json`) and against
//! `expected.json`, which has our numbers and is the same on every machine.
//!
//! The exit code is 1 when a number is farther than [`FAR`] from the reference, or when
//! `expected.json` differs; `--update` writes that file, never in CI.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use sikkatu_design::sample::{Row, Sample};

/// How far a moment may be from the one of the reference, as a share.
pub const FAR: f64 = 1e-5;

/// A moment by another program.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reference {
    pub n_kn: f64,
    pub side_deg: f64,
    pub m_knm: f64,
    /// Which program.
    pub by: String,
}

type Table<T> = BTreeMap<String, Vec<T>>;

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The strength of every sample, by its name.
pub fn ours(root: &Path) -> Result<Table<Row>, String> {
    let dir = root.join("tests/section");
    let mut out = BTreeMap::new();
    for name in reference(root)?.into_keys() {
        let sample: Sample = read(&dir.join(format!("{name}.json")))?;
        let rows = sample
            .rows()
            .ok_or(format!("{name}: no strength at one of its places"))?;
        out.insert(name, rows);
    }
    Ok(out)
}

pub fn reference(root: &Path) -> Result<Table<Reference>, String> {
    read(&root.join("tests/section/reference.json"))
}

fn text(rows: &Table<Row>) -> Result<String, String> {
    let line = |r: &Row| serde_json::to_string(r).map_err(|e| e.to_string());
    let mut out = String::from("{\n");
    for (i, (name, rows)) in rows.iter().enumerate() {
        let lines: Result<Vec<String>, String> = rows.iter().map(line).collect();
        let comma = if i > 0 { ",\n" } else { "" };
        out += &format!(
            "{comma}  \"{name}\": [\n    {}\n  ]",
            lines?.join(",\n    ")
        );
    }
    Ok(out + "\n}\n")
}

/// What does not match, a line for each: a moment far from the reference, and `expected.json`.
pub fn problems(root: &Path, rows: &Table<Row>) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for (name, refs) in reference(root)? {
        let have = rows.get(&name).map(Vec::as_slice).unwrap_or_default();
        if have.len() != refs.len() {
            out.push(format!("{name}: {} places, not {}", have.len(), refs.len()));
        }
        for (h, r) in have.iter().zip(&refs) {
            let same = h.n_kn == r.n_kn && h.side_deg == r.side_deg;
            // The last digit both are written to.
            let far = (h.m_knm - r.m_knm).abs() > FAR * r.m_knm.abs() + 2e-4;
            if !same || far {
                let at = format!("{name} at {} kN towards {}", r.n_kn, r.side_deg);
                out.push(format!("{at}: {} kNm, {} by {}", h.m_knm, r.m_knm, r.by));
            }
        }
    }
    let file = root.join("tests/section/expected.json");
    if std::fs::read_to_string(&file).ok() != Some(text(rows)?) {
        out.push("tests/section/expected.json differs".to_string());
    }
    Ok(out)
}

pub fn run(args: &[String]) -> i32 {
    let update = match args {
        [] => false,
        [a] if a == "--update" => true,
        _ => {
            eprintln!("usage: cargo xtask section-check [--update]");
            return 2;
        }
    };
    let root = crate::workspace_root();
    let all = || -> Result<Vec<String>, String> {
        let rows = ours(&root)?;
        if update {
            let file = root.join("tests/section/expected.json");
            std::fs::write(&file, text(&rows)?).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        let refs = reference(&root)?;
        println!("| section | thrust, kN | towards | moment, kNm | by another program | zone, mm | fails |");
        println!("| --- | --- | --- | --- | --- | --- | --- |");
        for (name, r) in rows.iter().flat_map(|(n, v)| v.iter().map(move |r| (n, r))) {
            let same = |q: &&Reference| q.n_kn == r.n_kn && q.side_deg == r.side_deg;
            let by = refs.get(name).and_then(|v| v.iter().find(same));
            println!(
                "| {name} | {} | {} | {} | {} | {} | {} |",
                r.n_kn,
                r.side_deg,
                r.m_knm,
                by.map_or("-".to_string(), |q| q.m_knm.to_string()),
                r.zone_mm,
                r.fails
            );
        }
        problems(&root, &rows)
    };
    match all() {
        Ok(p) if p.is_empty() => {
            println!("section-check: every strength is that of tests/section/");
            0
        }
        Ok(p) => {
            for line in p {
                eprintln!("section-check: {line}");
            }
            1
        }
        Err(e) => {
            eprintln!("section-check: {e}");
            1
        }
    }
}
