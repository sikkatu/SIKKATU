// SPDX-License-Identifier: AGPL-3.0-or-later
//! The server and SikkatuCAD, the application of the same device in which the user sees the
//! house from all sides (PR 6.10, [`sikkatu_ops::exchange`]).
//!
//! | Method and path | What it does |
//! | --- | --- |
//! | `GET /cad` | whether SikkatuCAD is linked and answers |
//! | `PUT /cad` | links it: `{"token": "...", "port": 8765}`, the token copied from its screen "API for agents"; it is tried before it is kept, and `told` says what is in the way |
//! | `DELETE /cad` | forgets the token |
//! | `POST /cad/show/PROJECT` | sends the house and has it shown, `{"show": "way", "ids": [...]}`; `?wait=SECONDS` for a SikkatuCAD that is on its way to the screen |
//!
//! While it is linked, the server keeps the two at one by itself ([`keep`]): what changes in the
//! project that is worked at goes there, and what the user makes there comes here. So nobody has
//! to think of sending, neither the agent nor the user. The changes of the project stay the
//! business of the operations: what comes is brought by `edits.fetch`, with its line in the
//! journal.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_ops::exchange::{is_linked, link_state, make_link, present, PublishArgs};
use sikkatu_ops::{dispatch_with, edits, lock, project_dir, screen, CallCode, CallError, Channel};

use crate::calls::Calls;
use crate::view;
use crate::wire::Answer;

/// How often the keeper looks whether something has changed.
const BEAT: Duration = Duration::from_secs(1);
/// How often it asks SikkatuCAD what the user has made there, while somebody looks at the house.
const ASK: Duration = Duration::from_secs(3);
/// How long it lets SikkatuCAD alone that has not answered.
const LEAVE: Duration = Duration::from_secs(15);
/// A page that has not asked for the house so long is looked at no more.
const LOOKED: Duration = Duration::from_secs(60);

/// What a user gives to link SikkatuCAD.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    token: String,
    #[serde(default)]
    port: Option<u16>,
}

/// The project a page has asked for last, and when.
#[derive(Default)]
pub(crate) struct Looked(Mutex<Option<(String, Instant)>>);

impl Looked {
    pub fn at(&self, project: &str) {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *last = Some((project.to_string(), Instant::now()));
    }

    /// The project that is looked at now.
    fn now(&self) -> Option<String> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (name, at) = last.as_ref()?;
        (at.elapsed() < LOOKED).then(|| name.clone())
    }
}

/// `GET /cad`.
pub(crate) fn state(calls: &Calls) -> Answer {
    let state = link_state(calls.settings.cad.as_deref());
    Answer::json(200, state.to_string())
}

/// `PUT /cad` with the body `given`.
pub(crate) fn link(calls: &Calls, given: &[u8]) -> Result<Answer, Answer> {
    let given: Given =
        serde_json::from_slice(given).map_err(|_| Answer::refuse(400, "call-not-json", &[]))?;
    // What is in the way is no fault of the request: the user reads it as it is.
    if let Err(why) = make_link(file(calls)?, given.port, &given.token) {
        let state = json!({"linked": false, "told": why});
        return Ok(Answer::json(200, state.to_string()));
    }
    Ok(state(calls))
}

/// `DELETE /cad`.
pub(crate) fn unlink(calls: &Calls) -> Result<Answer, Answer> {
    // One that is not there is forgotten already.
    let _ = std::fs::remove_file(file(calls)?);
    Ok(state(calls))
}

/// Where the link of this machine stands.
fn file(calls: &Calls) -> Result<&Path, Answer> {
    let none = || {
        let reason = [("reason", "no home directory".to_string())];
        CallError::new(CallCode::Internal, &reason)
    };
    Ok(calls.settings.cad.as_deref().ok_or_else(none)?)
}

/// `POST /cad/show/PROJECT` with `asked`, the arguments of `out.publish`, for a SikkatuCAD that
/// comes to the screen by `until`.
pub(crate) fn show(
    calls: &Calls,
    root: &Path,
    asked: Value,
    until: Instant,
) -> Result<Answer, Answer> {
    let a: PublishArgs =
        serde_json::from_value(asked).map_err(|_| Answer::refuse(400, "call-not-json", &[]))?;
    let told = present(root, calls.settings.cad.as_deref(), &a, until)?;
    Ok(Answer::json(200, told.to_string()))
}

/// What the keeper has seen of a project.
struct Seen {
    name: String,
    /// The project as it was sent last.
    sent: String,
    /// As it was a beat ago: what is still changing is not sent.
    before: String,
    asked: Instant,
}

/// Keeps SikkatuCAD at one with the project that is worked at: the one a page looks at, else the
/// one of the last call. It never ends.
pub(crate) fn keep(calls: &Arc<Calls>) -> ! {
    let mut seen: Option<Seen> = None;
    loop {
        sleep(BEAT);
        if let Err(Left) = beat(calls, &mut seen) {
            sleep(LEAVE);
        }
    }
}

/// SikkatuCAD does not answer.
struct Left;

fn beat(calls: &Arc<Calls>, seen: &mut Option<Seen>) -> Result<(), Left> {
    let looked = calls.looked.now();
    let Some(name) = looked.clone().or_else(|| view::last(calls)) else {
        return Ok(());
    };
    let Ok(root) = project_dir(&calls.settings.projects, &name) else {
        return Ok(());
    };
    // A call at work will change something yet.
    let busy = || calls.jobs.at_work_on(&name);
    let link = calls.settings.cad.as_deref();
    if !lock::is_project(&root) || busy() || !is_linked(&root, link) {
        return Ok(());
    }
    let now = screen::stamp(&root);
    let was = match seen.take().filter(|s| s.name == name) {
        Some(was) => seen.insert(was),
        None => seen.insert(Seen {
            name: name.clone(),
            sent: String::new(),
            before: String::new(),
            asked: Instant::now(),
        }),
    };
    if was.sent != now {
        if was.before == now {
            let went = present(&root, link, &PublishArgs::default(), Instant::now());
            left(went.unwrap_or_default())?;
            // A project that is not whole now is looked at again when it has changed.
            was.sent = screen::stamp(&root);
        }
        was.before = now;
        return Ok(());
    }
    if looked.is_some() && was.asked.elapsed() >= ASK {
        was.asked = Instant::now();
        return bring(calls, &root, &name);
    }
    Ok(())
}

fn left(told: Value) -> Result<(), Left> {
    match told["findings"].as_array() {
        Some(f) if !f.is_empty() => Err(Left),
        _ => Ok(()),
    }
}

/// Brings what the user has made in SikkatuCAD, when there is something.
fn bring(calls: &Calls, root: &Path, name: &str) -> Result<(), Left> {
    if !edits::has_news(root, calls.settings.cad.as_deref()).ok_or(Left)? {
        return Ok(());
    }
    let env = calls.env(Channel::Http);
    let reply = dispatch_with(calls.settings.registry, &edits::fetch(name), &env);
    left(reply.result.unwrap_or_default())
}
