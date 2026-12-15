// SPDX-License-Identifier: AGPL-3.0-or-later
//! The replies of a dialogue: `sessions/<name>.jsonl`, one JSON line a reply, only
//! appended, outside the chain of the journal (it may be removed). The state of the
//! project is not here: it is in the project. The file keeps what was said, so that a
//! request carries the last replies and the dialogue goes on after a restart, and what
//! the user was shown (the hash of the summary of the brief that `brief.confirm`
//! confirms).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sikkatu_llm::Message;

/// Where the dialogues of a project are.
pub const SESSIONS: &str = "sessions";

/// A call made in a turn, as the session keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallNote {
    pub op: String,
    pub seq: Option<u64>,
    pub ok: bool,
    /// The code of a refusal; `skipped` for a call the dialogue did not make.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// An instruction found in outside text, as the session keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlagNote {
    pub source: String,
    pub rule: String,
    pub category: String,
    pub text: String,
}

/// One reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Entry {
    User {
        n: u64,
        ts: String,
        text: String,
    },
    Agent {
        n: u64,
        ts: String,
        /// The words of the model, numbers marked.
        say: Vec<String>,
        /// What the dialogue showed word for word (`brief_summary`, `plan_variants`…).
        #[serde(default)]
        shown: Vec<String>,
        /// The hash of the summary of the brief shown in this reply.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_hash: Option<String>,
        #[serde(default)]
        calls: Vec<CallNote>,
        /// The keys of the requests to the model of this reply (`llm.jsonl`).
        #[serde(default)]
        llm: Vec<String>,
        #[serde(default)]
        flags: Vec<FlagNote>,
        /// What the user read, as printed.
        text: String,
    },
}

/// A dialogue of a project.
pub struct Session {
    path: PathBuf,
    entries: Vec<Entry>,
}

/// Whether `name` may name a session: letters, digits, `-` and `_`, up to 64.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Session {
    /// The session `name` of the project `root`: its replies so far (a line that does not
    /// read, as a crash in the middle of a write leaves, is skipped).
    pub fn open(root: &Path, name: &str) -> Result<Session, String> {
        if !valid_name(name) {
            return Err(format!("session name {name:?}"));
        }
        let path = root.join(SESSIONS).join(format!("{name}.jsonl"));
        let entries = match fs::read_to_string(&path) {
            Ok(t) => t
                .lines()
                .filter_map(|l| serde_json::from_str::<Entry>(l).ok())
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        Ok(Session { path, entries })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The number of the next reply.
    pub fn next(&self) -> u64 {
        self.entries.len() as u64 + 1
    }

    /// Appends a reply.
    pub fn append(&mut self, e: Entry) -> Result<(), String> {
        let line = serde_json::to_string(&e).map_err(|e| e.to_string())?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        f.write_all(format!("{line}\n").as_bytes())
            .and_then(|()| f.sync_data())
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        self.entries.push(e);
        Ok(())
    }

    /// The hash of the last summary of the brief the user was shown.
    pub fn shown_summary(&self) -> Option<&str> {
        self.entries.iter().rev().find_map(|e| match e {
            Entry::Agent {
                summary_hash: Some(h),
                ..
            } => Some(h.as_str()),
            _ => None,
        })
    }

    /// Whether this flag was already told to the user.
    pub fn told(&self, rule: &str, text: &str) -> bool {
        self.entries.iter().any(|e| match e {
            Entry::Agent { flags, .. } => flags.iter().any(|f| f.rule == rule && f.text == text),
            _ => false,
        })
    }

    /// The last `limit` replies as the messages of a conversation: the user's words, and
    /// for the agent its words, what it showed and what it called. The conversation
    /// starts with the user.
    pub fn history(&self, limit: usize, shown_word: &dyn Fn(&[String]) -> String) -> Vec<Message> {
        let from = self.entries.len().saturating_sub(limit);
        let mut out: Vec<Message> = Vec::new();
        for e in &self.entries[from..] {
            match e {
                Entry::User { text, .. } => out.push(Message::user(text.clone())),
                Entry::Agent {
                    say, shown, calls, ..
                } => {
                    if out.is_empty() {
                        continue;
                    }
                    let mut parts: Vec<String> = say.clone();
                    if !shown.is_empty() {
                        parts.push(shown_word(shown));
                    }
                    let called: Vec<String> = calls
                        .iter()
                        .map(|c| match &c.code {
                            None => c.op.clone(),
                            Some(code) => format!("{} ({code})", c.op),
                        })
                        .collect();
                    if !called.is_empty() {
                        parts.push(format!("[{}]", called.join(", ")));
                    }
                    if parts.is_empty() {
                        parts.push("[-]".to_string());
                    }
                    out.push(Message::assistant(parts.join("\n")));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_keeps_its_replies_and_skips_a_torn_line() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Session::open(d.path(), "main").unwrap();
        for n in 1..=3u64 {
            s.append(Entry::User {
                n: 2 * n - 1,
                ts: "t".into(),
                text: format!("words {n}"),
            })
            .unwrap();
            s.append(Entry::Agent {
                n: 2 * n,
                ts: "t".into(),
                say: vec![format!("answer {n}")],
                shown: if n == 2 {
                    vec!["brief_summary".into()]
                } else {
                    Vec::new()
                },
                summary_hash: (n == 2).then(|| "h2".to_string()),
                calls: vec![CallNote {
                    op: "brief.parse".into(),
                    seq: Some(n),
                    ok: true,
                    code: None,
                }],
                llm: Vec::new(),
                flags: Vec::new(),
                text: String::new(),
            })
            .unwrap();
        }
        let path = d.path().join("sessions/main.jsonl");
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str("{\"role\": \"us");
        fs::write(&path, text).unwrap();
        let s = Session::open(d.path(), "main").unwrap();
        assert_eq!(s.entries().len(), 6);
        assert_eq!(s.shown_summary(), Some("h2"));
        let h = s.history(3, &|shown| format!("<{}>", shown.join(",")));
        // The last three replies start with an agent's: the conversation starts with the
        // user's words after it.
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].content, "words 3");
        assert_eq!(h[1].content, "answer 3\n[brief.parse]");
        let h = s.history(20, &|shown| format!("<{}>", shown.join(",")));
        assert_eq!(h[3].content, "answer 2\n<brief_summary>\n[brief.parse]");
        assert!(Session::open(d.path(), "../x").is_err());
    }
}
