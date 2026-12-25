// SPDX-License-Identifier: AGPL-3.0-or-later
//! The client: where an answer comes from in each mode, and how it is recorded.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::{json, Map, Value};

use crate::ahead::{take_in, Held};
use crate::config::{check_address, Config, Format, Profile};
use crate::error::{LlmError, Problem};
use crate::lent::Lent;
use crate::prompt::{Prompt, REPAIR};
use crate::record::{
    nearest, read_records, Message, Record, RecordResponse, Request, Role, Usage, STOP_LENGTH,
    STOP_REFUSAL,
};
use crate::route::{Routed, TaskClass};
use crate::spend::paid;
use crate::structured::{
    is_wordless, of_pieces, parse_tolerant, schema_of, schema_problems, Structured,
};
use crate::transport::{Reply, Transport, UreqTransport};
use crate::watch::{outcome, Asked, Asking, Source, Watch};

/// The file of the project every live answer is written to.
pub const LLM_JSONL: &str = "llm.jsonl";
/// Where a torn last line of `llm.jsonl` is set aside (PR 3.11).
pub const LLM_TORN: &str = "llm.jsonl.torn";
/// At most this many faults go into the repair note.
const NOTE_PROBLEMS: usize = 20;
/// At most this much of a refusal of the profile goes into a reason.
const SNIPPET: usize = 300;
/// The optional properties a forced schema of `anthropic` may have, all together.
pub const OPTIONAL_MAX: usize = 24;
/// The properties with a union type (`anyOf`, a list of types) it may have.
pub const UNIONS_MAX: usize = 16;
/// The first pause before a request goes again; each next one is twice as long.
const PAUSE_FIRST: Duration = Duration::from_secs(1);
/// The longest pause the client chooses itself.
const PAUSE_MAX: Duration = Duration::from_secs(8);
/// The longest `retry-after` of a profile the client waits for; a longer one ends the
/// attempts (a limit of spending, not of the rate).
pub const RETRY_AFTER_MAX: Duration = Duration::from_secs(60);

/// Where answers come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// From the profile of `llm.json`, each answer written to `llm.jsonl`.
    Live,
    /// Only from this file of records.
    Replay(PathBuf),
    /// Nowhere.
    Off,
}

impl Mode {
    /// `live`, `off` or `replay:FILE`.
    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "live" => Some(Mode::Live),
            "off" => Some(Mode::Off),
            _ => s
                .strip_prefix("replay:")
                .filter(|f| !f.is_empty())
                .map(|f| Mode::Replay(PathBuf::from(f))),
        }
    }
}

type Clock = Box<dyn Fn() -> String + Send + Sync>;
type Pause = Arc<dyn Fn(Duration) + Send + Sync>;

/// How many answers in a row may fail to come before the rest of the requests are not even
/// sent ([`LlmClient::structured_all`]): the profile is out of reach then.
const FAILED_IN_ROW: usize = 2;

/// One request of [`LlmClient::structured_all`].
pub struct Ask<'a> {
    pub req: Request,
    /// Makes the picture of this id when the request goes to a profile without its bytes: one
    /// that a record answers for is not made at all. What goes wrong is said in its words.
    pub draw: &'a dyn Fn(&str) -> Result<Vec<u8>, String>,
    /// Puts right in an answer what can be meant in one way only, before it is checked.
    pub mend: &'a dyn Fn(&mut Value),
    /// The checks of an answer besides its schema.
    pub check: &'a dyn Fn(&Value) -> Vec<Problem>,
}

/// How the requests of [`LlmClient::structured_all`] go.
pub struct Going<'a> {
    /// So many are with the model at a time.
    pub at_once: usize,
    /// None is sent any more once it says so.
    pub stop: &'a dyn Fn() -> bool,
    /// Called once for each request: its first answer is there, or will not come.
    pub done: &'a dyn Fn(),
}

impl Going<'_> {
    /// One after another, to the end.
    const ALONE: Going<'static> = Going {
        at_once: 1,
        stop: &|| false,
        done: &|| {},
    };
}

/// A request to the model with which attempt it is and what a record of the cache of `live`
/// must be like to answer it.
struct Wanted<'a> {
    req: &'a Request,
    attempt: u8,
    structured: bool,
    take: &'a dyn Fn(&Record) -> bool,
    draw: &'a dyn Fn(&str) -> Result<Vec<u8>, String>,
}

/// A request comes with its pictures, when nobody makes them on the way.
fn no_bytes(id: &str) -> Result<Vec<u8>, String> {
    Err(format!("the picture {id} has no bytes"))
}

/// What a request finds before anybody is asked.
enum Look {
    /// An answer that is there, and where from.
    There(Box<Record>, Source),
    /// Nothing: its profile has to be asked.
    Ask(Box<Errand>),
}

/// A request on its way to a profile.
struct Errand {
    key: String,
    /// The name of the profile.
    name: String,
    profile: Profile,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
    /// The key of the profile, which no reason may carry.
    secret: Option<String>,
}

/// The language model as an operation sees it.
pub struct LlmClient {
    mode: Mode,
    project: PathBuf,
    config: Option<Config>,
    /// The records of the replay file, or the project's own (the cache of `live`).
    records: Vec<Record>,
    /// How many times a key (and, in `live`, a profile with its model) was answered by this
    /// client: the n-th call takes the n-th record.
    served: BTreeMap<String, usize>,
    /// The keys of the requests answered, in order (the journal line records them).
    keys: Vec<String>,
    /// Whether the answers of a replay file are written to the project's own
    /// `llm.jsonl` too (not on a dry run).
    keep: bool,
    transport: Arc<dyn Transport>,
    /// The model the caller lends, in place of the settings of the project.
    lent: Option<Lent>,
    clock: Clock,
    /// How the client waits before a request goes again.
    pause: Pause,
    /// The journal line the answers are asked for: written into their records, and in a
    /// replay the records of that line come first.
    line: Option<u64>,
    /// Answers asked before the operation took its project (PR 3.11): served first and
    /// written to `llm.jsonl` when served.
    prefetched: Vec<Record>,
    /// The answers this client got from the profile, in order.
    fresh: Vec<Record>,
    /// Why no request goes to the profile: a request no record answers gets it.
    offline: Option<String>,
    /// Who hears of the requests (PR 4.7).
    watch: Option<Arc<dyn Watch>>,
    /// The client asks ahead of an operation (PR 4.7), and what holds its answers on the
    /// disk.
    ahead: bool,
    held: Option<Held>,
}

impl std::fmt::Debug for LlmClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmClient")
            .field("mode", &self.mode)
            .field("project", &self.project)
            .field("records", &self.records.len())
            .finish()
    }
}

/// The time of a record when the caller gives no clock: now, in UTC, to the second.
pub(crate) fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // The civil date of a day count (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// The text of a file of records. A crash can cut its last line in the middle of a letter
/// of more than one byte (PR 4.7): the lines before it still read, as with any cut line.
pub(crate) fn read_text(path: &Path) -> Result<Option<String>, LlmError> {
    let fail =
        |kind: io::ErrorKind| Err(LlmError::unavailable(format!("{}: {kind}", path.display())));
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return fail(e.kind()),
    };
    match String::from_utf8(bytes) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.as_bytes()[e.utf8_error().valid_up_to()..].contains(&b'\n') => {
            fail(io::ErrorKind::InvalidData)
        }
        Err(e) => Ok(Some(String::from_utf8_lossy(e.as_bytes()).into_owned())),
    }
}

/// The answers the project `root` has, with what a killed program left beside them.
fn own_records(root: &Path) -> Result<Vec<Record>, LlmError> {
    take_in(root);
    match read_text(&root.join(LLM_JSONL))? {
        Some(t) => read_records(&t).map_err(LlmError::unavailable),
        None => Ok(Vec::new()),
    }
}

/// `text` with every copy of `secret` replaced: no reason may carry a key.
fn scrub(text: &str, secret: Option<&str>) -> String {
    match secret {
        Some(k) if !k.is_empty() => text.replace(k, "<key>"),
        _ => text.to_string(),
    }
}

fn snippet(text: &str) -> String {
    let mut s: String = text.chars().take(SNIPPET).collect();
    if s.len() < text.len() {
        s.push('…');
    }
    s
}

/// Keys of a schema that `anthropic` does not take and the client leaves out silently.
const DROP: [&str; 2] = ["$schema", "default"];
/// Bounds that `anthropic` does not take: left out, and named in the description in this
/// order so that the model still knows them (`minItems` only above 1). The answer is
/// checked against them all the same.
const BOUNDS: [&str; 10] = [
    "minimum",
    "exclusiveMinimum",
    "maximum",
    "exclusiveMaximum",
    "multipleOf",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "pattern",
];

/// Whether `key` with `value` is a bound `anthropic` does not take.
fn is_bound(key: &str, value: &Value) -> bool {
    BOUNDS.contains(&key) && (key != "minItems" || value.as_u64().is_some_and(|n| n > 1))
}
/// The string formats `anthropic` knows.
const FORMATS: [&str; 10] = [
    "date-time",
    "time",
    "date",
    "duration",
    "email",
    "hostname",
    "uri",
    "ipv4",
    "ipv6",
    "uuid",
];

/// `v` without `null` among its types: an optional property is left out, not null.
fn without_null(v: Value) -> Value {
    let Value::Object(mut map) = v else {
        return v;
    };
    let null = json!({"type": "null"});
    if let Some(Value::Array(types)) = map.get("type") {
        let rest: Vec<Value> = types.iter().filter(|t| *t != "null").cloned().collect();
        let one = match rest.as_slice() {
            [t] => t.clone(),
            _ => Value::Array(rest),
        };
        map.insert("type".into(), one);
    }
    if let Some(Value::Array(branches)) = map.get("anyOf") {
        let rest: Vec<Value> = branches.iter().filter(|b| **b != null).cloned().collect();
        map.remove("anyOf");
        match rest.as_slice() {
            [Value::Object(one)] => {
                for (k, x) in one {
                    map.entry(k.clone()).or_insert_with(|| x.clone());
                }
            }
            _ => {
                map.insert("anyOf".into(), Value::Array(rest));
            }
        }
    }
    Value::Object(map)
}

/// The schema as `anthropic` takes it for a forced answer: no numeric or length bounds,
/// no `pattern` (they go into the description), string formats only of its list,
/// `oneOf` as `anyOf`, every object with properties closed, a property with a default
/// required (an empty list is said, not left out), an optional property without `null`.
/// The answer is still checked against the full schema.
fn reduced_schema(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut out = Map::new();
            let bounds: Vec<String> = BOUNDS
                .iter()
                .filter_map(|k| {
                    map.get(*k)
                        .filter(|v| is_bound(k, v))
                        .map(|v| format!("{k} {v}"))
                })
                .collect();
            for (k, child) in map {
                let k = k.as_str();
                if DROP.contains(&k) || k == "properties" || k == "required" || is_bound(k, child) {
                    continue;
                }
                if k == "format" && !child.as_str().is_some_and(|f| FORMATS.contains(&f)) {
                    continue;
                }
                let key = if k == "oneOf" { "anyOf" } else { k };
                out.insert(key.to_string(), reduced_schema(child));
            }
            if let Some(Value::Object(props)) = map.get("properties") {
                let mut required: Vec<String> = map
                    .get("required")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                for (name, p) in props {
                    if p.get("default").is_some() && !required.contains(name) {
                        required.push(name.clone());
                    }
                }
                let mut reduced = Map::new();
                for (name, p) in props {
                    let r = reduced_schema(p);
                    let r = if required.contains(name) {
                        r
                    } else {
                        without_null(r)
                    };
                    reduced.insert(name.clone(), r);
                }
                out.insert("properties".into(), Value::Object(reduced));
                if !required.is_empty() {
                    out.insert("required".into(), json!(required));
                }
                out.insert("additionalProperties".into(), Value::Bool(false));
            }
            if !bounds.is_empty() {
                let note = format!("[{}]", bounds.join(", "));
                let text = match out.get("description").and_then(Value::as_str) {
                    Some(d) => format!("{d} {note}"),
                    None => note,
                };
                out.insert("description".into(), Value::String(text));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(reduced_schema).collect()),
        other => other.clone(),
    }
}

/// How hard a schema is to compile: optional properties, nodes with a union type and
/// objects without properties (free-form, which a forced schema cannot close).
#[derive(Debug, Default, PartialEq, Eq)]
struct Complexity {
    optional: usize,
    unions: usize,
    free: usize,
}

fn complexity(v: &Value, c: &mut Complexity) {
    match v {
        Value::Object(map) => {
            if let Some(Value::Object(props)) = map.get("properties") {
                let required: Vec<&str> = map
                    .get("required")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                c.optional += props
                    .keys()
                    .filter(|k| !required.contains(&k.as_str()))
                    .count();
            } else if map.get("type").and_then(Value::as_str) == Some("object") {
                c.free += 1;
            }
            let union = map
                .get("anyOf")
                .and_then(Value::as_array)
                .is_some_and(|a| a.len() > 1)
                || map
                    .get("type")
                    .and_then(Value::as_array)
                    .is_some_and(|a| a.len() > 1);
            if union {
                c.unions += 1;
            }
            map.values().for_each(|x| complexity(x, c));
        }
        Value::Array(items) => items.iter().for_each(|x| complexity(x, c)),
        _ => {}
    }
}

/// The schema a request of `format` forces, or `None` when it goes without one (PR 3.11):
/// `openai-compatible` takes the full schema; `anthropic` the reduced one, and only while
/// the reduced one is within what its API compiles (at most [`OPTIONAL_MAX`] optional
/// properties and [`UNIONS_MAX`] union types, every object closed). Without a forced
/// schema the template describes the answer; it is checked against the full schema either
/// way.
pub fn forced_schema(format: Format, schema: &Value) -> Option<Value> {
    match format {
        Format::OpenAiCompatible => Some(schema.clone()),
        Format::Messages => {
            let r = reduced_schema(schema);
            let mut c = Complexity::default();
            complexity(&r, &mut c);
            (c.free == 0 && c.optional <= OPTIONAL_MAX && c.unions <= UNIONS_MAX).then_some(r)
        }
    }
}

fn role(r: Role) -> &'static str {
    match r {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

/// `bytes` in base64 (RFC 4648, with padding), as a picture goes in a request.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A message as `format` takes it: its text alone, or with its pictures (the pictures
/// first for `anthropic`, as its documentation advises; `image_url` with a data URL for
/// `openai-compatible`).
fn message_json(format: Format, m: &Message) -> Value {
    if m.images.is_empty() {
        return json!({"role": role(m.role), "content": m.content});
    }
    let mut parts: Vec<Value> = Vec::new();
    match format {
        Format::Messages => {
            for i in &m.images {
                parts.push(json!({"type": "image", "source": {
                    "type": "base64", "media_type": i.media_type, "data": base64(&i.bytes)}}));
            }
            parts.push(json!({"type": "text", "text": m.content}));
        }
        Format::OpenAiCompatible => {
            parts.push(json!({"type": "text", "text": m.content}));
            for i in &m.images {
                parts.push(json!({"type": "image_url", "image_url": {
                    "url": format!("data:{};base64,{}", i.media_type, base64(&i.bytes))}}));
            }
        }
    }
    json!({"role": role(m.role), "content": parts})
}

/// The URL, headers and body of `req` for the profile `to` sends it to.
fn wire(to: &Routed, key: Option<&str>, req: &Request) -> (String, Vec<(String, String)>, String) {
    let profile = to.profile;
    let base = profile.url.trim_end_matches('/');
    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    let messages: Vec<Value> = req
        .messages
        .iter()
        .map(|m| message_json(profile.format, m))
        .collect();
    let mut body = Map::new();
    body.insert("model".into(), json!(profile.model));
    body.insert(
        profile.tokens_field().as_str().into(),
        json!(to.tokens(req.max_tokens)),
    );
    if let Some(t) = to.temperature(req.temperature) {
        body.insert("temperature".into(), json!(t));
    }
    let forced = req
        .schema
        .as_ref()
        .filter(|_| profile.constrained)
        .and_then(|s| forced_schema(profile.format, s));
    let url = match profile.format {
        Format::Messages => {
            if let Some(k) = key {
                headers.push(("x-api-key".into(), k.to_string()));
            }
            headers.push(("anthropic-version".into(), profile.anthropic_version()));
            if !req.system.is_empty() {
                body.insert("system".into(), json!(req.system));
            }
            body.insert("messages".into(), Value::Array(messages));
            if let Some(schema) = forced {
                body.insert(
                    "output_config".into(),
                    json!({"format": {"type": "json_schema", "schema": schema}}),
                );
            }
            format!("{base}/v1/messages")
        }
        Format::OpenAiCompatible => {
            if let Some(k) = key {
                headers.push(("authorization".into(), format!("Bearer {k}")));
            }
            let mut all = Vec::new();
            if !req.system.is_empty() {
                all.push(json!({"role": "system", "content": req.system}));
            }
            all.extend(messages);
            body.insert("messages".into(), Value::Array(all));
            if let Some(schema) = forced {
                body.insert(
                    "response_format".into(),
                    json!({"type": "json_schema", "json_schema": {"name": "answer", "schema": schema}}),
                );
            }
            format!("{base}/chat/completions")
        }
    };
    // What the profile adds: a field the program set stays the program's.
    for (k, v) in profile.extra_body.iter().flatten() {
        body.entry(k.clone()).or_insert_with(|| v.clone());
    }
    (url, headers, Value::Object(body).to_string())
}

/// The text, the usage and why the model stopped short, if it did, of an answer of
/// `format`: `stop_reason` of `anthropic` (`max_tokens` and `model_context_window_exceeded`
/// are [`STOP_LENGTH`], `refusal` is [`STOP_REFUSAL`]); `finish_reason` and `refusal` of
/// `openai-compatible` (`length`; `content_filter` or a refusal). An answer without them
/// finished.
///
/// The usage is everything the answer cost (PR 4.7): `anthropic` counts what it wrote to
/// its cache of prompts and read from it beside `input_tokens`; some servers of
/// `openai-compatible` leave the thinking out of `completion_tokens` and have it only in
/// `total_tokens`.
fn read_answer(format: Format, body: &str) -> Result<(String, Usage, Option<String>), String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| "the answer of the profile is not JSON".to_string())?;
    let n = |x: &Value| x.as_u64().unwrap_or(0);
    match format {
        Format::Messages => {
            let blocks = v["content"].as_array().ok_or("the answer has no content")?;
            let text: String = blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect();
            let u = &v["usage"];
            let usage = Usage {
                input_tokens: n(&u["input_tokens"])
                    .saturating_add(n(&u["cache_creation_input_tokens"]))
                    .saturating_add(n(&u["cache_read_input_tokens"])),
                output_tokens: n(&u["output_tokens"]),
            };
            let stop = match v["stop_reason"].as_str() {
                Some("max_tokens" | "model_context_window_exceeded") => Some(STOP_LENGTH),
                Some("refusal") => Some(STOP_REFUSAL),
                _ => None,
            };
            Ok((text, usage, stop.map(str::to_string)))
        }
        Format::OpenAiCompatible => {
            let choice = &v["choices"][0];
            let refusal = choice["message"]["refusal"]
                .as_str()
                .filter(|r| !r.trim().is_empty());
            let stop = match (refusal, choice["finish_reason"].as_str()) {
                (Some(_), _) | (_, Some("content_filter")) => Some(STOP_REFUSAL),
                (_, Some("length")) => Some(STOP_LENGTH),
                _ => None,
            };
            let content = &choice["message"]["content"];
            let words = content.as_str().map(str::to_string);
            let text = match (words.or_else(|| of_pieces(content)), refusal) {
                (Some(t), _) => t,
                (None, Some(r)) => r.to_string(),
                (None, None) if stop.is_some() => String::new(),
                (None, None) => return Err("the answer has no choices[0].message.content".into()),
            };
            let u = &v["usage"];
            let input_tokens = n(&u["prompt_tokens"]);
            let usage = Usage {
                input_tokens,
                output_tokens: n(&u["completion_tokens"])
                    .max(n(&u["total_tokens"]).saturating_sub(input_tokens)),
            };
            Ok((text, usage, stop.map(str::to_string)))
        }
    }
}

impl Errand {
    /// What is told of it while it runs.
    fn asking(&self, req: &Request) -> Asking {
        Asking {
            key: self.key.clone(),
            task: req.task,
            profile: self.name.clone(),
            model: self.profile.model.clone(),
        }
    }

    /// One exchange with the profile: 200, or the fault after the attempts the profile
    /// allows (PR 3.11), which is no answer (`NoAnswer`, PR 3.12). A status the profile may
    /// answer otherwise next time (429, 408, 409, 5xx, or as `x-should-retry` says) and a
    /// broken connection go again after a pause: what `retry-after` asks (up to
    /// [`RETRY_AFTER_MAX`]), else 1, 2, 4, 8 s. A timeout does not go again: the profile had
    /// its time.
    fn run(
        &self,
        transport: &dyn Transport,
        pause: &(dyn Fn(Duration) + Send + Sync),
    ) -> Result<Reply, LlmError> {
        let (profile, secret) = (&self.profile, self.secret.as_deref());
        let attempts = profile.retries() + 1;
        let tries = |n: u32| {
            if n > 1 {
                format!(" (attempt {n} of {attempts})")
            } else {
                String::new()
            }
        };
        let mut n = 0;
        loop {
            n += 1;
            let last = n >= attempts;
            let started = Instant::now();
            match transport.post(&self.url, &self.headers, &self.body, profile.timeout_s()) {
                Ok(r) if r.status == 200 => return Ok(r),
                Ok(r) => {
                    let why = scrub(
                        &format!(
                            "the profile answered {}{}: {}",
                            r.status,
                            tries(n),
                            snippet(&r.body)
                        ),
                        secret,
                    );
                    if last || !retryable(&r) {
                        return Err(LlmError::no_answer(why));
                    }
                    let wait = match retry_after(&r) {
                        Some(w) if w > RETRY_AFTER_MAX => {
                            return Err(LlmError::no_answer(format!(
                                "{why}; it asks to wait {} s",
                                w.as_secs()
                            )))
                        }
                        Some(w) => w,
                        None => backoff(n),
                    };
                    pause(wait);
                }
                Err(f) if f.timeout => {
                    // The words of the transport ("timeout: global") do not say which
                    // time ran out. A timeout well before the profile's is another one
                    // (of the network): it says so, with how long it waited (PR 3.12).
                    let waited = started.elapsed().as_secs();
                    let why = if waited + 1 >= profile.timeout_s() {
                        format!(
                            "no answer in {} s (timeout_s of the profile){}",
                            profile.timeout_s(),
                            tries(n)
                        )
                    } else {
                        scrub(
                            &format!(
                                "no answer: the exchange stopped after {waited} s, before the \
                                 timeout_s of the profile ({} s): {}{}",
                                profile.timeout_s(),
                                f.message,
                                tries(n)
                            ),
                            secret,
                        )
                    };
                    return Err(LlmError::no_answer(why));
                }
                Err(f) => {
                    let why = scrub(&format!("{}{}", f.message, tries(n)), secret);
                    if last {
                        return Err(LlmError::no_answer(why));
                    }
                    pause(backoff(n));
                }
            }
        }
    }
}

/// Whether a request that got `reply` goes again: as `x-should-retry` says, else on 408,
/// 409, 429 and every 5xx (529 included).
fn retryable(reply: &Reply) -> bool {
    match reply.header("x-should-retry") {
        Some("true") => true,
        Some("false") => false,
        _ => matches!(reply.status, 408 | 409 | 429 | 500..=599),
    }
}

/// The pause the profile asks for: `retry-after-ms`, else `retry-after` in seconds.
fn retry_after(reply: &Reply) -> Option<Duration> {
    let secs = |s: &str| {
        s.trim()
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0)
    };
    if let Some(ms) = reply.header("retry-after-ms").and_then(secs) {
        return Some(Duration::from_secs_f64(ms / 1000.0));
    }
    reply
        .header("retry-after")
        .and_then(secs)
        .map(Duration::from_secs_f64)
}

/// The pause before attempt `n + 1` when the profile names none: 1 s, 2 s, 4 s, then 8 s.
fn backoff(n: u32) -> Duration {
    PAUSE_FIRST
        .saturating_mul(1 << n.saturating_sub(1).min(8))
        .min(PAUSE_MAX)
}

/// The error of an answer that stopped short at the token limit `limit`.
fn stopped(record: &Record, limit: u32) -> Result<(), LlmError> {
    match record.stop.as_deref() {
        Some(STOP_LENGTH) if is_wordless(&record.response.text) => {
            Err(LlmError::NoRoom { max_tokens: limit })
        }
        Some(STOP_LENGTH) => Err(LlmError::Truncated {
            max_tokens: limit,
            output_tokens: record.usage.output_tokens,
        }),
        Some(STOP_REFUSAL) => Err(LlmError::Refused {
            message: snippet(&record.response.text),
        }),
        _ => Ok(()),
    }
}

/// The byte after the last newline before `end` (0 when there is none).
fn line_start(f: &mut File, end: u64) -> io::Result<u64> {
    const CHUNK: u64 = 64 * 1024;
    let mut to = end;
    while to > 0 {
        let from = to.saturating_sub(CHUNK);
        let mut buf = vec![0u8; (to - from) as usize];
        f.seek(SeekFrom::Start(from))?;
        f.read_exact(&mut buf)?;
        if let Some(i) = buf.iter().rposition(|&b| b == b'\n') {
            return Ok(from + i as u64 + 1);
        }
        to = from;
    }
    Ok(0)
}

/// Mends the end of `llm.jsonl` (held under its lock) before a line is appended: a last
/// line without its newline is what a crash during an append leaves. A whole record gets
/// its newline; anything else is moved into `llm.jsonl.torn` and cut off.
fn mend_tail(f: &mut File, dir: &Path) -> io::Result<()> {
    let len = f.seek(SeekFrom::End(0))?;
    if len == 0 {
        return Ok(());
    }
    let mut last = [0u8; 1];
    f.seek(SeekFrom::Start(len - 1))?;
    f.read_exact(&mut last)?;
    if last[0] == b'\n' {
        return Ok(());
    }
    let start = line_start(f, len)?;
    let mut tail = vec![0u8; (len - start) as usize];
    f.seek(SeekFrom::Start(start))?;
    f.read_exact(&mut tail)?;
    if serde_json::from_slice::<Record>(&tail).is_ok() {
        f.write_all(b"\n")?;
    } else {
        let mut t = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(LLM_TORN))?;
        t.write_all(&tail)?;
        t.write_all(b"\n")?;
        t.sync_data()?;
        f.set_len(start)?;
    }
    f.sync_all()
}

/// Writes answers asked ahead of an operation that did not take them into `llm.jsonl` of the
/// project `root` (PR 4.7), without a journal line: they were paid for, so the limit of the
/// project counts them, and the same request asked again is served from there. Whether all
/// of them are there now: nothing else fails with an answer that cannot be written.
pub fn keep_records(root: &Path, records: &[Record]) -> bool {
    records.iter().all(|r| append_record(root, r).is_ok())
}

/// Appends `record` as a line of `llm.jsonl` of the project `root`, under the lock of the
/// file (several clients of a project may write at once); a torn last line is mended first.
fn append_record(root: &Path, record: &Record) -> Result<(), LlmError> {
    let line = serde_json::to_string(record).expect("a record serialises");
    let fail = |e: io::Error| LlmError::unavailable(format!("{LLM_JSONL}: {}", e.kind()));
    let mut f = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(root.join(LLM_JSONL))
        .map_err(fail)?;
    f.lock().map_err(fail)?;
    mend_tail(&mut f, root).map_err(fail)?;
    f.write_all(format!("{line}\n").as_bytes())
        .and_then(|()| f.sync_data())
        .map_err(fail)
}

impl LlmClient {
    /// A client in `mode` for the project `root`: `live` reads `inputs/local/llm.json` (and
    /// the project's `llm.jsonl` as its cache, with what a killed program left beside it,
    /// [`crate::LLM_AHEAD`]), `replay:FILE` reads the file.
    pub fn new(mode: Mode, root: &Path) -> Result<LlmClient, LlmError> {
        let (config, records) = match &mode {
            Mode::Off => (None, Vec::new()),
            Mode::Replay(file) => {
                let text = read_text(file)?.ok_or_else(|| {
                    LlmError::unavailable(format!(
                        "the replay file {} is not there",
                        file.display()
                    ))
                })?;
                (None, read_records(&text).map_err(LlmError::unavailable)?)
            }
            Mode::Live => {
                let config = Config::load(root)?.ok_or_else(|| {
                    LlmError::unavailable(format!("{} is not there", crate::config::LLM_FILE))
                })?;
                (Some(config), own_records(root)?)
            }
        };
        let transport = Arc::new(UreqTransport);
        Ok(LlmClient::with(mode, root, config, records, transport))
    }

    /// A `live` client for the project `root` whose answers come from the model `lent` for the
    /// time of a call (PR 6.9): the project needs no settings of a model, and none are read.
    pub fn lent(lent: Lent, root: &Path) -> Result<LlmClient, LlmError> {
        let (config, records) = (lent.config(), own_records(root)?);
        let by = Arc::clone(&lent.by);
        let mut c = LlmClient::with(Mode::Live, root, Some(config), records, by);
        c.lent = Some(lent);
        Ok(c)
    }

    fn with(
        mode: Mode,
        root: &Path,
        config: Option<Config>,
        records: Vec<Record>,
        transport: Arc<dyn Transport>,
    ) -> LlmClient {
        LlmClient {
            mode,
            project: root.to_path_buf(),
            config,
            records,
            served: BTreeMap::new(),
            keys: Vec::new(),
            keep: true,
            transport,
            lent: None,
            clock: Box::new(utc_now),
            pause: Arc::new(thread::sleep),
            line: None,
            prefetched: Vec::new(),
            fresh: Vec::new(),
            offline: None,
            watch: None,
            ahead: false,
            held: None,
        }
    }

    /// The same client that tells `watch` of its requests while they run (PR 4.7).
    pub fn watched(mut self, watch: Option<Arc<dyn Watch>>) -> LlmClient {
        self.watch = watch;
        self
    }

    /// The same client that writes nothing into the project (a dry run): neither the
    /// answers of the profile nor those of a replay file are kept. A live client still
    /// writes its answers, which is why a dry run never reaches a live model.
    pub fn keeping(mut self, keep: bool) -> LlmClient {
        self.keep = keep;
        self
    }

    /// The same client asking ahead of an operation (PR 4.7): it writes no answer into
    /// `llm.jsonl`, and holds each on the disk until the operation is over
    /// ([`LlmClient::take_held`]). Who listens hears only of what it asks the profile: the
    /// operation asks for the rest itself.
    pub fn asking_ahead(mut self) -> LlmClient {
        self.ahead = true;
        self.held = Held::start(&self.project);
        self.keeping(false)
    }

    /// What holds the answers of [`LlmClient::asking_ahead`]: dropped when the operation is
    /// over.
    pub fn take_held(&mut self) -> Option<Held> {
        self.held.take()
    }

    /// The same client with another transport (the tests' stand-in).
    pub fn with_transport(mut self, transport: Box<dyn Transport>) -> LlmClient {
        self.transport = transport.into();
        self
    }

    /// The same client with the caller's clock for the `ts` of records.
    pub fn with_clock(mut self, clock: impl Fn() -> String + Send + Sync + 'static) -> LlmClient {
        self.clock = Box::new(clock);
        self
    }

    /// The same client with the caller's way to wait before a request goes again (the
    /// tests note the pauses instead of sleeping).
    pub fn with_pause(mut self, pause: impl Fn(Duration) + Send + Sync + 'static) -> LlmClient {
        self.pause = Arc::new(pause);
        self
    }

    /// The answers from now on are asked for the journal line `seq`: their records say
    /// so, and a replay serves the records of that line first.
    pub fn at_line(&mut self, seq: u64) {
        self.line = Some(seq);
    }

    /// Answers asked ahead, before the operation took its project: a request with one of
    /// their keys (and of the same profile) takes it first, and only then is it written.
    pub fn with_prefetched(mut self, records: Vec<Record>) -> LlmClient {
        self.prefetched = records;
        self
    }

    /// The same client that sends no request: one that no record answers gets
    /// `llm-unavailable` with `why` (the fetch ahead could not reach the profile, so the
    /// operation does not try again while it holds the project).
    pub fn offline(mut self, why: impl Into<String>) -> LlmClient {
        self.offline = Some(why.into());
        self
    }

    /// The answers this client got from the profile, in order.
    pub fn fresh(&self) -> &[Record] {
        &self.fresh
    }

    /// The answers asked ahead that no request of the operation took, to be kept with
    /// [`keep_records`].
    pub fn take_unserved(&mut self) -> Vec<Record> {
        std::mem::take(&mut self.prefetched)
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    /// The keys of every request this client answered, in order.
    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    /// The next record of `key` that `take` accepts, in call order: the n-th call of the
    /// `reader` (a profile with its model; none in a replay) gets the n-th record. `repeat`
    /// serves the last one again when they run out. In a replay the records of the line of
    /// this client come first.
    fn serve(
        &mut self,
        key: &str,
        reader: &str,
        repeat: bool,
        take: &dyn Fn(&Record) -> bool,
    ) -> Option<Record> {
        let line = match self.mode {
            Mode::Replay(_) => self.line.filter(|l| {
                self.records
                    .iter()
                    .any(|r| r.key == key && r.seq == Some(*l))
            }),
            _ => None,
        };
        let hits: Vec<&Record> = self
            .records
            .iter()
            .filter(|r| r.key == key)
            .filter(|r| line.is_none_or(|l| r.seq == Some(l)))
            .filter(|r| take(r))
            .collect();
        let n = self
            .served
            .get(&format!("{key}/{reader}"))
            .copied()
            .unwrap_or(0);
        match hits.get(n) {
            Some(r) => Some((*r).clone()),
            None if repeat => hits.last().map(|r| (*r).clone()),
            None => None,
        }
    }

    /// Notes one more answer of `key` to the `reader`.
    fn count(&mut self, key: &str, reader: &str) {
        *self.served.entry(format!("{key}/{reader}")).or_insert(0) += 1;
    }

    /// The answers to `wanted` as records, in their order: from the replay file, the cache or
    /// the profiles. Once `going` says to stop, and once answers fail to come one after another
    /// ([`FAILED_IN_ROW`]; the very first is enough when no other is under way), no request is
    /// sent any more: those left have what is on record, or nothing for the same reason.
    fn answers(&mut self, wanted: &[Wanted], going: &Going) -> Vec<Result<Record, LlmError>> {
        let mut out: Vec<Option<Result<Record, LlmError>>> = wanted.iter().map(|_| None).collect();
        let mut why: Option<String> = None;
        let (mut well, mut failed) = (false, 0);
        thread::scope(|threads| {
            let (tx, rx) = mpsc::channel();
            let (mut next, mut away) = (0, 0);
            loop {
                // When the first to come is a failure, those under way tell whether it is so with
                // all.
                let wait = failed > 0 && !well && away > 0 && why.is_none();
                while next < wanted.len() && away < going.at_once.max(1) && !wait {
                    if (going.stop)() {
                        why.get_or_insert_with(|| "stopped".to_string());
                    }
                    let (i, w, began) = (next, &wanted[next], Instant::now());
                    next += 1;
                    let (from, r) = match self.look(w) {
                        Ok(Look::There(record, from)) => (from, Ok(*record)),
                        Err((from, e)) => (from, Err(e)),
                        Ok(Look::Ask(_)) if why.is_some() => {
                            (going.done)();
                            continue;
                        }
                        Ok(Look::Ask(errand)) => {
                            if let Some(watch) = &self.watch {
                                watch.asking(&errand.asking(w.req));
                            }
                            let transport = Arc::clone(&self.transport);
                            let pause = Arc::clone(&self.pause);
                            let tx = tx.clone();
                            let go = move || {
                                // Whatever goes wrong there, the others do not wait for it.
                                let run = || errand.run(&*transport, &*pause);
                                let reply = catch_unwind(AssertUnwindSafe(run));
                                let reply = reply.unwrap_or_else(|_| {
                                    Err(LlmError::no_answer("the request broke off"))
                                });
                                let _ = tx.send((i, errand, reply, began.elapsed()));
                            };
                            // One at a time needs no thread of its own.
                            if going.at_once > 1 {
                                threads.spawn(go);
                            } else {
                                go();
                            }
                            away += 1;
                            continue;
                        }
                    };
                    self.tell(w.req, from, &r, began.elapsed());
                    out[i] = Some(r);
                    (going.done)();
                }
                if away == 0 {
                    break;
                }
                let (i, errand, reply, took) = rx.recv().expect("its sender is held here");
                away -= 1;
                let r = reply.and_then(|reply| self.take(&wanted[i], &errand, &reply));
                self.tell(wanted[i].req, Source::Profile, &r, took);
                match &r {
                    Err(LlmError::NoAnswer { reason }) => {
                        failed += 1;
                        if failed >= FAILED_IN_ROW || (!well && away == 0) {
                            why.get_or_insert_with(|| reason.clone());
                        }
                    }
                    // An answer that broke off is one of a model that is there.
                    Ok(_)
                    | Err(
                        LlmError::Truncated { .. }
                        | LlmError::NoRoom { .. }
                        | LlmError::Refused { .. },
                    ) => (well, failed) = (true, 0),
                    Err(_) => {}
                }
                out[i] = Some(r);
                (going.done)();
            }
        });
        let why = why.unwrap_or_default();
        let out: Vec<_> = out
            .into_iter()
            .map(|r| r.unwrap_or_else(|| Err(LlmError::unsent(why.clone()))))
            .collect();
        let answered = out.iter().flatten().map(|r| r.key.clone());
        self.keys.extend(answered);
        out
    }

    /// Tells the listener how the request `req` ended.
    fn tell(&self, req: &Request, from: Source, out: &Result<Record, LlmError>, took: Duration) {
        let Some(w) = &self.watch else { return };
        if self.ahead && from != Source::Profile {
            return;
        }
        let to = || {
            let to = self.config.as_ref()?.for_task(req.task).ok()?;
            Some((to.name.to_string(), to.profile.model.clone()))
        };
        let (profile, model) = match out {
            Ok(r) => (r.profile.clone(), r.model.clone()),
            Err(_) => to().unwrap_or_default(),
        };
        let paid = out.as_ref().ok().filter(|_| from == Source::Profile);
        w.asked(&Asked {
            key: req.key(),
            task: req.task,
            profile,
            model,
            from,
            tokens: paid.map(Record::tokens).unwrap_or_default(),
            took,
            result: outcome(out),
        });
    }

    /// The tokens the project has spent, with the answers of this client that are not on
    /// the disk.
    fn spent(&self) -> u64 {
        let paid = paid(&self.project);
        let mine = self.prefetched.iter().chain(&self.fresh);
        paid.iter()
            .chain(mine.filter(|r| !paid.iter().any(|p| p.same_answer(r))))
            .fold(0, |sum, r| sum.saturating_add(r.tokens().total()))
    }

    /// What there is for `w` before its profile is asked; when there can be nothing, why, and
    /// where that comes from.
    fn look(&mut self, w: &Wanted) -> Result<Look, (Source, LlmError)> {
        let (req, take) = (w.req, w.take);
        let nobody = |e| (Source::Nobody, e);
        let there = |r, from| Ok(Look::There(Box::new(r), from));
        let key = req.key();
        match self.mode.clone() {
            Mode::Off => Err(nobody(LlmError::Off)),
            Mode::Replay(file) => {
                // A line without answers of its own was served from the record, and that
                // serves only an answer that finished and passes its checks (PR 4.7).
                let own = |l| {
                    self.records
                        .iter()
                        .any(|r| r.key == key && r.seq == Some(l))
                };
                let usable = |r: &Record| r.stop.is_none() && take(r);
                let served = if self.line.is_none_or(own) {
                    None
                } else {
                    self.serve(&key, "", true, &usable)
                };
                let record = served
                    .or_else(|| self.serve(&key, "", true, &|_| true))
                    .ok_or_else(|| {
                        nobody(LlmError::ReplayMiss {
                            nearest: nearest(req, &self.records),
                            key: key.clone(),
                        })
                    })?;
                self.count(&key, "");
                // A project made from recorded answers keeps them, so that its journal
                // repeats from the project alone (after a crash, `ops.replay`).
                if self.keeps(&file) {
                    let mut kept = record.clone();
                    kept.seq = self.line;
                    kept.replayed = true;
                    append_record(&self.project, &kept).map_err(|e| (Source::Record, e))?;
                }
                there(record, Source::Record)
            }
            Mode::Live => {
                // The file as it is now (PR 4.7): a limit raised or a row changed while a
                // dialogue is open holds from this request on.
                let config = match &self.lent {
                    Some(lent) => lent.config(),
                    None => Config::load(&self.project)
                        .and_then(|c| {
                            c.ok_or_else(|| {
                                LlmError::unavailable(format!(
                                    "{} is not there",
                                    crate::config::LLM_FILE
                                ))
                            })
                        })
                        .map_err(nobody)?,
                };
                self.config = Some(config.clone());
                let to = config.for_task(req.task).map_err(nobody)?;
                let (name, profile) = (to.name, to.profile);
                let model = profile.model.clone();
                // The same model asked another way is another reader (PR 4.7): two profiles
                // of one model, with its thinking and without, do not answer for each other.
                let reader = format!("{name}/{model}");
                let same = |r: &Record| r.model == model && r.profile == name;
                // An answer asked ahead, outside the lock of the project.
                if let Some(i) = self.prefetched.iter().position(|r| r.key == key && same(r)) {
                    let record = self.prefetched.remove(i);
                    self.count(&key, &reader);
                    let record = self.append(record).map_err(|e| (Source::Ahead, e))?;
                    return there(record, Source::Ahead);
                }
                // The cache: a request at temperature 0 wants one reading of the same
                // words, so an answer of the same model that finished and passes its checks
                // serves again (PR 3.11: a wrong answer is asked again), whether the
                // temperature went with it or the server sampled as the model asks.
                if req.temperature == 0.0 {
                    let usable = |r: &Record| same(r) && r.stop.is_none() && take(r);
                    if let Some(hit) = self.serve(&key, &reader, false, &usable) {
                        self.count(&key, &reader);
                        return there(hit, Source::Record);
                    }
                }
                // The limit of the project (PR 4.7): what is on record is served above, but
                // nothing more goes to the network, and the key is not even read.
                if let Some(limit) = config.budget.tokens_per_project {
                    let spent = self.spent();
                    if spent >= limit {
                        return Err(nobody(LlmError::BudgetExhausted { spent, limit }));
                    }
                }
                let secret = profile.key(&self.project).map_err(nobody)?;
                check_address(&profile.url, profile.private_http)
                    .map_err(|why| nobody(LlmError::unavailable(why)))?;
                // The settings are right; the exchange asked ahead got no answer, and it is
                // not asked again under the lock.
                if let Some(why) = &self.offline {
                    return Err((Source::Ahead, LlmError::no_answer(why.clone())));
                }
                let mut drawn = req.clone();
                let images = drawn.messages.iter_mut().flat_map(|m| &mut m.images);
                for i in images.filter(|i| i.bytes.is_empty()) {
                    i.bytes =
                        (w.draw)(&i.id).map_err(|reason| nobody(LlmError::NoPicture { reason }))?;
                }
                let (url, headers, body) = wire(&to, secret.as_deref(), &drawn);
                Ok(Look::Ask(Box::new(Errand {
                    key,
                    name: name.to_string(),
                    profile: profile.clone(),
                    url,
                    headers,
                    body,
                    secret,
                })))
            }
        }
    }

    /// The record of the answer `reply` to `w`, kept where the answers of this client are.
    fn take(&mut self, w: &Wanted, errand: &Errand, reply: &Reply) -> Result<Record, LlmError> {
        let (req, profile) = (w.req, &errand.profile);
        let (text, usage, stop) = read_answer(profile.format, &reply.body)
            .map_err(|e| LlmError::unavailable(scrub(&e, errand.secret.as_deref())))?;
        let record = Record {
            key: errand.key.clone(),
            task: req.task.to_string(),
            prompt_id: req.prompt_id.clone(),
            prompt_version: req.prompt_version,
            profile: errand.name.clone(),
            model: profile.model.clone(),
            request: req.to_record(),
            response: RecordResponse {
                json: w.structured.then(|| parse_tolerant(&text).ok()).flatten(),
                text,
            },
            usage,
            attempt: w.attempt,
            ts: (self.clock)(),
            stop,
            seq: None,
            replayed: false,
        };
        let reader = format!("{}/{}", errand.name, profile.model);
        self.count(&errand.key, &reader);
        let record = self.append(record)?;
        self.fresh.push(record.clone());
        Ok(record)
    }

    /// Whether answers read from `file` go into the project's `llm.jsonl`: the client
    /// keeps, the directory is a project, and `file` is not that `llm.jsonl` itself.
    fn keeps(&self, file: &Path) -> bool {
        if !self.keep || !self.project.join("project.json").is_file() {
            return false;
        }
        let own = self.project.join(LLM_JSONL);
        match (file.canonicalize(), own.canonicalize()) {
            (Ok(a), Ok(b)) => a != b,
            _ => file != own,
        }
    }

    /// Adds `record` to `llm.jsonl` of the project (and to the cache of this client),
    /// with the journal line it is asked for.
    fn append(&mut self, mut record: Record) -> Result<Record, LlmError> {
        record.seq = self.line;
        if self.keep {
            append_record(&self.project, &record)?;
        } else if let Some(held) = &mut self.held {
            held.add(&record);
        }
        self.records.push(record.clone());
        Ok(record)
    }

    /// The token limit of an answer to `req`: that of its class (PR 4.7) or of its profile
    /// (PR 3.12) when one is named, else that of the request.
    fn limit(&self, req: &Request) -> u32 {
        self.config
            .as_ref()
            .and_then(|c| c.for_task(req.task).ok())
            .map_or(req.max_tokens, |to| to.tokens(req.max_tokens))
    }

    /// The token limit of an answer of the class `task` to a request that asks for `asked`: a
    /// caller with much to ask cuts its requests by it.
    pub fn room(&self, task: TaskClass, asked: u32) -> u32 {
        let to = self.config.as_ref().and_then(|c| c.for_task(task).ok());
        to.map_or(asked, |to| to.tokens(asked))
    }

    /// Whether a request of the class `vision` has somebody to read its pictures: in a replay
    /// the records do.
    pub fn sees(&self) -> bool {
        let to = |c: &Config| c.for_task(TaskClass::Vision).is_ok();
        self.config.as_ref().is_none_or(to)
    }

    /// How many requests go to the model at a time when there are several: as many as its
    /// lender says; to a profile of the project one after another, as a server of the user may
    /// have the memory for one.
    pub fn at_once(&self) -> usize {
        self.lent.as_ref().map_or(1, |l| l.at_once.max(1))
    }

    /// A plain answer (a reply in the dialogue, a draft of the report). An answer that
    /// stopped short is [`LlmError::Truncated`] or [`LlmError::Refused`].
    pub fn complete(&mut self, req: &Request) -> Result<Record, LlmError> {
        let wanted = Wanted {
            req,
            attempt: 1,
            structured: false,
            take: &|_| true,
            draw: &no_bytes,
        };
        let r = one(self.answers(&[wanted], &Going::ALONE))?;
        stopped(&r, self.limit(req))?;
        Ok(r)
    }

    /// The answer to `req` as a `T`: the schema of the request (of `T` when it names none)
    /// goes with it, the answer is checked against it and by `check` (for example
    /// [`crate::quote_problems`]); on a fault the request goes once more with the answer
    /// and its faults, and a second fault is [`LlmError::InvalidOutput`]. An answer cut off
    /// at its token limit or declined is not repaired: it is [`LlmError::Truncated`] or
    /// [`LlmError::Refused`].
    pub fn structured<T>(
        &mut self,
        req: Request,
        check: &dyn Fn(&Value) -> Vec<Problem>,
    ) -> Result<Structured<T>, LlmError>
    where
        T: DeserializeOwned + schemars::JsonSchema,
    {
        let ask = Ask {
            req,
            draw: &no_bytes,
            mend: &|_| {},
            check,
        };
        one(self.structured_all(&[ask], &Going::ALONE))
    }

    /// The answers to `asks`, each as [`LlmClient::structured`] gives it, in their order
    /// (PR 6.9). What went wrong with one is its own: the others have their answers. Those that
    /// were not even sent, because the model was out of reach by then or `going` said to stop,
    /// are [`LlmError::Unsent`].
    pub fn structured_all<T>(
        &mut self,
        asks: &[Ask],
        going: &Going,
    ) -> Vec<Result<Structured<T>, LlmError>>
    where
        T: DeserializeOwned + schemars::JsonSchema,
    {
        let schemas: Vec<Value> = asks
            .iter()
            .map(|a| a.req.schema.clone().unwrap_or_else(schema_of::<T>))
            .collect();
        let judged = |i: usize, r: &Record| {
            judge::<T>(&schemas[i], &r.response.text, asks[i].mend, asks[i].check)
        };
        let usable: Vec<_> = (0..asks.len())
            .map(|i| move |r: &Record| judged(i, r).is_ok())
            .collect();
        let first: Vec<Request> = asks
            .iter()
            .zip(&schemas)
            .map(|(a, schema)| Request {
                schema: Some(schema.clone()),
                ..a.req.clone()
            })
            .collect();
        let wanted: Vec<Wanted> = first
            .iter()
            .zip(&usable)
            .zip(asks)
            .map(|((req, take), ask)| Wanted {
                req,
                attempt: 1,
                structured: true,
                take,
                draw: ask.draw,
            })
            .collect();
        let answers = self.answers(&wanted, going);
        drop(wanted);
        // What is wrong with an answer goes back to the model with it, once.
        let mut again: Vec<(usize, Request)> = Vec::new();
        let mut out: Vec<Result<Structured<T>, LlmError>> = Vec::new();
        for (i, answer) in answers.into_iter().enumerate() {
            let limit = self.limit(&first[i]);
            out.push(answer.and_then(|r| {
                stopped(&r, limit)?;
                let problems = match judged(i, &r) {
                    Ok((value, json)) => {
                        return Ok(Structured {
                            value,
                            json,
                            attempt: 1,
                        })
                    }
                    Err(p) => p,
                };
                again.push((i, repair(&first[i], &r, &problems)?));
                Err(LlmError::InvalidOutput {
                    problems,
                    attempts: 1,
                })
            }));
        }
        let wanted: Vec<Wanted> = again
            .iter()
            .map(|(i, req)| Wanted {
                req,
                attempt: 2,
                structured: true,
                take: &usable[*i],
                draw: asks[*i].draw,
            })
            .collect();
        let repairs = Going {
            done: &|| {},
            ..*going
        };
        let answers = self.answers(&wanted, &repairs);
        for ((i, req), answer) in again.iter().zip(answers) {
            let limit = self.limit(req);
            out[*i] = answer.and_then(|r| {
                stopped(&r, limit)?;
                match judged(*i, &r) {
                    Ok((value, json)) => Ok(Structured {
                        value,
                        json,
                        attempt: 2,
                    }),
                    Err(problems) => Err(LlmError::InvalidOutput {
                        problems,
                        attempts: 2,
                    }),
                }
            });
        }
        out
    }
}

/// The answer to the one request that was made.
fn one<T>(mut answers: Vec<Result<T, LlmError>>) -> Result<T, LlmError> {
    answers.pop().expect("as many answers as requests")
}

/// The request `req` once more, with its answer `r` and what is wrong with it.
fn repair(req: &Request, r: &Record, problems: &[Problem]) -> Result<Request, LlmError> {
    let note = Prompt::parse(REPAIR)?;
    let list: Vec<String> = problems
        .iter()
        .take(NOTE_PROBLEMS)
        .map(|p| {
            let at = if p.pointer.is_empty() {
                "/"
            } else {
                p.pointer.as_str()
            };
            format!("- {at}: {}", p.message)
        })
        .collect();
    let mut again = req.clone();
    again
        .messages
        .push(Message::assistant(r.response.text.clone()));
    again.messages.push(Message::user(
        note.render(&[("problems", &list.join("\n"))]),
    ));
    Ok(again)
}

/// The answer in `text` as a `T`, or every fault found.
fn judge<T: DeserializeOwned>(
    schema: &Value,
    text: &str,
    mend: &dyn Fn(&mut Value),
    check: &dyn Fn(&Value) -> Vec<Problem>,
) -> Result<(T, Value), Vec<Problem>> {
    let mut v = parse_tolerant(text).map_err(|p| vec![p])?;
    mend(&mut v);
    let mut problems = schema_problems(schema, &v);
    problems.extend(check(&v));
    if !problems.is_empty() {
        return Err(problems);
    }
    let value =
        serde_json::from_value(v.clone()).map_err(|e| vec![Problem::new("", e.to_string())])?;
    Ok((value, v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_the_clock() {
        assert_eq!(Mode::parse("live"), Some(Mode::Live));
        assert_eq!(
            Mode::parse("replay:b01.replay.json"),
            Some(Mode::Replay("b01.replay.json".into()))
        );
        assert_eq!(Mode::parse("replay:"), None);
        assert_eq!(Mode::parse("on"), None);
        let now = utc_now();
        assert_eq!(now.len(), 20);
        assert!(now.starts_with("20") && now.ends_with('Z'), "{now}");
    }

    #[test]
    fn pictures_go_in_base64_in_the_format_of_the_profile() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xd8, 0xff]), "/9j/");
        let m = Message::user_with(
            "page 2",
            vec![crate::Image {
                media_type: "image/jpeg".into(),
                id: "pdf:x:page:2:dpi:150".into(),
                bytes: vec![0xff, 0xd8, 0xff],
            }],
        );
        assert_eq!(
            message_json(Format::Messages, &m),
            json!({"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": "/9j/"}},
                {"type": "text", "text": "page 2"}]})
        );
        assert_eq!(
            message_json(Format::OpenAiCompatible, &m)["content"][1],
            json!({"type": "image_url", "image_url": {"url": "data:image/jpeg;base64,/9j/"}})
        );
        assert_eq!(
            message_json(Format::Messages, &Message::user("x")),
            json!({"role": "user", "content": "x"})
        );
    }

    #[test]
    fn the_forced_schema_of_anthropic_is_reduced() {
        let full = json!({"$schema": "x", "type": "object", "required": ["n"], "properties": {
            "n": {"type": "integer", "format": "uint32", "minimum": 0, "description": "Rooms."},
            "d": {"type": ["string", "null"], "format": "date"},
            "k": {"oneOf": [{"type": "string", "pattern": "^a"}, {"type": "null"}]},
            "r": {"anyOf": [{"$ref": "#/$defs/R"}, {"type": "null"}], "description": "A ref."},
            "l": {"type": "array", "minItems": 2, "default": [],
                  "items": {"type": "object", "properties": {"x": {"type": "number"}}}}
        }, "$defs": {"R": {"type": "string", "enum": ["a", "b"]}}});
        let r = reduced_schema(&full);
        assert_eq!(
            r,
            json!({"type": "object", "additionalProperties": false, "required": ["n", "l"],
                "properties": {
                "n": {"type": "integer", "description": "Rooms. [minimum 0]"},
                "d": {"type": "string", "format": "date"},
                "k": {"type": "string", "description": "[pattern \"^a\"]"},
                "r": {"$ref": "#/$defs/R", "description": "A ref."},
                "l": {"type": "array", "description": "[minItems 2]",
                      "items": {"type": "object", "additionalProperties": false,
                      "properties": {"x": {"type": "number"}}}}
            }, "$defs": {"R": {"type": "string", "enum": ["a", "b"]}}})
        );
        // Within the limits it is forced; a free object, too many optional properties or
        // unions are not (the answer is then checked without forcing).
        assert_eq!(forced_schema(Format::Messages, &full), Some(r));
        let free = json!({"type": "object", "required": ["a"], "properties": {
            "a": {"type": "object", "additionalProperties": true}}});
        assert_eq!(forced_schema(Format::Messages, &free), None);
        assert_eq!(
            forced_schema(Format::OpenAiCompatible, &free),
            Some(free.clone())
        );
        let props = |n: usize, ty: Value| -> Value {
            let p: Map<String, Value> = (0..n).map(|i| (format!("p{i}"), ty.clone())).collect();
            json!({"type": "object", "properties": p})
        };
        assert!(forced_schema(
            Format::Messages,
            &props(OPTIONAL_MAX, json!({"type": "integer"}))
        )
        .is_some());
        assert!(forced_schema(
            Format::Messages,
            &props(OPTIONAL_MAX + 1, json!({"type": "integer"}))
        )
        .is_none());
        let mut unions = props(UNIONS_MAX + 1, json!({"type": ["integer", "string"]}));
        unions["required"] = json!((0..=UNIONS_MAX)
            .map(|i| format!("p{i}"))
            .collect::<Vec<_>>());
        assert!(forced_schema(Format::Messages, &unions).is_none());
    }

    #[test]
    fn why_the_model_stopped_is_read() {
        let a = |reason: &str| {
            json!({"content": [{"type": "thinking", "thinking": "..."}, {"type": "text", "text": "{}"}],
                   "stop_reason": reason, "usage": {"input_tokens": 1, "output_tokens": 9}})
            .to_string()
        };
        assert_eq!(
            read_answer(Format::Messages, &a("end_turn")).unwrap().2,
            None
        );
        assert_eq!(
            read_answer(Format::Messages, &a("end_turn")).unwrap().0,
            "{}"
        );
        for (reason, stop) in [
            ("max_tokens", STOP_LENGTH),
            ("model_context_window_exceeded", STOP_LENGTH),
            ("refusal", STOP_REFUSAL),
        ] {
            assert_eq!(
                read_answer(Format::Messages, &a(reason))
                    .unwrap()
                    .2
                    .as_deref(),
                Some(stop)
            );
        }
        let o = |choice: Value| json!({"choices": [choice], "usage": {}}).to_string();
        let got = |choice: Value| read_answer(Format::OpenAiCompatible, &o(choice)).unwrap();
        assert_eq!(
            got(json!({"message": {"content": "{}"}, "finish_reason": "stop"})).2,
            None
        );
        assert_eq!(
            got(json!({"message": {"content": null}, "finish_reason": "length"})),
            (
                String::new(),
                Usage::default(),
                Some(STOP_LENGTH.to_string())
            )
        );
        let refused = got(
            json!({"message": {"content": null, "refusal": "I can't."}, "finish_reason": "stop"}),
        );
        assert_eq!(
            (refused.0.as_str(), refused.2.as_deref()),
            ("I can't.", Some(STOP_REFUSAL))
        );
        assert_eq!(
            got(json!({"message": {"content": ""}, "finish_reason": "content_filter"}))
                .2
                .as_deref(),
            Some(STOP_REFUSAL)
        );
        assert!(read_answer(Format::OpenAiCompatible, &o(json!({"message": {}}))).is_err());
    }

    #[test]
    fn pauses_grow_and_follow_the_profile() {
        assert_eq!(
            (1..=6).map(backoff).collect::<Vec<_>>(),
            [1, 2, 4, 8, 8, 8].map(Duration::from_secs)
        );
        let r = |status: u16, headers: &[(&str, &str)]| Reply {
            status,
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: String::new(),
        };
        for s in [408, 409, 429, 500, 502, 503, 529] {
            assert!(retryable(&r(s, &[])), "{s}");
        }
        for s in [302, 400, 401, 403, 404, 413] {
            assert!(!retryable(&r(s, &[])), "{s}");
        }
        assert!(!retryable(&r(503, &[("x-should-retry", "false")])));
        assert!(retryable(&r(400, &[("X-Should-Retry", "true")])));
        assert_eq!(
            retry_after(&r(429, &[("retry-after", "3")])),
            Some(Duration::from_secs(3))
        );
        assert_eq!(
            retry_after(&r(429, &[("retry-after", "3"), ("retry-after-ms", "1500")])),
            Some(Duration::from_millis(1500))
        );
        assert_eq!(
            retry_after(&r(429, &[("retry-after", "Wed, 21 Oct 2026 07:28:00 GMT")])),
            None
        );
    }
}
