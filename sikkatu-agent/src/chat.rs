// SPDX-License-Identifier: AGPL-3.0-or-later
//! The dialogue `sikkatu chat`: the state of the project, the words of the user and the
//! tools of the stage become calls of operations; the agent keeps no state of its own.
//!
//! One turn:
//!
//! 1. while the brief is being made (stages `input` and `summary`) the words go to
//!    `brief.parse` as they are, as a call of the user: the model never retells them;
//!    after the confirmation they go there too when the reading without a model finds
//!    that they change the summary of the brief (a dry run, PR 3.11), whatever the model
//!    does with them. What the dialogue told the user last goes with them as `asked`
//!    (PR 3.11): a short answer ("three") is read as the answer to its question;
//! 2. the context is read through `dispatch`: `project.status`, `brief.summary` with what
//!    in the brief the user did not say (`brief.sources`, PR 3.12), `model.summary`;
//!    outside text in it is cleaned and goes as blocks of data, and the location of the
//!    plot never goes ([`crate::private`], PR 3.11);
//! 3. the model answers with an [`AgentStep`] (words, calls, what to show) by the template
//!    `data/prompts/chat.md` and the skills of the stage; its calls go through `dispatch`
//!    as calls of the agent, with the words of the user as their reason; the dialogue
//!    fills what only the user can give (the reply and the summary shown for
//!    `brief.confirm`, the words for `brief.parse`, those of the answer to the sheet of
//!    the variants when one was read in the turn (PR 3.18), the run whose variants the
//!    user saw for `plan.apply`, PR 3.11); a refused call ends the calls of its step; the
//!    answers go back to the model, up to [`STEPS_MAX`] steps;
//! 4. after a change of the plan the plan is checked (`verify.all`, scope `plan`) and the
//!    loop "check → fix" keeps its books ([`crate::refine`]): the best state, a repeated
//!    set of findings, at most [`REFINE_LIMIT`] attempts; at the end the turn names the
//!    stop and what is left, and goes back to the best state only for fewer errors;
//! 5. the words of the model get the values of their pointers and the mark of what is not
//!    verified, which a number of the brief or of its summary does not get
//!    ([`crate::guardrails`]); what the model asked to show is shown word for word from
//!    the operations, the variants with the path of their sheet (PR 3.12); the reply goes
//!    to `sessions/<name>.jsonl`.
//!
//! The gates hold as for any client: a call the gates keep for confirmation asks the
//! terminal of the chat, and without one (`--input`) it is refused.
//!
//! A turn cut off after the user's words (the process ended in the middle) is closed when
//! the dialogue opens again (PR 3.11): the calls of the journal it made become a reply of
//! the session, so the model knows what was done, and the user is told.
//!
//! Once the token limit of the project is spent (PR 4.7) the turn makes no more steps: the
//! plan is left in its best state, what was done is shown, and then what the user can do
//! ([`ChatError::Budget`]). The limit is theirs, so nothing goes on in place of the model.
//! They raise it and say the words again; the dialogue may stay open.
//!
//! The events of the dialogue go to the trace of its session (PR 4.7,
//! [`sikkatu_ops::trace`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sikkatu_llm::{
    fields_in_words, LlmClient, LlmError, Message, Problem, Prompt, Request, TaskClass, Watch,
};
use sikkatu_model::{Timestamp, Uuid};
use sikkatu_ops::{
    dispatch, op_description, Actor, Call, CallCode, Channel, Env, LlmMode, Registry, Reply,
    Terminal, Tracer,
};

use crate::guardrails::{annotate_known, numbers_of, sanitize_json, without_brackets, Flag, Refs};
use crate::private::without_location;
use crate::refine::{Back, Refiner, Stop};
use crate::session::{CallNote, Entry, FlagNote, Session};
use crate::skills::for_state;
use crate::texts::{severity_word, text};

/// The template of the dialogue, compiled in.
pub const CHAT_PROMPT: &str = include_str!("../../data/prompts/chat.md");
/// The replies of the session that go with a request.
pub const HISTORY: usize = 20;
/// The steps of the model in one turn.
pub const STEPS_MAX: usize = 6;
/// The attempts of the loop "check → fix" of the plan in one turn.
pub const REFINE_LIMIT: usize = crate::refine::LIMIT;
/// The longest text of the result of one call that goes to the model, in characters.
pub const RESULT_MAX: usize = 6000;
/// The longest reply of the user, in bytes (as `brief.parse` takes it).
pub const WORDS_MAX: usize = 4096;
/// The class of the task in the records.
pub const TASK: TaskClass = TaskClass::Chat;
/// The largest answer, in tokens: the model thinks before it answers, and its thinking
/// counts against the limit (PR 3.11).
pub const MAX_TOKENS: u32 = 16_000;

/// The operations whose change starts a check of the plan.
pub const PLAN_CHANGING: [&str; 5] = [
    "plan.apply",
    "arch.move_wall",
    "arch.resize_room",
    "arch.swap_rooms",
    "arch.edit_batch",
];

/// Arguments the dialogue fills itself; the model does not see them.
const HIDDEN: [(&str, &str); 9] = [
    // The answer to the variants is what the user wrote: a file, not words of the model.
    ("answer.read", "data"),
    ("answer.read", "blob"),
    ("brief.parse", "facts"),
    ("brief.parse", "asked"),
    ("plan.apply", "blob"),
    ("sketch.add", "base"),
    ("sketch.remove", "base"),
    ("sketch.replace", "base"),
    ("vrf.apply", "blob"),
];

/// How the line of a call begins (`chat.call_*` of `data/messages_ru.json`): such lines
/// are not part of what the dialogue told the user.
const CALL_MARK: &str = "\u{2192} ";

/// What the dialogue told the user in its last reply (PR 3.11): its words, the summary and
/// the questions it showed, without the lines of its calls; empty before the first reply.
/// `brief.parse` reads the next words with it, so "three" after "How many bedrooms?" is
/// three bedrooms. The reply of a turn that came to nothing (the model did not answer, the
/// token limit was spent, the turn was cut off) is passed over (PR 4.7): the user says the
/// words again, and they answer the question before it. The refusal of `plan.generate` stays
/// in: it names the changes that give a house, and the next words choose one (PR 3.19).
pub fn last_told(session: &Session) -> String {
    session
        .entries()
        .iter()
        .rev()
        .find_map(|e| match e {
            Entry::Agent {
                say,
                shown,
                calls,
                text,
                ..
            } => {
                let nothing = say.is_empty() && shown.is_empty() && calls.iter().all(|c| !c.ok);
                let ways = |l: &str| no_plan(calls) && l.contains("plan.generate");
                (!nothing).then(|| {
                    text.lines()
                        .filter(|l| !l.starts_with(CALL_MARK) || ways(l))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
            }
            Entry::User { .. } => None,
        })
        .unwrap_or_default()
}

/// Whether these calls ended in no house: `plan.generate` was refused.
fn no_plan(calls: &[CallNote]) -> bool {
    let last = calls.iter().rfind(|c| c.op == "plan.generate");
    last.is_some_and(|c| !c.ok)
}

/// Whether the last reply left the user with no house: their next words choose what to
/// change, however short they are (PR 3.19).
fn asked_what_to_change(session: &Session) -> bool {
    let last = session.entries().iter().rev().find_map(|e| match e {
        Entry::Agent { calls, .. } => Some(no_plan(calls)),
        Entry::User { .. } => None,
    });
    last.unwrap_or(false)
}

/// Operations that are not tools of the dialogue: the dialogue reads them itself.
const NOT_TOOLS: [&str; 1] = ["project.status"];
/// The exchange with SikkatuCAD (PR 6.10) is none of its tools either: a release goes there
/// without the model, which hears nothing of these operations before.
const EXCHANGE: [&str; 2] = ["out.publish", "edits.fetch"];

/// What the dialogue shows word for word after the words of the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    /// The summary of the brief (its hash is what `brief.confirm` confirms).
    BriefSummary,
    /// The questions of the brief with their choices.
    BriefQuestions,
    /// The variants of the plan made for the brief as it stands.
    PlanVariants,
    /// The findings of the check of the plan.
    PlanIssues,
}

impl Show {
    pub fn as_str(self) -> &'static str {
        match self {
            Show::BriefSummary => "brief_summary",
            Show::BriefQuestions => "brief_questions",
            Show::PlanVariants => "plan_variants",
            Show::PlanIssues => "plan_issues",
        }
    }
}

/// One call the model asks for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StepCall {
    /// The name of an operation of the tools.
    pub op: String,
    /// Its arguments as the text of one JSON object, `{}` when there are none. A text and
    /// not an object, so that the schema of the answer stays closed and the API can force
    /// it (PR 3.11), as the arguments of a tool call of OpenAI are.
    #[serde(default)]
    pub args: String,
}

/// The arguments in `text` (an empty text is no arguments), or `None` when it is not
/// one JSON object.
pub fn call_args(text: &str) -> Option<Map<String, Value>> {
    if text.trim().is_empty() {
        return Some(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Some(m),
        _ => None,
    }
}

/// The faults of a step besides its schema: arguments that are not one JSON object.
pub fn step_problems(v: &Value) -> Vec<Problem> {
    v["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, c)| c["args"].as_str().is_some_and(|a| call_args(a).is_none()))
        .map(|(i, _)| Problem::new(format!("/calls/{i}/args"), "not the text of a JSON object"))
        .collect()
}

/// One step of the agent in a turn: its words, its calls, what to show.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AgentStep {
    /// Words to the user, in their language; numbers with units only as {{ref:...}}.
    pub say: String,
    /// The calls to make now, in order; empty when the turn is over.
    #[serde(default)]
    pub calls: Vec<StepCall>,
    /// What the program shows word for word after the words.
    #[serde(default)]
    pub show: Vec<Show>,
}

/// What a dialogue needs besides its model.
pub struct ChatSetup<'a> {
    /// The project directory; made when it holds no project.
    pub root: PathBuf,
    /// The name of the session (`sessions/<name>.jsonl`).
    pub session: String,
    /// The mode of the model for the operations themselves (`brief.parse`): the launch's.
    pub llm: Option<LlmMode>,
    pub clock: fn() -> Timestamp,
    pub uuid: fn() -> Result<Uuid, String>,
    /// The terminal that confirms what the gates hold for confirmation; none with
    /// `--input`.
    pub terminal: Option<&'a dyn Terminal>,
    /// suanPan of this machine for the second calculation of a house (PR 4.5).
    pub suanpan: Option<PathBuf>,
    /// The file with the link of this machine to SikkatuCAD (PR 6.10).
    pub cad: Option<PathBuf>,
}

/// A failure of the model the dialogue goes on after: no answer, an answer that stayed
/// wrong, cut off or declined (PR 3.14). Settings, a model that is off and a missing
/// record stop it.
fn goes_on(e: &LlmError) -> bool {
    matches!(
        e,
        LlmError::NoAnswer { .. }
            | LlmError::InvalidOutput { .. }
            | LlmError::Truncated { .. }
            | LlmError::NoRoom { .. }
            | LlmError::Refused { .. }
    )
}

/// How the steps of a turn ended.
enum Ended {
    Whole,
    /// The token limit of the project is spent: what to do about it is among the lines.
    BudgetSpent,
}

/// Whether the call was refused because the token limit of the project is spent.
fn budget_spent(r: &Reply) -> bool {
    r.error
        .as_ref()
        .is_some_and(|e| e.code == CallCode::LlmBudgetExhausted)
}

/// Why a dialogue cannot go on.
#[derive(Debug)]
pub enum ChatError {
    /// A call the dialogue needs was refused (the project, its checks).
    Call(String),
    /// The model did not answer; the turn is written to the session with what was done.
    Model(LlmError),
    /// The token limit of the project is spent (PR 4.7): the lines of the turn, with what
    /// the user can do about it at their end. The turn is written to the session, and the
    /// next one goes on as soon as the limit is raised.
    Budget(Vec<String>),
    /// The session file.
    Session(String),
}

impl std::fmt::Display for ChatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChatError::Call(m) | ChatError::Session(m) => f.write_str(m),
            ChatError::Model(e) => {
                f.write_str(&text("model_failed", &[("message", &e.to_string())]))
            }
            ChatError::Budget(lines) => f.write_str(&lines.join("\n")),
        }
    }
}

impl std::error::Error for ChatError {}

/// What a turn has read of the project; a change of the model makes it old.
#[derive(Default)]
struct Seen {
    status: Option<Value>,
    summary: Option<Value>,
    plan_issues: Option<Vec<sikkatu_model::Issue>>,
}

/// A dialogue over one project.
pub struct Chat<'a> {
    setup: ChatSetup<'a>,
    client: LlmClient,
    session: Session,
    prompt: Prompt,
    /// What the dialogue says on opening about a turn that was cut off.
    recovered: Vec<String>,
}

fn now(setup: &ChatSetup) -> String {
    (setup.clock)().as_str().to_string()
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// The line of a call as the user reads it.
fn call_line(r: &Reply) -> String {
    match (&r.error, r.seq) {
        (None, Some(seq)) => text("call_ok", &[("op", &r.op), ("seq", &seq.to_string())]),
        (None, None) => text("call_ok_no_seq", &[("op", &r.op)]),
        (Some(e), _) => text("call_refused", &[("op", &r.op), ("message", &e.message)]),
    }
}

/// What an operation has put in words for the user already: of the roof an edit of the plan has
/// laid (`arch.fit_roof`, PR 5.7), of the cooling the rooms need, of the air conditioners there are
/// to choose from (PR 8.5). They go to the user as they are, and the model tells none of them
/// again.
fn said_for_user(r: &Reply) -> Option<String> {
    let name = match r.op.as_str() {
        "arch.edit_batch" => "roof",
        "mep.loads" | "vrf.select" => "told",
        _ => return None,
    };
    r.result.as_ref()?[name].as_str().map(str::to_string)
}

fn note(r: &Reply) -> CallNote {
    CallNote {
        op: r.op.clone(),
        seq: r.seq,
        ok: r.ok,
        code: r.error.as_ref().map(|e| e.code.as_str().to_string()),
    }
}

fn compact_issues(issues: &[sikkatu_model::Issue]) -> Value {
    json!(issues
        .iter()
        .take(20)
        .map(
            |i| json!({"code": i.code.as_str(), "severity": i.severity, "ids": i.ids,
                        "message": i.message, "hint": i.hint})
        )
        .collect::<Vec<_>>())
}

/// What the model learns of a release: its files and what the checks found, not the hashes,
/// the versions and the times of the manifest.
fn release_digest(manifest: &Value) -> Value {
    let files = manifest["files"].as_array().into_iter().flatten();
    json!({
        "files": files.map(|f| f["path"].clone()).collect::<Vec<_>>(),
        "errors": manifest["verify"]["errors"],
        "warnings": manifest["verify"]["warnings"],
    })
}

/// What of the data of a refusal the model learns beside its words (PR 5.3): the numbers it may
/// name by a pointer, and what there is to choose from.
const DATA_TOLD: [&str; 6] = ["fixed", "have", "ids", "limit_mm", "limits", "size"];

/// What the pointers `{{ref:answer/<op>/...}}` read of a reply: its result, or the data of its
/// refusal; never where the plot lies.
fn answer_of(r: &Reply) -> Value {
    match (&r.error, &r.result) {
        (Some(e), _) => without_location(&Value::Object(e.data.clone())),
        (None, Some(v)) => without_location(v),
        (None, None) => Value::Null,
    }
}

/// What the model learns of a reply: never where the plot lies.
fn result_value(r: &Reply) -> Value {
    if r.ok {
        let whole = r.result.as_ref().unwrap_or(&Value::Null);
        let mut result = match r.op.as_str() {
            "export.all" => release_digest(whole),
            _ => without_location(whole),
        };
        let text = result.to_string();
        if text.chars().count() > RESULT_MAX {
            result = Value::String(format!("{}\u{2026}", truncate(&text, RESULT_MAX)));
        }
        json!({"op": r.op, "ok": true, "seq": r.seq, "result": result,
               "issues": compact_issues(r.issues.as_deref().unwrap_or(&[]))})
    } else {
        let e = r.error.as_ref().expect("a refusal has its error");
        let mut out = json!({"op": r.op, "ok": false, "seq": r.seq, "error": {
            "code": e.code.as_str(), "message": e.message,
            "reason": e.data.get("reason"), "issues": compact_issues(&e.issues)}});
        let told = DATA_TOLD.iter().filter_map(|k| e.data.get_key_value(*k));
        let told: Map<String, Value> = told.map(|(k, v)| (k.clone(), v.clone())).collect();
        if !told.is_empty() {
            out["error"]["data"] = Value::Object(told);
        }
        out
    }
}

/// The tools of the stage: the operations the gates of the checks let through now, open
/// to the agent, with what they do, their effect and their arguments.
pub fn tools_text(status: &Value) -> String {
    let reg = Registry::standard();
    let mut lines = Vec::new();
    for name in status["gates"]["open"].as_array().into_iter().flatten() {
        let Some(name) = name.as_str() else { continue };
        if NOT_TOOLS.contains(&name) || EXCHANGE.contains(&name) {
            continue;
        }
        let Some(op) = reg.get(name) else { continue };
        let hidden: Vec<&str> = HIDDEN
            .iter()
            .filter(|(o, _)| *o == name)
            .map(|(_, f)| *f)
            .collect();
        let schema = (op.schema)();
        lines.push(format!(
            "- {name} [{}]: {} Args: {{{}}}",
            op.effect.catalog_text(),
            // The agent reads its tools in one language whatever the user speaks: the
            // texts it shows the user are theirs (PR 3.17).
            sikkatu_ops::lang::with(sikkatu_ops::lang::Lang::Ru, || op_description(name))
                .unwrap_or(""),
            fields_in_words(&schema, &schema, &hidden)
        ));
    }
    lines.join("\n")
}

/// What `project.status` says, for the model of the dialogue: open to it is what it can call.
fn status_told(status: &Value) -> Value {
    let mut told = status.clone();
    if let Some(open) = told["gates"]["open"].as_array_mut() {
        open.retain(|name| !name.as_str().is_some_and(|n| EXCHANGE.contains(&n)));
    }
    told
}

/// A block of data of the program's own reading: its strings cleaned, no angle brackets,
/// no location of the plot.
fn block(source: &str, id: &str, v: &Value, flags: &mut Vec<(String, Flag)>) -> String {
    let (clean, found) = sanitize_json(&without_location(v));
    flags.extend(found.into_iter().map(|(_, f)| (source.to_string(), f)));
    let body = match &clean {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let head = if id.is_empty() {
        format!("<data source=\"{source}\">")
    } else {
        format!("<data source=\"{source}\" id=\"{id}\">")
    };
    format!("{head}\n{}\n</data>", without_brackets(&body))
}

impl<'a> Chat<'a> {
    /// A dialogue over the project of `setup` with the model `client`: the project is made
    /// when the directory holds none (titled by the name of the directory).
    pub fn open(setup: ChatSetup<'a>, client: LlmClient) -> Result<Chat<'a>, ChatError> {
        let prompt = Prompt::parse(CHAT_PROMPT).map_err(ChatError::Model)?;
        if !setup.root.join("project.json").is_file() {
            let title = setup
                .root
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "project".to_string());
            let mut c = Call::new("project.new");
            c.args = json!({"title": title});
            c.project = Some(setup.root.display().to_string());
            let mut env = Env::new(Actor::User, Channel::Chat);
            env.clock = setup.clock;
            env.uuid = setup.uuid;
            env.trace = Some(setup.session.clone());
            let r = dispatch(&c, &env);
            if !r.ok {
                return Err(ChatError::Call(
                    r.error.map(|e| e.message).unwrap_or_default(),
                ));
            }
        }
        let session = Session::open(&setup.root, &setup.session).map_err(ChatError::Session)?;
        let trace = Tracer::new(&setup.root, &setup.session, setup.clock);
        let client = client.watched(trace.map(|t| Arc::new(t) as Arc<dyn Watch>));
        let mut chat = Chat {
            setup,
            client,
            session,
            prompt,
            recovered: Vec::new(),
        };
        chat.recover()?;
        Ok(chat)
    }

    /// Closes a turn that was cut off after the user's words (PR 3.11): the lines of the
    /// journal the dialogue wrote since (channel `chat`, not reads, after every line the
    /// session names, not before the words) become the reply of that turn, marked as
    /// recovered.
    fn recover(&mut self) -> Result<(), ChatError> {
        let Some(since) = self.session.cut_off().map(str::to_string) else {
            return Ok(());
        };
        let known = self.session.last_seq().unwrap_or(0);
        let lines = sikkatu_ops::Journal::new(&self.setup.root)
            .lines()
            .unwrap_or_default();
        // The reads of the dialogue itself tell the model nothing.
        let made: Vec<_> = lines
            .iter()
            .filter(|l| {
                l.channel == Channel::Chat
                    && l.effect != sikkatu_ops::Effect::Read
                    && l.seq > known
                    && l.ts.as_str() >= since.as_str()
            })
            .collect();
        let mut out = Vec::new();
        let mut calls = Vec::new();
        if made.is_empty() {
            out.push(text("turn_recovered_none", &[]));
        } else {
            out.push(text("turn_recovered", &[]));
        }
        for l in made {
            let ok = l.result == "ok";
            out.push(if ok {
                text("call_ok", &[("op", &l.op), ("seq", &l.seq.to_string())])
            } else {
                text("call_refused", &[("op", &l.op), ("message", &l.result)])
            });
            calls.push(CallNote {
                op: l.op.clone(),
                seq: Some(l.seq),
                ok,
                code: (!ok).then(|| l.result.clone()),
            });
        }
        self.session
            .append(Entry::Agent {
                n: self.session.next(),
                ts: now(&self.setup),
                say: Vec::new(),
                shown: Vec::new(),
                summary_hash: None,
                calls,
                llm: Vec::new(),
                flags: Vec::new(),
                text: out.join("\n"),
                run: None,
                recovered: true,
            })
            .map_err(ChatError::Session)?;
        self.recovered = out;
        Ok(())
    }

    /// What the dialogue told on opening about a turn that was cut off (empty when none
    /// was).
    pub fn recovered(&self) -> &[String] {
        &self.recovered
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn root(&self) -> &Path {
        &self.setup.root
    }

    fn env(&self, actor: Actor) -> Env<'a> {
        let mut e = Env::new(actor, Channel::Chat);
        e.llm = self.setup.llm.clone();
        e.clock = self.setup.clock;
        e.uuid = self.setup.uuid;
        e.trace = Some(self.setup.session.clone());
        e.suanpan.clone_from(&self.setup.suanpan);
        e.cad.clone_from(&self.setup.cad);
        e.terminal = match actor {
            Actor::Agent => self.setup.terminal,
            Actor::User | Actor::External => None,
        };
        e
    }

    fn call(&self, op: &str, args: Value, reason: Option<String>) -> Call {
        let mut c = Call::new(op);
        c.args = args;
        c.project = Some(self.setup.root.display().to_string());
        c.reason = reason;
        c
    }

    /// Whether the user has linked SikkatuCAD.
    fn has_cad(&self) -> bool {
        sikkatu_ops::exchange::is_linked(&self.setup.root, self.setup.cad.as_deref())
    }

    /// Does `op` as the agent, for the reason that is the text `why`.
    fn act(&self, op: &str, why: &str) -> Reply {
        let call = self.call(op, json!({}), Some(text(why, &[])));
        dispatch(&call, &self.env(Actor::Agent))
    }

    /// A read the dialogue makes for itself.
    fn read(&self, op: &str, args: Value) -> Result<Reply, ChatError> {
        let r = dispatch(&self.call(op, args, None), &self.env(Actor::Agent));
        match &r.error {
            Some(e) => Err(ChatError::Call(e.message.clone())),
            None => Ok(r),
        }
    }

    fn read_result(&self, op: &str) -> Result<Value, ChatError> {
        Ok(self.read(op, json!({}))?.result.unwrap_or(Value::Null))
    }

    /// The stage of the project now.
    pub fn stage(&self) -> Result<String, ChatError> {
        Ok(self.read_result("project.status")?["stage"]
            .as_str()
            .unwrap_or("")
            .to_string())
    }

    /// The system part: the template and the skills of the stage and of the states of
    /// the project (`geology-draft` while a draft of a report waits, `cooling` once the rooms
    /// have their loads).
    fn system(&self, stage: &str, states: &[&str]) -> String {
        let mut s = self.prompt.body.trim_end().to_string();
        let skills = for_state(stage, states);
        if !skills.is_empty() {
            s.push_str("\n\n");
            for k in skills {
                s.push_str(&format!("[{}]\n{}\n\n", k.name, k.body));
            }
        }
        s.trim_end().to_string()
    }

    /// Whether `words` state facts of the brief that change what its summary says, as
    /// the reading without a model finds (a dry run: nothing is written, nothing is
    /// asked). Words that only name rooms the brief added by itself change nothing it
    /// says (PR 3.13).
    fn changes_brief(&self, words: &str) -> bool {
        let mut c = self.call("brief.parse", json!({"text": words}), None);
        c.llm = Some("off".to_string());
        c.dry_run = true;
        let r = dispatch(&c, &self.env(Actor::User));
        r.ok && r.result.as_ref().is_some_and(|v| {
            v["stated"].as_u64().unwrap_or(0) > 0
                && v["summary_changed"] == true
                && v["adopts_only"] != true
        })
    }

    /// The arguments of a call of the model as `dispatch` gets them, or why the dialogue
    /// does not make it.
    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &self,
        c: &StepCall,
        words: &str,
        asked: &str,
        words_read: bool,
        refine_stopped: bool,
        shown: Option<&str>,
        run: Option<&str>,
        answered: Option<&str>,
    ) -> Result<Value, String> {
        let mut args = call_args(&c.args).ok_or_else(|| text("why_args", &[]))?;
        for (op, field) in HIDDEN {
            if c.op == op {
                args.remove(field);
            }
        }
        match c.op.as_str() {
            // The words of the user in the answer read in this turn (PR 3.18).
            "brief.parse" if answered.is_some() => {
                args.insert("text".into(), Value::from(answered.unwrap_or("")));
            }
            "brief.parse" if words_read => return Err(text("why_words_read", &[])),
            "brief.parse" => {
                args.insert("text".into(), Value::from(words));
                if !asked.is_empty() {
                    args.insert("asked".into(), Value::from(asked));
                }
            }
            "brief.confirm" => {
                args.insert(
                    "owner_reply".into(),
                    Value::from(truncate(words, sikkatu_ops::brief::REPLY_MAX)),
                );
                if let Some(h) = shown {
                    args.insert("summary_hash".into(), Value::from(h));
                }
            }
            op if refine_stopped && PLAN_CHANGING.contains(&op) => {
                return Err(text("why_refine_stopped", &[]))
            }
            _ => {}
        }
        // The run of a variant, when the model names none: the last one made for the
        // brief as it stands.
        if c.op == "plan.apply" && !args.contains_key("run") {
            if let Some(r) = run {
                args.insert("run".into(), Value::from(r));
            }
        }
        Ok(Value::Object(args))
    }

    /// What `show` puts before the user, word for word, and what it adds to the reply.
    /// A read of this turn serves while no change came after it.
    fn show(
        &self,
        item: Show,
        run: Option<&str>,
        seen: &mut Seen,
        summary_hash: &mut Option<String>,
        run_shown: &mut Option<String>,
    ) -> Result<Vec<String>, ChatError> {
        let mut out = Vec::new();
        match item {
            Show::BriefSummary => {
                if seen.summary.is_none() {
                    seen.summary = Some(self.read_result("brief.summary")?);
                }
                let v = seen.summary.as_ref().expect("read above");
                out.extend(v["text"].as_str().unwrap_or("").lines().map(str::to_string));
                *summary_hash = v["summary_hash"].as_str().map(str::to_string);
            }
            Show::BriefQuestions => {
                if seen.status.is_none() {
                    seen.status = Some(self.read_result("project.status")?);
                }
                let v = seen.status.as_ref().expect("read above");
                let qs = v["brief"]["questions"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                if !qs.is_empty() {
                    out.push(text("questions_head", &[]));
                }
                for q in qs {
                    let options: Vec<&str> = q["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|o| o["label"].as_str())
                        .collect();
                    out.push(text(
                        "question",
                        &[
                            ("text", q["text"].as_str().unwrap_or("")),
                            ("options", &options.join(sikkatu_model::lang::list_sep())),
                        ],
                    ));
                }
            }
            Show::PlanVariants => {
                if seen.status.is_none() {
                    seen.status = Some(self.read_result("project.status")?);
                }
                let v = seen.status.as_ref().expect("read above");
                let runs = v["plan_runs"].as_array().cloned().unwrap_or_default();
                let pick = runs
                    .iter()
                    .find(|r| Some(r["run"].as_str().unwrap_or("")) == run)
                    .or_else(|| runs.last());
                match pick {
                    None => out.push(text("variants_none", &[])),
                    Some(r) => {
                        *run_shown = r["run"].as_str().map(str::to_string);
                        out.push(text(
                            "variants_head",
                            &[("run", r["run"].as_str().unwrap_or(""))],
                        ));
                        for c in r["candidates"].as_array().into_iter().flatten() {
                            out.push(text(
                                "variant",
                                &[
                                    ("id", c["id"].as_str().unwrap_or("")),
                                    ("explain", c["explain"].as_str().unwrap_or("")),
                                ],
                            ));
                        }
                        // The sheet of the run, to open in SikkatuCAD (PR 3.12).
                        if let Some(path) = r["sheet"].as_str() {
                            out.push(text("variants_sheet", &[("path", path)]));
                        }
                    }
                }
            }
            Show::PlanIssues => {
                // Before a variant is taken there is no plan to judge: the findings of each
                // variant are in its line, not "no errors" (PR 3.14).
                if seen.status.is_none() {
                    seen.status = Some(self.read_result("project.status")?);
                }
                let stage = seen.status.as_ref().and_then(|v| v["stage"].as_str());
                if matches!(stage, Some("input" | "summary" | "plan")) {
                    out.push(text("plan_issues_none", &[]));
                    return Ok(out);
                }
                if seen.plan_issues.is_none() {
                    let r = self.read("verify.all", json!({"scope": "plan"}))?;
                    seen.plan_issues = Some(r.issues.unwrap_or_default());
                }
                let issues = seen.plan_issues.clone().unwrap_or_default();
                let s = crate::refine::score(&issues);
                out.push(text(
                    "plan_issues_head",
                    &[
                        ("errors", &s.errors.to_string()),
                        ("warnings", &s.warnings.to_string()),
                    ],
                ));
                for i in issues {
                    let sev = serde_json::to_value(i.severity).unwrap_or_default();
                    out.push(text(
                        "plan_issue",
                        &[
                            ("severity", &severity_word(sev.as_str().unwrap_or(""))),
                            ("code", i.code.as_str()),
                            ("message", &i.message),
                        ],
                    ));
                }
            }
        }
        Ok(out)
    }

    /// The language of a turn (PR 3.17): the language of the project, or of the words
    /// while the brief is empty; Russian for a project that does not read.
    pub fn lang_for(&self, words: &str) -> sikkatu_ops::lang::Lang {
        std::fs::read_to_string(self.setup.root.join("project.json"))
            .ok()
            .and_then(|t| sikkatu_model::from_json_str(&t).ok())
            .map_or(sikkatu_ops::lang::Lang::Ru, |p| {
                sikkatu_ops::lang::for_words(&p, words)
                    .unwrap_or_else(|| sikkatu_ops::lang::of_project(&p))
            })
    }

    /// One turn: the words of the user in, the lines to print out.
    pub fn turn(&mut self, words: &str) -> Result<Vec<String>, ChatError> {
        let words = words.trim();
        // The lines of the turn are in the language of the user (PR 3.17).
        let _lang = sikkatu_ops::lang::Scope::enter(self.lang_for(words));
        if words.len() > WORDS_MAX {
            return Ok(vec![text(
                "words_too_long",
                &[("max", &WORDS_MAX.to_string())],
            )]);
        }
        let n = self.session.next();
        let history = self.session.history(HISTORY, &|shown: &[String]| {
            text(
                "shown",
                &[("list", &shown.join(sikkatu_model::lang::list_sep()))],
            )
        });
        let shown_before = self.session.shown_summary().map(str::to_string);
        let asked = last_told(&self.session);
        self.session
            .append(Entry::User {
                n,
                ts: now(&self.setup),
                text: words.to_string(),
            })
            .map_err(ChatError::Session)?;

        let mut out: Vec<String> = Vec::new();
        let mut notes: Vec<CallNote> = Vec::new();
        let mut flags: Vec<(String, Flag)> = Vec::new();
        let mut says: Vec<String> = Vec::new();
        let mut shown: Vec<String> = Vec::new();
        let mut summary_hash: Option<String> = None;
        let mut run_shown: Option<String> = None;
        let keys_before = self.client.keys().len();
        let outcome = self.steps(
            words,
            &asked,
            history,
            shown_before.as_deref(),
            &mut out,
            &mut notes,
            &mut flags,
            &mut says,
            &mut shown,
            &mut summary_hash,
            &mut run_shown,
        );

        // What was found in outside text, told once in a session.
        let mut told: Vec<FlagNote> = Vec::new();
        for (source, f) in flags {
            if self.session.told(&f.rule, &f.text)
                || told.iter().any(|t| t.rule == f.rule && t.text == f.text)
            {
                continue;
            }
            out.push(text(
                "flag",
                &[
                    ("source", &source),
                    ("category", &f.category),
                    ("text", &f.text),
                ],
            ));
            told.push(FlagNote {
                source,
                rule: f.rule,
                category: f.category,
                text: f.text,
            });
        }
        let keys = self.client.keys()[keys_before..].to_vec();
        self.session
            .append(Entry::Agent {
                n: n + 1,
                ts: now(&self.setup),
                say: says,
                shown,
                summary_hash,
                calls: notes,
                llm: keys,
                flags: told,
                text: out.join("\n"),
                run: run_shown,
                recovered: false,
            })
            .map_err(ChatError::Session)?;
        match outcome? {
            Ended::Whole => Ok(out),
            Ended::BudgetSpent => Err(ChatError::Budget(out)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn steps(
        &mut self,
        words: &str,
        asked: &str,
        history: Vec<Message>,
        shown_before: Option<&str>,
        out: &mut Vec<String>,
        notes: &mut Vec<CallNote>,
        flags: &mut Vec<(String, Flag)>,
        says: &mut Vec<String>,
        shown: &mut Vec<String>,
        summary_hash: &mut Option<String>,
        run_shown: &mut Option<String>,
    ) -> Result<Ended, ChatError> {
        // 1. The words of the brief go to brief.parse as they are: while the brief is
        // made, and after its confirmation when they change what its summary says or answer
        // the question what to change for a house to stand (PR 3.19).
        let status = self.read_result("project.status")?;
        let choosing = asked_what_to_change(&self.session);
        let words_read = match status["stage"].as_str() {
            Some("input" | "summary") => true,
            Some("broken") | None => false,
            Some(_) => choosing || self.changes_brief(words),
        };
        // The run whose variants the user saw, while it is still made for the brief.
        let fresh_runs: Vec<String> = status["plan_runs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r["run"].as_str().map(str::to_string))
            .collect();
        let seen_run = self
            .session
            .shown_run()
            .filter(|r| fresh_runs.iter().any(|f| f == r))
            .map(str::to_string);
        let mut first_results = Vec::new();
        if words_read {
            let mut args = json!({"text": words});
            if !asked.is_empty() {
                args["asked"] = Value::from(asked);
            }
            let r = dispatch(
                &self.call("brief.parse", args, None),
                &self.env(Actor::User),
            );
            out.push(call_line(&r));
            notes.push(note(&r));
            if budget_spent(&r) {
                out.push(text("budget_again", &[]));
                return Ok(Ended::BudgetSpent);
            }
            if let Some(found) = r.result.as_ref().and_then(|v| v.get("flagged")) {
                if let Ok(found) = serde_json::from_value::<Vec<Flag>>(found.clone()) {
                    flags.extend(found.into_iter().map(|f| ("brief.parse".to_string(), f)));
                }
            }
            first_results.push(result_value(&r));
        }

        // 2. The context.
        let status = if words_read {
            self.read_result("project.status")?
        } else {
            status
        };
        let stage = status["stage"].as_str().unwrap_or("").to_string();
        let summary = self.read_result("brief.summary")?;
        let model = self.read_result("model.summary")?;
        let mut seen = Seen {
            status: Some(status.clone()),
            summary: Some(summary.clone()),
            plan_issues: None,
        };
        let mut context = vec![
            block("project.status", "", &status_told(&status), flags),
            block("brief.summary", "", &summary["text"], flags),
            // What in the brief the user did not say: the rest is their words (PR 3.12).
            block("brief.sources", "", &summary["not_said"], flags),
            block("model.summary", "", &model, flags),
            format!("<tools>\n{}\n</tools>", tools_text(&status)),
        ];
        if !first_results.is_empty() {
            context.push(self.results(&first_results, flags));
        }
        context.push(format!("<words>\n{words}\n</words>"));
        let mut messages = history;
        messages.push(Message::user(context.join("\n")));
        let mut states: Vec<&str> = Vec::new();
        if status["cooling"].is_object() {
            states.push("cooling");
        }
        if status["geology_draft"] == true {
            states.push("geology-draft");
        }
        let mut system = self.system(&stage, &states);

        // 3. The steps of the model.
        let mut refiner: Option<Refiner> = None;
        let mut refine_stop: Option<Stop> = None;
        // The run `plan.apply` takes when the model names none: the one made in this turn,
        // else the one whose variants the user saw, else the newest made for the brief.
        let mut last_run: Option<String> = seen_run;
        let mut shown_hash = shown_before.map(str::to_string);
        // What the user wrote on the sheet of the variants, read in this turn (PR 3.18).
        let mut answered: Option<String> = None;
        // The summary went stale under the user's "yes" (PR 3.11): the dialogue shows it
        // anew, and the user confirms it with their next words, not with these.
        let mut stale = false;
        let mut reshown = false;
        let mut done = false;
        // The token limit of the project is spent (PR 4.7), and the line that says so when
        // it was a request of the dialogue itself: a refused call has its own.
        let mut spent = false;
        let mut spent_line: Option<String> = None;
        // What the operations of the model answered, for the pointers of its words.
        let mut answers: BTreeMap<String, Value> = BTreeMap::new();
        for _ in 0..STEPS_MAX {
            let req = Request {
                task: TASK,
                prompt_id: self.prompt.id.clone(),
                prompt_version: self.prompt.version,
                system: system.clone(),
                messages: messages.clone(),
                schema: None,
                temperature: 0.0,
                max_tokens: MAX_TOKENS,
            };
            let step = match self.client.structured::<AgentStep>(req, &step_problems) {
                Ok(step) => step,
                // The model answered nothing it could use (PR 3.14): what the program did
                // stays shown, the words already read show the brief they made, and the
                // dialogue goes on with the next words. Wrong settings, a model that is
                // off and a missing record still stop it.
                Err(e) if goes_on(&e) => {
                    out.push(text("model_failed", &[("message", &e.to_string())]));
                    if words_read && shown.is_empty() {
                        self.show_brief(&mut seen, out, shown, summary_hash)?;
                        out.push(text("model_failed_read", &[]));
                    } else {
                        out.push(text("model_failed_again", &[]));
                    }
                    return Ok(Ended::Whole);
                }
                Err(e @ LlmError::BudgetExhausted { .. }) => {
                    if words_read && shown.is_empty() {
                        self.show_brief(&mut seen, out, shown, summary_hash)?;
                    }
                    spent = true;
                    spent_line = Some(sikkatu_ops::llm::call_error("", e).message);
                    break;
                }
                Err(e) => return Err(ChatError::Model(e)),
            };
            let answer = step.value;
            let mut lines = Vec::new();
            let mut results = Vec::new();
            let mut changed = false;
            for c in &answer.calls {
                let fresh = status["plan_runs"]
                    .as_array()
                    .and_then(|r| r.last())
                    .and_then(|r| r["run"].as_str())
                    .map(str::to_string);
                let run = last_run.clone().or(fresh);
                let prepared = if stale && c.op == "brief.confirm" {
                    Err(text("why_summary_stale", &[]))
                } else {
                    self.prepare(
                        c,
                        words,
                        asked,
                        words_read,
                        refine_stop.is_some(),
                        shown_hash.as_deref(),
                        run.as_deref(),
                        answered.as_deref(),
                    )
                };
                let args = match prepared {
                    Ok(a) => a,
                    Err(why) => {
                        lines.push(text("call_skipped", &[("op", &c.op), ("why", &why)]));
                        notes.push(CallNote {
                            op: c.op.clone(),
                            seq: None,
                            ok: false,
                            code: Some("skipped".into()),
                        });
                        results.push(json!({"op": c.op, "ok": false, "skipped": why}));
                        continue;
                    }
                };
                let reason = Some(truncate(words, sikkatu_ops::dispatch::REASON_MAX));
                let r = dispatch(&self.call(&c.op, args, reason), &self.env(Actor::Agent));
                lines.push(call_line(&r));
                lines.extend(said_for_user(&r));
                notes.push(note(&r));
                results.push(result_value(&r));
                answers.insert(c.op.clone(), answer_of(&r));
                if r.ok && c.op == "export.all" && self.has_cad() {
                    let r = self.act("out.publish", "publish_reason");
                    lines.push(call_line(&r));
                    notes.push(note(&r));
                    results.push(result_value(&r));
                }
                if c.op == "brief.confirm"
                    && r.error.as_ref().map(|e| e.code.as_str()) == Some("summary-stale")
                {
                    stale = true;
                }
                if r.ok && r.effect != Some(sikkatu_ops::Effect::Read) {
                    seen = Seen::default();
                }
                // A draft of a report read now, the loads of the rooms: the skill for them
                // speaks from the next step on.
                let brings = match c.op.as_str() {
                    "geology.read" => Some("geology-draft"),
                    "mep.loads" => Some("cooling"),
                    _ => None,
                };
                if let Some(state) = brings.filter(|s| r.ok && !states.contains(s)) {
                    states.push(state);
                    system = self.system(&stage, &states);
                }
                if r.ok && (c.op == "plan.generate" || c.op == "plan.from_sketch") {
                    last_run = r
                        .result
                        .as_ref()
                        .and_then(|v| v["run"].as_str())
                        .map(str::to_string);
                }
                if r.ok && c.op == "brief.parse" {
                    answered = None;
                }
                if let Some(v) = r.result.as_ref().filter(|_| r.ok && c.op == "answer.read") {
                    answered = v["words"]
                        .as_str()
                        .filter(|w| !w.is_empty())
                        .map(str::to_string);
                    if let Some(run) = v["apply"]["run"].as_str() {
                        last_run = Some(run.to_string());
                    }
                }
                if r.ok && PLAN_CHANGING.contains(&c.op.as_str()) {
                    changed = true;
                    if r.effect == Some(sikkatu_ops::Effect::Destructive) {
                        if let (Some(rf), Some(seq)) = (refiner.as_mut(), r.seq) {
                            rf.changed(seq);
                        }
                    }
                }
                if !r.ok {
                    spent = budget_spent(&r);
                    break;
                }
            }
            // 4. The check of the plan after a change.
            if changed {
                let r = self.read("verify.all", json!({"scope": "plan"}))?;
                let issues = r.issues.clone().unwrap_or_default();
                seen.plan_issues = Some(issues.clone());
                let rf = refiner.get_or_insert_with(|| Refiner::new(REFINE_LIMIT));
                if let Some(stop) = rf.observe(&issues) {
                    refine_stop = Some(stop);
                }
                let s = rf.last();
                results.push(json!({"op": "verify.all", "scope": "plan", "seq": r.seq,
                                    "errors": s.errors, "warnings": s.warnings,
                                    "issues": compact_issues(&issues)}));
            }
            // 5. The words, with the values of their pointers, then what to show.
            if !answer.say.trim().is_empty() {
                let refs = Refs::of(&self.setup.root).with_answers(&answers);
                // The numbers of the brief, of its summary and of what the user has fixed are
                // not the model's claims.
                let mut known = refs.told_numbers();
                if let Some(t) = seen.summary.as_ref().and_then(|v| v["text"].as_str()) {
                    known.extend(numbers_of(t));
                }
                let a = annotate_known(answer.say.trim(), &|k| refs.resolve(k), &known);
                out.push(text("agent", &[("text", &a.text)]));
                says.push(a.text);
            }
            out.extend(lines);
            // A stale summary is shown anew once, whether the model asks or not.
            let mut show_items = answer.show.clone();
            if stale && !reshown {
                if !show_items.contains(&Show::BriefSummary) {
                    show_items.push(Show::BriefSummary);
                }
                reshown = true;
            }
            for item in &show_items {
                let mut hash = None;
                let mut run = None;
                out.extend(self.show(
                    *item,
                    last_run.as_deref(),
                    &mut seen,
                    &mut hash,
                    &mut run,
                )?);
                if run.is_some() {
                    last_run.clone_from(&run);
                    *run_shown = run;
                }
                if let Some(h) = hash {
                    shown_hash = Some(h.clone());
                    *summary_hash = Some(h);
                }
                shown.push(item.as_str().to_string());
            }
            if spent {
                break;
            }
            if answer.calls.is_empty() {
                done = true;
                break;
            }
            messages.push(Message::assistant(step.json.to_string()));
            messages.push(Message::user(self.results(&results, flags)));
        }
        if !done && !spent {
            out.push(text("steps_limit", &[("n", &STEPS_MAX.to_string())]));
        }

        // The end of the loop of the plan: the stop, what is left, the best back.
        if let Some(rf) = refiner {
            let stop = refine_stop.unwrap_or(if rf.last().errors == 0 {
                Stop::Converged
            } else {
                Stop::NoProposal
            });
            let o = rf.finish(stop, Back::ByErrors);
            // The errors left that are only wishes of the user the plan does not do: the
            // plan is not called free of errors, and the wishes are counted (PR 3.14).
            let wishes = seen.plan_issues.as_ref().map_or(0, |v| {
                v.iter()
                    .filter(|i| i.code == sikkatu_model::Code::BriefUnmet)
                    .count()
            });
            if stop == Stop::Converged {
                out.push(text(
                    "refine_converged",
                    &[("warnings", &o.last.warnings.to_string())],
                ));
            } else if o.restore.is_none() && wishes > 0 && wishes == o.last.errors {
                out.push(text(
                    "refine_wishes",
                    &[
                        ("wishes", &wishes.to_string()),
                        ("warnings", &o.last.warnings.to_string()),
                    ],
                ));
            } else {
                let reason = text(&format!("refine_reason_{}", stop.as_str()), &[]);
                out.push(text(
                    "refine_stopped",
                    &[
                        ("reason", &reason),
                        ("errors", &o.last.errors.to_string()),
                        ("warnings", &o.last.warnings.to_string()),
                    ],
                ));
            }
            if let Some(seq) = o.restore {
                let r = dispatch(
                    &self.call(
                        "project.restore",
                        json!({"seq": seq}),
                        Some(text("restore_reason", &[])),
                    ),
                    &self.env(Actor::Agent),
                );
                out.push(call_line(&r));
                notes.push(note(&r));
                if r.ok {
                    out.push(text("refine_restored", &[("seq", &seq.to_string())]));
                }
            }
        }
        if spent {
            out.extend(spent_line);
            out.push(text("budget_again", &[]));
            return Ok(Ended::BudgetSpent);
        }
        Ok(Ended::Whole)
    }

    /// The summary and the questions of the brief the words of the turn have just made, for
    /// a turn whose model gave no reply (PR 3.14).
    fn show_brief(
        &self,
        seen: &mut Seen,
        out: &mut Vec<String>,
        shown: &mut Vec<String>,
        summary_hash: &mut Option<String>,
    ) -> Result<(), ChatError> {
        for item in [Show::BriefSummary, Show::BriefQuestions] {
            let mut hash = None;
            let mut run = None;
            out.extend(self.show(item, None, seen, &mut hash, &mut run)?);
            if let Some(h) = hash {
                *summary_hash = Some(h);
            }
            shown.push(item.as_str().to_string());
        }
        Ok(())
    }

    fn results(&self, results: &[Value], flags: &mut Vec<(String, Flag)>) -> String {
        let blocks: Vec<String> = results
            .iter()
            .map(|r| {
                let op = r["op"].as_str().unwrap_or("");
                let id = r["seq"].as_u64().map(|s| s.to_string()).unwrap_or_default();
                block(&format!("op:{op}"), &id, r, flags)
            })
            .collect();
        format!("<results>\n{}\n</results>", blocks.join("\n"))
    }
}

/// The model of a dialogue in `mode` for the project `root`: `live` reads
/// `inputs/local/llm.json`, `replay:FILE` answers from the file, `off` cannot talk
/// (`needs_model`). The records take their time from `clock`.
pub fn model_for(
    mode: &LlmMode,
    root: &Path,
    clock: fn() -> Timestamp,
) -> Result<LlmClient, ChatError> {
    let m = match mode {
        LlmMode::Off => return Err(ChatError::Call(text("needs_model", &[]))),
        LlmMode::Live => sikkatu_llm::Mode::Live,
        LlmMode::Replay(f) => sikkatu_llm::Mode::Replay(PathBuf::from(f)),
    };
    LlmClient::new(m, root)
        .map(|c| c.with_clock(move || clock().as_str().to_string()))
        .map_err(ChatError::Model)
}

/// A whole dialogue from its replies, as `sikkatu chat --input` and the tests run it:
/// the transcript the user reads (each reply as `you`, then the lines of the turn, turns
/// apart by an empty line). The model and the operations both answer in `mode`.
pub fn run_dialogue(
    root: &Path,
    words: &[String],
    mode: &LlmMode,
    clock: fn() -> Timestamp,
    uuid: fn() -> Result<Uuid, String>,
) -> Result<String, ChatError> {
    let client = model_for(mode, root, clock)?;
    let setup = ChatSetup {
        root: root.to_path_buf(),
        session: "main".to_string(),
        llm: Some(mode.clone()),
        clock,
        uuid,
        terminal: None,
        suanpan: None,
        cad: None,
    };
    let mut chat = Chat::open(setup, client)?;
    let mut turns = Vec::new();
    for w in words {
        let you = sikkatu_ops::lang::with(chat.lang_for(w), || text("you", &[("text", w)]));
        let mut lines = vec![you];
        lines.extend(chat.turn(w)?);
        turns.push(lines.join("\n"));
    }
    Ok(format!("{}\n", turns.join("\n\n")))
}

/// The replies of a dialogue file: separated by a line `---`, as in `tests/briefs/`.
pub fn replies(text: &str) -> Vec<String> {
    text.split("\n---\n")
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty())
        .collect()
}

/// The journal of a project as a dialogue test compares it: one line each with `seq`,
/// `op`, `actor`, `result` and `after` (the time and the hash of a line are not
/// compared).
pub fn journal_lines(root: &Path) -> Result<String, String> {
    let lines = sikkatu_ops::Journal::new(root)
        .lines()
        .map_err(|e| e.message)?;
    let mut out = String::new();
    for l in lines {
        let v = json!({"seq": l.seq, "op": l.op, "actor": l.actor, "result": l.result,
                       "after": l.after});
        out.push_str(&v.to_string());
        out.push('\n');
    }
    Ok(out)
}

/// The code a failed reply of the model maps to, for the exit code of `sikkatu chat`.
pub fn model_code(e: &LlmError) -> CallCode {
    match e {
        LlmError::Off => CallCode::LlmOff,
        LlmError::ReplayMiss { .. } => CallCode::LlmReplayMiss,
        LlmError::Unavailable { .. }
        | LlmError::NoAnswer { .. }
        | LlmError::Unsent { .. }
        | LlmError::NoPicture { .. } => CallCode::LlmUnavailable,
        LlmError::BudgetExhausted { .. } => CallCode::LlmBudgetExhausted,
        LlmError::InvalidOutput { .. }
        | LlmError::Truncated { .. }
        | LlmError::NoRoom { .. }
        | LlmError::Refused { .. } => CallCode::OpFailed,
    }
}

#[cfg(test)]
#[path = "../../sikkatu-verify/tests/common/cad.rs"]
mod cad;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// `f` with the texts in English: the language of English words (PR 3.17).
    fn en<R>(f: impl FnOnce() -> R) -> R {
        sikkatu_ops::lang::with(sikkatu_ops::lang::Lang::En, f)
    }

    use sikkatu_llm::{Failure, Mode, Reply as WireReply, Transport};

    fn clock() -> Timestamp {
        Timestamp::parse("2026-03-01T00:00:00Z").unwrap()
    }

    fn uuid() -> Result<Uuid, String> {
        Uuid::parse("00000000-0000-4000-8000-000000000036").map_err(|e| e.to_string())
    }

    /// Two releases of one model differ by their ids and times: the model reads the same
    /// of both, and what the checks found.
    #[test]
    fn a_release_says_its_files_and_findings() {
        let release = |uuid: &str, at: &str| {
            json!({
                "project_uuid": uuid,
                "created_at": at,
                "model_hash": "00",
                "files": [
                    {"path": "model.ifc", "sha256": "11", "size": 7},
                    {"path": "model.loads.json", "sha256": "22", "size": 9},
                ],
                "counts": {"loads": 3},
                "verify": {"errors": 0, "warnings": 2, "report": "manifest"},
            })
        };
        let one = release_digest(&release("a", "2026-03-01T00:00:00Z"));
        let files = ["model.ifc", "model.loads.json"];
        assert_eq!(one, json!({"files": files, "errors": 0, "warnings": 2}));
        assert_eq!(one, release_digest(&release("b", "2026-12-23T00:00:00Z")));
    }

    /// A model that answers from a script, in order, in the `openai-compatible` format.
    pub(crate) struct Script(pub Arc<Mutex<Vec<String>>>);

    impl Transport for Script {
        fn post(
            &self,
            _: &str,
            _: &[(String, String)],
            _: &str,
            _: u64,
        ) -> Result<WireReply, Failure> {
            let mut s = self.0.lock().unwrap();
            if s.is_empty() {
                return Ok(WireReply::new(400, "{}"));
            }
            let text = s.remove(0);
            let body = json!({"choices": [{"message": {"role": "assistant", "content": text}}],
                              "usage": {"prompt_tokens": 0, "completion_tokens": 0}});
            Ok(WireReply::new(200, body.to_string()))
        }
    }

    pub(crate) fn step(v: Value) -> String {
        v.to_string()
    }

    /// A dialogue over a new project at `root` whose model answers `answers` in turn; the
    /// operations call no model (`off`).
    pub(crate) fn scripted_chat(
        root: &Path,
        answers: Vec<String>,
    ) -> (Chat<'static>, Arc<Mutex<Vec<String>>>) {
        scripted_with(root, answers, None)
    }

    fn scripted_with(
        root: &Path,
        answers: Vec<String>,
        terminal: Option<&'static dyn Terminal>,
    ) -> (Chat<'static>, Arc<Mutex<Vec<String>>>) {
        let local = root.join("inputs/local");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(
            local.join("llm.json"),
            json!({"profiles": {"api": {"format": "openai-compatible",
                   "url": "http://127.0.0.1:9", "model": "script"}}})
            .to_string(),
        )
        .unwrap();
        let script = Arc::new(Mutex::new(answers));
        let client = LlmClient::new(Mode::Live, root)
            .unwrap()
            .with_transport(Box::new(Script(Arc::clone(&script))));
        let setup = ChatSetup {
            root: root.to_path_buf(),
            session: "main".into(),
            llm: Some(LlmMode::Off),
            clock,
            uuid,
            terminal,
            suanpan: None,
            cad: None,
        };
        (Chat::open(setup, client).unwrap(), script)
    }

    /// A call of the user from the command line, the model off.
    fn by_user(root: &Path, op: &str, args: Value) -> Reply {
        let mut c = Call::new(op);
        c.args = args;
        c.project = Some(root.display().to_string());
        c.llm = Some("off".into());
        let mut e = Env::new(Actor::User, Channel::Cli);
        e.clock = clock;
        e.uuid = uuid;
        let r = dispatch(&c, &e);
        assert!(r.ok, "{}", r.to_json());
        r
    }

    fn repo(path: &str) -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join(path)
    }

    /// PR 3.14: an answer of the model that stays wrong does not end the dialogue. The
    /// words were read already (`brief.parse` reads them without a model here); the turn
    /// shows the call, the failure, the summary and the questions they made, and the
    /// summary counts as shown, so a yes to it confirms it. The next words go to the model
    /// again.
    #[test]
    fn the_dialogue_goes_on_when_the_model_answers_nothing_usable() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c04");
        let (mut chat, script) = scripted_chat(
            &root,
            vec![
                "no object here".into(),
                "none here either".into(),
                step(json!({"say": "Noted."})),
            ],
        );
        let lines = chat
            .turn("A one-storey house of 120 m2 with two bedrooms.")
            .unwrap();
        assert_eq!(script.lock().unwrap().len(), 1, "both attempts were asked");
        assert!(lines[0].contains("brief.parse"), "{lines:?}");
        // English words: the lines are English (PR 3.17).
        assert!(lines
            .iter()
            .any(|l| l.starts_with(&en(|| text("model_failed", &[("message", "")])))));
        assert_eq!(
            lines.last().unwrap(),
            &en(|| text("model_failed_read", &[]))
        );
        let summary = by_user(&root, "brief.summary", json!({}));
        let first = summary.result.as_ref().unwrap()["text"]
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .to_string();
        assert!(lines.contains(&first), "{lines:?}");
        assert!(chat.session.shown_summary().is_some());
        let next = chat.turn("And a terrace.").unwrap();
        assert!(
            next.contains(&en(|| text("agent", &[("text", "Noted.")]))),
            "{next:?}"
        );
    }

    /// The token limit of the project in `llm.json`, or none (PR 4.7).
    fn limit(root: &Path, tokens: Option<u64>) {
        let file = root.join(sikkatu_llm::LLM_FILE);
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        match tokens {
            Some(n) => v["budget"] = json!({"tokens_per_project": n}),
            None => drop(v.as_object_mut().unwrap().remove("budget")),
        }
        std::fs::write(&file, v.to_string()).unwrap();
    }

    /// PR 4.7: once the token limit of the project is spent the model is asked nothing
    /// more. The turn shows what it did and what the user can do, its error carries the
    /// lines, and the same dialogue goes on as soon as the file has a higher limit.
    #[test]
    fn the_dialogue_stops_at_the_token_limit_and_goes_on_after_it() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c08");
        let (mut chat, script) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "Two storeys. How many bedrooms?"})),
                step(json!({"say": "Three bedrooms, then."})),
            ],
        );
        chat.turn("Two storeys.").unwrap();
        // One answer is on record: it cost more than one token.
        limit(&root, Some(1));
        let lines = match chat.turn("Three bedrooms.") {
            Err(ChatError::Budget(lines)) => lines,
            other => panic!("{other:?}"),
        };
        assert_eq!(script.lock().unwrap().len(), 1, "nobody was asked");
        let spent = sikkatu_llm::spent_total(&root);
        assert!(spent > 1);
        // The words are in the brief: its line and its summary are shown, then the limit.
        assert!(lines[0].starts_with("\u{2192} brief.parse"), "{lines:?}");
        assert!(chat.session().shown_summary().is_some());
        let n = lines.len();
        let limit_line = en(|| {
            sikkatu_ops::llm::call_error("", LlmError::BudgetExhausted { spent, limit: 1 }).message
        });
        assert_eq!(
            lines[n - 2..],
            [limit_line, en(|| text("budget_again", &[]))]
        );
        assert_eq!(
            ChatError::Budget(lines.clone()).to_string(),
            lines.join("\n")
        );
        // The turn is whole in the session: nothing to close when the dialogue opens again.
        assert_eq!(chat.session().entries().len(), 4);
        assert_eq!(chat.session().cut_off(), None);
        limit(&root, Some(1_000_000));
        let lines = chat.turn("Three bedrooms.").unwrap();
        assert!(
            lines.contains(&en(|| text("agent", &[("text", "Three bedrooms, then.")]))),
            "{lines:?}"
        );
    }

    /// PR 4.7: when `brief.parse` itself is refused for the limit, the words are not read in
    /// its place and are said again after it; they answer the question before the refusal,
    /// not its text.
    #[test]
    fn words_refused_for_the_limit_answer_their_question_again() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c09");
        let (mut chat, script) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "Two storeys. How many bedrooms?"})),
                step(json!({"say": "Noted."})),
            ],
        );
        chat.turn("Two storeys.").unwrap();
        // From here the operations ask the model too: nothing listens at its address.
        chat.setup.llm = Some(LlmMode::Live);
        limit(&root, Some(1));
        let before = std::fs::read(root.join("project.json")).unwrap();
        let lines = match chat.turn("Three.") {
            Err(ChatError::Budget(lines)) => lines,
            other => panic!("{other:?}"),
        };
        assert_eq!(lines.len(), 2, "said once: {lines:?}");
        assert!(lines[0].starts_with("\u{2192} brief.parse: "), "{lines:?}");
        assert_eq!(script.lock().unwrap().len(), 1);
        assert_eq!(std::fs::read(root.join("project.json")).unwrap(), before);
        assert_eq!(
            last_told(chat.session()),
            "Sikkatu: Two storeys. How many bedrooms?"
        );
        limit(&root, None);
        chat.setup.llm = Some(LlmMode::Off);
        chat.turn("Three.").unwrap();
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let parses: Vec<_> = lines
            .iter()
            .filter(|l| l.op == "brief.parse")
            .map(|l| (l.result.as_str(), l.args["asked"].as_str()))
            .collect();
        let question = Some("Sikkatu: Two storeys. How many bedrooms?");
        assert_eq!(
            parses,
            [
                ("ok", None),
                ("llm-budget-exhausted", question),
                ("ok", question)
            ]
        );
    }

    /// PR 3.18: what the user wrote on the sheet of the variants goes to `brief.parse` word
    /// for word, whatever the model puts there, and once; an answer the model makes up is
    /// not taken.
    #[test]
    fn the_words_of_an_answer_are_the_users() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("p");
        by_user(&root, "project.new", json!({"title": "t"}));
        let first = "A one-storey house of about 120 m2 with two bedrooms, a living room and \
                     a kitchen. The plot is 20 by 30 m, the road on the south side.";
        by_user(&root, "brief.parse", json!({"text": first}));
        let hash = by_user(&root, "brief.summary", json!({})).result.unwrap()["summary_hash"]
            .as_str()
            .unwrap()
            .to_string();
        by_user(
            &root,
            "brief.confirm",
            json!({"summary_hash": hash, "owner_reply": "yes"}),
        );
        let made = by_user(&root, "plan.generate", json!({"variants": 1}))
            .result
            .unwrap()["run"]
            .as_str()
            .unwrap()
            .to_string();
        let answer = |remark: &str| {
            json!({"format": "sikkatucad-answer", "version": 1, "sheet": {"sha256": ""},
                   "run": made, "choice": null,
                   "variants": [{"id": "c1", "score": 1, "remark": remark}]})
        };
        std::fs::write(
            root.join("inputs/variants.answer.json"),
            answer("A pantry is needed.").to_string(),
        )
        .unwrap();
        let call = |op: &str, args: Value| {
            step(json!({"say": "", "calls": [{"op": op, "args": args.to_string()}]}))
        };
        let (mut chat, _) = scripted_chat(
            &root,
            vec![
                call("answer.read", json!({"data": answer("A pool.")})),
                call(
                    "answer.read",
                    json!({"file": "inputs/variants.answer.json", "data": answer("A pool.")}),
                ),
                call("brief.parse", json!({"text": "A pool."})),
                call("brief.parse", json!({"text": "A pool."})),
                step(json!({"say": "Noted."})),
            ],
        );
        let words = "I answered in SikkatuCAD.";
        chat.turn(words).unwrap();
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let of = |op: &str| -> Vec<_> {
            lines
                .iter()
                .filter(|l| l.op == op && l.actor == Actor::Agent && l.result == "ok")
                .map(|l| l.args["text"].clone())
                .collect()
        };
        assert_eq!(of("answer.read").len(), 1);
        assert_eq!(
            of("brief.parse"),
            [json!("A pantry is needed."), json!(words)]
        );
        assert!(!lines.iter().any(|l| l.args.to_string().contains("A pool.")));
    }

    /// PR 3.14: before a variant is taken the findings of the plan are not "no errors".
    #[test]
    fn no_plan_has_no_findings_of_its_own() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c05");
        let (mut chat, _) = scripted_chat(
            &root,
            vec![step(json!({"say": "Here.", "show": ["plan_issues"]}))],
        );
        let lines = chat.turn("What does the check of the plan say?").unwrap();
        assert!(
            lines.contains(&en(|| text("plan_issues_none", &[]))),
            "{lines:?}"
        );
        assert!(!lines.iter().any(|l| l.starts_with(
            &en(|| text("plan_issues_head", &[("errors", ""), ("warnings", "")]))
                .split(':')
                .next()
                .unwrap()
                .to_string()
        )));
    }

    /// The location of the plot never reaches the model (PR 3.11): the contour, the
    /// latitude and longitude of the boreholes and the words of the report about the site
    /// are taken out of what `model.get` and `ops.log` answer before the answers go back to
    /// the model (`egress_whitelist` of the dialogue).
    #[test]
    fn egress_whitelist_of_the_dialogue() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c03");
        let get = |p: &str| json!({"op": "model.get", "args": json!({"pointer": p}).to_string()});
        let (mut chat, script) = scripted_chat(
            &root,
            vec![
                step(
                    json!({"say": "", "calls": [get("/site"), get("/site/boundary"),
                    get("/geology"), {"op": "ops.log", "args": "{}"}]}),
                ),
                step(json!({"say": "Done."})),
            ],
        );
        by_user(
            &root,
            "site.set",
            json!({"boundary": [[0, 0], [23457, 0], [23457, 31239], [11113, 31239], [0, 19871]],
                   "quote": "the plot from the survey"}),
        );
        std::fs::create_dir_all(root.join("inputs")).unwrap();
        std::fs::copy(
            repo("tests/geology/th01/geology.json"),
            root.join("inputs/geology.json"),
        )
        .unwrap();
        by_user(
            &root,
            "geology.import",
            json!({"file": "inputs/geology.json",
                   "place": {"borehole": "bh-1", "x_mm": 12000, "y_mm": 25000}}),
        );
        chat.turn("Where is the plot?").unwrap();
        assert!(script.lock().unwrap().is_empty());
        let sent = std::fs::read_to_string(root.join(sikkatu_llm::LLM_JSONL)).unwrap();
        for control in [
            "23457",
            "31239",
            "11113",
            "19871",
            "8.607165",
            "98.045912",
            "Phang Nga",
        ] {
            assert!(!sent.contains(control), "{control} went to the model");
        }
        assert!(sent.contains(crate::private::HIDDEN), "{sent}");
        // What is not the location still goes: the depth of a borehole, the setbacks.
        assert!(sent.contains("end_mm"), "{sent}");
    }

    /// What an operation has in words for the user already is shown as it is (PR 8.5); once the
    /// rooms have their loads, the skill of the air conditioners speaks, in that turn and later.
    #[test]
    fn the_loads_go_to_the_user_in_words_and_bring_their_skill() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c10");
        let guess = json!({"mode": "specific"}).to_string();
        let (mut chat, _script) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "", "calls": [{"op": "mep.loads", "args": guess}]})),
                step(json!({"say": "Shall I choose the units?"})),
                step(json!({"say": "Good."})),
            ],
        );
        std::fs::copy(
            repo("tests/fixtures/house-b/project.json"),
            root.join("project.json"),
        )
        .unwrap();
        let skill = "[design-vrf]";
        let calls = || -> Vec<bool> {
            let sent = std::fs::read_to_string(root.join(sikkatu_llm::LLM_JSONL)).unwrap();
            sent.lines().map(|l| l.contains(skill)).collect()
        };
        let lines = chat.turn("How much cooling do we need?").unwrap();
        let loads = by_user(&root, "mep.loads", json!({"mode": "specific"}));
        let told = loads.result.unwrap()["told"].as_str().unwrap().to_string();
        assert!(told.lines().count() > 1, "{told}");
        assert!(lines.contains(&told), "{lines:?}");
        assert_eq!(lines.iter().filter(|l| **l == told).count(), 1);
        assert_eq!(calls(), [false, true]);
        chat.turn("Later.").unwrap();
        assert_eq!(calls(), [false, true, true]);
    }

    /// `plan.apply` without a run takes the run whose variants the user saw, not the
    /// newest run made for the brief (PR 3.11).
    #[test]
    fn plan_apply_takes_the_run_the_user_saw() {
        let d = tempfile::tempdir().unwrap();
        // Two runs of b01 made one after the other: their names, and which comes first.
        let runs = |root: &Path, seeds: &[u64]| -> Vec<String> {
            let text = std::fs::read_to_string(repo("tests/briefs/b01.txt")).unwrap();
            for reply in text.split("\n---\n") {
                by_user(root, "brief.parse", json!({"text": reply.trim()}));
            }
            let s = by_user(root, "brief.summary", json!({}));
            let hash = s.result.unwrap()["summary_hash"].clone();
            by_user(
                root,
                "brief.confirm",
                json!({"summary_hash": hash, "owner_reply": "yes"}),
            );
            seeds
                .iter()
                .map(|seed| {
                    let r = by_user(root, "plan.generate", json!({"seed": seed}));
                    r.result.unwrap()["run"].as_str().unwrap().to_string()
                })
                .collect()
        };
        let probe = d.path().join("probe/c04");
        std::fs::create_dir_all(probe.parent().unwrap()).unwrap();
        by_user(&probe, "project.new", json!({"title": "c04"}));
        let names = runs(&probe, &[1, 2]);
        // The run the user sees is the older one and the first by name: neither the
        // newest nor the last by name.
        let seeds = if names[0] < names[1] { [1, 2] } else { [2, 1] };
        let root = d.path().join("c04");
        let (mut chat, script) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "", "show": ["plan_variants"]})),
                step(json!({"say": "", "calls": [{"op": "plan.apply",
                    "args": "{\"candidate\": \"c1\"}"}]})),
                step(json!({"say": "Done."})),
                step(json!({"say": "", "calls": [{"op": "plan.apply",
                    "args": "{\"candidate\": \"c1\"}"}]})),
                step(json!({"say": "Never asked."})),
            ],
        );
        let made = runs(&root, &seeds[..1]);
        // "Show the variants", in Russian as the brief of b01.
        chat.turn("\u{041f}\u{043e}\u{043a}\u{0430}\u{0436}\u{0438}\u{0442}\u{0435} \u{0432}\u{0430}\u{0440}\u{0438}\u{0430}\u{043d}\u{0442}\u{044b}.").unwrap();
        assert_eq!(chat.session().shown_run(), Some(made[0].as_str()));
        let newer = by_user(&root, "plan.generate", json!({"seed": seeds[1]}));
        let newer = newer.result.unwrap()["run"].as_str().unwrap().to_string();
        assert!(made[0] < newer);
        // "We take the first variant".
        chat.turn("\u{0411}\u{0435}\u{0440}\u{0451}\u{043c} \u{043f}\u{0435}\u{0440}\u{0432}\u{044b}\u{0439} \u{0432}\u{0430}\u{0440}\u{0438}\u{0430}\u{043d}\u{0442}.").unwrap();
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let apply = lines.iter().rev().find(|l| l.op == "plan.apply").unwrap();
        assert_eq!(apply.args["run"], json!(made[0]), "{:?}", apply.result);
        // PR 4.7: the first step of the next turn changes the plan and spends the token
        // limit of the project. The check of the plan is closed as in a whole turn, and only
        // then the user reads what to do about the limit.
        limit(&root, Some(sikkatu_llm::spent_total(&root) + 1));
        let out = match chat.turn("\u{0415}\u{0449}\u{0451} \u{0440}\u{0430}\u{0437}.") {
            Err(ChatError::Budget(lines)) => lines,
            other => panic!("{other:?}"),
        };
        assert_eq!(script.lock().unwrap().len(), 1, "one step was made");
        let n = out.len();
        assert!(out[0].starts_with("\u{2192} plan.apply"), "{out:?}");
        let closed = text("refine_converged", &[("warnings", "")]);
        let closed = closed.split(',').next().unwrap();
        assert!(out[n - 3].starts_with(closed), "{out:?}");
        assert!(out[n - 2].contains("budget.tokens_per_project"), "{out:?}");
        assert_eq!(out[n - 1], text("budget_again", &[]));
    }

    /// A turn cut off after the user's words is closed when the dialogue opens again:
    /// the calls it made come from the journal into the session, and the user is told
    /// (PR 3.11).
    #[test]
    fn a_cut_off_turn_is_closed_on_opening() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c05");
        let (mut chat, _) = scripted_chat(&root, vec![step(json!({"say": "Noted."}))]);
        chat.turn("Two storeys.").unwrap();
        // The process ends after the words of the next turn and one call of it.
        let mut s = Session::open(&root, "main").unwrap();
        s.append(Entry::User {
            n: s.next(),
            ts: clock().as_str().to_string(),
            text: "Three bedrooms.".into(),
        })
        .unwrap();
        let mut c = Call::new("brief.parse");
        c.args = json!({"text": "Three bedrooms."});
        c.project = Some(root.display().to_string());
        c.llm = Some("off".into());
        let mut e = Env::new(Actor::User, Channel::Chat);
        e.clock = clock;
        e.uuid = uuid;
        let seq = dispatch(&c, &e).seq.unwrap();
        drop(chat);
        let (chat, _) = scripted_chat(&root, Vec::new());
        assert_eq!(chat.recovered().len(), 2, "{:?}", chat.recovered());
        assert!(chat.recovered()[1].contains(&seq.to_string()));
        match chat.session().entries().last().unwrap() {
            Entry::Agent {
                calls, recovered, ..
            } => {
                assert!(*recovered);
                assert_eq!(
                    (calls[0].op.as_str(), calls[0].seq),
                    ("brief.parse", Some(seq))
                );
            }
            other => panic!("{other:?}"),
        }
        // Opened again: nothing more to close.
        let (chat, _) = scripted_chat(&root, Vec::new());
        assert!(chat.recovered().is_empty());
    }

    /// After the brief is confirmed, words that change its summary go to brief.parse as
    /// the user's, whatever the model does; other words do not (PR 3.11).
    #[test]
    fn words_that_change_the_brief_are_read_after_the_confirmation() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c06");
        let (mut chat, _) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "Noted."})),
                step(json!({"say": "Noted."})),
                step(json!({"say": "Noted."})),
            ],
        );
        let text = std::fs::read_to_string(repo("tests/briefs/b01.txt")).unwrap();
        for reply in text.split("\n---\n") {
            by_user(&root, "brief.parse", json!({"text": reply.trim()}));
        }
        let s = by_user(&root, "brief.summary", json!({}));
        let hash = s.result.unwrap()["summary_hash"].clone();
        by_user(
            &root,
            "brief.confirm",
            json!({"summary_hash": hash, "owner_reply": "yes"}),
        );
        let parses = |root: &Path| {
            sikkatu_ops::Journal::new(root)
                .lines()
                .unwrap()
                .iter()
                .filter(|l| l.op == "brief.parse")
                .count()
        };
        let before = parses(&root);
        // "Show the plan": no fact of the brief.
        let out = chat.turn("\u{041f}\u{043e}\u{043a}\u{0430}\u{0436}\u{0438}\u{0442}\u{0435} \u{043f}\u{043b}\u{0430}\u{043d}.").unwrap();
        assert_eq!(parses(&root), before, "{out:?}");
        // The same number of storeys again changes nothing.
        // "One storey", as the brief already says.
        let out = chat.turn("\u{042d}\u{0442}\u{0430}\u{0436}\u{0435}\u{0439} \u{043e}\u{0434}\u{0438}\u{043d}.").unwrap();
        assert_eq!(parses(&root), before, "{out:?}");
        // "Make three storeys".
        let out = chat.turn("\u{0421}\u{0434}\u{0435}\u{043b}\u{0430}\u{0439}\u{0442}\u{0435} \u{0442}\u{0440}\u{0438} \u{044d}\u{0442}\u{0430}\u{0436}\u{0430}.").unwrap();
        assert_eq!(parses(&root), before + 1, "{out:?}");
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let line = lines.iter().rev().find(|l| l.op == "brief.parse").unwrap();
        assert_eq!((line.actor, line.channel), (Actor::User, Channel::Chat));
    }

    /// Words that only name a room the brief added by itself are not a change of the
    /// confirmed brief: "swap the kitchen and the laundry" names the plant room the brief
    /// added for a house of 300 m2, and goes to the model, not to brief.parse (PR 3.13).
    #[test]
    fn words_that_only_name_added_rooms_are_not_a_change_of_the_brief() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c07");
        let (mut chat, _) = scripted_chat(&root, vec![step(json!({"say": "Noted."}))]);
        // "A one-storey house of 300 m2, three bedrooms, a living room, a kitchen, a plot
        // of 30 by 40 metres, the entry from the south."
        by_user(
            &root,
            "brief.parse",
            json!({"text": "\u{041e}\u{0434}\u{043d}\u{043e}\u{044d}\u{0442}\u{0430}\u{0436}\u{043d}\u{044b}\u{0439} \u{0434}\u{043e}\u{043c} 300 \u{043c}\u{00b2}, \u{0442}\u{0440}\u{0438} \u{0441}\u{043f}\u{0430}\u{043b}\u{044c}\u{043d}\u{0438}, \u{0433}\u{043e}\u{0441}\u{0442}\u{0438}\u{043d}\u{0430}\u{044f}, \u{043a}\u{0443}\u{0445}\u{043d}\u{044f}, \u{0443}\u{0447}\u{0430}\u{0441}\u{0442}\u{043e}\u{043a} 30 \u{043d}\u{0430} 40 \u{043c}\u{0435}\u{0442}\u{0440}\u{043e}\u{0432}, \u{0432}\u{0445}\u{043e}\u{0434} \u{0441} \u{044e}\u{0433}\u{0430}."}),
        );
        let s = by_user(&root, "brief.summary", json!({}));
        let hash = s.result.unwrap()["summary_hash"].clone();
        let r = by_user(
            &root,
            "brief.confirm",
            json!({"summary_hash": hash, "owner_reply": "yes"}),
        );
        assert!(r.ok, "{}", r.to_json());
        let parses = sikkatu_ops::Journal::new(&root)
            .lines()
            .unwrap()
            .iter()
            .filter(|l| l.op == "brief.parse")
            .count();
        let words = "\u{041f}\u{043e}\u{043c}\u{0435}\u{043d}\u{044f}\u{0439}\u{0442}\u{0435} \u{043c}\u{0435}\u{0441}\u{0442}\u{0430}\u{043c}\u{0438} \u{043a}\u{0443}\u{0445}\u{043d}\u{044e} \u{0438} \u{043f}\u{043e}\u{0441}\u{0442}\u{0438}\u{0440}\u{043e}\u{0447}\u{043d}\u{0443}\u{044e}.";
        // Read without the model (a dry run), the words adopt the plant room and change
        // nothing else the brief says.
        let mut c = Call::new("brief.parse");
        c.args = json!({"text": words});
        c.project = Some(root.display().to_string());
        c.llm = Some("off".into());
        c.dry_run = true;
        let r = dispatch(&c, &Env::new(Actor::User, Channel::Cli));
        let v = r.result.unwrap();
        assert_eq!(v["summary_changed"], true, "{v}");
        assert_eq!(v["adopts_only"], true, "{v}");
        let out = chat.turn(words).unwrap();
        let after = sikkatu_ops::Journal::new(&root)
            .lines()
            .unwrap()
            .iter()
            .filter(|l| l.op == "brief.parse")
            .count();
        assert_eq!(after, parses, "{out:?}");
        let text = std::fs::read_to_string(root.join("project.json")).unwrap();
        let p = sikkatu_model::from_json_str(&text).unwrap();
        assert!(p.brief.confirmed.is_some(), "{out:?}");
    }

    /// Arguments that are not one JSON object are a fault of the step, repaired once.
    #[test]
    fn arguments_go_as_the_text_of_an_object() {
        assert_eq!(call_args(""), Some(Map::new()));
        assert_eq!(call_args("{\"seq\": 9}").unwrap()["seq"], 9);
        assert_eq!(call_args("[1]"), None);
        let p =
            step_problems(&json!({"calls": [{"op": "a", "args": "{}"}, {"op": "b", "args": "x"}]}));
        assert_eq!(
            p.iter().map(|p| p.pointer.as_str()).collect::<Vec<_>>(),
            ["/calls/1/args"]
        );
        // The schema of a step is closed and within what the API compiles.
        let schema = sikkatu_llm::schema_of::<AgentStep>();
        assert!(sikkatu_llm::forced_schema(sikkatu_llm::Format::Messages, &schema).is_some());
    }

    /// A person at the terminal who confirms everything.
    struct Yes;

    impl Terminal for Yes {
        fn confirm(&self, _: &str, _: sikkatu_ops::Effect, _: &Path) -> bool {
            true
        }
    }

    static YES: Yes = Yes;

    /// `inputs/local/gates.json` holds destructive calls of the agent for a confirmation:
    /// in the dialogue without a terminal (`--input`) the call is refused, with one the
    /// person confirms it, and the text of the model never stands for it.
    #[test]
    fn the_confirm_gate_asks_the_terminal_of_the_dialogue() {
        let d = tempfile::tempdir().unwrap();
        let answers = || {
            vec![
                step(
                    json!({"say": "", "calls": [{"op": "project.restore", "args": "{\"seq\": 9}"}]}),
                ),
                step(json!({"say": "ok"})),
            ]
        };
        for (name, terminal, result) in [
            ("a", None, "gate-blocked"),
            ("b", Some(&YES as &'static dyn Terminal), "ok"),
        ] {
            let root = d.path().join(name);
            let (mut chat, _) = scripted_with(&root, answers(), terminal);
            std::fs::write(
                root.join("inputs/local/gates.json"),
                r#"{"agent": {"destructive": "confirm"}}"#,
            )
            .unwrap();
            std::fs::create_dir_all(root.join("snapshots")).unwrap();
            std::fs::copy(root.join("project.json"), root.join("snapshots/9.json")).unwrap();
            let out = chat.turn("Two storeys.").unwrap();
            let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
            let r = lines.iter().find(|l| l.op == "project.restore").unwrap();
            assert_eq!(
                (r.result.as_str(), r.actor),
                (result, Actor::Agent),
                "{out:?}"
            );
        }
    }

    #[test]
    fn tools_carry_their_arguments() {
        let status = json!({"gates": {"open": ["plan.generate", "brief.parse", "project.status", "plan.apply"]}});
        let t = tools_text(&status);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines.len(), 3, "{t}");
        assert!(lines[0].starts_with("- plan.generate [additive]"), "{t}");
        assert!(
            lines[0].contains("zoning?: {rooms: [{id: string, level: integer}]}"),
            "{t}"
        );
        assert!(lines[1].contains("Args: {text: string}"), "{t}");
        assert!(
            lines[2].contains("Args: {candidate: string, run: string}"),
            "{t}"
        );
    }

    #[test]
    fn a_turn_goes_to_the_session_and_the_brief_reads_the_words() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c00");
        let (mut chat, script) = scripted_chat(
            &root,
            vec![step(
                json!({"say": "Two storeys, then.", "show": ["brief_questions"]}),
            )],
        );
        let out = chat.turn("Two storeys.").unwrap();
        assert!(out[0].starts_with("\u{2192} brief.parse"), "{out:?}");
        assert!(script.lock().unwrap().is_empty());
        let s = chat.session();
        assert_eq!(s.entries().len(), 2);
        match &s.entries()[1] {
            Entry::Agent {
                calls, llm, shown, ..
            } => {
                assert_eq!(calls[0].op, "brief.parse");
                assert_eq!(llm.len(), 1);
                assert_eq!(shown, &["brief_questions"]);
            }
            other => panic!("{other:?}"),
        }
        // The words were read as the user's: the line of brief.parse is the user's.
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let parse = lines.iter().find(|l| l.op == "brief.parse").unwrap();
        assert_eq!((parse.actor, parse.channel), (Actor::User, Channel::Chat));
        // The words of the model with a number and no pointer are marked.
        let (mut chat, _) = scripted_chat(
            &d.path().join("c02"),
            vec![step(json!({"say": "A living room of 30 m\u{b2} it is."}))],
        );
        let out = chat.turn("Hello").unwrap();
        let mark = en(crate::guardrails::unverified_mark);
        assert!(out.iter().any(|l| l.contains(&mark)), "{out:?}");
    }

    /// The words of a turn go to brief.parse with what the dialogue told the user before
    /// them, without the lines of its calls: "three" after "How many bedrooms?" (PR 3.11).
    /// The model of the dialogue does not see the argument: the dialogue fills it.
    #[test]
    fn a_short_answer_is_read_with_the_question_before_it() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c03");
        let (mut chat, _) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "Two storeys. How many bedrooms?"})),
                step(json!({"say": "Three bedrooms."})),
            ],
        );
        assert_eq!(last_told(chat.session()), "");
        chat.turn("Two storeys.").unwrap();
        chat.turn("Three.").unwrap();
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let parses: Vec<_> = lines.iter().filter(|l| l.op == "brief.parse").collect();
        assert_eq!(parses.len(), 2);
        assert!(
            parses[0].args.get("asked").is_none(),
            "{:?}",
            parses[0].args
        );
        assert_eq!(
            parses[1].args["asked"],
            "Sikkatu: Two storeys. How many bedrooms?"
        );
        assert_eq!(last_told(chat.session()), "Sikkatu: Three bedrooms.");
        let status = chat.read_result("project.status").unwrap();
        let tools = tools_text(&status);
        let parse = tools
            .lines()
            .find(|l| l.starts_with("- brief.parse "))
            .unwrap();
        assert!(parse.ends_with(" Args: {text: string}"), "{parse}");
    }

    /// PR 6.10: once the user has linked SikkatuCAD, a release goes there without a word of the
    /// model, which is told of it. Without the link nobody says anything of it.
    #[test]
    fn a_release_goes_to_sikkatucad_by_itself() {
        use super::cad::{Cad, TOKEN};
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("house");
        let model = std::fs::read_to_string(repo("tests/fixtures/house-a/project.json")).unwrap();
        let model = sikkatu_model::from_json_str(&model).unwrap();
        sikkatu_ops::Store::create(&root, &model).unwrap();
        let export = json!({"say": "", "calls": [{"op": "export.all", "args": "{}"}]});
        let said = step(json!({"say": "Here they are."}));
        let answers = vec![step(export.clone()), said.clone(), step(export), said];
        let (mut chat, _) = scripted_chat(&root, answers);
        let sent = |lines: &[String]| lines.iter().any(|l| l.contains("out.publish"));
        let words = "A two-storey house of 160 m2 with three bedrooms.";
        let lines = chat.turn(words).unwrap();
        assert!(lines.iter().any(|l| l.contains("export.all")) && !sent(&lines));

        let cad = Cad::start();
        let link = d.path().join("cad.json");
        sikkatu_ops::exchange::write_link(&link, cad.port, TOKEN).unwrap();
        chat.setup.cad = Some(link);
        let lines = chat.turn(words).unwrap();
        assert!(sent(&lines), "{lines:?}");
        assert_eq!(cad.json("house/folder.json")["draft"], false);
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let line = lines.iter().rfind(|l| l.op == "out.publish").unwrap();
        assert_eq!((line.actor, line.result.as_str()), (Actor::Agent, "ok"));
        assert!(line.reason.as_ref().is_some_and(|r| !r.is_empty()));
    }

    /// No house came out of the brief: the next words choose what to change, so they are read
    /// as the brief though they name nothing of it by themselves, with the changes the
    /// refusal named before them (PR 3.19). Later words are read as before.
    #[test]
    fn the_answer_to_a_refusal_is_read_as_the_brief() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c06");
        let plan = json!({"say": "", "calls": [{"op": "plan.generate", "args": "{}"}]});
        let (mut chat, _) = scripted_chat(
            &root,
            vec![
                step(plan),
                step(json!({"say": "Which one do you choose?"})),
                step(json!({"say": "Noted."})),
                step(json!({"say": "You are welcome."})),
            ],
        );
        by_user(
            &root,
            "brief.parse",
            json!({"text": "A one-storey house of 110 m2 with two bedrooms, a living room and \
                            a kitchen on a plot of 9 by 24 metres, the road on the south side."}),
        );
        let s = by_user(&root, "brief.summary", json!({}));
        let hash = s.result.unwrap()["summary_hash"].clone();
        by_user(
            &root,
            "brief.confirm",
            json!({"summary_hash": hash, "owner_reply": "yes"}),
        );
        let out = chat.turn("Now the plan.").unwrap();
        let refusal = &out[0];
        assert!(
            refusal.contains("plan.generate") && refusal.contains("1) "),
            "{out:?}"
        );
        let parses = || -> Vec<Value> {
            let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
            let parses = lines.into_iter().filter(|l| l.op == "brief.parse");
            parses.map(|l| l.args["asked"].clone()).collect()
        };
        assert_eq!(parses().len(), 1);
        chat.turn("The second one.").unwrap();
        let read = parses();
        assert_eq!(read.len(), 2);
        assert_eq!(
            read[1],
            format!("{refusal}\nSikkatu: Which one do you choose?")
        );
        chat.turn("Thanks a lot.").unwrap();
        assert_eq!(parses().len(), 2);
    }

    /// A summary that went stale after the user saw it (PR 3.11): the confirmation is
    /// refused once, the dialogue shows the summary anew by itself, a second confirmation
    /// in the same turn is not made, and the user's next "yes" confirms what they now saw.
    #[test]
    fn a_stale_summary_is_shown_anew_not_confirmed_again() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("c05");
        let confirm = || step(json!({"say": "", "calls": [{"op": "brief.confirm", "args": "{}"}]}));
        let (mut chat, _) = scripted_chat(
            &root,
            vec![
                step(json!({"say": "", "show": ["brief_summary"]})),
                confirm(),
                confirm(),
                step(json!({"say": "Is the new summary right?"})),
                confirm(),
                step(json!({"say": "Confirmed."})),
            ],
        );
        let b01 = std::fs::read_to_string(repo("tests/briefs/b01.txt")).unwrap();
        by_user(&root, "brief.parse", json!({"text": b01.trim()}));
        chat.turn("Show the summary.").unwrap();
        let seen = chat.session().shown_summary().unwrap().to_string();
        // The brief changes after the user saw its summary: two storeys, not one.
        let r = by_user(&root, "brief.parse", json!({"text": "Two storeys."}));
        assert_eq!(r.result.unwrap()["summary_changed"], true);
        let now = by_user(&root, "brief.summary", json!({}));
        let now = now.result.unwrap()["summary_hash"]
            .as_str()
            .unwrap()
            .to_string();
        assert_ne!(seen, now);
        let out = chat.turn("Yes.").unwrap();
        let skipped = text("why_summary_stale", &[]);
        assert_eq!(
            out.iter().filter(|l| l.contains(&skipped)).count(),
            1,
            "{out:?}"
        );
        assert_eq!(chat.session().shown_summary(), Some(now.as_str()));
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let confirms: Vec<_> = lines
            .iter()
            .filter(|l| l.op == "brief.confirm")
            .map(|l| l.result.as_str())
            .collect();
        assert_eq!(confirms, ["summary-stale"]);
        // The next "yes" confirms the summary the user saw last.
        chat.turn("Yes.").unwrap();
        let lines = sikkatu_ops::Journal::new(&root).lines().unwrap();
        let last = lines
            .iter()
            .rev()
            .find(|l| l.op == "brief.confirm")
            .unwrap();
        assert_eq!(last.args["summary_hash"], json!(now));
        assert_eq!(last.result, "ok");
    }

    /// The lines of calls begin with the mark [`last_told`] leaves out.
    #[test]
    fn the_lines_of_calls_begin_with_their_mark() {
        let params = [("op", "x"), ("seq", "1"), ("message", "m"), ("why", "w")];
        for key in ["call_ok", "call_ok_no_seq", "call_refused", "call_skipped"] {
            assert!(text(key, &params).starts_with(CALL_MARK), "{key}");
        }
    }
}
