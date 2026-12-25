// SPDX-License-Identifier: AGPL-3.0-or-later
//! The numbers, units and words of site investigation reports (PR 3.9): what
//! `data/geology_units.json` and `data/geology_words.json` say, and how a value printed in
//! a report becomes a value of the model. The language model copies a number and its unit
//! as printed; turning them into millimetres, kN/m³ or kPa is done here, never by the
//! model.
//!
//! * [`number`]: a number as printed, with the report's decimal mark (which the model
//!   names), and how many decimals it was printed with: a check "to the last printed
//!   digit" needs them.
//! * [`convert`]: a printed value in its unit to the unit of a field of the model, kept as
//!   printed when the units are the same, else rounded to the places of the field.
//! * [`spt`]: the blows of an SPT as printed (`9`, `3-4-5`, `50/4"`, `R`, `>50`).
//! * [`borehole_key`]: the name of a borehole without its prefix (`BH – 1`, `B-1`,
//!   a Russian `borehole 1` and `ZK1` are all borehole 1).
//! * [`soil_of`]: the kind of soil a layer's name says.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;
use sikkatu_model::SoilKind;

/// The units, compiled in.
pub const GEOLOGY_UNITS: &str = include_str!("../../data/geology_units.json");
/// The words, compiled in.
pub const GEOLOGY_WORDS: &str = include_str!("../../data/geology_words.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitRow {
    unit: String,
    factor: f64,
    spellings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Quantity {
    units: Vec<UnitRow>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnitsFile {
    #[allow(dead_code)]
    note: String,
    quantities: BTreeMap<String, Quantity>,
    spt_drive_mm: i64,
    refusal_marks: Vec<String>,
    refusal_blows: u32,
}

/// The table of units.
pub struct Units {
    /// quantity -> (unit, factor, spellings as [`unit_key`] writes them).
    quantities: BTreeMap<String, Vec<(String, f64, Vec<String>)>>,
    /// How far one SPT sample reaches below the depth printed for it.
    pub spt_drive_mm: i64,
    pub refusal_marks: Vec<String>,
    pub refusal_blows: u32,
}

/// `data/geology_units.json`.
pub fn units() -> &'static Units {
    static U: OnceLock<Units> = OnceLock::new();
    U.get_or_init(|| {
        let f: UnitsFile = serde_json::from_str(GEOLOGY_UNITS)
            .expect("data/geology_units.json: note, quantities, spt_drive_mm, refusal");
        Units {
            quantities: f
                .quantities
                .into_iter()
                .map(|(q, v)| {
                    let rows = v
                        .units
                        .into_iter()
                        .map(|u| {
                            let sp = u.spellings.iter().map(|s| unit_key(s)).collect();
                            (u.unit, u.factor, sp)
                        })
                        .collect();
                    (q, rows)
                })
                .collect(),
            spt_drive_mm: f.spt_drive_mm,
            refusal_marks: f.refusal_marks.iter().map(|m| m.to_lowercase()).collect(),
            refusal_blows: f.refusal_blows,
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WordsFile {
    #[allow(dead_code)]
    note: String,
    boreholes: Vec<String>,
    layers: Vec<String>,
    nothing: Vec<String>,
    safety: Vec<String>,
    numbers: Vec<String>,
    to: Vec<String>,
    levels: Vec<String>,
    all: Vec<String>,
    params: BTreeMap<String, Vec<String>>,
    kinds: BTreeMap<String, Vec<String>>,
    installs: BTreeMap<String, Vec<String>>,
    also: BTreeMap<String, Vec<String>>,
    soils: Vec<(SoilKind, Vec<String>)>,
    soils_noun_first: Vec<(SoilKind, Vec<String>)>,
    with: Vec<String>,
    formulas: BTreeMap<String, Vec<String>>,
}

/// The words of reports.
pub struct Words {
    /// Longest first.
    pub boreholes: Vec<String>,
    /// What a layer is called before its number, longest first.
    pub layers: Vec<String>,
    /// What a cell with no value may say.
    pub nothing: Vec<String>,
    /// What a safety factor is called before its number, longest first.
    pub safety: Vec<String>,
    /// The word for a number between a name and its digits, longest first.
    pub numbers: Vec<String>,
    /// The word between the ends of a range.
    pub to: Vec<String>,
    /// What says that the numbers of a column are levels over the sea and no depths.
    pub levels: Vec<String>,
    /// How all things of a kind are called: all boreholes.
    pub all: Vec<String>,
    pub params: BTreeMap<String, Vec<String>>,
    pub kinds: BTreeMap<String, Vec<String>>,
    pub installs: BTreeMap<String, Vec<String>>,
    /// More words for the same kinds and installs, that no request has in it.
    pub also: BTreeMap<String, Vec<String>>,
    /// The words for soils, the longest first.
    pub soils: Vec<SoilWord>,
    /// The words after which something is named that there is little of.
    pub with: Vec<String>,
    pub formulas: BTreeMap<String, Vec<String>>,
}

/// A word for a kind of soil.
pub struct SoilWord {
    pub word: Vec<char>,
    pub kind: SoilKind,
    /// Whether its language names the soil first and then says of what sort it is.
    pub noun_first: bool,
}

/// `data/geology_words.json`.
pub fn words() -> &'static Words {
    static W: OnceLock<Words> = OnceLock::new();
    W.get_or_init(|| {
        let f: WordsFile = serde_json::from_str(GEOLOGY_WORDS)
            .expect("data/geology_words.json: boreholes, params, kinds, installs, soils");
        let sorted = |all: &[String]| {
            let mut all: Vec<String> = all.iter().map(|w| w.to_lowercase()).collect();
            all.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
            all
        };
        let of = |all: &[(SoilKind, Vec<String>)], noun_first: bool| -> Vec<SoilWord> {
            let one = |(kind, words): &(SoilKind, Vec<String>)| {
                let kind = *kind;
                let words: Vec<Vec<char>> = words
                    .iter()
                    .map(|w| w.to_lowercase().chars().collect())
                    .collect();
                let word = move |word| SoilWord {
                    word,
                    kind,
                    noun_first,
                };
                words.into_iter().map(word)
            };
            all.iter().flat_map(one).collect()
        };
        let mut soils = of(&f.soils, false);
        soils.extend(of(&f.soils_noun_first, true));
        soils.sort_by(|a, b| b.word.len().cmp(&a.word.len()).then(a.word.cmp(&b.word)));
        Words {
            boreholes: sorted(&f.boreholes),
            layers: sorted(&f.layers),
            nothing: sorted(&f.nothing),
            safety: sorted(&f.safety),
            numbers: sorted(&f.numbers),
            to: sorted(&f.to),
            levels: sorted(&f.levels),
            all: sorted(&f.all),
            params: f.params,
            kinds: f.kinds,
            installs: f.installs,
            also: f.also,
            soils,
            with: sorted(&f.with),
            formulas: f.formulas,
        }
    })
}

/// The glossary the request of the model carries: the parameters of layers, the kinds
/// of values and of piles, each with its words in the languages of reports.
pub fn glossary() -> String {
    let w = words();
    let mut out = Vec::new();
    for (name, list) in w.params.iter().chain(&w.kinds).chain(&w.installs) {
        out.push(format!("{name}: {}", list.join(", ")));
    }
    out.join("\n")
}

/// Whether the heading of a column says that its numbers are levels over the sea and no depths:
/// `Van [m NAP]`, `Level (mPD)`. The words are those of `levels`; one with a star is the beginning
/// of a word, and signs in the words are nothing.
pub fn is_of_levels(heading: &str) -> bool {
    // Every word with a space on both sides; signs of Chinese and Thai print have no words.
    let spaced = |t: &str| -> String {
        let one = |c: char| {
            if c.is_alphanumeric() || c > '\u{e00}' {
                c
            } else {
                ' '
            }
        };
        let t: String = t.to_lowercase().chars().map(one).collect();
        format!(" {} ", t.split_whitespace().collect::<Vec<_>>().join(" "))
    };
    let own = spaced(heading);
    words().levels.iter().any(|w| {
        let part = w.trim_end_matches('*');
        let word = spaced(part);
        match (part.contains(|c| c > '\u{e00}'), part.len() < w.len()) {
            (true, _) => own.contains(word.trim()),
            (false, true) => own.contains(word.trim_end()),
            (false, false) => own.contains(&word),
        }
    })
}

/// Which of the kinds or installs `of` a text says, by its longest word that is one of theirs.
pub fn said_of(of: &BTreeMap<String, Vec<String>>, text: &str) -> Option<String> {
    let low = text.to_lowercase();
    let more = |name: &String| words().also.get(name).into_iter().flatten();
    let all = of.iter().flat_map(|(name, own)| {
        let words = own.iter().chain(more(name));
        words.map(move |w| (name, w.to_lowercase()))
    });
    let held = all.filter(|(_, w)| !w.is_empty() && low.contains(w.as_str()));
    let longest = held.max_by_key(|(_, w)| w.chars().count());
    longest.map(|(name, _)| name.clone())
}

/// A text with its letters and what they are in lower case, letter by letter.
struct Letters {
    chars: Vec<char>,
    low: Vec<char>,
}

impl Letters {
    fn of(text: &str) -> Letters {
        let chars: Vec<char> = text.chars().collect();
        let lower = |c: &char| c.to_lowercase().next().unwrap_or(*c);
        let low = chars.iter().map(lower).collect();
        Letters { chars, low }
    }

    /// Whether `word` stands at `i`, and not within another word.
    fn stands(&self, i: usize, word: &[char]) -> bool {
        // The words of some languages have no spaces between them.
        let latin = |c: char| c < '\u{600}' || ('\u{1e00}'..'\u{2000}').contains(&c);
        let spaced = |c: char| c.is_alphanumeric() && latin(c);
        self.low[i..].starts_with(word) && !(i > 0 && spaced(word[0]) && spaced(self.low[i - 1]))
    }

    fn at(&self, i: usize) -> Option<char> {
        self.low.get(i).copied()
    }

    /// Where the digits of a number begin that `word` at `i` is the name of: after spaces, a
    /// dash, the word for a number.
    fn number(&self, i: usize, word: &[char]) -> usize {
        let part = |c: &char| " -.:#_\u{2013}\u{2014}\u{2116}\u{a0}".contains(*c);
        let skip = |from: usize| from + self.low[from..].iter().take_while(|c| part(c)).count();
        let from = skip(i + word.len());
        let named = words()
            .numbers
            .iter()
            .map(|w| w.chars().collect::<Vec<char>>());
        let mut named = named.filter(|w| self.low[from..].starts_with(w));
        named.next().map_or(from, |w| skip(from + w.len()))
    }

    fn text(&self, from: usize, to: usize) -> String {
        self.chars[from..to].iter().collect()
    }
}

/// The names of boreholes in `text`, as they are printed there (PR 6.9): one of the words for a
/// borehole with a number after it, `BH \u{2013} 1` of `Calculation for BH \u{2013} 1`; there is
/// none in `Table B-1.1`.
pub fn labels_in(text: &str) -> Vec<String> {
    let t = Letters::of(text);
    let next = |i: usize| t.at(i).filter(|c| c.is_alphanumeric());
    // Where the name ends that begins at `i` with `word`.
    let end = |i: usize, word: &str| -> Option<usize> {
        let word: Vec<char> = word.chars().collect();
        if !t.stands(i, &word) {
            return None;
        }
        let from = t.number(i, &word);
        // One letter by itself may be anything.
        let dash = t.low[i + word.len()..from]
            .iter()
            .any(|c| ['-', '\u{2013}'].contains(c));
        if word.len() == 1 && from > i + 1 && !dash {
            return None;
        }
        let digits = t.low[from..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count();
        let mut to = from + digits;
        // `BH-2a`
        if next(to).is_some_and(char::is_alphabetic) && next(to + 1).is_none() {
            to += 1;
        }
        let part_of_more = t.at(to) == Some('.') && next(to + 1).is_some();
        (digits > 0 && digits < 4 && next(to).is_none() && !part_of_more).then_some(to)
    };
    // `BORING NUMBER SB-1`: after the word for a number the name may be any that has a digit.
    let named = |i: usize, word: &str| -> Option<(usize, usize)> {
        let word: Vec<char> = word.chars().collect();
        if word.len() < 2 || !t.stands(i, &word) {
            return None;
        }
        let part = |c: &char| " .:#_\u{a0}\u{ff1a}".contains(*c);
        let skip = |from: usize| from + t.low[from..].iter().take_while(|c| part(c)).count();
        let from = skip(i + word.len());
        let mut numbers = words()
            .numbers
            .iter()
            .map(|w| w.chars().collect::<Vec<char>>());
        let from = skip(from + numbers.find(|w| t.low[from..].starts_with(w))?.len());
        let of_name = |c: &char| c.is_ascii_alphanumeric() || "-/\u{2013}".contains(*c);
        let len = t.low[from..].iter().take_while(|c| of_name(c)).count();
        let name = &t.low[from..from + len];
        let digits = name.iter().filter(|c| c.is_ascii_digit()).count();
        let ends = name.first().zip(name.last());
        let whole = ends.is_some_and(|(a, b)| a.is_alphanumeric() && b.is_alphanumeric());
        (whole && len <= 10 && digits > 0).then_some((from, from + len))
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.low.len() {
        let known = || words().boreholes.iter();
        if let Some(to) = known().find_map(|w| end(i, w)) {
            out.push(t.text(i, to));
            i = to;
        } else if let Some((from, to)) = known().find_map(|w| named(i, w)) {
            out.push(t.text(from, to));
            i = to;
        } else {
            i += 1;
        }
    }
    out
}

/// The boreholes a name stands for, when it is one for several (PR 6.9): `BH1 to BH4`, `BH-1,
/// BH-3`, `All boreholes`; none when it is the name of one. `known` are the boreholes of the
/// report by their keys; a short name (`BH1-4`, `BH-1, 2`) is one for several only when these
/// are all among them, and it is none of them itself.
pub fn boreholes_of(name: &str, known: &BTreeMap<String, String>) -> Vec<String> {
    if known.contains_key(&borehole_key(name)) {
        return Vec::new();
    }
    let low = name.to_lowercase();
    let is_all = |w: &&str| words().all.iter().any(|a| a == w);
    let of_all = || {
        let mut all = low
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty());
        let near = |w: &String| !w.is_ascii() && low.contains(w.as_str());
        all.any(|w| is_all(&w)) || words().all.iter().any(near)
    };
    if !low.contains(|c: char| c.is_ascii_digit()) {
        return if of_all() {
            known.values().cloned().collect()
        } else {
            Vec::new()
        };
    }
    let labels = labels_in(name);
    // The number at the end of a name, and what is before it.
    let parted = |label: &str| {
        let digits = label.chars().rev().take_while(char::is_ascii_digit).count();
        let at = label.len() - digits;
        let n: Option<u32> = label[at..].parse().ok();
        n.map(|n| (label[..at].to_string(), n, digits))
    };
    let between = |a: &str, b: &str| {
        let from = name.find(a)? + a.len();
        let to = from + name[from..].find(b)?;
        Some(name[from..to].trim().to_lowercase())
    };
    let is_to = |t: &str| {
        let dash = |c: char| {
            "-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}~\u{ff5e}\u{223c}\u{2026}.".contains(c)
        };
        (!t.is_empty() && t.chars().all(dash)) || words().to.iter().any(|w| w == t)
    };
    let run = |(prefix, from, digits): (String, u32, usize), to: u32| -> Vec<String> {
        let wide = if from.to_string().len() < digits {
            digits
        } else {
            0
        };
        (from..=to).map(|n| format!("{prefix}{n:0wide$}")).collect()
    };
    let is_run = |from: u32, to: u32| from < to && to - from <= 50;
    match &labels[..] {
        [a, b] if between(a, b).is_some_and(|t| is_to(&t)) => {
            let (Some(first), Some((_, to, _))) = (parted(a), parted(b)) else {
                return Vec::new();
            };
            if is_run(first.1, to) {
                run(first, to)
            } else {
                Vec::new()
            }
        }
        [_, _, ..] => labels,
        // The first with its word, the others by their numbers alone.
        [a] => {
            let rest = &name[name.find(a.as_str()).unwrap_or(0) + a.len()..];
            let numbers = numbers_as_printed(rest);
            let all: Option<Vec<u32>> = numbers.iter().map(|n| n.parse().ok()).collect();
            let (Some(first), Some(all)) = (parted(a), all.filter(|n| !n.is_empty())) else {
                return Vec::new();
            };
            let until = rest
                .find(&numbers[0])
                .map(|i| rest[..i].trim().to_lowercase());
            let several = match &all[..] {
                [to] if until.is_some_and(|t| is_to(&t)) && is_run(first.1, *to) => run(first, *to),
                more => {
                    let more = more.iter().map(|n| format!("{}{n}", first.0));
                    [a.clone()].into_iter().chain(more).collect()
                }
            };
            let are = |all: &[String]| all.iter().all(|l| known.contains_key(&borehole_key(l)));
            if are(&several) {
                several
            } else {
                Vec::new()
            }
        }
        [] => Vec::new(),
    }
}

/// The safety factor a text names: `5.0` of `Allowable pressure, ton/m2 F.S.= 5.0`.
pub fn safety_in(text: &str) -> Option<String> {
    let t = Letters::of(text);
    let words = || {
        words()
            .safety
            .iter()
            .map(|w| w.chars().collect::<Vec<char>>())
    };
    let of = |i: usize| {
        let word = words().find(|w| t.stands(i, w))?;
        let from = i + word.len();
        let part = |c: &char| " =:.\u{a0}\u{ff1a}".contains(*c);
        let from = from + t.low[from..].iter().take_while(|c| part(c)).count();
        let is = |c: &char| c.is_ascii_digit() || ".,".contains(*c);
        let len = t.low[from..].iter().take_while(|c| is(c)).count();
        let number = t.text(from, from + len);
        let number = number.trim_end_matches(['.', ',']).to_string();
        Some(number).filter(|n| !n.is_empty())
    };
    (0..t.low.len()).find_map(of)
}

/// The number of a layer without the word for one (PR 6.9): `2` of the Russian name of a soil
/// element with its number, `Layer 2` and `Unit 2: clay`, `III` of `Estrato III`, the ringed
/// digit of a Chinese name. A text without such a word is the number itself.
pub fn layer_id(text: &str) -> String {
    layer_parts(text).0
}

/// The number of a layer and what else its name says: `2` and `clay` of `Unit 2: clay`.
pub fn layer_parts(text: &str) -> (String, String) {
    let t = Letters::of(text.trim());
    let numbered = |c: char| c.is_ascii_digit() || ('\u{2460}'..='\u{24ff}').contains(&c);
    let ends = |c: &char| c.is_whitespace() || "()[],;:\u{ff08}\u{ff09}\u{5c42}".contains(*c);
    let len = |from: usize| t.low[from..].iter().take_while(|c| !ends(c)).count();
    let roman = |from: usize| {
        let own = &t.low[from..from + len(from)];
        let plain = own
            .iter()
            .rev()
            .skip_while(|c| ".-\u{2013}".contains(**c))
            .count();
        plain > 0 && own[..plain].iter().all(|c| "ivx".contains(*c))
    };
    let of = |i: usize| {
        let word = words()
            .layers
            .iter()
            .map(|w| w.chars().collect::<Vec<char>>());
        let mut all = word
            .filter(|w| t.stands(i, w))
            .map(|w| (w.len(), t.number(i, &w)));
        let is = |(len, from): &(usize, usize)| {
            let parted = *from > i + len;
            t.at(*from).is_some_and(numbered) || (parted && *from < t.low.len() && roman(*from))
        };
        let (_, from) = all.find(is)?;
        let to = from + len(from);
        let id = t
            .text(from, to)
            .trim_end_matches(['.', '-', '\u{2013}'])
            .to_string();
        let more = t.text(to, t.low.len());
        let signs =
            |c: char| c.is_whitespace() || "-:.,;\u{2013}\u{2014}\u{ff1a}\u{5c42}()".contains(c);
        let more = more.trim_matches(signs).to_string();
        let words = more.chars().filter(|c| c.is_alphabetic()).count() > 1;
        Some((id, if words { more } else { String::new() }))
    };
    (0..t.low.len()).find_map(of).unwrap_or_else(|| {
        let own = text.trim();
        // `②层`
        let ringed = own
            .strip_suffix('\u{5c42}')
            .filter(|r| r.chars().any(numbered));
        (ringed.unwrap_or(own).to_string(), String::new())
    })
}

/// The units of `quantity` in a few words, for whoever has named another.
pub fn units_of(quantity: &str) -> String {
    let of = units().quantities.get(quantity).into_iter().flatten();
    let names: Vec<&str> = of.map(|(name, _, _)| &name[..]).collect();
    names.join(", ")
}

/// A unit as it is compared: lower case, no spaces, `\u{b2}` and `\u{b3}` as `2` and `3`, no `^`
/// and no dot at the end, `kN.m-3` as `kn/m3`.
pub fn unit_key(u: &str) -> String {
    let one = |c: char| -> &'static str {
        match c {
            '\u{b2}' => "2",
            '\u{b3}' => "3",
            '\u{207b}' | '\u{2212}' | '\u{2013}' => "-",
            '\u{2019}' | '\u{2032}' => "'",
            '\u{201d}' | '\u{2033}' => "\"",
            '\u{b7}' | '\u{22c5}' | '\u{2022}' => ".",
            '\u{ff0f}' | '\u{2215}' | '\u{2044}' => "/",
            // The units that are one sign in Chinese, Japanese and Korean print.
            '\u{33a1}' => "m2",
            '\u{33a5}' => "m3",
            '\u{33a0}' => "cm2",
            '\u{33a4}' => "cm3",
            '\u{339d}' => "cm",
            '\u{339c}' => "mm",
            '\u{338f}' => "kg",
            '\u{33aa}' => "kpa",
            '\u{33ab}' => "mpa",
            _ => "",
        }
    };
    let mut s = String::new();
    for c in u.chars().filter(|c| !c.is_whitespace() && *c != '^') {
        match one(c) {
            "" => s.extend(c.to_lowercase()),
            known => s.push_str(known),
        }
    }
    let over = [
        ("mm-2", "mm2"),
        ("cm-2", "cm2"),
        ("cm-3", "cm3"),
        ("m-2", "m2"),
        ("m-3", "m3"),
    ];
    if let Some((sign, under)) = over.iter().find(|(sign, _)| s.ends_with(sign)) {
        let force = s.trim_end_matches(sign).trim_end_matches('.');
        s = format!("{force}/{under}");
    }
    s.trim_end_matches('.').to_string()
}

/// A number as printed: its value and the number of decimals it was printed with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Printed {
    pub v: f64,
    pub decimals: u32,
}

impl Printed {
    /// Half a unit of the last printed digit: how far the printed number may be from
    /// the one it was rounded from.
    pub fn half_unit(&self) -> f64 {
        0.5 / pow10(self.decimals)
    }
}

/// 10 to the power `n`, exactly for the small `n` of printed numbers.
pub fn pow10(n: u32) -> f64 {
    (0..n).fold(1.0, |a, _| a * 10.0)
}

/// Whether `s` is empty or nothing but dashes, or a slash.
pub fn is_dash(s: &str) -> bool {
    let dash = |c: char| "-/\u{2013}\u{2014}\u{2012}\u{2212}\u{2026} ".contains(c);
    s.trim().chars().all(dash)
}

/// Whether `s` says "no value": empty, dashes, or a word for it.
pub fn absent(s: &str) -> bool {
    is_dash(s) || words().nothing.contains(&s.trim().to_lowercase())
}

/// The number `text` prints, with the report's decimal mark `mark` (`,` or `.`); the other mark,
/// spaces and apostrophes group thousands. Where the other mark can group none (`1.95` in a
/// report with commas), it is the decimal one: a laboratory prints its tables by the rules of its
/// program, whatever the text around them does. A half or a quarter after a whole number, and
/// feet with inches, are read as Americans write them. `None` for what is not a number (a dash is
/// [`absent`], not a number).
pub fn number(text: &str, mark: char) -> Option<Printed> {
    let t = text.trim().replace('\u{2212}', "-");
    let (sign, body) = match t.strip_prefix('-') {
        Some(rest) => (-1.0, rest.trim_start()),
        None => (1.0, t.strip_prefix('+').unwrap_or(&t).trim_start()),
    };
    let signed = |p: Printed| Printed { v: sign * p.v, ..p };
    if let Some((feet, inches)) = feet_and_inches(body) {
        let (feet, inches) = (number(&feet, mark)?, number(&inches, mark)?);
        let v = feet.v + inches.v / 12.0;
        return Some(signed(Printed { v, decimals: 2 }));
    }
    let Some((whole, (v, decimals))) = with_part(body) else {
        return grouped(body, mark).map(signed);
    };
    let whole = match whole.trim() {
        "" => 0.0,
        n => grouped(n, mark).filter(|n| n.decimals == 0)?.v,
    };
    Some(signed(Printed {
        v: whole + v,
        decimals,
    }))
}

/// The signs that part the thousands of a number, besides the two marks.
const GROUPS: &str = " \u{a0}\u{202f}\u{2009}'\u{2019}";

/// Digits with marks between them as a number.
fn grouped(body: &str, mark: char) -> Option<Printed> {
    let chars: Vec<char> = body.chars().collect();
    let marks: Vec<usize> = (0..chars.len())
        .filter(|i| ".,".contains(chars[*i]))
        .collect();
    let digits = |of: &[char]| of.iter().all(char::is_ascii_digit);
    let decimal = marks.last().copied().filter(|last| {
        let same = marks.iter().filter(|i| chars[**i] == chars[*last]).count();
        let before = chars[..*last]
            .iter()
            .rev()
            .take_while(|c| c.is_ascii_digit())
            .count();
        let thousands = marks.len() == 1
            && chars[*last] != mark
            && chars.len() - last == 4
            && (1..4).contains(&before)
            && chars[0] != '0';
        same == 1 && !thousands
    });
    let (whole, after) = match decimal {
        Some(at) => (&chars[..at], &chars[at + 1..]),
        None => (&chars[..], &chars[..0]),
    };
    let parts: Vec<&[char]> = whole
        .split(|c| ".,".contains(*c) || GROUPS.contains(*c))
        .collect();
    let in_groups = match &parts[..] {
        [one] => digits(one),
        [first, rest @ ..] => {
            let first = (1..4).contains(&first.len()) && digits(first) && first[0] != '0';
            first && rest.iter().all(|p| p.len() == 3 && digits(p))
        }
        [] => false,
    };
    if !in_groups || !digits(after) || (whole.is_empty() && after.is_empty()) {
        return None;
    }
    let mut plain: String = whole.iter().filter(|c| c.is_ascii_digit()).collect();
    plain.push('.');
    plain.extend(after);
    Some(Printed {
        v: format!("0{plain}0").parse().ok()?,
        decimals: after.len() as u32,
    })
}

/// The parts of one that have a sign of their own: the sign, the value, its decimals.
const PARTS: [(char, f64, u32); 9] = [
    ('\u{bd}', 0.5, 1),
    ('\u{bc}', 0.25, 2),
    ('\u{be}', 0.75, 2),
    ('\u{215b}', 0.125, 3),
    ('\u{215c}', 0.375, 3),
    ('\u{215d}', 0.625, 3),
    ('\u{215e}', 0.875, 3),
    ('\u{2153}', 1.0 / 3.0, 2),
    ('\u{2154}', 2.0 / 3.0, 2),
];

/// `6 \u{bd}` and `6 1/2` as what is before the part of one, and its value.
fn with_part(body: &str) -> Option<(&str, (f64, u32))> {
    let last = body.chars().next_back()?;
    if let Some((c, v, places)) = PARTS.iter().find(|(c, _, _)| *c == last) {
        return Some((&body[..body.len() - c.len_utf8()], (*v, *places)));
    }
    let (whole, part) = body.rsplit_once([' ', '\u{a0}'])?;
    let (over, under) = part.split_once('/')?;
    let (over, under): (u32, u32) = (over.parse().ok()?, under.parse().ok()?);
    let places = [(2, 1), (4, 2), (8, 3), (16, 4)];
    let places = places.iter().find(|(n, _)| *n == under)?.1;
    let known = over > 0 && over < under;
    known.then(|| (whole, (f64::from(over) / f64::from(under), places)))
}

/// The signs of feet and of inches.
const FEET: &str = "'\u{2019}\u{2032}";
const INCHES: [&str; 4] = ["\"", "\u{201d}", "\u{2033}", "''"];

/// `5'-6"` as its feet and its inches.
fn feet_and_inches(body: &str) -> Option<(String, String)> {
    let body = INCHES
        .iter()
        .find_map(|sign| body.trim_end().strip_suffix(sign))?;
    let (feet, inches) = body.split_once(|c| FEET.contains(c))?;
    let inches = inches.trim_start_matches([' ', '-', '\u{2013}']);
    let given = |t: &str| t.trim().starts_with(|c: char| c.is_ascii_digit());
    (given(feet) && given(inches)).then(|| (feet.trim().to_string(), inches.trim().to_string()))
}

/// The numbers of a text as they are printed, with their own decimal mark and the half or the
/// quarter after them: `1.50` and `3.00` of `1.50 - 3.00 m`, `6 \u{bd}` of `6 \u{bd} ft`, `5'-6"`.
pub fn numbers_as_printed(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let digit = |i: usize| at(i).is_ascii_digit();
    let digits = |from: usize| (from..c.len()).take_while(|i| digit(*i)).count();
    let is_part = |i: usize| PARTS.iter().any(|(p, _, _)| *p == at(i));
    // Where the number ends that begins at `i`.
    let end = |i: usize| -> usize {
        let mut to = i;
        while digit(to) || (to > i && ".,".contains(at(to)) && digit(to + 1)) {
            to += 1;
        }
        let part = if " \u{a0}".contains(at(to)) {
            to + 1
        } else {
            to
        };
        if is_part(part) {
            return part + 1;
        }
        let over = digits(part);
        let under = digits(part + over + 1);
        let last = part + over + 1 + under;
        let of_one = part > to && over > 0 && under > 0 && at(part + over) == '/';
        let whole: String = c[i..last.min(c.len())].iter().collect();
        if of_one && !at(last).is_alphanumeric() && with_part(&whole).is_some() {
            return last;
        }
        to
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if !digit(i) && !is_part(i) {
            i += 1;
            continue;
        }
        let mut to = if digit(i) { end(i) } else { i + 1 };
        // Inches after the feet.
        if FEET.contains(at(to)) && !FEET.contains(at(to + 1)) {
            let from = (to + 1..c.len())
                .find(|k| !" -\u{2013}".contains(at(*k)))
                .unwrap_or(to);
            if digit(from) {
                let last = end(from);
                let rest: String = c[last..c.len().min(last + 2)].iter().collect();
                let sign = INCHES.iter().find(|sign| rest.starts_with(**sign));
                to = sign.map_or(to, |sign| last + sign.chars().count());
            }
        }
        out.push(c[i..to].iter().collect());
        i = to;
    }
    out
}

/// The ends of a range, as printed: `17,0` and `20,0` of `17,0 \u{2013} 20,0 kN/m\u{b3}`.
pub fn range_of(text: &str, mark: char) -> Option<[String; 2]> {
    let all: [String; 2] = numbers_as_printed(text).try_into().ok()?;
    let from = text.find(&all[0])? + all[0].len();
    let to = from + text[from..].find(&all[1])?;
    let between = text[from..to].trim();
    let dash = "-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}\u{2212}~\u{ff5e}\u{223c}\u{2026}\u{f7}";
    let is_dash = |c: char| dash.contains(c) || c == '.';
    let words = |t: &str| words().to.iter().any(|w| *w == t.to_lowercase());
    let joined = !between.is_empty() && between.chars().all(is_dash);
    let [a, b] = all.each_ref().map(|n| number(n, mark));
    let known = (joined || words(between)) && a?.v <= b?.v;
    known.then_some(all)
}

/// The decimal mark of a text, as those of its numbers tell that can have no other: `0,5` and
/// `12.75` and not `1.250`. None when there is none such.
pub fn mark_in<'a>(lines: impl IntoIterator<Item = &'a String>) -> Option<char> {
    let mut votes = [('.', 0), (',', 0)];
    for line in lines {
        let is = |c: char| c.is_ascii_digit() || ".,".contains(c);
        for n in line.split(|c| !is(c)).map(|n| n.trim_matches(['.', ','])) {
            let marks: Vec<(usize, char)> = n
                .char_indices()
                .filter(|(_, c)| ".,".contains(*c))
                .collect();
            let Some((at, mark)) = marks.last().copied() else {
                continue;
            };
            let alone = marks.iter().filter(|(_, c)| *c == mark).count() == 1;
            let sure = marks.len() > 1 || n.len() - at != 4 || n.starts_with('0') || at > 3;
            if alone && sure {
                votes
                    .iter_mut()
                    .filter(|(m, _)| *m == mark)
                    .for_each(|(_, n)| *n += 1);
            }
        }
    }
    let [(_, points), (_, commas)] = votes;
    match points.cmp(&commas) {
        std::cmp::Ordering::Less => Some(','),
        std::cmp::Ordering::Greater => Some('.'),
        std::cmp::Ordering::Equal => None,
    }
}

/// Why a printed value is not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueError {
    /// Not a number.
    Number(String),
    /// A unit the table does not know for the quantity.
    Unit(String),
}

/// The factor of `unit` (as printed) among the units of `quantity`.
pub fn factor(quantity: &str, unit: &str) -> Option<(String, f64)> {
    let key = unit_key(unit);
    units()
        .quantities
        .get(quantity)?
        .iter()
        .find(|(_, _, sp)| sp.contains(&key))
        .map(|(u, f, _)| (u.clone(), *f))
}

/// A converted value: in the unit of the field, and the number as printed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    pub v: f64,
    pub printed: Printed,
    /// The factor from the printed unit to the unit of the field (1 when the same).
    pub scale: f64,
}

/// `v` rounded to `places` decimals (half away from zero), through integers.
pub fn round_to(v: f64, places: u32) -> f64 {
    let k = pow10(places);
    (v * k).round() / k
}

/// The printed `text` in the unit `unit` (as printed; empty for none, or the unit of the
/// column when the model gives that) as a value of `quantity` in the unit `to`: as
/// printed when the units are the same, else converted and rounded to `places`. `None`
/// for an [`absent`] value.
pub fn convert(
    quantity: &str,
    text: &str,
    unit: &str,
    to: &str,
    places: u32,
    mark: char,
) -> Result<Option<Value>, ValueError> {
    if absent(text) {
        return Ok(None);
    }
    let printed = number(text, mark).ok_or_else(|| ValueError::Number(text.to_string()))?;
    let (from, f_from) =
        factor(quantity, unit).ok_or_else(|| ValueError::Unit(unit.to_string()))?;
    let (_, f_to) = factor(quantity, to).expect("the unit of a field is in the table");
    if from == to || f_from == f_to {
        return Ok(Some(Value {
            v: printed.v,
            printed,
            scale: 1.0,
        }));
    }
    let scale = f_from / f_to;
    Ok(Some(Value {
        v: round_to(printed.v * scale, places),
        printed,
        scale,
    }))
}

/// The blows of an SPT sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spt {
    /// Blows per 300 mm, or the blows of a refusal.
    pub n: Option<u32>,
    /// The penetration of a refusal, mm.
    pub pen_mm: Option<i64>,
    /// A refusal the report marks without a penetration.
    pub refusal: bool,
    /// For three counts of 6 inches: the sum of the last two, to check the printed `N`.
    pub sum_of_last_two: Option<u32>,
}

/// A count like `50/4"`, `50/15`, `50/15 cm` or `79/6''`: blows and penetration, mm.
fn over(s: &str) -> Option<(u32, i64)> {
    let (b, rest) = s.split_once('/')?;
    let blows: u32 = b.trim().parse().ok()?;
    let rest = rest.trim();
    let split = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(rest.len());
    let (num, unit) = rest.split_at(split);
    let len = number(num, '.')?.v;
    let unit = unit.trim();
    let mm = if unit.is_empty() {
        // A bare penetration: inches when it is at most 12 (the 6-inch drives), else cm.
        if len <= 12.0 {
            len * 25.4
        } else {
            len * 10.0
        }
    } else {
        let (_, f) = factor("length", unit)?;
        len * f
    };
    Some((blows, mm.round() as i64))
}

/// The `N` a text names, and the rest of it: `9` of `N=9 (1,2/2,2,2,3)`, of `N = 9 3,4,5` and of
/// `3-4-5 (9)`, `>30` of `N > 30`.
fn named_n(text: &str) -> Option<(String, String)> {
    let c: Vec<char> = text.chars().collect();
    let skip = |from: usize| from + c[from..].iter().take_while(|c| **c == ' ').count();
    let letter = |i: usize| c.get(i).is_some_and(|c| c.is_alphanumeric());
    for i in (0..c.len()).filter(|i| "nN".contains(c[*i])) {
        let sign = skip(i + 1);
        let beyond = c.get(sign) == Some(&'>');
        if (i > 0 && letter(i - 1)) || !(beyond || matches!(c.get(sign), Some('=' | ':'))) {
            continue;
        }
        let from = skip(sign + 1);
        let of =
            |c: &&char| c.is_ascii_alphanumeric() || "/>.\"'\u{2032}\u{2033}\u{201d}".contains(**c);
        let to = from + c[from..].iter().take_while(of).count();
        let value: String = c[from..to].iter().collect();
        let rest: String = c[..i].iter().chain(&c[to..]).collect();
        let sign = if beyond { ">" } else { "" };
        return (!value.is_empty()).then(|| (format!("{sign}{value}"), rest));
    }
    let (rest, last) = text.trim().strip_suffix(')')?.rsplit_once('(')?;
    let number = last
        .trim()
        .starts_with(|c: char| c.is_ascii_digit() || c == '>');
    let one = numbers_as_printed(last).len() < 3 && !last.contains(',');
    (number && one && !rest.trim().is_empty()).then(|| (last.trim().to_string(), rest.to_string()))
}

/// The counts of the parts of a drive: `3-4-5`, `3/4/5`, `3,4,5`.
fn counts(text: &str) -> Option<Vec<u32>> {
    let signs = ['-', '\u{2013}', '\u{2212}', '/', ',', ';', '+', ' '];
    let parts = text.split(signs).map(str::trim).filter(|p| !p.is_empty());
    parts.map(|p| p.parse().ok()).collect()
}

/// The blows of a sample from the printed blows (`3-4-5`, `50/4"`, `27`) and the printed
/// `N` column (`9`, `R`, `>50`), either may be empty, and either may have both (`3-4-5 (9)`,
/// `N=9 (1,2/2,2,2,3)`).
pub fn spt(blows: &str, n: &str) -> Result<Spt, ValueError> {
    let u = units();
    let mut out = Spt {
        n: None,
        pen_mm: None,
        refusal: false,
        sum_of_last_two: None,
    };
    let bare = |t: String| t.trim_matches([' ', '(', ')', ',', ';', ':']).to_string();
    let (mut b, mut n) = (blows.trim().to_string(), n.trim().to_string());
    // What stands beside an N that is named may be told in many ways, and is not needed.
    let mut besides = false;
    if let Some((value, rest)) = named_n(&n) {
        n = value;
        if absent(&b) {
            (b, besides) = (bare(rest), true);
        }
    }
    if let Some((value, rest)) = named_n(&b) {
        (b, besides) = (bare(rest), true);
        if absent(&n) {
            n = value;
        }
    }
    if !absent(&b) {
        // The refusal is the last count of `3-50/4"` and of `18,30/100mm`.
        let last = |signs: &[char]| over(b.rsplit(|c| signs.contains(&c)).next()?.trim());
        let last = last(&['-', '\u{2013}']).or_else(|| last(&['-', '\u{2013}', ',']));
        match counts(&b) {
            Some(v) if v.len() == 3 => {
                out.sum_of_last_two = Some(v[1] + v[2]);
                out.n = out.sum_of_last_two;
            }
            _ => {
                if let Some((blows, pen)) = last {
                    out.n = Some(blows);
                    out.pen_mm = Some(pen);
                } else if let Ok(v) = b.parse::<u32>() {
                    out.n = Some(v);
                } else if u.refusal_marks.contains(&b.to_lowercase()) {
                    out.refusal = true;
                } else if !besides {
                    return Err(ValueError::Number(b));
                }
            }
        }
    }
    if !absent(&n) {
        let more = n
            .strip_prefix(['>', '\u{203a}', '\u{2265}'])
            .or_else(|| n.strip_suffix('+'));
        // A star beside a number sends to a note.
        let plain = n.trim_end_matches('*').trim_end();
        if let Ok(v) = plain.parse::<u32>() {
            out.n = Some(v);
        } else if let Some((blows, pen)) = over(&n) {
            out.n = Some(blows);
            out.pen_mm = Some(pen);
        } else if let Some(more) = more {
            // `>50`: a refusal of more blows than counted.
            let more = more
                .trim()
                .parse()
                .map_err(|_| ValueError::Number(n.clone()))?;
            out.n = Some(more);
            out.refusal = out.pen_mm.is_none();
        } else if u.refusal_marks.contains(&n.to_lowercase()) {
            if out.n.is_none() {
                out.n = Some(u.refusal_blows);
            }
            out.refusal = out.pen_mm.is_none();
        } else {
            return Err(ValueError::Number(n));
        }
    }
    Ok(out)
}

/// The name of a borehole as it is compared: lower case, without the prefix of
/// `data/geology_words.json`, spaces, dashes and dots (`BH – 1`, `B-1`, `ZK1`,
/// `หลุมเจาะที่ 1` and the Russian word with its number are all `1`).
pub fn borehole_key(label: &str) -> String {
    let low = label.trim().to_lowercase();
    let mut rest = low.as_str();
    for p in &words().boreholes {
        if let Some(r) = rest.strip_prefix(p.as_str()) {
            // A prefix of letters must not eat the letters of a name (`b` of `bx`).
            if r.chars().next().is_none_or(|c| !c.is_alphabetic()) {
                rest = r;
                break;
            }
        }
    }
    // `Boring No. 3`, `Boring number SB-1`
    let digit = |r: &&str| r.contains(|c: char| c.is_ascii_digit());
    let sign = |c: char| " -.:\u{a0}\u{ff1a}".contains(c);
    let own = rest.trim_start_matches(sign);
    let number = words()
        .numbers
        .iter()
        .filter_map(|w| own.strip_prefix(w.as_str()));
    let number = number.filter(|r| !r.starts_with(char::is_alphabetic));
    let mut number = number.map(|r| r.trim_start_matches(sign));
    if let Some(r) = number
        .find(digit)
        .filter(|r| rest != low || r.starts_with(char::is_numeric))
    {
        // What follows is a name of its own, or the number.
        let whole = r.starts_with(|c: char| c.is_ascii_digit());
        return if whole {
            compared(r, &low)
        } else {
            borehole_key(r)
        };
    }
    compared(rest, &low)
}

/// The rest `name` of the name of a borehole as it is compared; all of it when nothing is left.
fn compared(name: &str, whole: &str) -> String {
    let sign = |c: &char| {
        c.is_whitespace() || "-\u{2010}\u{2011}\u{2012}\u{2013}\u{2014}._#\u{2116}".contains(*c)
    };
    let key: String = name.chars().filter(|c| !sign(c)).collect();
    // `BH-01` and `BH-1` are one.
    let zeros = key.len() - key.trim_start_matches('0').len();
    let numbered = key.len() > zeros && key[zeros..].starts_with(|c: char| c.is_ascii_digit());
    match &key[..] {
        "" => whole.to_string(),
        k if numbered => k[zeros..].to_string(),
        k => k.to_string(),
    }
}

/// The kind of soil the name of a layer says, by the words of `data/geology_words.json`: the
/// noun of the name and not what it says of it (`Silty SAND`, `arena limosa`), and not what there
/// is little of (`CLAY with gravel`). A fill is one whatever it is made of.
pub fn soil_of(name: &str) -> Option<SoilKind> {
    let low = name.trim().to_lowercase();
    // `(SM) SILTY SAND`
    let own = low.strip_prefix('(').and_then(|t| t.split_once(')'));
    let low = own.map_or(
        &low[..],
        |(_, rest)| if rest.trim().is_empty() { &low } else { rest },
    );
    let mut parts = low.split([',', ';', '(', ':', '/', '\u{ff0c}', '\u{3001}', '\u{ff08}']);
    parts.find_map(soil_of_part)
}

fn soil_of_part(part: &str) -> Option<SoilKind> {
    let known = words();
    // Its words with one space around each.
    let of_word = |c: char| c.is_alphanumeric() || ('\u{e00}'..'\u{e80}').contains(&c) || c == '/';
    let plain: String = part
        .chars()
        .map(|c| if of_word(c) || c > '\u{900}' { c } else { ' ' })
        .collect();
    let mut all: Vec<&str> = plain.split_whitespace().collect();
    let secondary = all
        .iter()
        .skip(1)
        .position(|w| known.with.iter().any(|o| o == w));
    if let Some(at) = secondary {
        all.truncate(at + 1);
    }
    let mut text: Vec<char> = format!(" {} ", all.join(" ")).chars().collect();
    // Where words are written together: `\u{9ecf}\u{571f}\u{5939}\u{7802}`, clay with sand.
    let close = known
        .with
        .iter()
        .filter(|w| w.chars().all(|c| c > '\u{e00}'));
    let close = close.filter_map(|w| {
        let w: Vec<char> = w.chars().collect();
        (2..text.len()).find(|i| text[*i..].starts_with(&w))
    });
    if let Some(at) = close.min() {
        text.truncate(at);
        text.push(' ');
    }
    let mut taken = vec![false; text.len()];
    // Where each kind is named, and whether its word is of a language that names the soil first.
    let mut found: Vec<(usize, SoilKind, bool)> = Vec::new();
    for w in &known.soils {
        let len = w.word.len();
        for i in 0..text.len().saturating_sub(len - 1) {
            if !text[i..].starts_with(&w.word) || taken[i..i + len].contains(&true) {
                continue;
            }
            // The space before a word may be the one after another.
            let own = |k: usize| text[k] != ' ';
            (i..i + len)
                .filter(|k| own(*k))
                .collect::<Vec<_>>()
                .into_iter()
                .for_each(|k| taken[k] = true);
            // `silty`, `sandig` say of what sort a soil is.
            let rest: String = text[i + len..].iter().take_while(|c| **c != ' ').collect();
            let sort = ["y", "ey", "ly", "ig", "iger", "ige", "iges", "igen", "ed"];
            if !w.noun_first && sort.contains(&&rest[..]) {
                continue;
            }
            found.push((i, w.kind, w.noun_first));
        }
    }
    found.sort_by_key(|(i, _, _)| *i);
    let is = |kind: SoilKind| found.iter().any(|(_, k, _)| *k == kind);
    if let Some(kind) = [SoilKind::Fill, SoilKind::Organic]
        .into_iter()
        .find(|k| is(*k))
    {
        return Some(kind);
    }
    let first = found.iter().any(|(_, _, first)| *first);
    let one = if first { found.first() } else { found.last() };
    one.map(|(_, kind, _)| *kind)
}

/// The formula of pressure a text names (`skempton`), by `data/geology_words.json`.
pub fn formula_of(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    words()
        .formulas
        .iter()
        .find(|(_, ws)| ws.iter().any(|w| low.contains(&w.to_lowercase())))
        .map(|(k, _)| k.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// `tests/geology/names.json`: what the reports of many countries print, and what it is.
    fn printed(of: &str) -> Vec<Value> {
        let all: Value =
            serde_json::from_str(include_str!("../../tests/geology/names.json")).unwrap();
        all[of].as_array().unwrap().clone()
    }

    fn text(v: &Value) -> &str {
        v.as_str().unwrap()
    }

    #[test]
    fn soils_in_many_languages() {
        for v in printed("soils") {
            let said = serde_json::to_value(soil_of(text(&v[0]))).unwrap();
            assert_eq!(said, v[1], "{}", v[0]);
        }
    }

    #[test]
    fn numbers_of_many_countries() {
        for v in printed("numbers") {
            let mark = text(&v[1]).chars().next().unwrap();
            let said = number(text(&v[0]), mark).map(|n| n.v);
            let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
            let same = match (said, v[2].as_f64()) {
                (Some(a), Some(b)) => near(a, b),
                (a, b) => a == b,
            };
            assert!(same, "{v} is {said:?}");
        }
        for v in printed("printed") {
            assert_eq!(
                Value::from(numbers_as_printed(text(&v[0]))),
                v[1],
                "{}",
                v[0]
            );
        }
        for v in printed("ranges") {
            let mark = text(&v[1]).chars().next().unwrap();
            let said = serde_json::to_value(range_of(text(&v[0]), mark)).unwrap();
            assert_eq!(said, v[2], "{}", v[0]);
        }
        for v in printed("marks") {
            let lines: Vec<String> = serde_json::from_value(v[0].clone()).unwrap();
            let said = mark_in(&lines).map(String::from);
            assert_eq!(serde_json::to_value(said).unwrap(), v[1], "{lines:?}");
        }
    }

    #[test]
    fn boreholes_of_many_countries() {
        for v in printed("keys") {
            assert_eq!(borehole_key(text(&v[0])), text(&v[1]), "{}", v[0]);
        }
        for v in printed("labels") {
            assert_eq!(Value::from(labels_in(text(&v[0]))), v[1], "{}", v[0]);
        }
        let known = (1..5).map(|n| (n.to_string(), format!("BH-{n}"))).collect();
        for v in printed("several") {
            assert_eq!(
                Value::from(boreholes_of(text(&v[0]), &known)),
                v[1],
                "{}",
                v[0]
            );
        }
    }

    #[test]
    fn layers_of_many_countries() {
        for v in printed("layers") {
            let (id, name) = layer_parts(text(&v[0]));
            assert_eq!((&id[..], &name[..]), (text(&v[1]), text(&v[2])), "{}", v[0]);
        }
    }

    #[test]
    fn units_of_many_countries() {
        for v in printed("units") {
            assert_eq!(unit_key(text(&v[0])), text(&v[1]), "{}", v[0]);
        }
    }

    #[test]
    fn levels_of_many_countries() {
        for v in printed("levels") {
            assert_eq!(Value::from(is_of_levels(text(&v[0]))), v[1], "{}", v[0]);
        }
    }

    #[test]
    fn blows_of_many_countries() {
        for v in printed("blows") {
            let s = spt(text(&v[0]), text(&v[1])).unwrap();
            let said = serde_json::json!([s.n, s.pen_mm, s.refusal, s.sum_of_last_two]);
            let want = serde_json::json!([v[2], v[3], v[4], v[5]]);
            assert_eq!(said, want, "{v}");
        }
    }

    #[test]
    fn a_number_and_its_decimals() {
        assert_eq!(
            number("21,88", ','),
            Some(Printed {
                v: 21.88,
                decimals: 2
            })
        );
        assert_eq!(
            number("1.85", '.'),
            Some(Printed {
                v: 1.85,
                decimals: 2
            })
        );
        assert_eq!(
            number("-1.20", '.'),
            Some(Printed {
                v: -1.2,
                decimals: 2
            })
        );
        assert_eq!(number("+2.10", '.').unwrap().v, 2.1);
        // The other mark groups thousands.
        assert_eq!(number("2,500", '.').unwrap().v, 2500.0);
        assert_eq!(number("1 500,5", ',').unwrap().v, 1500.5);
        assert_eq!(number("1,960", ',').unwrap().v, 1.96);
        assert_eq!(number("12", ',').unwrap().decimals, 0);
        for bad in ["", "R", "3-4-5", "1.2.3", ">50", "."] {
            assert_eq!(number(bad, '.'), None, "{bad}");
        }
        assert!(absent("\u{2014}") && absent(" - ") && !absent("0"));
        assert_eq!(
            Printed {
                v: 1.0,
                decimals: 2
            }
            .half_unit(),
            0.005
        );
    }

    #[test]
    fn units_convert_in_rust() {
        let v = |q: &str, t: &str, u: &str, to: &str, places: u32, mark: char| {
            convert(q, t, u, to, places, mark).unwrap().unwrap().v
        };
        assert_eq!(v("length", "2.5", "ft", "mm", 0, '.'), 762.0);
        assert_eq!(v("length", "12,0", "\u{43c}", "mm", 0, ','), 12000.0);
        assert_eq!(v("length", "6.00", "\u{e21}.", "mm", 0, '.'), 6000.0);
        assert_eq!(v("unit_weight", "124.6", "pcf", "kN/m3", 1, '.'), 19.6);
        assert_eq!(
            v(
                "unit_weight",
                "1,96",
                "\u{433}/\u{441}\u{43c}\u{b3}",
                "kN/m3",
                1,
                ','
            ),
            19.2
        );
        assert_eq!(v("unit_weight", "2.04", "t/m3", "kN/m3", 1, '.'), 20.0);
        assert_eq!(v("pressure", "1.85", "tsf", "kPa", 1, '.'), 177.2);
        assert_eq!(v("pressure", "2.41", "MPa", "MPa", 2, '.'), 2.41);
        assert_eq!(v("pressure", "38", "kPa", "MPa", 3, '.'), 0.038);
        assert_eq!(v("pressure", "21.88", "t/m\u{b2}", "t/m2", 2, '.'), 21.88);
        // The same unit keeps the printed number.
        let same = convert("pressure", "160", "kPa", "kPa", 1, '.')
            .unwrap()
            .unwrap();
        assert_eq!((same.v, same.scale), (160.0, 1.0));
        assert_eq!(
            convert("pressure", "\u{2014}", "kPa", "kPa", 1, '.'),
            Ok(None)
        );
        assert_eq!(
            convert("pressure", "1.2", "furlong/fortnight", "kPa", 1, '.'),
            Err(ValueError::Unit("furlong/fortnight".into()))
        );
        assert_eq!(
            convert("pressure", "x", "kPa", "kPa", 1, '.'),
            Err(ValueError::Number("x".into()))
        );
    }

    #[test]
    fn blows_of_spt() {
        let s = spt("3-4-5", "9").unwrap();
        assert_eq!(
            (s.n, s.sum_of_last_two, s.refusal),
            (Some(9), Some(9), false)
        );
        let r = spt("50/4\"", "R").unwrap();
        assert_eq!((r.n, r.pen_mm, r.refusal), (Some(50), Some(102), false));
        assert_eq!(spt("", "50/6''").unwrap().pen_mm, Some(152));
        assert_eq!(spt("", "50/15 cm").unwrap().pen_mm, Some(150));
        let m = spt("", ">50").unwrap();
        assert_eq!((m.n, m.refusal), (Some(50), true));
        let r = spt("", "R").unwrap();
        assert_eq!((r.n, r.refusal), (Some(50), true));
        assert_eq!(spt("", "27").unwrap().n, Some(27));
        assert!(spt("x-y", "").is_err());
    }

    #[test]
    fn names_of_boreholes_and_soils() {
        for (label, key) in [
            ("BH-1", "1"),
            ("BH \u{2013} 1", "1"),
            ("B-1", "1"),
            ("ZK1", "1"),
            (
                "\u{421}\u{43a}\u{432}\u{430}\u{436}\u{438}\u{43d}\u{430} 2",
                "2",
            ),
            (
                "\u{e2b}\u{e25}\u{e38}\u{e21}\u{e40}\u{e08}\u{e32}\u{e30}\u{e17}\u{e35}\u{e48} 3",
                "3",
            ),
            ("BH-11", "11"),
            ("CPT-1", "cpt1"),
        ] {
            assert_eq!(borehole_key(label), key, "{label}");
        }
        assert_eq!(soil_of("\u{421}\u{443}\u{433}\u{43b}\u{438}\u{43d}\u{43e}\u{43a} \u{442}\u{443}\u{433}\u{43e}\u{43f}\u{43b}\u{430}\u{441}\u{442}\u{438}\u{447}\u{43d}\u{44b}\u{439}"), Some(SoilKind::Loam));
        // Silty clay before clay, mudstone before sand.
        assert_eq!(
            soil_of("\u{7c89}\u{8d28}\u{9ecf}\u{571f}"),
            Some(SoilKind::Loam)
        );
        assert_eq!(
            soil_of("\u{5f3a}\u{98ce}\u{5316}\u{6ce5}\u{5ca9}"),
            Some(SoilKind::Rock)
        );
        assert_eq!(soil_of("\u{4e2d}\u{7802}"), Some(SoilKind::Sand));
        assert_eq!(soil_of("Stiff lean CLAY"), Some(SoilKind::Clay));
        assert_eq!(soil_of("unknown"), None);
        assert_eq!(
            formula_of("Skempton (1951): qa = c Nc / FS").as_deref(),
            Some("skempton")
        );
        assert!(glossary().contains("liquidity_index: IL"));
        assert_eq!(unit_key("kN/m\u{b3}"), "kn/m3");
        assert_eq!(unit_key("\u{e21}."), "\u{e21}");
    }
}
