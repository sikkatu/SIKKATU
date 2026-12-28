// SPDX-License-Identifier: AGPL-3.0-or-later
//! The makers' documents of `tests/vendor/` (PR 8.3): `cargo xtask vendor-check`.
//!
//! `vi01` to `vi08` are documents of a few pages made up for the tests (`make.js`), each with
//! something of its own: a clean table and a chart of straight lines, watts for kilowatts, two
//! readings that differ, two documents that differ, a field that is missing, a curve without a
//! table, tables that name a unit by its horse power or nothing at all, tables without headings
//! and with a misprint. `vendor.ingest` reads them in a new project; the pack and its review are
//! `expected.pack.json` and `expected.review.json`.
//!
//! * `vendor-check [viNN] [--update]` reads each with `--llm replay:tests/vendor/viNN/
//!   ingest.replay.json` and compares both files byte for byte, then has `vendor.import` take the
//!   pack through the same checks without a model. `--update` writes the files anew (not in CI).
//!   Then the packs of `tests/vendor/midea/`, read from the manuals of a maker that are not in
//!   the repository: each is read, its documents are those `SOURCE.md` names by their hash and
//!   pages, nothing of it is open, and what one metre of pipe takes of refrigerant is the same in
//!   two manuals.
//! * `vendor-check --hand [viNN]` records `ingest.replay.json` from `hand.json`, the answers of a
//!   reader written down by hand, through a stand-in profile on this machine. Not in CI.
//! * `vendor-check --from DIR [NAME]` makes the packs of `tests/vendor/midea/` anew from the
//!   documents in DIR, found by their hashes, with the answers of `NAME.hand.json`.
//! * `vendor-check --ask PDF KIND` prints the questions about a document: what an answer by hand
//!   is about.
//! * `vendor-check --live --config FILE --profile P --pdf PATH --kind KIND [--compare PACK]` has
//!   the live profile `P` of the `llm.json` `FILE` read a document of the owner, and says how
//!   many values of PACK it has read alike. The result goes to `target/vendor-live/`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_llm::Request;
use sikkatu_model::sha256_hex;
use sikkatu_ops::{dispatch, Reply};
use sikkatu_vendor::check::missing;
use sikkatu_vendor::doc::Doc;
use sikkatu_vendor::pack::{Confirmed, Pack, Status, OWNER};
use sikkatu_vendor::read::Reader;
use sikkatu_vendor::take::Value as Value_;
use sikkatu_vendor::{ask, groups, read, schema, Kind};

use crate::brief::{call, env, measured, pretty, records_of, StandIn, TempDir};

/// The documents made up for the tests, in the order they join a pack.
pub const CASES: [(&str, &[(&str, Kind)]); 8] = [
    ("vi01", &[("doc.pdf", Kind::VrfOutdoor)]),
    ("vi02", &[("doc.pdf", Kind::VrfHydro)]),
    ("vi03", &[("doc.pdf", Kind::Copper)]),
    (
        "vi04",
        &[("doc1.pdf", Kind::VrfDesign), ("doc2.pdf", Kind::VrfDesign)],
    ),
    ("vi05", &[("doc.pdf", Kind::Tank)]),
    ("vi06", &[("doc.pdf", Kind::Vent)]),
    ("vi07", &[("doc.pdf", Kind::VrfOutdoor)]),
    ("vi08", &[("doc.pdf", Kind::Copper)]),
];

/// The packs read from the manuals of Midea: the pack, and the first letters of the hashes of its
/// documents.
const MIDEA: &str = "tests/vendor/midea";
/// The two manuals that print what a metre of pipe takes.
const SAME: [&str; 2] = ["midea-v6r-vrf-design", "midea-v6-i-vrf-design"];

fn dir(root: &Path) -> PathBuf {
    root.join("tests/vendor")
}

fn text_of(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn json_of(path: &Path) -> Result<Value, String> {
    serde_json::from_str(&text_of(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// A new project under `tmp` with the documents in `inputs/vendor/` and, when given, its
/// `inputs/local/llm.json`.
fn project(tmp: &Path, name: &str, docs: &[&Path], llm: Option<&Value>) -> Result<PathBuf, String> {
    let p = tmp.join(name);
    let r = dispatch(
        &call("project.new", json!({"title": name}), &p, None),
        &env(),
    );
    if !r.ok {
        return Err(format!("{name}: project.new: {}", r.to_json()));
    }
    let inputs = p.join("inputs/vendor");
    fs::create_dir_all(&inputs).map_err(|e| e.to_string())?;
    for d in docs {
        let to = inputs.join(d.file_name().unwrap_or_default());
        fs::copy(d, to).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    if let Some(cfg) = llm {
        let local = p.join("inputs/local");
        fs::create_dir_all(&local).map_err(|e| e.to_string())?;
        fs::write(local.join("llm.json"), pretty(cfg)).map_err(|e| e.to_string())?;
    }
    Ok(p)
}

/// `vendor.ingest` of the document `file` of `inputs/vendor/`; the name of the pack.
fn ingest(
    p: &Path,
    file: &str,
    kind: Kind,
    pack: Option<&str>,
    llm: &str,
) -> Result<(String, Reply), String> {
    let mut args = json!({"file": format!("inputs/vendor/{file}"), "kind": kind});
    if let Some(pack) = pack {
        args["pack"] = json!(pack);
    }
    let r = dispatch(&call("vendor.ingest", args, p, Some(llm)), &env());
    let name = r
        .result
        .as_ref()
        .and_then(|v| v["pack"].as_str())
        .map(str::to_string);
    match name.filter(|_| r.ok) {
        Some(name) => Ok((name, r)),
        None => Err(format!("{file}: vendor.ingest: {}", r.to_json())),
    }
}

/// `vendor.import` of a pack in a new project: what the checks without a model say of it.
fn import(tmp: &Path, name: &str, pack: &str) -> Result<Value, String> {
    let p = project(tmp, &format!("{name}-import"), &[], None)?;
    fs::write(p.join("inputs/pack.json"), pack).map_err(|e| e.to_string())?;
    let r = dispatch(
        &call(
            "vendor.import",
            json!({"file": "inputs/pack.json"}),
            &p,
            None,
        ),
        &env(),
    );
    match r.ok {
        true => Ok(r.result.unwrap_or(Value::Null)),
        false => Err(format!("{name}: vendor.import: {}", r.to_json())),
    }
}

fn case_docs(root: &Path, name: &str, docs: &[(&str, Kind)]) -> Vec<PathBuf> {
    docs.iter()
        .map(|(d, _)| dir(root).join(name).join(d))
        .collect()
}

/// The pack and the review a case comes to.
pub fn golden(root: &Path, name: &str) -> Result<(String, String), String> {
    let (_, docs) = CASES
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or("no such case")?;
    let tmp = TempDir::new(name)?;
    let paths = case_docs(root, name, docs);
    let p = project(
        tmp.path(),
        name,
        &paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
        None,
    )?;
    let replay = format!(
        "replay:{}",
        dir(root).join(name).join("ingest.replay.json").display()
    );
    let mut pack: Option<String> = None;
    for (doc, kind) in *docs {
        pack = Some(ingest(&p, doc, *kind, pack.as_deref(), &replay)?.0);
    }
    let pack = pack.expect("a case has a document");
    let of = |f: &str| text_of(&p.join("inputs/vendor").join(&pack).join(f));
    let (text, review) = (of("pack.json")?, of("review.json")?);
    // The same pack through the checks without a model.
    let own = Pack::read(&text).map_err(|e| format!("{name}: {e:?}"))?;
    let odd = schema::problems(&own);
    if !odd.is_empty() {
        return Err(format!(
            "{name}: not as schema/vendor-{}.schema.json: {odd:?}",
            own.kind
        ));
    }
    let took = import(tmp.path(), name, &text)?;
    if took["values"] != json!(own.count()) || took["sha256"] != json!(own.sha256()) {
        return Err(format!(
            "{name}: vendor.import has taken another pack: {took}"
        ));
    }
    Ok((text, review))
}

// ---------------------------------------------------------------- answers by hand

/// The questions, told by the last line of each.
const ASKED: [(&str, &str); 4] = [
    ("index", "\u{41d}\u{430}\u{437}\u{43e}\u{432}\u{438} \u{43f}\u{440}\u{43e}\u{438}\u{437}\u{432}\u{43e}\u{434}\u{438}\u{442}\u{435}\u{43b}\u{44f}"),
    ("a", "\u{421}\u{43a}\u{430}\u{436}\u{438} \u{43e} \u{43a}\u{430}\u{436}\u{434}\u{43e}\u{43c} \u{43d}\u{430}\u{431}\u{43e}\u{440}\u{435}"),
    ("b", "\u{413}\u{434}\u{435} \u{43a}\u{430}\u{43a}\u{430}\u{44f} \u{432}\u{435}\u{43b}\u{438}\u{447}\u{438}\u{43d}\u{430}?"),
    ("text", "\u{413}\u{434}\u{435} \u{441}\u{43a}\u{430}\u{437}\u{430}\u{43d}\u{43e} \u{43a}\u{430}\u{436}\u{434}\u{43e}\u{435} \u{43f}\u{440}\u{430}\u{432}\u{438}\u{43b}\u{43e}?"),
];

/// What a reader has written down of a document, as the answer to one question about it: `a` and
/// `b` have a list of records for every group of tables, by its number; without `b` the second
/// question about the tables has the answers of the first.
fn answer(hand: &Value, asked: &str) -> Option<String> {
    let last = asked.trim_end().lines().next_back()?;
    let (which, _) = ASKED.iter().find(|(_, l)| last.starts_with(l))?;
    let own = match hand[*which].is_null() && *which == "b" {
        true => &hand["a"],
        false => &hand[*which],
    };
    if ["index", "text"].contains(which) {
        return (!own.is_null()).then(|| own.to_string());
    }
    let mut all: Vec<Value> = Vec::new();
    for part in asked.split("<data source=\"document\" id=\"").skip(1) {
        let id = part.split('"').next().unwrap_or_default();
        match own[id].as_array() {
            Some(said) => all.extend(said.iter().map(|s| {
                let mut s = s.clone();
                s["group"] = json!(id);
                s
            })),
            None => all.push(json!({"group": id, "part": "none"})),
        }
    }
    Some(json!({"groups": all}).to_string())
}

fn stand_in(hand: Value) -> Result<StandIn, String> {
    StandIn::answering(move |asked| {
        let last = asked["messages"].as_array()?.last()?;
        let words = match &last["content"] {
            Value::Array(parts) => parts.iter().find_map(|p| p["text"].as_str()),
            one => one.as_str(),
        };
        answer(&hand, words?)
    })
}

fn profile(port: u16) -> Value {
    json!({"mode": "live", "profile": "hand", "profiles": {"hand": {
        "format": "openai-compatible",
        "url": format!("http://127.0.0.1:{port}"),
        "model": "hand",
    }}})
}

/// Reads documents into one pack with the answers of a hand; the project it is in.
fn read_by_hand(
    tmp: &Path,
    name: &str,
    docs: &[(PathBuf, Kind)],
    hand: &Value,
) -> Result<(PathBuf, String), String> {
    let paths: Vec<&Path> = docs.iter().map(|(d, _)| d.as_path()).collect();
    let p = project(tmp, name, &paths, None)?;
    let mut pack: Option<String> = None;
    for (i, (doc, kind)) in docs.iter().enumerate() {
        let own = hand
            .as_array()
            .and_then(|a| a.get(i))
            .cloned()
            .unwrap_or(Value::Null);
        let stand = stand_in(own)?;
        let local = p.join("inputs/local");
        fs::create_dir_all(&local).map_err(|e| e.to_string())?;
        fs::write(local.join("llm.json"), pretty(&profile(stand.port)))
            .map_err(|e| e.to_string())?;
        let file = doc.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let (made, r) = ingest(&p, file, *kind, pack.as_deref(), "live")?;
        let asked = r.result.as_ref().and_then(|v| v["requests"].as_u64());
        if asked != Some(stand.served() as u64) {
            let served = stand.served();
            return Err(format!(
                "{name}: {asked:?} requests and {served} answers: one was repaired"
            ));
        }
        pack = Some(made);
    }
    Ok((p, pack.unwrap_or_default()))
}

/// Records `ingest.replay.json` of a case from its `hand.json`.
fn record_hand(root: &Path, name: &str) -> Result<(), String> {
    let (_, docs) = CASES
        .iter()
        .find(|(n, _)| *n == name)
        .ok_or("no such case")?;
    let own = dir(root).join(name);
    let hand = json_of(&own.join("hand.json"))?;
    let tmp = TempDir::new(name)?;
    let docs: Vec<(PathBuf, Kind)> = docs.iter().map(|(d, k)| (own.join(d), *k)).collect();
    let (p, _) = read_by_hand(tmp.path(), name, &docs, &hand)?;
    fs::write(own.join("ingest.replay.json"), records_of(&p)?).map_err(|e| e.to_string())?;
    println!("vendor-check: recorded tests/vendor/{name}/ingest.replay.json from hand.json");
    Ok(())
}

// ---------------------------------------------------------------- the manuals of Midea

/// The packs of `tests/vendor/midea/` by their names.
fn midea(root: &Path) -> Result<BTreeMap<String, Pack>, String> {
    let dir = root.join(MIDEA);
    let mut out = BTreeMap::new();
    let all = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in all.filter_map(Result::ok) {
        let file = e.file_name().to_string_lossy().to_string();
        let Some(name) = file.strip_suffix(".pack.json") else {
            continue;
        };
        let text = text_of(&e.path())?;
        let pack = Pack::read(&text).map_err(|f| format!("{name}: {f:?}"))?;
        if pack.text() != text {
            return Err(format!("{name}: the file is not as the program writes it"));
        }
        out.insert(name.to_string(), pack);
    }
    Ok(out)
}

/// What is wrong with the packs of Midea.
pub fn midea_problems(root: &Path) -> Result<Vec<String>, String> {
    let packs = midea(root)?;
    let source = text_of(&root.join(MIDEA).join("SOURCE.md"))?;
    let mut out = Vec::new();
    let kinds = [
        Kind::VrfOutdoor,
        Kind::VrfIndoor,
        Kind::VrfHydro,
        Kind::VrfMs,
        Kind::VrfJoints,
        Kind::VrfDesign,
    ];
    for kind in kinds {
        if !packs.values().any(|p| p.kind == kind) {
            out.push(format!("no pack of {kind}"));
        }
    }
    for (name, pack) in &packs {
        if pack.pack != *name {
            out.push(format!("{name}: is the pack {}", pack.pack));
        }
        let same = pack
            .confirmed
            .as_ref()
            .is_some_and(|c| c.sha256 == pack.sha256());
        if pack.status != Status::Confirmed || !same {
            out.push(format!("{name}: is not confirmed as it is"));
        }
        for s in &pack.sources {
            // `| hash | pages |` of one line of the list.
            let line = source.lines().find(|l| l.contains(s.sha256.as_str()));
            let pages = |l: &str| l.split('|').any(|c| c.trim() == s.pages.to_string());
            if !line.is_some_and(pages) {
                out.push(format!(
                    "{name}: {} of {} pages is not in SOURCE.md",
                    s.sha256, s.pages
                ));
            }
        }
        out.extend(
            missing(pack)
                .must
                .into_iter()
                .map(|p| format!("{name}: no {p}")),
        );
        out.extend(
            schema::problems(pack)
                .into_iter()
                .map(|p| format!("{name}: schema: {p}")),
        );
        for (part, r) in pack
            .parts
            .iter()
            .flat_map(|(n, all)| all.iter().map(move |r| (n, r)))
        {
            let page = |src: &str| src.split(':').nth(1).and_then(|p| p.parse::<u32>().ok());
            let most = |src: &str| {
                let id = src.split(':').next();
                pack.sources
                    .iter()
                    .find(|s| Some(&s.id[..]) == id)
                    .map_or(0, |s| s.pages)
            };
            let of_page = |v: &&Value_| {
                v.src != OWNER && page(&v.src).is_none_or(|p| p == 0 || p > most(&v.src))
            };
            let bad = r.values().find(of_page);
            out.extend(bad.map(|v| format!("{name}: {part}: no page {}", v.src)));
        }
    }
    // One maker prints the same charge of a metre in the manuals of two series.
    let charge = |name: &str| -> Option<BTreeMap<String, Value>> {
        let of = |r: &sikkatu_vendor::take::Record| {
            Some((r.get("mm")?.v.to_string(), r.get("kg_m")?.v.clone()))
        };
        Some(
            packs
                .get(name)?
                .records("charge_pipe")
                .iter()
                .filter_map(of)
                .collect(),
        )
    };
    match SAME.map(charge) {
        [Some(a), Some(b)] => {
            let both = a.iter().filter_map(|(mm, kg)| Some((mm, kg, b.get(mm)?)));
            let both: Vec<_> = both.collect();
            let differ: Vec<_> = both.iter().filter(|(_, x, y)| x != y).collect();
            if both.len() < 5 || !differ.is_empty() {
                out.push(format!(
                    "the charge of a metre: {} sizes in both, {differ:?}",
                    both.len()
                ));
            }
        }
        _ => out.push(format!("no {} or no {}", SAME[0], SAME[1])),
    }
    Ok(out)
}

/// Makes the packs of Midea from the documents in `from`, with the answers of a hand.
fn remake(root: &Path, from: &Path, only: Option<&str>) -> Result<(), String> {
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    for e in fs::read_dir(from)
        .map_err(|e| format!("{}: {e}", from.display()))?
        .filter_map(Result::ok)
    {
        if e.path().extension().is_some_and(|x| x == "pdf") {
            let bytes = fs::read(e.path()).map_err(|e| e.to_string())?;
            files.insert(sha256_hex(&bytes).to_string(), e.path());
        }
    }
    let own = root.join(MIDEA);
    let mut hands: Vec<PathBuf> = fs::read_dir(&own)
        .map_err(|e| e.to_string())?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.to_string_lossy().ends_with(".hand.json"))
        .collect();
    hands.sort();
    for path in hands {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let name = name.trim_end_matches(".hand.json").to_string();
        if only.is_some_and(|o| o != name) {
            continue;
        }
        let hand = json_of(&path)?;
        let kind: Kind = serde_json::from_value(hand["kind"].clone()).map_err(|e| e.to_string())?;
        let docs: Vec<(PathBuf, Kind)> = hand["docs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|d| {
                let sha = d["sha256"].as_str().unwrap_or_default();
                files
                    .get(sha)
                    .map(|f| (f.clone(), kind))
                    .ok_or(format!("{name}: no document {sha}"))
            })
            .collect::<Result<_, _>>()?;
        let tmp = TempDir::new("midea")?;
        let (p, pack) = read_by_hand(tmp.path(), &name, &docs, &hand["docs"])?;
        let at = p.join("inputs/vendor").join(&pack);
        let review = json_of(&at.join("review.json"))?;
        let mut pack =
            Pack::read(&text_of(&at.join("pack.json"))?).map_err(|e| format!("{name}: {e:?}"))?;
        for i in review["open"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(review["look"].as_array().into_iter().flatten())
        {
            println!("  {name}: {} {} {}", i["code"], i["path"], i["values"]);
        }
        // What a hand has settled after looking at the page.
        for s in hand["set"].as_array().into_iter().flatten() {
            let path = s["path"].as_str().unwrap_or_default();
            pack.set(path, &s["value"], s["reason"].as_str().unwrap_or_default())
                .map_err(|e| format!("{name}: {path}: {e:?}"))?;
        }
        pack.pack = name.clone();
        for (s, d) in pack
            .sources
            .iter_mut()
            .zip(hand["docs"].as_array().into_iter().flatten())
        {
            s.file = d["file"].as_str().unwrap_or(&s.file).to_string();
        }
        pack.status = Status::Confirmed;
        pack.confirmed = Some(Confirmed {
            by: hand["checked"].as_str().unwrap_or("reader").to_string(),
            sha256: pack.sha256(),
        });
        fs::write(own.join(format!("{name}.pack.json")), pack.text()).map_err(|e| e.to_string())?;
        println!(
            "vendor-check: wrote {MIDEA}/{name}.pack.json ({} values)",
            pack.count()
        );
    }
    Ok(())
}

// ---------------------------------------------------------------- questions, a live model

/// The words of a request, the system part first.
fn words_of(r: &Request) -> String {
    let user = serde_json::to_value(&r.messages).unwrap_or_default();
    let text = match &user[0]["content"] {
        Value::Array(parts) => parts
            .iter()
            .find_map(|p| p["text"].as_str())
            .unwrap_or_default()
            .to_string(),
        one => one.as_str().unwrap_or_default().to_string(),
    };
    format!("{}\n--- user ---\n{text}", r.system)
}

/// The questions about a document, as they are asked first.
fn print_questions(pdf: &Path, kind: Kind) -> Result<(), String> {
    let bytes = fs::read(pdf).map_err(|e| format!("{}: {e}", pdf.display()))?;
    let doc = Doc::open("d1", &bytes).map_err(|e| e.0)?;
    let all = groups::groups(&doc);
    let index = ask::index_request(kind, &doc, &all).map_err(|e| e.to_string())?;
    println!("{}\n", words_of(&index));
    let uses = read::by_words(kind.spec(), &doc);
    let own: Vec<&groups::Group> = all
        .iter()
        .filter(|g| uses.iter().any(|u| g.grids.contains(&u.grid)))
        .collect();
    let parts = uses.iter().map(|u| u.reading.part.clone()).collect();
    for b in ask::batches(&doc, &own) {
        let some: Vec<&groups::Group> = b.iter().map(|i| own[*i]).collect();
        let r = ask::tables_request(Reader::Model, kind, &doc, &some, &parts)
            .map_err(|e| e.to_string())?;
        println!("{}\n", words_of(&r));
    }
    let lines = ask::lines(kind, &doc);
    if let Some(r) = ask::text_request(kind, &doc, &lines).map_err(|e| e.to_string())? {
        println!("{}", words_of(&r));
    }
    Ok(())
}

/// Every value of a pack by its path.
fn values(pack: &Pack) -> BTreeMap<String, Value> {
    let spec = pack.kind.spec();
    let mut out = BTreeMap::new();
    for (name, records) in &pack.parts {
        let Some(part) = spec.parts.get(name) else {
            continue;
        };
        for r in records {
            let key = sikkatu_vendor::take::key_of(part, r);
            out.extend(
                r.iter()
                    .map(|(f, v)| (read::path_of(name, &key, f), v.v.clone())),
            );
        }
    }
    out
}

fn live(args: &[String]) -> Result<i32, String> {
    let mut opts: BTreeMap<&str, &String> = BTreeMap::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let known = ["--config", "--profile", "--pdf", "--kind", "--compare"]
            .iter()
            .find(|k| *k == a);
        match (known, it.next()) {
            (Some(k), Some(v)) => opts.insert(k, v),
            _ => return Err(format!("{a}: not an option, or without its value")),
        };
    }
    let need = |k: &str| opts.get(k).copied().ok_or(format!("--live needs {k}"));
    let cfg = measured(need("--config")?, need("--profile")?)?;
    let kind: Kind = serde_json::from_value(json!(need("--kind")?)).map_err(|e| e.to_string())?;
    let out = crate::workspace_root().join("target/vendor-live");
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(out.join("document"));
    let pdf = PathBuf::from(need("--pdf")?);
    let p = project(&out, "document", &[&pdf], Some(&cfg))?;
    let file = pdf.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let (name, r) = ingest(&p, file, kind, None, "live")?;
    fs::write(
        out.join("result.json"),
        pretty(&r.result.unwrap_or(Value::Null)),
    )
    .map_err(|e| e.to_string())?;
    let text = text_of(&p.join("inputs/vendor").join(&name).join("pack.json"))?;
    let made = Pack::read(&text).map_err(|e| format!("{e:?}"))?;
    println!(
        "vendor-check: {name}, {} values -> target/vendor-live/",
        made.count()
    );
    let Some(other) = opts.get("--compare") else {
        return Ok(0);
    };
    let want = Pack::read(&text_of(Path::new(other))?).map_err(|e| format!("{other}: {e:?}"))?;
    let (made, want) = (values(&made), values(&want));
    let differ: Vec<&String> = want
        .iter()
        .filter(|(k, v)| made.get(*k) != Some(v))
        .map(|(k, _)| k)
        .collect();
    differ
        .iter()
        .take(60)
        .for_each(|k| println!("  {k}: {:?}", made.get(*k)));
    println!(
        "vendor-check: {} of {} values are alike",
        want.len() - differ.len(),
        want.len()
    );
    Ok(i32::from(!differ.is_empty()))
}

pub fn run(args: &[String]) -> i32 {
    let root = crate::workspace_root();
    let done = |r: Result<i32, String>| {
        r.unwrap_or_else(|e| {
            eprintln!("vendor-check: {e}");
            1
        })
    };
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--live", ..] => return done(live(&args[1..])),
        ["--ask", pdf, kind] => {
            let kind = serde_json::from_value(json!(kind)).map_err(|e| e.to_string());
            return done(
                kind.and_then(|k| print_questions(Path::new(pdf), k))
                    .map(|()| 0),
            );
        }
        ["--from", dir] => return done(remake(&root, Path::new(dir), None).map(|()| 0)),
        ["--from", dir, name] => {
            return done(remake(&root, Path::new(dir), Some(name)).map(|()| 0))
        }
        _ => {}
    }
    let (mut update, mut hand, mut only) = (false, false, None);
    for a in args {
        match a.as_str() {
            "--update" => update = true,
            "--hand" => hand = true,
            n if CASES.iter().any(|(c, _)| *c == n) => only = Some(n.to_string()),
            _ => {
                eprintln!("usage: cargo xtask vendor-check [viNN] [--update] [--hand]");
                eprintln!("       cargo xtask vendor-check --from DIR [NAME]");
                eprintln!("       cargo xtask vendor-check --ask PDF KIND");
                eprintln!("       cargo xtask vendor-check --live --config FILE --profile P --pdf PATH --kind KIND [--compare PACK]");
                return 2;
            }
        }
    }
    if (update || hand) && std::env::var_os("CI").is_some() {
        eprintln!("vendor-check: --update and --hand do not run in CI");
        return 2;
    }
    let mut failed = 0;
    let mut fail = |e: String| {
        eprintln!("vendor-check: {e}");
        failed += 1;
    };
    for (name, _) in CASES
        .iter()
        .filter(|(n, _)| only.as_deref().is_none_or(|o| o == *n))
    {
        if hand {
            if let Err(e) = record_hand(&root, name) {
                fail(e);
                continue;
            }
        }
        let (pack, review) = match golden(&root, name) {
            Ok(g) => g,
            Err(e) => {
                fail(e);
                continue;
            }
        };
        let own = dir(&root).join(name);
        let mut same = true;
        for (file, text) in [
            ("expected.pack.json", &pack),
            ("expected.review.json", &review),
        ] {
            let path = own.join(file);
            if update || hand {
                if let Err(e) = fs::write(&path, text) {
                    fail(format!("{}: {e}", path.display()));
                }
            } else if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
                fail(format!("{name} differs from tests/vendor/{name}/{file}"));
                same = false;
            }
        }
        if same {
            println!(
                "vendor-check: {name} {}",
                if update || hand { "written" } else { "matches" }
            );
        }
    }
    if only.is_none() {
        match midea_problems(&root) {
            Ok(all) if all.is_empty() => println!("vendor-check: the packs of Midea hold together"),
            Ok(all) => all.into_iter().for_each(&mut fail),
            Err(e) => fail(e),
        }
    }
    i32::from(failed > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that are the same for the same beginning.
    struct Dice(u64);

    impl Dice {
        fn below(&mut self, n: usize) -> usize {
            let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
            self.0 = next.wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as usize % n.max(1)
        }
    }

    /// What a reader has said of a table, with a slip in it: he leaves out what a row is or what
    /// all of them are, means the line beside, mixes up two names, or takes the table for another
    /// part, or its columns for its rows.
    fn slip(said: &mut Value, parts: &[&str], dice: &mut Dice) {
        let fields = said["fields"].as_array_mut().expect("the fields it names");
        let n = fields.len();
        let i = dice.below(n);
        match dice.below(8) {
            0 | 1 if n > 1 => drop(fields.remove(0)),
            2 if n > 1 => drop(fields.remove(i)),
            3 => {
                let text = fields[i].as_str().unwrap_or_default().to_string();
                let end = text.find(' ').expect("a line and a field");
                let line: usize = text[1..end].parse().expect("its number");
                fields[i] = json!(format!("{}{}{}", &text[..1], line + 1, &text[end..]));
            }
            4 => {
                let k = dice.below(n);
                let of = |f: &Value| {
                    let text = f.as_str().unwrap_or_default();
                    let (line, name) = text.split_once(' ').expect("a line and a field");
                    (line.to_string(), name.to_string())
                };
                let ((a, x), (b, y)) = (of(&fields[i]), of(&fields[k]));
                fields[i] = json!(format!("{a} {y}"));
                fields[k] = json!(format!("{b} {x}"));
            }
            5 => said["part"] = json!(parts[dice.below(parts.len())]),
            6 => {
                let rows = said["records"] == "rows";
                said["records"] = json!(if rows { "columns" } else { "rows" });
            }
            7 => said["all"] = json!([]),
            _ => {}
        }
    }

    /// The answers of a hand as a careless reader would give them.
    fn careless(hand: &Value, kind: Kind, dice: &mut Dice) -> Value {
        let mut out = hand.clone();
        if out["b"].is_null() {
            out["b"] = out["a"].clone();
        }
        let parts: Vec<&str> = kind.spec().parts.names().collect();
        for which in ["a", "b"] {
            let groups = out[which]
                .as_object_mut()
                .expect("the groups of the tables");
            for said in groups
                .values_mut()
                .filter_map(Value::as_array_mut)
                .flatten()
            {
                (0..2).for_each(|_| slip(said, &parts, dice));
            }
        }
        out
    }

    /// Reads the documents of a case with such answers, and settles by the first of the values
    /// that were read all that is in doubt: how much of that there was, if anything was read.
    fn settled(tmp: &Path, name: &str, docs: &[(&str, Kind)], seed: u64) -> Option<usize> {
        let own = dir(&crate::workspace_root()).join(name);
        let hand = json_of(&own.join("hand.json")).unwrap();
        let paths: Vec<PathBuf> = docs.iter().map(|(d, _)| own.join(d)).collect();
        let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        let p = project(tmp, &format!("{name}-{seed}"), &paths, None).unwrap();
        let local = p.join("inputs/local");
        fs::create_dir_all(&local).unwrap();
        let mut dice = Dice(seed);
        let mut pack: Option<String> = None;
        for (i, (doc, kind)) in docs.iter().enumerate() {
            let stand = stand_in(careless(&hand[i], *kind, &mut dice)).unwrap();
            fs::write(local.join("llm.json"), pretty(&profile(stand.port))).unwrap();
            match ingest(&p, doc, *kind, pack.as_deref(), "live") {
                Ok((made, _)) => pack = Some(made),
                Err(e) => assert!(e.contains("vendor-nothing"), "{name} {seed}: {e}"),
            }
        }
        let pack = pack?;
        let file = p.join("inputs/vendor").join(&pack);
        let whole = |when: &str| {
            let read = Pack::read(&text_of(&file.join("pack.json")).unwrap());
            read.unwrap_or_else(|e| panic!("{name} {seed} {when}: {e:?}"));
        };
        whole("read");
        let say = |op: &str, args: Value| {
            let mut c = call(op, args, &p, None);
            c.reason = Some("the page".to_string());
            let r = dispatch(&c, &env());
            assert!(r.ok, "{name} {seed} {}: {}", c.args, r.to_json());
        };
        let mut n = 0;
        loop {
            let review = json_of(&file.join("review.json")).unwrap();
            let open = review["open"].as_array().unwrap().first();
            let (path, value) = match (open, review["must"][0].as_str()) {
                (Some(i), _) => {
                    let sure = i["code"] != "vendor-range";
                    let v = &i["values"][0]["v"];
                    (i["path"].as_str().unwrap(), sure.then_some(v))
                }
                // What lacks the thing it is worth nothing without is no such thing.
                (None, Some(path)) => (path.rsplit_once('/').unwrap().0, None),
                (None, None) => break,
            };
            let args = json!({"pack": pack, "path": path, "value": value, "reason": "the page"});
            say("vendor.set", args);
            n += 1;
            assert!(n < 400, "{name} {seed}: it has no end");
        }
        whole("settled");
        say("vendor.confirm", json!({"pack": pack}));
        Some(n)
    }

    #[test]
    fn whatever_a_careless_reader_says_the_pack_opens_and_can_be_settled() {
        let tmp = TempDir::new("careless").unwrap();
        let mut all: Vec<usize> = Vec::new();
        for (name, docs) in CASES {
            all.extend((1..=4).filter_map(|seed| settled(tmp.path(), name, docs, seed)));
        }
        // Most of them say something, and something of it is in doubt.
        assert!(all.len() > 20, "{all:?}");
        assert!(all.iter().filter(|n| **n > 0).count() > 10, "{all:?}");
    }
}
