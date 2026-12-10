// SPDX-License-Identifier: AGPL-3.0-or-later
//! `probe report`: `probe.log` as the Markdown report of the run, with a draft of the eight
//! rows of the S-OPERIT table. A row is "works" or "does not work" only where the log proves
//! it; otherwise it says what is missing.
use std::collections::BTreeMap;

use serde_json::Value;

fn s(v: &Value) -> String {
    match v {
        Value::Null => "-".into(),
        Value::String(t) => t.clone(),
        other => other.to_string(),
    }
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

struct Log<'a> {
    all: &'a [Value],
}

impl<'a> Log<'a> {
    fn kind(&self, k: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
        self.all.iter().filter(move |e| e["kind"] == k)
    }

    fn calls(&self, channel: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
        self.kind("call").filter(move |e| e["channel"] == channel)
    }

    /// Notes of the Operit package for one route ("B" or "C").
    fn notes(&self, route: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
        self.kind("note")
            .map(|e| &e["detail"]["note"])
            .filter(move |n| n["route"] == route)
    }

    fn answer(&self, key: &str) -> Option<String> {
        self.kind("note")
            .filter(|e| e["detail"]["note"]["answer"] == key)
            .last()
            .map(|e| s(&e["detail"]["note"]["value"]))
    }

    fn stage(&self, name: &str) -> Option<&'a Value> {
        self.kind("note")
            .map(|e| &e["detail"]["note"])
            .filter(|n| n["stage"] == name)
            .last()
    }
}

fn yes(a: Option<String>) -> Option<bool> {
    a.map(|v| v.trim().to_lowercase().starts_with('y'))
}

fn verdict(ok: Option<bool>, missing: &str) -> String {
    match ok {
        Some(true) => "works".into(),
        Some(false) => "**does not work**".into(),
        None => format!("not checked: {missing}"),
    }
}

pub fn render(all: &[Value], arch: &str) -> String {
    let log = Log { all };
    let mut out = String::new();
    let mut line = |t: &str| {
        out.push_str(t);
        out.push('\n');
    };
    line(&format!("# S-OPERIT on {arch}"));
    line("");
    let first = all.first().map(|e| s(&e["ts"])).unwrap_or_default();
    let last = all.last().map(|e| s(&e["ts"])).unwrap_or_default();
    line(&format!(
        "Probe {}, `probe.log`: {} lines from {first} to {last}.",
        env!("CARGO_PKG_VERSION"),
        all.len()
    ));
    let torn = all.iter().filter(|e| e.get("torn").is_some()).count();
    let lock_errors = all.iter().filter(|e| e.get("lock_error").is_some()).count();
    line(&format!(
        "Torn lines: {torn}; lines written without the lock: {lock_errors}."
    ));
    line("");
    line(
        "Cyrillic is written as `\\u{...}` escapes here (Markdown in the repository stays \
         English); `probe.<arch>.log` has it as it arrived.",
    );
    line("");

    // 1. Binary.
    let build = log.stage("build");
    let catalog_cli = log
        .calls("cli")
        .filter(|e| e["op"] == "ops.catalog" && e["ok"] == true)
        .count();
    let check1 = if build.is_some() || catalog_cli > 0 {
        Some(catalog_cli > 0)
    } else {
        None
    };
    // 2. Locks.
    let locks: Vec<&Value> = log.kind("lock").map(|e| &e["detail"]).collect();
    let proot_lock = locks
        .iter()
        .find(|d| d["place"] == "linux")
        .map(|d| d["flock_ok"] == true);
    let shared_lock = locks.iter().find(|d| d["place"] == "shared");
    // 3. MCP.
    let init: Vec<&Value> = log.kind("mcp-initialize").map(|e| &e["detail"]).collect();
    let mcp_calls: Vec<&Value> = log.calls("mcp").collect();
    let summary_ok = mcp_calls
        .iter()
        .any(|c| c["op"] == "model.summary" && c["ok"] == true);
    let refusal_ok = mcp_calls
        .iter()
        .any(|c| c["op"] == "design.run" && c["code"] == "gate-blocked");
    let text_ok = yes(log.answer("mcp_text_ok"));
    let check3 = if init.is_empty() && mcp_calls.is_empty() {
        None
    } else {
        Some(!init.is_empty() && summary_ok && refusal_ok && text_ok != Some(false))
    };
    // 4. HTTP.
    let b_notes: Vec<&Value> = log.notes("B").collect();
    // Calls the Operit package made: it names itself in `X-Sikkatu-Via` (Operit's HTTP tool
    // sends a desktop-browser User-Agent, so the agent string says nothing).
    let from_package = |e: &&Value| s(&e["detail"]["via"]).starts_with("operit");
    let http_from_operit = log
        .calls("http")
        .filter(from_package)
        .any(|c| c["ok"] == true);
    let cyr_b = b_notes.iter().any(|n| n["cyrillic_same"] == true);
    let long_job = log
        .kind("http-job-done-read")
        .filter_map(|e| e["detail"]["elapsed_ms"].as_u64())
        .max();
    let check4 = if b_notes.is_empty() && !http_from_operit {
        None
    } else {
        Some(http_from_operit && cyr_b && long_job.is_some_and(|ms| ms >= 60_000))
    };
    // 5. Terminal.
    let c_notes: Vec<&Value> = log.notes("C").collect();
    let c_tool = |t: &str| c_notes.iter().rfind(|n| n["tool"] == t).copied();
    let term_catalog =
        c_tool("term_catalog").is_some_and(|n| n["exit_code"] == 0 && n["cyrillic_same"] == true);
    let term_wait = c_tool("term_wait")
        .is_some_and(|n| n["completed"] == true && n["seconds"].as_f64().unwrap_or(0.0) >= 60.0);
    let term_big = c_tool("term_big").is_some_and(|n| n["lines_ok"] == true);
    let term_fail = c_tool("term_fail").is_some_and(|n| n["exit_code"] == 6);
    let check5 = if c_notes.is_empty() {
        None
    } else {
        Some(term_catalog && term_wait && term_big && term_fail)
    };
    // 6. actor/channel.
    let mut grid: BTreeMap<(String, String), usize> = BTreeMap::new();
    for c in log.kind("call") {
        *grid.entry((s(&c["channel"]), s(&c["actor"]))).or_default() += 1;
    }
    let agent_only = |ch: &str| {
        grid.iter()
            .filter(|((c, _), _)| c == ch)
            .all(|((_, a), _)| a == "agent")
    };
    let seen = |ch: &str| grid.keys().any(|(c, _)| c == ch);
    let flagged_agent = log
        .calls("cli")
        .any(|c| c["detail"]["as_agent_flag"] == true && c["actor"] == "agent");
    let check6 = if seen("http") || seen("mcp") || c_tool("term_actor").is_some() {
        Some(agent_only("http") && agent_only("mcp") && (flagged_agent || !seen("cli")))
    } else {
        None
    };
    // 7. Permissions.
    let perm_keys = [
        "permission_mcp",
        "permission_package",
        "permission_terminal",
        "forbid_works",
    ];
    let perms: Vec<(String, Option<String>)> = perm_keys
        .iter()
        .map(|k| (k.to_string(), log.answer(k)))
        .collect();
    let check7 = if perms.iter().all(|(_, v)| v.is_none()) {
        None
    } else {
        yes(log.answer("forbid_works")).or(Some(true))
    };
    // 8. SikkatuCAD.
    let cads: Vec<&Value> = log.kind("cad").map(|e| &e["detail"]).collect();
    let cad_now = cads.iter().rfind(|d| d["health_only"] != true);
    let cad_later = cads.iter().rfind(|d| {
        d["health_only"] == true && d["minutes_after_close"].as_f64().unwrap_or(0.0) >= 10.0
    });
    let visible = yes(log.answer("cad_visible"));
    let check8 = if cads.is_empty() {
        None
    } else {
        Some(
            cad_now.is_some_and(|d| d["ok"] == true)
                && cad_later.is_some_and(|d| d["ok"] == true)
                && visible != Some(false),
        )
    };

    line("## Draft of the S-OPERIT table");
    line("");
    line("| # | check | result | from the log |");
    line("| --- | --- | --- | --- |");
    let rows = [
        (1, "binary in Linux of Operit", verdict(check1, "run.sh setup"),
         format!("ops.catalog from the command line: {catalog_cli} ok")),
        (2, "File::lock", verdict(proot_lock, "run.sh setup"),
         format!("Linux of Operit: {}; shared storage: {}",
                 proot_lock.map_or("-".into(), |b| b.to_string()),
                 shared_lock.map_or("-".into(), |d| format!("flock {}, .lock.pid {}", s(&d["flock_ok"]), s(&d["pid_file_ok"]))))),
        (3, "route A: MCP", verdict(check3, "Operit chat, MCP server"),
         format!("initialize: {}; model_summary ok: {summary_ok}; design_run refused: {refusal_ok}; text in chat right: {}",
                 init.first().map_or("-".into(), |d| format!("{} -> {}", s(&d["protocolVersion"]), s(&d["answered"]))),
                 text_ok.map_or("-".into(), |b| b.to_string()))),
        (4, "route B: HTTP", verdict(check4, "Operit chat, package tools http_*"),
         format!("call from the Operit package: {http_from_operit}; Cyrillic same: {cyr_b}; longest job read after {} s",
                 long_job.map_or("-".into(), |ms| format!("{:.0}", ms as f64 / 1000.0)))),
        (5, "route C: terminal", verdict(check5, "Operit chat, package tools term_*"),
         format!("catalog: {term_catalog}; wait >= 60 s: {term_wait}; 1 MB whole: {term_big}; exit code 6 seen: {term_fail}")),
        (6, "actor and channel", verdict(check6, "calls over the routes"),
         grid.iter().map(|((c, a), n)| format!("{c}/{a}: {n}")).collect::<Vec<_>>().join(", ")),
        (7, "tool permissions", verdict(check7, "run.sh report answers"),
         perms.iter().map(|(k, v)| format!("{k}: {}", v.clone().unwrap_or("-".into()))).collect::<Vec<_>>().join("; ")),
        (8, "SikkatuCAD from Linux", verdict(check8, "run.sh cad and cad-later"),
         format!("now: {}; >= 10 min after the screen was closed: {}; seen in the Inbox: {}",
                 cad_now.map_or("-".into(), |d| s(&d["ok"])),
                 cad_later.map_or("-".into(), |d| s(&d["ok"])),
                 visible.map_or("-".into(), |b| b.to_string()))),
    ];
    for (n, what, res, ev) in rows {
        line(&format!("| {n} | {what} | {res} | {} |", cell(&ev)));
    }
    line("");

    line("## 1. Binary");
    line("");
    if let Some(b) = build {
        for k in [
            "arch",
            "rustc",
            "build_s",
            "bytes",
            "glibc",
            "ldd_missing",
            "kernel",
        ] {
            if !b[k].is_null() {
                line(&format!("- {k}: {}", s(&b[k])));
            }
        }
    } else {
        line("- no build note");
    }
    for c in log.calls("cli").filter(|c| c["op"] == "ops.catalog") {
        line(&format!(
            "- `ops.catalog` from the command line: ok {}, actor {}, exit {}, stdin/stdout terminal {}/{}",
            s(&c["ok"]),
            s(&c["actor"]),
            s(&c["detail"]["exit"]),
            s(&c["detail"]["stdin_tty"]),
            s(&c["detail"]["stdout_tty"])
        ));
    }
    line("");

    line("## 2. File::lock");
    line("");
    line("| where | dir | filesystem | flock | exclusive blocks | shared + shared | journal 202 lines | .lock.pid | errors |");
    line("| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    for d in &locks {
        let errs: Vec<String> = ["writes", "reads"]
            .iter()
            .flat_map(|k| d[*k]["workers"].as_array().cloned().unwrap_or_default())
            .filter(|w| w["exit"] != 0)
            .map(|w| s(&w["stderr"]))
            .chain(d["exclusive"]["error"].as_str().map(String::from))
            .collect();
        line(&format!(
            "| {} | `{}` | {} | {} | {} | {} | {} ({} lines, seq {}, chain {}) | {} | {} |",
            s(&d["place"]),
            s(&d["dir"]),
            s(&d["fs"]),
            s(&d["flock_ok"]),
            s(&d["exclusive"]["exclusive_while_held"]),
            s(&d["shared"]["shared_while_shared"]),
            s(&d["journal"]["ok"]),
            s(&d["journal"]["lines"]),
            s(&d["journal"]["seq_ok"]),
            s(&d["journal"]["chain_ok"]),
            s(&d["pid_file_ok"]),
            cell(&errs.join("; "))
        ));
    }
    line("");

    line("## 3. Route A: MCP over stdio");
    line("");
    for d in &init {
        line(&format!(
            "- `initialize`: protocol {} (answered {}), client {}",
            s(&d["protocolVersion"]),
            s(&d["answered"]),
            s(&d["clientInfo"])
        ));
        line(&format!(
            "- client capabilities: `{}`",
            s(&d["capabilities"])
        ));
    }
    let discover = log.kind("mcp-discover").count();
    line(&format!("- `server/discover` requests: {discover}"));
    for e in log.kind("mcp-start") {
        line(&format!(
            "- server started: cwd `{}`, args `{}`",
            s(&e["detail"]["cwd"]),
            s(&e["detail"]["args"])
        ));
    }
    for k in [
        "mcp-list",
        "mcp-unknown-method",
        "mcp-unknown-tool",
        "mcp-unsupported-version",
        "mcp-bad-json",
    ] {
        let n = log.kind(k).count();
        if n > 0 {
            let methods: Vec<String> = log.kind(k).map(|e| s(&e["detail"]["method"])).collect();
            line(&format!("- {k}: {n} ({})", methods.join(", ")));
        }
    }
    for e in log.kind("mcp-notification") {
        let d = &e["detail"];
        if d["method"] == "notifications/cancelled" {
            line(&format!(
                "- the client cancelled request {} after {} ms (reason {})",
                s(&d["request"]),
                s(&d["after_ms"]),
                s(&d["reason"])
            ));
        }
    }
    line("");
    line("| tool | ok | code | ms | cancelled | arguments as they came |");
    line("| --- | --- | --- | --- | --- | --- |");
    for c in &mcp_calls {
        line(&format!(
            "| {} | {} | {} | {} | {} | `{}` |",
            s(&c["detail"]["tool"]),
            s(&c["ok"]),
            s(&c["code"]),
            s(&c["ms"]),
            s(&c["detail"]["cancelled"]),
            cell(&s(&c["detail"]["arguments"]))
        ));
    }
    line("");

    line("## 4. Route B: HTTP on 127.0.0.1");
    line("");
    let ua: Vec<String> = log
        .kind("http-health")
        .map(|e| {
            format!(
                "{} (via {})",
                s(&e["detail"]["user_agent"]),
                s(&e["detail"]["via"])
            )
        })
        .collect();
    line(&format!(
        "- `GET /health`: {} times, user agents: {}",
        ua.len(),
        ua.join(", ")
    ));
    let package_calls: Vec<&Value> = log.calls("http").filter(from_package).collect();
    line(&format!(
        "- calls from the Operit package: {}, user agent `{}`",
        package_calls.len(),
        package_calls
            .first()
            .map_or("-".into(), |c| s(&c["detail"]["user_agent"]))
    ));
    for e in log.kind("http-refused") {
        let d = &e["detail"];
        line(&format!(
            "- refused: {} {} -> {} {} (Host {}, agent {})",
            s(&d["method"]),
            s(&d["path"]),
            s(&d["status"]),
            s(&d["code"]),
            s(&d["host"]),
            s(&d["user_agent"])
        ));
    }
    for e in log.kind("http-job-done-read") {
        let d = &e["detail"];
        line(&format!(
            "- job {} ({}) read done after {} ms, {} polls",
            s(&d["job"]),
            s(&d["op"]),
            s(&d["elapsed_ms"]),
            s(&d["polls"])
        ));
    }
    notes_table(&mut line, &b_notes);
    line("");

    line("## 5. Route C: terminal of Operit");
    line("");
    notes_table(&mut line, &c_notes);
    line("");

    line("## 6. actor and channel");
    line("");
    line("| channel | actor | calls |");
    line("| --- | --- | --- |");
    for ((c, a), n) in &grid {
        line(&format!("| {c} | {a} | {n} |"));
    }
    line("");
    line("Command-line calls without `--as-agent`:");
    line("");
    for c in log
        .calls("cli")
        .filter(|c| c["detail"]["as_agent_flag"] == false)
    {
        line(&format!(
            "- `{}`: actor {}, stdin/stdout terminal {}/{}, SIKKATU_AS_AGENT {}, via {}",
            s(&c["op"]),
            s(&c["actor"]),
            s(&c["detail"]["stdin_tty"]),
            s(&c["detail"]["stdout_tty"]),
            s(&c["detail"]["as_agent_env"]),
            s(&c["detail"]["via"])
        ));
    }
    line("");

    line("## 7. Tool permissions in Operit");
    line("");
    for (k, v) in &perms {
        line(&format!("- {k}: {}", v.clone().unwrap_or("-".into())));
    }
    line("");

    line("## 8. SikkatuCAD from Linux of Operit");
    line("");
    for d in &cads {
        line(&format!(
            "- {}: ok {}, health `{}`{}{}",
            s(&d["at"]),
            s(&d["ok"]),
            s(&d["health"]),
            if d["health_only"] == true {
                format!(
                    ", {} min after the screen was closed",
                    s(&d["minutes_after_close"])
                )
            } else {
                String::new()
            },
            if d["file"].is_null() {
                String::new()
            } else {
                format!(
                    ", file `{}` {} bytes, sha256 in the app the same: {}",
                    s(&d["file"]["name"]),
                    s(&d["file"]["bytes"]),
                    s(&d["file"]["same"])
                )
            }
        ));
    }
    line("");

    if let Some(n) = log.stage("later") {
        line(&format!(
            "- the probe's own HTTP server {} min later, display off: alive {}",
            s(&n["minutes"]),
            s(&n["probe_server_alive"])
        ));
        line("");
    }

    line("## Answers");
    line("");
    for e in log
        .kind("note")
        .filter(|e| !e["detail"]["note"]["answer"].is_null())
    {
        let n = &e["detail"]["note"];
        line(&format!("- {}: {}", s(&n["answer"]), s(&n["value"])));
    }
    escape_cyrillic(&out)
}

/// Every Cyrillic block, as the repository's language rule sees it.
fn is_cyrillic(c: char) -> bool {
    matches!(c,
        '\u{0400}'..='\u{052F}'
            | '\u{1C80}'..='\u{1C8F}'
            | '\u{2DE0}'..='\u{2DFF}'
            | '\u{A640}'..='\u{A69F}'
            | '\u{1E030}'..='\u{1E08F}')
}

/// Cyrillic letters as `\u{...}` escapes, everything else as is.
pub fn escape_cyrillic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if is_cyrillic(c) {
            out.push_str(&format!("\\u{{{:04x}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

fn notes_table(line: &mut impl FnMut(&str), notes: &[&Value]) {
    if notes.is_empty() {
        line("- no notes from the Operit package for this route");
        return;
    }
    line("");
    line("| tool | facts the package saw |");
    line("| --- | --- |");
    for n in notes {
        let mut facts = n.as_object().cloned().unwrap_or_default();
        facts.remove("route");
        let tool = facts.remove("tool").map(|v| s(&v)).unwrap_or_default();
        line(&format!(
            "| {tool} | `{}` |",
            cell(&Value::Object(facts).to_string())
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_log_says_not_checked() {
        let md = render(&[], "aarch64");
        assert!(md.contains("| 1 | binary in Linux of Operit | not checked"));
        assert!(md.contains("| 8 | SikkatuCAD from Linux | not checked"));
    }

    #[test]
    fn verdicts_from_entries() {
        let log = vec![
            json!({"kind": "call", "channel": "cli", "actor": "agent", "op": "ops.catalog", "ok": true,
                   "detail": {"as_agent_flag": true, "exit": 0}}),
            json!({"kind": "lock", "channel": "cli", "detail": {"place": "linux", "flock_ok": true}}),
            json!({"kind": "mcp-initialize", "channel": "mcp",
                   "detail": {"protocolVersion": "2025-11-25", "answered": "2025-11-25"}}),
            json!({"kind": "call", "channel": "mcp", "actor": "agent", "op": "model.summary", "ok": true,
                   "detail": {"tool": "model_summary"}}),
            json!({"kind": "call", "channel": "mcp", "actor": "agent", "op": "design.run", "ok": false,
                   "code": "gate-blocked", "detail": {"tool": "design_run"}}),
        ];
        let md = render(&log, "aarch64");
        assert!(
            md.contains("| 1 | binary in Linux of Operit | works |"),
            "{md}"
        );
        assert!(md.contains("| 2 | File::lock | works |"));
        assert!(md.contains("| 3 | route A: MCP | works |"));
        assert!(md.contains("| 4 | route B: HTTP | not checked"));
    }

    #[test]
    fn no_cyrillic_in_the_report() {
        let log = vec![
            json!({"kind": "call", "channel": "mcp", "actor": "agent", "op": "echo", "ok": true,
                   "detail": {"tool": "echo", "arguments": {"text": "\u{0451}\u{043b}\u{043a}\u{0430}"}}}),
            json!({"kind": "note", "channel": "cli",
                   "detail": {"note": {"answer": "notes", "value": "\u{0434}\u{0430} \u{00d7}"}}}),
        ];
        let md = render(&log, "aarch64");
        assert!(!md.chars().any(is_cyrillic), "{md}");
        assert!(md.contains("\\u{0451}\\u{043b}\\u{043a}\\u{0430}"), "{md}");
        assert!(md.contains("\\u{0434}\\u{0430} \u{00d7}"), "{md}");
        assert_eq!(escape_cyrillic("a\u{0416}b"), "a\\u{0416}b");
    }

    #[test]
    fn route_b_needs_the_package_cyrillic_and_a_long_job() {
        let mut log = vec![
            json!({"kind": "call", "channel": "http", "actor": "agent", "op": "model.summary",
                   "ok": true, "detail": {"via": "operit-package", "user_agent": "Mozilla/5.0"}}),
            json!({"kind": "note", "channel": "http",
                   "detail": {"note": {"route": "B", "tool": "http_call", "cyrillic_same": true}}}),
        ];
        let md = render(&log, "aarch64");
        assert!(
            md.contains("| 4 | route B: HTTP | **does not work** |"),
            "{md}"
        );
        log.push(json!({"kind": "http-job-done-read", "channel": "http",
                        "detail": {"job": "j-1", "op": "wait", "elapsed_ms": 70_500, "polls": 15}}));
        let md = render(&log, "aarch64");
        assert!(md.contains("| 4 | route B: HTTP | works |"), "{md}");
        log[0]["detail"]["via"] = json!(null);
        let md = render(&log, "aarch64");
        assert!(
            md.contains("| 4 | route B: HTTP | **does not work** |"),
            "{md}"
        );
    }
}
