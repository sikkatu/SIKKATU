// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask pile-check` (PR 4.1): the capacity of piles by the method of the site
//! investigation report against every row of the tables the report prints
//! (`tests/geology/th01/report-tables.json`): the friction, the tip, the weight, the
//! ultimate load and the load allowed at each factor of safety, within 0.5 %. The numbers
//! of the report have two decimals, so a difference of one unit of the last place passes
//! whatever its share.
//!
//! `tests/pile/pc01.json` to `pc08.json`: a report, a pile and its lengths with the four
//! limits worked out apart from the program, within 1 %, and which of them is the least.
//! `tests/pile/sp24rows.json`: the rows and the columns of the tables of SP 24 a sample
//! takes. `tests/pile/sel01.json` to `sel07.json` (PR 4.2): the length and the number of
//! the piles under a column. The tests of this module run the same in CI.

use std::path::Path;

use serde_json::{json, Value};
use sikkatu_model::{BhId, Borehole, Code, Geology, PileInstall};
use sikkatu_norms::ground::{Ground, Row};
use sikkatu_norms::pile::{allowed, PileSpec};
use sikkatu_norms::report::{capacity, PileShape};
use sikkatu_norms::seismic::G;
use sikkatu_norms::sp_ru::sp_ru;
use sikkatu_norms::NormPackage;
use sikkatu_struct::{pick, struct_rules, Length, NoPile, Want};

/// The share a value may differ by from the report and from a value worked out by hand.
pub const TOLERANCE: f64 = 0.005;
const HAND: f64 = 0.01;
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

/// Compares the cases `pc01` to `pc08`: the load allowed by the report, by the soil and by
/// the pile itself, the least of them and its name.
pub fn cases(root: &Path) -> Result<Outcome, String> {
    let mut out = Outcome::default();
    for n in 1..=8 {
        let v = read(&root.join(format!("tests/pile/pc{n:02}.json")))?;
        let bad = |e: serde_json::Error| format!("pc{n:02}: {e}");
        let g: Geology = serde_json::from_value(v["geology"].clone()).map_err(bad)?;
        let pile: PileSpec = serde_json::from_value(v["pile"].clone()).map_err(bad)?;
        let head = v["head_mm"].as_i64().ok_or("no head_mm")?;
        let ratio = v["ratio"].as_f64().ok_or("no ratio")?;
        let bh = &g.boreholes.first().ok_or("no borehole")?.id;
        for row in v["expected"].as_array().ok_or("no expected")? {
            let long = row["length_mm"].as_i64().ok_or("no length_mm")?;
            let install: PileInstall =
                serde_json::from_value(row["install"].clone()).map_err(bad)?;
            let name = format!("pc{n:02} {long} {install:?}");
            let both = sp_ru()
                .pile_capacity(&pile, &g, bh, head, head + long)
                .ok_or_else(|| format!("{name}: no capacity"))?;
            let one = both
                .into_iter()
                .find(|c| c.install == install)
                .ok_or_else(|| format!("{name}: no such way"))?;
            let least = allowed(std::slice::from_ref(&one), ratio);
            let by = serde_json::to_value(least.map(|l| l.by)).map_err(bad)?;
            if by != row["governs"] {
                out.wrong
                    .push(format!("{name}: {by} is the least, not {}", row["governs"]));
            }
            for (field, got) in [
                ("q_th_kN", one.report_kn),
                ("q_sp24_kN", one.soil.map(|s| s.design_kn)),
                ("q_body_kN", Some(one.body_kn)),
                ("q_allow_kN", least.map(|l| l.kn)),
            ] {
                let want = row[field].as_f64();
                out.values += 1;
                match (got, want) {
                    (None, None) => {}
                    (Some(got), Some(want)) => {
                        let off = (got - want).abs();
                        // The values are written to a tenth.
                        if off > 0.051 {
                            out.worst = out.worst.max(off / want.abs());
                        }
                        if off > 0.051 && off > HAND * want.abs() {
                            out.wrong
                                .push(format!("{name}: {field} {got:.2}, by hand {want}"));
                        }
                    }
                    _ => out
                        .wrong
                        .push(format!("{name}: {field} {got:?}, by hand {want:?}")),
                }
            }
        }
    }
    Ok(out)
}

/// A row as `sp24rows.json` writes it.
fn row_words(r: &Row) -> Value {
    let hundredths = |v: f64| (v * 100.0).round() / 100.0;
    let (tip, shaft) = sp_ru().pile_columns(r);
    match r {
        Row::Clay { kind, il, by } => json!({
            "soil": kind, "il": hundredths(*il) + 0.0, "by": by,
            "tip_il": tip.map(hundredths), "shaft_il": hundredths(shaft),
        }),
        Row::Sand { size, density } => json!({
            "soil": size, "density": density, "shaft_il": hundredths(shaft),
        }),
    }
}

/// Compares the rows of the tables the samples of `sp24rows.json` take.
pub fn rows(root: &Path) -> Result<Outcome, String> {
    let mut out = Outcome::default();
    let report = read(&root.join("tests/geology/th01/geology.json"))?;
    let all = read(&root.join("tests/pile/sp24rows.json"))?;
    for case in all.as_array().ok_or("sp24rows.json: no rows")? {
        let id = case["id"].as_str().ok_or("a row without its id")?;
        let bad = |e: serde_json::Error| format!("{id}: {e}");
        let bh: Borehole = if case["report"].is_string() {
            let found = report["boreholes"]
                .as_array()
                .and_then(|a| a.iter().find(|b| b["id"] == case["borehole"]));
            // The transfer of the report places no boreholes on the plan.
            let mut b = found.cloned().unwrap_or_default();
            for k in ["x_mm", "y_mm", "ground_z_mm"] {
                b[k] = json!(0);
            }
            serde_json::from_value(b).map_err(bad)?
        } else {
            let mut b = json!({"id": "bh-1", "x_mm": 0, "y_mm": 0, "ground_z_mm": 0,
                "end_mm": case["sample"]["to_mm"], "samples": [case["sample"]]});
            if case["gwt_depth_mm"].is_i64() {
                b["gwt_depth_mm"] = case["gwt_depth_mm"].clone();
            }
            serde_json::from_value(b).map_err(bad)?
        };
        let from = case["from_mm"].as_i64();
        let i = bh
            .samples
            .iter()
            .position(|s| from.is_none_or(|f| f == s.from_mm.0))
            .ok_or_else(|| format!("{id}: no sample"))?;
        let g = Geology {
            boreholes: vec![bh],
            ..Geology::default()
        };
        let strata = sp_ru()
            .strata(&g, &g.boreholes[0].id)
            .ok_or_else(|| format!("{id}: no strata"))?;
        let got = match &strata[i].ground {
            Ground::Firm { rows, .. } => Value::Array(rows.iter().map(row_words).collect()),
            Ground::Weak => json!("weak"),
            Ground::Unknown => json!("unknown"),
        };
        out.values += 1;
        // Numbers as numbers: 0 and 0.0 are one.
        if !same(&got, &case["expected"]) {
            out.wrong
                .push(format!("{id}: {got}, by hand {}", case["expected"]));
        }
    }
    Ok(out)
}

/// Compares the length and the number of piles `struct.derive` picks for a load.
pub fn selection(root: &Path) -> Result<Outcome, String> {
    let mut out = Outcome::default();
    for n in 1..=7 {
        let name = format!("sel{n:02}");
        let v = read(&root.join(format!("tests/pile/{name}.json")))?;
        let most = v["catalog"]["max_length_mm"].as_i64().ok_or("no length")?;
        let mut lengths = Vec::new();
        for (l, q) in v["q_allow_kN"].as_object().ok_or("no q_allow_kN")? {
            let length_mm: i64 = l.parse().map_err(|_| format!("{name}: length {l}"))?;
            let allow_kn = q.as_f64().ok_or("no load")?;
            if length_mm <= most {
                lengths.push(Length {
                    length_mm,
                    allow_kn,
                });
            }
        }
        lengths.sort_by_key(|l| l.length_mm);
        let want = Want {
            kn: v["load_kN"].as_f64().ok_or("no load_kN")?,
            cap_kn: Vec::new(),
            least: 1,
        };
        let max = struct_rules().pile.count_max;
        let got = match pick(&lengths, &[want], max) {
            Ok((i, under)) => json!({"length_mm": lengths[i].length_mm, "n": under[0]}),
            Err(NoPile::NoCapacity) => json!({"error": Code::PileNoCapacity}),
            Err(NoPile::TooMany(_)) => json!({"error": Code::PileCapTooBig}),
        };
        out.values += 1;
        if !same(&got, &v["expected"]) {
            out.wrong
                .push(format!("{name}: {got}, by hand {}", v["expected"]));
        }
    }
    Ok(out)
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

pub fn run(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("usage: cargo xtask pile-check");
        return 2;
    }
    let root = crate::workspace_root();
    let mut code = 0;
    for (name, what, o) in [
        (
            "th-geo-01",
            "values within 0.5 % of the report",
            check(&root),
        ),
        (
            "pc01 to pc08",
            "values within 1 % of the hand",
            cases(&root),
        ),
        (
            "sp24rows",
            "samples take the rows of SP 24 they should",
            rows(&root),
        ),
        (
            "sel01 to sel07",
            "columns get the piles of the hand",
            selection(&root),
        ),
    ] {
        match o {
            Ok(o) if o.wrong.is_empty() => {
                let worst = match o.worst {
                    w if w > 0.0 => format!(", the worst {:.2} %", w * 100.0),
                    _ => String::new(),
                };
                println!("pile-check: {name}: {} {what}{worst}", o.values);
            }
            Ok(o) => {
                for w in &o.wrong {
                    eprintln!("pile-check: {w}");
                }
                code = 1;
            }
            Err(e) => {
                eprintln!("pile-check: {e}");
                code = 1;
            }
        }
    }
    code
}

#[cfg(test)]
mod tests {
    #[test]
    fn pile_check_matches_the_report() {
        let o = super::check(&crate::workspace_root()).unwrap();
        assert!(o.wrong.is_empty(), "{:#?}", o.wrong);
        assert!(o.values > 500, "{}", o.values);
    }

    #[test]
    fn pile_check_matches_the_hand() {
        let o = super::cases(&crate::workspace_root()).unwrap();
        assert!(o.wrong.is_empty(), "{:#?}", o.wrong);
        assert_eq!(o.values, 144);
    }

    #[test]
    fn pile_check_takes_the_rows_of_the_code() {
        let o = super::rows(&crate::workspace_root()).unwrap();
        assert!(o.wrong.is_empty(), "{:#?}", o.wrong);
        assert_eq!(o.values, 22);
    }

    #[test]
    fn pile_check_picks_the_piles_of_the_hand() {
        let o = super::selection(&crate::workspace_root()).unwrap();
        assert!(o.wrong.is_empty(), "{:#?}", o.wrong);
        assert_eq!(o.values, 7);
    }
}
