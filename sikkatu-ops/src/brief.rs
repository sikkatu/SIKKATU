// SPDX-License-Identifier: AGPL-3.0-or-later
//! The operations of the brief and the site (PR 3.2): `brief.parse`, `brief.missing`,
//! `brief.summary`, `brief.confirm` and `site.set`. The work is `sikkatu-brief`'s; here
//! are the arguments, the model of the call and the codes.
//!
//! `brief.parse {text, asked?, facts?}` reads one reply of the user: `facts` of an outside
//! agent when given (the model of Sikkatu is not called), else the model of the call, else
//! (`--llm off`) the fallback reading of simple briefs; a plain yes or no ("Yes, now it is
//! all right", "No, not so") is read by none and states nothing (PR 3.12), and a reading
//! that states nothing leaves the brief as it is. When the model does not answer, the
//! fallback reads the words and the answer says why (`model_failed`, PR 3.12). `asked` is what the dialogue told
//! the user before the reply (PR 3.11): the model reads a short answer ("three") with the
//! question it answers; it is never a fact itself. Words that only say again what the
//! brief says (`said_again`) leave it as it was, so a "yes" to its summary does not make
//! the summary the user saw stale. The quotes of every statement
//! are checked against `text` whoever made them; the text is kept in
//! `inputs/blobs/<sha256>`. A contradiction is `op-failed` with `brief-conflict`, a wrong
//! answer of the model `op-failed` with `llm-invalid-output`: nothing is written then.
//! A quote the model wrote with a slip (the user's typo corrected) is found and becomes
//! the user's own words before anything is applied (PR 3.12).
//! An instruction the guard finds in the brief sent to the model (a caption of a sketch)
//! goes there flagged and is named in `flagged` of the answer (PR 3.6). Heavy things the
//! words name (a water tank, a grand piano) are in `things`: the brief does not keep them,
//! `loads.extra` does (PR 4.8).
//!
//! Every statement is held to the limits of a reply (`data/brief_limits.json`, PR 3.10)
//! whoever made it: `facts` beyond them are refused with `brief-facts-invalid` and the
//! problems, the model repairs its answer, and the fallback leaves the statement out and
//! names it in `not_taken` (its words, where and why).

use std::fs;
use std::io::Write;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sikkatu_brief::fallback::{kinds_of, parse_fallback_for};
use sikkatu_brief::{
    answer_problems, apply, defaults_of, missing, parse_request, speak, summary, summary_hash,
    BriefFacts, SiteSet,
};
use sikkatu_model::{sha256_hex, Code, Confirmation, Issue, Project, Sha256Hex};

use crate::call::{CallCode, CallError, LlmMode};
use crate::journal::Effect;
use crate::llm::call_error;
use crate::ops::{op_failed, NoArgs};
use crate::registry::{
    parse_args, schema_of, typed, Args, ArgsError, EffectRule, Kind, LlmUse, OpCtx, OpDef,
};

/// The longest text of one reply, in bytes: a longer input belongs in a file.
pub const TEXT_MAX: usize = 4096;

/// The longest reply of the user to a summary, in characters.
pub const REPLY_MAX: usize = 1000;

/// The longest `asked` of `brief.parse`, in bytes: the model reads its last
/// [`sikkatu_brief::ASKED_MAX`] characters.
pub const ASKED_BYTES_MAX: usize = 16 * 1024;

/// `brief.parse {text, asked?, facts?}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefParseArgs {
    /// The user's words, as they said them.
    pub text: String,
    /// What the user was told before these words: the question a short answer answers
    /// (PR 3.11). Data for the model, never a fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    /// What an outside agent read in `text`; then the model of Sikkatu is not called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facts: Option<BriefFacts>,
}

impl Args for BriefParseArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.text.trim().is_empty() {
            return Err(ArgsError::new("/text", "arg-missing"));
        }
        if self.text.len() > TEXT_MAX {
            return Err(ArgsError::new("/text", "arg-too-long"));
        }
        if self
            .asked
            .as_ref()
            .is_some_and(|a| a.len() > ASKED_BYTES_MAX)
        {
            return Err(ArgsError::new("/asked", "arg-too-long"));
        }
        Ok(())
    }
}

/// `brief.confirm {summary_hash, owner_reply}`.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefConfirmArgs {
    /// The hash `brief.summary` gave with the summary the user saw.
    pub summary_hash: Sha256Hex,
    /// The user's answer to the summary, in their words.
    pub owner_reply: String,
}

impl Args for BriefConfirmArgs {
    fn check(&self) -> Result<(), ArgsError> {
        if self.owner_reply.trim().is_empty() {
            return Err(ArgsError::new("/owner_reply", "arg-missing"));
        }
        if self.owner_reply.chars().count() > REPLY_MAX {
            return Err(ArgsError::new("/owner_reply", "arg-too-long"));
        }
        Ok(())
    }
}

/// `brief.lang {lang}` (PR 3.17): the project speaks another language at the user's
/// request.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BriefLangArgs {
    /// The language: `ru`, `en`, `zh-CN`, `th` or `es-MX`.
    pub lang: sikkatu_model::lang::Lang,
}

impl Args for BriefLangArgs {}

impl Args for SiteSet {}

fn def(
    name: &'static str,
    effect: Effect,
    llm: LlmUse,
    kind: Kind,
    args: fn(&Value) -> Result<Value, ArgsError>,
    schema: fn() -> Value,
) -> OpDef {
    OpDef {
        name,
        effect: EffectRule::Fixed(effect),
        llm,
        agent: true,
        phase: 3,
        kind,
        args,
        schema,
        prepare: None,
    }
}

/// The operations of the brief, the sketch, the site and the boreholes, in the order of
/// the catalog (the sketch and the boreholes are `crate::inputs`, the plot from a map or a
/// paper `crate::plot`).
pub fn ops() -> Vec<OpDef> {
    use Effect::*;
    let mut all = vec![
        def(
            "brief.parse",
            Additive,
            LlmUse::Optional,
            Kind::Write(brief_parse),
            parse_args::<BriefParseArgs>,
            schema_of::<BriefParseArgs>,
        ),
        def(
            "brief.missing",
            Read,
            LlmUse::None,
            Kind::Read(brief_missing),
            parse_args::<NoArgs>,
            schema_of::<NoArgs>,
        ),
        def(
            "brief.summary",
            Read,
            LlmUse::None,
            Kind::Read(brief_summary),
            parse_args::<NoArgs>,
            schema_of::<NoArgs>,
        ),
        def(
            "brief.confirm",
            Additive,
            LlmUse::None,
            Kind::Write(brief_confirm),
            parse_args::<BriefConfirmArgs>,
            schema_of::<BriefConfirmArgs>,
        ),
        def(
            "brief.lang",
            Additive,
            LlmUse::None,
            Kind::Write(brief_lang),
            parse_args::<BriefLangArgs>,
            schema_of::<BriefLangArgs>,
        ),
    ];
    all.extend(crate::inputs::sketch_ops());
    all.push(def(
        "site.set",
        Additive,
        LlmUse::None,
        Kind::Write(site_set),
        parse_args::<SiteSet>,
        schema_of::<SiteSet>,
    ));
    all.extend(crate::plot::ops());
    all.extend(crate::inputs::geology_ops());
    all
}

fn internal(e: impl std::fmt::Display) -> CallError {
    CallError::new(CallCode::Internal, &[("reason", e.to_string())])
}

/// Keeps `text` in `inputs/blobs/<sha256>`; the name is its hash.
fn keep_text(ctx: &OpCtx, text: &str) -> Result<String, CallError> {
    let hash = sha256_hex(text.as_bytes()).as_str().to_string();
    if !ctx.touches_files() {
        return Ok(hash);
    }
    let dir = ctx.root.join("inputs").join("blobs");
    let path = dir.join(&hash);
    if path.exists() {
        return Ok(hash);
    }
    fs::create_dir_all(&dir).map_err(internal)?;
    let tmp = dir.join(format!("{hash}.tmp"));
    let mut f = fs::File::create(&tmp).map_err(internal)?;
    f.write_all(text.as_bytes())
        .and_then(|()| f.sync_all())
        .map_err(internal)?;
    fs::rename(&tmp, &path).map_err(internal)?;
    Ok(hash)
}

/// The language of the user (PR 3.17): an empty brief takes it from the first words
/// with letters; a brief of an older schema keeps the language of its rooms. The texts
/// of the call follow it from here.
fn take_lang(model: &mut Project, text: &str) {
    if model.brief.lang.is_some() {
        return;
    }
    if let Some(l) = crate::lang::for_words(model, text) {
        model.brief.lang = Some(l);
        crate::lang::set(l);
    }
}

/// Who read the words: an outside agent, the model of Sikkatu, or the fallback.
fn brief_parse(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: BriefParseArgs = typed(args)?;
    let text = a.text.as_str();
    take_lang(model, text);
    let mut flagged = Vec::new();
    let mut not_taken = Vec::new();
    // Why the model did not read the words, when it did not answer (PR 3.12).
    let mut model_failed: Option<String> = None;
    let (facts, read_by) = match a.facts {
        Some(f) => {
            let v = serde_json::to_value(&f).map_err(internal)?;
            let problems = answer_problems(&v, text, a.asked.as_deref().unwrap_or(""));
            if !problems.is_empty() {
                return Err(op_failed("brief.parse", "brief-facts-invalid", &[])
                    .data("problems", json!(problems)));
            }
            (f, "agent")
        }
        // A plain yes or no names no fact of the house: the model is not asked, so it
        // cannot write the "no" as a note (PR 3.12).
        None if sikkatu_brief::fallback::only_yes_or_no(text) => {
            (BriefFacts::default(), "fallback")
        }
        None => match ctx.llm.mode() {
            LlmMode::Off => {
                // A number beyond the limits of a reply (a plot of 20 km read from
                // millimetres) is left out and named; the brief then asks again.
                let mut f = parse_fallback_for(text, &kinds_of(model));
                not_taken = sikkatu_brief::limits::take_within_limits(&mut f);
                (f, "fallback")
            }
            _ => {
                let asked = a.asked.as_deref().unwrap_or("");
                let (req, flags) =
                    parse_request(model, text, asked).map_err(|e| call_error("brief.parse", e))?;
                flagged = flags;
                let check = |v: &Value| answer_problems(v, text, asked);
                match ctx.llm.structured::<BriefFacts>("brief.parse", req, &check) {
                    Ok(s) => (s.value, "model"),
                    // A model that was asked and did not answer (no answer in time, no
                    // connection, a status) does not lose the user's words: the fallback
                    // reads them, and the answer says why (PR 3.12). Nor does one whose
                    // answer stayed wrong after its repair, was cut off or declined
                    // (PR 3.14). Wrong settings stay an error.
                    Err(e)
                        if e.data.get("no_answer") == Some(&Value::Bool(true))
                            || e.data.get("unusable") == Some(&Value::Bool(true)) =>
                    {
                        model_failed = Some(
                            e.data
                                .get("reason")
                                .and_then(Value::as_str)
                                .map_or_else(|| e.message.clone(), str::to_string),
                        );
                        let mut f = parse_fallback_for(text, &kinds_of(model));
                        not_taken = sikkatu_brief::limits::take_within_limits(&mut f);
                        (f, "fallback")
                    }
                    Err(e) => return Err(e),
                }
            }
        },
    };
    // A quote with slips is the user's words in the brief (PR 3.12).
    let mut facts = facts;
    facts.own_words(text);
    let blob = keep_text(ctx, text)?;
    let stated = facts.count();
    let shown = summary_hash(model);
    let before = model.clone();
    let mut applied =
        apply(model, &facts, ctx.seq, crate::lang::of_project(model)).map_err(|c| {
            let issue = Issue::new(
                Code::BriefConflict,
                Vec::new(),
                &[("detail", c.detail.clone())],
            )
            .with_data("field", json!(c.field));
            op_failed("brief.parse", "brief-conflict", &[("detail", c.detail)]).issues(vec![issue])
        })?;
    // Words that say again what the brief says (a "yes" to its summary, read with the
    // summary as the question; a value repeated) leave the brief as it was, sources and
    // all (PR 3.11): else the summary the user saw goes stale under their "yes".
    let said_again = stated > 0 && said_view(&before) == said_view(model);
    // Words that only name rooms the brief added by itself (they become the user's) and
    // change nothing else it says (PR 3.13): after a confirmation the dialogue does not
    // take them for a change of the brief ("swap the gym and the laundry" is an edit of
    // the plan).
    let adopts_only = stated > 0 && !said_again && adopted_view(&before) == adopted_view(model);
    // The fallback beside the model: what it reads and the model left out is named, not
    // applied (PR 3.12).
    let missed = if read_by == "model" && !said_again {
        sikkatu_brief::fallback::missed_by_model(&before, model, text, ctx.seq)
    } else {
        Vec::new()
    };
    if said_again {
        *model = before;
        applied = Default::default();
    }
    // Words no statement stands on, for any reader (PR 3.12).
    let unread = sikkatu_brief::fallback::unread(text, &facts);
    let m = missing(model);
    // How many statements the words held and whether they change what the summary of
    // the brief says (PR 3.11): after a confirmation the dialogue reads words as the
    // user's when both are so.
    let mut out = json!({
        "read_by": read_by,
        "text_blob": blob,
        "stated": stated,
        "facts_added": applied.facts_added,
        "summary_changed": summary_hash(model) != shown,
        "assumptions": applied.assumptions,
        "not_placed": applied.not_placed,
        "questions": m.questions,
    });
    // Instructions found in the brief (captions of a sketch) went to the model flagged,
    // not as they were; the user is told.
    if !flagged.is_empty() {
        out["flagged"] = json!(flagged);
    }
    if !not_taken.is_empty() {
        out["not_taken"] = json!(not_taken);
    }
    if said_again {
        out["said_again"] = json!(true);
    }
    if adopts_only {
        out["adopts_only"] = json!(true);
    }
    if !unread.is_empty() {
        out["unread"] = json!(unread);
    }
    if !missed.is_empty() {
        out["missed_by_model"] = json!(missed);
    }
    // Heavy things are of the loads, not of the brief: whoever leads the dialogue calls
    // `loads.extra` (PR 4.8).
    let things = sikkatu_brief::fallback::heavy_things(text);
    if !things.is_empty() {
        out["things"] = json!(things);
    }
    if let Some(why) = model_failed {
        out["model_failed"] = json!(why);
    }
    Ok(out)
}

/// What the brief says, without where it was said: `site` and `brief` without the
/// confirmation, the journal line and the quote of the user's words, with the rooms named
/// by their kind and place among the rooms of that kind instead of their ids (words said
/// again make the rooms of their kind anew). Nor the assumption on the rest of the area
/// (PR 3.15): words said again leave the summary the user saw as it was, unasked.
fn said_view(p: &Project) -> Value {
    let mut brief = p.brief.clone();
    brief.confirmed = None;
    brief.assumptions.retain(|a| {
        !matches!(&a.source, sikkatu_model::Source::Default { rule }
            if rule == sikkatu_brief::program::RULE_REST)
    });
    let mut v = json!({"site": p.site, "brief": brief});
    let mut names = std::collections::HashMap::new();
    let mut per_kind = std::collections::HashMap::new();
    for r in v["brief"]["program"].as_array().into_iter().flatten() {
        let kind = r["kind"].as_str().unwrap_or("").to_string();
        let n = per_kind.entry(kind.clone()).or_insert(0u32);
        *n += 1;
        if let Some(id) = r["id"].as_str() {
            names.insert(id.to_string(), format!("{kind}#{n}"));
        }
    }
    fn walk(v: &mut Value, names: &std::collections::HashMap<String, String>) {
        match v {
            Value::Object(o) => {
                if o.get("kind").and_then(Value::as_str) == Some("user") {
                    o.remove("op");
                    o.remove("quote");
                }
                for key in ["id", "to"] {
                    if let Some(name) = o
                        .get(key)
                        .and_then(Value::as_str)
                        .and_then(|id| names.get(id))
                    {
                        o.insert(key.to_string(), Value::from(name.clone()));
                    }
                }
                for x in o.values_mut() {
                    walk(x, names);
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, names)),
            _ => {}
        }
    }
    walk(&mut v, &names);
    if let Some(rooms) = v["brief"]["program"].as_array_mut() {
        rooms.sort_by(|a, b| a["id"].to_string().cmp(&b["id"].to_string()));
    }
    v
}

/// What the brief says as [`said_view`], blind to whose its added rooms are (PR 3.13):
/// without the source of the areas of a room the brief added for the house (an
/// assumption, or the rule that added it once the user named the room), and without the
/// assumptions that list such rooms.
fn adopted_view(p: &Project) -> Value {
    use sikkatu_brief::program::{RULE_LIVING, RULE_ROOMS};
    let added = |rule: &str| {
        rule == RULE_LIVING || rule == RULE_ROOMS || rule.starts_with(&format!("{RULE_ROOMS}."))
    };
    let mut v = said_view(p);
    for r in v["brief"]["program"].as_array_mut().into_iter().flatten() {
        let source = &r["area_m2"]["source"];
        let by_house = source["kind"] == "assumption"
            || (source["kind"] == "default" && source["rule"].as_str().is_some_and(added));
        if by_house {
            r["area_m2"]["source"] = Value::Null;
        }
    }
    if let Some(list) = v["brief"]["assumptions"].as_array_mut() {
        list.retain(|a| !a["source"]["rule"].as_str().is_some_and(added));
    }
    v
}

fn brief_missing(model: &Project, _: &Value, _: &OpCtx) -> Result<Value, CallError> {
    serde_json::to_value(missing(model)).map_err(internal)
}

fn assumptions_of(model: &Project) -> Value {
    json!(model
        .brief
        .assumptions
        .iter()
        .map(|a| json!({"id": a.id.as_str(), "text": a.text, "impact": a.impact}))
        .collect::<Vec<_>>())
}

/// `brief.summary`: its text, its hash, the open assumptions and what in the brief the user
/// did not say (`not_said`, PR 3.12).
fn brief_summary(model: &Project, _: &Value, _: &OpCtx) -> Result<Value, CallError> {
    Ok(json!({
        "text": summary(model),
        "summary_hash": summary_hash(model).as_str(),
        "assumptions": assumptions_of(model),
        "not_said": sikkatu_brief::summary::not_said(model),
    }))
}

/// Confirms the summary the user saw: refused as `summary-stale` when the brief changed
/// since, and while a blocking field is empty (`op-failed`, `brief-incomplete`). A summary
/// already confirmed stays confirmed by its first line.
fn brief_confirm(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: BriefConfirmArgs = typed(args)?;
    // An explicit "no" (a "no", "not so", "wrong") is no confirmation, whatever the hash
    // (PR 3.12).
    if let Some(words) = sikkatu_brief::fallback::reply_says_no(&a.owner_reply) {
        return Err(op_failed(
            "brief.confirm",
            "brief-reply-no",
            &[("detail", words)],
        ));
    }
    let now = summary_hash(model);
    if now != a.summary_hash {
        return Err(
            CallError::new(CallCode::SummaryStale, &[]).data("summary_hash", json!(now.as_str()))
        );
    }
    let m = missing(model);
    let blocking: Vec<Issue> = m
        .issues
        .into_iter()
        .filter(|i| i.code == Code::BriefMissingBlocking)
        .collect();
    if !blocking.is_empty() {
        return Err(op_failed("brief.confirm", "brief-incomplete", &[]).issues(blocking));
    }
    // The same summary confirmed again changes nothing: the brief, and so the plans
    // made from it, stay as they were.
    if model.brief.confirmed.as_ref().map(|c| &c.summary_hash) != Some(&now) {
        model.brief.confirmed = Some(Confirmation {
            summary_hash: now.clone(),
            op: std::num::NonZeroU64::new(ctx.seq).expect("journal lines start at 1"),
        });
    }
    Ok(json!({
        "summary_hash": now.as_str(),
        "assumptions": assumptions_of(model),
    }))
}

/// The project speaks the language the user asked for (PR 3.17): the rooms named by
/// their kind and the assumptions are written in it, and the texts of this call and of the
/// calls after it are in it. The same brief in another language is the same brief: a
/// confirmation of its summary, and a plan made from it, stay current.
fn brief_lang(model: &mut Project, args: &Value, _: &OpCtx) -> Result<Value, CallError> {
    let a: BriefLangArgs = typed(args)?;
    let was = crate::lang::of_project(model);
    let confirmed = model
        .brief
        .confirmed
        .as_ref()
        .map(|c| c.summary_hash.clone());
    let current = confirmed.as_ref() == Some(&summary_hash(model));
    let plan_before = sikkatu_model::plan_inputs_hash(model).ok();
    let plan_current = plan_before.is_some() && model.arch.derived_from == plan_before;
    let rooms_before = sikkatu_model::rooms_inputs_hash(model).ok();
    let rooms_current = rooms_before.is_some() && model.arch.rooms_from == rooms_before;
    crate::lang::set(a.lang);
    let assumptions = speak(model, a.lang);
    if current {
        let now = summary_hash(model);
        if let Some(c) = model.brief.confirmed.as_mut() {
            c.summary_hash = now;
        }
    }
    if plan_current {
        model.arch.derived_from = sikkatu_model::plan_inputs_hash(model).ok();
    }
    if rooms_current {
        model.arch.rooms_from = sikkatu_model::rooms_inputs_hash(model).ok();
    }
    Ok(json!({
        "lang": a.lang,
        "was": was,
        "assumptions": assumptions,
    }))
}

fn site_set(model: &mut Project, args: &Value, ctx: &OpCtx) -> Result<Value, CallError> {
    let a: SiteSet = typed(args)?;
    let norms = sikkatu_norms::package(model.meta.norm_package.as_str());
    let regions = norms.map_or(&[][..], |n| &n.snow_regions().ground_kpa);
    a.check(model, regions).map_err(|e| {
        let mut err = ArgsError::new(e.path, e.reason);
        err.detail = String::new();
        err.into_call_error("site.set")
    })?;
    let changed = a.apply(model, ctx.seq, regions);
    let assumptions = defaults_of(model);
    let m = missing(model);
    Ok(json!({
        "facts_added": changed,
        "assumptions": assumptions,
        "questions": m.questions,
    }))
}
