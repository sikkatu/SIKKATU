// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask operit-pkg` (PR 6.9): the package offers what the operations are, in a form
//! Operit reads. That its scripts work is the test `operit_run`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

use serde_json::{json, Map, Value};
use sikkatu_api::tools;
use sikkatu_model::lang::{with, Lang, TextFile};
use sikkatu_ops::Registry;
use xtask::operit::{archive, script, PACKAGES};

/// What the script says of itself, read as Operit reads it: the first comment that begins with
/// the word, up to its first end.
fn metadata(script: &str) -> Value {
    let begins = script.split_once("/* METADATA\n").expect("the comment").1;
    serde_json::from_str(begins.split_once("*/").expect("its end").0).expect("JSON")
}

/// The files of the archive in their order.
fn unpacked(bytes: Vec<u8>) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        files.push((file.name().unwrap().to_string(), bytes));
    }
    files
}

fn text(files: &[(String, Vec<u8>)], name: &str) -> String {
    let file = files.iter().find(|(n, _)| n == name);
    String::from_utf8(file.unwrap_or_else(|| panic!("{name}")).1.clone()).unwrap()
}

fn list(v: &Value) -> Vec<&Value> {
    v.as_array().into_iter().flatten().collect()
}

/// The arguments of a tool by their names, `true` for one it must have.
fn arguments(tool: &Value) -> BTreeMap<String, bool> {
    let one = |p: &&Value| {
        let name = p["name"].as_str().unwrap().to_string();
        (name, p["required"].as_bool().unwrap())
    };
    list(&tool["parameters"]).iter().map(one).collect()
}

/// A text of the package in one of the ways Operit names a language.
fn told<'a>(text: &'a Value, lang: &str) -> &'a str {
    let one = text.as_str().or(text[lang].as_str());
    one.or(text["default"].as_str()).expect("a text")
}

/// Every operation that is open to a model is a tool of one of the packages with the same
/// arguments, and there is a function for each; nothing else is there but the tools of the packages
/// themselves.
#[test]
fn operit_pkg_matches_catalog() {
    let registry = Registry::standard();
    let (operations, _) = tools::operations(registry);
    let files = unpacked(archive(None, &[], "1.2.3").unwrap());
    let services: [&[&str]; 2] = [
        &["how_to", "job", "more_room", "save", "skill", "upload"],
        &["climate", "fetch", "how_to", "search"],
    ];
    for cards in [false, true] {
        let named = |op: &'_ Value| {
            (
                op["name"].as_str().unwrap().to_string(),
                op["inputSchema"].clone(),
            )
        };
        let mut left: BTreeMap<String, Value> = operations.iter().map(named).collect();
        for (package, services) in PACKAGES.iter().zip(services) {
            let script = match cards {
                true => text(&files, &format!("{}.js", package.name)),
                false => script(package, false, "1.2.3"),
            };
            let about = metadata(&script);
            assert_eq!(about["name"], package.name);
            assert_eq!(about["version"], "1.2.3");
            assert!(about["category"].is_string());
            let one = |e: &&Value| {
                let of = |name: &str| e[name].as_str().unwrap().to_string();
                (of("name"), of("defaultValue"))
            };
            let usual: BTreeMap<String, String> = list(&about["env"]).iter().map(one).collect();
            assert_eq!(usual["SIKKATU_URL"], "http://127.0.0.1:8790");
            assert_eq!(usual["SIKKATU_TOKEN"], "");

            let mut own = BTreeMap::new();
            for t in list(&about["tools"]) {
                let name = t["name"].as_str().unwrap();
                let given = format!("exports.{name} = ");
                assert_eq!(script.matches(&given).count(), 1, "{given}");
                for p in list(&t["parameters"]) {
                    // Operit hands a text on as it is, whatever a model wrote.
                    assert_eq!(p["type"], "string", "{name}");
                }
                let Some(schema) = left.remove(name) else {
                    assert!(own.insert(name, t).is_none(), "{name} is there twice");
                    continue;
                };
                let mut has = arguments(t);
                for field in schema["properties"].as_object().unwrap().keys() {
                    let required = list(&schema["required"]).contains(&&json!(field));
                    match has.remove(field) {
                        Some(is) => assert_eq!(is, required, "{name}: {field}"),
                        // Who only reads tries nothing and gives no reason.
                        None => assert!(["dry_run", "reason"].contains(&field.as_str())),
                    }
                }
                assert!(has.is_empty(), "{name}: {has:?}");
            }
            assert_eq!(own.keys().copied().collect::<Vec<&str>>(), services);
            let advice = told(&own["how_to"]["description"], "default");
            // Each names the other one, and only the main one shows a house.
            assert!(PACKAGES.iter().all(|p| advice.contains(p.name)));
            let shows = advice.contains("<sikkatu project=");
            assert_eq!(
                shows,
                cards && package.name == "sikkatu",
                "a card needs the archive"
            );
        }
        assert!(left.is_empty(), "no package has {:?}", left.keys());
    }
}

/// What the archive says it has is in it, and nothing twice; the same input gives the same
/// bytes, and the program comes out as it went in.
#[test]
fn operit_archive_holds_what_it_names() {
    let program = b"\x7fELF and so on".repeat(1000);
    let make = || {
        let notices = [("LICENSE", b"free".to_vec())];
        archive(Some(&program), &notices, "1.2.3").unwrap()
    };
    let bytes = make();
    assert_eq!(bytes, make());
    let files = unpacked(bytes);
    let names: BTreeSet<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names.len(), files.len());
    let manifest: Value = serde_json::from_str(&text(&files, "manifest.json")).unwrap();
    assert_eq!(manifest["schema_version"], 1);
    assert_eq!(manifest["version"], "1.2.3");
    // Operit knows all of them by their names, so no two can have the same.
    let packages = list(&manifest["subpackages"]);
    let ids: Vec<&Value> = packages.iter().map(|p| &p["id"]).collect();
    assert_eq!(ids, ["sikkatu", "sikkatu_services"]);
    assert!(!ids.contains(&&manifest["toolpkg_id"]));
    let resources = list(&manifest["resources"]);
    let keys: Vec<&Value> = resources.iter().map(|r| &r["key"]).collect();
    assert_eq!(keys, ["program", "mark"]);
    let entries = packages.iter().map(|p| &p["entry"]);
    let paths = resources.iter().map(|r| &r["path"]);
    for file in entries.chain([&manifest["main"]]).chain(paths) {
        assert!(names.contains(file.as_str().unwrap()), "{file}");
    }
    // Operit shows a picture of up to half a megabyte beside the name.
    assert_eq!(&manifest["logo"], keys[1]);
    let mark = files.iter().find(|(n, _)| n == "mark.png").unwrap();
    assert!(mark.1.starts_with(b"\x89PNG") && mark.1.len() < 512 * 1024);
    // What a script loads is there as well.
    for (name, bytes) in files.iter().filter(|(n, _)| n.ends_with(".js")) {
        let source = std::str::from_utf8(bytes).unwrap();
        for part in source.split("require('./").skip(1) {
            let file = part.split_once('\'').unwrap().0;
            assert!(names.contains(file), "{name}: {file}");
        }
    }
    let packed = files.iter().find(|(n, _)| n == "program.gz").unwrap();
    let mut again = Vec::new();
    let mut unpack = flate2::read::GzDecoder::new(packed.1.as_slice());
    unpack.read_to_end(&mut again).unwrap();
    assert_eq!(again, program);

    let without = unpacked(archive(None, &[], "1.2.3").unwrap());
    let manifest: Value = serde_json::from_str(&text(&without, "manifest.json")).unwrap();
    let left: Vec<&Value> = list(&manifest["resources"]);
    assert!(left.len() == 1 && left[0]["key"] == "mark");
    assert!(without.iter().all(|(n, _)| n != "program.gz"));
}

/// What a model reads when it takes a package up, as Operit writes it. Operit cuts what it
/// gives the model at 64,000 letters: the last tools would be lost.
#[test]
fn operit_model_reads_the_package_whole() {
    let files = unpacked(archive(None, &[], "1").unwrap());
    for package in &PACKAGES {
        let about = metadata(&text(&files, &format!("{}.js", package.name)));
        for lang in ["default", "ru", "zh", "th", "es"] {
            let mut read = told(&about["description"], lang).to_string();
            for t in list(&about["tools"]) {
                let (name, words) = (t["name"].as_str().unwrap(), told(&t["description"], lang));
                assert!(!words.is_empty() && !words.contains("undefined"), "{name}");
                read.push_str(&format!(
                    "\n- {}:{name}: {words}\nParameters:",
                    package.name
                ));
                for p in list(&t["parameters"]) {
                    let words = told(&p["description"], lang);
                    assert!(!words.is_empty(), "{name}: {}", p["name"]);
                    read.push_str(&format!("\n- {} (required): {words}", p["name"]));
                }
            }
            let letters = read.chars().count();
            assert!(letters < 60_000, "{}, {lang}: {letters}", package.name);
        }
    }
}

/// Every word the scripts say is there in every language with the same holes, and there is
/// none they do not say.
#[test]
fn operit_scripts_have_their_words() {
    let files = unpacked(archive(None, &[], "1").unwrap());
    let mut source = String::new();
    for name in [
        "kit.js",
        "screens.js",
        "main.js",
        "house.ui.js",
        "card.ui.js",
    ] {
        // Without the words themselves, which stand before the kit.
        let lines = text(&files, name);
        let lines = lines.lines().filter(|l| !l.starts_with("const MADE = "));
        source.push_str(&lines.collect::<Vec<_>>().join("\n"));
    }
    let mut said = BTreeSet::new();
    for before in ["say('", "new Trouble('"] {
        for part in source.split(before).skip(1) {
            said.insert(part.split_once('\'').unwrap().0);
        }
    }
    let words = |l: Lang| -> &Map<String, Value> {
        let all = with(l, || &TextFile::Messages.value()["operit"]["say"]);
        all.as_object().unwrap()
    };
    let known: BTreeSet<&str> = words(Lang::En).keys().map(String::as_str).collect();
    assert_eq!(said, known);
}

/// Who gives the program away gives the licences of all it is made of with it.
#[test]
fn operit_licences_go_with_the_program() {
    let text = xtask::licences::licences("aarch64-unknown-linux-gnu", &[]).unwrap();
    for name in [
        "\nureq 3.",
        "\nserde_json 1.",
        "\nopenbim-ifc 0.",
        "\nacadrust 0.",
    ] {
        assert!(text.contains(name), "{name}");
    }
    // Neither what only the tests need, or nothing at all, nor a licence that is sold.
    for name in [
        "rquickjs",
        "\nifc-template-catalog",
        "\nsikkatu-",
        "\nxtask",
        "LicenseRef-Commercial\n",
    ] {
        assert!(!text.contains(name), "{name}");
    }
    assert!(text.contains("Permission is hereby granted"));
    let again = xtask::licences::licences("aarch64-unknown-linux-gnu", &[]);
    assert_eq!(text, again.unwrap());
}
