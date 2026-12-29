// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask operit-pkg [--out DIR] [--program FILE] [--version TEXT]`: the package of
//! Operit (PR 6.9), an application for Android in which a language model calls tools. It is
//! made from the operations as the server offers them ([`sikkatu_api::tools`]), so the two
//! cannot part, and is written to `dist/operit/` as
//!
//! * `sikkatu.toolpkg`: the tools, the screen "Sikkatu" with the house beside the conversation,
//!   the house in an answer of the model, and the program itself when `--program` names one for
//!   Linux on the processor of the tablet. Imported, it needs nothing else.
//! * `sikkatu.js` and `sikkatu_services.js`: the tools alone, each package in one file. The
//!   program has to be in the Linux of Operit.
//!
//! A model takes a package up whole, and Operit gives it no more than so many letters at once.
//! So there are two ([`PACKAGES`], PR 8.3): the house, and what is in it for water, air and warmth,
//! which is chosen by the documents of makers; the second finds them on the internet as well.
//!
//! What a model learns of a tool it reads in `METADATA`, once it takes the package up. Operit
//! shows it no types, so the text of an argument begins with its own ([`Notes`]). To Operit
//! itself every argument is a text: it would else convert what the model wrote before the
//! script sees it, and refuse the call when it cannot, a `null` for a number left out among
//! them. The server reads the text as the schema means it, and says what is wrong with it.
//!
//! The scripts are in `xtask/src/operit/`, their words in `data/messages_<lang>.json`, object
//! `operit`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use flate2::{Compression, GzBuilder};
use serde_json::{json, Map, Value};
use sikkatu_api::tools;
use sikkatu_model::lang::{with, Lang, TextFile};
use sikkatu_model::sha256_hex;
use sikkatu_ops::{Effect, LlmUse, OpDef, Registry};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::licences::licences;

/// A package: what a model takes up at once.
pub struct Package {
    /// The model calls its tools `NAME:TOOL`, and its script is `NAME.js`.
    pub name: &'static str,
    /// Its own words in the object `operit`: `name`, `description` and `advice` with this before.
    words: &'static str,
    /// Whether the operation is one of it.
    has: fn(&OpDef) -> bool,
    /// Its tools that are no operations, and what they take, `true` for what they must have. Their
    /// words are in the object `operit` too, those of an argument by both names.
    services: &'static [Service],
}

/// The name of a tool and its arguments.
type Service = (&'static str, &'static [(&'static str, bool)]);

/// The phase of the operations of the systems of a house.
const SYSTEMS: u32 = 8;

/// The packages of the archive, the main one first.
pub const PACKAGES: [Package; 2] = [
    Package {
        name: "sikkatu",
        words: "",
        has: |o| o.phase != SYSTEMS,
        services: &[
            ("job", &[("job", true)]),
            ("upload", &[("path", true)]),
            ("save", &[("project", true), ("path", false)]),
            ("more_room", &[("tokens", false)]),
        ],
    },
    Package {
        name: "sikkatu_services",
        words: "services_",
        has: |o| o.phase == SYSTEMS,
        services: &[
            (
                "climate",
                &[
                    ("project", true),
                    ("lat", false),
                    ("lon", false),
                    ("url", false),
                ],
            ),
            ("search", &[("query", true)]),
            ("fetch", &[("url", true)]),
        ],
    },
];

/// The name of the archive in Operit; no package may have it as well.
pub const ARCHIVE: &str = "sikkatu_house";

const KIT: &str = include_str!("operit/kit.js");
const SCREENS: &str = include_str!("operit/screens.js");
const HOUSE: &str = include_str!("operit/house.ui.js");
const CARD: &str = include_str!("operit/card.ui.js");
const MAIN: &str = include_str!("operit/main.js");
/// The picture of the project, turned to fit a square: the plugin has it in the lists of Operit.
const MARK: &[u8] = include_bytes!("../../assets/sikkatu-mark.png");

/// After these operations there is something new to see: the model is told how to show it. What
/// is said of the whole house is shown in three dimensions, by a look of `out.publish`
/// (PR 6.10); a plan as it is.
const SHOWN: [(&str, Option<&str>); 13] = [
    ("arch.edit_batch", None),
    ("arch.move_wall", None),
    ("arch.resize_room", None),
    ("arch.swap_rooms", None),
    ("loads.build", Some("way")),
    ("plan.apply", None),
    ("plan.from_sketch", None),
    ("plan.generate", None),
    ("project.restore", None),
    ("roof.run", Some("roof")),
    ("solve.run", Some("used")),
    ("struct.derive", Some("house")),
    ("vrf.apply", None),
];

/// The texts of a tool for its rules: it is read with the package and is never called.
const ADVICE: &str = "how_to";

// ---------------------------------------------------------------- the texts of the arguments

/// The type of an argument in one line, the way models know it: `integer 1..5`, `a|b|c`,
/// `[number]`, `{width_mm: integer, note?: string (what it is for)}`. What has fields and
/// stands in several places gets a name, and is told once behind: `Quote = {...}`.
struct Notes<'a> {
    defs: &'a Map<String, Value>,
    /// How often each definition is referred to from this argument.
    used: BTreeMap<String, usize>,
    /// Those told behind, in the order they were met.
    apart: Vec<String>,
}

/// The name a reference has.
fn referred(schema: &Value) -> Option<&str> {
    schema["$ref"].as_str()?.strip_prefix("#/$defs/")
}

/// The words of a schema in one line, without the numbers of the changes they came with.
fn plain(text: &str) -> String {
    let mut out = text.split_whitespace().collect::<Vec<_>>().join(" ");
    while let Some(from) = out.find(" (").filter(|f| out[*f..].contains("PR ")) {
        let inside = &out[from..];
        match inside.find(')') {
            Some(to) if inside[..to].contains("PR ") => out.replace_range(from..=from + to, ""),
            _ => break,
        }
    }
    out.trim_end_matches('.').to_string()
}

impl<'a> Notes<'a> {
    fn of(schema: &Value, defs: &'a Map<String, Value>) -> String {
        let mut n = Notes {
            defs,
            used: BTreeMap::new(),
            apart: Vec::new(),
        };
        n.count(schema);
        let mut out = n.kind(schema);
        let mut behind = Vec::new();
        while let Some(name) = n.apart.get(behind.len()).cloned() {
            let is = n.kind(&n.defs[&name]);
            let words = n.defs[&name]["description"].as_str().map(plain);
            behind.push((name, is, words));
        }
        for (name, is, words) in &behind {
            // What is said of several says nothing of one.
            let own = behind.iter().filter(|(_, _, w)| w == words).count() == 1;
            let words = words.as_ref().filter(|_| own);
            let words = words.map(|w| format!(" ({w})")).unwrap_or_default();
            out.push_str(&format!("; {name} = {is}{words}"));
        }
        out
    }

    /// Counts the references, each definition being looked into once.
    fn count(&mut self, schema: &Value) {
        match schema {
            Value::Object(fields) => {
                if let Some(name) = referred(schema) {
                    let n = self.used.entry(name.to_string()).or_default();
                    *n += 1;
                    if *n == 1 {
                        self.count(&self.defs[name]);
                    }
                }
                fields.values().for_each(|v| self.count(v));
            }
            Value::Array(items) => items.iter().for_each(|v| self.count(v)),
            _ => {}
        }
    }

    fn kind(&mut self, schema: &Value) -> String {
        if let Some(name) = referred(schema) {
            let def = &self.defs[name];
            let long = def["properties"].is_object()
                || def["enum"].as_array().is_some_and(|e| e.len() > 5);
            if long && self.used[name] > 1 {
                if !self.apart.iter().any(|a| a == name) {
                    self.apart.push(name.to_string());
                }
                return name.to_string();
            }
            return self.kind(def);
        }
        for several in ["anyOf", "oneOf"] {
            if let Some(all) = schema[several].as_array() {
                let all = all.iter().filter(|s| s["type"] != "null");
                let all: Vec<String> = all.map(|s| self.kind(s)).collect();
                return all.join("|");
            }
        }
        if let Some(all) = schema["enum"].as_array() {
            let all: Vec<&str> = all.iter().filter_map(Value::as_str).collect();
            return all.join("|");
        }
        if let Some(only) = schema["const"].as_str() {
            return only.to_string();
        }
        match schema["type"].as_str() {
            Some("array") if schema["prefixItems"].is_array() => {
                let all = schema["prefixItems"].as_array().into_iter().flatten();
                let all: Vec<String> = all.map(|s| self.kind(s)).collect();
                format!("[{}]", all.join(", "))
            }
            Some("array") => {
                let item = self.kind(&schema["items"]);
                match (schema["minItems"].as_u64(), schema["maxItems"].as_u64()) {
                    (Some(n), Some(m)) if n == m && n < 5 => {
                        format!("[{}]", vec![item; n as usize].join(", "))
                    }
                    _ => format!("[{item}]"),
                }
            }
            Some("object") if schema["properties"].is_object() => self.fields(schema),
            Some(number @ ("integer" | "number")) => {
                let end = |name: &str| schema[name].as_f64().filter(|v| v.fract() == 0.0);
                match (end("minimum"), end("maximum")) {
                    // The limits of a type of the program say nothing to who asks.
                    (Some(a), Some(b)) if (a, b) != (0.0, 255.0) && b - a < 1e6 => {
                        format!("{number} {a}..{b}")
                    }
                    _ => number.to_string(),
                }
            }
            Some(other) => other.to_string(),
            None => "any".to_string(),
        }
    }

    /// The fields of an object, those it must have first.
    fn fields(&mut self, schema: &Value) -> String {
        let must = |name: &str| {
            let all = schema["required"].as_array().into_iter().flatten();
            all.into_iter().any(|n| n == name)
        };
        let fields = schema["properties"].as_object().into_iter().flatten();
        let mut all: Vec<(bool, String)> = Vec::new();
        for (name, field) in fields {
            let kind = self.kind(field);
            let words = field["description"].as_str().map(plain);
            let words = words.map(|w| format!(" ({w})")).unwrap_or_default();
            let sign = if must(name) { "" } else { "?" };
            all.push((!must(name), format!("{name}{sign}: {kind}{words}")));
        }
        all.sort_by_key(|(later, _)| *later);
        let all: Vec<String> = all.into_iter().map(|(_, text)| text).collect();
        format!("{{{}}}", all.join(", "))
    }
}

// ---------------------------------------------------------------- the words

/// The words of the package in the language `l`.
fn words(l: Lang) -> &'static Value {
    with(l, || &TextFile::Messages.value()["operit"])
}

/// How Operit names a language: a text without the language of the tablet is English.
fn key(l: Lang) -> &'static str {
    match l {
        Lang::Ru => "ru",
        Lang::En => "default",
        Lang::ZhCn => "zh",
        Lang::Th => "th",
        Lang::EsMx => "es",
    }
}

/// A text in every language; the same in all of them stands once.
fn localized(of: impl Fn(Lang) -> String) -> Value {
    let all: Vec<(Lang, String)> = Lang::ALL.into_iter().map(|l| (l, of(l))).collect();
    if all.iter().all(|(_, text)| *text == all[0].1) {
        return all[0].1.clone().into();
    }
    let all = all
        .into_iter()
        .map(|(l, text)| (key(l).to_string(), text.into()));
    Value::Object(all.collect())
}

fn word(l: Lang, name: &str) -> String {
    let word = words(l)[name].as_str();
    word.unwrap_or_else(|| panic!("operit.{name}")).to_string()
}

// ---------------------------------------------------------------- the tools

/// The operations as tools in every language, in the order of the registry.
fn operations() -> BTreeMap<Lang, Vec<Value>> {
    let registry = Registry::standard();
    let of = |l| with(l, || tools::operations(registry).0);
    Lang::ALL.into_iter().map(|l| (l, of(l))).collect()
}

/// A text the clients of MCP read.
fn of_mcp(l: Lang, name: &str) -> &'static str {
    let text = with(l, || TextFile::Messages.value()["mcp"][name].as_str());
    text.unwrap_or_else(|| panic!("mcp.{name}"))
}

/// What an operation does, without what says nothing here: that it only reads or only adds, that
/// it has no gates, and what to do with a lost call, which the package makes again itself. Where
/// to see which gates are open is said once, by its rules.
fn about(l: Lang, text: &str) -> String {
    let idle = ["effect_read", "effect_additive", "gate_none", "retry"];
    let idle = idle.map(|name| of_mcp(l, name));
    let text = text.replace(of_mcp(l, "gate_now"), ".");
    let lines = text.lines().filter(|line| !idle.contains(line));
    lines.collect::<Vec<_>>().join("\n")
}

/// The operation of the tool `name`; none of a tool of the package.
fn operation(name: &str) -> Option<&'static OpDef> {
    let mut op = Registry::standard().ops().iter();
    op.find(|o| o.name.replace('.', "_") == name)
}

/// Whether the operation of the tool `name` changes nothing.
fn reads(name: &str) -> bool {
    operation(name).is_some_and(|o| o.effect.possible() == [Effect::Read])
}

/// Whether it can do nothing without a language model: the package then has it use the one the
/// user has chosen in Operit.
fn asks(name: &str) -> bool {
    operation(name).is_some_and(|o| o.llm == LlmUse::Required)
}

/// The arguments of a tool with this schema, those it must have first and the project before
/// all; `schemas` are the same in every language.
fn parameters(name: &str, schemas: &BTreeMap<Lang, &Value>) -> Vec<Value> {
    let schema = schemas[&Lang::En];
    let must = |field: &str| {
        let all = schema["required"].as_array().into_iter().flatten();
        all.into_iter().any(|n| n == field)
    };
    let fields = schema["properties"].as_object().into_iter().flatten();
    // Who only reads tries nothing and gives no reason.
    let idle = |field: &str| reads(name) && ["dry_run", "reason"].contains(&field);
    let mut fields: Vec<&String> = fields.map(|(f, _)| f).filter(|f| !idle(f)).collect();
    let last = ["reason", "dry_run"];
    fields.sort_by_key(|f| (!must(f), *f != "project", last.contains(&f.as_str()), *f));
    let text = |l: Lang, field: &str| {
        let none = Map::new();
        let defs = schemas[&l]["$defs"].as_object().unwrap_or(&none);
        let of = &schemas[&l]["properties"][field];
        let kind = Notes::of(of, defs);
        let words = of["description"].as_str();
        // What is the same everywhere is said once, by the rules of the package.
        let common = ["project", "reason", "dry_run"].contains(&field);
        let common = common && words == Some(of_mcp(l, field));
        match words.filter(|_| !common).map(plain) {
            Some(words) => format!("{kind}. {words}"),
            None => kind,
        }
    };
    let one = |field: &String| {
        json!({
            "name": field,
            "description": localized(|l| text(l, field)),
            "type": "string",
            "required": must(field),
        })
    };
    fields.into_iter().map(one).collect()
}

/// The tools of a package as Operit is told of them. `cards` when a house can be shown in an answer.
fn declared(p: &Package, cards: bool) -> Vec<Value> {
    let main = p.words.is_empty();
    let advice = |l| {
        let more = if cards && main {
            word(l, "advice_show")
        } else {
            String::new()
        };
        let own = word(l, &format!("{}advice", p.words));
        [own, more].join("\n").trim_end().to_string()
    };
    let mut out = vec![json!({
        "name": ADVICE,
        "description": localized(advice),
        "parameters": [],
        "advice": true,
    })];
    if main {
        let skill = Lang::ALL.map(|l| (l, with(l, tools::skill)));
        let skill: BTreeMap<Lang, Value> = skill.into_iter().collect();
        let schemas = skill.iter().map(|(l, t)| (*l, &t["inputSchema"])).collect();
        out.push(json!({
            "name": "skill",
            "description": localized(|l| skill[&l]["description"].as_str().unwrap_or("").to_string()),
            "parameters": parameters("skill", &schemas),
        }));
    }
    for (name, takes) in p.services {
        let text = |l, field: &str| match field {
            "job" => format!("string. {}", of_mcp(l, "job_get_job")),
            "project" => "string".to_string(),
            _ => format!("string. {}", word(l, &format!("{name}_{field}"))),
        };
        let one = |(field, must): &(&str, bool)| {
            json!({
                "name": field,
                "description": localized(|l| text(l, field)),
                "type": "string",
                "required": must,
            })
        };
        out.push(json!({
            "name": name,
            "description": localized(|l| word(l, name)),
            "parameters": takes.iter().map(one).collect::<Vec<Value>>(),
        }));
    }
    let all = operations();
    for (i, tool) in all[&Lang::En].iter().enumerate() {
        let name = tool["name"].as_str().expect("a name");
        if !operation(name).is_some_and(p.has) {
            continue;
        }
        let schemas = all
            .iter()
            .map(|(l, t)| (*l, &t[i]["inputSchema"]))
            .collect();
        let text = |l: Lang| about(l, all[&l][i]["description"].as_str().unwrap_or(""));
        out.push(json!({
            "name": name,
            "description": localized(text),
            "parameters": parameters(name, &schemas),
        }));
    }
    out
}

/// The variables a user may set for the package.
fn variables() -> Vec<Value> {
    let usual = |name: &str| match name {
        "SIKKATU_URL" => format!("http://{}", sikkatu_api::ADDRESS),
        "SIKKATU_HOME" => "/root/.sikkatu".to_string(),
        _ => String::new(),
    };
    let all = words(Lang::En)["env"].as_object().expect("operit.env");
    all.keys()
        .map(|name| {
            let text = |l: Lang| words(l)["env"][name].as_str().unwrap_or("").to_string();
            json!({
                "name": name,
                "description": localized(text),
                "required": false,
                "defaultValue": usual(name),
            })
        })
        .collect()
}

/// What Operit reads of a package before anything of it runs.
pub fn metadata(p: &Package, cards: bool, version: &str) -> Value {
    let own = |name: &str| localized(|l| word(l, &format!("{}{name}", p.words)));
    json!({
        "name": p.name,
        "display_name": own("name"),
        "description": own("description"),
        "category": "Design",
        "author": "sikkatu",
        "version": version,
        "enabled_by_default": true,
        "env": variables(),
        "tools": declared(p, cards),
    })
}

/// What the scripts have to know of the operations and of the program: the object `MADE`.
fn made(cards: bool, program: Option<&[u8]>) -> Value {
    let takes = |t: &Value| -> Vec<Value> {
        let all = t["parameters"].as_array().into_iter().flatten();
        all.map(|p| p["name"].clone()).collect()
    };
    let shown = |name: &str| {
        let of = SHOWN.iter().find(|(o, _)| o.replace('.', "_") == name);
        of.map(|(_, look)| look.map_or(json!(true), |l| json!(l)))
    };
    let mut about = Map::new();
    for t in PACKAGES.iter().flat_map(|p| declared(p, cards)) {
        let name = t["name"].as_str().expect("a name").to_string();
        let mut one = json!({"takes": takes(&t)});
        if reads(&name) {
            one["reads"] = true.into();
        }
        if cards && asks(&name) {
            one["asks"] = true.into();
        }
        if let Some(how) = shown(&name) {
            one["shows"] = how;
        }
        about.insert(name, one);
    }
    let said = Lang::ALL.map(|l| (l.tag().to_string(), words(l)["say"].clone()));
    json!({
        "cards": cards,
        // Operit lets only a script of an archive call a model.
        "lends": cards,
        "program": program.map(|p| json!({"sha256": sha256_hex(p)})),
        "tools": about,
        "words": Map::from_iter(said),
    })
}

/// `v` as it can stand in a script; its text is no end of a comment.
fn in_script(v: &Value, pretty: bool) -> String {
    let text = if pretty {
        serde_json::to_string_pretty(v)
    } else {
        serde_json::to_string(v)
    };
    text.expect("JSON").replace("*/", "*\\/")
}

/// The file with the tools of a package. Its kit is in it, or beside it as `kit.js`.
pub fn script(p: &Package, cards: bool, version: &str) -> String {
    let metadata = metadata(p, cards, version);
    let mut out = format!("/* METADATA\n{}\n*/\n", in_script(&metadata, true));
    out.push_str(
        "// SPDX-License-Identifier: AGPL-3.0-or-later\n\
         // Made by `cargo xtask operit-pkg`: https://github.com/sikkatu/SIKKATU\n\
         'use strict';\n\n",
    );
    if cards {
        out.push_str("const KIT = require('./kit.js');\n\n");
    } else {
        out.push_str("const KIT = (function () {\nconst module = { exports: {} };\n");
        out.push_str(&kit(cards, None));
        out.push_str("return module.exports;\n})();\n\n");
    }
    for t in metadata["tools"].as_array().into_iter().flatten() {
        let name = t["name"].as_str().expect("a name");
        if name == ADVICE {
            out.push_str(&format!("exports.{name} = () => ({{ ok: true }});\n"));
            continue;
        }
        out.push_str(&format!(
            "exports.{name} = (given) => KIT.run('{name}', given);\n"
        ));
    }
    out
}

/// What the tools and the screens share, with what it was made for.
fn kit(cards: bool, program: Option<&[u8]>) -> String {
    let made = in_script(&made(cards, program), false);
    format!("const MADE = {made};\n{KIT}")
}

// ---------------------------------------------------------------- the archive

/// What Operit reads of the archive.
fn manifest(program: Option<&[u8]>, version: &str) -> Value {
    let program = program
        .map(|_| json!({"key": "program", "path": "program.gz", "mime": "application/gzip"}));
    let mark = json!({"key": "mark", "path": "mark.png", "mime": "image/png"});
    json!({
        "schema_version": 1,
        "toolpkg_id": ARCHIVE,
        "version": version,
        // The first in which a script calls a model.
        "api_version": "1.0.1",
        "main": "main.js",
        "author": "sikkatu",
        "display_name": localized(|l| word(l, "name")),
        "description": localized(|l| word(l, "description")),
        "enabled_by_default": true,
        "subpackages": PACKAGES.iter().map(|p| {
            json!({"id": p.name, "entry": format!("{}.js", p.name), "enabled_by_default": true})
        }).collect::<Vec<Value>>(),
        "logo": "mark",
        "resources": program.into_iter().chain([mark]).collect::<Vec<_>>(),
    })
}

/// The archive with `program` in it, if there is one; `notices` are the licences that go with
/// it. The same input gives the same bytes.
pub fn archive(
    program: Option<&[u8]>,
    notices: &[(&str, Vec<u8>)],
    version: &str,
) -> Result<Vec<u8>, String> {
    let manifest = serde_json::to_string_pretty(&manifest(program, version)).expect("JSON");
    let mut files: Vec<(String, Vec<u8>)> = vec![("manifest.json".into(), manifest.into_bytes())];
    files.extend(PACKAGES.iter().map(|p| {
        (
            format!("{}.js", p.name),
            script(p, true, version).into_bytes(),
        )
    }));
    files.extend([
        ("main.js".into(), MAIN.into()),
        ("kit.js".into(), kit(true, program).into_bytes()),
        ("screens.js".into(), SCREENS.into()),
        ("house.ui.js".into(), HOUSE.into()),
        ("card.ui.js".into(), CARD.into()),
        ("mark.png".into(), MARK.into()),
    ]);
    files.extend(
        notices
            .iter()
            .map(|(name, bytes)| (name.to_string(), bytes.clone())),
    );
    if let Some(p) = program {
        // Operit takes a file of the archive out whole, so it is packed by itself.
        let mut gz = GzBuilder::new()
            .mtime(0)
            .write(Vec::new(), Compression::best());
        let packed = gz.write_all(p).and_then(|()| gz.finish());
        files.push(("program.gz".into(), packed.map_err(|e| e.to_string())?));
    }
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        let how = if name.ends_with(".gz") || name.ends_with(".png") {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        };
        let options = SimpleFileOptions::default()
            .compression_method(how)
            .last_modified_time(DateTime::default());
        zip.start_file(name, options).map_err(|e| e.to_string())?;
        zip.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    let done = zip.finish().map_err(|e| e.to_string())?;
    Ok(done.into_inner())
}

/// For which processor a program of Linux is, by the head of its file.
fn processor(bytes: &[u8]) -> Result<&'static str, String> {
    let machine = bytes.get(18..20).map(|m| u16::from_le_bytes([m[0], m[1]]));
    match (bytes.starts_with(b"\x7fELF"), machine) {
        (true, Some(183)) => Ok("aarch64"),
        (true, Some(62)) => Ok("x86_64"),
        _ => Err("not a program for Linux on aarch64 or x86_64".to_string()),
    }
}

/// Whether the program carries the core of SikkatuCAD (feature `cad-lib`, PR 6.10), which draws
/// the house in three dimensions: the places in its sources are in the program, for a message.
fn has_core(program: &[u8]) -> bool {
    let place = b"/rust-bridge/src/view.rs";
    program.windows(place.len()).any(|w| w == place)
}

// ---------------------------------------------------------------- the command

struct Wanted {
    out: PathBuf,
    program: Option<PathBuf>,
    version: String,
}

fn parse(args: &[String]) -> Result<Wanted, String> {
    let mut w = Wanted {
        out: crate::workspace_root().join("dist/operit"),
        program: None,
        version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or(format!("{flag} needs a value"));
        match flag.as_str() {
            "--out" => w.out = value()?.into(),
            "--program" => w.program = Some(value()?.into()),
            "--version" => w.version = value()?.clone(),
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    Ok(w)
}

fn write(w: &Wanted) -> Result<(), String> {
    let read = |path: &Path| fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    let program = w.program.as_deref().map(read).transpose()?;
    let program = program.as_deref();
    let root = crate::workspace_root();
    let mut notices = vec![("LICENSE", read(&root.join("LICENSE"))?)];
    let with = match program {
        Some(bytes) => {
            let processor = processor(bytes)?;
            let features: &[&str] = if has_core(bytes) { &["cad-lib"] } else { &[] };
            let licences = licences(&format!("{processor}-unknown-linux-gnu"), features)?;
            notices.push(("THIRD_PARTY_LICENSES.txt", licences.into_bytes()));
            format!("with the program for {processor} {}", features.join(" "))
        }
        None => "without the program: it has to be in the Linux of Operit".to_string(),
    };
    let archive = archive(program, &notices, &w.version)?;
    fs::create_dir_all(&w.out).map_err(|e| format!("{}: {e}", w.out.display()))?;
    let alone = PACKAGES.iter().map(|p| {
        (
            format!("{}.js", p.name),
            script(p, false, &w.version).into_bytes(),
        )
    });
    for (name, bytes) in alone.chain([("sikkatu.toolpkg".to_string(), archive)]) {
        let path = w.out.join(name);
        fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let sum = sha256_hex(&bytes);
        println!("{} {} {} bytes", path.display(), sum, bytes.len());
    }
    println!("{with}");
    Ok(())
}

pub fn run(args: &[String]) -> i32 {
    match parse(args) {
        Err(e) => {
            eprintln!("operit-pkg: {e}");
            2
        }
        Ok(w) => match write(&w) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("operit-pkg: {e}");
                1
            }
        },
    }
}
