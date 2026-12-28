// SPDX-License-Identifier: AGPL-3.0-or-later
//! The makers' data on the page (PR 8.3): the user looks at what was read from a document beside
//! the page it is from, says what of it is right, and confirms it.
//!
//! These are the only operations a page calls, `vendor.set` and `vendor.confirm`. No agent may
//! call them, and whoever is at the page is the user: its key opens this and the token of the
//! server does not.

use serde::Deserialize;
use serde_json::{json, Value};
use sikkatu_ops::{dispatch_with, packs, Actor, Call, Channel, Sha256Hex};

use crate::calls::Calls;
use crate::view::root_of;
use crate::wire::Answer;

/// What the user says to a pack.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Said {
    /// He has compared it with its documents: the hash of what he has seen.
    confirm: Option<Sha256Hex>,
    /// The value he speaks of.
    path: Option<String>,
    /// What it is: one of those that were read.
    value: Option<Value>,
    /// The same as he writes it.
    text: Option<String>,
    /// That there is none.
    #[serde(default)]
    none: bool,
    /// Where he has it from.
    reason: Option<String>,
}

/// `GET /view/pack/PROJECT/PACK`.
pub(crate) fn one(calls: &Calls, project: &str, pack: &str) -> Result<Option<Answer>, Answer> {
    let told = packs::pack(&root_of(calls, project)?, pack)?;
    Ok(told.map(|v| Answer::json(200, v.to_string())))
}

/// `GET /view/page/PROJECT/PACK/DOC/N`.
pub(crate) fn page(
    calls: &Calls,
    project: &str,
    [pack, doc, number]: [&str; 3],
) -> Result<Option<Answer>, Answer> {
    let Ok(number) = number.parse() else {
        return Ok(None);
    };
    let svg = calls
        .leaves
        .page(&root_of(calls, project)?, pack, doc, number)?;
    Ok(svg.map(|svg| {
        Answer::new(200, "image/svg+xml; charset=utf-8", svg).with(
            "Content-Security-Policy",
            "default-src 'none'; img-src data:",
        )
    }))
}

/// `POST /view/pack/PROJECT/PACK` with what the user says; the pack as it is then, or as `told`
/// why what he has written is no value.
pub(crate) fn said(
    calls: &Calls,
    project: &str,
    pack: &str,
    body: &[u8],
) -> Result<Answer, Answer> {
    let root = root_of(calls, project)?;
    let odd = || Answer::refuse(400, "call-not-json", &[]);
    let said: Said = serde_json::from_slice(body).map_err(|_| odd())?;
    let reason = said.reason.unwrap_or_default();
    let set = |path: &str, value: &Value| {
        let args = json!({"pack": pack, "path": path, "value": value, "reason": reason});
        ("vendor.set", args)
    };
    let all: Vec<(&str, Value)> = match (said.confirm, said.path, said.value, said.text) {
        (Some(sha), None, None, None) => {
            vec![("vendor.confirm", json!({"pack": pack, "sha256": sha}))]
        }
        (None, Some(path), None, None) if said.none => vec![set(&path, &Value::Null)],
        (None, Some(path), Some(value), None) => vec![set(&path, &value)],
        (None, Some(path), None, Some(text)) => {
            match packs::written(&root, pack, &path, &text)? {
                Ok(all) => all.iter().map(|(path, value)| set(path, value)).collect(),
                // It is no fault of the request: the user reads why, and writes it otherwise.
                Err(why) => return Ok(Answer::json(200, json!({ "told": why }).to_string())),
            }
        }
        _ => return Err(odd()),
    };
    let mut env = calls.env(Channel::Http);
    env.actor = Actor::User;
    for (op, args) in all {
        let mut call = Call::new(op);
        call.args = args;
        call.project = Some(project.to_string());
        call.reason = Some(reason.clone()).filter(|r| !r.trim().is_empty());
        let reply = dispatch_with(calls.settings.registry, &call, &env);
        if let Some(e) = reply.error {
            return Err(e.into());
        }
    }
    one(calls, project, pack)?.ok_or_else(odd)
}
