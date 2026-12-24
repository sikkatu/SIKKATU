// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page of the server (PR 6.9): the house beside the conversation, for the screen of this
//! device. It shows where the project stands, its plot, storeys and variants, what the checks and
//! the analysis say, the files of the release and the last changes, and is drawn again as soon
//! as something changes. It changes nothing itself: whoever touches a room in it says into the
//! conversation what is to be done, and the agent does it, with those words as the reason.
//!
//! | Path under `/view` | What it is |
//! | --- | --- |
//! | (nothing), `app.js`, `app.css` | the page; it holds nothing of anybody, so it needs no token |
//! | `texts?lang=TAG` | its words, the same |
//! | `key` | the key of the page, for a program that has the token |
//! | `houses` | the reply of `project.list` |
//! | `house/PROJECT` | [`screen::house`] with the calls at work; `?since=TAG&wait=SECONDS` answers when something else is to be shown |
//! | `house` | the same of the project called last: the one the conversation is about |
//! | `picture/PROJECT/storey/LEVEL` | a storey, SVG |
//! | `picture/PROJECT/foundation` | what the house stands on |
//! | `picture/PROJECT/plot` | the plot with the house in it |
//! | `picture/PROJECT/RUN/VARIANT/LEVEL` | a storey of a variant |
//!
//! The key. A page of a browser is no place for the token of the server: what it holds, a
//! browser may keep and show. So the page is given a key of its own ([`Key`]), made anew by
//! every server, which opens only what the page shows. It comes to the page after the `#` of
//! its address, which no browser sends anywhere.

use std::fs::{self, File};
use std::io::Read;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sikkatu_ops::lang::{self, Lang};
use sikkatu_ops::screen::{self, Shown};
use sikkatu_ops::{lock, project_dir, sha256_hex, CallCode, CallError};

use crate::calls::Calls;
use crate::token::same;
use crate::wire::Answer;

/// How often a page that waits is looked after.
const LOOK: Duration = Duration::from_millis(400);

/// The tag of a page while there is no project.
const NONE: &str = "none";

/// The files of the page. They say themselves where they may take anything from: from this
/// server only.
const PAGE: &str = include_str!("view/page.html");
const SCRIPT: &str = include_str!("view/app.js");
const STYLE: &str = include_str!("view/app.css");
const FROM_HERE: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    img-src 'self' data: blob:; connect-src 'self'; base-uri 'none'; form-action 'none'";

/// The key of the page of one server.
pub struct Key(String);

impl Key {
    pub fn new() -> std::io::Result<Key> {
        let mut random = [0u8; 16];
        File::open("/dev/urandom")?.read_exact(&mut random)?;
        Ok(Key(random.iter().map(|b| format!("{b:02x}")).collect()))
    }

    pub fn is(&self, given: &str) -> bool {
        same(&self.0, given)
    }

    /// The answer to a program that wants to show the page.
    pub fn told(&self) -> Answer {
        Answer::json(200, json!({ "key": self.0 }).to_string())
    }
}

/// What a page may ask for with its key.
pub fn opens(method: &str, names: &[&str]) -> bool {
    match (method, names) {
        // The key itself is for a program only.
        ("GET", ["view", "key"]) => false,
        ("GET", ["view" | "files" | "jobs", ..]) => true,
        // A file of the user for the conversation, and a call he does not want to wait for.
        ("POST", ["blobs"]) | ("DELETE", ["jobs", _]) => true,
        _ => false,
    }
}

/// A file of the page, or its words in the language `tag`; none for another path.
pub fn open_to_all(names: &[&str], tag: Option<&str>) -> Option<Answer> {
    let file = |kind, text: &str| {
        Answer::new(200, kind, text)
            .with("Content-Security-Policy", FROM_HERE)
            .with("Referrer-Policy", "no-referrer")
    };
    Some(match names {
        ["view"] => file("text/html; charset=utf-8", PAGE),
        ["view", "app.js"] => file("text/javascript; charset=utf-8", SCRIPT),
        ["view", "app.css"] => file("text/css; charset=utf-8", STYLE),
        ["view", "texts"] => {
            let l = tag.map_or_else(lang::current, nearest);
            let mut v = lang::with(l, || screen::words()["page"].clone());
            v["lang"] = l.tag().into();
            Answer::json(200, v.to_string())
        }
        _ => return None,
    })
}

/// The language of the user for a tag a browser or a tablet gives: `zh-Hans-CN`, `es-419`.
fn nearest(tag: &str) -> Lang {
    let begins = |t: &str| t.split(['-', '_']).next().unwrap_or("").to_lowercase();
    let same = |l: &Lang| begins(l.tag()) == begins(tag);
    let known = Lang::ALL.into_iter().find(same);
    Lang::parse(tag).or(known).unwrap_or(Lang::En)
}

/// The directory of the project `name`.
fn root_of(calls: &Calls, name: &str) -> Result<std::path::PathBuf, Answer> {
    let root = project_dir(&calls.settings.projects, name)?;
    if lock::is_project(&root) {
        return Ok(root);
    }
    let project = [("project", name.to_string())];
    Err(CallError::new(CallCode::ProjectNotFound, &project).into())
}

/// The project of the last call.
fn last(calls: &Calls) -> Option<String> {
    let projects = &calls.settings.projects;
    let of = |e: fs::DirEntry| {
        let name = e.file_name().into_string().ok()?;
        let root = project_dir(projects, &name).ok()?;
        let journal = fs::metadata(root.join("ops.jsonl")).ok()?;
        let at = journal.modified().ok()?;
        lock::is_project(&root).then_some((at, name))
    };
    let all = fs::read_dir(projects).ok()?;
    all.flatten().filter_map(of).max().map(|(_, name)| name)
}

/// The house `name`, or the one the conversation is about; to a page that has it as the tag
/// `since` says, when there is something else to show, or at `until` with nothing new.
pub fn house(
    calls: &Calls,
    name: Option<&str>,
    since: Option<&str>,
    until: Instant,
    left: impl Fn() -> bool,
) -> Result<Answer, Answer> {
    let said = |tag: &str, house: Value| {
        let v = json!({"tag": tag, "house": house});
        Answer::json(200, v.to_string())
    };
    let mut seen = None;
    loop {
        let name = name.map(str::to_string).or_else(|| last(calls));
        match name {
            // There is no project yet.
            None if since != Some(NONE) => return Ok(said(NONE, Value::Null)),
            None => {}
            Some(name) => {
                let root = root_of(calls, &name)?;
                let at_work = at_work(calls, &name);
                let now = Some((name.clone(), screen::stamp(&root), at_work.clone()));
                if seen != now {
                    let mut house = screen::house(&root)?;
                    house["name"] = name.into();
                    house["jobs"] = in_words(at_work, &house["lang"]);
                    let tag = sha256_hex(house.to_string().as_bytes());
                    let tag = &tag.as_str()[..16];
                    if since != Some(tag) {
                        return Ok(said(tag, house));
                    }
                    seen = now;
                }
            }
        }
        if Instant::now() >= until || left() {
            let v = json!({"tag": since, "same": true});
            return Ok(Answer::json(200, v.to_string()));
        }
        std::thread::sleep(LOOK);
    }
}

/// The calls at work on the project `name`.
fn at_work(calls: &Calls, name: &str) -> Vec<Value> {
    let all: Value = serde_json::from_str(&calls.jobs.list()).unwrap_or_default();
    let ours = |j: &&Value| j["state"] == "running" && j["project"] == name;
    let of = |j: &Value| {
        let stopping = j["stopping"] == true;
        json!({"job": j["job"], "op": j["op"], "since": j["asked_at"], "stopping": stopping})
    };
    all["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(ours)
        .map(of)
        .collect()
}

/// Those of `jobs` that change something, with what each does in the language `tag`.
fn in_words(jobs: Vec<Value>, tag: &Value) -> Value {
    let l = tag.as_str().and_then(Lang::parse).unwrap_or(Lang::En);
    let words = lang::with(l, || &screen::words()["ops"]);
    let of = |mut j: Value| {
        j["what"] = words[j["op"].as_str()?].as_str()?.into();
        Some(j)
    };
    jobs.into_iter().filter_map(of).collect()
}

/// The picture `names` name of the project `name`.
pub fn picture(calls: &Calls, name: &str, names: &[&str]) -> Result<Option<Answer>, Answer> {
    let shown = match names {
        ["storey", level] => Shown::Storey(level),
        ["foundation"] => Shown::Foundation,
        ["plot"] => Shown::Plot,
        [run, candidate, level] => Shown::Variant {
            run,
            candidate,
            level,
        },
        _ => return Ok(None),
    };
    let svg = screen::picture(&root_of(calls, name)?, shown)?;
    Ok(svg.map(|svg| {
        // A file that is opened by itself runs nothing either.
        Answer::new(200, "image/svg+xml; charset=utf-8", svg)
            .with("Content-Security-Policy", "default-src 'none'")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_opens_what_the_page_shows() {
        for (method, path) in [
            ("GET", "view/houses"),
            ("GET", "view/house/p"),
            ("GET", "files/p/out/model.ifc"),
            ("GET", "jobs"),
            ("POST", "blobs"),
            ("DELETE", "jobs/j-1"),
        ] {
            let names: Vec<&str> = path.split('/').collect();
            assert!(opens(method, &names), "{method} {path}");
        }
        for (method, path) in [
            ("GET", "view/key"),
            ("POST", "call"),
            ("POST", "tools/plan_generate"),
            ("POST", "mcp"),
            ("POST", "stop"),
            ("GET", "ops"),
            ("GET", "projects"),
            ("POST", "view/house/p"),
        ] {
            let names: Vec<&str> = path.split('/').collect();
            assert!(!opens(method, &names), "{method} {path}");
        }
        let (one, other) = (Key::new().unwrap(), Key::new().unwrap());
        assert!(one.is(&one.0) && !one.is(&other.0) && !one.is(""));
    }

    #[test]
    fn the_words_of_the_page_are_in_the_language_of_the_tablet() {
        for (tag, expected) in [
            ("ru-RU", Lang::Ru),
            ("zh-Hans-CN", Lang::ZhCn),
            ("es-419", Lang::EsMx),
            ("th", Lang::Th),
            ("en_US", Lang::En),
            ("pt-BR", Lang::En),
            ("", Lang::En),
        ] {
            assert_eq!(nearest(tag), expected, "{tag}");
        }
    }
}
