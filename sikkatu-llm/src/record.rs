// SPDX-License-Identifier: AGPL-3.0-or-later
//! A request to the model, the record of its answer (one line of `llm.jsonl`) and the key
//! that ties them.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::Nearest;
use crate::route::TaskClass;

/// Who speaks in a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

/// A picture that goes with a message (class `vision`: a scanned page of a report).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image {
    /// `image/jpeg` or `image/png`.
    pub media_type: String,
    /// What the picture is, in words that are the same on every machine: the SHA-256 of
    /// its file, or of the PDF with the page and the resolution it is drawn at
    /// (`pdf:<sha256>:page:3:dpi:150`; a drawing may differ in its last bits from one
    /// processor to another). The key of a request and its record hold this, not the
    /// bytes, so a recorded answer serves on any machine and `llm.jsonl` stays small.
    pub id: String,
    /// The picture itself: it goes to the profile and nowhere else.
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

/// One message of a conversation with the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub role: Role,
    pub content: String,
    /// Pictures that go with the words (none for most messages; then the message is
    /// written, and keyed, as before pictures existed).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Image>,
}

impl Message {
    pub fn user(content: impl Into<String>) -> Message {
        Message {
            role: Role::User,
            content: content.into(),
            images: Vec::new(),
        }
    }

    /// A message of the user with pictures.
    pub fn user_with(content: impl Into<String>, images: Vec<Image>) -> Message {
        Message {
            role: Role::User,
            content: content.into(),
            images,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Message {
        Message {
            role: Role::Assistant,
            content: content.into(),
            images: Vec::new(),
        }
    }
}

/// What an operation asks of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The class of the task: what the table `route` sends to its profile (PR 4.7).
    pub task: TaskClass,
    /// The template the request is built from (`data/prompts/<id>.md`) and its version.
    pub prompt_id: String,
    pub prompt_version: u32,
    /// The system part and the conversation.
    pub system: String,
    pub messages: Vec<Message>,
    /// The JSON schema of the answer, when the answer is structured.
    pub schema: Option<Value>,
    pub temperature: f64,
    pub max_tokens: u32,
}

/// The request as a record keeps it: the schema by its hash.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordRequest {
    pub system: String,
    pub messages: Vec<Message>,
    pub schema_hash: Option<String>,
    pub temperature: f64,
    pub max_tokens: u32,
}

/// The answer: its text and, when it parsed, its JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordResponse {
    pub text: String,
    pub json: Option<Value>,
}

/// Tokens in and out, as the profile counted them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl Usage {
    /// Tokens in and out together: what the limit of a project counts.
    pub fn total(self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// How many bytes of words count as one token where the profile counted none.
const BYTES_PER_TOKEN: usize = 4;

/// One line of `llm.jsonl` (and of a replay file of the tests).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub key: String,
    /// The class of the task by its name ([`TaskClass::as_str`]).
    pub task: String,
    pub prompt_id: String,
    pub prompt_version: u32,
    pub profile: String,
    pub model: String,
    pub request: RecordRequest,
    pub response: RecordResponse,
    pub usage: Usage,
    /// 1 for the first answer, 2 for the answer after a repair.
    pub attempt: u8,
    pub ts: String,
    /// Why the model stopped short (PR 3.11): [`STOP_LENGTH`] when the answer ran into
    /// its token limit, [`STOP_REFUSAL`] when the model declined; absent when it finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<String>,
    /// The journal line the answer was asked for (PR 3.11): a repeat of that line takes
    /// its answers by it. Absent outside an operation (a reply of the dialogue).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    /// The answer came into the project from a replay file (PR 4.7): the project did not
    /// pay for it, so it is not in what the project has spent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replayed: bool,
}

impl Record {
    /// Whether this is the same answer as `other`, written in another place or with another
    /// line.
    pub(crate) fn same_answer(&self, other: &Record) -> bool {
        (&self.key, &self.ts, &self.response) == (&other.key, &other.ts, &other.response)
    }

    /// What the answer cost: the tokens the profile counted. A profile that counted none
    /// (a server that leaves `usage` out) is taken at a token for every four bytes of the
    /// words sent and written, so that a limit on the tokens of a project holds with it too
    /// (PR 4.7): an estimate, without its thinking and its pictures.
    pub fn tokens(&self) -> Usage {
        if self.usage.total() > 0 {
            return self.usage;
        }
        let sent: usize = self
            .request
            .messages
            .iter()
            .map(|m| m.content.len())
            .sum::<usize>()
            + self.request.system.len();
        Usage {
            input_tokens: sent.div_ceil(BYTES_PER_TOKEN) as u64,
            output_tokens: self.response.text.len().div_ceil(BYTES_PER_TOKEN) as u64,
        }
    }
}

/// The answer ran into the token limit of its request (`stop_reason` `max_tokens` or
/// `model_context_window_exceeded`, `finish_reason` `length`).
pub const STOP_LENGTH: &str = "length";
/// The model declined to answer (`stop_reason` `refusal`, `finish_reason`
/// `content_filter`, a `refusal` of the message).
pub const STOP_REFUSAL: &str = "refusal";

/// The JSON text with sorted keys and no spaces: the same value gives the same bytes.
pub fn canonical(v: &Value) -> String {
    // serde_json keeps object keys sorted (no `preserve_order` in this workspace), and
    // numbers print the shortest form that reads back to the same value.
    serde_json::to_string(v).expect("a Value always serialises")
}

/// The SHA-256 of `bytes` in lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest.iter() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

impl Request {
    /// The hash of the schema of the answer (of its canonical JSON).
    pub fn schema_hash(&self) -> Option<String> {
        self.schema
            .as_ref()
            .map(|s| sha256_hex(canonical(s).as_bytes()))
    }

    /// The request as a record keeps it.
    pub fn to_record(&self) -> RecordRequest {
        RecordRequest {
            system: self.system.clone(),
            messages: self.messages.clone(),
            schema_hash: self.schema_hash(),
            temperature: self.temperature,
            max_tokens: self.max_tokens,
        }
    }

    /// The key of the request: SHA-256 of the canonical JSON of [`RecordRequest`], which
    /// does not hold the model.
    pub fn key(&self) -> String {
        let v = serde_json::to_value(self.to_record()).expect("a request serialises");
        sha256_hex(canonical(&v).as_bytes())
    }
}

/// How `record` differs from the request: what to look at when a replay misses.
fn differences(req: &Request, record: &Record) -> Vec<String> {
    let mut out = Vec::new();
    if record.prompt_id != req.prompt_id {
        out.push(format!(
            "prompt_id {} -> {}",
            record.prompt_id, req.prompt_id
        ));
    }
    if record.prompt_version != req.prompt_version {
        out.push(format!(
            "prompt_version {} -> {}",
            record.prompt_version, req.prompt_version
        ));
    }
    let now = req.to_record();
    let was = &record.request;
    if was.schema_hash != now.schema_hash {
        out.push("schema_hash".to_string());
    }
    if was.system != now.system {
        out.push("system".to_string());
    }
    if was.messages.len() != now.messages.len() {
        out.push(format!(
            "messages: {} -> {}",
            was.messages.len(),
            now.messages.len()
        ));
    } else if let Some(i) = was
        .messages
        .iter()
        .zip(&now.messages)
        .position(|(a, b)| a != b)
    {
        out.push(format!("messages/{i}"));
    }
    if was.temperature != now.temperature {
        out.push(format!(
            "temperature {} -> {}",
            was.temperature, now.temperature
        ));
    }
    if was.max_tokens != now.max_tokens {
        out.push(format!(
            "max_tokens {} -> {}",
            was.max_tokens, now.max_tokens
        ));
    }
    out
}

/// The record closest to a request no record answers: of the same template if there is
/// one, else of the same task, else any; the fewest differences, the first in the file
/// on a tie.
pub(crate) fn nearest(req: &Request, records: &[Record]) -> Option<Nearest> {
    let pick = |pool: Vec<&Record>| -> Option<Nearest> {
        pool.into_iter()
            .map(|r| (differences(req, r), r))
            .min_by_key(|(d, _)| d.len())
            .map(|(diff, r)| Nearest {
                key: r.key.clone(),
                prompt_id: r.prompt_id.clone(),
                prompt_version: r.prompt_version,
                diff,
            })
    };
    let same_prompt: Vec<&Record> = records
        .iter()
        .filter(|r| r.prompt_id == req.prompt_id)
        .collect();
    if !same_prompt.is_empty() {
        return pick(same_prompt);
    }
    let same_task: Vec<&Record> = records
        .iter()
        .filter(|r| r.task == req.task.as_str())
        .collect();
    if !same_task.is_empty() {
        return pick(same_task);
    }
    pick(records.iter().collect())
}

/// The records of a file: JSON lines (`llm.jsonl`) or one JSON array (`bNN.replay.json`).
/// A last line without its `\n` that does not read is what a crash during an append
/// leaves (PR 3.11): it was never used, so it is passed over; any other line that does not
/// read is an error.
pub(crate) fn read_records(text: &str) -> Result<Vec<Record>, String> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('[') {
        return serde_json::from_str(trimmed).map_err(|e| format!("records: {e}"));
    }
    let torn_at = text.rfind('\n').map_or(0, |i| i + 1);
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str(line) {
            Ok(r) => out.push(r),
            // The unfinished tail: the bytes after the last newline.
            Err(_) if text.len() > torn_at && text[torn_at..].trim_end() == line.trim_end() => {}
            Err(e) => return Err(format!("records line {}: {e}", i + 1)),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn req() -> Request {
        Request {
            task: TaskClass::Extract,
            prompt_id: "brief-parse".into(),
            prompt_version: 1,
            system: "system".into(),
            messages: vec![Message::user("hello")],
            schema: Some(json!({"type": "object"})),
            temperature: 0.0,
            max_tokens: 1000,
        }
    }

    #[test]
    fn the_key_ignores_the_template_name_and_follows_the_words() {
        let a = req();
        let mut b = req();
        b.prompt_version = 2;
        assert_eq!(
            a.key(),
            b.key(),
            "the version alone does not change the request"
        );
        b.messages[0].content = "hello!".into();
        assert_ne!(a.key(), b.key());
        assert_eq!(a.key().len(), 64);
        // Canonical: keys sorted, no spaces.
        assert_eq!(
            canonical(&json!({"b": 1, "a": [true, null]})),
            r#"{"a":[true,null],"b":1}"#
        );
    }

    #[test]
    fn a_picture_is_keyed_by_what_it_is_not_by_its_bytes() {
        let picture = |bytes: &[u8]| Image {
            media_type: "image/jpeg".into(),
            id: "pdf:ab:page:1:dpi:150".into(),
            bytes: bytes.to_vec(),
        };
        let mut a = req();
        a.task = TaskClass::Vision;
        a.messages = vec![Message::user_with("page 1", vec![picture(b"one")])];
        let mut b = a.clone();
        b.messages[0].images[0].bytes = b"two".to_vec();
        assert_eq!(a.key(), b.key(), "the bytes do not count");
        b.messages[0].images[0].id = "pdf:ab:page:2:dpi:150".into();
        assert_ne!(a.key(), b.key());
        // The record holds the id, not the bytes; a message without pictures is written
        // as before they existed.
        let text = serde_json::to_string(&a.to_record()).unwrap();
        assert!(
            text.contains("pdf:ab:page:1:dpi:150") && !text.contains("bytes"),
            "{text}"
        );
        assert_eq!(
            serde_json::to_string(&Message::user("x")).unwrap(),
            r#"{"role":"user","content":"x"}"#
        );
    }

    #[test]
    fn records_read_as_lines_or_as_an_array() {
        let r = Record {
            key: req().key(),
            task: "extract".into(),
            prompt_id: "brief-parse".into(),
            prompt_version: 1,
            profile: "api".into(),
            model: "m".into(),
            request: req().to_record(),
            response: RecordResponse {
                text: "{}".into(),
                json: Some(json!({})),
            },
            usage: Usage::default(),
            attempt: 1,
            ts: "2026-01-01T00:00:00Z".into(),
            stop: None,
            seq: None,
            replayed: false,
        };
        let line = serde_json::to_string(&r).unwrap();
        // A record that finished and has no line of the journal is written as before.
        for later in ["stop", "seq", "replayed"] {
            assert!(!line.contains(later), "{line}");
        }
        assert_eq!(
            read_records(&format!("{line}\n\n{line}\n")).unwrap().len(),
            2
        );
        assert_eq!(
            read_records(&format!("[{line}]")).unwrap(),
            std::slice::from_ref(&r)
        );
        // A torn last line is passed over; a whole last line without its newline is read;
        // a damaged line before the end is an error.
        let half = &line[..line.len() / 2];
        assert_eq!(read_records(&format!("{line}\n{half}")).unwrap().len(), 1);
        assert_eq!(read_records(&format!("{line}\n{line}")).unwrap().len(), 2);
        assert!(read_records(&format!("{half}\n{line}\n")).is_err());
        assert!(read_records("{").is_ok_and(|r| r.is_empty()));
    }
}
