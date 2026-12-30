// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask verify-mutants [--update] [mNN ..]` (PR 5.8): whether the checks notice what they
//! are there for.
//!
//! A check that finds nothing says either that a house is good or that the check is blind. To tell
//! these apart good houses are damaged on purpose, as programs are to test their tests (mutation
//! testing: DeMillo, Lipton and Sayward 1978; Jia and Harman 2011), and `verify.all` is asked about
//! each of them.
//!
//! * `tests/mutants/mNN.json`: mistakes written down by hand, each with the errors it has to give,
//!   all of them and no others. A step of a path of its patch may be the id of an element instead
//!   of its place in a list (of a line of beams that of its first beam), so that a sample may change
//!   and the mistake stays the same. A mistake in
//!   the files of a run is made as if the program itself had made it: the files say that they are of
//!   this house, unless the sample is `stale`.
//! * `tests/mutants/seen.tsv`: every kind of load, of forces, of numbers of the design and of bars
//!   of the samples damaged in every way that matters, and how many of these the checks notice.
//!   A builder may be off by some millimetres (SP 70, table 5.10), and a bar that lies twice as
//!   far from its place is to be found; a lost bar and a thinner one always. What is not noticed is
//!   not all lost: a house may still hold every rule without a bar that was there for another
//!   reason. The numbers may not go down unnoticed.
//!
//! Exit code 1: a mistake gives other errors than it has to, its patch does not fit the sample,
//! there are fewer than thirty of them, or `seen.tsv` differs. `--update` writes `seen.tsv` anew,
//! never in CI. With names only these mistakes are tried.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_model::patch::apply_patch;
use sikkatu_model::rebar::{BarShape, Position, Rebar, Role};
use sikkatu_model::results::{scheme_hash, Results};
use sikkatu_model::{content_hash, from_json_str, Issue, Project, Real, Severity};
use sikkatu_verify::{
    rules_of, verify_text, Beside, CheckCtx, Input, Suite, BARS, DESIGN, RESULTS, WEIGHTS,
};

use crate::design::{designed, Designed};

/// Where the files are.
const DIR: &str = "tests/mutants";
const SEEN: &str = "tests/mutants/seen.tsv";
/// The mistakes written down by hand are at least so many.
const LEAST: usize = 30;
/// No more than so many places of a house are damaged in one way.
const MOST: usize = 8;
/// The houses every kind of thing is damaged in.
const HOUSES: [&str; 2] = ["house-a", "house-b"];

/// `tests/mutants/mNN.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutant {
    pub title: String,
    #[serde(default = "first")]
    pub house: String,
    /// By files: `project.json`, and of a run `results.json`, `modal.json`, `forces.json`,
    /// `design.json` and `rebar.json`. A house with nothing but its project damaged is looked at
    /// before its loads are built, or with `loads` before it is analysed.
    pub patch: BTreeMap<String, Value>,
    #[serde(default)]
    pub loads: bool,
    /// The files of the runs stay those of the house before.
    #[serde(default)]
    pub stale: bool,
    pub expect_errors: BTreeSet<String>,
    #[serde(default)]
    pub expect_warnings: BTreeSet<String>,
}

fn first() -> String {
    HOUSES[0].to_string()
}

/// The path with the ids in it as the places of these in their lists.
pub fn resolved(doc: &Value, path: &str) -> Result<String, String> {
    let mut at = doc;
    let mut out = String::new();
    let steps: Vec<&str> = path.split('/').skip(1).collect();
    for (n, step) in steps.iter().enumerate() {
        let last = n + 1 == steps.len();
        let place = match at {
            Value::Array(all) if step.parse::<usize>().is_err() && !(last && *step == "-") => {
                // A line of beams and a floor have the ids of their parts.
                let parts = ["/id", "/case", "/spans/0/id", "/slabs/0/id"];
                let named = |v: &Value| {
                    let of = |p: &&str| v.pointer(p).and_then(Value::as_str) == Some(step);
                    parts.iter().any(of)
                };
                let i = all.iter().position(named);
                i.ok_or(format!("{path}: no {step}"))?.to_string()
            }
            _ => step.to_string(),
        };
        out = format!("{out}/{place}");
        at = match at {
            Value::Array(all) => place.parse::<usize>().ok().and_then(|i| all.get(i)),
            other => other.get(place.as_str()),
        }
        .unwrap_or(&Value::Null);
    }
    Ok(out)
}

/// Applies a patch whose paths may have ids in them.
pub fn apply(doc: &mut Value, patch: &Value) -> Result<(), String> {
    for op in patch.as_array().ok_or("a patch is a list of operations")? {
        let mut op = op.clone();
        for key in ["path", "from"] {
            if let Some(path) = op[key].as_str() {
                op[key] = resolved(doc, path)?.into();
            }
        }
        apply_patch(doc, &json!([op]))?;
    }
    Ok(())
}

/// A finding: how bad it is, its code, and whose it is with what is told of it.
type Found = BTreeSet<(bool, String, String)>;

fn told(issues: &[Issue]) -> Found {
    let of = |i: &Issue| {
        let of = i.data.as_ref();
        let rule = of.and_then(|d| d.get("rule").or(d.get("check")));
        let whose = format!("{} {}", i.ids.join(" "), rule.unwrap_or(&Value::Null));
        (
            i.severity == Severity::Error,
            i.code.as_str().to_string(),
            whose,
        )
    };
    issues.iter().map(of).collect()
}

/// The findings of a house, of all the checks or of some.
fn asked(p: &Project, beside: Beside, checks: &[&str]) -> Result<Vec<Issue>, String> {
    let rules = rules_of(p).map_err(|e| format!("the rules do not load: {e:?}"))?;
    if checks.is_empty() {
        let run = Suite::standard().run_with(Input::Model(p), rules, None, beside);
        return Ok(run.issues());
    }
    let ctx = CheckCtx::new(p, rules, beside);
    let suite = Suite::standard().checks().iter();
    let own = suite.filter(|c| checks.contains(&c.id()));
    Ok(own.flat_map(|c| c.run(&ctx).issues).collect())
}

fn beside(d: &Designed) -> Beside<'_> {
    Beside {
        results: Some(&d.results),
        modal: Some(&d.modal),
        forces: Some(&d.forces),
        design: Some(&d.design),
        rebar: Some(&d.rebar),
        ..Beside::default()
    }
}

/// The files of the runs say that they are of the house `p` and of each other.
fn settled(d: &mut Designed) -> Result<(), String> {
    let of = d.p.meta.norm_package.as_str();
    let norms = sikkatu_norms::package(of).ok_or("no norm package")?;
    let of = scheme_hash(&d.p, norms.hash()).map_err(|e| e.to_string())?;
    d.results.scheme_hash = of.clone();
    d.modal.scheme_hash = of.clone();
    d.design.scheme_hash = of;
    d.rebar.design = content_hash(&d.design).map_err(|e| e.to_string())?;
    Ok(())
}

fn typed<T: serde::de::DeserializeOwned>(name: &str, v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("{name}: {e}"))
}

/// The codes of a damaged house: its errors and its warnings.
pub fn judged(root: &Path, good: &Designed, m: &Mutant) -> Result<[BTreeSet<String>; 2], String> {
    let codes = |issues: &[Issue]| {
        [true, false].map(|error| {
            let own = issues.iter();
            let own = own.filter(|i| (i.severity == Severity::Error) == error);
            own.map(|i| i.code.as_str().to_string()).collect()
        })
    };
    if !m.loads && m.patch.keys().all(|k| k == "project.json") {
        let path = root.join(format!("tests/fixtures/{}/project.json", m.house));
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()));
        let mut doc: Value = serde_json::from_str(&text?).map_err(|e| e.to_string())?;
        for patch in m.patch.values() {
            apply(&mut doc, patch)?;
        }
        let r = verify_text(&doc.to_string(), None).map_err(|e| format!("{e:?}"))?;
        return Ok(codes(&r.issues));
    }
    let mut d = good.clone();
    for (name, patch) in &m.patch {
        let e = |e: serde_json::Error| format!("{name}: {e}");
        let changed = |v: serde_json::Result<Value>| -> Result<Value, String> {
            let mut v = v.map_err(e)?;
            apply(&mut v, patch)?;
            Ok(v)
        };
        match name.as_str() {
            "project.json" => {
                let doc = changed(serde_json::to_value(&d.p))?;
                d.p = from_json_str(&doc.to_string()).map_err(|i| i.message)?;
            }
            "results.json" => d.results = typed(name, changed(serde_json::to_value(&d.results))?)?,
            "modal.json" => d.modal = typed(name, changed(serde_json::to_value(&d.modal))?)?,
            "forces.json" => d.forces = typed(name, changed(serde_json::to_value(&d.forces))?)?,
            "design.json" => d.design = typed(name, changed(serde_json::to_value(&d.design))?)?,
            "rebar.json" => d.rebar = typed(name, changed(serde_json::to_value(&d.rebar))?)?,
            _ => return Err(format!("{name}: no such file")),
        }
    }
    if m.loads {
        return Ok(codes(&asked(&d.p, Beside::default(), &[])?));
    }
    if !m.stale {
        settled(&mut d)?;
    }
    Ok(codes(&asked(&d.p, beside(&d), &[])?))
}

/// The mistakes written down by hand, by their names.
pub fn written(root: &Path) -> Result<BTreeMap<String, Mutant>, String> {
    let dir = std::fs::read_dir(root.join(DIR)).map_err(|e| format!("{DIR}: {e}"))?;
    let mut out = BTreeMap::new();
    for e in dir {
        let path = e.map_err(|e| e.to_string())?.path();
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("");
        if path.extension().is_some_and(|x| x == "json") {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
            let of = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
            out.insert(name.to_string(), of);
        }
    }
    Ok(out)
}

/// Does `n` pieces of work with as many threads as there are cores, the answers in order.
fn at_once<T: Send>(n: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, T)>> = Mutex::new(Vec::new());
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..cores {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let done = work(i);
                if let Ok(mut out) = out.lock() {
                    out.push((i, done));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap_or_default();
    out.sort_by_key(|o| o.0);
    out.into_iter().map(|o| o.1).collect()
}

/// A way to damage a house: what it is called, and the place `i` of it.
struct Way<'d> {
    what: String,
    how: String,
    /// The checks that are to notice it.
    checks: &'static [&'static str],
    /// How many places there are.
    n: usize,
    /// The house with the place `i` damaged; none where that is not to be done.
    damage: Box<dyn Fn(usize) -> Option<Designed> + Sync + 'd>,
}

/// What a number, or a thing, of a file becomes.
#[derive(Clone, Copy)]
enum Change {
    Times(f64),
    /// The next thinner bar of the shops.
    Thinner,
    /// One less.
    Fewer,
    Lost,
}

const BARS_MM: [i64; 10] = [6, 8, 9, 10, 12, 16, 20, 25, 28, 32];

fn thinner(d: i64) -> Option<i64> {
    let i = BARS_MM.iter().position(|b| *b == d)?;
    i.checked_sub(1).map(|i| BARS_MM[i])
}

/// Every place of `doc` a pattern names: `*` is each element of a list.
fn places(doc: &Value, pattern: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for step in pattern.split('/').skip(1) {
        let mut next = Vec::new();
        for p in &out {
            match (step, doc.pointer(p)) {
                ("*", Some(Value::Array(all))) => {
                    next.extend((0..all.len()).map(|i| format!("{p}/{i}")));
                }
                (_, Some(Value::Object(o))) if o.get(step).is_some_and(|v| !v.is_null()) => {
                    next.push(format!("{p}/{step}"));
                }
                _ => {}
            }
        }
        out = next;
    }
    out
}

/// The document with the place changed; none where there is nothing to change.
fn changed(doc: &Value, place: &str, by: Change) -> Option<Value> {
    let mut out = doc.clone();
    let had = doc.pointer(place)?;
    let whole = had.is_i64() || had.is_u64();
    let to = match by {
        Change::Times(k) => {
            let v = had.as_f64()? * k;
            if whole {
                json!(v.round() as i64)
            } else {
                json!((v * 1000.0).round() / 1000.0)
            }
        }
        Change::Thinner => json!(thinner(had.as_i64()?)?),
        Change::Fewer => json!(had.as_i64()?.checked_sub(1)?),
        Change::Lost => {
            let (up, last) = place.rsplit_once('/')?;
            match out.pointer_mut(up)? {
                Value::Array(all) => {
                    all.remove(last.parse().ok()?);
                }
                Value::Object(o) => {
                    o.remove(last)?;
                }
                _ => return None,
            }
            return Some(out);
        }
    };
    if &to == had {
        return None;
    }
    *out.pointer_mut(place)? = to;
    Some(out)
}

/// `MOST` of `n` places, evenly.
fn some(n: usize) -> Vec<usize> {
    let step = (n as f64 / MOST as f64).max(1.0);
    let of = (0..MOST).map(|i| (i as f64 * step) as usize);
    of.filter(|i| *i < n).collect()
}

/// The numbers of the results that are damaged, and those of the design: what is told of them,
/// where they are, and how each is changed.
const RESULTS_OF: [(&str, &str, Change); 12] = [
    ("pile, its load", "/piles/*/kn", Change::Times(0.8)),
    ("pile, its load", "/piles/*", Change::Lost),
    ("column, its load", "/columns/*/foot_kn", Change::Times(0.8)),
    (
        "column, its moment",
        "/columns/*/along_x_knm",
        Change::Times(0.8),
    ),
    (
        "column, its moment",
        "/columns/*/along_y_knm",
        Change::Times(0.8),
    ),
    ("column", "/columns/*", Change::Lost),
    (
        "beam, its moment",
        "/beams/*/bottom_knm",
        Change::Times(0.8),
    ),
    ("beam, its shear", "/beams/*/shear_kn", Change::Times(0.8)),
    ("beam", "/beams/*", Change::Lost),
    (
        "slab, its moment",
        "/slabs/*/bottom_knm_m/x",
        Change::Times(0.8),
    ),
    ("slab", "/slabs/*", Change::Lost),
    (
        "case, what the piles give back",
        "/balance/*/piles_kn",
        Change::Times(0.95),
    ),
];

const DESIGN_OF: [(&str, &str, Change); 26] = [
    ("column, its bars", "/columns/*/bars/d_mm", Change::Thinner),
    (
        "column, its stirrups",
        "/columns/*/step_mm",
        Change::Times(1.5),
    ),
    (
        "column, what is said",
        "/columns/*/used",
        Change::Times(0.5),
    ),
    (
        "column, what is said of shear",
        "/columns/*/shear",
        Change::Times(0.5),
    ),
    ("column", "/columns/*", Change::Lost),
    (
        "beam, its lower bars",
        "/lines/*/bottom_d_mm",
        Change::Thinner,
    ),
    ("beam, its upper bars", "/lines/*/top_d_mm", Change::Thinner),
    (
        "beam, more bars below",
        "/lines/*/spans/*/more",
        Change::Lost,
    ),
    (
        "beam, more bars above",
        "/lines/*/supports/*/more",
        Change::Lost,
    ),
    (
        "beam, its stirrups",
        "/lines/*/spans/*/ties/near_mm",
        Change::Times(1.5),
    ),
    (
        "beam, what is said below",
        "/lines/*/spans/*/bottom/used",
        Change::Times(0.5),
    ),
    (
        "beam, what is said above",
        "/lines/*/spans/*/top/*/used",
        Change::Times(0.5),
    ),
    (
        "beam, what is said of shear",
        "/lines/*/spans/*/ties/used",
        Change::Times(0.5),
    ),
    ("beam", "/lines/*", Change::Lost),
    ("slab, its net", "/plates/*/d_mm", Change::Thinner),
    ("slab, its net", "/plates/*/step_mm", Change::Times(1.5)),
    ("slab, more bars", "/plates/*/more/*", Change::Lost),
    (
        "slab, what is said below",
        "/plates/*/slabs/*/bottom/*/used",
        Change::Times(0.5),
    ),
    (
        "slab, what is said above",
        "/plates/*/slabs/*/top/*/used",
        Change::Times(0.5),
    ),
    ("stair, its bars", "/flights/*/step_mm", Change::Times(1.5)),
    ("stair, what is said", "/flights/*/used", Change::Times(0.5)),
    ("cap, its bars", "/caps/*/d_mm", Change::Thinner),
    ("cap, its bars", "/caps/*/n/0", Change::Fewer),
    ("cap, what is said", "/caps/*/used", Change::Times(0.5)),
    ("cap", "/caps/*", Change::Lost),
    ("pile, what is said", "/piles/*/used", Change::Times(0.5)),
];

impl Change {
    fn word(self) -> String {
        match self {
            Change::Times(k) if k > 1.0 => format!("x{k}"),
            Change::Times(k) => format!("x{k}"),
            Change::Thinner => "thinner".into(),
            Change::Fewer => "one-less".into(),
            Change::Lost => "lost".into(),
        }
    }
}

/// A load made so many times as large.
fn times(l: &Value, k: f64) -> Value {
    let of = |v: &Value| json!((v.as_f64().unwrap_or(0.0) * k * 1000.0).round() / 1000.0);
    let mut out = l.clone();
    for key in ["kpa", "kn_m", "kn"] {
        match &l[key] {
            Value::Array(all) => out[key] = all.iter().map(of).collect(),
            v if v.is_number() => out[key] = of(v),
            _ => {}
        }
    }
    out
}

/// A load 500 mm farther along X.
fn moved(l: &Value) -> Value {
    let by = |v: &Value| match v.as_array().map(|a| &a[..]) {
        Some([x, y]) => json!([x.as_i64().unwrap_or(0) + 500, y]),
        _ => v.clone(),
    };
    let mut out = l.clone();
    for key in ["a", "b", "at"] {
        if l[key].is_array() {
            out[key] = by(&l[key]);
        }
    }
    if let Value::Array(all) = &l["contour"] {
        out["contour"] = all.iter().map(by).collect();
    }
    out
}

/// The loads of a house by what they are, each left out, made less and more, and moved.
fn of_loads(good: &Designed) -> Vec<Way<'_>> {
    let mut by: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
    for (i, c) in good.p.loads.cases.iter().enumerate() {
        for (j, l) in c.loads.iter().enumerate() {
            let what = serde_json::to_value(l.what()).unwrap_or_default();
            let what = what.as_str().unwrap_or("").to_string();
            by.entry(what).or_default().push((i, j));
        }
    }
    type Of = fn(&Value) -> Value;
    let ways: [(&str, Option<Of>); 4] = [
        ("lost", None),
        ("x0.8", Some(|l| times(l, 0.8))),
        ("x1.25", Some(|l| times(l, 1.25))),
        ("aside-500", Some(moved)),
    ];
    let mut out: Vec<Way> = Vec::new();
    for (how, of) in ways {
        for (what, all) in &by {
            let all = all.clone();
            out.push(Way {
                what: format!("load, {what}"),
                how: how.to_string(),
                checks: &[WEIGHTS],
                n: all.len(),
                damage: Box::new(move |k| {
                    let (i, j) = all[k];
                    let mut d = good.clone();
                    let case = &mut d.p.loads.cases[i];
                    match of {
                        None => {
                            case.loads.remove(j);
                        }
                        Some(f) => {
                            let v = serde_json::to_value(&case.loads[j]).ok()?;
                            case.loads[j] = serde_json::from_value(f(&v)).ok()?;
                        }
                    }
                    // The program would have added them up.
                    let kn: f64 = case.loads.iter().map(|l| l.kn()).sum();
                    case.total_kn = Real((kn * 10.0).round() / 10.0);
                    Some(d)
                }),
            });
        }
    }
    out
}

/// The numbers of the results, of the forces and of the design.
fn of_numbers(good: &Designed) -> Result<Vec<Way<'_>>, String> {
    let results = serde_json::to_value(&good.results).map_err(|e| e.to_string())?;
    let design = serde_json::to_value(&good.design).map_err(|e| e.to_string())?;
    let mut out: Vec<Way> = Vec::new();
    for (what, pattern, by) in RESULTS_OF {
        let (all, doc) = (places(&results, pattern), results.clone());
        out.push(Way {
            what: format!("result, {what}"),
            how: by.word(),
            checks: &[RESULTS],
            n: all.len(),
            damage: Box::new(move |k| {
                let v = changed(&doc, &all[k], by)?;
                let results: Results = serde_json::from_value(v).ok()?;
                Some(Designed {
                    results,
                    ..good.clone()
                })
            }),
        });
    }
    for (what, pattern, by) in DESIGN_OF {
        let (all, doc) = (places(&design, pattern), design.clone());
        out.push(Way {
            what: format!("design, {what}"),
            how: by.word(),
            checks: &[DESIGN],
            n: all.len(),
            damage: Box::new(move |k| {
                let mut d = good.clone();
                d.design = serde_json::from_value(changed(&doc, &all[k], by)?).ok()?;
                Some(d)
            }),
        });
    }
    Ok(out)
}

/// How a set of bars is damaged.
#[derive(Clone, Copy)]
enum Bar {
    /// One of its bars is not there: the first, one in the middle, the last.
    Lost(usize),
    Thinner,
    /// All of them moved along an axis of the house, mm.
    Moved(usize, f64),
    /// One in the middle moved along their row, mm.
    Aside(f64),
    /// An end, the first or the last, shorter by so much, mm.
    Short(usize, f64),
    /// The first leg is not bent.
    NoLeg,
    UpsideDown,
}

impl Bar {
    const ALL: [Bar; 13] = [
        Bar::Lost(0),
        Bar::Lost(1),
        Bar::Lost(2),
        Bar::Thinner,
        Bar::Moved(2, 30.0),
        Bar::Moved(2, -30.0),
        Bar::Moved(0, 60.0),
        Bar::Moved(1, 60.0),
        Bar::Aside(100.0),
        Bar::Short(0, 200.0),
        Bar::Short(1, 200.0),
        Bar::NoLeg,
        Bar::UpsideDown,
    ];

    fn word(self) -> String {
        match self {
            Bar::Lost(k) => ["lost-first", "lost-middle", "lost-last"][k].into(),
            Bar::Thinner => "thinner".into(),
            Bar::Moved(k, by) => {
                let sign = if by > 0.0 { "+" } else { "" };
                format!("moved-{}{sign}{by}", ["x", "y", "z"][k])
            }
            Bar::Aside(by) => format!("one-aside-{by}"),
            Bar::Short(end, by) => format!("{}-short-{by}", ["start", "end"][end]),
            Bar::NoLeg => "no-leg".into(),
            Bar::UpsideDown => "upside-down".into(),
        }
    }

    /// The bars of a house with the set `i` damaged.
    fn done(self, r: &Rebar, i: usize) -> Option<Rebar> {
        let mut out = r.clone();
        let set = &mut out.sets[i];
        let bent = |change: &dyn Fn(&mut Position) -> Option<()>| -> Option<Position> {
            let mut p = r.position(r.sets[i].pos)?.clone();
            change(&mut p)?;
            p.pos = r.positions.len() as u32 + 1;
            Some(p)
        };
        let new = match self {
            Bar::Lost(k) => {
                let n = set.places_mm.len();
                if n <= k {
                    return None;
                }
                set.places_mm.remove([0, n / 2, n - 1][k]);
                if set.places_mm.is_empty() {
                    out.sets.remove(i);
                }
                return Some(out);
            }
            Bar::Moved(k, by) => {
                set.at_mm[k] = Real(set.at_mm[k].0 + by);
                return Some(out);
            }
            Bar::Aside(by) => {
                let k = set.places_mm.len() / 2;
                if set.places_mm.len() < 3 {
                    return None;
                }
                set.places_mm[k] = Real(set.places_mm[k].0 + by);
                return Some(out);
            }
            Bar::UpsideDown => {
                if r.position(r.sets[i].pos)?.axis_mm.len() < 3 {
                    return None;
                }
                set.y = set.y.map(|v| Real(-v.0));
                return Some(out);
            }
            Bar::Thinner => bent(&|p| {
                p.d_mm = thinner(p.d_mm)?;
                Some(())
            })?,
            Bar::Short(end, by) => bent(&|p| {
                let n = p.axis_mm.len();
                let (e, b) = if end == 0 { (0, 1) } else { (n - 1, n - 2) };
                let way = [0, 1, 2].map(|k| p.axis_mm[b][k].0 - p.axis_mm[e][k].0);
                let long = way.iter().map(|v| v * v).sum::<f64>().sqrt();
                if long < by + 30.0 {
                    return None;
                }
                p.axis_mm[e] = [0, 1, 2].map(|k| Real(p.axis_mm[e][k].0 + way[k] / long * by));
                Some(())
            })?,
            Bar::NoLeg => bent(&|p| {
                if p.axis_mm.len() < 3 || p.shape == BarShape::Ring {
                    return None;
                }
                p.axis_mm.remove(0);
                Some(())
            })?,
        };
        set.pos = new.pos;
        out.positions.push(new);
        Some(out)
    }
}

/// The bars of a house by what they are there for.
fn of_bars(good: &Designed) -> Vec<Way<'_>> {
    let mut by: BTreeMap<Role, Vec<usize>> = BTreeMap::new();
    for (i, s) in good.rebar.sets.iter().enumerate() {
        by.entry(s.role).or_default().push(i);
    }
    let mut out: Vec<Way> = Vec::new();
    for how in Bar::ALL {
        for (role, sets) in &by {
            let sets = sets.clone();
            let role = serde_json::to_value(role).unwrap_or_default();
            out.push(Way {
                what: format!("bar, {}", role.as_str().unwrap_or("")),
                how: how.word(),
                checks: &[BARS],
                n: sets.len(),
                damage: Box::new(move |k| {
                    let rebar = how.done(&good.rebar, sets[k])?;
                    Some(Designed {
                        rebar,
                        ..good.clone()
                    })
                }),
            });
        }
    }
    out
}

/// One row of `seen.tsv`: how many of the damages of a kind are noticed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub house: String,
    pub what: String,
    pub how: String,
    pub seen: usize,
    pub of: usize,
}

/// What the checks notice in a house.
fn swept(good: &Designed, house: &str) -> Result<Vec<Row>, String> {
    let mut ways = of_loads(good);
    ways.extend(of_numbers(good)?);
    ways.extend(of_bars(good));
    // What the numbers of the list say of each other is not what is asked here.
    let look = |d: &Designed, checks: &[&str]| -> Result<Found, String> {
        let mut found = told(&asked(&d.p, beside(d), checks)?);
        found.retain(|(_, _, whose)| !whose.ends_with("\"list\""));
        Ok(found)
    };
    let mut clean: BTreeMap<&str, Found> = BTreeMap::new();
    for w in &ways {
        for c in w.checks {
            if !clean.contains_key(c) {
                clean.insert(c, look(good, &[c])?);
            }
        }
    }
    let work: Vec<(usize, usize)> = ways
        .iter()
        .enumerate()
        .flat_map(|(w, way)| some(way.n).into_iter().map(move |i| (w, i)))
        .collect();
    let done = at_once(work.len(), |k| -> Result<Option<bool>, String> {
        let (w, i) = work[k];
        let Some(mut d) = (ways[w].damage)(i) else {
            return Ok(None);
        };
        settled(&mut d)?;
        let mut new = false;
        for c in ways[w].checks {
            new |= look(&d, &[c])?.iter().any(|f| !clean[c].contains(f));
        }
        Ok(Some(new))
    });
    let mut out: Vec<Row> = Vec::new();
    for ((w, _), seen) in work.iter().zip(done) {
        let Some(seen) = seen? else {
            continue;
        };
        let way = &ways[*w];
        let same = |r: &&mut Row| r.what == way.what && r.how == way.how;
        match out.iter_mut().find(same) {
            Some(r) => {
                r.of += 1;
                r.seen += usize::from(seen);
            }
            None => out.push(Row {
                house: house.to_string(),
                what: way.what.clone(),
                how: way.how.clone(),
                seen: usize::from(seen),
                of: 1,
            }),
        }
    }
    Ok(out)
}

/// The text of `seen.tsv`.
fn table(rows: &[Row]) -> String {
    let mut out = String::from("house\twhat\thow\tseen\tof\n");
    for r in rows {
        let line = [&r.house, &r.what, &r.how].map(String::as_str).join("\t");
        out.push_str(&format!("{line}\t{}\t{}\n", r.seen, r.of));
    }
    out
}

/// Tries the mistakes written down by hand: how many do not give what they have to.
fn tried(
    root: &Path,
    only: &[String],
    houses: &BTreeMap<String, Designed>,
) -> Result<usize, String> {
    let all = written(root)?;
    let mut wrong = 0;
    let list: Vec<(&String, &Mutant)> = all
        .iter()
        .filter(|(n, _)| only.is_empty() || only.contains(n))
        .collect();
    let done = at_once(list.len(), |i| {
        let m = list[i].1;
        let good = houses.get(&m.house);
        good.ok_or(format!("{}: no such house", m.house))
            .and_then(|good| judged(root, good, m))
    });
    for ((name, m), got) in list.into_iter().zip(done) {
        let words = |s: &BTreeSet<String>| s.iter().cloned().collect::<Vec<_>>().join(", ");
        match got {
            Ok([errors, warnings]) => {
                let good = errors == m.expect_errors && m.expect_warnings.is_subset(&warnings);
                let word = if good { "ok" } else { "WRONG" };
                println!("{name} {word}: {}: {}", m.title, words(&errors));
                if !good {
                    wrong += 1;
                    println!("    errors have to be: {}", words(&m.expect_errors));
                    let want = words(&m.expect_warnings);
                    println!(
                        "    warnings: {}; have to be there: {want}",
                        words(&warnings)
                    );
                }
            }
            Err(e) => {
                wrong += 1;
                println!("{name} WRONG: {}: {e}", m.title);
            }
        }
    }
    if only.is_empty() && all.len() < LEAST {
        println!(
            "only {} mistakes in {DIR}/, and {LEAST} are needed",
            all.len()
        );
        wrong += 1;
    }
    Ok(wrong)
}

fn doing(root: &Path, update: bool, only: &[String]) -> Result<bool, String> {
    let mut houses = BTreeMap::new();
    for h in HOUSES {
        houses.insert(h.to_string(), designed(root, h)?);
    }
    let wrong = tried(root, only, &houses)?;
    if wrong > 0 {
        println!("verify-mutants: {wrong} mistakes do not give what they have to");
    }
    if !only.is_empty() {
        return Ok(wrong == 0);
    }
    let mut rows = Vec::new();
    for (name, good) in &houses {
        rows.extend(swept(good, name)?);
    }
    let text = table(&rows);
    let (seen, of) = rows.iter().fold((0, 0), |s, r| (s.0 + r.seen, s.1 + r.of));
    println!("verify-mutants: {seen} of {of} damages are noticed");
    let path = root.join(SEEN);
    if update {
        std::fs::write(&path, text).map_err(|e| format!("{SEEN}: {e}"))?;
        println!("verify-mutants: wrote {SEEN}");
        return Ok(wrong == 0);
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    let had: BTreeSet<&str> = kept.lines().collect();
    let now: BTreeSet<&str> = text.lines().collect();
    if had == now {
        return Ok(wrong == 0);
    }
    println!("verify-mutants: what is noticed differs from {SEEN}:");
    had.difference(&now).for_each(|l| println!("  - {l}"));
    now.difference(&had).for_each(|l| println!("  + {l}"));
    Ok(false)
}

pub fn run(args: &[String]) -> i32 {
    let update = args.iter().any(|a| a == "--update");
    let only: Vec<String> = args.iter().filter(|a| *a != "--update").cloned().collect();
    if only.iter().any(|a| a.starts_with('-')) || (update && !only.is_empty()) {
        eprintln!("usage: cargo xtask verify-mutants [--update] [mNN ..]");
        return 2;
    }
    if update && std::env::var_os("CI").is_some() {
        eprintln!("verify-mutants: --update does not run in CI");
        return 2;
    }
    match doing(&crate::workspace_root(), update, &only) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            eprintln!("verify-mutants: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_may_name_an_element() {
        let doc =
            json!({"piles": [{"id": "pil-1", "kn": 1}, {"id": "pil-2", "kn": 2}], "n": [5, 6]});
        let of = |p: &str| resolved(&doc, p).unwrap();
        assert_eq!(of("/piles/pil-2/kn"), "/piles/1/kn");
        assert_eq!(of("/piles/0/kn"), "/piles/0/kn");
        assert_eq!(of("/n/1"), "/n/1");
        assert_eq!(of("/piles/-"), "/piles/-");
        assert!(resolved(&doc, "/piles/pil-9").is_err());
        let mut doc = doc;
        let patch = json!([
            {"op": "remove", "path": "/piles/pil-1"},
            {"op": "replace", "path": "/piles/pil-2/kn", "value": 7}
        ]);
        apply(&mut doc, &patch).unwrap();
        assert_eq!(doc["piles"], json!([{"id": "pil-2", "kn": 7}]));
    }

    #[test]
    fn places_of_a_pattern_and_what_becomes_of_them() {
        let doc = json!({"a": [{"d": 12, "u": 0.5}, {"d": 6, "u": 0.25}, {"u": 0.0}]});
        let d = places(&doc, "/a/*/d");
        assert_eq!(d, ["/a/0/d", "/a/1/d"]);
        assert_eq!(
            changed(&doc, &d[0], Change::Thinner).unwrap()["a"][0]["d"],
            10
        );
        assert_eq!(changed(&doc, &d[1], Change::Thinner), None);
        let u = places(&doc, "/a/*/u");
        assert_eq!(
            changed(&doc, &u[0], Change::Times(0.5)).unwrap()["a"][0]["u"],
            0.25
        );
        assert_eq!(changed(&doc, &u[2], Change::Times(0.5)), None);
        let less = changed(&doc, "/a/1", Change::Lost).unwrap();
        assert_eq!(less["a"].as_array().unwrap().len(), 2);
        assert_eq!(some(3), [0, 1, 2]);
        assert_eq!(some(1200)[7], 1050);
    }
}
