// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the tables of a site investigation report are (PR 6.9): the question about them, and its
//! answer carried over to every row.
//!
//! The program finds the tables of the text itself and has their cells ([`crate::tables`]). It
//! does not know which column is the plastic limit and whose borehole a table is of; that the
//! language model tells, and nothing else:
//!
//! * Tables with the same heading are of one kind ([`Kind`]). The model is shown the first of
//!   them, its columns one under another with what stands over each and a few of its values, and
//!   names the columns once for all the tables of the kind.
//! * What differs from table to table, the borehole and the way a pile is installed, stands over
//!   them. Of every table the model is shown those lines and told to say it.
//! * The answer ([`Named`]) is checked before it is believed ([`problems`]): as many names as
//!   columns, a unit the quantity has, numbers where a number belongs. What is wrong goes back
//!   to the model with the reason.
//! * Then every row becomes the line an answer written out by hand would have had
//!   ([`readings`]), its quote being the line of the page itself. From there on a report is
//!   compared and checked as before ([`crate::geology_read`]).
//!
//! Two readings are asked, as of the pages: a column named wrongly is wrong in every row, and
//! that they would not name alike. Where they do not, more answers come, and what most of them
//! say of each thing by itself stands ([`most`]).

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use sikkatu_llm::guard::{sanitize_external_text, without_brackets};
use sikkatu_llm::{LlmError, Message, Problem, Prompt, Request};

use crate::geology_ask::{
    install_of, kind_of as value_kind, mark_of, mend, param_of, section_fields, Part, MAX_TOKENS,
    TASK,
};
use crate::geology_data::{
    self, absent, borehole_key, factor, is_of_levels, labels_in, layer_id, layer_parts, mark_in,
    number, numbers_as_printed, safety_in, spt,
};
use crate::geology_depths::LEVEL;
use crate::geology_read::{in_runs, name_in, Answer, PageText, Reading, Which};
use crate::logs::{Log, SCALE};
use crate::pdf::{norm, numbers_in, Page};
use crate::tables::{self, Table};

/// The template of the first reading of the tables.
pub const PROMPT_A: &str = include_str!("../../data/prompts/geology-tables-a.md");
/// The template of the second one, worded otherwise.
pub const PROMPT_B: &str = include_str!("../../data/prompts/geology-tables-b.md");

/// Fewer rows than this in all the tables of a kind are no work to write out: they stay in the
/// text of their pages.
const ROWS_MIN: usize = 3;
/// Characters of one question about tables, and kinds of tables in it, at most.
const ASK_CHARS: usize = 9_000;
const ASK_KINDS: usize = 12;
/// So many values of a column are shown.
const SHOWN: usize = 3;
/// So many names of rows are shown, and characters of each: a table with more is on its feet.
const NAMES_MAX: usize = 40;
const NAME_CHARS: usize = 60;
/// So many lines over a table are shown, and characters of each.
const TITLES: usize = 4;
const TITLE_CHARS: usize = 100;

// ---------------------------------------------------------------- the answer of the model

/// What the columns of a kind of tables are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct KindLine {
    /// `K1`, `K2`, ...
    pub kind: String,
    /// The section its rows go to; `none` when nothing of it is wanted, `rows` when it is
    /// wanted and its columns do not tell what is in them.
    pub section: String,
    /// The field of each column in order; `-` for one that is not wanted. Of a turned table the
    /// field of each of its `rows`.
    #[serde(default)]
    pub columns: Vec<String>,
    /// Whether the table lies on its side, a quantity in each row.
    #[serde(default)]
    pub turned: bool,
    /// The field that stands over the columns of a turned table.
    #[serde(default)]
    pub heads: String,
    /// What is the same in every row, `field: value`: the units, and other fields.
    #[serde(default)]
    pub all: Vec<String>,
}

/// Whose some tables are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TableLine {
    /// `11.2`: the second table of page 11.
    pub tables: Vec<String>,
    #[serde(default)]
    pub borehole: String,
    #[serde(default)]
    pub install: String,
    /// The layer, when all of the table is of one.
    #[serde(default)]
    pub layer: String,
    /// The name of a cone penetration test.
    #[serde(default)]
    pub test: String,
}

/// Tables nothing was wanted of: the pages they are on, and what stands over their columns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unused {
    pub pages: String,
    pub heading: String,
}

/// The answer to a question about tables.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub kinds: Vec<KindLine>,
    #[serde(default)]
    pub tables: Vec<TableLine>,
}

// ---------------------------------------------------------------- the tables of a report

/// Tables with the same heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    /// Its tables, by their numbers in [`Tables::all`].
    pub tables: Vec<usize>,
    /// What stands over each of its columns.
    over: Vec<String>,
    /// The heading as the model sees it.
    head: Vec<String>,
    /// The names of its rows, when every row has one of its own: such a table may lie on its
    /// side, a quantity in each row.
    names: Vec<String>,
}

/// The tables of a report that a row at a time is no way to read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tables {
    pub all: Vec<Table>,
    pub kinds: Vec<Kind>,
    /// What stands over each table, the nearest line first.
    titles: Vec<Vec<String>>,
    /// The table before that each goes on from.
    goes_on: Vec<Option<usize>>,
    /// The logs of boreholes: what was found in one is a table among the others.
    pub logs: Vec<Log>,
}

/// The name a table has in a question.
fn name_of(t: &Table) -> String {
    format!("{}.{}", t.page, t.number)
}

/// The name of the kind `k`.
fn kind_name(k: usize) -> String {
    format!("K{}", k + 1)
}

/// A text of the report as a model may see it.
fn clean(text: &str) -> String {
    without_brackets(&sanitize_external_text(text).0)
}

/// Whether the column `c` of a table is one of numbers.
fn has_numbers(t: &Table, c: usize) -> bool {
    let is = |r: &&Vec<String>| {
        let first =
            r[c].trim_start_matches(['<', '>', '\u{2264}', '\u{2265}', '(', '+', '-', '\u{2212}']);
        first.starts_with(|c: char| c.is_ascii_digit())
    };
    t.rows.iter().filter(is).count() * 2 >= t.rows.len()
}

/// The columns of the numbers of a table with names of rows.
fn values_of(t: &Table) -> impl Iterator<Item = usize> + '_ {
    let first = (0..t.columns.len()).find(|c| has_numbers(t, *c));
    first.unwrap_or(t.columns.len())..t.columns.len()
}

/// The names of the rows of a table: the words before its first column of numbers. A cell with
/// nothing in it, where another of the row has words, is that of the row above.
fn names_of(t: &Table) -> Option<Vec<String>> {
    let first = (0..t.columns.len()).find(|c| has_numbers(t, *c))?;
    let mut above = vec![String::new(); first];
    let name = |r: &Vec<String>| -> String {
        let own = r[..first].iter().any(|c| !c.is_empty());
        for (c, cell) in r[..first].iter().enumerate().filter(|_| own) {
            if !cell.is_empty() {
                above[c].clone_from(cell);
                above[c + 1..].iter_mut().for_each(String::clear);
            }
        }
        let own = above.iter().filter(|c| own && !c.is_empty());
        own.cloned().collect::<Vec<_>>().join(" ")
    };
    let all: Vec<String> = t.rows.iter().map(name).collect();
    let each: BTreeSet<&String> = all.iter().collect();
    // The name of a borehole says that a row is one, and no quantity.
    let words = |n: &String| n.chars().any(char::is_alphabetic) && labels_in(n).is_empty();
    (each.len() == all.len() && all.iter().all(words)).then_some(all)
}

impl Tables {
    /// Finds the tables of `pages` and puts those with the same heading together. `shown` are
    /// the same pages as the model sees them, `often` the lines that most pages have.
    pub fn of(pages: &[Page], shown: &[PageText], often: &BTreeSet<String>) -> Tables {
        let mut all: Vec<Table> = Vec::new();
        let mut goes_on: Vec<Option<usize>> = Vec::new();
        // The tables of each kind, with their headings as printed and as parted by columns.
        let mut kinds: Vec<([BTreeSet<String>; 2], Vec<usize>)> = Vec::new();
        let mut logs: Vec<Log> = Vec::new();
        for p in pages {
            let (found, log) = tables::find_all(p);
            logs.extend(log);
            for (i, t) in found.into_iter().enumerate() {
                // Rows without a heading are of the table over them, or at the end of the page
                // before, when they stand in its columns.
                let near = |l: &&Table| l.page == p.number || (i == 0 && l.page + 1 == p.number);
                let bare = t.head.is_empty() || !t.is_headed();
                let of = all
                    .last()
                    .filter(|l| bare && near(l))
                    .and_then(|l| t.fitted(l));
                if let Some(t) = of {
                    let last = all.len() - 1;
                    let kind = kinds.iter_mut().find(|(_, of)| of.contains(&last));
                    kind.expect("a table is of a kind").1.push(all.len());
                    all.push(t);
                    goes_on.push(Some(last));
                    continue;
                }
                if !t.is_headed() {
                    continue;
                }
                let head: Vec<&str> = t.head.iter().map(|i| &p.lines[*i][..]).collect();
                let n = t.columns.len();
                let as_printed = format!("{n} {}", norm(&head.join(" ")));
                let by_columns = format!("{n} {}", norm(&t.heads.join("|")));
                let is = |(of, _): &([BTreeSet<String>; 2], Vec<usize>)| {
                    of[0].contains(&as_printed) || of[1].contains(&by_columns)
                };
                let of = match kinds.iter().position(is) {
                    Some(k) => &mut kinds[k],
                    None => {
                        kinds.push(Default::default());
                        kinds.last_mut().expect("just put there")
                    }
                };
                of.0[0].insert(as_printed);
                of.0[1].insert(by_columns);
                of.1.push(all.len());
                all.push(t);
                goes_on.push(None);
            }
        }
        // A few rows are written out as fast as they are named.
        let rows = |of: &Vec<usize>| of.iter().map(|t| all[*t].rows.len()).sum::<usize>();
        let kinds = kinds.into_iter().map(|(_, of)| of);
        let mut kinds: Vec<Vec<usize>> = kinds.filter(|of| rows(of) >= ROWS_MIN).collect();
        kinds.sort();
        let kept: BTreeSet<usize> = kinds.iter().flatten().copied().collect();
        let place: BTreeMap<usize, usize> = kept
            .iter()
            .enumerate()
            .map(|(new, old)| (*old, new))
            .collect();
        let mut out = Tables {
            logs,
            ..Tables::default()
        };
        for old in &kept {
            out.all.push(all[*old].clone());
            out.goes_on
                .push(goes_on[*old].and_then(|t| place.get(&t).copied()));
        }
        let page = |t: &Table| {
            let at = pages.iter().position(|p| p.number == t.page);
            at.expect("a table is of one of the pages")
        };
        for of in kinds {
            let of: Vec<usize> = of.iter().map(|t| place[t]).collect();
            let first = &out.all[of[0]];
            let p = page(first);
            let head = first.head.iter().map(|i| shown[p].shown[*i].clone());
            let mut names: Vec<String> = Vec::new();
            let of_log = out.log_of(first).is_some();
            let named: Option<Vec<_>> = of
                .iter()
                .map(|t| names_of(&out.all[*t]))
                .collect::<Option<_>>();
            let named = named.filter(|_| !of_log);
            for name in named.into_iter().flatten().flatten() {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            out.kinds.push(Kind {
                over: first.heads.iter().map(|t| clean(t)).collect(),
                head: head.collect(),
                names: if (2..=NAMES_MAX).contains(&names.len()) {
                    names
                } else {
                    Vec::new()
                },
                tables: of,
            });
        }
        out.titles = vec![Vec::new(); out.all.len()];
        for k in &out.kinds {
            // The lines over a table, and whether they are under the one before it.
            let over = |t: &usize| {
                let t = &out.all[*t];
                let of_page: Vec<&Table> = out.all.iter().filter(|o| o.page == t.page).collect();
                let lines = &pages[page(t)].lines;
                let taken = |i: &usize| {
                    of_page
                        .iter()
                        .any(|o| o.span().contains(i) || o.head.contains(i))
                };
                let before = of_page
                    .iter()
                    .filter(|o| o.number < t.number)
                    .map(|o| o.last);
                let before = before.max();
                let above = (0..t.head.first().map_or(t.lines[0], |h| *h)).rev();
                let above = above.filter(|i| !taken(i) && !often.contains(&lines[*i]));
                let of = above.map(|i| (norm(&lines[i]), before.is_none_or(|b| i > b), i));
                of.filter(|(text, _, _)| !text.is_empty())
                    .collect::<Vec<_>>()
            };
            let lines: Vec<Vec<(String, bool, usize)>> = k.tables.iter().map(over).collect();
            // What is over every table of the kind alike does not tell one from another.
            let common = |text: &String, own: bool| {
                let has = |of: &Vec<(String, bool, usize)>| {
                    of.iter().any(|(t, o, _)| t == text && *o == own)
                };
                lines.len() > 1 && lines.iter().all(has)
            };
            for (t, of) in k.tables.iter().zip(&lines) {
                let p = page(&out.all[*t]);
                let own = of.iter().filter(|(text, own, _)| !common(text, *own));
                let own = own.take(TITLES).map(|(_, _, i)| {
                    let text: String = clean(&pages[p].lines[*i]);
                    text.chars().take(TITLE_CHARS).collect()
                });
                out.titles[*t] = own.collect();
            }
        }
        out
    }

    /// The lines of the page `page` that tables have taken for their rows, and logs.
    pub fn taken(&self, page: u32) -> BTreeSet<usize> {
        let of_page = self.all.iter().filter(|t| t.page == page);
        let mut out: BTreeSet<usize> = of_page.flat_map(Table::span).collect();
        for log in self.logs.iter().filter(|l| l.page == page) {
            out.extend(log.first..=log.last);
            out.retain(|i| !log.besides.contains_key(i));
        }
        out
    }

    /// What is left of the line `i` of the page `page`, when the rest of it is of a log.
    pub fn left_of(&self, page: u32, i: usize) -> Option<String> {
        let mut logs = self.logs.iter().filter(|l| l.page == page);
        logs.find_map(|l| l.besides.get(&i)).map(|t| clean(t))
    }

    /// The log whose findings are the table `t`.
    fn log_of(&self, t: &Table) -> Option<&Log> {
        let is = |l: &&Log| l.page == t.page && l.table.is_some() && l.first == t.first;
        self.logs.iter().find(is)
    }

    /// The pages of the tables of the kinds `kinds`.
    pub fn pages(&self, kinds: &[usize]) -> BTreeSet<u32> {
        let tables = kinds.iter().flat_map(|k| &self.kinds[*k].tables);
        tables.map(|t| self.all[*t].page).collect()
    }

    /// The rows of the kinds `kinds` as parts of their pages, to be written out by the model.
    pub fn rows(&self, kinds: &[usize]) -> Vec<Part> {
        let mut runs: BTreeMap<u32, Vec<(usize, usize)>> = BTreeMap::new();
        for t in kinds.iter().flat_map(|k| &self.kinds[*k].tables) {
            let t = &self.all[*t];
            runs.entry(t.page).or_default().push((t.first, t.last + 1));
        }
        let part = |(page, mut lines): (u32, Vec<(usize, usize)>)| {
            lines.sort_unstable();
            Part {
                lines,
                ..Part::text(vec![page])
            }
        };
        runs.into_iter().map(part).collect()
    }

    /// The kinds of tables of which `named` wants nothing, but for those that are read by their
    /// rows (`by_rows`): the user may see there what should not have been passed over.
    pub fn unused(&self, named: &Named, by_rows: &BTreeSet<usize>) -> Vec<Unused> {
        let wanted = named.kinds.iter().filter(|l| l.section != "none");
        let wanted: BTreeSet<usize> = wanted.filter_map(|l| kind_of(self, &l.kind)).collect();
        let left = (0..self.kinds.len()).filter(|k| !wanted.contains(k) && !by_rows.contains(k));
        let one = |k: usize| {
            let over = self.kinds[k].over.iter().filter(|o| !o.is_empty());
            let over = over.cloned().collect::<Vec<_>>().join(" | ");
            Unused {
                pages: in_runs(&self.pages(&[k])),
                heading: over.chars().take(TITLE_CHARS).collect(),
            }
        };
        left.map(one).collect()
    }

    /// The questions of a reading: as many kinds in each as go in one. The second reading takes
    /// them from the last back.
    pub fn parts(&self, which: Which) -> Vec<Vec<usize>> {
        let mut order: Vec<usize> = (0..self.kinds.len()).collect();
        if which == Which::B {
            order.reverse();
        }
        let mut out: Vec<Vec<usize>> = Vec::new();
        let mut chars = 0;
        for k in order {
            let n = self.shown(k).chars().count() + self.titled(&[k]).chars().count();
            match out.last_mut() {
                Some(of) if of.len() < ASK_KINDS && chars + n <= ASK_CHARS => {
                    of.push(k);
                    chars += n;
                }
                _ => {
                    out.push(vec![k]);
                    chars = n;
                }
            }
        }
        out
    }

    /// The kind `k` as the model sees it: the heading, the columns with what stands over them
    /// and in them, and the tables of the kind.
    fn shown(&self, k: usize) -> String {
        let kind = &self.kinds[k];
        let mut out = kind.head.clone();
        for (c, over) in kind.over.iter().enumerate() {
            let mut values: Vec<&str> = Vec::new();
            for row in kind.tables.iter().flat_map(|t| &self.all[*t].rows) {
                let text = &row[c][..];
                if !text.is_empty() && !values.contains(&text) {
                    values.push(text);
                }
                if values.len() == SHOWN {
                    break;
                }
            }
            out.push(format!(
                "{} | {over} | {}",
                c + 1,
                clean(&values.join("; "))
            ));
        }
        if !kind.names.is_empty() {
            let name = |(i, n): (usize, &String)| {
                let n: String = clean(n).chars().take(NAME_CHARS).collect();
                format!("{} {n}", i + 1)
            };
            let names: Vec<String> = kind.names.iter().enumerate().map(name).collect();
            out.push(format!("rows: {}", names.join("; ")));
        }
        let names: Vec<String> = self.heads(k).map(|t| name_of(&self.all[t])).collect();
        out.push(format!("tables: {}", names.join(", ")));
        out.join("\n")
    }

    /// The tables of the kind `k` without those that go on from the one before and have nothing
    /// of their own over them.
    fn heads(&self, k: usize) -> impl Iterator<Item = usize> + '_ {
        let all = self.kinds[k].tables.iter().copied();
        all.filter(|t| self.goes_on[*t].is_none() || !self.titles[*t].is_empty())
    }

    /// The tables of `kinds` with what stands over each of them.
    fn titled(&self, kinds: &[usize]) -> String {
        let mut tables: Vec<usize> = kinds.iter().flat_map(|k| self.heads(*k)).collect();
        tables.sort_unstable();
        let line = |t: usize| {
            let mut of = vec![name_of(&self.all[t])];
            of.extend(self.titles[t].iter().cloned());
            of.join(" | ")
        };
        tables.into_iter().map(line).collect::<Vec<_>>().join("\n")
    }

    /// The question of a reading about `kinds`. `said` is what two readings have answered to it
    /// otherwise than one another, when they have.
    pub fn request(
        &self,
        which: Which,
        kinds: &[usize],
        said: Option<[&Named; 2]>,
    ) -> Result<Request, LlmError> {
        let prompt = Prompt::parse(match which {
            Which::A => PROMPT_A,
            Which::B => PROMPT_B,
        })?;
        let unavailable = |what| {
            let e = format!("prompt template: no '--- {what} ---' line");
            LlmError::unavailable(e)
        };
        let block = |k: &usize| {
            let (id, text) = (kind_name(*k), self.shown(*k));
            format!("<data source=\"report\" id=\"{id}\">\n{text}\n</data>")
        };
        let blocks: Vec<String> = kinds.iter().map(block).collect();
        let titles = self.titled(kinds);
        let titles = format!("<data source=\"report\" id=\"tables\">\n{titles}\n</data>");
        let (whole, again) = prompt
            .body
            .split_once("\n--- again ---\n")
            .ok_or_else(|| unavailable("again"))?;
        let as_json = |n: &Named| serde_json::to_string(n).unwrap_or_default();
        let [first, second] = said.map_or_else(Default::default, |of| of.map(as_json));
        let body = match said {
            Some(_) => format!("{}\n\n{}", whole.trim_end(), again.trim_end()),
            None => whole.trim_end().to_string(),
        };
        let filled = Prompt {
            body,
            ..prompt.clone()
        }
        .render(&[
            ("glossary", &geology_data::glossary()),
            ("fields", &fields()),
            ("scale", SCALE),
            ("kinds", &blocks.join("\n\n")),
            ("tables", &titles),
            ("first", &first),
            ("second", &second),
        ]);
        let (system, user) = filled
            .split_once("\n--- user ---\n")
            .ok_or_else(|| unavailable("user"))?;
        Ok(Request {
            task: TASK,
            prompt_id: prompt.id,
            prompt_version: prompt.version,
            system: system.trim_end().to_string(),
            messages: vec![Message::user_with(user.trim_end(), Vec::new())],
            schema: Some(sikkatu_llm::schema_of::<Named>()),
            temperature: 0.0,
            max_tokens: MAX_TOKENS,
        })
    }
}

// ---------------------------------------------------------------- what a section needs

/// A section whose lines are rows of tables.
struct Section {
    name: &'static str,
    /// The fields a row cannot do without: one of each of these.
    needs: &'static [&'static [&'static str]],
    /// The quantity of a field, and the field its unit is in.
    units: &'static [(&'static str, &'static str, &'static str)],
}

static SECTIONS: [Section; 13] = [
    Section {
        name: "logs",
        needs: &[&["borehole"], &["ground", "water", "end", "lat"]],
        units: &[
            ("ground", "length", "unit"),
            ("water", "length", "unit"),
            ("end", "length", "unit"),
        ],
    },
    Section {
        name: "samples",
        needs: &[&["borehole"], &["from"]],
        units: &[
            ("from", "length", "unit"),
            ("to", "length", "unit"),
            ("gamma", "unit_weight", "gamma_unit"),
            ("uc", "pressure", "uc_unit"),
            ("qu", "pressure", "qu_unit"),
        ],
    },
    Section {
        name: "layers",
        needs: &[&["layer"], &["name"]],
        units: &[],
    },
    Section {
        name: "layer_values",
        needs: &[&["layer"]],
        units: &[],
    },
    Section {
        name: "log_layers",
        needs: &[&["borehole"], &["layer"], &["top", "bottom", "thickness"]],
        units: &[
            ("top", "length", "unit"),
            ("bottom", "length", "unit"),
            ("thickness", "length", "unit"),
        ],
    },
    Section {
        name: "cpt",
        needs: &[&["test"], &["depth"], &["qc"]],
        units: &[
            ("depth", "length", "depth_unit"),
            ("qc", "pressure", "qc_unit"),
            ("fs", "pressure", "fs_unit"),
            ("u2", "pressure", "u2_unit"),
        ],
    },
    Section {
        name: "pile_friction",
        needs: &[&["borehole"], &["install"], &["from"], &["to"], &["v"]],
        units: &[
            ("from", "length", "unit"),
            ("to", "length", "unit"),
            ("v", "force_per_length", "v_unit"),
        ],
    },
    Section {
        name: "pile_tips",
        needs: &[&["borehole"], &["install"], &["tip"], &["qsf_per_m", "qb"]],
        units: &[
            ("tip", "length", "unit"),
            ("qsf_per_m", "force_per_length", "qsf_unit"),
            ("qb", "pressure", "qb_unit"),
        ],
    },
    Section {
        name: "pile_rows",
        needs: &[
            &["borehole"],
            &["install"],
            &["size"],
            &["tip"],
            &["qsf", "qeb", "qu", "qa"],
        ],
        units: &[
            ("size", "length", "size_unit"),
            ("tip", "length", "tip_unit"),
            ("qsf", "force", "force_unit"),
            ("qeb", "force", "force_unit"),
            ("wp", "force", "force_unit"),
            ("qu", "force", "force_unit"),
            ("qa", "force", "force_unit"),
        ],
    },
    Section {
        name: "pile_params",
        needs: &[&["layer"], &["install"], &["qsik", "qpk"]],
        units: &[("qsik", "pressure", "unit"), ("qpk", "pressure", "unit")],
    },
    Section {
        name: "pressures",
        needs: &[&["borehole"], &["depth"], &["qa"]],
        units: &[
            ("depth", "length", "depth_unit"),
            ("qa", "pressure", "unit"),
        ],
    },
    Section {
        name: "cohesions",
        needs: &[&["borehole"], &["depth"], &["c"]],
        units: &[("depth", "length", "depth_unit"), ("c", "pressure", "unit")],
    },
    Section {
        name: "none",
        needs: &[],
        units: &[],
    },
];

/// The fields that hold words, or what is read as it is printed.
const WORDS: [&str; 11] = [
    "borehole", "layer", "name", "method", "uscs", "blows", "n", "test", "lat", "lon", "kind",
];
/// What a report says of the kind of a value besides that: with what reliability a design one is.
const SAID: &str = "said";
/// The fields that say how deep something is, and what follows the name of one whose column has
/// levels over the sea instead.
const DEPTHS: [&str; 9] = [
    "ground", "water", "end", "from", "to", "top", "bottom", "tip", "depth",
];
const ELEVATION: &str = " elevation";
/// The fields that name whose several rows are.
const NAMES: [&str; 3] = ["borehole", "layer", "test"];
/// The sections a table on its side may be of: those of which a line of an answer is not one
/// line of the page with all its values in it.
const TURNED: [&str; 2] = ["layer_values", "logs"];

/// The sections of an answer with their fields, a section a line, as a template names them.
fn fields() -> String {
    let line = |s: &Section| {
        let own: Vec<&str> = match s.name {
            "none" => return None,
            "layer_values" => vec!["layer", "kind", "PARAM", "PARAM normative", "PARAM design"],
            name => section_fields(name)
                .iter()
                .copied()
                .filter(|f| !["page", "quote"].contains(f))
                .collect(),
        };
        Some(format!("{}: {}", s.name, own.join(", ")))
    };
    SECTIONS
        .iter()
        .filter_map(line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The field a column is named for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    /// Not wanted.
    None,
    /// A field of the section by its name.
    Own(String),
    /// Both depths of a row in one cell.
    FromTo,
    /// The allowable load with this safety factor.
    Qa(String),
    /// A property of a layer, and which of its values.
    Param(String, Option<String>),
}

/// What a column named `name` is in the section `section`, and whether its depths are said to be
/// levels; none when there is no such field.
fn named_as(section: &Section, name: &str) -> Option<(Field, bool)> {
    let low = name.trim().to_lowercase();
    let level = low.strip_suffix(ELEVATION).filter(|f| DEPTHS.contains(f));
    match level {
        Some(own) => Some((field(section, own)?, true)),
        None => Some((field(section, name)?, false)),
    }
}

/// What a column named `name` is in the section `section`; none when there is no such field.
fn field(section: &Section, name: &str) -> Option<Field> {
    let name = name.trim();
    if absent(name) || name == "none" {
        return Some(Field::None);
    }
    let low = name.to_lowercase();
    let has = |f: &str| section_fields(section.name).contains(&f);
    let both = [
        "from-to",
        "from_to",
        "from - to",
        "from to",
        "top-bottom",
        "top - bottom",
    ];
    if both.contains(&&low[..]) && (has("from") || has("top")) {
        return Some(Field::FromTo);
    }
    if let Some(fs) = low
        .strip_prefix("qa")
        .filter(|_| section.name == "pile_rows")
    {
        return Some(Field::Qa(numbers_in(fs).into_iter().next()?));
    }
    if section.name == "layer_values" && !["layer", "kind"].contains(&&low[..]) {
        let (param, kind) = match name.rsplit_once(' ') {
            Some((p, k)) if ["normative", "design", "value"].contains(&k) => (p, Some(k)),
            _ => (name, None),
        };
        return Some(Field::Param(param_of(param)?, kind.map(str::to_string)));
    }
    has(&low).then_some(Field::Own(low))
}

/// The quantity of a property of a layer.
fn quantity_of(param: &str) -> &'static str {
    match param {
        "density" | "unit_weight" => "unit_weight",
        "water_content" | "plasticity_index" => "percent",
        "friction_angle" => "angle",
        "cohesion" | "modulus" | "bearing" => "pressure",
        _ => "none",
    }
}

/// A line of an answer with its names understood.
struct Use<'a> {
    kind: usize,
    section: &'a Section,
    fields: Vec<Field>,
    /// Which of `fields` are depths given as levels.
    levels: Vec<bool>,
    turned: bool,
    heads: String,
    all: BTreeMap<String, String>,
    /// What the report calls each of `fields`.
    over: Vec<String>,
}

impl Named {
    /// The lines about kinds that say what is in their columns.
    fn uses<'a>(&self, tables: &Tables) -> Vec<Use<'a>> {
        let all = self.kinds.iter();
        all.filter_map(|l| Use::of(l, tables)).collect()
    }

    /// The kinds of tables that are to be written out by their rows.
    pub fn by_rows(&self, tables: &Tables) -> Vec<usize> {
        let of = self.kinds.iter().filter(|l| l.section == "rows");
        of.filter_map(|l| kind_of(tables, &l.kind)).collect()
    }

    /// The boreholes that the logs and the samples of the report are of, by their keys.
    fn boreholes(&self, tables: &Tables) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let of = self.uses(tables).into_iter();
        for u in of.filter(|u| ["logs", "samples"].contains(&u.section.name) && !u.turned) {
            let c = u
                .fields
                .iter()
                .position(|f| *f == Field::Own("borehole".into()));
            for t in &tables.kinds[u.kind].tables {
                let column = c
                    .iter()
                    .flat_map(|c| tables.all[*t].rows.iter().map(|r| &r[*c]));
                out.extend(column.filter(|t| !absent(t)).map(|t| borehole_key(t)));
                let whose = self.whose(tables, *t);
                let own = whose
                    .get("borehole")
                    .and_then(Json::as_str)
                    .filter(|_| c.is_none());
                out.extend(own.map(borehole_key));
            }
        }
        out
    }

    /// Whose the table `t` is, as the answer says: what it does not say of rows that go on from
    /// a table before is what it says of that one.
    fn whose(&self, tables: &Tables, t: usize) -> Map<String, Json> {
        let before = tables.goes_on[t].map(|before| self.whose(tables, before));
        let mut out = before.unwrap_or_default();
        let name = name_of(&tables.all[t]);
        let mut own = Map::new();
        for l in self.tables.iter().filter(|l| l.tables.contains(&name)) {
            let of = [
                ("borehole", &l.borehole),
                ("layer", &l.layer),
                ("test", &l.test),
            ];
            for (f, v) in of.into_iter().filter(|(_, v)| !absent(v)) {
                own.insert(f.to_string(), v.trim().into());
            }
            if let Some(i) = install_of(&l.install) {
                own.insert("install".into(), i.into());
            }
        }
        // What the model has left out the lines over the table may tell.
        let titles = &tables.titles[t];
        if !own.contains_key("borehole") {
            if let Some(label) = titles.iter().find_map(|l| labels_in(l).into_iter().next()) {
                own.insert("borehole".into(), label.into());
            }
        }
        if !own.contains_key("install") {
            if let Some(i) = titles.iter().find_map(|l| install_of(l)) {
                own.insert("install".into(), i.into());
            }
        }
        out.append(&mut own);
        out
    }
}

/// What stands over the columns of a turned table; over those of another, their own names do.
fn heads_of(l: &KindLine) -> String {
    match l.turned {
        true => l.heads.trim().to_lowercase(),
        false => String::new(),
    }
}

impl Named {
    /// The same answer with the boreholes, and the ways of putting piles down, that the lines
    /// over the tables name themselves: the nearest line with one borehole in it, if it has no
    /// more. Where that is not what was said, one of the two is wrong.
    pub fn by_titles(&self, tables: &Tables) -> Named {
        let over = |t: usize| -> Option<TableLine> {
            let titles = &tables.titles[t];
            let labels = titles.iter().map(|l| labels_in(l));
            let labels = labels.into_iter().find(|l| !l.is_empty());
            let borehole = labels.filter(|l| l.len() == 1).unwrap_or_default().pop();
            let install = titles.iter().find_map(|l| install_of(l));
            (borehole.is_some() || install.is_some()).then(|| TableLine {
                tables: vec![name_of(&tables.all[t])],
                borehole: borehole.unwrap_or_default(),
                install: install.unwrap_or_default(),
                layer: String::new(),
                test: String::new(),
            })
        };
        let mut out = self.clone();
        out.tables.extend((0..tables.all.len()).filter_map(over));
        out
    }
}

fn kind_of(tables: &Tables, name: &str) -> Option<usize> {
    let n: usize = name.trim().trim_start_matches(['K', 'k']).parse().ok()?;
    (1..=tables.kinds.len()).contains(&n).then(|| n - 1)
}

/// The pairs `field: value` of a list.
fn pairs(all: &[String]) -> BTreeMap<String, String> {
    let of = all.iter().filter_map(|p| p.split_once([':', '=']));
    of.map(|(f, v)| (f.trim().to_lowercase(), v.trim().to_string()))
        .collect()
}

impl Use<'_> {
    /// The line `l` understood; none when it says nothing of the columns, or nothing that can be.
    fn of(l: &KindLine, tables: &Tables) -> Option<Self> {
        let kind = kind_of(tables, &l.kind)?;
        let section = SECTIONS.iter().find(|s| s.name == l.section)?;
        let fields = l.columns.iter().map(|c| named_as(section, c));
        let (fields, levels) = fields.collect::<Option<Vec<_>>>()?.into_iter().unzip();
        let named = &tables.kinds[kind];
        let mut one = Use {
            kind,
            section,
            fields,
            levels,
            turned: l.turned,
            heads: heads_of(l),
            all: pairs(&l.all),
            over: if l.turned { &named.names } else { &named.over }.clone(),
        };
        one.fields.resize(one.over.len(), Field::None);
        one.levels.resize(one.over.len(), false);
        one.see_levels();
        one.fill_units(tables);
        (section.name != "none").then_some(one)
    }

    /// The quantities of the columns with the fields their units are in; for a property of a
    /// layer that is the property itself.
    fn quantities(&self) -> Vec<(usize, &'static str, String)> {
        let of = |(c, f): (usize, &Field)| -> Vec<(usize, &'static str, String)> {
            let own = |f: &str| {
                let unit = self.section.units.iter().find(|(name, _, _)| *name == f);
                unit.map(|(_, quantity, unit)| (c, *quantity, unit.to_string()))
            };
            match f {
                Field::None => Vec::new(),
                Field::Own(f) => own(f).into_iter().collect(),
                Field::FromTo => own("from").or(own("top")).into_iter().collect(),
                Field::Qa(_) => own("qa").into_iter().collect(),
                Field::Param(p, _) => vec![(c, quantity_of(p), p.clone())],
            }
        };
        self.fields.iter().enumerate().flat_map(of).collect()
    }

    /// Whether `f` is the name of more columns than one.
    fn twice(&self, f: &Field) -> bool {
        *f != Field::None && self.fields.iter().filter(|o| *o == f).count() > 1
    }

    /// Knows a level over the sea by the heading of its column, whether it was said or not.
    fn see_levels(&mut self) {
        for (c, f) in self.fields.iter().enumerate() {
            let depth = match f {
                Field::Own(f) => DEPTHS.contains(&&f[..]) && f != "ground",
                Field::FromTo => true,
                _ => false,
            };
            self.levels[c] = depth && (self.levels[c] || is_of_levels(&self.over[c]));
        }
    }

    /// Takes the units the answer has left out, or has wrong, from what stands over the columns,
    /// in the names of the rows of a turned table, or beside the numbers themselves.
    fn fill_units(&mut self, tables: &Tables) {
        for (c, quantity, unit) in self.quantities() {
            let known = |u: &str| !u.is_empty() && factor(quantity, u).is_some();
            if self.all.get(&unit).is_some_and(|u| known(u)) {
                continue;
            }
            let sign = |c: char| "()[],;:\u{ff08}\u{ff09}".contains(c);
            let trimmed = |w: &str| w.trim_matches(sign).to_string();
            // `c' [kN/m2]`, and with a letter under the line after it.
            let words = |t: &String| {
                let within = |w: &str| w.split(sign).map(str::to_string).collect::<Vec<_>>();
                let mut all: Vec<String> = t.split_whitespace().rev().map(trimmed).collect();
                all.extend(t.split_whitespace().rev().flat_map(within));
                all.into_iter().find(|w| known(w))
            };
            let found = self.over.get(c).and_then(words);
            // `120 kPa`, `0.7-1.5m`
            let beside = |cell: String| {
                let after = cell.rfind(|c: char| c.is_ascii_digit()).map(|i| i + 1);
                let after = trimmed(cell[after.unwrap_or(0)..].trim());
                Some(after).filter(|u| known(u))
            };
            let found = found.or_else(|| self.cells(tables, c).into_iter().find_map(beside));
            // An angle is in degrees, whether anybody says so or not.
            let found = found.or((quantity == "angle").then(|| "deg".to_string()));
            if let Some(found) = found {
                self.all.insert(unit, found);
            }
        }
    }

    /// The cells of what the answer has named `i`-th: a column, or the rows of a name.
    fn cells(&self, tables: &Tables, i: usize) -> Vec<String> {
        let kind = &tables.kinds[self.kind];
        let of = |t: &usize| -> Vec<String> {
            let t = &tables.all[*t];
            if !self.turned {
                return t.rows.iter().map(|r| r[i].clone()).collect();
            }
            let rows = names_of(t).unwrap_or_default().into_iter().zip(&t.rows);
            let rows = rows.filter(|(name, _)| *name == kind.names[i]);
            rows.flat_map(|(_, r)| values_of(t).map(|c| r[c].clone()))
                .collect()
        };
        kind.tables.iter().flat_map(of).collect()
    }

    /// Whether the field `f` is told, by a column or for all of them.
    fn has(&self, f: &str, whose: &Map<String, Json>) -> bool {
        let column = |own: &Field| match own {
            Field::Own(o) => o == f,
            Field::FromTo => ["from", "to", "top", "bottom"].contains(&f),
            Field::Qa(_) => f == "qa",
            Field::None | Field::Param(..) => false,
        };
        self.fields.iter().any(column)
            || self.heads == f
            || self.all.contains_key(f)
            || whose.contains_key(f)
    }
}

// ---------------------------------------------------------------- the checks of an answer

/// What is wrong with the answer `v` to the question about `kinds`.
pub fn problems(v: &Json, tables: &Tables, kinds: &[usize]) -> Vec<Problem> {
    let Ok(named) = serde_json::from_value::<Named>(v.clone()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut told: BTreeSet<usize> = BTreeSet::new();
    for (i, l) in named.kinds.iter().enumerate() {
        let at = |f: &str| format!("/kinds/{i}/{f}");
        let Some(k) = kind_of(tables, &l.kind).filter(|k| kinds.contains(k)) else {
            let names: Vec<String> = kinds.iter().map(|k| kind_name(*k)).collect();
            let why = format!("no such kind; there are {}", names.join(", "));
            out.push(Problem::new(at("kind"), why));
            continue;
        };
        told.insert(k);
        if l.section == "rows" {
            continue;
        }
        let Some(section) = SECTIONS.iter().find(|s| s.name == l.section) else {
            let names: Vec<&str> = SECTIONS.iter().map(|s| s.name).collect();
            let why = format!("no such section; there are {}, rows", names.join(", "));
            out.push(Problem::new(at("section"), why));
            continue;
        };
        if section.name == "none" {
            continue;
        }
        let first = &tables.all[tables.kinds[k].tables[0]];
        if l.turned && !TURNED.contains(&section.name) {
            let of = TURNED.join(" and ");
            let why = format!("only {of} may be turned; of another section the answer is rows");
            out.push(Problem::new(at("turned"), why));
            continue;
        }
        let (n, what) = match l.turned {
            true => (tables.kinds[k].names.len(), "names of rows"),
            false => (first.columns.len(), "columns"),
        };
        if l.columns.len() != n {
            let why = format!(
                "{} names, and the table {} has {n} {what}",
                l.columns.len(),
                name_of(first)
            );
            out.push(Problem::new(at("columns"), why));
            continue;
        }
        let unknown = l.columns.iter().enumerate();
        let unknown = unknown.filter(|(_, c)| named_as(section, c).is_none());
        let unknown = unknown.map(|(c, name)| {
            let why = format!("'{name}' is no field of {}", section.name);
            Problem::new(at(&format!("columns/{c}")), why)
        });
        let before = out.len();
        out.extend(unknown);
        if out.len() > before {
            continue;
        }
        let one = Named {
            kinds: vec![l.clone()],
            tables: named.tables.clone(),
        };
        for u in one.uses(tables) {
            out.extend(u.problems(&one, tables, &at));
        }
    }
    let left = kinds.iter().filter(|k| !told.contains(k));
    out.extend(left.map(|k| {
        let why = format!("nothing is said of {}", kind_name(*k));
        Problem::new("/kinds", why)
    }));
    out
}

impl Use<'_> {
    fn problems(
        &self,
        named: &Named,
        tables: &Tables,
        at: &dyn Fn(&str) -> String,
    ) -> Vec<Problem> {
        let mut out = Vec::new();
        let kind = &tables.kinds[self.kind];
        let params = |f: &Field| matches!(f, Field::Param(..));
        if self.section.name == "layer_values" && !self.fields.iter().any(params) {
            out.push(Problem::new(
                at("columns"),
                "no column is a property of a layer",
            ));
        }
        for needed in self.section.needs {
            let lacks = |t: &usize| {
                let whose = named.whose(tables, *t);
                !needed.iter().any(|f| self.has(f, &whose))
            };
            if let Some(t) = kind.tables.iter().find(|t| lacks(t)) {
                let (field, name) = (needed.join(" or "), name_of(&tables.all[*t]));
                let why = format!("{field} is not told for the table {name}");
                out.push(Problem::new(at("columns"), why));
            }
        }
        let mut seen = BTreeSet::new();
        for (c, quantity, unit) in self.quantities() {
            if quantity == "none" || quantity == "percent" || !seen.insert(unit.clone()) {
                continue;
            }
            let given = self.all.get(&unit).map_or("", String::as_str);
            if factor(quantity, given).is_none() {
                let what = quantity.replace('_', " ");
                let why = match given {
                    "" => format!("the unit {unit} of column {} is not told", c + 1),
                    _ => format!("{unit}: '{given}' is no unit of {what}"),
                };
                let why = format!(
                    "{why}; a unit of {what} is {}",
                    geology_data::units_of(quantity)
                );
                out.push(Problem::new(at("all"), why));
            }
        }
        // A column of words is no column of numbers.
        let numeric = |f: &Field| match f {
            Field::None => false,
            Field::Own(f) => !WORDS.contains(&&f[..]) && f != "size",
            Field::FromTo | Field::Qa(_) | Field::Param(..) => true,
        };
        for (c, f) in self.fields.iter().enumerate().filter(|(_, f)| numeric(f)) {
            let mut cells = self.cells(tables, c);
            cells.retain(|t| !absent(t));
            // Two depths, or the limits between which a value of a layer lies.
            let two = matches!(f, Field::FromTo | Field::Param(..));
            let want = 1..=if two { 2 } else { 1 };
            let bad = |t: &&String| !want.contains(&numbers_in(t).len());
            let of: Vec<&String> = cells.iter().filter(bad).collect();
            if of.len() * 5 > cells.len() {
                let some: Vec<&str> = of.iter().take(SHOWN).map(|t| &t[..]).collect();
                let why = format!("no number stands there: {}", clean(&some.join("; ")));
                out.push(Problem::new(at(&format!("columns/{c}")), why));
            }
        }
        out
    }
}

/// Writes the answer `v` as the program reads it, where it can be meant in one way only.
pub fn mend_named(v: &mut Json) {
    if let Json::Array(all) = v {
        if let [one @ Json::Object(_)] = &mut all[..] {
            *v = one.take();
        }
    }
    let Json::Object(answer) = v else { return };
    // The kinds as a list, whether they are one or stand under their names.
    let listed = |given: Json, name: &str| -> Json {
        match given {
            Json::Object(m) if !m.contains_key(name) => {
                let one = |(key, v): (String, Json)| match v {
                    Json::Object(mut o) => {
                        o.entry(name).or_insert(key.into());
                        Json::Object(o)
                    }
                    other => other,
                };
                m.into_iter().map(one).collect()
            }
            one @ Json::Object(_) => Json::Array(vec![one]),
            Json::Null => Json::Array(Vec::new()),
            list => list,
        }
    };
    let text = |v: &Json| match v {
        Json::String(s) => s.trim().to_string(),
        Json::Null => String::new(),
        other => other.to_string(),
    };
    let texts = |v: Json| -> Json {
        match v {
            Json::Array(all) => all.iter().map(text).collect(),
            Json::String(s) => s.split([',', ';']).map(|t| t.trim().to_string()).collect(),
            Json::Null => Json::Array(Vec::new()),
            one => Json::Array(vec![text(&one).into()]),
        }
    };
    let kinds = listed(answer.remove("kinds").unwrap_or_default(), "kind");
    let mut out = Map::new();
    let lines = |list: Json| -> Vec<Map<String, Json>> {
        let all = match list {
            Json::Array(all) => all,
            _ => Vec::new(),
        };
        let of = |v: Json| match v {
            Json::Object(m) => Some(m),
            _ => None,
        };
        all.into_iter().filter_map(of).collect()
    };
    let of_kind = |mut l: Map<String, Json>| -> Json {
        let columns = l.remove("columns").or_else(|| l.remove("rows"));
        // The columns under their numbers.
        let columns = match columns.unwrap_or_default() {
            Json::Object(m) => {
                let number = |k: &str| k.trim().parse::<usize>().ok();
                let of: BTreeMap<usize, String> = m
                    .iter()
                    .filter_map(|(k, v)| Some((number(k)?, text(v))))
                    .collect();
                let last = of.keys().max().copied().unwrap_or(0);
                let one = |c: usize| of.get(&c).cloned().unwrap_or_else(|| "-".to_string());
                (1..=last).map(one).collect()
            }
            other => texts(other),
        };
        let all = match l.remove("all").unwrap_or_default() {
            Json::Object(m) => m.iter().map(|(k, v)| format!("{k}: {}", text(v))).collect(),
            other => texts(other),
        };
        let kind = text(&l.remove("kind").unwrap_or_default()).to_uppercase();
        let section = text(&l.remove("section").unwrap_or_default()).to_lowercase();
        let turned = l.remove("turned").unwrap_or_default();
        let turned = turned == true || text(&turned) == "true";
        let one = [
            ("kind", kind.into()),
            (
                "section",
                if section.is_empty() { "none" } else { &section }.into(),
            ),
            ("columns", columns),
            ("turned", turned.into()),
            ("heads", text(&l.remove("heads").unwrap_or_default()).into()),
            ("all", all),
        ];
        let one = one.into_iter().map(|(k, v)| (k.to_string(), v));
        Json::Object(one.collect())
    };
    let of_table = |mut l: Map<String, Json>| -> Json {
        let names = l.remove("tables").or_else(|| l.remove("table"));
        let mut one = Map::new();
        one.insert("tables".into(), texts(names.unwrap_or_default()));
        for f in ["borehole", "install", "layer", "test"] {
            let v = text(&l.remove(f).unwrap_or_default());
            one.insert(f.into(), if absent(&v) { String::new() } else { v }.into());
        }
        one.into()
    };
    let kinds: Json = lines(kinds).into_iter().map(of_kind).collect();
    let given = listed(answer.remove("tables").unwrap_or_default(), "tables");
    let given: Json = lines(given).into_iter().map(of_table).collect();
    out.insert("kinds".into(), kinds);
    out.insert("tables".into(), given);
    *answer = out;
}

// ---------------------------------------------------------------- the rows

/// A line of an answer, and the line of the page it is read from.
type Row = (usize, Map<String, Json>);

/// The signs a number below nought begins with.
const MINUS: [char; 3] = ['-', '\u{2212}', '\u{2013}'];

/// The number of a cell, without what is printed beside it (`35.38 (Lp)`, `1.50 (5')`, a word
/// before a level), and with the sign that says that it is more or less than that. A cell of
/// several numbers stays as it is.
fn measure(cell: &str) -> String {
    let t = cell.trim();
    let mut all = numbers_as_printed(t);
    let before = numbers_as_printed(t.split(['(', '\u{ff08}']).next().unwrap_or(t));
    if before.len() == 1 {
        all = before;
    }
    let [one] = &all[..] else {
        return t.to_string();
    };
    if absent(t) || number(t, '.').is_some() {
        return t.to_string();
    }
    let from = t.find(one.as_str()).unwrap_or(0);
    let sign = t[..from].trim_end().chars().last();
    let sign = sign.filter(|c| "<>\u{2264}\u{2265}+-\u{2212}\u{2013}\u{2039}\u{203a}".contains(*c));
    // A dash that parts words is no sign.
    let alone = |c: char| match "+-\u{2212}\u{2013}".contains(c) {
        true => t[..from].ends_with(c),
        false => true,
    };
    let sign = sign.filter(|c| alone(*c)).map(|c| match c {
        '\u{2212}' | '\u{2013}' => '-',
        c => c,
    });
    sign.map(String::from).unwrap_or_default() + one
}

/// The two depths of a cell (`1.50 - 3.00`); the second is empty when there is one.
fn depths(cell: &str) -> [String; 2] {
    let mut all = numbers_as_printed(cell).into_iter();
    [(); 2].map(|()| all.next().unwrap_or_default())
}

/// Whether a cell says that it is as the one over it.
fn is_ditto(cell: &str) -> bool {
    let marks = "\"'\u{201d}\u{201c}\u{3003}\u{00bb}-\u{2013}\u{2014}/ ";
    let of_marks = !absent(cell) && cell.chars().all(|c| marks.contains(c));
    let words = [
        "do",
        "do.",
        "ditto",
        "\u{442}\u{43e} \u{436}\u{435}",
        "\u{540c}\u{4e0a}",
    ];
    of_marks || words.contains(&&cell.to_lowercase()[..])
}

/// The cells of the column `c` of names, each for its own row: a cell may be of several rows,
/// and stands in the first of them or in the middle. `over` tells which it is where both can
/// be: whether the row `r` can follow the one before it within one name. The rows of which that
/// cannot be told have none.
fn spread(t: &Table, c: usize, follows: &dyn Fn(usize) -> Option<bool>) -> Vec<String> {
    let cells: Vec<&str> = t.rows.iter().map(|r| r[c].trim()).collect();
    let own = |r: &usize| !absent(cells[*r]) && !is_ditto(cells[*r]);
    let at: Vec<usize> = (0..cells.len()).filter(own).collect();
    let by = |group: &[usize]| -> Vec<String> {
        group.iter().map(|g| cells[at[*g]].to_string()).collect()
    };
    let digits = |r: &usize| cells[*r].chars().any(char::is_numeric);
    if at.len() == cells.len() || at.is_empty() || !at.iter().all(digits) {
        return cells.iter().map(|t| t.to_string()).collect();
    }
    // Each name in the first of its rows.
    let first = (at[0] == 0 && !t.beside.keys().any(|(_, k)| *k == c)).then(|| {
        let of = (0..cells.len()).map(|r| at.iter().filter(|a| **a <= r).count() - 1);
        of.collect::<Vec<usize>>()
    });
    // Each name in the middle of them: as many rows over it as under it.
    let mut middle: Option<Vec<usize>> = Some(Vec::new());
    for (g, r) in at.iter().enumerate() {
        let Some(so_far) = &mut middle else { break };
        let from = so_far.len();
        let twice = 2 * *r as i64 + i64::from(t.beside.get(&(*r, c)).copied().unwrap_or(0));
        let to = twice - from as i64;
        if to < from as i64 || to >= cells.len() as i64 {
            middle = None;
            break;
        }
        so_far.extend((from..=to as usize).map(|_| g));
    }
    let middle = middle.filter(|m| m.len() == cells.len());
    // Where the rows of a name go down, a new name begins where they begin anew.
    let fits = |group: &Vec<usize>| {
        let step = |r: usize| follows(r).map(|f| f || group[r] != group[r - 1]);
        let steps: Vec<Option<bool>> = (1..group.len()).map(step).collect();
        (
            steps.iter().all(|s| s.is_none_or(|ok| ok)),
            steps.iter().any(Option::is_some),
        )
    };
    match (first, middle) {
        (Some(a), Some(b)) if a != b => match (fits(&a), fits(&b)) {
            ((true, _), (false, _)) => by(&a),
            ((false, _), (true, _)) => by(&b),
            _ => cells.iter().map(|_| String::new()).collect(),
        },
        (Some(one), _) | (None, Some(one)) => by(&one),
        (None, None) => cells.iter().map(|_| String::new()).collect(),
    }
}

impl Use<'_> {
    /// Whether the row `r` can follow the one before it within one borehole or layer: it is
    /// deeper, or another kind of value; none where no column tells.
    fn follows(&self, t: &Table, r: usize) -> Option<bool> {
        let of = |f: &Field| match f {
            Field::FromTo => true,
            Field::Own(f) => ["from", "depth", "top", "tip", "bottom", "kind"].contains(&&f[..]),
            _ => false,
        };
        let c = self.fields.iter().position(of)?;
        let cell = |r: usize| t.rows[r][c].trim();
        if self.fields[c] == Field::Own("kind".into()) {
            return Some(value_kind(cell(r)) != value_kind(cell(r - 1)));
        }
        let depth = |r: usize| numbers_in(cell(r)).first()?.parse::<f64>().ok();
        let (above, own) = (depth(r - 1)?, depth(r)?);
        if self.levels[c] {
            let signed = |r: usize, v: f64| if cell(r).starts_with(MINUS) { -v } else { v };
            return Some(signed(r, own) <= signed(r - 1, above));
        }
        Some(own.abs() >= above.abs())
    }

    /// The lines of an answer that the table `t` is, each with the line of the page it is read
    /// from; and the lines of its rows that lack what a line of the section cannot do without.
    fn lines(&self, t: &Table, kind: &Kind, whose: &Map<String, Json>) -> (Vec<Row>, Vec<usize>) {
        let mut same: Map<String, Json> = whose.clone();
        same.extend(self.all.iter().map(|(f, v)| (f.clone(), v.clone().into())));
        let mut out = Vec::new();
        if self.turned {
            let names = names_of(t).unwrap_or_default();
            let row = |name: &String| names.iter().position(|n| n == name);
            let rows: Vec<Option<usize>> = kind.names.iter().map(row).collect();
            for v in values_of(t) {
                let cell = |i: usize| rows[i].map(|r| (t.lines[r], t.rows[r][v].clone()));
                let mut line = same.clone();
                let over = &t.heads[v];
                match &self.heads[..] {
                    "" => {}
                    "layer" => drop(line.insert("layer".into(), layer_id(over).into())),
                    "borehole" => {
                        let label = labels_in(over).into_iter().next();
                        let label = label.unwrap_or_else(|| over.clone());
                        line.insert("borehole".into(), label.into());
                    }
                    "kind" => drop(line.insert("kind".into(), value_kind(over).into())),
                    other => drop(line.insert(other.into(), measure(over).into())),
                }
                out.extend(self.item(line, over, &cell).unwrap_or_default());
            }
            return (out, Vec::new());
        }
        // Whose a row is may be printed in one of several rows only.
        let mut named: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        for (c, f) in self.fields.iter().enumerate() {
            if NAMES.iter().any(|n| *f == Field::Own(n.to_string())) {
                named.insert(c, spread(t, c, &|r| self.follows(t, r)));
            }
        }
        let mut left = Vec::new();
        for r in 0..t.rows.len() {
            let cell = |c: usize| {
                let own = named.get(&c).map_or(&t.rows[r][c], |all| &all[r]);
                Some((t.lines[r], own.clone()))
            };
            match self.item(same.clone(), "", &cell) {
                Some(lines) => out.extend(lines),
                None => left.push(t.lines[r]),
            }
        }
        (out, left)
    }

    /// The lines of an answer that the cells `cell` are, for each name of a column or a row one:
    /// one line, of values of a layer one for each. `line` has what is the same for all of them.
    /// None when it lacks what it cannot do without.
    fn item(
        &self,
        mut line: Map<String, Json>,
        over: &str,
        cell: &dyn Fn(usize) -> Option<(usize, String)>,
    ) -> Option<Vec<Row>> {
        let mut values: Vec<Row> = Vec::new();
        let mut last = None;
        for (i, f) in self
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| **f != Field::None)
        {
            let Some((here, text)) = cell(i) else {
                continue;
            };
            let text = text.trim();
            last = last.or(Some(here));
            match f {
                Field::None => {}
                Field::FromTo => {
                    let names = match section_fields(self.section.name).contains(&"top") {
                        true => ["top", "bottom"],
                        false => ["from", "to"],
                    };
                    for (f, v) in names.into_iter().zip(depths(text)) {
                        let v = self.as_level(i, v);
                        if !v.is_empty() || !line.contains_key(f) {
                            line.insert(f.into(), v.into());
                        }
                    }
                }
                Field::Qa(fs) => {
                    let one = serde_json::json!({"fs": fs, "v": measure(text)});
                    match line.get_mut("qa").and_then(Json::as_array_mut) {
                        Some(all) => all.push(one),
                        None => {
                            line.insert("qa".into(), Json::Array(vec![one]));
                        }
                    }
                }
                Field::Param(param, kind) => {
                    let unit = self.all.get(param).cloned().unwrap_or_default();
                    let mut one = Map::new();
                    one.insert("param".into(), param.clone().into());
                    one.insert("v".into(), measure(text).into());
                    one.insert("unit".into(), unit.into());
                    one.insert("column".into(), self.column(i, over).into());
                    if let Some(kind) = kind {
                        one.insert("kind".into(), kind.clone().into());
                    }
                    values.push((here, one));
                }
                // A depth by the scale is taken where none is printed.
                Field::Own(f) if self.over[i].contains(SCALE) => {
                    let known = |v: &Json| v.as_str().is_some_and(|t| !absent(t));
                    if !line.get(f).is_some_and(known) {
                        line.insert(f.clone(), text.into());
                    }
                }
                Field::Own(f) => {
                    let mut value = match WORDS.contains(&&f[..]) || f == "size" {
                        true => text.to_string(),
                        false => self.as_level(i, measure(text)),
                    };
                    // `99° 03' 11"` in a country that lies west, which its reports do not say.
                    if let Some(side) = self.all.get(f).filter(|_| ["lat", "lon"].contains(&&f[..]))
                    {
                        let bare =
                            !value.contains(char::is_alphabetic) && !value.starts_with(MINUS);
                        if side.chars().count() == 1 && bare && !absent(&value) {
                            value = format!("{value} {side}");
                        }
                    }
                    // `40 blows` of a tube driven for a sample is no N.
                    let words = value.chars().filter(|c| c.is_alphabetic()).count() > 3;
                    if ["n", "blows"].contains(&&f[..]) && words && spt("", &value).is_err() {
                        value.clear();
                    }
                    if f == "method" {
                        // `SS 2` is the second split spoon.
                        let letters: String =
                            value.chars().take_while(|c| c.is_alphabetic()).collect();
                        value = if letters.is_empty() {
                            value
                        } else {
                            letters.to_lowercase()
                        };
                    }
                    if f == "kind" {
                        // The mean of the samples, the largest and the least are no values of
                        // the layer to build by.
                        line.insert(SAID.into(), value.clone().into());
                        value = value_kind(&value);
                        if value == "value" {
                            return Some(Vec::new());
                        }
                    }
                    // Cells of the same field are one: a name in two columns, the blows of a
                    // sample by the parts of its drive.
                    if self.fields[..i].contains(&self.fields[i]) {
                        let before = line.get(f).and_then(Json::as_str).unwrap_or("");
                        let by = if f == "blows" { "-" } else { " " };
                        let both = [before, &value[..]].into_iter().filter(|t| !t.is_empty());
                        value = both.collect::<Vec<_>>().join(by);
                    }
                    line.insert(f.clone(), value.into());
                }
            }
        }
        let has = |f: &str| {
            let own = line.get(f);
            own.is_some_and(|v| v.as_str().is_none_or(|s| !absent(s)))
        };
        let whole = self.section.needs.iter().all(|n| n.iter().any(|f| has(f)));
        let last = last.filter(|_| whole)?;
        if self.section.name != "layer_values" {
            return Some(vec![(last, line)]);
        }
        let whole = values.into_iter().filter(|(_, one)| {
            let v = one.get("v").and_then(Json::as_str);
            v.is_some_and(|v| !absent(v))
        });
        let whole = whole.map(|(here, mut one)| {
            for f in ["layer", "kind", SAID] {
                if let Some(v) = line.get(f).filter(|_| !one.contains_key(f)) {
                    one.insert(f.into(), v.clone());
                }
            }
            (here, one)
        });
        Some(whole.collect())
    }

    /// The depth `v` of the column `c`, with the word for a level before it when it is one. Of
    /// two numbers in a cell (`3,20 / 121,15`) the depth is taken: the first, or that which is no
    /// level by far.
    fn as_level(&self, c: usize, v: String) -> String {
        if !self.levels[c] || absent(&v) {
            return v;
        }
        let size = |t: &String| number(t, '.').map_or(0.0, |n| n.v.abs());
        match &numbers_as_printed(&v)[..] {
            [a, b] if size(a) > 10.0 * size(b) => b.clone(),
            [a, _] => a.clone(),
            _ => format!("{LEVEL}{v}"),
        }
    }

    /// What the report calls the values named `i`-th; `over` is what stands over them in a
    /// turned table.
    fn column(&self, i: usize, over: &str) -> String {
        match (self.turned, &self.heads[..]) {
            (false, _) => self.over[i].clone(),
            (true, "kind") => format!("{}, {over}", self.over[i]),
            (true, _) => self.over[i].clone(),
        }
    }
}

/// The lines without the second of two design values of the same thing: reports print them for
/// two reliabilities, 0.85 for the deformations of the ground (group II of limit states) and
/// 0.95 for its strength (group I), and the resistance of the ground under a footing is of the
/// first.
fn one_design(lines: Vec<Row>) -> Vec<Row> {
    let text =
        |l: &Map<String, Json>, f: &str| l.get(f).and_then(Json::as_str).unwrap_or("").to_string();
    let of = |l: &Map<String, Json>| ["layer", "param", "kind"].map(|f| text(l, f));
    let first = |l: &Map<String, Json>| {
        let said = format!("{} {}", text(l, SAID), text(l, "column")).replace(',', ".");
        let mut words = said.split(|c: char| !c.is_alphanumeric());
        said.contains("0.85") || words.any(|w| w == "II" || w.ends_with("II"))
    };
    let kept: BTreeSet<[String; 3]> = lines
        .iter()
        .filter(|(_, l)| first(l))
        .map(|(_, l)| of(l))
        .collect();
    let is = |l: &Map<String, Json>| {
        l.get("param").is_none() || first(l) || of(l)[2] != "design" || !kept.contains(&of(l))
    };
    lines.into_iter().filter(|(_, l)| is(l)).collect()
}

/// What the tables of a report say by the names of their columns.
#[derive(Clone, Debug, Default)]
pub struct Told {
    /// Their rows, as answers about their pages.
    pub answers: Vec<Answer>,
    /// The lines of the pages that are done with: those of the named tables, and of the tables
    /// nothing of which is wanted, but for the rows that could not be read by their columns.
    pub done: BTreeMap<u32, BTreeSet<usize>>,
    /// The pages with samples whose depths are read off the scale of a log.
    pub by_scale: BTreeSet<u32>,
}

/// Reads the rows of the tables an answer has named.
pub fn readings(named: &Named, tables: &Tables, pages: &[PageText]) -> Told {
    let all: Vec<&PageText> = pages.iter().collect();
    let mark = mark_of(&all);
    // A laboratory may print its tables with another decimal mark than the report.
    let mark_of = |table: &Table, page: &PageText| {
        let own = mark_in(table.rows.iter().flatten()).or_else(|| mark_in(&page.lines));
        own.map_or(mark.clone(), String::from)
    };
    let mut out = Told::default();
    let by_rows: BTreeSet<usize> = named.by_rows(tables).into_iter().collect();
    for l in &named.kinds {
        let kind = kind_of(tables, &l.kind).filter(|k| !by_rows.contains(k));
        for t in kind.iter().flat_map(|k| &tables.kinds[*k].tables) {
            let t = &tables.all[*t];
            let done = out.done.entry(t.page).or_default();
            done.extend(t.span());
            done.extend(&t.head);
            // Its title may have numbers in it.
            let first = t.head.first().map_or(t.first, |h| (*h).min(t.first));
            done.extend(first.checked_sub(1));
        }
    }
    for log in &tables.logs {
        out.done
            .entry(log.page)
            .or_default()
            .extend(log.first..=log.last);
    }
    let known = named.boreholes(tables);
    // In the order of the report, whatever that of the answer is.
    let mut uses = named.uses(tables);
    uses.sort_by_key(|u| u.kind);
    let all = uses
        .iter()
        .flat_map(|u| tables.kinds[u.kind].tables.iter().map(move |t| (u, *t)));
    // The logs last: they print over again what the tables of a report have, less exactly.
    let (of_logs, of_tables): (Vec<_>, Vec<_>) =
        all.partition(|(_, t)| tables.log_of(&tables.all[*t]).is_some());
    let mut blown: BTreeSet<String> = BTreeSet::new();
    for (u, t) in of_tables.into_iter().chain(of_logs) {
        let table = &tables.all[t];
        let Some(page) = pages.iter().find(|p| p.number == table.page) else {
            continue;
        };
        let line = |(i, mut l): Row| {
            l.insert("page".into(), table.page.into());
            l.insert("quote".into(), page.lines[i].clone().into());
            Json::Object(l)
        };
        let mut whose = named.whose(tables, t);
        // A page copied from another report may have a borehole of that one over a table: the one
        // of this report that it names as well is meant.
        let own = whose
            .get("borehole")
            .and_then(Json::as_str)
            .map(borehole_key);
        if own.is_some_and(|b| !known.is_empty() && !known.contains(&b)) {
            let mut others = tables.titles[t].iter().flat_map(|l| labels_in(l));
            let other = others.find(|l| known.contains(&borehole_key(l)));
            whose.extend(other.map(|l| ("borehole".to_string(), l.into())));
        }
        let (mut lines, left) = u.lines(table, &tables.kinds[u.kind], &whose);
        let text = |l: &Map<String, Json>, f: &str| {
            l.get(f).and_then(Json::as_str).unwrap_or("").to_string()
        };
        let log = tables.log_of(table);
        if u.section.name == "samples" {
            let has = |l: &Map<String, Json>, of: &[&str]| of.iter().any(|f| !absent(&text(l, f)));
            let blows = |l: &Map<String, Json>| has(l, &["n", "blows"]);
            if log.is_some() {
                // A line with the kind of a sample alone says nothing.
                let found = ["n", "blows", "w", "ll", "pl", "pi", "gamma", "uc", "qu"];
                lines.retain(|(_, l)| has(l, &found));
            }
            let of = |l: &Map<String, Json>| borehole_key(&text(l, "borehole"));
            match log {
                Some(_) => lines.retain(|(_, l)| !blown.contains(&of(l))),
                None => blown.extend(lines.iter().filter(|(_, l)| blows(l)).map(|(_, l)| of(l))),
            }
            if log.is_some_and(|l| l.scaled) && !lines.is_empty() {
                out.by_scale.insert(table.page);
            }
        }
        // Most lines of a log are no rows of anything.
        if let Some(done) = out.done.get_mut(&table.page).filter(|_| log.is_none()) {
            done.retain(|i| !left.contains(i));
        }
        // `Unit 2: clay` is the number of a layer and its name.
        let mut called: BTreeMap<String, Row> = BTreeMap::new();
        for (i, l) in &mut lines {
            let (id, name) = layer_parts(&text(l, "layer"));
            if id.is_empty() || u.section.name == "layers" {
                continue;
            }
            l.insert("layer".into(), id.clone().into());
            if !name.is_empty() {
                let of = [("layer", id.clone()), ("name", name)];
                let of = of.map(|(f, v)| (f.to_string(), Json::from(v)));
                called.entry(id).or_insert((*i, of.into_iter().collect()));
            }
        }
        let called: Vec<Json> = called.into_values().map(line).collect();
        let lines: Vec<Json> = one_design(lines).into_iter().map(line).collect();
        if lines.is_empty() {
            continue;
        }
        let part = Part::text(vec![table.page]);
        let mark = mark_of(table, page);
        let mut v = serde_json::json!({"decimal_mark": mark, u.section.name: lines});
        if !called.is_empty() {
            v["layers"] = called.into();
        }
        // The safety factor of the pressures stands over them.
        let qa = u.fields.iter().position(|f| *f == Field::Own("qa".into()));
        let qa = qa.filter(|_| u.section.name == "pressures" && !u.turned);
        if let Some(fs) = qa.and_then(|c| safety_in(&u.over[c])) {
            let over = table.head.iter().map(|i| &page.lines[*i]);
            let quote = over.clone().find(|l| safety_in(l).as_ref() == Some(&fs));
            let borehole = v["pressures"][0]["borehole"].clone();
            if let Some(quote) = quote {
                v["pressure_methods"] = serde_json::json!([
                    {"borehole": borehole, "fs": fs, "page": table.page, "quote": quote}
                ]);
            }
        }
        mend(&mut v, &part, pages);
        if let Ok(reading) = serde_json::from_value::<Reading>(v) {
            out.answers.push(Answer { part, reading });
        }
    }
    let of_logs = tables
        .logs
        .iter()
        .filter_map(|log| strata(named, tables, log, &uses, pages));
    let of_logs: Vec<Answer> = of_logs.filter(|a| !has_layers(a, &out.answers)).collect();
    out.answers.extend(of_logs);
    // Samples that all say what soil they are of tell more than the layers they are of.
    let samples = out.answers.iter().flat_map(|a| &a.reading.samples);
    let mut by_samples: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for l in samples {
        let (all, with) = by_samples.entry(borehole_key(&l.borehole)).or_default();
        *all += 1;
        *with += usize::from(!absent(&l.uscs));
    }
    by_samples.retain(|_, (all, with)| *all > 2 && *with * 10 >= *all * 9);
    for a in &mut out.answers {
        a.reading.log_layers.retain(|l| {
            name_in(&l.layer).is_empty() || !by_samples.contains_key(&borehole_key(&l.borehole))
        });
    }
    out
}

/// The layers of a log as an answer about its page.
fn strata(
    named: &Named,
    tables: &Tables,
    log: &Log,
    uses: &[Use],
    pages: &[PageText],
) -> Option<Answer> {
    let is = |t: &usize| tables.log_of(&tables.all[*t]) == Some(log);
    let table = (0..tables.all.len()).find(is);
    let whose = table.map(|t| named.whose(tables, t));
    let borehole = whose
        .as_ref()
        .and_then(|w| w.get("borehole"))
        .and_then(Json::as_str);
    let borehole = borehole.map(str::to_string).or(log.borehole.clone())?;
    let of_table = |u: &&Use| table.is_some_and(|t| tables.kinds[u.kind].tables.contains(&t));
    let said = uses.iter().find(of_table).and_then(|u| u.all.get("unit"));
    let unit = said.or(log.unit.as_ref())?;
    let page = pages.iter().find(|p| p.number == log.page)?;
    let one = |s: &crate::logs::Stratum| {
        serde_json::json!({
            "borehole": borehole,
            "layer": s.name,
            "top": s.top.to_string(),
            "bottom": s.bottom.to_string(),
            "unit": unit,
            "page": log.page,
            "quote": page.lines[s.line],
        })
    };
    let lines: Vec<Json> = log.strata.iter().map(one).collect();
    let part = Part::text(vec![log.page]);
    let mut v = serde_json::json!({"decimal_mark": ".", "log_layers": lines});
    mend(&mut v, &part, pages);
    let reading = serde_json::from_value(v).ok()?;
    (!log.strata.is_empty()).then_some(Answer { part, reading })
}

/// Whether `answers` have the layers of the borehole that those of the log `a` are of: a report may
/// have a table of them besides.
fn has_layers(a: &Answer, answers: &[Answer]) -> bool {
    let key = a
        .reading
        .log_layers
        .first()
        .map(|l| borehole_key(&l.borehole));
    let mut layers = answers.iter().flat_map(|a| &a.reading.log_layers);
    layers.any(|l| Some(borehole_key(&l.borehole)) == key)
}

/// The kinds of tables of which two readings say something else: what a column is, in what unit
/// it is, whose a table is.
pub fn differ(a: &Named, b: &Named, tables: &Tables) -> Vec<usize> {
    let said = |n: &Named, k: usize| {
        let mut columns: BTreeSet<(usize, String, Field, bool)> = BTreeSet::new();
        let mut same: BTreeSet<(String, String)> = BTreeSet::new();
        let mut whose: BTreeSet<(usize, String, String)> = BTreeSet::new();
        for l in n
            .kinds
            .iter()
            .filter(|l| kind_of(tables, &l.kind) == Some(k))
        {
            same.insert(("section".into(), l.section.clone()));
        }
        for u in n.uses(tables).into_iter().filter(|u| u.kind == k) {
            same.insert(("turned".into(), format!("{} {}", u.turned, u.heads)));
            if u.section.name == "layer_values" {
                let kind = u.all.get("kind").map_or("value".into(), |k| value_kind(k));
                same.insert(("kind".into(), kind));
            }
            let of = u.fields.iter().enumerate();
            let of = of.filter(|(_, f)| **f != Field::None);
            columns
                .extend(of.map(|(c, f)| (c, u.section.name.to_string(), f.clone(), u.levels[c])));
            for (_, quantity, unit) in u.quantities() {
                let is = u.all.get(&unit).and_then(|g| factor(quantity, g));
                same.insert((unit, is.map(|(u, _)| u).unwrap_or_default()));
            }
            for f in ["lat", "lon"] {
                let side = u.all.get(f).map(|s| (f.to_string(), s.to_uppercase()));
                same.extend(side);
            }
            let needs = |f: &str| u.section.needs.iter().any(|n| n.contains(&f));
            for t in &tables.kinds[k].tables {
                let of = n.whose(tables, *t);
                let own = |f: &str| of.get(f).and_then(Json::as_str).unwrap_or("").to_string();
                let column = |f: &str| u.fields.contains(&Field::Own(f.into()));
                if needs("borehole") && !column("borehole") {
                    whose.insert((*t, "borehole".into(), borehole_key(&own("borehole"))));
                }
                if needs("install") && !column("install") {
                    whose.insert((*t, "install".into(), own("install")));
                }
            }
        }
        (columns, same, whose)
    };
    let all = 0..tables.kinds.len();
    all.filter(|k| said(a, *k) != said(b, *k)).collect()
}

/// What most of `all` are: two at least, and no others as many.
fn most_of<T: PartialEq + Clone>(all: &[T]) -> Option<T> {
    let times = |v: &T| all.iter().filter(|o| *o == v).count();
    let best = all.iter().max_by_key(|v| times(v))?;
    let n = times(best);
    let alone = all.iter().all(|v| v == best || times(v) < n);
    (n > 1 && alone).then(|| best.clone())
}

/// What most of the answers `said` say of the kinds `kinds`, and the kinds of which they say
/// too many things. They are compared by one thing at a time, since each may have a slip of its
/// own: the section, each column, each unit, whose each table is.
pub fn most(said: &[&Named], kinds: &[usize], tables: &Tables) -> (Named, Vec<usize>) {
    let mut out = Named::default();
    let mut left = Vec::new();
    for k in kinds {
        match agreed(said, *k, tables) {
            Some(n) => {
                out.kinds.extend(n.kinds);
                out.tables.extend(n.tables);
            }
            None => left.push(*k),
        }
    }
    (out, left)
}

/// The same of the kind `k` alone; none when there is a thing of which no two say the same, or
/// when what they say together is no answer.
fn agreed(said: &[&Named], k: usize, tables: &Tables) -> Option<Named> {
    let of = |n: &Named| -> Vec<KindLine> {
        let own = n.kinds.iter();
        own.filter(|l| kind_of(tables, &l.kind) == Some(k))
            .cloned()
            .collect()
    };
    let form = |l: &KindLine| (l.section.clone(), l.turned, heads_of(l));
    let said: Vec<(&Named, Vec<KindLine>)> = said
        .iter()
        .map(|n| (*n, of(n)))
        .filter(|(_, l)| !l.is_empty())
        .collect();
    let forms = |l: &[KindLine]| {
        let mut all: Vec<_> = l.iter().map(form).collect();
        all.sort();
        all
    };
    let all: Vec<_> = said.iter().map(|(_, l)| forms(l)).collect();
    let forms = most_of(&all)?;
    // What is passed over is lost and nobody hears of it, and what is written out by its rows
    // takes long: while one of the answers has names for the columns, two are not enough.
    let same = all.iter().filter(|f| **f == forms).count();
    let unnamed = |section: &str| ["none", "rows"].contains(&section);
    if forms.iter().all(|(section, ..)| unnamed(section)) && same < all.len().min(3) {
        return None;
    }
    // Two lines of one section are told apart by nothing but what they say: such an answer
    // counts as a whole.
    if forms.windows(2).any(|two| two[0] == two[1]) {
        let alike = |a: &Named, b: &Named| !differ(a, b, tables).contains(&k);
        let times = |a: &Named| said.iter().filter(|(b, _)| alike(a, b)).count();
        let (best, _) = said.iter().max_by_key(|(n, _)| times(n))?;
        return (times(best) > 1).then(|| best.only(&[k], tables));
    }
    let mut out = Named::default();
    let mut named: Vec<Use> = Vec::new();
    for one in &forms {
        let own = said.iter().flat_map(|(_, l)| l).filter(|l| form(l) == *one);
        let own: Vec<&KindLine> = own.collect();
        let mut line = KindLine {
            columns: Vec::new(),
            all: Vec::new(),
            ..own[0].clone()
        };
        let uses = own.iter().filter_map(|l| Some((*l, Use::of(l, tables)?)));
        let uses: Vec<(&KindLine, Use)> = uses.collect();
        if uses.is_empty() {
            out.kinds.push(line);
            continue;
        }
        for c in 0..uses[0].1.fields.len() {
            let is = |u: &Use| (u.fields[c].clone(), u.levels[c]);
            let is_one = most_of(&uses.iter().map(|(_, u)| is(u)).collect::<Vec<_>>())?;
            let (l, _) = uses.iter().find(|(_, u)| is(u) == is_one)?;
            let name = l.columns.get(c).cloned();
            line.columns.push(name.unwrap_or_else(|| "-".to_string()));
        }
        line.all = told_of_all(&line, &uses, tables)?;
        let whole = Use::of(&line, tables)?;
        // A name two columns have is what two answers say of both, not one of each.
        let agree = |f: &Field| uses.iter().filter(|(_, u)| u.twice(f)).count() > 1;
        if whole.fields.iter().any(|f| whole.twice(f) && !agree(f)) {
            return None;
        }
        named.push(whole);
        out.kinds.push(line);
    }
    let whose = (!named.is_empty()).then_some(&tables.kinds[k].tables);
    for t in whose.into_iter().flatten() {
        let mut line = TableLine {
            tables: vec![name_of(&tables.all[*t])],
            borehole: String::new(),
            install: String::new(),
            layer: String::new(),
            test: String::new(),
        };
        for (f, to) in [
            ("borehole", &mut line.borehole),
            ("install", &mut line.install),
            ("layer", &mut line.layer),
            ("test", &mut line.test),
        ] {
            let own = |n: &Named| {
                let of = n.whose(tables, *t);
                of.get(f).and_then(Json::as_str).unwrap_or("").to_string()
            };
            let is = |v: &String| match f {
                "borehole" => borehole_key(v),
                _ => v.to_lowercase(),
            };
            let all: Vec<String> = said.iter().map(|(n, _)| own(n)).collect();
            let most = most_of(&all.iter().map(is).collect::<Vec<_>>());
            let needed = |u: &Use| {
                let needs = u.section.needs.iter().any(|n| n.contains(&f));
                needs && !u.fields.contains(&Field::Own(f.into()))
            };
            let most = match named.iter().any(needed) {
                true => Some(most?),
                false => most,
            };
            let first = all.iter().find(|v| Some(is(v)) == most);
            to.extend(first.cloned());
        }
        out.tables.push(line);
    }
    let whole = serde_json::to_value(&out).ok()?;
    problems(&whole, tables, &[k]).is_empty().then_some(out)
}

/// What most of the lines `uses` say of every row of a table whose columns are those of `line`;
/// none when there is a unit, or the side of the world, of which no two say the same.
fn told_of_all(line: &KindLine, uses: &[(&KindLine, Use)], tables: &Tables) -> Option<Vec<String>> {
    let one = Use::of(line, tables)?;
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut units: BTreeSet<String> = BTreeSet::new();
    for (_, quantity, unit) in one.quantities() {
        let is = |u: &Use| Some(factor(quantity, u.all.get(&unit)?)?.0);
        let all: Vec<String> = uses.iter().filter_map(|(_, u)| is(u)).collect();
        if !all.is_empty() {
            let most = most_of(&all)?;
            let (_, u) = uses.iter().find(|(_, u)| is(u).as_ref() == Some(&most))?;
            out.insert(unit.clone(), u.all[&unit].clone());
        }
        units.insert(unit);
    }
    let is_unit = |f: &str| {
        let own = one.section.units.iter().any(|(_, _, unit)| *unit == f);
        own || (one.section.name == "layer_values" && param_of(f).is_some())
    };
    let besides = uses.iter().flat_map(|(_, u)| u.all.keys());
    let besides: BTreeSet<&String> = besides.filter(|f| !is_unit(f)).collect();
    for f in besides {
        let is = |u: &Use| match (&f[..], u.all.get(f)) {
            ("kind", v) if one.section.name == "layer_values" => {
                v.map_or("value".to_string(), |v| value_kind(v))
            }
            (_, v) => v.map(|v| v.to_lowercase()).unwrap_or_default(),
        };
        let all: Vec<String> = uses.iter().map(|(_, u)| is(u)).collect();
        let most = match (most_of(&all), &f[..]) {
            (None, "kind" | "lat" | "lon") => return None,
            (most, _) => most.unwrap_or_else(|| all[0].clone()),
        };
        let of = uses.iter().find(|(_, u)| is(u) == most);
        let of = of.and_then(|(_, u)| u.all.get(f));
        out.extend(of.map(|v| (f.clone(), v.clone())));
    }
    Some(out.iter().map(|(f, v)| format!("{f}: {v}")).collect())
}

/// The kinds of tables an answer says nothing about.
pub fn untold(n: &Named, tables: &Tables) -> Vec<usize> {
    let told: BTreeSet<usize> = n
        .kinds
        .iter()
        .filter_map(|l| kind_of(tables, &l.kind))
        .collect();
    (0..tables.kinds.len())
        .filter(|k| !told.contains(k))
        .collect()
}

impl Named {
    /// What is said here of the kinds `kinds` alone.
    pub fn only(&self, kinds: &[usize], tables: &Tables) -> Named {
        let is = |l: &&KindLine| kind_of(tables, &l.kind).is_some_and(|k| kinds.contains(&k));
        let own = kinds.iter().flat_map(|k| &tables.kinds[*k].tables);
        let names: BTreeSet<String> = own.map(|t| name_of(&tables.all[*t])).collect();
        let of = |l: &TableLine| {
            let tables = l.tables.iter().filter(|t| names.contains(*t)).cloned();
            let tables: Vec<String> = tables.collect();
            (!tables.is_empty()).then(|| TableLine {
                tables,
                ..l.clone()
            })
        };
        Named {
            kinds: self.kinds.iter().filter(is).cloned().collect(),
            tables: self.tables.iter().filter_map(of).collect(),
        }
    }

    /// The same with what `other` says of the kinds `kinds` in the place of what was said.
    pub fn with(&self, other: &Named, kinds: &[usize], tables: &Tables) -> Named {
        let rest = (0..tables.kinds.len()).filter(|k| !kinds.contains(k));
        let mut out = self.only(&rest.collect::<Vec<_>>(), tables);
        let other = other.only(kinds, tables);
        out.kinds.extend(other.kinds);
        out.tables.extend(other.tables);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::geology_read::shown_pages;

    /// The tables of pages drawn in signs, and the pages as they are shown.
    fn report(pages: &[&str]) -> (Tables, Vec<PageText>) {
        let pages: Vec<Page> = (1..)
            .zip(pages)
            .map(|(n, art)| Page::drawn(n, art))
            .collect();
        let (shown, _) = shown_pages(&pages);
        (Tables::of(&pages, &shown, &BTreeSet::new()), shown)
    }

    fn named(v: Json) -> Named {
        let mut v = v;
        mend_named(&mut v);
        serde_json::from_value(v).unwrap()
    }

    /// What the rows of the section `section` say in the fields `fields`.
    fn said(told: &Told, section: &str, fields: &[&str]) -> Vec<String> {
        let of = |a: &Answer| serde_json::to_value(&a.reading).unwrap()[section].clone();
        let lines = told
            .answers
            .iter()
            .flat_map(|a| of(a).as_array().unwrap().clone());
        let line = |l: Json| {
            let text = |f: &&str| match &l[*f] {
                Json::String(s) => s.clone(),
                other => other.to_string(),
            };
            fields.iter().map(text).collect::<Vec<_>>().join(" | ")
        };
        lines.map(line).collect()
    }

    fn wrong(v: Json, tables: &Tables) -> Vec<String> {
        let mut v = v;
        mend_named(&mut v);
        let kinds: Vec<usize> = (0..tables.kinds.len()).collect();
        let all = problems(&v, tables, &kinds).into_iter();
        all.map(|p| format!("{} {}", p.pointer, p.message))
            .collect()
    }

    const LOG: &str = "
 Boring B-1, elevation 102.5 ft
 Depth      Type   Blows      N    MC    Unit weight
  (ft)              /6 in         (%)       (pcf)
  2.5       SS 1   3-4-5      9   18.2
  5.0       SS 2   5-7-9     16   21.0      124.6
  7.5       ST 3                  19.4      128.1";

    /// Whatever shape a model gives its answer in, where only one thing can be meant.
    #[test]
    fn an_answer_is_put_in_shape() {
        let want = named(json!({
            "kinds": [{"kind": "K1", "section": "samples", "columns": ["from", "-", "n"],
                "turned": false, "heads": "", "all": ["unit: ft"]}],
            "tables": [{"tables": ["1.1", "2.1"], "borehole": "B-1"}]
        }));
        assert_eq!(want.tables[0].tables, ["1.1", "2.1"]);
        for other in [
            json!([{"kinds": {"k1": {"section": "Samples", "columns": {"1": "from", "3": "n"},
                "all": {"unit": "ft"}}}, "tables": {"tables": "1.1; 2.1", "borehole": "B-1"}}]),
            json!({"kinds": {"kind": "k1", "section": "samples", "columns": "from, -, n",
                "turned": "false", "all": "unit: ft"},
                "tables": [{"table": ["1.1", "2.1"], "borehole": "B-1", "layer": "-"}]}),
        ] {
            assert_eq!(named(other.clone()), want, "{other}");
        }
    }

    /// Each row is a line as if it had been written out by hand: units come from the heading,
    /// the kind of a sample is its letters, and what no column says is said of the table.
    #[test]
    fn a_row_becomes_a_line() {
        let (tables, shown) = report(&[LOG]);
        assert_eq!((tables.all.len(), tables.kinds.len()), (1, 1));
        let answer = named(json!({
            "kinds": [{"kind": "K1", "section": "samples",
                "columns": ["from", "method", "blows", "n", "w", "gamma"]}],
        }));
        assert_eq!(
            wrong(serde_json::to_value(&answer).unwrap(), &tables),
            [""; 0]
        );
        let told = readings(&answer, &tables, &shown);
        let fields = [
            "borehole",
            "from",
            "unit",
            "method",
            "n",
            "w",
            "gamma",
            "gamma_unit",
        ];
        assert_eq!(
            said(&told, "samples", &fields),
            [
                "B-1 | 2.5 | ft | ss | 9 | 18.2 |  | pcf",
                "B-1 | 5.0 | ft | ss | 16 | 21.0 | 124.6 | pcf",
                "B-1 | 7.5 | ft | st |  | 19.4 | 128.1 | pcf",
            ]
        );
        assert_eq!(
            said(&told, "samples", &["quote"])[1],
            "5.0 SS 2 5-7-9 16 21.0 124.6"
        );
        // The lines of the table and of its heading are done with, and no other.
        assert_eq!(told.done[&1], (0..6).collect());
        // A table that is to be written out is not.
        let rows = named(json!({"kinds": [{"kind": "K1", "section": "rows"}]}));
        assert_eq!(rows.by_rows(&tables), [0]);
        // One nothing is wanted of the user is told of, and of no other.
        let none = named(json!({"kinds": [{"kind": "K1", "section": "none"}]}));
        let unused = tables.unused(&none, &BTreeSet::new());
        assert_eq!((unused.len(), &unused[0].pages[..]), (1, "1"));
        assert!(unused[0].heading.contains("Blows /6 in | N"), "{unused:?}");
        for (n, by_rows) in [(&answer, vec![]), (&rows, vec![0]), (&none, vec![0])] {
            assert_eq!(tables.unused(n, &by_rows.into_iter().collect()), []);
        }
        let told = readings(&rows, &tables, &shown);
        assert!(told.answers.is_empty() && told.done.is_empty());
        let part = &tables.rows(&[0])[0];
        assert_eq!(
            (&part.pages[..], &part.lines[..]),
            (&[1][..], &[(3, 6)][..])
        );
    }

    #[test]
    fn what_is_wrong_with_an_answer_is_said() {
        let (tables, _) = report(&[LOG]);
        let columns = |of: &[&str]| {
            json!({"kinds": [{"kind": "K1", "section": "samples",
            "columns": of}]})
        };
        let good = ["from", "-", "blows", "n", "w", "gamma"];
        for (answer, why) in [
            (json!({"kinds": []}), "nothing is said of K1"),
            (
                json!({"kinds": [{"kind": "K7", "section": "none"}]}),
                "no such kind; there are K1",
            ),
            (
                json!({"kinds": [{"kind": "K1", "section": "tests"}]}),
                "no such section",
            ),
            (
                columns(&good[..4]),
                "4 names, and the table 1.1 has 6 columns",
            ),
            (
                columns(&["from", "-", "blows", "n", "water", "gamma"]),
                "'water' is no field",
            ),
            (
                columns(&["-", "-", "blows", "n", "w", "gamma"]),
                "from is not told",
            ),
            (
                columns(&["from", "-", "w", "n", "-", "gamma"]),
                "no number stands there: 3-4-5",
            ),
            (columns(&["from", "-", "blows", "n", "w", "uc"]), "uc_unit"),
            (
                json!({"kinds": [{"kind": "K1", "section": "samples", "turned": true}]}),
                "only layer_values and logs may be turned",
            ),
        ] {
            let all = wrong(answer.clone(), &tables);
            assert!(all.iter().any(|p| p.contains(why)), "{answer}: {all:?}");
        }
        assert_eq!(wrong(columns(&good), &tables), [""; 0]);
        // A unit the heading does not have is asked for, and one it is told wrong is put right.
        let bare = LOG.replace("(pcf)", "     ");
        let (bare, _) = report(&[&bare]);
        assert!(wrong(columns(&good), &bare)[0].contains("the unit gamma_unit"));
        let mut told = columns(&good);
        told["kinds"][0]["all"] = json!(["gamma_unit: feet"]);
        assert_eq!(wrong(told, &tables), [""; 0]);
    }

    /// The name of a borehole or of a layer stands in one of its rows: the first, or the
    /// middle one. The depths tell which; where they do not, nobody is named.
    #[test]
    fn a_name_is_of_all_its_rows() {
        let of = |names: [&str; 5], depths: [&str; 5]| {
            let rows: Vec<Vec<String>> = (0..5)
                .map(|r| vec![names[r].to_string(), depths[r].to_string()])
                .collect();
            let table = Table {
                page: 1,
                number: 1,
                lines: (0..5).collect(),
                rows,
                columns: vec![(0, 100), (200, 300)],
                head: Vec::new(),
                heads: vec![String::new(); 2],
                first: 0,
                last: 4,
                beside: BTreeMap::new(),
            };
            let follows = |r: usize| {
                let depth = |r: usize| table.rows[r][1].parse::<f64>().ok();
                Some(depth(r)? >= depth(r - 1)?)
            };
            spread(&table, 0, &follows).join(" ")
        };
        let down = ["1", "2", "1", "2", "3"];
        assert_eq!(
            of(["BH-1", "", "BH-2", "", ""], down),
            "BH-1 BH-1 BH-2 BH-2 BH-2"
        );
        let middle = ["1", "2", "3", "1", "1"];
        assert_eq!(
            of(["", "BH-1", "", "BH-2", "BH-3"], middle),
            "BH-1 BH-1 BH-1 BH-2 BH-3"
        );
        // The last row is of nobody that can be told, so none of them is.
        assert_eq!(of(["", "BH-1", "", "BH-2", ""], middle), "    ");
        let middle = ["1", "2", "3", "1", "1"];
        assert_eq!(
            of(["BH-1", "\"", "\"", "BH-2", "do"], middle),
            "BH-1 BH-1 BH-1 BH-2 BH-2"
        );
    }

    /// A table on its side: a quantity in each row and a layer in each column. Of the two design
    /// values that Russian reports print the one for the deformations is taken.
    #[test]
    fn a_table_on_its_side() {
        let (tables, shown) = report(&["
 Property              Layer 1   Layer 2   Layer 3
 Density, g/cm3           1.85      1.92      1.98
 Cohesion, kPa              18        24         2
 Friction angle, deg        16        19        32"]);
        assert_eq!(tables.kinds[0].names.len(), 3);
        let answer = named(
            json!({"kinds": [{"kind": "K1", "section": "layer_values", "turned": true,
            "columns": ["density", "cohesion", "friction_angle"], "heads": "layer",
            "all": ["kind: normative"]}]}),
        );
        assert_eq!(
            wrong(serde_json::to_value(&answer).unwrap(), &tables),
            [""; 0]
        );
        let told = readings(&answer, &tables, &shown);
        let values = said(&told, "layer_values", &["layer", "param", "v", "unit"]);
        assert_eq!(values.len(), 9);
        assert!(
            values.contains(&"2 | density | 1.92 | g/cm3".to_string()),
            "{values:?}"
        );
        assert!(
            values.contains(&"3 | friction_angle | 32 | deg".to_string()),
            "{values:?}"
        );

        let (tables, shown) = report(&["
 Layer    Cohesion, kPa   c at 0.85   c at 0.95
 1                   24          21          17
 2                   31          28          22
 3                   12          10           8"]);
        let columns = [
            "layer",
            "cohesion normative",
            "cohesion design",
            "cohesion design",
        ];
        let answer = named(json!({"kinds": [{"kind": "K1", "section": "layer_values",
            "columns": columns, "all": ["cohesion: kPa"]}]}));
        let told = readings(&answer, &tables, &shown);
        let values = said(&told, "layer_values", &["layer", "kind", "v"]);
        assert_eq!(values.len(), 6, "{values:?}");
        assert!(
            values.contains(&"1 | design | 21".to_string()),
            "{values:?}"
        );
    }

    /// `Unit 2: clay` is a number and a name; the heading of a column tells that it has levels, that
    /// a pressure is the allowable one, and in what country the hole is.
    #[test]
    fn what_stands_in_a_cell_and_over_it_is_understood() {
        let (tables, shown) = report(&["
 Hole     Stratum         Top (mPD)   Base (mPD)      Lat         Lon
 DH1      Unit 1: fill       +12.40       +10.90   22.31     114.17
 DH1      Unit 2: clay       +10.90        -2.60   22.31     114.17
 DH2      Unit 2: clay       +11.10        -3.00   22.32     114.18"]);
        let answer = |section: &str, columns: [&str; 6], all: &str| {
            named(
                json!({"kinds": [{"kind": "K1", "section": section, "columns": columns,
                "all": [all, "unit: m"]}]}),
            )
        };
        let layers = answer(
            "log_layers",
            ["borehole", "layer", "top", "bottom", "-", "-"],
            "",
        );
        let told = readings(&layers, &tables, &shown);
        let rows = said(&told, "log_layers", &["borehole", "layer", "top", "bottom"]);
        assert_eq!(rows[1], "DH1 | 2 | elevation +10.90 | elevation -2.60");
        let names = said(&told, "layers", &["layer", "name"]);
        assert_eq!(names, ["1 | fill", "2 | clay"]);
        // Said or not, it is the same answer.
        let other = [
            "borehole",
            "layer",
            "top elevation",
            "bottom elevation",
            "-",
            "-",
        ];
        let other = answer("log_layers", other, "");
        assert_eq!(differ(&layers, &other, &tables), [0; 0]);
        let turned = ["borehole", "layer", "bottom", "top", "-", "-"];
        assert_eq!(
            differ(&layers, &answer("log_layers", turned, ""), &tables),
            [0]
        );
        let logs = answer("logs", ["borehole", "-", "-", "-", "lat", "lon"], "lon: W");
        let rows = said(&readings(&logs, &tables, &shown), "logs", &["lat", "lon"]);
        assert_eq!(rows[0], "22.31 | 114.17 W");
        assert_eq!(untold(&Named::default(), &tables), [0]);
    }

    /// Of several answers what two say of a thing stands, whoever has a slip in another; what no
    /// two say alike is asked again, and so is what comes out as no answer.
    #[test]
    fn most_of_the_answers_are_right_of_each_thing() {
        let (tables, _) = report(&[LOG, &LOG.replace("B-1", "B-2")]);
        assert_eq!((tables.all.len(), tables.kinds.len()), (2, 1));
        let good = ["from", "method", "blows", "n", "w", "gamma"];
        let answer = |columns: [&str; 6], unit: &str, second: &str| {
            named(json!({
                "kinds": [{"kind": "K1", "section": "samples", "columns": columns,
                    "all": [format!("gamma_unit: {unit}"), "unit: ft"]}],
                "tables": [{"tables": ["1.1"], "borehole": "B-1"},
                    {"tables": ["2.1"], "borehole": second}],
            }))
        };
        let right = answer(good, "pcf", "B-2");
        let turned = answer(["from", "method", "n", "blows", "w", "gamma"], "pcf", "B-2");
        let unit = answer(good, "t/m3", "B-2");
        let whose = answer(good, "pcf", "B-1");
        let short = answer(["from", "method", "blows", "n", "gamma", "w"], "pcf", "B-2");
        let rows = named(json!({"kinds": [{"kind": "K1", "section": "rows"}]}));
        let none = named(json!({"kinds": [{"kind": "K1", "section": "none"}]}));
        let most = |all: &[&Named]| {
            let (n, left) = most(all, &[0], &tables);
            assert_eq!(n.kinds.is_empty(), left == [0], "{n:?}");
            (left.is_empty(), differ(&n, &right, &tables).is_empty())
        };
        // Each has a slip of its own, and none of them comes out.
        assert_eq!(most(&[&turned, &unit, &whose]), (true, true));
        assert_eq!(most(&[&rows, &whose, &right]), (true, true));
        assert_eq!(most(&[&right, &turned, &right]), (true, true));
        // Two that agree in a slip are not told from two that are right.
        assert_eq!(most(&[&unit, &unit, &right]), (true, false));
        // Three things of one column, or two answers against two.
        assert_eq!(most(&[&turned, &short, &rows]), (false, false));
        assert_eq!(most(&[&rows, &unit, &right]), (false, false));
        assert_eq!(most(&[&right, &whose]), (false, false));
        assert_eq!(most(&[&right, &whose, &whose, &unit]), (false, false));
        assert_eq!(most(&[&turned, &short, &rows, &right, &unit]), (true, true));
        // What one of them can name is neither dropped nor written out for two others.
        assert_eq!(most(&[&none, &right, &none]), (false, false));
        assert_eq!(most(&[&rows, &right, &rows]), (false, false));
        assert_eq!(most(&[&none, &right, &none, &right, &unit]), (true, true));
        assert_eq!(most(&[&none, &right, &none, &none, &unit]), (true, false));
        // Two columns do not get one name from different answers.
        let double = answer(
            ["from", "method", "blows", "blows", "w", "gamma"],
            "pcf",
            "B-2",
        );
        assert_eq!(most(&[&right, &turned, &double]), (false, false));
        assert_eq!(most(&[&double, &turned, &double]), (true, false));
    }

    /// The line over a table that names its borehole is one more answer to whose the table is.
    #[test]
    fn a_line_over_a_table_says_whose_it_is() {
        let (tables, _) = report(&[LOG, &LOG.replace("Boring B-1", "Borings B-1 and B-2, B-2")]);
        let of = |borehole: &str| {
            named(json!({
                "kinds": [{"kind": "K1", "section": "samples",
                    "columns": ["from", "method", "blows", "n", "w", "gamma"]}],
                "tables": [{"tables": ["1.1"], "borehole": borehole},
                    {"tables": ["2.1"], "borehole": "B-3"}],
            }))
        };
        let (right, wrong) = (of("B - 1"), of("B-2"));
        // A line that names several says nothing of one of them.
        let own = right.by_titles(&tables);
        assert_eq!(differ(&right, &own, &tables), [0; 0]);
        let own = wrong.by_titles(&tables);
        assert_eq!(differ(&wrong, &own, &tables), [0]);
        assert_eq!(differ(&right, &own, &tables), [0; 0]);
        // Against two who are wrong it takes two who are right.
        assert_eq!(most(&[&wrong, &wrong, &own, &right], &[0], &tables).1, [0]);
        let all = [&wrong, &wrong, &own, &right, &right, &right];
        let (n, left) = most(&all, &[0], &tables);
        assert_eq!((differ(&n, &right, &tables), left), (vec![], vec![]));
    }

    /// A table of which an answer says two things, what the layers are and what they are like, has
    /// each of them counted by itself; one of whom two lines go to the same place counts whole.
    #[test]
    fn two_lines_about_a_table_are_counted_apart() {
        let (tables, _) = report(&["
 Layer    Soil        Unit weight    Unit weight      E
                      normative       design
                       (kN/m3)       (kN/m3)       (MPa)
  1       Fill           17.5          16.9          6
  2       Clay           19.1          18.7         17
  3       Sand           19.6          19.2         28"]);
        assert_eq!(tables.kinds.len(), 1);
        let layers =
            json!({"kind": "K1", "section": "layers", "columns": ["layer", "name", "-", "-", "-"]});
        let values = |columns: [&str; 5], all: &str| json!({"kind": "K1", "section": "layer_values", "columns": columns, "all": [all]});
        let good = [
            "layer",
            "-",
            "unit_weight normative",
            "unit_weight design",
            "modulus",
        ];
        let turned = [
            "layer",
            "-",
            "unit_weight design",
            "unit_weight normative",
            "modulus",
        ];
        let of = |lines: &[&Json]| named(json!({"kinds": lines}));
        let right = of(&[&layers, &values(good, "modulus: MPa")]);
        let slip = of(&[&values(turned, "modulus: MPa"), &layers]);
        let unit = of(&[&layers, &values(good, "modulus: kPa")]);
        let less = of(&[&values(good, "modulus: MPa")]);
        let (n, left) = most(&[&slip, &unit, &less], &[0], &tables);
        assert!(left.is_empty() && n.kinds.len() == 2, "{n:?}");
        assert_eq!(differ(&n, &right, &tables), [0; 0]);
        // The normative values in one line and those to build by in another.
        let one = values(["layer", "-", "unit_weight", "-", "-"], "kind: normative");
        let other = values(["layer", "-", "-", "unit_weight", "-"], "kind: design");
        let two = of(&[&one, &other]);
        let (n, left) = most(&[&two, &right, &two], &[0], &tables);
        assert_eq!((n, left), (two.clone(), Vec::new()));
        assert_eq!(most(&[&two, &right, &unit], &[0], &tables).1, [0]);
    }

    #[test]
    fn a_number_is_taken_out_of_its_cell() {
        for (cell, want) in [
            ("35.38 (Lp)", "35.38"),
            ("1.50 (5')", "1.50"),
            ("> 50", ">50"),
            ("-1.20 m", "-1.20"),
            ("NAP -3,80", "-3,80"),
            ("El. +4.20", "+4.20"),
            ("120 kPa", "120"),
            ("0.7 - 1.5", "0.7 - 1.5"),
            ("-", "-"),
            ("R", "R"),
        ] {
            assert_eq!(measure(cell), want, "{cell}");
        }
        assert_eq!(depths("1.50 \u{2013} 1.95 m"), ["1.50", "1.95"]);
        assert_eq!(depths("3.00"), ["3.00", ""]);
    }
}
