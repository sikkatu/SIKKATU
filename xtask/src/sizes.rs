// SPDX-License-Identifier: AGPL-3.0-or-later
//! Houses with sizes a person has fixed (PR 5.3), a part of `cargo xtask chain`.
//!
//! `tests/solve/sizes.tsv` has sizes that are hard on the bars of a house: deep beams beside low
//! ones, thick slabs on low beams, columns with one long side. With most of them two bars once
//! met, or the concrete did not hold a bar where it is needed. Every row is a house of the chain
//! with these sizes and this concrete fixed by `design.set`, some of them in another country with
//! its steel, its walls and its snow: it goes from its frame to its bars once more, and nothing
//! may be found in it.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};
use sikkatu_ops::{dispatch, Call, Reply};

use crate::brief::TempDir;

/// The houses and their sizes.
pub const SIZES: &str = "tests/solve/sizes.tsv";
const HEAD: &str = "house\tland\tsizes\tconcrete\twhat";
/// The operations from the sizes to the bars and to the rafters over them, and the check of all.
const WAY: [&str; 6] = [
    "struct.derive",
    "roof.run",
    "loads.build",
    "solve.run",
    "design.run",
    "verify.all",
];
/// The most houses reckoned at once.
const AT_ONCE: usize = 4;

/// A house with sizes fixed in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub house: String,
    /// Another country than the one of the chain, what its walls are of and its snow region:
    /// `ru aac 6`.
    pub land: Option<String>,
    /// As the file has them: `slabs 250; bem-11 300x600`.
    pub sizes: String,
    pub concrete: Option<String>,
}

impl Row {
    /// What the row says of itself.
    fn name(&self) -> String {
        let [land, concrete] = [&self.land, &self.concrete].map(|v| v.iter().cloned());
        let all = land.chain([self.sizes.clone()]).chain(concrete);
        let all: Vec<String> = all.filter(|s| !s.is_empty()).collect();
        format!("{}, {}", self.house, all.join(", "))
    }

    /// The operations that take the house to its country, with their arguments.
    fn moves(&self) -> Result<Vec<(&'static str, Value)>, String> {
        let Some(land) = &self.land else {
            return Ok(Vec::new());
        };
        let wrong = || format!("{SIZES}: {land}: not a country, walls and a snow region");
        let [country, walls, region] = land.split(' ').collect::<Vec<_>>()[..] else {
            return Err(wrong());
        };
        let region = region.parse::<i64>().map_err(|_| wrong())?;
        let snow = json!({"snow": {"region": region}, "quote": format!("as {SIZES} has it")});
        let frame = json!({"country": country, "walls": walls});
        Ok(vec![("site.set", snow), ("struct.derive", frame)])
    }

    /// The arguments of `design.set`.
    fn args(&self) -> Result<Value, String> {
        let wrong = |s: &str| format!("{SIZES}: {s}: not a size");
        let number = |s: &str| s.parse::<i64>().map_err(|_| wrong(s));
        let one = |s: &str| -> Result<Value, String> {
            let (of, size) = s.trim().split_once(' ').ok_or_else(|| wrong(s))?;
            Ok(match size.split_once('x') {
                Some((b, h)) => json!({"of": of, "b_mm": number(b)?, "h_mm": number(h)?}),
                None => json!({"of": of, "thickness_mm": number(size)?}),
            })
        };
        let sizes = self.sizes.split(';').filter(|s| !s.trim().is_empty());
        let sizes = sizes.map(one).collect::<Result<Vec<Value>, String>>()?;
        let mut out = json!({"sizes": sizes, "quote": format!("as {SIZES} has it")});
        if let Some(c) = &self.concrete {
            out["concrete"] = json!(c);
        }
        Ok(out)
    }
}

/// The rows of the file for a house.
pub fn rows(text: &str, house: &str) -> Result<Vec<Row>, String> {
    let mut lines = text.lines();
    if lines.next() != Some(HEAD) {
        return Err(format!("{SIZES}: the first line is not {HEAD:?}"));
    }
    let mut out = Vec::new();
    for l in lines {
        let cells: Vec<&str> = l.split('\t').collect();
        let [of, land, sizes, concrete, what] = cells[..] else {
            return Err(format!("{SIZES}: {l:?}: five cells are wanted"));
        };
        if what.trim().is_empty() {
            return Err(format!("{SIZES}: {l:?}: what is hard in it?"));
        }
        let [land, concrete] =
            [land, concrete].map(|c| Some(c.to_string()).filter(|c| !c.is_empty()));
        let row = Row {
            house: of.to_string(),
            land,
            sizes: sizes.to_string(),
            concrete,
        };
        row.args()?;
        row.moves()?;
        if of == house {
            out.push(row);
        }
    }
    Ok(out)
}

/// How a house with these sizes ends.
#[derive(Clone, Debug, PartialEq)]
enum End {
    Holds,
    /// The plan of the house has changed since the row was written, and the part is there no
    /// longer.
    Gone(String),
    Wrong(String),
}

fn call(op: &str, args: Value, project: &Path) -> Reply {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.llm = Some("off".to_string());
    // The frame there is goes.
    c.reason = Some(format!("a house of {SIZES}"));
    dispatch(&c, &crate::brief::env())
}

/// Takes the copy `to` of a project with its frame through the way.
fn end(row: &Row, project: &Path, to: &Path) -> Result<End, String> {
    crate::chain::copy(project, to).map_err(|e| format!("{}: {e}", to.display()))?;
    for (op, args) in row.moves()? {
        if let Some(e) = call(op, args, to).error {
            return Ok(End::Wrong(format!("{op}: {}", e.message)));
        }
    }
    let r = call("design.set", row.args()?, to);
    if let Some(e) = &r.error {
        let gone = e.data.get("reason").and_then(Value::as_str) == Some("size-no-part");
        return Ok(match gone {
            true => End::Gone(e.message.clone()),
            false => End::Wrong(e.message.clone()),
        });
    }
    let pitched = crate::chain::one_pitched_roof(&crate::chain::model_of(to)?);
    for op in WAY.into_iter().filter(|op| *op != "roof.run" || pitched) {
        let args = match op {
            "verify.all" => json!({"scope": "design"}),
            _ => json!({}),
        };
        let r = call(op, args, to);
        if let Some(e) = &r.error {
            // Over an L there are no rafters yet: the roof rests on the beams all the same.
            let why = e.data.get("reason").and_then(Value::as_str);
            if op == "roof.run" && why == Some("roof-shape") {
                continue;
            }
            return Ok(End::Wrong(format!("{op}: {}", e.message)));
        }
        // What the answers name: sags and piles over their limits, bars that do not fit.
        let issues = r.result.as_ref().map(|v| v["issues"].clone());
        let issues = issues.and_then(|v| v.as_array().cloned());
        if let Some(i) = issues.iter().flatten().next() {
            return Ok(End::Wrong(format!("{op}: {}", i["message"])));
        }
    }
    Ok(End::Holds)
}

/// Every row of the file for the house `name`, whose project with its frame is `project`: how many
/// hold, and in words the ones that do not and those whose part is gone.
pub fn run(name: &str, project: &Path) -> Result<i32, String> {
    let file = crate::workspace_root().join(SIZES);
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{SIZES}: {e}"))?;
    let rows = rows(&text, name)?;
    if rows.is_empty() {
        return Ok(crate::chain::SKIPPED);
    }
    let work = TempDir::new("chain-sizes")?;
    let next = AtomicUsize::new(0);
    let ends: Vec<Mutex<Option<Result<End, String>>>> =
        rows.iter().map(|_| Mutex::new(None)).collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads.min(AT_ONCE).min(rows.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let (Some(row), Some(to)) = (rows.get(i), ends.get(i)) else {
                    return;
                };
                let dir = work.path().join(i.to_string());
                let found = end(row, project, &dir);
                // A project with its runs is large, and nobody asks for it again.
                let _ = std::fs::remove_dir_all(&dir);
                if let Ok(mut to) = to.lock() {
                    *to = Some(found);
                }
            });
        }
    });
    let (mut hold, mut wrong) = (0, 0);
    for (row, e) in rows.iter().zip(ends) {
        let e = e.into_inner().ok().flatten();
        match e.unwrap_or_else(|| Err("the thread ended".to_string()))? {
            End::Holds => hold += 1,
            End::Gone(why) => println!("{}: left out: {why}", row.name()),
            End::Wrong(why) => {
                wrong += 1;
                println!("{}: {why}", row.name());
            }
        }
    }
    println!("{name}: with fixed sizes {hold} of {} hold", rows.len());
    Ok(i32::from(wrong > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_read() {
        let two = "b02\t\tslabs 250; bem-11 300x600\t\twhy\nb03\tru aac 6\t\tB30\twhy\n";
        let text = format!("{HEAD}\n{two}");
        let b02 = rows(&text, "b02").unwrap();
        assert_eq!(b02.len(), 1);
        assert_eq!(
            b02[0].args().unwrap()["sizes"],
            json!([
                {"of": "slabs", "thickness_mm": 250},
                {"of": "bem-11", "b_mm": 300, "h_mm": 600},
            ])
        );
        let b03 = rows(&text, "b03").unwrap();
        assert_eq!(b03[0].name(), "b03, ru aac 6, B30");
        assert_eq!(b03[0].args().unwrap()["concrete"], json!("B30"));
        let moves = b03[0].moves().unwrap();
        assert_eq!(moves[0].1["snow"], json!({"region": 6}));
        assert_eq!(moves[1].1, json!({"country": "ru", "walls": "aac"}));
        assert!(b02[0].moves().unwrap().is_empty());
        for bad in [
            "b02\t\tslabs\t\twhy",
            "b02\t\tslabs thick\t\twhy",
            "b02\tslabs 250\t\twhy",
            "b02\t\tslabs 250\t\t",
            "b02\tru aac\tslabs 250\t\twhy",
        ] {
            assert!(rows(&format!("{HEAD}\n{bad}\n"), "b02").is_err(), "{bad}");
        }
        assert!(rows("house\n", "b02").is_err());
    }

    /// Every house of the file is one of the chain.
    #[test]
    fn the_file_is_sound() {
        let file = crate::workspace_root().join(SIZES);
        let text = std::fs::read_to_string(file).unwrap();
        let known = crate::chain::houses();
        for l in text.lines().skip(1) {
            let house = l.split('\t').next().unwrap();
            assert!(known.contains(&house), "{l}");
        }
        assert!(!rows(&text, "b02").unwrap().is_empty());
    }
}
