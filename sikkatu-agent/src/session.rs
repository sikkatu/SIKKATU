// SPDX-License-Identifier: AGPL-3.0-or-later
//! The replies of a dialogue: `sessions/<name>.jsonl`, one JSON line a reply, only
//! appended, outside the chain of the journal (it may be removed). The state of the
//! project is not here: it is in the project. The file keeps what was said, so that a
//! request carries the last replies and the dialogue goes on after a restart, and what
//! the user was shown (the hash of the summary of the brief that `brief.confirm`
//! confirms; from PR 3.11 the run whose variants were shown, which `plan.apply` takes).
//! A turn cut off after the user's words (the process ended) gets a reply of its own when
//! the dialogue opens again: the calls of the journal it made (PR 3.11).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sikkatu_llm::Message;
use sikkatu_ops::trace::valid_session;
use sikkatu_ops::util::append_line;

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
        /// The run whose variants this reply showed (PR 3.11).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<String>,
        /// The reply was put together from the journal when the dialogue opened again
        /// after its turn was cut off (PR 3.11).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        recovered: bool,
    },
}

/// A dialogue of a project.
pub struct Session {
    path: PathBuf,
    entries: Vec<Entry>,
}

impl Session {
    /// The session `name` of the project `root`: its replies so far (a line that does not
    /// read, as a crash in the middle of a write leaves, is skipped, also when it was cut
    /// in the middle of a letter, PR 4.7).
    pub fn open(root: &Path, name: &str) -> Result<Session, String> {
        if !valid_session(name) {
            return Err(format!("session name {name:?}"));
        }
        let path = root.join(SESSIONS).join(format!("{name}.jsonl"));
        let entries = match fs::read(&path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes)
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

    /// Appends a reply, on a line of its own also after a line cut by a crash (PR 4.7).
    pub fn append(&mut self, e: Entry) -> Result<(), String> {
        let line = serde_json::to_string(&e).map_err(|e| e.to_string())?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        append_line(&self.path, &line)
            .and_then(|f| f.sync_data())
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

    /// The run whose variants the user was shown last.
    pub fn shown_run(&self) -> Option<&str> {
        self.entries.iter().rev().find_map(|e| match e {
            Entry::Agent { run: Some(r), .. } => Some(r.as_str()),
            _ => None,
        })
    }

    /// The time of the user's words when they are the last reply: a turn that has no
    /// reply of the agent was cut off.
    pub fn cut_off(&self) -> Option<&str> {
        match self.entries.last() {
            Some(Entry::User { ts, .. }) => Some(ts.as_str()),
            _ => None,
        }
    }

    /// The last journal line any reply of this session names.
    pub fn last_seq(&self) -> Option<u64> {
        self.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Agent { calls, .. } => calls.iter().filter_map(|c| c.seq).max(),
                Entry::User { .. } => None,
            })
            .max()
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
                run: (n == 2).then(|| "plan-7".to_string()),
                recovered: false,
            })
            .unwrap();
        }
        assert_eq!(s.cut_off(), None);
        assert_eq!(s.last_seq(), Some(3));
        let path = d.path().join("sessions/main.jsonl");
        let mut text = fs::read_to_string(&path).unwrap();
        text.push_str("{\"role\": \"us");
        fs::write(&path, text).unwrap();
        let s = Session::open(d.path(), "main").unwrap();
        assert_eq!(s.entries().len(), 6);
        assert_eq!(s.shown_summary(), Some("h2"));
        assert_eq!(s.shown_run(), Some("plan-7"));
        // A reply written before PR 3.11 reads, and a reply without a run or a recovery
        // is written as before.
        let old: Entry =
            serde_json::from_str(r#"{"role": "agent", "n": 2, "ts": "t", "say": [], "text": ""}"#)
                .unwrap();
        let line = serde_json::to_string(&old).unwrap();
        assert!(
            !line.contains("run") && !line.contains("recovered"),
            "{line}"
        );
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

    /// A crash can cut the last reply in the middle of a letter of two bytes (PR 4.7): the
    /// dialogue still opens, and the next reply is a line of its own.
    #[test]
    fn a_reply_after_a_cut_one_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let user = |n: u64, text: &str| Entry::User {
            n,
            ts: "t".into(),
            text: text.into(),
        };
        let mut s = Session::open(d.path(), "main").unwrap();
        // "A house", in Cyrillic.
        let words = "\u{414}\u{43e}\u{43c}";
        s.append(user(1, words)).unwrap();
        let path = d.path().join("sessions/main.jsonl");
        let whole = fs::read(&path).unwrap();
        let at = whole.windows(2).position(|w| w == [0xd0, 0x94]).unwrap();
        let mut cut = whole.clone();
        cut.extend_from_slice(&whole[..=at]);
        fs::write(&path, cut).unwrap();
        let mut s = Session::open(d.path(), "main").unwrap();
        assert_eq!(s.entries(), [user(1, words)]);
        s.append(user(2, words)).unwrap();
        let s = Session::open(d.path(), "main").unwrap();
        assert_eq!(s.entries(), [user(1, words), user(2, words)]);
    }
}
