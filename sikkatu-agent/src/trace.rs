// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a trace says (PR 4.7), as `sikkatu trace summary` prints it: the events of
//! `trace/<session>.jsonl` ([`sikkatu_ops::trace`]) added up for a person. The operations
//! and the checks by their time, what the gates stopped, the requests to the model by the
//! class of their task with their tokens, and what was begun and never ended. The texts
//! are in `data/messages_<lang>.json`, object `trace`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sikkatu_llm::{spent_total, Config, Spent, Usage};
use sikkatu_model::lang::{list_sep, money, num};
use sikkatu_ops::reason_text;
use sikkatu_ops::trace::{read, sessions, Event, GateKind, Origin, Traced, Verdict};

use crate::texts::trace_text as text;

/// What the project has spent on the model over its whole life, not in one session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Total {
    /// Tokens in and out, by the answers the project keeps.
    pub spent: u64,
    /// `budget.tokens_per_project` of `inputs/local/llm.json`.
    pub limit: Option<u64>,
}

impl Total {
    /// The sum and the limit of the project `root`. A broken `llm.json` has no limit here:
    /// who asks the model reads what is wrong with it.
    pub fn of(root: &Path) -> Total {
        Total {
            spent: spent_total(root),
            limit: Config::load(root)
                .ok()
                .flatten()
                .and_then(|c| c.budget.tokens_per_project),
        }
    }
}

/// The summary of the session `session` of the project `root`; the error is what to tell the
/// user when it has no trace, with the sessions that have one.
pub fn of_project(root: &Path, session: &str) -> Result<String, String> {
    match read(root, session) {
        Ok(Some(events)) => Ok(summary(session, &events, Total::of(root))),
        Ok(None) => {
            let mut lines = vec![text("none", &[("session", session)])];
            let there = sessions(root);
            if !there.is_empty() {
                lines.push(text("there_are", &[("list", &there.join(list_sep()))]));
            }
            Err(lines.join("\n"))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// The time of the operations of one name.
#[derive(Default)]
struct Ops {
    n: u64,
    ms: f64,
    llm_ms: f64,
    longest: f64,
    /// The refusals by their code.
    refused: BTreeMap<String, u64>,
}

/// The requests of one class of tasks.
#[derive(Default)]
struct Requests {
    ms: f64,
    spent: Spent,
    profiles: BTreeSet<String>,
    /// The requests without a whole answer, by the word for why.
    failed: BTreeMap<String, u64>,
}

/// The time of one check over its runs.
#[derive(Default)]
struct Runs {
    n: u64,
    ms: f64,
}

/// The events added up.
#[derive(Default)]
struct Sums {
    ops: BTreeMap<String, Ops>,
    checks: BTreeMap<String, Runs>,
    suites: u64,
    /// What the gates said, in the order they said it first.
    gates: Vec<(String, u64)>,
    tasks: BTreeMap<String, Requests>,
    /// Answers served from the record.
    recorded: u64,
    /// What was begun and not ended: a line with its time.
    open: Vec<String>,
}

impl Sums {
    fn of(events: &[Traced]) -> Sums {
        let mut s = Sums::default();
        // The beginnings that have no end yet: the last one of a name (or a key) is ended
        // first, so that what was cut off long ago stays.
        let mut begun: Vec<&Traced> = Vec::new();
        for e in events {
            match &e.event {
                Event::Start { .. } | Event::Ask { .. } => begun.push(e),
                Event::Op {
                    op,
                    result,
                    ms,
                    llm_ms,
                    ..
                } => {
                    end(
                        &mut begun,
                        |b| matches!(b, Event::Start { op: o, .. } if o == op),
                    );
                    let o = s.ops.entry(op.clone()).or_default();
                    o.n += 1;
                    o.ms += ms;
                    o.llm_ms += llm_ms;
                    o.longest = o.longest.max(*ms);
                    if result != "ok" {
                        *o.refused.entry(result.clone()).or_default() += 1;
                    }
                }
                Event::Check { checks, .. } => {
                    s.suites += 1;
                    for (check, ms) in checks {
                        let c = s.checks.entry(check.clone()).or_default();
                        c.n += 1;
                        c.ms += ms;
                    }
                }
                Event::Gate {
                    op,
                    gate,
                    verdict,
                    reason,
                    codes,
                } => {
                    let said = match (verdict, gate) {
                        (Verdict::Confirmed, _) => text("gate_confirmed", &[]),
                        (_, GateKind::Checks) => {
                            text("gate_checks", &[("codes", &codes.join(list_sep()))])
                        }
                        (_, GateKind::Effect) => reason_text(reason),
                    };
                    let line = format!("{op} \u{2014} {said}");
                    match s.gates.iter_mut().find(|(l, _)| *l == line) {
                        Some((_, n)) => *n += 1,
                        None => s.gates.push((line, 1)),
                    }
                }
                Event::Llm {
                    key,
                    task,
                    profile,
                    from,
                    input_tokens,
                    output_tokens,
                    result,
                    ms,
                    ..
                } => {
                    end(
                        &mut begun,
                        |b| matches!(b, Event::Ask { key: k, .. } if k == key),
                    );
                    if *from == Origin::Record && result == "ok" {
                        s.recorded += 1;
                        continue;
                    }
                    let t = s.tasks.entry(task.clone()).or_default();
                    if *from == Origin::Profile {
                        t.ms += ms;
                        t.spent.add(Usage {
                            input_tokens: *input_tokens,
                            output_tokens: *output_tokens,
                        });
                    }
                    if !profile.is_empty() {
                        t.profiles.insert(profile.clone());
                    }
                    if result != "ok" {
                        *t.failed.entry(result.clone()).or_default() += 1;
                    }
                }
            }
        }
        for b in begun {
            let at = &clock_text(b.ts.as_str());
            match &b.event {
                Event::Start { op, .. } => {
                    s.open.push(text("open_op", &[("op", op), ("at", at)]));
                }
                Event::Ask { task, profile, .. } => s.open.push(text(
                    "open_ask",
                    &[("task", &task_name(task)), ("profile", profile), ("at", at)],
                )),
                _ => {}
            }
        }
        s
    }
}

/// Ends the last beginning `which` finds.
fn end(begun: &mut Vec<&Traced>, which: impl Fn(&Event) -> bool) {
    if let Some(i) = begun.iter().rposition(|b| which(&b.event)) {
        begun.remove(i);
    }
}

/// The summary of `events` of the session `session`, and what the project has spent in all
/// (left out while it has spent nothing and has no limit), in the language of the call.
pub fn summary(session: &str, events: &[Traced], total: Total) -> String {
    let mut out: Vec<String> = Vec::new();
    match (events.first(), events.last()) {
        (Some(a), Some(b)) => out.push(text(
            "head",
            &[
                ("session", session),
                ("from", &clock_text(a.ts.as_str())),
                ("to", &clock_text(b.ts.as_str())),
            ],
        )),
        _ => out.push(text("empty", &[("session", session)])),
    }
    let s = Sums::of(events);
    ops_lines(&s, &mut out);
    if !s.gates.is_empty() {
        out.push(text("gates", &[]));
        out.extend(s.gates.iter().map(|(l, n)| format!("  {}", times(l, *n))));
    }
    check_lines(&s, &mut out);
    model_lines(&s, &mut out);
    if !s.open.is_empty() {
        out.push(text("open", &[]));
        out.extend(s.open.iter().map(|l| format!("  {l}")));
    }
    let spent = tokens(total.spent);
    match total.limit {
        Some(limit) => out.push(text(
            "spent_of",
            &[("spent", &spent), ("limit", &tokens(limit))],
        )),
        None if total.spent > 0 => out.push(text("spent", &[("spent", &spent)])),
        None => {}
    }
    out.push(String::new());
    out.join("\n")
}

fn ops_lines(s: &Sums, out: &mut Vec<String>) {
    if s.ops.is_empty() {
        return;
    }
    let (mut n, mut ms, mut llm_ms, mut refused) = (0, 0.0, 0.0, 0);
    for o in s.ops.values() {
        n += o.n;
        ms += o.ms;
        llm_ms += o.llm_ms;
        refused += o.refused.values().sum::<u64>();
    }
    let mut parts = vec![time(ms)];
    if llm_ms > 0.0 {
        parts.push(text("of_model", &[("time", &time(llm_ms))]));
    }
    if refused > 0 {
        parts.push(text("refused", &[("n", &refused.to_string())]));
    }
    out.push(section(text("ops", &[("n", &n.to_string())]), &parts));
    for (name, o) in by_time(&s.ops, |o| o.ms) {
        let mut parts = vec![time(o.ms)];
        if o.llm_ms > 0.0 {
            parts.push(text("of_model", &[("time", &time(o.llm_ms))]));
        }
        if o.n > 1 {
            parts.push(text("longest", &[("time", &time(o.longest))]));
        }
        if !o.refused.is_empty() {
            let n: u64 = o.refused.values().sum();
            parts.push(text(
                "refused_codes",
                &[("n", &n.to_string()), ("codes", &counted(&o.refused))],
            ));
        }
        out.push(line(&times(name, o.n), &parts));
    }
}

/// The checks that took at least a hundredth of the time of all; the rest in one line.
fn check_lines(s: &Sums, out: &mut Vec<String>) {
    if s.suites == 0 {
        return;
    }
    let all: f64 = s.checks.values().map(|c| c.ms).sum();
    out.push(section(
        text("checks", &[("n", &s.suites.to_string())]),
        &[time(all)],
    ));
    let (mut others, mut left) = (0u64, 0.0);
    for (name, c) in by_time(&s.checks, |c| c.ms) {
        if c.ms * 100.0 >= all {
            out.push(line(&times(name, c.n), &[time(c.ms)]));
        } else {
            others += 1;
            left += c.ms;
        }
    }
    if others > 0 {
        out.push(line(
            &text("others", &[("n", &others.to_string())]),
            &[time(left)],
        ));
    }
}

fn model_lines(s: &Sums, out: &mut Vec<String>) {
    if s.tasks.is_empty() {
        if s.recorded > 0 {
            out.push(text("model_recorded", &[("n", &s.recorded.to_string())]));
        }
        return;
    }
    let mut all = Spent::default();
    let mut ms = 0.0;
    for t in s.tasks.values() {
        all.join(t.spent);
        ms += t.ms;
    }
    let mut parts = vec![time(ms)];
    if all.total() > 0 {
        parts.push(text(
            "tokens_in_out",
            &[
                ("total", &tokens(all.total())),
                ("input", &tokens(all.input_tokens)),
                ("output", &tokens(all.output_tokens)),
            ],
        ));
    }
    let n = all.requests.to_string();
    out.push(section(text("model", &[("n", &n)]), &parts));
    for (task, t) in by_time(&s.tasks, |t| t.ms) {
        let mut parts = vec![time(t.ms)];
        if t.spent.total() > 0 {
            parts.push(text("tokens", &[("total", &tokens(t.spent.total()))]));
        }
        if !t.profiles.is_empty() {
            let names: Vec<&str> = t.profiles.iter().map(String::as_str).collect();
            parts.push(text("profiles", &[("list", &names.join(list_sep()))]));
        }
        if !t.failed.is_empty() {
            let n: u64 = t.failed.values().sum();
            let why = t
                .failed
                .iter()
                .map(|(w, n)| (word("result", w), *n))
                .collect();
            parts.push(text(
                "failed",
                &[("n", &n.to_string()), ("reasons", &counted(&why))],
            ));
        }
        out.push(line(&times(&task_name(task), t.spent.requests), &parts));
    }
    if s.recorded > 0 {
        let n = s.recorded.to_string();
        out.push(format!("  {}", text("recorded", &[("n", &n)])));
    }
}

/// The rows of `m`, those that took longest first, then by name.
fn by_time<T>(m: &BTreeMap<String, T>, ms: impl Fn(&T) -> f64) -> Vec<(&String, &T)> {
    let mut v: Vec<(&String, &T)> = m.iter().collect();
    v.sort_by(|a, b| ms(b.1).total_cmp(&ms(a.1)));
    v
}

/// The head of a part of the summary: its title and its sums.
fn section(title: String, parts: &[String]) -> String {
    text(
        "section",
        &[("title", &title), ("parts", &parts.join(&text("sep", &[])))],
    )
}

fn line(name: &str, parts: &[String]) -> String {
    format!("  {name} \u{2014} {}", parts.join(&text("sep", &[])))
}

/// `name`, with how many times when it is more than one.
fn times(name: &str, n: u64) -> String {
    if n > 1 {
        format!("{name} \u{d7}{n}")
    } else {
        name.to_string()
    }
}

fn counted(m: &BTreeMap<String, u64>) -> String {
    let all: Vec<String> = m.iter().map(|(name, n)| times(name, *n)).collect();
    all.join(list_sep())
}

/// The words of the text `kind_key`, or `key` itself when a later version wrote one without
/// a text here.
fn word(kind: &str, key: &str) -> String {
    let name = format!("{kind}_{key}");
    let t = text(&name, &[]);
    if t == name {
        key.to_string()
    } else {
        t
    }
}

/// A class of tasks in words, with its name in `route` after them.
fn task_name(task: &str) -> String {
    let words = word("task", task);
    if words == task {
        words
    } else {
        format!("{words} ({task})")
    }
}

fn tokens(n: u64) -> String {
    money(n as f64)
}

/// `2026-03-01T10:00:00Z` as `2026-03-01 10:00:00`.
fn clock_text(ts: &str) -> String {
    ts.trim_end_matches('Z').replacen('T', " ", 1)
}

/// A time in the unit a person reads it in: `4,2 ms`, `380 ms`, `36,6 s`, `3 min 5 s`,
/// `1 h 12 min`.
fn time(ms: f64) -> String {
    let whole = |x: f64| x.round() as u64;
    if ms < 10.0 {
        return text("time_ms", &[("n", &num(ms))]);
    }
    if whole(ms) < 1000 {
        return text("time_ms", &[("n", &whole(ms).to_string())]);
    }
    let s = whole(ms / 1000.0);
    if ms < 60_000.0 {
        return text("time_s", &[("n", &num(ms / 1000.0))]);
    }
    if s < 3600 {
        let (min, s) = ((s / 60).to_string(), (s % 60).to_string());
        return text("time_min", &[("min", &min), ("s", &s)]);
    }
    let min = s / 60;
    let (h, min) = ((min / 60).to_string(), (min % 60).to_string());
    text("time_h", &[("h", &h), ("min", &min)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use sikkatu_model::lang::{with, Lang};
    use sikkatu_model::Timestamp;
    use sikkatu_ops::Actor;

    fn at(second: u32, event: Event) -> Traced {
        let ts = Timestamp::parse(&format!("2026-03-01T10:00:{second:02}Z")).unwrap();
        Traced { ts, event }
    }

    fn start(op: &str) -> Event {
        Event::Start {
            op: op.into(),
            actor: Actor::Agent,
        }
    }

    fn ended(op: &str, ms: f64, result: &str) -> Event {
        Event::Op {
            op: op.into(),
            seq: None,
            actor: Actor::Agent,
            result: result.into(),
            ms,
            llm_ms: 0.0,
        }
    }

    #[test]
    fn a_time_is_written_in_the_unit_it_is_read_in() {
        with(Lang::En, || {
            for (ms, want) in [
                (0.0, "0 ms"),
                (4.24, "4.2 ms"),
                (380.4, "380 ms"),
                (999.6, "1 s"),
                (36_640.0, "36.6 s"),
                (59_960.0, "60 s"),
                (60_000.0, "1 min 0 s"),
                (185_400.0, "3 min 5 s"),
                (4_330_000.0, "1 h 12 min"),
            ] {
                assert_eq!(time(ms), want, "{ms}");
            }
        });
        with(Lang::Ru, || assert_eq!(time(4.24), "4,2 \u{43c}\u{441}"));
    }

    /// The operation cut off long ago stays open when the same one ends later; sums over
    /// one name say how many and the longest; a time under a hundredth of the checks goes
    /// into the last line.
    #[test]
    fn what_is_begun_and_not_ended_is_named() {
        let events = [
            at(1, start("plan.generate")),
            at(2, start("plan.generate")),
            at(5, ended("plan.generate", 3000.0, "ok")),
            at(6, start("verify.all")),
            at(
                6,
                Event::Check {
                    op: "verify.all".into(),
                    checks: [("plan", 200.0), ("brief", 0.5), ("schema", 1.0)]
                        .map(|(c, ms)| (c.to_string(), ms))
                        .into(),
                },
            ),
            at(6, ended("verify.all", 210.0, "ok")),
            at(7, ended("verify.all", 190.0, "ok")),
            at(8, ended("nothing.begun", 0.2, "bad-args")),
        ];
        let t = with(Lang::En, || summary("main", &events, Total::default()));
        assert_eq!(
            t,
            "Session main: from 2026-03-01 10:00:01 to 2026-03-01 10:00:08 (UTC).\n\
             Operations (4) \u{2014} 3.4 s, refused: 1:\n  \
             plan.generate \u{2014} 3 s\n  \
             verify.all \u{d7}2 \u{2014} 400 ms, the longest 210 ms\n  \
             nothing.begun \u{2014} 0.2 ms, refused: 1 (bad-args)\n\
             Checks (runs: 1) \u{2014} 202 ms:\n  \
             plan \u{2014} 200 ms\n  \
             the others (2) \u{2014} 1.5 ms\n\
             Not finished \u{2014} the program is still working or was stopped:\n  \
             plan.generate: started 2026-03-01 10:00:01\n"
        );
    }

    #[test]
    fn the_whole_project_is_told_with_its_limit() {
        let of = |spent, limit| {
            with(Lang::En, || summary("main", &[], Total { spent, limit }))
                .lines()
                .skip(1)
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(of(0, None), [""; 0]);
        assert_eq!(
            of(120_000, None),
            ["Tokens the project has spent in all: 120,000."]
        );
        assert_eq!(
            of(0, Some(3_000_000)),
            ["Tokens the project has spent in all: 0 of 3,000,000."]
        );
    }

    /// Only what went to a profile is a request with its time; what nobody was asked is said
    /// with its reason, and what the record served is counted by itself.
    #[test]
    fn a_request_nobody_was_asked_is_no_request() {
        let llm = |from, result: &str, input_tokens| Event::Llm {
            key: "k".into(),
            task: "chat".into(),
            profile: "fast".into(),
            model: "m".into(),
            from,
            input_tokens,
            output_tokens: 0,
            result: result.into(),
            ms: 1500.0,
        };
        let of = |events: Vec<Event>| {
            let events: Vec<Traced> = events.into_iter().map(|e| at(1, e)).collect();
            let text = with(Lang::En, || summary("main", &events, Total::default()));
            text.lines().skip(1).map(str::to_string).collect::<Vec<_>>()
        };
        assert_eq!(
            of(vec![
                llm(Origin::Profile, "ok", 700),
                llm(Origin::Record, "ok", 0),
                llm(Origin::Nobody, "budget", 0),
                llm(Origin::Nobody, "budget", 0),
            ]),
            [
                "Language model (requests: 1) \u{2014} 1.5 s, tokens: 700 (in requests 700, in \
                 answers 0):",
                "  replies of the dialogue (chat) \u{2014} 1.5 s, tokens: 700, profile fast, \
                 unanswered: 2 (the token limit of the project is used up \u{d7}2)",
                "  answers from the record, without a request: 1",
            ]
        );
        assert_eq!(
            of(vec![llm(Origin::Record, "ok", 0)]),
            ["Language model: answers from the record: 1, no requests."]
        );
    }

    /// Every word of the trace has its text: the classes of tasks and how a request ends.
    #[test]
    fn every_class_and_every_end_has_its_words() {
        for lang in Lang::ALL {
            with(lang, || {
                for c in sikkatu_llm::TaskClass::ALL {
                    assert_ne!(word("task", c.as_str()), c.as_str(), "{lang}");
                }
                for r in sikkatu_llm::OUTCOMES {
                    assert_ne!(word("result", r), r, "{lang}");
                }
            });
        }
        assert_eq!(task_name("vendor"), "vendor");
    }
}
