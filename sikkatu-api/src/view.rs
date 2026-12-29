// SPDX-License-Identifier: AGPL-3.0-or-later
//! The page of the server (PR 6.9): the house beside the conversation, for the screen of this
//! device. It shows where the project stands, its plot, storeys and variants, what the checks and
//! the analysis say, its drawings, the files of the release and the last changes, and is drawn
//! again as soon as something changes. It changes nothing in a house itself: whoever touches a
//! room in it says into the conversation what is to be done, and the agent does it, with those
//! words as the reason. Which house is shown, that one is deleted, and what is right in the data
//! of a maker ([`crate::packs`]), is said to nobody: that is the business of the user alone, and no
//! operation an agent has.
//!
//! | Path under `/view` | What it is |
//! | --- | --- |
//! | (nothing), `app.js`, `solid.js`, `sheets.js`, `packs.js`, `app.css` | the page; it holds nothing of anybody, so it needs no token |
//! | `texts?lang=TAG` | its words, the same |
//! | `key` | the key of the page, for a program that has the token |
//! | `houses` | the reply of `project.list`, and as `deleted` the house that can be had back |
//! | `house/PROJECT` | [`screen::house`] with the calls at work; `?since=TAG&wait=SECONDS` answers when something else is to be shown |
//! | `house` | the same of the project called last, the one the conversation is about, or of the one the user has chosen since |
//! | `POST house/PROJECT` | the user has chosen it: it is shown until another one is called |
//! | `DELETE house/PROJECT` | the user deletes it ([`deleted`]) |
//! | `POST deleted/PROJECT` | brings the one back that was deleted last; `name` is what it is called now |
//! | `picture/PROJECT/storey/LEVEL` | a storey, SVG |
//! | `picture/PROJECT/foundation` | what the house stands on |
//! | `picture/PROJECT/plot` | the plot with the house in it |
//! | `picture/PROJECT/RUN/VARIANT/LEVEL` | a storey of a variant |
//! | `sheet/PROJECT/PATH` | a sheet of drawings, SVG ([`sikkatu_ops::sheets`]); [`screen::house`] names them by their paths |
//! | `solid/PROJECT` | the house in three dimensions, PNG ([`sikkatu_ops::solid`], PR 6.10): `look`, `storey`, `ids`, `size=W,H`, `variant=RUN.ID` for the house a variant would be, `plain=1` without letters on it, and from where: `eye=X,Y,Z`, `target=X,Y,Z`, `fov`. Its header [`CAMERA`] says from where it is seen, and what its colours mean where the picture does not |
//! | `touch/PROJECT` | the element at the pixel `at=X,Y` of the same picture, and what is known of it |
//! | `pack/PROJECT/PACK` | the data of a maker ([`crate::packs`], PR 8.3): what waits for the user, and every value with its page |
//! | `POST pack/PROJECT/PACK` | the user says what a value is, or confirms the whole |
//! | `page/PROJECT/PACK/DOC/N` | the page `N` of its document `DOC`, SVG with the values marked where they stand |
//!
//! The key. A page of a browser is no place for the token of the server: what it holds, a
//! browser may keep and show. So the page is given a key of its own ([`Key`]), made anew by
//! every server, which opens only what the page shows. It comes to the page after the `#` of
//! its address, which no browser sends anywhere.

use std::fs::{self, File};
use std::io::Read;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use sikkatu_ops::exchange::{is_linked, Look};
use sikkatu_ops::lang::{self, Lang};
use sikkatu_ops::screen::{self, Shown};
use sikkatu_ops::solid::{self, Asked};
use sikkatu_ops::{deleted, lock, project_dir, sha256_hex, sheets, CallCode, CallError, LOCK_WAIT};

use crate::calls::Calls;
use crate::token::same;
use crate::wire::Answer;

/// How often a page that waits is looked after.
const LOOK: Duration = Duration::from_millis(400);

/// The tag of a page while there is no project.
const NONE: &str = "none";

/// Where a picture in three dimensions says from where it is seen.
const CAMERA: &str = "Sikkatu-Camera";
/// The least and the most pixels of a side of such a picture, and what it has unasked.
const SIDES: std::ops::RangeInclusive<u32> = 64..=2400;
const SIZE: (u32, u32) = (900, 640);

/// The files of the page. They say themselves where they may take anything from: from this
/// server only.
const PAGE: &str = include_str!("view/page.html");
const SCRIPT: &str = include_str!("view/app.js");
const SOLID: &str = include_str!("view/solid.js");
const SHEETS: &str = include_str!("view/sheets.js");
const PACKS: &str = include_str!("view/packs.js");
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
        // How a call goes, but not what it asks the model of its client.
        ("GET", ["view" | "files", ..] | ["jobs"] | ["jobs", _]) => true,
        // A file of the user for the conversation, and a call he does not want to wait for.
        ("POST", ["blobs"]) | ("DELETE", ["jobs", _]) => true,
        // The link to SikkatuCAD, which only the user can make.
        ("GET" | "PUT" | "DELETE", ["cad"]) | ("POST", ["cad", "show", _]) => true,
        // Which house he looks at, and that he wants one no more, or again.
        ("POST" | "DELETE", ["view", "house", _]) | ("POST", ["view", "deleted", _]) => true,
        // What he has compared with the documents of a maker.
        ("POST", ["view", "pack", _, _]) => true,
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
        ["view", "solid.js"] => file("text/javascript; charset=utf-8", SOLID),
        ["view", "sheets.js"] => file("text/javascript; charset=utf-8", SHEETS),
        ["view", "packs.js"] => file("text/javascript; charset=utf-8", PACKS),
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
pub fn root_of(calls: &Calls, name: &str) -> Result<std::path::PathBuf, Answer> {
    let root = project_dir(&calls.settings.projects, name)?;
    if lock::is_project(&root) {
        return Ok(root);
    }
    let project = [("project", name.to_string())];
    Err(CallError::new(CallCode::ProjectNotFound, &project).into())
}

/// The house the user has chosen on a page, and when.
#[derive(Default)]
pub(crate) struct Chosen(Mutex<Option<(SystemTime, String)>>);

impl Chosen {
    fn set(&self, name: Option<&str>) {
        let now = name.map(|n| (SystemTime::now(), n.to_string()));
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    fn get(&self) -> Option<(SystemTime, String)> {
        let now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        now.clone()
    }
}

/// The projects, each with the time of its last call.
fn all(calls: &Calls) -> Vec<(SystemTime, String)> {
    let projects = &calls.settings.projects;
    let of = |e: fs::DirEntry| {
        let name = e.file_name().into_string().ok()?;
        let root = project_dir(projects, &name).ok()?;
        let journal = fs::metadata(root.join("ops.jsonl")).ok()?;
        let at = journal.modified().ok()?;
        lock::is_project(&root).then_some((at, name))
    };
    let all = fs::read_dir(projects).into_iter().flatten().flatten();
    all.filter_map(of).collect()
}

/// The one of the projects `all` that is to be looked at: that of the last call, or the one the
/// user has chosen since.
fn latest(calls: &Calls, mut all: Vec<(SystemTime, String)>) -> Option<String> {
    let there = |c: &(SystemTime, String)| all.iter().any(|(_, name)| *name == c.1);
    let chosen = calls.chosen.get().filter(there);
    all.extend(chosen);
    all.into_iter().max().map(|(_, name)| name)
}

/// The project the user and the agent are at.
pub fn last(calls: &Calls) -> Option<String> {
    latest(calls, all(calls))
}

/// `POST /view/house/PROJECT`: the user wants to look at `name`.
pub fn choose(calls: &Calls, name: &str) -> Result<Answer, Answer> {
    root_of(calls, name)?;
    calls.chosen.set(Some(name));
    Ok(Answer::json(200, json!({ "name": name }).to_string()))
}

/// `DELETE /view/house/PROJECT`: the user deletes `name`, unless a call is at work in it.
pub fn delete(calls: &Calls, name: &str) -> Result<Answer, Answer> {
    if calls.jobs.at_work_on(name) {
        let wait = LOCK_WAIT.as_secs().to_string();
        let params = [("wait_s", "0".to_string()), ("retry_after_s", wait)];
        return Err(CallError::new(CallCode::ProjectBusy, &params).into());
    }
    deleted::delete(&calls.settings.projects, name)?;
    if calls.chosen.get().is_some_and(|(_, chosen)| chosen == name) {
        calls.chosen.set(None);
    }
    calls.solids.clear();
    calls.leaves.clear();
    Ok(Answer::json(200, json!({ "name": name }).to_string()))
}

/// `POST /view/deleted/PROJECT`: the user wants the house back, and looks at it.
pub fn bring_back(calls: &Calls, name: &str) -> Result<Answer, Answer> {
    let name = deleted::bring_back(&calls.settings.projects, name)?;
    calls.chosen.set(Some(&name));
    Ok(Answer::json(200, json!({ "name": name }).to_string()))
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
        let all = all(calls);
        let alone = all.len() < 2;
        let name = name.map(str::to_string).or_else(|| latest(calls, all));
        match name {
            // There is no project yet.
            None if since != Some(NONE) => return Ok(said(NONE, Value::Null)),
            None => {}
            Some(name) => {
                let root = root_of(calls, &name)?;
                calls.looked.at(&name);
                let at_work = at_work(calls, &name);
                let linked = is_linked(&root, calls.settings.cad.as_deref());
                let stamp = screen::stamp(&root);
                let now = Some((name.clone(), stamp, at_work.clone(), linked, alone));
                if seen != now {
                    let mut house = screen::house(&root)?;
                    house["ways"] = ways(calls, &name);
                    house["linked"] = linked.into();
                    // Of several, what is said has to name the one it is about.
                    house["alone"] = alone.into();
                    house["solid"] = solid::can().into();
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

/// The changes with which the house comes out that the last call has refused, each checked by
/// building it (PR 3.19): in words. Null when the last call was no such refusal.
fn ways(calls: &Calls, name: &str) -> Value {
    let refused = calls.jobs.last_on(name);
    let reply = refused.filter(|(op, _)| *op == "plan.generate");
    let reply = reply.and_then(|(_, json)| serde_json::from_str::<Value>(&json?).ok());
    let reply = reply.unwrap_or_default();
    let of = reply
        .pointer("/error/data/report/ways")
        .and_then(Value::as_array);
    let texts: Vec<&Value> = of.into_iter().flatten().map(|w| &w["text"]).collect();
    match texts.len() {
        0 => Value::Null,
        _ => json!(texts),
    }
}

/// The calls at work on the project `name`.
fn at_work(calls: &Calls, name: &str) -> Vec<Value> {
    let all: Value = serde_json::from_str(&calls.jobs.list()).unwrap_or_default();
    let ours = |j: &&Value| j["state"] == "running" && j["project"] == name;
    let of = |j: &Value| {
        let stopping = j["stopping"] == true;
        let mut one = json!({"job": j["job"], "op": j["op"], "since": j["asked_at"]});
        one["stopping"] = stopping.into();
        one["progress"] = j["progress"].clone();
        one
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
        [run, candidate, place, level] => match place.parse() {
            Ok(place) => Shown::Cooled {
                run,
                candidate,
                place,
                level,
            },
            Err(_) => return Ok(None),
        },
        _ => return Ok(None),
    };
    Ok(screen::picture(&root_of(calls, name)?, shown)?.map(drawing))
}

/// The sheet `path` of the project `name`.
pub fn sheet(calls: &Calls, name: &str, path: &str) -> Result<Option<Answer>, Answer> {
    Ok(sheets::picture(&root_of(calls, name)?, path)?.map(drawing))
}

fn drawing(svg: String) -> Answer {
    // A file that is opened by itself runs nothing either.
    Answer::new(200, "image/svg+xml; charset=utf-8", svg)
        .with("Content-Security-Policy", "default-src 'none'")
}

/// `N` numbers parted by commas.
pub fn numbers<const N: usize>(text: &str) -> Option<[f64; N]> {
    let all: Option<Vec<f64>> = text.split(',').map(|n| n.trim().parse().ok()).collect();
    let all = all.filter(|a| a.iter().all(|n| n.is_finite()))?;
    all.try_into().ok()
}

/// What picture in three dimensions is asked for by the fields that `take` gives; else the
/// field that is not to be understood.
pub fn asked(mut take: impl FnMut(&str) -> Option<String>) -> Result<Asked, String> {
    let mut read = |name: &str| take(name).filter(|t| !t.is_empty());
    let odd = |name: &str, text: &str| format!("{name}={text}");
    let look = read("look").unwrap_or_else(|| "house".into());
    let look = match serde_json::from_value(json!(look)) {
        // The sheet of the variants is a drawing.
        Ok(Look::Variants) | Err(_) => return Err(odd("look", &look)),
        Ok(look) => look,
    };
    let size = match read("size") {
        None => SIZE,
        Some(t) => {
            let side = |n: f64| Some(n as u32).filter(|n| SIDES.contains(n));
            let both = numbers::<2>(&t).and_then(|[w, h]| side(w).zip(side(h)));
            both.ok_or_else(|| odd("size", &t))?
        }
    };
    let mut camera = json!({});
    for name in ["eye", "target"] {
        if let Some(t) = read(name) {
            camera[name] = json!(numbers::<3>(&t).ok_or_else(|| odd(name, &t))?);
        }
    }
    if let Some(t) = read("fov") {
        camera["fov"] = json!(numbers::<1>(&t).ok_or_else(|| odd("fov", &t))?[0]);
    }
    let ids = read("ids").unwrap_or_default();
    let variant = read("variant");
    let variant = match variant.as_deref().map(|v| v.split_once('.')) {
        Some(None) => return Err(odd("variant", &variant.unwrap_or_default())),
        of => of.flatten().map(|(run, id)| (run.into(), id.into())),
    };
    Ok(Asked {
        variant,
        look,
        storey: read("storey"),
        ids: ids
            .split(',')
            .filter(|i| !i.is_empty())
            .map(Into::into)
            .collect(),
        camera: Some(camera).filter(|c| c["eye"].is_array()),
        size,
        plain: read("plain").is_some(),
    })
}

/// The house `name` in three dimensions.
pub fn solid(calls: &Calls, name: &str, asked: &Asked) -> Result<Answer, Answer> {
    let drawn = calls.solids.draw(&root_of(calls, name)?, asked)?;
    let of = &drawn.said["camera"];
    let mut camera = json!({
        "eye": of["eye"],
        "target": of["target"],
        "fov": of["fov"],
        // The least and the greatest x, y and z of what is seen, metres.
        "box": drawn.said["fit"]["bbox"],
    });
    if asked.look == Look::Roof {
        // From how much to how much each colour is.
        let steps = drawn.said["legend"].as_array().into_iter().flatten();
        let steps = steps.filter(|s| s["none"] != true);
        let steps = steps.map(|s| json!([s["color"], s["from"], s["to"]]));
        camera["legend"] = steps.collect();
    }
    Ok(Answer::new(200, "image/png", drawn.png).with(CAMERA, camera.to_string()))
}

/// What is at the pixel `at` of that picture.
pub fn touch(
    calls: &Calls,
    name: &str,
    asked: &Asked,
    (x, y): (f64, f64),
) -> Result<Answer, Answer> {
    let at = (x.max(0.0) as u32, y.max(0.0) as u32);
    let found = calls.solids.touched(&root_of(calls, name)?, asked, at)?;
    Ok(Answer::json(200, found.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_asked_for_in_words_and_numbers() {
        let of = |query: &str| {
            let mut given: Vec<(&str, &str)> =
                query.split('&').filter_map(|p| p.split_once('=')).collect();
            asked(|name| {
                let at = given.iter().position(|(n, _)| *n == name)?;
                Some(given.remove(at).1.to_string())
            })
        };
        let usual = of("").unwrap();
        assert_eq!((usual.size, usual.camera), (SIZE, None));
        let one = of("look=way&storey=lvl-1&ids=col-1,col-2&size=400,300").unwrap();
        assert_eq!(one.look, Look::Way);
        assert_eq!((one.size, one.ids.len()), ((400, 300), 2));
        assert_eq!(of("look=roof").unwrap().look, Look::Roof);
        let from = of("eye=1,2.5,-3&target=0,0,0&fov=30").unwrap().camera;
        let expected = json!({"eye": [1.0, 2.5, -3.0], "target": [0.0, 0.0, 0.0], "fov": 30.0});
        assert_eq!(from, Some(expected));

        let of_run = of("variant=plan-0123456789ab.c2&plain=1").unwrap();
        assert_eq!(of_run.variant.unwrap().1, "c2");
        assert!(of_run.plain);
        for wrong in [
            "look=rafters",
            "look=variants",
            "variant=c2",
            "size=9,9",
            "size=10",
            "eye=1,2",
            "eye=1,2,NaN",
        ] {
            assert_eq!(of(wrong).unwrap_err(), wrong);
        }
    }

    #[test]
    fn a_key_opens_what_the_page_shows() {
        for (method, path) in [
            ("GET", "view/houses"),
            ("GET", "view/house/p"),
            ("GET", "view/solid/p"),
            ("GET", "view/sheet/p/drawings/R-01_notes.dxf"),
            ("GET", "view/pack/p/midea-v6r"),
            ("GET", "view/page/p/midea-v6r/d1/25"),
            ("POST", "view/pack/p/midea-v6r"),
            ("PUT", "cad"),
            ("POST", "cad/show/p"),
            ("GET", "files/p/out/model.ifc"),
            ("GET", "jobs"),
            ("POST", "blobs"),
            ("DELETE", "jobs/j-1"),
            ("POST", "view/house/p"),
            ("DELETE", "view/house/p"),
            ("POST", "view/deleted/p"),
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
            ("PUT", "view/house/p"),
            ("POST", "view/houses"),
            ("DELETE", "view/deleted/p"),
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
