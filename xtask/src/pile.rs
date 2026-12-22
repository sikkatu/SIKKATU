// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask pile-check` (PR 4.1): the capacity of piles by the method of the site
//! investigation report against every row of the tables the report prints
//! (`tests/geology/th01/report-tables.json`): the friction, the tip, the weight, the
//! ultimate load and the load allowed at each factor of safety, within 0.5 %. The numbers
//! of the report have two decimals, so a difference of one unit of the last place passes
//! whatever its share. The test `pile_check_matches_the_report` runs the same in CI.

use std::path::Path;

use serde_json::Value;
use sikkatu_model::{BhId, Geology, PileInstall};
use sikkatu_norms::report::{capacity, PileShape};
use sikkatu_norms::seismic::G;

/// The share a value may differ by.
pub const TOLERANCE: f64 = 0.005;
/// One unit of the last place the report prints, tons.
const LAST_PLACE: f64 = 0.01;

/// What the check found: the values compared, the worst share, the values out of reach.
#[derive(Debug, Default)]
pub struct Outcome {
    pub values: usize,
    pub worst: f64,
    pub wrong: Vec<String>,
}

fn read(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Compares every row of the report.
pub fn check(root: &Path) -> Result<Outcome, String> {
    let dir = root.join("tests/geology/th01");
    let transfer = read(&dir.join("geology.json"))?;
    let g = Geology {
        piles: serde_json::from_value(transfer["piles"].clone()).map_err(|e| e.to_string())?,
        ..Geology::default()
    };
    let tables = read(&dir.join("report-tables.json"))?;
    let mut out = Outcome::default();
    for t in tables["piles"].as_array().ok_or("no piles")? {
        let bh: BhId = serde_json::from_value(t["borehole"].clone()).map_err(|e| e.to_string())?;
        let install: PileInstall =
            serde_json::from_value(t["install"].clone()).map_err(|e| e.to_string())?;
        for row in t["rows"].as_array().ok_or("no rows")? {
            let tip = row["tip_mm"].as_i64().ok_or("no tip")?;
            let shape = match (row["side_mm"].as_i64(), row["dia_mm"].as_i64()) {
                (Some(side_mm), None) => PileShape::Square { side_mm },
                (None, Some(dia_mm)) => PileShape::Round { dia_mm },
                _ => return Err(format!("{bh}: a row without its section")),
            };
            let name = format!("{bh} {install:?} {shape:?} tip {tip}");
            let Some(c) = capacity(&g, &bh, install, shape, tip) else {
                out.wrong.push(format!("{name}: no capacity"));
                continue;
            };
            let mut pairs = vec![
                ("qsf_t".to_string(), c.friction_t, row["qsf_t"].as_f64()),
                ("qeb_t".to_string(), c.tip_t, row["qeb_t"].as_f64()),
                ("wp_t".to_string(), c.weight_t, row["wp_t"].as_f64()),
                ("qu_t".to_string(), c.ultimate_t, row["qu_t"].as_f64()),
            ];
            for (fs, kn) in &c.allowable {
                let key = format!("{fs:.1}");
                pairs.push((format!("qa_t {key}"), kn / G, row["qa_t"][&key].as_f64()));
            }
            for (field, got, want) in pairs {
                let want = want.ok_or_else(|| format!("{name}: no {field}"))?;
                let off = (got - want).abs();
                out.values += 1;
                if off > LAST_PLACE {
                    out.worst = out.worst.max(off / want.abs());
                }
                if off > LAST_PLACE && off > TOLERANCE * want.abs() {
                    out.wrong
                        .push(format!("{name}: {field} {got:.3}, the report {want}"));
                }
            }
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("usage: cargo xtask pile-check");
        return 2;
    }
    match check(&crate::workspace_root()) {
        Ok(o) if o.wrong.is_empty() => {
            println!(
                "pile-check: th-geo-01: {} values within 0.5 % of the report, the worst {:.2} %",
                o.values,
                o.worst * 100.0
            );
            0
        }
        Ok(o) => {
            for w in &o.wrong {
                eprintln!("pile-check: {w}");
            }
            1
        }
        Err(e) => {
            eprintln!("pile-check: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn pile_check_matches_the_report() {
        let o = super::check(&crate::workspace_root()).unwrap();
        assert!(o.wrong.is_empty(), "{:#?}", o.wrong);
        assert!(o.values > 500, "{}", o.values);
    }
}
