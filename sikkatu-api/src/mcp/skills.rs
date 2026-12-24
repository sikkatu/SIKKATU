// SPDX-License-Identifier: AGPL-3.0-or-later
//! The skills of Sikkatu for a client of MCP, in the three ways clients can take them: as the
//! prompts of the protocol, which a user picks; as skills of its extension, which the client
//! offers to its model by itself; and by the tool [`TOOL`], for every other client.

use serde_json::{json, Map, Value};
use sikkatu_ops::skills::{skills, Skill, CLIENT};
use sikkatu_ops::{sha256_hex, CallCode, CallError, Reply};

use super::{fill, result_of_tool, texts, Fault, BAD_PARAMS};

/// The extension of the protocol for skills.
pub const EXTENSION: &str = "io.modelcontextprotocol/skills";

pub const TOOL: &str = "skill_get";

fn named(name: &str) -> Option<&'static Skill> {
    skills().iter().find(|s| s.name == name)
}

/// What a skill is about: the first sentence of it.
fn title(s: &Skill) -> &str {
    let line = s.body.lines().next().unwrap_or("");
    let end = line.find(". ").unwrap_or(line.len());
    line[..end].trim_end_matches('.')
}

/// What a skill is about and when it is to be read.
fn description(s: &Skill) -> String {
    let t = texts();
    let when = match s.when.iter().any(|w| w == CLIENT) {
        true => t.skill_first.clone(),
        false => fill(&t.skill_stages, &[("when", &s.when.join(", "))]),
    };
    format!("{}. {when}", title(s))
}

// ---------------------------------------------------------------- the prompts

/// What `prompts/list` gives.
pub fn prompts() -> String {
    let one =
        |s: &Skill| json!({"name": s.name, "title": title(s), "description": s.when.join(", ")});
    Value::from(skills().iter().map(one).collect::<Vec<_>>()).to_string()
}

/// `prompts/get`.
pub fn prompt(name: &str) -> Result<String, Fault> {
    let s = named(name).ok_or_else(|| unknown(name))?;
    let message = json!({"role": "user", "content": {"type": "text", "text": s.body}});
    Ok(json!({"description": s.when.join(", "), "messages": [message]}).to_string())
}

fn unknown(name: &str) -> Fault {
    Fault::new(BAD_PARAMS, no_skill(name).message)
}

fn no_skill(name: &str) -> CallError {
    let params = [("name", name.to_string())];
    CallError::with_reason(CallCode::BadRequest, "skill-unknown", &params)
}

// ---------------------------------------------------------------- the tool

/// The tool as `tools/list` gives it, but for its hints.
pub fn tool() -> Value {
    let t = texts();
    let one = |s: &Skill| format!("- {}: {}", s.name, description(s));
    let all: Vec<String> = skills().iter().map(one).collect();
    let names: Vec<&String> = skills().iter().map(|s| &s.name).collect();
    json!({
        "name": TOOL,
        "description": fill(&t.skill_get, &[("skills", &all.join("\n"))]),
        "inputSchema": {
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": t.skill_get_name, "enum": names},
            },
            "required": ["name"],
            "additionalProperties": false,
        },
    })
}

/// The result of the tool.
pub fn told(args: &Map<String, Value>) -> String {
    let name = args.get("name").and_then(Value::as_str).unwrap_or("");
    match named(name) {
        Some(s) => {
            json!({"content": [{"type": "text", "text": s.body}], "isError": false}).to_string()
        }
        None => result_of_tool(&Reply::failure(TOOL, no_skill(name)).to_json(), true),
    }
}

// ---------------------------------------------------------------- the extension

/// The address of the file of a skill.
fn uri(s: &Skill) -> String {
    format!("skill://sikkatu/{}/SKILL.md", s.name)
}

/// The file of a skill in the form of the extension: a header that says when the skill is
/// for, and the skill.
fn file(s: &Skill) -> String {
    // A string of JSON is one of YAML.
    let description = Value::from(description(s));
    let name = &s.name;
    format!(
        "---\nname: {name}\ndescription: {description}\n---\n\n{}\n",
        s.body
    )
}

fn entry(s: &Skill) -> Value {
    let (uri, file) = (uri(s), file(s));
    let digest = format!("sha256:{}", sha256_hex(file.as_bytes()).as_str());
    json!({
        "uri": uri,
        "frontmatter": {"name": s.name, "description": description(s)},
        "resources": [{"uri": uri, "digest": digest, "size": file.len()}],
    })
}

/// What `skills/list` gives.
pub fn entries() -> String {
    Value::from(skills().iter().map(entry).collect::<Vec<_>>()).to_string()
}

/// `skills/get`.
pub fn got(uri_of: &str) -> Result<String, Fault> {
    let s = skills().iter().find(|s| uri(s) == uri_of);
    let s = s.ok_or_else(|| unknown(uri_of))?;
    Ok(json!({ "skill": entry(s) }).to_string())
}

/// The file at `uri_of`, when it is of a skill.
pub fn read(uri_of: &str) -> Option<String> {
    let s = skills().iter().find(|s| uri(s) == uri_of)?;
    let contents = json!([{"uri": uri_of, "mimeType": "text/markdown", "text": file(s)}]);
    Some(json!({ "contents": contents }).to_string())
}
