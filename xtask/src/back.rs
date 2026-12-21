// SPDX-License-Identifier: AGPL-3.0-or-later
//! `cargo xtask back-translate` (PR 3.17): the texts of a language translated back into
//! Russian by a live model, beside the Russian texts they were made from, for a person to
//! compare. The model checking a translation is not the one that made it.
//!
//! `back-translate --config FILE --profile NAME --lang zh-CN|th|es-MX [--out FILE]` reads
//! every text of `data/{messages,brief_summary,plan_texts,texts}_<lang>.json`, sends them in
//! batches of [`BATCH`] with the template `back-translate`, and writes a table of
//! `path<TAB>Russian text<TAB>the text in the language<TAB>its translation back`
//! (`back-<lang>.tsv` in the current directory by default; never into `tests/`). A line
//! the model left out has an empty translation. The key stays where `FILE` names it.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};
use sikkatu_llm::{LlmClient, Message, Mode, Prompt, Request};
use sikkatu_model::lang::{Lang, TextFile};

use crate::brief::TempDir;

/// Texts per request.
pub const BATCH: usize = 40;

const PROMPT: &str = include_str!("../../data/prompts/back-translate.md");

/// `cargo xtask back-translate`.
pub fn run(args: &[String]) -> i32 {
    let usage = "usage: cargo xtask back-translate --config FILE --profile NAME \
                 --lang zh-CN|th|es-MX [--out FILE]";
    let (mut config, mut profile, mut lang, mut out) = (None, None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => config = it.next().cloned(),
            "--profile" => profile = it.next().cloned(),
            "--lang" => lang = it.next().and_then(|t| Lang::parse(t)),
            "--out" => out = it.next().cloned(),
            _ => {
                eprintln!("{usage}");
                return 2;
            }
        }
    }
    let (Some(config), Some(profile), Some(lang)) = (config, profile, lang) else {
        eprintln!("{usage}");
        return 2;
    };
    if matches!(lang, Lang::Ru | Lang::En) {
        eprintln!(
            "back-translate: the texts of {} are no translation to check",
            lang.tag()
        );
        return 2;
    }
    let out = out.unwrap_or_else(|| format!("back-{}.tsv", lang.tag()));
    match translate_back(&config, &profile, lang, Path::new(&out)) {
        Ok(n) => {
            println!(
                "back-translate: {n} texts of {} written to {out}",
                lang.tag()
            );
            0
        }
        Err(e) => {
            eprintln!("back-translate: {e}");
            1
        }
    }
}

/// The texts of a file of texts: path and text, the note of the file left out.
pub fn texts(v: &Value, path: &str, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == "note" && path.is_empty() {
                    continue;
                }
                texts(x, &format!("{path}/{k}"), out);
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                texts(x, &format!("{path}[{i}]"), out);
            }
        }
        Value::String(s) => out.push((path.to_string(), s.clone())),
        _ => {}
    }
}

/// The request for one batch: each text on its line with its number, line breaks as
/// `\n`.
pub fn request(lang: Lang, batch: &[(String, String)]) -> Result<Request, String> {
    let prompt = Prompt::parse(PROMPT).map_err(|e| e.to_string())?;
    let lines: Vec<String> = batch
        .iter()
        .enumerate()
        .map(|(i, (_, t))| format!("{}\t{}", i + 1, t.replace('\n', "\\n")))
        .collect();
    let filled = prompt.render(&[("language", lang.tag()), ("strings", &lines.join("\n"))]);
    let (system, user) = filled
        .split_once("\n--- user ---\n")
        .ok_or("the template has no '--- user ---' line")?;
    Ok(Request {
        task: "write".to_string(),
        prompt_id: prompt.id,
        prompt_version: prompt.version,
        system: system.trim_end().to_string(),
        messages: vec![Message::user(user.trim_end())],
        schema: None,
        temperature: 0.0,
        max_tokens: 8000,
    })
}

/// The translations of an answer by their numbers (1-based); a line without a number is
/// left out.
pub fn answer_lines(text: &str, n: usize) -> Vec<String> {
    let mut got = vec![String::new(); n];
    for line in text.lines() {
        let Some((num, t)) = line.split_once('\t') else {
            continue;
        };
        if let Ok(k) = num.trim().parse::<usize>() {
            if (1..=n).contains(&k) {
                got[k - 1] = t.trim().to_string();
            }
        }
    }
    got
}

fn translate_back(config: &str, profile: &str, lang: Lang, out: &Path) -> Result<usize, String> {
    let mut cfg: Value =
        serde_json::from_str(&fs::read_to_string(config).map_err(|e| format!("{config}: {e}"))?)
            .map_err(|e| format!("{config}: {e}"))?;
    cfg["profile"] = json!(profile);
    cfg["mode"] = json!("live");
    let dir = TempDir::new("back")?;
    let local = dir.path().join("inputs/local");
    fs::create_dir_all(&local).map_err(|e| e.to_string())?;
    fs::write(local.join("llm.json"), cfg.to_string()).map_err(|e| e.to_string())?;
    let mut client = LlmClient::new(Mode::Live, dir.path()).map_err(|e| e.to_string())?;
    let mut rows = vec!["path\tru\ttext\tback".to_string()];
    let mut count = 0;
    for file in TextFile::ALL {
        let parse = |l: Lang| -> Result<Vec<(String, String)>, String> {
            let v: Value = serde_json::from_str(file.source(l)).map_err(|e| e.to_string())?;
            let mut all = Vec::new();
            texts(&v, "", &mut all);
            Ok(all)
        };
        let ru = parse(Lang::Ru)?;
        let other = parse(lang)?;
        for batch in other.chunks(BATCH) {
            let req = request(lang, batch)?;
            let back = match client.complete(&req) {
                Ok(r) => answer_lines(&r.response.text, batch.len()),
                Err(e) => {
                    eprintln!("back-translate: {}: {e}", file.stem());
                    vec![String::new(); batch.len()]
                }
            };
            for ((path, text), b) in batch.iter().zip(back) {
                let r = ru
                    .iter()
                    .find(|(p, _)| p == path)
                    .map_or("", |(_, t)| t.as_str());
                let cell = |s: &str| s.replace('\t', " ").replace('\n', "\\n");
                rows.push(format!(
                    "{}{path}\t{}\t{}\t{}",
                    file.stem(),
                    cell(r),
                    cell(text),
                    cell(&b)
                ));
                count += 1;
            }
            println!("back-translate: {} {count}", file.stem());
        }
    }
    fs::write(out, rows.join("\n") + "\n").map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_goes_numbered_and_comes_back_by_its_numbers() {
        let batch = vec![
            ("/a".to_string(), "\u{623f}\u{95f4} {n}".to_string()),
            ("/b".to_string(), "line one\nline two".to_string()),
        ];
        let req = request(Lang::ZhCn, &batch).unwrap();
        let user = &req.messages[0].content;
        assert!(
            user.contains("1\t\u{623f}\u{95f4} {n}\n2\tline one\\nline two"),
            "{user}"
        );
        assert!(!req.system.contains("{language}"), "{}", req.system);
        assert_eq!(req.prompt_id, "back-translate");
        let got = answer_lines("2\t\u{441}\u{442}\u{440}\u{43e}\u{43a}\u{430}\nnoise\n1\t\u{43a}\u{43e}\u{43c}\u{43d}\u{430}\u{442}\u{430} {n}\n", 2);
        assert_eq!(
            got,
            [
                "\u{43a}\u{43e}\u{43c}\u{43d}\u{430}\u{442}\u{430} {n}",
                "\u{441}\u{442}\u{440}\u{43e}\u{43a}\u{430}"
            ]
        );
        let mut all = Vec::new();
        texts(&json!({"note": "x", "a": ["b", {"c": "d"}]}), "", &mut all);
        assert_eq!(
            all,
            [
                ("/a[0]".to_string(), "b".to_string()),
                ("/a[1]/c".to_string(), "d".to_string())
            ]
        );
    }
}
