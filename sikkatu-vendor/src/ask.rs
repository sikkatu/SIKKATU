// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the language model is asked about a document, and what is made of its answers. It is asked
//! where things stand, never what they are: which tables are of which part (`vendor-index`), what
//! the rows and columns of a table are (`vendor-tables-a`, and in other words `vendor-tables-b`),
//! which line of the text says a rule (`vendor-text`). A name it makes up is of nothing and falls
//! out; a number it cannot make up, since it gives none.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use sikkatu_brief::pdf::{found, found_across_loosely};
use sikkatu_llm::{
    sanitize_external_text, schema_of, LlmError, Message, Problem, Prompt, Request, TaskClass,
};
use sikkatu_model::lang::{with, Lang};

use crate::doc::Doc;
use crate::groups::{table_id, Group};
use crate::kinds::{Field, Kind, Part, Type};
use crate::matrix::titled;
use crate::names::names;
use crate::printed::{clean, numbers, Found};
use crate::read::{Reader, Said, Use};
use crate::sheet::{By, Pick, Reading, Sheet};
use crate::take::{cut, value};
use crate::words;

const INDEX: &str = include_str!("../../data/prompts/vendor-index.md");
const TABLES_A: &str = include_str!("../../data/prompts/vendor-tables-a.md");
const TABLES_B: &str = include_str!("../../data/prompts/vendor-tables-b.md");
const TEXT: &str = include_str!("../../data/prompts/vendor-text.md");

/// The limit of an answer; a model that thinks first has room for it.
const MAX_TOKENS: u32 = 16_000;
/// How much of tables goes into one question.
const ASK_CHARS: usize = 9_000;
const ASK_GROUPS: usize = 8;
/// The lines of the beginning of a document that are shown, and of the lists of its tables.
const HEAD: usize = 24;
const LISTED: usize = 160;
/// The lines shown for a field the text says, and the letters of each.
const LINES: usize = 7;
const LINE: usize = 260;
/// The numbers of a line that are looked at.
const COUNTED: usize = 12;

/// What the document is, and which of its tables are of which part.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Index {
    pub maker: String,
    pub series: String,
    #[serde(default)]
    pub edition: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub parts: Vec<PartGroups>,
}

/// The groups of tables of a part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartGroups {
    pub part: String,
    pub groups: Vec<String>,
}

/// What the rows and columns of some groups of tables are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub groups: Vec<GroupNamed>,
}

/// One group, named for one part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroupNamed {
    pub group: String,
    pub part: String,
    #[serde(default)]
    pub records: Option<By>,
    /// `r5 cooling_kw`, `c2 liquid_mm`, `r7 after_first_more_m 2`.
    #[serde(default)]
    pub fields: Vec<String>,
    /// `place=main`, `t12 place=main`.
    #[serde(default)]
    pub all: Vec<String>,
}

/// Which line says which rule: `l5 tank_pipe_max_m 1`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    pub facts: Vec<String>,
}

/// A line of the text that may say a rule.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub page: u32,
    /// The line of its page it begins with.
    pub line: usize,
    /// It with those that end its sentence.
    pub text: String,
}

fn template(text: &str, vars: &[(&str, &str)], schema: Json) -> Result<Request, LlmError> {
    let prompt = Prompt::parse(text)?;
    let filled = prompt.render(vars);
    let (system, user) = filled.split_once("\n--- user ---\n").ok_or_else(|| {
        LlmError::unavailable("prompt template: no '--- user ---' line".to_string())
    })?;
    Ok(Request {
        task: TaskClass::Vendor,
        prompt_id: prompt.id.clone(),
        prompt_version: prompt.version,
        system: system.trim_end().to_string(),
        messages: vec![Message::user_with(user.trim_end(), Vec::new())],
        schema: Some(schema),
        temperature: 0.0,
        max_tokens: MAX_TOKENS,
    })
}

fn data(id: &str, text: &str) -> String {
    // What reads as an order to the model is marked, and what a document prints does not close
    // the block it stands in.
    let line = |l: &str| {
        sanitize_external_text(l)
            .0
            .replace("</data", "< /data")
            .replace("<data", "< data")
    };
    let text: Vec<String> = text.lines().map(line).collect();
    format!(
        "<data source=\"document\" id=\"{id}\">\n{}\n</data>",
        text.join("\n")
    )
}

/// The lines of a document that read as orders to a language model, with their pages: the user is
/// told of them.
pub fn flagged(doc: &Doc) -> Vec<(u32, String)> {
    let of = |p: &sikkatu_brief::pdf::Page| {
        let bad = |l: &&String| !sanitize_external_text(l).1.is_empty();
        p.lines
            .iter()
            .filter(bad)
            .map(|l| (p.number, cut(l, 160)))
            .collect::<Vec<_>>()
    };
    doc.pages.iter().flat_map(of).collect()
}

/// A field as the question names it: `cooling_kw`, what it is, its unit, what is said of it, in the
/// language of the project.
fn field_line(name: &str, f: &Field) -> String {
    let n = names();
    let mut out = format!("{name} \u{2014} {}", n.field(name));
    let unit = n.unit(f);
    if !unit.is_empty() {
        out += &format!(", {unit}");
    }
    if !f.hint.is_empty() {
        out += &format!("; {}", f.hint);
    }
    if !f.choices.is_empty() {
        let all: Vec<String> = f
            .choices
            .iter()
            .map(|(c, _)| format!("{c} ({})", n.choice(c)))
            .collect();
        out += &format!(": {}", all.join(", "));
    }
    out
}

/// The parts with their fields; the second reader has them from the other end.
fn fields(kind: Kind, parts: &BTreeSet<String>, turned: bool) -> String {
    let mut out: Vec<String> = Vec::new();
    for (name, part) in kind.spec().parts.iter().filter(|(n, _)| parts.contains(*n)) {
        let mut lines: Vec<String> = part
            .fields
            .iter()
            .filter(|(_, f)| !f.text)
            .map(|(n, f)| field_line(n, f))
            .collect();
        if turned {
            lines.reverse();
        }
        out.push(format!("[{name}] {}\n{}", part.hint, lines.join("\n")));
    }
    if turned {
        out.reverse();
    }
    out.join("\n\n")
}

/// The question what the document is and which of its tables are of which part.
pub fn index_request(kind: Kind, doc: &Doc, groups: &[Group]) -> Result<Request, LlmError> {
    with(Lang::Ru, || {
        let own = kind.spec().parts.iter().filter(|(_, p)| p.of_tables());
        let parts: Vec<String> = own
            .map(|(n, p)| format!("- {n} \u{2014} {}", p.hint))
            .collect();
        let head: Vec<&String> = doc
            .pages
            .iter()
            .take(3)
            .flat_map(|p| p.lines.iter().take(HEAD))
            .collect();
        let head: Vec<String> = head
            .into_iter()
            .take(2 * HEAD)
            .map(|l| cut(l, 120))
            .collect();
        let tables: Vec<String> = groups.iter().take(LISTED).map(|g| g.listed(doc)).collect();
        template(
            INDEX,
            &[
                ("kind", &format!("{} ({})", kind.spec().hint, kind)),
                ("parts", &parts.join("\n")),
                ("head", &data("head", &head.join("\n"))),
                ("tables", &data("tables", &tables.join("\n"))),
            ],
            schema_of::<Index>(),
        )
    })
}

/// The groups of a question about tables, as many as one question holds.
pub fn batches(doc: &Doc, groups: &[&Group]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut size = 0;
    for (i, g) in groups.iter().enumerate() {
        let own = g.shown(doc).chars().count();
        let room = out
            .last()
            .is_some_and(|b| b.len() < ASK_GROUPS && size + own <= ASK_CHARS);
        match out.last_mut().filter(|_| room) {
            Some(b) => {
                b.push(i);
                size += own;
            }
            None => {
                out.push(vec![i]);
                size = own;
            }
        }
    }
    out
}

/// The question what the rows and columns of `groups` are, for these parts.
pub fn tables_request(
    which: Reader,
    kind: Kind,
    doc: &Doc,
    groups: &[&Group],
    parts: &BTreeSet<String>,
) -> Result<Request, LlmError> {
    with(Lang::Ru, || {
        let again = which == Reader::Again;
        let shown = |g: &&Group| data(&g.id, &g.shown(doc));
        let mut blocks: Vec<String> = groups.iter().map(shown).collect();
        if again {
            blocks.reverse();
        }
        template(
            if again { TABLES_B } else { TABLES_A },
            &[
                ("fields", &fields(kind, parts, again)),
                ("groups", &blocks.join("\n\n")),
            ],
            schema_of::<Named>(),
        )
    })
}

/// The fields a kind has in the text, with their parts.
fn of_text(kind: Kind) -> Vec<(&'static str, &'static str, &'static Field)> {
    let of = |(part, p): (&'static str, &'static Part)| {
        p.fields
            .iter()
            .filter(|(_, f)| f.text)
            .map(move |(n, f)| (part, n, f))
    };
    kind.spec().parts.iter().flat_map(of).collect()
}

/// The lines of a document that may say what a kind has in the text.
pub fn lines(kind: Kind, doc: &Doc) -> Vec<Line> {
    let fields = of_text(kind);
    let mut picked: BTreeMap<(u32, usize), Line> = BTreeMap::new();
    for (_, _, f) in &fields {
        let mut of_field: Vec<(usize, Line)> = Vec::new();
        for page in &doc.pages {
            for i in 0..page.lines.len() {
                if doc.in_table(page.number, i) {
                    continue;
                }
                let own = clean(&page.lines[i]);
                let hits = f.words.hits(&own.to_lowercase());
                // The contents have the words of every rule.
                if hits == 0 || own.contains("....") {
                    continue;
                }
                // The sentence it begins.
                let mut text = own;
                for next in page.lines[i + 1..].iter().take(2) {
                    if text.ends_with('.') || text.chars().count() > LINE {
                        break;
                    }
                    text = format!("{text} {}", clean(next));
                }
                let text = cut(&text, LINE);
                let low = text.to_lowercase();
                let hits = f.words.hits(&low);
                let enough = hits > 1 || f.words.whole(&low);
                // A line without a number the field can be says nothing of it.
                let says = |nth: usize| words::told(f, &text, nth, doc.mark).is_some();
                if enough && (1..=COUNTED).any(says) {
                    let line = Line {
                        page: page.number,
                        line: i,
                        text,
                    };
                    of_field.push((hits, line));
                }
            }
        }
        of_field.sort_by_key(|(hits, l)| (std::cmp::Reverse(*hits), l.page, l.line));
        for (_, l) in of_field.into_iter().take(LINES) {
            picked.insert((l.page, l.line), l);
        }
    }
    picked.into_values().collect()
}

/// The numbers of a line as they are counted in the question.
fn counted(text: &str, mark: char) -> Vec<(Found, String)> {
    let shown = |n: &Found| {
        let rest: String = text[n.from..].chars().take(14).collect();
        rest.trim().to_string()
    };
    numbers(text, mark)
        .into_iter()
        .map(|n| {
            let s = shown(&n);
            (n, s)
        })
        .collect()
}

/// The question which line says which rule; none when the kind has none or no line may.
pub fn text_request(kind: Kind, doc: &Doc, lines: &[Line]) -> Result<Option<Request>, LlmError> {
    let fields = of_text(kind);
    if fields.is_empty() || lines.is_empty() {
        return Ok(None);
    }
    with(Lang::Ru, || {
        let names: Vec<String> = fields.iter().map(|(_, n, f)| field_line(n, f)).collect();
        let line = |(i, l): (usize, &Line)| {
            let all = counted(&l.text, doc.mark);
            let all: Vec<String> = all
                .iter()
                .enumerate()
                .map(|(k, (_, s))| format!("{}) {s}", k + 1))
                .collect();
            format!("l{} | {} | {} | {}", i + 1, l.page, l.text, all.join(", "))
        };
        let shown: Vec<String> = lines.iter().enumerate().map(line).collect();
        let vars = [
            ("fields", &names.join("\n")[..]),
            ("lines", &data("lines", &shown.join("\n"))),
        ];
        template(TEXT, &vars, schema_of::<Facts>()).map(Some)
    })
}

// ---------------------------------------------------------------- the answers

/// Puts right what is wrong with the form of an answer and not with what it says.
pub fn mend(v: &mut Json) {
    match v {
        Json::Object(o) => o.values_mut().for_each(mend),
        Json::Array(all) => all.iter_mut().for_each(mend),
        Json::String(s) => {
            let t = s.trim();
            // `r5: cooling_kw`, `r5=cooling_kw`, `R5 - cooling_kw`.
            let place = t.starts_with(['r', 'c', 'l', 'R', 'C', 'L'])
                && t[1..].starts_with(|c: char| c.is_ascii_digit());
            if place {
                let end = t[1..]
                    .find(|c: char| !c.is_ascii_digit())
                    .map_or(t.len(), |i| i + 1);
                let rest =
                    t[end..].trim_start_matches(|c: char| " :=-\u{2013}\u{2014}|".contains(c));
                let rest = rest.replace([':', '|'], " ");
                *s = format!(
                    "{} {}",
                    t[..end].to_lowercase(),
                    rest.split_whitespace().collect::<Vec<_>>().join(" ")
                );
            }
        }
        _ => {}
    }
}

/// What makes an answer about the document none.
pub fn index_problems(v: &Json, groups: &[Group]) -> Vec<Problem> {
    let mut out = Vec::new();
    for name in ["maker", "series"] {
        let word = v
            .get(name)
            .and_then(Json::as_str)
            .unwrap_or_default()
            .trim();
        if word.is_empty() || word.chars().count() > 80 {
            out.push(Problem::new(
                format!("/{name}"),
                "a short name, as the document prints it",
            ));
        }
    }
    let parts = v
        .get("parts")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let known = |id: &Json| {
        id.as_str()
            .is_some_and(|id| groups.iter().any(|g| g.id == id))
    };
    let named = |p: &Json| {
        p.get("groups")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let all: Vec<Json> = parts.iter().flat_map(named).collect();
    if !all.is_empty() && !all.iter().any(known) {
        out.push(Problem::new(
            "/parts",
            "groups are named g1, g2, as in the list",
        ));
    }
    out
}

/// What makes an answer about tables none.
pub fn tables_problems(v: &Json, groups: &[&Group]) -> Vec<Problem> {
    let all = v
        .get("groups")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let known = |g: &Json| {
        let id = g.get("group").and_then(Json::as_str);
        groups.iter().any(|g| Some(&g.id[..]) == id)
    };
    match all.iter().any(known) {
        true => Vec::new(),
        false => vec![Problem::new(
            "/groups",
            "a record about every group of the question",
        )],
    }
}

/// `text` as it stands in the document, when it does.
fn printed(doc: &Doc, text: &Option<String>) -> Option<(String, u32)> {
    let t = text.as_ref().map(|t| t.trim()).filter(|t| !t.is_empty())?;
    let has =
        |p: &&sikkatu_brief::pdf::Page| found(&p.lines, t) || found_across_loosely(&p.lines, t);
    doc.pages.iter().find(has).map(|p| (cut(t, 80), p.number))
}

impl Index {
    /// The edition, when the document prints it.
    pub fn edition(&self, doc: &Doc) -> Option<String> {
        printed(doc, &self.edition).map(|(t, _)| t)
    }

    /// The model, when the document prints it, with its page.
    pub fn model(&self, doc: &Doc) -> Option<(String, u32)> {
        printed(doc, &self.model)
    }

    /// Whether the group is named for the part.
    pub fn has(&self, part: &str, group: &str) -> bool {
        self.parts
            .iter()
            .any(|p| p.part == part && p.groups.iter().any(|g| g == group))
    }
}

/// What a reading says of a group: whether it was looked at, and for which parts it is.
#[derive(Clone, Debug, Default)]
pub struct Answers {
    pub all: Vec<GroupNamed>,
    /// The groups the question was about.
    pub asked: BTreeSet<String>,
}

impl Answers {
    /// Whether the reader has looked at the group and says it is not of the part.
    pub fn denies(&self, part: &str, group: &str) -> bool {
        let said = self.all.iter().filter(|g| g.group == group);
        self.asked.contains(group)
            && said.clone().next().is_some()
            && !said.into_iter().any(|g| g.part == part)
    }

    /// The tables of the document as the reader has named them.
    pub fn uses(&self, kind: Kind, doc: &Doc, groups: &[Group]) -> Vec<Use> {
        let mut out: Vec<Use> = Vec::new();
        for said in &self.all {
            let group = groups.iter().find(|g| g.id == said.group);
            let part = kind.spec().parts.get(&said.part).filter(|p| p.of_tables());
            let (Some(group), Some(part)) = (group, part) else {
                continue;
            };
            for grid in &group.grids {
                if let Some(reading) = reading(said, part, doc, group, *grid) {
                    let one = Use {
                        grid: *grid,
                        reading,
                    };
                    if !out.contains(&one) {
                        out.push(one);
                    }
                }
            }
        }
        out.sort_by(|a, b| (&a.reading.part, a.grid).cmp(&(&b.reading.part, b.grid)));
        out
    }
}

/// `r5 cooling_kw 2`: whether it is a row, its number from 0, the field, which number.
fn place(text: &str) -> Option<(bool, usize, &str, Option<usize>)> {
    let mut words = text.split_whitespace();
    let (at, field) = (words.next()?, words.next()?);
    let row = at.starts_with('r');
    let line = at.get(1..)?.parse::<usize>().ok()?.checked_sub(1)?;
    let nth = words
        .next()
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=20).contains(n));
    Some((row, line, field, nth))
}

/// What is said of a group as the reading of one of its tables.
fn reading(
    said: &GroupNamed,
    part: &Part,
    doc: &Doc,
    group: &Group,
    grid: usize,
) -> Option<Reading> {
    let shown = &doc.grids[group.main];
    let places: Vec<(bool, usize, &str, Option<usize>)> =
        said.fields.iter().filter_map(|t| place(t)).collect();
    let by = match said.records {
        _ if part.matrix => By::Matrix,
        Some(By::Matrix) | None => {
            let rows = places.iter().filter(|p| p.0).count();
            if rows * 2 > places.len() {
                By::Columns
            } else {
                By::Rows
            }
        }
        Some(by) => by,
    };
    let known = |field: &str| {
        let (name, sub) = field
            .split_once('.')
            .map_or((field, None), |(n, s)| (n, Some(s)));
        part.fields
            .get(name)
            .filter(|f| !f.text && (sub.is_none() || [Type::Range, Type::Sizes].contains(&f.kind)))
    };
    let mut picks: Vec<Pick> = Vec::new();
    for (row, line, field, nth) in places {
        let Some(f) = known(field) else {
            continue;
        };
        let fits = match by {
            By::Columns => row,
            By::Rows => !row,
            By::Matrix => row == (f.kind == Type::Air),
        };
        if fits && line < if row { shown.rows } else { shown.columns } {
            picks.push(Pick {
                line,
                field: field.to_string(),
                nth: nth.filter(|n| *n > 1),
            });
        }
    }
    if by == By::Matrix {
        picks = repeated(part, shown, picks);
    }
    let picks = group.moved(doc, grid, by, &picks);
    if picks.is_empty() {
        return None;
    }
    // What the model says of the whole table, or of this one; what it leaves out the title tells.
    let mut all: Vec<(String, String)> = Vec::new();
    let id = table_id(grid);
    for own in [true, false] {
        for text in &said.all {
            let (table, rest) = match text.trim().split_once(' ') {
                Some((t, rest)) if t.starts_with('t') && t[1..].parse::<usize>().is_ok() => {
                    (Some(t), rest)
                }
                _ => (None, text.trim()),
            };
            let Some((field, v)) = rest.split_once('=') else {
                continue;
            };
            let (field, v) = (field.trim(), v.trim());
            let choice = part
                .fields
                .get(field)
                .is_some_and(|f| f.choices.iter().any(|(c, _)| c == v));
            let mine = if own {
                table == Some(&id[..])
            } else {
                table.is_none()
            };
            if mine && choice && !all.iter().any(|(f, _)| f == field) {
                all.push((field.to_string(), v.to_string()));
            }
        }
    }
    let place = doc.place(grid);
    let more = match by {
        By::Matrix => titled(part, &picks, &place.grid.title, doc.mark),
        _ => words::constants(part, &place, &picks),
    };
    for (field, v) in more {
        if !all.iter().any(|(f, _)| *f == field) {
            all.push((field, v));
        }
    }
    Some(Reading {
        part: said.part.clone(),
        by,
        picks,
        all,
    })
}

/// The columns of numbers that repeat those the model has named: `TC | PI | TC | PI`.
fn repeated(part: &Part, grid: &sikkatu_brief::grids::Grid, picks: Vec<Pick>) -> Vec<Pick> {
    let sheet = Sheet::of(grid);
    let is = |p: &&Pick, kind: Type| part.fields.get(&p.field).is_some_and(|f| f.kind == kind);
    let Some(air) = picks.iter().find(|p| is(p, Type::Air)).map(|p| p.line) else {
        return picks;
    };
    let head = |c: usize| -> String {
        let under = (air + 1..sheet.top).map(|r| clean(grid.text(r, c)).to_lowercase());
        under
            .filter(|t| t.chars().any(char::is_alphabetic))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let cells: Vec<Pick> = picks
        .iter()
        .filter(|p| is(p, Type::Cells))
        .cloned()
        .collect();
    let first = cells.iter().map(|p| p.line).min().unwrap_or(grid.columns);
    let mut out: Vec<Pick> = picks.into_iter().filter(|p| !is(&p, Type::Cells)).collect();
    for c in first..grid.columns {
        let named = cells
            .iter()
            .find(|p| p.line == c)
            .or_else(|| cells.iter().find(|p| head(p.line) == head(c)));
        out.extend(named.map(|p| Pick {
            line: c,
            ..p.clone()
        }));
    }
    out
}

/// What the text says as the model has shown it.
pub fn said(kind: Kind, doc: &Doc, lines: &[Line], facts: &Facts) -> Vec<Said> {
    let fields = of_text(kind);
    let mut out: Vec<Said> = Vec::new();
    for fact in &facts.facts {
        let mut words = fact.split_whitespace();
        let (Some(at), Some(name)) = (words.next(), words.next()) else {
            continue;
        };
        let nth = words
            .next()
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(1);
        let line = at
            .get(1..)
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| lines.get(n.checked_sub(1)?));
        let field = fields.iter().find(|(_, n, _)| *n == name);
        let (Some(line), Some((part, _, f))) = (line, field) else {
            continue;
        };
        let twice = out.iter().any(|s| s.part == *part && s.field == name);
        let Some(v) = words::told(f, &line.text, nth, doc.mark).filter(|_| !twice) else {
            continue;
        };
        let src = format!("{}:{}:text", doc.id, line.page);
        let quote = doc.page(line.page).map_or("", |p| &p.lines[line.line]);
        out.push(Said {
            part: part.to_string(),
            field: name.to_string(),
            value: value(v, &src, quote, None),
            alone: false,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_place_is_a_row_or_a_column_and_a_field() {
        assert_eq!(place("r5 cooling_kw"), Some((true, 4, "cooling_kw", None)));
        assert_eq!(
            place("c12 water_c.min 2"),
            Some((false, 11, "water_c.min", Some(2)))
        );
        assert_eq!(place("r0 cooling_kw"), None);
        assert_eq!(place("cooling_kw"), None);
        let mut v = json!({"groups": [{"group": "g1", "fields": ["R5: cooling_kw", "c2=mm", "r7 | after_first_more_m | 2"]}]});
        mend(&mut v);
        let want = json!(["r5 cooling_kw", "c2 mm", "r7 after_first_more_m 2"]);
        assert_eq!(v["groups"][0]["fields"], want);
        assert_eq!(v["groups"][0]["group"], "g1");
    }

    #[test]
    fn the_questions_are_whole() {
        for text in [INDEX, TABLES_A, TABLES_B, TEXT] {
            let p = Prompt::parse(text).unwrap();
            assert!(p.id.starts_with("vendor-"), "{}", p.id);
            assert!(p.body.contains("\n--- user ---\n"), "{}", p.id);
        }
        // Every field of a kind has its line, with its unit.
        let parts = Kind::VrfHydro
            .spec()
            .parts
            .names()
            .map(str::to_string)
            .collect();
        let shown = with(Lang::Ru, || fields(Kind::VrfHydro, &parts, false));
        assert!(shown.contains("water_m3h \u{2014}"), "{shown}");
        assert!(!shown.contains("tank_pipe_max_m"), "{shown}");
    }
}
