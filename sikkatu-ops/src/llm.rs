// SPDX-License-Identifier: AGPL-3.0-or-later
//! The language model for the operations: which mode a call runs in, the client of the
//! project, and how a fault of the model becomes the code of a call.
//!
//! The mode: the call's own `llm` (CLI and dialogue only), else the launch (`--llm`), else
//! `inputs/local/llm.json` (its `mode`, `live` when it says none), else `off`. The faults:
//! `off` is `llm-off`, a replay without the answer is `llm-replay-miss` with the nearest
//! record and how it differs (`data.nearest`), anything between the client and the
//! profile is `llm-unavailable`, and an answer that stays wrong after the repair is
//! `op-failed` with `llm-invalid-output`: nothing of it is applied.

use std::path::Path;

use serde_json::{json, Value};
use sikkatu_llm::{Config, LlmClient, LlmError, Mode};
use sikkatu_model::{Code, Issue};

use crate::call::{CallCode, CallError, LlmMode};
use crate::ops::op_failed;

/// At most this many faults of an answer go into the `detail` of the finding.
const DETAIL_PROBLEMS: usize = 5;

/// The mode of a call on the project `root`: `given` (the call's own, else the launch's),
/// else what `inputs/local/llm.json` says, else `off`.
pub fn resolve_mode(given: Option<&LlmMode>, root: &Path) -> Result<LlmMode, CallError> {
    if let Some(m) = given {
        return Ok(m.clone());
    }
    match Config::load(root) {
        Ok(Some(c)) if c.mode.as_deref() == Some("off") => Ok(LlmMode::Off),
        Ok(Some(_)) => Ok(LlmMode::Live),
        Ok(None) => Ok(LlmMode::Off),
        Err(e) => Err(call_error("", e)),
    }
}

/// The client of the project `root` in `mode`; the records take their time from `clock`.
pub fn client(
    mode: &LlmMode,
    root: &Path,
    clock: impl Fn() -> String + Send + Sync + 'static,
) -> Result<LlmClient, CallError> {
    let m = match mode {
        LlmMode::Live => Mode::Live,
        LlmMode::Off => Mode::Off,
        LlmMode::Replay(f) => Mode::Replay(f.into()),
    };
    LlmClient::new(m, root)
        .map(|c| c.with_clock(clock))
        .map_err(|e| call_error("", e))
}

/// The error of a call of `op` for a fault of the model.
pub fn call_error(op: &str, e: LlmError) -> CallError {
    match e {
        LlmError::Off => CallError::new(CallCode::LlmOff, &[("op", op.to_string())]),
        LlmError::ReplayMiss { key, nearest } => CallError::new(CallCode::LlmReplayMiss, &[])
            .data("key", Value::from(key))
            .data("nearest", json!(nearest)),
        LlmError::Unavailable { reason } => {
            CallError::new(CallCode::LlmUnavailable, &[("reason", reason)])
        }
        LlmError::InvalidOutput { problems, attempts } => {
            let shown: Vec<String> = problems
                .iter()
                .take(DETAIL_PROBLEMS)
                .map(|p| {
                    let at = if p.pointer.is_empty() {
                        "/"
                    } else {
                        p.pointer.as_str()
                    };
                    format!("{at} {}", p.message)
                })
                .collect();
            let mut detail = shown.join("; ");
            if problems.len() > DETAIL_PROBLEMS {
                detail.push_str(&format!("; +{}", problems.len() - DETAIL_PROBLEMS));
            }
            let issue = Issue::new(Code::LlmInvalidOutput, Vec::new(), &[("detail", detail)])
                .with_data("problems", json!(problems))
                .with_data("attempts", json!(attempts));
            op_failed(op, "llm-invalid-output", &[]).issues(vec![issue])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_llm::{Nearest, Problem};

    fn code(e: &CallError) -> &'static str {
        e.code.as_str()
    }

    #[test]
    fn faults_of_the_model_have_their_codes() {
        assert_eq!(code(&call_error("brief.parse", LlmError::Off)), "llm-off");
        let miss = call_error(
            "brief.parse",
            LlmError::ReplayMiss {
                key: "k".into(),
                nearest: Some(Nearest {
                    key: "n".into(),
                    prompt_id: "brief-parse".into(),
                    prompt_version: 1,
                    diff: vec!["prompt_version 1 -> 2".into()],
                }),
            },
        );
        assert_eq!(code(&miss), "llm-replay-miss");
        assert_eq!(miss.data["nearest"]["diff"][0], "prompt_version 1 -> 2");
        let down = call_error(
            "x",
            LlmError::Unavailable {
                reason: "no key".into(),
            },
        );
        assert_eq!(code(&down), "llm-unavailable");
        assert!(down.message.contains("no key"), "{}", down.message);
        let bad = call_error(
            "brief.parse",
            LlmError::InvalidOutput {
                problems: (0..7)
                    .map(|i| Problem::new(format!("/facts/{i}"), "wrong"))
                    .collect(),
                attempts: 2,
            },
        );
        assert_eq!(code(&bad), "op-failed");
        assert_eq!(bad.data["reason"], "llm-invalid-output");
        assert_eq!(bad.issues[0].code.as_str(), "llm-invalid-output");
        assert!(
            bad.issues[0].message.contains("/facts/4 wrong; +2"),
            "{}",
            bad.issues[0].message
        );
    }

    #[test]
    fn the_mode_comes_from_the_call_then_the_file() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        assert_eq!(resolve_mode(None, root).unwrap(), LlmMode::Off);
        assert_eq!(
            resolve_mode(Some(&LlmMode::Live), root).unwrap(),
            LlmMode::Live
        );
        let file = root.join(sikkatu_llm::LLM_FILE);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"profiles": {}}"#).unwrap();
        assert_eq!(resolve_mode(None, root).unwrap(), LlmMode::Live);
        std::fs::write(&file, r#"{"mode": "off", "profiles": {}}"#).unwrap();
        assert_eq!(resolve_mode(None, root).unwrap(), LlmMode::Off);
        std::fs::write(&file, "{").unwrap();
        assert_eq!(
            code(&resolve_mode(None, root).unwrap_err()),
            "llm-unavailable"
        );
        assert_eq!(
            code(&client(&LlmMode::Live, root, String::new).unwrap_err()),
            "llm-unavailable"
        );
        assert!(client(&LlmMode::Off, root, String::new).is_ok());
    }
}
