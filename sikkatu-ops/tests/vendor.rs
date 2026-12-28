// SPDX-License-Identifier: AGPL-3.0-or-later
//! The makers' data through `dispatch` (PR 8.3): documents read into packs, packs shown,
//! confirmed and put right, and what of that an agent may do.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sikkatu_model::mep::basis;
use sikkatu_model::{from_json_str, Project, Timestamp, Uuid};
use sikkatu_ops::journal::Journal;
use sikkatu_ops::{dispatch, packs, Actor, Call, Channel, Env, Reply, Store};
use sikkatu_vendor::pack::{Pack, Status};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn call(op: &str, args: Value, project: &Path) -> Call {
    let mut c = Call::new(op);
    c.args = args;
    c.project = Some(project.display().to_string());
    c.reason = Some("test".into());
    c.llm = Some("off".into());
    c
}

fn send(c: &Call, actor: Actor) -> Reply {
    let mut e = Env::new(actor, Channel::Cli);
    e.uuid = || Uuid::parse("00000000-0000-4000-8000-000000000083").map_err(|e| e.to_string());
    e.clock = || Timestamp::parse("2026-03-01T00:00:00Z").unwrap();
    dispatch(c, &e)
}

fn run(op: &str, args: Value, project: &Path) -> Reply {
    send(&call(op, args, project), Actor::User)
}

fn ok(op: &str, args: Value, project: &Path) -> Value {
    let r = run(op, args, project);
    assert!(r.ok, "{}", r.to_json());
    r.result.unwrap()
}

/// The code of a refusal, its reason and the field it is about.
fn refused(r: &Reply) -> [String; 3] {
    let e = r.error.as_ref().expect("a refusal");
    let of = |key: &str| {
        e.data
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    [e.code.as_str().to_string(), of("reason"), of("path")]
}

/// `house-a` as a project of its own.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let text = fs::read_to_string(repo().join("tests/fixtures/house-a/project.json")).unwrap();
    Store::create(dir.path(), &from_json_str(&text).unwrap()).unwrap();
    dir
}

fn model(dir: &Path) -> Project {
    from_json_str(&fs::read_to_string(dir.join("project.json")).unwrap()).unwrap()
}

fn pack(dir: &Path, name: &str) -> Pack {
    let path = dir.join("inputs/vendor").join(name).join("pack.json");
    Pack::read(&fs::read_to_string(path).unwrap()).unwrap()
}

/// Every file of a project and its bytes, but for those the program notes for itself.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut rest = vec![dir.to_path_buf()];
    while let Some(d) = rest.pop() {
        for e in fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                rest.push(p);
            } else {
                out.insert(
                    p.strip_prefix(dir).unwrap().to_path_buf(),
                    fs::read(&p).unwrap(),
                );
            }
        }
    }
    out.retain(|p, _| !p.starts_with(".cache") && !p.ends_with(".lock"));
    out
}

/// The call that reads the document `doc` of a case of `tests/vendor/` with its recorded answers.
fn reading(case: &str, doc: &str, kind: &str, to: Option<&str>, p: &Path) -> Call {
    let own = repo().join("tests/vendor").join(case);
    fs::create_dir_all(p.join("inputs/vendor")).unwrap();
    fs::copy(own.join(doc), p.join("inputs/vendor").join(doc)).unwrap();
    let mut args = json!({"file": format!("inputs/vendor/{doc}"), "kind": kind});
    if let Some(to) = to {
        args["pack"] = json!(to);
    }
    let mut c = call("vendor.ingest", args, p);
    c.llm = Some(format!(
        "replay:{}",
        own.join("ingest.replay.json").display()
    ));
    c
}

/// A confirmed pack read from a manual, as it is imported.
fn import(name: &str, p: &Path) -> Value {
    let from = repo()
        .join("tests/vendor/midea")
        .join(format!("{name}.pack.json"));
    fs::create_dir_all(p.join("inputs")).unwrap();
    fs::copy(from, p.join("inputs/pack.json")).unwrap();
    ok("vendor.import", json!({"file": "inputs/pack.json"}), p)
}

const HYDRO: &str = "midea-smk-d140hhn1-3-vrf-hydro";
const UNITS: &str = "nordvik-hr-t-vrf-outdoor";

#[test]
fn vendor_a_document_is_read_into_a_draft() {
    let d = project();
    let p = d.path();
    let before = model(p);
    let c = reading("vi01", "doc.pdf", "vrf-outdoor", None, p);
    // A dry run says the same and writes nothing.
    let mut dry = c.clone();
    dry.dry_run = true;
    let was = files(p);
    let told = send(&dry, Actor::Agent);
    assert!(told.ok, "{}", told.to_json());
    let kept = |f: &BTreeMap<PathBuf, Vec<u8>>| -> Vec<PathBuf> {
        let own = f
            .keys()
            .filter(|k| !k.starts_with("inputs/blobs") && !k.ends_with("llm.jsonl"));
        own.cloned().collect()
    };
    assert_eq!(kept(&files(p)), kept(&was));
    // An agent may read a document: nothing of it counts before a person has looked.
    let r = send(&c, Actor::Agent);
    assert!(r.ok, "{}", r.to_json());
    let v = r.result.unwrap();
    assert_eq!(v["pack"], UNITS);
    assert_eq!(v["status"], "draft");
    assert_eq!(v["maker"], "NORDVIK");
    assert_eq!(v["records"]["items"], 3);
    assert_eq!(v["records"]["length"], 5);
    assert_eq!(v["review"]["open"], 0);
    assert_eq!(v["review"]["need"], json!(["cooling"]));
    assert_eq!(v["settled"], true);
    assert_eq!(told.result.unwrap()["sha256"], v["sha256"]);
    let own = pack(p, UNITS);
    assert_eq!(own.status, Status::Draft);
    assert_eq!(own.sources[0].edition.as_deref(), Some("2026-01 V1"));
    assert_eq!(v["sha256"], json!(own.sha256()));
    // The house is what it was; the journal has the document and no number of it.
    assert_eq!(model(p).mep, before.mep);
    let lines = Journal::new(p).lines().unwrap();
    let last = lines.last().unwrap();
    assert_eq!((&last.op[..], &last.before), ("vendor.ingest", &last.after));
    assert!(last.args["blob"].is_string(), "{}", last.args);
    // The same document once more is the same pack, not another.
    let again = send(&c, Actor::User).result.unwrap();
    assert_eq!(again["pack"], UNITS);
    let all = ok("vendor.list", json!({}), p);
    assert_eq!(all["packs"].as_array().unwrap().len(), 1);
    assert_eq!(all["packs"][0]["in_project"], false);
    // Without a model nobody says what the document is.
    let mut off = c;
    off.llm = Some("off".into());
    assert_eq!(refused(&send(&off, Actor::User))[0], "llm-off");
}

#[test]
fn vendor_a_person_alone_confirms_and_changes() {
    let d = project();
    let p = d.path();
    import(HYDRO, p);
    let path = format!("items/SMK-D140HHN1-3/{}", "heat_kw");
    let set = json!({"pack": HYDRO, "path": path, "value": 14.5, "reason": "page 7"});
    for (op, args) in [
        ("vendor.confirm", json!({"pack": HYDRO})),
        ("vendor.set", set.clone()),
    ] {
        let r = send(&call(op, args, p), Actor::Agent);
        assert_eq!(r.error.unwrap().code.as_str(), "gate-blocked", "{op}");
    }
    // A pack that is not settled is not confirmed: the answer names what is left.
    let c = reading("vi05", "doc.pdf", "tank", None, p);
    let tank = send(&c, Actor::User).result.unwrap()["pack"].clone();
    let r = run("vendor.confirm", json!({"pack": tank}), p);
    assert_eq!(refused(&r)[1], "vendor-unsettled");
    let e = r.error.unwrap();
    assert_eq!(e.data["paths"][0], "items/AQ-200HP/coil_m2");
    assert_eq!(e.issues[0].code.as_str(), "vendor-incomplete");
    // The other one is, and the house refers to it by its hash.
    assert!(model(p).mep.inputs.packs.is_empty());
    let v = ok("vendor.confirm", json!({"pack": HYDRO}), p);
    let own = pack(p, HYDRO);
    assert_eq!(
        (own.status, v["sha256"].clone()),
        (Status::Confirmed, json!(own.sha256()))
    );
    let packs = model(p).mep.inputs.packs;
    assert_eq!(
        (packs[0].pack.as_str(), &packs[0].sha256),
        (HYDRO, &own.sha256())
    );
    let all = ok("vendor.list", json!({}), p);
    let row = all["packs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["pack"] == HYDRO)
        .unwrap();
    assert_eq!(
        (row["in_project"].clone(), row["same"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(row["confirmed_by"], "user");
    // A change needs its reason and a place there is, and a value that can be.
    let with = |key: &str, v: Value| {
        let mut a = set.clone();
        a[key] = v;
        refused(&run("vendor.set", a, p))
    };
    assert_eq!(
        with("reason", json!("  ")),
        ["bad-args", "arg-missing", "/reason"]
    );
    assert_eq!(
        with("path", json!("items/SMK-D140HHN1-3/colour"))[1..],
        ["vendor-path", "/path"]
    );
    assert_eq!(with("value", json!(14500))[1..], ["vendor-value", "/value"]);
    assert_eq!(
        with("pack", json!("other"))[1..],
        ["vendor-pack-missing", "/pack"]
    );
    // It keeps what was there, and nobody has confirmed the pack as it is now.
    ok("vendor.set", set, p);
    let own = pack(p, HYDRO);
    assert_eq!((own.status, own.confirmed.is_none()), (Status::Draft, true));
    assert_eq!(
        (own.history[0].was["v"].clone(), own.history[0].now.clone()),
        (json!(14), json!(14.5))
    );
    assert_eq!(own.history[0].reason, "page 7");
    assert_eq!(model(p).mep.inputs.packs[0].sha256, own.sha256());
}

#[test]
fn vendor_a_changed_pack_makes_the_services_stale() {
    let d = project();
    let p = d.path();
    import(HYDRO, p);
    ok("vendor.confirm", json!({"pack": HYDRO}), p);
    // As if the services had been designed by it.
    let mut m = model(p);
    m.mep.derived_from = Some(basis(&m).unwrap());
    fs::write(p.join("project.json"), m.to_canonical_json().unwrap()).unwrap();
    let codes = || -> Vec<String> {
        let v = ok("verify.all", json!({"scope": "mep"}), p);
        let of = |i: &Value| i["code"].as_str().unwrap().to_string();
        v["issues"].as_array().unwrap().iter().map(of).collect()
    };
    assert_eq!(codes(), Vec::<String>::new());
    let set = |value: Value| {
        let args = json!({"pack": HYDRO, "path": "items/SMK-D140HHN1-3/heat_kw", "value": value, "reason": "the leaflet"});
        ok("vendor.set", args, p)
    };
    assert!(set(json!(14.5))["note"].is_string());
    assert_eq!(codes(), ["vendor-unconfirmed", "stale-mep"]);
    ok("vendor.confirm", json!({"pack": HYDRO}), p);
    assert_eq!(codes(), ["stale-mep"]);
    // A file somebody has changed by hand is no pack a person has confirmed.
    let file = p.join("inputs/vendor").join(HYDRO).join("pack.json");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replacen("\"v\": 63", "\"v\": 65", 1)).unwrap();
    assert_eq!(codes(), ["vendor-unconfirmed", "stale-mep"]);
    fs::remove_file(&file).unwrap();
    assert_eq!(codes(), ["vendor-unconfirmed", "stale-mep"]);
    let all = ok("vendor.list", json!({}), p);
    assert_eq!(all["missing"], json!([HYDRO]));
}

#[test]
fn vendor_two_documents_that_differ_wait_for_a_person() {
    let d = project();
    let p = d.path();
    let first = send(
        &reading("vi04", "doc1.pdf", "vrf-design", None, p),
        Actor::User,
    );
    let name = first.result.unwrap()["pack"].as_str().unwrap().to_string();
    let second = reading("vi04", "doc2.pdf", "vrf-design", Some(&name), p);
    let v = send(&second, Actor::User).result.unwrap();
    assert_eq!(
        (v["pack"].clone(), v["review"]["open"].clone()),
        (json!(name), json!(1))
    );
    let found = run("vendor.check", json!({"pack": name}), p)
        .issues
        .unwrap();
    assert_eq!(found[0].code.as_str(), "vendor-conflict");
    assert_eq!(
        serde_json::to_value(&found[0]).unwrap()["data"]["values"],
        json!([0.11, 0.12])
    );
    let shown = ok("vendor.show", json!({"pack": name}), p);
    assert_eq!(shown["sources"].as_array().unwrap().len(), 2);
    assert_eq!(shown["open"][0]["path"], "charge_pipe/12.7/kg_m");
    // It is not in the pack, until a person says which of the two it is.
    let args = json!({"pack": name, "path": "charge_pipe/12.7/kg_m", "value": 0.11, "reason": "the manual of the outdoor unit"});
    assert_eq!(ok("vendor.set", args, p)["open"], 0);
    ok("vendor.confirm", json!({"pack": name}), p);
    // The same document again, or one of another kind, does not join it.
    assert_eq!(
        refused(&send(&second, Actor::User))[1],
        "vendor-same-document"
    );
    let other = reading("vi05", "doc.pdf", "tank", Some(&name), p);
    assert_eq!(
        refused(&send(&other, Actor::User))[1..],
        ["vendor-pack-kind", "/kind"]
    );
}

#[test]
fn vendor_a_document_of_a_draft_is_read_anew_in_its_place() {
    let d = project();
    let p = d.path();
    let first = reading("vi04", "doc1.pdf", "vrf-design", None, p);
    let v = send(&first, Actor::Agent).result.unwrap();
    let name = v["pack"].as_str().unwrap().to_string();
    let second = reading("vi04", "doc2.pdf", "vrf-design", Some(&name), p);
    send(&second, Actor::Agent);
    let before = pack(p, &name);
    // Both are read again, one by its name and one by its hash, and nothing is twice.
    let v = send(&first, Actor::Agent).result.unwrap();
    assert_eq!(
        (&v["pack"], &v["review"]["open"]),
        (&json!(name), &json!(1))
    );
    let mut by_hash = second.clone();
    by_hash.args = json!({
        "blob": before.sources[1].sha256,
        "kind": "vrf-design",
        "pack": name,
    });
    let v = send(&by_hash, Actor::Agent).result.unwrap();
    assert_eq!(v["review"]["open"], 1);
    assert_eq!(pack(p, &name), before);
    // What a person has settled stands, whatever is read again.
    let place = "charge_pipe/12.7/kg_m";
    let args = json!({"pack": name, "path": place, "value": 0.11, "reason": "the manual"});
    ok("vendor.set", args, p);
    let v = send(&first, Actor::Agent).result.unwrap();
    assert_eq!(v["review"]["open"], 0);
    let now = pack(p, &name);
    assert_eq!((now.sources, now.history.len()), (before.sources, 1));
    assert_eq!(
        ok("vendor.list", json!({}), p)["packs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // What he has confirmed nobody else opens again.
    ok("vendor.confirm", json!({"pack": name}), p);
    let r = send(&by_hash, Actor::Agent);
    assert_eq!(refused(&r)[1], "vendor-same-document");
}

/// A file with rows nobody can tell what they are of was written once, and opened no more.
#[test]
fn vendor_a_damaged_pack_opens_without_what_is_wrong_in_it() {
    let d = project();
    let p = d.path();
    let v = send(&reading("vi03", "doc.pdf", "copper", None, p), Actor::Agent);
    let name = v.result.unwrap()["pack"].as_str().unwrap().to_string();
    let dir = p.join("inputs/vendor").join(&name);
    let (file, asked) = (dir.join("pack.json"), dir.join("review.json"));
    let whole = fs::read_to_string(&file).unwrap();
    let odd = r#""tubes": [
    {"length_m": {"v": 50, "src": "d1:1:#3", "q": "| 50"}},"#;
    let damaged = whole.replacen("\"tubes\": [", odd, 1);
    assert!(Pack::read(&damaged).is_err());
    fs::write(&file, damaged).unwrap();
    // What was asked of it was no question: one number twice, once without its unit.
    let mut review: Value = serde_json::from_str(&fs::read_to_string(&asked).unwrap()).unwrap();
    let one = |src: &str| json!({"v": 0.391, "src": src, "q": "", "by": ["model", "again"]});
    let open = review["open"].as_array_mut().unwrap();
    let before = open.len();
    open.push(json!({
        "path": "tubes/15,1,R250/l_m",
        "code": "vendor-conflict",
        "values": [
            {"v": 0.133, "src": "d1:1:2", "q": "", "by": ["model"]},
            {"v": 7.53, "src": "d1:1:#2", "q": "", "by": ["model"]},
        ],
    }));
    // Of this one nothing is in the pack.
    open.push(json!({
        "path": "tubes/99,1/bar",
        "code": "vendor-conflict",
        "values": [one("d1:1:2"), {"v": 7.53, "src": "d1:1:#2", "q": ""}],
    }));
    open.push(json!({
        "path": "tubes/kg_m",
        "code": "vendor-conflict",
        "values": [one("d1:1:2"), one("d1:1:#2")],
    }));
    fs::write(&asked, review.to_string()).unwrap();

    let all = ok("vendor.list", json!({}), p);
    let own = &all["packs"][0];
    assert_eq!(
        (&own["broken"], &own["open"]),
        (&Value::Null, &json!(before + 1))
    );
    // There is no such thing, says the user, and is not asked about it any more.
    let none = json!({"pack": name, "path": "tubes/99,1", "value": null, "reason": "page 1"});
    assert_eq!(ok("vendor.set", none.clone(), p)["open"], json!(before));
    assert_eq!(refused(&run("vendor.set", none, p))[1], "vendor-path");
    let shown = ok("vendor.show", json!({"pack": name}), p);
    let nameless = json!([{"doc": "d1", "pages": [1], "why": "nameless"}]);
    assert_eq!(shown["unread"], nameless);
    // It is used like any other, and written whole.
    let args =
        json!({"pack": name, "path": "tubes/15,1,R250/bar", "value": 58, "reason": "page 1"});
    ok("vendor.set", args, p);
    let now = pack(p, &name);
    assert_eq!(now.records("tubes").len(), 3);
    assert_eq!(now.records("tubes")[0]["l_m"].v, json!(0.133));
    assert_eq!(
        ok("vendor.show", json!({"pack": name}), p)["unread"],
        nameless
    );
}

#[test]
fn vendor_a_finished_pack_goes_through_the_same_checks() {
    let d = project();
    let p = d.path();
    let v = import(HYDRO, p);
    // Whoever has confirmed it elsewhere has not done so here.
    assert_eq!(
        (v["status"].clone(), v["settled"].clone()),
        (json!("draft"), json!(true))
    );
    assert_eq!(pack(p, HYDRO).confirmed, None);
    // One that a person has confirmed is not written over.
    ok("vendor.confirm", json!({"pack": HYDRO}), p);
    let again = run("vendor.import", json!({"file": "inputs/pack.json"}), p);
    assert_eq!(refused(&again)[1], "vendor-pack-exists");
    // What is wrong with a file is named by its place.
    let text = fs::read_to_string(p.join("inputs/pack.json")).unwrap();
    fs::write(
        p.join("inputs/pack.json"),
        text.replacen("\"v\": 14,", "\"v\": 14000,", 1),
    )
    .unwrap();
    let r = run("vendor.import", json!({"file": "inputs/pack.json"}), p);
    assert_eq!(refused(&r)[1], "vendor-pack-invalid");
    let faults = r.error.unwrap().data["faults"].to_string();
    assert!(faults.contains("items/#0/heat_kw/v"), "{faults}");
    // No path leads out of the project.
    let out = run("vendor.import", json!({"file": "../pack.json"}), p);
    assert_eq!(refused(&out)[0], "bad-args");
}

#[test]
fn vendor_a_value_is_shown_with_its_page() {
    let d = project();
    let p = d.path();
    import("midea-v6r-vrf-outdoor", p);
    let name = "midea-v6r-vrf-outdoor";
    let all = ok("vendor.show", json!({"pack": name}), p);
    let part = |n: &str| {
        all["parts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["part"] == n)
            .cloned()
    };
    assert_eq!(part("cooling").unwrap()["records"], 54);
    let args = json!({"pack": name, "part": "items", "record": "MV6-R252WV2RN1"});
    let one = ok("vendor.show", args, p);
    let values = one["records"][0]["values"].as_array().unwrap();
    let kw = values.iter().find(|v| v["field"] == "cooling_kw").unwrap();
    assert_eq!(
        kw["from"],
        json!({"doc": "d1", "page": 23, "table": "2-1.1"})
    );
    assert!(kw["text"].as_str().unwrap().contains("22"), "{kw}");
    assert!(kw["q"].as_str().unwrap().contains("22.4"), "{kw}");
    // A long part is told in pieces.
    let from = ok("vendor.show", json!({"pack": name, "part": "cooling"}), p);
    assert_eq!((&from["of"], &from["next"]), (&json!(54), &json!(2)));
    let gone = run("vendor.show", json!({"pack": name, "part": "colours"}), p);
    assert_eq!(refused(&gone)[1..], ["vendor-part", "/part"]);
    let gone = run(
        "vendor.show",
        json!({"pack": name, "part": "items", "record": "X"}),
        p,
    );
    assert_eq!(refused(&gone)[1..], ["id-unknown", "/record"]);
}

/// What the screen shows: the packs of the house, one of them with all it says, and the pages of
/// its document with every value marked.
#[test]
fn vendor_a_page_is_shown_with_its_values_marked() {
    let d = project();
    let p = d.path();
    let r = send(
        &reading("vi01", "doc.pdf", "vrf-outdoor", None, p),
        Actor::Agent,
    );
    assert!(r.ok, "{}", r.to_json());
    let all = packs::packs(p, &model(p));
    assert_eq!(
        (&all[0]["pack"], &all[0]["status"], &all[0]["open"]),
        (&json!(UNITS), &json!("draft"), &json!(0))
    );
    let told = packs::pack(p, UNITS).unwrap().unwrap();
    assert_eq!(told["sha256"], pack(p, UNITS).sha256().as_str());
    assert_eq!(told["parts"][0]["part"], "items");
    let units = told["parts"][0]["records"].as_array().unwrap();
    let paths = |part: &Value| -> Vec<(String, u64)> {
        let values = part["records"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|r| r["values"].as_array().unwrap());
        values
            .map(|v| {
                (
                    v["path"].as_str().unwrap().to_string(),
                    v["from"]["page"].as_u64().unwrap(),
                )
            })
            .collect()
    };
    let leaves = packs::Leaves::default();
    let mut marked = 0;
    for page in [1, 2] {
        let svg = leaves.page(p, UNITS, "d1", page).unwrap().unwrap();
        assert!(
            svg.starts_with("<svg ") && svg.contains("data:image/jpeg;base64,/9j/"),
            "{page}"
        );
        for (path, _) in told["parts"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(paths)
            .filter(|v| v.1 == u64::from(page))
        {
            assert!(svg.contains(&format!("data-id=\"{path}\"")), "{path}");
            marked += 1;
        }
    }
    assert!(marked > 60, "{marked}");
    for (name, doc, page) in [
        ("none", "d1", 1),
        (UNITS, "d2", 1),
        (UNITS, "d1", 0),
        (UNITS, "d1", 3),
    ] {
        assert_eq!(
            leaves.page(p, name, doc, page).unwrap(),
            None,
            "{name} {doc} {page}"
        );
    }
    // How a value is put right: by writing it in its unit, or by choosing one of some words.
    let value = |field: &str| {
        let values = units[0]["values"].as_array().unwrap();
        values.iter().find(|v| v["field"] == field).unwrap().clone()
    };
    assert_eq!(value("gas_low_mm")["unit"], "\u{43c}\u{43c}");
    // A curve without a table is told with its page.
    let r = send(&reading("vi06", "doc.pdf", "vent", None, p), Actor::Agent);
    let name = r.result.unwrap()["pack"].as_str().unwrap().to_string();
    let told = packs::pack(p, &name).unwrap().unwrap();
    let curves = told["curves"].as_array().unwrap();
    assert_eq!((curves.len(), &curves[0]["from"]["page"]), (1, &json!(1)));
    assert!(!curves[0]["name"].as_str().unwrap().is_empty());
    // A pack that came finished has no document here.
    import(HYDRO, p);
    let e = leaves.page(p, HYDRO, "d1", 7).unwrap_err();
    assert_eq!(e.data["reason"], "vendor-no-document");
}

/// What a person writes on the screen, as the values `vendor.set` takes.
#[test]
fn vendor_what_a_person_writes_is_read() {
    let d = project();
    let p = d.path();
    import(HYDRO, p);
    let unit = "items/SMK-D140HHN1-3";
    let written = |field: &str, text: &str| {
        packs::written(p, HYDRO, &format!("{unit}/{field}"), text).unwrap()
    };
    let one = |path: &str, v: Value| Ok(vec![(format!("{unit}/{path}"), v)]);
    assert_eq!(written("heat_kw", "14,5"), one("heat_kw", json!(14.5)));
    assert_eq!(written("water_c/max", "75"), one("water_c/max", json!(75)));
    let ends = written("water_c", "20 ~ 75").unwrap();
    assert_eq!(
        ends.iter()
            .map(|(p, v)| (p.rsplit('/').next().unwrap(), v.clone()))
            .collect::<Vec<_>>(),
        [("min", json!(20)), ("max", json!(75))]
    );
    // Why it is no value is told in the words of the project.
    for (text, part) in [
        (
            "\u{43c}\u{43d}\u{43e}\u{433}\u{43e}",
            "\u{ab}\u{43c}\u{43d}\u{43e}\u{433}\u{43e}\u{bb}",
        ),
        ("14000000", "14000000"),
    ] {
        let why = written("heat_kw", text).unwrap_err();
        assert!(
            why.contains(part) && why.contains("\u{43a}\u{412}\u{442}") && !why.contains('{'),
            "{why}"
        );
    }
    let e = packs::written(p, HYDRO, "items/none/none", "1").unwrap_err();
    assert_eq!(e.data["reason"], "vendor-path");
    for (path, v) in ends {
        ok(
            "vendor.set",
            json!({"pack": HYDRO, "path": path, "value": v, "reason": "page 7"}),
            p,
        );
    }
}

#[test]
fn vendor_documents_are_found_without_a_network() {
    let d = project();
    let p = d.path();
    import(HYDRO, p);
    let v = ok("vendor.find", json!({"kind": "vrf-hydro"}), p);
    let docs = v["docs"].as_array().unwrap();
    assert!(!docs.is_empty());
    // What the project has already is said.
    let own = docs.iter().find(|d| d["packs"].is_array()).unwrap();
    assert_eq!(own["packs"], json!([HYDRO]));
    assert!(own["url"].as_str().unwrap().starts_with("https://"));
    assert!(!v["search"].as_array().unwrap().is_empty());
    let none = ok("vendor.find", json!({"query": "zzz unheard"}), p);
    assert_eq!(none["docs"], json!([]));
    assert!(!none["search"].as_array().unwrap().is_empty());
}

/// A crash between the line of the journal and the model: the line is done again without the
/// files of the pack, which may have changed since.
#[test]
fn vendor_a_line_is_done_again_without_the_pack() {
    let d = project();
    let p = d.path();
    import(HYDRO, p);
    let text = || fs::read_to_string(p.join("project.json")).unwrap();
    let mut before = text();
    for (op, args) in [
        ("vendor.confirm", json!({"pack": HYDRO})),
        (
            "vendor.set",
            json!({"pack": HYDRO, "path": "items/SMK-D140HHN1-3/heat_kw", "value": 15, "reason": "x"}),
        ),
    ] {
        ok(op, args, p);
        let after = text();
        assert!(before != after, "{op}");
        // The model as it was before the call, and no pack.
        fs::write(p.join("project.json"), &before).unwrap();
        let seq = Journal::new(p).lines().unwrap().last().unwrap().seq;
        fs::write(p.join(sikkatu_ops::store::COMMIT_MARK), seq.to_string()).unwrap();
        let there = p.join("inputs/vendor").join(HYDRO);
        let aside = p.join("inputs/aside");
        fs::rename(&there, &aside).unwrap();
        ok("vendor.list", json!({}), p);
        assert!(text() == after, "{op}: another model");
        fs::rename(&aside, &there).unwrap();
        before = after;
    }
}
